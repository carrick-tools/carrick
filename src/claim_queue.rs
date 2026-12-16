//! The helper queue: the service's own definitions that waiting call sites
//! stop on, one entry per definition, busiest first. It goes on the index
//! blob as `claim_queue`, and to the file `CARRICK_QUESTION_QUEUE_OUT` names
//! when that is set, for a later step to ask about. It is never a row and
//! never an input to matching, findings or the PR result.
//!
//! - **Which sites wait.** Every unread site ([`crate::unread_sites`]) that
//!   reached a labelled library call whose member holds an operation claim
//!   in the library claims the scan loaded, whatever word the walk stopped
//!   on (a member with none is a library question, not a helper one), and that is no GraphQL call and no
//!   procedure (RPC) call (by its kind, a `procedure_*` stop, a procedure
//!   end, or its label op's protocol): their names come from library
//!   claims. One site is one call, by file and span, however many rows
//!   stand at it.
//! - **Its definition.** What the walk's call reaches, read by the compiler
//!   rows ([`Reached`]): a definition of the repository is the definition.
//!   A call into the platform or a package, or through an interface member
//!   (no body), waits on the named function whose body holds it. A call the
//!   rows do not resolve, at module level, on a definition the service's
//!   definitions do not hold (another service's), or on one with no last
//!   line, is counted (`claim_queue_unresolved`) and never queued.
//! - **Identity.** A definition is its repo-relative file, its qualified
//!   name as the extractor keys it in that file, its occurrence among
//!   same-named definitions of that file in line order, its first line, and
//!   the sha256 of its lines (first to last, as read from disk): a moved
//!   definition keeps its hash, an edit inside it changes it.
//! - **Order and cap.** Most waiting sites first, then file, name and
//!   occurrence. At most [`MAX_PER_SERVICE`] entries; the rest are counted
//!   in `claim_queue_not_listed`.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::Path;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::possible_calls::{LabelledEndRef, PossibleCall};
use crate::request_summary::Stop;
use crate::request_summary::decided_sites::SiteLabel;
use crate::unread_sites::UnreadSite;
use crate::visitor::{FunctionDefinition, MODULE_SCOPE_KEY};

/// The most queue entries one service's blob carries.
pub const MAX_PER_SERVICE: usize = 3000;

/// The most `file:line` samples an entry carries.
pub const SAMPLE: usize = 5;

/// The file a scan writes every service's queue to, when set.
pub const QUEUE_OUT_ENV: &str = "CARRICK_QUESTION_QUEUE_OUT";

/// The version that file's object states.
pub const QUEUE_OUT_VERSION: &str = "carrick.question-queue/1";

/// What one call the walk read reaches.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reached {
    /// A definition of the repository: its repo-relative file and its key
    /// there.
    Definition { file: String, key: String },
    /// No function of the repository: the platform, a package, or a
    /// declaration with no body (an interface member).
    NoFunction,
    /// The rows do not say: the stop word the walk read there.
    Unknown(&'static str),
}

/// One call discovery read, as the queue reads it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CallAt {
    /// The key of the definition whose body holds the call; none at module
    /// level.
    pub holder: Option<String>,
    pub reached: Reached,
    /// The call reaches a procedure (RPC) or GraphQL op, by its labelled
    /// end or its label's protocol: its name comes from the library claim,
    /// never from a helper.
    pub library_named: bool,
}

/// Each call discovery recorded a site, a stop or a miss at, by
/// repo-relative file and SWC span (the span [`UnreadSite`] carries).
pub type Callees = BTreeMap<At, CallAt>;

/// A call by repo-relative file and SWC span.
pub type At = (String, u32, u32);

/// One definition waiting call sites stop on (`claim_queue[]`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClaimQueueEntry {
    pub definition: Definition,
    /// Distinct waiting call sites.
    pub waiting: u32,
    /// The protocols the waiting sites' labels say (`http`, `pubsub`,
    /// `socket`), sorted; empty when none says one.
    #[serde(default)]
    pub protocols: Vec<String>,
    /// `consumer` or `producer` when every waiting site that says one says
    /// the same, `mixed` when they differ; absent when none says.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role: Option<String>,
    /// Up to [`SAMPLE`] waiting sites as `file:line`, by file then line.
    #[serde(default)]
    pub sample: Vec<String>,
}

/// A definition's identity ([`crate::claim_queue`]).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct Definition {
    /// Repo-relative, `/`-separated.
    pub file: String,
    /// The qualified name (`AuditClient.post`).
    pub name: String,
    /// 1-based, among definitions of the same name in the file, by line.
    pub occurrence: u32,
    /// 1-based first line.
    pub line: u32,
    /// sha256 hex of the definition's lines, first to last.
    pub sha256: String,
}

/// A service's queue, with what it left out.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Queue {
    pub entries: Vec<ClaimQueueEntry>,
    /// Definitions past [`MAX_PER_SERVICE`].
    pub not_listed: u32,
    /// Waiting sites with no definition to ask about.
    pub unresolved: u32,
    /// The same sites by why ([`cause`]); the counts sum to `unresolved`.
    pub unresolved_by_cause: BTreeMap<String, u32>,
}

impl Queue {
    /// Write the queue on the blob: each key only when it says something.
    pub fn attach(self, data: &mut crate::cloud_storage::CloudRepoData) {
        data.claim_queue = (!self.entries.is_empty()).then_some(self.entries);
        data.claim_queue_not_listed = (self.not_listed > 0).then_some(self.not_listed);
        data.claim_queue_unresolved = (self.unresolved > 0).then_some(self.unresolved);
        data.claim_queue_unresolved_by_cause =
            (!self.unresolved_by_cause.is_empty()).then_some(self.unresolved_by_cause);
    }
}

/// What a waiting site says, gathered over its rows.
#[derive(Default)]
struct Waiting {
    line: u32,
    kinds: BTreeSet<String>,
    roles: BTreeSet<String>,
}

/// Whether a row with these fields waits on a helper: its labelled end
/// holds an operation claim in `labels` (the one lookup that decides
/// `no_op_claim`), whatever word the walk stopped on.
fn waits(
    end: Option<&LabelledEndRef>,
    labels: &[SiteLabel],
    reason: Stop,
    also: &[Stop],
    kind: Option<&str>,
) -> bool {
    end.is_some_and(|end| SiteLabel::holds_op(labels, end))
        && reason != Stop::NoOpClaim
        && !reason.is_procedure()
        && !also.iter().any(|stop| stop.is_procedure())
        && kind != Some("graphql")
}

/// The service's queue from its unread sites: the stops it saved
/// (`stops`) and its possible calls (`listed`), as
/// [`crate::unread_sites::attach`] writes them, before any cap. `callees`
/// is discovery's reading of each call; `definitions` the service's own.
pub fn of(
    stops: &[UnreadSite],
    listed: &[PossibleCall],
    callees: &Callees,
    labels: &[SiteLabel],
    definitions: &HashMap<String, FunctionDefinition>,
    root: &Path,
) -> Queue {
    let (groups, unresolved_by_cause) = grouped(stops, listed, callees, labels, definitions, root);
    let unresolved = unresolved_by_cause.values().sum();
    let mut entries: Vec<ClaimQueueEntry> = groups
        .into_iter()
        .map(|(definition, sites)| entry(definition, sites))
        .collect();
    entries.sort_by(|a, b| {
        b.waiting
            .cmp(&a.waiting)
            .then_with(|| a.definition.file.cmp(&b.definition.file))
            .then_with(|| a.definition.name.cmp(&b.definition.name))
            .then_with(|| a.definition.occurrence.cmp(&b.definition.occurrence))
    });
    let not_listed = entries.len().saturating_sub(MAX_PER_SERVICE) as u32;
    entries.truncate(MAX_PER_SERVICE);
    Queue {
        entries,
        not_listed,
        unresolved,
        unresolved_by_cause,
    }
}

/// Each waiting site of [`of`]'s list with the definition it waits on, by
/// site: the one grouping the queue and the house claims read
/// ([`crate::house_claims`]).
pub fn waiting_sites(
    stops: &[UnreadSite],
    listed: &[PossibleCall],
    callees: &Callees,
    labels: &[SiteLabel],
    definitions: &HashMap<String, FunctionDefinition>,
    root: &Path,
) -> BTreeMap<At, Definition> {
    grouped(stops, listed, callees, labels, definitions, root)
        .0
        .into_iter()
        .flat_map(|(definition, sites)| {
            sites
                .into_iter()
                .map(move |(at, _)| (at, definition.clone()))
        })
        .collect()
}

/// Each definition's identity as this scan reads it, by the identity a
/// claim names (file, name, occurrence): what tells a kept answer current
/// from stale ([`crate::house_claims::kept`]).
pub fn current<'a>(
    definitions: &HashMap<String, FunctionDefinition>,
    root: &'a Path,
) -> impl Fn(&Definition) -> Option<Definition> + 'a {
    let known = Known::of(definitions, root);
    move |claimed| {
        known
            .lookup(&claimed.file, &claimed.name)
            .ok()
            .filter(|now| now.occurrence == claimed.occurrence)
    }
}

/// Waiting sites by the definition they wait on.
type Groups = BTreeMap<Definition, Vec<(At, Waiting)>>;

/// The waiting sites of [`of`]'s list grouped by definition, and how many
/// have none to ask about, by [`cause`].
fn grouped(
    stops: &[UnreadSite],
    listed: &[PossibleCall],
    callees: &Callees,
    labels: &[SiteLabel],
    definitions: &HashMap<String, FunctionDefinition>,
    root: &Path,
) -> (Groups, BTreeMap<String, u32>) {
    let mut sites: BTreeMap<At, Waiting> = BTreeMap::new();
    let mut note =
        |file: &str, line: u32, span: (u32, u32), kind: Option<&str>, role: Option<&str>| {
            let site = sites
                .entry((file.to_string(), span.0, span.1))
                .or_insert_with(|| Waiting {
                    line,
                    ..Waiting::default()
                });
            site.kinds.extend(kind.map(str::to_string));
            site.roles.extend(role.map(str::to_string));
        };
    for row in stops {
        if waits(
            row.labelled_end.as_ref(),
            labels,
            row.reason,
            &row.also,
            row.kind.as_deref(),
        ) {
            note(
                &row.file,
                row.line,
                (row.span_start, row.span_end),
                row.kind.as_deref(),
                row.role.as_deref(),
            );
        }
    }
    for call in listed {
        if waits(
            call.labelled_end.as_ref(),
            labels,
            call.unread.reason,
            &[],
            call.kind.as_deref(),
        ) {
            note(
                &call.file_path,
                call.line_number,
                (call.span_start, call.span_end),
                call.kind.as_deref(),
                call.role.as_deref(),
            );
        }
    }
    let known = Known::of(definitions, root);
    let mut groups: Groups = BTreeMap::new();
    let mut unresolved: BTreeMap<String, u32> = BTreeMap::new();
    for (at, site) in sites {
        let Some(call) = callees.get(&at) else {
            *unresolved.entry(cause::NOT_WALKED.to_string()).or_default() += 1;
            continue;
        };
        if call.library_named {
            continue;
        }
        let definition = match &call.reached {
            Reached::Definition { file, key } => known.lookup(file, key),
            Reached::NoFunction => match call.holder.as_deref() {
                Some(holder) => known.lookup(&at.0, holder),
                None => Err(cause::MODULE_LEVEL.to_string()),
            },
            Reached::Unknown(word) => Err(format!("{}{word}", cause::CALLEE_UNRESOLVED)),
        };
        match definition {
            Ok(definition) => groups.entry(definition).or_default().push((at, site)),
            Err(cause) => *unresolved.entry(cause).or_default() += 1,
        }
    }
    (groups, unresolved)
}

/// Why a waiting site has no definition to ask about
/// (`claim_queue_unresolved_by_cause`): one word per site, so the counts sum
/// to `claim_queue_unresolved`.
pub mod cause {
    /// Discovery recorded nothing at the call.
    pub const NOT_WALKED: &str = "not_walked";
    /// A call into the platform, a package or an interface member written
    /// at module level: no house definition holds it.
    pub const MODULE_LEVEL: &str = "module_level";
    /// The definition (or the one holding the call) is in a file none of
    /// this service's definitions are in, and the repository does not hold
    /// it to read: outside the root, missing, unreadable or not parsing.
    pub const OTHER_SERVICE: &str = "other_service";
    /// The file is another service's, read where it stands, and no
    /// definition of it has that key.
    pub const NOT_KEYED_ELSEWHERE: &str = "not_keyed_elsewhere";
    /// The file is this service's, but no definition of it has that key (a
    /// function written as a value, a getter).
    pub const NOT_KEYED: &str = "not_keyed";
    /// The definition has no last line, so its hash could not see an edit.
    pub const NO_LINE_SPAN: &str = "no_line_span";
    /// The definition's file did not read, or is shorter than its lines.
    pub const UNREADABLE: &str = "unreadable_file";
    /// The compiler rows do not resolve the call; the stop word they read
    /// follows (`callee_unresolved:unread_expression`).
    pub const CALLEE_UNRESOLVED: &str = "callee_unresolved:";
}

fn entry(definition: Definition, sites: Vec<(At, Waiting)>) -> ClaimQueueEntry {
    let mut protocols: BTreeSet<String> = BTreeSet::new();
    let mut roles: BTreeSet<String> = BTreeSet::new();
    let mut at: BTreeSet<(String, u32)> = BTreeSet::new();
    for ((file, _, _), site) in &sites {
        protocols.extend(site.kinds.iter().cloned());
        roles.extend(site.roles.iter().cloned());
        at.insert((file.clone(), site.line));
    }
    let role = match roles.len() {
        0 => None,
        1 => roles.into_iter().next(),
        _ => Some("mixed".to_string()),
    };
    ClaimQueueEntry {
        definition,
        waiting: sites.len() as u32,
        protocols: protocols.into_iter().collect(),
        role,
        sample: at
            .into_iter()
            .take(SAMPLE)
            .map(|(file, line)| format!("{file}:{line}"))
            .collect(),
    }
}

/// The definition `name` of the repo-relative `file`, as the claim queue
/// identifies it: the one identity every queue hashes by, or why there is
/// none ([`cause`]).
pub(crate) fn definition_at(
    definitions: &HashMap<String, FunctionDefinition>,
    root: &Path,
    file: &str,
    name: &str,
) -> Result<Definition, String> {
    Known::of(definitions, root).lookup(file, name)
}

/// A file's definitions by key, each with its first and last line.
type FileLines = HashMap<String, (u32, u32)>;

/// The service's definitions by repo-relative file and key, each with its
/// first and last line and its occurrence.
struct Known<'a> {
    root: &'a Path,
    by_key: HashMap<(String, String), (u32, u32, u32)>,
    texts: std::cell::RefCell<HashMap<String, Option<String>>>,
    /// The definitions of files this service holds none of, read where
    /// they stand ([`Self::elsewhere`]): each key's first and last line;
    /// none when the file is not read.
    elsewhere: std::cell::RefCell<HashMap<String, Option<FileLines>>>,
}

impl<'a> Known<'a> {
    fn of(definitions: &HashMap<String, FunctionDefinition>, root: &'a Path) -> Self {
        let mut by_file: BTreeMap<(String, String), Vec<(u32, u32)>> = BTreeMap::new();
        for definition in definitions.values() {
            if definition.name == MODULE_SCOPE_KEY {
                continue;
            }
            let file = crate::site_rows::relative(root, &definition.file_path.to_string_lossy());
            by_file
                .entry((file, definition.name.clone()))
                .or_default()
                .push((definition.line_number, definition.end_line));
        }
        let mut by_key = HashMap::new();
        for (key, mut lines) in by_file {
            lines.sort();
            // A key names one definition of its file; the first by line
            // stands for it.
            let (line, end) = lines[0];
            by_key.insert(key, (line, end, 1));
        }
        Known {
            root,
            by_key,
            texts: Default::default(),
            elsewhere: Default::default(),
        }
    }

    /// The definition `key` of `file`, or why there is none ([`cause`]).
    fn lookup(&self, file: &str, key: &str) -> Result<Definition, String> {
        let Some(&(line, end, occurrence)) = self.by_key.get(&(file.to_string(), key.to_string()))
        else {
            if self.by_key.keys().any(|(known, _)| known == file) {
                return Err(cause::NOT_KEYED.to_string());
            }
            return self.elsewhere(file, key);
        };
        // With no last line the hash could not see an edit inside it.
        if line == 0 || end < line {
            return Err(cause::NO_LINE_SPAN.to_string());
        }
        let sha256 = self
            .lines_hash(file, line, end)
            .ok_or_else(|| cause::UNREADABLE.to_string())?;
        Ok(Definition {
            file: file.to_string(),
            name: key.to_string(),
            occurrence,
            line,
            sha256,
        })
    }

    /// The definition `key` of a file none of this service's definitions are
    /// in, read where it stands: a wrapper of another package of the
    /// repository, which the walk reached. Its lines are the ones the
    /// package's own scan gives it (the extractor discovery runs reads
    /// them), so its identity is the same on both sides. A file outside the
    /// root, or one that does not read, stays [`cause::OTHER_SERVICE`]; a
    /// span is never guessed.
    fn elsewhere(&self, file: &str, key: &str) -> Result<Definition, String> {
        let (line, end) = match self
            .elsewhere
            .borrow_mut()
            .entry(file.to_string())
            .or_insert_with(|| self.read_elsewhere(file))
        {
            None => return Err(cause::OTHER_SERVICE.to_string()),
            Some(spans) => match spans.get(key) {
                None => return Err(cause::NOT_KEYED_ELSEWHERE.to_string()),
                Some(&lines) => lines,
            },
        };
        if line == 0 || end < line {
            return Err(cause::NO_LINE_SPAN.to_string());
        }
        let sha256 = self
            .lines_hash(file, line, end)
            .ok_or_else(|| cause::UNREADABLE.to_string())?;
        Ok(Definition {
            file: file.to_string(),
            name: key.to_string(),
            occurrence: 1,
            line,
            sha256,
        })
    }

    /// Every definition of `file` by key, with its first and last line:
    /// none unless the file is inside the repository root, reads and
    /// parses.
    fn read_elsewhere(&self, file: &str) -> Option<FileLines> {
        let text = read_inside_root(self.root, file)?;
        let path = file
            .split('/')
            .fold(self.root.to_path_buf(), |path, part| path.join(part));
        let stated = crate::pr_functions::stated_in(&path, file.to_string(), text)?;
        Some(
            stated
                .into_iter()
                .map(|(name, stated)| (name, (stated.line, stated.end_line)))
                .collect(),
        )
    }

    /// sha256 hex of lines `first..=last` (1-based) of `file`, joined by
    /// `\n`; none when the file does not read or is shorter.
    fn lines_hash(&self, file: &str, first: u32, last: u32) -> Option<String> {
        let mut texts = self.texts.borrow_mut();
        let text = texts
            .entry(file.to_string())
            .or_insert_with(|| {
                let path = file
                    .split('/')
                    .fold(self.root.to_path_buf(), |path, part| path.join(part));
                std::fs::read_to_string(path).ok()
            })
            .as_ref()?;
        let lines: Vec<&str> = text.lines().collect();
        let from = first as usize - 1;
        let to = last as usize;
        if to > lines.len() {
            return None;
        }
        Some(format!(
            "{:x}",
            Sha256::digest(lines[from..to].join("\n").as_bytes())
        ))
    }
}

/// The text of the repo-relative `file` when it is inside the repository
/// `root` and reads: the one place a definition outside the service's own
/// files is read from ([`Known::elsewhere`], and the applier reading the
/// wrapper a kept answer names). A path that climbs out of the root or
/// names a root of its own, and a link that leaves it, are not the
/// repository's file.
pub(crate) fn read_inside_root(root: &Path, file: &str) -> Option<String> {
    use std::path::Component;
    if Path::new(file)
        .components()
        .any(|part| !matches!(part, Component::Normal(_) | Component::CurDir))
    {
        return None;
    }
    let path = file
        .split('/')
        .fold(root.to_path_buf(), |path, part| path.join(part));
    let inside = path.canonicalize().ok()?;
    if !inside.starts_with(root.canonicalize().ok()?) {
        return None;
    }
    std::fs::read_to_string(inside).ok()
}

/// Write every service's queue to the file [`QUEUE_OUT_ENV`] names, when
/// set: one object per scan run, `{"version", "claim_queue": [{"service",
/// ...entry}], ...}`, every service of the run in one `claim_queue`. A file
/// already there is read and its whole `claim_queue` replaced; every other
/// key (the type queue) is kept. Written whether or not the run uploads.
pub fn write_out<'a>(
    services: impl IntoIterator<Item = &'a crate::cloud_storage::CloudRepoData>,
) -> Result<(), String> {
    let Ok(path) = std::env::var(QUEUE_OUT_ENV) else {
        return Ok(());
    };
    write_out_to(Path::new(&path), services)
}

/// The service id a queue entry in the out file carries: the service's
/// name, else the repository's.
pub fn service_id(data: &crate::cloud_storage::CloudRepoData) -> String {
    data.service_name
        .clone()
        .unwrap_or_else(|| data.repo_name.clone())
}

/// [`write_out`] to `path`.
pub fn write_out_to<'a>(
    path: &Path,
    services: impl IntoIterator<Item = &'a crate::cloud_storage::CloudRepoData>,
) -> Result<(), String> {
    let mut object = std::fs::read(path)
        .ok()
        .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).ok())
        .and_then(|value| match value {
            serde_json::Value::Object(object) => Some(object),
            _ => None,
        })
        .unwrap_or_default();
    let mut queue: Vec<serde_json::Value> = Vec::new();
    for data in services {
        let id = service_id(data);
        for entry in data.claim_queue.iter().flatten() {
            let mut value = serde_json::to_value(entry).map_err(|e| e.to_string())?;
            if let serde_json::Value::Object(fields) = &mut value {
                fields.insert("service".to_string(), serde_json::Value::String(id.clone()));
            }
            queue.push(value);
        }
    }
    object.insert(
        "version".to_string(),
        serde_json::Value::String(QUEUE_OUT_VERSION.to_string()),
    );
    object.insert("claim_queue".to_string(), serde_json::Value::Array(queue));
    if let Some(parent) = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
    {
        std::fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
    }
    let bytes =
        serde_json::to_vec(&serde_json::Value::Object(object)).map_err(|e| e.to_string())?;
    std::fs::write(path, bytes).map_err(|e| format!("{}: {e}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    const AUDIT: &str =
        "export class AuditClient {\n  post(path: string) {\n    return send(path);\n  }\n}\n";
    const PING: &str = "export async function ping() {\n  return fetch(statusUrl);\n}\n";

    /// A repo of two files and the service's definitions over it.
    fn repo() -> (tempfile::TempDir, HashMap<String, FunctionDefinition>) {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("src")).unwrap();
        std::fs::write(dir.path().join("src/audit.ts"), AUDIT).unwrap();
        std::fs::write(dir.path().join("src/ping.ts"), PING).unwrap();
        let definition = |name: &str, file: &str, line: u32, end: u32| {
            let definition: FunctionDefinition = serde_json::from_value(serde_json::json!({
                "name": name,
                "file_path": dir.path().join(file),
                "node_type": "function_declaration",
                "arguments": [],
                "line_number": line,
                "end_line": end,
            }))
            .unwrap();
            (name.to_string(), definition)
        };
        let definitions = HashMap::from([
            definition("AuditClient.post", "src/audit.ts", 2, 4),
            definition("ping", "src/ping.ts", 1, 3),
            definition(MODULE_SCOPE_KEY, "src/ping.ts", 1, 3),
        ]);
        (dir, definitions)
    }

    fn site(file: &str, line: u32, start: u32, reason: &str, kind: Option<&str>) -> UnreadSite {
        let mut row = serde_json::json!({
            "file": file, "line": line, "span_start": start, "span_end": start + 5,
            "reason": reason, "slot": "path", "depth": 1,
            "labelled_end": {"package": "lib:lib.dom.d.ts", "export": "fetch", "member": null},
            "role": "consumer",
        });
        if let Some(kind) = kind {
            row["kind"] = serde_json::json!(kind);
        }
        serde_json::from_value(row).unwrap()
    }

    /// The library claims the fixture sites' ends are read against: the
    /// `fetch` the sites reach holds a send claim.
    fn fetch_labels() -> Vec<SiteLabel> {
        vec![label("lib:lib.dom.d.ts", "fetch", None, Some("send"))]
    }

    fn label(package: &str, export: &str, member: Option<&str>, op: Option<&str>) -> SiteLabel {
        serde_json::from_value(serde_json::json!({
            "package": package, "export": export, "member": member,
            "role": "http_client", "op": op,
        }))
        .unwrap()
    }

    fn call(holder: Option<&str>, reached: Reached) -> CallAt {
        CallAt {
            holder: holder.map(str::to_string),
            reached,
            library_named: false,
        }
    }

    fn post() -> Reached {
        Reached::Definition {
            file: "src/audit.ts".to_string(),
            key: "AuditClient.post".to_string(),
        }
    }

    fn at(file: &str, start: u32) -> At {
        (file.to_string(), start, start + 5)
    }

    /// Three callers of a house helper wait on it, a platform call waits on
    /// the function that holds it, and a call the rows do not resolve is
    /// counted. The busiest definition comes first, with its identity read
    /// from the definition's own lines.
    #[test]
    fn waiting_sites_group_by_the_definition_their_call_reaches() {
        let (dir, definitions) = repo();
        let stops = vec![
            site("src/a.ts", 4, 100, "several_implementations", Some("http")),
            site("src/b.ts", 4, 100, "several_implementations", Some("http")),
            // A second row at the same call is the same waiting site.
            site("src/b.ts", 4, 100, "several_values", Some("http")),
            site("src/c.ts", 9, 300, "several_implementations", Some("http")),
            site("src/ping.ts", 2, 40, "injected_callee", Some("http")),
            site("src/d.ts", 1, 10, "several_values", Some("http")),
        ];
        let callees = Callees::from([
            (at("src/a.ts", 100), call(Some("placeOrder"), post())),
            (at("src/b.ts", 100), call(Some("signUp"), post())),
            (at("src/c.ts", 300), call(Some("charge"), post())),
            (
                at("src/ping.ts", 40),
                call(Some("ping"), Reached::NoFunction),
            ),
            (
                at("src/d.ts", 10),
                call(Some("load"), Reached::Unknown("unread_expression")),
            ),
        ]);
        let queue = of(
            &stops,
            &[],
            &callees,
            &fetch_labels(),
            &definitions,
            dir.path(),
        );
        let names: Vec<(&str, u32)> = queue
            .entries
            .iter()
            .map(|entry| (entry.definition.name.as_str(), entry.waiting))
            .collect();
        assert_eq!(names, vec![("AuditClient.post", 3), ("ping", 1)]);
        assert_eq!(queue.unresolved, 1);
        assert_eq!(queue.not_listed, 0);
        let post = &queue.entries[0];
        assert_eq!(post.definition.file, "src/audit.ts");
        assert_eq!((post.definition.line, post.definition.occurrence), (2, 1));
        let lines = "  post(path: string) {\n    return send(path);\n  }";
        assert_eq!(
            post.definition.sha256,
            format!("{:x}", Sha256::digest(lines.as_bytes()))
        );
        assert_eq!(post.protocols, vec!["http".to_string()]);
        assert_eq!(post.role.as_deref(), Some("consumer"));
        assert_eq!(post.sample, vec!["src/a.ts:4", "src/b.ts:4", "src/c.ts:9"]);
    }

    /// A row with no labelled end, a library question (`no_op_claim`), a
    /// GraphQL call, a procedure stop and a call discovery read as a
    /// procedure call wait on no helper: none is queued or counted.
    #[test]
    fn library_graphql_and_procedure_sites_are_not_queued() {
        let (dir, definitions) = repo();
        let mut unlabelled = site("src/a.ts", 1, 10, "several_values", Some("http"));
        unlabelled.labelled_end = None;
        let stops = vec![
            unlabelled,
            site("src/a.ts", 2, 20, "no_op_claim", Some("http")),
            site("src/a.ts", 3, 30, "several_values", Some("graphql")),
            site(
                "src/a.ts",
                4,
                40,
                "procedure_router_outside_repo",
                Some("http"),
            ),
            site("src/a.ts", 5, 50, "several_values", Some("http")),
        ];
        let mut procedure = call(Some("list"), post());
        procedure.library_named = true;
        let callees = Callees::from([
            (at("src/a.ts", 10), call(Some("x"), post())),
            (at("src/a.ts", 20), call(Some("x"), post())),
            (at("src/a.ts", 30), call(Some("x"), post())),
            (at("src/a.ts", 40), call(Some("x"), post())),
            (at("src/a.ts", 50), procedure),
        ]);
        let queue = of(
            &stops,
            &[],
            &callees,
            &fetch_labels(),
            &definitions,
            dir.path(),
        );
        assert_eq!(queue, Queue::default());
    }

    /// A possible call waits as a stop does, and sites that disagree on the
    /// role make the entry `mixed`.
    #[test]
    fn possible_calls_wait_and_disagreeing_roles_are_mixed() {
        let (dir, definitions) = repo();
        let mut producer = site("src/a.ts", 1, 10, "several_values", Some("pubsub"));
        producer.role = Some("producer".to_string());
        let listed: PossibleCall = serde_json::from_value(serde_json::json!({
            "file_path": "src/b.ts", "line_number": 7, "span_start": 70, "span_end": 75,
            "kind": "http", "role": "consumer",
            "labelled_end": {"package": "lib:lib.dom.d.ts", "export": "fetch", "member": null},
            "unread": {"slot": "path", "reason": "several_values"}, "trace_depth": 1,
        }))
        .unwrap();
        let callees = Callees::from([
            (at("src/a.ts", 10), call(Some("x"), post())),
            (at("src/b.ts", 70), call(Some("y"), post())),
        ]);
        let queue = of(
            &[producer],
            &[listed],
            &callees,
            &fetch_labels(),
            &definitions,
            dir.path(),
        );
        assert_eq!(queue.entries.len(), 1);
        let entry = &queue.entries[0];
        assert_eq!(entry.waiting, 2);
        assert_eq!(entry.protocols, vec!["http", "pubsub"]);
        assert_eq!(entry.role.as_deref(), Some("mixed"));
    }

    /// Every site with no definition to ask is counted by why, never
    /// queued, and the causes sum to the total: a platform call at module
    /// level, a definition in another service's file, a key the service's
    /// file does not hold, a call the rows do not resolve (with its stop
    /// word), and a call discovery did not record.
    #[test]
    fn sites_with_no_definition_to_ask_are_counted_by_cause() {
        let (dir, definitions) = repo();
        let stops: Vec<UnreadSite> = (1..=5)
            .map(|n| site("src/a.ts", n, 10 * n, "several_values", Some("http")))
            .collect();
        let callees = Callees::from([
            (at("src/a.ts", 10), call(None, Reached::NoFunction)),
            (
                at("src/a.ts", 20),
                call(
                    Some("x"),
                    Reached::Definition {
                        file: "sibling/src/lib.ts".to_string(),
                        key: "helper".to_string(),
                    },
                ),
            ),
            (
                at("src/a.ts", 30),
                call(
                    Some("x"),
                    Reached::Definition {
                        file: "src/audit.ts".to_string(),
                        key: "AuditClient.get".to_string(),
                    },
                ),
            ),
            (
                at("src/a.ts", 40),
                call(Some("x"), Reached::Unknown("unread_expression")),
            ),
        ]);
        let queue = of(
            &stops,
            &[],
            &callees,
            &fetch_labels(),
            &definitions,
            dir.path(),
        );
        assert!(queue.entries.is_empty());
        assert_eq!(queue.unresolved, 5);
        assert_eq!(
            queue.unresolved_by_cause,
            BTreeMap::from([
                ("callee_unresolved:unread_expression".to_string(), 1),
                (cause::MODULE_LEVEL.to_string(), 1),
                (cause::NOT_KEYED.to_string(), 1),
                (cause::NOT_WALKED.to_string(), 1),
                (cause::OTHER_SERVICE.to_string(), 1),
            ])
        );
        assert_eq!(
            queue.unresolved_by_cause.values().sum::<u32>(),
            queue.unresolved
        );
    }

    /// A definition in a file of the repository that none of this service's
    /// definitions are in is read where it stands (carrick#5538): a method
    /// by its qualified key, with the lines and hash the same text gets as
    /// the service's own definition. A key the readable file does not hold
    /// is `not_keyed_elsewhere`, and the causes still sum to the total.
    #[test]
    fn a_definition_in_another_package_is_read_where_it_stands() {
        let (dir, definitions) = repo();
        std::fs::create_dir_all(dir.path().join("packages/shared/src")).unwrap();
        std::fs::write(dir.path().join("packages/shared/src/audit.ts"), AUDIT).unwrap();
        let stops = vec![
            site("src/a.ts", 1, 10, "several_values", Some("http")),
            site("src/a.ts", 2, 20, "several_values", Some("http")),
        ];
        let reaches = |key: &str| Reached::Definition {
            file: "packages/shared/src/audit.ts".to_string(),
            key: key.to_string(),
        };
        let callees = Callees::from([
            (
                at("src/a.ts", 10),
                call(Some("x"), reaches("AuditClient.post")),
            ),
            (
                at("src/a.ts", 20),
                call(Some("x"), reaches("AuditClient.gone")),
            ),
        ]);
        let queue = of(
            &stops,
            &[],
            &callees,
            &fetch_labels(),
            &definitions,
            dir.path(),
        );
        assert_eq!(queue.entries.len(), 1);
        let entry = &queue.entries[0].definition;
        assert_eq!(entry.file, "packages/shared/src/audit.ts");
        assert_eq!(
            (entry.name.as_str(), entry.occurrence, entry.line),
            ("AuditClient.post", 1, 2)
        );
        // The text the same definition gets as the service's own.
        let lines = "  post(path: string) {\n    return send(path);\n  }";
        assert_eq!(
            entry.sha256,
            format!("{:x}", Sha256::digest(lines.as_bytes()))
        );
        assert_eq!(
            queue.unresolved_by_cause,
            BTreeMap::from([(cause::NOT_KEYED_ELSEWHERE.to_string(), 1)])
        );
        assert_eq!(queue.unresolved, 1);
        // The staleness check reads it too, by the identity a claim names.
        let now = current(&definitions, dir.path());
        assert_eq!(now(entry).as_ref(), Some(entry));
        std::fs::write(
            dir.path().join("packages/shared/src/audit.ts"),
            AUDIT.replace("send(path)", "send(path + \"/\")"),
        )
        .unwrap();
        let after = current(&definitions, dir.path())(entry).unwrap();
        assert_ne!(after.sha256, entry.sha256);
    }

    /// A file outside the repository root is never read, however the path
    /// reaches it (a path that climbs out of the root, or one that names a
    /// root of its own): it stays `other_service`.
    #[test]
    fn a_file_outside_the_repository_root_is_never_read() {
        let outer = tempfile::tempdir().unwrap();
        let root = outer.path().join("repo");
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(outer.path().join("audit.ts"), AUDIT).unwrap();
        let known = Known::of(&HashMap::new(), &root);
        let absolute = outer.path().join("audit.ts").to_string_lossy().to_string();
        for file in ["../audit.ts", absolute.as_str()] {
            assert_eq!(
                known.lookup(file, "AuditClient.post"),
                Err(cause::OTHER_SERVICE.to_string()),
                "{file}"
            );
        }
    }

    /// A caller in this service of a helper another service of the repo
    /// declares (a file none of this service's definitions are in) is
    /// counted as `other_service`, never queued here.
    #[test]
    fn a_helper_of_another_service_is_counted_as_other_service() {
        let (dir, definitions) = repo();
        let stops = vec![site("src/a.ts", 1, 10, "several_values", Some("http"))];
        let callees = Callees::from([(
            at("src/a.ts", 10),
            call(
                Some("placeOrder"),
                Reached::Definition {
                    file: "services/billing/src/client.ts".to_string(),
                    key: "BillingClient.charge".to_string(),
                },
            ),
        )]);
        let queue = of(
            &stops,
            &[],
            &callees,
            &fetch_labels(),
            &definitions,
            dir.path(),
        );
        assert!(queue.entries.is_empty());
        assert_eq!(
            queue.unresolved_by_cause,
            BTreeMap::from([(cause::OTHER_SERVICE.to_string(), 1)])
        );
    }

    /// Past the cap the rest are counted; the order is waiting, then file,
    /// then name.
    #[test]
    fn the_queue_is_capped_and_counts_what_it_left_out() {
        let dir = tempfile::tempdir().unwrap();
        let text: String = (0..MAX_PER_SERVICE + 2)
            .map(|n| format!("function f{n}() {{}}\n"))
            .collect();
        std::fs::write(dir.path().join("all.ts"), text).unwrap();
        let mut definitions = HashMap::new();
        let mut stops = Vec::new();
        let mut callees = Callees::new();
        for n in 0..MAX_PER_SERVICE + 2 {
            let name = format!("f{n}");
            definitions.insert(
                name.clone(),
                serde_json::from_value::<FunctionDefinition>(serde_json::json!({
                    "name": name, "file_path": dir.path().join("all.ts"),
                    "node_type": "function_declaration", "arguments": [],
                    "line_number": n + 1, "end_line": n + 1,
                }))
                .unwrap(),
            );
            let start = 10 * n as u32;
            stops.push(site("caller.ts", 1, start, "several_values", Some("http")));
            callees.insert(
                at("caller.ts", start),
                call(
                    Some("caller"),
                    Reached::Definition {
                        file: "all.ts".to_string(),
                        key: name,
                    },
                ),
            );
        }
        // One definition waits twice, so it leads.
        stops.push(site("other.ts", 1, 5, "several_values", Some("http")));
        callees.insert(
            at("other.ts", 5),
            call(
                Some("caller"),
                Reached::Definition {
                    file: "all.ts".to_string(),
                    key: "f9".to_string(),
                },
            ),
        );
        let queue = of(
            &stops,
            &[],
            &callees,
            &fetch_labels(),
            &definitions,
            dir.path(),
        );
        assert_eq!(queue.entries.len(), MAX_PER_SERVICE);
        assert_eq!(queue.not_listed, 2);
        assert_eq!(queue.entries[0].definition.name, "f9");
        assert_eq!(queue.entries[1].definition.name, "f0");
        assert_eq!(queue.entries[2].definition.name, "f1");
    }

    fn entry(name: &str) -> ClaimQueueEntry {
        ClaimQueueEntry {
            definition: Definition {
                file: "src/a.ts".to_string(),
                name: name.to_string(),
                occurrence: 1,
                line: 3,
                sha256: "ab".to_string(),
            },
            waiting: 2,
            protocols: vec!["http".to_string()],
            role: None,
            sample: vec!["src/b.ts:1".to_string()],
        }
    }

    /// The fields ride the wire under their names; a blob without them reads
    /// as none, and an unset queue writes no key.
    #[test]
    fn the_queue_rides_the_blob_and_an_older_blob_reads_none() {
        let mut data: crate::cloud_storage::CloudRepoData =
            serde_json::from_value(serde_json::json!({
                "repo_name": "r",
                "endpoints": [], "calls": [], "mounts": [], "apps": {},
                "imported_handlers": [], "function_definitions": {},
                "config_json": null, "package_json": null, "packages": null,
                "last_updated": "2026-11-13T00:00:00Z", "commit_hash": "abc"
            }))
            .unwrap();
        assert_eq!(data.claim_queue, None);
        let bare = serde_json::to_value(&data).unwrap();
        for key in [
            "claim_queue",
            "claim_queue_not_listed",
            "claim_queue_unresolved",
            "claim_queue_unresolved_by_cause",
        ] {
            assert!(bare.get(key).is_none(), "`{key}` is absent when unset");
        }
        Queue {
            entries: vec![entry("AuditClient.post")],
            not_listed: 0,
            unresolved: 4,
            unresolved_by_cause: BTreeMap::from([(cause::MODULE_LEVEL.to_string(), 4)]),
        }
        .attach(&mut data);
        let wire = serde_json::to_value(&data).unwrap();
        assert_eq!(
            wire["claim_queue"],
            serde_json::json!([{
                "definition": {"file": "src/a.ts", "name": "AuditClient.post",
                               "occurrence": 1, "line": 3, "sha256": "ab"},
                "waiting": 2, "protocols": ["http"], "sample": ["src/b.ts:1"],
            }])
        );
        assert!(wire.get("claim_queue_not_listed").is_none());
        assert_eq!(wire["claim_queue_unresolved"], 4);
        assert_eq!(
            wire["claim_queue_unresolved_by_cause"],
            serde_json::json!({ "module_level": 4 })
        );
        let back: crate::cloud_storage::CloudRepoData = serde_json::from_value(wire).unwrap();
        assert_eq!(back.claim_queue, data.claim_queue);
        assert_eq!(back.claim_queue_unresolved, Some(4));
    }

    /// The out file holds one object per run: the writer replaces the whole
    /// `claim_queue` (an earlier run's entries never leak) and keeps every
    /// other key.
    #[test]
    fn the_out_file_replaces_its_own_key_and_keeps_the_others() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("q/queue.json");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(
            &path,
            serde_json::json!({
                "version": QUEUE_OUT_VERSION,
                "type_queue": [{"service": "api", "side": "request"}],
                "claim_queue": [
                    {"service": "api", "waiting": 9},
                    {"service": "web", "waiting": 1},
                ],
            })
            .to_string(),
        )
        .unwrap();
        let mut api: crate::cloud_storage::CloudRepoData =
            serde_json::from_value(serde_json::json!({
                "repo_name": "r", "service_name": "api",
                "endpoints": [], "calls": [], "mounts": [], "apps": {},
                "imported_handlers": [], "function_definitions": {},
                "config_json": null, "package_json": null, "packages": null,
                "last_updated": "2026-11-13T00:00:00Z", "commit_hash": "abc"
            }))
            .unwrap();
        api.claim_queue = Some(vec![entry("AuditClient.post")]);
        write_out_to(&path, [&api]).unwrap();
        let written: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(written["version"], QUEUE_OUT_VERSION);
        assert_eq!(
            written["type_queue"],
            serde_json::json!([{"service": "api", "side": "request"}])
        );
        let queue = written["claim_queue"].as_array().unwrap();
        assert_eq!(queue.len(), 1);
        assert_eq!(queue[0]["service"], "api");
        assert_eq!(queue[0]["definition"]["name"], "AuditClient.post");
        // A fresh file is written whole.
        let fresh = dir.path().join("fresh.json");
        write_out_to(&fresh, [&api]).unwrap();
        let written: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&fresh).unwrap()).unwrap();
        assert_eq!(written["claim_queue"].as_array().unwrap().len(), 1);
        assert!(written.get("type_queue").is_none());
    }

    /// carrick#5583: a site waits only when the member it reached holds an
    /// operation claim, whatever word the walk stopped on. A member with no
    /// claim is a library question even when the walk stopped on
    /// `several_implementations`; a `no_op_claim` site stays out.
    #[test]
    fn a_site_waits_only_where_its_member_holds_an_operation_claim() {
        let (dir, definitions) = repo();
        let labelled = |start: u32, member: &str, reason: &str| {
            let mut row = site("src/a.ts", 1, start, reason, Some("http"));
            row.labelled_end = serde_json::from_value(serde_json::json!({
                "package": "redis-lib", "export": "Redis", "member": member,
            }))
            .unwrap();
            row
        };
        let stops = vec![
            labelled(10, "hget", "several_implementations"),
            labelled(20, "send", "several_implementations"),
            labelled(30, "hget", "no_op_claim"),
            labelled(40, "send", "no_op_claim"),
            labelled(50, "get", "below_band"),
        ];
        let labels = vec![
            label("redis-lib", "Redis", Some("send"), Some("send")),
            label("redis-lib", "Redis", Some("get"), None),
        ];
        let callees = Callees::from(
            [10, 20, 30, 40, 50].map(|start| (at("src/a.ts", start), call(Some("x"), post()))),
        );
        let before = serde_json::to_value(&stops).unwrap();
        let queue = of(&stops, &[], &callees, &labels, &definitions, dir.path());
        assert_eq!(serde_json::to_value(&stops).unwrap(), before);
        assert_eq!(queue.entries.len(), 1, "{queue:?}");
        assert_eq!(queue.entries[0].waiting, 1);
        assert_eq!(queue.entries[0].sample, vec!["src/a.ts:1"]);
        assert_eq!(queue.unresolved, 0);
    }
}
