//! Types read at places a model found (model-built index, ticket T3).
//!
//! The runner asks a model where the type of each queued side
//! ([`super::type_queue`]) is stated in source, and writes each side's answer
//! and status to a file (`CARRICK_TYPE_PLACES`, `carrick.type-places/1`). A
//! writing scan reads that file; a pull request run and a scan without the
//! file read the answers its stored blob kept (`type_places`), so every scan
//! applies the same answers. This module turns them into what the type stage
//! reads:
//!
//! - **A valid place** becomes one `expression` read at the quoted span, under
//!   the side's alias plus [`PLACE_SUFFIX`], with the side's role and part, so
//!   the compiler engine reads the place by its kind and prints a serving
//!   side's reply in its JSON wire form. The read backs the engine's own read
//!   up and never replaces it: the place's answer is adopted only for a side
//!   the engine's own requests left without a usable type ([`adopt`]). An
//!   adopted side is marked `anchor_origin: model_place` on its manifest entry
//!   and its capture anchor, and a finding that reads it folds to `candidate`
//!   (R7).
//! - **A stale answer** (the code holding the side's anchor, or the place,
//!   changed since it was given; R12) is not read, and the side states
//!   `question_stale`.
//! - **Every other status** is a reason on the side when its type is still
//!   unknown: `no_body`, `no_type_stated`, `question_over_budget`,
//!   `question_pending`, `question_failed_check`. A side whose protocol is not
//!   asked keeps its own reason.
//!
//! A scan with no answers sends, reads and writes exactly what it did before.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use serde::{Deserialize, Serialize};
use tracing::{debug, warn};

use super::type_queue::{Definitions, QueuedSide, SideReader};
use crate::cloud_storage::{
    CloudRepoData, ManifestAnchorOrigin, ManifestTypeState, TypeManifestEntry,
};
use crate::services::type_sidecar::{
    AnchorOrigin, CaptureAnchor, InferKind, InferRequestItem, PlaceKind, PlaceRead, SymbolRequest,
    TypeProvenance, TypeResolutionResult,
};

/// At most this many answers per service are kept on the blob (R23b); the
/// rest are counted in `type_places_not_listed`.
pub(crate) const MAX_PER_SERVICE: usize = 1_000;

/// The environment variable naming the runner's answers file (R4, C-RUN).
pub(crate) const PLACES_ENV: &str = "CARRICK_TYPE_PLACES";

/// The answers file's version tag.
pub(crate) const PLACES_VERSION: &str = "carrick.type-places/1";

/// The suffix of the alias a place's read is asked under, beside the side's
/// own requests (never a manifest alias, never in a stub).
pub(crate) const PLACE_SUFFIX: &str = "_Place";

/// One side's answer, as the runner writes it and the blob keeps it: the
/// side as the queue named it, its status, and for an answered side the
/// place, never the type read there (R23b: no `steps`, no type text).
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct StoredTypePlace {
    pub side: QueuedSide,
    pub status: PlaceStatus,
    /// The place, on an `answered` side.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub place: Option<ModelPlace>,
    /// Why no place states the type, on a `no_type_stated` side.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub no_type_reason: Option<NoTypeReason>,
    /// Lowercase hex SHA-256 of what holds the place when the scanner first
    /// read it (the innermost function, else the place's line; R12). Written
    /// by the scanner: absent in the runner's file for a new answer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub place_sha256: Option<String>,
}

/// The runner's status for one queued side.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum PlaceStatus {
    /// The model gave a place that passed the runner's checks.
    Answered,
    /// The code sends or reads no body.
    None,
    /// No place states the type (`no_type_reason` says why).
    NoTypeStated,
    /// The answer failed the runner's checks (a quote not found, not one node).
    FailedCheck,
    /// The ceiling was reached before the side was asked.
    OverBudget,
    /// Queued and not yet asked.
    Pending,
    /// The side's protocol is not asked yet (R20).
    ProtocolNotAsked,
}

/// A place in source, as the model quoted it (TYPES-FLOW's `place`).
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct ModelPlace {
    /// Repo-relative file.
    pub file: String,
    /// The quoted node, or the first line of it.
    pub quote: String,
    /// Which occurrence of `quote` (1-based) in `in_function`, else in `file`.
    #[serde(default = "first")]
    pub occurrence: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub in_function: Option<String>,
    pub kind: PlaceKind,
}

fn first() -> u32 {
    1
}

/// Why no place states a side's type (TYPES-FLOW's `no_type_reason`).
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum NoTypeReason {
    DeclaredAnyOrUnknown,
    OnlyMembersRead,
    BuiltAcrossStatements,
    SentAsText,
    ComesFromOutsideCode,
    CannotFollow,
}

impl NoTypeReason {
    /// The sentence a reader of the side's reason sees.
    fn detail(self) -> &'static str {
        match self {
            NoTypeReason::DeclaredAnyOrUnknown => "the code declares this value as any or unknown",
            NoTypeReason::OnlyMembersRead => {
                "the code reads only some fields of this value and states no type for it"
            }
            NoTypeReason::BuiltAcrossStatements => {
                "the code builds this value over several statements and states no type for it"
            }
            NoTypeReason::SentAsText => "the code sends this value as text",
            NoTypeReason::ComesFromOutsideCode => {
                "this value comes from code outside the repository"
            }
            NoTypeReason::CannotFollow => {
                "the path from this side to a stated type could not be followed"
            }
        }
    }
}

/// Reason words this module states. Each is a key of
/// `src/sidecar/src/capture/type-reasons.json`, the one list of reasons.
pub(crate) const QUESTION_STALE: &str = "question_stale";
pub(crate) const QUESTION_OVER_BUDGET: &str = "question_over_budget";
pub(crate) const QUESTION_PENDING: &str = "question_pending";
pub(crate) const QUESTION_FAILED_CHECK: &str = "question_failed_check";
const NO_BODY: &str = "no_body";
const NO_TYPE_STATED: &str = "no_type_stated";

/// Read a blob's `type_places` leniently: an answer in a shape this build
/// does not know (a later release's) is left out, never an unreadable blob.
pub(crate) fn read_leniently<'de, D>(
    deserializer: D,
) -> Result<Option<Vec<StoredTypePlace>>, D::Error>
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

/// The runner's answers file.
#[derive(Deserialize)]
struct PlacesFile {
    version: String,
    #[serde(default)]
    places: Vec<serde_json::Value>,
}

/// The answers one service reads: the runner's file when `CARRICK_TYPE_PLACES`
/// names one this build reads (the answers whose `service` is `service_id`),
/// else what `stored` kept. A file that cannot be read is said once and
/// falls back to the stored answers.
pub(crate) fn input(service_id: &str, stored: Option<&CloudRepoData>) -> Vec<StoredTypePlace> {
    let kept = || {
        stored
            .and_then(|stored| stored.type_places.clone())
            .unwrap_or_default()
    };
    let Some(path) = std::env::var_os(PLACES_ENV) else {
        return kept();
    };
    match read_file(Path::new(&path), service_id) {
        Ok(places) => places,
        Err(e) => {
            warn!(
                "type places: the answers file could not be read ({e}); using the stored answers"
            );
            kept()
        }
    }
}

/// True when `CARRICK_TYPE_PLACES` names a readable answers file whose
/// answers for `stored`'s service differ from the ones `stored` kept: the
/// service must be analysed, not carried, or the new answers are dropped
/// (R23). False with no file, so every other run carries as before.
pub(crate) fn file_answers_differ(stored: &CloudRepoData) -> bool {
    let Some(path) = std::env::var_os(PLACES_ENV) else {
        return false;
    };
    let service_id = stored
        .service_name
        .as_deref()
        .unwrap_or(stored.repo_name.as_str());
    read_file(Path::new(&path), service_id)
        .is_ok_and(|answers| answers_differ(&answers, stored.type_places.as_deref()))
}

/// Whether `answers` say anything `kept` does not, or the other way round:
/// compared without the scanner's own place hash, in no order.
pub(crate) fn answers_differ(
    answers: &[StoredTypePlace],
    kept: Option<&[StoredTypePlace]>,
) -> bool {
    let key = |place: &StoredTypePlace| {
        let mut place = place.clone();
        place.place_sha256 = None;
        serde_json::to_string(&place).unwrap_or_default()
    };
    let given: BTreeSet<String> = answers.iter().map(key).collect();
    let stored: BTreeSet<String> = kept.unwrap_or_default().iter().map(key).collect();
    given != stored
}

fn read_file(path: &Path, service_id: &str) -> Result<Vec<StoredTypePlace>, String> {
    let text = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
    let file: PlacesFile = serde_json::from_str(&text).map_err(|e| e.to_string())?;
    if file.version != PLACES_VERSION {
        return Err(format!("version {} is not {PLACES_VERSION}", file.version));
    }
    Ok(file
        .places
        .into_iter()
        .filter(|item| item.get("service").and_then(|s| s.as_str()) == Some(service_id))
        .filter_map(|item| serde_json::from_value(item).ok())
        .collect())
}

/// What one service's answers make of its manifest, before the type stage.
#[derive(Debug, Default)]
pub(crate) struct PlacePlan {
    /// One `expression` read per valid place, under the side's alias plus
    /// [`PLACE_SUFFIX`].
    pub requests: Vec<InferRequestItem>,
    /// The reason each listed alias states when its type is still unknown
    /// after the stage.
    pub words: BTreeMap<String, TypeProvenance>,
    /// The answers the blob keeps: those whose side this scan holds, with
    /// the place's hash filled in, at most [`MAX_PER_SERVICE`].
    pub kept: Vec<StoredTypePlace>,
    /// How many kept answers the cap left out.
    pub not_listed: u32,
}

impl PlacePlan {
    /// True when the plan changes nothing a scan sends or writes.
    pub(crate) fn is_empty(&self) -> bool {
        self.requests.is_empty() && self.words.is_empty() && self.kept.is_empty()
    }

    /// Put the kept answers on the payload. A service with none writes no
    /// key, as a blob from before the field.
    pub(crate) fn attach(&self, payload: &mut CloudRepoData) {
        payload.type_places = (!self.kept.is_empty()).then(|| self.kept.clone());
        payload.type_places_not_listed = (self.not_listed > 0).then_some(self.not_listed);
    }

    /// One line for the run's record: counts only, no paths or names.
    pub(crate) fn summary_line(&self) -> String {
        let stale = self
            .words
            .values()
            .filter(|word| word.reason == QUESTION_STALE)
            .count();
        format!(
            "type places: {} place(s) read, {} reason(s) stated ({stale} stale), {} answer(s) kept",
            self.requests.len(),
            self.words.len(),
            self.kept.len()
        )
    }
}

fn word(reason: &str, detail: Option<&str>) -> TypeProvenance {
    TypeProvenance {
        path: String::new(),
        kind: "unknown".to_string(),
        reason: reason.to_string(),
        detail: detail.map(str::to_string),
    }
}

/// The index of the answer for `side` among `places` that no other side took
/// (`used`), and whether it is stale.
///
/// The answer given for this side as it stands has the same operation, role,
/// part, anchor file and holder hash. Several sides of one operation in one
/// function share all of those, so among them the one at the same anchor
/// line wins, then the one quoting the same anchor text, then the first.
/// Failing that, an answer for the same anchor line whose holder hash differs
/// is this side's, stale: its code changed since. A side matching neither
/// keeps its own reason and stays queued, so the runner asks it as new.
fn answer_for(
    places: &[StoredTypePlace],
    side: &QueuedSide,
    used: &BTreeSet<usize>,
) -> Option<(usize, bool)> {
    let same: Vec<(usize, &StoredTypePlace)> = places
        .iter()
        .enumerate()
        .filter(|(i, place)| {
            !used.contains(i)
                && place.side.operation == side.operation
                && place.side.role == side.role
                && place.side.part == side.part
                && place.side.anchor.file == side.anchor.file
        })
        .collect();
    let fresh = same
        .iter()
        .filter(|(_, place)| place.side.sha256 == side.sha256)
        .min_by_key(|(i, place)| {
            (
                place.side.anchor.line != side.anchor.line,
                place.side.anchor.quote != side.anchor.quote,
                *i,
            )
        });
    if let Some((i, _)) = fresh {
        return Some((*i, false));
    }
    same.iter()
        .find(|(_, place)| place.side.anchor.line == side.anchor.line)
        .map(|(i, _)| (*i, true))
}

/// Where a place's quote sits: its span in the compiler engine's numbering
/// and its 1-based line. `None` when the occurrence is not in the file.
fn locate(text: &str, place: &ModelPlace, holder: Option<(u32, u32)>) -> Option<(u32, u32, u32)> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    if place.quote.is_empty() {
        return None;
    }
    // The byte range the occurrence is counted in: the named function's lines
    // when the file declares it, else the whole file.
    let (from, to) = match holder {
        Some((start, end)) => {
            let line_start = |line: u32| -> usize {
                text.split_inclusive('\n')
                    .take((line as usize).saturating_sub(1))
                    .map(str::len)
                    .sum()
            };
            (line_start(start), line_start(end + 1).min(text.len()))
        }
        None => (0, text.len()),
    };
    // Whitespace in the quote matches any run of whitespace in the source, as
    // the runner's quote check squashes both; matches do not overlap.
    let pieces: Vec<String> = place.quote.split_whitespace().map(regex::escape).collect();
    if pieces.is_empty() {
        return None;
    }
    let pattern = regex::Regex::new(&pieces.join(r"\s+")).ok()?;
    let found = pattern
        .find_iter(text.get(from..to)?)
        .nth((place.occurrence.max(1) - 1) as usize)?;
    let (start, end) = (found.start() + from, found.end() + from);
    let line = text[..start].matches('\n').count() as u32 + 1;
    Some((
        crate::utils::utf16_offset(text, start),
        crate::utils::utf16_offset(text, end),
        line,
    ))
}

/// The lines of the function named `name` in the repo-relative `file`.
fn function_lines(
    definitions: &Definitions,
    reader: &SideReader<'_>,
    file: &str,
    name: &str,
) -> Option<(u32, u32)> {
    definitions
        .values()
        .filter(|def| {
            reader.relative(&def.file_path.to_string_lossy()) == file
                && (def.name == name || def.name.rsplit('.').next() == Some(name))
        })
        .map(|def| (def.line_number, def.end_line))
        .min_by_key(|(start, end)| (end - start, *start))
}

/// What `places` make of one service's manifest. `definitions` are the
/// service's functions, as the queue read them; `repo_root` is the root the
/// manifest's paths are under.
pub(crate) fn plan(
    places: &[StoredTypePlace],
    manifest: &[TypeManifestEntry],
    definitions: &Definitions,
    repo_root: &Path,
) -> PlacePlan {
    let mut out = PlacePlan::default();
    if places.is_empty() {
        return out;
    }
    let mut reader = SideReader::new(repo_root);
    let sides: Vec<(&TypeManifestEntry, QueuedSide)> = manifest
        .iter()
        .filter_map(|entry| Some((entry, reader.side_of(definitions, entry)?)))
        .collect();
    // Each answer goes to one side. Sides whose answer matches exactly (holder
    // hash and anchor line) take theirs first, so a side whose line moved
    // never takes a neighbour's.
    let mut used: BTreeSet<usize> = BTreeSet::new();
    let mut matched: Vec<Option<(usize, bool)>> = sides
        .iter()
        .map(|(_, side)| {
            let exact = places.iter().position(|place| place.side == *side)?;
            used.insert(exact).then_some((exact, false))
        })
        .collect();
    for ((_, side), slot) in sides.iter().zip(matched.iter_mut()) {
        if slot.is_none()
            && let Some(found) = answer_for(places, side, &used)
        {
            used.insert(found.0);
            *slot = Some(found);
        }
    }
    let mut kept: Vec<StoredTypePlace> = Vec::new();
    for ((entry, _), slot) in sides.iter().zip(matched) {
        let Some((at, stale)) = slot else {
            continue;
        };
        let answer = &places[at];
        let alias = entry.type_alias.clone();
        let mut keep = answer.clone();
        if stale {
            out.words.insert(alias, word(QUESTION_STALE, None));
            kept.push(keep);
            continue;
        }
        match answer.status {
            PlaceStatus::Answered => {
                let Some(place) = answer.place.as_ref() else {
                    out.words.insert(alias, word(QUESTION_FAILED_CHECK, None));
                    kept.push(keep);
                    continue;
                };
                match read_request(&mut reader, definitions, entry, place) {
                    Some((request, place_sha)) => {
                        if answer
                            .place_sha256
                            .as_ref()
                            .is_some_and(|kept| *kept != place_sha)
                        {
                            out.words.insert(alias, word(QUESTION_STALE, None));
                        } else {
                            keep.place_sha256 = Some(place_sha);
                            out.requests.push(request);
                        }
                    }
                    // The quote is not where the answer says. On the first
                    // read the answer never matched the code; after that,
                    // the code moved under it.
                    None if answer.place_sha256.is_none() => {
                        out.words.insert(alias, word(QUESTION_FAILED_CHECK, None));
                    }
                    None => {
                        out.words.insert(alias, word(QUESTION_STALE, None));
                    }
                }
            }
            PlaceStatus::None => {
                out.words.insert(alias, word(NO_BODY, None));
            }
            PlaceStatus::NoTypeStated => {
                out.words.insert(
                    alias,
                    word(
                        NO_TYPE_STATED,
                        answer.no_type_reason.map(NoTypeReason::detail),
                    ),
                );
            }
            PlaceStatus::FailedCheck => {
                out.words.insert(alias, word(QUESTION_FAILED_CHECK, None));
            }
            PlaceStatus::OverBudget => {
                out.words.insert(alias, word(QUESTION_OVER_BUDGET, None));
            }
            PlaceStatus::Pending => {
                out.words.insert(alias, word(QUESTION_PENDING, None));
            }
            PlaceStatus::ProtocolNotAsked => {}
        }
        kept.push(keep);
    }
    kept.dedup();
    out.not_listed = kept.len().saturating_sub(MAX_PER_SERVICE) as u32;
    kept.truncate(MAX_PER_SERVICE);
    out.kept = kept;
    debug!(
        "type places: {} answer(s) in, {} read, {} reason(s)",
        places.len(),
        out.requests.len(),
        out.words.len()
    );
    out
}

/// The read at one place, and the hash of what holds it. `None` when the
/// place's file cannot be read or its quote is not where the answer says.
fn read_request(
    reader: &mut SideReader<'_>,
    definitions: &Definitions,
    entry: &TypeManifestEntry,
    place: &ModelPlace,
) -> Option<(InferRequestItem, String)> {
    let file = reader.relative(&place.file);
    let absolute = reader.root().join(&file);
    let text = std::fs::read_to_string(&absolute).ok()?;
    let holder = place
        .in_function
        .as_deref()
        .and_then(|name| function_lines(definitions, reader, &file, name));
    let (span_start, span_end, line) = locate(&text, place, holder)?;
    let place_sha = reader.holder_sha(definitions, &file, line)?;
    Some((
        InferRequestItem {
            file_path: absolute.to_string_lossy().into_owned(),
            line_number: line,
            span_start: Some(span_start),
            span_end: Some(span_end),
            expression_text: None,
            expression_line: None,
            infer_kind: InferKind::Expression,
            alias: Some(format!("{}{PLACE_SUFFIX}", entry.type_alias)),
            param_name: None,
            member: None,
            result: None,
            route_path: None,
            result_unanswered: false,
            at_registration: false,
            through_call: None,
            handler_lines: None,
            place: Some(PlaceRead {
                kind: place.kind,
                role: entry.role,
                part: entry.type_kind,
            }),
        },
        place_sha,
    ))
}

/// The side alias a place read is asked for, when `alias` is one.
pub(crate) fn placed_side(alias: &str) -> Option<&str> {
    alias.strip_suffix(PLACE_SUFFIX)
}

/// Adopt each place's read for its side where the side's own requests left
/// it without a usable type (the place backs the engine up, never overrules
/// it), and drop every other place read. Returns the sides adopted.
///
/// An adopted side's reads are the place's alone: the place's answer takes
/// the side's alias and the side's own reads are dropped, so the manifest
/// join and the capture read one answer.
pub(crate) fn adopt(resolution: &mut TypeResolutionResult) -> BTreeSet<String> {
    let place_reads: BTreeSet<String> = resolution
        .inferred_types
        .iter()
        .filter_map(|inf| placed_side(&inf.alias).map(str::to_string))
        .collect();
    if place_reads.is_empty() {
        return BTreeSet::new();
    }
    let typed_by_own: BTreeSet<&str> = resolution
        .inferred_types
        .iter()
        .filter(|inf| placed_side(&inf.alias).is_none())
        .filter(|inf| super::usable_inferred_text(&inf.type_string).is_some())
        .map(|inf| inf.alias.as_str())
        .chain(
            resolution
                .explicit_manifest
                .iter()
                .filter(|entry| super::usable_inferred_text(&entry.type_string).is_some())
                .map(|entry| entry.alias.as_str()),
        )
        .collect();
    let usable_place: BTreeSet<&str> = resolution
        .inferred_types
        .iter()
        .filter(|inf| super::usable_inferred_text(&inf.type_string).is_some())
        .filter_map(|inf| placed_side(&inf.alias))
        .collect();
    let adopted: BTreeSet<String> = place_reads
        .iter()
        .filter(|side| {
            usable_place.contains(side.as_str()) && !typed_by_own.contains(side.as_str())
        })
        .cloned()
        .collect();
    resolution
        .inferred_types
        .retain(|inf| match placed_side(&inf.alias) {
            Some(side) => adopted.contains(side),
            None => !adopted.contains(&inf.alias),
        });
    for inf in &mut resolution.inferred_types {
        if let Some(side) = placed_side(&inf.alias).map(str::to_string) {
            inf.alias = side;
        }
    }
    resolution
        .explicit_manifest
        .retain(|entry| !adopted.contains(&entry.alias));
    // The record of what was sent names the place's file under its side.
    let sent: Vec<String> = resolution
        .request_files
        .keys()
        .filter(|alias| placed_side(alias).is_some())
        .cloned()
        .collect();
    for alias in sent {
        let files = resolution.request_files.remove(&alias).unwrap_or_default();
        if let Some(side) = placed_side(&alias).filter(|side| adopted.contains(*side)) {
            resolution
                .request_files
                .entry(side.to_string())
                .or_default()
                .extend(files);
        }
    }
    adopted
}

/// Mark the adopted sides' manifest entries `anchor_origin: model_place`.
pub(crate) fn mark_manifest(manifest: &mut [TypeManifestEntry], adopted: &BTreeSet<String>) {
    for entry in manifest {
        if adopted.contains(&entry.type_alias) {
            entry.anchor_origin = Some(ManifestAnchorOrigin::ModelPlace);
        }
    }
}

/// The sides this run's manifest reads at a model place, for the capture.
pub(crate) fn adopted_in(manifest: &[TypeManifestEntry]) -> BTreeSet<String> {
    manifest
        .iter()
        .filter(|entry| entry.read_at_model_place())
        .map(|entry| entry.type_alias.clone())
        .collect()
}

/// The capture's requests for the adopted sides. Every place request goes;
/// a side with no request of its own (one the manifest alone named) is
/// asked under the place's request, so the capture publishes the read the
/// resolution adopted. A side's own requests stay, so the calls the check
/// may retype are the ones they were. Any symbol for an adopted side goes:
/// a symbol anchor would overrule the adopted read.
pub(crate) fn for_capture(
    infer: &mut Vec<InferRequestItem>,
    explicit: &mut Vec<SymbolRequest>,
    adopted: &BTreeSet<String>,
) {
    let own: BTreeSet<String> = infer
        .iter()
        .filter_map(|request| request.alias.clone())
        .filter(|alias| placed_side(alias).is_none())
        .collect();
    let mut placed: Vec<InferRequestItem> = Vec::new();
    infer.retain(|request| {
        let Some(side) = request.alias.as_deref().and_then(placed_side) else {
            return true;
        };
        if adopted.contains(side) && !own.contains(side) {
            let mut request = request.clone();
            request.alias = Some(side.to_string());
            placed.push(request);
        }
        false
    });
    infer.extend(placed);
    explicit.retain(|request| {
        request
            .alias
            .as_deref()
            .is_none_or(|alias| !adopted.contains(alias))
    });
}

/// Mark every capture anchor of an adopted side (its unwidened reading and
/// its modes too) as read at a model place.
pub(crate) fn mark_anchors(anchors: &mut [CaptureAnchor], adopted: &BTreeSet<String>) {
    if adopted.is_empty() {
        return;
    }
    for anchor in anchors {
        let side = crate::engine::type_reach::base_alias(anchor.alias()).to_string();
        if !adopted.contains(&side) {
            continue;
        }
        match anchor {
            CaptureAnchor::Symbol { anchor_origin, .. }
            | CaptureAnchor::HandlerReturn { anchor_origin, .. }
            | CaptureAnchor::Literal { anchor_origin, .. }
            | CaptureAnchor::Infer { anchor_origin, .. } => {
                *anchor_origin = AnchorOrigin::ModelPlace
            }
        }
    }
}

/// State each listed side's reason on its manifest entry when its type is
/// still unknown: the reason replaces the entry's root finding. An entry
/// with a type, or one read at a model place, is left as it is.
pub(crate) fn stamp_words(
    manifest: &mut [TypeManifestEntry],
    words: &BTreeMap<String, TypeProvenance>,
) {
    if words.is_empty() {
        return;
    }
    for entry in manifest {
        let Some(word) = words.get(&entry.type_alias) else {
            continue;
        };
        if entry.type_state != ManifestTypeState::Unknown || entry.read_at_model_place() {
            continue;
        }
        entry
            .any_provenance
            .retain(|finding| !finding.path.is_empty());
        entry.any_provenance.insert(0, word.clone());
    }
}

#[cfg(test)]
mod tests;
