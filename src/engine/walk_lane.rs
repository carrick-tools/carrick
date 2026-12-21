//! Every service's compiler walk (carrick#2413 slice G1), admitted beside
//! the analyses on one memory budget (carrick#3085).
//!
//! With `CARRICK_POSITION_ROWS=1` each service's per-position rows are
//! walked in a record-only sidecar of their own (carrick#2405). The walks
//! are queued in declared order as the pass starts, and admitted with the
//! analyses against the run's ledger
//! ([`service_workers::walks_and_analyses`]), beside the queue that asks
//! each service's setup ahead ([`super::setup_ahead`]):
//!
//! * **Each setup waits for its own walk, and no other.** A service's plan is
//!   read once its walk has ended ([`WalkEnded`]), so the first service's
//!   setup is answered while the other walks run. Asking a setup from inside
//!   the loop instead, after that service's walk, undoes carrick#1895: the
//!   loop would wait for every setup again.
//! * **Each analysis waits for the walks it reads, and no other.** Its own,
//!   and those of every service its rows reach, closed over theirs; every
//!   analysed service's when its rows may call through an unresolved import
//!   ([`ReachesOf`]). A carried service those rows reach is walked once, on
//!   demand, or filled with the rows an earlier pass kept ([`reuse`],
//!   carrick#3027).
//! * **A walk is sized by a walk's memory** ([`ServiceMemory::for_walk`]),
//!   and one that dies of memory below the run's cap is walked once more,
//!   alone, at the run's cap; its setup and its analysis wait for that walk.
//! * **The rows are kept until the run ends**, each in its service's slot
//!   ([`Slots`]): read by the service's analysis, by the services that reach
//!   it, and again by the owed-work retry, from one walk.
//!
//! Off, there is no lane: the queue and the loop run as they did.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::Instant;

use tokio::sync::oneshot;
use tracing::{debug, info, warn};

use crate::boundary::Counted;

use super::service_workers::{self, Reached, ServiceMemory, WalkEnd};
use crate::config::Config;
use crate::position_rows::{Destination, PositionIndex};
use crate::services::type_sidecar::{MemoryDeathNote, SidecarRecipe};

/// Heard by a service's setup once its walk has ended, however it ended:
/// a walk that failed or panicked drops its sender, which is heard the same.
pub(super) type WalkEnded = oneshot::Receiver<()>;

/// Where a service's rows go this run, from the repo name and the service
/// name: [`crate::position_rows::destination`] in a scan.
pub(super) type Place = Arc<dyn Fn(&str, Option<&str>) -> Destination + Send + Sync>;

/// The services the walk of a declared service reaches, by declared
/// position ([`super::siblings::SiblingRegistry::walks_read_by`]), read from
/// the index [`Walked::read`] made; none when no sibling is ever read.
pub(super) type ReachesOf = Arc<dyn Fn(usize, &PositionIndex) -> BTreeSet<usize> + Send + Sync>;

/// What lets a pull request run walk only the files its change reaches in a
/// re-read service (walk P4): main's stored rows of the service and the
/// changed files, which [`subset_walk`] widens by their reverse import
/// closure. Every other file's rows are main's.
#[derive(Debug, Clone)]
pub(super) struct Subset {
    /// The service's stored rows, fetched this run, with their record beside
    /// them.
    pub stored_rows: PathBuf,
    /// The commit the stored copy is of: what the rows must be a walk of.
    pub stored_commit: String,
    /// The changed paths since that commit, absolute.
    pub seeds: BTreeSet<PathBuf>,
}

/// Why a pull request run walked a re-read service whole (walk P4). Said in
/// one info line ([`whole_line`]), so a customer run that falls back is not
/// silent. Each is a fixed word: never a path, a file name or a type name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum WholeKind {
    /// Main's stored rows of the service were not fetched.
    NoStoredRows,
    /// No stored generation of the service to read the rows' commit from.
    NoStoredGeneration,
    /// The reach gate refused before reading the change (the stored copy is
    /// off, absent, of another build, dirty, of another config, or has no
    /// usable record).
    ReachGate,
    /// A scope reason analysed the service again.
    ReachScope,
    /// A changed repo input decided it.
    ReachRepoInput,
    /// A changed config or other non-source file decided it.
    ReachConfigFile,
    /// The change list could not be read.
    ReachChangesUnread,
    /// A changed file's earlier text was missing.
    ReachBeforeTextMissing,
    /// A deleted or renamed file.
    ReachMovedFile,
    /// An added file beside a module of its name.
    ReachAddedFileShadows,
    /// A changed file adds globals or is a script.
    ReachGlobalDeclaration,
    /// Any other reason of the reach check.
    ReachOther,
    /// A file in the import closure of the change adds globals.
    GlobalDeclarationInClosure,
    /// The stored rows have no record of what they were walked from.
    RowsNotKept,
    /// The stored rows were walked by another build.
    RowsOtherBuild,
    /// The stored rows were walked from another commit.
    RowsOtherCommit,
    /// The stored rows could not be read.
    RowsUnreadable,
    /// The stored rows name other files than the service has now.
    RowsFilesDiffer,
    /// A file's bytes hash otherwise than its stored rows.
    RowsFileChanged,
    /// The closure and the files without rows are every file of the service.
    EveryFileInClosure,
    /// The walk of the closure failed.
    PartialWalkFailed,
    /// The rows could not be joined with main's.
    SpliceFailed,
}

impl WholeKind {
    /// The kind of a [`super::type_reach::RowsReach::Whole`] reason. A reason
    /// may carry a path after its first word; only the word is read, and one
    /// this does not know is `ReachOther`.
    pub(super) fn of_reach_reason(reason: &str) -> Self {
        let word = reason.split(':').next().unwrap_or(reason);
        match word {
            "off" | "no_stored" | "other_build" | "stored_dirty" | "config_changed"
            | "types_degraded" | "no_types" | "no_record" => Self::ReachGate,
            "repo_input" => Self::ReachRepoInput,
            "config_file" => Self::ReachConfigFile,
            "changes_unread" => Self::ReachChangesUnread,
            "before_text_missing" => Self::ReachBeforeTextMissing,
            "moved_file" => Self::ReachMovedFile,
            "added_file_shadows" => Self::ReachAddedFileShadows,
            "global_declaration" => Self::ReachGlobalDeclaration,
            word if word.starts_with("scope_") => Self::ReachScope,
            _ => Self::ReachOther,
        }
    }

    fn of_miss(miss: &crate::position_rows::Miss) -> Self {
        use crate::position_rows::Miss;
        match miss {
            Miss::NotKept => Self::RowsNotKept,
            Miss::OtherBuild => Self::RowsOtherBuild,
            Miss::OtherCommit => Self::RowsOtherCommit,
            Miss::Unreadable(_) => Self::RowsUnreadable,
            Miss::FilesDiffer => Self::RowsFilesDiffer,
            Miss::FileChanged(_) => Self::RowsFileChanged,
        }
    }

    fn word(self) -> &'static str {
        match self {
            Self::NoStoredRows => "no_stored_rows",
            Self::NoStoredGeneration => "no_stored_generation",
            Self::ReachGate => "reach_gate",
            Self::ReachScope => "reach_scope",
            Self::ReachRepoInput => "reach_repo_input",
            Self::ReachConfigFile => "reach_config_file",
            Self::ReachChangesUnread => "reach_changes_unread",
            Self::ReachBeforeTextMissing => "reach_before_text_missing",
            Self::ReachMovedFile => "reach_moved_file",
            Self::ReachAddedFileShadows => "reach_added_file_shadows",
            Self::ReachGlobalDeclaration => "reach_global_declaration",
            Self::ReachOther => "reach_other",
            Self::GlobalDeclarationInClosure => "global_declaration_in_closure",
            Self::RowsNotKept => "rows_not_kept",
            Self::RowsOtherBuild => "rows_other_build",
            Self::RowsOtherCommit => "rows_other_commit",
            Self::RowsUnreadable => "rows_unreadable",
            Self::RowsFilesDiffer => "rows_files_differ",
            Self::RowsFileChanged => "rows_file_changed",
            Self::EveryFileInClosure => "every_file_in_closure",
            Self::PartialWalkFailed => "partial_walk_failed",
            Self::SpliceFailed => "splice_failed",
        }
    }
}

/// The one info line a service walked whole on a pull request run gets.
pub(super) fn whole_line(label: &str, kind: WholeKind) -> String {
    format!("Walk {label} whole on a pull request run: {}", kind.word())
}

/// Why a service has no [`Subset`] before its reach is asked, when that is
/// worth a line: `None` for a carried service and a push run (nothing new is
/// said), the missing input otherwise.
pub(super) fn why_no_subset(
    analysed: bool,
    pr_run: bool,
    has_rows: bool,
    has_generation: bool,
) -> Option<WholeKind> {
    if !analysed || !pr_run {
        None
    } else if !has_rows {
        Some(WholeKind::NoStoredRows)
    } else if !has_generation {
        Some(WholeKind::NoStoredGeneration)
    } else {
        None
    }
}

/// One service's walk, as the run keeps it until it ends.
#[derive(Debug)]
pub(super) struct Walked {
    /// The rows file, when the walk wrote one. A temporary one is removed
    /// when this is dropped, which is when the run ends.
    rows: Option<Destination>,
    /// Where the walk's rows go in the local store once the run keeps the
    /// service's blob, or are cleared from when it wrote none: set only for
    /// a walk this run ran with a store (carrick#4183).
    lands_at: Option<PathBuf>,
    /// The declared service's name, as its blob carries it.
    service: Option<String>,
    scan_root: PathBuf,
    label: String,
    /// The walk's sidecar at its peak, in MB (carrick#3083). `None` when
    /// nothing was walked, the walk failed, kept rows were reused, or the
    /// platform could not say. A walk whose rows could not be read keeps its
    /// peak: it ran (carrick#4344).
    peak_mb: Option<u64>,
    /// Whether a walk was asked for: false only when the run has no compiler
    /// engine to ask (carrick#4247).
    asked: bool,
    /// Why an asked walk wrote no rows, when it did not (carrick#4247).
    lost: Option<WalkLoss>,
    /// The rows are a stored record's, fetched this run (carrick#3086): the
    /// carrier re-sends that record with its own stored strings, never these.
    fetched: bool,
}

/// Why a walk wrote no rows. Rust-only: the blob carries a fixed sentence,
/// never a value of this type and never the raw error (carrick#4247).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum WalkLoss {
    /// Its compiler process died of memory at this heap cap, in MB.
    Memory { heap_cap_mb: Option<u64> },
    /// The compiler stopped twice on the walk: its sites read
    /// `compiler_stopped`.
    CompilerStopped,
    /// Any other failure.
    Failed,
}

impl WalkLoss {
    /// The index a walk lost this way reads: every lookup is its hole.
    fn index(self, scan_root: &Path) -> PositionIndex {
        match self {
            WalkLoss::CompilerStopped => PositionIndex::compiler_stopped(scan_root),
            WalkLoss::Memory { .. } | WalkLoss::Failed => PositionIndex::walk_lost(scan_root),
        }
    }
}

impl Walked {
    /// What `boundary.walk_rows_lost` says for this service, `None` when no
    /// walk was asked: `total` 0 when the service has rows, 1 with one
    /// reason when its walk wrote none (carrick#4247).
    pub(super) fn rows_lost(&self) -> Option<Counted> {
        if !self.asked {
            return None;
        }
        let reasons = match self.lost {
            None => Vec::new(),
            Some(WalkLoss::Memory { heap_cap_mb }) => vec![format!(
                "the compiler walk died of memory at a heap cap of {}",
                cap_text(heap_cap_mb)
            )],
            Some(WalkLoss::Failed) => vec!["the compiler walk failed".to_string()],
            Some(WalkLoss::CompilerStopped) => {
                vec!["the compiler stopped twice during the walk".to_string()]
            }
        };
        Some(Counted::new(reasons.len(), reasons))
    }

    /// The rows file this run's walk wrote or kept, with its `.at` record
    /// beside it, for the service's position-rows record (carrick#3086).
    /// `None` for rows fetched from a stored record: their `.at` states the
    /// commit the service is carried at, not the stored `walked_at`, so the
    /// carrier re-sends the stored record instead.
    pub(super) fn rows_path(&self) -> Option<&Path> {
        if self.fetched {
            return None;
        }
        self.rows.as_ref().map(Destination::path)
    }

    pub(super) fn peak_mb(&self) -> Option<u64> {
        self.peak_mb
    }

    /// The service's rows for its first pass, read once before the walk's
    /// slot is filled; a rows file the scan cannot read makes the walk lost
    /// (carrick#4344). The walk then keeps no rows, so the store is cleared
    /// of the file and the boundary names the lost walk, and every read from
    /// then on gives `walk_lost`.
    pub(super) fn read(&mut self) -> PositionIndex {
        let Some(rows) = &self.rows else {
            return self.index();
        };
        match crate::position_rows::load_index(rows, &self.scan_root, &self.label) {
            Ok(index) => index,
            Err(error) => {
                warn!("{}", unreadable_rows(&self.label, &error));
                self.rows = None;
                self.lost = Some(WalkLoss::Failed);
                PositionIndex::walk_lost(&self.scan_root)
            }
        }
    }

    /// The service's rows for one pass of its analysis, read from the file
    /// its walk wrote. A walk that wrote none gives an index with no rows,
    /// every lookup in which is a hole.
    pub(super) fn index(&self) -> PositionIndex {
        match &self.rows {
            Some(rows) => crate::position_rows::load_index(rows, &self.scan_root, &self.label)
                .unwrap_or_else(|error| {
                    warn!("{}", unreadable_rows(&self.label, &error));
                    PositionIndex::walk_lost(&self.scan_root)
                }),
            None => match self.lost {
                Some(lost) => lost.index(&self.scan_root),
                None => PositionIndex::missing(&self.scan_root),
            },
        }
    }
}

/// Each declared service's walk, in a slot filled once when it ends and
/// read from then until the run ends (carrick#3085).
#[derive(Debug)]
pub(super) struct Slots {
    walks: Vec<OnceLock<Walked>>,
    /// A carried service whose walk is queued or running.
    walking: Vec<AtomicBool>,
}

impl Slots {
    pub(super) fn new(services: usize) -> Self {
        Slots {
            walks: (0..services).map(|_| OnceLock::new()).collect(),
            walking: (0..services).map(|_| AtomicBool::new(false)).collect(),
        }
    }

    /// The walk of the declared service `service`, once it has ended.
    pub(super) fn get(&self, service: usize) -> Option<&Walked> {
        self.walks.get(service).and_then(OnceLock::get)
    }

    /// The ended walk of the service a blob names by `service_name`, for the
    /// record its upload sends (carrick#3086). A service is named once.
    pub(super) fn walk_named(&self, service_name: Option<&str>) -> Option<&Walked> {
        self.walks
            .iter()
            .filter_map(OnceLock::get)
            .find(|walked| walked.service.as_deref() == service_name)
    }

    /// Whether the carried `service` is being walked and has not ended.
    pub(super) fn is_walking(&self, service: usize) -> bool {
        self.walking
            .get(service)
            .is_some_and(|walking| walking.load(Ordering::SeqCst))
            && self.get(service).is_none()
    }

    /// Land every ended walk's rows in the local store, once the run has
    /// decided which services it keeps on their stored generation: a `held`
    /// service's stored rows and their record stay as they are, so they keep
    /// matching the blob that stays (carrick#4183). The one writer of the
    /// store's rows.
    pub(super) fn land(&self, held: impl Fn(Option<&str>) -> bool) {
        for walked in self.walks.iter().filter_map(OnceLock::get) {
            let Some(to) = &walked.lands_at else {
                continue;
            };
            if held(walked.service.as_deref()) {
                continue;
            }
            let landed =
                crate::position_rows::land(walked.rows.as_ref().map(Destination::path), to);
            if !landed && walked.rows.is_some() && crate::position_rows::is_runner_rows_path(to) {
                warn!(
                    "Position rows for service {} were not kept at {}",
                    walked.label,
                    to.display()
                );
            }
        }
    }

    fn fill(&self, service: usize, walked: Walked) {
        if let Some(slot) = self.walks.get(service) {
            let _ = slot.set(walked);
        }
    }
}

/// One heard [`WalkEnded`] per service, and the senders the lane drops as
/// each walk ends.
pub(super) fn signals(count: usize) -> (Vec<oneshot::Sender<()>>, Vec<WalkEnded>) {
    (0..count).map(|_| oneshot::channel()).unzip()
}

/// The run-log line for a rows file the walk wrote and the scan cannot read;
/// the wording went through the copy pass.
/// The error keeps its path for the run log only: the blob carries a fixed
/// sentence (carrick#4344).
fn unreadable_rows(label: &str, error: &str) -> String {
    format!("Position rows for service {label} could not be read: {error}")
}

/// A heap cap as the run log states it.
fn cap_text(heap_cap_mb: Option<u64>) -> String {
    heap_cap_mb.map_or_else(|| "V8's default".to_string(), |mb| format!("{mb} MB"))
}

/// One walk as it ended, on its own thread.
pub(super) struct WalkDone {
    walked: Walked,
    /// Its sidecar died of memory.
    died: bool,
    /// The services its rows reach; none when it died.
    reaches: BTreeSet<usize>,
    secs: f64,
}

/// The run's walks: how each declared service is walked and where its rows
/// land, for [`service_workers::walks_and_analyses`] (carrick#3085).
pub(super) struct Lane {
    recipe: Option<SidecarRecipe>,
    repo_path: String,
    /// Every declared service, analysed or carried.
    services: Vec<Config>,
    /// Per declared service, the commit whose inputs its rows are a walk of,
    /// recorded beside them (a clean tree's, for an analysed service), or
    /// `None` when no commit vouches for them; a carried service's is the
    /// commit it is carried at, which kept rows must be a walk of to be used
    /// instead of walked (carrick#3027).
    at: Vec<Option<String>>,
    /// Per declared service, its walk's heap cap and reservation.
    memories: Vec<ServiceMemory>,
    run_cap_mb: Option<u64>,
    /// Per declared service, the sender its setup hears drop when its walk
    /// has ended for good.
    ended: Vec<Option<oneshot::Sender<()>>>,
    slots: Arc<Slots>,
    reaches_of: ReachesOf,
    place: Place,
    /// Per carried service, the service whose rows first reached it.
    reached_by: Vec<Option<usize>>,
    /// Per declared service, the rows fetched from its stored record this
    /// run, with the record [`crate::position_rows::kept_rows`] reads beside
    /// them (carrick#3086): tried after the laptop's kept rows.
    fetched: Vec<Option<PathBuf>>,
    /// Per declared service, what a pull request run's walk of it may take
    /// from main's stored rows ([`Subset`]).
    subsets: Vec<Option<Subset>>,
}

impl Lane {
    /// The walks of `services` (every declared one), each started with the
    /// heap cap of its entry in `memories` and filling its slot in `slots`.
    /// `ended` holds, by declared position, the sender each setup waits on.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn new(
        recipe: Option<SidecarRecipe>,
        repo_path: &str,
        services: &[Config],
        at: Vec<Option<String>>,
        memories: Vec<ServiceMemory>,
        run_cap_mb: Option<u64>,
        ended: Vec<Option<oneshot::Sender<()>>>,
        slots: Arc<Slots>,
        reaches_of: ReachesOf,
        place: Place,
        fetched: Vec<Option<PathBuf>>,
        subsets: Vec<Option<Subset>>,
    ) -> Self {
        Lane {
            fetched,
            subsets,
            recipe,
            repo_path: repo_path.to_string(),
            services: services.to_vec(),
            at,
            memories,
            run_cap_mb,
            ended,
            slots,
            reaches_of,
            place,
            reached_by: vec![None; services.len()],
        }
    }

    /// The declared service `service`'s name in the run log.
    pub(super) fn label(&self, service: usize) -> &str {
        self.services[service]
            .service_name
            .as_deref()
            .unwrap_or("(root)")
    }

    /// What the walk of `service` reserves, the first time.
    pub(super) fn reservation_mb(&self, service: usize) -> u64 {
        self.memories[service].reservation_mb
    }

    /// The memory `service`'s walk starts with: its own, or the run's cap
    /// when it is walked `again`.
    fn memory(&self, service: usize, again: bool) -> ServiceMemory {
        if again {
            ServiceMemory::at_run_cap(self.run_cap_mb)
        } else {
            self.memories[service]
        }
    }

    /// Start `service`'s walk on a thread of its own.
    pub(super) fn start_walk(
        &mut self,
        service: usize,
        again: bool,
    ) -> futures::future::BoxFuture<'static, WalkDone> {
        let memory = self.memory(service, again);
        info!(
            "Walk {} started: heap cap {}, reservation {} MB",
            self.label(service),
            cap_text(memory.heap_cap_mb),
            memory.reservation_mb
        );
        let recipe = self
            .recipe
            .clone()
            .map(|recipe| recipe.with_heap_cap_mb(memory.heap_cap_mb));
        let (repo_path, config) = (self.repo_path.clone(), self.services[service].clone());
        let (at, place) = (self.at[service].clone(), Arc::clone(&self.place));
        let subset = self.subsets.get(service).cloned().flatten();
        let reaches_of = Arc::clone(&self.reaches_of);
        Box::pin(service_workers::on_a_thread(
            format!("carrick-walk-{}", service + 1),
            move |_| {
                let label = config.service_name.as_deref().unwrap_or("(root)");
                let span = tracing::info_span!("service", name = %label);
                let _entered = span.enter();
                let started = Instant::now();
                let deaths = MemoryDeathNote::default();
                let recipe = recipe.map(|recipe| recipe.noting_memory_deaths(&deaths));
                let mut walked = walk(
                    recipe.as_ref(),
                    &repo_path,
                    &config,
                    at.as_deref(),
                    &place,
                    subset.as_ref(),
                );
                let died = deaths.take().is_some();
                let reaches = if died || walked.rows.is_none() {
                    BTreeSet::new()
                } else {
                    let index = walked.read();
                    reaches_of(service, &index)
                };
                WalkDone {
                    walked,
                    died,
                    reaches,
                    secs: started.elapsed().as_secs_f64(),
                }
            },
        ))
    }

    /// `service`'s walk ended with `done`: walked again once at the run's
    /// cap when it died of memory below it, otherwise in its slot, its setup
    /// told.
    pub(super) fn walk_ended(
        &mut self,
        service: usize,
        again: bool,
        mut done: WalkDone,
    ) -> WalkEnd {
        let label = self.label(service).to_string();
        info!(
            "Walk {label} ended: {:.1} s, peak {}",
            done.secs,
            done.walked
                .peak_mb
                .map_or_else(|| "unknown".to_string(), |mb| format!("{mb} MB"))
        );
        let walked_at = self.memory(service, again).heap_cap_mb;
        if done.died && !again && walked_at != self.run_cap_mb {
            let alone = ServiceMemory::at_run_cap(self.run_cap_mb);
            info!(
                "Walk {label} died of memory at a heap cap of {}; walking it again alone at {}",
                cap_text(walked_at),
                cap_text(alone.heap_cap_mb)
            );
            return WalkEnd::Again {
                reservation_mb: alone.reservation_mb,
            };
        }
        if done.died {
            // At the run's cap already, or walked again once: its rows are
            // lost, and the log says so (carrick#3283).
            info!(
                "Walk {label} died of memory at a heap cap of {}; its rows are lost",
                cap_text(walked_at)
            );
            // The walk's `Err` branch called it a failure; the death is
            // what the boundary says (carrick#4247).
            done.walked.lost = Some(WalkLoss::Memory {
                heap_cap_mb: walked_at,
            });
        }
        if let Some(by) = self.reached_by[service] {
            info!(
                "Walked carried service {label} for {} in {:.1} s",
                self.label(by),
                done.secs
            );
        }
        self.slots.fill(service, done.walked);
        // Its setup hears this and is planned.
        drop(self.ended.get_mut(service).and_then(Option::take));
        WalkEnd::Walked {
            reaches: done.reaches,
        }
    }

    /// The carried `service`, first reached by the rows of `by`: filled with
    /// the rows an earlier pass kept when they are exactly what a walk would
    /// write now (carrick#3027), walked otherwise.
    pub(super) fn reached(&mut self, service: usize, by: usize) -> Reached {
        self.reached_by[service] = Some(by);
        let label = self.label(service).to_string();
        if let Some(commit) = &self.at[service] {
            let fetched = self.fetched.get(service).and_then(Option::as_deref);
            match reuse(&self.repo_path, &self.services[service], commit, fetched) {
                Ok(mut walked) => {
                    if walked.fetched {
                        debug!("Position rows for service {label} reused from its stored record");
                    } else {
                        debug!("Position rows for service {label} reused from the last pass");
                    }
                    let index = walked.read();
                    let reaches = (self.reaches_of)(service, &index);
                    self.slots.fill(service, walked);
                    return Reached::Filled { reaches };
                }
                Err(miss) => debug!("Position rows for service {label} not reused: {miss:?}"),
            }
        }
        if let Some(walking) = self.slots.walking.get(service) {
            walking.store(true, Ordering::SeqCst);
        }
        Reached::Walk {
            reservation_mb: self.memories[service].reservation_mb,
        }
    }
}

/// The files a walk of `service` sends, sorted, each under `scan_root`.
///
/// Quiet: the scan's own file walk says which symbolic links an untrusted
/// tree left out, once (carrick#3283); this one reads the same files again.
fn service_files(repo_path: &str, service: &Config, scan_root: &std::path::Path) -> Vec<PathBuf> {
    let mut files: Vec<PathBuf> = crate::file_finder::walk_service_quietly(
        repo_path,
        service,
        &super::service_ignore_patterns(service),
    )
    .files
    .iter()
    .map(|file| scan_root.join(file.strip_prefix(repo_path).unwrap_or(file)))
    .collect();
    files.sort();
    files
}

/// The rows an earlier pass kept for `service`, carried at `commit`, as a
/// [`Walked`], when they are exactly what a walk would write now
/// ([`crate::position_rows::kept_rows`]); otherwise why not. Nothing is
/// spawned: a service this returns for is not walked (carrick#3027).
///
/// The laptop's kept rows are tried first, then `fetched`, the rows of the
/// service's stored record fetched this run (carrick#3086), through the same
/// check. With both missing, the miss is the last one tried.
pub(super) fn reuse(
    repo_path: &str,
    service: &Config,
    commit: &str,
    fetched: Option<&Path>,
) -> Result<Walked, crate::position_rows::Miss> {
    let canonical = super::canonical_repo_path(repo_path);
    let scan_root = PathBuf::from(&canonical);
    let label = service
        .service_name
        .as_deref()
        .unwrap_or("(root)")
        .to_string();
    let kept = crate::position_rows::kept_path(
        &super::get_repository_name(&canonical),
        service.service_name.as_deref(),
    );
    // On a laptop the fetch writes beside the kept rows: one file, tried once.
    let kept_is_fetched = fetched.is_some() && kept.as_deref() == fetched;
    let fetched = fetched.filter(|_| !kept_is_fetched);
    let candidates: Vec<(PathBuf, bool)> = kept
        .into_iter()
        .map(|kept| (kept, kept_is_fetched))
        .chain(fetched.map(|fetched| (fetched.to_path_buf(), true)))
        .collect();
    let mut miss = crate::position_rows::Miss::NotKept;
    let mut files = None;
    for (rows, fetched) in candidates {
        let files = files.get_or_insert_with(|| service_files(repo_path, service, &scan_root));
        match crate::position_rows::kept_rows(&rows, commit, &scan_root, files) {
            Ok(()) => {
                return Ok(Walked {
                    rows: Some(Destination::kept(rows)),
                    lands_at: None,
                    service: service.service_name.clone(),
                    scan_root,
                    label,
                    peak_mb: None,
                    asked: true,
                    lost: None,
                    fetched,
                });
            }
            Err(error) => miss = error,
        }
    }
    Err(miss)
}

/// Walk one service's per-position compiler rows: written where `place`
/// says (under the run's temp dir, to land beside its blob with a local
/// store once the run keeps it, [`Slots::land`]), named by the stem the blob
/// will carry. The files are the ones
/// discovery walks; every path is sent under the repo's canonical root, as
/// the service's sidecar root is.
///
/// A run with no sidecar, or a walk that failed, keeps no rows. A walk that
/// fails says so in the run log, and nothing else.
fn walk(
    recipe: Option<&SidecarRecipe>,
    repo_path: &str,
    service: &Config,
    at: Option<&str>,
    place: &Place,
    subset: Option<&Subset>,
) -> Walked {
    let canonical = super::canonical_repo_path(repo_path);
    let scan_root = PathBuf::from(&canonical);
    let label = service
        .service_name
        .as_deref()
        .unwrap_or("(root)")
        .to_string();
    let no_rows = |scan_root: PathBuf,
                   label: String,
                   lands_at: Option<PathBuf>,
                   lost: Option<WalkLoss>| Walked {
        rows: None,
        lands_at,
        service: service.service_name.clone(),
        scan_root,
        label,
        peak_mb: None,
        asked: lost.is_some(),
        lost,
        fetched: false,
    };
    let Some(recipe) = recipe else {
        return no_rows(scan_root, label, None, None);
    };
    let out = place(
        &super::get_repository_name(&canonical),
        service.service_name.as_deref(),
    );
    let files = service_files(repo_path, service, &scan_root);
    let service_root = super::service_sidecar_root(repo_path, service);
    let spliced = subset.and_then(|subset| {
        subset_walk(
            recipe,
            &canonical,
            service,
            &service_root,
            &files,
            subset,
            out.path(),
            &label,
        )
        .map_err(|kind| info!("{}", whole_line(&label, kind)))
        .ok()
    });
    let walk = crate::position_rows::ServiceWalk {
        service_root: &service_root,
        tsconfig: service.tsconfig.as_deref(),
        scan_root: &scan_root,
        files: &files,
        program_files: None,
        out: out.path(),
        service: &label,
    };
    // A walk that ran on another compiler than the package names leaves no
    // record: the rows serve this run and no other (carrick#3245).
    let mut stamp_disagrees = false;
    let peak_mb = match spliced.map(Ok).unwrap_or_else(|| {
        crate::position_rows::record_service_rows(recipe, &walk).map(|(counts, peak)| {
            stamp_disagrees = counts.stamp_disagrees;
            peak
        })
    }) {
        Ok(peak_mb) => peak_mb,
        Err(error) => {
            // The message keeps its path for the run log only: the blob
            // carries a fixed sentence (carrick#4247).
            warn!("Position rows for service {label} were not written: {error}");
            let lost = if error.compiler_stopped {
                WalkLoss::CompilerStopped
            } else {
                WalkLoss::Failed
            };
            return no_rows(
                scan_root,
                label,
                out.lands_at().map(Path::to_path_buf),
                Some(lost),
            );
        }
    };
    crate::position_rows::record_walked_at_unless(out.path(), at, stamp_disagrees);
    Walked {
        lands_at: out.lands_at().map(Path::to_path_buf),
        rows: Some(out),
        service: service.service_name.clone(),
        scan_root,
        label,
        peak_mb,
        asked: true,
        lost: None,
        fetched: false,
    }
}

/// Walk only the files of `service` a pull request's change reaches, and
/// write `out` as a whole walk would: the rows of every other file are main's
/// stored ones (walk P4). The files walked are the changed ones and every file
/// that imports one through any number of imports
/// ([`crate::change_scope::reverse_closure`]), plus every file main's rows do
/// not hold or whose bytes hash otherwise than they say
/// ([`crate::position_rows::files_to_rewalk`]). The program is built from
/// every file of the service, so a global an unsent file declares is read.
///
/// `Ok(peak)` once `out` holds the rows. `Err(kind)` when any step cannot be
/// proven (rows of another build or commit, a deleted file, a failed walk or
/// splice): the caller walks the whole service, as it always did, and says
/// `kind` ([`whole_line`]).
#[allow(clippy::too_many_arguments)]
fn subset_walk(
    recipe: &SidecarRecipe,
    canonical: &str,
    service: &Config,
    service_root: &Path,
    files: &[PathBuf],
    subset: &Subset,
    out: &Path,
    label: &str,
) -> Result<Option<u64>, WholeKind> {
    let scan_root = Path::new(canonical);
    let reads = crate::change_scope::ClosureReads::default();
    let closure = crate::change_scope::reverse_closure(canonical, service, &reads, &subset.seeds);
    // A file that adds globals (a script, `declare global`, `declare module`)
    // moves the types of files that do not import it, and those sit outside
    // the closure with unchanged bytes: whole walk.
    if let Some(file) = closure.global_declaration() {
        debug!(
            "Position rows for service {label} not spliced: global_declaration_in_closure ({})",
            file.display()
        );
        return Err(WholeKind::GlobalDeclarationInClosure);
    }
    // The service's own files the closure holds, as the walk names them.
    let in_closure: BTreeSet<PathBuf> = files
        .iter()
        .filter(|file| {
            closure
                .files
                .contains(&file.canonicalize().unwrap_or_else(|_| (*file).clone()))
        })
        .cloned()
        .collect();
    let rewalk = match crate::position_rows::files_to_rewalk(
        &subset.stored_rows,
        &subset.stored_commit,
        scan_root,
        files,
        &in_closure,
    ) {
        Ok(rewalk) => rewalk,
        Err(miss) => {
            debug!("Position rows for service {label} not spliced: {miss:?}");
            return Err(WholeKind::of_miss(&miss));
        }
    };
    if rewalk.len() == files.len() {
        return Err(WholeKind::EveryFileInClosure);
    }
    let fresh = crate::position_rows::subset_path(out);
    let mut peak_mb = None;
    if !rewalk.is_empty() {
        let walk = crate::position_rows::ServiceWalk {
            service_root,
            tsconfig: service.tsconfig.as_deref(),
            scan_root,
            files: &rewalk,
            program_files: Some(files),
            out: &fresh,
            service: label,
        };
        match crate::position_rows::record_service_rows(recipe, &walk) {
            Ok((counts, _)) if counts.stamp_disagrees => {
                // The whole walk follows and states the same, and records nothing.
                let _ = std::fs::remove_file(&fresh);
                return Err(WholeKind::PartialWalkFailed);
            }
            Ok((_, peak)) => peak_mb = peak,
            Err(error) => {
                warn!(
                    "Position rows for service {label} were not written by a partial walk: {error}"
                );
                let _ = std::fs::remove_file(&fresh);
                return Err(WholeKind::PartialWalkFailed);
            }
        }
    }
    let spliced = crate::position_rows::splice_rows(
        &subset.stored_rows,
        (!rewalk.is_empty()).then_some(fresh.as_path()),
        scan_root,
        files,
        &rewalk,
        out,
    );
    let _ = std::fs::remove_file(&fresh);
    if let Err(error) = spliced {
        warn!("Position rows for service {label} were not spliced: {error}");
        return Err(WholeKind::SpliceFailed);
    }
    info!(
        "Walk {label} partial: {} of {} files walked ({} in the import closure of the change, \
         {} with an import the scan cannot place), the rest from main's stored rows",
        rewalk.len(),
        files.len(),
        in_closure.len(),
        closure.unresolved.len()
    );
    Ok(peak_mb)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;
    use std::time::{Duration, SystemTime, UNIX_EPOCH};

    use crate::services::type_sidecar::TypeSidecar;

    /// Rows written into `store`, as a scan with a local store writes them.
    /// The run's temporary rows are under `store` too: tests that share the
    /// OS temp dir share its per-process folder, and one test's rows file
    /// vanishes under another's read (carrick#4344).
    fn into(store: &Path) -> Place {
        let store = store.to_path_buf();
        Arc::new(move |repo, service| {
            crate::position_rows::destination_from(Some(&store), &store, repo, service)
        })
    }

    /// With no sidecar to walk in there are no rows, and every lookup is a
    /// hole.
    #[test]
    fn a_walk_without_a_sidecar_keeps_no_rows() {
        let repo = tempfile::tempdir().unwrap();
        let store = tempfile::tempdir().unwrap();
        let walked = walk(
            None,
            &repo.path().to_string_lossy(),
            &Config::default(),
            None,
            &into(store.path()),
            None,
        );
        assert!(walked.rows.is_none());
        assert_eq!(walked.index().file_count(), 0);
        // No walk was asked, so the boundary says nothing (carrick#4247).
        assert!(!walked.asked);
        assert_eq!(walked.rows_lost(), None);
    }

    /// carrick#4256: a walk that was asked and wrote no rows, whether it
    /// failed or died of memory, gives an index whose every file is
    /// `walk_lost`; a walk never asked still gives `rows_missing`.
    #[test]
    fn a_lost_walk_s_index_says_walk_lost() {
        let walked = |asked: bool, lost: Option<WalkLoss>| Walked {
            rows: None,
            lands_at: None,
            service: None,
            scan_root: PathBuf::from("/repo"),
            label: "client".to_string(),
            peak_mb: None,
            asked,
            lost,
            fetched: false,
        };
        let file = Path::new("/repo/src/a.ts");
        for lost in [
            WalkLoss::Failed,
            WalkLoss::Memory {
                heap_cap_mb: Some(4096),
            },
        ] {
            assert_eq!(
                walked(true, Some(lost)).index().file_hole(file),
                Some(crate::request_summary::HoleReason::WalkLost),
                "{lost:?}"
            );
        }
        assert_eq!(
            walked(false, None).index().file_hole(file),
            Some(crate::request_summary::HoleReason::RowsMissing)
        );
        // A walk the compiler stopped twice on says so at every file, and
        // the boundary names the stop.
        let stopped = walked(true, Some(WalkLoss::CompilerStopped));
        assert_eq!(
            stopped.index().file_hole(file),
            Some(crate::request_summary::HoleReason::CompilerStopped)
        );
        assert_eq!(
            stopped.rows_lost(),
            Some(Counted::new(
                1,
                vec!["the compiler stopped twice during the walk".to_string()]
            ))
        );
    }

    /// A gzip rows file at `path` whose header says version `v`, with no files.
    fn rows_of_version(path: &Path, v: u32) {
        let header =
            format!("{{\"v\":{v},\"typescript\":\"6.0.2\",\"service\":\"client\",\"files\":0}}\n");
        let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
        std::io::Write::write_all(&mut gz, header.as_bytes()).unwrap();
        std::fs::write(path, gz.finish().unwrap()).unwrap();
    }

    fn walked_over(rows: &Path) -> Walked {
        Walked {
            rows: Some(Destination::kept(rows.to_path_buf())),
            lands_at: None,
            service: None,
            scan_root: PathBuf::from("/repo"),
            label: "client".to_string(),
            peak_mb: Some(13),
            asked: true,
            lost: None,
            fetched: false,
        }
    }

    /// carrick#4344: a walk that wrote a rows file the scan cannot read is
    /// lost, as one that wrote none is: its index says `walk_lost`, it keeps
    /// no rows, and the boundary names it. Its peak is kept, the walk ran.
    #[test]
    fn a_walk_whose_rows_cannot_be_read_is_lost() {
        let dir = tempfile::tempdir().unwrap();
        let file = Path::new("/repo/src/a.ts");
        let path = dir.path().join("rows.jsonl.gz");

        rows_of_version(&path, 3);
        let mut walked = walked_over(&path);
        let index = walked.read();
        assert_eq!(
            index.file_hole(file),
            Some(crate::request_summary::HoleReason::WalkLost)
        );
        assert!(walked.rows.is_none());
        assert_eq!(
            walked.rows_lost(),
            Some(Counted::new(1, vec!["the compiler walk failed".into()]))
        );
        assert_eq!(
            walked.index().file_hole(file),
            Some(crate::request_summary::HoleReason::WalkLost)
        );
        assert_eq!(walked.peak_mb(), Some(13));

        // Control: a readable file with no rows for the file is a hole of
        // its own kind, and the walk is not lost.
        rows_of_version(&path, crate::position_rows::FORMAT_VERSION);
        let mut walked = walked_over(&path);
        let index = walked.read();
        assert!(walked.rows.is_some());
        assert_eq!(walked.rows_lost(), Some(Counted::new(0, vec![])));
        assert_eq!(
            index.file_hole(file),
            Some(crate::request_summary::HoleReason::RowsMissing)
        );
    }

    /// carrick#4344: a file that read once at the fill and no longer reads
    /// gives `walk_lost`, not `rows_missing`.
    #[test]
    fn a_rows_file_that_stops_reading_after_the_fill_reads_walk_lost() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("rows.jsonl.gz");
        rows_of_version(&path, 3);
        let walked = walked_over(&path);
        assert_eq!(
            walked.index().file_hole(Path::new("/repo/src/a.ts")),
            Some(crate::request_summary::HoleReason::WalkLost)
        );
    }

    fn node_missing() -> bool {
        std::process::Command::new("node")
            .arg("--version")
            .output()
            .is_err()
    }

    fn now_ms() -> u128 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_millis()
    }

    /// A stand-in walk sidecar. It answers `init`, notes each `position_rows`
    /// request as `start <service> <heap cap or none> <ms>` in `walks`, does
    /// what `behaviour` says (it may die), then after the service's delay in
    /// `delays` writes the rows file, notes `end <service> <ms>` and answers.
    ///
    /// The rows file is a gzip file with a current-version header and no
    /// files. A service listed in `unreadable` (a JS array) gets a version-3
    /// header instead, which the scan cannot read (carrick#4344).
    fn stand_in(dir: &Path, delays: &str, unreadable: &str, behaviour: &str) -> PathBuf {
        let script = dir.join("stand-in.cjs");
        std::fs::write(
            &script,
            format!(
                r#"
const fs = require('fs');
const path = require('path');
const readline = require('readline');
const walks = path.join(__dirname, 'walks');
const flag = process.execArgv.find((arg) => arg.startsWith('--max-old-space-size='));
const heap = flag ? flag.split('=')[1] : 'none';
const delays = {delays};
const unreadable = {unreadable};
const version = {version};
const write = (frame) => process.stdout.write(JSON.stringify(frame) + '\n');
readline.createInterface({{ input: process.stdin, terminal: false }}).on('line', (line) => {{
  const request = JSON.parse(line);
  if (request.action === 'shutdown') process.exit(0);
  if (request.action === 'init') return write({{ request_id: request.request_id, status: 'ready' }});
  if (request.action !== 'position_rows') return;
  fs.appendFileSync(walks, `start ${{request.service}} ${{heap}} ${{Date.now()}}\n`);
  {behaviour}
  setTimeout(() => {{
    fs.mkdirSync(path.dirname(request.out_path), {{ recursive: true }});
    const v = unreadable.includes(request.service) ? 3 : version;
    const header = JSON.stringify({{ v, typescript: 'stand-in', service: request.service, files: 0 }});
    fs.writeFileSync(request.out_path, require('zlib').gzipSync(header + '\n'));
    fs.appendFileSync(walks, `end ${{request.service}} ${{Date.now()}}\n`);
    write({{
      request_id: request.request_id,
      status: 'success',
      result: {{ files: 1, rows: 1, resolved: 0, any: 0, error_type: 0, impl: 0, jsx: 0, bytes: 4, load_ms: 0, walk_ms: 0 }},
    }});
  }}, delays[request.service] ?? 0);
}});
"#
            ,
                version = crate::position_rows::FORMAT_VERSION,
            ),
        )
        .unwrap();
        script
    }

    fn recipe_of(script: &Path) -> SidecarRecipe {
        let sidecar = TypeSidecar::spawn(script).expect("spawn the stand-in");
        let recipe = sidecar.recipe();
        drop(sidecar);
        recipe
    }

    /// A stand-in that writes a line of rows for each file it is sent, a hash
    /// of its bytes and one row naming the request that walked it, and notes
    /// each request's files and program files as `sent <n> <json>` in `walks`.
    fn stand_in_with_rows(dir: &Path) -> PathBuf {
        let script = dir.join("stand-in-rows.cjs");
        std::fs::write(
            &script,
            r#"
const fs = require('fs');
const path = require('path');
const crypto = require('crypto');
const readline = require('readline');
const walks = path.join(__dirname, 'walks');
const counter = path.join(__dirname, 'counter');
const write = (frame) => process.stdout.write(JSON.stringify(frame) + '\n');
readline.createInterface({ input: process.stdin, terminal: false }).on('line', (line) => {
  const request = JSON.parse(line);
  if (request.action === 'shutdown') process.exit(0);
  if (request.action === 'init') return write({ request_id: request.request_id, status: 'ready' });
  if (request.action !== 'position_rows') return;
  const n = (fs.existsSync(counter) ? Number(fs.readFileSync(counter, 'utf8')) : 0) + 1;
  fs.writeFileSync(counter, String(n));
  const rel = (file) => path.relative(request.scan_root, file).split(path.sep).join('/');
  fs.appendFileSync(walks, `sent ${n} ${JSON.stringify({
    files: request.files.map(rel),
    program: request.program_files ? request.program_files.map(rel) : null,
  })}\n`);
  const lines = request.files.map((file) => JSON.stringify({
    f: rel(file),
    h: crypto.createHash('sha256').update(fs.readFileSync(file)).digest('hex'),
    r: [['ident', 0, 1, `walk${n}`, null, null, null, null, 0]],
  }));
  const header = JSON.stringify({ v: VERSION, typescript: 'stand-in', service: request.service, files: lines.length });
  fs.mkdirSync(path.dirname(request.out_path), { recursive: true });
  fs.writeFileSync(request.out_path, require('zlib').gzipSync(header + '\n' + lines.join('\n') + '\n'));
  write({
    request_id: request.request_id,
    status: 'success',
    result: { files: lines.length, rows: lines.length, resolved: 0, any: 0, error_type: 0, impl: 0, jsx: 0, bytes: 4, load_ms: 0, walk_ms: 0 },
  });
});
"#
            .replace("VERSION", &crate::position_rows::FORMAT_VERSION.to_string()),
        )
        .unwrap();
        script
    }

    /// A service of seven files: `hub.ts` exports a type and a function;
    /// `a.ts` imports it directly, `b.ts` imports `a.ts` only, `barrel.ts`
    /// re-exports it and `c.ts` imports the barrel, `e.ts` imports only its
    /// type, and `d.ts` imports nothing of the chain.
    fn hub_repo(root: &Path) -> String {
        let repo = root.join("repo");
        std::fs::create_dir_all(&repo).unwrap();
        for (file, text) in [
            (
                "hub.ts",
                "export type Hub = { id: string };\nexport function hub(): Hub { return { id: 'a' }; }\n",
            ),
            (
                "a.ts",
                "import { hub } from './hub';\nexport const a = hub();\n",
            ),
            ("b.ts", "import { a } from './a';\nexport const b = a;\n"),
            ("barrel.ts", "export * from './hub';\n"),
            (
                "c.ts",
                "import { hub } from './barrel';\nexport const c = hub();\n",
            ),
            ("d.ts", "export const d = 1;\n"),
            (
                "e.ts",
                "import type { Hub } from './hub';\nexport type E = Hub;\n",
            ),
        ] {
            std::fs::write(repo.join(file), text).unwrap();
        }
        repo.to_string_lossy().into_owned()
    }

    const STORED_AT: &str = "stored-commit";

    /// The rows of a whole walk of `repo` by `recipe`, kept as main's stored
    /// rows with their record, in `dir`.
    fn stored_rows_of(recipe: &SidecarRecipe, repo: &str, dir: &Path, store: &Path) -> PathBuf {
        let whole = walk(
            Some(recipe),
            repo,
            &Config::default(),
            Some(STORED_AT),
            &into(store),
            None,
        );
        let stored = dir.join("stored.position-rows.jsonl.gz");
        std::fs::copy(whole.rows_path().unwrap(), &stored).unwrap();
        crate::position_rows::record_walked_at(&stored, Some(STORED_AT));
        stored
    }

    /// What each request after the first was sent, as `(files, program)`.
    fn sent_after_the_first(dir: &Path) -> Vec<(Vec<String>, Option<Vec<String>>)> {
        walks(dir)
            .iter()
            .filter(|line| line[0] == "sent" && line[1] != "1")
            .map(|line| {
                let sent: serde_json::Value = serde_json::from_str(&line[2..].join(" ")).unwrap();
                let names = |value: &serde_json::Value| -> Vec<String> {
                    value
                        .as_array()
                        .unwrap()
                        .iter()
                        .map(|name| name.as_str().unwrap().to_string())
                        .collect()
                };
                (
                    names(&sent["files"]),
                    sent["program"].is_array().then(|| names(&sent["program"])),
                )
            })
            .collect()
    }

    fn rows_by_file(walked: &Walked) -> Vec<(String, Option<String>, String)> {
        crate::position_rows::read_rows_file(walked.rows.as_ref().unwrap().path())
            .unwrap()
            .files
            .into_iter()
            .map(|file| {
                let symbol = file.r[0].symbol().unwrap().to_string();
                (file.f, file.h, symbol)
            })
            .collect()
    }

    const HUB_NAMES: [&str; 7] = [
        "a.ts",
        "b.ts",
        "barrel.ts",
        "c.ts",
        "d.ts",
        "e.ts",
        "hub.ts",
    ];

    /// Walk P4: a change to the hub walks the hub and every file that imports
    /// it through any number of imports, builds the program from every file,
    /// and lands one rows file that holds every file: the walked files' rows
    /// are this walk's, the others' main's.
    #[test]
    fn a_partial_walk_is_sent_the_reverse_closure_and_lands_every_file() {
        if node_missing() {
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let repo = hub_repo(dir.path());
        let recipe = recipe_of(&stand_in_with_rows(dir.path()));
        let store = tempfile::tempdir().unwrap();
        let stored = stored_rows_of(&recipe, &repo, dir.path(), store.path());
        // A line inserted above the hub's declarations.
        std::fs::write(
            Path::new(&repo).join("hub.ts"),
            "// moved\nexport type Hub = { id: string };\nexport function hub(): Hub { return { id: 'a' }; }\n",
        )
        .unwrap();
        let subset = Subset {
            stored_rows: stored,
            stored_commit: STORED_AT.to_string(),
            seeds: [std::fs::canonicalize(&repo).unwrap().join("hub.ts")].into(),
        };
        let walked = walk(
            Some(&recipe),
            &repo,
            &Config::default(),
            Some("head-commit"),
            &into(store.path()),
            Some(&subset),
        );
        let sent = sent_after_the_first(dir.path());
        assert_eq!(sent.len(), 1, "{sent:?}");
        assert_eq!(
            sent[0].0,
            ["a.ts", "b.ts", "barrel.ts", "c.ts", "e.ts", "hub.ts"],
            "the stand-in is sent exactly the closure"
        );
        assert_eq!(
            sent[0].1.as_deref().unwrap(),
            HUB_NAMES,
            "the program is every file"
        );
        let rows = rows_by_file(&walked);
        assert_eq!(
            rows.iter()
                .map(|(file, _, _)| file.as_str())
                .collect::<Vec<_>>(),
            HUB_NAMES
        );
        for (file, hash, symbol) in &rows {
            let walked_now = file != "d.ts";
            assert_eq!(symbol, if walked_now { "walk2" } else { "walk1" }, "{file}");
            let bytes = std::fs::read(Path::new(&repo).join(file)).unwrap();
            assert_eq!(
                hash.as_deref(),
                Some(crate::position_rows::content_hash(&bytes).as_str())
            );
        }
        assert!(walked.rows_path().is_some());
        assert!(walked.asked && walked.lost.is_none());
    }

    /// Walk P4: whenever main's rows cannot be proven to stand in, the whole
    /// service is walked: nothing stored, rows of another build or commit, a
    /// deleted file.
    #[test]
    fn a_partial_walk_falls_back_to_the_whole_service() {
        if node_missing() {
            return;
        }
        for case in [
            "no_stored_rows",
            "another_build",
            "another_commit",
            "a_deleted_file",
        ] {
            let dir = tempfile::tempdir().unwrap();
            let repo = hub_repo(dir.path());
            let recipe = recipe_of(&stand_in_with_rows(dir.path()));
            let store = tempfile::tempdir().unwrap();
            let stored = stored_rows_of(&recipe, &repo, dir.path(), store.path());
            let mut subset = Subset {
                stored_rows: stored.clone(),
                stored_commit: STORED_AT.to_string(),
                seeds: [std::fs::canonicalize(&repo).unwrap().join("hub.ts")].into(),
            };
            match case {
                "no_stored_rows" => std::fs::remove_file(&stored).unwrap(),
                "another_build" => std::fs::write(
                    crate::position_rows::walked_at_path(&stored),
                    format!("0.0.0 another-build\n{STORED_AT}\n"),
                )
                .unwrap(),
                "another_commit" => subset.stored_commit = "another-commit".to_string(),
                _ => std::fs::remove_file(Path::new(&repo).join("d.ts")).unwrap(),
            }
            let walked = walk(
                Some(&recipe),
                &repo,
                &Config::default(),
                Some("head-commit"),
                &into(store.path()),
                Some(&subset),
            );
            let sent = sent_after_the_first(dir.path());
            assert_eq!(sent.len(), 1, "{case}: {sent:?}");
            let whole = if case == "a_deleted_file" { 6 } else { 7 };
            assert_eq!(sent[0].0.len(), whole, "{case}: {sent:?}");
            assert_eq!(
                sent[0].1, None,
                "{case}: a whole walk sends no program files"
            );
            assert!(
                rows_by_file(&walked)
                    .iter()
                    .all(|(_, _, symbol)| symbol == "walk2"),
                "{case}"
            );
        }
    }

    /// Walk P4: an unchanged file in the closure that adds globals (or is a
    /// script) can move the types of a file outside the closure, whose bytes
    /// hash unchanged: the whole service is walked.
    #[test]
    fn a_global_declared_in_the_closure_walks_the_whole_service() {
        if node_missing() {
            return;
        }
        let models = "export interface User { id: string }\n";
        for (case, global) in [
            (
                "declare_global",
                "import type { User } from '../models';\ndeclare global { interface Ctx { user: User } }\n",
            ),
            (
                "declare_module",
                "import type { User } from '../models';\ndeclare module 'x' { interface Ctx { user: User } }\n",
            ),
            (
                "script",
                "interface Ctx { user: import('../models').User }\n",
            ),
            (
                "reference_script",
                "/// <reference path=\"../models.ts\" />\ninterface Ctx { id: string }\n",
            ),
        ] {
            let dir = tempfile::tempdir().unwrap();
            let repo = dir.path().join("repo");
            std::fs::create_dir_all(repo.join("types")).unwrap();
            std::fs::write(repo.join("models.ts"), models).unwrap();
            std::fs::write(repo.join("types/global.d.ts"), global).unwrap();
            std::fs::write(repo.join("handler.ts"), "export const h = (c: Ctx) => c;\n").unwrap();
            let repo = repo.to_string_lossy().into_owned();
            let recipe = recipe_of(&stand_in_with_rows(dir.path()));
            let store = tempfile::tempdir().unwrap();
            let stored = stored_rows_of(&recipe, &repo, dir.path(), store.path());
            std::fs::write(
                Path::new(&repo).join("models.ts"),
                format!("// moved\n{models}"),
            )
            .unwrap();
            let subset = Subset {
                stored_rows: stored,
                stored_commit: STORED_AT.to_string(),
                seeds: [std::fs::canonicalize(&repo).unwrap().join("models.ts")].into(),
            };
            walk(
                Some(&recipe),
                &repo,
                &Config::default(),
                Some("head-commit"),
                &into(store.path()),
                Some(&subset),
            );
            let sent = sent_after_the_first(dir.path());
            assert_eq!(sent.len(), 1, "{case}: {sent:?}");
            assert_eq!(sent[0].0.len(), 3, "{case}: the whole service: {sent:?}");
            assert_eq!(sent[0].1, None, "{case}: a whole walk sends no program");
        }
    }

    /// Walk P4: a file whose bytes no longer hash as its stored rows say is
    /// walked even when no change names it.
    #[test]
    fn a_file_edited_off_the_change_list_is_walked_too() {
        if node_missing() {
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let repo = hub_repo(dir.path());
        let recipe = recipe_of(&stand_in_with_rows(dir.path()));
        let store = tempfile::tempdir().unwrap();
        let stored = stored_rows_of(&recipe, &repo, dir.path(), store.path());
        std::fs::write(Path::new(&repo).join("d.ts"), "export const d = 2;\n").unwrap();
        let subset = Subset {
            stored_rows: stored,
            stored_commit: STORED_AT.to_string(),
            seeds: BTreeSet::new(),
        };
        walk(
            Some(&recipe),
            &repo,
            &Config::default(),
            None,
            &into(store.path()),
            Some(&subset),
        );
        let sent = sent_after_the_first(dir.path());
        assert_eq!(sent[0].0, ["d.ts"], "{sent:?}");
    }

    /// A repo with one source file and `names` as its services.
    fn repo_of(root: &Path, names: &[&str]) -> (String, Vec<Config>) {
        let repo = root.join("repo");
        std::fs::create_dir_all(&repo).unwrap();
        std::fs::write(repo.join("a.ts"), "export const a = 1;\n").unwrap();
        let services = names
            .iter()
            .map(|name| Config {
                service_name: Some(name.to_string()),
                ..Config::default()
            })
            .collect();
        (repo.to_string_lossy().into_owned(), services)
    }

    /// The `walks` lines, split on spaces.
    fn walks(dir: &Path) -> Vec<Vec<String>> {
        std::fs::read_to_string(dir.join("walks"))
            .unwrap_or_default()
            .lines()
            .map(|line| line.split(' ').map(str::to_string).collect())
            .collect()
    }

    fn noted(walks: &[Vec<String>], what: &str, service: &str) -> Vec<Vec<String>> {
        walks
            .iter()
            .filter(|walk| walk[0] == what && walk[1] == service)
            .cloned()
            .collect()
    }

    /// When each service's [`WalkEnded`] was heard, in ms since the epoch.
    fn heard_at(walked: Vec<WalkEnded>) -> Vec<tokio::task::JoinHandle<u128>> {
        walked
            .into_iter()
            .map(|ended| {
                tokio::spawn(async move {
                    let _ = ended.await;
                    now_ms()
                })
            })
            .collect()
    }

    /// A pass of walks alone, through the admission the scan uses.
    struct WalksOnly(Lane);

    impl service_workers::WalkedPass for WalksOnly {
        type Walk = WalkDone;
        type Analysed = ();

        fn start_walk(
            &mut self,
            service: usize,
            again: bool,
        ) -> futures::future::BoxFuture<'static, WalkDone> {
            self.0.start_walk(service, again)
        }

        fn walk_ended(&mut self, service: usize, again: bool, walk: WalkDone) -> WalkEnd {
            self.0.walk_ended(service, again, walk)
        }

        fn reached(&mut self, service: usize, by: usize) -> Reached {
            self.0.reached(service, by)
        }

        fn start_analysis(
            &mut self,
            _: usize,
            _: &BTreeSet<usize>,
        ) -> futures::future::BoxFuture<'static, ()> {
            unreachable!("a pass of walks alone has no analysis")
        }
    }

    /// Walk `services` two at a time with no stored peaks under a run cap of
    /// 12 GB, rows into `store`; each one's slot once the pass has ended.
    async fn walk_two_at_a_time(
        script: &Path,
        repo: &str,
        services: &[Config],
        ends: Vec<oneshot::Sender<()>>,
        store: &Path,
    ) -> Arc<Slots> {
        let run_cap = Some(12_288);
        let slots = Arc::new(Slots::new(services.len()));
        let memories = vec![ServiceMemory::for_walk(None, run_cap); services.len()];
        let mut lane = WalksOnly(Lane::new(
            Some(recipe_of(script)),
            repo,
            services,
            vec![None; services.len()],
            memories,
            run_cap,
            ends.into_iter().map(Some).collect(),
            Arc::clone(&slots),
            Arc::new(|_, _| BTreeSet::new()),
            into(store),
            vec![None; services.len()],
            vec![None; services.len()],
        ));
        let walks: Vec<(usize, u64)> = (0..services.len())
            .map(|service| (service, lane.0.reservation_mb(service)))
            .collect();
        let plan = service_workers::Plan::count(2, "the test's");
        service_workers::walks_and_analyses(
            &service_workers::Ledger::new(),
            &plan,
            &walks,
            &[],
            &mut lane,
        )
        .await;
        service_workers::take_schedules();
        slots
    }

    /// carrick#3085: two walks run side by side at the walk's heap cap, and
    /// each service's setup hears its own walk end and no other.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn two_walks_overlap_and_each_setup_waits_for_its_own() {
        if node_missing() {
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let script = stand_in(
            dir.path(),
            r#"{ "orders": 300, "billing": 2000 }"#,
            "[]",
            "",
        );
        let (repo, services) = repo_of(dir.path(), &["orders", "billing"]);
        let store = tempfile::tempdir().unwrap();
        let (ends, walked) = signals(2);
        let heard = heard_at(walked);
        let slots = walk_two_at_a_time(&script, &repo, &services, ends, store.path()).await;
        let heard: Vec<u128> = futures::future::join_all(heard)
            .await
            .into_iter()
            .map(Result::unwrap)
            .collect();
        assert!((0..2).all(|service| slots.get(service).unwrap().rows.is_some()));

        let walks = walks(dir.path());
        let ms = |line: &Vec<String>| line.last().unwrap().parse::<u128>().unwrap();
        let start = |service| ms(&noted(&walks, "start", service)[0]);
        let end = |service| ms(&noted(&walks, "end", service)[0]);
        // Each walk was started at the walk's cap, once.
        for service in ["orders", "billing"] {
            let started = noted(&walks, "start", service);
            assert_eq!(started.len(), 1, "{walks:?}");
            assert_eq!(
                started[0][2],
                service_workers::WALK_HEAP_CAP_MB.to_string(),
                "{walks:?}"
            );
        }
        // The spans overlap: each started before the other ended.
        assert!(start("billing") < end("orders"), "{walks:?}");
        assert!(start("orders") < end("billing"), "{walks:?}");
        // Each setup heard its own walk end, and the first did not wait for
        // the second's.
        assert!(heard[0] >= end("orders") && heard[0] < end("billing"));
        assert!(heard[1] >= end("billing"));
    }

    /// carrick#3085 (from #2563): a walk that dies of memory at the walk's
    /// cap is walked once more, alone and at the run's cap, after the walks
    /// queued with it; its rows are written and its setup waits for that
    /// walk.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_walk_that_dies_of_memory_is_walked_again_at_the_run_cap() {
        if node_missing() {
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let script = stand_in(
            dir.path(),
            r#"{ "orders": 0, "billing": 500 }"#,
            "[]",
            // V8's own way out, below the run's cap only.
            "if (request.service === 'orders' && heap !== '12288') { \
             fs.writeSync(2, 'FATAL ERROR: Reached heap limit Allocation failed - JavaScript heap out of memory\\n'); \
             process.abort(); }",
        );
        let (repo, services) = repo_of(dir.path(), &["orders", "billing"]);
        let store = tempfile::tempdir().unwrap();
        let (ends, walked) = signals(2);
        let heard = heard_at(walked);
        let slots = walk_two_at_a_time(&script, &repo, &services, ends, store.path()).await;
        let heard: Vec<u128> = futures::future::join_all(heard)
            .await
            .into_iter()
            .map(Result::unwrap)
            .collect();

        let walks = walks(dir.path());
        let heaps = |service| {
            noted(&walks, "start", service)
                .iter()
                .map(|line| line[2].clone())
                .collect::<Vec<_>>()
        };
        assert_eq!(heaps("orders"), ["6144", "12288"], "{walks:?}");
        assert_eq!(heaps("billing"), ["6144"], "{walks:?}");
        let rows = slots.get(0).unwrap().rows.as_ref();
        let rows = rows.expect("orders' rows were kept");
        assert!(rows.path().exists(), "orders' rows file was not written");
        assert!(slots.get(1).unwrap().rows.is_some());
        // Again only once the walk queued with it had ended.
        let ms = |line: &Vec<String>| line.last().unwrap().parse::<u128>().unwrap();
        let again = ms(&noted(&walks, "start", "orders")[1]);
        assert!(again >= ms(&noted(&walks, "end", "billing")[0]));
        // Its setup waited for the walk that wrote its rows.
        assert!(heard[0] >= ms(&noted(&walks, "end", "orders")[0]));
    }

    /// carrick#3085 (from #2563): the walk again is once. A walk that dies at
    /// the run's cap too keeps no rows, and is not walked a third time.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_walk_that_dies_at_the_run_cap_too_is_not_walked_a_third_time() {
        if node_missing() {
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let script = stand_in(
            dir.path(),
            "{}",
            "[]",
            "fs.writeSync(2, 'FATAL ERROR: Reached heap limit Allocation failed - JavaScript heap out of memory\\n'); \
             process.abort();",
        );
        let (repo, services) = repo_of(dir.path(), &["orders"]);
        let store = tempfile::tempdir().unwrap();
        let (ends, _walked) = signals(1);
        let slots = tokio::time::timeout(
            Duration::from_secs(60),
            walk_two_at_a_time(&script, &repo, &services, ends, store.path()),
        )
        .await
        .expect("the lane ended");
        assert!(slots.get(0).unwrap().rows.is_none());
        assert_eq!(walks(dir.path()).len(), 2, "{:?}", walks(dir.path()));
    }

    /// carrick#4344: a service whose stand-in rows cannot be read is a lost
    /// walk in the lane, and the store is cleared of it rather than given
    /// the bad file; its neighbour keeps its rows and lands them.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn an_unreadable_rows_file_is_a_lost_walk_and_clears_the_store() {
        if node_missing() {
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let script = stand_in(dir.path(), "{}", r#"["refunds"]"#, "");
        let (repo, services) = repo_of(dir.path(), &["payments", "refunds"]);
        let store = tempfile::tempdir().unwrap();
        let canonical = super::super::canonical_repo_path(&repo);
        let name = super::super::get_repository_name(&canonical);
        let place = into(store.path());
        let stored = |service: &str| {
            place(&name, Some(service))
                .lands_at()
                .map(Path::to_path_buf)
                .unwrap()
        };
        let refunds = stored("refunds");
        std::fs::create_dir_all(refunds.parent().unwrap()).unwrap();
        std::fs::write(&refunds, "an earlier walk").unwrap();

        let (ends, _walked) = signals(2);
        let slots = walk_two_at_a_time(&script, &repo, &services, ends, store.path()).await;
        let payments = slots.get(0).unwrap();
        assert!(payments.rows.is_some());
        assert_eq!(payments.rows_lost(), Some(Counted::new(0, vec![])));
        let refunds_walk = slots.get(1).unwrap();
        assert!(refunds_walk.rows.is_none());
        assert_eq!(
            refunds_walk.rows_lost(),
            Some(Counted::new(1, vec!["the compiler walk failed".into()]))
        );

        slots.land(|_| false);
        assert!(stored("payments").exists(), "payments' rows landed");
        assert!(!refunds.exists(), "refunds' earlier rows were cleared");
    }

    /// What [`subset_walk`] says of `repo` and `subset`, as the walk calls it.
    fn subset_outcome(
        recipe: &SidecarRecipe,
        repo: &str,
        subset: &Subset,
        out_dir: &Path,
    ) -> Result<Option<u64>, WholeKind> {
        let canonical = super::super::canonical_repo_path(repo);
        let scan_root = PathBuf::from(&canonical);
        let config = Config::default();
        let files = service_files(repo, &config, &scan_root);
        let service_root = super::super::service_sidecar_root(repo, &config);
        subset_walk(
            recipe,
            &canonical,
            &config,
            &service_root,
            &files,
            subset,
            &out_dir.join("out.position-rows.jsonl.gz"),
            "svc",
        )
    }

    /// The line a whole walk gets on a pull request run is one fixed word.
    #[test]
    fn a_whole_walk_line_names_a_fixed_kind() {
        assert_eq!(
            whole_line("api", WholeKind::NoStoredRows),
            "Walk api whole on a pull request run: no_stored_rows"
        );
        assert_eq!(
            whole_line("(root)", WholeKind::GlobalDeclarationInClosure),
            "Walk (root) whole on a pull request run: global_declaration_in_closure"
        );
    }

    /// A reach reason that names a path says its word only.
    #[test]
    fn a_reach_reason_never_leaks_its_path() {
        for (reason, kind) in [
            ("moved_file: src/secret/a.ts", WholeKind::ReachMovedFile),
            (
                "added_file_shadows: src/secret/a.ts",
                WholeKind::ReachAddedFileShadows,
            ),
            (
                "global_declaration: src/secret/a.ts",
                WholeKind::ReachGlobalDeclaration,
            ),
            ("scope_unresolved_import", WholeKind::ReachScope),
            ("other_build", WholeKind::ReachGate),
            ("some new reason src/secret/a.ts", WholeKind::ReachOther),
        ] {
            assert_eq!(WholeKind::of_reach_reason(reason), kind, "{reason}");
            let line = whole_line("svc", kind);
            assert!(!line.contains("secret"), "{line}");
        }
    }

    /// Only an analysed service on a pull request run is told of a missing
    /// input; a carried service and a push run say nothing.
    #[test]
    fn a_missing_input_is_said_only_on_a_pull_request_run_for_an_analysed_service() {
        assert_eq!(why_no_subset(false, true, false, false), None);
        assert_eq!(why_no_subset(true, false, false, false), None);
        assert_eq!(
            why_no_subset(true, true, false, true),
            Some(WholeKind::NoStoredRows)
        );
        assert_eq!(
            why_no_subset(true, true, true, false),
            Some(WholeKind::NoStoredGeneration)
        );
        assert_eq!(why_no_subset(true, true, true, true), None);
    }

    /// Walk P4: each cause a partial walk gives up on is named.
    #[test]
    fn a_partial_walk_that_gives_up_names_its_cause() {
        if node_missing() {
            return;
        }
        for case in [
            "another_commit",
            "another_build",
            "every_file_in_closure",
            "global_declaration",
        ] {
            let dir = tempfile::tempdir().unwrap();
            let repo = if case == "global_declaration" {
                let repo = dir.path().join("repo");
                std::fs::create_dir_all(repo.join("types")).unwrap();
                std::fs::write(
                    repo.join("models.ts"),
                    "export interface User { id: string }\n",
                )
                .unwrap();
                std::fs::write(
                    repo.join("types/global.d.ts"),
                    "import type { User } from '../models';\ndeclare global { interface Ctx { user: User } }\n",
                )
                .unwrap();
                std::fs::write(repo.join("handler.ts"), "export const h = (c: Ctx) => c;\n")
                    .unwrap();
                repo.to_string_lossy().into_owned()
            } else {
                hub_repo(dir.path())
            };
            let recipe = recipe_of(&stand_in_with_rows(dir.path()));
            let store = tempfile::tempdir().unwrap();
            let stored = stored_rows_of(&recipe, &repo, dir.path(), store.path());
            let root = std::fs::canonicalize(&repo).unwrap();
            let mut subset = Subset {
                stored_rows: stored.clone(),
                stored_commit: STORED_AT.to_string(),
                seeds: [root.join("hub.ts")].into(),
            };
            let expected = match case {
                "another_commit" => {
                    subset.stored_commit = "another-commit".to_string();
                    WholeKind::RowsOtherCommit
                }
                "another_build" => {
                    std::fs::write(
                        crate::position_rows::walked_at_path(&stored),
                        format!("0.0.0 another-build\n{STORED_AT}\n"),
                    )
                    .unwrap();
                    WholeKind::RowsOtherBuild
                }
                "every_file_in_closure" => {
                    subset.seeds.insert(root.join("d.ts"));
                    WholeKind::EveryFileInClosure
                }
                _ => {
                    subset.seeds = [root.join("models.ts")].into();
                    WholeKind::GlobalDeclarationInClosure
                }
            };
            assert_eq!(
                subset_outcome(&recipe, &repo, &subset, dir.path()),
                Err(expected),
                "{case}"
            );
        }
    }
}
