//! Which manifest aliases a pull request's change can reach, per service
//! (carrick#3102).
//!
//! A pull request scan reads main's type-reach record for each service
//! (carrick#3101) and decides, before its type stage, whether the service is
//! re-typed whole or only in part: [`ReachDecision::Whole`] with the reason,
//! or [`ReachDecision::Partial`] with the aliases the change reaches and the
//! ones it cannot. Every reason to re-type whole fails closed: a missed type
//! is a missed break. A changed repo input (a manifest, a lockfile, a
//! `.gitignore`) is one such reason unless it moves nothing the service
//! types: the scope plan's rulings (`change_scope::RuledOut`) or a change
//! that moves no package keep reach (carrick#3126).
//!
//! The decision is logged, dumped (`CARRICK_TYPE_REACH_DUMP`) and kept for
//! the run (`type_compat_v2::record_type_reach`). A pull request run acts on
//! it: a service no change reaches keeps main's types (carrick#3103), and a
//! partly reached one types only its reached aliases while main's types stand
//! in for the rest ([`ReachedOnly`], carrick#3105).

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use serde::Serialize;

use crate::change_scope::{Reason, Scope};
use crate::cloud_storage::{
    CaptureStubArtifact, CloudRepoData, ScannerBuild, TYPE_REACH_RECORD_VERSION, TypeManifestEntry,
    TypeReachRecord,
};
use crate::services::type_sidecar::{ReachAnswer, ReachChange, Reached};

/// `off` re-types every service whole: the A/B control for carrick#3102 to
/// carrick#3105. Read per service. Deleted once carrick#3103's compare replay
/// has passed on a release.
pub(crate) const TYPE_REACH_ENV: &str = "CARRICK_TYPE_REACH";

/// A directory: each service's decision is written there as
/// `<service>.json`, for the truth replay to read.
pub(crate) const TYPE_REACH_DUMP_ENV: &str = "CARRICK_TYPE_REACH_DUMP";

/// Whether this run's environment turns the decision off.
pub(crate) fn turned_off() -> bool {
    std::env::var(TYPE_REACH_ENV).is_ok_and(|value| value.trim() == "off")
}

/// What a pull request scan re-types of one service.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "decision", rename_all = "snake_case")]
pub(crate) enum ReachDecision {
    /// Every alias, for `reason`.
    Whole { reason: String },
    /// The aliases of this run's manifest the change can reach, and the
    /// ones it cannot.
    Partial {
        reached: BTreeSet<String>,
        unreached: BTreeSet<String>,
        /// The aliases this run asks the compiler engine about that no
        /// manifest row of this run holds (a call to an operation no service
        /// here serves, asked at its own call), and that the change cannot
        /// reach: every file their requests name is unreached. Their answers
        /// make no row, so a partial type stage leaves them unasked
        /// (carrick#3105). Anything not proven unreached is asked.
        #[serde(skip_serializing_if = "BTreeSet::is_empty")]
        unread_asks: BTreeSet<String>,
    },
}

impl ReachDecision {
    /// Whether no alias of the service is reached and at least one is
    /// unreached: the case where main's types stand in for the service's
    /// type stage (carrick#3103). An unreached alias has a twin in main's
    /// manifest with the same row key.
    pub fn keeps_main_types(&self) -> bool {
        matches!(
            self,
            ReachDecision::Partial { reached, unreached, .. }
                if reached.is_empty() && !unreached.is_empty()
        )
    }

    /// The aliases whose requests a pull request run's type stage leaves
    /// unsent, when it types only what the change reaches (carrick#3105):
    /// the unreached aliases, whose rows and types come from main's stored
    /// generation, and the asks no row holds that the change cannot reach.
    /// `None` when every request is sent (a whole decision, or nothing is
    /// left out) or when the service keeps main's types whole
    /// ([`Self::keeps_main_types`]). A request is left out by its base alias
    /// ([`base_alias`]).
    pub fn unsent(&self) -> Option<BTreeSet<String>> {
        if self.keeps_main_types() {
            return None;
        }
        let ReachDecision::Partial {
            unreached,
            unread_asks,
            ..
        } = self
        else {
            return None;
        };
        let unsent: BTreeSet<String> = unreached.union(unread_asks).cloned().collect();
        (!unsent.is_empty()).then_some(unsent)
    }

    /// The aliases a [`Self::keeps_main_types`] decision keeps.
    pub fn kept_aliases(&self) -> usize {
        match self {
            ReachDecision::Partial { unreached, .. } => unreached.len(),
            ReachDecision::Whole { .. } => 0,
        }
    }

    fn whole(reason: impl Into<String>) -> Self {
        ReachDecision::Whole {
            reason: reason.into(),
        }
    }
}

/// One alias of this run's manifest, as the decision read it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub(crate) struct AliasReach {
    pub alias: String,
    /// The protocol and operation of its first manifest row, for whoever
    /// reads the dump.
    pub protocol: crate::operation::Protocol,
    pub operation: String,
    /// Main's manifest holds the alias with the same row key.
    pub on_main: bool,
    pub key_files: BTreeSet<String>,
    pub reached: bool,
}

/// A service's decision with what it was read from: the dump's body.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub(crate) struct Decided {
    #[serde(flatten)]
    pub decision: ReachDecision,
    /// Every changed path, relative to the scan root.
    pub changed: Vec<String>,
    /// R: the walk's reached files and every changed path.
    pub reached_files: BTreeSet<String>,
    pub aliases: Vec<AliasReach>,
    /// The repo input (relative to the top level) that decided `repo_input`,
    /// so a `.gitignore` miss and a manifest miss read apart in the dump.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub whole_by: Option<String>,
}

impl Decided {
    fn whole(reason: impl Into<String>) -> Self {
        Decided {
            decision: ReachDecision::whole(reason),
            changed: Vec::new(),
            reached_files: BTreeSet::new(),
            aliases: Vec::new(),
            whole_by: None,
        }
    }

    /// The one info line a service's decision gets.
    pub fn line(&self, service: &str) -> String {
        match &self.decision {
            ReachDecision::Whole { reason } => format!("type_reach: {service} whole ({reason})"),
            ReachDecision::Partial {
                reached,
                unreached,
                unread_asks,
            } => {
                let asks = if unread_asks.is_empty() {
                    String::new()
                } else {
                    format!(", {} unrowed asks unreached", unread_asks.len())
                };
                format!(
                    "type_reach: {service} {} of {} aliases reached ({} files reached, {} changed{asks})",
                    reached.len(),
                    reached.len() + unreached.len(),
                    self.reached_files.len(),
                    self.changed.len()
                )
            }
        }
    }
}

/// What is known before any change is read. Every field is this run's, or
/// main's stored generation of the service.
pub(crate) struct Gate<'a> {
    pub off: bool,
    pub stored: Option<&'a CloudRepoData>,
    /// This binary's build ([`ScannerBuild::current`]).
    pub this_build: Option<ScannerBuild>,
    pub cache_version: u32,
    /// This run's carrick.json entry for the service, serialised as a blob
    /// stores it.
    pub config_json: Option<&'a str>,
    /// Main's type-reach record of the service.
    pub record: Option<&'a TypeReachRecord>,
    /// The service's `--changed-only` scope, when the run decided scopes.
    pub scope: Option<&'a Scope>,
}

/// Whether two builds are one: the same scanner commit, or both unnamed (a
/// debug binary, carrick#2157).
pub(crate) fn same_build(a: Option<&ScannerBuild>, b: Option<&ScannerBuild>) -> bool {
    a.map(|build| &build.commit) == b.map(|build| &build.commit)
}

/// Whether `stored` was written by `this_build` in this cache format: what
/// main's generation must be for a pull request run to reuse anything of it
/// (carrick#3102, carrick#3104).
pub(crate) fn written_by_this_build(
    stored: &CloudRepoData,
    this_build: Option<&ScannerBuild>,
    cache_version: u32,
) -> bool {
    same_build(stored.scanner_build.as_ref(), this_build)
        && stored.cache_version == Some(cache_version)
}

/// The first whole-service reason that holds before the change is read,
/// in the order carrick#3102 lists them. `no_types` means main stored no
/// type rows (no stub, no manifest rows, a reach record that asked about no
/// alias), so there is nothing of main's to keep (carrick#3140).
pub(crate) fn gate_reason(gate: &Gate<'_>) -> Option<String> {
    gate_reason_of(gate, true)
}

/// [`gate_reason`], optionally without the reasons that only stop keeping
/// main's types (`types_degraded`, `no_types`). The reached files hold
/// without them: they say nothing of what a change reaches (carrick#5344).
fn gate_reason_of(gate: &Gate<'_>, keep_types: bool) -> Option<String> {
    if gate.off {
        return Some("off".to_string());
    }
    let Some(stored) = gate.stored else {
        return Some("no_stored".to_string());
    };
    if !written_by_this_build(stored, gate.this_build.as_ref(), gate.cache_version) {
        return Some("other_build".to_string());
    }
    if stored.dirty == Some(true) {
        return Some("stored_dirty".to_string());
    }
    if stored.config_json.as_deref() != gate.config_json {
        return Some("config_changed".to_string());
    }
    if keep_types && stored.types_degraded.is_some() {
        return Some("types_degraded".to_string());
    }
    if keep_types && stored.capture_stub.is_none() {
        let no_rows = stored
            .type_manifest
            .as_deref()
            .unwrap_or_default()
            .is_empty();
        let asked_no_alias = gate.record.is_some_and(|record| record.aliases.is_empty());
        return Some(
            if no_rows && asked_no_alias {
                "no_types"
            } else {
                "types_degraded"
            }
            .to_string(),
        );
    }
    let record_usable = gate.record.is_some_and(|record| {
        record.version == TYPE_REACH_RECORD_VERSION
            && same_build(record.scanner_build.as_ref(), gate.this_build.as_ref())
    });
    if !record_usable {
        return Some("no_record".to_string());
    }
    None
}

/// Whether this run's detection, guidance or extraction config differs from
/// the ones main stored, as serialised JSON. Both blobs carry them in the
/// `cached_*` fields the setup stamps.
pub(crate) fn setup_differs(stored: &CloudRepoData, this_run: &CloudRepoData) -> bool {
    !setup_difference(stored, this_run).is_empty()
}

/// Which of the `cached_*` setup fields differ between main's stored copy and
/// this run, by field name, in a fixed order; empty when none does.
pub(crate) fn setup_difference(
    stored: &CloudRepoData,
    this_run: &CloudRepoData,
) -> Vec<&'static str> {
    [
        (
            "cached_detection",
            json(&stored.cached_detection) != json(&this_run.cached_detection),
        ),
        (
            "cached_guidance",
            json(&stored.cached_guidance) != json(&this_run.cached_guidance),
        ),
        (
            "cached_extraction_config",
            json(&stored.cached_extraction_config) != json(&this_run.cached_extraction_config),
        ),
        // The type-place answers the service read (model-built index T3,
        // R23): a type read at another place is another type.
        (
            "type_places",
            json(&stored.type_places) != json(&this_run.type_places),
        ),
    ]
    .into_iter()
    .filter_map(|(field, differs)| differs.then_some(field))
    .collect()
}

/// A value as serialised JSON, `Null` when it does not serialise.
fn json<T: Serialize>(value: &T) -> serde_json::Value {
    serde_json::to_value(value).unwrap_or_default()
}

/// The files of a graph `reach_graph` wrote, or `None` when it cannot be
/// read.
pub(crate) fn graph_nodes(graph: &serde_json::Value) -> Option<BTreeSet<String>> {
    let strings = graph.get("strings")?.as_array()?;
    graph
        .get("files")?
        .as_array()?
        .iter()
        .map(|file| {
            let at = usize::try_from(file.get("p")?.as_u64()?).ok()?;
            Some(strings.get(at)?.as_str()?.to_string())
        })
        .collect()
}

/// One path changed since main's stored commit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Change {
    /// git's status letter: `A`, `D`, `M` or `T`.
    pub status: char,
    /// Relative to the repository's top level, as git names it.
    pub top: String,
    /// Relative to the scan root, as the graph and the manifest name it.
    pub path: String,
}

/// Everything the decision reads after the gate.
pub(crate) struct Inputs<'a> {
    pub gate: Gate<'a>,
    /// [`setup_differs`].
    pub setup_differs: bool,
    /// This run's manifest.
    pub manifest: &'a [TypeManifestEntry],
    /// The files of every request this run built for each alias, as the
    /// requests name them.
    pub request_files: &'a BTreeMap<String, BTreeSet<String>>,
    /// The scan root, to read manifest and request paths against.
    pub repo_path: &'a str,
}

/// How the decision reads the two sides of a change and walks it.
pub(crate) trait Walker {
    /// The text `top` (relative to the top level) had at main's commit, or
    /// `None` when this clone does not hold it.
    fn before(&self, top: &str) -> Option<String>;
    /// The text of `path` (relative to the scan root) in the working tree.
    fn after(&self, path: &str) -> String;
    /// Whether the manifests and lockfiles changed since main's commit move
    /// no package in any install root (carrick#3126).
    fn moves_no_package(&self) -> bool;
    /// The sidecar's `reach` over main's graph.
    fn walk(
        &self,
        graph: &serde_json::Value,
        changes: &[ReachChange],
    ) -> Result<ReachAnswer, String>;
}

/// Whether a change to `path` is a change to a TypeScript or JavaScript
/// source the walk reads.
fn is_source(path: &str) -> bool {
    crate::file_finder::has_source_extension(std::path::Path::new(path))
}

/// A tsconfig or jsconfig file: `.json` or `.jsonc` whose name starts with
/// `tsconfig` or `jsconfig`.
fn is_config_file(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path).to_ascii_lowercase();
    (name.starts_with("tsconfig") || name.starts_with("jsconfig"))
        && (name.ends_with(".json") || name.ends_with(".jsonc"))
}

/// A `.json` module whose changed text reaches its importers. A manifest or
/// lockfile is a package move, so it stays with the config files.
fn is_json_module(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path).to_ascii_lowercase();
    name.ends_with(".json")
        && !is_config_file(path)
        && name != "package.json"
        && name != "package-lock.json"
}

/// The files of main's graph whose imports read, directly or through other
/// files, any of `seeds`. A JSON module has no declarations to diff, so every
/// binding that originates in it counts as changed and the closure follows
/// each importer's bindings the same way. `None` when the graph cannot be read.
fn importers_closure(
    graph: &serde_json::Value,
    seeds: &BTreeSet<String>,
) -> Option<BTreeSet<String>> {
    let strings = graph.get("strings")?.as_array()?;
    let text = |at: &serde_json::Value| -> Option<&str> {
        strings.get(usize::try_from(at.as_u64()?).ok()?)?.as_str()
    };
    // Each file, with the files its bindings originate in.
    let mut reads: Vec<(String, BTreeSet<String>)> = Vec::new();
    for file in graph.get("files")?.as_array()? {
        let path = text(file.get("p")?)?.to_string();
        let mut origins = BTreeSet::new();
        for binding in file
            .get("b")
            .and_then(|b| b.as_array())
            .into_iter()
            .flatten()
        {
            let entry = binding.as_array()?;
            for pair in entry.get(2)?.as_array()?.chunks(2) {
                origins.insert(text(pair.first()?)?.to_string());
            }
        }
        reads.push((path, origins));
    }
    let mut reached = BTreeSet::new();
    let mut known: BTreeSet<&str> = seeds.iter().map(String::as_str).collect();
    loop {
        let before = known.len();
        for (path, origins) in &reads {
            if !known.contains(path.as_str()) && origins.iter().any(|o| known.contains(o.as_str()))
            {
                known.insert(path);
                reached.insert(path.clone());
            }
        }
        if known.len() == before {
            return Some(reached);
        }
    }
}

/// The alias a derived capture alias goes with: `<alias>_Unwidened`,
/// `<alias>_Mode<16 hex>` and `<alias>_ModeOther` are captured beside their
/// base (`type_compat_v2::unwidened_alias`, `type_compat_v2::mode_alias`).
pub(crate) fn base_alias(alias: &str) -> &str {
    // A model place's read is asked under its side's alias plus a suffix
    // (model-built index T3): it is sent and carried with its side.
    if let Some(base) = crate::engine::type_compat_v2::type_places::placed_side(alias) {
        return base;
    }
    if let Some(base) = alias.strip_suffix("_Unwidened") {
        return base;
    }
    if let Some(base) = alias.strip_suffix("_ModeOther") {
        return base;
    }
    if let Some((base, hash)) = alias.rsplit_once("_Mode")
        && hash.len() == 16
        && hash.bytes().all(|byte| byte.is_ascii_hexdigit())
    {
        return base;
    }
    alias
}

/// The stored record without the synthetic `Endpoint_` aliases `held` does
/// not hold, re-encoded; `None` when none goes, so the stored bytes stay as
/// they are. `held` reads each key as written. Everything but `aliases` is
/// carried over unchanged.
pub(crate) fn retain_held_aliases(
    object: &crate::cloud_storage::TypeReachObject,
    held: &dyn Fn(&str) -> bool,
) -> Option<crate::cloud_storage::TypeReachObject> {
    let mut record = crate::cloud_storage::decode_type_reach(object.gz(), object.reference())?;
    let before = record.aliases.len();
    record.aliases.retain(|alias, _| {
        !alias.starts_with(crate::type_manifest::ENDPOINT_ALIAS_PREFIX) || held(alias)
    });
    if record.aliases.len() == before {
        return None;
    }
    let value = serde_json::to_value(&record).ok()?;
    crate::cloud_storage::TypeReachObject::encode(&value).ok()
}

/// A manifest entry's row key: protocol, method and path (or the other
/// protocols' identity), role, type kind, evidence file and line.
fn row_key(entry: &TypeManifestEntry, repo_path: &str) -> String {
    format!(
        "{}|{}|{}|{}|{}",
        json(&entry.key),
        json(&entry.role),
        json(&entry.type_kind),
        relative(&entry.evidence.file_path, repo_path),
        entry.evidence.line_number
    )
}

fn relative(file: &str, repo_path: &str) -> String {
    super::repo_relative(file, repo_path)
}

/// The files a change reaches in one service (R), decided once per analysed
/// service (carrick#5344). The one answerer of "what did this change reach":
/// the type stage's alias decision reads it, and so does the run log.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum FileReach {
    /// R: the walk's reached files and every changed path, over a graph of
    /// `nodes` files.
    Reached {
        changed: Vec<String>,
        files: BTreeSet<String>,
        /// How many of `files` main's graph holds.
        in_graph: usize,
        nodes: usize,
    },
    Whole {
        reason: String,
        /// The repo input that decided `repo_input`.
        whole_by: Option<String>,
        /// How many files the change would have reached had the only whole
        /// reason (a scope or a repo input) not held. Never acted on.
        would_reach: Option<usize>,
        /// Files in main's graph, when it was read.
        nodes: Option<usize>,
    },
}

impl FileReach {
    fn whole(reason: impl Into<String>) -> Self {
        FileReach::Whole {
            reason: reason.into(),
            whole_by: None,
            would_reach: None,
            nodes: None,
        }
    }

    /// The one info line a service's reach gets.
    pub fn line(&self, service: &str) -> String {
        match self {
            FileReach::Reached {
                changed,
                in_graph,
                nodes,
                ..
            } => format!(
                "reach: {service} {in_graph} of {nodes} files reached ({} changed)",
                changed.len()
            ),
            FileReach::Whole {
                reason,
                whole_by,
                would_reach,
                nodes,
            } => {
                // A person reading the scan is never told which scope reason
                // analysed a service again; the debug line carries it.
                let reason = if reason.starts_with("scope_") {
                    "scope"
                } else {
                    reason
                };
                let mut line = match whole_by {
                    Some(by) => format!("reach: {service} whole ({reason}: {by})"),
                    None => format!("reach: {service} whole ({reason})"),
                };
                if let (Some(would), Some(nodes)) = (would_reach, nodes) {
                    line.push_str(&format!(
                        "; the change reaches {would} of {nodes} files (not acted on)"
                    ));
                }
                line
            }
        }
    }
}

/// Which files the changes of one service reach: the gate without the
/// reasons that only stop keeping types, then the scope, the changes, the
/// repo inputs and the sidecar's walk, in that order (carrick#5344). A scope
/// or repo-input reason still walks, to say what it would have reached; it
/// never turns `Whole` into `Reached`.
pub(crate) fn file_reach(
    gate: &Gate<'_>,
    changes: &Result<Vec<Change>, String>,
    walker: &dyn Walker,
) -> FileReach {
    if let Some(reason) = gate_reason_of(gate, false) {
        return FileReach::whole(reason);
    }
    // The gate let neither through without them; a graph that cannot be
    // read is no record.
    let (Some(_), Some(record)) = (gate.stored, gate.record) else {
        return FileReach::whole("no_record");
    };
    let Some(nodes) = graph_nodes(&record.graph) else {
        return FileReach::whole("no_record");
    };
    let whole =
        |reason: String, whole_by: Option<String>, would_reach: Option<usize>| FileReach::Whole {
            reason,
            whole_by,
            would_reach,
            nodes: Some(nodes.len()),
        };
    // The first whole reason that still lets the walk run, for its count. A
    // scope that analysed the service for a changed repo input is no reason of
    // its own: the loop below judges each repo input (a schema file the
    // program does not import reaches nothing), and the graph check below
    // keeps a non-source file the program does import whole.
    let mut pending: Option<(String, Option<String>)> = None;
    if let Some(Scope::Analysed { reason, .. }) = gate.scope
        && !matches!(reason, Reason::InputsChanged | Reason::RepoInputChanged)
    {
        pending = Some((format!("scope_{}", reason.as_str()), None));
    }
    let changed = match changes {
        Ok(changed) => changed,
        Err(_) => {
            return match pending {
                Some((reason, by)) => whole(reason, by, None),
                None => whole("changes_unread".to_string(), None, None),
            };
        }
    };
    // A repo input keeps reach when the scope plan ruled it out for this
    // service, or when the change moves no package at all (carrick#3126).
    let ruled_out = match gate.scope {
        Some(Scope::Analysed {
            reason: Reason::InputsChanged | Reason::RepoInputChanged,
            ruled_out,
            ..
        }) => Some(ruled_out),
        _ => None,
    };
    let mut moves_no_package = None;
    for change in changed
        .iter()
        .filter(|change| crate::change_scope::is_repo_input(&change.top))
    {
        if pending.is_some() {
            break;
        }
        let quiet = if change.top.rsplit('/').next() == Some(".gitignore") {
            ruled_out.is_some_and(|ruled| ruled.gitignores.contains(&change.top))
        } else if crate::change_scope::is_schema_file(&change.top) {
            // A schema moves no package; one the program imports is a graph
            // node and the check below keeps it whole.
            true
        } else {
            ruled_out.is_some_and(|ruled| ruled.dependencies)
                || *moves_no_package.get_or_insert_with(|| walker.moves_no_package())
        };
        if !quiet {
            pending = Some(("repo_input".to_string(), Some(change.top.clone())));
        }
    }
    let giving_up = |pending: Option<(String, Option<String>)>, reason: &str| match pending {
        Some((reason, by)) => whole(reason, by, None),
        None => whole(reason.to_string(), None, None),
    };
    // A changed JSON module in main's graph reaches its importers; any other
    // changed non-source node, and a tsconfig, stays whole. The sidecar's walk
    // answers `all` for a non-source file, so the importers come from main's
    // stored graph.
    let json_nodes: BTreeSet<String> = changed
        .iter()
        .filter(|change| {
            change.status == 'M' && is_json_module(&change.path) && nodes.contains(&change.path)
        })
        .map(|change| change.path.clone())
        .collect();
    // The first changed path that makes it whole is named, so the run log
    // says which file decided it (a tsconfig, or a non-source file the graph holds).
    if let Some(change) = changed.iter().find(|change| {
        is_config_file(&change.path)
            || (nodes.contains(&change.path)
                && !is_source(&change.path)
                && !json_nodes.contains(&change.path))
    }) {
        return match pending {
            Some(_) => giving_up(pending, "config_file"),
            None => whole("config_file".to_string(), Some(change.path.clone()), None),
        };
    }
    let json_reach = if json_nodes.is_empty() {
        BTreeSet::new()
    } else {
        match importers_closure(&record.graph, &json_nodes) {
            Some(reach) => reach,
            None => return giving_up(pending, "json_importers"),
        }
    };

    let mut walk_changes = Vec::new();
    for change in changed.iter().filter(|change| is_source(&change.path)) {
        let before = if change.status == 'A' {
            String::new()
        } else {
            match walker.before(&change.top) {
                Some(text) => text,
                None => return giving_up(pending, "before_text_missing"),
            }
        };
        let after = if change.status == 'D' {
            String::new()
        } else {
            walker.after(&change.path)
        };
        walk_changes.push(ReachChange {
            file: change.path.clone(),
            before,
            after,
        });
    }
    let mut reached_files: BTreeSet<String> =
        changed.iter().map(|change| change.path.clone()).collect();
    reached_files.extend(json_reach);
    if !walk_changes.is_empty() {
        let answer = match walker.walk(&record.graph, &walk_changes) {
            Ok(answer) => answer,
            Err(_) => return giving_up(pending, "sidecar"),
        };
        let files = match answer.reached {
            Reached::All => return giving_up(pending, "walk_all"),
            Reached::Files(files) => files,
        };
        // A file main's graph does not hold may still be in the service's
        // program (an added script or augmentation the tsconfig includes),
        // so an added one widens as a node does.
        let added: BTreeSet<&str> = changed
            .iter()
            .filter(|change| change.status == 'A')
            .map(|change| change.path.as_str())
            .collect();
        if answer
            .augmented
            .iter()
            .any(|file| nodes.contains(file) || added.contains(file.as_str()))
        {
            return giving_up(pending, "augmentation");
        }
        reached_files.extend(files);
    }
    // The change listing spans the whole scan root, so the share the log
    // prints counts the service's own files: the ones its graph holds.
    let in_graph = reached_files
        .iter()
        .filter(|file| nodes.contains(*file))
        .count();
    match pending {
        Some((reason, by)) => whole(reason, by, Some(in_graph)),
        None => FileReach::Reached {
            changed: changed.iter().map(|change| change.path.clone()).collect(),
            files: reached_files,
            in_graph,
            nodes: nodes.len(),
        },
    }
}

/// The decision for one service, over the reached files decided for it.
pub(crate) fn decide_with(inputs: &Inputs<'_>, files: &FileReach) -> Decided {
    if let Some(reason) = gate_reason(&inputs.gate) {
        return Decided::whole(reason);
    }
    // The gate let neither through without them; a graph that cannot be
    // read is no record.
    let (Some(stored), Some(record)) = (inputs.gate.stored, inputs.gate.record) else {
        return Decided::whole("no_record");
    };
    if graph_nodes(&record.graph).is_none() {
        return Decided::whole("no_record");
    }
    if inputs.setup_differs {
        return Decided::whole("setup_differs");
    }
    let (changed, reached_files) = match files {
        FileReach::Whole {
            reason, whole_by, ..
        } => {
            return Decided {
                whole_by: whole_by.clone(),
                ..Decided::whole(reason.clone())
            };
        }
        FileReach::Reached { changed, files, .. } => (changed, files.clone()),
    };

    let repo_path = inputs.repo_path;
    let mut main_keys: BTreeMap<&str, BTreeSet<String>> = BTreeMap::new();
    // A main row that lost its type for a passing reason is no answer to
    // stand in: the pull request reads the alias again (carrick#5773).
    let mut main_passing: BTreeSet<&str> = BTreeSet::new();
    for entry in stored.type_manifest.as_deref().unwrap_or_default() {
        if crate::passing_loss::row_is_passing(entry) {
            main_passing.insert(base_alias(&entry.type_alias));
        }
        main_keys
            .entry(entry.type_alias.as_str())
            .or_default()
            .insert(row_key(entry, repo_path));
    }
    let mut this_keys: BTreeMap<&str, BTreeSet<String>> = BTreeMap::new();
    let mut key_files: BTreeMap<&str, BTreeSet<String>> = BTreeMap::new();
    let mut operations: BTreeMap<&str, &crate::operation::OperationKey> = BTreeMap::new();
    for entry in inputs.manifest {
        let alias = entry.type_alias.as_str();
        operations.entry(alias).or_insert(&entry.key);
        this_keys
            .entry(alias)
            .or_default()
            .insert(row_key(entry, repo_path));
        let files = key_files.entry(alias).or_default();
        files.insert(relative(&entry.file_path, repo_path));
        files.insert(relative(&entry.evidence.file_path, repo_path));
    }
    // This run's requests and main's record: a derived capture alias goes
    // with its base.
    let requested = inputs
        .request_files
        .iter()
        .map(|(alias, files)| (alias, files.iter().collect::<Vec<_>>()))
        .chain(
            record
                .aliases
                .iter()
                .map(|(alias, files)| (alias, files.iter().collect::<Vec<_>>())),
        );
    for (alias, files) in requested {
        if let Some(own) = key_files.get_mut(base_alias(alias)) {
            own.extend(files.into_iter().map(|file| relative(file, repo_path)));
        }
    }

    let mut aliases = Vec::new();
    let mut reached = BTreeSet::new();
    let mut unreached = BTreeSet::new();
    for (alias, keys) in &this_keys {
        let on_main = main_keys
            .get(alias)
            .is_some_and(|main| keys.is_subset(main));
        let files = key_files.remove(alias).unwrap_or_default();
        let is_reached = !on_main
            || main_passing.contains(alias)
            || files.iter().any(|file| reached_files.contains(file));
        if is_reached {
            reached.insert(alias.to_string());
        } else {
            unreached.insert(alias.to_string());
        }
        let operation = operations[alias];
        aliases.push(AliasReach {
            alias: alias.to_string(),
            protocol: operation.protocol(),
            operation: operation.to_string(),
            on_main,
            key_files: files,
            reached: is_reached,
        });
    }
    // An ask no manifest row of this run holds (a call to an operation no
    // service here serves) makes no row, so main holds nothing for it
    // either: it is judged by its requests' files alone, and left unasked
    // only when every one of them is unreached. A request with no file is
    // never proven unreached.
    let mut ask_files: BTreeMap<&str, Vec<String>> = BTreeMap::new();
    for (alias, files) in inputs.request_files {
        let base = base_alias(alias);
        if this_keys.contains_key(base) {
            continue;
        }
        let entry = ask_files.entry(base).or_default();
        if files.is_empty() {
            entry.push(String::new());
        }
        entry.extend(files.iter().map(|file| relative(file, repo_path)));
    }
    let unread_asks = ask_files
        .into_iter()
        .filter(|(_, files)| {
            !files.is_empty()
                && files
                    .iter()
                    .all(|file| !file.is_empty() && !reached_files.contains(file))
        })
        .map(|(alias, _)| alias.to_string())
        .collect();
    Decided {
        decision: ReachDecision::Partial {
            reached,
            unreached,
            unread_asks,
        },
        changed: changed.clone(),
        reached_files,
        aliases,
        whole_by: None,
    }
}

// ===========================================================================
// The run's side: main's records, each service's scope, the changed paths
// ===========================================================================

/// What a pull request run reads once and hands each service's analysis.
pub(crate) struct ReachRun {
    /// Main's type-reach records, by service id
    /// (the blob's `service_name`, else its `repo_name`).
    pub records: std::collections::HashMap<String, TypeReachRecord>,
    /// Each analysed service's `--changed-only` scope, by its analysed
    /// index; empty when the run decided none.
    pub scopes: Vec<Option<Scope>>,
    pub changes: std::sync::Arc<crate::change_scope::ChangedSince>,
    /// Whether this is a pull request run: only one acts on the reach (the
    /// type stage's alias decision). A push run decides and logs it
    /// (carrick#5344).
    pub pr_run: bool,
    /// The commit a pull request run's tree is based on, for the reach line's
    /// "own diff or only the gap" note; `None` on a push run.
    pub pr_base: Option<String>,
    /// The scan root relative to the repository's top level (`""` when they
    /// are one), or `None` when git named no top level.
    pub scan_prefix: Option<String>,
    /// Each service's file-level answer, by id, for the file
    /// [`TYPE_REACH_ANSWER_ENV`] names (carrick#5343).
    answers: std::sync::Mutex<BTreeMap<String, ServiceReach>>,
}

impl ReachRun {
    pub fn new(
        repo_path: &str,
        records: std::collections::HashMap<String, TypeReachRecord>,
        scopes: Vec<Option<Scope>>,
        changes: std::sync::Arc<crate::change_scope::ChangedSince>,
        pr_run: bool,
        pr_base: Option<String>,
    ) -> Self {
        let scan_prefix = crate::git_state::toplevel(repo_path).ok().and_then(|top| {
            let top = top.canonicalize().unwrap_or(top);
            let root = std::path::Path::new(repo_path)
                .canonicalize()
                .unwrap_or_else(|_| std::path::PathBuf::from(repo_path));
            let prefix = root.strip_prefix(&top).ok()?;
            Some(prefix.to_string_lossy().replace('\\', "/"))
        });
        Self {
            records,
            scopes,
            changes,
            pr_run,
            pr_base,
            scan_prefix,
            answers: std::sync::Mutex::new(BTreeMap::new()),
        }
    }

    /// The paths changed since `commit`, each named both ways.
    fn changed(&self, commit: &str) -> Result<Vec<Change>, String> {
        let prefix = self
            .scan_prefix
            .as_deref()
            .ok_or("git named no top level for the scan root")?;
        Ok(self
            .changes
            .since(commit)?
            .into_iter()
            .map(|change| Change {
                status: change.status,
                path: scan_relative(&change.path, prefix),
                top: change.path,
            })
            .collect())
    }
}

/// `top` (relative to the repository's top level) relative to a scan root
/// at `prefix` below it: stripped of the prefix when under it, else reached
/// with `..` segments, as the graph names a file outside the root.
pub(crate) fn scan_relative(top: &str, prefix: &str) -> String {
    let prefix = prefix.trim_matches('/');
    if prefix.is_empty() {
        return top.to_string();
    }
    if let Some(rest) = top
        .strip_prefix(prefix)
        .and_then(|rest| rest.strip_prefix('/'))
    {
        return rest.to_string();
    }
    let up = prefix.split('/').count();
    format!("{}{top}", "../".repeat(up))
}

/// One service's share of a [`ReachRun`].
#[derive(Clone, Copy)]
pub(crate) struct ReachContext<'a> {
    pub run: &'a ReachRun,
    pub scope: Option<&'a Scope>,
}

/// The sidecar process that will type the service, and git, as a
/// [`Walker`].
struct SidecarWalker<'a> {
    sidecar: Option<&'a crate::services::type_sidecar::TypeSidecar>,
    repo_path: &'a str,
    commit: &'a str,
    changes: &'a crate::change_scope::ChangedSince,
}

impl Walker for SidecarWalker<'_> {
    fn moves_no_package(&self) -> bool {
        // No top level, no move to read: whole.
        crate::git_state::toplevel(self.repo_path)
            .ok()
            .and_then(|top| self.changes.dependency_move(self.commit, &top))
            .is_some_and(|moved| moved.moves_nothing())
    }

    fn before(&self, top: &str) -> Option<String> {
        crate::git_state::file_at_commit(self.repo_path, self.commit, top)
    }

    fn after(&self, path: &str) -> String {
        // An unreadable file is walked as deleted, which reaches at least
        // what any edit of it could.
        std::fs::read_to_string(std::path::Path::new(self.repo_path).join(path)).unwrap_or_default()
    }

    fn walk(
        &self,
        graph: &serde_json::Value,
        changes: &[ReachChange],
    ) -> Result<ReachAnswer, String> {
        let sidecar = self.sidecar.ok_or("no type sidecar for the service")?;
        // The type stage waits for the same process next; a wait already
        // over returns at once.
        sidecar
            .wait_ready(crate::services::type_sidecar::ready_budget())
            .map_err(|e| e.to_string())?;
        sidecar.reach(graph, changes).map_err(|e| e.to_string())
    }
}

/// One service's facts for [`decide_service`].
pub(crate) struct ServiceFacts<'a> {
    /// The id the record and the registry key it by.
    pub id: &'a str,
    /// The name its log lines carry.
    pub label: &'a str,
    pub config: &'a crate::config::Config,
    pub stored: Option<&'a CloudRepoData>,
    pub repo_path: &'a str,
}

fn gate_of<'a>(
    context: ReachContext<'a>,
    facts: &ServiceFacts<'a>,
    config_json: Option<&'a str>,
) -> Gate<'a> {
    Gate {
        off: turned_off(),
        stored: facts.stored,
        this_build: ScannerBuild::current(),
        cache_version: crate::engine::CACHE_VERSION,
        config_json,
        record: context.run.records.get(facts.id),
        scope: context.scope,
    }
}

/// Decide, log, dump and keep one service's decision, just before its type
/// stage. `this_run` is its payload so far: the setup it stamped and the
/// manifest it built. `request_files` is every request the type stage will
/// send, by alias. `started` is when the run began collecting those
/// requests: the line and the dump carry the time the decision took.
/// Returns the decision, which the caller acts on (carrick#3103).
pub(crate) fn decide_service(
    started: std::time::Instant,
    context: ReachContext<'_>,
    facts: &ServiceFacts<'_>,
    this_run: &CloudRepoData,
    request_files: &BTreeMap<String, BTreeSet<String>>,
    files: &FileReach,
) -> ReachDecision {
    let (decided, differing) = decided_of(context, facts, this_run, request_files, files);
    // Said once per service, here: which input made the reach whole.
    if !differing.is_empty() {
        tracing::info!(
            "type_reach: {} setup differs from main's stored copy in {}",
            facts.label,
            differing.join(", ")
        );
    }
    report(facts, decided, Some(started.elapsed()))
}

/// The decision [`decide_service`] acts on, and the setup inputs that
/// differ from main's stored copy. Pure: it logs, dumps and keeps nothing.
fn decided_of(
    context: ReachContext<'_>,
    facts: &ServiceFacts<'_>,
    this_run: &CloudRepoData,
    request_files: &BTreeMap<String, BTreeSet<String>>,
    files: &FileReach,
) -> (Decided, Vec<&'static str>) {
    let config_json = serde_json::to_string(facts.config).ok();
    let differing = facts
        .stored
        .map(|stored| setup_difference(stored, this_run))
        .unwrap_or_default();
    let inputs = Inputs {
        gate: gate_of(context, facts, config_json.as_deref()),
        setup_differs: !differing.is_empty(),
        manifest: this_run.type_manifest.as_deref().unwrap_or_default(),
        request_files,
        repo_path: facts.repo_path,
    };
    (decide_with(&inputs, files), differing)
}

/// What a push run's change would reach of the service's aliases, said in
/// one info line and acted on never: nothing is kept, dumped or registered,
/// so the type stage that follows is the whole one it always was. Counts
/// only. Silent when the decision would be whole.
pub(crate) fn log_would_reach(
    context: ReachContext<'_>,
    facts: &ServiceFacts<'_>,
    this_run: &CloudRepoData,
    request_files: &BTreeMap<String, BTreeSet<String>>,
    files: &FileReach,
) {
    let (decided, _) = decided_of(context, facts, this_run, request_files, files);
    if let ReachDecision::Partial {
        reached, unreached, ..
    } = &decided.decision
    {
        tracing::info!(
            "type_reach: {} would reach {} of {} aliases (not acted on)",
            facts.label,
            reached.len(),
            reached.len() + unreached.len()
        );
    }
}

/// Decide, once, which files this service's changes reach, and say it in
/// one info line (carrick#5344). Runs on push and pull request runs alike,
/// when the run has a change listing; the type stage's alias decision reads
/// the answer. `sidecar` is the process that types the service.
pub(crate) fn decide_files(
    context: ReachContext<'_>,
    facts: &ServiceFacts<'_>,
    sidecar: Option<&crate::services::type_sidecar::TypeSidecar>,
) -> FileReach {
    let started = std::time::Instant::now();
    let config_json = serde_json::to_string(facts.config).ok();
    let commit = facts
        .stored
        .map(|stored| stored.commit_hash.as_str())
        .unwrap_or_default();
    let walker = SidecarWalker {
        sidecar,
        repo_path: facts.repo_path,
        commit,
        changes: &context.run.changes,
    };
    let gate = gate_of(context, facts, config_json.as_deref());
    let files = file_reach(&gate, &context.run.changed(commit), &walker);
    context.run.answer(service_reach(&gate, &files, facts));
    log_reach_line(
        &files,
        facts.label,
        &format!(
            "{} in {} ms",
            context.run.reach_line(&files, facts.label),
            started.elapsed().as_millis()
        ),
    );
    files
}

/// What main's stored walk rows can stand in for in one service's walk
/// (walk P4).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum RowsReach {
    /// Every pre-walk check of [`file_reach`] held and every change is an
    /// added or modified file that adds no global: the service's rows differ
    /// from main's only in the files `seeds` (absolute paths) move.
    Partial { seeds: BTreeSet<PathBuf> },
    /// The whole service is walked, for this reason.
    Whole(String),
}

/// Decide, before the service's walk, whether main's stored rows can stand in
/// for the files its change does not reach (walk P4). It asks [`file_reach`]
/// with no compiler process: every check that comes before the compiler's
/// walk (the gate, the scope, the repo inputs, a config file, the stored
/// graph) is the one answerer, and a change that gets that far reaches
/// at least its own reverse import closure, which the caller computes. A
/// deleted or renamed file, a script, or a file that augments the types
/// program-wide is whole.
pub(crate) fn rows_reach(context: ReachContext<'_>, facts: &ServiceFacts<'_>) -> RowsReach {
    let config_json = serde_json::to_string(facts.config).ok();
    let commit = facts
        .stored
        .map(|stored| stored.commit_hash.as_str())
        .unwrap_or_default();
    let walker = SidecarWalker {
        sidecar: None,
        repo_path: facts.repo_path,
        commit,
        changes: &context.run.changes,
    };
    let gate = gate_of(context, facts, config_json.as_deref());
    rows_reach_with(
        &gate,
        &context.run.changed(commit),
        &walker,
        facts.repo_path,
    )
}

/// A [`Walker`] that reads as `inner` does and walks nothing: the answer
/// `file_reach` gives it, `sidecar`, says every check before the compiler's
/// walk passed.
struct NoCompiler<'a>(&'a dyn Walker);

impl Walker for NoCompiler<'_> {
    fn before(&self, top: &str) -> Option<String> {
        self.0.before(top)
    }
    fn after(&self, path: &str) -> String {
        self.0.after(path)
    }
    fn moves_no_package(&self) -> bool {
        self.0.moves_no_package()
    }
    fn walk(&self, _: &serde_json::Value, _: &[ReachChange]) -> Result<ReachAnswer, String> {
        Err("no compiler process before the walk".to_string())
    }
}

/// [`rows_reach`] over a gate, a change listing and a walker's reads.
fn rows_reach_with(
    gate: &Gate<'_>,
    changes: &Result<Vec<Change>, String>,
    walker: &dyn Walker,
    repo_path: &str,
) -> RowsReach {
    // The walk of the changed sources is the one thing it leaves undone: with
    // no process it answers `sidecar`, which is every earlier check passed.
    if let FileReach::Whole { reason, .. } = file_reach(gate, changes, &NoCompiler(walker))
        && reason != "sidecar"
    {
        return RowsReach::Whole(reason);
    }
    let Ok(changes) = changes else {
        return RowsReach::Whole("changes_unread".to_string());
    };
    if let Some(change) = changes
        .iter()
        .find(|change| !matches!(change.status, 'A' | 'M'))
    {
        return RowsReach::Whole(format!("moved_file: {}", change.path));
    }
    // An added file can take the place a specifier of an unchanged file
    // resolved to, and the scan's resolver and the compiler may then pick
    // different files: a file added beside a module or a directory of its
    // name is whole.
    if let Some(change) = changes
        .iter()
        .find(|change| change.status == 'A' && shadows_a_module(repo_path, &change.path))
    {
        return RowsReach::Whole(format!("added_file_shadows: {}", change.path));
    }
    let mut reader = crate::parser::ModuleReader::quiet();
    for change in changes.iter().filter(|change| is_source(&change.path)) {
        let path = std::path::Path::new(repo_path).join(&change.path);
        // A modified file's earlier text missing from this clone was refused
        // by the checks above; an unparsable copy is refused here.
        let before = (change.status == 'M')
            .then(|| walker.before(&change.top))
            .flatten();
        let copies = [
            ("after", Some(walker.after(&change.path))),
            ("before", before),
        ];
        for (side, text) in copies {
            let Some(text) = text else { continue };
            let label = format!("{side}:{}", change.top);
            match reader.module_shape_of_text(&path, &label, text) {
                Some(shape) if shape.is_module && !shape.augments_types => {}
                _ => return RowsReach::Whole(format!("global_declaration: {}", change.path)),
            }
        }
    }
    RowsReach::Partial {
        seeds: changes
            .iter()
            .map(|change| {
                crate::workspace_resolver::normalize(&PathBuf::from(repo_path).join(&change.path))
            })
            .collect(),
    }
}

/// Whether the file at `path` (relative to `repo_path`) sits beside a source
/// file or a directory of its own name, so that an import of that name could
/// resolve either way.
fn shadows_a_module(repo_path: &str, path: &str) -> bool {
    let file = std::path::Path::new(repo_path).join(path);
    let (Some(dir), Some(stem)) = (
        file.parent(),
        file.file_stem()
            .map(|stem| stem.to_string_lossy().into_owned()),
    ) else {
        return false;
    };
    let stem = stem.trim_end_matches(".d");
    std::fs::read_dir(dir).is_ok_and(|entries| {
        entries.filter_map(Result::ok).any(|entry| {
            let other = entry.path();
            other != file
                && other
                    .file_stem()
                    .is_some_and(|name| name.to_string_lossy().trim_end_matches(".d") == stem)
                && (other.is_dir() || crate::file_finder::has_source_extension(&other))
        })
    })
}

/// Where a changed repo input (`top`, relative to the repository's top level)
/// moved: in the pull request's own diff (`own`, the paths changed since its
/// fork point), or only in main's commits between the stored copy and the
/// merge tree.
fn input_origin(top: &str, own: &Result<Vec<String>, String>) -> &'static str {
    match own {
        Ok(paths) if paths.iter().any(|path| path == top) => "moved in the pull request's own diff",
        Ok(_) => "moved only in main's commits between the copy and the PR's base",
        Err(_) => "moved, the pull request's own diff unread",
    }
}

/// Say one service's reach where the runner's log reads it: at info, since
/// the runner log is the only record of why a service was read whole and of
/// what the change would have reached (carrick#5344).
///
/// The scope reason behind a `scope` whole is not for a person reading the
/// scan (`changed_only_test::assert_reason_only_in_the_log`): it goes to the
/// debug line, which the run log keeps.
fn log_reach_line(files: &FileReach, service: &str, line: &str) {
    if let FileReach::Whole { reason, .. } = files
        && reason.starts_with("scope_")
    {
        tracing::debug!("reach: {service} scope reason {reason}");
    }
    tracing::info!("{line}");
}

/// The reach line of a service whose analysis never reads a stored
/// generation of this build: whole, for the gate's reason.
pub(crate) fn log_whole_files(context: ReachContext<'_>, facts: &ServiceFacts<'_>) {
    let config_json = serde_json::to_string(facts.config).ok();
    let gate = gate_of(context, facts, config_json.as_deref());
    let reason = gate_reason_of(&gate, false).unwrap_or_else(|| "changes_unread".to_string());
    let files = FileReach::whole(reason);
    log_reach_line(&files, facts.label, &files.line(facts.label));
    context.run.answer(service_reach(&gate, &files, facts));
}

/// The decision of a service whose analysis does not reach the point
/// [`decide_service`] runs at: no stored generation, another cache format,
/// or a tree git could not compare. Always whole.
pub(crate) fn decide_service_whole(context: ReachContext<'_>, facts: &ServiceFacts<'_>) {
    let config_json = serde_json::to_string(facts.config).ok();
    let reason = gate_reason(&gate_of(context, facts, config_json.as_deref()))
        .unwrap_or_else(|| "changes_unread".to_string());
    report(facts, Decided::whole(reason), None);
}

/// A pull request run's type stage over only what its change reaches, in a
/// partly reached service (carrick#3105): the requests it leaves unsent, and
/// what it takes from main's stored generation instead.
pub(crate) struct ReachedOnly {
    /// The base aliases whose requests are not sent ([`ReachDecision::unsent`]).
    pub unsent: BTreeSet<String>,
    /// The unreached manifest aliases: their rows, bundle declarations and
    /// capture records are main's.
    pub carried: BTreeSet<String>,
    /// Main's stored locators of the carried consumer calls, so the check
    /// retypes them as a whole run would.
    pub carried_calls: std::collections::HashMap<String, super::type_compat_v2::CallLocator>,
    /// Main's bundle declarations of the carried aliases, as written.
    pub carried_declarations: Vec<(String, String)>,
}

/// One refusal of the next stub merge, for the tests that run the fallback
/// to a whole stage ([`ReachedOnly::take_main`]).
static REFUSE_NEXT_MERGE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Make the next stub merge refuse, once.
pub fn inject_stub_merge_refusal() {
    REFUSE_NEXT_MERGE.store(true, std::sync::atomic::Ordering::SeqCst);
}

impl ReachedOnly {
    /// The stage for `decision` against main's `stored` generation, or
    /// `None` when every request is sent, or when main's stored stub cannot
    /// stand in for the carried aliases: then the service is typed whole.
    pub fn plan(
        decision: &ReachDecision,
        stored: &CloudRepoData,
        repo_root: &std::path::Path,
    ) -> Option<Self> {
        let unsent = decision.unsent()?;
        let ReachDecision::Partial { unreached, .. } = decision else {
            return None;
        };
        if !unreached.is_empty()
            && !stored.capture_stub.as_ref().is_some_and(|stub| {
                stub.artifact_version == crate::cloud_storage::CAPTURE_ARTIFACT_VERSION
                    && capture_records(stub).is_some()
            })
        {
            tracing::info!("type_reach: main's stored stub cannot stand in; typed whole");
            return None;
        }
        // Read before any request is sent: a bundle that cannot be read is
        // no stand-in, and the service is typed whole from the start.
        let carried_declarations = match stored.bundled_types.as_deref() {
            None => Vec::new(),
            Some(bundle) => {
                let Some(declared) = crate::pr_baseline::declarations_by_name(bundle) else {
                    tracing::info!("type_reach: main's stored bundle does not parse; typed whole");
                    return None;
                };
                declared
                    .into_iter()
                    .filter(|(name, _)| unreached.contains(base_alias(name)))
                    .collect()
            }
        };
        let carried_rows: Vec<TypeManifestEntry> = stored
            .type_manifest
            .iter()
            .flatten()
            .filter(|entry| unreached.contains(base_alias(&entry.type_alias)))
            .cloned()
            .collect();
        Some(Self {
            unsent,
            carried: unreached.clone(),
            carried_calls: super::type_compat_v2::stored_call_locators(&carried_rows, repo_root),
            carried_declarations,
        })
    }

    /// Whether a request for `alias` is sent. A request with no alias is.
    pub fn sends(&self, alias: Option<&str>) -> bool {
        alias.is_none_or(|alias| !self.unsent.contains(base_alias(alias)))
    }

    /// Whether `alias` is carried from main.
    pub fn carries(&self, alias: &str) -> bool {
        self.carried.contains(base_alias(alias))
    }

    /// Put main's stored generation in for the carried aliases, once the
    /// stage and every pass that reads its answers have run: each carried
    /// manifest row becomes main's row of the same key, main's bundle
    /// declarations of them join this run's bundle, and main's stub stands
    /// in for them in this run's ([`merge_main_stub`]). `Err` names why the
    /// stub could not be merged; the caller types the service whole.
    pub fn take_main(
        &self,
        cloud_data: &mut CloudRepoData,
        stored: &CloudRepoData,
        repo_path: &str,
    ) -> Result<(), String> {
        if self.carried.is_empty() {
            return Ok(());
        }
        if REFUSE_NEXT_MERGE.swap(false, std::sync::atomic::Ordering::SeqCst) {
            return Err("a refusal was injected".to_string());
        }
        let main_stub = stored.capture_stub.as_ref().ok_or("main stored no stub")?;
        let this_stub = cloud_data
            .capture_stub
            .as_ref()
            .ok_or("this run's capture produced no stub")?;
        let merged = merge_main_stub(this_stub, main_stub, &|alias| self.carries(alias))?;
        cloud_data.capture_stub = Some(merged);
        let without_twin =
            swap_main_rows(cloud_data, stored, repo_path, &|alias| self.carries(alias));
        if without_twin > 0 {
            return Err(format!(
                "{without_twin} carried row(s) have no twin on main"
            ));
        }
        if stored.bundled_types.is_some() {
            let mut bundle = cloud_data.bundled_types.take().unwrap_or_default();
            for (name, text) in &self.carried_declarations {
                if !crate::type_manifest::dts_defines_alias(&bundle, name) {
                    if !bundle.is_empty() && !bundle.ends_with('\n') {
                        bundle.push('\n');
                    }
                    bundle.push_str(text);
                    bundle.push('\n');
                }
            }
            cloud_data.bundled_types = Some(bundle);
        }
        Ok(())
    }
}

/// The per-alias records of a stub's `carrick-manifest.json`, or `None` when
/// it holds none that parse.
fn capture_records(stub: &CaptureStubArtifact) -> Option<Vec<serde_json::Value>> {
    let text = stub.files.get(CAPTURE_MANIFEST)?;
    serde_json::from_str::<serde_json::Value>(text)
        .ok()?
        .get("aliases")?
        .as_array()
        .cloned()
}

const CAPTURE_MANIFEST: &str = "carrick-manifest.json";
const STUB_PACKAGE: &str = "package.json";
const STUB_RESOLUTION: &str = "carrick-resolution.json";
const STUB_SURFACE: &str = "types/surface.d.ts";

/// This run's stub, typed for the reached aliases, with main's stub standing
/// in for every alias `carried` holds (carrick#3105):
///
/// - main's surface declarations of the carried aliases join this run's
///   surface, word for word;
/// - every declaration file main emitted and this run did not joins at the
///   same path, so those declarations read main's tree as main's did. A
///   file both emitted is this run's: a carried alias reads only names its
///   change did not reach, which hold in either copy;
/// - main's capture records of the carried aliases join this run's, and the
///   fidelity is counted again over all of them;
/// - the dependencies are both stubs' (main's file whole when this run's
///   pins no other), and so are the recorded resolution edges.
///
/// Refused, so the service is typed whole, when the two stubs were captured
/// under another compiler, package name, checkout kind or compiler options,
/// when they pin one dependency at two versions, or when a carried alias is
/// declared by this run's stub too.
pub(crate) fn merge_main_stub(
    this: &CaptureStubArtifact,
    main: &CaptureStubArtifact,
    carried: &dyn Fn(&str) -> bool,
) -> Result<CaptureStubArtifact, String> {
    if this.artifact_version != main.artifact_version
        || this.package_name != main.package_name
        || this.ts_version != main.ts_version
        || this.bare_checkout != main.bare_checkout
    {
        return Err("the stubs were captured differently".to_string());
    }
    if this.files.get("tsconfig.snapshot.json") != main.files.get("tsconfig.snapshot.json") {
        return Err("the stubs' compiler options differ".to_string());
    }
    let mut merged = this.clone();

    // Records.
    let mut manifest: serde_json::Value = this
        .files
        .get(CAPTURE_MANIFEST)
        .and_then(|text| serde_json::from_str(text).ok())
        .ok_or("this run's capture records do not parse")?;
    let main_records = capture_records(main).ok_or("main's capture records do not parse")?;
    let records = manifest
        .get_mut("aliases")
        .and_then(serde_json::Value::as_array_mut)
        .ok_or("this run's capture records do not parse")?;
    let record_alias = |record: &serde_json::Value| {
        record
            .get("alias")
            .and_then(serde_json::Value::as_str)
            .map(str::to_string)
    };
    if records
        .iter()
        .filter_map(record_alias)
        .any(|alias| carried(&alias))
    {
        return Err("a carried alias is captured by this run too".to_string());
    }
    records.extend(
        main_records
            .into_iter()
            .filter(|record| record_alias(record).is_some_and(|alias| carried(&alias))),
    );
    let fidelity = fidelity_of(records);
    manifest["fidelity"] = fidelity;
    merged.files.insert(
        CAPTURE_MANIFEST.to_string(),
        serde_json::to_string_pretty(&manifest).map_err(|e| e.to_string())? + "\n",
    );

    // Surface.
    let this_surface = this
        .files
        .get(STUB_SURFACE)
        .ok_or("this run's stub has no surface")?;
    let this_declared = crate::pr_baseline::declarations_by_name(this_surface)
        .ok_or("this run's surface does not parse")?;
    if this_declared.iter().any(|(name, _)| carried(name)) {
        return Err("a carried alias is declared by this run's surface too".to_string());
    }
    let main_surface = main
        .files
        .get(STUB_SURFACE)
        .ok_or("main's stub has no surface")?;
    let mut surface = this_surface.clone();
    for (name, text) in crate::pr_baseline::declarations_by_name(main_surface)
        .ok_or("main's surface does not parse")?
    {
        if carried(&name) {
            if !surface.is_empty() && !surface.ends_with('\n') {
                surface.push('\n');
            }
            surface.push_str(&text);
            surface.push('\n');
        }
    }
    merged.files.insert(STUB_SURFACE.to_string(), surface);

    // Declaration files main emitted and this run did not.
    for (path, text) in &main.files {
        if path.starts_with("types/") && path != STUB_SURFACE {
            merged
                .files
                .entry(path.clone())
                .or_insert_with(|| text.clone());
        }
    }

    // Dependencies.
    let package = |stub: &CaptureStubArtifact| -> Result<serde_json::Value, String> {
        stub.files
            .get(STUB_PACKAGE)
            .and_then(|text| serde_json::from_str(text).ok())
            .ok_or_else(|| "a stub's package.json does not parse".to_string())
    };
    let (this_package, main_package) = (package(this)?, package(main)?);
    let deps = |package: &serde_json::Value| -> BTreeMap<String, serde_json::Value> {
        package
            .get("dependencies")
            .and_then(serde_json::Value::as_object)
            .map(|deps| deps.iter().map(|(k, v)| (k.clone(), v.clone())).collect())
            .unwrap_or_default()
    };
    let (this_deps, main_deps) = (deps(&this_package), deps(&main_package));
    let union = union_without_conflict(this_deps, main_deps.clone())
        .map_err(|name| format!("the stubs pin {name} at two versions"))?;
    if union == main_deps {
        merged
            .files
            .insert(STUB_PACKAGE.to_string(), main.files[STUB_PACKAGE].clone());
    } else {
        let mut package = this_package;
        package["dependencies"] = serde_json::Value::Object(union.into_iter().collect());
        merged.files.insert(
            STUB_PACKAGE.to_string(),
            serde_json::to_string_pretty(&package).map_err(|e| e.to_string())? + "\n",
        );
    }

    // Recorded resolution edges.
    match (
        this.files.get(STUB_RESOLUTION),
        main.files.get(STUB_RESOLUTION),
    ) {
        (_, None) => {}
        (None, Some(main_edges)) => {
            merged
                .files
                .insert(STUB_RESOLUTION.to_string(), main_edges.clone());
        }
        (Some(this_edges), Some(main_edges)) if this_edges == main_edges => {}
        (Some(this_edges), Some(main_edges)) => {
            let edges = |text: &str| -> Result<
                BTreeMap<String, BTreeMap<String, serde_json::Value>>,
                String,
            > {
                let parsed: serde_json::Value = serde_json::from_str(text)
                    .map_err(|_| "a stub's resolution edges do not parse")?;
                Ok(parsed
                    .get("edges")
                    .and_then(serde_json::Value::as_object)
                    .map(|edges| {
                        edges
                            .iter()
                            .map(|(parent, children)| {
                                let children = children
                                    .as_object()
                                    .map(|c| {
                                        c.iter().map(|(k, v)| (k.clone(), v.clone())).collect()
                                    })
                                    .unwrap_or_default();
                                (parent.clone(), children)
                            })
                            .collect()
                    })
                    .unwrap_or_default())
            };
            let mut all = edges(main_edges)?;
            for (parent, children) in edges(this_edges)? {
                let mine = all.remove(&parent).unwrap_or_default();
                let joined = union_without_conflict(children, mine).map_err(|name| {
                    format!("the stubs record {parent} > {name} at two versions")
                })?;
                all.insert(parent, joined);
            }
            let mut parsed: serde_json::Value = serde_json::from_str(this_edges)
                .map_err(|_| "a stub's resolution edges do not parse")?;
            parsed["edges"] = serde_json::to_value(all).map_err(|e| e.to_string())?;
            merged.files.insert(
                STUB_RESOLUTION.to_string(),
                serde_json::to_string_pretty(&parsed).map_err(|e| e.to_string())? + "\n",
            );
        }
    }
    Ok(merged)
}

/// `a` and `b` as one map, or the first key they hold at two values.
fn union_without_conflict(
    a: BTreeMap<String, serde_json::Value>,
    mut b: BTreeMap<String, serde_json::Value>,
) -> Result<BTreeMap<String, serde_json::Value>, String> {
    for (key, value) in a {
        match b.get(&key) {
            Some(other) if *other != value => return Err(key),
            _ => {
                b.insert(key, value);
            }
        }
    }
    Ok(b)
}

/// A capture's fidelity over `records`, counted as the compiler engine counts
/// it (`computeFidelity`, `src/sidecar/src/capture/index.ts`).
fn fidelity_of(records: &[serde_json::Value]) -> serde_json::Value {
    let mut by_serialization: BTreeMap<String, u64> =
        ["emitted", "node_builder", "structural_fallback"]
            .map(|k| (k.to_string(), 0))
            .into();
    let mut by_self_check: BTreeMap<String, u64> =
        ["ok", "allowlisted_external", "decayed_internal"]
            .map(|k| (k.to_string(), 0))
            .into();
    let mut by_anchor_origin: BTreeMap<String, u64> = [
        "llm-symbol",
        "deterministic-infer",
        "anchor-backfill",
        "manifest-placeholder",
        "graphql-schema",
    ]
    .map(|k| (k.to_string(), 0))
    .into();
    for record in records {
        for (field, counts) in [
            ("serialization", &mut by_serialization),
            ("self_check", &mut by_self_check),
            ("anchor_origin", &mut by_anchor_origin),
        ] {
            if let Some(value) = record.get(field).and_then(serde_json::Value::as_str) {
                *counts.entry(value.to_string()).or_default() += 1;
            }
        }
    }
    let usable = by_self_check["ok"] + by_self_check["allowlisted_external"];
    let usable_rate = if records.is_empty() {
        0.0
    } else {
        (usable as f64 / records.len() as f64 * 1000.0).round() / 1000.0
    };
    serde_json::json!({
        "total_aliases": records.len(),
        "by_serialization": by_serialization,
        "by_self_check": by_self_check,
        "by_anchor_origin": by_anchor_origin,
        "usable_rate": usable_rate,
    })
}

/// Put main's stored types in for a service no change reaches
/// (carrick#3103): its bundle, capture stub and extraction status as
/// stored, and each manifest row replaced by main's row of the same key,
/// every field. Called before the payload's paths are made repo-relative:
/// row keys read both sides through `repo_relative`, and main's rows are
/// stored repo-relative, so that sweep leaves them as they are. Returns how
/// many rows had no twin in
/// main's manifest and kept this run's row (the decision guarantees none).
pub(crate) fn keep_main_types(
    cloud_data: &mut CloudRepoData,
    stored: &CloudRepoData,
    repo_path: &str,
) -> usize {
    cloud_data.bundled_types = stored.bundled_types.clone();
    cloud_data.capture_stub = stored.capture_stub.clone();
    cloud_data.type_extraction_status = stored.type_extraction_status.clone();
    cloud_data.types_degraded = None;
    swap_main_rows(cloud_data, stored, repo_path, &|_| true)
}

/// Replace each manifest row whose alias `swapped` holds by main's row of the
/// same key, every field. Returns how many such rows had no twin in main's
/// manifest and kept this run's row.
fn swap_main_rows(
    cloud_data: &mut CloudRepoData,
    stored: &CloudRepoData,
    repo_path: &str,
    swapped: &dyn Fn(&str) -> bool,
) -> usize {
    let main_rows: BTreeMap<String, &TypeManifestEntry> = stored
        .type_manifest
        .iter()
        .flatten()
        .map(|entry| (row_key(entry, repo_path), entry))
        .collect();
    let mut without_twin = 0;
    for entry in cloud_data.type_manifest.iter_mut().flatten() {
        if !swapped(&entry.type_alias) {
            continue;
        }
        match main_rows.get(&row_key(entry, repo_path)) {
            Some(twin) => *entry = (*twin).clone(),
            None => without_twin += 1,
        }
    }
    without_twin
}

/// Say that a service typed only what its change reached and took main's
/// types for `carried` aliases (carrick#3105): one info line, and
/// `typed_reached_only` in the service's dump when the run dumps, with every
/// alias the stage sent a request for.
pub(crate) fn note_typed(id: &str, label: &str, sent: &BTreeSet<String>, carried: usize) {
    tracing::info!(
        "type_reach: {label} typed {} reached aliases, main's types for {carried}",
        sent.iter()
            .map(|alias| base_alias(alias))
            .collect::<BTreeSet<_>>()
            .len()
    );
    if !amend_dump(id, |body| {
        body["typed_reached_only"] = serde_json::json!({ "sent": sent, "carried": carried });
    }) {
        tracing::warn!("Could not add the typed aliases to the type-reach dump of service {label}");
    }
}

/// Rewrite one service's dump, when the run dumps. False when it dumps and
/// the dump could not be rewritten.
fn amend_dump(id: &str, amend: impl FnOnce(&mut serde_json::Value)) -> bool {
    let Some(dir) = std::env::var_os(TYPE_REACH_DUMP_ENV) else {
        return true;
    };
    let path = std::path::Path::new(&dir).join(format!("{}.json", id.replace(['/', '\\'], "_")));
    std::fs::read(&path)
        .ok()
        .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).ok())
        .and_then(|mut body| {
            amend(&mut body);
            serde_json::to_vec_pretty(&body).ok()
        })
        .is_some_and(|bytes| std::fs::write(&path, bytes).is_ok())
}

/// Say that a service took main's types for `aliases` unreached aliases:
/// one info line, and `kept_main_types` in the service's dump when the run
/// dumps. The dump is written by [`report`] before the type stage, so this
/// one reads what the stage actually did, not what was decided.
pub(crate) fn note_kept(id: &str, label: &str, aliases: usize) {
    tracing::info!("type_reach: {label} kept main's types (0 of {aliases} aliases reached)");
    if !amend_dump(id, |body| {
        body["kept_main_types"] = serde_json::json!(aliases)
    }) {
        tracing::warn!(
            "Could not add the kept-types count to the type-reach dump of service {label}"
        );
    }
}

fn report(
    facts: &ServiceFacts<'_>,
    decided: Decided,
    took: Option<std::time::Duration>,
) -> ReachDecision {
    let took_ms = took.map(|took| took.as_millis());
    match took_ms {
        Some(ms) => tracing::info!("{} in {ms} ms", decided.line(facts.label)),
        None => tracing::info!("{}", decided.line(facts.label)),
    }
    if let Some(dir) = std::env::var_os(TYPE_REACH_DUMP_ENV) {
        let path =
            std::path::Path::new(&dir).join(format!("{}.json", facts.id.replace(['/', '\\'], "_")));
        let body =
            serde_json::json!({ "service": facts.id, "decided": &decided, "took_ms": took_ms });
        let written = std::fs::create_dir_all(&dir).and_then(|()| {
            std::fs::write(&path, serde_json::to_vec_pretty(&body).unwrap_or_default())
        });
        if let Err(e) = written {
            tracing::warn!(
                "Could not write the type-reach dump of service {} to {} ({e})",
                facts.label,
                path.display()
            );
        }
    }
    super::type_compat_v2::record_type_reach(facts.id, decided.decision.clone());
    decided.decision
}

/// The run's one total line over every decision kept, or `None` when the
/// run decided none.
pub(crate) fn total_line(
    decisions: &std::collections::HashMap<String, ReachDecision>,
) -> Option<String> {
    if decisions.is_empty() {
        return None;
    }
    let (mut whole, mut reached, mut aliases) = (0, 0, 0);
    for decision in decisions.values() {
        match decision {
            ReachDecision::Whole { .. } => whole += 1,
            ReachDecision::Partial {
                reached: r,
                unreached,
                ..
            } => {
                reached += r.len();
                aliases += r.len() + unreached.len();
            }
        }
    }
    Some(format!(
        "type_reach: {} service(s), {whole} whole, {} partial with {reached} of {aliases} aliases reached",
        decisions.len(),
        decisions.len() - whole
    ))
}

// ===========================================================================
// The reach answer the model pass reads (carrick#5343)
// ===========================================================================

/// A file path: the scan writes every service's file-level reach there, for
/// `carrick __matched-pass --reach` to keep the types a change cannot reach.
pub(crate) const TYPE_REACH_ANSWER_ENV: &str = "CARRICK_TYPE_REACH_ANSWER";

/// The answer file's shape. Written and read only by this binary.
pub(crate) const REACH_ANSWER_VERSION: u32 = 1;

/// Every service's file-level reach on one run, from its stored generation's
/// commit (`base`) to `head`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, serde::Deserialize)]
pub struct ReachAnswerFile {
    pub version: u32,
    pub scanner_version: String,
    pub head: String,
    pub services: Vec<ServiceReach>,
}

/// One service's file-level reach: a whole-service reason, or the files of
/// its graph (`nodes`) and the ones the change reaches (`reached`), every
/// path relative to the scan root.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, serde::Deserialize)]
pub struct ServiceReach {
    pub id: String,
    /// The service's directory relative to the scan root ([`root_key`]).
    pub root: String,
    pub tsconfig: Option<String>,
    pub base: String,
    /// An open word: any reason is whole.
    pub whole: Option<String>,
    pub nodes: Vec<String>,
    pub reached: Vec<String>,
}

impl ServiceReach {
    /// Whether the change from `base` cannot reach `file`: no whole reason,
    /// the same base, a file of the service's graph and not a reached one.
    /// Anything else is reached.
    pub fn leaves(&self, base: &str, file: &str) -> bool {
        self.whole.is_none()
            && self.base == base
            && self.nodes.iter().any(|node| node == file)
            && !self.reached.iter().any(|reached| reached == file)
    }

    fn whole(facts: &ServiceFacts<'_>, base: String, reason: String) -> Self {
        ServiceReach {
            id: facts.id.to_string(),
            root: root_key(facts.repo_path, facts.config),
            tsconfig: facts.config.tsconfig.clone(),
            base,
            whole: Some(reason),
            nodes: Vec::new(),
            reached: Vec::new(),
        }
    }
}

/// A service's directory relative to the scan root, `""` for the root: the
/// key the scan's answer and the pass's service are matched on.
pub(crate) fn root_key(repo_path: &str, config: &crate::config::Config) -> String {
    let canonical =
        std::fs::canonicalize(repo_path).unwrap_or_else(|_| std::path::PathBuf::from(repo_path));
    let root = crate::engine::service_sidecar_root(repo_path, config);
    root.strip_prefix(&canonical)
        .map(|rest| rest.to_string_lossy().replace('\\', "/"))
        .unwrap_or_else(|_| root.to_string_lossy().replace('\\', "/"))
}

/// The answer for one service: the gate's whole reason, else the reached
/// files. `types_degraded` stays whole: the stored types, and so possibly
/// the graph the walk read, were not all read. `no_types` does not: main
/// stored no type rows, which says nothing of what the change reaches, and
/// the model pass reads its own types (the record's own checks follow in
/// [`file_reach`]).
fn service_reach(gate: &Gate<'_>, files: &FileReach, facts: &ServiceFacts<'_>) -> ServiceReach {
    let base = facts
        .stored
        .map(|stored| stored.commit_hash.clone())
        .unwrap_or_default();
    if let Some(reason) = gate_reason(gate).filter(|reason| reason != "no_types") {
        return ServiceReach::whole(facts, base, reason);
    }
    match files {
        FileReach::Whole { reason, .. } => ServiceReach::whole(facts, base, reason.clone()),
        FileReach::Reached { files, .. } => {
            let Some(nodes) = gate.record.and_then(|record| graph_nodes(&record.graph)) else {
                return ServiceReach::whole(facts, base, "no_record".to_string());
            };
            ServiceReach {
                whole: None,
                nodes: nodes.into_iter().collect(),
                reached: files.iter().cloned().collect(),
                ..ServiceReach::whole(facts, base, String::new())
            }
        }
    }
}

impl ReachRun {
    /// The service's reach line, with where its deciding repo input moved
    /// when this is a pull request run: in the PR's own diff, or only in
    /// main's commits since the stored copy.
    fn reach_line(&self, files: &FileReach, service: &str) -> String {
        let line = files.line(service);
        let (
            Some(base),
            FileReach::Whole {
                reason,
                whole_by: Some(input),
                ..
            },
        ) = (self.pr_base.as_deref(), files)
        else {
            return line;
        };
        if reason != "repo_input" {
            return line;
        }
        let own = self.changes.fork_point(base).and_then(|fork| {
            self.changes
                .since(&fork)
                .map(|paths| paths.into_iter().map(|change| change.path).collect())
        });
        format!("{line}; {input} {}", input_origin(input, &own))
    }

    /// Keep a service's answer for the file the run writes.
    fn answer(&self, reach: ServiceReach) {
        self.answers
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .insert(reach.id.clone(), reach);
    }

    /// The answer kept for an analysed service, `whole: setup_differs` when
    /// this run's setup differs from the stored one's and nothing earlier
    /// already made it whole.
    pub fn analysed_answer(&self, id: &str, setup_differs: bool) -> Option<ServiceReach> {
        let mut reach = self
            .answers
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .remove(id)?;
        if setup_differs && reach.whole.is_none() {
            reach.whole = Some("setup_differs".to_string());
            reach.nodes.clear();
            reach.reached.clear();
        }
        Some(reach)
    }
}

/// The walker of a carried service: the scope plan ruled that no input of
/// it changed, so there is nothing to read or walk.
struct NoChange;

impl Walker for NoChange {
    fn before(&self, _: &str) -> Option<String> {
        None
    }
    fn after(&self, _: &str) -> String {
        String::new()
    }
    fn moves_no_package(&self) -> bool {
        false
    }
    fn walk(&self, _: &serde_json::Value, _: &[ReachChange]) -> Result<ReachAnswer, String> {
        Err("a carried service has no change to walk".to_string())
    }
}

/// A carried service's answer: the same gate as an analysed one, and no
/// change, so nothing of its stored graph is reached.
pub(crate) fn carried_reach(run: &ReachRun, facts: &ServiceFacts<'_>) -> ServiceReach {
    let config_json = serde_json::to_string(facts.config).ok();
    let gate = gate_of(
        ReachContext { run, scope: None },
        facts,
        config_json.as_deref(),
    );
    let files = file_reach(&gate, &Ok(Vec::new()), &NoChange);
    service_reach(&gate, &files, facts)
}

/// Write the answer to `path`. `services` is empty when the run decided no
/// reach (no change listing, a dirty tree): the pass then reads every end.
pub(crate) fn write_answer(
    path: &std::path::Path,
    head: &str,
    services: Vec<ServiceReach>,
) -> std::io::Result<()> {
    let answer = ReachAnswerFile {
        version: REACH_ANSWER_VERSION,
        scanner_version: env!("CARGO_PKG_VERSION").to_string(),
        head: head.to_string(),
        services,
    };
    let text = serde_json::to_string(&answer).expect("the answer serializes");
    std::fs::write(path, text + "\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cloud_storage::{
        CaptureStubArtifact, ManifestRole, ManifestTypeKind, ManifestTypeState, TypeEvidence,
    };
    use crate::operation::OperationKey;
    use crate::services::type_sidecar::InferKind;
    use std::cell::RefCell;
    use std::collections::HashMap;

    const CACHE: u32 = 9;
    const CONFIG: &str = "{\"serviceName\":\"api\"}";

    fn entry(alias: &str, file: &str, line: u32) -> TypeManifestEntry {
        TypeManifestEntry {
            key: OperationKey::http("GET", format!("/{alias}")),
            role: ManifestRole::Producer,
            type_kind: ManifestTypeKind::Response,
            type_alias: alias.to_string(),
            file_path: file.to_string(),
            line_number: line,
            is_explicit: false,
            type_state: ManifestTypeState::Implicit,
            evidence: TypeEvidence {
                file_path: file.to_string(),
                span_start: None,
                span_end: None,
                expression_text: None,
                expression_line: None,
                line_number: line,
                infer_kind: InferKind::ResponseBody,
                is_explicit: false,
                type_state: ManifestTypeState::Implicit,
                value_spans: Vec::new(),
            },
            resolved_definition: None,
            expanded_definition: None,
            primary_type_symbol: None,
            defined_in: None,
            any_provenance: Vec::new(),
            unwidened_definition: None,
            unwidened_out_of_budget: false,
            response_modes: None,
            stated_values: Default::default(),
            graphql_root: None,
            v1_before_demotion: None,
            anchor_origin: None,
        }
    }

    /// Main's manifest: `A` served from `src/a.ts`, `B` from `src/b.ts`.
    fn manifest() -> Vec<TypeManifestEntry> {
        vec![entry("A", "src/a.ts", 3), entry("B", "src/b.ts", 5)]
    }

    fn stored() -> CloudRepoData {
        let mut blob: CloudRepoData = serde_json::from_value(serde_json::json!({
            "repo_name": "mono",
            "service_name": "api",
            "endpoints": [],
            "calls": [],
            "mounts": [],
            "apps": {},
            "imported_handlers": [],
            "function_definitions": {},
            "config_json": CONFIG,
            "package_json": null,
            "packages": null,
            "last_updated": "2026-10-01T00:00:00Z",
            "commit_hash": "abc123",
        }))
        .unwrap();
        blob.cache_version = Some(CACHE);
        blob.capture_stub = Some(CaptureStubArtifact {
            artifact_version: 1,
            package_name: "@carrick/api".to_string(),
            ts_version: "5.9.0".to_string(),
            bare_checkout: false,
            files: Default::default(),
        });
        blob.type_manifest = Some(manifest());
        blob
    }

    /// Main's record: its graph holds four files, one of them JSON, and
    /// `B`'s unwidened reading was asked in `src/c.ts`.
    fn record() -> TypeReachRecord {
        TypeReachRecord {
            version: TYPE_REACH_RECORD_VERSION,
            scanner_build: None,
            graph: serde_json::json!({
                "version": 1,
                "strings": ["src/a.ts", "src/b.ts", "src/types.ts", "src/data.json"],
                "files": [{ "p": 0 }, { "p": 1 }, { "p": 2 }, { "p": 3 }],
            }),
            aliases: [
                ("A".to_string(), vec!["src/a.ts".to_string()]),
                ("B".to_string(), vec!["src/b.ts".to_string()]),
                ("B_Unwidened".to_string(), vec!["src/c.ts".to_string()]),
            ]
            .into_iter()
            .collect(),
            stage_inputs: None,
            untracked: Default::default(),
        }
    }

    fn change(status: char, path: &str) -> Change {
        Change {
            status,
            top: path.to_string(),
            path: path.to_string(),
        }
    }

    /// git and the sidecar, answered from the test.
    struct Fake {
        missing_before: Vec<&'static str>,
        moves_no_package: bool,
        answer: Result<ReachAnswer, String>,
        walked: RefCell<Vec<Vec<ReachChange>>>,
    }

    impl Fake {
        fn reaching(files: &[&str]) -> Self {
            Fake {
                missing_before: Vec::new(),
                moves_no_package: false,
                answer: Ok(ReachAnswer {
                    reached: Reached::Files(files.iter().map(|f| f.to_string()).collect()),
                    augmented: Vec::new(),
                    exports_moved: false,
                }),
                walked: RefCell::new(Vec::new()),
            }
        }
    }

    impl Walker for Fake {
        fn moves_no_package(&self) -> bool {
            self.moves_no_package
        }
        fn before(&self, top: &str) -> Option<String> {
            (!self.missing_before.contains(&top)).then(|| format!("before {top}"))
        }
        fn after(&self, path: &str) -> String {
            format!("after {path}")
        }
        fn walk(
            &self,
            _graph: &serde_json::Value,
            changes: &[ReachChange],
        ) -> Result<ReachAnswer, String> {
            self.walked.borrow_mut().push(changes.to_vec());
            self.answer.clone()
        }
    }

    /// [`decide_with`] over a walk made here: the walk runs only when nothing
    /// before it already makes the service whole.
    fn decide(
        inputs: &Inputs<'_>,
        changed: &Result<Vec<Change>, String>,
        walker: &dyn Walker,
    ) -> Decided {
        let lazy = gate_reason(&inputs.gate).is_some()
            || inputs
                .gate
                .record
                .is_none_or(|record| graph_nodes(&record.graph).is_none())
            || inputs.setup_differs;
        let files = if lazy {
            FileReach::whole("unused")
        } else {
            file_reach(&inputs.gate, changed, walker)
        };
        decide_with(inputs, &files)
    }

    struct Case {
        stored: Option<CloudRepoData>,
        record: Option<TypeReachRecord>,
        this_build: Option<ScannerBuild>,
        off: bool,
        config_json: Option<&'static str>,
        scope: Option<Scope>,
        setup_differs: bool,
        changed: Result<Vec<Change>, String>,
        manifest: Vec<TypeManifestEntry>,
        request_files: BTreeMap<String, BTreeSet<String>>,
    }

    impl Case {
        /// Nothing differs from main and nothing changed.
        fn clean() -> Self {
            Case {
                stored: Some(stored()),
                record: Some(record()),
                this_build: None,
                off: false,
                config_json: Some(CONFIG),
                scope: None,
                setup_differs: false,
                changed: Ok(Vec::new()),
                manifest: manifest(),
                request_files: BTreeMap::new(),
            }
        }

        fn changing(changes: Vec<Change>) -> Self {
            Case {
                changed: Ok(changes),
                ..Case::clean()
            }
        }

        fn decide(&self, walker: &Fake) -> Decided {
            decide(
                &Inputs {
                    gate: Gate {
                        off: self.off,
                        stored: self.stored.as_ref(),
                        this_build: self.this_build.clone(),
                        cache_version: CACHE,
                        config_json: self.config_json,
                        record: self.record.as_ref(),
                        scope: self.scope.as_ref(),
                    },
                    setup_differs: self.setup_differs,
                    manifest: &self.manifest,
                    request_files: &self.request_files,
                    repo_path: "/repo",
                },
                &self.changed,
                walker,
            )
        }

        fn reason(&self, walker: &Fake) -> String {
            match self.decide(walker).decision {
                ReachDecision::Whole { reason } => reason,
                partial => panic!("expected whole, got {partial:?}"),
            }
        }
    }

    fn reached_of(decided: &Decided) -> Vec<&str> {
        match &decided.decision {
            ReachDecision::Partial { reached, .. } => reached.iter().map(String::as_str).collect(),
            whole => panic!("expected partial, got {whole:?}"),
        }
    }

    // ---- Whole, one test per reason -----------------------------------

    #[test]
    fn a_clean_tree_is_partial_with_nothing_reached() {
        let walker = Fake::reaching(&[]);
        let decided = Case::clean().decide(&walker);
        assert_eq!(reached_of(&decided), Vec::<&str>::new());
        assert!(
            walker.walked.borrow().is_empty(),
            "no source changed, no walk"
        );
    }

    #[test]
    fn off_is_whole() {
        let case = Case {
            off: true,
            ..Case::clean()
        };
        assert_eq!(case.reason(&Fake::reaching(&[])), "off");
    }

    #[test]
    fn no_stored_generation_is_whole() {
        let case = Case {
            stored: None,
            ..Case::clean()
        };
        assert_eq!(case.reason(&Fake::reaching(&[])), "no_stored");
    }

    #[test]
    fn another_scanner_build_is_whole() {
        let case = Case {
            this_build: Some(ScannerBuild {
                commit: "b".repeat(40),
                dirty: false,
            }),
            ..Case::clean()
        };
        assert_eq!(case.reason(&Fake::reaching(&[])), "other_build");
    }

    #[test]
    fn another_cache_version_is_whole() {
        let mut blob = stored();
        blob.cache_version = Some(CACHE - 1);
        let case = Case {
            stored: Some(blob),
            ..Case::clean()
        };
        assert_eq!(case.reason(&Fake::reaching(&[])), "other_build");
    }

    #[test]
    fn a_dirty_stored_generation_is_whole() {
        let mut blob = stored();
        blob.dirty = Some(true);
        let case = Case {
            stored: Some(blob),
            ..Case::clean()
        };
        assert_eq!(case.reason(&Fake::reaching(&[])), "stored_dirty");
    }

    #[test]
    fn a_changed_service_config_is_whole() {
        let case = Case {
            config_json: Some("{\"serviceName\":\"api\",\"tsconfig\":\"x.json\"}"),
            ..Case::clean()
        };
        assert_eq!(case.reason(&Fake::reaching(&[])), "config_changed");
    }

    #[test]
    fn a_stored_generation_without_its_capture_is_whole() {
        let mut blob = stored();
        blob.capture_stub = None;
        let case = Case {
            stored: Some(blob),
            ..Case::clean()
        };
        assert_eq!(case.reason(&Fake::reaching(&[])), "types_degraded");
    }

    /// Main stored nothing to type: no stub, `manifest` rows as given, and a
    /// reach record that asked about no alias.
    fn nothing_to_type(manifest: Option<Vec<TypeManifestEntry>>) -> Case {
        let mut blob = stored();
        blob.capture_stub = None;
        blob.type_manifest = manifest;
        Case {
            stored: Some(blob),
            record: Some(TypeReachRecord {
                aliases: BTreeMap::new(),
                ..record()
            }),
            manifest: Vec::new(),
            ..Case::clean()
        }
    }

    #[test]
    fn a_service_with_nothing_to_type_reads_no_types() {
        let case = nothing_to_type(Some(Vec::new()));
        assert_eq!(case.reason(&Fake::reaching(&[])), "no_types");
    }

    #[test]
    fn a_service_with_no_manifest_and_no_aliases_reads_no_types() {
        let case = nothing_to_type(None);
        assert_eq!(case.reason(&Fake::reaching(&[])), "no_types");
    }

    #[test]
    fn a_missing_stub_with_asked_aliases_stays_types_degraded() {
        let mut case = nothing_to_type(Some(Vec::new()));
        case.record = Some(record());
        assert_eq!(case.reason(&Fake::reaching(&[])), "types_degraded");
    }

    #[test]
    fn a_degraded_stamp_wins_over_nothing_to_type() {
        let mut case = nothing_to_type(Some(Vec::new()));
        case.stored.as_mut().unwrap().types_degraded =
            Some(crate::cloud_storage::TypeDegradation {
                stage: "capture".to_string(),
                detail: "out of memory".to_string(),
            });
        assert_eq!(case.reason(&Fake::reaching(&[])), "types_degraded");
    }

    impl Case {
        fn files(&self, walker: &Fake) -> FileReach {
            file_reach(
                &Gate {
                    off: self.off,
                    stored: self.stored.as_ref(),
                    this_build: self.this_build.clone(),
                    cache_version: CACHE,
                    config_json: self.config_json,
                    record: self.record.as_ref(),
                    scope: self.scope.as_ref(),
                },
                &self.changed,
                walker,
            )
        }
    }

    #[test]
    fn file_reach_ignores_the_type_keep_reasons() {
        let mut blob = stored();
        blob.types_degraded = Some(crate::cloud_storage::TypeDegradation {
            stage: "capture".to_string(),
            detail: "out of memory".to_string(),
        });
        let case = Case {
            stored: Some(blob),
            changed: Ok(vec![change('M', "src/a.ts")]),
            ..Case::clean()
        };
        let walker = Fake::reaching(&["src/a.ts", "src/b.ts"]);
        match case.files(&walker) {
            FileReach::Reached { files, changed, .. } => {
                assert_eq!(files.len(), 2);
                assert_eq!(changed, vec!["src/a.ts".to_string()]);
            }
            whole => panic!("expected reached, got {whole:?}"),
        }
        assert_eq!(case.reason(&Fake::reaching(&[])), "types_degraded");
    }

    /// The texts a change had and has, for the rows decision's reads.
    struct Texts {
        before: &'static str,
        after: &'static str,
    }

    impl Walker for Texts {
        fn moves_no_package(&self) -> bool {
            false
        }
        fn before(&self, _: &str) -> Option<String> {
            Some(self.before.to_string())
        }
        fn after(&self, _: &str) -> String {
            self.after.to_string()
        }
        fn walk(&self, _: &serde_json::Value, _: &[ReachChange]) -> Result<ReachAnswer, String> {
            panic!("the rows decision walks no compiler")
        }
    }

    fn rows_of(case: &Case, texts: &Texts) -> RowsReach {
        let gate = Gate {
            off: case.off,
            stored: case.stored.as_ref(),
            this_build: case.this_build.clone(),
            cache_version: CACHE,
            config_json: case.config_json,
            record: case.record.as_ref(),
            scope: case.scope.as_ref(),
        };
        rows_reach_with(&gate, &case.changed, texts, "/repo")
    }

    const MODULE_BEFORE: &str = "export const a = 1;\n";
    const MODULE_AFTER: &str = "export const a = 2;\n";

    /// Walk P4: an edited module is a partial walk, seeded by the edited path.
    #[test]
    fn rows_reach_is_partial_for_an_edited_module() {
        let case = Case::changing(vec![change('M', "src/a.ts"), change('A', "src/new.ts")]);
        let texts = Texts {
            before: MODULE_BEFORE,
            after: MODULE_AFTER,
        };
        assert_eq!(
            rows_of(&case, &texts),
            RowsReach::Partial {
                seeds: ["/repo/src/a.ts", "/repo/src/new.ts"]
                    .into_iter()
                    .map(PathBuf::from)
                    .collect()
            }
        );
    }

    /// Walk P4: every case the whole service is walked, as today.
    #[test]
    fn rows_reach_is_whole_when_the_change_cannot_be_proven_to_stay_in_its_closure() {
        let module = Texts {
            before: MODULE_BEFORE,
            after: MODULE_AFTER,
        };
        let whole = |case: Case, texts: &Texts| match rows_of(&case, texts) {
            RowsReach::Whole(reason) => reason,
            partial => panic!("expected whole, got {partial:?}"),
        };
        // No stored copy, or no record of its graph.
        assert_eq!(
            whole(
                Case {
                    stored: None,
                    changed: Ok(vec![change('M', "src/a.ts")]),
                    ..Case::clean()
                },
                &module
            ),
            "no_stored"
        );
        assert_eq!(
            whole(
                Case {
                    record: None,
                    changed: Ok(vec![change('M', "src/a.ts")]),
                    ..Case::clean()
                },
                &module
            ),
            "no_record"
        );
        // A changed carrick.json entry for the service.
        assert_eq!(
            whole(
                Case {
                    config_json: Some("{\"other\":true}"),
                    changed: Ok(vec![change('M', "src/a.ts")]),
                    ..Case::clean()
                },
                &module
            ),
            "config_changed"
        );
        // A manifest, a lockfile, a tsconfig.
        for path in ["package.json", "pnpm-lock.yaml", "tsconfig.json"] {
            let reason = whole(Case::changing(vec![change('M', path)]), &module);
            assert!(
                reason == "repo_input" || reason == "config_file",
                "{path}: {reason}"
            );
        }
        // A deleted or renamed file.
        for status in ['D', 'T'] {
            let reason = whole(Case::changing(vec![change(status, "src/a.ts")]), &module);
            assert!(reason.starts_with("moved_file"), "{status}: {reason}");
        }
        // A script (its top-level declarations are globals) or an augmentation,
        // on either side of the edit.
        for (before, after) in [
            (MODULE_BEFORE, "const g = 1;\n"),
            ("const g = 1;\n", MODULE_AFTER),
            (
                MODULE_BEFORE,
                "export const a = 2;\ndeclare global { interface Window { x: number } }\n",
            ),
        ] {
            let reason = whole(
                Case::changing(vec![change('M', "src/a.ts")]),
                &Texts { before, after },
            );
            assert!(reason.starts_with("global_declaration"), "{reason}");
        }
    }

    /// Walk P4: a file added beside a module or a directory of its name is
    /// whole; one added alone is partial.
    #[test]
    fn rows_reach_is_whole_for_an_added_file_that_shadows_a_module() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        std::fs::create_dir_all(root.join("src/util")).unwrap();
        for file in [
            "src/util/index.ts",
            "src/util.ts",
            "src/lonely.ts",
            "src/a.ts",
        ] {
            std::fs::write(root.join(file), MODULE_AFTER).unwrap();
        }
        let texts = Texts {
            before: MODULE_BEFORE,
            after: MODULE_AFTER,
        };
        let repo = root.to_string_lossy().into_owned();
        let rows = |path: &str| {
            let case = Case::changing(vec![change('A', path)]);
            let gate = Gate {
                off: case.off,
                stored: case.stored.as_ref(),
                this_build: case.this_build.clone(),
                cache_version: CACHE,
                config_json: case.config_json,
                record: case.record.as_ref(),
                scope: None,
            };
            rows_reach_with(&gate, &case.changed, &texts, &repo)
        };
        assert!(
            matches!(rows("src/util.ts"), RowsReach::Whole(reason) if reason.starts_with("added_file_shadows"))
        );
        assert!(matches!(rows("src/lonely.ts"), RowsReach::Partial { .. }));
    }

    #[test]
    fn the_reach_walk_runs_once_per_service() {
        let case = Case::changing(vec![change('M', "src/a.ts")]);
        let walker = Fake::reaching(&["src/a.ts"]);
        let files = case.files(&walker);
        let inputs = Inputs {
            gate: Gate {
                off: false,
                stored: case.stored.as_ref(),
                this_build: None,
                cache_version: CACHE,
                config_json: case.config_json,
                record: case.record.as_ref(),
                scope: None,
            },
            setup_differs: false,
            manifest: &case.manifest,
            request_files: &case.request_files,
            repo_path: "/repo",
        };
        reached_of(&decide_with(&inputs, &files));
        assert_eq!(walker.walked.borrow().len(), 1);
    }

    #[test]
    fn a_scope_whole_service_reports_what_it_would_reach() {
        let case = Case {
            scope: Some(Scope::Analysed {
                reason: Reason::UnresolvedImport,
                detail: "x".to_string(),
                ruled_out: Default::default(),
            }),
            changed: Ok(vec![change('M', "src/a.ts")]),
            ..Case::clean()
        };
        match case.files(&Fake::reaching(&["src/a.ts"])) {
            FileReach::Whole {
                reason,
                would_reach,
                ..
            } => {
                assert_eq!(reason, "scope_unresolved_import");
                assert_eq!(would_reach, Some(1));
            }
            reached => panic!("a scope reason never reaches: {reached:?}"),
        }
        assert_eq!(
            case.reason(&Fake::reaching(&["src/a.ts"])),
            "scope_unresolved_import"
        );
    }

    #[test]
    fn the_reach_line_is_written_at_info_without_a_scope_reason() {
        let whole = FileReach::whole("scope_stored_incomplete");
        let (terminal, file) =
            crate::logging::written_by(|| log_reach_line(&whole, "api", &whole.line("api")));
        assert!(terminal.contains("reach: api whole (scope)"), "{terminal}");
        assert!(!terminal.contains("stored_incomplete"), "{terminal}");
        assert!(file.contains("reach: api scope reason scope_stored_incomplete"));
        let plain = FileReach::whole("repo_input");
        let (terminal, _) =
            crate::logging::written_by(|| log_reach_line(&plain, "api", &plain.line("api")));
        assert!(
            terminal.contains("reach: api whole (repo_input)"),
            "{terminal}"
        );
    }

    #[test]
    fn a_whole_repo_input_line_says_where_the_input_moved() {
        let own = Ok(vec!["package.json".to_string()]);
        assert_eq!(
            input_origin("package.json", &own),
            "moved in the pull request's own diff"
        );
        assert_eq!(
            input_origin("schema.graphql", &own),
            "moved only in main's commits between the copy and the PR's base"
        );
        assert_eq!(
            input_origin("package.json", &Err("no fork".to_string())),
            "moved, the pull request's own diff unread"
        );
        // A push run has no base: the line is the plain one.
        let run = ReachRun::new(
            "/repo",
            Default::default(),
            Vec::new(),
            std::sync::Arc::new(crate::change_scope::ChangedSince::new("/repo", &[], &[])),
            false,
            None,
        );
        let whole = FileReach::Whole {
            reason: "repo_input".to_string(),
            whole_by: Some("package.json".to_string()),
            would_reach: Some(3),
            nodes: Some(40),
        };
        assert_eq!(
            run.reach_line(&whole, "api"),
            "reach: api whole (repo_input: package.json); the change reaches 3 of 40 files (not acted on)"
        );
    }

    #[test]
    fn a_degraded_stored_generation_is_whole() {
        let mut blob = stored();
        blob.types_degraded = Some(crate::cloud_storage::TypeDegradation {
            stage: "capture".to_string(),
            detail: "out of memory".to_string(),
        });
        let case = Case {
            stored: Some(blob),
            ..Case::clean()
        };
        assert_eq!(case.reason(&Fake::reaching(&[])), "types_degraded");
    }

    #[test]
    fn no_record_is_whole() {
        let case = Case {
            record: None,
            ..Case::clean()
        };
        assert_eq!(case.reason(&Fake::reaching(&[])), "no_record");
    }

    #[test]
    fn a_record_of_another_version_is_whole() {
        let mut stale = record();
        stale.version = TYPE_REACH_RECORD_VERSION + 1;
        let case = Case {
            record: Some(stale),
            ..Case::clean()
        };
        assert_eq!(case.reason(&Fake::reaching(&[])), "no_record");
    }

    #[test]
    fn a_record_of_another_build_is_whole() {
        let mut other = record();
        other.scanner_build = Some(ScannerBuild {
            commit: "c".repeat(40),
            dirty: false,
        });
        let case = Case {
            record: Some(other),
            ..Case::clean()
        };
        assert_eq!(case.reason(&Fake::reaching(&[])), "no_record");
    }

    #[test]
    fn a_record_whose_graph_cannot_be_read_is_whole() {
        let mut broken = record();
        broken.graph = serde_json::json!({ "version": 1, "files": [{ "p": 7 }] });
        let case = Case {
            record: Some(broken),
            ..Case::clean()
        };
        assert_eq!(case.reason(&Fake::reaching(&[])), "no_record");
    }

    #[test]
    fn a_setup_unlike_mains_is_whole() {
        let case = Case {
            setup_differs: true,
            ..Case::clean()
        };
        assert_eq!(case.reason(&Fake::reaching(&[])), "setup_differs");
    }

    #[test]
    fn setup_differs_compares_detection_guidance_and_extraction_config() {
        let main = stored();
        assert!(!setup_differs(&main, &stored()));
        let mut detected = stored();
        detected.cached_detection = Some(Default::default());
        assert!(setup_differs(&main, &detected));
        let mut guided = stored();
        guided.cached_guidance = Some(crate::local_mode::offline_guidance());
        assert!(setup_differs(&main, &guided));
        let mut configured = stored();
        configured.cached_extraction_config = Some(Default::default());
        assert!(setup_differs(&main, &configured));
    }

    /// The info line names which input differed (E4): nothing named it before.
    #[test]
    fn setup_difference_names_each_field_that_differs() {
        let main = stored();
        assert!(setup_difference(&main, &stored()).is_empty());
        let mut both = stored();
        both.cached_detection = Some(Default::default());
        both.cached_extraction_config = Some(Default::default());
        assert_eq!(
            setup_difference(&main, &both),
            ["cached_detection", "cached_extraction_config"]
        );
        let mut guided = stored();
        guided.cached_guidance = Some(crate::local_mode::offline_guidance());
        assert_eq!(setup_difference(&main, &guided), ["cached_guidance"]);
    }

    #[test]
    fn a_scope_analysed_for_another_reason_than_its_inputs_is_whole() {
        let case = Case {
            scope: Some(Scope::Analysed {
                reason: Reason::UnresolvedImport,
                detail: "x".to_string(),
                ruled_out: Default::default(),
            }),
            ..Case::clean()
        };
        assert_eq!(case.reason(&Fake::reaching(&[])), "scope_unresolved_import");
        let inputs_changed = Case {
            scope: Some(Scope::Analysed {
                reason: Reason::InputsChanged,
                detail: "x".to_string(),
                ruled_out: Default::default(),
            }),
            ..Case::clean()
        };
        reached_of(&inputs_changed.decide(&Fake::reaching(&[])));
    }

    #[test]
    fn changes_git_could_not_list_are_whole() {
        let case = Case {
            changed: Err("no such commit".to_string()),
            ..Case::clean()
        };
        assert_eq!(case.reason(&Fake::reaching(&[])), "changes_unread");
    }

    #[test]
    fn a_changed_repo_input_is_whole() {
        for path in ["package.json", "pnpm-lock.yaml", ".gitignore"] {
            let case = Case::changing(vec![change('M', path)]);
            assert_eq!(case.reason(&Fake::reaching(&[])), "repo_input", "{path}");
        }
    }

    fn repo_input_scope() -> Option<Scope> {
        Some(Scope::Analysed {
            reason: Reason::RepoInputChanged,
            detail: "x".to_string(),
            ruled_out: Default::default(),
        })
    }

    /// A schema file moved and nothing imports it: the scope that analysed
    /// the service for it no longer makes the type reach whole.
    #[test]
    fn a_schema_file_the_program_does_not_import_reaches_nothing() {
        let case = Case {
            scope: repo_input_scope(),
            changed: Ok(vec![change('M', "src/schema.graphql")]),
            ..Case::clean()
        };
        // The real walker reads a listing with a schema file as no dependency
        // move at all, so it answers `moves_no_package` false.
        assert!(reached_of(&case.decide(&Fake::reaching(&[]))).is_empty());
    }

    /// The same scope with a package that moved, or a file git ignores, stays
    /// whole by the repo input loop.
    #[test]
    fn a_repo_input_scope_with_a_package_move_stays_whole() {
        for path in ["package.json", ".gitignore"] {
            let case = Case {
                scope: repo_input_scope(),
                changed: Ok(vec![change('M', "src/schema.graphql"), change('M', path)]),
                ..Case::clean()
            };
            assert_eq!(case.reason(&Fake::reaching(&[])), "repo_input", "{path}");
        }
    }

    /// A schema file that IS a node of main's graph (a loader imports it)
    /// reaches its importers' types, so the read stays whole.
    #[test]
    fn a_schema_file_in_the_graph_stays_whole() {
        let mut record = record();
        record.graph = serde_json::json!({
            "version": 1,
            "strings": ["src/a.ts", "src/schema.graphql"],
            "files": [{ "p": 0 }, { "p": 1 }],
        });
        let case = Case {
            record: Some(record),
            scope: repo_input_scope(),
            changed: Ok(vec![change('M', "src/schema.graphql")]),
            ..Case::clean()
        };
        assert_eq!(case.reason(&walker_moving_no_package()), "config_file");
    }

    fn walker_moving_no_package() -> Fake {
        Fake {
            moves_no_package: true,
            ..Fake::reaching(&[])
        }
    }

    fn analysed_with(ruled_out: crate::change_scope::RuledOut) -> Option<Scope> {
        Some(Scope::Analysed {
            reason: Reason::InputsChanged,
            detail: "x".to_string(),
            ruled_out,
        })
    }

    /// carrick#3126: a change that moves no package keeps reach, for the
    /// manifest and the lockfile alike.
    #[test]
    fn a_manifest_and_lockfile_move_that_moves_no_package_keeps_reach() {
        let changes = || {
            vec![
                change('M', "package.json"),
                change('M', "package-lock.json"),
                change('M', "src/a.ts"),
            ]
        };
        reached_of(&Case::changing(changes()).decide(&walker_moving_no_package()));
        assert_eq!(
            Case::changing(changes()).reason(&Fake::reaching(&[])),
            "repo_input"
        );
    }

    #[test]
    fn a_whole_repo_input_names_the_path_that_decided_it() {
        let case = Case::changing(vec![change('M', "package.json"), change('M', ".gitignore")]);
        let decided = case.decide(&walker_moving_no_package());
        assert_eq!(decided.whole_by.as_deref(), Some(".gitignore"));
    }

    #[test]
    fn a_lockfile_the_plan_ruled_out_keeps_reach() {
        let ruled = crate::change_scope::RuledOut {
            dependencies: true,
            ..Default::default()
        };
        let case = Case {
            scope: analysed_with(ruled),
            ..Case::changing(vec![change('M', "pnpm-lock.yaml"), change('M', "src/a.ts")])
        };
        reached_of(&case.decide(&Fake::reaching(&[])));
        let unruled = Case {
            scope: analysed_with(Default::default()),
            ..Case::changing(vec![change('M', "pnpm-lock.yaml")])
        };
        assert_eq!(unruled.reason(&Fake::reaching(&[])), "repo_input");
    }

    /// carrick#3115: a manifest, a lockfile and a schema file in one change,
    /// with the plan having ruled the bump out for this service, keep reach;
    /// the same listing under a plan that ruled nothing out, a service whose
    /// scope could not read the move, or a bump a service loads stays whole.
    #[test]
    fn a_dependency_only_change_with_a_schema_file_keeps_reach_only_when_ruled_out() {
        let listing = || {
            vec![
                change('M', "package.json"),
                change('M', "package-lock.json"),
                change('M', "schema.graphql"),
                change('M', "src/a.ts"),
            ]
        };
        let ruled = crate::change_scope::RuledOut {
            dependencies: true,
            ..Default::default()
        };
        let case = Case {
            scope: analysed_with(ruled.clone()),
            ..Case::changing(listing())
        };
        reached_of(&case.decide(&Fake::reaching(&[])));
        // A schema file beside the bump keeps the scope's own reason.
        let repo_input_ruled = Case {
            scope: Some(Scope::Analysed {
                reason: Reason::RepoInputChanged,
                detail: "schema.graphql".to_string(),
                ruled_out: ruled,
            }),
            ..Case::changing(listing())
        };
        reached_of(&repo_input_ruled.decide(&Fake::reaching(&[])));
        for scope in [analysed_with(Default::default()), repo_input_scope()] {
            let case = Case {
                scope,
                ..Case::changing(listing())
            };
            assert_eq!(case.reason(&Fake::reaching(&[])), "repo_input");
        }
    }

    #[test]
    fn a_gitignore_keeps_reach_only_when_the_plan_ruled_that_path_out() {
        let ruled = crate::change_scope::RuledOut {
            gitignores: BTreeSet::from([".gitignore".to_string()]),
            ..Default::default()
        };
        let case = Case {
            scope: analysed_with(ruled.clone()),
            ..Case::changing(vec![change('M', ".gitignore")])
        };
        reached_of(&case.decide(&walker_moving_no_package()));
        // Another path, and a plan that ruled nothing out, stay whole; a
        // move that touches no package does not excuse a `.gitignore`.
        for (scope, path) in [
            (analysed_with(ruled), "apps/api/.gitignore"),
            (None, ".gitignore"),
        ] {
            let case = Case {
                scope,
                ..Case::changing(vec![change('M', path)])
            };
            assert_eq!(case.reason(&walker_moving_no_package()), "repo_input");
        }
    }

    #[test]
    fn a_manifest_in_the_type_graph_is_whole_even_when_it_moves_no_package() {
        let mut record = record();
        record.graph = serde_json::json!({
            "version": 1,
            "strings": ["src/a.ts", "package.json"],
            "files": [{ "p": 0 }, { "p": 1 }],
        });
        let case = Case {
            record: Some(record),
            ..Case::changing(vec![change('M', "package.json")])
        };
        assert_eq!(case.reason(&walker_moving_no_package()), "config_file");
    }

    #[test]
    fn a_changed_tsconfig_is_whole() {
        for path in [
            "tsconfig.json",
            "packages/api/tsconfig.build.json",
            "jsconfig.jsonc",
        ] {
            let case = Case::changing(vec![change('M', path)]);
            assert_eq!(case.reason(&Fake::reaching(&[])), "config_file", "{path}");
            // The path that decided it is named, for the run log.
            let decided = case.decide(&Fake::reaching(&[]));
            assert_eq!(decided.whole_by.as_deref(), Some(path), "{path}");
        }
    }

    #[test]
    fn the_reach_line_of_a_whole_names_the_path_that_decided_it() {
        let whole = FileReach::Whole {
            reason: "config_file".to_string(),
            whole_by: Some("src/data.json".to_string()),
            would_reach: None,
            nodes: None,
        };
        assert_eq!(
            whole.line("api"),
            "reach: api whole (config_file: src/data.json)"
        );
        assert_eq!(
            FileReach::whole("off").line("api"),
            "reach: api whole (off)"
        );
    }

    #[test]
    fn a_changed_json_module_reaches_its_importers() {
        let mut record = record();
        // a.ts imports strings.json; c.ts imports a.ts; b.ts imports nothing.
        record.graph = serde_json::json!({
            "version": 1,
            "strings": ["src/a.ts", "src/b.ts", "src/strings.json", "s", "*", "src/c.ts", "t"],
            "files": [
                { "p": 0, "b": [[3, -1, [2, 4]]] },
                { "p": 1 },
                { "p": 2 },
                { "p": 5, "b": [[6, 6, [0, 3]]] },
            ],
        });
        let case = Case {
            record: Some(record),
            ..Case::changing(vec![change('M', "src/strings.json")])
        };
        let walker = Fake::reaching(&[]);
        let decided = case.decide(&walker);
        reached_of(&decided);
        assert!(decided.reached_files.contains("src/a.ts"));
        assert!(decided.reached_files.contains("src/c.ts"));
        assert!(!decided.reached_files.contains("src/b.ts"));
        assert!(walker.walked.borrow().is_empty(), "no text diff is walked");
        // A removed JSON module, and a manifest, stay whole.
        let case = Case::changing(vec![change('D', "src/data.json")]);
        assert_eq!(case.reason(&Fake::reaching(&[])), "config_file");
    }

    #[test]
    fn a_changed_graph_node_that_is_not_source_or_json_is_whole() {
        let case = Case::changing(vec![change('M', "src/notes.txt")]);
        let mut record = record();
        record.graph = serde_json::json!({
            "version": 1,
            "strings": ["src/a.ts", "src/notes.txt"],
            "files": [{ "p": 0 }, { "p": 1 }],
        });
        let case = Case {
            record: Some(record),
            ..case
        };
        assert_eq!(case.reason(&Fake::reaching(&[])), "config_file");
        assert_eq!(
            case.decide(&Fake::reaching(&[])).whole_by.as_deref(),
            Some("src/notes.txt")
        );
        // The same file outside the graph is just a changed path.
        let elsewhere = Case::changing(vec![change('M', "docs/data.json")]);
        reached_of(&elsewhere.decide(&Fake::reaching(&[])));
    }

    #[test]
    fn a_change_whose_before_text_is_missing_is_whole() {
        let mut walker = Fake::reaching(&["src/a.ts"]);
        walker.missing_before = vec!["src/a.ts"];
        let case = Case::changing(vec![change('M', "src/a.ts")]);
        assert_eq!(case.reason(&walker), "before_text_missing");
        // An added file has no before text to miss.
        let added = Case::changing(vec![change('A', "src/a.ts")]);
        reached_of(&added.decide(&walker));
    }

    #[test]
    fn a_walk_that_reaches_everything_is_whole() {
        let mut walker = Fake::reaching(&[]);
        walker.answer = Ok(ReachAnswer {
            reached: Reached::All,
            augmented: Vec::new(),
            exports_moved: false,
        });
        let case = Case::changing(vec![change('M', "src/a.ts")]);
        assert_eq!(case.reason(&walker), "walk_all");
    }

    #[test]
    fn an_augmentation_in_the_services_graph_is_whole() {
        let mut walker = Fake::reaching(&["src/types.ts"]);
        walker.answer = Ok(ReachAnswer {
            reached: Reached::Files(vec!["src/types.ts".to_string()]),
            augmented: vec!["src/types.ts".to_string()],
            exports_moved: false,
        });
        let case = Case::changing(vec![change('M', "src/types.ts")]);
        assert_eq!(case.reason(&walker), "augmentation");
    }

    #[test]
    fn an_added_augmentation_is_whole() {
        let mut walker = Fake::reaching(&["src/new.d.ts"]);
        walker.answer = Ok(ReachAnswer {
            reached: Reached::Files(vec!["src/new.d.ts".to_string()]),
            augmented: vec!["src/new.d.ts".to_string()],
            exports_moved: false,
        });
        let case = Case::changing(vec![change('A', "src/new.d.ts")]);
        assert_eq!(case.reason(&walker), "augmentation");
    }

    #[test]
    fn an_augmentation_in_another_services_files_is_not_whole() {
        let mut walker = Fake::reaching(&["web/src/aug.ts"]);
        walker.answer = Ok(ReachAnswer {
            reached: Reached::Files(vec!["web/src/aug.ts".to_string()]),
            augmented: vec!["web/src/aug.ts".to_string()],
            exports_moved: false,
        });
        let case = Case::changing(vec![change('M', "web/src/aug.ts")]);
        reached_of(&case.decide(&walker));
    }

    #[test]
    fn a_failed_walk_is_whole() {
        let mut walker = Fake::reaching(&[]);
        walker.answer = Err("the sidecar died".to_string());
        let case = Case::changing(vec![change('M', "src/a.ts")]);
        assert_eq!(case.reason(&walker), "sidecar");
    }

    // ---- Partial ------------------------------------------------------

    #[test]
    fn an_alias_in_a_changed_file_is_reached() {
        let walker = Fake::reaching(&["src/a.ts"]);
        let decided = Case::changing(vec![change('M', "src/a.ts")]).decide(&walker);
        assert_eq!(reached_of(&decided), vec!["A"]);
        assert_eq!(
            decided.line("api"),
            "type_reach: api 1 of 2 aliases reached (1 files reached, 1 changed)"
        );
        // Both sides of the change went to the walk.
        assert_eq!(
            *walker.walked.borrow(),
            vec![vec![ReachChange {
                file: "src/a.ts".to_string(),
                before: "before src/a.ts".to_string(),
                after: "after src/a.ts".to_string(),
            }]]
        );
    }

    #[test]
    fn an_alias_whose_request_file_is_reached_is_reached() {
        let case = Case {
            request_files: [(
                "B".to_string(),
                ["/repo/src/types.ts".to_string()].into_iter().collect(),
            )]
            .into_iter()
            .collect(),
            ..Case::changing(vec![change('M', "src/model.ts")])
        };
        // The walk reaches the request's file, not the manifest's.
        let decided = case.decide(&Fake::reaching(&["src/model.ts", "src/types.ts"]));
        assert_eq!(reached_of(&decided), vec!["B"]);
    }

    /// carrick#5500: an alias typed from a schema and a `.graphql` document
    /// lists both as its request files, so a pull request that edits only the
    /// document reaches it. Without them it is unreached.
    #[test]
    fn a_changed_document_reaches_the_alias_typed_from_it() {
        let change = || vec![change('M', "web/parcels.graphql")];
        let walker = Fake::reaching(&["web/parcels.graphql"]);
        let typed = Case {
            request_files: [(
                "B".to_string(),
                ["web/parcels.graphql".to_string()].into_iter().collect(),
            )]
            .into_iter()
            .collect(),
            ..Case::changing(change())
        };
        assert_eq!(reached_of(&typed.decide(&walker)), vec!["B"]);
        let untyped = Case::changing(change());
        assert!(reached_of(&untyped.decide(&walker)).is_empty());
    }

    #[test]
    fn an_alias_only_mains_record_ties_to_a_changed_file_is_reached() {
        let mut tied = record();
        tied.aliases.insert(
            "A".to_string(),
            vec!["src/a.ts".to_string(), "src/helper.ts".to_string()],
        );
        let case = Case {
            record: Some(tied),
            ..Case::changing(vec![change('M', "src/helper.ts")])
        };
        let decided = case.decide(&Fake::reaching(&["src/helper.ts"]));
        assert_eq!(reached_of(&decided), vec!["A"]);
    }

    #[test]
    fn a_rekeyed_alias_is_reached_whatever_changed() {
        let case = Case {
            manifest: vec![entry("A", "src/a.ts", 4), entry("B", "src/b.ts", 5)],
            ..Case::clean()
        };
        let decided = case.decide(&Fake::reaching(&[]));
        assert_eq!(reached_of(&decided), vec!["A"]);
        let new_alias = Case {
            manifest: vec![entry("C", "src/c.ts", 1), entry("B", "src/b.ts", 5)],
            ..Case::clean()
        };
        assert_eq!(
            reached_of(&new_alias.decide(&Fake::reaching(&[]))),
            vec!["C"]
        );
    }

    #[test]
    fn retain_held_aliases_drops_only_unheld_endpoint_keys() {
        let mut full = record();
        full.aliases.insert(
            "Endpoint_x_Response".to_string(),
            vec!["src/a.ts".to_string()],
        );
        let object =
            crate::cloud_storage::TypeReachObject::encode(&serde_json::to_value(&full).unwrap())
                .unwrap();
        let held = |name: &str| name != "Endpoint_x_Response";

        // Nothing to drop: no new object.
        assert!(retain_held_aliases(&object, &|_| true).is_none());

        let trimmed = retain_held_aliases(&object, &held).expect("one key goes");
        let back =
            crate::cloud_storage::decode_type_reach(trimmed.gz(), trimmed.reference()).unwrap();
        let mut expected = full;
        expected.aliases.remove("Endpoint_x_Response");
        assert_eq!(back, expected);
    }

    #[test]
    fn a_derived_alias_follows_its_base() {
        // Main's record asked `B_Unwidened` in `src/c.ts`.
        let decided =
            Case::changing(vec![change('M', "src/c.ts")]).decide(&Fake::reaching(&["src/c.ts"]));
        assert_eq!(reached_of(&decided), vec!["B"]);
        // And this run's own derived requests.
        let case = Case {
            request_files: [(
                "A_Mode0123456789abcdef".to_string(),
                ["/repo/src/mode.ts".to_string()].into_iter().collect(),
            )]
            .into_iter()
            .collect(),
            ..Case::changing(vec![change('M', "src/mode.ts")])
        };
        assert_eq!(
            reached_of(&case.decide(&Fake::reaching(&["src/mode.ts"]))),
            vec!["A"]
        );
    }

    #[test]
    fn base_alias_strips_only_derived_suffixes() {
        assert_eq!(base_alias("X_Unwidened"), "X");
        assert_eq!(base_alias("X_ModeOther"), "X");
        assert_eq!(base_alias("X_Mode0123456789abcdef"), "X");
        assert_eq!(base_alias("X_ModeShort"), "X_ModeShort");
        // A model place's read is sent and carried with its side (T3).
        assert_eq!(base_alias("X_Place"), "X");
        assert_eq!(base_alias("X"), "X");
    }

    #[test]
    fn a_whole_decision_reads_as_one_line() {
        assert_eq!(
            Decided::whole("repo_input").line("api"),
            "type_reach: api whole (repo_input)"
        );
    }

    #[test]
    fn the_total_line_counts_whole_and_partial_services() {
        let decisions: HashMap<String, ReachDecision> = [
            ("a".to_string(), ReachDecision::whole("off")),
            (
                "b".to_string(),
                ReachDecision::Partial {
                    reached: ["X".to_string()].into_iter().collect(),
                    unreached: ["Y".to_string(), "Z".to_string()].into_iter().collect(),
                    unread_asks: Default::default(),
                },
            ),
        ]
        .into_iter()
        .collect();
        assert_eq!(
            total_line(&decisions).unwrap(),
            "type_reach: 2 service(s), 1 whole, 1 partial with 1 of 3 aliases reached"
        );
        assert_eq!(total_line(&HashMap::new()), None);
    }

    // ---- Main's types stand in (carrick#3103) -------------------------

    #[test]
    fn a_service_no_change_reaches_keeps_mains_types() {
        let decided = Case::clean().decide(&Fake::reaching(&[]));
        assert!(decided.decision.keeps_main_types());
        assert_eq!(decided.decision.kept_aliases(), 2);
    }

    #[test]
    fn a_service_with_one_reached_alias_is_retyped() {
        let case = Case::changing(vec![change('M', "src/a.ts")]);
        let decided = case.decide(&Fake::reaching(&["src/a.ts"]));
        assert_eq!(reached_of(&decided), vec!["A"]);
        assert!(!decided.decision.keeps_main_types());
    }

    /// carrick#5773: an alias whose main row lost its type for a passing
    /// reason is read again by the pull request, though its change reaches
    /// nothing; main's row with a lasting reason still stands in.
    #[test]
    fn an_alias_main_lost_for_a_passing_reason_is_read_again() {
        let mut case = Case::clean();
        let stored = case.stored.as_mut().unwrap();
        let rows = stored.type_manifest.as_mut().unwrap();
        rows[0].any_provenance =
            crate::passing_loss::fixtures::row("A", "src/a.ts", 3, Some("declared")).any_provenance;
        rows[1].any_provenance =
            crate::passing_loss::fixtures::row("B", "src/b.ts", 5, Some("compiler_stopped"))
                .any_provenance;
        let decided = case.decide(&Fake::reaching(&[]));
        assert_eq!(reached_of(&decided), vec!["B"]);
        assert!(!decided.decision.keeps_main_types());
        assert_eq!(decided.decision.unsent(), Some(["A".to_string()].into()));
    }

    // ---- Reached only (carrick#3105) -----------------------------------

    /// Asks no manifest row holds: `Ext_Call1` in an unchanged file, and
    /// `Ext_Call2` (and its derived reading) in a file the change reaches.
    fn with_asks() -> Case {
        Case {
            request_files: [
                ("Ext_Call1", "/repo/src/far.ts"),
                ("Ext_Call2", "/repo/src/a.ts"),
                ("Ext_Call2_Unwidened", "/repo/src/far.ts"),
                ("Ext_Call3", ""),
            ]
            .into_iter()
            .map(|(alias, file)| {
                let files = if file.is_empty() {
                    BTreeSet::new()
                } else {
                    [file.to_string()].into()
                };
                (alias.to_string(), files)
            })
            .collect(),
            ..Case::changing(vec![change('M', "src/a.ts")])
        }
    }

    fn unread_asks_of(decided: &Decided) -> Vec<&str> {
        match &decided.decision {
            ReachDecision::Partial { unread_asks, .. } => {
                unread_asks.iter().map(String::as_str).collect()
            }
            whole => panic!("expected partial, got {whole:?}"),
        }
    }

    #[test]
    fn an_ask_no_row_holds_is_unsent_only_where_every_file_is_unreached() {
        let decided = with_asks().decide(&Fake::reaching(&["src/a.ts"]));
        // `Ext_Call2` has one request in a reached file, `Ext_Call3` names
        // no file: neither is proven unreached.
        assert_eq!(unread_asks_of(&decided), vec!["Ext_Call1"]);
        assert_eq!(reached_of(&decided), vec!["A"]);
        assert_eq!(
            decided.decision.unsent(),
            Some(["B".to_string(), "Ext_Call1".to_string()].into())
        );
    }

    #[test]
    fn an_ask_no_row_holds_turns_no_kept_service_partial() {
        let case = Case {
            changed: Ok(vec![change('M', "src/far.ts")]),
            ..with_asks()
        };
        let decided = case.decide(&Fake::reaching(&["src/far.ts"]));
        assert!(decided.decision.keeps_main_types(), "{decided:?}");
        assert_eq!(decided.decision.unsent(), None);
    }

    #[test]
    fn a_whole_or_fully_reached_decision_sends_everything() {
        assert_eq!(ReachDecision::whole("off").unsent(), None);
        let case = Case::changing(vec![change('M', "src/a.ts"), change('M', "src/b.ts")]);
        let decided = case.decide(&Fake::reaching(&["src/a.ts", "src/b.ts"]));
        assert_eq!(decided.decision.unsent(), None);
    }

    fn only(unsent: &[&str], carried: &[&str]) -> ReachedOnly {
        ReachedOnly {
            unsent: unsent.iter().map(|a| a.to_string()).collect(),
            carried: carried.iter().map(|a| a.to_string()).collect(),
            carried_calls: Default::default(),
            carried_declarations: Vec::new(),
        }
    }

    #[test]
    fn a_reached_only_stage_leaves_out_requests_by_base_alias() {
        let only = only(&["B"], &["B"]);
        assert!(!only.sends(Some("B")));
        assert!(!only.sends(Some("B_Unwidened")));
        assert!(!only.sends(Some("B_Mode0123456789abcdef")));
        assert!(only.sends(Some("A")));
        assert!(only.sends(Some("B2")));
        assert!(only.sends(None), "a request with no alias is sent");
    }

    fn stub(surface: &str, records: &[(&str, &str)], deps: &str) -> CaptureStubArtifact {
        let records: Vec<serde_json::Value> = records
            .iter()
            .map(|(alias, check)| {
                serde_json::json!({
                    "alias": alias, "anchor_kind": "symbol", "anchor_origin": "llm-symbol",
                    "serialization": "emitted", "self_check": check, "surface_hash": format!("h-{alias}"),
                })
            })
            .collect();
        CaptureStubArtifact {
            artifact_version: 1,
            package_name: "@carrick/api".to_string(),
            ts_version: "6.0.2".to_string(),
            bare_checkout: false,
            files: [
                ("types/surface.d.ts", surface.to_string()),
                (
                    "carrick-manifest.json",
                    serde_json::json!({ "package_name": "@carrick/api", "aliases": records, "fidelity": {} })
                        .to_string(),
                ),
                (
                    "package.json",
                    format!("{{\"name\":\"@carrick/api\",\"types\":\"./types/surface.d.ts\",\"dependencies\":{deps}}}\n"),
                ),
                ("tsconfig.snapshot.json", "{\"strict\":true}\n".to_string()),
            ]
            .into_iter()
            .map(|(k, v)| (k.to_string(), v))
            .collect(),
        }
    }

    fn main_stub() -> CaptureStubArtifact {
        let mut main = stub(
            "export type A = import('./src/a').Old;\nexport type B = import('./src/b').Order;\nexport type B_Unwidened = {\n    id: string;\n};\n",
            &[
                ("A", "ok"),
                ("B", "ok"),
                ("B_Unwidened", "decayed_internal"),
            ],
            "{\"zod\":\"4.0.0\",\"x\":\"1.0.0\"}",
        );
        main.files.insert(
            "types/src/b.d.ts".into(),
            "export type Order = { id: string };\n".into(),
        );
        main.files.insert(
            "types/src/a.d.ts".into(),
            "export type Old = { a: 1 };\n".into(),
        );
        main
    }

    #[test]
    fn mains_stub_stands_in_for_the_carried_aliases() {
        let mut this = stub(
            "export type A = import('./src/a').New;\n",
            &[("A", "ok")],
            "{\"x\":\"1.0.0\"}",
        );
        this.files.insert(
            "types/src/a.d.ts".into(),
            "export type New = { a: 2 };\n".into(),
        );
        let main = main_stub();
        let merged = merge_main_stub(&this, &main, &|alias| base_alias(alias) == "B").unwrap();
        let surface = &merged.files["types/surface.d.ts"];
        // Main's declarations of B and its derived reading, word for word.
        assert_eq!(
            surface,
            "export type A = import('./src/a').New;\nexport type B = import('./src/b').Order;\nexport type B_Unwidened = {\n    id: string;\n};\n"
        );
        // A file only main emitted joins; one both emitted is this run's.
        assert_eq!(
            merged.files["types/src/b.d.ts"],
            main.files["types/src/b.d.ts"]
        );
        assert_eq!(
            merged.files["types/src/a.d.ts"],
            "export type New = { a: 2 };\n"
        );
        // Records: this run's, then main's carried ones; fidelity recounted.
        let manifest: serde_json::Value =
            serde_json::from_str(&merged.files["carrick-manifest.json"]).unwrap();
        let aliases: Vec<&str> = manifest["aliases"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| r["alias"].as_str().unwrap())
            .collect();
        assert_eq!(aliases, vec!["A", "B", "B_Unwidened"]);
        assert_eq!(manifest["aliases"][1]["surface_hash"], "h-B");
        assert_eq!(manifest["fidelity"]["total_aliases"], 3);
        assert_eq!(manifest["fidelity"]["by_self_check"]["ok"], 2);
        assert_eq!(manifest["fidelity"]["usable_rate"], 0.667);
        // This run pins a subset of main's: main's package file, whole.
        assert_eq!(merged.files["package.json"], main.files["package.json"]);
    }

    #[test]
    fn a_dependency_only_this_run_pins_joins_mains() {
        let this = stub("export type A = {};\n", &[("A", "ok")], "{\"y\":\"2.0.0\"}");
        let merged =
            merge_main_stub(&this, &main_stub(), &|alias| base_alias(alias) == "B").unwrap();
        let package: serde_json::Value =
            serde_json::from_str(&merged.files["package.json"]).unwrap();
        assert_eq!(
            package["dependencies"],
            serde_json::json!({ "x": "1.0.0", "y": "2.0.0", "zod": "4.0.0" })
        );
    }

    #[test]
    fn the_stub_merge_refuses_what_it_cannot_join() {
        let carried = |alias: &str| base_alias(alias) == "B";
        let main = main_stub();
        // One dependency at two versions.
        let conflict = stub(
            "export type A = {};\n",
            &[("A", "ok")],
            "{\"zod\":\"3.0.0\"}",
        );
        assert!(merge_main_stub(&conflict, &main, &carried).is_err());
        // A carried alias this run declares too.
        let twice = stub("export type B = {};\n", &[("A", "ok")], "{}");
        assert!(merge_main_stub(&twice, &main, &carried).is_err());
        let recorded = stub("export type A = {};\n", &[("B_Unwidened", "ok")], "{}");
        assert!(merge_main_stub(&recorded, &main, &carried).is_err());
        // Another compiler, or other options.
        let mut compiler = stub("export type A = {};\n", &[("A", "ok")], "{}");
        compiler.ts_version = "7.1.0".to_string();
        assert!(merge_main_stub(&compiler, &main, &carried).is_err());
        let mut options = stub("export type A = {};\n", &[("A", "ok")], "{}");
        options.files.insert(
            "tsconfig.snapshot.json".into(),
            "{\"strict\":false}\n".into(),
        );
        assert!(merge_main_stub(&options, &main, &carried).is_err());
    }

    #[test]
    fn carried_rows_and_declarations_are_mains() {
        let mut main = stored();
        let mut main_a = entry("A", "src/a.ts", 3);
        main_a.resolved_definition = Some("main A".to_string());
        let mut main_b = entry("B", "src/b.ts", 5);
        main_b.resolved_definition = Some("main B".to_string());
        main.type_manifest = Some(vec![main_a, main_b]);
        main.capture_stub = Some(main_stub());
        main.bundled_types =
            Some("export type A = { old: 1 };\nexport type B = { id: string };\n".to_string());
        let mut this = stored();
        this.type_manifest = Some(manifest());
        this.capture_stub = Some(stub("export type A = {};\n", &[("A", "ok")], "{}"));
        this.bundled_types = Some("export type A = { new: 2 };".to_string());
        let mut plan = only(&["B"], &["B"]);
        plan.carried_declarations = vec![(
            "B".to_string(),
            "export type B = { id: string };".to_string(),
        )];
        plan.take_main(&mut this, &main, "/repo").unwrap();
        let rows = this.type_manifest.as_ref().unwrap();
        assert_eq!(rows[0].resolved_definition, None, "A is this run's");
        assert_eq!(rows[1].resolved_definition.as_deref(), Some("main B"));
        assert_eq!(
            this.bundled_types.as_deref(),
            Some("export type A = { new: 2 };\nexport type B = { id: string };\n")
        );
        assert!(this.capture_stub.unwrap().files["types/surface.d.ts"].contains("export type B ="));
    }

    #[test]
    fn a_whole_decision_keeps_nothing() {
        assert!(!ReachDecision::whole("off").keeps_main_types());
    }

    #[test]
    fn a_service_with_no_alias_keeps_nothing() {
        let case = Case {
            manifest: Vec::new(),
            ..Case::clean()
        };
        let decided = case.decide(&Fake::reaching(&[]));
        assert!(!decided.decision.keeps_main_types());
    }

    #[test]
    fn a_degraded_stored_generation_with_nothing_reached_is_retyped_whole() {
        let mut blob = stored();
        blob.types_degraded = Some(crate::cloud_storage::TypeDegradation {
            stage: "capture".to_string(),
            detail: "out of memory".to_string(),
        });
        let case = Case {
            stored: Some(blob),
            ..Case::clean()
        };
        let decided = case.decide(&Fake::reaching(&[]));
        assert!(!decided.decision.keeps_main_types());
        assert_eq!(case.reason(&Fake::reaching(&[])), "types_degraded");
    }

    #[test]
    fn keeping_mains_types_takes_its_rows_bundle_and_stub_whole() {
        let mut main = stored();
        main.bundled_types = Some("declare type A = string;".to_string());
        main.type_extraction_status = Some("main's status".to_string());
        for row in main.type_manifest.as_mut().unwrap() {
            row.resolved_definition = Some(format!("main's {}", row.type_alias));
        }
        // This run's rows: the same keys, typed differently (here, not at
        // all), with paths still under the scan root.
        let mut this_run = stored();
        this_run.capture_stub = None;
        this_run.types_degraded = Some(crate::cloud_storage::TypeDegradation {
            stage: "capture".to_string(),
            detail: "this run's".to_string(),
        });
        for row in this_run.type_manifest.as_mut().unwrap() {
            row.file_path = format!("/repo/{}", row.file_path);
            row.evidence.file_path = row.file_path.clone();
        }
        let without_twin = keep_main_types(&mut this_run, &main, "/repo");
        assert_eq!(without_twin, 0);
        assert_eq!(json(&this_run.type_manifest), json(&main.type_manifest));
        assert_eq!(this_run.bundled_types, main.bundled_types);
        assert_eq!(json(&this_run.capture_stub), json(&main.capture_stub));
        assert_eq!(this_run.type_extraction_status, main.type_extraction_status);
        assert!(this_run.types_degraded.is_none());
    }

    #[test]
    fn a_row_main_lacks_keeps_this_runs_row_and_is_counted() {
        let main = stored();
        let mut this_run = stored();
        this_run
            .type_manifest
            .as_mut()
            .unwrap()
            .push(entry("C", "src/c.ts", 9));
        assert_eq!(keep_main_types(&mut this_run, &main, "/repo"), 1);
        assert_eq!(this_run.type_manifest.as_ref().unwrap().len(), 3);
    }

    #[test]
    fn paths_from_the_top_level_read_from_the_scan_root() {
        assert_eq!(scan_relative("src/a.ts", ""), "src/a.ts");
        assert_eq!(scan_relative("apps/api/src/a.ts", "apps/api"), "src/a.ts");
        assert_eq!(scan_relative("libs/x.ts", "apps/api"), "../../libs/x.ts");
    }
}
