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
    AnchorOrigin, CaptureAnchor, InferKind, InferRequestItem, InferredType, PlaceGap, PlaceKind,
    PlaceRead, SymbolRequest, TypeProvenance, TypeResolutionResult,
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
    /// Why the queue listed the side (its entry's `reason`), copied by the
    /// runner. It says which of the side's own reads leave the gap the place
    /// fills; absent, only the queue's root reasons do.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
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
            NoTypeReason::DeclaredAnyOrUnknown => "The code declares this value as any or unknown.",
            NoTypeReason::OnlyMembersRead => "The code reads only some fields of this value.",
            NoTypeReason::BuiltAcrossStatements => {
                "The code builds this value over several statements."
            }
            NoTypeReason::SentAsText => "The code sends this value as text.",
            NoTypeReason::ComesFromOutsideCode => {
                "This value comes from code outside the repository."
            }
            NoTypeReason::CannotFollow => {
                "The code between this value and any stated type could not be followed."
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

    /// The sides whose place the compiler engine refused to read state
    /// `question_failed_check`.
    pub(crate) fn refused(&mut self, sides: &BTreeSet<String>) {
        for side in sides {
            self.words
                .insert(side.clone(), word(QUESTION_FAILED_CHECK, None));
        }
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

/// The pattern a quote is found by: whitespace in the quote matches any run
/// of whitespace in the source, as the runner's quote check squashes both;
/// matches do not overlap. A quote that starts or ends with a word character
/// matches only on a token boundary: `user` never matches inside `users`.
/// The one matcher of the type track and the claim track
/// (`request_summary::house_apply`). `None` for a quote of only whitespace.
pub(crate) fn quote_pattern(quote: &str) -> Option<regex::Regex> {
    let pieces: Vec<String> = quote.split_whitespace().map(regex::escape).collect();
    if pieces.is_empty() {
        return None;
    }
    let word = |c: Option<char>| c.is_some_and(|c| c.is_alphanumeric() || c == '_');
    let trimmed = quote.trim();
    let pattern = format!(
        "{}{}{}",
        if word(trimmed.chars().next()) {
            r"\b"
        } else {
            ""
        },
        pieces.join(r"\s+"),
        if word(trimmed.chars().last()) {
            r"\b"
        } else {
            ""
        }
    );
    regex::Regex::new(&pattern).ok()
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
    let pattern = quote_pattern(&place.quote)?;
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

/// What a place's `in_function` names in its file.
#[derive(Debug, PartialEq, Eq)]
enum Holder {
    /// Exactly one function: its lines.
    One(u32, u32),
    /// More than one: the answer does not say which.
    Several,
    /// None: the name is a disambiguator that found nothing to disambiguate.
    Nothing,
}

/// The function named `name` (its own name, or the last segment of a
/// qualified one) in the repo-relative `file`.
fn function_lines(
    definitions: &Definitions,
    reader: &SideReader<'_>,
    file: &str,
    name: &str,
) -> Holder {
    let mut found = definitions.values().filter(|def| {
        reader.relative(&def.file_path.to_string_lossy()) == file
            && (def.name == name || def.name.rsplit('.').next() == Some(name))
    });
    match (found.next(), found.next()) {
        (None, _) => Holder::Nothing,
        (Some(one), None) => Holder::One(one.line_number, one.end_line),
        _ => Holder::Several,
    }
}

/// Why a place's read was not built.
#[derive(Debug, PartialEq, Eq)]
enum Miss {
    /// The answer cannot be read as given: a file outside the repository, an
    /// `in_function` naming several functions. Never the code moving.
    Invalid,
    /// The quote is not where the answer says, in a file the scan reads.
    NotFound,
}

/// `file` as a path inside the repository: relative, with no `..`, `.` or
/// root part. `None` otherwise. A file of another package of the repository
/// is the engine's to judge: it reads one only when the side's program holds
/// it.
fn inside_repo(file: &str) -> Option<String> {
    let path = Path::new(file);
    (!file.is_empty()
        && path
            .components()
            .all(|part| matches!(part, std::path::Component::Normal(_))))
    .then(|| file.to_string())
}

/// What `places` make of one service's manifest. `definitions` are the
/// service's functions, as the queue read them; `repo_root` is the root the
/// manifest's paths are under, which every place must be inside.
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
    // A place's read is asked under its side's alias. An alias two entries of
    // the service share names no one side, so neither is read at a place (it
    // would type, and mark, both); their answers are kept as given.
    let mut alias_count: BTreeMap<&str, usize> = BTreeMap::new();
    for entry in manifest {
        *alias_count.entry(entry.type_alias.as_str()).or_default() += 1;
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
    for ((entry, side), slot) in sides.iter().zip(matched) {
        let Some((at, stale)) = slot else {
            continue;
        };
        let answer = &places[at];
        let alias = entry.type_alias.clone();
        let mut keep = answer.clone();
        if alias_count[alias.as_str()] > 1 {
            kept.push(keep);
            continue;
        }
        // A stale answer is kept as given, so the runner sees it was asked
        // and the side's `question_stale` asks it again once. A current one
        // follows its side: a moved line is the same answer, still read and
        // never asked again (R12).
        if stale {
            out.words.insert(alias, word(QUESTION_STALE, None));
            kept.push(keep);
            continue;
        }
        keep.side = side.clone();
        match answer.status {
            PlaceStatus::Answered => {
                let Some(place) = answer.place.as_ref() else {
                    out.words.insert(alias, word(QUESTION_FAILED_CHECK, None));
                    kept.push(keep);
                    continue;
                };
                let gap = match answer.reason.as_deref() {
                    Some(reason) if super::type_queue::is_asked_retype_class(reason) => {
                        PlaceGap::RetypeClass
                    }
                    _ => PlaceGap::RootReason,
                };
                match read_request(&mut reader, definitions, entry, place, gap) {
                    Ok((request, place_sha)) => {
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
                    Err(Miss::Invalid) => {
                        out.words.insert(alias, word(QUESTION_FAILED_CHECK, None));
                    }
                    // The quote is not where the answer says. On the first
                    // read the answer never matched the code; after that,
                    // the code moved under it.
                    Err(Miss::NotFound) if answer.place_sha256.is_none() => {
                        out.words.insert(alias, word(QUESTION_FAILED_CHECK, None));
                    }
                    Err(Miss::NotFound) => {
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

/// The read at one place, and the hash of what holds it. The compiler engine
/// checks the rest: the file is in the side's program and the quote is one
/// node, or the first line of one.
fn read_request(
    reader: &mut SideReader<'_>,
    definitions: &Definitions,
    entry: &TypeManifestEntry,
    place: &ModelPlace,
    gap: PlaceGap,
) -> Result<(InferRequestItem, String), Miss> {
    let file = inside_repo(&place.file).ok_or(Miss::Invalid)?;
    let absolute = reader.root().join(&file);
    let text = std::fs::read_to_string(&absolute).map_err(|_| Miss::NotFound)?;
    // `in_function` disambiguates. A name no definition of the file answers
    // to does not refuse the quote: its occurrence counts over the whole file.
    let holder = match place.in_function.as_deref() {
        Some(name) => match function_lines(definitions, reader, &file, name) {
            Holder::One(start, end) => Some((start, end)),
            Holder::Several => return Err(Miss::Invalid),
            // The occurrence is then counted over the whole file.
            Holder::Nothing => None,
        },
        None => None,
    };
    let (span_start, span_end, line) = locate(&text, place, holder).ok_or(Miss::NotFound)?;
    let place_sha = reader
        .holder_sha(definitions, &file, line)
        .ok_or(Miss::NotFound)?;
    Ok((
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
                gap,
            }),
        },
        place_sha,
    ))
}

/// The side alias a place read is asked for, when `alias` is one.
pub(crate) fn placed_side(alias: &str) -> Option<&str> {
    alias.strip_suffix(PLACE_SUFFIX)
}

/// What [`adopt`] made of the place reads.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct PlaceReads {
    /// The sides whose type is now the place's.
    pub adopted: BTreeSet<String>,
    /// The sides whose place the compiler engine refused to read (the quote
    /// is not one node, the file is not in the side's program, the kind's
    /// reader found nothing): each states `question_failed_check`.
    pub refused: BTreeSet<String>,
}

/// The text of a place read, as the capture would print it.
fn place_text(inf: &InferredType) -> &str {
    inf.type_string.trim().trim_end_matches(';').trim()
}

/// carrick#5566: a place read whose text is open is kept only when its root
/// is not open and every open position is a member its author declared `any`
/// or `unknown`, as the read's own findings state it (the capture's walk, run
/// at the place). The rule is the one that settles a captured side
/// ([`super::top_types_are_declared_open_members`]): a member an import that
/// did not resolve left open, a position the walk could not finish, an open
/// root, or an `any` no finding accounts for keeps the read dropped.
///
/// A finding under a callable's return is refused whatever its kind: the
/// judge's open-member rule (`onlyDeclaredOpenMembers`) never reads one as an
/// open member, so such a side could not reach it as one. A place that reads
/// a typed response object (`json(): Promise<T>`) is the commonest.
fn open_only_at_declared_members(inf: &InferredType) -> bool {
    let text = place_text(inf);
    !text.is_empty()
        && !super::text_is_bare_top_type(text)
        && inf
            .any_provenance
            .iter()
            .all(|finding| !finding.path.contains("()"))
        && super::top_types_are_declared_open_members(text, &inf.any_provenance, &[])
}

/// Why an open place read is dropped, for the debug line.
fn why_open_place_dropped(inf: &InferredType) -> String {
    let text = place_text(inf);
    if text.is_empty() || super::text_is_bare_top_type(text) {
        return "its type is open at its root".to_string();
    }
    if let Some(finding) = inf
        .any_provenance
        .iter()
        .find(|finding| finding.path.is_empty())
    {
        return format!(
            "its type is open at its root ({} {})",
            finding.kind, finding.reason
        );
    }
    if let Some(finding) = inf
        .any_provenance
        .iter()
        .find(|finding| finding.path.contains("()"))
    {
        return format!(
            "its {} at '{}' is under a callable's return, which is no open member",
            finding.kind, finding.path
        );
    }
    if let Some(finding) = inf
        .any_provenance
        .iter()
        .find(|finding| finding.reason != "declared")
    {
        return format!(
            "its member '{}' is open for the reason {} ({})",
            finding.path, finding.reason, finding.kind
        );
    }
    if inf.any_provenance.is_empty() {
        return "its type is open and the read states no finding for any open position".to_string();
    }
    "its open positions are not all members the author declared any or unknown".to_string()
}

/// The root reason of one read, if it states one.
fn root_reason(inf: &InferredType) -> Option<&str> {
    inf.any_provenance
        .iter()
        .find(|finding| finding.path.is_empty())
        .map(|finding| finding.reason.as_str())
}

/// True when the side's own reads leave the gap its place fills: nothing read
/// at all, or reads that found no type for a reason the queue asks for.
/// Every other own read stands untouched: one that read a type, one the
/// engine decided states no contract (a decided root reason, a body the
/// handler works without, a body read as text), and one unknown for a
/// reason the queue never asks for (declared `any` or `unknown`, an
/// unresolved import). A side the queue asked for a consumer retype class
/// takes `declared` as its gap too: the judge found the call's own declared
/// result states no body, which is the class.
fn own_reads_leave_a_gap(own: &[&InferredType], gap: PlaceGap) -> bool {
    own.iter().all(|inf| {
        if super::usable_inferred_text(&inf.type_string).is_some()
            || inf.absent_body_tolerated
            || inf.raw_text_read
        {
            return false;
        }
        match root_reason(inf) {
            None => true,
            Some(reason) if super::reason_decided(reason, &inf.infer_kind) => false,
            Some(reason) => {
                super::type_queue::is_asked_root_reason(reason)
                    || (gap == PlaceGap::RetypeClass && reason == "declared")
            }
        }
    })
}

/// Adopt each place's read for its side where the side's own reads leave
/// the gap the queue asked about (the place backs the engine up, never
/// overrules it), and drop every other place read. `requests` are the
/// stage's requests, the place requests among them.
///
/// An adopted side's reads are the place's alone: the place's answer takes
/// the side's alias and the side's own reads are dropped, each with its
/// unwidened reading and response modes, which ride on the read, so the
/// manifest join and the capture read one answer and its readings agree.
pub(crate) fn adopt(
    resolution: &mut TypeResolutionResult,
    requests: &[InferRequestItem],
) -> PlaceReads {
    let gaps: BTreeMap<&str, PlaceGap> = requests
        .iter()
        .filter_map(|request| {
            let side = placed_side(request.alias.as_deref()?)?;
            Some((side, request.place?.gap))
        })
        .collect();
    let place_reads: BTreeSet<String> = resolution
        .inferred_types
        .iter()
        .filter_map(|inf| placed_side(&inf.alias).map(str::to_string))
        .collect();
    if place_reads.is_empty() {
        return PlaceReads::default();
    }
    let mut refused: BTreeSet<String> = BTreeSet::new();
    for inf in resolution
        .inferred_types
        .iter()
        .filter(|inf| root_reason(inf) == Some(QUESTION_FAILED_CHECK))
    {
        if let Some(side) = placed_side(&inf.alias) {
            // The engine's own sentence, so the next diagnosis reads it here
            // and not in the engine's code.
            let detail = inf
                .any_provenance
                .iter()
                .find(|finding| finding.path.is_empty())
                .and_then(|finding| finding.detail.as_deref())
                .unwrap_or("no detail stated");
            debug!("type place refused by the engine for {side}: {detail}");
            refused.insert(side.to_string());
        }
    }
    let typed_by_explicit: BTreeSet<&str> = resolution
        .explicit_manifest
        .iter()
        .filter(|entry| super::usable_inferred_text(&entry.type_string).is_some())
        .map(|entry| entry.alias.as_str())
        .collect();
    let usable_place: BTreeSet<&str> = resolution
        .inferred_types
        .iter()
        .filter(|inf| {
            super::usable_inferred_text(&inf.type_string).is_some()
                || open_only_at_declared_members(inf)
        })
        .filter_map(|inf| placed_side(&inf.alias))
        .collect();
    for inf in &resolution.inferred_types {
        let Some(side) = placed_side(&inf.alias) else {
            continue;
        };
        if !usable_place.contains(side) && !refused.contains(side) {
            debug!(
                "type place read for {side} dropped: {}",
                why_open_place_dropped(inf)
            );
        }
    }
    let adopted: BTreeSet<String> = place_reads
        .iter()
        .filter(|side| {
            let own: Vec<&InferredType> = resolution
                .inferred_types
                .iter()
                .filter(|inf| inf.alias == **side)
                .collect();
            usable_place.contains(side.as_str())
                && !typed_by_explicit.contains(side.as_str())
                && own_reads_leave_a_gap(&own, gaps.get(side.as_str()).copied().unwrap_or_default())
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
    PlaceReads { adopted, refused }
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

/// carrick#5566: an adopted side whose place read is open only at members its
/// author declared is captured from that read's text, as an adopted side with
/// a closed text is (`derive_capture_anchors` makes a literal of a usable
/// text only). Without this its anchor re-reads a node: the side's own site,
/// which left the gap, or the place's span read as a plain node, which is not
/// the place's read. The capture then states the open member `declared`, and
/// the judge reads it as an open member (`onlyDeclaredOpenMembers`).
/// `inferred` holds the reads after [`adopt`], each under its side's alias.
pub(crate) fn capture_open_places(
    anchors: &mut Vec<CaptureAnchor>,
    adopted: &BTreeSet<String>,
    inferred: &[InferredType],
) {
    for side in adopted {
        let Some(read) = inferred.iter().find(|inf| inf.alias == *side) else {
            continue;
        };
        if super::usable_inferred_text(&read.type_string).is_some()
            || !open_only_at_declared_members(read)
        {
            continue;
        }
        let literal = CaptureAnchor::Literal {
            alias: side.clone(),
            type_text: place_text(read).to_string(),
            anchor_origin: AnchorOrigin::DeterministicInfer,
            // [`mark_anchors`] names the place's file.
            source_file: None,
            printed_names: read.printed_names.clone(),
            raw_text_read: read.raw_text_read,
            absent_body_tolerated: read.absent_body_tolerated,
            unread_cause: None,
        };
        match anchors.iter_mut().find(|anchor| anchor.alias() == side) {
            Some(anchor) => *anchor = literal,
            None => anchors.push(literal),
        }
    }
}

/// The file each adopted side's place is in, as its place request names it.
pub(crate) fn place_files<'r>(
    requests: &'r [InferRequestItem],
    adopted: &BTreeSet<String>,
) -> BTreeMap<String, &'r str> {
    requests
        .iter()
        .filter(|request| request.place.is_some())
        .filter_map(|request| {
            let side = placed_side(request.alias.as_deref()?)?;
            adopted
                .contains(side)
                .then(|| (side.to_string(), request.file_path.as_str()))
        })
        .collect()
}

/// Mark every capture anchor of an adopted side (its unwidened reading and
/// its modes too) as read at a model place. A literal anchor's printed names
/// are the place read's, so they resolve in the place's file (`files`, as
/// [`place_files`] gives them, made relative to `capture_root`), never in
/// the file of the side's own request.
pub(crate) fn mark_anchors(
    anchors: &mut [CaptureAnchor],
    adopted: &BTreeSet<String>,
    files: &BTreeMap<String, &str>,
    capture_root: &str,
) {
    if adopted.is_empty() {
        return;
    }
    for anchor in anchors {
        let side = crate::engine::type_reach::base_alias(anchor.alias()).to_string();
        if !adopted.contains(&side) {
            continue;
        }
        match anchor {
            CaptureAnchor::Literal {
                anchor_origin,
                source_file,
                ..
            } => {
                *anchor_origin = AnchorOrigin::ModelPlace;
                if let Some(file) = files.get(&side) {
                    *source_file = Some(crate::engine::repo_relative(file, capture_root));
                }
            }
            CaptureAnchor::Symbol { anchor_origin, .. }
            | CaptureAnchor::HandlerReturn { anchor_origin, .. }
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
