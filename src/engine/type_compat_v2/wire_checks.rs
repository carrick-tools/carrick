//! Kept wire-check answers, applied before the judge ("is this stated type
//! the value on the wire?", model-built index wire check, ticket S2).
//!
//! The runner asks a model, for each calling side whose printed type the scan
//! read, whether that type is what the call puts on the wire. It writes the
//! answers beside the type-place answers (key `wire_checks` of the
//! `CARRICK_TYPE_PLACES` file). A writing scan reads them there; a pull
//! request run, a push and the edit-time re-check read the answers the stored
//! blob kept (`wire_checks`) and ask nothing. This module turns them into:
//!
//! - **A mark** on a calling side's manifest entry ([`WireMark`]):
//!   `not_wire_value` when a current answer says the printed type is not the
//!   value on the wire, `wire_check_stale` when such an answer went stale. A
//!   marked side is not judged ("can't verify"): its pairs get a not-compared
//!   pre-verdict with a fixed sentence, never the model's own words.
//! - **A gap for a place** ([`PlaceGap::NotWire`]): a side with a current
//!   `not_wire` answer takes a usable place read over its own read.
//!
//! An answer is about the code and the printed type together, so it is kept
//! under four hashes: the holder of the side's anchor, the printed type, and
//! the callee wrappers' bodies. A scan with no answers sends, reads and
//! writes exactly what it did before.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use serde::{Deserialize, Serialize};
use tracing::{debug, warn};

use super::type_places::{PLACE_SUFFIX, PLACES_ENV, PLACES_VERSION, PlacePlan};
use super::type_queue::{Definitions, QueuedSide, SideReader, holder_definition, sha256_hex};
use crate::cloud_storage::{CloudRepoData, ManifestRole, TypeManifestEntry};
use crate::services::type_sidecar::PlaceGap;

/// At most this many answers per service are kept on the blob; the rest are
/// counted in `wire_checks_not_listed`.
pub(crate) const MAX_PER_SERVICE: usize = 1_000;

/// At most this many answers are kept for one side (one per type it was
/// asked as).
pub(crate) const MAX_PER_SIDE: usize = 4;

/// Reason words this module states. Each is a key of
/// `src/sidecar/src/capture/type-reasons.json`, the one list of reasons.
pub(crate) const NOT_WIRE_VALUE: &str = "not_wire_value";
pub(crate) const WIRE_CHECK_STALE: &str = "wire_check_stale";

/// The model's verdict on one calling side's printed type.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum WireVerdict {
    /// The printed type is the value on the wire.
    Wire,
    /// The printed type is not the value on the wire.
    NotWire,
    /// The packet did not say. Counts as `wire`: the side is judged.
    CannotTell,
}

/// One answer, as the runner writes it and the blob keeps it.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct StoredWireCheck {
    pub side: QueuedSide,
    /// SHA-256 of the printed type the question was about, as the manifest
    /// stores it.
    pub type_sha256: String,
    /// SHA-256 of each same-repo wrapper body the question showed.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub callees_sha256: Vec<String>,
    pub verdict: WireVerdict,
    /// The model's sentence, on a `not_wire` answer only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

/// Why a calling side is not compared.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum WireMarkReason {
    /// A current answer says the printed type is not the value on the wire.
    NotWireValue,
    /// Such an answer went stale (the code or the printed type changed).
    WireCheckStale,
}

impl WireMarkReason {
    /// The word, a key of the one list of reasons.
    pub(crate) fn word(self) -> &'static str {
        match self {
            WireMarkReason::NotWireValue => NOT_WIRE_VALUE,
            WireMarkReason::WireCheckStale => WIRE_CHECK_STALE,
        }
    }
}

/// The mark on a manifest entry ([`TypeManifestEntry::wire_check`]).
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct WireMark {
    pub reason: WireMarkReason,
    /// The model's sentence, on `not_wire_value` only. Never a pair reason.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

/// Read a blob's `wire_checks` leniently: an answer in a shape this build
/// does not know (a later release's) is left out, never an unreadable blob.
pub(crate) fn read_leniently<'de, D>(
    deserializer: D,
) -> Result<Option<Vec<StoredWireCheck>>, D::Error>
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

/// Read a manifest entry's `wire_check` leniently: a mark this build does not
/// know reads as none, never as an unreadable manifest.
pub(crate) fn read_mark_leniently<'de, D>(deserializer: D) -> Result<Option<WireMark>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let value = Option::<serde_json::Value>::deserialize(deserializer)?;
    Ok(value.and_then(|value| serde_json::from_value(value).ok()))
}

/// The answers file, read for its `wire_checks` key only.
#[derive(Deserialize)]
struct WiresFile {
    version: String,
    /// Absent in a file a runner from before the wire check wrote.
    #[serde(default)]
    wire_checks: Option<Vec<serde_json::Value>>,
}

/// The service's answers in the file, `None` when the file has no
/// `wire_checks` key (it says nothing about answers).
fn read_file(path: &Path, service_id: &str) -> Result<Option<Vec<StoredWireCheck>>, String> {
    let text = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
    let file: WiresFile = serde_json::from_str(&text).map_err(|e| e.to_string())?;
    if file.version != PLACES_VERSION {
        return Err(format!("version {} is not {PLACES_VERSION}", file.version));
    }
    Ok(file.wire_checks.map(|items| {
        items
            .into_iter()
            .filter(|item| item.get("service").and_then(|s| s.as_str()) == Some(service_id))
            .filter_map(|item| serde_json::from_value(item).ok())
            .collect()
    }))
}

/// The answers one service reads: the runner's file when `CARRICK_TYPE_PLACES`
/// names one this build reads (the answers whose `service` is `service_id`),
/// else what `stored` kept. A file that cannot be read is said once and falls
/// back to the stored answers.
pub(crate) fn input(service_id: &str, stored: Option<&CloudRepoData>) -> Vec<StoredWireCheck> {
    let kept = || {
        stored
            .and_then(|stored| stored.wire_checks.clone())
            .unwrap_or_default()
    };
    let Some(path) = std::env::var_os(PLACES_ENV) else {
        return kept();
    };
    match read_file(Path::new(&path), service_id) {
        Ok(Some(answers)) => answers,
        // A readable file with no `wire_checks` key: as no file.
        Ok(None) => kept(),
        Err(e) => {
            warn!(
                "wire checks: the answers file could not be read ({e}); using the stored answers"
            );
            kept()
        }
    }
}

/// True when `CARRICK_TYPE_PLACES` names a readable answers file whose wire
/// answers for `stored`'s service differ from the ones `stored` kept: the
/// service must be analysed, not carried, or the new answers are dropped.
/// False with no file, so every other run carries as before.
pub(crate) fn file_answers_differ(stored: &CloudRepoData) -> bool {
    let Some(path) = std::env::var_os(PLACES_ENV) else {
        return false;
    };
    let service_id = stored
        .service_name
        .as_deref()
        .unwrap_or(stored.repo_name.as_str());
    matches!(
        read_file(Path::new(&path), service_id),
        Ok(Some(answers)) if answers_differ(&answers, stored.wire_checks.as_deref())
    )
}

/// Whether `answers` say anything `kept` does not, or the other way round,
/// in no order.
pub(crate) fn answers_differ(
    answers: &[StoredWireCheck],
    kept: Option<&[StoredWireCheck]>,
) -> bool {
    let key = |answer: &StoredWireCheck| serde_json::to_string(answer).unwrap_or_default();
    let given: BTreeSet<String> = answers.iter().map(key).collect();
    let stored: BTreeSet<String> = kept.unwrap_or_default().iter().map(key).collect();
    given != stored
}

/// True when this run reads kept answers and asks nothing it can keep: a pull
/// request run, and a run the local indexer drives from a previous index (the
/// edit-time re-check). Such a run must never judge what main's run left
/// unjudged.
pub(crate) fn held_run(pr_run: bool) -> bool {
    pr_run || std::env::var_os("CARRICK_LOCAL_HOSTED_PREVIOUS").is_some()
}

/// One answer matched to a side, and whether its code is current.
#[derive(Debug, Clone)]
struct Matched {
    answer: StoredWireCheck,
    /// The holder hash and every callee hash match.
    fresh: bool,
}

/// What one service's wire answers make of its manifest.
#[derive(Debug, Default)]
pub(crate) struct WirePlan {
    /// The sides (aliases) with any code-fresh `not_wire` answer, whatever
    /// its type: they take a place read over their own ([`PlaceGap::NotWire`]).
    pub not_wire_sides: BTreeSet<String>,
    /// The answers the blob keeps, at most [`MAX_PER_SERVICE`].
    pub kept: Vec<StoredWireCheck>,
    /// How many kept answers the cap left out.
    pub not_listed: u32,
    /// The answers matched to each side, by alias, for [`Self::stamp`].
    by_alias: BTreeMap<String, Vec<Matched>>,
    read: usize,
    matched_sides: usize,
}

/// What [`WirePlan::stamp`] did, counts only.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct StampCounts {
    pub matched: usize,
    pub not_wire_value: usize,
    pub wire_check_stale: usize,
    /// Marked-for-a-place sides a model place was adopted for over a usable
    /// own read (the cost of the place-over-own-read rule).
    pub place_over_own_read: usize,
}

impl WirePlan {
    /// True when the plan changes nothing a scan sends or writes.
    pub(crate) fn is_empty(&self) -> bool {
        self.not_wire_sides.is_empty() && self.kept.is_empty() && self.by_alias.is_empty()
    }

    /// Put the kept answers on the payload. A service with none writes no
    /// key, as a blob from before the field.
    pub(crate) fn attach(&self, payload: &mut CloudRepoData) {
        payload.wire_checks = (!self.kept.is_empty()).then(|| self.kept.clone());
        payload.wire_checks_not_listed = (self.not_listed > 0).then_some(self.not_listed);
    }

    /// Mark each manifest entry the answers decide, once its printed type is
    /// read. `held` is true on a pull request run and the edit-time re-check.
    ///
    /// For an entry E printing type T:
    /// 1. A code-fresh answer for T decides: `not_wire` marks it
    ///    `not_wire_value` with the answer's sentence; `wire` and `cannot_tell`
    ///    leave it judged.
    /// 2. Else, E read at a model place is judged (T is asked on the next
    ///    questions run).
    /// 3. Else, when a `not_wire` is kept for the side: on a held run, mark
    ///    `wire_check_stale`; on a writing run, mark it when any such answer is
    ///    code-stale, and judge E when all are code-fresh but about another
    ///    type (a scanner fix landed).
    /// 4. Else E is judged.
    pub(crate) fn stamp(&self, manifest: &mut [TypeManifestEntry], held: bool) -> StampCounts {
        let mut counts = StampCounts::default();
        if self.is_empty() {
            return counts;
        }
        for entry in manifest.iter_mut() {
            entry.wire_check = None;
            let Some(matched) = self.by_alias.get(&entry.type_alias) else {
                continue;
            };
            let Some(text) = entry
                .expanded_definition
                .as_deref()
                .filter(|text| !super::text_is_bare_top_type(text))
            else {
                continue;
            };
            let type_sha = sha256_hex(text);
            let for_type: Vec<&Matched> = matched
                .iter()
                .filter(|m| m.fresh && m.answer.type_sha256 == type_sha)
                .collect();
            if !for_type.is_empty() {
                counts.matched += 1;
                if let Some(not_wire) = for_type
                    .iter()
                    .find(|m| m.answer.verdict == WireVerdict::NotWire)
                {
                    counts.not_wire_value += 1;
                    entry.wire_check = Some(WireMark {
                        reason: WireMarkReason::NotWireValue,
                        detail: not_wire.answer.reason.clone(),
                    });
                }
                continue;
            }
            if entry.read_at_model_place() {
                if self.not_wire_sides.contains(&entry.type_alias) {
                    counts.place_over_own_read += 1;
                }
                continue;
            }
            let not_wire: Vec<&Matched> = matched
                .iter()
                .filter(|m| m.answer.verdict == WireVerdict::NotWire)
                .collect();
            if not_wire.is_empty() {
                continue;
            }
            if held || not_wire.iter().any(|m| !m.fresh) {
                counts.wire_check_stale += 1;
                entry.wire_check = Some(WireMark {
                    reason: WireMarkReason::WireCheckStale,
                    detail: None,
                });
            }
        }
        counts
    }

    /// One line for the run's record: counts only, no paths or names.
    pub(crate) fn summary_line(&self, stamped: &StampCounts) -> String {
        format!(
            "wire checks: {} answer(s) read, {} side(s) matched at plan time, {} at stamp time, \
             {} marked not_wire_value, {} marked wire_check_stale, {} place(s) adopted over a \
             usable own read, {} kept, {} past the cap",
            self.read,
            self.matched_sides,
            stamped.matched,
            stamped.not_wire_value,
            stamped.wire_check_stale,
            stamped.place_over_own_read,
            self.kept.len(),
            self.not_listed
        )
    }
}

impl PlacePlan {
    /// A side with a current `not_wire` answer takes a place over its own
    /// read: set the gap of each of those sides' place requests.
    pub(crate) fn mark_not_wire(&mut self, sides: &BTreeSet<String>) {
        for request in &mut self.requests {
            let Some(side) = request
                .alias
                .as_deref()
                .and_then(|alias| alias.strip_suffix(PLACE_SUFFIX))
            else {
                continue;
            };
            if sides.contains(side)
                && let Some(place) = request.place.as_mut()
            {
                place.gap = PlaceGap::NotWire;
            }
        }
    }
}

/// The hash of each same-repo wrapper body the call at `entry`'s line goes
/// into, in the wire queue's order (what the runner compares): the callees the question's packet shows (the wire queue
/// names them the same way). A call through a value the walk did not prove
/// is not one. Empty when the holder or its call line cannot be read.
fn callee_hashes(
    reader: &mut SideReader<'_>,
    definitions: &Definitions,
    entry: &TypeManifestEntry,
) -> Vec<String> {
    let file = reader.relative(&entry.file_path);
    let line = entry.line_number;
    let root = reader.root().to_string_lossy().to_string();
    let Some(holder) = holder_definition(definitions, &file, line, &root) else {
        return Vec::new();
    };
    let call_text: String = reader
        .lines(&file)
        .and_then(|lines| lines.get((line as usize).checked_sub(1)?).cloned())
        .unwrap_or_default();
    super::wire_queue::callees_of(definitions, holder, &call_text, line, reader.root())
        .into_iter()
        .map(|callee| callee.sha256)
        .collect()
}

/// What calls share a kind of answer: the operation, role and part, the file
/// and the call line's text.
fn group_key(side: &QueuedSide) -> String {
    format!(
        "{}|{:?}|{:?}|{}|{}",
        side.operation, side.role, side.part, side.anchor.file, side.anchor.quote
    )
}

/// What `answers` make of one service's manifest. `definitions` are the
/// service's functions, as the queue read them; `repo_root` is the root the
/// manifest's paths are under.
pub(crate) fn plan(
    answers: &[StoredWireCheck],
    manifest: &[TypeManifestEntry],
    definitions: &Definitions,
    repo_root: &Path,
) -> WirePlan {
    let mut out = WirePlan {
        read: answers.len(),
        ..WirePlan::default()
    };
    if answers.is_empty() {
        return out;
    }
    let mut alias_count: BTreeMap<&str, usize> = BTreeMap::new();
    for entry in manifest {
        *alias_count.entry(entry.type_alias.as_str()).or_default() += 1;
    }
    let mut reader = SideReader::new(repo_root);
    let mut kept: Vec<StoredWireCheck> = Vec::new();
    // Each group's current sides, in line order.
    let mut groups: BTreeMap<String, Vec<(u32, &str)>> = BTreeMap::new();
    for entry in manifest {
        if entry.role != ManifestRole::Consumer
            || alias_count[entry.type_alias.as_str()] > 1
            || entry.key.protocol() != crate::operation::Protocol::Http
        {
            continue;
        }
        if let Some(side) = reader.side_of(definitions, entry) {
            groups
                .entry(group_key(&side))
                .or_default()
                .push((side.anchor.line, entry.type_alias.as_str()));
        }
    }
    for sides in groups.values_mut() {
        sides.sort();
    }
    for entry in manifest {
        // An alias two entries share names no one side.
        if entry.role != ManifestRole::Consumer || alias_count[entry.type_alias.as_str()] > 1 {
            continue;
        }
        let Some(side) = reader.side_of(definitions, entry) else {
            continue;
        };
        // Wire answers are asked for HTTP sides only.
        if entry.key.protocol() != crate::operation::Protocol::Http {
            continue;
        }
        let group = group_key(&side);
        let in_group: Vec<&StoredWireCheck> = answers
            .iter()
            .filter(|a| group_key(&a.side) == group)
            .collect();
        let callees = if in_group.is_empty() {
            Vec::new()
        } else {
            callee_hashes(&mut reader, definitions, entry)
        };
        // The calls of one operation and part with the same text in one file
        // are paired with their stored answers by order, never by absolute
        // line: an edit above moves them all by the same distance.
        let mut matched: Vec<Matched> = if in_group.is_empty() {
            // The call's own text changed: an answer at the same anchor line
            // of the same operation, part and file is this side's, stale.
            answers
                .iter()
                .filter(|a| {
                    a.side.operation == side.operation
                        && a.side.role == side.role
                        && a.side.part == side.part
                        && a.side.anchor.file == side.anchor.file
                        && a.side.anchor.line == side.anchor.line
                })
                .map(|a| Matched {
                    answer: a.clone(),
                    fresh: false,
                })
                .collect()
        } else {
            let stored_calls: BTreeSet<(u32, &str)> = in_group
                .iter()
                .map(|a| (a.side.anchor.line, a.side.sha256.as_str()))
                .collect();
            let current = &groups[&group];
            let position = current
                .iter()
                .position(|(_, alias)| *alias == entry.type_alias.as_str());
            match position {
                Some(i) if stored_calls.len() == current.len() => {
                    let call = *stored_calls.iter().nth(i).expect("counts are equal");
                    in_group
                        .iter()
                        .filter(|a| (a.side.anchor.line, a.side.sha256.as_str()) == call)
                        .map(|a| Matched {
                            answer: (*a).clone(),
                            fresh: a.side.sha256 == side.sha256 && a.callees_sha256 == callees,
                        })
                        .collect()
                }
                // The counts differ, so no call is known from another: every
                // answer of the group is held, none is current.
                _ => in_group
                    .iter()
                    .map(|a| Matched {
                        answer: (*a).clone(),
                        fresh: false,
                    })
                    .collect(),
            }
        };
        if matched.is_empty() {
            continue;
        }
        // Code-stale answers are kept only when the side has none that
        // matches.
        if matched.iter().any(|m| m.fresh) {
            matched.retain(|m| m.fresh);
        }
        let mut seen: BTreeSet<String> = BTreeSet::new();
        matched.retain(|m| seen.insert(serde_json::to_string(&m.answer).unwrap_or_default()));
        matched.truncate(MAX_PER_SIDE);
        out.matched_sides += 1;
        if matched
            .iter()
            .any(|m| m.fresh && m.answer.verdict == WireVerdict::NotWire)
        {
            out.not_wire_sides.insert(entry.type_alias.clone());
        }
        for m in &matched {
            let mut keep = m.answer.clone();
            // Only a fresh match takes the current anchor: a stale answer
            // keeps the code hash it was asked about, so it stays stale
            // after one write and read.
            if m.fresh {
                keep.side = side.clone();
            }
            kept.push(keep);
        }
        out.by_alias.insert(entry.type_alias.clone(), matched);
    }
    out.not_listed = kept.len().saturating_sub(MAX_PER_SERVICE) as u32;
    kept.truncate(MAX_PER_SERVICE);
    out.kept = kept;
    debug!(
        "wire checks: {} answer(s) in, {} side(s) matched, {} with a current not_wire",
        answers.len(),
        out.matched_sides,
        out.not_wire_sides.len()
    );
    out
}

#[cfg(test)]
mod tests;
