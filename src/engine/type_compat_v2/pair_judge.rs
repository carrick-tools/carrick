//! Kept pair-judge answers applied to the compiler's outcomes (ticket PJ-S2).
//!
//! A questions run asks a model, for each pair part the compiler left open or
//! found incompatible, whether the two ends agree, from a packet of the
//! source both ends show ([`super::pair_packet`]). The answers come back in
//! the runner's answers file and ride the consumer's blob from then on. This
//! module is the one place they change a verdict: [`apply`] runs once, on the
//! check's final outcomes, right before the analyzer takes them.
//!
//! An answer applies only while it is about the code the scan sees now. On a
//! run with the sources on disk that is decided by content: an answer is
//! fresh when its `packet_sha256` equals the hash of the packet this scan
//! would show for the outcome, and nothing else (not a line, not a count).
//! An answer about the same call holder whose packet differs is stale. A
//! stale answer never makes a verdict; it keeps held back only a mismatch it
//! held back while it was fresh. Runs without the sources (a pull request
//! run's main side, the local join) bind an answer to the outcome the writing
//! scan bound it to, by the call it restamped, and trust the `fresh` flag that
//! scan stored.
//!
//! The compiler's verdict is kept on every outcome this changes
//! ([`PairJudgement::compiler`]): the type queue, the pair queue and the
//! settle store read it through [`PairCheckOutcome::compiler_view`], every
//! other reader the published one.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::Path;
use std::time::Instant;

use serde::{Deserialize, Serialize};
use tracing::warn;

use super::pair_packet::{self, NotListed, SiblingCheckouts, TypeSide};
use super::type_places::{PLACES_ENV, PLACES_VERSION};
use crate::analyzer::{PairCheckOutcome, type_pair_key};
use crate::cloud_storage::CloudRepoData;
use crate::services::type_sidecar::VerdictBucket;

/// At most this many answers ride one consumer's blob (D13); the rest are
/// counted in `pair_judgements_not_listed`.
pub(crate) const MAX_PER_SERVICE: usize = 2_000;

/// Stale answers kept for one `stale_key` that has no fresh answer.
const MAX_STALE_PER_KEY: usize = 2;

/// The model's line is cut to this many characters.
const MAX_REASON_CHARS: usize = 300;

/// Reason words this module states. Each is a key of
/// `src/sidecar/src/capture/type-reasons.json`, the one list of reasons; the
/// outcome carries the word's sentence, as every other unresolved reason is
/// a sentence.
pub(crate) const MODEL_JUDGED: &str = "model_judged";
pub(crate) const MODEL_DISAGREES: &str = "model_disagrees";
pub(crate) const MODEL_UNCONFIRMED: &str = "model_unconfirmed";
pub(crate) const MODEL_READ_STALE: &str = "model_read_stale";

/// One answer the model gave about one pair part.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[serde(rename_all = "snake_case")]
pub enum PairAnswer {
    Compatible,
    Incompatible,
    CannotTell,
    /// An off-format or cut-off reply: kept so it is not asked again while
    /// its packet holds, and never applied (D16).
    Unparsed,
}

/// The call an answer is about.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct AnswerCall {
    pub file: String,
    pub line: u32,
}

/// One kept answer (contract F-A). In the runner's answers file it names its
/// `service`; on the consumer's blob it does not.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct StoredPairJudgement {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub service: Option<String>,
    pub pair_id: String,
    pub call: AnswerCall,
    pub packet_sha256: String,
    pub stale_key: String,
    pub answer: PairAnswer,
    #[serde(default)]
    pub reason: String,
    /// Written by the scanner only: the answer was about this scan's code.
    #[serde(default)]
    pub fresh: bool,
    /// Written by the scanner only: while fresh, the answer held a compiler
    /// mismatch back.
    #[serde(default)]
    pub held_back: bool,
    /// Written by the scanner only, on a pair whose ends are in two
    /// repositories: each end's hash when the answer was fresh, so a run that
    /// holds one end finds an edit there.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ends: Option<pair_packet::EndHashes>,
    /// Code the answer read outside its packet (carrick-cloud#4737). Absent:
    /// the answer was never asked a second time. `[]`: it was, and nothing
    /// was found to show. Non-empty: each span shown, so the answer is
    /// fresh only while every one is unchanged ([`ReadSpan::holds`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub read: Option<Vec<ReadSpan>>,
}

/// A function the model was shown beside its packet: where it was read, how
/// many lines, and the sha256 of those lines joined by `\n` (the packet
/// span's rule). Held by content, not position: an edit above it moves it
/// and keeps the answer fresh.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ReadSpan {
    pub file: String,
    pub name: String,
    pub lines: u32,
    pub sha256: String,
    /// The sibling repository the function was read in, spelled as
    /// [`SiblingCheckouts`] keys it (the repository's `repo_name`). Absent:
    /// this run's tree. Present with no checkout of that repository in this
    /// run: the span does not hold.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repo: Option<String>,
}

fn is_word_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_' || c == '$'
}

/// The lines of one file under the run's root, read once.
type ReadLines = Option<Vec<String>>;

impl ReadSpan {
    /// Does some window of `lines` lines in `file`, starting on a line where
    /// `name` occurs as a word, hash to `sha256`? A file that cannot be read,
    /// or a path outside the root, does not hold.
    fn holds(
        &self,
        root: Option<&Path>,
        siblings: &SiblingCheckouts,
        files: &mut HashMap<(Option<String>, String), ReadLines>,
    ) -> bool {
        let root = match &self.repo {
            Some(repo) => siblings.root_of(repo),
            None => root,
        };
        let Some(root) = root else {
            return false;
        };
        let path = Path::new(&self.file);
        let inside = !path.is_absolute()
            && path
                .components()
                .all(|c| matches!(c, std::path::Component::Normal(_)));
        if !inside || self.name.is_empty() || self.lines == 0 {
            return false;
        }
        let lines = files
            .entry((self.repo.clone(), self.file.clone()))
            .or_insert_with(|| {
                std::fs::read_to_string(root.join(path))
                    .ok()
                    .map(|text| text.lines().map(str::to_string).collect())
            })
            .as_ref();
        let Some(lines) = lines else {
            return false;
        };
        let n = self.lines as usize;
        (0..lines.len().saturating_sub(n - 1)).any(|start| {
            let names_it = lines[start].match_indices(&self.name).any(|(at, hit)| {
                let before = lines[start][..at].chars().next_back();
                let after = lines[start][at + hit.len()..].chars().next();
                !before.is_some_and(is_word_char) && !after.is_some_and(is_word_char)
            });
            names_it
                && super::type_queue::sha256_hex(&lines[start..start + n].join("\n")) == self.sha256
        })
    }
}

/// Whether each record's `read` spans still hold in the tree, asked once per
/// record and file for the whole run.
struct ReadCheck<'p> {
    root: Option<&'p Path>,
    files: HashMap<(Option<String>, String), ReadLines>,
    memo: HashMap<(String, usize), bool>,
}

impl<'p> ReadCheck<'p> {
    fn new(root: Option<&'p Path>) -> Self {
        ReadCheck {
            root,
            files: HashMap::new(),
            memo: HashMap::new(),
        }
    }

    /// A record with no `read` holds. One with spans holds only when every
    /// span does; a span with no tree to read it in does not.
    fn holds(
        &mut self,
        service: &str,
        i: usize,
        record: &StoredPairJudgement,
        siblings: &SiblingCheckouts,
    ) -> bool {
        let Some(spans) = record.read.as_deref().filter(|spans| !spans.is_empty()) else {
            return true;
        };
        if let Some(known) = self.memo.get(&(service.to_string(), i)) {
            return *known;
        }
        let held = spans
            .iter()
            .all(|span| span.holds(self.root, siblings, &mut self.files));
        self.memo.insert((service.to_string(), i), held);
        held
    }
}

/// What an answer did to its outcome (F-V `effect`).
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[serde(rename_all = "snake_case")]
pub enum Effect {
    /// The model's answer is the published verdict (the unsure grade).
    Decided,
    /// The model agreed with the compiler's mismatch.
    Agreed,
    /// The compiler's mismatch is published as unverifiable.
    HeldBack,
    /// The answer moved nothing.
    None,
}

/// The compiler's fields, as the check published them before [`apply`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompilerVerdict {
    pub bucket: VerdictBucket,
    pub gate: Option<String>,
    pub diagnostic: Option<String>,
    pub resolved: bool,
    pub unresolved_reason: Option<String>,
    pub notes: Vec<String>,
    pub consumer_reads: Vec<u32>,
}

impl CompilerVerdict {
    fn of(outcome: &PairCheckOutcome) -> Self {
        Self {
            bucket: outcome.bucket,
            gate: outcome.gate.clone(),
            diagnostic: outcome.diagnostic.clone(),
            resolved: outcome.resolved,
            unresolved_reason: outcome.unresolved_reason.clone(),
            notes: outcome.notes.clone(),
            consumer_reads: outcome.consumer_reads.clone(),
        }
    }

    fn restore(&self, outcome: &mut PairCheckOutcome) {
        outcome.bucket = self.bucket;
        outcome.gate = self.gate.clone();
        outcome.diagnostic = self.diagnostic.clone();
        outcome.resolved = self.resolved;
        outcome.unresolved_reason = self.unresolved_reason.clone();
        outcome.notes = self.notes.clone();
        outcome.consumer_reads = self.consumer_reads.clone();
    }
}

/// The answer [`apply`] read for one outcome.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PairJudgement {
    pub(crate) answer: PairAnswer,
    /// The model's line. Read only by the run log and the published `model`
    /// object; never a reason, diagnostic or note.
    pub(crate) reason: String,
    pub(crate) effect: Effect,
    pub(crate) fresh: bool,
    pub compiler: CompilerVerdict,
}

impl PairJudgement {
    /// The published `model` object of a direction (F-V).
    pub(crate) fn model(&self) -> ModelVerdict {
        ModelVerdict {
            answer: self.answer,
            effect: self.effect,
            reason: self.reason.clone(),
        }
    }
}

/// The `model` object on a published direction (contract F-V). Read
/// leniently: an object this build does not know reads as none.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ModelVerdict {
    pub(crate) answer: PairAnswer,
    pub(crate) effect: Effect,
    #[serde(default)]
    pub(crate) reason: String,
}

/// Read a direction's `model` leniently (F-V): an unknown `effect` or
/// `answer` is no model, never an unreadable blob.
pub(crate) fn read_model_leniently<'de, D>(
    deserializer: D,
) -> Result<Option<ModelVerdict>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let value = Option::<serde_json::Value>::deserialize(deserializer)?;
    Ok(value.and_then(|value| serde_json::from_value(value).ok()))
}

/// Read a blob's `pair_judgements` leniently: a record this build cannot
/// read (an unknown `answer`) is dropped, never an unreadable blob.
pub(crate) fn read_leniently<'de, D>(
    deserializer: D,
) -> Result<Option<Vec<StoredPairJudgement>>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let value = Option::<serde_json::Value>::deserialize(deserializer)?;
    Ok(value.map(|value| match value {
        serde_json::Value::Array(items) => items
            .into_iter()
            .filter_map(|item| serde_json::from_value(item).ok())
            .collect(),
        _ => Vec::new(),
    }))
}

/// What the compiler said, in the apply table's two rows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CompilerClass {
    /// Unverifiable, or compatible over an `any` or `unknown`.
    Open,
    /// A mismatch the compiler found.
    Incompatible,
}

/// Which row of the apply table the compiler's outcome is in, or `None` when
/// no answer may touch it (D8): an outcome of how the run went, a
/// same-service mismatch held back on purpose, a mismatch abstained for want
/// of time, a pair decided to carry no body at either end, and every
/// compiler fact other than a mismatch. The pair queue lists by the same
/// answer. Read on the compiler's view.
pub(crate) fn compiler_class(outcome: &PairCheckOutcome) -> Option<CompilerClass> {
    if !outcome.judged
        || outcome
            .gate
            .as_deref()
            .is_some_and(|gate| super::HELD_FOR_THE_RUN_GATES.contains(&gate))
        || outcome
            .notes
            .iter()
            .any(|note| note == super::NO_BODY_EITHER_SIDE_NOTE)
    {
        return None;
    }
    match outcome.bucket {
        VerdictBucket::Incompatible => Some(CompilerClass::Incompatible),
        VerdictBucket::Unverifiable | VerdictBucket::GateCaughtBakedAny => {
            Some(CompilerClass::Open)
        }
        VerdictBucket::Compatible | VerdictBucket::ProducerWider if !outcome.resolved => {
            Some(CompilerClass::Open)
        }
        VerdictBucket::Compatible | VerdictBucket::ProducerWider => None,
    }
}

/// The kept answers, by consumer service, without their `service` field.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Answers {
    pub(crate) by_service: BTreeMap<String, Vec<StoredPairJudgement>>,
}

fn service_id(repo: &CloudRepoData) -> &str {
    repo.service_name
        .as_deref()
        .unwrap_or(repo.repo_name.as_str())
}

/// The answers this run applies: for each service of this checkout, the
/// runner's answers file when `CARRICK_TYPE_PLACES` names one holding the
/// `pair_judgements` key; for every other service, and when there is no such
/// file, the answers each consumer's blob kept.
pub(crate) fn input(repos: &[CloudRepoData], in_checkout: &BTreeSet<String>) -> Answers {
    let file = std::env::var_os(PLACES_ENV).and_then(|path| {
        read_file(Path::new(&path))
            .map_err(|e| {
                warn!(
                    "pair judge: the answers file could not be read ({e}); using the stored answers"
                )
            })
            .ok()
            .flatten()
    });
    input_from(file, repos, in_checkout)
}

fn input_from(
    file: Option<Vec<StoredPairJudgement>>,
    repos: &[CloudRepoData],
    in_checkout: &BTreeSet<String>,
) -> Answers {
    let mut by_service: BTreeMap<String, Vec<StoredPairJudgement>> = BTreeMap::new();
    for repo in repos {
        let service = service_id(repo);
        if file.is_some() && in_checkout.contains(service) {
            continue;
        }
        if let Some(kept) = repo
            .pair_judgements
            .as_ref()
            .filter(|kept| !kept.is_empty())
        {
            by_service
                .entry(service.to_string())
                .or_default()
                .extend(kept.iter().cloned());
        }
    }
    // A file that has the key speaks for every service of this checkout: one
    // it gives no answers keeps none.
    if file.is_some() {
        for service in in_checkout {
            by_service.entry(service.clone()).or_default();
        }
    }
    for mut record in file.into_iter().flatten() {
        let Some(service) = record.service.take() else {
            continue;
        };
        if in_checkout.contains(&service) {
            by_service.entry(service).or_default().push(record);
        }
    }
    Answers { by_service }
}

/// The runner's answers file's `pair_judgements`, or `None` when the file
/// has no such key (an older runner).
#[derive(Deserialize)]
struct AnswersFile {
    version: String,
    #[serde(default)]
    pair_judgements: Option<Vec<serde_json::Value>>,
}

fn read_file(path: &Path) -> Result<Option<Vec<StoredPairJudgement>>, String> {
    let text = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
    let file: AnswersFile = serde_json::from_str(&text).map_err(|e| e.to_string())?;
    if file.version != PLACES_VERSION {
        return Err(format!("version {} is not {PLACES_VERSION}", file.version));
    }
    Ok(file.pair_judgements.map(|items| {
        items
            .into_iter()
            .filter_map(|item| serde_json::from_value(item).ok())
            .collect()
    }))
}

/// Put the answers `stored` kept on a freshly analysed payload, so a run
/// without an answers file applies and keeps them.
pub(crate) fn carry_in(cloud_data: &mut CloudRepoData, stored: Option<&CloudRepoData>) {
    if let Some(stored) = stored {
        cloud_data.pair_judgements = stored.pair_judgements.clone();
        cloud_data.pair_judgements_not_listed = stored.pair_judgements_not_listed;
    }
}

/// The two hashes of one outcome's packet, as [`pair_packet`] computes them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PacketKeys {
    pub packet_sha256: String,
    pub stale_key: String,
    /// Each end's hash, for a pair read across two repositories.
    pub ends: Option<pair_packet::EndHashes>,
}

/// How a run reads whether an answer is about its code.
pub(crate) enum SourceAccess<'a> {
    /// The sources are on disk under this root: freshness is the packet hash
    /// [`pair_packet::Spanner::spans_of`] gives now.
    Disk(&'a Path),
    /// No sources: each answer binds to the outcome at the call the writing
    /// scan restamped, and its stored `fresh` flag is trusted.
    StoredFlags,
    /// Tests: the keys a packet would have, without a tree, and the root
    /// `read` spans are checked under when a test holds one.
    #[cfg(test)]
    Keys(
        &'a dyn Fn(&PairCheckOutcome) -> Result<PacketKeys, NotListed>,
        Option<&'a Path>,
    ),
}

/// What the caller of the cross-repo check holds: the sources on disk (a
/// writing scan, a pull request's head) or only blobs (its main side, the
/// local join).
#[derive(Debug, Clone)]
pub(crate) enum PairSources {
    Disk(std::path::PathBuf),
    StoredFlags,
}

/// Read this run's answers and apply them to the check's outcomes, logging
/// one line when there were any. `in_checkout` are the services this run
/// analysed or carried from its own checkout.
pub(crate) fn apply_for_run(
    outcomes: &mut [PairCheckOutcome],
    repos: &[CloudRepoData],
    sources: &PairSources,
    in_checkout: &BTreeSet<String>,
) -> Applied {
    let answers = input(repos, in_checkout);
    if answers.by_service.is_empty() {
        return Applied::default();
    }
    let refs: Vec<&CloudRepoData> = repos.iter().collect();
    let access = match sources {
        PairSources::Disk(root) => SourceAccess::Disk(root.as_path()),
        PairSources::StoredFlags => SourceAccess::StoredFlags,
    };
    // A writing scan of a questions run holds the project's other
    // repositories beside this one; every other run holds none.
    let siblings = match sources {
        PairSources::Disk(_) => SiblingCheckouts::from_env(),
        PairSources::StoredFlags => SiblingCheckouts::default(),
    };
    let applied = apply(outcomes, &answers, &refs, access, in_checkout, &siblings);
    tracing::info!("{}", summary_line(&applied.counts));
    applied
}

/// Counts for the run log.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct ApplyCounts {
    pub decided: usize,
    pub agreed: usize,
    pub held_back: usize,
    pub read_stale: usize,
    pub no_effect: usize,
    pub unparsed: usize,
    pub stale_unused: usize,
    pub not_judgeable: usize,
    pub no_packet: usize,
    pub by_stored_flags: usize,
    pub kept: usize,
    pub not_listed: usize,
    pub ms: u128,
}

/// What [`apply`] did: its counts, and for each service whose answers it
/// read against the sources, the records [`attach`] writes.
#[derive(Debug, Clone, Default)]
pub(crate) struct Applied {
    pub counts: ApplyCounts,
    pub records: BTreeMap<String, Kept>,
}

/// One service's records after pruning and the cap.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Kept {
    pub records: Vec<StoredPairJudgement>,
    pub not_listed: u32,
}

#[cfg(test)]
thread_local! {
    /// Tests: how many times [`apply`] built a file reader on this thread.
    static SPANNER_BUILDS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// How one outcome's answers were found.
enum Binding {
    Keys(PacketKeys),
    /// By stored flags; with the hash of the one end this run holds, read
    /// now, when an answer kept its ends' hashes, and the producer's
    /// blob as this run holds it when that end is not in this checkout.
    Flags(Option<(TypeSide, String)>, Option<PeerBlob>),
    None,
}

/// The producer's blob a run holds only as a stored peer: an answer read
/// across two repositories is stale once it names another commit
/// (carrick#5657).
struct PeerBlob {
    commit: String,
    dirty: bool,
}

/// The producer's peer blob, when the producer's code is not in this
/// checkout.
fn producer_peer(
    repos: &[&CloudRepoData],
    outcome: &PairCheckOutcome,
    in_checkout: &BTreeSet<String>,
) -> Option<PeerBlob> {
    if in_checkout.contains(&outcome.producer_service) {
        return None;
    }
    repo_of(repos, &outcome.producer_service).map(|r| PeerBlob {
        commit: r.commit_hash.clone(),
        dirty: r.dirty == Some(true),
    })
}

/// The run's one reader of the files, built on the first outcome that needs
/// a packet hash: so the checkout is not walked by a run no answer reaches.
fn reader<'s, 'a>(
    spanner: &'s mut Option<pair_packet::Spanner<'a>>,
    repos: &'a [&'a CloudRepoData],
    root: Option<&'a Path>,
    siblings: &'a SiblingCheckouts,
) -> Option<&'s mut pair_packet::Spanner<'a>> {
    let root = root?;
    Some(spanner.get_or_insert_with(|| {
        #[cfg(test)]
        SPANNER_BUILDS.with(|n| n.set(n.get() + 1));
        pair_packet::Spanner::with_siblings(repos, root, siblings)
    }))
}

fn repo_of<'r>(repos: &[&'r CloudRepoData], service: &str) -> Option<&'r CloudRepoData> {
    repos.iter().copied().find(|r| service_id(r) == service)
}

fn same_file(a: &str, b: &str) -> bool {
    crate::analyzer::strip_ci_workspace_prefix(a) == crate::analyzer::strip_ci_workspace_prefix(b)
}

/// Apply the kept answers to `outcomes` by the apply table (D3), once, after
/// every pass of the check. `in_checkout` names the services whose sources
/// this run holds. A pair whose producer is in a sibling checkout
/// (`siblings`, at its blob's commit) is read there; any other pair with an
/// end outside this checkout is read by stored flags whatever `access` says,
/// and the end this run holds is re-read when the answer kept its hash.
pub(crate) fn apply(
    outcomes: &mut [PairCheckOutcome],
    answers: &Answers,
    repos: &[&CloudRepoData],
    access: SourceAccess<'_>,
    in_checkout: &BTreeSet<String>,
    siblings: &SiblingCheckouts,
) -> Applied {
    let started = Instant::now();
    let mut counts = ApplyCounts::default();
    if answers.by_service.is_empty() {
        return Applied::default();
    }
    let reads_disk = !matches!(access, SourceAccess::StoredFlags);
    // One reader of the files for the whole run, as the queue reads them,
    // built on the first outcome that needs a packet hash: so the
    // checkout is not walked by a run no answer reaches.
    let mut spanner: Option<pair_packet::Spanner<'_>> = None;
    let root = match &access {
        SourceAccess::Disk(root) => Some(*root),
        _ => None,
    };
    // Where a record's `read` spans are checked: the tree this run holds.
    let read_root = match &access {
        SourceAccess::Disk(root) => Some(*root),
        #[cfg(test)]
        SourceAccess::Keys(_, root) => *root,
        _ => None,
    };
    let mut read_check = ReadCheck::new(read_root);

    // Each outcome's binding. An outcome whose pair no answer names needs no
    // packet.
    let named: HashMap<&str, HashSet<&str>> = answers
        .by_service
        .iter()
        .map(|(service, records)| {
            (
                service.as_str(),
                records.iter().map(|r| r.pair_id.as_str()).collect(),
            )
        })
        .collect();
    let no_records: Vec<StoredPairJudgement> = Vec::new();
    let bindings: Vec<Binding> = outcomes
        .iter()
        .map(|outcome| {
            let pair_id = type_pair_key(outcome);
            let Some(ids) = named.get(outcome.consumer_service.as_str()) else {
                return Binding::None;
            };
            if !ids.contains(pair_id.as_str()) {
                return Binding::None;
            }
            let peer = || producer_peer(repos, outcome, in_checkout);
            if !reads_disk {
                return Binding::Flags(None, peer());
            }
            let consumer_here = in_checkout.contains(&outcome.consumer_service);
            let producer_here = in_checkout.contains(&outcome.producer_service);
            let producer_sibling = !producer_here
                && consumer_here
                && match (
                    repo_of(repos, &outcome.consumer_service),
                    repo_of(repos, &outcome.producer_service),
                ) {
                    (Some(consumer), Some(producer)) => {
                        producer.repo_name != consumer.repo_name && siblings.of(producer).is_some()
                    }
                    _ => false,
                };
            if !(consumer_here && (producer_here || producer_sibling)) {
                // One end here: re-read it when an answer kept its hash.
                let side = if consumer_here {
                    Some(TypeSide::Consumer)
                } else if producer_here {
                    Some(TypeSide::Producer)
                } else {
                    None
                };
                let kept_ends = answers
                    .by_service
                    .get(&outcome.consumer_service)
                    .unwrap_or(&no_records)
                    .iter()
                    .any(|r| r.pair_id == pair_id && r.ends.is_some());
                let end = side.filter(|_| kept_ends).and_then(|side| {
                    let hash = reader(&mut spanner, repos, root, siblings)?
                        .end_sha256(outcome, side)
                        .ok()?;
                    Some((side, hash))
                });
                return Binding::Flags(end, peer());
            }
            let spans = match &access {
                SourceAccess::Disk(_) => {
                    reader(&mut spanner, repos, root, siblings).map(|s| s.spans_of(outcome))
                }
                SourceAccess::StoredFlags => None,
                #[cfg(test)]
                SourceAccess::Keys(keys, _) => {
                    return match keys(outcome) {
                        Ok(keys) => Binding::Keys(keys),
                        Err(NotListed::OtherCheckout) => Binding::Flags(None, peer()),
                        Err(_) => Binding::None,
                    };
                }
            };
            match spans {
                Some(Ok(spans)) => Binding::Keys(PacketKeys {
                    packet_sha256: pair_packet::packet_sha256(&spans),
                    stale_key: pair_packet::stale_key(&spans),
                    ends: spans.ends,
                }),
                Some(Err(NotListed::OtherCheckout)) => Binding::Flags(None, peer()),
                _ => Binding::None,
            }
        })
        .collect();

    // Every packet hash this scan shows, per service: an answer with one of
    // them is about some outcome now, so it is stale for none.
    let mut current: HashMap<String, HashSet<String>> = HashMap::new();
    for (outcome, binding) in outcomes.iter().zip(&bindings) {
        if let Binding::Keys(keys) = binding {
            current
                .entry(outcome.consumer_service.clone())
                .or_default()
                .insert(keys.packet_sha256.clone());
        }
    }

    // How many outcomes carry each stale key, per service: a call is not told
    // from its sibling by it, so a stale record applies only where one does.
    let mut stale_owners: HashMap<(String, String), usize> = HashMap::new();
    for (outcome, binding) in outcomes.iter().zip(&bindings) {
        if let Binding::Keys(keys) = binding {
            *stale_owners
                .entry((outcome.consumer_service.clone(), keys.stale_key.clone()))
                .or_default() += 1;
        }
    }

    // What each record became on this run, by (service, index): one copy per
    // call it bound, restamped to that call, so a reader by stored flags
    // finds it at every outcome it applied to.
    let mut bound: HashMap<(String, usize), BTreeMap<AnswerCall, StoredPairJudgement>> =
        HashMap::new();

    for (outcome, binding) in outcomes.iter_mut().zip(&bindings) {
        let records = answers
            .by_service
            .get(&outcome.consumer_service)
            .unwrap_or(&no_records);
        let pair_id = type_pair_key(outcome);
        let mut ambiguous: Vec<usize> = Vec::new();
        let (fresh, stale): (Vec<usize>, Vec<usize>) = match binding {
            Binding::None => {
                if named
                    .get(outcome.consumer_service.as_str())
                    .is_some_and(|ids| ids.contains(pair_id.as_str()))
                {
                    counts.no_packet += 1;
                }
                continue;
            }
            Binding::Keys(keys) => {
                // Fresh: this packet, and every span the answer read outside
                // it unchanged. One whose read code was edited is neither
                // fresh nor stale: the compiler's verdict stands.
                let mut fresh: Vec<usize> = Vec::new();
                for (i, record) in records.iter().enumerate() {
                    if record.packet_sha256 == keys.packet_sha256
                        && read_check.holds(&outcome.consumer_service, i, record, siblings)
                    {
                        fresh.push(i);
                    }
                }
                let shown = current.get(&outcome.consumer_service);
                let candidates: Vec<usize> = (0..records.len())
                    .filter(|&i| {
                        records[i].stale_key == keys.stale_key
                            && !shown.is_some_and(|shown| shown.contains(&records[i].packet_sha256))
                    })
                    .collect();
                let owners = stale_owners
                    .get(&(outcome.consumer_service.clone(), keys.stale_key.clone()))
                    .copied()
                    .unwrap_or(0);
                if owners > 1 {
                    // Two calls share the key: the record cannot say which
                    // it was about, so it applies to neither.
                    ambiguous = candidates;
                    (fresh, Vec::new())
                } else {
                    (fresh, candidates)
                }
            }
            Binding::Flags(end, peer) => {
                counts.by_stored_flags += 1;
                let at_call: Vec<usize> = (0..records.len())
                    .filter(|&i| {
                        records[i].pair_id == pair_id
                            && records[i].call.line == outcome.consumer_line
                            && same_file(&records[i].call.file, &outcome.consumer_file)
                    })
                    .collect();
                // An answer whose end here was edited since is stale, and so
                // is one read across two repositories whose route this run
                // cannot re-read once the producer's blob names another
                // commit than the one the route was read at (carrick#5657).
                let moved = |i: usize| {
                    let Some(ends) = records[i].ends.as_ref() else {
                        return false;
                    };
                    let edited_here = end
                        .as_ref()
                        .is_some_and(|(side, hash)| ends.of(*side) != hash);
                    let route_moved = match (peer.as_ref(), ends.producer_commit.as_deref()) {
                        (Some(peer), Some(read_at)) => peer.dirty || peer.commit != read_at,
                        _ => false,
                    };
                    edited_here || route_moved
                };
                // An answer read across two repositories cannot be re-read
                // here at its other end, so an edit there goes unseen. It
                // keeps holding back what it held back when read, and holds
                // back no mismatch it did not: that one is about code the
                // answer never read.
                let compiler_mismatch =
                    compiler_class(outcome) == Some(CompilerClass::Incompatible);
                let would_newly_hold = |i: usize| {
                    compiler_mismatch
                        && records[i].ends.is_some()
                        && !records[i].held_back
                        && matches!(
                            records[i].answer,
                            PairAnswer::Compatible | PairAnswer::CannotTell
                        )
                };
                at_call
                    .iter()
                    .partition(|&&i| records[i].fresh && !moved(i) && !would_newly_hold(i))
            }
        };
        let stale = if fresh.is_empty() { stale } else { Vec::new() };
        let ambiguous = if fresh.is_empty() {
            ambiguous
        } else {
            Vec::new()
        };
        let call = AnswerCall {
            file: crate::analyzer::strip_ci_workspace_prefix(&outcome.consumer_file).to_string(),
            line: outcome.consumer_line,
        };

        let class = compiler_class(outcome);
        let effect = match class {
            None => {
                counts.not_judgeable += 1;
                None
            }
            Some(class) => judge(outcome, class, records, &fresh, &stale, &mut counts),
        };

        if matches!(binding, Binding::Keys(_)) {
            let held_back = effect == Some(Effect::HeldBack);
            for &i in &fresh {
                let copies = bound
                    .entry((outcome.consumer_service.clone(), i))
                    .or_default();
                // Two manifest pairs at one call share a packet: the record
                // held back what either of them held back.
                let copy = copies.entry(call.clone()).or_insert_with(|| {
                    let mut record = records[i].clone();
                    record.call = call.clone();
                    record.held_back = false;
                    record
                });
                copy.fresh = true;
                if let Binding::Keys(keys) = binding {
                    copy.ends = keys.ends.clone();
                }
                copy.held_back |= held_back;
            }
            for &i in &stale {
                bound
                    .entry((outcome.consumer_service.clone(), i))
                    .or_default()
                    .entry(call.clone())
                    .or_insert_with(|| {
                        let mut record = records[i].clone();
                        record.call = call.clone();
                        record.fresh = false;
                        record
                    });
            }
            // Written at each call it could not be told from, holding back
            // nothing, so a reader by stored flags reads what this run did.
            for &i in &ambiguous {
                bound
                    .entry((outcome.consumer_service.clone(), i))
                    .or_default()
                    .entry(call.clone())
                    .or_insert_with(|| {
                        let mut record = records[i].clone();
                        record.call = call.clone();
                        record.fresh = false;
                        record.held_back = false;
                        record
                    });
            }
        }
        if matches!(binding, Binding::Flags(..)) {
            // This run could not re-hash these: they keep the flags they came
            // with, but for an answer whose end here was edited, now stale.
            for &i in fresh.iter().chain(&stale) {
                let is_fresh = fresh.contains(&i);
                bound
                    .entry((outcome.consumer_service.clone(), i))
                    .or_default()
                    .entry(records[i].call.clone())
                    .or_insert_with(|| {
                        let mut record = records[i].clone();
                        record.fresh &= is_fresh;
                        record
                    });
            }
        }
    }

    // The records each service read against its sources, pruned and capped.
    let mut records_out: BTreeMap<String, Kept> = BTreeMap::new();
    if reads_disk {
        for (service, records) in &answers.by_service {
            if !in_checkout.contains(service) {
                continue;
            }
            let now: Vec<StoredPairJudgement> = records
                .iter()
                .enumerate()
                .flat_map(|(i, record)| match bound.remove(&(service.clone(), i)) {
                    Some(copies) => copies.into_values().collect::<Vec<_>>(),
                    None => {
                        let mut record = record.clone();
                        record.fresh = false;
                        vec![record]
                    }
                })
                .collect();
            let kept = prune(now);
            counts.kept += kept.records.len();
            counts.not_listed += kept.not_listed as usize;
            records_out.insert(service.clone(), kept);
        }
    }
    counts.ms = started.elapsed().as_millis();
    Applied {
        counts,
        records: records_out,
    }
}

/// One outcome's row of the apply table. Returns the effect it recorded.
fn judge(
    outcome: &mut PairCheckOutcome,
    class: CompilerClass,
    records: &[StoredPairJudgement],
    fresh: &[usize],
    stale: &[usize],
    counts: &mut ApplyCounts,
) -> Option<Effect> {
    let read: Vec<&StoredPairJudgement> = fresh
        .iter()
        .map(|&i| &records[i])
        .filter(|r| r.answer != PairAnswer::Unparsed)
        .collect();
    if !fresh.is_empty() && read.is_empty() {
        counts.unparsed += 1;
        return None;
    }
    if read.is_empty() {
        // Stale only. It never makes a verdict, and holds back only what it
        // held back while fresh.
        let held = stale
            .iter()
            .map(|&i| &records[i])
            .find(|r| r.held_back && r.answer != PairAnswer::Unparsed);
        return match (class, held) {
            (CompilerClass::Incompatible, Some(record)) => {
                let compiler = CompilerVerdict::of(outcome);
                hold_back(outcome, MODEL_READ_STALE);
                outcome.judgement = Some(PairJudgement {
                    answer: record.answer,
                    reason: cut(&record.reason),
                    effect: Effect::HeldBack,
                    fresh: false,
                    compiler,
                });
                counts.read_stale += 1;
                Some(Effect::HeldBack)
            }
            _ => {
                if !stale.is_empty() {
                    counts.stale_unused += 1;
                }
                None
            }
        };
    }
    // Two fresh answers that disagree count as CANNOT_TELL.
    let answers: BTreeSet<PairAnswer> = read.iter().map(|r| r.answer).collect();
    let answer = if answers.len() == 1 {
        read[0].answer
    } else {
        PairAnswer::CannotTell
    };
    let reason = read
        .iter()
        .find(|r| r.answer == answer)
        .map_or_else(String::new, |r| cut(&r.reason));
    let compiler = CompilerVerdict::of(outcome);
    let effect = match (class, answer) {
        (CompilerClass::Open, PairAnswer::Compatible) => {
            outcome.bucket = VerdictBucket::Compatible;
            outcome.gate = None;
            outcome.resolved = false;
            outcome.unresolved_reason = Some(super::reason_sentence(MODEL_JUDGED).to_string());
            Effect::Decided
        }
        (CompilerClass::Open, PairAnswer::Incompatible) => {
            let sentence = super::reason_sentence(MODEL_JUDGED).to_string();
            outcome.bucket = VerdictBucket::Incompatible;
            outcome.gate = None;
            outcome.diagnostic = Some(sentence.clone());
            outcome.resolved = false;
            outcome.unresolved_reason = Some(sentence);
            outcome.consumer_reads.clear();
            Effect::Decided
        }
        (CompilerClass::Incompatible, PairAnswer::Incompatible) => Effect::Agreed,
        (CompilerClass::Incompatible, PairAnswer::Compatible) => {
            hold_back(outcome, MODEL_DISAGREES);
            Effect::HeldBack
        }
        (CompilerClass::Incompatible, PairAnswer::CannotTell) => {
            hold_back(outcome, MODEL_UNCONFIRMED);
            Effect::HeldBack
        }
        (CompilerClass::Open, _) => Effect::None,
        (_, PairAnswer::Unparsed) => unreachable!("unparsed answers are filtered above"),
    };
    match effect {
        Effect::Decided => counts.decided += 1,
        Effect::Agreed => counts.agreed += 1,
        Effect::HeldBack => counts.held_back += 1,
        Effect::None => counts.no_effect += 1,
    }
    outcome.judgement = Some(PairJudgement {
        answer,
        reason,
        effect,
        fresh: true,
        compiler,
    });
    Some(effect)
}

/// Publish a compiler mismatch as unverifiable, saying why, as the
/// same-service hold-back does: what the check found stays the diagnostic
/// for the log; notes and the consumer's lines are cleared.
fn hold_back(outcome: &mut PairCheckOutcome, word: &str) {
    outcome.bucket = VerdictBucket::Unverifiable;
    outcome.diagnostic = outcome.diagnostic.take().filter(|found| !found.is_empty());
    outcome.resolved = false;
    outcome.unresolved_reason = Some(super::reason_sentence(word).to_string());
    outcome.notes.clear();
    outcome.consumer_reads.clear();
}

fn cut(reason: &str) -> String {
    let line = reason.lines().next().unwrap_or_default().trim();
    line.chars().take(MAX_REASON_CHARS).collect()
}

/// Keep the fresh records, plus at most [`MAX_STALE_PER_KEY`] stale ones for
/// each `stale_key` that has no fresh record (F-A prune), counted per call a
/// stale record was restamped to, then the cap.
fn prune(records: Vec<StoredPairJudgement>) -> Kept {
    let fresh_keys: HashSet<String> = records
        .iter()
        .filter(|r| r.fresh)
        .map(|r| r.stale_key.clone())
        .collect();
    let mut seen: BTreeSet<StoredPairJudgement> = BTreeSet::new();
    let mut stale_per_key: HashMap<(String, AnswerCall), usize> = HashMap::new();
    let mut fresh: Vec<StoredPairJudgement> = Vec::new();
    let mut stale: Vec<StoredPairJudgement> = Vec::new();
    for mut record in records {
        record.service = None;
        if !seen.insert(record.clone()) {
            continue;
        }
        if record.fresh {
            fresh.push(record);
        } else if !fresh_keys.contains(&record.stale_key) {
            let count = stale_per_key
                .entry((record.stale_key.clone(), record.call.clone()))
                .or_default();
            if *count < MAX_STALE_PER_KEY {
                *count += 1;
                stale.push(record);
            }
        }
    }
    let order = |a: &StoredPairJudgement, b: &StoredPairJudgement| {
        (&a.call, &a.pair_id, &a.packet_sha256, &a.stale_key).cmp(&(
            &b.call,
            &b.pair_id,
            &b.packet_sha256,
            &b.stale_key,
        ))
    };
    fresh.sort_by(order);
    stale.sort_by(order);
    let mut records = fresh;
    records.extend(stale);
    let not_listed = records.len().saturating_sub(MAX_PER_SERVICE);
    records.truncate(MAX_PER_SERVICE);
    Kept {
        records,
        not_listed: u32::try_from(not_listed).unwrap_or(u32::MAX),
    }
}

/// Write each service's records from this run's apply on its payload,
/// carried payloads included. A service the apply did not read against its
/// sources keeps what it carried in.
pub(crate) fn attach(payloads: &mut [CloudRepoData], records: &BTreeMap<String, Kept>) {
    for payload in payloads.iter_mut() {
        let Some(kept) = records.get(service_id(payload)) else {
            continue;
        };
        payload.pair_judgements = (!kept.records.is_empty()).then(|| kept.records.clone());
        payload.pair_judgements_not_listed = (kept.not_listed > 0).then_some(kept.not_listed);
    }
}

/// One line for the run log: counts only.
pub(crate) fn summary_line(counts: &ApplyCounts) -> String {
    format!(
        "pair judge: {} decided, {} agreed, {} held back ({} by a stale read), {} moved nothing, \
         {} unparsed, {} stale unused, {} not judgeable, {} without a packet, {} by stored \
         flags; {} kept, {} not listed; {} ms",
        counts.decided,
        counts.agreed,
        counts.held_back + counts.read_stale,
        counts.read_stale,
        counts.no_effect,
        counts.unparsed,
        counts.stale_unused,
        counts.not_judgeable,
        counts.no_packet,
        counts.by_stored_flags,
        counts.kept,
        counts.not_listed,
        counts.ms,
    )
}

/// The compiler's view of every outcome, or `None` when no answer changed
/// any (then `outcomes` already is it). A reader of the compiler view writes
/// `let outcomes = compiler_views(outcomes); let outcomes =
/// outcomes.as_deref().unwrap_or(given);`.
pub(crate) fn compiler_views(outcomes: &[PairCheckOutcome]) -> Option<Vec<PairCheckOutcome>> {
    outcomes
        .iter()
        .any(|outcome| outcome.judgement.is_some())
        .then(|| {
            outcomes
                .iter()
                .map(|outcome| outcome.compiler_view().into_owned())
                .collect()
        })
}

impl PairCheckOutcome {
    /// The outcome as the compiler published it, before any answer: what the
    /// type queue, the pair queue and the settle store read (D9).
    pub(crate) fn compiler_view(&self) -> std::borrow::Cow<'_, PairCheckOutcome> {
        match &self.judgement {
            None => std::borrow::Cow::Borrowed(self),
            Some(judgement) => {
                let mut outcome = self.clone();
                judgement.compiler.restore(&mut outcome);
                outcome.judgement = None;
                std::borrow::Cow::Owned(outcome)
            }
        }
    }
}

#[cfg(test)]
mod tests;
