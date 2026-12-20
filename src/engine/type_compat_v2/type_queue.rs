//! The type queue: the operation sides a matched pair waits on whose type the
//! scan could not place (model-built index, ticket T2).
//!
//! A side is queued when a pair the judge did not resolve names it and the
//! reason is "the place was not found", never "the source says so":
//!
//! - **A consumer retype that did not decide the pair**, for the abstentions
//!   that mean the body's place is elsewhere: the call returns its response
//!   from a function with no declared return type, the call takes no type
//!   argument, the wrapper's result type states no body, or the call could not
//!   be located. The consumer side is queued with that class. Any other retype
//!   abstention (the response is never read, a function declares no body) is
//!   not asked.
//! - **Otherwise each side whose stored type is unknown at its root** with one
//!   of [`ASKED_ROOT_REASONS`], provided no finding on it is
//!   `unresolved_import` (a missing input, fixed by the input).
//! - A pair whose reason says it was not judged on its types (a stub that does
//!   not typecheck, a form or text body, a union of bodies, a same-service
//!   mismatch) queues nothing.
//!
//! Each side goes in the blob of the service that owns its anchor, which must
//! be a service this run analysed: its source is what the anchor quotes and
//! what `sha256` hashes. A side owned by a peer is that peer's scan's to list.
//! RPC and GraphQL sides are listed like any other: the runner decides which
//! protocols it asks (`operation` names the protocol).
//!
//! Nothing here moves a verdict, a manifest entry or a row: the queue is read
//! from the judge's outcomes after they are final.

use std::collections::{BTreeMap, HashMap};
use std::path::Path;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::analyzer::PairCheckOutcome;
use crate::cloud_storage::{CloudRepoData, ManifestRole, ManifestTypeKind, TypeManifestEntry};

/// At most this many entries per service (R23b); the rest are counted in
/// `type_queue_not_listed`.
pub(crate) const MAX_PER_SERVICE: usize = 3_000;

/// The environment variable naming the run's question-queue file (R4).
pub(crate) const QUEUE_OUT_ENV: &str = "CARRICK_QUESTION_QUEUE_OUT";

/// The file's version tag.
const QUEUE_OUT_VERSION: &str = "carrick.question-queue/1";

/// A quote longer than this is cut: the anchor line names the place, the
/// question reads the file itself.
const MAX_QUOTE_CHARS: usize = 200;

/// Root reasons (the manifest's `any_provenance` finding at path `""`) that
/// mean the scan found no place for the type. The last four are the reasons a
/// queued side states when its question was not answered here (T3), so the
/// side stays queued. `question_stale` is the runner's only sign that a kept
/// answer's place changed: an edit to the code holding the place leaves the
/// side's own hash as it was.
const ASKED_ROOT_REASONS: [&str; 8] = [
    "not_located",
    "unplaced_top_type",
    "machinery_envelope",
    "serialised_body_unread",
    super::type_places::QUESTION_STALE,
    super::type_places::QUESTION_OVER_BUDGET,
    super::type_places::QUESTION_PENDING,
    super::type_places::QUESTION_FAILED_CHECK,
];

/// A finding that excludes the side: a module the checkout did not resolve.
const UNRESOLVED_IMPORT: &str = "unresolved_import";

/// The lead of a consumer retype abstention (`STATED_FORM.abstain_lead`).
const RETYPE_UNDECIDED: &str = "retyping the consumer's call did not decide it";

/// Retype abstentions that are asked, by a phrase of the sidecar's sentence
/// (`src/sidecar/src/retype.ts`) and the class the queue names.
const ASKED_RETYPE_CLASSES: [(&str, &str); 4] = [
    (
        "no declared return type",
        "returned_from_undeclared_function",
    ),
    ("takes no type argument", "call_takes_no_type_argument"),
    (
        "does not state the response",
        "wrapper_result_type_states_no_body",
    ),
    ("could not be located", "call_not_located"),
];

/// Retype abstentions that are not asked: matched first, so a sentence that
/// carries an asked phrase too is still not asked.
const UNASKED_RETYPE_PHRASES: [&str; 2] =
    ["never reads the response", "declares it returns no body"];

/// The judge's sentence when a stub failed to typecheck; the sidecar names the
/// failing side before it (`the producer stub ...`, `the consumer stub ...`,
/// `src/sidecar/src/capture/check-classify.ts`).
const STUB_DOES_NOT_TYPECHECK: &str = "stub does not typecheck";

/// Reasons on a pair that was not judged on its types.
const NOT_JUDGED_ON_TYPES: [&str; 5] = [
    STUB_DOES_NOT_TYPECHECK,
    "form-encoded",
    "raw text",
    "union of bodies",
    "its own service",
];

/// One queued side, as the blob and the queue file carry it.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct TypeQueueEntry {
    pub side: QueuedSide,
    /// Why the type was not placed: a root reason or a retype class.
    pub reason: String,
    /// Distinct consumer call sites whose unresolved verdict names this side.
    pub waiting: u32,
}

/// Which side, and where it is anchored.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct QueuedSide {
    /// The side's `OperationKey::canonical()` (e.g. `http|POST|/audit`).
    pub operation: String,
    pub role: ManifestRole,
    pub part: ManifestTypeKind,
    pub anchor: QueueAnchor,
    /// Lowercase hex SHA-256 of the innermost function holding the anchor
    /// line, or of the anchor line when no function holds it (R12: a moved
    /// line or an edit elsewhere in the file does not re-ask).
    pub sha256: String,
}

/// The anchor: repo-relative file, 1-based line, and that line's text.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct QueueAnchor {
    pub file: String,
    pub line: u32,
    pub quote: String,
}

/// One service's queue: the listed entries and how many the cap left out.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct ServiceTypeQueue {
    pub entries: Vec<TypeQueueEntry>,
    pub not_listed: u32,
}

/// What [`build`] found, per owning service id.
#[derive(Debug, Default)]
pub(crate) struct TypeQueues {
    pub by_service: BTreeMap<String, ServiceTypeQueue>,
    /// Waiting sides whose anchor file could not be read.
    pub unreadable: usize,
    /// Waiting sides of an analysed service that its manifest does not hold
    /// (a retype outcome names its consumer by alias alone).
    pub no_entry: usize,
}

/// Read a blob's `type_queue` leniently: a shape this build does not know
/// (a later release's) reads as no queue, never as an unreadable blob. The
/// queue is never an input to this scanner, which writes its own.
pub(crate) fn read_leniently<'de, D>(
    deserializer: D,
) -> Result<Option<Vec<TypeQueueEntry>>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let value = Option::<serde_json::Value>::deserialize(deserializer)?;
    Ok(value.and_then(|value| serde_json::from_value(value).ok()))
}

pub(super) fn service_id(repo: &CloudRepoData) -> &str {
    repo.service_name
        .as_deref()
        .unwrap_or(repo.repo_name.as_str())
}

/// The class of a retype abstention, when the pair carries one: `Some(None)`
/// for an abstention that is not asked.
fn retype_class(reason: &str) -> Option<Option<&'static str>> {
    let (_, tail) = reason.split_once(RETYPE_UNDECIDED)?;
    if UNASKED_RETYPE_PHRASES.iter().any(|p| tail.contains(p)) {
        return Some(None);
    }
    Some(
        ASKED_RETYPE_CLASSES
            .iter()
            .find(|(phrase, _)| tail.contains(phrase))
            .map(|(_, class)| *class),
    )
}

/// True when `reason` is a root reason the queue asks for (the one list both
/// the queue and the places applied to it read, T3).
pub(crate) fn is_asked_root_reason(reason: &str) -> bool {
    ASKED_ROOT_REASONS.contains(&reason)
}

/// True when `reason` is a retype class the queue asks for.
pub(crate) fn is_asked_retype_class(reason: &str) -> bool {
    ASKED_RETYPE_CLASSES
        .iter()
        .any(|(_, class)| *class == reason)
}

/// The asked root reason of an entry, if its stored type is unknown at its
/// root for want of a place and nothing on it is an unresolved import.
fn asked_root_reason(entry: &TypeManifestEntry) -> Option<&str> {
    if entry
        .any_provenance
        .iter()
        .any(|finding| finding.reason == UNRESOLVED_IMPORT)
    {
        return None;
    }
    let root = entry
        .any_provenance
        .iter()
        .find(|finding| finding.path.is_empty())?;
    ASKED_ROOT_REASONS
        .iter()
        .find(|reason| **reason == root.reason)
        .copied()
}

/// Which sides of one outcome wait, as `(service, alias, reason)`.
fn waiting_sides<'o, 'e>(
    outcome: &'o PairCheckOutcome,
    entry_of: &impl Fn(&str, &str) -> Option<&'e TypeManifestEntry>,
) -> Vec<(&'o str, &'o str, String)> {
    if outcome.resolved {
        return Vec::new();
    }
    let reason = outcome.unresolved_reason.as_deref().unwrap_or("");
    // A stub that does not typecheck waits on the other side's type: the side
    // whose own stub failed stays out, and the other is asked as any
    // unplaced side is.
    let failed_side = reason
        .contains(STUB_DOES_NOT_TYPECHECK)
        .then(|| {
            ["producer", "consumer"]
                .into_iter()
                .find(|side| reason.contains(&format!("the {side} {STUB_DOES_NOT_TYPECHECK}")))
        })
        .flatten();
    if NOT_JUDGED_ON_TYPES.iter().any(|p| reason.contains(p))
        && !(reason.contains(STUB_DOES_NOT_TYPECHECK) && failed_side.is_some())
    {
        return Vec::new();
    }
    if let Some(class) = retype_class(reason) {
        // The consumer waits only when its own read leaves the gap a place
        // fills: the test `adopt` applies, so nothing is asked that `adopt`
        // would discard (carrick#5739). No entry: asked, as `build` counts it.
        let gap_open =
            entry_of(&outcome.consumer_service, &outcome.consumer_alias).is_none_or(|entry| {
                let read = super::type_places::OwnRead {
                    usable: entry
                        .expanded_definition
                        .as_deref()
                        .is_some_and(|text| super::usable_inferred_text(text).is_some()),
                    tolerated: false,
                    root_reason: entry
                        .any_provenance
                        .iter()
                        .find(|finding| finding.path.is_empty())
                        .map(|finding| finding.reason.as_str()),
                    kind: &crate::services::type_sidecar::InferKind::CallResult,
                };
                super::type_places::gap_left_by(
                    &read,
                    crate::services::type_sidecar::PlaceGap::RetypeClass,
                ) != super::type_places::GapLeft::Closed
            });
        return class
            .filter(|_| gap_open)
            .map(|class| {
                vec![(
                    outcome.consumer_service.as_str(),
                    outcome.consumer_alias.as_str(),
                    class.to_string(),
                )]
            })
            .unwrap_or_default();
    }
    [
        (
            "producer",
            outcome.producer_service.as_str(),
            outcome.producer_alias.as_str(),
        ),
        (
            "consumer",
            outcome.consumer_service.as_str(),
            outcome.consumer_alias.as_str(),
        ),
    ]
    .into_iter()
    .filter(|(side, _, _)| failed_side != Some(*side))
    .filter_map(|(_, service, alias)| {
        let entry = entry_of(service, alias)?;
        asked_root_reason(entry).map(|reason| (service, alias, reason.to_string()))
    })
    .collect()
}

/// A service's function definitions, by name, as its blob carries them.
pub(crate) type Definitions = HashMap<String, crate::visitor::FunctionDefinition>;

/// Reads a manifest entry's side as the queue names it, from the source under
/// one repository root: the anchor and the hash of what holds it. The one
/// reader of a side's identity, for the queue (T2) and for the places a scan
/// applies to it (T3), so the two always agree.
pub(crate) struct SideReader<'a> {
    repo_root: &'a Path,
    root: String,
    files: HashMap<String, Option<Vec<String>>>,
}

impl<'a> SideReader<'a> {
    pub(crate) fn new(repo_root: &'a Path) -> Self {
        Self {
            repo_root,
            root: repo_root.to_string_lossy().to_string(),
            files: HashMap::new(),
        }
    }

    /// `file` (as the scan states it) relative to the repository root.
    pub(crate) fn relative(&self, file: &str) -> String {
        crate::utils::repo_relative_source_path(file, &self.root).to_string()
    }

    /// The repository root this reader reads under.
    pub(crate) fn root(&self) -> &Path {
        self.repo_root
    }

    /// The lines of a repo-relative file, read once; `None` when unreadable.
    pub(crate) fn lines(&mut self, file: &str) -> Option<&[String]> {
        let repo_root = self.repo_root;
        self.files
            .entry(file.to_string())
            .or_insert_with(|| {
                std::fs::read_to_string(repo_root.join(file))
                    .ok()
                    .map(|text| text.lines().map(str::to_string).collect())
            })
            .as_deref()
    }

    /// Lowercase hex SHA-256 of the innermost function holding `line` of the
    /// repo-relative `file`, or of that line when no function holds it (R12:
    /// a moved line or an edit elsewhere in the file changes nothing). `None`
    /// when the line cannot be read.
    pub(crate) fn holder_sha(
        &mut self,
        definitions: &Definitions,
        file: &str,
        line: u32,
    ) -> Option<String> {
        let span = holder_span(definitions, file, line, &self.root.clone());
        let lines = self.lines(file)?;
        let anchor_text = lines.get((line as usize).checked_sub(1)?)?;
        let held = match span {
            Some((start, end)) => lines
                .get((start as usize).saturating_sub(1)..(end as usize).min(lines.len()))
                .map(|span| span.join("\n"))
                .unwrap_or_else(|| anchor_text.trim().to_string()),
            None => anchor_text.trim().to_string(),
        };
        Some(sha256_hex(&held))
    }

    /// The side `entry` types, anchored where the scan read it: the
    /// expression's line in the evidence's file, else the entry's own line.
    /// `None` when the anchor line cannot be read.
    pub(crate) fn side_of(
        &mut self,
        definitions: &Definitions,
        entry: &TypeManifestEntry,
    ) -> Option<QueuedSide> {
        let (file, line) = match entry.evidence.expression_line.filter(|l| *l > 0) {
            Some(line) => (entry.evidence.file_path.as_str(), line),
            None => (entry.file_path.as_str(), entry.line_number),
        };
        let file = self.relative(file);
        let quote: String = self
            .lines(&file)?
            .get((line as usize).checked_sub(1)?)?
            .trim()
            .chars()
            .take(MAX_QUOTE_CHARS)
            .collect();
        let sha256 = self.holder_sha(definitions, &file, line)?;
        Some(QueuedSide {
            operation: entry.key.canonical(),
            role: entry.role,
            part: entry.type_kind,
            anchor: QueueAnchor { file, line, quote },
            sha256,
        })
    }
}

/// The innermost function definition in `file` holding `line`.
pub(crate) fn holder_definition<'d>(
    definitions: &'d Definitions,
    file: &str,
    line: u32,
    root: &str,
) -> Option<&'d crate::visitor::FunctionDefinition> {
    definitions
        .values()
        .filter(|def| {
            let path = def.file_path.to_string_lossy();
            crate::utils::repo_relative_source_path(&path, root) == file
                && def.line_number <= line
                && line <= def.end_line
        })
        .min_by_key(|def| {
            (
                def.end_line - def.line_number,
                std::cmp::Reverse(def.line_number),
            )
        })
}

/// The first and last line of [`holder_definition`].
fn holder_span(definitions: &Definitions, file: &str, line: u32, root: &str) -> Option<(u32, u32)> {
    holder_definition(definitions, file, line, root).map(|def| (def.line_number, def.end_line))
}

/// The distinct consumer call sites (`file`, `line`) waiting on one side.
type WaitingSites<'a> = std::collections::BTreeSet<(&'a str, u32)>;

pub(crate) fn sha256_hex(text: &str) -> String {
    format!("{:x}", Sha256::digest(text.as_bytes()))
}

/// Build every analysed service's type queue from the judge's final
/// outcomes. `analysed` are the services this run scanned, whose source is
/// under `repo_root`. A side of a peer service has no manifest entry here and
/// is left to that peer's own scan.
pub(crate) fn build(
    outcomes: &[PairCheckOutcome],
    analysed: &[&CloudRepoData],
    repo_root: &Path,
) -> TypeQueues {
    // The sides wait on the compiler's verdict, never a model's (D9).
    let views = super::pair_judge::compiler_views(outcomes);
    let outcomes = views.as_deref().unwrap_or(outcomes);
    let entries: HashMap<(&str, &str), (&CloudRepoData, &TypeManifestEntry)> = analysed
        .iter()
        .flat_map(|repo| {
            let id = service_id(repo);
            repo.type_manifest
                .iter()
                .flatten()
                .map(move |entry| ((id, entry.type_alias.as_str()), (*repo, entry)))
        })
        .collect();
    let entry_of = |service: &str, alias: &str| entries.get(&(service, alias)).map(|(_, e)| *e);

    let mut waiting: BTreeMap<(&str, &str), (String, WaitingSites<'_>)> = BTreeMap::new();
    for outcome in outcomes {
        for (service, alias, reason) in waiting_sides(outcome, &entry_of) {
            waiting
                .entry((service, alias))
                .or_insert_with(|| (reason, Default::default()))
                .1
                .insert((outcome.consumer_file.as_str(), outcome.consumer_line));
        }
    }

    let mut reader = SideReader::new(repo_root);
    let mut queues = TypeQueues::default();
    let mut listed: BTreeMap<String, Vec<TypeQueueEntry>> = BTreeMap::new();
    for ((service, alias), (reason, sites)) in waiting {
        let Some((repo, entry)) = entries.get(&(service, alias)) else {
            if analysed.iter().any(|repo| service_id(repo) == service) {
                queues.no_entry += 1;
            }
            continue;
        };
        let Some(side) = reader.side_of(&repo.function_definitions, entry) else {
            queues.unreadable += 1;
            continue;
        };
        listed
            .entry(service.to_string())
            .or_default()
            .push(TypeQueueEntry {
                side,
                reason,
                waiting: sites.len() as u32,
            });
    }
    for (service, mut entries) in listed {
        entries.sort_by(|a, b| {
            b.waiting
                .cmp(&a.waiting)
                .then_with(|| a.side.anchor.file.cmp(&b.side.anchor.file))
                .then_with(|| a.side.anchor.line.cmp(&b.side.anchor.line))
                .then_with(|| a.side.operation.cmp(&b.side.operation))
                .then_with(|| a.side.part.cmp_key().cmp(&b.side.part.cmp_key()))
        });
        let not_listed = entries.len().saturating_sub(MAX_PER_SERVICE) as u32;
        entries.truncate(MAX_PER_SERVICE);
        queues.by_service.insert(
            service,
            ServiceTypeQueue {
                entries,
                not_listed,
            },
        );
    }
    queues
}

trait PartOrder {
    fn cmp_key(&self) -> u8;
}

impl PartOrder for ManifestTypeKind {
    fn cmp_key(&self) -> u8 {
        match self {
            ManifestTypeKind::Request => 0,
            ManifestTypeKind::Response => 1,
        }
    }
}

/// Put each payload's queue on it, replacing whatever it carried: a carried
/// payload is its stored blob, whose queue this run's outcomes supersede. A
/// payload with no queued side carries no key.
pub(crate) fn attach(payloads: &mut [CloudRepoData], queues: &TypeQueues) {
    for payload in payloads {
        let queue = queues.by_service.get(service_id(payload));
        payload.type_queue = queue.map(|queue| queue.entries.clone());
        payload.type_queue_not_listed = queue
            .map(|queue| queue.not_listed)
            .filter(|not_listed| *not_listed > 0);
    }
}

/// One line for the run's record: counts only, no paths or names.
pub(crate) fn summary_line(queues: &TypeQueues) -> String {
    let sides: usize = queues.by_service.values().map(|q| q.entries.len()).sum();
    let not_listed: u32 = queues.by_service.values().map(|q| q.not_listed).sum();
    let waiting: u64 = queues
        .by_service
        .values()
        .flat_map(|q| &q.entries)
        .map(|e| u64::from(e.waiting))
        .sum();
    format!(
        "type queue: {sides} side(s) listed in {} service(s), {waiting} waiting call(s), \
         {not_listed} past the cap, {} with an unreadable anchor, {} with no manifest entry",
        queues.by_service.len(),
        queues.unreadable,
        queues.no_entry
    )
}

/// Write the queues into the run's question-queue file (R4). The file is
/// one JSON object; this writer replaces only its own `type_queue` key, so
/// the helper queue written beside it survives in either order.
pub(crate) fn write_queue_out(path: &Path, queues: &TypeQueues) -> std::io::Result<()> {
    let mut doc = std::fs::read_to_string(path)
        .ok()
        .and_then(|text| serde_json::from_str::<serde_json::Value>(&text).ok())
        .filter(serde_json::Value::is_object)
        .unwrap_or_else(|| serde_json::json!({}));
    let rows: Vec<serde_json::Value> = queues
        .by_service
        .iter()
        .flat_map(|(service, queue)| {
            queue.entries.iter().map(move |entry| {
                let mut row = serde_json::to_value(entry).expect("plain struct serialises");
                row["service"] = serde_json::Value::String(service.clone());
                row
            })
        })
        .collect();
    doc["version"] = serde_json::Value::String(QUEUE_OUT_VERSION.to_string());
    doc["type_queue"] = serde_json::Value::Array(rows);
    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(
        path,
        serde_json::to_vec_pretty(&doc).expect("a JSON value serialises"),
    )
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use crate::services::type_sidecar::VerdictBucket;

    /// A manifest entry as a scan stores it, from JSON so the test does not
    /// restate every field.
    pub(crate) fn manifest_entry(
        key: serde_json::Value,
        role: &str,
        kind: &str,
        alias: &str,
        file: &str,
        line: u32,
        provenance: serde_json::Value,
    ) -> serde_json::Value {
        let mut entry = serde_json::json!({
            "role": role,
            "type_kind": kind,
            "type_alias": alias,
            "file_path": file,
            "line_number": line,
            "is_explicit": false,
            "type_state": "unknown",
            "evidence": {
                "file_path": file,
                "span_start": null,
                "span_end": null,
                "line_number": line,
                "infer_kind": "request_body",
                "is_explicit": false,
                "type_state": "unknown"
            },
            "any_provenance": provenance
        });
        for (k, v) in key.as_object().unwrap() {
            entry[k] = v.clone();
        }
        entry
    }

    pub(crate) fn service(
        name: &str,
        manifest: Vec<serde_json::Value>,
        functions: serde_json::Value,
    ) -> CloudRepoData {
        serde_json::from_value(serde_json::json!({
            "repo_name": "shop",
            "service_name": name,
            "endpoints": [],
            "calls": [],
            "mounts": [],
            "apps": {},
            "imported_handlers": [],
            "function_definitions": functions,
            "config_json": null,
            "package_json": null,
            "packages": null,
            "last_updated": "2026-12-14T00:00:00Z",
            "commit_hash": "abc",
            "type_manifest": manifest
        }))
        .expect("a minimal blob reads")
    }

    pub(crate) fn http(method: &str, path: &str) -> serde_json::Value {
        let key = crate::operation::OperationKey::http(method, path);
        serde_json::to_value(&key).unwrap()
    }

    pub(crate) fn outcome(
        producer: (&str, &str),
        consumer: (&str, &str),
        site: (&str, u32),
        reason: &str,
    ) -> PairCheckOutcome {
        PairCheckOutcome {
            pair_key: format!(
                "{}/{}~{}/{}",
                producer.0, producer.1, consumer.0, consumer.1
            ),
            pseudo_method: "POST".to_string(),
            identity: "/audit".to_string(),
            consumer_file: site.0.to_string(),
            consumer_line: site.1,
            type_kind: ManifestTypeKind::Request,
            bucket: VerdictBucket::Unverifiable,
            gate: None,
            diagnostic: None,
            producer_alias: producer.1.to_string(),
            consumer_alias: consumer.1.to_string(),
            producer_service: producer.0.to_string(),
            consumer_service: consumer.0.to_string(),
            resolved: false,
            unresolved_reason: Some(reason.to_string()),
            notes: Vec::new(),
            consumer_reads: Vec::new(),
            spec_hash: String::new(),
            judged: true,
            producer_surface_hash: None,
            consumer_surface_hash: None,
            left_to_consumer: false,
            decided_by_pr_diff: false,
            judgement: None,
        }
    }

    const HANDLER: &str = "import { z } from 'zod';\n\
const AuditBody = z.object({ actor: z.string() });\n\
function readBody(raw: unknown) {\n\
  return AuditBody.parse(raw);\n\
}\n\
export function postAudit(req: Request, res: Response) {\n\
  const body = readBody(req.body);\n\
  res.json({ ok: true, actor: body.actor });\n\
}\n";

    /// The ticket's fixture: two services; a matched POST whose serving side
    /// parses its body with a schema inside a local helper (root reason
    /// `not_located`), and one whose producer carries `unresolved_import`.
    fn fixture() -> (
        tempfile::TempDir,
        CloudRepoData,
        CloudRepoData,
        Vec<PairCheckOutcome>,
    ) {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("audit/src")).unwrap();
        std::fs::write(dir.path().join("audit/src/routes.ts"), HANDLER).unwrap();
        let not_located =
            serde_json::json!([{ "path": "", "kind": "unknown", "reason": "not_located" }]);
        let unresolved = serde_json::json!([
            { "path": "", "kind": "unknown", "reason": "not_located" },
            { "path": "actor", "kind": "any", "reason": "unresolved_import" }
        ]);
        let audit = service(
            "audit",
            vec![
                manifest_entry(
                    http("POST", "/audit"),
                    "producer",
                    "request",
                    "P_audit",
                    "audit/src/routes.ts",
                    6,
                    not_located,
                ),
                manifest_entry(
                    http("POST", "/export"),
                    "producer",
                    "request",
                    "P_export",
                    "audit/src/routes.ts",
                    6,
                    unresolved,
                ),
            ],
            serde_json::json!({
                "readBody": { "name": "readBody", "file_path": "audit/src/routes.ts", "node_type": "FunctionDeclaration", "arguments": [], "is_exported": false, "line_number": 3, "end_line": 5 },
                "postAudit": { "name": "postAudit", "file_path": "audit/src/routes.ts", "node_type": "FunctionDeclaration", "arguments": [], "is_exported": true, "line_number": 6, "end_line": 9 }
            }),
        );
        let web = service(
            "web",
            vec![
                manifest_entry(
                    http("POST", "/audit"),
                    "consumer",
                    "request",
                    "C_audit",
                    "web/src/a.ts",
                    3,
                    serde_json::json!([]),
                ),
                manifest_entry(
                    http("POST", "/export"),
                    "consumer",
                    "request",
                    "C_export",
                    "web/src/b.ts",
                    4,
                    serde_json::json!([]),
                ),
            ],
            serde_json::json!({}),
        );
        let outcomes = vec![
            outcome(
                ("audit", "P_audit"),
                ("web", "C_audit"),
                ("web/src/a.ts", 3),
                "the producer type is 'unknown'",
            ),
            outcome(
                ("audit", "P_export"),
                ("web", "C_export"),
                ("web/src/b.ts", 4),
                "the producer type is 'unknown'",
            ),
        ];
        (dir, audit, web, outcomes)
    }

    /// PJ-S2 test 4: the queue reads the compiler's verdict, so a kept answer
    /// that decided a pair lists the same sides as no answer.
    #[test]
    fn a_kept_answer_leaves_the_queue_as_the_compiler_left_it() {
        use super::super::pair_judge::{self, AnswerCall, PairAnswer, StoredPairJudgement};
        let (dir, audit, web, outcomes) = fixture();
        let without = build(&outcomes, &[&audit, &web], dir.path());
        let mut judged = outcomes.clone();
        let record = StoredPairJudgement {
            service: None,
            pair_id: crate::analyzer::type_pair_key(&judged[0]),
            call: AnswerCall {
                file: "web/src/a.ts".to_string(),
                line: 3,
            },
            packet_sha256: "p".to_string(),
            stale_key: "s".to_string(),
            answer: PairAnswer::Compatible,
            reason: "raw text".to_string(),
            fresh: true,
            held_back: false,
            ends: None,
            read: None,
        };
        let answers = pair_judge::Answers {
            by_service: [("web".to_string(), vec![record])].into(),
        };
        pair_judge::apply(
            &mut judged,
            &answers,
            &[],
            pair_judge::SourceAccess::StoredFlags,
            &Default::default(),
            &Default::default(),
        );
        assert_eq!(
            judged[0].bucket,
            crate::services::type_sidecar::VerdictBucket::Compatible
        );
        let with = build(&judged, &[&audit, &web], dir.path());
        assert!(!without.by_service.is_empty());
        assert_eq!(format!("{with:?}"), format!("{without:?}"));
    }

    #[test]
    fn a_not_located_serving_side_is_queued_and_an_unresolved_import_is_not() {
        let (dir, audit, web, outcomes) = fixture();
        let queues = build(&outcomes, &[&audit, &web], dir.path());
        assert_eq!(queues.by_service.len(), 1, "only the serving service waits");
        let queue = &queues.by_service["audit"];
        assert_eq!(queue.not_listed, 0);
        assert_eq!(
            queue.entries,
            vec![TypeQueueEntry {
                side: QueuedSide {
                    operation: "http|POST|/audit".to_string(),
                    role: ManifestRole::Producer,
                    part: ManifestTypeKind::Request,
                    anchor: QueueAnchor {
                        file: "audit/src/routes.ts".to_string(),
                        line: 6,
                        quote: "export function postAudit(req: Request, res: Response) {"
                            .to_string(),
                    },
                    sha256: sha256_hex(
                        &HANDLER
                            .lines()
                            .skip(5)
                            .take(4)
                            .collect::<Vec<_>>()
                            .join("\n")
                    ),
                },
                reason: "not_located".to_string(),
                waiting: 1,
            }]
        );
    }

    #[test]
    fn waiting_counts_distinct_call_sites() {
        let (dir, audit, web, mut outcomes) = fixture();
        let mut second = outcomes[0].clone();
        second.consumer_file = "web/src/c.ts".to_string();
        outcomes.push(second.clone());
        // The same site twice (a request and a response outcome of one call
        // would be two sides; the same side twice is one waiting call).
        outcomes.push(second);
        let queues = build(&outcomes, &[&audit, &web], dir.path());
        assert_eq!(queues.by_service["audit"].entries[0].waiting, 2);
    }

    #[test]
    fn a_side_owned_by_a_peer_is_not_listed_here() {
        let (dir, _audit, web, outcomes) = fixture();
        let queues = build(&outcomes, &[&web], dir.path());
        assert!(queues.by_service.is_empty());
    }

    #[test]
    fn resolved_and_not_judged_on_types_queue_nothing() {
        let (dir, audit, web, mut outcomes) = fixture();
        outcomes[0].resolved = true;
        outcomes[0].unresolved_reason = None;
        assert!(
            build(&outcomes[..1], &[&audit, &web], dir.path())
                .by_service
                .is_empty()
        );
        outcomes[0].resolved = false;
        outcomes[0].unresolved_reason = Some("the consumer sends raw text".to_string());
        assert!(
            build(&outcomes[..1], &[&audit, &web], dir.path())
                .by_service
                .is_empty()
        );
    }

    #[test]
    fn a_stub_that_does_not_typecheck_queues_the_other_sides_unplaced_type() {
        let (dir, audit, web, outcomes) = fixture();
        let mut pair = outcomes[0].clone();
        pair.unresolved_reason = Some("the consumer stub does not typecheck".to_string());
        let queues = build(&[pair.clone()], &[&audit, &web], dir.path());
        let entries = &queues.by_service["audit"].entries;
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].side.operation, "http|POST|/audit");
        assert_eq!(entries[0].reason, "not_located");
        // The side whose own stub failed is not asked.
        pair.unresolved_reason = Some("the producer stub does not typecheck".to_string());
        assert!(
            build(&[pair], &[&audit, &web], dir.path())
                .by_service
                .is_empty()
        );
    }

    #[test]
    fn form_encoded_and_resolved_pairs_still_queue_nothing_beside_a_stub_failure() {
        let (dir, audit, web, outcomes) = fixture();
        let mut pair = outcomes[0].clone();
        pair.unresolved_reason = Some("the consumer sends form-encoded data".to_string());
        assert!(
            build(&[pair.clone()], &[&audit, &web], dir.path())
                .by_service
                .is_empty()
        );
        pair.unresolved_reason = Some("the consumer stub does not typecheck".to_string());
        pair.resolved = true;
        assert!(
            build(&[pair], &[&audit, &web], dir.path())
                .by_service
                .is_empty()
        );
    }

    #[test]
    fn a_retype_abstention_queues_the_consumer_by_its_class() {
        let (dir, audit, web, mut outcomes) = fixture();
        std::fs::create_dir_all(dir.path().join("web/src")).unwrap();
        std::fs::write(
            dir.path().join("web/src/a.ts"),
            "a\nb\nconst r = await send(x);\n",
        )
        .unwrap();
        outcomes.truncate(1);
        outcomes[0].unresolved_reason = Some(format!(
            "the consumer type is 'unknown'; {RETYPE_UNDECIDED}: the response is returned from a \
             function with no declared return type, so its readers are elsewhere"
        ));
        let queues = build(&outcomes, &[&audit, &web], dir.path());
        assert_eq!(queues.by_service.keys().collect::<Vec<_>>(), vec!["web"]);
        let entry = &queues.by_service["web"].entries[0];
        assert_eq!(entry.reason, "returned_from_undeclared_function");
        assert_eq!(entry.side.role, ManifestRole::Consumer);
        assert_eq!(entry.side.anchor.quote, "const r = await send(x);");

        outcomes[0].unresolved_reason = Some(format!(
            "{RETYPE_UNDECIDED}: the consumer never reads the response"
        ));
        assert!(
            build(&outcomes, &[&audit, &web], dir.path())
                .by_service
                .is_empty()
        );
    }

    /// How many sides a retype abstention queues when the consumer entry
    /// `C_audit` carries `text` as its published type and `provenance`.
    fn retype_queue_len(text: Option<&str>, provenance: serde_json::Value) -> usize {
        let (dir, audit, mut web, mut outcomes) = fixture();
        std::fs::create_dir_all(dir.path().join("web/src")).unwrap();
        std::fs::write(
            dir.path().join("web/src/a.ts"),
            "a\nb\nconst r = await send(x);\n",
        )
        .unwrap();
        outcomes.truncate(1);
        outcomes[0].unresolved_reason = Some(format!(
            "the consumer type is 'unknown'; {RETYPE_UNDECIDED}: the response is returned from a \
             function with no declared return type, so its readers are elsewhere"
        ));
        let entry = web
            .type_manifest
            .as_mut()
            .unwrap()
            .iter_mut()
            .find(|entry| entry.type_alias == "C_audit")
            .unwrap();
        entry.expanded_definition = text.map(str::to_string);
        entry.any_provenance = serde_json::from_value(provenance).unwrap();
        build(&outcomes, &[&audit, &web], dir.path())
            .by_service
            .values()
            .map(|queue| queue.entries.len())
            .sum()
    }

    /// carrick#5739: `adopt` keeps a side's own usable read, so asking a
    /// place for it buys nothing.
    #[test]
    fn a_typed_retype_side_is_not_queued() {
        assert_eq!(
            retype_queue_len(Some("{ id: string; }"), serde_json::json!([])),
            0
        );
        // A decided root reason is an answer too.
        let decided =
            serde_json::json!([{ "path": "", "kind": "unknown", "reason": "no_request_body" }]);
        assert_eq!(retype_queue_len(Some("unknown"), decided), 0);
    }

    /// The counter-cases: an unknown side with a root the queue asks for, a
    /// side with no stated reason, and the `projected_value_only` side the
    /// place may fill by reading a member (carrick#5738) stay queued.
    #[test]
    fn an_unknown_retype_side_is_queued() {
        let not_located =
            serde_json::json!([{ "path": "", "kind": "unknown", "reason": "not_located" }]);
        assert_eq!(retype_queue_len(Some("unknown"), not_located), 1);
        assert_eq!(retype_queue_len(None, serde_json::json!([])), 1);
        let projected = serde_json::json!([{ "path": "", "kind": "unknown", "reason": "projected_value_only" }]);
        assert_eq!(retype_queue_len(Some("unknown"), projected), 1);
        let unresolved =
            serde_json::json!([{ "path": "", "kind": "unknown", "reason": "unresolved_import" }]);
        assert_eq!(retype_queue_len(Some("unknown"), unresolved), 1);
    }

    /// The retype phrases are the sidecar's own sentences: a reword there
    /// must fail here, not silently empty the queue.
    #[test]
    fn every_retype_phrase_is_a_sentence_the_sidecar_says() {
        let source = include_str!("../../sidecar/src/retype.ts");
        for phrase in ASKED_RETYPE_CLASSES
            .iter()
            .map(|(phrase, _)| *phrase)
            .chain(UNASKED_RETYPE_PHRASES)
        {
            assert!(
                source.contains(phrase),
                "retype.ts no longer says {phrase:?}"
            );
        }
        let driver = include_str!("../type_compat_v2.rs");
        assert!(driver.contains(&format!("abstain_lead: \"{RETYPE_UNDECIDED}\"")));
    }

    #[test]
    fn the_cap_counts_what_it_leaves_out() {
        let (dir, audit, web, outcomes) = fixture();
        let template = &outcomes[0];
        let many: Vec<PairCheckOutcome> = (0..MAX_PER_SERVICE + 2)
            .map(|i| {
                let mut o = template.clone();
                o.producer_alias = format!("P_{i}");
                o
            })
            .collect();
        let mut audit = audit;
        let base = audit.type_manifest.as_ref().unwrap()[0].clone();
        audit.type_manifest = Some(
            (0..MAX_PER_SERVICE + 2)
                .map(|i| {
                    let mut e = base.clone();
                    e.type_alias = format!("P_{i}");
                    e
                })
                .collect(),
        );
        let queues = build(&many, &[&audit, &web], dir.path());
        assert_eq!(queues.by_service["audit"].entries.len(), MAX_PER_SERVICE);
        assert_eq!(queues.by_service["audit"].not_listed, 2);
    }

    #[test]
    fn the_blob_carries_the_queue_and_an_old_blob_writes_no_key() {
        let (dir, audit, web, outcomes) = fixture();
        let queues = build(&outcomes, &[&audit, &web], dir.path());
        let mut payloads = vec![audit.clone(), web.clone()];
        attach(&mut payloads, &queues);
        let wire = serde_json::to_value(&payloads[0]).unwrap();
        assert_eq!(
            wire["type_queue"][0]["side"]["operation"],
            "http|POST|/audit"
        );
        assert_eq!(wire["type_queue"][0]["side"]["role"], "producer");
        assert_eq!(wire["type_queue"][0]["side"]["part"], "request");
        assert_eq!(wire["type_queue"][0]["waiting"], 1);
        assert!(wire.get("type_queue_not_listed").is_none());
        // Round trip: the blob reads back what it wrote.
        let back: CloudRepoData = serde_json::from_value(wire).unwrap();
        assert_eq!(back.type_queue, payloads[0].type_queue);
        // A service with nothing queued, and a blob from before the field,
        // write no key and read as none.
        let quiet = serde_json::to_value(&payloads[1]).unwrap();
        assert!(quiet.get("type_queue").is_none());
        assert!(
            serde_json::to_value(&web)
                .unwrap()
                .get("type_queue")
                .is_none()
        );
        assert_eq!(web.type_queue, None);
    }

    #[test]
    fn a_carried_blobs_old_queue_is_replaced() {
        let (dir, audit, web, outcomes) = fixture();
        let queues = build(&outcomes, &[&audit, &web], dir.path());
        let mut stale = web.clone();
        stale.type_queue = queues.by_service["audit"].entries.clone().into();
        stale.type_queue_not_listed = Some(4);
        let mut payloads = vec![stale];
        attach(&mut payloads, &queues);
        assert_eq!(payloads[0].type_queue, None);
        assert_eq!(payloads[0].type_queue_not_listed, None);
    }

    #[test]
    fn a_queue_in_a_shape_this_build_does_not_know_still_reads_the_blob() {
        let (_dir, audit, _web, _outcomes) = fixture();
        let mut wire = serde_json::to_value(&audit).unwrap();
        wire["type_queue"] =
            serde_json::json!([{ "side": { "role": "a_later_role" }, "waiting": "many" }]);
        let back = crate::cloud_storage::read_peer_blob_value(wire).expect("the blob still reads");
        assert_eq!(back.type_queue, None);
        assert_eq!(back.service_name.as_deref(), Some("audit"));
    }

    #[test]
    fn an_expression_line_is_read_in_the_evidence_file() {
        let (dir, mut audit, web, outcomes) = fixture();
        std::fs::write(
            dir.path().join("audit/src/schema.ts"),
            "x\nexport const Body = z.object({});\n",
        )
        .unwrap();
        let entry = &mut audit.type_manifest.as_mut().unwrap()[0];
        entry.evidence.file_path = "audit/src/schema.ts".to_string();
        entry.evidence.expression_line = Some(2);
        let queues = build(&outcomes, &[&audit, &web], dir.path());
        let anchor = &queues.by_service["audit"].entries[0].side.anchor;
        assert_eq!(anchor.file, "audit/src/schema.ts");
        assert_eq!(anchor.quote, "export const Body = z.object({});");
    }

    #[test]
    fn the_queue_file_keeps_the_other_writers_key() {
        let (dir, audit, web, outcomes) = fixture();
        let queues = build(&outcomes, &[&audit, &web], dir.path());
        let out = dir.path().join("q/queue.json");
        std::fs::create_dir_all(out.parent().unwrap()).unwrap();
        std::fs::write(&out, r#"{"claim_queue":[{"waiting":3}]}"#).unwrap();
        write_queue_out(&out, &queues).unwrap();
        let doc: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&out).unwrap()).unwrap();
        assert_eq!(doc["claim_queue"][0]["waiting"], 3);
        assert_eq!(doc["version"], QUEUE_OUT_VERSION);
        assert_eq!(doc["type_queue"][0]["service"], "audit");
        assert_eq!(doc["type_queue"][0]["reason"], "not_located");
    }
}
