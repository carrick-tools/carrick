//! What `.carrick/index.json` holds, and how a file is found in it.
//!
//! This is a read model, not a contract: it exists so `touch` and `check`
//! answer in milliseconds without parsing source, loading index blobs, or
//! re-running a join. Everything in it was computed by `carrick index`;
//! deleting the file and re-running the command reproduces it byte for byte.
//!
//! The shape a reader outside this repo sees is `docs/local-mode-output.md`,
//! which this feeds. Nothing else reads this file, so it carries a format
//! version and no compatibility rule: a version it does not recognise is an
//! index to rebuild, not one to migrate.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use super::checkout::Tree;

use serde::{Deserialize, Serialize};

use crate::agents::file_analyzer_agent::ResolutionSource;
use crate::boundary::ServiceBoundary;

/// Bumped whenever this file's shape changes. A mismatch makes every read-only
/// command answer `index_unreadable`, which tells the user to re-index instead
/// of showing them rows in a shape the reader half-understands.
///
/// 5: a row that recorded no source reads `not_stated`, where 4 read `fact`
/// (carrick#1642).
pub const READ_MODEL_VERSION: u32 = 5;

/// A route the service serves, or a call it makes.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub enum ItemKind {
    Route,
    Call,
}

impl ItemKind {
    pub fn as_str(self) -> &'static str {
        match self {
            ItemKind::Route => "route",
            ItemKind::Call => "call",
        }
    }
}

/// Which layer states a row: a local deterministic pass, or a model answer
/// from the scan that built the index or replayed for an unchanged file.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Source {
    Fact,
    Candidate,
    NotStated,
}

impl Source {
    pub fn as_str(self) -> &'static str {
        match self {
            Source::Fact => "fact",
            Source::Candidate => "candidate",
            Source::NotStated => "not_stated",
        }
    }

    /// The same split the pull-request fold reads
    /// ([`ResolutionSource::is_candidate`], carrick#1642): a row the model
    /// stated is a candidate, a row a deterministic pass stated is a fact, and
    /// a row that recorded no source states neither.
    pub fn of(resolution_source: Option<ResolutionSource>) -> Self {
        match resolution_source {
            Some(source) if source.is_candidate() => Source::Candidate,
            Some(_) => Source::Fact,
            None => Source::NotStated,
        }
    }
}

/// The other side of one contract.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct Counterpart {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remote: Option<String>,
    /// `producer`, `consumer`, or `peer` when neither side serves the other.
    pub role: String,
    pub service: String,
    pub file: String,
    pub line: Option<u32>,
}

/// What the type check concluded about a row, at index time.
///
/// `state` carries the SAME three words, with the same meanings, as
/// `verdict_state` on the PR-result payload (carrick#727, carrick#731):
/// `resolved` = the compiler reached a verdict with no `any`/`unknown`/error
/// on either side; `unresolved` = a verdict was attempted and a side was not
/// resolvable; `not_checked` = no type verdict bears on this row at all. One
/// vocabulary, because one agent reads both contracts in one session.
///
/// Staleness is NOT one of them. Whether the tree has moved since the index is
/// `stale` and `changed_since_index` at the top level, which say it once for
/// the whole file instead of per row.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct StoredVerdict {
    pub state: String,
    /// `compatible`, `type_mismatch`, `method_mismatch` or `producer_removed`.
    /// `None` where the state is the whole statement.
    pub result: Option<String>,
    pub detail: String,
}

/// One route or call, with everything a reader needs about it.
#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct IndexedItem {
    pub kind: ItemKind,
    pub service: String,
    /// `OperationKey::canonical()`.
    pub key: String,
    /// The dispatch case, as `Dispatch::key` states it: with `key`, the row's
    /// whole identity. Absent on a plain row and on an index written before
    /// the field existed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dispatch: Option<String>,
    pub method: String,
    pub path: String,
    pub line: Option<u32>,
    pub col: Option<u32>,
    pub source: Source,
    pub resolution_source: Option<ResolutionSource>,
    pub evidence: Option<String>,
    pub counterparts: Vec<Counterpart>,
    pub verdict: Option<StoredVerdict>,
    /// The two type texts and the half of the contract they belong to
    /// (carrick#1033), as [`super::contract::Item`] publishes them. Absent on
    /// a row with no compared pair behind it, and absent on every index
    /// written before they existed — which is why they are `default`ed rather
    /// than required: an existing `.carrick/index.json` still reads.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_type: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub actual_type: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub direction: Option<String>,
    /// Which side sends, on a message pair only (carrick#4770), as
    /// [`super::contract::Item::sent_by`] publishes it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sent_by: Option<String>,
    /// The per-edit re-check's judge stated this row as the edit's problem
    /// (`changed.rs`, `Problem::stated`). Relative to one `before`, so it is
    /// never read from or written to `.carrick/index.json`.
    #[serde(skip)]
    pub stated: bool,
}

/// One service of one repo, as the index recorded it.
#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct IndexedService {
    #[serde(default)]
    pub enrichment: super::hosted::ServiceEnrichment,
    /// `service_name ?? repo_name` — what every counterpart names it by.
    pub name: String,
    /// The service's root inside its repo, as `carrick.json` declares it
    /// (`packages/gateway`). `None` for a single-service repo, which owns the
    /// whole tree. It is what decides which service a file with no indexed
    /// rows belongs to: without it, a monorepo answers for every such file
    /// with whichever service sorted first.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub directory: Option<String>,
    /// The extra source roots this service pulls in, as `carrick.json`
    /// declares them (`packages/shared`). A file under one of them is scanned
    /// as part of this service — and may be part of a sibling service too, so
    /// this is a coverage question, never a partition.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub include: Vec<String>,
    pub commit: String,
    /// The tree this service was read from carried changes `commit` does not
    /// describe. `check --changed` answers from the index without a re-scan
    /// only when it does not (carrick#3245). Absent on an index written
    /// before the field existed, which reads as clean.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub dirty: bool,
    /// RFC 3339, when this service was last indexed or refreshed.
    pub indexed_at: String,
    pub boundary: Option<ServiceBoundary>,
    pub routes: usize,
    pub calls: usize,
    /// Functions indexed in this service, exported or not. `0` on an index
    /// written before the field existed, which is indistinguishable from a
    /// service with no functions and is the right reading of a record that
    /// never counted them (carrick#1321).
    #[serde(default)]
    pub functions: usize,
    /// Distinct types the service's bundled `.d.ts` declares. Same default,
    /// same reason.
    #[serde(default)]
    pub types: usize,
}

impl IndexedService {
    /// Whether this service's scan reaches a repo-relative path: its own
    /// directory, or one of its `include` roots. A service that declares no
    /// directory is the whole repo.
    ///
    /// The same roots `file_finder::find_service_files` walks, so what a
    /// surface attributes to a service is what the scan of that service read
    /// (carrick#997 item 4). Include roots are directories, not globs, which
    /// is why this is a prefix test and not a pattern match.
    pub fn covers(&self, relative: &str) -> bool {
        fn under(root: &str, relative: &str) -> bool {
            let root = root.trim().trim_start_matches("./").trim_matches('/');
            root.is_empty() || relative == root || relative.starts_with(&format!("{root}/"))
        }
        match self.directory.as_deref() {
            None => true,
            Some(directory) => {
                under(directory, relative) || self.include.iter().any(|root| under(root, relative))
            }
        }
    }
}

/// One repo on this machine, its services, and its files.
#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct IndexedRepo {
    /// Absolute path on the machine that built the index.
    pub path: String,
    pub name: String,
    pub services: Vec<IndexedService>,
    /// Repo-relative path -> the rows the index holds for it, in line order.
    pub files: BTreeMap<String, Vec<IndexedItem>>,
    /// Repo-relative path -> what other files use from it: the callers of its
    /// functions and the operations its types are read by (carrick#2067),
    /// folded from the blobs by [`super::uses::fold`].
    ///
    /// Absent on an index written before the field existed, which is not the
    /// same answer as present and empty: `None` says this index never
    /// recorded uses, and a file missing from `Some(map)` says it recorded
    /// none for that file. Defaulted rather than versioned, so an existing
    /// `.carrick/index.json` still reads.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub uses: Option<BTreeMap<String, FileUses>>,
    /// Repo-relative path -> the call sites of that file the scan considered
    /// and did not state as a row, in line order (carrick#3688 U4), folded
    /// from the blobs' `unread_sites` by [`super::unread::fold`]. A file with
    /// none has no entry; an index written before the field reads as none.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub unread: BTreeMap<String, Vec<IndexedUnread>>,
    /// Whether this repo's services were read in from the hosted index, whose
    /// types were captured with dependencies installed, rather than scanned on
    /// this machine (carrick#2839). Absent on an index written before the
    /// field existed, which reads as scanned here.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub read_from_hosted: bool,
}

/// One call site the scan did not read: where, and the one reason it stopped.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct IndexedUnread {
    pub line: u32,
    pub reason: crate::request_summary::Stop,
}

/// What other files of the same repo use from one file.
#[derive(Serialize, Deserialize, Debug, Clone, Default, PartialEq, Eq)]
pub struct FileUses {
    /// Functions declared in the file that something in another file calls,
    /// in line order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub functions: Vec<IndexedFunctionUse>,
    /// Types declared in the file that an operation in another file reads,
    /// in line order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub types: Vec<IndexedTypeUse>,
}

/// One function and who calls it from outside its file.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct IndexedFunctionUse {
    /// As the call sites name it: `Class.member` where any of them qualifies
    /// it, the bare name otherwise.
    pub name: String,
    /// Where the function starts. Zero when the scan recorded no line.
    pub line: u32,
    /// Every distinct caller, of which `callers` holds at most
    /// [`super::uses::MAX_CALLERS`].
    pub callers_total: usize,
    pub callers: Vec<IndexedCaller>,
}

/// One call site of a function, in another file of the same repo.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct IndexedCaller {
    pub service: String,
    pub file: String,
    pub line: u32,
    /// The calling function, or `<module>` for a call at the top of a file.
    pub function: String,
}

/// One type and the operations that read it from outside its file.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct IndexedTypeUse {
    pub symbol: String,
    /// Where the type is declared.
    pub line: u32,
    /// What the declaration is, where it is not a type (carrick#2148 H3).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<crate::cloud_storage::TypeHomeKind>,
    pub operations: Vec<IndexedTypeOperation>,
}

/// One operation side whose type is declared elsewhere. Counterparts are not
/// stored: the reader takes them off the matching row in `files`, so a
/// refresh of a remote's counterparts reaches this too.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct IndexedTypeOperation {
    pub kind: ItemKind,
    /// `request` or `response`.
    pub direction: String,
    pub service: String,
    /// `OperationKey::canonical()`, the row's own key.
    pub key: String,
    pub method: String,
    pub path: String,
    pub file: String,
    pub line: u32,
    /// The side's type was read at a place a model found (model-built index
    /// T3): a stated type, which a reader shows as such and never treats as
    /// a fact. Absent on every other operation.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub stated: bool,
}

impl IndexedRepo {
    /// The service a repo-relative path belongs to: the one whose directory is
    /// the longest prefix of it, and the repo's only service when that service
    /// declares no directory.
    ///
    /// Most files in a monorepo hold no indexed row at all, so this — not the
    /// rows — is what names the service in the common case.
    pub fn service_for(&self, relative: &str) -> Option<&IndexedService> {
        let mut best: Option<&IndexedService> = None;
        for service in &self.services {
            let matches = match service.directory.as_deref() {
                Some(directory) => {
                    let directory = directory.trim_matches('/');
                    !directory.is_empty()
                        && (relative == directory || relative.starts_with(&format!("{directory}/")))
                }
                // A service with no directory owns the whole repo, and is only
                // the answer when nothing more specific claims the path.
                None => true,
            };
            if !matches {
                continue;
            }
            let longer = best.as_ref().is_none_or(|current| {
                current.directory.as_deref().map_or(0, str::len)
                    < service.directory.as_deref().map_or(0, str::len)
            });
            if longer {
                best = Some(service);
            }
        }
        best
    }

    /// The commit every indexed service of this repo was read at, from a clean
    /// tree: the one commit an edit since the index is listed against. `None`
    /// when a service recorded no commit, the services disagree, or one was
    /// read from a dirty tree (carrick#3245, carrick#4412).
    pub fn clean_commit(&self) -> Option<&str> {
        let commit = self.services.first()?.commit.as_str();
        (!commit.is_empty()
            && self
                .services
                .iter()
                .all(|service| service.commit == commit && !service.dirty))
        .then_some(commit)
    }
}

/// The whole read model.
#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct LocalIndex {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hosted_identity: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hosted_workspace: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repos_detected_by: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub repos_added: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub repos_excluded: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hosted_source_key: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hosted_checked_at: Option<String>,
    /// The hosted answers of possible pairs a model found
    /// (`carrick.matched-answer/1`, one per project), kept as the cloud
    /// wrote them and read leniently by `matched.rs`. Folded in by
    /// `carrick index` from the hosted snapshot, only rows whose repo this
    /// machine holds at the row's commit. Absent on an index written before
    /// they existed, so an existing `index.json` still reads.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub matched: Vec<serde_json::Value>,
    pub version: u32,
    pub scanner_version: String,
    /// The build of the scanner that wrote this index, as a release binary
    /// stamps it. Absent on a debug build's index and on one written before
    /// carrick#2911; `check --changed` reads that as another build when this
    /// binary is stamped (see [`LocalIndex::written_by_this_build`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scanner_build: Option<crate::cloud_storage::ScannerBuild>,
    /// RFC 3339, when the last `index` or `refresh` finished.
    pub indexed_at: String,
    pub repos: Vec<IndexedRepo>,
    /// What the build's type check did. Absent from an index written before
    /// carrick#1490, which states nothing about it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub type_check: Option<TypeCheckSummary>,
}

/// What a build's type check did, kept where `carrick status` reads it: a
/// detached build's output is a log nobody may open, and a skipped check or a
/// verdict the upload missed must never be silent (carrick#1490).
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct TypeCheckSummary {
    /// Why the check did not run. Absent when it ran.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skipped: Option<String>,
    /// Producer/consumer pairs the join matched.
    pub pairs: usize,
    /// Of those, the pairs the check reached a verdict on.
    pub judged: usize,
    /// Verdicts judged here that a consumer's upload does not carry, so
    /// Carrick Cloud reports those pairs as not compared.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub not_stored: Vec<UnstoredVerdicts>,
}

/// The verdicts one consumer's upload is missing for one producer.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct UnstoredVerdicts {
    pub consumer: String,
    pub producer: String,
    pub verdicts: usize,
    /// The consumer was scanned before the producer in this build, so its
    /// upload had no producer to pair with.
    pub indexed_before_producer: bool,
    /// Why the consumer's own scan did not run its type check, when it did
    /// not: the skip that scan logged, which the indexer otherwise swallows.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub check_skipped: Option<String>,
}

impl TypeCheckSummary {
    /// The sentences a build and `carrick status` print, one per line.
    pub fn lines(&self) -> Vec<String> {
        let mut lines = vec![match &self.skipped {
            Some(reason) => {
                format!("type check skipped: {reason}. No pair in this index has a type verdict.")
            }
            None => format!(
                "type check: {} of {} pair(s) judged",
                self.judged, self.pairs
            ),
        }];
        for gap in &self.not_stored {
            lines.push(if gap.indexed_before_producer {
                format!(
                    "{} verdict(s) for {} are not in Carrick Cloud: it was indexed before {}.",
                    gap.verdicts, gap.consumer, gap.producer
                )
            } else if let Some(reason) = &gap.check_skipped {
                format!(
                    "{} verdict(s) for {} are not in Carrick Cloud: its type check was skipped: \
                     {reason}.",
                    gap.verdicts, gap.consumer
                )
            } else {
                format!(
                    "{} verdict(s) for {} against {} are not in Carrick Cloud.",
                    gap.verdicts, gap.consumer, gap.producer
                )
            });
        }
        lines
    }
}

impl LocalIndex {
    /// Whether the running binary reads rows as the build that wrote this
    /// index did: the same version and the same stamped build (carrick#2911).
    /// An index from another build lacks the rows that build did not read, so
    /// its silence about a row is no evidence the row is new.
    pub fn written_by_this_build(&self) -> bool {
        self.scanner_version == env!("CARGO_PKG_VERSION")
            && self.scanner_build == crate::cloud_storage::ScannerBuild::current()
    }

    /// The build that wrote this index, as a person reads it: the version,
    /// and the commit's first seven characters when one was stamped.
    pub fn scanner_shown(&self) -> String {
        shown_build(&self.scanner_version, self.scanner_build.as_ref())
    }

    pub fn read(path: &Path) -> Result<Self, String> {
        let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let index: LocalIndex =
            serde_json::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))?;
        if index.version != READ_MODEL_VERSION {
            return Err(format!(
                "{} was written by a different scanner (index format {}, this build reads {}). \
                 Run `carrick refresh` to download it again.",
                path.display(),
                index.version,
                READ_MODEL_VERSION
            ));
        }
        Ok(index)
    }

    pub fn write(&self, path: &Path) -> std::io::Result<()> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let json = serde_json::to_string_pretty(self)
            .map_err(|e| std::io::Error::other(format!("failed to serialize the index: {e}")))?;
        let pending = path.with_file_name(format!("index-{}.tmp", uuid::Uuid::new_v4()));
        let result = std::fs::write(&pending, json).and_then(|()| std::fs::rename(&pending, path));
        let _ = std::fs::remove_file(pending);
        result
    }

    /// The repo a file belongs to, the file's path relative to it, and the
    /// checkout it is read from.
    ///
    /// Longest prefix wins, so a repo nested inside another (a workspace that
    /// lists both a monorepo and one of its packages) resolves to the nearest
    /// one rather than the first match.
    ///
    /// A file in a linked git worktree of an indexed repo is that repo's file,
    /// at the same path, read from the worktree (carrick#3595): it is placed
    /// as its twin in the repo's own folder would be, and the checkout is the
    /// matching folder of the worktree. A worktree the workspace itself lists
    /// as a repo is that repo.
    pub fn locate_file(&self, file: &Path) -> Option<(&IndexedRepo, String, Tree)> {
        let absolute = file.canonicalize().unwrap_or_else(|_| absolutize(file));
        let linked = absolute
            .ancestors()
            .find(|dir| dir.exists())
            .and_then(super::checkout::linked_checkout)
            .filter(|linked| {
                !self
                    .repos
                    .iter()
                    .any(|repo| super::checkout::same_dir(Path::new(&repo.path), &linked.top))
            });
        if let Some(linked) = linked
            && let Ok(inside) = absolute.strip_prefix(&linked.top)
            && let Some((repo, relative)) = self.by_prefix(&linked.main.join(inside))
        {
            let offset = Path::new(&repo.path)
                .strip_prefix(&linked.main)
                .unwrap_or(Path::new(""));
            let tree = Tree {
                repo: PathBuf::from(&repo.path),
                checkout: linked.top.join(offset),
            };
            return Some((repo, relative, tree));
        }
        self.by_prefix(&absolute)
            .map(|(repo, relative)| (repo, relative, Tree::at(Path::new(&repo.path))))
    }

    /// The indexed repo whose root is the longest prefix of `absolute`, and
    /// the path relative to it.
    fn by_prefix(&self, absolute: &Path) -> Option<(&IndexedRepo, String)> {
        let mut best: Option<(&IndexedRepo, String)> = None;
        for repo in &self.repos {
            let root = Path::new(&repo.path);
            let Ok(relative) = absolute.strip_prefix(root) else {
                continue;
            };
            let relative = super::normalize_relative(relative);
            let longer = best
                .as_ref()
                .is_none_or(|(current, _)| current.path.len() < repo.path.len());
            if longer {
                best = Some((repo, relative));
            }
        }
        best
    }
}

/// A best-effort absolute path for a file that does not exist — the deleted
/// producer case, where `canonicalize` fails but the index still holds rows
/// for the path.
fn absolutize(file: &Path) -> std::path::PathBuf {
    if file.is_absolute() {
        return file.to_path_buf();
    }
    match std::env::current_dir() {
        Ok(cwd) => {
            let joined = cwd.join(file);
            // `canonicalize` on the parent resolves the symlinked temp dirs
            // macOS hands out (`/var` -> `/private/var`), which is what makes
            // a path under one comparable with an indexed repo root.
            match (joined.parent(), joined.file_name()) {
                (Some(parent), Some(name)) => match parent.canonicalize() {
                    Ok(parent) => parent.join(name),
                    Err(_) => joined,
                },
                _ => joined,
            }
        }
        Err(_) => file.to_path_buf(),
    }
}

/// A scanner build as a person reads it: `0.3.134`, or `0.3.134 (1a2b3c4)`
/// when a commit was stamped.
pub fn shown_build(version: &str, build: Option<&crate::cloud_storage::ScannerBuild>) -> String {
    match build {
        Some(build) => format!(
            "{version} ({})",
            build.commit.get(..7).unwrap_or(&build.commit)
        ),
        None => version.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn repo(path: &str, name: &str) -> IndexedRepo {
        IndexedRepo {
            path: path.to_string(),
            name: name.to_string(),
            services: Vec::new(),
            files: BTreeMap::new(),
            uses: None,
            unread: BTreeMap::new(),
            read_from_hosted: false,
        }
    }

    #[test]
    fn a_file_resolves_to_the_nearest_indexed_repo() {
        // A workspace can list a monorepo and one of its packages; the file
        // belongs to the package, not to the tree that contains it.
        let index = LocalIndex {
            hosted_identity: None,
            hosted_workspace: None,
            repos_detected_by: None,
            repos_added: Vec::new(),
            repos_excluded: Vec::new(),
            hosted_checked_at: None,
            hosted_source_key: None,
            matched: Vec::new(),
            version: READ_MODEL_VERSION,
            scanner_version: "test".to_string(),
            scanner_build: None,
            indexed_at: "2026-09-06T00:00:00Z".to_string(),
            repos: vec![repo("/w/mono", "mono"), repo("/w/mono/packages/api", "api")],
            type_check: None,
        };
        let (found, relative, tree) = index
            .locate_file(Path::new("/w/mono/packages/api/src/routes.ts"))
            .unwrap();
        assert_eq!(found.name, "api");
        assert_eq!(relative, "src/routes.ts");
        assert_eq!(tree, Tree::at(Path::new("/w/mono/packages/api")));
    }

    /// An `index.json` written before the possible-pair answers existed still
    /// reads, and an index with none writes no key.
    #[test]
    fn an_index_without_possible_pairs_reads_and_writes_no_key() {
        let index = LocalIndex {
            hosted_identity: None,
            hosted_workspace: None,
            repos_detected_by: None,
            repos_added: Vec::new(),
            repos_excluded: Vec::new(),
            hosted_checked_at: None,
            hosted_source_key: None,
            matched: Vec::new(),
            version: READ_MODEL_VERSION,
            scanner_version: "test".to_string(),
            scanner_build: None,
            indexed_at: "2026-09-06T00:00:00Z".to_string(),
            repos: vec![repo("/w/api", "api")],
            type_check: None,
        };
        let written = serde_json::to_value(&index).unwrap();
        assert!(written.get("matched").is_none(), "{written}");
        let read: LocalIndex = serde_json::from_value(written).expect("an older index reads");
        assert!(read.matched.is_empty());
    }

    #[test]
    fn a_file_outside_every_repo_resolves_to_nothing() {
        let index = LocalIndex {
            hosted_identity: None,
            hosted_workspace: None,
            repos_detected_by: None,
            repos_added: Vec::new(),
            repos_excluded: Vec::new(),
            hosted_checked_at: None,
            hosted_source_key: None,
            matched: Vec::new(),
            version: READ_MODEL_VERSION,
            scanner_version: "test".to_string(),
            scanner_build: None,
            indexed_at: "2026-09-06T00:00:00Z".to_string(),
            repos: vec![repo("/w/api", "api")],
            type_check: None,
        };
        assert!(
            index
                .locate_file(Path::new("/elsewhere/src/x.ts"))
                .is_none()
        );
    }

    /// A service record written before this scanner counted functions and
    /// types still reads, as zero of each (carrick#1321).
    ///
    /// The index on disk outlives the binary that wrote it: `carrick check`
    /// reads it on every edit, and a field added without a default would make
    /// the whole index unreadable until the next scan.
    #[test]
    fn an_older_service_record_reads_without_the_new_counts() {
        let older = serde_json::json!({
            "name": "api",
            "commit": "abc1234",
            "indexed_at": "2026-09-06T00:00:00Z",
            "boundary": null,
            "routes": 111,
            "calls": 1
        });
        let service: IndexedService = serde_json::from_value(older).expect("an older record reads");
        assert_eq!(service.routes, 111);
        assert_eq!(service.functions, 0);
        assert_eq!(service.types, 0);
    }

    #[test]
    fn a_row_with_no_source_is_not_stated() {
        assert_eq!(Source::of(Some(ResolutionSource::Model)), Source::Candidate);
        assert_eq!(
            Source::of(Some(ResolutionSource::InlineLiteral)),
            Source::Candidate
        );
        assert_eq!(
            Source::of(Some(ResolutionSource::FileBasedRoute)),
            Source::Fact
        );
        // A row that recorded no source states nothing: neither the model nor
        // a pass spoke for it (carrick#1642).
        assert_eq!(Source::of(None), Source::NotStated);
        assert_eq!(Source::NotStated.as_str(), "not_stated");
        assert_eq!(
            serde_json::to_value(Source::NotStated).unwrap(),
            "not_stated"
        );
    }

    /// Every variant, written so that adding one fails to compile here until
    /// it is listed.
    fn every_resolution_source() -> Vec<ResolutionSource> {
        use ResolutionSource::*;
        let all = vec![
            RequestSpec,
            SameFileWrapper,
            ImportedMember,
            RequestSummary,
            WholeUrlEnv,
            EnvBasePath,
            LiteralBasePath,
            NewUrl,
            FileBasedRoute,
            DescriptorRoute,
            ClassController,
            DecoratorRoute,
            ReceiverType,
            InlineLiteral,
            LibraryClaim,
            Model,
            DeclaredOperation,
            GraphqlSchema,
            GraphqlDocument,
            SocketCall,
            EventBus,
            RequestDescriptor,
        ];
        for source in &all {
            match source {
                RequestSpec | SameFileWrapper | ImportedMember | RequestSummary | WholeUrlEnv
                | EnvBasePath | LiteralBasePath | NewUrl | FileBasedRoute | DescriptorRoute
                | ClassController | DecoratorRoute | ReceiverType | InlineLiteral
                | LibraryClaim | Model | DeclaredOperation | GraphqlSchema | GraphqlDocument
                | SocketCall | EventBus | RequestDescriptor => {}
            }
        }
        all
    }

    /// The pull-request fold and the local index decide fact against
    /// candidate with one rule, the one `is_candidate` states (carrick#1642).
    #[test]
    fn the_pr_fold_and_the_local_index_read_one_split() {
        use crate::findings::EdgeSource;
        let mut candidates = Vec::new();
        for source in every_resolution_source() {
            let fold = EdgeSource::fold([Some(source)]);
            let local = Source::of(Some(source));
            if source.is_candidate() {
                candidates.push(source);
                assert_eq!(fold, Some(EdgeSource::Candidate), "{source:?}");
                assert_eq!(local, Source::Candidate, "{source:?}");
            } else {
                assert_eq!(fold, Some(EdgeSource::Fact), "{source:?}");
                assert_eq!(local, Source::Fact, "{source:?}");
            }
        }
        // The cloud's `isCandidateSource` names exactly these three.
        assert_eq!(
            candidates,
            vec![
                ResolutionSource::InlineLiteral,
                ResolutionSource::Model,
                ResolutionSource::RequestDescriptor
            ]
        );
    }
}
