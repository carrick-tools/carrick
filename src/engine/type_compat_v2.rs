//! v2 type-compat integration ("tsc as serializer / tsc as judge").
//!
//! Scan time: derive capture anchors from the SAME collected type requests
//! the v1 bundle path uses (byte-identical aliases; the alias contracts in
//! `file_orchestrator` are load-bearing and untouched), run `capture_v2`
//! through the sidecar's stdio seam, and store the resulting stub package on
//! `CloudRepoData` as the wire artifact.
//!
//! Check time: materialize every participating service's stub, build one
//! `CheckPairSpec` per matched (producer, consumer, type_kind) manifest pair
//! (porting the ts_check manifest-matcher semantics: method + route-aware
//! path match for HTTP, exact operation keys for socket/graphql/pubsub),
//! run `check_v2`, and map the four-bucket verdicts back onto pair outcomes
//! the analyzer joins to `CrossRepoMatch` edges by structured identity.
//! No verdict travels as a parsed human label anywhere on this path.

pub(crate) mod pair_judge;
pub(crate) mod pair_packet;
pub(crate) mod pair_queue;
pub(crate) mod type_places;
pub(crate) mod type_queue;

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};

use tracing::{debug, info, warn};

use super::repo_relative;
use crate::analyzer::PairCheckOutcome;
use crate::cloud_storage::{
    CAPTURE_ARTIFACT_VERSION, CaptureStubArtifact, CloudRepoData, ManifestRole, ManifestTypeKind,
    TypeManifestEntry,
};
use crate::operation::OperationKey;
use crate::services::TypeSidecar;
use crate::services::type_sidecar::{
    AnchorOrigin, CaptureAliasRecord, CaptureAnchor, CaptureBackfillRequest, CaptureV2Result,
    CheckPairEndpoint, CheckPairSpec, CheckStubInput, CheckV2Result, InferKind, InferRequestItem,
    ManifestEntry, OperationProgress, ProbeProtocol, ProbeTypeKind, ProcessEnd, RetypeItem,
    RetypeOutcome, RetypeVerdict, SidecarError, SymbolRequest, VerdictBucket, VerdictSide,
};

// ===========================================================================
// Scan time: capture
// ===========================================================================

/// One shared notion of a "disqualifying top type" in printed TypeScript
/// type text (adversarial-review finding 2, aligned with the capture
/// self-check's deep walk): `any` or `unknown` appearing as a TYPE token at
/// ANY position — the whole text, an element (`any[]`), a type argument
/// (`Promise<any>`, `Record<string, any>`), a member
/// (`{ metadata: any }`), or an index signature (`{ [k: string]: any }`).
/// Such text must never anchor a literal capture or count as a resolved
/// shape: `any` is bidirectionally assignable, so an arbitrary counterparty
/// shape would read compatible, and `unknown` is the scrubbers' failed-
/// inference placeholder.
///
/// String-literal types are stripped first (`{ kind: "any" }` is fine) and
/// property-NAME positions are excluded (`{ any: string }`, `{ any?: T }`).
/// The error direction is deliberate: a false positive only demotes toward
/// unverifiable; a false negative is a false-compatible.
pub(crate) fn contains_disqualifying_top_type(text: &str) -> bool {
    let scrubbed = strip_string_literal_contents(text);
    ["any", "unknown"]
        .into_iter()
        .any(|keyword| scrubbed_text_uses_keyword_as_type(&scrubbed, keyword))
}

/// Whether `text` writes `any` as a type, in the same sense as
/// [`contains_disqualifying_top_type`] (carrick#3995).
pub(crate) fn text_uses_any_as_type(text: &str) -> bool {
    scrubbed_text_uses_keyword_as_type(&strip_string_literal_contents(text), "any")
}

/// [`contains_disqualifying_top_type`] for one of the two keywords, over text
/// whose string literals are already emptied.
fn scrubbed_text_uses_keyword_as_type(scrubbed: &str, keyword: &str) -> bool {
    count_keyword_as_type(scrubbed, keyword) > 0
}

/// How many times `keyword` is written as a TYPE token in text whose string
/// literals are already emptied (see [`contains_disqualifying_top_type`] for
/// what counts).
fn count_keyword_as_type(scrubbed: &str, keyword: &str) -> usize {
    let bytes = scrubbed.as_bytes();
    let is_ident = |b: u8| b.is_ascii_alphanumeric() || b == b'_' || b == b'$';
    let mut search_from = 0;
    let mut count = 0;
    while let Some(pos) = scrubbed[search_from..].find(keyword) {
        let begin = search_from + pos;
        let end = begin + keyword.len();
        search_from = begin + 1;
        // Identifier boundaries (`company`, `unknownField`, `Anything`).
        if begin > 0 && is_ident(bytes[begin - 1]) {
            continue;
        }
        if end < bytes.len() && is_ident(bytes[end]) {
            continue;
        }
        // Property-name position: printers emit `name: T` / `name?: T`
        // with the colon immediately after the name.
        let rest = &bytes[end..];
        let rest = if rest.first() == Some(&b'?') {
            &rest[1..]
        } else {
            rest
        };
        if rest.first() == Some(&b':') {
            continue;
        }
        count += 1;
    }
    count
}

/// The package a DefinitelyTyped name types (`@types/hapi__hapi` ->
/// `@hapi/hapi`); any other name is itself. The library store's
/// `type_packages` widen this past the convention
/// ([`crate::library_claims::runtime_packages_of`]).
pub(crate) fn types_package_runtime_name(package: &str) -> String {
    let Some(rest) = package.strip_prefix("@types/") else {
        return package.to_string();
    };
    match rest.split_once("__") {
        Some((scope, name)) => format!("@{scope}/{name}"),
        None => rest.to_string(),
    }
}

/// Replace the CONTENTS of string-literal types with nothing, keeping the
/// quotes, so `{ kind: "any" }` cannot false-positive the token scan.
fn strip_string_literal_contents(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        out.push(c);
        if c == '\'' || c == '"' || c == '`' {
            let quote = c;
            let mut escaped = false;
            for inner in chars.by_ref() {
                if escaped {
                    escaped = false;
                    continue;
                }
                if inner == '\\' {
                    escaped = true;
                } else if inner == quote {
                    out.push(quote);
                    break;
                }
            }
        }
    }
    out
}

/// A v1 inferred type text is usable as a literal anchor when it carries an
/// actual shape: not the unknown/any placeholders the scrubbers leave, and
/// not container-decayed text (`any[]`, `Promise<any>`, `Record<string,
/// any>`, `{ metadata: any }`) — a rejected text falls back to the
/// locator-based infer anchor, whose result the capture self-check owns.
fn usable_inferred_text(text: &str) -> Option<&str> {
    let trimmed = text.trim().trim_end_matches(';').trim();
    if trimmed.is_empty() || contains_disqualifying_top_type(trimmed) {
        None
    } else {
        Some(trimmed)
    }
}

/// The capture alias that carries a response alias's UNWIDENED reading
/// (carrick#1516): the handler's return with no literal widened, captured
/// beside the published type so the definitions pass can expand it the same
/// way. Never a manifest alias of its own.
pub(crate) fn unwidened_alias(alias: &str) -> String {
    format!("{alias}_Unwidened")
}

/// The capture alias that carries one case of a response alias's modes
/// (carrick#2054): the union the handler sends when the incoming message's
/// field `read` holds `value`, or any value no other case names (`None`).
/// Captured beside the published type like [`unwidened_alias`], and never a
/// manifest alias of its own.
pub(crate) fn mode_alias(
    alias: &str,
    read: &crate::services::type_sidecar::MessageRead,
    value: Option<&str>,
) -> String {
    match value {
        Some(value) => format!(
            "{alias}_Mode{:016x}",
            crate::type_manifest::fnv1a_hash(&format!(
                "{}|{}|{}",
                read.location.as_str(),
                read.field,
                value
            ))
        ),
        None => format!("{alias}_ModeOther"),
    }
}

/// The response modes of each alias, taken from the same inference that
/// supplies its published text (the first usable one, as
/// [`derive_capture_anchors`] takes it), with each case's capture alias and
/// text (carrick#2054). A case whose text is unusable is left out, and a
/// union with modes but no usable case keeps its `reads`.
/// carrick#2100: the aliases whose published inference (the first with a
/// usable text, as [`derive_capture_anchors`] picks it) was owed an unwidened
/// reading the sidecar ran out of time to make.
pub(crate) fn unwidened_out_of_budget_aliases(
    inferred: &[crate::services::type_sidecar::InferredType],
) -> HashSet<&str> {
    let mut first: HashSet<&str> = HashSet::new();
    inferred
        .iter()
        .filter(|inf| {
            usable_inferred_text(&inf.type_string).is_some() && first.insert(inf.alias.as_str())
        })
        .filter(|inf| inf.unwidened_out_of_budget)
        .map(|inf| inf.alias.as_str())
        .collect()
}

pub(crate) fn inferred_response_modes(
    inferred: &[crate::services::type_sidecar::InferredType],
) -> HashMap<&str, (crate::cloud_storage::ResponseModes, Vec<&str>)> {
    let mut first: HashSet<&str> = HashSet::new();
    let mut modes = HashMap::new();
    for inf in inferred {
        if usable_inferred_text(&inf.type_string).is_none() || !first.insert(inf.alias.as_str()) {
            continue;
        }
        let Some(read_modes) = inf.response_modes.as_ref() else {
            continue;
        };
        if read_modes.reads.is_empty() {
            continue;
        }
        let placed = match read_modes.reads.as_slice() {
            [read] if read.location.is_placed() => Some(read),
            _ => None,
        };
        let mut cases = Vec::new();
        let mut texts = Vec::new();
        for case in placed.map_or(&[][..], |_| read_modes.cases.as_slice()) {
            let (Some(read), Some(text)) = (placed, usable_inferred_text(&case.type_string)) else {
                continue;
            };
            cases.push(crate::cloud_storage::ResponseModeCase {
                value: case.value.clone(),
                alias: mode_alias(&inf.alias, read, case.value.as_deref()),
                expanded: None,
            });
            texts.push(text);
        }
        modes.insert(
            inf.alias.as_str(),
            (
                crate::cloud_storage::ResponseModes {
                    reads: read_modes.reads.clone(),
                    cases,
                },
                texts,
            ),
        );
    }
    modes
}

/// True when an inference for an alias READ NO SHAPE: tsc resolved the use
/// site to a bare `any`/`unknown` and peeled no array level off it. This is
/// not "the type is scalar"; it is "the compiler could not see the type at
/// all", the routine CI shape whenever a payload flowed through an unresolved
/// third-party import on a bare checkout (#349), and the shape of a body the
/// source itself reads untyped and casts later (carrick#1967).
///
/// Deliberately narrower than [`contains_disqualifying_top_type`]: a partially
/// decayed shape (`{ ok: boolean; count: any }`) still witnesses the use
/// site's array-ness, so it is NOT this and must not demote anything. Only the
/// bare top types mean the inference saw nothing.
///
/// A symbol the answer names beside the bare top type is not part of the
/// question. Whether that symbol witnesses an anchor is asked of the anchor's
/// own symbol, by [`Sightings::none_of`].
///
/// An array level counts only beside an element symbol. A `call_result`
/// reports the depth of the call's result even where its text is a decayed
/// read of something after it, and a depth with no element named says nothing
/// of the symbol this is asked about (carrick#1967).
pub(crate) fn inference_read_no_shape(inf: &crate::services::type_sidecar::InferredType) -> bool {
    let peeled_a_named_list = inf.primary_type_symbol.is_some() && inf.array_depth.is_some();
    !peeled_a_named_list && text_is_bare_top_type(&inf.type_string)
}

/// What the deterministic inferences saw at each alias, asked of one model
/// symbol at a time (carrick#1967).
///
/// A model symbol is the bare element by schema contract (`Order[]` ->
/// `Order`), so it is published, as an anchor or as the text a backfill
/// re-anchors with, only at an array depth a deterministic reader witnessed:
/// the inference for the same alias naming the same symbol, the body's stated
/// type, or a depth the caller knows (a schema's list marker).
struct Sightings<'a> {
    by_alias: HashMap<&'a str, Vec<&'a crate::services::type_sidecar::InferredType>>,
}

impl<'a> Sightings<'a> {
    fn of(inferred: &'a [crate::services::type_sidecar::InferredType]) -> Self {
        let mut by_alias: HashMap<&str, Vec<&crate::services::type_sidecar::InferredType>> =
            HashMap::new();
        for inf in inferred {
            by_alias.entry(inf.alias.as_str()).or_default().push(inf);
        }
        Self { by_alias }
    }

    /// True when inferences ran for `alias` and none of them saw `symbol`:
    /// each read a bare top type, and none names the symbol itself. A single
    /// sighted inference clears it, because the depth join
    /// (`apply_inferred_array_depth`) is first-anchor-carrying-wins.
    ///
    /// The symbol an answer names beside a bare top type is a sighting only
    /// when it IS the anchor's symbol (an alias declared `any`). Any other
    /// one is not: where the source reads a body untyped, the answer names
    /// the transport's response object, which says nothing of the body. An
    /// alias no inference ran for is not this either; nothing looked.
    fn none_of(&self, alias: &str, symbol: &str) -> bool {
        self.by_alias.get(alias).is_some_and(|answers| {
            answers.iter().all(|inf| {
                inference_read_no_shape(inf) && inf.primary_type_symbol.as_deref() != Some(symbol)
            })
        })
    }
}

/// True when a printed type text carries no shape whatever: it IS a top type,
/// rather than a shape with one somewhere inside it. `{ ok: boolean; count:
/// any }` still describes a payload and is not this; `any` describes nothing.
///
/// Deliberately narrower than [`contains_disqualifying_top_type`], which is the
/// compat question ("could this read compatible against anything?"). This is
/// the publication question ("is there anything here to show a reader?").
pub(crate) fn text_is_bare_top_type(text: &str) -> bool {
    matches!(text.trim().trim_end_matches(';').trim(), "any" | "unknown")
}

/// How many findings the capture's deep walk lists per alias before it stops
/// listing (`MAX_DEEP_FINDINGS` in `src/sidecar/src/capture/deep-walk.ts`).
/// A record holding this many may have more positions it never named, so it
/// cannot show that every top type in its type is accounted for.
pub(crate) const CAPTURE_FINDINGS_CAP: usize = 32;

/// True when every top type in a capture answer is a member the SOURCE
/// declares `unknown` or `any` (carrick#1752, carrick#2591): the answer is a typed contract with open
/// fields, not a type no layer could see.
///
/// [`contains_disqualifying_top_type`] cannot ask this. It reads text, and in
/// text a member the author typed `unknown` and one the pipeline wrote
/// `unknown` for an import that did not resolve (carrick#1377, carrick#1397)
/// are the same word. The capture's record tells them apart: its deep walk
/// names every position a top type sits at, with a cause. So the answer
/// qualifies only when all of these hold:
///
///  - the text writes exactly as many `any` tokens as the findings name as
///    `any` (carrick#2591). `any` is bidirectionally assignable and the walk
///    does not read parameter positions, so the text is the one place a
///    parameter `any` shows: it adds a token no finding accounts for. A
///    finding that names an `any` the text does not print disagrees with the
///    answer it describes, so it vouches for nothing;
///  - the record names at least one finding and fewer than the walk lists
///    before it stops ([`CAPTURE_FINDINGS_CAP`]), so every position the text
///    holds is accounted for. A root that is itself a top type has no members
///    to walk, so it names none;
///  - every finding, the record's and any other layer's on the entry, is an
///    `unknown` or `any` the capture attributes to the declaration
///    (`declared`), at a
///    position under a named member. `unknown[]` or `Record<string, unknown>`
///    at the root has no named member, and says nothing about the payload.
///
/// This decides the entry's state only. The compatibility check reads the same
/// record and judges an open `any` member as the sidecar's `onlyDeclaredOpenAny`
/// states: never a mismatch, the closed members judged as for a typed pair.
pub(crate) fn top_types_are_declared_open_members(
    expanded: &str,
    record: &CaptureAliasRecord,
    published: &[crate::services::type_sidecar::TypeProvenance],
) -> bool {
    let findings = || record.any_provenance.iter().chain(published);
    let named_any = record
        .any_provenance
        .iter()
        .filter(|finding| finding.kind == "any")
        .count();
    count_keyword_as_type(&strip_string_literal_contents(expanded), "any") == named_any
        && !record.any_provenance.is_empty()
        && record.any_provenance.len() < CAPTURE_FINDINGS_CAP
        && findings().all(is_declared_open_member)
}

/// An `unknown` or `any` the declaration states, under a named member.
fn is_declared_open_member(finding: &crate::services::type_sidecar::TypeProvenance) -> bool {
    // A callable's return is no data member: an `any` there stays refused
    // (carrick#2591), as the sidecar's `onlyDeclaredOpenAny` has it.
    let kind_is_open =
        finding.kind == "unknown" || (finding.kind == "any" && !finding.path.contains("()"));
    kind_is_open && finding.reason == "declared" && path_names_a_member(&finding.path)
}

/// True when a deep-walk path passes through a named member. The walk writes
/// a member as its name (`a`, `a.b`), an element or type argument as `<n>`, an
/// index signature as `[index]` and a callable return as `()`; a path made of
/// the last three alone sits at the root of the type or inside a container,
/// never in a field.
fn path_names_a_member(path: &str) -> bool {
    let rest = path.replace("[index]", "").replace("()", "");
    let mut in_argument = false;
    rest.chars().any(|c| match c {
        '<' => {
            in_argument = true;
            false
        }
        '>' => {
            in_argument = false;
            false
        }
        '.' => false,
        _ => !in_argument,
    })
}

/// The one list of type reasons (carrick#4231): every word a top-type finding
/// can carry, its reader sentence, and when a root `unknown` with it means the
/// inferrer DECIDED the payload has no contract rather than failed to see one.
/// The sidecar's engine reads the same file; each word's meaning is documented
/// beside `TypeProvenanceReason` in `src/sidecar/src/capture/api.ts`.
const TYPE_REASONS: &str = include_str!("../sidecar/src/capture/type-reasons.json");

/// When a word is a decision: at every site, only at a consumer call's result,
/// or never.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
enum ReasonDecided {
    Always,
    AtCallResult,
    Never,
}

/// One word's row: when it is a decision, and the sentence a reader is told.
#[derive(Debug, serde::Deserialize)]
struct TypeReason {
    decided: ReasonDecided,
    sentence: String,
}

/// The list, parsed once. The file is embedded at build time, so a parse
/// failure is a broken build, never an empty table that would make every
/// decided abstain undecided.
fn type_reasons() -> &'static BTreeMap<String, TypeReason> {
    static TABLE: std::sync::OnceLock<BTreeMap<String, TypeReason>> = std::sync::OnceLock::new();
    TABLE.get_or_init(|| {
        serde_json::from_str(TYPE_REASONS)
            .expect("src/sidecar/src/capture/type-reasons.json parses")
    })
}

/// The reader sentence of a word of the list. A word the list does not hold
/// is a broken build, caught by the test that every stated word is listed.
pub(crate) fn reason_sentence(word: &str) -> &'static str {
    type_reasons()
        .get(word)
        .map_or("", |reason| reason.sentence.as_str())
}

/// True when a root finding with `reason` on an inference of `kind` is a
/// decision. A word the list does not hold is not one.
fn reason_decided(reason: &str, kind: &InferKind) -> bool {
    match type_reasons().get(reason).map(|r| r.decided) {
        Some(ReasonDecided::Always) => true,
        Some(ReasonDecided::AtCallResult) => *kind == InferKind::CallResult,
        Some(ReasonDecided::Never) | None => false,
    }
}

/// True when an inference answered a bare top type because the inferrer read
/// the use site and decided nothing there is a contract.
///
/// That answer is final. The capture's own infer anchor re-runs the raw
/// locator without the inferrer's kind awareness, so for a redirect-only route
/// it would read the redirect location back in and publish `string` as the
/// body, which is the exact answer the inferrer just declined to give.
///
/// The list marks `machinery_envelope` decided only at a call result: what the
/// call's result carrier holds is transport the service's wrapper rules verify
/// and read no payload out of, such as a request library's own response object
/// (carrick#1841). The capture's re-run would publish the carrier. A handler
/// return with that reason states that some of its union branches were unread
/// (carrick#166), and keeps the capture's own read as its recovery.
pub(crate) fn inference_decided_no_contract(
    inf: &crate::services::type_sidecar::InferredType,
) -> bool {
    text_is_bare_top_type(&inf.type_string)
        && inf
            .any_provenance
            .iter()
            .any(|p| p.path.is_empty() && reason_decided(&p.reason, &inf.infer_kind))
}

/// True when the reads of one alias decided the site states no type
/// (carrick#4306, carrick#4289): some read abstained with a decided reason at
/// the type's root (`inference_decided_no_contract`) and no read of the alias
/// saw a shape (`inference_read_no_shape`). The one answer both the anchor
/// arbitration (`demote_witnessed_borrowed_anchors`) and the manifest join
/// (`enrich_manifest_with_type_resolution`) read.
pub(crate) fn alias_reads_decided_no_type(
    reads: &[&crate::services::type_sidecar::InferredType],
) -> bool {
    reads.iter().any(|inf| inference_decided_no_contract(inf))
        && reads.iter().all(|inf| inference_read_no_shape(inf))
}

/// Derive one capture anchor per alias from the collected v1 type requests.
///
/// Precedence mirrors the v1 bundle: an explicit symbol request wins over an
/// infer request for the same alias, which wins over an inline literal. The
/// alias strings are consumed as-is — this function never re-derives or
/// rewrites an alias, so the manifest join keys stay byte-identical.
///
/// For an infer-request alias, the v1 inference RESULT (when it produced a
/// real shape) rides a literal anchor at the structural_fallback tier: the
/// v1 inferrer is kind-aware (payload args, params, wrapper unwrapping via
/// the extraction config), which the capture-native locator is not yet — a
/// raw locator re-run resolves the wrong node for exactly those cases
/// (e.g. a `bus.emit(...)` boolean instead of its payload). The tier keeps
/// the legacy-text dependence measured and ratchetable; the locator-based
/// infer anchor remains the path for aliases v1 inference could not resolve.
///
/// `anchor_origin` mapping is pragmatic for WP3: symbol/literal anchors are
/// LLM-sourced (`llm-symbol`), infer-derived anchors are locator-driven
/// (`deterministic-infer`). Refining backfill attribution is follow-up work.
/// `manifest_aliases` is every alias the service's `type_manifest` declares —
/// the exact set the check phase will later import from this service's
/// surface. The manifest is derived from the mount graph (one alias per
/// operation x role x kind) while the anchors above are derived from the
/// collected type REQUESTS, and nothing reconciled the two: an operation
/// extraction could not type got a manifest alias, no anchor, no surface
/// export, and its pairs read *"the surface export is missing or renamed"* —
/// false, and it sends a reader hunting for a rename that does not exist
/// (carrick-cloud#1184). Every unrequested alias therefore ships as an
/// `unknown` placeholder, so the surface carries what the probe imports and
/// the check's IsUnknown gate states the truth: the type is unknown.
pub(crate) fn derive_capture_anchors(
    explicit: &[SymbolRequest],
    infer: &[InferRequestItem],
    inline_aliases: &[(String, String)],
    inferred: &[crate::services::type_sidecar::InferredType],
    manifest_aliases: &[String],
    repo_root: &str,
) -> Vec<CaptureAnchor> {
    let mut seen: HashSet<String> = HashSet::new();
    let mut anchors: Vec<CaptureAnchor> = Vec::new();

    // First usable inferred text per alias (mirrors the enrich join's
    // first-wins `or_insert`), and the unwidened reading of that same
    // inference when it has one (carrick#1516).
    let mut inferred_text: HashMap<&str, &str> = HashMap::new();
    let mut unwidened_text: HashMap<&str, &str> = HashMap::new();
    // carrick#1836: what that inference's bare names meant, for both texts.
    let mut printed_names: HashMap<&str, &[crate::services::type_sidecar::PrintedName]> =
        HashMap::new();
    // carrick#1842: the aliases whose published text is a body read as raw
    // text, marked by the same inference that supplied the text.
    let mut raw_text: HashSet<&str> = HashSet::new();
    // carrick#2814: the aliases whose handler works with no body sent, marked
    // by the same inference that supplied the text.
    let mut absent_body: HashSet<&str> = HashSet::new();
    for inf in inferred {
        if let Some(text) = usable_inferred_text(&inf.type_string) {
            if inferred_text.contains_key(inf.alias.as_str()) {
                continue;
            }
            inferred_text.insert(inf.alias.as_str(), text);
            printed_names.insert(inf.alias.as_str(), &inf.printed_names);
            if inf.raw_text_read {
                raw_text.insert(inf.alias.as_str());
            }
            if inf.absent_body_tolerated {
                absent_body.insert(inf.alias.as_str());
            }
            if let Some(unwidened) = inf
                .unwidened_type_string
                .as_deref()
                .and_then(usable_inferred_text)
                .filter(|unwidened| *unwidened != text)
            {
                unwidened_text.insert(inf.alias.as_str(), unwidened);
            }
        }
    }
    let modes = inferred_response_modes(inferred);
    // carrick#2054: each case of an alias's modes, captured once, beside
    // whichever anchor publishes the alias.
    let mut moded: HashSet<&str> = HashSet::new();
    let mut mode_anchors = |alias: &str, request: &InferRequestItem| -> Vec<CaptureAnchor> {
        let Some((alias, (found, texts))) = modes.get_key_value(alias) else {
            return Vec::new();
        };
        if !moded.insert(*alias) {
            return Vec::new();
        }
        let names = printed_names
            .get(alias)
            .map_or_else(Vec::new, |names| names.to_vec());
        let mut anchors: Vec<CaptureAnchor> = found
            .cases
            .iter()
            .zip(texts)
            .map(|(case, text)| CaptureAnchor::Literal {
                alias: case.alias.clone(),
                type_text: (*text).to_string(),
                anchor_origin: AnchorOrigin::DeterministicInfer,
                source_file: Some(repo_relative(&request.file_path, repo_root)),
                printed_names: names.clone(),
                raw_text_read: false,
                absent_body_tolerated: false,
                unread_cause: None,
            })
            .collect();
        anchors.sort_by(|a, b| a.alias().cmp(b.alias()));
        anchors
    };
    let sightings = Sightings::of(inferred);
    let decided: HashSet<&str> = inferred
        .iter()
        .filter(|inf| inference_decided_no_contract(inf))
        .map(|inf| inf.alias.as_str())
        .collect();

    for request in explicit {
        let Some(alias) = request.alias.as_deref() else {
            // No alias means no manifest entry to join; nothing to capture.
            continue;
        };
        // An LLM symbol anchor is a BARE element identifier by schema contract
        // (`Order[]` -> `Order`), so the use-site's array-ness rides only on
        // `array_depth`, which `apply_inferred_array_depth` copies from the
        // deterministic inference for the same alias. When that inference came
        // back with no shape and no sight of this symbol there is no depth to
        // copy — and no way to tell "the type is scalar" from "nothing was
        // seen" (carrick#1967 for the answer that names the transport's
        // response object beside a bare top type). Capturing the bare symbol anyway
        // publishes a CONFIDENT contract whose array-ness was guessed, which is
        // how a correct `Order[]` producer renders as `Order` and reads
        // incompatible against a correct `Order[]` consumer.
        //
        // Fail closed: emit no symbol anchor and leave the alias to its own
        // infer anchor below, which captures the decayed use site (`any`),
        // self-checks `decayed_internal`, and routes through the check's
        // IsAny gate to unverifiable. A depth the caller already knows (the
        // GraphQL SDL list marker, or a depth the join did land) is evidence
        // in its own right and keeps the anchor.
        if request.array_depth.is_none() && sightings.none_of(alias, &request.symbol_name) {
            debug!(
                "v2 capture: alias {} has an explicit '{}' anchor but its inference \
                 resolved to a bare top type; skipping the symbol anchor so the \
                 array-ness is not guessed (pair verdicts unverifiable)",
                alias, request.symbol_name
            );
            continue;
        }
        // A symbol whose declaring file is not on disk cannot be bundled: a
        // framework-sourced hint (`Response`) reaches here with a path that
        // names no file, and the capture would fail the whole alias on it.
        // Leave the alias to its own infer anchor below.
        let declaring = Path::new(&request.source_file);
        let declaring = if declaring.is_relative() {
            Path::new(repo_root).join(declaring)
        } else {
            declaring.to_path_buf()
        };
        if !declaring.exists() {
            debug!(
                "v2 capture: alias {} has an explicit '{}' anchor in {} which does not \
                 exist; skipping the symbol anchor",
                alias, request.symbol_name, request.source_file
            );
            continue;
        }
        if !seen.insert(alias.to_string()) {
            continue;
        }
        anchors.push(CaptureAnchor::Symbol {
            alias: alias.to_string(),
            symbol_name: request.symbol_name.clone(),
            source_file: repo_relative(&request.source_file, repo_root),
            anchor_origin: AnchorOrigin::LlmSymbol,
            array_depth: request.array_depth.filter(|d| *d > 0),
            consumer_response: request.consumer_response,
            absent_body_tolerated: absent_body.contains(alias),
        });
    }

    for request in infer {
        let Some(alias) = request.alias.as_deref() else {
            continue;
        };
        if !seen.insert(alias.to_string()) {
            // A symbol anchor publishes the alias; its modes are still what
            // the handler sends for each value.
            anchors.extend(mode_anchors(alias, request));
            continue;
        }
        // The call's result label went unanswered when the compiler engine
        // died (carrick#4154): the type read without it is the library's
        // envelope, not the body, so the alias is published unread.
        if request.result_unanswered {
            anchors.push(CaptureAnchor::Literal {
                alias: alias.to_string(),
                type_text: "unknown".to_string(),
                anchor_origin: AnchorOrigin::DeterministicInfer,
                source_file: None,
                printed_names: Vec::new(),
                raw_text_read: false,
                absent_body_tolerated: false,
                unread_cause: Some("site_unreadable"),
            });
            continue;
        }
        // Kind-aware v1 inference result wins over a raw locator re-run.
        if let Some(text) = inferred_text.get(alias) {
            let names = printed_names
                .get(alias)
                .map_or_else(Vec::new, |names| names.to_vec());
            let unwidened = unwidened_text
                .get(alias)
                .map(|unwidened| CaptureAnchor::Literal {
                    alias: unwidened_alias(alias),
                    type_text: (*unwidened).to_string(),
                    anchor_origin: AnchorOrigin::DeterministicInfer,
                    source_file: Some(repo_relative(&request.file_path, repo_root)),
                    printed_names: names.clone(),
                    raw_text_read: false,
                    absent_body_tolerated: false,
                    unread_cause: None,
                });
            anchors.push(CaptureAnchor::Literal {
                alias: alias.to_string(),
                type_text: (*text).to_string(),
                anchor_origin: AnchorOrigin::DeterministicInfer,
                source_file: Some(repo_relative(&request.file_path, repo_root)),
                printed_names: names,
                raw_text_read: raw_text.contains(alias),
                absent_body_tolerated: absent_body.contains(alias),
                unread_cause: None,
            });
            anchors.extend(unwidened);
            anchors.extend(mode_anchors(alias, request));
            continue;
        }
        // The inferrer decided there is no contract here; a raw locator re-run
        // must not overrule it (`inference_decided_no_contract`).
        if decided.contains(alias) {
            anchors.push(CaptureAnchor::Literal {
                alias: alias.to_string(),
                type_text: "unknown".to_string(),
                anchor_origin: AnchorOrigin::DeterministicInfer,
                // `unknown` names nothing, so no file needs to join the program.
                source_file: None,
                printed_names: Vec::new(),
                raw_text_read: false,
                absent_body_tolerated: false,
                unread_cause: None,
            });
            continue;
        }
        // A `request_config` question asks whether an options literal writes
        // a body key; its answer is the decided abstain or null, and never a
        // type. A null answer must not fall to an infer anchor at the
        // literal: the capture would publish the options object's own type as
        // the request body (carrick#2674 P3-1a). It takes the placeholder an
        // unrequested alias takes.
        if request.infer_kind == InferKind::RequestConfig {
            anchors.push(CaptureAnchor::Literal {
                alias: alias.to_string(),
                type_text: "unknown".to_string(),
                anchor_origin: AnchorOrigin::ManifestPlaceholder,
                source_file: None,
                printed_names: Vec::new(),
                raw_text_read: false,
                absent_body_tolerated: false,
                unread_cause: None,
            });
            continue;
        }
        // A line-only body request has no payload for the capture to re-read:
        // the first expression on a registration line is the registration
        // call, and its own result (a route chain, `void`) would be served as
        // the reply (carrick#2727). It takes the placeholder, as a decided
        // abstain does. A `FunctionReturn` with no span, text or param is the
        // same (a declaration line or registration call names no response),
        // and so is a `ResponseBody` with no text and no param whether or not
        // it carries a span: a span at a registration call re-reads the call
        // or the installed framework's instance type (carrick#4079). A
        // `FunctionReturn` with a span (a GraphQL resolver) keeps its anchor.
        // A `RequestBody` asked by span at the registration call is the
        // request side of the same case (carrick#4204): unanswered there, the
        // capture would publish the call's own type (the server's app). Its
        // builder marks it, since a consumer's body argument is asked by span
        // with no text too and keeps its anchor. A decided `no_request_body`
        // took the branch above and keeps its reason.
        let no_text_no_param = request.expression_text.is_none() && request.param_name.is_none();
        let no_span = request.span_start.is_none() && request.span_end.is_none();
        let names_no_payload = match request.infer_kind {
            InferKind::RequestBody => no_text_no_param && (no_span || request.at_registration),
            InferKind::FunctionReturn => no_span && no_text_no_param,
            InferKind::ResponseBody => no_text_no_param,
            _ => false,
        };
        if names_no_payload {
            anchors.push(CaptureAnchor::Literal {
                alias: alias.to_string(),
                type_text: "unknown".to_string(),
                anchor_origin: AnchorOrigin::DeterministicInfer,
                source_file: None,
                printed_names: Vec::new(),
                raw_text_read: false,
                absent_body_tolerated: false,
                unread_cause: Some("not_located"),
            });
            continue;
        }
        // The capture locator prefers span, then expression text (from its
        // line), then first expression on the line — same precedence as the
        // v1 inferrer's locator inputs.
        let line_number = request
            .expression_line
            .filter(|l| *l > 0)
            .or(Some(request.line_number))
            .filter(|l| *l > 0);
        // #498: a `function_param` request names what a HANDLER RECEIVES, and
        // that is the whole locator a subscriber carries (its collector sends
        // no expression text on purpose). Dropping it here left the capture
        // with a bare line, whose locator resolves the enclosing registration
        // CALL — so every subscriber alias captured that call's return type
        // (`void`, a subscription handle) as its payload contract, self-checked
        // clean, and read incompatible against every correctly-typed publisher.
        // Gated on the kind: an expression-kind request must never carry one.
        let param_name = match request.infer_kind {
            InferKind::FunctionParam => request.param_name.clone(),
            _ => None,
        };
        anchors.push(CaptureAnchor::Infer {
            alias: alias.to_string(),
            source_file: repo_relative(&request.file_path, repo_root),
            anchor_origin: AnchorOrigin::DeterministicInfer,
            span_start: request.span_start,
            span_end: request.span_end,
            line_number,
            expression_text: request.expression_text.clone(),
            param_name,
            result: request.result.clone(),
            infer_kind: Some(request.infer_kind.clone()),
            handler_lines: request.handler_lines,
        });
    }

    for (alias, type_text) in inline_aliases {
        if type_text.trim().is_empty() || !seen.insert(alias.clone()) {
            continue;
        }
        anchors.push(CaptureAnchor::Literal {
            alias: alias.clone(),
            type_text: type_text.clone(),
            anchor_origin: AnchorOrigin::LlmSymbol,
            source_file: None,
            printed_names: Vec::new(),
            raw_text_read: false,
            absent_body_tolerated: false,
            unread_cause: None,
        });
    }

    // Manifest aliases no request reached. Sorted so a stub's surface order is
    // a function of the manifest, not of hash iteration.
    let mut placeholders: Vec<&str> = manifest_aliases
        .iter()
        .map(String::as_str)
        .filter(|alias| !seen.contains(*alias))
        .collect();
    placeholders.sort_unstable();
    placeholders.dedup();
    for alias in placeholders {
        anchors.push(CaptureAnchor::Literal {
            alias: alias.to_string(),
            type_text: "unknown".to_string(),
            anchor_origin: AnchorOrigin::ManifestPlaceholder,
            // `unknown` names nothing, so no file needs to join the program.
            source_file: None,
            printed_names: Vec::new(),
            raw_text_read: false,
            absent_body_tolerated: false,
            unread_cause: Some("not_located"),
        });
    }

    anchors
}

/// A consumer alias whose generated document module is not on the scanned
/// tree is read from what stands in for it. The placeholder
/// [`derive_capture_anchors`] wrote for it becomes the literal the scanner
/// printed from the served schema and the document's selection
/// (`graphql-schema`, carrick#5500), or, when none was printed, states
/// `unresolved_import` where it stated `not_located`. An alias any other
/// anchor answers has no placeholder and is untouched, and so is every alias
/// outside `absent`.
pub(crate) fn state_absent_document_modules(
    anchors: &mut [CaptureAnchor],
    absent: &std::collections::BTreeMap<String, super::AbsentModuleType>,
) {
    for anchor in anchors {
        if let CaptureAnchor::Literal {
            alias,
            type_text,
            anchor_origin: origin @ AnchorOrigin::ManifestPlaceholder,
            unread_cause,
            ..
        } = anchor
            && let Some(read) = absent.get(alias.as_str())
        {
            match &read.schema_text {
                Some(text) => {
                    *type_text = text.clone();
                    *origin = AnchorOrigin::GraphqlSchema;
                    *unread_cause = None;
                }
                None => *unread_cause = Some("unresolved_import"),
            }
        }
    }
}

/// Why a service's capture produced no stub (carrick#1921). The caller writes
/// it on the service, so the index says what happened without anyone probing
/// the sidecar afterwards.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum CaptureFailure {
    /// The sidecar gave no answer and reported no progress inside the
    /// operation deadline. It was killed and replaced (carrick#1914). Not
    /// retried: the same request would wait the same deadline out.
    TimedOut,
    /// The sidecar process ended before it answered, in the process the
    /// capture was first asked of and again in the fresh one it was retried
    /// in (or once, when the run stops on a memory death and the retry is
    /// skipped); or no process could be started to ask. `detail` says which,
    /// and for each death how the process ended and at which stage of the
    /// capture (`two_deaths`, `one_memory_death`). `deaths` holds each death
    /// in order, empty when no process could be started, so a caller can
    /// tell a memory death without reading the text (carrick#2209).
    SidecarDied {
        detail: String,
        deaths: Vec<CaptureDeath>,
    },
    /// The sidecar answered, and the answer was not a stub: the capture's own
    /// error, or a stub package this side could not read.
    Failed(String),
}

impl std::fmt::Display for CaptureFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            CaptureFailure::TimedOut => write!(
                f,
                "the compiler engine timed out with no response and no progress before \
                 the deadline"
            ),
            CaptureFailure::SidecarDied { detail, .. } | CaptureFailure::Failed(detail) => {
                write!(f, "{detail}")
            }
        }
    }
}

/// Run `capture_v2` for one service and read the stub package into the wire
/// artifact. Returns the on-disk stub dir (for the definitions re-point;
/// caller owns cleanup) alongside the artifact. `Err` = capture degraded, and
/// why; the service ships without a surface and its pairs verdict
/// unverifiable.
///
/// When the capture DEMOTES an alias (a `capture_failure_reason` on its record
/// — e.g. TS4023 skipped its file's declaration emit, so its surface line was
/// rewritten to `unknown`) and the scanner holds a usable literal type text
/// for that alias in `backfill_texts`, the same request also writes a second
/// stub with those anchors replaced by literal anchors (`anchor_origin:
/// anchor-backfill`), in the same process and on the same programs
/// (carrick#2041). The second stub is adopted only when every backfilled alias
/// passes its self-check clean AND no sibling alias degraded relative to the
/// first; otherwise the demoted (honest-unknown) stub is kept. The backfill is
/// strictly post-hoc — it never enters the capture's anchor arbitration, it
/// only replaces an anchor whose capture already demoted.
pub(crate) fn run_capture(
    sidecar: &TypeSidecar,
    repo_path: &str,
    service_id: &str,
    anchors: &[CaptureAnchor],
    backfill_texts: &HashMap<String, String>,
    tsconfig_path: Option<&str>,
) -> Result<(PathBuf, CaptureStubArtifact), CaptureFailure> {
    run_capture_warmed(
        sidecar,
        repo_path,
        service_id,
        anchors,
        backfill_texts,
        tsconfig_path,
        None,
    )
}

/// [`run_capture`], with the process that read the service's files while its
/// types were resolved (`warmup`, carrick#5422): the first attempt is asked
/// of it, and the stub is the one a fresh process writes.
pub(crate) fn run_capture_warmed(
    sidecar: &TypeSidecar,
    repo_path: &str,
    service_id: &str,
    anchors: &[CaptureAnchor],
    backfill_texts: &HashMap<String, String>,
    tsconfig_path: Option<&str>,
    warmup: Option<crate::services::type_sidecar::CaptureWarmup>,
) -> Result<(PathBuf, CaptureStubArtifact), CaptureFailure> {
    if anchors.is_empty() {
        return Err(CaptureFailure::Failed("no anchors to capture".to_string()));
    }
    let repo_root = std::path::Path::new(repo_path)
        .canonicalize()
        .unwrap_or_else(|_| std::path::PathBuf::from(repo_path));

    // A literal anchor is never re-anchored, so its text is not sent.
    let texts: HashMap<String, String> = anchors
        .iter()
        .filter(|anchor| !matches!(anchor, CaptureAnchor::Literal { .. }))
        .filter_map(|anchor| {
            let text = backfill_texts.get(anchor.alias())?;
            Some((anchor.alias().to_string(), text.clone()))
        })
        .collect();

    let (stub_dir, artifact, records, backfill) = capture_once(
        sidecar,
        &repo_root,
        service_id,
        anchors,
        &texts,
        tsconfig_path,
        warmup,
    )?;

    let Some(backfill) = backfill else {
        return Ok((stub_dir, artifact));
    };
    let backfilled: HashSet<String> = backfill.backfilled.iter().cloned().collect();
    debug!(
        "v2 capture for {}: literal backfill attempt for {} demoted alias(es)",
        service_id,
        backfilled.len()
    );
    let rerun_dir = PathBuf::from(&backfill.result.stub_dir);
    if !backfill_accepted(&backfilled, &records, &backfill.result.aliases) {
        // Fail-closed: the backfill result failed its self-check or
        // degraded a sibling alias — keep the demoted/unknown surface
        // (honest unverifiable), never a backfill that didn't verify.
        debug!(
            "v2 capture for {}: backfill rejected by self-check; keeping demoted surface",
            service_id
        );
        let _ = std::fs::remove_dir_all(&rerun_dir);
        return Ok((stub_dir, artifact));
    }
    match CaptureStubArtifact::from_stub_dir(
        &rerun_dir,
        &backfill.result.package_name,
        &backfill.result.ts_version,
        backfill.result.bare_checkout,
    ) {
        Ok(rerun_artifact) => {
            debug!(
                "v2 capture for {}: backfill adopted ({} alias(es) re-anchored)",
                service_id,
                backfilled.len()
            );
            let _ = std::fs::remove_dir_all(&stub_dir);
            Ok((rerun_dir, rerun_artifact))
        }
        // The first capture stands: the backfill is an extra, and its own
        // failure is in the log.
        Err(e) => {
            warn!(
                "failed to read the backfilled capture stub for {}: {}",
                service_id, e
            );
            let _ = std::fs::remove_dir_all(&rerun_dir);
            Ok((stub_dir, artifact))
        }
    }
}

/// The artifact of one capture, with its per-alias records (the demotion
/// signal the backfill decision needs) and the backfilled stub it answered
/// beside it, if any.
type CaptureOnce = (
    PathBuf,
    CaptureStubArtifact,
    Vec<CaptureAliasRecord>,
    Option<crate::services::type_sidecar::CaptureV2Backfill>,
);

/// One capture: ask it of a fresh sidecar process, and read the stub package
/// it wrote into the wire artifact.
fn capture_once(
    sidecar: &TypeSidecar,
    repo_root: &Path,
    service_id: &str,
    anchors: &[CaptureAnchor],
    backfill_texts: &HashMap<String, String>,
    tsconfig_path: Option<&str>,
    warmup: Option<crate::services::type_sidecar::CaptureWarmup>,
) -> Result<CaptureOnce, CaptureFailure> {
    let (result, stage_ms) = capture_in_a_fresh_process(
        sidecar,
        repo_root,
        service_id,
        anchors,
        backfill_texts,
        tsconfig_path,
        crate::scan_health::fail_on_type_memory_from_env(),
        warmup,
    )
    .inspect_err(|failure| warn!("v2 capture failed for {}: {}", service_id, failure))?;

    // The stage times are the frames of the wait that just ended, read from
    // the process that answered before anything else is asked of it.
    info!(
        "{}",
        crate::services::type_sidecar::capture_stage_line(
            service_id,
            &stage_ms,
            anchors.len(),
            result.emitted_files.len(),
            result.fidelity.total_aliases as usize,
            result.surface_reach,
        )
    );
    debug!(
        "v2 capture for {}: {} alias(es), usable_rate {:.3}, {} emitted file(s), bare_checkout={}",
        service_id,
        result.fidelity.total_aliases,
        result.fidelity.usable_rate,
        result.emitted_files.len(),
        result.bare_checkout
    );

    let stub_dir = PathBuf::from(&result.stub_dir);
    match CaptureStubArtifact::from_stub_dir(
        &stub_dir,
        &result.package_name,
        &result.ts_version,
        result.bare_checkout,
    ) {
        Ok(artifact) => Ok((stub_dir, artifact, result.aliases, result.backfill)),
        Err(e) => {
            warn!("failed to read capture stub for {}: {}", service_id, e);
            let _ = std::fs::remove_dir_all(&stub_dir);
            if let Some(backfill) = &result.backfill {
                let _ = std::fs::remove_dir_all(&backfill.result.stub_dir);
            }
            Err(CaptureFailure::Failed(format!(
                "the stub package the capture wrote could not be read: {e}"
            )))
        }
    }
}

/// Ask one `capture_v2` of a sidecar process started for it, and once more of
/// another if that process dies (carrick#1916).
///
/// **A process of its own.** By the time a service is captured its sidecar has
/// built the service's program and served every inference over it, and holds
/// all of that. The capture reads none of it: it builds its own program from
/// the service's tsconfig. On a 2,345-file project that was 3.1 GB of live
/// heap under a capture that added 3.4 GB, against an 8 GB cap; the same
/// request alone in a fresh process answered at 2.8 GB. So the sidecar is
/// replaced first, by the restart a timed-out operation already uses, scoped
/// as it was. The literal backfill runs inside the same request
/// (carrick#2041), on the programs the capture already built.
///
/// **One retry.** A process that dies with the capture in hand (out of heap,
/// killed by the OS) takes nothing of the service with it, so the capture is
/// asked once more of another fresh process before the service ships with no
/// surface. A timeout is not retried, and neither is an answer that says the
/// capture failed: both would come back the same.
///
/// **A process that has already read the files (carrick#5422).** With a
/// `warmup`, the capture's first attempt is asked of the process it started
/// while the service's types were being resolved, which has read the files
/// the capture's program is built from; the sidecar is replaced all the same,
/// first, so nothing of the analysis outlives it. A warm-up process that
/// never answers, or that dies, is dropped and the attempt is made of the
/// fresh process, as it was without one; a retry is always of a fresh one.
///
/// **A live sidecar afterwards, whatever happened.** After a second death one
/// more process is started and left in place, because the sidecar serves the
/// rest of the scan: the next service's init and the check phase would
/// otherwise write to a closed pipe, and one service's capture would cost
/// every later service its types.
///
/// **What the two deaths were.** A capture reports each stage as it reaches
/// it, so a process that dies leaves the stage it had reached, and the OS
/// says how it ended. Both go into the failure (`two_deaths`): the index then
/// says whether the heap ran out and on what, where it used to say only that
/// the process was gone.
///
/// **No same-size retry when the run stops on a memory death.** With
/// `fail_on_memory` (`CARRICK_FAIL_ON_TYPE_MEMORY`, the cloud runner), a first
/// death that is a memory death (`retries_after`) is returned at once: the run
/// is about to stop and be asked again on a larger machine, and a second
/// process of the same size would die the same way after the same minutes
/// (carrick#2209). Unset, the retry is exactly as above.
#[allow(clippy::too_many_arguments)]
fn capture_in_a_fresh_process(
    sidecar: &TypeSidecar,
    repo_root: &Path,
    service_id: &str,
    anchors: &[CaptureAnchor],
    backfill_texts: &HashMap<String, String>,
    tsconfig_path: Option<&str>,
    fail_on_memory: bool,
    mut warmup: Option<crate::services::type_sidecar::CaptureWarmup>,
) -> Result<
    (
        CaptureV2Result,
        crate::services::type_sidecar::CaptureStageMs,
    ),
    CaptureFailure,
> {
    let not_started = |e: SidecarError| CaptureFailure::SidecarDied {
        detail: format!(
            "the compiler engine could not be restarted for the capture because {}",
            e.customer_cause()
        ),
        deaths: Vec::new(),
    };
    let mut died_before: Option<CaptureDeath> = None;
    loop {
        sidecar
            .restart(match died_before {
                None => "a capture runs in a process of its own",
                Some(_) => "the sidecar died during a capture, which is retried once",
            })
            .map_err(not_started)?;
        // Only the first attempt is asked of the process that read the files.
        let mut warmed = warmup.take();
        let target: &TypeSidecar = match warmed.as_mut().and_then(|warm| warm.process()) {
            Some(process) => process,
            None => sidecar,
        };

        let out_dir = std::env::temp_dir().join(format!(
            "carrick-capture-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        // The backfilled stub, when the capture writes one, goes beside it.
        let mut backfill_dir = out_dir.clone().into_os_string();
        backfill_dir.push("-backfill");
        let backfill_dir = PathBuf::from(backfill_dir);
        let backfill_out = backfill_dir.to_string_lossy();
        let backfill = (!backfill_texts.is_empty()).then_some(CaptureBackfillRequest {
            texts: backfill_texts,
            out_dir: &backfill_out,
        });
        let error = match target.capture_v2(
            &repo_root.to_string_lossy(),
            service_id,
            anchors,
            &out_dir.to_string_lossy(),
            tsconfig_path,
            backfill,
        ) {
            Ok(result) => {
                let stage_ms = target.capture_stage_ms();
                // The stub resolves only in the process that captured it, so
                // the sidecar goes on in that one (carrick#5422).
                if !std::ptr::eq(target, sidecar)
                    && let Some(warm) = warmed
                {
                    sidecar.adopt(warm.into_process());
                }
                return Ok((result, stage_ms));
            }
            Err(error) => error,
        };
        let _ = std::fs::remove_dir_all(&out_dir);
        let _ = std::fs::remove_dir_all(&backfill_dir);

        if !error.is_process_death() {
            return Err(match error {
                SidecarError::Timeout => CaptureFailure::TimedOut,
                SidecarError::CaptureFailed(detail) => CaptureFailure::Failed(detail),
                other => CaptureFailure::Failed(other.to_string()),
            });
        }
        // Read before anything else is asked of the sidecar: the next wait
        // starts the progress empty, and the restart replaces the process.
        let died = target.how_the_process_died();
        let death = CaptureDeath {
            progress: target.last_progress(),
            end: died.end,
            heap_line: died.heap_line,
            oom_kills_rose: died.oom_kills_rose,
        };
        if died_before.is_none()
            && !crate::services::type_sidecar::retries_after(&death.process_death(), fail_on_memory)
        {
            warn!(
                "The type sidecar died of memory during the capture for {} ({}): it {} {}; \
                 not retried at the same size, as this run stops on a memory death",
                service_id,
                error,
                death.how(false),
                death.stage()
            );
            // The rest of the run still asks the sidecar (the check phase,
            // the failure path), so a live one is left in place.
            let _ = sidecar.restart("the sidecar died of memory during a capture");
            let detail = one_memory_death(&death, crate::services::type_sidecar::heap_cap_mb());
            return Err(CaptureFailure::SidecarDied {
                detail,
                deaths: vec![death],
            });
        }
        let Some(first) = died_before.replace(death.clone()) else {
            warn!(
                "The type sidecar died during the capture for {} ({}): it {} {}; retrying \
                 once in a fresh process",
                service_id,
                error,
                death.how(false),
                death.stage()
            );
            continue;
        };
        // Whether or not this one starts, the capture's failure is the two
        // deaths; a failure to start is left in the sidecar's state for
        // whoever asks next.
        let _ = sidecar.restart("the sidecar died during a capture and during its retry");
        let detail = two_deaths(&first, &death, crate::services::type_sidecar::heap_cap_mb());
        return Err(CaptureFailure::SidecarDied {
            detail,
            deaths: vec![first, death],
        });
    }
}

/// The memory limit a process ran under, as a phrase for a memory death.
fn memory_limit(heap_cap_mb: Option<u64>) -> String {
    match heap_cap_mb {
        Some(mb) => format!("a memory limit of {mb} MB"),
        None => "the default memory limit".to_string(),
    }
}

/// The `types_degraded` detail of a type resolution whose process died of
/// memory, worded as the capture words its own (LED-2): `death` is what the
/// run recorded of it.
pub(crate) fn resolution_memory_death(death: &crate::scan_health::TypeMemoryDeath) -> String {
    use crate::services::type_sidecar::MemoryDeath;
    let how = match death.kind {
        MemoryDeath::HeapLimit => "ran out of memory",
        MemoryDeath::OomKilled => "was stopped because the machine ran out of memory",
    };
    format!(
        "the compiler engine {how} while reading types, with {}",
        memory_limit(death.heap_cap_mb)
    )
}

/// The failure of a capture whose process died of memory once and was not
/// asked again, because the run stops on a memory death (carrick#2209): how
/// the process ended and at which stage, under which limit.
fn one_memory_death(death: &CaptureDeath, heap_cap_mb: Option<u64>) -> String {
    format!(
        "the compiler engine {} during the capture {}, with {}, so it was not retried at the \
         same size",
        death.how(false),
        death.stage(),
        memory_limit(heap_cap_mb)
    )
}

/// What is known about a capture process that ended before it answered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CaptureDeath {
    /// The last stage the capture reported, when it reported any.
    progress: Option<OperationProgress>,
    /// How the process ended, when the OS said.
    end: Option<ProcessEnd>,
    /// Its stderr carried V8's heap-exhaustion line.
    heap_line: bool,
    /// The cgroup's OOM-kill counter rose while it ran.
    oom_kills_rose: bool,
}

impl CaptureDeath {
    /// The process's end as the sidecar's own type, which holds the one rule
    /// for a memory death ([`crate::services::type_sidecar::retries_after`],
    /// carrick#2208).
    fn process_death(&self) -> crate::services::type_sidecar::ProcessDeath {
        crate::services::type_sidecar::ProcessDeath {
            end: self.end,
            heap_line: self.heap_line,
            oom_kills_rose: self.oom_kills_rose,
        }
    }

    /// How the process ended, as the verb phrase of a sentence about one
    /// process or about `both`; plain "ended" when the OS did not say.
    fn how(&self, both: bool) -> String {
        let was = if both { "were" } else { "was" };
        match self.end {
            Some(end) if end.is_abort() => "ran out of memory".to_string(),
            Some(ProcessEnd::Signal(9)) => format!("{was} killed by the system"),
            Some(ProcessEnd::Signal(signal)) => format!("{was} ended by signal {signal}"),
            Some(ProcessEnd::Code(code)) => format!("ended with exit code {code}"),
            None => "ended".to_string(),
        }
    }

    /// The stage of the capture the process had reached.
    fn stage(&self) -> String {
        let Some(progress) = &self.progress else {
            return "before reporting any progress".to_string();
        };
        match progress.phase.as_str() {
            "program" => {
                "while building the service's program, before any type was resolved".to_string()
            }
            "anchors" => format!("while resolving types (last report {})", progress.message),
            "emit" => "while emitting declarations".to_string(),
            "self-check" => "while type-checking the emitted declarations".to_string(),
            other => format!("at stage '{other}' ({})", progress.message),
        }
    }
}

/// The failure of a capture whose process ended twice: how each process
/// ended and at which stage, under which limit.
fn two_deaths(first: &CaptureDeath, retry: &CaptureDeath, heap_cap_mb: Option<u64>) -> String {
    let lead = "the compiler engine ended during the capture and again on the retry in a fresh \
                process";
    let limit = memory_limit(heap_cap_mb);
    if first.end == retry.end && first.stage() == retry.stage() {
        return format!(
            "{lead}; both {} {}, with {limit}",
            first.how(true),
            first.stage()
        );
    }
    format!(
        "{lead}; the first {} {}, the retry {} {}, with {limit}",
        first.how(false),
        first.stage(),
        retry.how(false),
        retry.stage()
    )
}

/// A scanner-held type text is usable as a BACKFILL literal anchor when it is
/// a real type EXPRESSION carrying an actual shape: the shared
/// disqualifying-top-type scan rejects any/unknown at any position (same rule
/// as the v1-inference literal tier), and declaration-shaped text is rejected
/// because the v1 bundle's fallback branches return whole declarations
/// (`interface X { ... }`, `export type X = ...`) that cannot sit on the
/// right-hand side of `export type A = ...;`.
fn usable_backfill_text(text: &str) -> Option<&str> {
    let trimmed = usable_inferred_text(text)?;
    const DECLARATION_PREFIXES: [&str; 8] = [
        "interface ",
        "class ",
        "enum ",
        "namespace ",
        "declare ",
        "export ",
        "abstract ",
        "function ",
    ];
    if DECLARATION_PREFIXES.iter().any(|p| trimmed.starts_with(p)) {
        None
    } else {
        Some(trimmed)
    }
}

/// Alias -> literal type text the scanner can stand behind for a backfill
/// re-anchor, from the SAME v1 resolution results the enrich join consumes.
/// Precedence mirrors that join: the explicit bundle's structural expansion
/// wins over the inference result for the same alias; first usable text wins
/// within each source.
///
/// The explicit bundle's text is a model symbol's own expansion, so it is
/// offered only where the symbol anchor is (carrick#1967): an alias at which
/// nothing witnessed the symbol, and for which the caller knows no depth, gets
/// no text from it. Its symbol anchor was withheld because its array-ness
/// would be a guess, and re-anchoring the alias with the same symbol's text
/// publishes the same guess one step later.
pub(crate) fn derive_backfill_texts(
    explicit_manifest: &[ManifestEntry],
    inferred: &[crate::services::type_sidecar::InferredType],
    explicit: &[SymbolRequest],
) -> HashMap<String, String> {
    let sightings = Sightings::of(inferred);
    let request_of: HashMap<&str, &SymbolRequest> = explicit
        .iter()
        .filter_map(|request| Some((request.alias.as_deref()?, request)))
        .collect();
    let mut texts: HashMap<String, String> = HashMap::new();
    for entry in explicit_manifest {
        let request = request_of.get(entry.alias.as_str());
        let symbol = request.map_or(entry.original_name.as_str(), |r| r.symbol_name.as_str());
        let depth_known = request.is_some_and(|r| r.array_depth.is_some());
        if !depth_known && sightings.none_of(&entry.alias, symbol) {
            continue;
        }
        if let Some(text) = usable_backfill_text(&entry.type_string) {
            texts
                .entry(entry.alias.clone())
                .or_insert_with(|| text.to_string());
        }
    }
    for inf in inferred {
        if let Some(text) = usable_backfill_text(&inf.type_string) {
            texts
                .entry(inf.alias.clone())
                .or_insert_with(|| text.to_string());
        }
    }
    texts
}

/// Fail-closed acceptance for a backfill re-capture. Adopt only when:
///  - every backfilled alias re-captured CLEAN: no failure reason, self-check
///    `ok` (not merely allowlisted), no top type, no deep any/unknown; and
///  - no sibling alias degraded relative to the first run (usable stays
///    usable, no new failure reason, no new deep top type), so a backfill can
///    never smear the healthy part of the surface.
///
/// Anything else keeps the first (demoted, honest-unknown) artifact.
pub(crate) fn backfill_accepted(
    backfilled: &HashSet<String>,
    first: &[CaptureAliasRecord],
    rerun: &[CaptureAliasRecord],
) -> bool {
    let rerun_by_alias: HashMap<&str, &CaptureAliasRecord> =
        rerun.iter().map(|r| (r.alias.as_str(), r)).collect();
    let usable =
        |r: &CaptureAliasRecord| matches!(r.self_check.as_str(), "ok" | "allowlisted_external");

    for alias in backfilled {
        let Some(record) = rerun_by_alias.get(alias.as_str()) else {
            return false;
        };
        if record.capture_failure_reason.is_some()
            || record.self_check != "ok"
            || record.top_type_at_self_check
            || !record.any_provenance.is_empty()
        {
            return false;
        }
    }
    for record in first {
        if backfilled.contains(&record.alias) {
            continue;
        }
        let Some(rerun_record) = rerun_by_alias.get(record.alias.as_str()) else {
            return false;
        };
        if usable(record) && !usable(rerun_record) {
            return false;
        }
        if record.capture_failure_reason.is_none() && rerun_record.capture_failure_reason.is_some()
        {
            return false;
        }
        if record.any_provenance.is_empty() && !rerun_record.any_provenance.is_empty() {
            return false;
        }
        if !record.top_type_at_self_check && rerun_record.top_type_at_self_check {
            return false;
        }
    }
    true
}

// ===========================================================================
// Check time: pair building + check_v2 + outcome mapping
// ===========================================================================

/// Pseudo-method + join identity for a manifest entry, in exactly the format
/// `parse_producer_key` recovers from an edge's canonical producer key
/// (`("GET", "/orders/:id")`, `("SOCKET", "SERVER->CLIENT|event")`,
/// `("GRAPHQL", "query|field")`, `("PUBSUB", "topic")`).
fn join_identity(key: &OperationKey) -> Option<(String, String)> {
    match key {
        OperationKey::Http { method, path } => Some((method.to_uppercase(), path.clone())),
        OperationKey::Socket { event, direction } => Some((
            "SOCKET".to_string(),
            format!("{}|{}", direction.label(), event),
        )),
        OperationKey::Graphql { kind, field } => Some((
            "GRAPHQL".to_string(),
            format!("{}|{}", kind.as_str(), field),
        )),
        OperationKey::Pubsub { topic } => Some(("PUBSUB".to_string(), topic.clone())),
    }
}

/// A verdict the pair is given before any probe runs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum PreVerdict {
    /// Nothing was compared, and `reason` says why: stored unverifiable.
    NotCompared { reason: String },
    /// A side has no v2 type surface, so nothing was compared. Stored
    /// unverifiable and not judged: the run lost or never had the surface, and
    /// the next run may answer differently on the same code (LED-2).
    NoSurface { reason: String },
    /// An HTTP request pair whose two sides both carry the decided root reason
    /// `no_request_body`: the call writes no body and the route's handler
    /// reads none. Compatible and resolved, with a note.
    NoBodyEitherSide,
}

/// One built pair: the check spec plus everything the verdict join and the
/// findings projection need, so no information has to be re-parsed out of
/// labels after the verdict returns.
pub(crate) struct BuiltPair {
    pub spec: CheckPairSpec,
    /// Pseudo-method for the edge join (`GET` / `SOCKET` / `GRAPHQL` / `PUBSUB`).
    pub pseudo_method: String,
    /// Join identity: producer path (HTTP) or exact operation key tail.
    pub identity: String,
    /// Consumer call-site identity, `(file, line)` from the manifest entry.
    pub consumer_file: String,
    pub consumer_line: u32,
    pub type_kind: ManifestTypeKind,
    pub producer_alias: String,
    pub consumer_alias: String,
    pub producer_service: String,
    pub consumer_service: String,
    /// Set when the pair is unverifiable before any probe runs: a side has no
    /// v2 capture surface at all (older scan or degraded capture). The stale
    /// manifest `type_state` is NOT a pre-verdict trigger — check_v2 reads the
    /// real surface and judges resolved-ness itself.
    pub pre_verdict: Option<PreVerdict>,
    /// Which side has no surface, when `pre_verdict` is set.
    pub pre_verdict_side: Option<VerdictSide>,
    /// The producer's response type, fully inlined, as the index publishes it
    /// (`expanded_definition`). The retype check states it at the consumer's
    /// call (carrick#1491).
    pub producer_expanded: Option<String>,
    /// The producer's response as its handler returns it, no literal widened
    /// (`unwidened_definition`, carrick#1516). The retype states it when the
    /// published type raised diagnostics, to tell a producer type wider than
    /// what it sends from a break.
    pub producer_unwidened: Option<String>,
    /// The consumer's published type for the same kind. With the producer's,
    /// it says whether either side states a request body at all.
    pub consumer_expanded: Option<String>,
    /// Set when the producer's response depends on a field of the incoming
    /// message and the call states no value that picks one case
    /// (carrick#2054): why a mismatch on this pair is not reported. The pair
    /// is still judged against the whole union, and only an incompatible
    /// verdict is published unverifiable ([`abstain_on_unstated_modes`]).
    pub unstated_mode: Option<String>,
    /// Set when the sending side's payload was owed an unwidened reading and
    /// the sidecar ran out of time to make it (carrick#2100): a producer's
    /// response, or a consumer's http request body (carrick#2011). The pair is
    /// judged on the widened type alone, and only an incompatible verdict is
    /// published unverifiable ([`abstain_on_unwidened_out_of_budget`]).
    pub unwidened_out_of_budget: bool,
    /// What the judge reads for each side from its stub (carrick#3135):
    /// [`super::pair_settle::stamp_surface_hashes`] sets them, `None` when a
    /// side's stub records no hash for an alias the probe reads.
    pub producer_surface_hash: Option<String>,
    pub consumer_surface_hash: Option<String>,
    /// SHA-256 of the producer service's GraphQL type table, when the pair
    /// reads it (carrick#4403): the table rides on the stub input, outside the
    /// spec, and a kept verdict must not outlive a change to it.
    pub producer_graphql_types: Option<String>,
    /// The consumer is a procedure call (carrick#937): its type is its
    /// router's own, so the pair is judged only by type-checking the
    /// consumer's code, never from a stated type.
    pub consumer_procedure: bool,
}

/// What a call's stated message picks from a producer response's modes
/// (carrick#2054).
#[derive(Debug, PartialEq, Eq)]
enum ModeSelection<'a> {
    /// The response does not depend on the message: judged as published.
    NoModes,
    /// The call states the value of the one field the handler reads, and the
    /// handler has a body for it: judged against that case alone.
    Narrowed(&'a crate::cloud_storage::ResponseModeCase, &'a str),
    /// The response depends on the message and nothing the call states
    /// picks one case. The reason says why.
    Unstated(String),
}

/// The sentence a call reads when the route's response depends on the value
/// of one field of the request and the call states none of the values the
/// handler distinguishes (carrick#2054).
fn mode_unstated_reason(field: &str, cases: &[crate::cloud_storage::ResponseModeCase]) -> String {
    let values = cases
        .iter()
        .filter_map(|case| case.value.as_deref())
        .map(|value| format!("`{value}`"))
        .collect::<Vec<_>>()
        .join(", ");
    format!(
        "Not compared: this route returns a different response for each value of `{field}` in the request ({values}), and this call does not set `{field}` to one of them."
    )
}

/// The sentence a call reads when the route's response comes from a function
/// the route shares with other callers, depends on what the route passes it
/// (an argument, or a member of one), and the route's own value could not
/// pick one body (carrick#2372).
fn argument_unknown_reason(arguments: &[&str]) -> String {
    let mut names: Vec<&str> = arguments.to_vec();
    names.sort_unstable();
    names.dedup();
    let named = names
        .iter()
        .map(|name| format!("`{name}`"))
        .collect::<Vec<_>>()
        .join(" and ");
    format!(
        "Not compared: this route's response depends on what it passes for {named} to a function it shares with other callers, and Carrick cannot tell which body it sends."
    )
}

/// Pick the case of `modes` a call that states `stated` receives
/// (carrick#2054).
///
/// - No modes, or modes that read no field: [`ModeSelection::NoModes`].
/// - One placed field with cases: the case the stated value names, else the
///   case for any other value. A value with no case, or no value stated in
///   the field's own location, is unstated.
/// - Anything else (an unplaced read, two fields, a field whose values the
///   handler tests in a way not read), or a case the capture could not
///   publish: unstated, since no case can be told apart from the others.
fn select_mode<'a>(
    modes: Option<&'a crate::cloud_storage::ResponseModes>,
    stated: &crate::cloud_storage::StatedValues,
) -> ModeSelection<'a> {
    let Some(modes) = modes.filter(|modes| !modes.reads.is_empty()) else {
        return ModeSelection::NoModes;
    };
    let fields = || {
        let mut fields: Vec<&str> = modes.reads.iter().map(|read| read.field.as_str()).collect();
        fields.sort_unstable();
        fields.dedup();
        fields
    };
    let arguments: Vec<&str> = modes
        .reads
        .iter()
        .filter(|read| read.location == crate::services::type_sidecar::MessageSource::Argument)
        .map(|read| read.field.as_str())
        .collect();
    if !arguments.is_empty() {
        return ModeSelection::Unstated(argument_unknown_reason(&arguments));
    }
    let read = match modes.reads.as_slice() {
        [read] if read.location.is_placed() && !modes.cases.is_empty() => read,
        _ => return ModeSelection::Unstated(case_unknown_reason(&fields())),
    };
    let value = stated
        .get(&read.location)
        .and_then(|values| values.get(&read.field));
    let case = value.and_then(|value| {
        modes
            .cases
            .iter()
            .find(|case| case.value.as_deref() == Some(value.as_str()))
            .or_else(|| modes.cases.iter().find(|case| case.value.is_none()))
    });
    match case {
        Some(case) => match case.expanded.as_deref() {
            Some(expanded) => ModeSelection::Narrowed(case, expanded),
            None => ModeSelection::Unstated(case_unknown_reason(&fields())),
        },
        None => ModeSelection::Unstated(mode_unstated_reason(&read.field, &modes.cases)),
    }
}

/// The pre-verdict of a pair whose `side` has no v2 type surface. When the
/// side's scan recorded why it lost its types, the reason says so; otherwise
/// the surface is missing from an older scan or a degraded capture.
fn no_surface_pre_verdict(side: &str, entry: &ServiceEntry) -> PreVerdict {
    let reason = match entry.types_degraded {
        Some(lost) => format!(
            "{side} service '{}' has no type surface because its types were lost ({})",
            entry.service_id, lost.detail
        ),
        None => format!(
            "{side} service '{}' has no v2 type surface (older scan or capture degraded) — re-scan it",
            entry.service_id
        ),
    };
    PreVerdict::NoSurface { reason }
}

struct ServiceEntry<'a> {
    service_id: &'a str,
    has_surface: bool,
    /// Why the service lost its operation types, when its scan recorded it.
    types_degraded: Option<&'a crate::cloud_storage::TypeDegradation>,
    entry: &'a TypeManifestEntry,
    /// Where the entry's name means something, read off the repo's operation
    /// row at the entry's site (carrick#3520). `None`: the site states none.
    name_scope: Option<carrick_match::NameScope>,
    /// Whether the repo's row at the entry's site is a procedure of an RPC
    /// router (tRPC and similar), whose transformer decides the wire form
    /// (carrick#4402).
    procedure: bool,
    /// The service's GraphQL type table (carrick#4403), when it has one.
    graphql_types: Option<&'a crate::graphql::GraphqlTypes>,
}

/// The name scope each of a repo's non-HTTP operation rows states, by
/// `(role, canonical key, file, line)`: the site identity a manifest entry
/// carries. The scanner's edge writer reads the same field off the same rows
/// ([`crate::analyzer::ApiEndpointDetails::name_scope`]), so the pool built
/// from these entries pairs as the edges do.
fn name_scopes_by_site(
    repo: &CloudRepoData,
) -> HashMap<(ManifestRole, String, String, u32), carrick_match::NameScope> {
    let rows = |rows: &[crate::analyzer::ApiEndpointDetails], role: ManifestRole| {
        rows.iter()
            .filter_map(|row| {
                let scope = row.name_scope.clone()?;
                let (file, line) =
                    crate::type_manifest::parse_file_location(&row.file_path.display().to_string());
                Some(((role, row.key.canonical(), file, line), scope))
            })
            .collect::<Vec<_>>()
    };
    rows(&repo.endpoints, ManifestRole::Producer)
        .into_iter()
        .chain(rows(&repo.calls, ManifestRole::Consumer))
        .collect()
}

/// The sentence a call to a route that dispatches on a request field reads
/// when the call states no case (carrick#2059). The analyzer keeps its edge
/// to the route with the case unknown (`carrick_match::dispatch_outcome`), so
/// the half is stored, and nothing was compared.
fn case_unknown_reason(fields: &[&str]) -> String {
    let fields = fields
        .iter()
        .map(|field| format!("`{field}`"))
        .collect::<Vec<_>>()
        .join(" and ");
    format!(
        "Not compared: this route returns a different response depending on {fields} in the request, and Carrick cannot tell which one this call receives."
    )
}

/// Each HTTP call row's dispatch case, by the site and operation a consumer
/// manifest entry names. Joined on `(file, line, method, path)`, the identity
/// [`build_type_manifest_entries`](crate::engine) builds the entry from.
type CasesBySite<'a> =
    HashMap<(String, u32, String, String), Vec<Option<&'a crate::dispatch::Dispatch>>>;

fn cases_by_site(rows: &[crate::analyzer::ApiEndpointDetails]) -> CasesBySite<'_> {
    let mut by_site: CasesBySite = HashMap::new();
    for row in rows {
        let Some((method, path)) = row.key.as_http() else {
            continue;
        };
        let (file, line) =
            crate::type_manifest::parse_file_location(&row.file_path.to_string_lossy());
        by_site
            .entry((
                file,
                line,
                crate::type_manifest::normalize_manifest_method(method),
                path.to_string(),
            ))
            .or_default()
            .push(row.dispatch.as_ref());
    }
    by_site
}

/// Build check pairs from every participating repo's manifest.
///
/// Which producers a consumer entry is paired with is the one pairing rule,
/// [`carrick_match::PairingPool::pair`] (carrick#3496), over the same pool
/// the analyzer draws its edges from, so the check judges exactly the pairs
/// the index stores an edge for:
/// - HTTP: the pool is every route of the merged mount graph
///   ([`MountGraph::http_pairing_pool`](crate::mount_graph::MountGraph::http_pairing_pool)),
///   typed or not (R10): a specific route the manifest holds no entry for
///   still wins the call, and then nothing is compared, rather than a vaguer
///   typed route the call never reaches. Each winning route is joined to the
///   producer entries built at its site, `(service, file, line, method,
///   full_path)`, the identity `build_type_manifest_entries` builds them
///   from. The consumer's own service is ranked with every other
///   (carrick#1945): a call to a route of its own service is a consumer of
///   that route (carrick#1926). A winner where the call has a placeholder
///   over the route's literal (carrick#2004) is not compared: which route
///   the call reaches is a guess. A winner that is a catch-all route
///   (`/*`, `/**`, `/(.*)`) whose wildcard covers a literal segment of the
///   call is not compared either: the route says nothing about that segment,
///   so its handler's type is not the path's contract (carrick#4186); a
///   route wildcard over a call placeholder is still compared. A call that reaches a dispatching route
///   without stating its case (`RouteCaseUnknown`, carrick#2059) gets one
///   half per kind, stored unverifiable without a probe; a call stating a
///   value no case answers gets none.
/// - socket/graphql/pubsub: the pool is the producer entries, paired by
///   exact key, between two services only. The exact-key matcher drops a
///   same-service edge for these protocols (#397/#410), so a pair here would
///   be judged and stored against no edge.
///
/// A side without a v2 capture surface produces a pair with a pre-set
/// unverifiable verdict instead of a probe ("peer scanned without a v2 surface
/// — re-scan"). The manifest `type_state` is NOT consulted for the pre-verdict:
/// it records the v1 (pre-capture) resolution, which leaves inline-literal
/// producer/consumer responses `Unknown` even when the v2 capture surface fully
/// resolved the alias. check_v2 reads the real surface and is the sole
/// authority — an alias baked to any/unknown (or absent) is caught by its own
/// gate. Gating the pre-verdict on the stale `type_state` dropped real,
/// resolvable, compatible edges to "not compared".
pub(crate) fn build_check_pairs(all_repo_data: &[CloudRepoData]) -> Vec<BuiltPair> {
    let mut producers: Vec<ServiceEntry> = Vec::new();
    // Each consumer entry, with the dispatch case each call at its site sends
    // (carrick#831). `[None]` is a call that states no case, which is nearly
    // every entry.
    let mut consumers: Vec<(ServiceEntry, Vec<Option<&crate::dispatch::Dispatch>>)> = Vec::new();
    // Every call that names a procedure, with its service (carrick#937).
    let mut procedure_calls: Vec<(&str, &crate::analyzer::ApiEndpointDetails)> = Vec::new();

    for repo in all_repo_data {
        let service_id = repo
            .service_name
            .as_deref()
            .unwrap_or(repo.repo_name.as_str());
        let has_surface = repo
            .capture_stub
            .as_ref()
            .is_some_and(|s| s.artifact_version == CAPTURE_ARTIFACT_VERSION);
        // A procedure call publishes no consumer entry, so a service with no
        // manifest at all can still hold one (carrick#937).
        procedure_calls.extend(
            repo.calls
                .iter()
                .filter(|call| call.procedure.is_some())
                .map(|call| (service_id, call)),
        );
        let Some(entries) = repo.type_manifest.as_ref() else {
            continue;
        };
        let call_cases = cases_by_site(&repo.calls);
        // The sites of claim rows that may not pair (W3, model-built index
        // A9): no consumer entry at one is a side of any pair, a verdict or a
        // queue entry. The one answerer is `house_claims::row_may_pair`.
        let unpairable: HashSet<(String, u32, String)> = repo
            .calls
            .iter()
            .filter(|call| !crate::house_claims::row_may_pair(call.claim.as_ref()))
            .map(|call| {
                let (file, line) =
                    crate::type_manifest::parse_file_location(&call.file_path.to_string_lossy());
                (file, line, call.key.canonical())
            })
            .collect();
        let scopes = name_scopes_by_site(repo);
        let procedures = super::procedure_sites(&repo.endpoints, &repo.calls);
        for entry in entries {
            let side = ServiceEntry {
                service_id,
                has_surface,
                types_degraded: repo.types_degraded.as_ref(),
                graphql_types: repo.graphql_types.as_ref(),
                entry,
                name_scope: scopes
                    .get(&(
                        entry.role,
                        entry.key.canonical(),
                        entry.file_path.clone(),
                        entry.line_number,
                    ))
                    .cloned(),
                procedure: procedures.iter().any(|site| site.holds(entry)),
            };
            match entry.role {
                ManifestRole::Producer => producers.push(side),
                ManifestRole::Consumer => {
                    if unpairable.contains(&(
                        entry.file_path.clone(),
                        entry.line_number,
                        entry.key.canonical(),
                    )) {
                        continue;
                    }
                    let cases = entry
                        .key
                        .as_http()
                        .and_then(|(method, path)| {
                            call_cases.get(&(
                                entry.file_path.clone(),
                                entry.line_number,
                                method.to_string(),
                                path.to_string(),
                            ))
                        })
                        .cloned()
                        .unwrap_or_else(|| vec![None]);
                    consumers.push((side, cases));
                }
            }
        }
    }

    // HTTP: the merged routes, and the producer entries built at each
    // route's site.
    let graph = crate::mount_graph::MountGraph::merge_from_repos(all_repo_data);
    let routes = graph.get_resolved_endpoints();
    let http_pool = graph.http_pairing_pool();
    let internal_domains = project_internal_domains(all_repo_data);
    let mut entries_at: HashMap<(&str, String, u32, String, &str), Vec<&ServiceEntry>> =
        HashMap::new();
    // Exact-key protocols: one pool row per producer entry, in entry order.
    let mut exact_entries: Vec<&ServiceEntry> = Vec::new();
    let mut exact_rows: Vec<carrick_match::Producer> = Vec::new();
    for producer in &producers {
        match &producer.entry.key {
            OperationKey::Http { method, path } => entries_at
                .entry((
                    producer.service_id,
                    producer.entry.file_path.clone(),
                    producer.entry.line_number,
                    crate::type_manifest::normalize_manifest_method(method),
                    path.as_str(),
                ))
                .or_default()
                .push(producer),
            key => {
                let (protocol, name, direction) = crate::analyzer::exact_key_fields(key);
                exact_rows.push(carrick_match::Producer {
                    service: producer.service_id.to_string(),
                    protocol,
                    name,
                    direction,
                    name_scope: producer.name_scope.clone(),
                    ..Default::default()
                });
                exact_entries.push(producer);
            }
        }
    }
    let exact_pool = carrick_match::PairingPool::new(exact_rows);
    let entries_for_route = |route: usize, kind: ManifestTypeKind| {
        let route = &routes[route];
        let (file, line) = crate::type_manifest::parse_file_location(&route.file_location);
        let service = route
            .service_name
            .as_deref()
            .or(route.repo_name.as_deref())
            .unwrap_or_default();
        entries_at
            .get(&(
                service,
                file,
                line,
                crate::type_manifest::normalize_manifest_method(&route.method),
                route.full_path.as_str(),
            ))
            .into_iter()
            .flatten()
            .copied()
            .filter(move |producer| producer.entry.type_kind == kind)
    };

    let mut pairs: Vec<BuiltPair> = Vec::new();
    for (consumer, cases) in &consumers {
        let kind = consumer.entry.type_kind;
        let OperationKey::Http { method, path } = &consumer.entry.key else {
            let (protocol, name, direction) =
                crate::analyzer::exact_key_fields(&consumer.entry.key);
            let pairing = exact_pool.pair(&carrick_match::Call {
                service: consumer.service_id.to_string(),
                protocol,
                name,
                direction,
                name_scope: consumer.name_scope.clone(),
                ..Default::default()
            });
            pairs.extend(
                pairing
                    .winners
                    .iter()
                    // One service on both ends is a pair for HTTP only.
                    .filter(|winner| !winner.same_service)
                    .map(|winner| exact_entries[winner.producer])
                    .filter(|producer| producer.entry.type_kind == kind)
                    .filter_map(|producer| build_pair(producer, consumer)),
            );
            continue;
        };

        // The routes the call reaches, once per case its site sends: a case
        // that reaches a route's case is a match for the entry, as any
        // case of a call at one site is.
        let mut matched: Vec<usize> = Vec::new();
        let mut case_unknown: Vec<usize> = Vec::new();
        // Routes the call could only be paired with by guessing its
        // placeholder's value (carrick#2004).
        let mut guessed: Vec<&str> = Vec::new();
        // Catch-all routes whose wildcard covers a literal segment of the
        // call: the edge stays, the type is not theirs to answer (carrick#4186).
        let mut absorbed: Vec<&str> = Vec::new();
        // A literal host any service declares internal is this system's own:
        // the call pairs by its path, as the analyzer's join and the cloud's
        // readers pair it (carrick#3441, carrick#5658). The entry keeps the
        // host; only the pairing reads the route.
        let path = &carrick_match::internal_origin_path(path, internal_domains.clone())
            .unwrap_or_else(|| path.clone());
        for case in cases {
            let pairing = http_pool.pair(&carrick_match::Call {
                service: consumer.service_id.to_string(),
                protocol: "http".to_string(),
                method: Some(method.clone()),
                path: Some(path.clone()),
                dispatch: crate::dispatch::Dispatch::key_of(*case),
                ..Default::default()
            });
            let reached = match pairing.outcome {
                carrick_match::PairOutcome::Matched => &mut matched,
                carrick_match::PairOutcome::RouteCaseUnknown => &mut case_unknown,
                // A value no case answers, a path with no literal, a route
                // that corroborates nothing, or no route: no edge, so no pair.
                _ => continue,
            };
            for winner in &pairing.winners {
                if winner.call_param_over_route_literal == Some(true) {
                    guessed.push(routes[winner.producer].full_path.as_str());
                } else if carrick_match::catch_all_covers_call_literal(
                    &routes[winner.producer].full_path,
                    path.as_str(),
                ) {
                    absorbed.push(routes[winner.producer].full_path.as_str());
                } else {
                    reached.push(winner.producer);
                }
            }
        }

        let before = pairs.len();
        if !matched.is_empty() {
            pairs.extend(
                matched
                    .iter()
                    .flat_map(|&route| entries_for_route(route, kind))
                    .filter_map(|producer| build_pair(producer, consumer)),
            );
        } else if !case_unknown.is_empty() {
            // The call keeps one edge to the route with its case unknown, so
            // it gets one half per kind, stored unverifiable without a probe:
            // which case's type to compare against is the thing not known.
            let mut fields: Vec<&str> = case_unknown
                .iter()
                .filter_map(|&route| routes[route].dispatch.as_ref())
                .map(|case| case.field.as_str())
                .collect();
            fields.sort_unstable();
            fields.dedup();
            let mut entries: Vec<&ServiceEntry> = case_unknown
                .iter()
                .flat_map(|&route| entries_for_route(route, kind))
                .collect();
            entries.sort_by(|a, b| {
                (a.service_id, &a.entry.type_alias).cmp(&(b.service_id, &b.entry.type_alias))
            });
            if let Some(mut pair) = entries
                .first()
                .and_then(|producer| build_pair(producer, consumer))
            {
                pair.pre_verdict = Some(PreVerdict::NotCompared {
                    reason: case_unknown_reason(&fields),
                });
                pair.pre_verdict_side = None;
                pairs.push(pair);
            }
        }
        if pairs.len() == before && !absorbed.is_empty() {
            absorbed.sort_unstable();
            absorbed.dedup();
            debug!(
                "v2 check: {} {} at {}:{} is not compared: a catch-all route covers its literal segment(s) ({}) (carrick#4186)",
                method,
                path,
                consumer.entry.file_path,
                consumer.entry.line_number,
                absorbed.join(", ")
            );
        }
        if pairs.len() == before && !guessed.is_empty() {
            guessed.sort_unstable();
            guessed.dedup();
            debug!(
                "v2 check: {} {} at {}:{} is not compared: its placeholder stands where {} route(s) state a literal segment ({})",
                method,
                path,
                consumer.entry.file_path,
                consumer.entry.line_number,
                guessed.len(),
                guessed.join(", ")
            );
        }
    }

    // A call that names a procedure pairs with the procedure's response
    // through the same procedure arm the analyzer uses (carrick#937). It is
    // left to the consumer's own code: its type is its router's, so a probe
    // would compare the producer's type with itself.
    for (service_id, call) in &procedure_calls {
        let Some((method, path)) = call.key.as_http() else {
            continue;
        };
        let pairing = http_pool.pair(&carrick_match::Call {
            service: service_id.to_string(),
            protocol: "http".to_string(),
            method: Some(method.to_string()),
            path: Some(path.to_string()),
            procedure: call.procedure.clone(),
            ..Default::default()
        });
        if pairing.outcome != carrick_match::PairOutcome::Matched {
            continue;
        }
        for winner in &pairing.winners {
            pairs.extend(
                entries_for_route(winner.producer, ManifestTypeKind::Response)
                    .filter_map(|producer| procedure_pair(producer, service_id, call)),
            );
        }
    }

    // Deterministic order regardless of repo download order.
    pairs.sort_by(|a, b| a.spec.pair_key.cmp(&b.spec.pair_key));
    pairs.dedup_by(|a, b| a.spec.pair_key == b.spec.pair_key);
    super::pair_settle::stamp_surface_hashes(&mut pairs, all_repo_data);
    pairs
}

/// Every `internalDomains` entry in the project's carrick.json files, read off
/// each repo's stored `config_json`: the project-wide list the join pairs a
/// literal host by (carrick#3441 D3).
fn project_internal_domains(all_repo_data: &[CloudRepoData]) -> Vec<String> {
    let mut domains: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
    for repo in all_repo_data {
        let Some(config) = repo
            .config_json
            .as_deref()
            .and_then(|json| serde_json::from_str::<crate::config::Config>(json).ok())
        else {
            continue;
        };
        domains.extend(config.internal_domains);
    }
    domains.into_iter().collect()
}

/// The wire protocol an operation travels over.
pub(crate) fn probe_protocol(key: &OperationKey) -> ProbeProtocol {
    match key {
        OperationKey::Http { .. } => ProbeProtocol::Http,
        OperationKey::Graphql { .. } => ProbeProtocol::Graphql,
        OperationKey::Socket { .. } => ProbeProtocol::Socket,
        OperationKey::Pubsub { .. } => ProbeProtocol::Pubsub,
    }
}

/// Why a procedure pair is left to the consumer's own code, as stored.
const PROCEDURE_PAIR_REASON: &str = "a procedure call's type is its router's own, so only \
     type-checking the consumer's code can judge the pair";

/// The pair of a procedure call and the procedure's response (carrick#937).
/// The consumer has no manifest entry, so the pair is built from the call row
/// alone and decided before any probe: a probe would compare the router's
/// type with itself. [`retype_consumer_calls`] judges it from the consumer's
/// code.
fn procedure_pair(
    producer: &ServiceEntry,
    consumer_service: &str,
    call: &crate::analyzer::ApiEndpointDetails,
) -> Option<BuiltPair> {
    let (pseudo_method, identity) = join_identity(&producer.entry.key)?;
    let consumer_alias = procedure_call_alias(call, ".")?;
    let (consumer_file, consumer_line) =
        crate::type_manifest::parse_file_location(&call.file_path.to_string_lossy());
    let protocol = probe_protocol(&producer.entry.key);
    let pair_key = format!(
        "{}/{}~{}/{}",
        producer.service_id, producer.entry.type_alias, consumer_service, consumer_alias
    );
    Some(BuiltPair {
        spec: CheckPairSpec {
            pair_key,
            protocol,
            type_kind: ProbeTypeKind::Response,
            producer: CheckPairEndpoint {
                service_name: producer.service_id.to_string(),
                alias: producer.entry.type_alias.clone(),
            },
            consumer: CheckPairEndpoint {
                service_name: consumer_service.to_string(),
                alias: consumer_alias.clone(),
            },
            topic: None,
            procedure: producer.procedure,
            graphql_root: None,
        },
        pseudo_method,
        identity,
        consumer_file,
        consumer_line,
        type_kind: producer.entry.type_kind,
        producer_alias: producer.entry.type_alias.clone(),
        consumer_alias,
        producer_service: producer.service_id.to_string(),
        consumer_service: consumer_service.to_string(),
        pre_verdict: Some(PreVerdict::NotCompared {
            reason: PROCEDURE_PAIR_REASON.to_string(),
        }),
        pre_verdict_side: Some(VerdictSide::Consumer),
        producer_expanded: producer.entry.expanded_definition.clone(),
        producer_unwidened: None,
        consumer_expanded: None,
        unstated_mode: None,
        unwidened_out_of_budget: false,
        producer_surface_hash: None,
        consumer_surface_hash: None,
        producer_graphql_types: None,
        consumer_procedure: true,
    })
}

/// Build the pair the matched-pair pass names, from the two manifest entries
/// it captured. Both services carry a capture surface by construction; nothing
/// else about the pairing is decided here.
pub(crate) fn build_matched_pair(
    producer_service: &str,
    producer: &TypeManifestEntry,
    consumer_service: &str,
    consumer: &TypeManifestEntry,
    producer_graphql_types: Option<&crate::graphql::GraphqlTypes>,
) -> Option<BuiltPair> {
    let producer_side = ServiceEntry {
        service_id: producer_service,
        has_surface: true,
        types_degraded: None,
        entry: producer,
        name_scope: None,
        procedure: false,
        graphql_types: producer_graphql_types,
    };
    let consumer_side = ServiceEntry {
        service_id: consumer_service,
        has_surface: true,
        types_degraded: None,
        entry: consumer,
        name_scope: None,
        procedure: false,
        graphql_types: None,
    };
    build_pair(&producer_side, &consumer_side)
}

fn build_pair(producer: &ServiceEntry, consumer: &ServiceEntry) -> Option<BuiltPair> {
    let (pseudo_method, identity) = join_identity(&producer.entry.key)?;
    let protocol = probe_protocol(&producer.entry.key);
    // Socket/pubsub direction inverts regardless of manifest kind; the
    // sidecar's direction table keys on `both` for them.
    let type_kind = match (protocol, producer.entry.type_kind) {
        (ProbeProtocol::Socket | ProbeProtocol::Pubsub, _) => ProbeTypeKind::Both,
        (_, ManifestTypeKind::Request) => ProbeTypeKind::Request,
        (_, ManifestTypeKind::Response) => ProbeTypeKind::Response,
    };

    // Unique, deterministic pair key: both aliases embed the operation key,
    // role, kind, and (consumer-side) call site.
    let pair_key = format!(
        "{}/{}~{}/{}",
        producer.service_id,
        producer.entry.type_alias,
        consumer.service_id,
        consumer.entry.type_alias
    );

    // The ONLY pre-probe unverifiable is a side that literally has no v2
    // capture surface (older scan or capture degraded — re-scan it). The
    // manifest `type_state` is deliberately NOT consulted: it records the v1
    // (pre-capture) resolution, which leaves an inline-literal producer/
    // consumer response `Unknown` even when the v2 capture surface fully
    // resolved that alias (self-check ok). `check_v2` reads the actual surface
    // and is the sole authority on resolved-ness — an alias that baked to
    // `any`/`unknown` (or is absent from the surface) is caught by its own
    // IsAny/IsUnknown gate (`gate_caught_baked_any` / import error →
    // unverifiable) and can never read compatible. Gating on the stale
    // `type_state` instead dropped real, resolvable, mutually-compatible edges
    // to "not compared" (the order→notification verdict gap).
    let pre_verdict_side = if !producer.has_surface {
        Some(VerdictSide::Producer)
    } else if !consumer.has_surface {
        Some(VerdictSide::Consumer)
    } else {
        None
    };
    let pre_verdict = if !producer.has_surface {
        Some(no_surface_pre_verdict("producer", producer))
    } else if !consumer.has_surface {
        Some(no_surface_pre_verdict("consumer", consumer))
    } else {
        no_request_body_pre_verdict(protocol, producer, consumer)
    };

    // carrick#2054: a response the handler chooses by a field of the
    // incoming message is judged against the case the call states. The pair
    // keeps the published alias's key, so its verdict lands where every other
    // verdict for this call does.
    let mut probed_alias = producer.entry.type_alias.clone();
    let mut producer_expanded = producer.entry.expanded_definition.clone();
    let mut producer_unwidened = producer.entry.unwidened_definition.clone();
    let mut unstated_mode = None;
    let mut unwidened_out_of_budget = false;
    if producer.entry.type_kind == ManifestTypeKind::Response {
        unwidened_out_of_budget = producer.entry.unwidened_out_of_budget;
        match select_mode(
            producer.entry.response_modes.as_ref(),
            &consumer.entry.stated_values,
        ) {
            ModeSelection::NoModes => {}
            ModeSelection::Narrowed(case, expanded) => {
                probed_alias = case.alias.clone();
                producer_expanded = Some(expanded.to_string());
                producer_unwidened = None;
                // The case's own text is judged; the reading was never used.
                unwidened_out_of_budget = false;
            }
            ModeSelection::Unstated(reason) => unstated_mode = Some(reason),
        }
    } else if protocol == ProbeProtocol::Http {
        // carrick#2011: an http request body is the consumer's to send, and
        // the check reads the consumer's unwidened reading of it.
        unwidened_out_of_budget = consumer.entry.unwidened_out_of_budget;
    }

    // carrick#4403: a GraphQL producer response is read with its service's
    // SDL type table, from the root field its entry names.
    let graphql_root = (protocol == ProbeProtocol::Graphql
        && producer.entry.type_kind == ManifestTypeKind::Response)
        .then(|| producer.entry.graphql_root.clone())
        .flatten();
    let producer_graphql_types = graphql_root
        .as_ref()
        .and(producer.graphql_types)
        .map(|types| {
            use sha2::{Digest, Sha256};
            format!(
                "{:x}",
                Sha256::digest(serde_json::to_vec(types).unwrap_or_default())
            )
        });

    Some(BuiltPair {
        spec: CheckPairSpec {
            pair_key,
            protocol,
            type_kind,
            producer: CheckPairEndpoint {
                service_name: producer.service_id.to_string(),
                alias: probed_alias,
            },
            consumer: CheckPairEndpoint {
                service_name: consumer.service_id.to_string(),
                alias: consumer.entry.type_alias.clone(),
            },
            topic: match &producer.entry.key {
                OperationKey::Pubsub { topic } => Some(topic.clone()),
                _ => None,
            },
            // The router's transformer is the producer's: its row decides.
            procedure: producer.procedure,
            graphql_root: graphql_root.clone(),
        },
        pseudo_method,
        identity,
        consumer_file: consumer.entry.file_path.clone(),
        consumer_line: consumer.entry.line_number,
        type_kind: producer.entry.type_kind,
        producer_alias: producer.entry.type_alias.clone(),
        consumer_alias: consumer.entry.type_alias.clone(),
        producer_service: producer.service_id.to_string(),
        consumer_service: consumer.service_id.to_string(),
        pre_verdict,
        pre_verdict_side,
        producer_expanded,
        producer_unwidened,
        consumer_expanded: consumer.entry.expanded_definition.clone(),
        unstated_mode,
        unwidened_out_of_budget,
        producer_surface_hash: None,
        consumer_surface_hash: None,
        producer_graphql_types,
        consumer_procedure: false,
    })
}

/// The note a pair both of whose sides are decided to carry no request body
/// is stored with. It is read through the MCP tools, and says why no probe ran.
pub(crate) const NO_BODY_EITHER_SIDE_NOTE: &str =
    "the call writes no body key, and the route's handler reads no body";

/// Whether a pair is decided over a request body that is not there.
///
/// Both sides publish the literal `unknown` whether the inferrer decided there
/// is no body or could not read one, so the probe cannot tell them apart. The
/// decision lives in the manifest entry's root `any_provenance`: the reason
/// `no_request_body`, on a type that is absent or a bare top type
/// (carrick#2674). A root reason beside a printed shape is not a decision.
fn decided_no_request_body(entry: &TypeManifestEntry) -> bool {
    entry
        .expanded_definition
        .as_deref()
        .is_none_or(text_is_bare_top_type)
        && entry
            .any_provenance
            .iter()
            .any(|p| p.path.is_empty() && p.reason == "no_request_body")
}

/// The pre-verdict of an HTTP request pair over a body that is not there
/// (carrick#2674): both sides decided "no body" is compatible. Every other
/// mix is probed as before. A call decided "no body" against a route whose
/// request type requires one is not judged here: the index does not record
/// whether that type was read from a declared contract or misread, so an
/// incompatible verdict would rest on a guess.
fn no_request_body_pre_verdict(
    protocol: ProbeProtocol,
    producer: &ServiceEntry,
    consumer: &ServiceEntry,
) -> Option<PreVerdict> {
    (protocol == ProbeProtocol::Http
        && producer.entry.type_kind == ManifestTypeKind::Request
        && decided_no_request_body(consumer.entry)
        && decided_no_request_body(producer.entry))
    .then_some(PreVerdict::NoBodyEitherSide)
}

/// Materialize every artifact-carrying service's stub into `dest_root` and
/// return the check inputs. Stub dir names are keyed on the sanitized
/// service id (collisions suffixed) so two services of one monorepo can
/// never clobber each other's stub.
pub(crate) fn materialize_stubs(stubs: &[JudgeStub<'_>], dest_root: &Path) -> Vec<CheckStubInput> {
    let mut used: HashMap<String, usize> = HashMap::new();
    let mut inputs = Vec::new();
    for stub in stubs {
        let service_id = stub.service_id;
        let base = service_id.replace(['/', '\\'], "_");
        let dir_name = match used.entry(base.clone()) {
            std::collections::hash_map::Entry::Occupied(mut e) => {
                let n = e.get_mut();
                *n += 1;
                format!("{base}_{n}")
            }
            std::collections::hash_map::Entry::Vacant(e) => {
                e.insert(0);
                base
            }
        };
        let dest = dest_root.join(dir_name);
        if let Err(e) = stub.artifact.materialize(&dest) {
            warn!("failed to materialize stub for {}: {}", service_id, e);
            continue;
        }
        inputs.push(CheckStubInput {
            service_name: service_id.to_string(),
            stub_dir: dest.to_string_lossy().into_owned(),
            graphql_types: stub.graphql_types.cloned(),
        });
    }
    inputs
}

/// The folder one `check --changed` keeps its finished judge answers in. The
/// re-scan and the re-join are two processes that judge the same input; each
/// is handed this folder, so the second takes the first's answer. Unset
/// everywhere else, where nothing is kept.
pub(crate) const JUDGE_ANSWERS_ENV: &str = "CARRICK_JUDGE_ANSWERS_DIR";

/// Whole-input key of one judge run: the sidecar build, every stub's service
/// name and file contents (not its temp path or its place in the list), and
/// the pair specs. Any
/// difference in any of them is a different key.
fn judge_key(build_key: &str, stubs: &[CheckStubInput], specs: &[CheckPairSpec]) -> Option<String> {
    use sha2::{Digest, Sha256};
    fn walk(dir: &Path, out: &mut Vec<PathBuf>) -> std::io::Result<()> {
        for entry in std::fs::read_dir(dir)? {
            let path = entry?.path();
            if path.is_dir() {
                walk(&path, out)?;
            } else {
                out.push(path);
            }
        }
        Ok(())
    }
    let mut h = Sha256::new();
    let mut put = |bytes: &[u8]| {
        h.update((bytes.len() as u64).to_le_bytes());
        h.update(bytes);
    };
    put(build_key.as_bytes());
    put(&(stubs.len() as u64).to_le_bytes());
    // The two runs list the same stubs in different orders; the workspace
    // names each by service, so the order is not part of the input.
    let mut ordered: Vec<&CheckStubInput> = stubs.iter().collect();
    ordered.sort_by(|a, b| a.service_name.cmp(&b.service_name));
    for stub in ordered {
        put(stub.service_name.as_bytes());
        let root = Path::new(&stub.stub_dir);
        let mut files = Vec::new();
        walk(root, &mut files).ok()?;
        files.sort();
        put(&(files.len() as u64).to_le_bytes());
        for file in files {
            let rel = file.strip_prefix(root).ok()?.to_string_lossy().into_owned();
            put(rel.as_bytes());
            put(&std::fs::read(&file).ok()?);
        }
        // The GraphQL type table rides beside the stub, not in it (carrick#4403).
        put(serde_json::to_string(&stub.graphql_types).ok()?.as_bytes());
    }
    put(serde_json::to_string(specs).ok()?.as_bytes());
    Some(format!("{:x}", h.finalize()))
}

/// Run `judge` unless an identical input already got a finished answer in
/// the folder `dir` names (from [`JUDGE_ANSWERS_ENV`]; `None` keeps nothing).
/// Only a check that ran to the end is
/// kept; a failed one is judged again. An input that cannot be keyed, or an
/// answer that cannot be read back, is judged, never guessed.
fn judge_once_in(
    dir: Option<&Path>,
    build_key: &str,
    stubs: &[CheckStubInput],
    specs: &[CheckPairSpec],
    judge: impl FnOnce() -> Result<CheckV2Result, SidecarError>,
) -> Result<CheckV2Result, SidecarError> {
    let Some(dir) = dir else {
        return judge();
    };
    let Some(key) = judge_key(build_key, stubs, specs) else {
        return judge();
    };
    let kept = dir.join(format!("{key}.json"));
    if let Some(answer) = std::fs::read(&kept)
        .ok()
        .and_then(|bytes| serde_json::from_slice::<CheckV2Result>(&bytes).ok())
    {
        debug!("v2 check: identical input already judged (key {key}); reusing its answer");
        return Ok(answer);
    }
    debug!("v2 check: no kept answer for key {key}; judging");
    let result = judge()?;
    if !result.success || result.compiler_end.is_some() {
        debug!(
            "v2 check: answer for key {key} not kept (success {}, compiler end {:?})",
            result.success, result.compiler_end
        );
    } else {
        // Written whole and renamed in, so a process that reads while the
        // other writes never sees half an answer.
        let staged = dir.join(format!("{key}.{}.tmp", std::process::id()));
        let wrote = std::fs::create_dir_all(dir)
            .and_then(|()| std::fs::write(&staged, serde_json::to_vec(&result).unwrap_or_default()))
            .and_then(|()| std::fs::rename(&staged, &kept));
        if let Err(e) = wrote {
            debug!("v2 check: could not keep the answer: {e}");
        }
    }
    Ok(result)
}

/// Name of the variable that makes a judge run a second time over the first
/// k probing pairs, to time a smaller judge (carrick#1047). Its verdicts are
/// discarded; unset, nothing extra runs.
pub(crate) const JUDGE_TIMING_SAMPLE_ENV: &str = "CARRICK_JUDGE_TIMING_SAMPLE";

/// The time `run_check` spent before the judge, in milliseconds.
#[derive(Debug, Clone, Copy, Default)]
struct PreJudgeMs {
    build_and_hash: u64,
    stubs: u64,
}

/// What a timed judge reports besides the answer: the time before it, and
/// how many pairs a timing sample re-judges (`None`: no sample).
#[derive(Debug, Clone, Copy, Default)]
struct JudgeTiming {
    before: PreJudgeMs,
    sample: Option<usize>,
}

/// The `v2 check timing` log line. Agent- and log-facing only: it carries
/// counts and times, no paths.
fn judge_timing_line(
    before: PreJudgeMs,
    key_ms: u64,
    phases: Option<crate::services::type_sidecar::CheckPhaseMs>,
    pairs: usize,
    stubs: usize,
    sample: Option<usize>,
) -> String {
    let phase = |pick: fn(&crate::services::type_sidecar::CheckPhaseMs) -> u64| {
        phases
            .as_ref()
            .map_or("n/a".to_string(), |p| format!("{} ms", pick(p)))
    };
    let sampled = sample.map_or(String::new(), |k| format!("sample {k}, "));
    format!(
        "v2 check timing: build+hash {} ms, stubs {} ms, key {} ms, assemble {}, probes {}, install {}, tsc {}, probe program {}, classify {} ({sampled}{pairs} pairs, {stubs} stubs)",
        before.build_and_hash,
        before.stubs,
        key_ms,
        phase(|p| p.assemble),
        phase(|p| p.probes),
        phase(|p| p.install),
        phase(|p| p.tsc),
        phase(|p| p.probe_program),
        phase(|p| p.classify),
    )
}

/// The ceiling on how many probing pairs a kept answer could ever serve: the
/// ones whose both sides carry a surface hash.
fn hash_ceiling_line(probing: &[&BuiltPair]) -> String {
    let hashed = probing
        .iter()
        .filter(|p| p.producer_surface_hash.is_some() && p.consumer_surface_hash.is_some())
        .count();
    format!(
        "{hashed} of {} probing pair(s) carry both side hashes",
        probing.len()
    )
}

/// The first `k` of `specs` by pair key.
fn timing_sample(specs: &[CheckPairSpec], k: usize) -> Vec<CheckPairSpec> {
    let mut sorted: Vec<CheckPairSpec> = specs.to_vec();
    sorted.sort_by(|a, b| a.pair_key.cmp(&b.pair_key));
    sorted.truncate(k);
    sorted
}

/// The judge over `specs`, logging where its time went. When `sample` is set,
/// it then runs `check` again over the first k specs, with every stub, only
/// to log that run's timing; the sample's answer is dropped, so nothing
/// downstream can read it. The returned answer is the first run's.
fn judge_timed(
    kept_dir: Option<&Path>,
    build_key: &str,
    stubs: &[CheckStubInput],
    specs: &[CheckPairSpec],
    timing: JudgeTiming,
    emit: impl Fn(&str),
    check: impl Fn(&[CheckPairSpec]) -> Result<CheckV2Result, SidecarError>,
) -> Result<CheckV2Result, SidecarError> {
    use std::cell::Cell;
    let ran_ms: Cell<Option<u64>> = Cell::new(None);
    let started = std::time::Instant::now();
    let result = judge_once_in(kept_dir, build_key, stubs, specs, || {
        let run = std::time::Instant::now();
        let answer = check(specs);
        ran_ms.set(Some(run.elapsed().as_millis() as u64));
        answer
    });
    let JudgeTiming { before, sample } = timing;
    if result.is_ok() {
        // Time outside the compiler engine's own run: the key over every
        // stub's files, and writing the kept answer. A reused kept answer
        // was judged by an earlier process, so its phases are not this
        // run's and are not printed.
        let ran = ran_ms.get();
        let key_ms = (started.elapsed().as_millis() as u64).saturating_sub(ran.unwrap_or(0));
        let phases = ran.and_then(|_| result.as_ref().ok().and_then(|a| a.phase_ms));
        emit(&judge_timing_line(
            before,
            key_ms,
            phases,
            specs.len(),
            stubs.len(),
            None,
        ));
    }
    if let Some(k) = sample.filter(|k| *k > 0 && !specs.is_empty()) {
        let subset = timing_sample(specs, k);
        // The sample's verdicts are dropped on purpose.
        if let Ok(answer) = check(&subset) {
            emit(&judge_timing_line(
                PreJudgeMs::default(),
                0,
                answer.phase_ms,
                subset.len(),
                stubs.len(),
                Some(k),
            ));
        }
    }
    result
}

/// Run the v2 check over the built pairs and produce the analyzer's pair
/// outcomes. Pairs with a pre-set verdict (no surface / unresolved side)
/// never reach the sidecar. A check that failed part way (an install, an
/// abnormal tsc) still returns each pair's verdict: the pairs it stopped are
/// unverifiable and say why, and the pairs the capture had already decided
/// keep that verdict. Only when the sidecar returns no verdicts at all does
/// every probing pair degrade to unverifiable with the failure as the reason.
/// Never fatal to the scan, and never read as compatible.
///
/// A pull request run passes `settle` (carrick#3104): a pair it settles takes
/// main's stored outcome, and is neither judged, retyped nor passed through
/// the post-passes, which main's outcome has already been through.
pub(crate) fn run_check(
    sidecar: &TypeSidecar,
    all_repo_data: &[CloudRepoData],
    local_consumers: &LocalConsumers,
    settle: Option<&super::pair_settle::SettleFrom>,
) -> Vec<PairCheckOutcome> {
    let run_started = std::time::Instant::now();
    let all_pairs = build_check_pairs(all_repo_data);
    if all_pairs.is_empty() {
        return Vec::new();
    }
    let mut settled: Vec<PairCheckOutcome> = Vec::new();
    let mut settled_pairs: Vec<BuiltPair> = Vec::new();
    // `CARRICK_JOIN_SETTLE=verify`: the settled pairs the join judges as well,
    // only to count where its judge and the stored outcome differ.
    let mut verify_keys: HashSet<String> = HashSet::new();
    let mut pairs: Vec<BuiltPair> = match settle {
        Some(settle) => {
            let total = all_pairs.len();
            let mut pairs = Vec::with_capacity(total);
            let mut reached = 0usize;
            let mut misses: BTreeMap<super::pair_settle::JoinMiss, usize> = BTreeMap::new();
            for pair in all_pairs {
                let found = match settle.side() {
                    super::pair_settle::SettleSide::Join => match settle.join_settled(&pair) {
                        Ok(stored) => Some((stored, super::pair_settle::Settled::ThisRun)),
                        Err(miss) => {
                            *misses.entry(miss).or_default() += 1;
                            None
                        }
                    },
                    _ => settle.settled(&pair),
                };
                match found {
                    Some((stored, how)) => {
                        if how == super::pair_settle::Settled::SameJudgeInput {
                            reached += 1;
                        }
                        settled.push(stored_outcome(&pair, stored));
                        if settle.verifies() {
                            verify_keys.insert(pair.spec.pair_key.clone());
                            pairs.push(pair);
                        } else {
                            settled_pairs.push(pair);
                        }
                    }
                    None => pairs.push(pair),
                }
            }
            match settle.side() {
                super::pair_settle::SettleSide::Join => {
                    let not: Vec<String> = misses
                        .iter()
                        .map(|(miss, count)| format!("{} {count}", miss.as_str()))
                        .collect();
                    info!(
                        "join settle: {} of {total} pairs taken from the scans' stored outcomes; \
                         {} not: {}",
                        settled.len(),
                        total - settled.len(),
                        if not.is_empty() {
                            "none".to_string()
                        } else {
                            not.join(", ")
                        }
                    );
                }
                super::pair_settle::SettleSide::PullRequest => {
                    info!(
                        "type_reach: {} of {total} pairs settled from main",
                        settled.len()
                    );
                    info!(
                        "type_reach: {reached} settled with a reached side whose judge input is main's"
                    );
                }
                super::pair_settle::SettleSide::MainSide => info!(
                    "main side: {} of {total} pairs taken from main's stored outcomes",
                    settled.len()
                ),
            }
            pairs
        }
        None => all_pairs,
    };

    let Judged {
        mut outcomes,
        mut unresolved_sides,
    } = judge_pairs(
        sidecar,
        &judge_stubs(all_repo_data),
        &pairs,
        local_consumers,
        run_started,
    );
    if !verify_keys.is_empty() {
        let (judged_again, kept): (Vec<_>, Vec<_>) = outcomes
            .into_iter()
            .partition(|outcome| verify_keys.contains(&outcome.pair_key));
        outcomes = kept;
        log_join_settle_differences(&settled, &judged_again);
        let (verified, unsettled): (Vec<_>, Vec<_>) = pairs
            .into_iter()
            .partition(|pair| verify_keys.contains(&pair.spec.pair_key));
        pairs = unsettled;
        settled_pairs = verified;
        unresolved_sides.retain(|key, _| !verify_keys.contains(key));
    }
    let settled_keys: HashSet<String> = settled.iter().map(|o| o.pair_key.clone()).collect();
    outcomes.append(&mut settled);

    // Deterministic order for every downstream consumer.
    outcomes.sort_by(|a, b| a.pair_key.cmp(&b.pair_key));
    record_pair_verdicts(
        &outcomes,
        pairs.iter().chain(&settled_pairs),
        local_consumers,
        &unresolved_sides,
        &settled_keys,
    );
    log_unresolved_pairs(
        &outcomes,
        pairs.iter().chain(&settled_pairs),
        local_consumers,
    );
    outcomes
}

/// One service's capture stub, as the judge reads it: the fields
/// [`materialize_stubs`] writes into the check workspace. A scan's services
/// map onto it from their repo data ([`judge_stubs`]); the matched-pair pass
/// builds it from the stubs it captured itself.
pub(crate) struct JudgeStub<'a> {
    pub service_id: &'a str,
    pub artifact: &'a CaptureStubArtifact,
    pub graphql_types: Option<&'a crate::graphql::GraphqlTypes>,
}

/// What [`judge_pairs`] decided: one outcome per pair that reached it, and
/// which side's type left each unresolved verdict unresolved.
pub(crate) struct Judged {
    pub outcomes: Vec<PairCheckOutcome>,
    pub unresolved_sides: HashMap<String, VerdictSide>,
}

/// The stubs a scan's judge reads: every artifact-carrying service whose
/// artifact is the current version, in repo order.
pub(crate) fn judge_stubs(all_repo_data: &[CloudRepoData]) -> Vec<JudgeStub<'_>> {
    all_repo_data
        .iter()
        .filter_map(|repo| {
            let artifact = repo.capture_stub.as_ref()?;
            (artifact.artifact_version == CAPTURE_ARTIFACT_VERSION).then(|| JudgeStub {
                service_id: repo
                    .service_name
                    .as_deref()
                    .unwrap_or(repo.repo_name.as_str()),
                artifact,
                graphql_types: repo.graphql_types.as_ref(),
            })
        })
        .collect()
}

/// The one judge: pairs with a pre-set verdict never reach the sidecar, the
/// rest go through `check_v2` over `stubs`, then the retype of the consumer
/// calls `local_consumers` holds, then the post-passes (unstated modes, the
/// spent unwidened reading, same-service mismatches). `run_check` and the
/// matched-pair pass both end here, so there is one answer to "is this a
/// break". `run_started` is when the caller began, for the pre-judge timing
/// line.
pub(crate) fn judge_pairs(
    sidecar: &TypeSidecar,
    stubs: &[JudgeStub<'_>],
    pairs: &[BuiltPair],
    local_consumers: &LocalConsumers,
    run_started: std::time::Instant,
) -> Judged {
    let mut outcomes: Vec<PairCheckOutcome> = Vec::new();
    // Which side's type left a pair unresolved, as the check returned it: the
    // outcome does not carry it, the run's record of the pair does.
    let mut unresolved_sides: HashMap<String, VerdictSide> = HashMap::new();
    // Pairs whose CONSUMER side left the verdict unresolved: the ones the
    // retype check can judge from the consumer's own code (carrick#1491).
    let mut consumer_blamed: HashSet<String> = HashSet::new();
    let mut probing: Vec<&BuiltPair> = Vec::new();
    for pair in pairs {
        if pair.pre_verdict_side == Some(VerdictSide::Consumer) {
            consumer_blamed.insert(pair.spec.pair_key.clone());
        }
        if let Some(pre_verdict) = &pair.pre_verdict {
            outcomes.push(pre_verdict_outcome(pair, pre_verdict));
        } else {
            probing.push(pair);
        }
    }

    if !probing.is_empty() {
        let unique = format!(
            "carrick-check-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        );
        let workspace_parent = std::env::temp_dir().join(unique);
        let before_stubs = run_started.elapsed().as_millis() as u64;
        let stubs_started = std::time::Instant::now();
        let stubs = materialize_stubs(stubs, &workspace_parent);
        let before = PreJudgeMs {
            build_and_hash: before_stubs,
            stubs: stubs_started.elapsed().as_millis() as u64,
        };
        info!("{}", hash_ceiling_line(&probing));
        let specs: Vec<CheckPairSpec> = probing.iter().map(|p| p.spec.clone()).collect();

        // Read around the check: its compiler is a child of the sidecar, in
        // this process's cgroup (carrick#2208).
        let oom_kills_before = crate::services::type_sidecar::cgroup_oom_kills();
        let check_result = if stubs.is_empty() {
            Err(crate::services::type_sidecar::SidecarError::CheckFailed(
                "no capture stubs available".to_string(),
            ))
        } else {
            let sample = std::env::var(JUDGE_TIMING_SAMPLE_ENV)
                .ok()
                .and_then(|v| v.trim().parse::<usize>().ok());
            let kept_dir = std::env::var_os(JUDGE_ANSWERS_ENV).map(PathBuf::from);
            judge_timed(
                kept_dir.as_deref(),
                &sidecar.build_key(),
                &stubs,
                &specs,
                JudgeTiming { before, sample },
                |line| info!("{line}"),
                |s| sidecar.check_v2(&stubs, s),
            )
        };
        let oom_kills_rose = crate::services::type_sidecar::oom_kills_rose(
            oom_kills_before,
            crate::services::type_sidecar::cgroup_oom_kills(),
        );

        match check_result {
            Ok(result) => {
                if !result.success {
                    warn!(
                        "v2 check failed; each pair keeps the verdict the sidecar returned: {}",
                        result.errors.join("; ")
                    );
                }
                // The check's compiler died of memory: recorded for the run,
                // as a sidecar process's death is (carrick#2208).
                let memory_death = result
                    .compiler_end
                    .as_ref()
                    .and_then(|end| Some((end, end.memory_death(oom_kills_rose)?)));
                let memory_died = memory_death.is_some();
                if let Some((end, kind)) = memory_death {
                    warn!(
                        "the check's type checker died of memory ({:?}, heap-limit line on stderr)",
                        end.signal
                    );
                    crate::scan_health::record_type_memory_death(kind, end.heap_cap_mb);
                }
                if let Some(line) = foreign_gate_line(&result.verdicts) {
                    info!("{line}");
                }
                let by_key: BTreeMap<&str, &crate::services::type_sidecar::CheckVerdict> = result
                    .verdicts
                    .iter()
                    .map(|v| (v.pair_key.as_str(), v))
                    .collect();
                let probed_from = outcomes.len();
                for pair in &probing {
                    match by_key.get(pair.spec.pair_key.as_str()) {
                        Some(verdict) => {
                            if let Some(side) = verdict.unresolved_side {
                                unresolved_sides.insert(pair.spec.pair_key.clone(), side);
                            }
                            if consumer_to_blame(verdict) {
                                consumer_blamed.insert(pair.spec.pair_key.clone());
                            }
                            let outcome = outcome_for(
                                pair,
                                verdict.bucket,
                                verdict.gate.clone(),
                                verdict.diagnostic.clone(),
                                verdict.resolved,
                                verdict.unresolved_reason.clone(),
                                verdict.notes.clone(),
                            );
                            outcomes.push(if run_caused(result.success, verdict.gate.as_deref()) {
                                not_judged(outcome)
                            } else {
                                outcome
                            })
                        }
                        None => outcomes.push(not_judged(outcome_for(
                            pair,
                            VerdictBucket::Unverifiable,
                            None,
                            Some("the check returned no verdict for this pair".to_string()),
                            false,
                            Some("the check returned no verdict for this pair".to_string()),
                            Vec::new(),
                        ))),
                    }
                }
                // Every verdict of a check whose compiler died of memory says
                // how the run went as much as what the types are.
                if memory_died {
                    for outcome in &mut outcomes[probed_from..] {
                        outcome.judged = false;
                    }
                }
                debug!(
                    "v2 check: {} pair(s) probed, {} pre-verdicted, ts {}",
                    probing.len(),
                    outcomes.len() - probing.len(),
                    result.ts_version
                );
            }
            Err(e) => {
                warn!(
                    "v2 check returned no verdicts; all probing pairs degrade to unverifiable: {}",
                    e
                );
                let reason = format!("type check did not run: {}", e);
                for pair in &probing {
                    outcomes.push(not_judged(outcome_for(
                        pair,
                        VerdictBucket::Unverifiable,
                        None,
                        Some(reason.clone()),
                        false,
                        Some(reason.clone()),
                        Vec::new(),
                    )));
                }
            }
        }

        let _ = std::fs::remove_dir_all(&workspace_parent);
    }

    // carrick#3135: a pair the judge leaves to the consumer may be retyped,
    // which reads the consumer's own file: no hash covers that.
    for outcome in &mut outcomes {
        outcome.left_to_consumer = consumer_blamed.contains(&outcome.pair_key);
    }
    let retype_started = std::time::Instant::now();
    let procedure_judged = retype_consumer_calls(
        sidecar,
        pairs,
        &consumer_blamed,
        local_consumers,
        &mut outcomes,
    );
    let retype_ms = retype_started.elapsed().as_millis() as u64;
    let passes_started = std::time::Instant::now();
    abstain_on_unstated_modes(pairs, &mut outcomes);
    abstain_on_unwidened_out_of_budget(pairs, &mut outcomes);
    hold_back_same_service_mismatches(&mut outcomes, &procedure_judged);
    info!(
        "v2 check after-judge timing: retype {retype_ms} ms, post-passes {} ms",
        passes_started.elapsed().as_millis()
    );
    Judged {
        outcomes,
        unresolved_sides,
    }
}

/// The gate a mismatch against a response whose case the call does not
/// state is stamped with (carrick#2054).
const UNSTATED_MODE_GATE: &str = "producer:mode";

/// Publish every pair [`BuiltPair::unstated_mode`] marks that the check found
/// incompatible as unverifiable, with the pair's reason (carrick#2054).
///
/// The producer's handler sends a different body for each value of a field
/// of the incoming message, and the call states no value that picks one, so
/// the pair was judged against the union of them all. A read that fails
/// against that union may be a read of the case this call receives: not a
/// break anyone can act on. A compatible pair holds for every case and is
/// kept. Like [`hold_back_same_service_mismatches`], what the check found
/// stays as the outcome's `diagnostic` for the run log only.
fn abstain_on_unstated_modes(pairs: &[BuiltPair], outcomes: &mut [PairCheckOutcome]) {
    let unstated: HashMap<&str, &str> = pairs
        .iter()
        .filter_map(|pair| Some((pair.spec.pair_key.as_str(), pair.unstated_mode.as_deref()?)))
        .collect();
    for outcome in outcomes.iter_mut() {
        if outcome.bucket != VerdictBucket::Incompatible {
            continue;
        }
        let Some(reason) = unstated.get(outcome.pair_key.as_str()) else {
            continue;
        };
        outcome.bucket = VerdictBucket::Unverifiable;
        outcome.gate = Some(UNSTATED_MODE_GATE.to_string());
        outcome.diagnostic = outcome.diagnostic.take().filter(|found| !found.is_empty());
        outcome.resolved = false;
        outcome.unresolved_reason = Some((*reason).to_string());
        outcome.notes.clear();
        outcome.consumer_reads.clear();
    }
}

/// The gate a mismatch judged without the producer's unwidened reading,
/// because the sidecar ran out of time to make it, is stamped with
/// (carrick#2100).
const UNWIDENED_OUT_OF_BUDGET_GATE: &str = "producer:unwidened_out_of_budget";

/// Why such a mismatch is not reported. Read on the run log's "Types not
/// verified" lines.
pub(crate) const UNWIDENED_OUT_OF_BUDGET_REASON: &str = "the producer's response was judged with its literal values widened (for example `string` for `\"ready\"`), because reading them ran out of time on this scan";

/// The same, for a consumer's request body (carrick#2011).
const CONSUMER_UNWIDENED_OUT_OF_BUDGET_GATE: &str = "consumer:unwidened_out_of_budget";

/// Why a request mismatch judged without the consumer's unwidened reading is
/// not reported (carrick#2011).
pub(crate) const CONSUMER_UNWIDENED_OUT_OF_BUDGET_REASON: &str = "the consumer's request body was judged with its literal values widened (for example `string` for `\"open\"`), because reading them ran out of time on this scan";

/// Publish every pair [`BuiltPair::unwidened_out_of_budget`] marks that the
/// check found incompatible as unverifiable (carrick#2100).
///
/// The producer's handler returns literals the compiler widened, and the
/// reading that keeps them ran out of its time budget, so the pair was judged
/// on the widened type alone: `status: string` against a consumer that
/// expects `"ready"`. That mismatch says how loaded the machine was, not
/// what the handler sends. A compatible pair holds for the narrower type too
/// and is kept. What the check found stays as the outcome's `diagnostic`, as
/// in [`abstain_on_unstated_modes`].
fn abstain_on_unwidened_out_of_budget(pairs: &[BuiltPair], outcomes: &mut [PairCheckOutcome]) {
    let marked: HashMap<&str, ProbeTypeKind> = pairs
        .iter()
        .filter(|pair| pair.unwidened_out_of_budget)
        .map(|pair| (pair.spec.pair_key.as_str(), pair.spec.type_kind))
        .collect();
    for outcome in outcomes.iter_mut() {
        if outcome.bucket != VerdictBucket::Incompatible {
            continue;
        }
        let Some(kind) = marked.get(outcome.pair_key.as_str()) else {
            continue;
        };
        let (gate, reason) = if *kind == ProbeTypeKind::Request {
            (
                CONSUMER_UNWIDENED_OUT_OF_BUDGET_GATE,
                CONSUMER_UNWIDENED_OUT_OF_BUDGET_REASON,
            )
        } else {
            (UNWIDENED_OUT_OF_BUDGET_GATE, UNWIDENED_OUT_OF_BUDGET_REASON)
        };
        outcome.bucket = VerdictBucket::Unverifiable;
        outcome.gate = Some(gate.to_string());
        outcome.diagnostic = outcome.diagnostic.take().filter(|found| !found.is_empty());
        outcome.resolved = false;
        outcome.unresolved_reason = Some(reason.to_string());
        outcome.notes.clear();
        outcome.consumer_reads.clear();
    }
}

/// Why a same-service half the check found incompatible is published as
/// unverifiable (carrick#1945). The cloud's readers quote it, so it is one
/// sentence, stated once.
pub(crate) const SAME_SERVICE_MISMATCH_NOT_REPORTED: &str =
    "a mismatch between a call and a route of its own service, which Carrick does not report yet";

/// The gate a held-back same-service mismatch is stamped with.
const SAME_SERVICE_GATE: &str = "same_service";

/// The gates that mark a mismatch held back on purpose or for want of time,
/// not by what the two types are: no pair-judge answer touches them (D8).
pub(crate) const HELD_FOR_THE_RUN_GATES: [&str; 3] = [
    SAME_SERVICE_GATE,
    UNWIDENED_OUT_OF_BUDGET_GATE,
    CONSUMER_UNWIDENED_OUT_OF_BUDGET_GATE,
];

/// Publish every same-service pair the check found incompatible as
/// unverifiable, saying why ([`SAME_SERVICE_MISMATCH_NOT_REPORTED`]).
///
/// Ruled for the first release that pairs a service with itself
/// (carrick#1945): hand-checked on a one-service app, most of those
/// mismatches came from the way a route's response is read (error sends
/// joined to the success body, one handler's methods joined), not from a
/// call that breaks. Until those causes are fixed a same-service mismatch is
/// not a fact a pull request should fail on. A same-service `compatible`, an
/// unverifiable half and every pair of two services are unchanged.
///
/// What the check found stays as the outcome's `diagnostic` (carrick#2053; a
/// retype mismatch's text already names the consumer's lines), and the run
/// log prints it after the sentence. Nothing a reader of the index sees
/// changes: the stored half is unverifiable with the sentence as its reason,
/// no `reason` and no notes, because a note reaches agents and a held-back
/// mismatch is not for them. The consumer's lines are cleared as such, since
/// a finding projects them as the places of a mismatch.
///
/// Done here, on the outcomes, because every reader starts from them: the
/// stored verdict rows, the edges' `type_compatible`, and the findings a pull
/// request's output is written from.
fn hold_back_same_service_mismatches(
    outcomes: &mut [PairCheckOutcome],
    procedure_judged: &HashSet<String>,
) {
    for outcome in outcomes.iter_mut() {
        // A mismatch the procedure form finds comes from the consumer's own
        // compile against the router's type, never from the producer's
        // capture (which only guards that the call carries the output), so
        // none of carrick#1945's causes applies.
        if outcome.producer_service != outcome.consumer_service
            || outcome.bucket != VerdictBucket::Incompatible
            || procedure_judged.contains(&outcome.pair_key)
        {
            continue;
        }
        outcome.bucket = VerdictBucket::Unverifiable;
        outcome.gate = Some(SAME_SERVICE_GATE.to_string());
        outcome.diagnostic = outcome.diagnostic.take().filter(|found| !found.is_empty());
        outcome.resolved = false;
        outcome.unresolved_reason = Some(SAME_SERVICE_MISMATCH_NOT_REPORTED.to_string());
        outcome.notes.clear();
        outcome.consumer_reads.clear();
    }
}

// ===========================================================================
// Check time: retype an unresolved consumer call (carrick#1491)
// ===========================================================================

/// The locator a consumer's `call_result` inference used for one response
/// alias. Carried from the scan to the check so the retype rewrites the call
/// the consumer's published type came from, not a guess at its line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CallLocator {
    /// Absolute path.
    pub file_path: String,
    pub line_number: u32,
    pub span_start: Option<u32>,
    pub span_end: Option<u32>,
    pub expression_text: Option<String>,
    pub expression_line: Option<u32>,
    /// Why the retype abstains for this call before any rewrite, whatever the
    /// producer's type, as the consumer's own analysis read it
    /// ([`prescreen_calls`], carrick#3132). `None` when only the rewrite can
    /// decide the call, when the prescreen was not asked, and on a carried
    /// consumer's stored locator.
    pub prescreen: Option<String>,
    /// The retype's "does not reach" reason for ANY stated type that is a new
    /// object type, as the consumer's analysis read it (carrick#3158): the
    /// type argument the rewrite fills appears in the result only as a
    /// conditional's selector. It is applied only when the producer's type is
    /// one new object type ([`states_new_object_type`]); for any other type
    /// the same call can reach a slot, so the rewrite decides it. `None` on a
    /// carried consumer's stored locator.
    pub prescreen_fresh_type: Option<String>,
    /// The same abstention for a call whose result stays deferred under a free
    /// type parameter, quoting the call's own result (carrick#3165). It is
    /// applied only when the producer's text has no top-level `undefined`
    /// ([`states_no_top_level_undefined`]): a stated type that has one reaches
    /// a member of the result, so the rewrite decides it. `None` on a carried
    /// consumer's stored locator.
    pub prescreen_undefined_free: Option<String>,
    /// Set on a procedure call's locator (carrick#937): the key path of the
    /// procedure the call names. The call's own type is its router's, so the
    /// retype judges the consumer's code against it, with the call's result
    /// erased, and states no type of the producer's at the call.
    pub procedure_path: Option<String>,
}

/// A service scanned in THIS run, whose sources are on disk: the only kind of
/// consumer whose file can be type-checked. A peer's blob carries no sources.
#[derive(Debug, Clone, Default)]
pub(crate) struct LocalConsumer {
    /// The root the sidecar is initialised at for this service.
    pub root: PathBuf,
    pub tsconfig: Option<String>,
    /// Consumer response alias -> the call its type was inferred from.
    pub calls: HashMap<String, CallLocator>,
}

/// Local consumers by service id (`service_name ?? repo_name`).
pub(crate) type LocalConsumers = HashMap<String, LocalConsumer>;

/// Filled while each local service is captured and read once, at the check.
/// The capture is the only place that holds the call locators, and it runs
/// several stack frames and one retry loop away from the check, so the run
/// hands them over here rather than through every frame in between.
static LOCAL_CONSUMERS: std::sync::Mutex<Option<LocalConsumers>> = std::sync::Mutex::new(None);

/// Record a local service's consumer calls for the retype check.
pub(crate) fn record_local_consumer(service_id: &str, consumer: LocalConsumer) {
    LOCAL_CONSUMERS
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .get_or_insert_with(HashMap::new)
        .insert(service_id.to_string(), consumer);
}

/// Each service's type-reach decision in this pull request run, by service
/// id (carrick#3102), for the type stage's readers (carrick#3103 to
/// carrick#3105). Filled as each service reaches its type stage.
static TYPE_REACH: std::sync::Mutex<Option<HashMap<String, super::type_reach::ReachDecision>>> =
    std::sync::Mutex::new(None);

/// Keep a service's type-reach decision for the run.
pub(super) fn record_type_reach(service_id: &str, decision: super::type_reach::ReachDecision) {
    TYPE_REACH
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .get_or_insert_with(HashMap::new)
        .insert(service_id.to_string(), decision);
}

/// Forget every kept type-reach decision: a run starts with none, so no
/// decision of an earlier run in the process is read.
pub(super) fn clear_type_reach() {
    TYPE_REACH
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .take();
}

/// Every type-reach decision this run has kept.
pub(super) fn type_reach_decisions() -> HashMap<String, super::type_reach::ReachDecision> {
    TYPE_REACH
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .clone()
        .unwrap_or_default()
}

/// Take every recorded local consumer, leaving none.
pub(crate) fn take_local_consumers() -> LocalConsumers {
    LOCAL_CONSUMERS
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .take()
        .unwrap_or_default()
}

/// The consumer response locators among a service's inference requests.
pub(crate) fn consumer_call_locators(infer: &[InferRequestItem]) -> HashMap<String, CallLocator> {
    let mut calls = HashMap::new();
    for request in infer {
        // A call whose result label went unanswered has no body to retype
        // (carrick#4154).
        if request.infer_kind != InferKind::CallResult || request.result_unanswered {
            continue;
        }
        let Some(alias) = request.alias.as_deref() else {
            continue;
        };
        // First locator wins, as the inference join does.
        calls
            .entry(alias.to_string())
            .or_insert_with(|| CallLocator {
                file_path: request.file_path.clone(),
                line_number: request.line_number,
                span_start: request.span_start,
                span_end: request.span_end,
                expression_text: request.expression_text.clone(),
                expression_line: request.expression_line,
                prescreen: None,
                prescreen_fresh_type: None,
                prescreen_undefined_free: None,
                procedure_path: None,
            });
    }
    calls
}

/// The alias a procedure call's pair carries as its consumer side
/// (carrick#937). A procedure call publishes no consumer manifest entry: its
/// type is its router's own, so the alias only names the call in the pair key
/// and in the locator map. `None` for a call that names no procedure.
/// `repo_root` relativizes the call's path; the pair side passes ".".
pub(crate) fn procedure_call_alias(
    call: &crate::analyzer::ApiEndpointDetails,
    repo_root: &str,
) -> Option<String> {
    call.procedure.as_ref()?;
    let (method, _) = call.key.as_http()?;
    let (file, line) = crate::type_manifest::parse_file_location(&call.file_path.to_string_lossy());
    let site = crate::type_manifest::build_site_id(
        &file,
        line,
        &OperationKey::http(
            method,
            crate::mount_graph::procedure_suffix(call.procedure.as_ref()),
        ),
        repo_root,
    );
    Some(
        crate::type_manifest::build_manifest_type_alias_with_site_id(
            &call.key,
            ManifestRole::Consumer,
            ManifestTypeKind::Response,
            Some(&site),
        ),
    )
}

/// The locators of a service's procedure calls, by the alias their pairs
/// carry (carrick#937). `repo_path` is the root the calls' paths are written
/// under, `absolute_repo` the same root on disk. The first call per alias
/// wins. None is prescreened: the procedure form decides every call itself.
pub(crate) fn procedure_call_locators(
    calls: &[crate::analyzer::ApiEndpointDetails],
    repo_path: &str,
    absolute_repo: &Path,
) -> HashMap<String, CallLocator> {
    let mut found = HashMap::new();
    for call in calls {
        let (Some(alias), Some(procedure)) = (
            procedure_call_alias(call, repo_path),
            call.procedure.as_ref(),
        ) else {
            continue;
        };
        let (file, line) =
            crate::type_manifest::parse_file_location(&call.file_path.to_string_lossy());
        let relative = crate::utils::repo_relative_source_path(&file, repo_path);
        found.entry(alias).or_insert_with(|| CallLocator {
            file_path: absolute_repo.join(relative).to_string_lossy().into_owned(),
            line_number: line,
            span_start: None,
            span_end: None,
            expression_text: None,
            expression_line: None,
            prescreen: None,
            prescreen_fresh_type: None,
            prescreen_undefined_free: None,
            procedure_path: Some(procedure.path.clone()),
        });
    }
    found
}

/// Ask the consumer's own analysis which of its calls the retype abstains
/// for before any rewrite, and keep each reason on its locator (carrick#3132).
///
/// None of those reasons reads the producer's type: the call cannot be
/// located, nothing reads its result, the result escapes the file, or no
/// type can be stated at it. Decided here, a call is never sent to the
/// retype, and a consumer with no call left builds no retype program.
///
/// `sidecar` is the analysis process, scoped to the service. Every call's
/// file joins its program first, sorted, as [`retype_service`] adds them. A
/// prescreen that fails leaves every call to the retype.
pub(crate) fn prescreen_calls(
    sidecar: &TypeSidecar,
    service_id: &str,
    calls: &mut HashMap<String, CallLocator>,
    carried: usize,
) {
    use crate::services::type_sidecar::RetypePrescreenItem;
    if calls.is_empty() {
        return;
    }
    let started = std::time::Instant::now();
    let mut aliases: Vec<&String> = calls.keys().collect();
    aliases.sort();
    let items: Vec<RetypePrescreenItem> = aliases
        .iter()
        .map(|alias| {
            let call = &calls[*alias];
            RetypePrescreenItem {
                item_id: (*alias).clone(),
                file_path: call.file_path.clone(),
                line_number: call.line_number,
                span_start: call.span_start,
                span_end: call.span_end,
                expression_text: call.expression_text.clone(),
                expression_line: call.expression_line,
            }
        })
        .collect();
    let mut files: Vec<PathBuf> = items
        .iter()
        .map(|item| PathBuf::from(&item.file_path))
        .collect();
    files.sort();
    files.dedup();
    let asked_files = files.len();
    let add_started = std::time::Instant::now();
    let added = match sidecar.add_program_files(&files) {
        Ok(added) => added,
        Err(e) => {
            warn!("Prescreening {service_id}'s consumer calls for the retype failed: {e}");
            return;
        }
    };
    let add_ms = add_started.elapsed().as_millis();
    let answer_started = std::time::Instant::now();
    let answers = match sidecar.retype_prescreen(&items) {
        Ok(answers) => answers,
        Err(e) => {
            warn!("Prescreening {service_id}'s consumer calls for the retype failed: {e}");
            return;
        }
    };
    let answer_ms = answer_started.elapsed().as_millis();
    let mut decided = 0;
    let mut object_literal = 0;
    let mut undefined_free = 0;
    for answer in answers {
        if let Some(call) = calls.get_mut(&answer.item_id) {
            decided += usize::from(answer.reason.is_some());
            object_literal += usize::from(answer.fresh_type_reason.is_some());
            call.prescreen = answer.reason;
            undefined_free += usize::from(answer.undefined_free_reason.is_some());
            call.prescreen_fresh_type = answer.fresh_type_reason;
            call.prescreen_undefined_free = answer.undefined_free_reason;
        }
    }
    info!(
        "{}",
        prescreened_line(
            service_id,
            &PrescreenStats {
                decided,
                object_literal,
                undefined_free,
                calls: items.len(),
                carried,
                asked_files,
                added_files: added,
                add_ms,
                answer_ms,
                took_secs: started.elapsed().as_secs_f64(),
            },
        )
    );
}

/// What one prescreen request pair measured: counts and milliseconds only.
struct PrescreenStats {
    decided: usize,
    object_literal: usize,
    undefined_free: usize,
    calls: usize,
    carried: usize,
    asked_files: usize,
    added_files: usize,
    add_ms: u128,
    answer_ms: u128,
    took_secs: f64,
}

/// The run-log line of one prescreen. Besides the answers it splits the
/// time: files the compiler engine was asked to add, files it actually
/// added (any added file rebuilds its program), the add and answer
/// milliseconds, and how many calls this run reached or carried from main.
fn prescreened_line(service_id: &str, stats: &PrescreenStats) -> String {
    format!(
        "Prescreened {service_id}'s consumer calls: {} of {} abstain before any rewrite, {} more when the producer's type is an object literal, {} more when it has no top-level undefined, took {:.1}s (asked to add {} files, added {}, add {} ms, answer {} ms, reached {}, carried {})",
        stats.decided,
        stats.calls,
        stats.object_literal,
        stats.undefined_free,
        stats.took_secs,
        stats.asked_files,
        stats.added_files,
        stats.add_ms,
        stats.answer_ms,
        stats.calls.saturating_sub(stats.carried),
        stats.carried,
    )
}

/// The manifest entries a consumer call locator belongs to: consumer
/// response types inferred from a call's result.
fn is_consumer_call_result(entry: &TypeManifestEntry) -> bool {
    entry.role == ManifestRole::Consumer
        && entry.type_kind == ManifestTypeKind::Response
        && entry.evidence.infer_kind == InferKind::CallResult
}

/// A carried service's consumer calls, read back from its stored manifest
/// (carrick#2567). A carried service's files are byte-identical to its
/// stored commit, so a stored locator names the call the run that stored it
/// located. `repo_root` is the clone's root, which the stored paths are
/// relative to. An entry stored without a span or a call text cannot be
/// located, and is left out.
pub(crate) fn stored_call_locators(
    manifest: &[TypeManifestEntry],
    repo_root: &Path,
) -> HashMap<String, CallLocator> {
    let mut calls = HashMap::new();
    for entry in manifest.iter().filter(|e| is_consumer_call_result(e)) {
        let evidence = &entry.evidence;
        let has_span = evidence.span_start.is_some() && evidence.span_end.is_some();
        if !has_span && evidence.expression_text.is_none() {
            continue;
        }
        calls
            .entry(entry.type_alias.clone())
            .or_insert_with(|| CallLocator {
                file_path: repo_root
                    .join(&evidence.file_path)
                    .to_string_lossy()
                    .into_owned(),
                line_number: evidence.line_number,
                // A call located by text replays by its text, as it was
                // retyped. Its stored span names the node the compiler
                // engine's answer read (the call's result, `res.json()`), not
                // the call the text finds (carrick#4244).
                span_start: evidence
                    .expression_text
                    .is_none()
                    .then_some(evidence.span_start)
                    .flatten(),
                span_end: evidence
                    .expression_text
                    .is_none()
                    .then_some(evidence.span_end)
                    .flatten(),
                expression_text: evidence.expression_text.clone(),
                expression_line: evidence.expression_line,
                prescreen: None,
                prescreen_fresh_type: None,
                prescreen_undefined_free: None,
                procedure_path: None,
            });
    }
    calls
}

/// Whether the CONSUMER's type is what left this verdict unresolved, in a way
/// a retype of its call could settle. A consumer that states no contract at
/// all (it reads no body, sends a form body, reads or sends bytes,
/// carrick#1793, or reads the body as raw text, carrick#1842) has nothing to
/// compare.
///
/// A proven mismatch is never a candidate: the retype may only lift a verdict
/// that compared nothing, never downgrade one that found a break.
///
/// Nor is a consumer whose type reads another service's declaration
/// (`foreign:consumer`, carrick#1047): the retype pastes the producer's text
/// into the consumer's program, where a global that text names would bind to
/// the consumer's declaration, a second cross-service read.
fn consumer_to_blame(verdict: &crate::services::type_sidecar::CheckVerdict) -> bool {
    verdict.bucket != VerdictBucket::Incompatible
        && verdict.unresolved_side == Some(VerdictSide::Consumer)
        && !verdict.gate.as_deref().is_some_and(|gate| {
            gate.ends_with(":void")
                || gate.ends_with(":form")
                || gate.ends_with(":bytes")
                || gate.ends_with(":text")
                || gate.starts_with("foreign:")
        })
}

/// The INFO line counting the pairs whose type reads another service's
/// declaration (carrick#1047), or nothing when there are none. The pairs are
/// counted by side and by why the side could not be judged.
fn foreign_gate_line(verdicts: &[crate::services::type_sidecar::CheckVerdict]) -> Option<String> {
    use crate::services::type_sidecar::ForeignKind;
    let foreign: Vec<_> = verdicts
        .iter()
        .filter(|v| v.gate.as_deref().is_some_and(|g| g.starts_with("foreign:")))
        .collect();
    let side = |gate: &str| {
        foreign
            .iter()
            .filter(|v| v.gate.as_deref() == Some(gate))
            .count()
    };
    let kind = |kind: ForeignKind| {
        foreign
            .iter()
            .filter(|v| v.foreign_kind == Some(kind))
            .count()
    };
    (!foreign.is_empty()).then(|| {
        format!(
            "v2 check foreign: {} pair(s) read another service's declaration ({} producer, {} consumer; hits {}, budget {}, no_program {})",
            foreign.len(),
            side("foreign:producer"),
            side("foreign:consumer"),
            kind(ForeignKind::Hit),
            kind(ForeignKind::Budget),
            kind(ForeignKind::NoProgram),
        )
    })
}

/// Said on every pair the retype decided.
const RETYPE_NOTE: &str = "judged by retyping the consumer's call with the producer's response \
     type and type-checking the consumer's own code";

/// Said on every procedure pair the consumer's own code decided
/// (carrick#937).
const PROCEDURE_NOTE: &str = "judged by type-checking the consumer's code against the \
     router's type, with and without the call's result";

/// The abstention lead of a procedure pair the consumer's code did not decide.
const PROCEDURE_ABSTAIN_LEAD: &str = "type-checking the consumer's code was inconclusive";

/// The words a retype answer is stored with: the note a decided pair carries
/// and the lead of an abstention.
#[derive(Clone, Copy)]
struct RetypeForm {
    note: &'static str,
    abstain_lead: &'static str,
}

/// A stated type retyped at the consumer's call.
const STATED_FORM: RetypeForm = RetypeForm {
    note: RETYPE_NOTE,
    abstain_lead: "retyping the consumer's call did not decide it",
};

/// A procedure call judged by the consumer's own code.
const PROCEDURE_FORM: RetypeForm = RetypeForm {
    note: PROCEDURE_NOTE,
    abstain_lead: PROCEDURE_ABSTAIN_LEAD,
};

const PROCEDURE_NOT_ON_DISK: &str = "the consumer's code was not on disk in this run";
const PROCEDURE_CALL_NOT_RECORDED: &str = "the consumer's call was not recorded for the check";
const PROCEDURE_OUTPUT_UNUSABLE: &str = "the producer's output is empty or holds 'any' or \
     'unknown', so the call's result cannot be checked against it";

/// Said on a pair whose producer type is wider than what its handler returns
/// (carrick#1516), before the places the published type fails.
const PRODUCER_WIDER_NOTE: &str = "the producer's declared response is wider than what its \
     handler returns: TypeScript widened a literal the handler returns, and the consumer \
     accepts every value the handler sends";

/// The retype items to send, grouped by consumer service so each service's
/// program is built once, and the abstentions already decided. A pair
/// qualifies when it is an HTTP response pair, its CONSUMER left the verdict
/// unresolved, the consumer was scanned in this run (its file is on disk),
/// and the producer published a response type with no `any`/`unknown` in it.
///
/// A qualifying pair whose call the consumer's analysis prescreened
/// ([`prescreen_calls`]) is not sent: it abstains with that reason, as the
/// retype would have before any rewrite (carrick#3132). A producer type the
/// retype would refuse first (empty once on one line, or carrying a comment)
/// is still sent, so its reason stays the retype's own.
fn retype_items<'a>(
    pairs: &'a [BuiltPair],
    consumer_blamed: &HashSet<String>,
    local_consumers: &LocalConsumers,
) -> (BTreeMap<&'a str, Vec<RetypeItem>>, Vec<RetypeOutcome>) {
    let mut by_service: BTreeMap<&str, Vec<RetypeItem>> = BTreeMap::new();
    let mut decided = Vec::new();
    for pair in pairs {
        if !consumer_blamed.contains(&pair.spec.pair_key)
            || pair.spec.protocol != ProbeProtocol::Http
            || pair.type_kind != ManifestTypeKind::Response
        {
            continue;
        }
        // A procedure pair says why it was not judged: it is left to the
        // consumer's code, so each silent skip is a decided abstention
        // (carrick#937).
        let stop = |decided: &mut Vec<RetypeOutcome>, why: &str| {
            if pair.consumer_procedure {
                decided.push(RetypeOutcome {
                    item_id: pair.spec.pair_key.clone(),
                    outcome: RetypeVerdict::Abstain,
                    diagnostics: Vec::new(),
                    reason: Some(why.to_string()),
                    run_failed: false,
                });
            }
        };
        let Some(consumer) = local_consumers.get(&pair.consumer_service) else {
            stop(&mut decided, PROCEDURE_NOT_ON_DISK);
            continue;
        };
        let Some(call) = consumer.calls.get(&pair.consumer_alias) else {
            stop(&mut decided, PROCEDURE_CALL_NOT_RECORDED);
            continue;
        };
        let Some(producer_type) = pair
            .producer_expanded
            .as_deref()
            .filter(|text| !contains_disqualifying_top_type(text) && !text.trim().is_empty())
        else {
            stop(&mut decided, PROCEDURE_OUTPUT_UNUSABLE);
            continue;
        };
        if let Some(reason) = call
            .prescreen
            .as_deref()
            .filter(|_| retype_reads_producer_text(producer_type))
        {
            decided.push(RetypeOutcome {
                item_id: pair.spec.pair_key.clone(),
                outcome: RetypeVerdict::Abstain,
                diagnostics: Vec::new(),
                reason: Some(reason.to_string()),
                run_failed: false,
            });
            continue;
        }
        if let Some(reason) = call.prescreen_fresh_type.as_deref().filter(|_| {
            retype_reads_producer_text(producer_type) && states_new_object_type(producer_type)
        }) {
            decided.push(RetypeOutcome {
                item_id: pair.spec.pair_key.clone(),
                outcome: RetypeVerdict::Abstain,
                diagnostics: Vec::new(),
                reason: Some(reason.to_string()),
                run_failed: false,
            });
            continue;
        }
        if let Some(reason) = call.prescreen_undefined_free.as_deref().filter(|_| {
            retype_reads_producer_text(producer_type)
                && states_no_top_level_undefined(producer_type)
        }) {
            decided.push(RetypeOutcome {
                item_id: pair.spec.pair_key.clone(),
                outcome: RetypeVerdict::Abstain,
                diagnostics: Vec::new(),
                reason: Some(reason.to_string()),
                run_failed: false,
            });
            continue;
        }
        by_service
            .entry(pair.consumer_service.as_str())
            .or_default()
            .push(RetypeItem {
                item_id: pair.spec.pair_key.clone(),
                file_path: call.file_path.clone(),
                line_number: call.line_number,
                span_start: call.span_start,
                span_end: call.span_end,
                expression_text: call.expression_text.clone(),
                expression_line: call.expression_line,
                producer_type: producer_type.to_string(),
                producer_unwidened_type: pair
                    .producer_unwidened
                    .as_deref()
                    .filter(|text| {
                        !contains_disqualifying_top_type(text) && !text.trim().is_empty()
                    })
                    .map(str::to_string),
                // A procedure's wire form is unknown (carrick#4402): the
                // retype compares it as declared only, never clearing it in
                // JSON form.
                wire: !pair.spec.procedure,
                procedure_path: call.procedure_path.clone(),
            });
    }

    (by_service, decided)
}

/// Whether the retype reads past the producer's text to the call: the text
/// is not empty once on one line and carries no comment, the two checks the
/// sidecar makes before it locates the call (`Retyper.runOne`).
fn retype_reads_producer_text(text: &str) -> bool {
    let one_line = text.trim();
    let one_line = one_line.strip_suffix(';').unwrap_or(one_line).trim();
    !one_line.is_empty() && !text.contains("//") && !text.contains("/*")
}

/// Whether the producer's text is one new, non-empty object type literal, or
/// an array of one (carrick#3158): the only producer types for which a call
/// whose type argument only selects (`prescreen_fresh_type`) is known not to
/// reach its result. A non-empty literal makes a type no other type is
/// identical to, so the retype's identity test fails at every slot it reads.
/// `{}` is refused (one shared type), and so is `toJSON` (the wire form maps
/// to a type that already exists). Anything else the scan sends to the retype.
fn states_new_object_type(text: &str) -> bool {
    if text.contains("toJSON") {
        return false;
    }
    let trimmed = text.trim();
    let trimmed = trimmed.strip_suffix(';').unwrap_or(trimmed).trim();
    let chars: Vec<char> = trimmed.chars().collect();
    // One pair of wrapping parentheses.
    let body: &[char] =
        if chars.first() == Some(&'(') && matching_close(&chars, 0) == Some(chars.len() - 1) {
            &chars[1..chars.len() - 1]
        } else {
            &chars
        };
    let start = body.iter().position(|c| !c.is_whitespace());
    let Some(start) = start.filter(|&i| body[i] == '{') else {
        return false;
    };
    let Some(close) = matching_close(body, start) else {
        return false;
    };
    let members = &body[start + 1..close];
    if !members
        .iter()
        .any(|c| !c.is_whitespace() && *c != ';' && *c != ',')
    {
        return false;
    }
    let rest: String = body[close + 1..].iter().collect();
    let rest = rest.trim();
    rest.len().is_multiple_of(2) && rest.as_bytes().chunks(2).all(|pair| pair == b"[]")
}

/// The index of the bracket closing the one at `open`, skipping quoted
/// strings and template literals (whose `${ ... }` nest).
fn matching_close(chars: &[char], open: usize) -> Option<usize> {
    closing_bracket(chars, open, false)
}

/// [`matching_close`], optionally also pairing `<` with `>` (type arguments).
/// An arrow's `=>` never closes one.
fn closing_bracket(chars: &[char], open: usize, angles: bool) -> Option<usize> {
    let mut stack: Vec<char> = Vec::new();
    let mut i = open;
    while i < chars.len() {
        let closer = match chars[i] {
            '\'' | '"' => {
                i = skip_quoted(chars, i)?;
                None
            }
            '`' => {
                i = skip_template(chars, i)?;
                None
            }
            '(' => {
                stack.push(')');
                None
            }
            '[' => {
                stack.push(']');
                None
            }
            '{' => {
                stack.push('}');
                None
            }
            '<' if angles => {
                stack.push('>');
                None
            }
            c @ (')' | ']' | '}') => Some(c),
            '>' if angles && !(i > 0 && chars[i - 1] == '=') => Some('>'),
            _ => None,
        };
        if let Some(c) = closer {
            if stack.pop() != Some(c) {
                return None;
            }
            if stack.is_empty() {
                return Some(i);
            }
        }
        i += 1;
    }
    None
}

/// The index of the quote closing the string opened at `open`.
fn skip_quoted(chars: &[char], open: usize) -> Option<usize> {
    let quote = chars[open];
    let mut i = open + 1;
    while i < chars.len() {
        match chars[i] {
            '\\' => i += 1,
            c if c == quote => return Some(i),
            _ => {}
        }
        i += 1;
    }
    None
}

/// The index of the backtick closing the template opened at `open`.
fn skip_template(chars: &[char], open: usize) -> Option<usize> {
    let mut i = open + 1;
    while i < chars.len() {
        match chars[i] {
            '\\' => i += 1,
            '`' => return Some(i),
            '$' if chars.get(i + 1) == Some(&'{') => i = matching_close(chars, i + 1)?,
            _ => {}
        }
        i += 1;
    }
    None
}

/// Whether the producer's text, after the wire form, cannot be a type with a
/// top-level `undefined` (carrick#3165): the only producer types for which a
/// call whose result stays deferred (`prescreen_undefined_free`) is known not
/// to reach its result. A stated type with one is identical to a member of
/// that result, so the rewrite decides it. The text is split at top-level `|`
/// and then `&`; every operand must be a shape that is never `undefined`:
/// an array of anything, an object or tuple literal, `null`, `never`, a
/// primitive keyword, a literal, or a parenthesised type that is itself so.
/// A named type is refused (an alias can be `undefined`), and so is `toJSON`
/// (its return type travels as the wire form).
fn states_no_top_level_undefined(text: &str) -> bool {
    if text.contains("toJSON") {
        return false;
    }
    let trimmed = text.trim();
    let trimmed = trimmed.strip_suffix(';').unwrap_or(trimmed).trim();
    let chars: Vec<char> = trimmed.chars().collect();
    never_undefined(&chars)
}

/// Whether every `|` member of `chars`, and every `&` operand of it, is a
/// shape that is never `undefined`.
fn never_undefined(chars: &[char]) -> bool {
    let Some(members) = split_top_level(chars, '|') else {
        return false;
    };
    members.iter().all(|member| {
        let Some(operands) = split_top_level(member, '&') else {
            return false;
        };
        operands.iter().all(|operand| operand_is_defined(operand))
    })
}

/// The pieces of `chars` between top-level `separator`s, outside every
/// bracket, quote and template.
fn split_top_level(chars: &[char], separator: char) -> Option<Vec<&[char]>> {
    let mut parts = Vec::new();
    let mut start = 0;
    let mut i = 0;
    while i < chars.len() {
        match chars[i] {
            '\'' | '"' => i = skip_quoted(chars, i)?,
            '`' => i = skip_template(chars, i)?,
            '(' | '[' | '{' | '<' => i = closing_bracket(chars, i, true)?,
            c if c == separator => {
                parts.push(&chars[start..i]);
                start = i + 1;
            }
            _ => {}
        }
        i += 1;
    }
    parts.push(&chars[start..]);
    Some(parts)
}

/// Whether one `|`/`&` operand is never `undefined` (see
/// [`states_no_top_level_undefined`]).
fn operand_is_defined(operand: &[char]) -> bool {
    let start = operand.iter().position(|c| !c.is_whitespace());
    let end = operand.iter().rposition(|c| !c.is_whitespace());
    let (Some(start), Some(end)) = (start, end) else {
        return false;
    };
    let operand = &operand[start..=end];
    let text: String = operand.iter().collect();
    let last = operand.len() - 1;
    // One shape that is itself never `undefined`.
    if matches!(
        text.as_str(),
        "null"
            | "never"
            | "string"
            | "number"
            | "boolean"
            | "bigint"
            | "symbol"
            | "object"
            | "true"
            | "false"
    ) {
        return true;
    }
    match operand[0] {
        '{' | '[' if closing_bracket(operand, 0, true) == Some(last) => return true,
        '(' if closing_bracket(operand, 0, true) == Some(last) => {
            return never_undefined(&operand[1..last]);
        }
        '\'' | '"' if skip_quoted(operand, 0) == Some(last) => return true,
        '`' if skip_template(operand, 0) == Some(last) => return true,
        _ => {}
    }
    if text.parse::<f64>().is_ok_and(|n| n.is_finite()) {
        return true;
    }
    // An array of anything: one primary, then one or more `[]`.
    let mut primary_end = operand.len();
    while primary_end >= 2 && operand[primary_end - 2] == '[' && operand[primary_end - 1] == ']' {
        primary_end -= 2;
    }
    primary_end < operand.len() && primary_end > 0 && primary_ends_at(operand) == Some(primary_end)
}

/// Where the one primary at the start of `operand` ends, when it starts one:
/// an identifier path with optional type arguments, a balanced `{ }`, `[ ]`
/// or `( )`, a string or template literal, or a number.
fn primary_ends_at(operand: &[char]) -> Option<usize> {
    let first = *operand.first()?;
    match first {
        '{' | '[' | '(' => closing_bracket(operand, 0, true).map(|i| i + 1),
        '\'' | '"' => skip_quoted(operand, 0).map(|i| i + 1),
        '`' => skip_template(operand, 0).map(|i| i + 1),
        c if c.is_ascii_digit() || c == '-' => Some(
            operand
                .iter()
                .position(|c| !(c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-')))
                .unwrap_or(operand.len()),
        ),
        c if c.is_alphabetic() || c == '_' || c == '$' => {
            let mut i = operand
                .iter()
                .position(|c| !(c.is_alphanumeric() || matches!(c, '_' | '$' | '.')))
                .unwrap_or(operand.len());
            if operand.get(i) == Some(&'<') {
                i = closing_bracket(operand, i, true)? + 1;
            }
            Some(i)
        }
        _ => None,
    }
}

/// The longest the retype check may run in one scan, across every service
/// (carrick#2021). No service has a limit of its own: its requests keep
/// going while they keep finishing, and the sidecar's 900 s with no sign of
/// life (`OPERATION_TIMEOUT`) stays the guard against a process that hangs.
///
/// Sized to the owner's target for a large monorepo's first index, 30 to 45
/// minutes in all (ruling, 2026-10-04). The rest of a large first index takes
/// about 30 of them: the one-service stand-in's (1,375 files) took 35 minutes
/// in all, of which its retype took about 3 on one process. That leaves 15
/// for the retype. On a pool of three processes the stand-in's retype judged
/// a call in 0.52 s, so 15 minutes judges about 1,700 calls, and about 800
/// on one process (carrick#1996).
const RETYPE_SCAN_CEILING: std::time::Duration = std::time::Duration::from_secs(15 * 60);

/// The scan's one retype ceiling ([`RETYPE_SCAN_CEILING`]), started when the
/// scan's retype starts and shared by every service after it.
struct RetypeCeiling {
    ends: std::time::Instant,
    length: std::time::Duration,
}

impl RetypeCeiling {
    fn starting_now(length: std::time::Duration) -> Self {
        Self {
            ends: std::time::Instant::now() + length,
            length,
        }
    }

    fn passed(&self) -> bool {
        std::time::Instant::now() >= self.ends
    }

    /// Why a call the ceiling cut off abstains. It opens as the sidecar's
    /// own budget sentence does, so the scan counts both as the retype time
    /// limit (`time_limits.rs`), and says the limit was the scan's.
    fn reason(&self) -> String {
        format!(
            "the retype check ran out of its {}ms budget for the whole scan",
            self.length.as_millis()
        )
    }
}

/// What a retype process is taken to need when its own size cannot be read:
/// a service's program and the checkers the retype builds over it.
const RETYPE_PROCESS_FLOOR_MB: u64 = 1024;

/// Why a call abstains when its request was never sent: the process it would
/// have gone to stopped answering, and no other process was left to take it.
const RETYPE_UNSENT: &str =
    "the retype check did not run: no sidecar process was left to send the call to";

/// Set by the retype-reach test only: the check retypes no consumer call.
const SKIP_RETYPE_FOR_TEST_ENV: &str = "CARRICK_TEST_SKIP_RETYPE";

/// Judge every HTTP response pair whose CONSUMER left the verdict unresolved
/// by retyping the consumer's call with the producer's response type and
/// reading the consumer file's own type-check (carrick#1491).
///
/// Only a consumer scanned in this run can be judged (its file is on disk),
/// and only against a producer whose published type has no `any`/`unknown`
/// in it. A pair the retype decides becomes a fact either way: a mismatch
/// names each place the consumer uses what the producer does not return, and
/// an agreement is compatible. A pair it cannot decide keeps its verdict,
/// with the retype's reason added to why it is unresolved.
fn retype_consumer_calls(
    sidecar: &TypeSidecar,
    pairs: &[BuiltPair],
    consumer_blamed: &HashSet<String>,
    local_consumers: &LocalConsumers,
    outcomes: &mut [PairCheckOutcome],
) -> HashSet<String> {
    // The pairs the consumer's own code judges (carrick#937): their mismatch
    // is the consumer's compile against the router's type.
    let procedure_pairs: HashSet<String> = pairs
        .iter()
        .filter(|pair| pair.consumer_procedure)
        .map(|pair| pair.spec.pair_key.clone())
        .collect();
    let form_of = |key: &str| {
        if procedure_pairs.contains(key) {
            PROCEDURE_FORM
        } else {
            STATED_FORM
        }
    };
    // Test only: `tests/check_changed_retype_reach_test.rs` runs a check with
    // and without the retype to see whether any printed line depends on it.
    if std::env::var_os(SKIP_RETYPE_FOR_TEST_ENV).is_some() {
        return procedure_pairs;
    }
    let (by_service, decided) = retype_items(pairs, consumer_blamed, local_consumers);
    let decided: HashMap<&str, &RetypeOutcome> = decided
        .iter()
        .map(|answer| (answer.item_id.as_str(), answer))
        .collect();
    for outcome in outcomes.iter_mut() {
        if let Some(answer) = decided.get(outcome.pair_key.as_str()) {
            apply_retype(outcome, answer, form_of(&outcome.pair_key));
        }
    }
    let ceiling = RetypeCeiling::starting_now(RETYPE_SCAN_CEILING);
    let memory = RetypeMemory::machine();
    let answered = retype_services(
        sidecar,
        &by_service,
        local_consumers,
        &ceiling,
        &memory,
        &|_, _| {},
    );
    // Applied in the services' order, whichever finished first.
    for answers in &answered {
        for outcome in outcomes.iter_mut() {
            if let Some(answer) = answers.get(&outcome.pair_key) {
                apply_retype(outcome, answer, form_of(&outcome.pair_key));
            }
        }
    }
    procedure_pairs
}

/// The memory the retype's processes have been promised, for every service
/// retyping at once. Each service sizes its pool from the memory free now
/// less what the others have claimed and not yet built, so two services
/// reading the same free memory together cannot both spend it.
struct RetypeMemory {
    claimed_mb: std::sync::Mutex<u64>,
    /// The free memory now, in MB.
    available: Box<dyn Fn() -> Option<u64> + Sync>,
    cores: usize,
}

impl RetypeMemory {
    fn machine() -> Self {
        Self {
            claimed_mb: std::sync::Mutex::new(0),
            available: Box::new(crate::services::machine::available_memory_mb),
            cores: crate::services::machine::cores(),
        }
    }

    /// Sets aside `mb`, as a process about to start.
    fn claim(&self, mb: u64) {
        *self.claimed_mb.lock().unwrap() += mb;
    }

    fn release(&self, mb: u64) {
        let mut claimed = self.claimed_mb.lock().unwrap();
        *claimed = claimed.saturating_sub(mb);
    }

    /// The pool a service may run, its processes taking about `per_mb`
    /// each; the memory its extra processes need is claimed until
    /// [`Self::release`]d. Returns the pool and what it claimed.
    fn claim_pool(&self, per_mb: u64) -> (crate::services::sidecar_pool::PoolSize, u64) {
        let mut claimed = self.claimed_mb.lock().unwrap();
        let left = (self.available)().map(|free| free.saturating_sub(*claimed));
        let size = crate::services::sidecar_pool::pool_size_in(left, per_mb, self.cores);
        let extra = size.processes.saturating_sub(1) as u64 * per_mb;
        *claimed += extra;
        (size, extra)
    }

    /// How many services may retype at once, each on a process of its own.
    fn services_at_once(&self) -> usize {
        let claimed = *self.claimed_mb.lock().unwrap();
        crate::services::sidecar_pool::services_at_once(
            (self.available)().map(|free| free.saturating_sub(claimed)),
            RETYPE_PROCESS_FLOOR_MB,
            self.cores,
        )
    }
}

/// [`retype_service`] for every service, several at once, each on a process
/// of its own: the scan's `sidecar` takes the first, and a worker that takes
/// another starts one more, up to what the memory holds
/// ([`RetypeMemory::services_at_once`]). The answers come back in the
/// services' order, so the caller applies them as a serial run would. The
/// scan's one `ceiling` is shared. `observe` is told when each service starts
/// (`true`) and ends (`false`).
fn retype_services(
    sidecar: &TypeSidecar,
    by_service: &BTreeMap<&str, Vec<RetypeItem>>,
    local_consumers: &LocalConsumers,
    ceiling: &RetypeCeiling,
    memory: &RetypeMemory,
    observe: &(dyn Fn(&str, bool) + Sync),
) -> Vec<HashMap<String, RetypeOutcome>> {
    use crate::services::sidecar_pool::resident_mb;
    let services: Vec<(&str, &Vec<RetypeItem>)> = by_service
        .iter()
        .map(|(name, items)| (*name, items))
        .collect();
    let workers = memory.services_at_once().min(services.len()).max(1);
    if workers > 1 {
        info!(
            "Retyping {} consumer service(s), {workers} at a time",
            services.len()
        );
    }
    let queue: std::sync::Mutex<std::collections::VecDeque<usize>> =
        std::sync::Mutex::new((0..services.len()).collect());
    let answers: std::sync::Mutex<Vec<HashMap<String, RetypeOutcome>>> =
        std::sync::Mutex::new(vec![HashMap::new(); services.len()]);
    let work = |own_process: bool| {
        let mut spawned: Option<TypeSidecar> = None;
        // The memory set aside for this worker's own process until it has
        // built its program, which the free memory then counts.
        let base_claim = std::cell::Cell::new(0_u64);
        loop {
            let Some(index) = queue.lock().unwrap().pop_front() else {
                return;
            };
            let (service, items) = services[index];
            let consumer = &local_consumers[service];
            if !own_process && spawned.is_none() {
                memory.claim(RETYPE_PROCESS_FLOOR_MB);
                base_claim.set(RETYPE_PROCESS_FLOOR_MB);
                match sidecar.spawn_scoped_like(&consumer.root, consumer.tsconfig.as_deref()) {
                    Ok(process) => spawned = Some(process),
                    Err(e) => {
                        // The service goes back to the others; this worker
                        // ends, and the scan's own worker takes what is left.
                        warn!("A process to retype {service}'s consumer calls did not start: {e}");
                        memory.release(base_claim.take());
                        queue.lock().unwrap().push_front(index);
                        return;
                    }
                }
            }
            let process = spawned.as_ref().unwrap_or(sidecar);
            let pool_claim = std::cell::Cell::new(0_u64);
            observe(service, true);
            let result = retype_service(process, service, consumer, items, ceiling, |base| {
                memory.release(base_claim.take());
                let per = resident_mb(base)
                    .unwrap_or(RETYPE_PROCESS_FLOOR_MB)
                    .max(RETYPE_PROCESS_FLOOR_MB);
                let (size, claimed) = memory.claim_pool(per);
                pool_claim.set(pool_claim.get() + claimed);
                size
            });
            observe(service, false);
            memory.release(pool_claim.take());
            memory.release(base_claim.take());
            answers.lock().unwrap()[index] = result;
        }
    };
    std::thread::scope(|scope| {
        for _ in 1..workers {
            scope.spawn(|| work(false));
        }
        work(true);
    });
    answers.into_inner().unwrap()
}

/// Retype one service's items, one request per file, until the scan's
/// retype `ceiling` passes (carrick#1945, carrick#1996, carrick#2021).
///
/// A request holds the calls of one file only, and the process that takes it
/// reads that file's diagnostics before any rewrite once, for all of them.
/// A file with at least two calls for each process that would share it is cut
/// into one request per process, so one file with many calls does not keep the
/// rest of the pool idle (a file below that floor stays one request: each
/// extra request pays the file's diagnostics again). A failure costs only its
/// own request's calls.
///
/// Every file the calls are in first joins `sidecar`'s program, sorted, so
/// that no request adds one. The first request goes to `sidecar`, scoped to
/// the service: it builds the service's program, whose size then decides how
/// many processes the rest may use (`size`). The rest are answered by a pool
/// of that many processes, `sidecar` among them, each started from
/// `sidecar`'s program and each request on whichever is free next. A pool of
/// one is `sidecar` alone, taking them in order. Every item is judged by the
/// same code in the same program whichever process takes it.
///
/// A request that fails abstains its own items with the reason and costs no
/// other request's answers. A process that is gone takes no more requests;
/// a request no process was left to take is not sent, and its items abstain
/// with [`RETYPE_UNSENT`]. Once `ceiling` has passed no further request is
/// sent, and its items abstain with the ceiling's reason; a request already
/// sent finishes.
fn retype_service(
    sidecar: &TypeSidecar,
    service: &str,
    consumer: &LocalConsumer,
    items: &[RetypeItem],
    ceiling: &RetypeCeiling,
    size: impl Fn(&TypeSidecar) -> crate::services::sidecar_pool::PoolSize,
) -> HashMap<String, RetypeOutcome> {
    use crate::services::sidecar_pool::{SidecarPool, jobs_by_file};
    use crate::services::type_sidecar::SidecarError;

    let started = std::time::Instant::now();
    let jobs = jobs_by_file(items, |item| item.file_path.as_str(), 1);
    let spent = || ceiling.passed();
    let ask = |process: &TypeSidecar,
               job: &Vec<RetypeItem>|
     -> Result<Vec<RetypeOutcome>, SidecarError> {
        if spent() {
            return Ok(abstained(job, &ceiling.reason()));
        }
        process.retype_check(job).inspect_err(|e| {
            warn!(
                "Retyping {service}'s consumer calls failed for {} call(s) in {}: {e}",
                job.len(),
                job.first().map_or("", |item| item.file_path.as_str())
            );
        })
    };
    let gone = |answer: &Result<Vec<RetypeOutcome>, SidecarError>| matches!(answer, Err(e) if e.leaves_no_process());

    let Some((first_job, rest_jobs)) = jobs.split_first() else {
        return HashMap::new();
    };
    // The first request is the first chunk of a large first file.
    let (first, first_tail) = cut_first_request(first_job);
    let mut rest: Vec<Vec<RetypeItem>> = first_tail.into_iter().collect();
    rest.extend(rest_jobs.iter().cloned());
    if spent() {
        // Nothing will be sent, so the service's program is not loaded or
        // built for it.
        let reason = ceiling.reason();
        return jobs
            .iter()
            .flat_map(|job| abstained(job, &reason))
            .map(|answer| (answer.item_id.clone(), answer))
            .collect();
    }
    if let Err(e) = scope_to(sidecar, consumer) {
        warn!("Retyping {service}'s consumer calls did not start: {e}");
        let reason = format!("the retype check did not run: {e}");
        return jobs
            .iter()
            .flat_map(|job| abstained(job, &reason))
            .map(|answer| (answer.item_id.clone(), answer))
            .collect();
    }
    // Every file the calls are in joins the program before the first
    // request, in one order (carrick#2027). Asked file by file, a process
    // loads a file its tsconfig does not list when it reaches it, so the
    // program a call is judged in would depend on which calls came first and
    // on which process took them; the compiler orders two types of the same
    // name by the program's file order. A pool's processes start from this
    // program ([`SidecarPool::scoped`]).
    let mut files: Vec<PathBuf> = items
        .iter()
        .map(|item| PathBuf::from(&item.file_path))
        .collect();
    files.sort();
    files.dedup();
    let alone = match sidecar.add_program_files(&files) {
        Ok(_) => false,
        Err(e) if e.leaves_no_process() => {
            warn!("Retyping {service}'s consumer calls did not start: {e}");
            let reason = format!("the retype check did not run: {e}");
            return jobs
                .iter()
                .flat_map(|job| abstained(job, &reason))
                .map(|answer| (answer.item_id.clone(), answer))
                .collect();
        }
        Err(e) => {
            warn!(
                "Retyping {service}'s consumer calls on the scan's own process alone: the files of the calls could not join its program first: {e}"
            );
            true
        }
    };
    let first_answer = ask(sidecar, &first);
    let first_gone = gone(&first_answer);
    let mut answers: Vec<Option<Result<Vec<RetypeOutcome>, SidecarError>>> =
        Vec::with_capacity(jobs.len());
    answers.push(Some(first_answer));
    let mut ran_on = 1;
    if first_gone || rest.is_empty() || spent() || alone {
        // A process that is gone takes no more, as in a pool. With the time
        // spent nothing more is sent, so no process is started for it. A
        // program that could not take the calls' files first is not copied.
        answers.extend(
            rest.iter()
                .map(|job| (!first_gone).then(|| ask(sidecar, job))),
        );
    } else {
        let wanted = size(sidecar);
        let left: usize = rest.iter().map(Vec::len).sum();
        let processes = wanted.processes.min(left).max(1);
        rest = cut_for_pool(rest, processes);
        info!(
            "Retyping {service}'s consumer calls: {} call(s) in {} file(s); {processes} process(es) for the {} request(s) after the first ({})",
            items.len(),
            jobs.len(),
            rest.len(),
            wanted.why
        );
        match SidecarPool::scoped(
            sidecar,
            &consumer.root,
            consumer.tsconfig.as_deref(),
            processes,
        ) {
            Ok(pool) => {
                if pool.processes() < processes {
                    info!(
                        "Retyping {service}'s consumer calls in {} process(es): the others did not start",
                        pool.processes()
                    );
                }
                ran_on = pool.processes();
                answers.extend(pool.run(&rest, gone, ask));
            }
            Err(e) => {
                warn!("Retyping {service}'s consumer calls stopped: {e}");
                answers.extend(rest.iter().map(|_| Some(Err(e.clone()))));
            }
        }
    }
    info!(
        "Retyped {service}'s consumer calls: {} call(s) in {} file(s) took {:.1}s on {ran_on} process(es)",
        items.len(),
        jobs.len(),
        started.elapsed().as_secs_f64()
    );

    std::iter::once(&first)
        .chain(rest.iter())
        .zip(answers)
        .flat_map(|(job, answer)| match answer {
            Some(Ok(outcomes)) => outcomes,
            Some(Err(e)) => abstained(job, &format!("the retype check did not run: {e}")),
            None => abstained(job, RETYPE_UNSENT),
        })
        .map(|answer| (answer.item_id.clone(), answer))
        .collect()
}

/// The first request of a retype and what is left of its file. A first file
/// of at least two calls for each of the most processes a pool runs gives
/// `ceil(n / most)` calls first, so the others can start while the pool is
/// sized; any other first file goes whole.
fn cut_first_request(job: &[RetypeItem]) -> (Vec<RetypeItem>, Option<Vec<RetypeItem>>) {
    let most = crate::services::sidecar_pool::MAX_PROCESSES;
    if job.len() < 2 * most {
        return (job.to_vec(), None);
    }
    let (head, tail) = job.split_at(job.len().div_ceil(most));
    (head.to_vec(), Some(tail.to_vec()))
}

/// `groups` (one file's calls each) cut for a pool of `processes`: a group
/// of `n >= 2 * processes` calls becomes consecutive chunks of
/// `ceil(n / processes)`, a smaller one stays whole. The longest requests
/// come first, ties in their original order.
fn cut_for_pool(groups: Vec<Vec<RetypeItem>>, processes: usize) -> Vec<Vec<RetypeItem>> {
    let mut cut: Vec<Vec<RetypeItem>> = Vec::new();
    for group in groups {
        if processes > 1 && group.len() >= 2 * processes {
            cut.extend(
                group
                    .chunks(group.len().div_ceil(processes))
                    .map(<[RetypeItem]>::to_vec),
            );
        } else {
            cut.push(group);
        }
    }
    cut.sort_by_key(|job| std::cmp::Reverse(job.len()));
    cut
}

/// Every item of `job` abstaining for `reason`.
fn abstained(job: &[RetypeItem], reason: &str) -> Vec<RetypeOutcome> {
    job.iter()
        .map(|item| RetypeOutcome {
            item_id: item.item_id.clone(),
            outcome: RetypeVerdict::Abstain,
            diagnostics: Vec::new(),
            reason: Some(reason.to_string()),
            run_failed: true,
        })
        .collect()
}

/// Point the sidecar's project at the consumer service, unless it already is.
fn scope_to(
    sidecar: &TypeSidecar,
    consumer: &LocalConsumer,
) -> Result<(), crate::services::type_sidecar::SidecarError> {
    if sidecar.is_scoped_to(&consumer.root, consumer.tsconfig.as_deref()) {
        return Ok(());
    }
    scope_within(
        sidecar,
        consumer,
        crate::services::type_sidecar::ready_budget(),
    )
}

/// [`scope_to`], waiting at most `budget` for the sidecar to be ready.
fn scope_within(
    sidecar: &TypeSidecar,
    consumer: &LocalConsumer,
    budget: std::time::Duration,
) -> Result<(), crate::services::type_sidecar::SidecarError> {
    sidecar.start_init(&consumer.root, consumer.tsconfig.as_deref());
    sidecar.wait_ready(budget).map_err(|e| match e {
        // `wait_ready` reports a sidecar that was not ready in time as a
        // timeout, whose words are the operation deadline's (900 s with no
        // sign of life), and the scan counts that sentence as the deadline
        // (carrick#2021). This is the readiness budget, so it says so.
        crate::services::type_sidecar::SidecarError::Timeout => {
            crate::services::type_sidecar::SidecarError::NotReady(format!(
                "it was not ready within the {}s readiness budget",
                budget.as_secs()
            ))
        }
        other => other,
    })
}

/// Write one retype answer onto its pair's outcome. An outcome check_v2
/// already found incompatible keeps its verdict whatever the answer: the
/// retype only lifts what compared nothing.
fn apply_retype(outcome: &mut PairCheckOutcome, answer: &RetypeOutcome, form: RetypeForm) {
    if outcome.bucket == VerdictBucket::Incompatible {
        return;
    }
    match answer.outcome {
        RetypeVerdict::Mismatch => {
            let places: Vec<String> = answer
                .diagnostics
                .iter()
                .map(|d| format!("{}:{}: {}", outcome.consumer_file, d.line, d.message))
                .collect();
            outcome.bucket = VerdictBucket::Incompatible;
            outcome.gate = Some("retype:consumer".to_string());
            outcome.consumer_reads = answer.diagnostics.iter().map(|d| d.line).collect();
            outcome.diagnostic = Some(format!(
                "the consumer uses what the producer's response does not provide: {}",
                places.join("; ")
            ));
            outcome.resolved = true;
            outcome.unresolved_reason = None;
            outcome.notes.push(form.note.to_string());
        }
        RetypeVerdict::Agrees => {
            outcome.bucket = VerdictBucket::Compatible;
            outcome.gate = None;
            outcome.diagnostic = None;
            outcome.resolved = true;
            outcome.unresolved_reason = None;
            outcome.notes.push(form.note.to_string());
        }
        // Not a break, so nothing rides `diagnostic` (a reason is read as a
        // mismatch); the places the published type fails are a note.
        RetypeVerdict::Wider => {
            let places: Vec<String> = answer
                .diagnostics
                .iter()
                .map(|d| format!("{}:{}: {}", outcome.consumer_file, d.line, d.message))
                .collect();
            outcome.bucket = VerdictBucket::ProducerWider;
            outcome.gate = Some("retype:consumer".to_string());
            outcome.diagnostic = None;
            outcome.resolved = true;
            outcome.unresolved_reason = None;
            outcome.notes.push(format!(
                "{PRODUCER_WIDER_NOTE}; against the declared type: {}",
                places.join("; ")
            ));
            outcome.notes.push(form.note.to_string());
        }
        RetypeVerdict::Abstain => {
            // An item the retype never judged (out of time, no process, a
            // request that failed) is judged again by the next run.
            if answer.run_failed {
                outcome.judged = false;
            }
            let why = answer.reason.as_deref().unwrap_or("no reason given");
            let lead = form.abstain_lead;
            outcome.unresolved_reason = Some(match outcome.unresolved_reason.take() {
                Some(reason) => format!("{reason}; {lead}: {why}"),
                None => format!("{lead}: {why}"),
            });
        }
    }
}

/// One log line per pair the check could not establish as a fact, with the
/// reason, so a CI run says why a pair is unverified without a second tool
/// (carrick#1491). Only the pairs this run is answerable for are logged.
fn log_unresolved_pairs<'a>(
    outcomes: &[PairCheckOutcome],
    pairs: impl IntoIterator<Item = &'a BuiltPair>,
    local_consumers: &LocalConsumers,
) {
    let worth: HashSet<&str> = pairs
        .into_iter()
        .filter(|pair| worth_logging(pair, local_consumers))
        .map(|pair| pair.spec.pair_key.as_str())
        .collect();
    for line in outcomes
        .iter()
        .filter(|o| worth.contains(o.pair_key.as_str()))
        .filter_map(unresolved_pair_line)
    {
        info!("{line}");
    }
}

/// Why a pair's stored outcome reads as it does, for the run's record.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PairReasonKind {
    /// A fact about two known types: nothing to explain.
    Fact,
    /// The run did not judge the pair (the check did not run, returned no
    /// verdict, or a stub was missing): the next run may answer differently.
    NotJudged,
    /// A mismatch the check found and the scanner holds back on purpose
    /// (an unstated response case, an unwidened reading out of time, a
    /// same-service pair), or a consumer retype that did not decide it.
    Abstain,
    /// The check named a side whose type it could not read.
    UnresolvedSide(VerdictSide),
    /// Unresolved with no side named (a pair with no capture surface, a
    /// probe diagnostic, a walk that could not run).
    Unresolved,
    /// Not a fact and no reason stored: the record says so rather than
    /// staying silent.
    Unrecorded,
}

impl PairReasonKind {
    fn label(self) -> &'static str {
        match self {
            Self::Fact => "fact",
            Self::NotJudged => "not-judged",
            Self::Abstain => "abstain",
            Self::UnresolvedSide(VerdictSide::Producer) => "unresolved-side:producer",
            Self::UnresolvedSide(VerdictSide::Consumer) => "unresolved-side:consumer",
            Self::Unresolved => "unresolved",
            Self::Unrecorded => "unrecorded",
        }
    }
}

fn pair_reason_kind(outcome: &PairCheckOutcome, side: Option<VerdictSide>) -> PairReasonKind {
    let gate = outcome.gate.as_deref();
    if !outcome.judged {
        return PairReasonKind::NotJudged;
    }
    if matches!(
        gate,
        Some(
            UNSTATED_MODE_GATE
                | SAME_SERVICE_GATE
                | UNWIDENED_OUT_OF_BUDGET_GATE
                | CONSUMER_UNWIDENED_OUT_OF_BUDGET_GATE
        )
    ) || outcome
        .unresolved_reason
        .as_deref()
        .is_some_and(|r| r.contains("did not decide it"))
    {
        return PairReasonKind::Abstain;
    }
    if outcome.resolved && outcome.bucket != VerdictBucket::Unverifiable {
        return PairReasonKind::Fact;
    }
    if outcome.unresolved_reason.is_none() && outcome.diagnostic.is_none() {
        return PairReasonKind::Unrecorded;
    }
    match side {
        Some(side) => PairReasonKind::UnresolvedSide(side),
        None => PairReasonKind::Unresolved,
    }
}

/// The run's record of one judged pair: its outcome and why, whatever the
/// outcome is (the "Types not verified" line speaks only for an unresolved
/// pair, so a pair stored unverifiable with nothing unresolved left no trace).
fn pair_verdict_line(
    outcome: &PairCheckOutcome,
    side: Option<VerdictSide>,
    from_main: bool,
) -> String {
    let kind = match outcome.type_kind {
        ManifestTypeKind::Request => "request",
        ManifestTypeKind::Response => "response",
    };
    let bucket = match outcome.bucket {
        VerdictBucket::Compatible => "compatible",
        VerdictBucket::Incompatible => "incompatible",
        VerdictBucket::Unverifiable => "unverifiable",
        VerdictBucket::GateCaughtBakedAny => "gate_caught_baked_any",
        VerdictBucket::ProducerWider => "producer_wider",
    };
    let reason = outcome
        .unresolved_reason
        .as_deref()
        .or(outcome.diagnostic.as_deref())
        .map(|r| r.split_whitespace().collect::<Vec<_>>().join(" "));
    format!(
        "Pair verdict: {} {} {} ({}:{} in {} against {}): {bucket} resolved={} judged={} gate={} reason_kind={}{}{}",
        outcome.pseudo_method,
        outcome.identity,
        kind,
        outcome.consumer_file,
        outcome.consumer_line,
        outcome.consumer_service,
        outcome.producer_service,
        outcome.resolved,
        outcome.judged,
        outcome.gate.as_deref().unwrap_or("none"),
        pair_reason_kind(outcome, side).label(),
        if from_main { " source=main" } else { "" },
        reason.map(|r| format!(": {r}")).unwrap_or_default(),
    )
}

/// One debug line per pair this run is answerable for, written to the run's
/// log file (the file layer keeps `carrick=debug`).
fn record_pair_verdicts<'a>(
    outcomes: &[PairCheckOutcome],
    pairs: impl IntoIterator<Item = &'a BuiltPair>,
    local_consumers: &LocalConsumers,
    sides: &HashMap<String, VerdictSide>,
    settled: &HashSet<String>,
) {
    let local: HashSet<&str> = pairs
        .into_iter()
        .filter(|pair| {
            local_consumers.contains_key(&pair.producer_service)
                || local_consumers.contains_key(&pair.consumer_service)
        })
        .map(|pair| pair.spec.pair_key.as_str())
        .collect();
    for outcome in outcomes
        .iter()
        .filter(|o| local.contains(o.pair_key.as_str()))
    {
        debug!(
            "{}",
            pair_verdict_line(
                outcome,
                sides.get(&outcome.pair_key).copied(),
                settled.contains(&outcome.pair_key)
            )
        );
    }
}

/// Whether an unverified pair belongs in this run's log: it involves a
/// service scanned in this run (a pair between two peers is theirs to
/// report), and it is not the request half of an operation where neither side
/// publishes a request type, which states no body to compare rather than a
/// body nobody could read.
fn worth_logging(pair: &BuiltPair, local_consumers: &LocalConsumers) -> bool {
    let local = local_consumers.contains_key(&pair.producer_service)
        || local_consumers.contains_key(&pair.consumer_service);
    let no_body = pair.type_kind == ManifestTypeKind::Request
        && pair.producer_expanded.is_none()
        && pair.consumer_expanded.is_none();
    local && !no_body
}

/// The log line for one pair, or `None` when its verdict is a fact.
fn unresolved_pair_line(outcome: &PairCheckOutcome) -> Option<String> {
    if outcome.resolved {
        return None;
    }
    let kind = match outcome.type_kind {
        ManifestTypeKind::Request => "request",
        ManifestTypeKind::Response => "response",
    };
    let reason = outcome
        .unresolved_reason
        .as_deref()
        .or(outcome.diagnostic.as_deref())
        .unwrap_or("no reason recorded");
    // A held-back mismatch says what the check found after why it is not
    // reported (carrick#2053, and carrick#2054 for a response whose case the
    // call does not state); no other unverified pair's diagnostic is added.
    // On one line, as every pair's line is: a compiler's chain of "is not
    // assignable" lines would otherwise leave the rest of it out of a grep.
    let found = match outcome.diagnostic.as_deref() {
        Some(found)
            if matches!(
                outcome.gate.as_deref(),
                Some(SAME_SERVICE_GATE | UNSTATED_MODE_GATE)
            ) =>
        {
            let one_line = found.split_whitespace().collect::<Vec<_>>().join(" ");
            format!("; what the check found: {one_line}")
        }
        _ => String::new(),
    };
    Some(format!(
        "Types not verified: {} {} {} ({}:{} in {} against {}): {reason}{found}",
        outcome.pseudo_method,
        outcome.identity,
        kind,
        outcome.consumer_file,
        outcome.consumer_line,
        outcome.consumer_service,
        outcome.producer_service,
    ))
}

/// The outcome a pre-verdicted pair is stored with. The first kind compared
/// nothing, so it is unresolved and the reason is why. The two request-body
/// kinds are decisions over known sides (the call's "no body" is the
/// inferrer's reading of the source), so they are `resolved`.
fn pre_verdict_outcome(pair: &BuiltPair, pre_verdict: &PreVerdict) -> PairCheckOutcome {
    match pre_verdict {
        PreVerdict::NoSurface { reason } => not_judged(outcome_for(
            pair,
            VerdictBucket::Unverifiable,
            None,
            Some(reason.clone()),
            false,
            Some(reason.clone()),
            Vec::new(),
        )),
        PreVerdict::NotCompared { reason } => outcome_for(
            pair,
            VerdictBucket::Unverifiable,
            None,
            Some(reason.clone()),
            false,
            Some(reason.clone()),
            Vec::new(),
        ),
        PreVerdict::NoBodyEitherSide => outcome_for(
            pair,
            VerdictBucket::Compatible,
            None,
            None,
            true,
            None,
            vec![NO_BODY_EITHER_SIDE_NOTE.to_string()],
        ),
    }
}

/// The check's gates that say how the run went, not what the two types are
/// (carrick#3104): the install did not finish (`install:timeout`,
/// `install:registry-unreachable`, `install:failed`), no isolated install was
/// possible (`isolation:unavailable`), the compiler ended abnormally
/// (`tsc:abnormal-termination`) or did not finish reading the pairs' types
/// (`walk:timeout`, `walk:failed`), or the run had no stub for a side
/// (`missing:stub`). The next run may answer differently on the same types.
///
/// Every other gate comes from the two types and settles: the capture's
/// pre-gate (`capture:<side>:<kind>`), the probe gates (`<side>:any`,
/// `:unknown`, `:never`, `:void`, `:form`, `:bytes`, `:text`, `:envelope`,
/// `:wire_form`, `:undeclared_selection`, `:union`), `poison:<side>`, `foreign:<side>`, `import:<side>`, `assignment:other`, and the
/// gates this module sets (`producer:mode`, `same_service`, `retype:consumer`,
/// `producer:` and `consumer:unwidened_out_of_budget`, whose mark is stored
/// in the blob and so read alike by every run of it).
fn gate_from_run(gate: &str) -> bool {
    gate.starts_with("install:")
        || gate.starts_with("walk:")
        || matches!(
            gate,
            "isolation:unavailable" | "tsc:abnormal-termination" | "missing:stub"
        )
}

/// Whether a check verdict comes from how the run went: the check run itself
/// failed (every verdict it returned, whatever its gate), or the verdict's
/// gate is one [`gate_from_run`] names (carrick#3104).
fn run_caused(check_succeeded: bool, gate: Option<&str>) -> bool {
    !check_succeeded || gate.is_some_and(gate_from_run)
}

/// `outcome`, marked as coming from how the run went rather than from the
/// two types (carrick#3104).
fn not_judged(mut outcome: PairCheckOutcome) -> PairCheckOutcome {
    outcome.judged = false;
    outcome
}

/// `CARRICK_JOIN_SETTLE=verify` (carrick#3884): how many settled pairs the
/// join's own judge answered differently, one line per pair. A pair the
/// stored outcome left to the consumer agrees when the join's judge leaves it
/// to the consumer too: the join reads no consumer code to retype it with.
fn log_join_settle_differences(settled: &[PairCheckOutcome], judged_again: &[PairCheckOutcome]) {
    let by_key: HashMap<&str, &PairCheckOutcome> = judged_again
        .iter()
        .map(|outcome| (outcome.pair_key.as_str(), outcome))
        .collect();
    let mut differ = 0usize;
    for stored in settled {
        let Some(join) = by_key.get(stored.pair_key.as_str()) else {
            continue;
        };
        let agrees = if stored.left_to_consumer {
            join.left_to_consumer
        } else {
            join.bucket == stored.bucket
        };
        if !agrees {
            differ += 1;
            info!(
                "join settle verify differs: {} stored={:?} join={:?}",
                stored.pair_key, stored.bucket, join.bucket
            );
        }
    }
    info!(
        "join settle verify: {} settled, {differ} differ",
        settled.len()
    );
}

/// A settled pair's outcome: this run's pair, main's verdict (carrick#3104).
fn stored_outcome(
    pair: &BuiltPair,
    stored: &crate::cloud_storage::StoredPairOutcome,
) -> PairCheckOutcome {
    let mut outcome = outcome_for(
        pair,
        stored.bucket,
        stored.gate.clone(),
        stored.diagnostic.clone(),
        stored.resolved,
        stored.unresolved_reason.clone(),
        stored.notes.clone(),
    );
    outcome.consumer_reads = stored.consumer_reads.clone();
    outcome.left_to_consumer = stored.left_to_consumer;
    outcome
}

fn outcome_for(
    pair: &BuiltPair,
    bucket: VerdictBucket,
    gate: Option<String>,
    diagnostic: Option<String>,
    resolved: bool,
    unresolved_reason: Option<String>,
    // `notes`: observations the check made beside the verdict (carrick#1341).
    // Empty for every outcome this module SYNTHESISES — an unresolved
    // pre-verdicted pair, a pair the check returned nothing for, a run that
    // did not happen — since none of those compared anything to observe. The
    // one exception is the pair both sides of which are decided to carry no
    // request body (`PreVerdict::NoBodyEitherSide`), whose note says why no
    // probe ran. Otherwise only a real `CheckVerdict.notes` is non-empty here.
    notes: Vec<String>,
) -> PairCheckOutcome {
    PairCheckOutcome {
        pair_key: pair.spec.pair_key.clone(),
        pseudo_method: pair.pseudo_method.clone(),
        identity: pair.identity.clone(),
        consumer_file: pair.consumer_file.clone(),
        consumer_line: pair.consumer_line,
        type_kind: pair.type_kind,
        bucket,
        gate,
        diagnostic,
        producer_alias: pair.producer_alias.clone(),
        consumer_alias: pair.consumer_alias.clone(),
        producer_service: pair.producer_service.clone(),
        consumer_service: pair.consumer_service.clone(),
        resolved,
        unresolved_reason,
        notes,
        consumer_reads: Vec::new(),
        spec_hash: super::pair_settle::spec_hash(pair),
        judged: true,
        producer_surface_hash: pair.producer_surface_hash.clone(),
        consumer_surface_hash: pair.consumer_surface_hash.clone(),
        left_to_consumer: false,
        decided_by_pr_diff: false,
        judgement: None,
    }
}

// ===========================================================================
// Tests
// ===========================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cloud_storage::{ManifestTypeState, TypeEvidence};
    use crate::services::type_sidecar::InferKind;
    use crate::type_manifest::{build_manifest_type_alias, build_manifest_type_alias_with_site_id};
    use serial_test::serial;

    fn entry(
        key: OperationKey,
        role: ManifestRole,
        type_kind: ManifestTypeKind,
        type_alias: &str,
        file_path: &str,
        line_number: u32,
        type_state: ManifestTypeState,
    ) -> TypeManifestEntry {
        TypeManifestEntry {
            key,
            role,
            type_kind,
            type_alias: type_alias.to_string(),
            file_path: file_path.to_string(),
            line_number,
            is_explicit: type_state == ManifestTypeState::Explicit,
            type_state,
            evidence: TypeEvidence {
                file_path: file_path.to_string(),
                span_start: None,
                span_end: None,
                expression_text: None,
                expression_line: None,
                line_number,
                infer_kind: InferKind::ResponseBody,
                is_explicit: false,
                type_state,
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

    fn repo(
        repo_name: &str,
        service_name: Option<&str>,
        manifest: Vec<TypeManifestEntry>,
        capture_stub: Option<CaptureStubArtifact>,
    ) -> CloudRepoData {
        CloudRepoData {
            implementation_answers: None,
            library_verdicts: None,
            repo_name: repo_name.to_string(),
            service_name: service_name.map(str::to_string),
            endpoints: Vec::new(),
            calls: Vec::new(),
            mounts: Vec::new(),
            apps: HashMap::new(),
            imported_handlers: Vec::new(),
            function_definitions: HashMap::new(),
            config_json: None,
            package_json: None,
            packages: None,
            last_updated: chrono::Utc::now(),
            commit_hash: "test".to_string(),
            dirty: None,
            mount_graph: None,
            bundled_types: None,
            type_manifest: if manifest.is_empty() {
                None
            } else {
                Some(manifest)
            },
            file_results: None,
            cached_detection: None,
            cached_guidance: None,
            cached_extraction_config: None,
            package_json_hash: None,
            cache_version: None,
            type_extraction_status: None,
            types_degraded: None,
            compat_verdicts: None,
            type_queue: None,
            type_queue_not_listed: None,
            type_places: None,
            type_places_not_listed: None,
            pair_judgements: None,
            pair_judgements_not_listed: None,
            capture_stub,
            external_call_candidates: None,
            sdk_surface: None,
            sdk_edges: None,
            sdk_unresolved: None,
            scanner_version: None,
            scanner_build: None,
            boundary: None,
            dispatch_tables: None,
            graphql_types: None,
            possible_calls: None,
            possible_calls_omitted: None,
            unread_sites: None,
            unread_sites_total: None,
            unread_sites_not_listed: None,
            claim_queue: None,
            claim_queue_not_listed: None,
            claim_queue_unresolved: None,
            house_claims: None,
            claim_queue_unresolved_by_cause: None,
            unread_sites_by_reason: None,
            call_through: None,
            route_boundaries: None,
            memory_peaks: None,
            unfollowed_member_calls: Vec::new(),
            unfollowed_member_calls_total: 0,
            type_reach: None,
            position_rows: None,
            pair_outcomes: None,
        }
    }

    /// One route of a mount graph, as a scan states it at `site`
    /// (`file:line`).
    fn route_at(
        method: &str,
        full_path: &str,
        site: &str,
        dispatch: Option<crate::dispatch::Dispatch>,
    ) -> crate::mount_graph::ResolvedEndpoint {
        crate::mount_graph::ResolvedEndpoint {
            declared_at: None,
            procedure: None,
            view_module: false,
            method: method.to_string(),
            path: full_path.to_string(),
            full_path: full_path.to_string(),
            handler: None,
            owner: "app".to_string(),
            file_location: site.to_string(),
            middleware_chain: vec![],
            repo_name: None,
            service_name: None,
            provenance: Default::default(),
            evidence: carrick_match::MatchEvidence::RouteDefinition,
            resolution_source: None,
            dispatch,
            handler_span: None,
            handler_file: None,
            address: None,
        }
    }

    /// The fixtures in this module state a manifest and, mostly, no mount
    /// graph. A scan builds every HTTP producer entry from a mount-graph
    /// route at the entry's site (`build_type_manifest_entries`), one route
    /// per dispatch case its endpoint rows carry. This gives each repo that
    /// states no graph the one its manifest was built from, so the check
    /// pairs over the routes as a scan states them (carrick#3496 R10). A
    /// repo that states its own graph keeps it.
    fn with_route_graphs(repos: &[CloudRepoData]) -> Vec<CloudRepoData> {
        repos
            .iter()
            .cloned()
            .map(|mut repo| {
                if repo.mount_graph.is_some() {
                    return repo;
                }
                let mut graph = crate::mount_graph::MountGraph::new();
                let mut seen = HashSet::new();
                for entry in repo.type_manifest.iter().flatten() {
                    let Some((method, path)) = entry.key.as_http() else {
                        continue;
                    };
                    if entry.role != ManifestRole::Producer {
                        continue;
                    }
                    let site = format!("{}:{}", entry.file_path, entry.line_number);
                    let mut cases: Vec<Option<crate::dispatch::Dispatch>> = repo
                        .endpoints
                        .iter()
                        .filter(|row| {
                            row.key.as_http() == Some((method, path))
                                && row.file_path.as_path() == std::path::Path::new(&site)
                        })
                        .map(|row| row.dispatch.clone())
                        .collect();
                    if cases.is_empty() {
                        cases.push(None);
                    }
                    for dispatch in cases {
                        let key = crate::dispatch::Dispatch::key_of(dispatch.as_ref());
                        if seen.insert((method.to_string(), path.to_string(), site.clone(), key)) {
                            graph
                                .endpoints
                                .push(route_at(method, path, &site, dispatch));
                        }
                    }
                }
                repo.mount_graph = Some(graph);
                repo
            })
            .collect()
    }

    /// [`super::build_check_pairs`] over [`with_route_graphs`].
    fn build_check_pairs(repos: &[CloudRepoData]) -> Vec<BuiltPair> {
        super::build_check_pairs(&with_route_graphs(repos))
    }

    /// [`super::run_check`] over [`with_route_graphs`].
    fn run_check(
        sidecar: &TypeSidecar,
        repos: &[CloudRepoData],
        local_consumers: &LocalConsumers,
        settle: Option<&super::super::pair_settle::SettleFrom>,
    ) -> Vec<PairCheckOutcome> {
        super::run_check(sidecar, &with_route_graphs(repos), local_consumers, settle)
    }

    /// A peer that last uploaded under an older artifact schema is not judged
    /// against its stored stub: its declaration text can name a path that
    /// exists only on the machine that captured it (carrick#1174, carrick#1204)
    /// and its `carrick-manifest.json` carries none of the record fields the
    /// publish gate reads (carrick#1165, carrick#1164). It reads as no surface,
    /// with the re-scan reason, until it re-scans.
    #[test]
    fn a_peer_artifact_from_an_older_schema_has_no_surface() {
        let key = OperationKey::http("GET", "/orders");
        let stale = CaptureStubArtifact {
            artifact_version: CAPTURE_ARTIFACT_VERSION - 1,
            ..fake_artifact()
        };
        let producer = repo(
            "api",
            None,
            vec![entry(
                key.clone(),
                ManifestRole::Producer,
                ManifestTypeKind::Response,
                "P",
                "src/routes.ts",
                3,
                ManifestTypeState::Explicit,
            )],
            Some(stale),
        );
        let consumer = repo(
            "web",
            None,
            vec![entry(
                key,
                ManifestRole::Consumer,
                ManifestTypeKind::Response,
                "C",
                "src/client.ts",
                8,
                ManifestTypeState::Explicit,
            )],
            Some(fake_artifact()),
        );

        let pairs = build_check_pairs(&[producer, consumer]);
        assert_eq!(pairs.len(), 1);
        let Some(PreVerdict::NoSurface { reason }) = pairs[0].pre_verdict.as_ref() else {
            panic!(
                "expected a not-compared pre-verdict: {:?}",
                pairs[0].pre_verdict
            );
        };
        assert!(reason.contains("no v2 type surface"), "{reason}");
    }

    /// A claim row whose base is unresolved gets no type pair against a
    /// matching route; an env-base row at the same site does (W3).
    #[test]
    fn an_unresolved_claim_row_gets_no_type_pair() {
        use crate::claim_queue::Definition;
        use crate::house_claims::{BaseRead, ClaimMark};
        let pairs_for = |base: BaseRead| {
            let key = OperationKey::http("GET", "/health");
            let producer = repo(
                "api",
                None,
                vec![entry(
                    key.clone(),
                    ManifestRole::Producer,
                    ManifestTypeKind::Response,
                    "P",
                    "src/routes.ts",
                    3,
                    ManifestTypeState::Explicit,
                )],
                Some(fake_artifact()),
            );
            let mut consumer = repo(
                "web",
                None,
                vec![entry(
                    key.clone(),
                    ManifestRole::Consumer,
                    ManifestTypeKind::Response,
                    "C",
                    "src/client.ts",
                    8,
                    ManifestTypeState::Explicit,
                )],
                Some(fake_artifact()),
            );
            consumer.calls.push(crate::analyzer::ApiEndpointDetails {
                key,
                file_path: std::path::PathBuf::from("src/client.ts:8"),
                claim: Some(ClaimMark {
                    definition: Definition {
                        file: "src/net.ts".to_string(),
                        name: "Client.get".to_string(),
                        occurrence: 1,
                        line: 1,
                        sha256: String::new(),
                    },
                    base,
                }),
                ..Default::default()
            });
            build_check_pairs(&[producer, consumer]).len()
        };
        assert_eq!(pairs_for(BaseRead::Unresolved), 0);
        assert_eq!(pairs_for(BaseRead::Env), 1);
    }

    /// A claim row whose base the code injects at run time pairs like any
    /// other row with an injected base (R11a).
    #[test]
    fn an_injected_claim_row_gets_a_type_pair() {
        use crate::claim_queue::Definition;
        use crate::house_claims::{BaseRead, ClaimMark};
        let key = OperationKey::http("GET", "/health");
        let producer = repo(
            "api",
            None,
            vec![entry(
                key.clone(),
                ManifestRole::Producer,
                ManifestTypeKind::Response,
                "P",
                "src/routes.ts",
                3,
                ManifestTypeState::Explicit,
            )],
            Some(fake_artifact()),
        );
        let mut consumer = repo(
            "web",
            None,
            vec![entry(
                key.clone(),
                ManifestRole::Consumer,
                ManifestTypeKind::Response,
                "C",
                "src/client.ts",
                8,
                ManifestTypeState::Explicit,
            )],
            Some(fake_artifact()),
        );
        consumer.calls.push(crate::analyzer::ApiEndpointDetails {
            key,
            file_path: std::path::PathBuf::from("src/client.ts:8"),
            claim: Some(ClaimMark {
                definition: Definition {
                    file: "src/net.ts".to_string(),
                    name: "Client.get".to_string(),
                    occurrence: 1,
                    line: 1,
                    sha256: String::new(),
                },
                base: BaseRead::Injected,
            }),
            ..Default::default()
        });
        assert_eq!(build_check_pairs(&[producer, consumer]).len(), 1);
    }

    fn fake_artifact() -> CaptureStubArtifact {
        CaptureStubArtifact {
            artifact_version: CAPTURE_ARTIFACT_VERSION,
            package_name: "@carrick/test".to_string(),
            ts_version: "5.8.3".to_string(),
            bare_checkout: true,
            files: BTreeMap::new(),
        }
    }

    // ---- retype check (carrick#1491) ---------------------------------------

    /// One producer/consumer HTTP pair on `POST /p`, both with a surface, the
    /// producer publishing `expanded` as its response.
    fn retype_pair(kind: ManifestTypeKind, expanded: Option<&str>) -> BuiltPair {
        let key = OperationKey::http("POST", "/p");
        let mut producer = entry(
            key.clone(),
            ManifestRole::Producer,
            kind,
            "P",
            "src/routes.ts",
            3,
            ManifestTypeState::Explicit,
        );
        producer.expanded_definition = expanded.map(str::to_string);
        let consumer = entry(
            key,
            ManifestRole::Consumer,
            kind,
            "C",
            "src/client.ts",
            8,
            ManifestTypeState::Unknown,
        );
        let mut pairs = build_check_pairs(&[
            repo("api", None, vec![producer], Some(fake_artifact())),
            repo("web", None, vec![consumer], Some(fake_artifact())),
        ]);
        assert_eq!(pairs.len(), 1);
        pairs.remove(0)
    }

    fn web_consumer() -> LocalConsumers {
        LocalConsumers::from([(
            "web".to_string(),
            LocalConsumer {
                root: PathBuf::from("/repo/web"),
                tsconfig: None,
                calls: HashMap::from([(
                    "C".to_string(),
                    CallLocator {
                        file_path: "/repo/web/src/client.ts".to_string(),
                        line_number: 8,
                        span_start: None,
                        span_end: None,
                        expression_text: Some("api.post('/p')".to_string()),
                        expression_line: Some(8),
                        prescreen: None,
                        prescreen_fresh_type: None,
                        prescreen_undefined_free: None,
                        procedure_path: None,
                    },
                )]),
            },
        )])
    }

    #[test]
    fn retype_items_take_only_what_the_consumer_left_unresolved() {
        let local = web_consumer();
        let pair = retype_pair(ManifestTypeKind::Response, Some("{ id: string; }"));
        let blamed = HashSet::from([pair.spec.pair_key.clone()]);

        let pairs = [pair];
        let (items, _) = retype_items(&pairs, &blamed, &local);
        let web = &items["web"];
        assert_eq!(web.len(), 1);
        assert_eq!(web[0].item_id, pairs[0].spec.pair_key);
        assert_eq!(web[0].file_path, "/repo/web/src/client.ts");
        assert_eq!(web[0].expression_text.as_deref(), Some("api.post('/p')"));
        assert_eq!(web[0].producer_type, "{ id: string; }");
        assert!(web[0].wire, "an http response is judged in its wire form");

        // The producer, not the consumer, left it unresolved.
        assert!(retype_items(&pairs, &HashSet::new(), &local).0.is_empty());
        // The consumer is a peer: its file is not on this machine.
        assert!(
            retype_items(&pairs, &blamed, &LocalConsumers::new())
                .0
                .is_empty()
        );

        // A producer type with a top type in it would let any read agree.
        let loose = [retype_pair(
            ManifestTypeKind::Response,
            Some("{ id: string; meta: any; }"),
        )];
        let blamed_loose = HashSet::from([loose[0].spec.pair_key.clone()]);
        assert!(retype_items(&loose, &blamed_loose, &local).0.is_empty());
        // No published producer type at all.
        let absent = [retype_pair(ManifestTypeKind::Response, None)];
        let blamed_absent = HashSet::from([absent[0].spec.pair_key.clone()]);
        assert!(retype_items(&absent, &blamed_absent, &local).0.is_empty());

        // A request body is what the consumer SENDS; retyping its call says
        // nothing about it.
        let request = [retype_pair(
            ManifestTypeKind::Request,
            Some("{ id: string; }"),
        )];
        let blamed_request = HashSet::from([request[0].spec.pair_key.clone()]);
        assert!(retype_items(&request, &blamed_request, &local).0.is_empty());
    }

    /// carrick#3132: a call the consumer's analysis prescreened is not sent;
    /// it abstains with the prescreen's reason. A pair that would not have
    /// been sent takes no reason, and a producer text the retype refuses
    /// before it reads the call is still sent, so its own reason stands.
    #[test]
    fn prescreen_line_splits_add_and_answer_time_with_counts_only() {
        let line = prescreened_line(
            "svc",
            &PrescreenStats {
                decided: 3,
                object_literal: 2,
                undefined_free: 1,
                calls: 10,
                carried: 4,
                asked_files: 7,
                added_files: 5,
                add_ms: 1234,
                answer_ms: 567,
                took_secs: 1.8,
            },
        );
        assert!(
            line.ends_with(
                "took 1.8s (asked to add 7 files, added 5, add 1234 ms, answer 567 ms, reached 6, carried 4)"
            ),
            "{line}"
        );
        assert!(line.starts_with("Prescreened svc's consumer calls: 3 of 10 abstain"));
        assert!(!line.contains('/'), "no paths in the line: {line}");
    }

    #[test]
    fn retype_items_decide_a_prescreened_call_without_sending_it() {
        const WHY: &str = "the consumer never reads the response";
        let mut local = web_consumer();
        local
            .get_mut("web")
            .unwrap()
            .calls
            .get_mut("C")
            .unwrap()
            .prescreen = Some(WHY.to_string());

        let pairs = [retype_pair(
            ManifestTypeKind::Response,
            Some("{ id: string; }"),
        )];
        let blamed = HashSet::from([pairs[0].spec.pair_key.clone()]);
        let (items, decided) = retype_items(&pairs, &blamed, &local);
        assert!(items.is_empty(), "nothing is sent: {items:?}");
        assert_eq!(
            decided,
            vec![RetypeOutcome {
                item_id: pairs[0].spec.pair_key.clone(),
                outcome: RetypeVerdict::Abstain,
                diagnostics: Vec::new(),
                reason: Some(WHY.to_string()),
                run_failed: false,
            }]
        );

        // Not the consumer's to settle: no reason is written on it.
        let (items, decided) = retype_items(&pairs, &HashSet::new(), &local);
        assert!(items.is_empty() && decided.is_empty());

        for refused in [
            "{ id: string; // note\n }",
            "{ /* c */ id: string; }",
            " ; ",
        ] {
            let pairs = [retype_pair(ManifestTypeKind::Response, Some(refused))];
            let blamed = HashSet::from([pairs[0].spec.pair_key.clone()]);
            let (items, decided) = retype_items(&pairs, &blamed, &local);
            assert!(decided.is_empty(), "{refused:?} keeps the retype's reason");
            assert_eq!(items["web"].len(), 1, "{refused:?} is sent");
        }
    }

    /// carrick#3158: which producer texts are one new object type.
    #[test]
    fn states_new_object_type_accepts_only_a_non_empty_object_literal() {
        for yes in [
            "{ a: string }",
            "{ a: string; }",
            "{ a: string }[]",
            "{ a: string }[][]",
            "({ a: string })",
            "{ a: string };",
            "{ a: '}' }",
            "{ a: \"}\" }",
            "{ a: `${string}}` }",
            "{ a: `x${ { b: 1 }['b'] }y` }",
            "{\n  a: string;\n  b: number;\n}",
            "{ a: { b: string } }",
        ] {
            assert!(states_new_object_type(yes), "{yes:?}");
        }
        for no in [
            "{}",
            "{ }",
            "{ ; }",
            "{ a: string } | null",
            "{ a: 1 } | { b: 2 }",
            "string",
            "true",
            "string | undefined",
            "Response | undefined",
            "{ a: string }[\"a\"]",
            "{ toJSON(): string }",
            "{ a: string; toJSON(): string }",
            "Foo",
            "{ a: string } & Bar",
            "Array<{ a: string }>",
            "({ a: string })[]",
            "{ a: string",
            "never",
            "",
            "   ",
        ] {
            assert!(!states_new_object_type(no), "{no:?}");
        }
    }

    /// carrick#3158: a call the consumer's analysis found to state no type at
    /// its result is decided without being sent, with the same reason the
    /// retype gives, when the producer's type is one new object type.
    #[test]
    fn retype_items_decide_a_fresh_type_call_without_sending_it() {
        const WHY: &str = "the call's type argument does not reach its result ('X'), so it does not state the response";
        let mut local = web_consumer();
        local
            .get_mut("web")
            .unwrap()
            .calls
            .get_mut("C")
            .unwrap()
            .prescreen_fresh_type = Some(WHY.to_string());

        // carrick-cloud#3503: the stored text of an http producer response is
        // its wire form, so a member class with `toJSON(): { v: number }`
        // reads as what it returns and no longer carries `toJSON`. The
        // prescreen now decides that pair, and its answer is still Abstain.
        for literal in [
            "{ id: string; }",
            "{ id: string; }[]",
            "({ id: string })",
            "{ price: { v: number; }; at: string; }",
        ] {
            let pairs = [retype_pair(ManifestTypeKind::Response, Some(literal))];
            let blamed = HashSet::from([pairs[0].spec.pair_key.clone()]);
            let (items, decided) = retype_items(&pairs, &blamed, &local);
            assert!(items.is_empty(), "{literal:?}: nothing is sent: {items:?}");
            assert_eq!(
                decided,
                vec![RetypeOutcome {
                    item_id: pairs[0].spec.pair_key.clone(),
                    outcome: RetypeVerdict::Abstain,
                    diagnostics: Vec::new(),
                    reason: Some(WHY.to_string()),
                    run_failed: false,
                }]
            );
        }

        // Not the consumer's to settle: no reason is written on it.
        let pairs = [retype_pair(
            ManifestTypeKind::Response,
            Some("{ id: string; }"),
        )];
        let (items, decided) = retype_items(&pairs, &HashSet::new(), &local);
        assert!(items.is_empty() && decided.is_empty());
    }

    /// carrick#3158: the same call with a producer type that is not one new
    /// object type can reach a slot, so it is sent to the retype as before.
    #[test]
    fn retype_items_send_a_fresh_type_call_whose_producer_type_is_not_an_object_literal() {
        let mut local = web_consumer();
        local
            .get_mut("web")
            .unwrap()
            .calls
            .get_mut("C")
            .unwrap()
            .prescreen_fresh_type = Some("does not reach".to_string());

        for producer in [
            "true",
            "string | undefined",
            "{}",
            "{ a: string } | null",
            "{ toJSON(): string }",
            "{ id: string; // note\n }",
        ] {
            let pairs = [retype_pair(ManifestTypeKind::Response, Some(producer))];
            let blamed = HashSet::from([pairs[0].spec.pair_key.clone()]);
            let (items, decided) = retype_items(&pairs, &blamed, &local);
            assert!(decided.is_empty(), "{producer:?} is not decided");
            assert_eq!(items["web"].len(), 1, "{producer:?} is sent");
        }
    }

    /// carrick#3165: the gate for a deferred result accepts only texts that
    /// cannot have a top-level `undefined`.
    #[test]
    fn states_no_top_level_undefined_accepts_only_never_undefined_shapes() {
        for yes in [
            "{ a: string }",
            "{}",
            "{ a: string }[]",
            "never[]",
            "Foo[]",
            "null | { a: string }",
            "{ a: 1 } | { b: 2 }",
            "({ a: string })",
            "(\"a\" | \"b\")[]",
            "\"x\" | \"y\"",
            "`id-${string}`",
            "string",
            "true",
            "never",
            "[string, number]",
            "{ a: 1 } & { b: 2 }",
            "{ a: string | undefined }",
            "{ a: '|' }",
            "{ a: string };",
            "{\n  a: string;\n  b: number;\n}",
            "Map<string, number>[]",
            "{ (): void; a: string }",
            "{ a: () => void }",
            "42",
        ] {
            assert!(states_no_top_level_undefined(yes), "{yes:?}");
        }
        for no in [
            "undefined",
            "{ a: string } | undefined",
            "undefined | null",
            "void",
            "string | undefined",
            "Foo",
            "Foo | null",
            "Response | undefined",
            "{ toJSON(): undefined }",
            "{ a: { toJSON(): string } }",
            "Array<{ a: string }>",
            "any",
            "unknown",
            "typeof x",
            "keyof X",
            "X[\"a\"]",
            "() => void",
            "A extends B ? C : D[]",
            "{ a: string } & Bar",
            "(undefined)",
            "| { a: string }",
            "{ a: string",
            "",
            "   ",
        ] {
            assert!(!states_no_top_level_undefined(no), "{no:?}");
        }
    }

    /// carrick#3165: a call whose result stays deferred is decided without
    /// being sent when the producer's text has no top-level `undefined`.
    #[test]
    fn retype_items_decide_an_undefined_free_call_without_sending_it() {
        const WHY: &str = "the call's type argument does not reach its result ('X'), so it does not state the response";
        let mut local = web_consumer();
        local
            .get_mut("web")
            .unwrap()
            .calls
            .get_mut("C")
            .unwrap()
            .prescreen_undefined_free = Some(WHY.to_string());

        // carrick-cloud#3503: the wire-form print of a member class with
        // `toJSON()` carries no `toJSON`, so it is decided here too, and
        // still as Abstain.
        for producer in [
            "{ id: string; }",
            "never[]",
            "{ a: string } | null",
            "{}",
            "{ price: { v: number; }; at: string; }",
        ] {
            let pairs = [retype_pair(ManifestTypeKind::Response, Some(producer))];
            let blamed = HashSet::from([pairs[0].spec.pair_key.clone()]);
            let (items, decided) = retype_items(&pairs, &blamed, &local);
            assert!(items.is_empty(), "{producer:?}: nothing is sent: {items:?}");
            assert_eq!(
                decided,
                vec![RetypeOutcome {
                    item_id: pairs[0].spec.pair_key.clone(),
                    outcome: RetypeVerdict::Abstain,
                    diagnostics: Vec::new(),
                    reason: Some(WHY.to_string()),
                    run_failed: false,
                }]
            );
        }

        // Not the consumer's to settle: no reason is written on it.
        let pairs = [retype_pair(
            ManifestTypeKind::Response,
            Some("{ id: string; }"),
        )];
        let (items, decided) = retype_items(&pairs, &HashSet::new(), &local);
        assert!(items.is_empty() && decided.is_empty());
    }

    /// carrick#3165: a producer text that can be `undefined` reaches a slot
    /// of the same call, so it is sent to the retype as before.
    #[test]
    fn retype_items_send_an_undefined_free_call_whose_producer_text_is_not_undefined_free() {
        let mut local = web_consumer();
        local
            .get_mut("web")
            .unwrap()
            .calls
            .get_mut("C")
            .unwrap()
            .prescreen_undefined_free = Some("does not reach".to_string());

        for producer in [
            "string | undefined",
            "Foo",
            "{ a: 1 } | undefined",
            "void",
            "{ toJSON(): undefined }",
            "{ id: string; // note\n }",
        ] {
            let pairs = [retype_pair(ManifestTypeKind::Response, Some(producer))];
            let blamed = HashSet::from([pairs[0].spec.pair_key.clone()]);
            let (items, decided) = retype_items(&pairs, &blamed, &local);
            assert!(decided.is_empty(), "{producer:?} is not decided");
            assert_eq!(items["web"].len(), 1, "{producer:?} is sent");
        }
    }

    /// A pool size of `n` processes, for [`retype_service`].
    fn processes(n: usize) -> impl Fn(&TypeSidecar) -> crate::services::sidecar_pool::PoolSize {
        move |_| crate::services::sidecar_pool::PoolSize {
            processes: n,
            why: format!("{n} process(es) for the test"),
        }
    }

    /// A pool size that must not be asked for: no pool is started.
    fn no_pool(_: &TypeSidecar) -> crate::services::sidecar_pool::PoolSize {
        panic!("no pool is started here")
    }

    /// The consumer service at `root`, for [`retype_service`].
    fn consumer_at(root: &std::path::Path) -> LocalConsumer {
        LocalConsumer {
            root: root.to_path_buf(),
            tsconfig: None,
            calls: HashMap::new(),
        }
    }

    /// Each answer's outcome and reason, by item id.
    fn read_answers(
        answers: &HashMap<String, RetypeOutcome>,
    ) -> BTreeMap<String, (RetypeVerdict, Option<String>)> {
        answers
            .iter()
            .map(|(id, answer)| (id.clone(), (answer.outcome, answer.reason.clone())))
            .collect()
    }

    /// Two consumer services retype at once, each on a process of its own
    /// under the scan's one ceiling, and every answer is the one the
    /// services' serial retype gives, in the services' order. The stand-in
    /// spends at least 150 ms a request, so three requests keep a service
    /// busy for about half a second: run one after the other, the second
    /// would start after the first ended.
    #[test]
    fn two_services_retype_at_once_under_one_ceiling() {
        use crate::services::sidecar_pool::test_support::{base_at, retype_item};
        use std::sync::Mutex;
        let dir = tempfile::tempdir().unwrap();
        let root_of = |name: &str| {
            std::fs::create_dir_all(dir.path().join(name)).unwrap();
            dir.path().join(name).canonicalize().unwrap()
        };
        let web = root_of("web");
        let admin = root_of("admin");
        let sidecar = base_at(&web);
        let calls = |root: &std::path::Path, prefix: &str| -> Vec<RetypeItem> {
            (0..3)
                .map(|n| {
                    retype_item(
                        &root
                            .join(format!("src/{prefix}{n}.ts"))
                            .display()
                            .to_string(),
                        &format!("{prefix}-{n}0"),
                    )
                })
                .collect()
        };
        let by_service: BTreeMap<&str, Vec<RetypeItem>> =
            BTreeMap::from([("admin", calls(&admin, "a")), ("web", calls(&web, "w"))]);
        let local_consumers: LocalConsumers = HashMap::from([
            ("admin".to_string(), consumer_at(&admin)),
            ("web".to_string(), consumer_at(&web)),
        ]);
        let ceiling = RetypeCeiling::starting_now(std::time::Duration::from_secs(600));
        let memory = RetypeMemory {
            claimed_mb: Mutex::new(0),
            available: Box::new(|| Some(64_000)),
            cores: 8,
        };
        let spans: Mutex<Vec<(String, bool, std::time::Instant)>> = Mutex::new(Vec::new());
        let answered = retype_services(
            &sidecar,
            &by_service,
            &local_consumers,
            &ceiling,
            &memory,
            &|service, started| {
                spans.lock().unwrap().push((
                    service.to_string(),
                    started,
                    std::time::Instant::now(),
                ));
            },
        );

        let spans = spans.into_inner().unwrap();
        let at = |service: &str, started: bool| {
            spans
                .iter()
                .find(|(name, start, _)| name == service && *start == started)
                .map(|(_, _, instant)| *instant)
                .unwrap()
        };
        assert!(
            at("admin", true) < at("web", false) && at("web", true) < at("admin", false),
            "the two services' retypes overlapped in time"
        );

        // The serial run's answers, one service at a time on the one process.
        let serial = |service: &str, root: &std::path::Path| {
            read_answers(&retype_service(
                &sidecar,
                service,
                &consumer_at(root),
                &by_service[service],
                &ceiling,
                processes(1),
            ))
            .into_iter()
            .map(|(id, (verdict, _))| (id, verdict))
            .collect::<BTreeMap<_, _>>()
        };
        let verdicts = |answers: &HashMap<String, RetypeOutcome>| {
            read_answers(answers)
                .into_iter()
                .map(|(id, (verdict, _))| (id, verdict))
                .collect::<BTreeMap<_, _>>()
        };
        assert_eq!(answered.len(), 2);
        assert_eq!(
            verdicts(&answered[0]),
            serial("admin", &admin),
            "admin, first"
        );
        assert_eq!(verdicts(&answered[1]), serial("web", &web), "web, second");
        assert_eq!(answered[0].len(), 3);
        assert_eq!(
            *memory.claimed_mb.lock().unwrap(),
            0,
            "every claim on the memory is given back"
        );
    }

    /// Services sizing their pools together share the free memory: what one
    /// has claimed is not free to the next, so together they never take more
    /// extra processes than the memory holds. 4,096 MB free, 2,048 MB kept
    /// back and 1,024 MB a process holds two more processes in all.
    #[test]
    fn services_retyping_together_cannot_both_spend_the_same_free_memory() {
        let memory = RetypeMemory {
            claimed_mb: std::sync::Mutex::new(0),
            available: Box::new(|| Some(4096)),
            cores: 8,
        };
        let (first, claimed_first) = memory.claim_pool(1024);
        let (second, claimed_second) = memory.claim_pool(1024);
        let extra = (first.processes - 1) + (second.processes - 1);
        assert!(extra <= 2, "{first:?} then {second:?}");
        assert_eq!(first.processes, 3, "the first sees all the free memory");
        assert_eq!(second.processes, 1, "the second sees none of it");
        memory.release(claimed_first);
        memory.release(claimed_second);
        assert_eq!(
            memory.claim_pool(1024).0.processes,
            3,
            "released memory is free again"
        );
    }

    /// carrick#1945, carrick#1996: a service's retype goes one file a
    /// request, and a request that fails costs only its own items. The
    /// stand-in fails the request that holds `fail-1`. The other files keep
    /// their answers, whether one process or three take them, and the
    /// failed file's two calls abstain and say why. A file below the split
    /// floor is never split:
    /// `x-4` shares the failed request with `fail-1`.
    ///
    /// Sending every item in one request again fails this: all five come
    /// back from the one failed request. A spent budget sends nothing,
    /// starts no pool, and abstains every item in the words the sidecar
    /// uses for its own budget.
    #[test]
    fn a_retype_request_that_fails_costs_only_its_own_items() {
        use crate::services::sidecar_pool::test_support::{base_at, retype_item};
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let sidecar = base_at(&root);
        let consumer = consumer_at(&root);
        let file = |name: &str| root.join(name).display().to_string();
        let items = [
            ("src/a.ts", "x-0"),
            ("src/c.ts", "fail-1"),
            ("src/a.ts", "x-2"),
            ("src/c.ts", "x-4"),
            ("src/e.ts", "x-6"),
        ]
        .map(|(name, id)| retype_item(&file(name), id));

        for n in [1, 3] {
            let answers = read_answers(&retype_service(
                &sidecar,
                "web",
                &consumer,
                &items,
                &RetypeCeiling::starting_now(std::time::Duration::from_secs(600)),
                processes(n),
            ));
            assert_eq!(answers.len(), 5, "{n} process(es): {answers:?}");
            for id in ["x-0", "x-2", "x-6"] {
                assert_eq!(answers[id].0, RetypeVerdict::Agrees, "{n}: {id}");
            }
            for id in ["fail-1", "x-4"] {
                assert_eq!(
                    answers[id],
                    (
                        RetypeVerdict::Abstain,
                        Some(
                            "the retype check did not run: v2 check failed: the stand-in fails this request"
                                .to_string()
                        )
                    ),
                    "{n}: {id}"
                );
            }
        }

        let spent = retype_service(
            &sidecar,
            "web",
            &consumer,
            &items,
            &RetypeCeiling::starting_now(std::time::Duration::ZERO),
            no_pool,
        );
        assert_eq!(spent.len(), 5);
        for answer in spent.values() {
            assert_eq!(answer.outcome, RetypeVerdict::Abstain);
            assert_eq!(
                answer.reason.as_deref(),
                Some("the retype check ran out of its 0ms budget for the whole scan")
            );
        }
    }

    /// carrick#1996: the requests after the first are answered by a pool of
    /// processes, and every item gets the answer one process gives it. The
    /// stand-in judges an item by its id alone and names the process that
    /// answered, so the test can see that three did, the scan's own among
    /// them.
    #[test]
    fn a_pool_of_processes_gives_every_item_the_answer_one_process_gives() {
        use crate::services::sidecar_pool::test_support::{base_at, retype_item};
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let sidecar = base_at(&root);
        let consumer = consumer_at(&root);
        let items: Vec<RetypeItem> = (0..9)
            .map(|n| {
                retype_item(
                    &root.join(format!("src/f{n}.ts")).display().to_string(),
                    &format!("item-{n}"),
                )
            })
            .collect();
        let judge = |n: usize| {
            read_answers(&retype_service(
                &sidecar,
                "web",
                &consumer,
                &items,
                &RetypeCeiling::starting_now(std::time::Duration::from_secs(600)),
                processes(n),
            ))
        };
        let verdicts = |answers: &BTreeMap<String, (RetypeVerdict, Option<String>)>| {
            answers
                .iter()
                .map(|(id, (verdict, _))| (id.clone(), *verdict))
                .collect::<Vec<_>>()
        };
        let answered_by = |answers: &BTreeMap<String, (RetypeVerdict, Option<String>)>| {
            answers
                .values()
                .filter_map(|(_, pid)| pid.clone())
                .collect::<std::collections::BTreeSet<String>>()
        };

        let one = judge(1);
        let pooled = judge(3);
        assert_eq!(one.len(), 9);
        assert_eq!(verdicts(&pooled), verdicts(&one));
        assert_eq!(
            answered_by(&one),
            [sidecar.pid().to_string()].into(),
            "one process: the scan's own answers every request"
        );
        let pids = answered_by(&pooled);
        assert_eq!(pids.len(), 3, "three processes answered: {pooled:?}");
        assert!(pids.contains(&sidecar.pid().to_string()));
    }

    /// A file's calls are shared by the pool: 8 calls in one file, three
    /// processes. The stand-in names the process that answered; more than
    /// one did, and the verdicts equal one process's.
    #[test]
    fn one_files_calls_are_shared_by_the_pool() {
        use crate::services::sidecar_pool::test_support::{base_at, retype_item};
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let sidecar = base_at(&root);
        let consumer = consumer_at(&root);
        let file = root.join("src/a.ts").display().to_string();
        let items: Vec<RetypeItem> = (0..8)
            .map(|n| retype_item(&file, &format!("item-{n}")))
            .collect();
        let judge = |n: usize| {
            read_answers(&retype_service(
                &sidecar,
                "cli",
                &consumer,
                &items,
                &RetypeCeiling::starting_now(std::time::Duration::from_secs(600)),
                processes(n),
            ))
        };
        let verdicts = |answers: &BTreeMap<String, (RetypeVerdict, Option<String>)>| {
            answers
                .iter()
                .map(|(id, (verdict, _))| (id.clone(), *verdict))
                .collect::<Vec<_>>()
        };
        let answered_by = |answers: &BTreeMap<String, (RetypeVerdict, Option<String>)>| {
            answers
                .values()
                .filter_map(|(_, pid)| pid.clone())
                .collect::<std::collections::BTreeSet<String>>()
        };
        let one = judge(1);
        let pooled = judge(3);
        assert_eq!(one.len(), 8);
        assert_eq!(verdicts(&pooled), verdicts(&one));
        assert_eq!(answered_by(&one), [sidecar.pid().to_string()].into());
        assert!(
            answered_by(&pooled).len() >= 2,
            "more than one process answered: {pooled:?}"
        );
    }

    /// The split floor: a file with fewer than two calls for each process is
    /// not cut, so three calls on three processes are one request, answered
    /// by the scan's own process.
    #[test]
    fn a_small_file_is_not_split() {
        use crate::services::sidecar_pool::test_support::{base_at, retype_item};
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let sidecar = base_at(&root);
        let consumer = consumer_at(&root);
        let file = root.join("src/a.ts").display().to_string();
        let items: Vec<RetypeItem> = (0..3)
            .map(|n| retype_item(&file, &format!("item-{n}")))
            .collect();
        let answers = read_answers(&retype_service(
            &sidecar,
            "cli",
            &consumer,
            &items,
            &RetypeCeiling::starting_now(std::time::Duration::from_secs(600)),
            processes(3),
        ));
        let pids: std::collections::BTreeSet<String> = answers
            .values()
            .filter_map(|(_, pid)| pid.clone())
            .collect();
        assert_eq!(answers.len(), 3);
        assert_eq!(pids, [sidecar.pid().to_string()].into());
    }

    /// carrick#1996: a process that is gone takes no more requests, and a
    /// request no process was left to take is not sent: its calls abstain
    /// and say so. When the scan's own process dies on the first request,
    /// no pool is started for the rest. When every process of a pool dies,
    /// the requests nobody took are the unsent ones.
    #[test]
    fn a_request_no_process_was_left_to_take_abstains_unsent() {
        use crate::services::sidecar_pool::test_support::{base_at, retype_item};
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let consumer = consumer_at(&root);
        let file = |name: &str| root.join(name).display().to_string();
        let died = |answer: &RetypeOutcome| {
            answer.outcome == RetypeVerdict::Abstain
                && answer.reason.as_deref().is_some_and(|reason| {
                    reason.starts_with("the retype check did not run: ") && reason != RETYPE_UNSENT
                })
        };
        let unsent = |answer: &RetypeOutcome| {
            answer.outcome == RetypeVerdict::Abstain
                && answer.reason.as_deref() == Some(RETYPE_UNSENT)
        };

        let first_dies = [
            ("src/a.ts", "die-0"),
            ("src/b.ts", "x-2"),
            ("src/c.ts", "x-4"),
        ]
        .map(|(name, id)| retype_item(&file(name), id));
        let answers = retype_service(
            &base_at(&root),
            "web",
            &consumer,
            &first_dies,
            &RetypeCeiling::starting_now(std::time::Duration::from_secs(600)),
            no_pool,
        );
        assert!(died(&answers["die-0"]), "{answers:?}");
        assert!(
            unsent(&answers["x-2"]) && unsent(&answers["x-4"]),
            "{answers:?}"
        );

        // The first request is answered; the pool's three processes each
        // take one of the next three and die on it; nobody takes the last.
        let all_die = [
            ("src/a.ts", "x-0"),
            ("src/b.ts", "die-1"),
            ("src/c.ts", "die-3"),
            ("src/d.ts", "die-5"),
            ("src/e.ts", "x-6"),
        ]
        .map(|(name, id)| retype_item(&file(name), id));
        let answers = retype_service(
            &base_at(&root),
            "web",
            &consumer,
            &all_die,
            &RetypeCeiling::starting_now(std::time::Duration::from_secs(600)),
            processes(3),
        );
        assert_eq!(answers["x-0"].outcome, RetypeVerdict::Agrees, "{answers:?}");
        for id in ["die-1", "die-3", "die-5"] {
            assert!(died(&answers[id]), "{id}: {answers:?}");
        }
        assert!(unsent(&answers["x-6"]), "{answers:?}");
    }

    /// carrick#1996, carrick#2027: every call is judged in one program that
    /// holds the file of every call, sorted, whichever process takes it and
    /// however many there are. The files join the scan process's program
    /// before the first request, and a pool's processes start from that
    /// program. Asked file by file, a process would load each file when it
    /// reached it, in the order of the calls.
    #[test]
    fn every_call_is_judged_in_one_program_holding_every_file_asked_about() {
        use crate::services::sidecar_pool::test_support::{base_at, retype_item};
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let sidecar = base_at(&root);
        let consumer = consumer_at(&root);
        let file = |name: &str| root.join(name).display().to_string();
        let names = ["src/d.ts", "src/b.ts", "src/a.ts", "src/c.ts", "src/e.ts"];
        let items: Vec<RetypeItem> = names
            .iter()
            .enumerate()
            .map(|(n, name)| retype_item(&file(name), &format!("x-{n}")))
            .collect();
        let mut sorted: Vec<String> = names.iter().map(|name| file(name)).collect();
        sorted.sort();
        let program = sorted.join(",");

        for n in [1, 3] {
            let answers = retype_service(
                &sidecar,
                "web",
                &consumer,
                &items,
                &RetypeCeiling::starting_now(std::time::Duration::from_secs(600)),
                processes(n),
            );
            assert_eq!(answers.len(), 5);
            for answer in answers.values() {
                assert_eq!(
                    answer.diagnostics[0].message, program,
                    "{n} process(es): {} was judged in another program",
                    answer.item_id
                );
            }
        }
    }

    /// A pair outcome of `consumer`'s, unresolved, carrying `answer` as the
    /// retype writes it, for what the scan counts against its time limits.
    fn retyped_outcome(consumer: &str, answer: &RetypeOutcome) -> PairCheckOutcome {
        let mut outcome = PairCheckOutcome {
            pair_key: answer.item_id.clone(),
            pseudo_method: "GET".to_string(),
            identity: "/orders".to_string(),
            consumer_file: "src/client.ts".to_string(),
            consumer_line: 1,
            type_kind: ManifestTypeKind::Response,
            bucket: VerdictBucket::Unverifiable,
            gate: None,
            diagnostic: None,
            producer_alias: "Res".to_string(),
            consumer_alias: "Call".to_string(),
            producer_service: "api".to_string(),
            consumer_service: consumer.to_string(),
            resolved: false,
            unresolved_reason: None,
            notes: Vec::new(),
            consumer_reads: Vec::new(),
            spec_hash: String::new(),
            judged: true,
            producer_surface_hash: None,
            consumer_surface_hash: None,
            left_to_consumer: false,
            decided_by_pr_diff: false,
            judgement: None,
        };
        apply_retype(&mut outcome, answer, STATED_FORM);
        outcome
    }

    /// carrick#2021: the retype has one ceiling for the whole scan, and no
    /// limit of its own for a service. A service's requests keep going while
    /// they keep finishing: thirty files, one request each, are all judged.
    /// The ceiling is shared: once one service has spent it, the next
    /// service sends nothing and is not even loaded, and every call it cut
    /// off abstains with the ceiling's reason and is counted as the retype
    /// time limit.
    ///
    /// The stand-in spends at least 150 ms on a request, so thirty requests
    /// spend at least 4.5 s and a 1.5 s ceiling passes inside the first
    /// service whatever the machine's load.
    #[test]
    fn the_retype_has_one_ceiling_for_the_whole_scan_and_none_for_a_service() {
        use crate::services::sidecar_pool::test_support::{base_at, retype_item};
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let sidecar = base_at(&root);
        let consumer = consumer_at(&root);
        let calls = |prefix: &str| -> Vec<RetypeItem> {
            (0..30)
                .map(|n| {
                    retype_item(
                        &root
                            .join(format!("src/{prefix}{n}.ts"))
                            .display()
                            .to_string(),
                        &format!("{prefix}-{n}0"),
                    )
                })
                .collect()
        };
        let judged = |answers: &HashMap<String, RetypeOutcome>| {
            answers
                .values()
                .filter(|answer| answer.outcome == RetypeVerdict::Agrees)
                .count()
        };

        let unhurried = RetypeCeiling::starting_now(std::time::Duration::from_secs(600));
        let whole = retype_service(
            &sidecar,
            "web",
            &consumer,
            &calls("a"),
            &unhurried,
            processes(1),
        );
        assert_eq!(
            judged(&whole),
            30,
            "every call of a service that keeps finishing is judged"
        );

        let ceiling = RetypeCeiling::starting_now(std::time::Duration::from_millis(1500));
        let first = retype_service(
            &sidecar,
            "web",
            &consumer,
            &calls("b"),
            &ceiling,
            processes(1),
        );
        let admin = consumer_at(&root.join("admin"));
        let after = retype_service(
            &sidecar,
            "admin",
            &admin,
            &calls("c"),
            &ceiling,
            processes(1),
        );
        assert!(
            sidecar.is_scoped_to(&root, None),
            "a service the ceiling cut off entirely is not loaded"
        );
        assert!(
            (1..30).contains(&judged(&first)),
            "the ceiling passed inside the first service: {} judged",
            judged(&first)
        );
        assert_eq!(
            judged(&after),
            0,
            "the next service found the ceiling spent"
        );
        let cut_off = "the retype check ran out of its 1500ms budget for the whole scan";
        for answer in first.values().chain(after.values()) {
            assert!(
                answer.outcome == RetypeVerdict::Agrees
                    || answer.reason.as_deref() == Some(cut_off),
                "{answer:?}"
            );
        }

        let outcomes: Vec<PairCheckOutcome> = first
            .values()
            .map(|answer| retyped_outcome("web", answer))
            .chain(
                after
                    .values()
                    .map(|answer| retyped_outcome("admin", answer)),
            )
            .collect();
        let counted = crate::time_limits::from_check_outcomes(&outcomes);
        assert_eq!(counted["web"].retype, 30 - judged(&first));
        assert_eq!(counted["admin"].retype, 30);
    }

    /// carrick#2021: a consumer's sidecar that is not ready within the
    /// readiness budget is said to be not ready, not silent for the
    /// operation deadline, and the scan does not count it as that deadline.
    #[test]
    fn a_sidecar_not_ready_in_time_is_not_counted_as_the_operation_deadline() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let script = root.join("silent-sidecar.cjs");
        std::fs::write(
            &script,
            "require('readline').createInterface({ input: process.stdin, terminal: false }).on('line', () => {});\n",
        )
        .unwrap();
        let sidecar = TypeSidecar::spawn(&script).unwrap();
        let error = scope_within(
            &sidecar,
            &consumer_at(&root),
            std::time::Duration::from_secs(1),
        )
        .expect_err("the stand-in never answers init");
        let reason = format!("the retype check did not run: {error}");
        assert_eq!(
            reason,
            "the retype check did not run: Sidecar not ready: it was not ready within the 1s readiness budget"
        );
        let answer = RetypeOutcome {
            item_id: "web/Call".to_string(),
            outcome: RetypeVerdict::Abstain,
            diagnostics: Vec::new(),
            reason: Some(reason),
            run_failed: false,
        };
        let counted = crate::time_limits::from_check_outcomes(&[retyped_outcome("web", &answer)]);
        assert!(counted.is_empty(), "{counted:?}");
    }

    /// carrick#1516: the producer's unwidened reading rides the retype item
    /// beside its published type, and is dropped on the same terms.
    #[test]
    fn retype_items_carry_the_unwidened_reading() {
        let local = web_consumer();
        let mut pair = retype_pair(ManifestTypeKind::Response, Some("{ scope: string; }"));
        pair.producer_unwidened = Some("{ scope: \"all\" | \"specific\"; }".to_string());
        let blamed = HashSet::from([pair.spec.pair_key.clone()]);
        let pairs = [pair];
        let (items, _) = retype_items(&pairs, &blamed, &local);
        assert_eq!(
            items["web"][0].producer_unwidened_type.as_deref(),
            Some("{ scope: \"all\" | \"specific\"; }")
        );

        let mut loose = retype_pair(ManifestTypeKind::Response, Some("{ scope: string; }"));
        loose.producer_unwidened = Some("{ scope: \"all\"; meta: any; }".to_string());
        let blamed = HashSet::from([loose.spec.pair_key.clone()]);
        let loose = [loose];
        let (items, _) = retype_items(&loose, &blamed, &local);
        assert_eq!(
            items["web"][0].producer_unwidened_type, None,
            "a reading with a top type in it could agree with anything"
        );
    }

    /// carrick#1516: an inference whose handler returns a literal TypeScript
    /// widened is captured twice: the published type under its own alias, the
    /// unwidened reading under the sibling alias. Equal texts, or a reading
    /// with a top type in it, add nothing.
    #[test]
    fn the_unwidened_reading_is_captured_beside_the_published_type() {
        let request = InferRequestItem {
            member: None,
            result: None,
            file_path: "/repo/src/routes.ts".to_string(),
            line_number: 7,
            span_start: None,
            span_end: None,
            expression_text: None,
            expression_line: None,
            infer_kind: InferKind::ResponseBody,
            alias: Some("Endpoint_a_Response".to_string()),
            param_name: None,
            route_path: None,
            at_registration: false,
            result_unanswered: false,
            through_call: None,
            handler_lines: None,
            place: None,
        };
        let with = |unwidened: Option<&str>| {
            let mut inf = inferred("Endpoint_a_Response", "{ scope: string; }", None, None);
            inf.unwidened_type_string = unwidened.map(str::to_string);
            derive_capture_anchors(
                &[],
                std::slice::from_ref(&request),
                &[],
                &[inf],
                &["Endpoint_a_Response".to_string()],
                "/repo",
            )
        };
        let literal = |anchor: &CaptureAnchor| match anchor {
            CaptureAnchor::Literal {
                alias, type_text, ..
            } => (alias.clone(), type_text.clone()),
            other => panic!("expected a literal anchor, got {other:?}"),
        };

        let anchors = with(Some("{ scope: \"all\" | \"specific\"; }"));
        assert_eq!(
            anchors.iter().map(literal).collect::<Vec<_>>(),
            vec![
                (
                    "Endpoint_a_Response".to_string(),
                    "{ scope: string; }".to_string()
                ),
                (
                    "Endpoint_a_Response_Unwidened".to_string(),
                    "{ scope: \"all\" | \"specific\"; }".to_string()
                ),
            ]
        );
        assert_eq!(with(None).len(), 1);
        assert_eq!(with(Some("{ scope: string; }")).len(), 1);
        assert_eq!(with(Some("{ scope: any; }")).len(), 1);
    }

    /// A symbol anchor whose declaring file is not on disk (a framework
    /// hint such as `Response`) is not emitted; the alias keeps its infer
    /// anchor.
    #[test]
    fn a_symbol_anchor_in_a_missing_file_is_not_emitted() {
        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::write(dir.path().join("types.ts"), "export interface Order {}\n").unwrap();
        let root = dir.path().to_string_lossy().to_string();
        let explicit = |file: &str| SymbolRequest {
            symbol_name: "Order".to_string(),
            source_file: file.to_string(),
            alias: Some("Endpoint_a_Response".to_string()),
            array_depth: Some(1),
            payload_borrow_witness: false,
            consumer_response: false,
        };
        let run = |file: &str| {
            derive_capture_anchors(
                &[explicit(file)],
                &[],
                &[],
                &[],
                &["Endpoint_a_Response".to_string()],
                &root,
            )
        };
        let is_symbol = |anchors: &[CaptureAnchor]| {
            anchors
                .iter()
                .any(|a| matches!(a, CaptureAnchor::Symbol { .. }))
        };
        assert!(is_symbol(&run(&format!("{root}/types.ts"))));
        assert!(!is_symbol(&run(&format!(
            "{root}/node_modules/express/index.d.ts"
        ))));
    }

    /// carrick#1842: a body the call site reads as raw text marks the literal
    /// anchor that publishes the inference's text, and no other anchor.
    #[test]
    fn a_raw_text_read_marks_the_literal_anchor_that_publishes_it() {
        let request = |alias: &str| InferRequestItem {
            member: None,
            result: None,
            file_path: "/repo/src/client.ts".to_string(),
            line_number: 9,
            span_start: None,
            span_end: None,
            expression_text: None,
            expression_line: None,
            infer_kind: InferKind::CallResult,
            alias: Some(alias.to_string()),
            param_name: None,
            route_path: None,
            at_registration: false,
            result_unanswered: false,
            through_call: None,
            handler_lines: None,
            place: None,
        };
        let mut text_read = inferred("Endpoint_a_Response_Call1", "string", None, None);
        text_read.infer_kind = InferKind::CallResult;
        text_read.raw_text_read = true;
        let mut json_string = inferred("Endpoint_b_Response_Call2", "string", None, None);
        json_string.infer_kind = InferKind::CallResult;
        let anchors = derive_capture_anchors(
            &[],
            &[
                request("Endpoint_a_Response_Call1"),
                request("Endpoint_b_Response_Call2"),
            ],
            &[],
            &[text_read, json_string],
            &[
                "Endpoint_a_Response_Call1".to_string(),
                "Endpoint_b_Response_Call2".to_string(),
                "Endpoint_c_Response_Call3".to_string(),
            ],
            "/repo",
        );
        let marks: Vec<(&str, bool)> = anchors
            .iter()
            .map(|anchor| match anchor {
                CaptureAnchor::Literal {
                    alias,
                    raw_text_read,
                    ..
                } => (alias.as_str(), *raw_text_read),
                other => panic!("expected a literal anchor, got {other:?}"),
            })
            .collect();
        assert_eq!(
            marks,
            vec![
                ("Endpoint_a_Response_Call1", true),
                ("Endpoint_b_Response_Call2", false),
                ("Endpoint_c_Response_Call3", false),
            ]
        );
        let wire = serde_json::to_value(&anchors[0]).unwrap();
        assert_eq!(wire["raw_text_read"], serde_json::json!(true));
        let unmarked = serde_json::to_value(&anchors[1]).unwrap();
        assert!(unmarked.get("raw_text_read").is_none(), "{unmarked}");
    }

    /// carrick#2814: a route body whose handler works with no body sent is
    /// marked on the literal anchor that publishes the inference's text, and
    /// no other anchor.
    #[test]
    fn an_absent_body_tolerated_mark_rides_the_literal_anchor_that_publishes_it() {
        let request = |alias: &str| InferRequestItem {
            member: None,
            result: None,
            file_path: "/repo/src/routes.ts".to_string(),
            line_number: 4,
            span_start: None,
            span_end: None,
            expression_text: None,
            expression_line: None,
            infer_kind: InferKind::RequestBody,
            alias: Some(alias.to_string()),
            param_name: None,
            route_path: None,
            at_registration: false,
            result_unanswered: false,
            through_call: None,
            handler_lines: None,
            place: None,
        };
        let mut tolerant = inferred("Endpoint_a_Request", "{ limit?: number }", None, None);
        tolerant.infer_kind = InferKind::RequestBody;
        tolerant.absent_body_tolerated = true;
        let mut strict = inferred("Endpoint_b_Request", "{ limit?: number }", None, None);
        strict.infer_kind = InferKind::RequestBody;
        let anchors = derive_capture_anchors(
            &[],
            &[request("Endpoint_a_Request"), request("Endpoint_b_Request")],
            &[],
            &[tolerant, strict],
            &[
                "Endpoint_a_Request".to_string(),
                "Endpoint_b_Request".to_string(),
                "Endpoint_c_Request".to_string(),
            ],
            "/repo",
        );
        let marks: Vec<(&str, bool)> = anchors
            .iter()
            .map(|anchor| match anchor {
                CaptureAnchor::Literal {
                    alias,
                    absent_body_tolerated,
                    ..
                } => (alias.as_str(), *absent_body_tolerated),
                other => panic!("expected a literal anchor, got {other:?}"),
            })
            .collect();
        assert_eq!(
            marks,
            vec![
                ("Endpoint_a_Request", true),
                ("Endpoint_b_Request", false),
                ("Endpoint_c_Request", false),
            ]
        );
        let wire = serde_json::to_value(&anchors[0]).unwrap();
        assert_eq!(wire["absent_body_tolerated"], serde_json::json!(true));
        let unmarked = serde_json::to_value(&anchors[1]).unwrap();
        assert!(
            unmarked.get("absent_body_tolerated").is_none(),
            "{unmarked}"
        );
    }

    #[test]
    fn a_consumer_is_to_blame_only_for_a_type_a_retype_can_settle() {
        let verdict = |side: Option<VerdictSide>, gate: Option<&str>| {
            crate::services::type_sidecar::CheckVerdict {
                pair_id: "id".to_string(),
                pair_key: "key".to_string(),
                bucket: VerdictBucket::Unverifiable,
                gate: gate.map(str::to_string),
                diagnostic: None,
                codes: Vec::new(),
                resolved: false,
                unresolved_reason: Some("why".to_string()),
                unresolved_side: side,
                notes: Vec::new(),
                foreign_kind: None,
            }
        };
        let consumer = Some(VerdictSide::Consumer);
        assert!(consumer_to_blame(&verdict(
            consumer,
            Some("consumer:unknown")
        )));
        assert!(consumer_to_blame(&verdict(
            consumer,
            Some("capture:consumer:any")
        )));
        // A deep finding on a compared pair carries no gate.
        assert!(consumer_to_blame(&verdict(consumer, None)));
        assert!(!consumer_to_blame(&verdict(
            Some(VerdictSide::Producer),
            Some("producer:any")
        )));
        assert!(!consumer_to_blame(&verdict(None, Some("assignment:other"))));
        // It reads no body: there is no use of a response to judge.
        assert!(!consumer_to_blame(&verdict(
            consumer,
            Some("consumer:void")
        )));
        assert!(!consumer_to_blame(&verdict(
            consumer,
            Some("consumer:form")
        )));
        // It reads bytes (carrick#1793): a blob or a buffer states no shape,
        // so retyping its call with the producer's type has nothing to judge.
        assert!(!consumer_to_blame(&verdict(
            consumer,
            Some("consumer:bytes")
        )));
        // It reads the body as raw text (carrick#1842): retyping its call with
        // the producer's type would judge a text read against a JSON shape.
        assert!(!consumer_to_blame(&verdict(
            consumer,
            Some("consumer:text")
        )));
        // Its type reads another service's declaration (carrick#1047): the
        // retype would read it a second time across services.
        assert!(!consumer_to_blame(&verdict(
            consumer,
            Some("foreign:consumer")
        )));
    }

    #[test]
    fn a_foreign_gate_settles_and_is_counted() {
        // It comes from the two types and the stubs loaded beside them, not
        // from how the run went (carrick#1047).
        assert!(!gate_from_run("foreign:producer"));
        assert!(!gate_from_run("foreign:consumer"));
        use crate::services::type_sidecar::ForeignKind;
        let verdict = |gate: Option<&str>, kind: Option<ForeignKind>| {
            crate::services::type_sidecar::CheckVerdict {
                pair_id: "id".to_string(),
                pair_key: "key".to_string(),
                bucket: VerdictBucket::Unverifiable,
                gate: gate.map(str::to_string),
                diagnostic: None,
                codes: Vec::new(),
                resolved: false,
                unresolved_reason: None,
                unresolved_side: None,
                notes: Vec::new(),
                foreign_kind: kind,
            }
        };
        assert_eq!(
            foreign_gate_line(&[
                verdict(Some("foreign:producer"), Some(ForeignKind::Hit)),
                verdict(Some("foreign:producer"), Some(ForeignKind::Budget)),
                verdict(Some("foreign:consumer"), Some(ForeignKind::Hit)),
                verdict(Some("foreign:consumer"), Some(ForeignKind::NoProgram)),
                verdict(Some("poison:producer"), None),
                verdict(None, None),
            ])
            .as_deref(),
            Some(
                "v2 check foreign: 4 pair(s) read another service's declaration (2 producer, 2 consumer; hits 2, budget 1, no_program 1)"
            )
        );
        // The kind reads off the wire as the compiler engine writes it.
        let wire: crate::services::type_sidecar::CheckVerdict =
            serde_json::from_value(serde_json::json!({
                "pair_id": "id", "pair_key": "key", "bucket": "unverifiable",
                "gate": "foreign:consumer", "codes": [], "foreign_kind": "no_program"
            }))
            .unwrap();
        assert_eq!(wire.foreign_kind, Some(ForeignKind::NoProgram));
        assert_eq!(
            foreign_gate_line(&[verdict(Some("poison:consumer"), None)]),
            None
        );
    }

    #[test]
    fn a_consumer_without_a_surface_is_the_side_to_blame() {
        let key = OperationKey::http("POST", "/p");
        let producer = entry(
            key.clone(),
            ManifestRole::Producer,
            ManifestTypeKind::Response,
            "P",
            "src/routes.ts",
            3,
            ManifestTypeState::Explicit,
        );
        let consumer = entry(
            key,
            ManifestRole::Consumer,
            ManifestTypeKind::Response,
            "C",
            "src/client.ts",
            8,
            ManifestTypeState::Unknown,
        );
        let pairs = build_check_pairs(&[
            repo("api", None, vec![producer.clone()], Some(fake_artifact())),
            repo("web", None, vec![consumer.clone()], None),
        ]);
        assert_eq!(pairs[0].pre_verdict_side, Some(VerdictSide::Consumer));
        let pairs = build_check_pairs(&[
            repo("api", None, vec![producer], None),
            repo("web", None, vec![consumer], Some(fake_artifact())),
        ]);
        assert_eq!(pairs[0].pre_verdict_side, Some(VerdictSide::Producer));
    }

    #[test]
    fn a_retype_answer_lands_on_the_outcome() {
        let pair = retype_pair(ManifestTypeKind::Response, Some("{ y: number; }"));
        let unresolved = || {
            outcome_for(
                &pair,
                VerdictBucket::Unverifiable,
                Some("consumer:unknown".to_string()),
                Some("the consumer type resolved to 'unknown'".to_string()),
                false,
                Some("the consumer type is 'unknown'".to_string()),
                Vec::new(),
            )
        };
        let answer = |outcome: RetypeVerdict, reason: Option<&str>| RetypeOutcome {
            item_id: pair.spec.pair_key.clone(),
            outcome,
            diagnostics: vec![crate::services::type_sidecar::RetypeDiagnostic {
                line: 9,
                code: 2339,
                message: "Property 'x' does not exist on type '{ y: number; }'.".to_string(),
            }],
            reason: reason.map(str::to_string),
            run_failed: false,
        };

        let mut mismatch = unresolved();
        apply_retype(
            &mut mismatch,
            &answer(RetypeVerdict::Mismatch, None),
            STATED_FORM,
        );
        assert_eq!(mismatch.bucket, VerdictBucket::Incompatible);
        assert!(mismatch.resolved);
        assert_eq!(mismatch.unresolved_reason, None);
        assert_eq!(
            mismatch.diagnostic.as_deref(),
            Some(
                "the consumer uses what the producer's response does not provide: \
                 src/client.ts:9: Property 'x' does not exist on type '{ y: number; }'."
            )
        );
        assert_eq!(mismatch.notes, vec![RETYPE_NOTE.to_string()]);
        // carrick#1517: the finding names these reads as the consumer's side.
        assert_eq!(mismatch.consumer_reads, vec![9]);

        let mut agrees = unresolved();
        apply_retype(
            &mut agrees,
            &answer(RetypeVerdict::Agrees, None),
            STATED_FORM,
        );
        assert_eq!(agrees.bucket, VerdictBucket::Compatible);
        assert!(agrees.resolved);
        assert_eq!((agrees.gate, agrees.diagnostic), (None, None));

        // carrick#1516: its own class, a fact, and never a mismatch reason:
        // what the declared type fails on is a note.
        let mut wider = unresolved();
        apply_retype(&mut wider, &answer(RetypeVerdict::Wider, None), STATED_FORM);
        assert_eq!(wider.bucket, VerdictBucket::ProducerWider);
        assert!(wider.resolved);
        assert_eq!(wider.unresolved_reason, None);
        assert_eq!(wider.diagnostic, None);
        assert_eq!(
            wider.notes,
            vec![
                format!(
                    "{PRODUCER_WIDER_NOTE}; against the declared type: src/client.ts:9: \
                     Property 'x' does not exist on type '{{ y: number; }}'."
                ),
                RETYPE_NOTE.to_string(),
            ]
        );

        let mut abstain = unresolved();
        apply_retype(
            &mut abstain,
            &answer(
                RetypeVerdict::Abstain,
                Some("the consumer never reads the response"),
            ),
            STATED_FORM,
        );
        assert_eq!(abstain.bucket, VerdictBucket::Unverifiable);
        assert!(!abstain.resolved);
        assert_eq!(
            abstain.unresolved_reason.as_deref(),
            Some(
                "the consumer type is 'unknown'; retyping the consumer's call did not decide \
                 it: the consumer never reads the response"
            )
        );
    }

    #[test]
    fn only_pairs_this_run_answers_for_are_logged() {
        let local = web_consumer();
        let response = retype_pair(ManifestTypeKind::Response, Some("{ id: string; }"));
        assert!(worth_logging(&response, &local));
        // Two peers: nothing this run scanned.
        assert!(!worth_logging(&response, &LocalConsumers::new()));
        // A request half where neither side publishes a body type.
        let bodiless = retype_pair(ManifestTypeKind::Request, None);
        assert!(!worth_logging(&bodiless, &local));
        // One side does state a body: that half is worth a line.
        let with_body = retype_pair(ManifestTypeKind::Request, Some("{ id: string; }"));
        assert!(worth_logging(&with_body, &local));
    }

    #[test]
    fn a_retype_never_downgrades_a_proven_mismatch() {
        let pair = retype_pair(ManifestTypeKind::Response, Some("{ y: number; }"));
        let verdict = crate::services::type_sidecar::CheckVerdict {
            pair_id: "id".to_string(),
            pair_key: pair.spec.pair_key.clone(),
            bucket: VerdictBucket::Incompatible,
            gate: None,
            diagnostic: Some("Property 'y' is missing".to_string()),
            codes: vec![2741],
            resolved: false,
            unresolved_reason: Some("the consumer type carries 'any' at 'meta'".to_string()),
            unresolved_side: Some(VerdictSide::Consumer),
            notes: Vec::new(),
            foreign_kind: None,
        };
        assert!(
            !consumer_to_blame(&verdict),
            "a check_v2 mismatch with a consumer deep-any is not a retype candidate"
        );
        let mut outcome = outcome_for(
            &pair,
            verdict.bucket,
            verdict.gate.clone(),
            verdict.diagnostic.clone(),
            verdict.resolved,
            verdict.unresolved_reason.clone(),
            Vec::new(),
        );
        apply_retype(
            &mut outcome,
            &RetypeOutcome {
                item_id: pair.spec.pair_key.clone(),
                outcome: RetypeVerdict::Agrees,
                diagnostics: Vec::new(),
                reason: None,
                run_failed: false,
            },
            STATED_FORM,
        );
        assert_eq!(outcome.bucket, VerdictBucket::Incompatible);
        assert_eq!(
            outcome.diagnostic.as_deref(),
            Some("Property 'y' is missing")
        );
        assert!(!outcome.resolved);
    }

    /// carrick#1538: the check itself files `producer_wider`, for a consumer
    /// that states its type. The verdict reads off the wire into its own
    /// bucket, is no retype candidate, survives the passes that rewrite a
    /// mismatch, and is stored as a compatible fact with the class beside it.
    #[test]
    fn a_producer_wider_check_verdict_is_stored_compatible_with_the_class() {
        let pair = retype_pair(ManifestTypeKind::Response, Some("{ scope: string; }"));
        let frame = serde_json::json!({
            "pair_id": "id",
            "pair_key": pair.spec.pair_key,
            "bucket": "producer_wider",
            "codes": [2322],
            "resolved": true,
            "notes": [],
        });
        let verdict: crate::services::type_sidecar::CheckVerdict =
            serde_json::from_value(frame).expect("the check frame deserialises");
        assert_eq!(verdict.bucket, VerdictBucket::ProducerWider);
        assert!(!consumer_to_blame(&verdict));

        let outcome = outcome_for(
            &pair,
            verdict.bucket,
            verdict.gate.clone(),
            verdict.diagnostic.clone(),
            verdict.resolved,
            verdict.unresolved_reason.clone(),
            verdict.notes.clone(),
        );
        let mut outcomes = vec![outcome];
        hold_back_same_service_mismatches(&mut outcomes, &HashSet::new());
        abstain_on_unstated_modes(std::slice::from_ref(&pair), &mut outcomes);
        assert_eq!(outcomes[0].bucket, VerdictBucket::ProducerWider);

        let half = stored_response_half(&outcomes[0]);
        assert_eq!(half.verdict, crate::operation::TypeVerdict::Compatible);
        assert!(half.producer_wider);
        assert!(half.resolved);
        assert_eq!(half.reason, None);
    }

    /// T4a: every judged pair carries its outcome and why in
    /// the run's record, one reason kind per way the code can leave a pair
    /// unverifiable.
    #[test]
    fn a_pair_verdict_record_states_the_outcome_and_the_reason_kind() {
        let pair = retype_pair(ManifestTypeKind::Response, Some("{ y: number; }"));
        let mk = |bucket, gate: Option<&str>, resolved, reason: Option<&str>| {
            outcome_for(
                &pair,
                bucket,
                gate.map(str::to_string),
                None,
                resolved,
                reason.map(str::to_string),
                Vec::new(),
            )
        };
        let head = "Pair verdict: POST /p response (src/client.ts:8 in web against api)";

        // Unresolved side: the check named it, the outcome does not carry it.
        let unresolved = mk(
            VerdictBucket::Unverifiable,
            Some("capture:consumer:any"),
            false,
            Some("the consumer type is 'unknown'"),
        );
        assert_eq!(
            pair_verdict_line(&unresolved, Some(VerdictSide::Consumer), false),
            format!(
                "{head}: unverifiable resolved=false judged=true gate=capture:consumer:any reason_kind=unresolved-side:consumer: the consumer type is 'unknown'"
            )
        );

        // Abstain: a held-back same-service mismatch.
        let mut held = vec![same_service_outcome(
            VerdictBucket::Incompatible,
            Some("Property 'y' is missing"),
            Vec::new(),
        )];
        hold_back_same_service_mismatches(&mut held, &HashSet::new());
        let line = pair_verdict_line(&held[0], None, false);
        assert!(line.contains("unverifiable resolved=false judged=true gate=same_service reason_kind=abstain: a mismatch between"), "{line}");

        // The run did not judge it: no verdict returned.
        let not_judged = not_judged(mk(
            VerdictBucket::Unverifiable,
            None,
            false,
            Some("the check returned no verdict for this pair"),
        ));
        let line = pair_verdict_line(&not_judged, None, false);
        assert!(
            line.contains(
                "judged=false gate=none reason_kind=not-judged: the check returned no verdict"
            ),
            "{line}"
        );

        // Unresolved with no side: a pre-verdicted pair.
        let pre = pre_verdict_outcome(
            &pair,
            &PreVerdict::NotCompared {
                reason: "no capture surface".to_string(),
            },
        );
        let line = pair_verdict_line(&pre, None, true);
        assert!(
            line.contains("reason_kind=unresolved source=main: no capture surface"),
            "{line}"
        );

        // Stored unverifiable, nothing unresolved and no reason: the record
        // says so (the "Types not verified" line stayed silent for it).
        let silent = mk(VerdictBucket::Unverifiable, None, true, None);
        assert_eq!(unresolved_pair_line(&silent), None);
        let line = pair_verdict_line(&silent, None, false);
        assert!(
            line.contains(
                "unverifiable resolved=true judged=true gate=none reason_kind=unrecorded"
            ),
            "{line}"
        );

        // A fact.
        let fact = mk(VerdictBucket::Compatible, None, true, None);
        assert!(
            pair_verdict_line(&fact, None, false)
                .contains("compatible resolved=true judged=true gate=none reason_kind=fact")
        );
    }

    /// The CI log states each unverified pair and why (carrick#1491): the
    /// smoke run listed a pair as not verifiable and printed no reason.
    #[test]
    fn an_unverified_pair_is_logged_with_its_reason() {
        let pair = retype_pair(ManifestTypeKind::Response, None);
        let outcome = outcome_for(
            &pair,
            VerdictBucket::GateCaughtBakedAny,
            Some("capture:consumer:any".to_string()),
            None,
            false,
            Some("the consumer type carries 'any' at '<1>'".to_string()),
            Vec::new(),
        );
        assert_eq!(
            unresolved_pair_line(&outcome).as_deref(),
            Some(
                "Types not verified: POST /p response (src/client.ts:8 in web against api): \
                 the consumer type carries 'any' at '<1>'"
            )
        );
        let fact = outcome_for(
            &pair,
            VerdictBucket::Compatible,
            None,
            None,
            true,
            None,
            Vec::new(),
        );
        assert_eq!(unresolved_pair_line(&fact), None);
    }

    #[test]
    fn consumer_call_locators_keep_the_first_call_result_per_alias() {
        let item = |kind: InferKind, alias: &str, line: u32| InferRequestItem {
            member: None,
            result: None,
            file_path: "/repo/web/src/client.ts".to_string(),
            line_number: line,
            span_start: Some(line * 10),
            span_end: Some(line * 10 + 5),
            expression_text: None,
            expression_line: None,
            infer_kind: kind,
            alias: Some(alias.to_string()),
            param_name: None,
            route_path: None,
            at_registration: false,
            result_unanswered: false,
            through_call: None,
            handler_lines: None,
            place: None,
        };
        let calls = consumer_call_locators(&[
            item(InferKind::RequestBody, "Req", 3),
            item(InferKind::CallResult, "C", 8),
            item(InferKind::CallResult, "C", 12),
        ]);
        assert_eq!(calls.len(), 1, "only call results are retyped: {calls:?}");
        assert_eq!(calls["C"].line_number, 8);
        assert_eq!(calls["C"].span_start, Some(80));
    }

    // ---- derive_capture_anchors -------------------------------------------

    /// A declaring file that exists on disk, so a symbol anchor in a test is
    /// not dropped as unbundleable (`derive_capture_anchors`).
    fn types_file() -> String {
        static DIR: std::sync::OnceLock<tempfile::TempDir> = std::sync::OnceLock::new();
        let dir = DIR.get_or_init(|| {
            let dir = tempfile::tempdir().expect("tempdir");
            std::fs::write(dir.path().join("types.ts"), "export interface Order {}\n").unwrap();
            dir
        });
        dir.path().join("types.ts").to_string_lossy().into_owned()
    }

    /// Precedence per alias mirrors the v1 bundle: symbol wins over infer,
    /// infer wins over literal; aliases pass through byte-identical.
    #[test]
    fn derive_anchors_precedence_and_alias_passthrough() {
        let explicit = vec![SymbolRequest {
            symbol_name: "Order".to_string(),
            source_file: types_file(),
            alias: Some("Endpoint_a_Response".to_string()),
            array_depth: Some(1),
            payload_borrow_witness: false,
            consumer_response: false,
        }];
        let infer = vec![
            crate::services::type_sidecar::InferRequestItem {
                member: None,
                result: None,
                file_path: "/repo/src/handler.ts".to_string(),
                line_number: 7,
                span_start: Some(10),
                span_end: Some(20),
                expression_text: None,
                expression_line: None,
                infer_kind: InferKind::ResponseBody,
                alias: Some("Endpoint_a_Response".to_string()),
                param_name: None,
                route_path: None,
                at_registration: false,
                result_unanswered: false,
                through_call: None,
                handler_lines: None,
                place: None,
            },
            crate::services::type_sidecar::InferRequestItem {
                member: None,
                result: None,
                file_path: "/repo/src/handler.ts".to_string(),
                line_number: 9,
                span_start: None,
                span_end: None,
                expression_text: Some("payload".to_string()),
                expression_line: Some(9),
                infer_kind: InferKind::ResponseBody,
                alias: Some("Endpoint_b_Response".to_string()),
                param_name: None,
                route_path: None,
                at_registration: false,
                result_unanswered: false,
                through_call: None,
                handler_lines: None,
                place: None,
            },
        ];
        let inline = vec![
            ("Endpoint_b_Response".to_string(), "Widget".to_string()),
            (
                "Endpoint_c_Response".to_string(),
                "{ ok: boolean }".to_string(),
            ),
        ];

        let anchors = derive_capture_anchors(&explicit, &infer, &inline, &[], &[], "/repo");
        assert_eq!(anchors.len(), 3);

        match &anchors[0] {
            CaptureAnchor::Symbol {
                alias,
                array_depth,
                source_file,
                ..
            } => {
                assert_eq!(alias, "Endpoint_a_Response");
                assert_eq!(*array_depth, Some(1));
                assert_eq!(*source_file, types_file());
            }
            other => panic!("expected symbol anchor, got {:?}", other),
        }
        match &anchors[1] {
            CaptureAnchor::Infer {
                alias, source_file, ..
            } => {
                assert_eq!(alias, "Endpoint_b_Response");
                // Absolute path under the repo root is relativized for the wire.
                assert_eq!(source_file, "src/handler.ts");
            }
            other => panic!("expected infer anchor, got {:?}", other),
        }
        match &anchors[2] {
            CaptureAnchor::Literal {
                alias, type_text, ..
            } => {
                assert_eq!(alias, "Endpoint_c_Response");
                assert_eq!(type_text, "{ ok: boolean }");
            }
            other => panic!("expected literal anchor, got {:?}", other),
        }
    }

    fn inferred(
        alias: &str,
        type_string: &str,
        primary_type_symbol: Option<&str>,
        array_depth: Option<u32>,
    ) -> crate::services::type_sidecar::InferredType {
        crate::services::type_sidecar::InferredType {
            body_member: None,
            alias: alias.to_string(),
            type_string: type_string.to_string(),
            is_explicit: false,
            source_location: crate::services::type_sidecar::SourceLocation {
                file_path: "/repo/src/handler.ts".to_string(),
                start_line: 7,
                end_line: 7,
                start_column: Some(0),
                end_column: Some(0),
            },
            infer_kind: InferKind::ResponseBody,
            primary_type_symbol: primary_type_symbol.map(str::to_string),
            array_depth,
            type_home: None,
            declaring_package: None,
            member_return_type: None,
            any_provenance: Vec::new(),
            unwidened_type_string: None,
            unwidened_out_of_budget: false,
            stated_body: None,
            printed_names: Vec::new(),
            raw_text_read: false,
            place_member_read: false,
            absent_body_tolerated: false,
            response_modes: None,
            model_symbol_relation: None,
            machinery: false,
            anchor_machinery: false,
            read_spans: Vec::new(),
        }
    }

    fn order_explicit(alias: &str) -> SymbolRequest {
        SymbolRequest {
            symbol_name: "Order".to_string(),
            source_file: types_file(),
            alias: Some(alias.to_string()),
            // The join found no depth to copy — the LLM anchor is bare by
            // schema contract, so this is the state every unjoined alias is in.
            array_depth: None,
            payload_borrow_witness: false,
            consumer_response: false,
        }
    }

    fn response_body_infer(alias: &str) -> InferRequestItem {
        InferRequestItem {
            member: None,
            result: None,
            file_path: "/repo/src/handler.ts".to_string(),
            line_number: 7,
            span_start: Some(10),
            span_end: Some(20),
            // A located send: the text names the payload (a span alone at a
            // registration call does not, carrick#4079).
            expression_text: Some("res.json(body)".to_string()),
            expression_line: None,
            infer_kind: InferKind::ResponseBody,
            alias: Some(alias.to_string()),
            param_name: None,
            route_path: None,
            at_registration: false,
            result_unanswered: false,
            through_call: None,
            handler_lines: None,
            place: None,
        }
    }

    /// carrick#1841: a symbol requested for a consumer's response carries
    /// that fact onto its capture anchor, where the sidecar reads a response
    /// table keyed by status code as its 2xx body. Any other symbol anchor
    /// does not carry it.
    #[test]
    fn a_consumer_response_symbol_keeps_its_marker_on_the_capture_anchor() {
        let explicit = vec![
            SymbolRequest {
                consumer_response: true,
                ..order_explicit("Endpoint_consumer_Response")
            },
            order_explicit("Endpoint_producer_Response"),
        ];

        let anchors = derive_capture_anchors(&explicit, &[], &[], &[], &[], "/repo");

        let markers: Vec<(&str, bool)> = anchors
            .iter()
            .map(|anchor| match anchor {
                CaptureAnchor::Symbol {
                    alias,
                    consumer_response,
                    ..
                } => (alias.as_str(), *consumer_response),
                other => panic!("expected symbol anchors, got {other:?}"),
            })
            .collect();
        assert_eq!(
            markers,
            vec![
                ("Endpoint_consumer_Response", true),
                ("Endpoint_producer_Response", false),
            ]
        );
    }

    /// carrick#2814: a route whose body type the model named is published by
    /// a symbol anchor. The inferrer's absent-body mark for its alias rides
    /// that anchor too; an alias the inferrer did not mark carries none.
    #[test]
    fn an_absent_body_tolerated_mark_rides_the_symbol_anchor_that_publishes_it() {
        let explicit = vec![
            order_explicit("Endpoint_a_Request"),
            order_explicit("Endpoint_b_Request"),
        ];
        let mut tolerant = inferred("Endpoint_a_Request", "{ limit?: number }", None, None);
        tolerant.infer_kind = InferKind::RequestBody;
        tolerant.absent_body_tolerated = true;
        let mut strict = inferred("Endpoint_b_Request", "{ limit?: number }", None, None);
        strict.infer_kind = InferKind::RequestBody;

        let anchors =
            derive_capture_anchors(&explicit, &[], &[], &[tolerant, strict], &[], "/repo");

        let marks: Vec<(&str, bool)> = anchors
            .iter()
            .map(|anchor| match anchor {
                CaptureAnchor::Symbol {
                    alias,
                    absent_body_tolerated,
                    ..
                } => (alias.as_str(), *absent_body_tolerated),
                other => panic!("expected symbol anchors, got {other:?}"),
            })
            .collect();
        assert_eq!(
            marks,
            vec![("Endpoint_a_Request", true), ("Endpoint_b_Request", false)]
        );
        let wire = serde_json::to_value(&anchors[0]).unwrap();
        assert_eq!(wire["absent_body_tolerated"], serde_json::json!(true));
        let unmarked = serde_json::to_value(&anchors[1]).unwrap();
        assert!(
            unmarked.get("absent_body_tolerated").is_none(),
            "{unmarked}"
        );
    }

    /// A manifest alias no type request reached still has to reach the
    /// surface, or the check's probe import fails and the pair reads "the
    /// surface export is missing or renamed" — a false statement that sends a
    /// reader hunting for a rename (carrick-cloud#1184).
    ///
    /// Live repro: on `scanner-evals` the producing service's manifest carried
    /// two route aliases (`type_state: unknown`, `line_number: 1`) while its
    /// capture stub listed 12 aliases, none of them those two. Every one of
    /// the project's 52 judged probe rows failed on that missing import.
    #[test]
    fn an_unrequested_manifest_alias_ships_as_an_unknown_placeholder() {
        let explicit = vec![order_explicit("Endpoint_requested_Response")];
        let manifest = vec![
            "Endpoint_unrequested_Response".to_string(),
            "Endpoint_requested_Response".to_string(),
            "Endpoint_alsoMissing_Request".to_string(),
            // A manifest can name the same alias on several rows (one per
            // dispatch case on a body-dispatch route); the surface declares it
            // once.
            "Endpoint_alsoMissing_Request".to_string(),
        ];

        let anchors = derive_capture_anchors(&explicit, &[], &[], &[], &manifest, "/repo");

        assert_eq!(
            anchors.len(),
            3,
            "one anchor per distinct alias, requested or not: {anchors:?}"
        );
        assert!(
            matches!(&anchors[0], CaptureAnchor::Symbol { alias, .. }
                if alias == "Endpoint_requested_Response"),
            "a requested alias keeps its real anchor: {:?}",
            anchors[0]
        );
        let placeholders: Vec<(&str, &str)> = anchors[1..]
            .iter()
            .map(|anchor| match anchor {
                CaptureAnchor::Literal {
                    alias,
                    type_text,
                    anchor_origin,
                    source_file,
                    ..
                } => {
                    assert_eq!(*anchor_origin, AnchorOrigin::ManifestPlaceholder);
                    assert_eq!(*source_file, None, "`unknown` names no file to load");
                    (alias.as_str(), type_text.as_str())
                }
                other => panic!("expected a placeholder literal, got {other:?}"),
            })
            .collect();
        assert_eq!(
            placeholders,
            vec![
                ("Endpoint_alsoMissing_Request", "unknown"),
                ("Endpoint_unrequested_Response", "unknown"),
            ],
            "sorted, so the surface order follows the manifest and not a hash walk"
        );
    }

    /// carrick#4154: a call whose result label went unanswered is published
    /// `unknown` with `site_unreadable`, even beside an inference for its
    /// alias (the envelope read without the label), and is never retyped.
    #[test]
    fn an_unanswered_result_label_publishes_the_call_unread() {
        let mut call = response_body_infer("Endpoint_call_Response");
        call.infer_kind = InferKind::CallResult;
        call.result_unanswered = true;
        let envelope = inferred(
            "Endpoint_call_Response",
            "{ data: { id: string; }; status: number; }",
            None,
            None,
        );

        let anchors = derive_capture_anchors(
            &[],
            std::slice::from_ref(&call),
            &[],
            &[envelope],
            &[],
            "/repo",
        );

        assert_eq!(anchors.len(), 1, "{anchors:#?}");
        let CaptureAnchor::Literal {
            alias,
            type_text,
            unread_cause,
            ..
        } = &anchors[0]
        else {
            panic!("expected an unread literal, got {:?}", anchors[0]);
        };
        assert_eq!(
            (alias.as_str(), type_text.as_str(), *unread_cause),
            ("Endpoint_call_Response", "unknown", Some("site_unreadable"))
        );
        assert!(consumer_call_locators(&[call]).is_empty());
    }

    /// carrick#1836: the sidecar's printer writes some names bare, and only the
    /// inference knows what they meant. Both texts it published reach the
    /// capture with that record, or the capture reads the names nowhere.
    #[test]
    fn derive_anchors_hand_the_printed_names_to_both_literal_texts() {
        let infer = vec![response_body_infer("Endpoint_row_Response")];
        let names = vec![crate::services::type_sidecar::PrintedName {
            name: "Status".to_string(),
            file: "/repo/src/db/enums.ts".to_string(),
            export_path: vec!["Status".to_string()],
        }];
        let mut inference = inferred(
            "Endpoint_row_Response",
            "{ status: Status; scope: string; }",
            None,
            None,
        );
        inference.unwidened_type_string = Some("{ status: Status; scope: \"all\"; }".to_string());
        inference.printed_names = names.clone();

        let anchors = derive_capture_anchors(&[], &infer, &[], &[inference], &[], "/repo");

        let printed: Vec<(&str, &[crate::services::type_sidecar::PrintedName])> = anchors
            .iter()
            .map(|anchor| match anchor {
                CaptureAnchor::Literal {
                    alias,
                    printed_names,
                    ..
                } => (alias.as_str(), printed_names.as_slice()),
                other => panic!("expected the inference's literal texts, got {other:?}"),
            })
            .collect();
        assert_eq!(
            printed,
            vec![
                ("Endpoint_row_Response", names.as_slice()),
                ("Endpoint_row_Response_Unwidened", names.as_slice()),
            ]
        );
    }

    fn query_mode() -> crate::services::type_sidecar::MessageRead {
        crate::services::type_sidecar::MessageRead {
            location: crate::services::type_sidecar::MessageSource::Query,
            field: "mode".to_string(),
        }
    }

    fn modes_inference(alias: &str) -> crate::services::type_sidecar::InferredType {
        use crate::services::type_sidecar::{InferredModeCase, InferredResponseModes};
        let mut inference = inferred(alias, "{ x: number; } | { y: string; }", None, None);
        inference.response_modes = Some(InferredResponseModes {
            reads: vec![query_mode()],
            cases: vec![
                InferredModeCase {
                    value: Some("a".to_string()),
                    type_string: "{ x: number; }".to_string(),
                },
                InferredModeCase {
                    value: None,
                    type_string: "{ y: string; }".to_string(),
                },
            ],
        });
        inference
    }

    /// carrick#2054: each case of a response's modes is captured beside the
    /// alias as a literal of its own, after the published anchor, sorted, and
    /// with the inference's printed names; a symbol anchor that publishes the
    /// alias does not stop them. A union with reads and no cases, or no
    /// modes at all, captures exactly what main did.
    #[test]
    fn derive_anchors_capture_each_case_of_a_response_s_modes() {
        let alias = "Endpoint_row_Response";
        let infer = vec![response_body_infer(alias)];
        let case_a = mode_alias(alias, &query_mode(), Some("a"));
        let other = mode_alias(alias, &query_mode(), None);
        let literals = |anchors: &[CaptureAnchor]| -> Vec<(String, String)> {
            anchors
                .iter()
                .map(|anchor| match anchor {
                    CaptureAnchor::Literal {
                        alias, type_text, ..
                    } => (alias.clone(), type_text.clone()),
                    CaptureAnchor::Symbol { alias, .. } => (alias.clone(), "symbol".to_string()),
                    other => panic!("unexpected anchor {other:?}"),
                })
                .collect()
        };
        let mut expected = vec![
            (case_a.clone(), "{ x: number; }".to_string()),
            (other.clone(), "{ y: string; }".to_string()),
        ];
        expected.sort();

        let anchors =
            derive_capture_anchors(&[], &infer, &[], &[modes_inference(alias)], &[], "/repo");
        let mut want = vec![(
            alias.to_string(),
            "{ x: number; } | { y: string; }".to_string(),
        )];
        want.extend(expected.clone());
        assert_eq!(literals(&anchors), want);
        assert!(
            anchors
                .iter()
                .all(|anchor| anchor.source_file() == Some("src/handler.ts")),
            "{anchors:?}"
        );

        let symbol = order_explicit(alias);
        let mut sighted = modes_inference(alias);
        sighted.primary_type_symbol = Some("Order".to_string());
        let anchors = derive_capture_anchors(&[symbol], &infer, &[], &[sighted], &[], "/repo");
        let mut want = vec![(alias.to_string(), "symbol".to_string())];
        want.extend(expected);
        assert_eq!(literals(&anchors), want);

        let mut reads_only = modes_inference(alias);
        reads_only.response_modes.as_mut().unwrap().cases.clear();
        let plain = inferred(alias, "{ x: number; } | { y: string; }", None, None);
        for inference in [reads_only, plain] {
            let anchors = derive_capture_anchors(&[], &infer, &[], &[inference], &[], "/repo");
            assert_eq!(
                literals(&anchors),
                vec![(
                    alias.to_string(),
                    "{ x: number; } | { y: string; }".to_string()
                )]
            );
        }
    }

    fn moded_modes(cases: &[(Option<&str>, Option<&str>)]) -> crate::cloud_storage::ResponseModes {
        crate::cloud_storage::ResponseModes {
            reads: vec![query_mode()],
            cases: cases
                .iter()
                .map(|(value, expanded)| crate::cloud_storage::ResponseModeCase {
                    value: value.map(str::to_string),
                    alias: mode_alias("P", &query_mode(), *value),
                    expanded: expanded.map(str::to_string),
                })
                .collect(),
        }
    }

    fn stated(
        source: crate::services::type_sidecar::MessageSource,
        field: &str,
        value: &str,
    ) -> crate::cloud_storage::StatedValues {
        crate::cloud_storage::StatedValues::from([(
            source,
            std::collections::BTreeMap::from([(field.to_string(), value.to_string())]),
        )])
    }

    /// carrick#2054: which case a call's stated message picks.
    #[test]
    fn select_mode_picks_the_case_the_call_states() {
        use crate::services::type_sidecar::{MessageRead, MessageSource};
        let modes = moded_modes(&[
            (Some("a"), Some("{ x: number; }")),
            (Some("b"), None),
            (None, Some("{ y: string; }")),
        ]);
        let query = |value: &str| stated(MessageSource::Query, "mode", value);
        let none = crate::cloud_storage::StatedValues::new();
        let placed = "Not compared: this route returns a different response for each value of `mode` in the request (`a`, `b`), and this call does not set `mode` to one of them.";
        let unplaced = "Not compared: this route returns a different response depending on `mode` in the request, and Carrick cannot tell which one this call receives.";

        assert_eq!(
            select_mode(Some(&modes), &query("a")),
            ModeSelection::Narrowed(&modes.cases[0], "{ x: number; }")
        );
        assert_eq!(
            select_mode(Some(&modes), &query("z")),
            ModeSelection::Narrowed(&modes.cases[2], "{ y: string; }"),
            "a value no case names takes the case for any other value"
        );
        assert_eq!(
            select_mode(Some(&modes), &none),
            ModeSelection::Unstated(placed.to_string())
        );
        assert_eq!(
            select_mode(Some(&modes), &stated(MessageSource::Body, "mode", "a")),
            ModeSelection::Unstated(placed.to_string()),
            "a value stated in the other location is not stated"
        );
        assert_eq!(
            select_mode(Some(&modes), &query("b")),
            ModeSelection::Unstated(unplaced.to_string()),
            "a case the capture could not publish narrows nothing"
        );
        let no_other = moded_modes(&[(Some("a"), Some("{ x: number; }"))]);
        assert_eq!(
            select_mode(Some(&no_other), &query("z")),
            ModeSelection::Unstated(
                "Not compared: this route returns a different response for each value of `mode` in the request (`a`), and this call does not set `mode` to one of them.".to_string()
            ),
            "with no case for any other value, an unnamed value is unstated"
        );

        let mut reads_only = modes.clone();
        reads_only.cases.clear();
        assert_eq!(
            select_mode(Some(&reads_only), &query("a")),
            ModeSelection::Unstated(unplaced.to_string())
        );
        let mut unplaced_read = modes.clone();
        unplaced_read.reads[0].location = MessageSource::Unplaced;
        assert_eq!(
            select_mode(Some(&unplaced_read), &query("a")),
            ModeSelection::Unstated(unplaced.to_string())
        );
        let mut two_fields = modes.clone();
        two_fields.reads.push(MessageRead {
            location: MessageSource::Body,
            field: "kind".to_string(),
        });
        assert_eq!(
            select_mode(Some(&two_fields), &query("a")),
            ModeSelection::Unstated(
                "Not compared: this route returns a different response depending on `kind` and `mode` in the request, and Carrick cannot tell which one this call receives.".to_string()
            )
        );

        // carrick#2372: an argument of a shared function decides the body,
        // whatever the call states, and the reason says so.
        let mut argument = modes.clone();
        argument.reads = vec![MessageRead {
            location: MessageSource::Argument,
            field: "mode".to_string(),
        }];
        argument.cases.clear();
        assert_eq!(
            select_mode(Some(&argument), &query("a")),
            ModeSelection::Unstated(
                "Not compared: this route's response depends on what it passes for `mode` to a function it shares with other callers, and Carrick cannot tell which body it sends.".to_string()
            )
        );
        argument.reads.push(MessageRead {
            location: MessageSource::Argument,
            field: "id".to_string(),
        });
        argument.reads.push(MessageRead {
            location: MessageSource::Query,
            field: "view".to_string(),
        });
        assert_eq!(
            select_mode(Some(&argument), &none),
            ModeSelection::Unstated(
                "Not compared: this route's response depends on what it passes for `id` and `mode` to a function it shares with other callers, and Carrick cannot tell which body it sends.".to_string()
            )
        );

        assert_eq!(select_mode(None, &query("a")), ModeSelection::NoModes);
        let mut no_reads = modes.clone();
        no_reads.reads.clear();
        assert_eq!(
            select_mode(Some(&no_reads), &query("a")),
            ModeSelection::NoModes
        );
    }

    /// carrick#2054: a narrowed pair probes the case's alias and states the
    /// case's text to the retype, with no unwidened reading; its key, its
    /// producer alias and so its verdict key stay the published alias's. A
    /// pair with no modes is built as before, and a request pair is never
    /// narrowed.
    #[test]
    fn build_pair_narrows_a_moded_response_to_the_stated_case() {
        use crate::services::type_sidecar::MessageSource;
        let key = OperationKey::http("GET", "/items");
        let pair_with =
            |kind: ManifestTypeKind,
             modes: Option<crate::cloud_storage::ResponseModes>,
             stated_values: crate::cloud_storage::StatedValues| {
                let mut producer = entry(
                    key.clone(),
                    ManifestRole::Producer,
                    kind,
                    "P",
                    "src/routes.ts",
                    3,
                    ManifestTypeState::Implicit,
                );
                producer.expanded_definition = Some("{ x: number; } | { y: string; }".to_string());
                producer.unwidened_definition = Some("{ x: 1; } | { y: string; }".to_string());
                producer.response_modes = modes;
                let mut consumer = entry(
                    key.clone(),
                    ManifestRole::Consumer,
                    kind,
                    "C",
                    "src/client.ts",
                    8,
                    ManifestTypeState::Unknown,
                );
                consumer.stated_values = stated_values;
                let mut pairs = build_check_pairs(&[
                    repo("api", None, vec![producer], Some(fake_artifact())),
                    repo("web", None, vec![consumer], Some(fake_artifact())),
                ]);
                assert_eq!(pairs.len(), 1);
                pairs.remove(0)
            };
        let modes = moded_modes(&[
            (Some("a"), Some("{ x: number; }")),
            (None, Some("{ y: string; }")),
        ]);
        let a = stated(MessageSource::Query, "mode", "a");

        let narrowed = pair_with(ManifestTypeKind::Response, Some(modes.clone()), a.clone());
        assert_eq!(narrowed.spec.producer.alias, modes.cases[0].alias);
        assert_eq!(
            narrowed.producer_expanded.as_deref(),
            Some("{ x: number; }")
        );
        assert_eq!(narrowed.producer_unwidened, None);
        assert_eq!(narrowed.spec.pair_key, "api/P~web/C");
        assert_eq!(narrowed.producer_alias, "P");
        assert_eq!(narrowed.unstated_mode, None);

        let unstated = pair_with(
            ManifestTypeKind::Response,
            Some(modes.clone()),
            Default::default(),
        );
        assert_eq!(unstated.spec.producer.alias, "P");
        assert_eq!(
            unstated.producer_expanded.as_deref(),
            Some("{ x: number; } | { y: string; }")
        );
        assert!(unstated.unstated_mode.is_some());

        let plain = pair_with(ManifestTypeKind::Response, None, a.clone());
        assert_eq!(plain.spec.producer.alias, "P");
        assert_eq!(
            plain.producer_unwidened.as_deref(),
            Some("{ x: 1; } | { y: string; }")
        );
        assert_eq!(plain.unstated_mode, None);

        let request = pair_with(ManifestTypeKind::Request, Some(modes), a);
        assert_eq!(request.spec.producer.alias, "P");
        assert_eq!(request.unstated_mode, None);
    }
    /// carrick#4402: a producer entry whose row at its site is a procedure of
    /// an RPC router stamps `procedure` on the pair it builds, so the judge
    /// reads its wire form as unknown and the retype compares it as declared.
    /// A plain route at the same site stamps nothing.
    #[test]
    fn build_pair_stamps_a_procedure_producer_and_not_a_plain_route() {
        let key = OperationKey::http("GET", "/rows");
        let pair_with = |procedure: bool| {
            let producer = entry(
                key.clone(),
                ManifestRole::Producer,
                ManifestTypeKind::Response,
                "P",
                "src/routes.ts",
                3,
                ManifestTypeState::Implicit,
            );
            let consumer = entry(
                key.clone(),
                ManifestRole::Consumer,
                ManifestTypeKind::Response,
                "C",
                "src/client.ts",
                8,
                ManifestTypeState::Unknown,
            );
            let mut row = dispatch_row("GET", "/rows", "src/routes.ts:3", None);
            row.procedure = procedure.then(carrick_match::ProcedureKey::default);
            let mut api = repo("api", None, vec![producer], Some(fake_artifact()));
            api.endpoints = vec![row];
            let mut pairs = build_check_pairs(&[
                api,
                repo("web", None, vec![consumer], Some(fake_artifact())),
            ]);
            assert_eq!(pairs.len(), 1);
            pairs.remove(0)
        };
        assert!(pair_with(true).spec.procedure);
        assert!(!pair_with(false).spec.procedure);
    }

    // ---- procedure pairs (carrick#937) --------------------------------------

    fn procedure_key(path: &str) -> carrick_match::ProcedureKey {
        carrick_match::ProcedureKey {
            path: path.to_string(),
            router: carrick_match::RouterId {
                repo: "api".to_string(),
                file: "src/router.ts".to_string(),
                binding: "appRouter".to_string(),
            },
        }
    }

    /// A client call to the procedure `path`, written at `file`:`line`.
    fn procedure_call(path: &str, file: &str, line: u32) -> crate::analyzer::ApiEndpointDetails {
        let mut row = dispatch_row("GET", "", &format!("{file}:{line}"), None);
        row.procedure = Some(procedure_key(path));
        row
    }

    /// `api` serves the procedure `served` and `web`, which has no manifest,
    /// holds `calls`. Both are stamped as this build's.
    fn procedure_repos(
        served: &str,
        calls: Vec<crate::analyzer::ApiEndpointDetails>,
    ) -> Vec<CloudRepoData> {
        let path = format!("/api/trpc/{served}");
        let mut producer = entry(
            OperationKey::http("GET", &path),
            ManifestRole::Producer,
            ManifestTypeKind::Response,
            "P",
            "src/router.ts",
            3,
            ManifestTypeState::Explicit,
        );
        producer.expanded_definition = Some("{ id: string; }[]".to_string());
        let mut row = dispatch_row("GET", &path, "src/router.ts:3", None);
        row.procedure = Some(procedure_key(served));
        let mut served_route = route_at("GET", &path, "src/router.ts:3", None);
        served_route.procedure = Some(procedure_key(served));
        let mut graph = crate::mount_graph::MountGraph::new();
        graph.endpoints.push(served_route);
        let mut api = repo("api", None, vec![producer], Some(fake_artifact()));
        api.endpoints = vec![row];
        api.mount_graph = Some(graph);
        let mut web = repo("web", None, Vec::new(), Some(fake_artifact()));
        web.calls = calls;
        let mut repos = vec![api, web];
        for blob in &mut repos {
            blob.cache_version = Some(crate::engine::CACHE_VERSION);
            blob.scanner_build = crate::cloud_storage::ScannerBuild::current();
        }
        repos
    }

    const VIEW: &str = "src/web/orders-view.ts";

    #[test]
    fn a_procedure_call_pairs_with_its_procedure_left_to_the_consumer() {
        let call = procedure_call("orders.list", VIEW, 7);
        let pairs = build_check_pairs(&procedure_repos("orders.list", vec![call.clone()]));
        assert_eq!(pairs.len(), 1, "one pair for the one call");
        let pair = &pairs[0];
        assert!(pair.consumer_procedure);
        assert!(pair.spec.procedure, "the producer's row stamps the pair");
        assert_eq!(
            pair.pre_verdict,
            Some(PreVerdict::NotCompared {
                reason: PROCEDURE_PAIR_REASON.to_string()
            })
        );
        assert_eq!(pair.pre_verdict_side, Some(VerdictSide::Consumer));
        assert_eq!(pair.consumer_service, "web");
        assert_eq!(pair.consumer_file, VIEW);
        assert_eq!(pair.consumer_line, 7);
        assert_eq!(
            Some(pair.consumer_alias.clone()),
            procedure_call_alias(&call, ".")
        );
        assert_eq!(pair.producer_expanded.as_deref(), Some("{ id: string; }[]"));
    }

    #[test]
    fn a_procedure_no_row_serves_builds_no_pair_and_two_calls_build_two() {
        let call = procedure_call("orders.list", VIEW, 7);
        let unserved = build_check_pairs(&procedure_repos("orders.other", vec![call.clone()]));
        assert!(unserved.is_empty(), "{} pair(s)", unserved.len());

        let two = build_check_pairs(&procedure_repos(
            "orders.list",
            vec![call, procedure_call("orders.list", VIEW, 9)],
        ));
        assert_eq!(two.len(), 2);
        assert_ne!(two[0].consumer_alias, two[1].consumer_alias);
    }

    #[test]
    fn procedure_call_locators_key_by_the_pair_alias() {
        let relative = procedure_call("orders.list", VIEW, 7);
        let pair = &build_check_pairs(&procedure_repos("orders.list", vec![relative.clone()]))[0];
        // A scan reads the calls under the checkout's root and relativizes
        // them only at the end: the locator keys by the same alias.
        let mut absolute = relative;
        absolute.file_path = PathBuf::from(format!("/repo/{VIEW}:7"));
        let locators = procedure_call_locators(&[absolute], "/repo", Path::new("/repo"));
        let locator = locators
            .get(&pair.consumer_alias)
            .expect("keyed by the pair's alias");
        assert_eq!(locator.file_path, format!("/repo/{VIEW}"));
        assert_eq!(locator.line_number, 7);
        assert_eq!(locator.procedure_path.as_deref(), Some("orders.list"));
        assert_eq!(locator.prescreen, None);
        assert_eq!(locators.len(), 1);
    }

    fn procedure_consumers(pair: &BuiltPair) -> LocalConsumers {
        let call = procedure_call("orders.list", VIEW, 7);
        let calls = procedure_call_locators(&[call], ".", Path::new("/repo"));
        assert!(calls.contains_key(&pair.consumer_alias));
        LocalConsumers::from([(
            "web".to_string(),
            LocalConsumer {
                root: PathBuf::from("/repo"),
                tsconfig: None,
                calls,
            },
        )])
    }

    #[test]
    fn retype_items_sends_the_procedure_path() {
        let pair = build_check_pairs(&procedure_repos(
            "orders.list",
            vec![procedure_call("orders.list", VIEW, 7)],
        ))
        .remove(0);
        let blamed = HashSet::from([pair.spec.pair_key.clone()]);
        let pairs = [pair];
        let consumers = procedure_consumers(&pairs[0]);
        let (by_service, decided) = retype_items(&pairs, &blamed, &consumers);
        assert!(decided.is_empty(), "{decided:?}");
        let items = &by_service["web"];
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].procedure_path.as_deref(), Some("orders.list"));
        assert_eq!(items[0].producer_type, "{ id: string; }[]");
        assert_eq!(
            serde_json::to_value(&items[0]).unwrap()["procedure_path"],
            "orders.list"
        );

        // An item of a plain call is byte-identical to what it was.
        let plain = retype_pair(ManifestTypeKind::Response, Some("{ id: string; }"));
        let plain_blamed = HashSet::from([plain.spec.pair_key.clone()]);
        let plain_pairs = [plain];
        let (plain_items, _) = retype_items(&plain_pairs, &plain_blamed, &web_consumer());
        let json = serde_json::to_value(&plain_items["web"][0]).unwrap();
        assert!(json.get("procedure_path").is_none(), "{json}");
    }

    #[test]
    fn a_procedure_pair_whose_consumer_is_not_local_says_so() {
        let pair = build_check_pairs(&procedure_repos(
            "orders.list",
            vec![procedure_call("orders.list", VIEW, 7)],
        ))
        .remove(0);
        let blamed = HashSet::from([pair.spec.pair_key.clone()]);
        let pairs = [pair];
        let (sent, decided) = retype_items(&pairs, &blamed, &LocalConsumers::new());
        assert!(sent.is_empty());
        assert_eq!(decided.len(), 1);
        assert_eq!(
            decided[0].reason.as_deref(),
            Some("the consumer's code was not on disk in this run")
        );

        let mut outcome = pre_verdict_outcome(
            &pairs[0],
            pairs[0].pre_verdict.as_ref().expect("pre-verdicted"),
        );
        apply_retype(&mut outcome, &decided[0], PROCEDURE_FORM);
        assert_eq!(
            outcome.unresolved_reason.as_deref(),
            Some(
                "a procedure call's type is its router's own, so only type-checking the \
                 consumer's code can judge the pair; type-checking the consumer's code was \
                 inconclusive: the consumer's code was not on disk in this run"
            )
        );
        assert_eq!(outcome.bucket, VerdictBucket::Unverifiable);

        // A plain HTTP pair stays silent when its consumer is not local.
        let plain = retype_pair(ManifestTypeKind::Response, Some("{ id: string; }"));
        let plain_blamed = HashSet::from([plain.spec.pair_key.clone()]);
        let (_, silent) = retype_items(&[plain], &plain_blamed, &LocalConsumers::new());
        assert!(silent.is_empty());
    }

    /// An empty or top-typed published output cannot be carried by the call's
    /// result, so the pair says so instead of dropping out of the run.
    #[test]
    fn a_procedure_pair_with_an_unusable_output_says_so() {
        let mut pair = build_check_pairs(&procedure_repos(
            "orders.list",
            vec![procedure_call("orders.list", VIEW, 7)],
        ))
        .remove(0);
        pair.producer_expanded = Some("{ id: any; }[]".to_string());
        let blamed = HashSet::from([pair.spec.pair_key.clone()]);
        let pairs = [pair];
        let consumers = procedure_consumers(&pairs[0]);
        let (sent, decided) = retype_items(&pairs, &blamed, &consumers);
        assert!(sent.is_empty());
        assert_eq!(decided.len(), 1);
        assert!(
            decided[0]
                .reason
                .as_deref()
                .is_some_and(|why| why.contains("empty or holds 'any' or 'unknown'")),
            "{decided:?}"
        );
    }

    /// carrick#937: a mismatch the procedure form finds is the consumer's own
    /// compile against the router's type, so the same-service hold-back does
    /// not apply to it. An HTTP mismatch inside one service is still held back.
    #[test]
    fn a_procedure_mismatch_in_one_service_is_not_held_back() {
        let mut procedure = same_service_outcome(
            VerdictBucket::Incompatible,
            Some("the consumer uses what the producer's response does not provide"),
            Vec::new(),
        );
        procedure.pair_key = "judged-by-the-consumer".to_string();
        let mut http = same_service_outcome(VerdictBucket::Incompatible, Some("x"), Vec::new());
        http.pair_key = "judged-by-the-probe".to_string();
        let mut outcomes = vec![procedure, http];
        hold_back_same_service_mismatches(
            &mut outcomes,
            &HashSet::from(["judged-by-the-consumer".to_string()]),
        );
        assert_eq!(outcomes[0].bucket, VerdictBucket::Incompatible);
        assert_eq!(outcomes[0].gate, None);
        assert_eq!(outcomes[1].bucket, VerdictBucket::Unverifiable);
        assert_eq!(outcomes[1].gate.as_deref(), Some(SAME_SERVICE_GATE));
    }

    /// carrick#937: main's verdict of a procedure pair holds only when the
    /// consumer service changed no file. A consumer-only edit keeps main's
    /// types (no alias reached), and it may read what the procedure no longer
    /// returns.
    #[test]
    fn a_procedure_pair_is_judged_again_when_its_consumer_service_changed() {
        let repos = procedure_repos("orders.list", vec![procedure_call("orders.list", VIEW, 7)]);
        let pairs = build_check_pairs(&repos);
        let mut outcome = pre_verdict_outcome(&pairs[0], pairs[0].pre_verdict.as_ref().unwrap());
        outcome.left_to_consumer = true;
        let mut blobs = repos.clone();
        crate::cloud_storage::attach_pair_outcomes(
            &mut blobs,
            &[outcome],
            "test",
            crate::cloud_storage::ScannerBuild::current().as_ref(),
        );
        let kept_main_types = HashMap::from([(
            "web".to_string(),
            super::super::type_reach::ReachDecision::Partial {
                reached: Default::default(),
                unreached: [pairs[0].consumer_alias.clone()].into(),
                unread_asks: Default::default(),
            },
        )]);
        // `web` changed (it kept main's types), `api` is carried.
        let changed = settle_from(&blobs, &["api"], kept_main_types.clone());
        assert!(changed.settled(&pairs[0]).is_none());
        // Neither changed: main's verdict stands.
        let carried = settle_from(&blobs, &["api", "web"], kept_main_types);
        assert_eq!(
            carried.settled(&pairs[0]).map(|(_, how)| how),
            Some(super::super::pair_settle::Settled::Unreached)
        );
    }

    /// carrick#4403: a GraphQL producer response's root travels on the pair
    /// spec and its service's type table on that service's stub input, in
    /// the shape the sidecar's validator reads; a pair that reads no table
    /// sends neither key. Two tables under one root are two kept answers.
    #[test]
    fn a_graphql_producer_s_root_and_type_table_reach_the_judge() {
        let table = |amount: &str| -> crate::graphql::GraphqlTypes {
            serde_json::from_value(serde_json::json!({
                "Query": { "fields": { "invoice": { "type": "Invoice" } } },
                "Invoice": { "fields": { "amountMinor": { "non_null": { "scalar": amount } } } },
            }))
            .unwrap()
        };
        let built = |key: OperationKey, types: Option<crate::graphql::GraphqlTypes>| {
            let mut producer = entry(
                key.clone(),
                ManifestRole::Producer,
                ManifestTypeKind::Response,
                "P",
                "src/schema.ts",
                3,
                ManifestTypeState::Implicit,
            );
            if key.as_http().is_none() {
                producer.graphql_root = Some(crate::graphql::GraphqlRoot {
                    type_name: "Query".to_string(),
                    field: "invoice".to_string(),
                });
            }
            let consumer = entry(
                key,
                ManifestRole::Consumer,
                ManifestTypeKind::Response,
                "C",
                "src/client.ts",
                8,
                ManifestTypeState::Unknown,
            );
            let mut api = repo("api", None, vec![producer], Some(fake_artifact()));
            api.graphql_types = types;
            let repos = vec![
                api,
                repo("web", None, vec![consumer], Some(fake_artifact())),
            ];
            let mut pairs = build_check_pairs(&repos);
            assert_eq!(pairs.len(), 1);
            let dir = tempfile::tempdir().unwrap();
            let stubs = materialize_stubs(&judge_stubs(&repos), dir.path());
            let api_stub = stubs.iter().find(|s| s.service_name == "api").unwrap();
            (pairs.remove(0), serde_json::to_value(api_stub).unwrap())
        };
        let graphql =
            OperationKey::graphql(crate::operation::GraphqlOperationKind::Query, "invoice");

        let (pair, stub) = built(graphql.clone(), Some(table("String")));
        assert_eq!(
            serde_json::to_value(&pair.spec).unwrap()["graphql_root"],
            serde_json::json!({ "type": "Query", "field": "invoice" })
        );
        assert_eq!(
            stub["graphql_types"]["Invoice"],
            serde_json::json!({ "fields": { "amountMinor": { "non_null": { "scalar": "String" } } } })
        );
        assert!(pair.producer_graphql_types.is_some());

        let (other, _) = built(graphql, Some(table("Int")));
        assert_ne!(
            super::super::pair_settle::spec_hash(&pair),
            super::super::pair_settle::spec_hash(&other),
            "a changed table is a changed pair"
        );

        let (plain, plain_stub) = built(OperationKey::http("GET", "/invoice"), None);
        let spec = serde_json::to_value(&plain.spec).unwrap();
        assert!(spec.get("graphql_root").is_none(), "{spec}");
        assert!(plain_stub.get("graphql_types").is_none(), "{plain_stub}");
        assert_eq!(plain.producer_graphql_types, None);
    }

    /// carrick#2100: a pair whose producer response lost its unwidened
    /// reading to the time budget is published unverifiable when the check
    /// found it incompatible, and kept when compatible. A pair whose producer
    /// was never marked, and a pair narrowed to a mode case (which never uses
    /// the reading), are untouched.
    #[test]
    fn a_mismatch_judged_without_a_spent_unwidened_reading_is_unverifiable() {
        let key = OperationKey::http("GET", "/job");
        let producer = |alias: &str, out_of_budget: bool| {
            let mut producer = entry(
                key.clone(),
                ManifestRole::Producer,
                ManifestTypeKind::Response,
                alias,
                "src/jobs.ts",
                3,
                ManifestTypeState::Implicit,
            );
            producer.unwidened_out_of_budget = out_of_budget;
            producer
        };
        let consumer = entry(
            key.clone(),
            ManifestRole::Consumer,
            ManifestTypeKind::Response,
            "C",
            "src/client.ts",
            8,
            ManifestTypeState::Unknown,
        );
        let pairs_for = |out_of_budget: bool| {
            build_check_pairs(&[
                repo(
                    "api",
                    None,
                    vec![producer("P", out_of_budget)],
                    Some(fake_artifact()),
                ),
                repo("web", None, vec![consumer.clone()], Some(fake_artifact())),
            ])
        };
        let judged = |pairs: &[BuiltPair], bucket: VerdictBucket| {
            let mut outcomes = vec![outcome_for(
                &pairs[0],
                bucket,
                None,
                Some("Type 'string' is not assignable to type '\"ready\"'".to_string()),
                true,
                None,
                vec!["a note".to_string()],
            )];
            abstain_on_unwidened_out_of_budget(pairs, &mut outcomes);
            outcomes.remove(0)
        };

        let spent = pairs_for(true);
        assert!(spent[0].unwidened_out_of_budget);
        let held = judged(&spent, VerdictBucket::Incompatible);
        assert_eq!(held.bucket, VerdictBucket::Unverifiable, "{held:?}");
        assert_eq!(held.gate.as_deref(), Some(UNWIDENED_OUT_OF_BUDGET_GATE));
        assert_eq!(
            held.unresolved_reason.as_deref(),
            Some(UNWIDENED_OUT_OF_BUDGET_REASON)
        );
        assert!(!held.resolved && held.notes.is_empty());
        assert_eq!(
            judged(&spent, VerdictBucket::Compatible).bucket,
            VerdictBucket::Compatible
        );

        let read_in_time = pairs_for(false);
        assert!(!read_in_time[0].unwidened_out_of_budget);
        assert_eq!(
            judged(&read_in_time, VerdictBucket::Incompatible).bucket,
            VerdictBucket::Incompatible
        );

        let mut moded = producer("P", true);
        moded.response_modes = Some(moded_modes(&[(Some("a"), Some("{ x: number; }"))]));
        let mut stating = consumer.clone();
        stating.stated_values = stated(
            crate::services::type_sidecar::MessageSource::Query,
            "mode",
            "a",
        );
        let narrowed = build_check_pairs(&[
            repo("api", None, vec![moded], Some(fake_artifact())),
            repo("web", None, vec![stating], Some(fake_artifact())),
        ]);
        assert!(
            !narrowed[0].unwidened_out_of_budget,
            "a pair narrowed to a case never reads the unwidened reading"
        );
    }

    /// carrick#2011: on an http request the consumer sends, so the mark that
    /// counts is the consumer's. A request mismatch judged without the
    /// consumer's spent reading is published unverifiable with the consumer's
    /// gate; a producer's mark on its request entry decides nothing.
    #[test]
    fn a_request_mismatch_judged_without_the_consumers_spent_reading_is_unverifiable() {
        let key = OperationKey::http("PUT", "/state");
        let producer = |out_of_budget: bool| {
            let mut producer = entry(
                key.clone(),
                ManifestRole::Producer,
                ManifestTypeKind::Request,
                "P",
                "src/state.ts",
                3,
                ManifestTypeState::Explicit,
            );
            producer.unwidened_out_of_budget = out_of_budget;
            producer
        };
        let consumer = |out_of_budget: bool| {
            let mut consumer = entry(
                key.clone(),
                ManifestRole::Consumer,
                ManifestTypeKind::Request,
                "C",
                "src/client.ts",
                8,
                ManifestTypeState::Implicit,
            );
            consumer.unwidened_out_of_budget = out_of_budget;
            consumer
        };
        let pairs_for = |producer_spent: bool, consumer_spent: bool| {
            build_check_pairs(&[
                repo(
                    "api",
                    None,
                    vec![producer(producer_spent)],
                    Some(fake_artifact()),
                ),
                repo(
                    "web",
                    None,
                    vec![consumer(consumer_spent)],
                    Some(fake_artifact()),
                ),
            ])
        };
        let judged = |pairs: &[BuiltPair]| {
            let mut outcomes = vec![outcome_for(
                &pairs[0],
                VerdictBucket::Incompatible,
                None,
                Some("Type 'string' is not assignable to type '\"open\" | \"closed\"'".to_string()),
                true,
                None,
                vec![],
            )];
            abstain_on_unwidened_out_of_budget(pairs, &mut outcomes);
            outcomes.remove(0)
        };

        let spent = pairs_for(false, true);
        assert!(spent[0].unwidened_out_of_budget);
        let held = judged(&spent);
        assert_eq!(held.bucket, VerdictBucket::Unverifiable, "{held:?}");
        assert_eq!(
            held.gate.as_deref(),
            Some(CONSUMER_UNWIDENED_OUT_OF_BUDGET_GATE)
        );
        assert_eq!(
            held.unresolved_reason.as_deref(),
            Some(CONSUMER_UNWIDENED_OUT_OF_BUDGET_REASON)
        );

        let producer_marked = pairs_for(true, false);
        assert!(!producer_marked[0].unwidened_out_of_budget);
        assert_eq!(judged(&producer_marked).bucket, VerdictBucket::Incompatible);
    }

    /// carrick#2054: a mismatch against a response whose case the call does
    /// not state is published unverifiable with the pair's reason, before the
    /// same-service hold-back reads it. Every other outcome is untouched.
    #[test]
    fn an_unstated_mode_mismatch_is_published_unverifiable_with_its_reason() {
        let key = OperationKey::http("GET", "/items");
        let mut producer = entry(
            key.clone(),
            ManifestRole::Producer,
            ManifestTypeKind::Response,
            "P",
            "src/routes.ts",
            3,
            ManifestTypeState::Implicit,
        );
        producer.response_modes = Some(moded_modes(&[(Some("a"), Some("{ x: number; }"))]));
        let consumer = |alias: &str, line: u32| {
            entry(
                key.clone(),
                ManifestRole::Consumer,
                ManifestTypeKind::Response,
                alias,
                "src/client.ts",
                line,
                ManifestTypeState::Unknown,
            )
        };
        let pairs = build_check_pairs(&[
            repo(
                "app",
                None,
                vec![producer, consumer("C1", 8), consumer("C2", 9)],
                Some(fake_artifact()),
            ),
            repo("web", None, vec![consumer("C3", 10)], Some(fake_artifact())),
        ]);
        assert_eq!(pairs.len(), 3);
        let reason = pairs[0].unstated_mode.clone().expect("unstated");
        let outcome = |pair: &BuiltPair, bucket: VerdictBucket| {
            let mut outcome = outcome_for(
                pair,
                bucket,
                None,
                Some("Property 'x' does not exist".to_string()),
                true,
                None,
                vec!["a note".to_string()],
            );
            outcome.consumer_reads = vec![14];
            outcome
        };
        let mut outcomes = vec![
            outcome(&pairs[0], VerdictBucket::Incompatible),
            outcome(&pairs[1], VerdictBucket::Compatible),
            outcome(&pairs[2], VerdictBucket::Incompatible),
        ];
        let compatible = format!("{:?}", outcomes[1]);
        abstain_on_unstated_modes(&pairs, &mut outcomes);
        hold_back_same_service_mismatches(&mut outcomes, &HashSet::new());

        for held in [&outcomes[0], &outcomes[2]] {
            assert_eq!(held.bucket, VerdictBucket::Unverifiable, "{held:?}");
            assert_eq!(held.gate.as_deref(), Some("producer:mode"), "{held:?}");
            assert_eq!(held.unresolved_reason.as_deref(), Some(reason.as_str()));
            assert!(!held.resolved);
            assert_eq!(
                held.diagnostic.as_deref(),
                Some("Property 'x' does not exist")
            );
            assert!(held.notes.is_empty() && held.consumer_reads.is_empty());
        }
        assert_eq!(
            format!("{:?}", outcomes[1]),
            compatible,
            "a compatible pair is kept"
        );
        assert!(
            unresolved_pair_line(&outcomes[2])
                .unwrap()
                .ends_with(&format!(
                    "{reason}; what the check found: Property 'x' does not exist"
                )),
            "the run log says what the check found"
        );
    }

    /// A blind inference must never let the LLM's bare element symbol ride as
    /// a confident contract.
    ///
    /// Live repro (carrick-demo, scanner v0.3.7): user-service's
    /// `GET /api/users/:id/orders` does `res.json(userOrders)` where
    /// `userOrders` came from `(await axios.get<Order[]>(...)).data.filter(...)`.
    /// CI scans a bare checkout (#349), so `axios` is unresolved and the whole
    /// expression decays to `any`: the `response_body` inference returns
    /// `type_string: "any"` with NO `primary_type_symbol` and NO `array_depth`
    /// (measured offline against the real source). `apply_inferred_array_depth`
    /// then has nothing to copy, the `Order` symbol anchor captures at depth 0,
    /// and the surface line is `import('./types/order').Order` — so the correct
    /// `Order[]` producer reads incompatible against the correct `Order[]`
    /// consumer and ships a CAUTION type_mismatch on every PR.
    ///
    /// The array-ness cannot be recovered here (nothing deterministic witnesses
    /// it), so the only honest outcome is to stop claiming it: no symbol anchor,
    /// the alias falls to its own infer anchor, which captures `any`,
    /// self-checks `decayed_internal`, and verdicts unverifiable.
    #[test]
    fn derive_anchors_drops_symbol_anchor_when_the_inference_was_blind() {
        let explicit = vec![order_explicit("Endpoint_blind_Response")];
        let infer = vec![response_body_infer("Endpoint_blind_Response")];
        let inferred_types = vec![inferred("Endpoint_blind_Response", "any", None, None)];

        let anchors = derive_capture_anchors(&explicit, &infer, &[], &inferred_types, &[], "/repo");

        assert_eq!(
            anchors.len(),
            1,
            "expected exactly the infer anchor, got {:?}",
            anchors
        );
        match &anchors[0] {
            CaptureAnchor::Infer { alias, .. } => {
                assert_eq!(alias, "Endpoint_blind_Response")
            }
            other => panic!(
                "a blind inference must demote the LLM symbol anchor to its \
                 locator-based infer anchor, got {:?}",
                other
            ),
        }
    }

    /// carrick#1749: the capture anchors what the arbitration left. A consumer
    /// call whose model symbol names the element of the body the source
    /// states (`res.json() as Promise<{ members: Member[] }>`, model `Member`)
    /// must reach the surface as the stated body, not as `Member`: once
    /// `demote_witnessed_borrowed_anchors` drops the symbol, the alias falls to
    /// its inference's literal text. Run in the order `run_capture_for_service`
    /// runs them.
    #[test]
    fn derive_anchors_capture_the_stated_body_over_a_model_element_symbol() {
        let alias = "Endpoint_members_Response_Call1";
        let explicit = vec![SymbolRequest {
            symbol_name: "Member".to_string(),
            source_file: "/repo/src/api.ts".to_string(),
            alias: Some(alias.to_string()),
            array_depth: None,
            payload_borrow_witness: false,
            consumer_response: false,
        }];
        let infer = vec![InferRequestItem {
            member: None,
            result: None,
            file_path: "/repo/src/api.ts".to_string(),
            line_number: 30,
            span_start: None,
            span_end: None,
            expression_text: Some("fetchReply(\"/v1/members\")".to_string()),
            expression_line: Some(30),
            infer_kind: InferKind::CallResult,
            alias: Some(alias.to_string()),
            param_name: None,
            route_path: None,
            at_registration: false,
            result_unanswered: false,
            through_call: None,
            handler_lines: None,
            place: None,
        }];
        let text = "{ members: { id: string; name: string; email: string; }[]; }";
        let mut inf = inferred(alias, text, None, None);
        inf.infer_kind = InferKind::CallResult;
        inf.is_explicit = true;
        inf.stated_body = Some(crate::services::type_sidecar::StatedBody::default());
        let inferred_types = vec![inf];

        let explicit = crate::services::type_sidecar::demote_witnessed_borrowed_anchors(
            &explicit,
            &inferred_types,
        )
        .requests;
        let explicit =
            crate::services::type_sidecar::apply_inferred_array_depth(&explicit, &inferred_types);
        let anchors = derive_capture_anchors(&explicit, &infer, &[], &inferred_types, &[], "/repo");

        assert_eq!(anchors.len(), 1, "{anchors:?}");
        match &anchors[0] {
            CaptureAnchor::Literal {
                alias: anchored,
                type_text,
                anchor_origin,
                ..
            } => {
                assert_eq!(anchored, alias);
                assert_eq!(type_text, text);
                assert_eq!(*anchor_origin, AnchorOrigin::DeterministicInfer);
            }
            other => panic!("expected the stated body as a literal anchor, got {other:?}"),
        }
    }

    /// carrick#4306: a consumer call inside a generic function whose result
    /// is still the function's own type parameter states no type, and the
    /// model named a type for the same alias. The capture anchors what the
    /// arbitration left, in the order `run_capture_for_service` runs them: the
    /// model's symbol is gone, so the alias is the decided `unknown` and the
    /// capture publishes no definition for it.
    #[test]
    fn derive_anchors_capture_no_model_symbol_beside_a_root_abstain() {
        let alias = "Feed_Consumer_Response";
        // The symbol anchor needs its declaring file on disk.
        let repo = tempfile::TempDir::new().expect("temp dir");
        std::fs::create_dir_all(repo.path().join("src")).unwrap();
        let client = repo.path().join("src/client.ts");
        std::fs::write(&client, "export interface Feed<T> { items: T[] }\n").unwrap();
        let client = client.to_string_lossy().into_owned();
        let root = repo.path().to_string_lossy().into_owned();
        let explicit = vec![SymbolRequest {
            symbol_name: "Feed".to_string(),
            source_file: client.clone(),
            alias: Some(alias.to_string()),
            array_depth: None,
            payload_borrow_witness: false,
            consumer_response: true,
        }];
        let infer = vec![InferRequestItem {
            member: None,
            result: None,
            file_path: client.clone(),
            line_number: 14,
            span_start: None,
            span_end: None,
            expression_text: Some("this.client.fetchFeed(id)".to_string()),
            expression_line: Some(14),
            infer_kind: InferKind::CallResult,
            alias: Some(alias.to_string()),
            param_name: None,
            route_path: None,
            at_registration: false,
            result_unanswered: false,
            through_call: None,
        }];
        // The read names the model's symbol, so the blind-read guard alone
        // (`Sightings::none_of`) would keep the symbol anchor.
        let mut abstain = inferred(alias, "unknown", Some("Feed"), None);
        abstain.infer_kind = InferKind::CallResult;
        abstain.any_provenance = vec![crate::services::type_sidecar::TypeProvenance {
            path: String::new(),
            kind: "unknown".to_string(),
            reason: "bound_by_callers".to_string(),
            detail: None,
        }];
        let inferred_types = vec![abstain];

        let explicit = crate::services::type_sidecar::demote_witnessed_borrowed_anchors(
            &explicit,
            &inferred_types,
        )
        .requests;
        let explicit =
            crate::services::type_sidecar::apply_inferred_array_depth(&explicit, &inferred_types);
        let anchors = derive_capture_anchors(&explicit, &infer, &[], &inferred_types, &[], &root);

        assert_eq!(anchors.len(), 1, "{anchors:?}");
        match &anchors[0] {
            CaptureAnchor::Literal {
                alias: anchored,
                type_text,
                ..
            } => {
                assert_eq!(anchored, alias);
                assert_eq!(type_text, "unknown");
            }
            other => panic!("expected the decided unknown, got {other:?}"),
        }
    }

    /// carrick#1161: a route whose handler only errors or redirects is answered
    /// `unknown` with `no_success_payload`. The capture must keep that answer
    /// rather than re-run the raw locator, which lands on the redirect location
    /// and prints `string` as the route's body. A plain blind inference, with
    /// no decision recorded, still falls to its infer anchor.
    #[test]
    fn derive_anchors_keeps_an_inferrer_decision_that_there_is_no_body() {
        let mut decided = inferred("Endpoint_redirect_Response", "unknown", None, None);
        decided.any_provenance = vec![crate::services::type_sidecar::TypeProvenance {
            path: String::new(),
            kind: "unknown".to_string(),
            reason: "no_success_payload".to_string(),
            detail: None,
        }];
        let blind = inferred("Endpoint_blind_Response", "unknown", None, None);
        let infer = vec![
            response_body_infer("Endpoint_redirect_Response"),
            response_body_infer("Endpoint_blind_Response"),
        ];

        let anchors = derive_capture_anchors(&[], &infer, &[], &[decided, blind], &[], "/repo");

        assert_eq!(anchors.len(), 2, "{anchors:?}");
        match &anchors[0] {
            CaptureAnchor::Literal {
                alias, type_text, ..
            } => {
                assert_eq!(alias, "Endpoint_redirect_Response");
                assert_eq!(type_text, "unknown");
            }
            other => panic!("a decided abstain must stay a literal unknown, got {other:?}"),
        }
        assert!(
            matches!(&anchors[1], CaptureAnchor::Infer { alias, .. } if alias == "Endpoint_blind_Response"),
            "a blind inference without a decision keeps its infer anchor, got {:?}",
            anchors[1]
        );
    }

    /// A line names no payload (carrick#2727). A body request that carries a
    /// line only (no span, no expression text, no parameter name) and that the
    /// inferrer left unanswered takes the `unknown` placeholder. An infer anchor
    /// would let the capture read the first expression on that line, which on a
    /// registration line is the registration call's own result.
    #[test]
    fn derive_anchors_gives_a_line_only_body_request_the_placeholder() {
        let line_only = |alias: &str, kind: InferKind| {
            let mut request = response_body_infer(alias);
            request.span_start = None;
            request.span_end = None;
            request.expression_text = None;
            request.infer_kind = kind;
            request
        };
        let span_only = |alias: &str, kind: InferKind| {
            let mut request = response_body_infer(alias);
            request.expression_text = None;
            request.infer_kind = kind;
            request
        };
        let mut with_text = line_only("Endpoint_text_Response", InferKind::ResponseBody);
        with_text.expression_text = Some("res.json(body)".to_string());
        let infer = vec![
            line_only("Endpoint_line_Response", InferKind::ResponseBody),
            line_only("Endpoint_line_Request", InferKind::RequestBody),
            with_text,
            line_only("Endpoint_call_Response", InferKind::CallResult),
            line_only("Endpoint_return_Response", InferKind::FunctionReturn),
            span_only("Endpoint_span_Response", InferKind::ResponseBody),
            span_only("Endpoint_resolver_Response", InferKind::FunctionReturn),
            span_only("Endpoint_span_Request", InferKind::RequestBody),
            // carrick#4204: a request body asked at the registration call.
            InferRequestItem {
                at_registration: true,
                ..span_only("Endpoint_registration_Request", InferKind::RequestBody)
            },
        ];

        let anchors = derive_capture_anchors(&[], &infer, &[], &[], &[], "/repo");

        assert_eq!(anchors.len(), 9, "{anchors:?}");
        assert!(
            matches!(
                &anchors[8],
                CaptureAnchor::Literal {
                    unread_cause: Some("not_located"),
                    ..
                }
            ),
            "{:?}",
            anchors[8]
        );
        let placeholders: Vec<&CaptureAnchor> =
            [0, 1, 4, 5, 8].iter().map(|i| &anchors[*i]).collect();
        for anchor in placeholders {
            match anchor {
                CaptureAnchor::Literal {
                    type_text,
                    anchor_origin,
                    source_file,
                    ..
                } => {
                    assert_eq!(type_text, "unknown");
                    assert_eq!(*anchor_origin, AnchorOrigin::DeterministicInfer);
                    assert!(source_file.is_none());
                }
                other => {
                    panic!("a line-only body request must be a literal unknown, got {other:?}")
                }
            }
        }
        for i in [2, 3, 6, 7] {
            assert!(
                matches!(&anchors[i], CaptureAnchor::Infer { .. }),
                "a located or non-body request keeps its infer anchor, got {:?}",
                anchors[i]
            );
        }
    }

    /// carrick#2727 through the real sidecar: line-only body requests at three
    /// registration lines. The inferrer types the imported handler's reply; the
    /// inline route and the middleware registration answer nothing, and the
    /// capture must not publish the registration call's own result (a route
    /// chain object, `void`) as their reply.
    #[test]
    #[serial(v2_capture_sidecar)]
    fn a_line_only_registration_request_is_not_answered_by_the_registration_call() {
        let manifest_dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let sidecar_path = manifest_dir.join("src/sidecar/dist/src/index.js");
        if !sidecar_path.exists() {
            eprintln!("Skipping test: sidecar not built (cd src/sidecar && npm run build)");
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let repo = dir.path().canonicalize().unwrap().join("api");
        let write = |rel: &str, text: &str| {
            let file = repo.join(rel);
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(file, text).unwrap();
        };
        write(
            "package.json",
            r#"{ "name": "route-chain-api", "version": "1.0.0" }"#,
        );
        write(
            "tsconfig.json",
            r#"{ "compilerOptions": { "target": "ES2020", "module": "commonjs", "moduleResolution": "node", "strict": true, "esModuleInterop": true, "skipLibCheck": true }, "include": ["src/**/*"] }"#,
        );
        write(
            "src/framework.ts",
            "export interface Req { params: Record<string, string>; }\n\
             export interface Res { sendStatus(code: number): void; write(text: string): void; }\n\
             export type Handler = (req: Req, res: Res) => unknown;\n\
             export interface RouteChain { get(...handlers: Handler[]): RouteChain; }\n\
             export class Router { route(path: string): RouteChain { throw new Error(path); } }\n\
             export const server: { use(fn: unknown): void } = { use() {} };\n",
        );
        write(
            "src/items.handlers.ts",
            "import { Req } from './framework';\n\
             export interface ItemList { items: { id: string }[]; total: number; }\n\
             export async function listItems(_req: Req): Promise<ItemList> {\n\
             \x20 const body: ItemList = { items: [{ id: 'a' }], total: 1 };\n\
             \x20 return body;\n\
             }\n",
        );
        write(
            "src/items.routes.ts",
            "import { Router } from './framework';\n\
             import { listItems } from './items.handlers';\n\
             \n\
             export const router = new Router();\n\
             \n\
             router.route('/items').get(listItems);\n\
             router.route('/ping').get((_req, res) => {\n\
             \x20 res.sendStatus(204);\n\
             });\n",
        );
        write(
            "src/use.ts",
            "import { server } from './framework';\n\
             \n\
             server.use(async (_req: unknown, res: { write(text: string): void }): Promise<void> => {\n\
             \x20 res.write('x');\n\
             });\n",
        );

        let request = |file: &str, line: u32, alias: &str| InferRequestItem {
            member: None,
            file_path: repo.join(file).to_string_lossy().to_string(),
            line_number: line,
            span_start: None,
            span_end: None,
            expression_text: None,
            expression_line: None,
            infer_kind: InferKind::ResponseBody,
            alias: Some(alias.to_string()),
            param_name: None,
            route_path: None,
            at_registration: false,
            through_call: None,
            handler_lines: None,
            result: None,
            result_unanswered: false,
            place: None,
        };
        let items = vec![
            request("src/items.routes.ts", 6, "Route_imported_Response"),
            request("src/items.routes.ts", 7, "Route_inline_Response"),
            request("src/use.ts", 3, "Route_middleware_Response"),
        ];
        let sidecar = TypeSidecar::spawn(&sidecar_path).expect("spawn sidecar");
        sidecar.start_init(&repo, None);
        sidecar
            .wait_ready(crate::services::type_sidecar::ready_budget())
            .expect("sidecar init");
        let resolved = sidecar
            .resolve_all_types(&[], &items, None, None)
            .expect("resolve_all_types");
        let anchors = derive_capture_anchors(
            &[],
            &items,
            &[],
            &resolved.inferred_types,
            &[],
            repo.to_str().unwrap(),
        );
        let (stub_dir, _artifact) = run_capture(
            &sidecar,
            repo.to_str().unwrap(),
            "route-chain-api",
            &anchors,
            &HashMap::new(),
            None,
        )
        .expect("capture");
        let surface = std::fs::read_to_string(stub_dir.join("types/surface.d.ts")).unwrap();
        let _ = std::fs::remove_dir_all(&stub_dir);

        let line_of = |alias: &str| -> String {
            let start = surface
                .find(&format!("type {alias} "))
                .unwrap_or_else(|| panic!("no surface line for {alias}:\n{surface}"));
            let rest = &surface[start..];
            let end = rest[1..].find("\nexport ").map_or(rest.len(), |i| i + 1);
            rest[..end].trim_end().to_string()
        };
        assert!(
            line_of("Route_imported_Response").contains("total: number"),
            "the imported handler's reply keeps its stated body:\n{surface}"
        );
        assert!(
            line_of("Route_inline_Response").ends_with("= unknown;"),
            "the inline route must not serve the registration call's result:\n{surface}"
        );
        assert!(
            line_of("Route_middleware_Response").ends_with("= unknown;"),
            "the middleware registration must not serve `void`:\n{surface}"
        );
    }

    /// A consumer whose generated document module is not on the scanned tree
    /// states `unresolved_import` on its placeholder, only when it is one of
    /// the aliases the engine named; an alias another anchor answers keeps
    /// that anchor.
    #[test]
    fn a_placeholder_for_an_absent_document_module_is_read_from_the_schema_or_states_why_not() {
        let absent = "C_GraphqlResponse_absent".to_string();
        let other = "C_GraphqlResponse_other".to_string();
        let answered = "C_GraphqlResponse_answered".to_string();
        let literal = |alias: &str| CaptureAnchor::Literal {
            alias: alias.to_string(),
            type_text: "{ id: string }".to_string(),
            anchor_origin: AnchorOrigin::LlmSymbol,
            source_file: None,
            printed_names: Vec::new(),
            raw_text_read: false,
            absent_body_tolerated: false,
            unread_cause: None,
        };
        let read = "C_GraphqlResponse_read".to_string();
        let manifest = [
            absent.clone(),
            other.clone(),
            answered.clone(),
            read.clone(),
        ];
        let mut anchors = derive_capture_anchors(
            &[],
            &[],
            &[(answered.clone(), "{ id: string }".to_string())],
            &[],
            &manifest,
            "/repo",
        );
        anchors.push(literal("C_GraphqlResponse_literal"));
        let none = || super::super::AbsentModuleType::default();
        let named: std::collections::BTreeMap<String, super::super::AbsentModuleType> = [
            (absent.clone(), none()),
            (
                read.clone(),
                super::super::AbsentModuleType {
                    schema_text: Some("{ id: string } | null".to_string()),
                    ..none()
                },
            ),
            (answered.clone(), none()),
            ("C_GraphqlResponse_literal".to_string(), none()),
        ]
        .into();
        state_absent_document_modules(&mut anchors, &named);
        let cause = |wanted: &str| {
            anchors.iter().find_map(|anchor| match anchor {
                CaptureAnchor::Literal {
                    alias,
                    unread_cause,
                    ..
                } if alias == wanted => Some(*unread_cause),
                _ => None,
            })
        };
        assert_eq!(cause(&absent), Some(Some("unresolved_import")));
        let (text, origin) = anchors
            .iter()
            .find_map(|anchor| match anchor {
                CaptureAnchor::Literal {
                    alias,
                    type_text,
                    anchor_origin,
                    ..
                } if *alias == read => Some((type_text.clone(), *anchor_origin)),
                _ => None,
            })
            .expect("the read alias keeps its literal");
        assert_eq!(text, "{ id: string } | null");
        assert_eq!(origin, AnchorOrigin::GraphqlSchema);
        assert_eq!(
            cause(&read),
            Some(None),
            "a printed type has no unread cause"
        );
        assert_eq!(
            cause(&other),
            Some(Some("not_located")),
            "an alias the engine did not name keeps its reason"
        );
        assert_eq!(
            cause(&answered),
            Some(None),
            "an alias another anchor answers has no placeholder"
        );
        assert_eq!(
            cause("C_GraphqlResponse_literal"),
            Some(None),
            "a stated literal is no placeholder"
        );
    }

    /// carrick#2674 P3-1a: a `request_config` question asks whether an
    /// options literal writes a body key. A null answer must take the
    /// placeholder: an infer anchor at the literal would publish the options
    /// object's own type as the request body. A decided answer keeps the
    /// decided literal.
    #[test]
    fn derive_anchors_gives_a_null_request_config_answer_the_placeholder() {
        let request = |alias: &str| {
            let mut request = response_body_infer(alias);
            request.infer_kind = InferKind::RequestConfig;
            request.member = Some("body".to_string());
            request
        };
        let mut decided = inferred("Endpoint_ping_Request", "unknown", None, None);
        decided.infer_kind = InferKind::RequestConfig;
        decided.any_provenance = vec![crate::services::type_sidecar::TypeProvenance {
            path: String::new(),
            kind: "unknown".to_string(),
            reason: "no_request_body".to_string(),
            detail: None,
        }];
        let infer = vec![
            request("Endpoint_ping_Request"),
            request("Endpoint_spread_Request"),
        ];
        let anchors = derive_capture_anchors(&[], &infer, &[], &[decided], &[], "/repo");

        assert_eq!(anchors.len(), 2, "{anchors:?}");
        for (anchor, origin) in [&anchors[0], &anchors[1]].into_iter().zip([
            AnchorOrigin::DeterministicInfer,
            AnchorOrigin::ManifestPlaceholder,
        ]) {
            match anchor {
                CaptureAnchor::Literal {
                    type_text,
                    anchor_origin,
                    ..
                } => {
                    assert_eq!(type_text, "unknown");
                    assert_eq!(*anchor_origin, origin);
                }
                other => panic!("a request_config answer must be a literal unknown, got {other:?}"),
            }
        }
    }

    /// carrick#3995: a literal the driver sends because no request located a
    /// value (an unrequested manifest alias, a line-only body request) says
    /// `not_located`. A decided abstain, a `request_config` answer and an
    /// inferred text carry no cause.
    #[test]
    fn derive_anchors_marks_the_literals_no_request_located() {
        let mut line_only = response_body_infer("Endpoint_line_Response");
        line_only.span_start = None;
        line_only.span_end = None;
        line_only.expression_text = None;
        let mut config = response_body_infer("Endpoint_spread_Request");
        config.infer_kind = InferKind::RequestConfig;
        config.member = Some("body".to_string());
        let mut decided = inferred("Endpoint_redirect_Response", "unknown", None, None);
        decided.any_provenance = vec![crate::services::type_sidecar::TypeProvenance {
            path: String::new(),
            kind: "unknown".to_string(),
            reason: "no_success_payload".to_string(),
            detail: None,
        }];
        let text = inferred("Endpoint_text_Response", "{ id: string; }", None, None);
        let infer = vec![
            line_only,
            config,
            response_body_infer("Endpoint_redirect_Response"),
            response_body_infer("Endpoint_text_Response"),
        ];
        let manifest = vec!["Endpoint_unrequested_Response".to_string()];

        let anchors =
            derive_capture_anchors(&[], &infer, &[], &[decided, text], &manifest, "/repo");

        let causes: Vec<(&str, Option<&str>)> = anchors
            .iter()
            .map(|anchor| match anchor {
                CaptureAnchor::Literal {
                    alias,
                    unread_cause,
                    ..
                } => (alias.as_str(), *unread_cause),
                other => panic!("expected a literal, got {other:?}"),
            })
            .collect();
        assert_eq!(
            causes,
            vec![
                ("Endpoint_line_Response", Some("not_located")),
                ("Endpoint_spread_Request", None),
                ("Endpoint_redirect_Response", None),
                ("Endpoint_text_Response", None),
                ("Endpoint_unrequested_Response", Some("not_located")),
            ]
        );
    }

    /// carrick#2200: a handler that returns a status and a body string it
    /// serialised, where a return builds that string in a way the inferrer
    /// cannot read, is answered `unknown` with `serialised_body_unread`. That
    /// is a decision: the capture's raw locator re-run would publish the
    /// envelope, `{ statusCode: number; body: string }`, as the contract.
    #[test]
    fn derive_anchors_keeps_an_unread_serialised_body_decision() {
        let unread = || crate::services::type_sidecar::TypeProvenance {
            path: String::new(),
            kind: "unknown".to_string(),
            reason: "serialised_body_unread".to_string(),
            detail: None,
        };
        let mut decided = inferred("Endpoint_archive_Response", "unknown", None, None);
        decided.infer_kind = InferKind::FunctionReturn;
        decided.any_provenance = vec![unread()];
        assert!(
            inference_decided_no_contract(&decided),
            "an unread serialised body is a decided abstain"
        );

        let mut request = response_body_infer("Endpoint_archive_Response");
        request.infer_kind = InferKind::FunctionReturn;

        let anchors = derive_capture_anchors(&[], &[request], &[], &[decided], &[], "/repo");

        assert_eq!(anchors.len(), 1, "{anchors:?}");
        match &anchors[0] {
            CaptureAnchor::Literal {
                alias, type_text, ..
            } => {
                assert_eq!(alias, "Endpoint_archive_Response");
                assert_eq!(type_text, "unknown");
            }
            other => panic!("an unread serialised body must stay a literal unknown, got {other:?}"),
        }
    }

    /// carrick#3004: a call result handed unread to a chain callback that
    /// reshapes it is answered `unknown` with `reshaped_by_callback`. That is
    /// a decision: the capture's raw locator re-run would publish the value
    /// the chain ends in, which the callback built.
    #[test]
    fn a_body_reshaped_by_a_chain_callback_is_a_decided_abstain() {
        let mut decided = inferred("Endpoint_items_Response", "unknown", None, None);
        decided.any_provenance = vec![crate::services::type_sidecar::TypeProvenance {
            path: String::new(),
            kind: "unknown".to_string(),
            reason: "reshaped_by_callback".to_string(),
            detail: None,
        }];
        assert!(
            inference_decided_no_contract(&decided),
            "a body a chain callback reshapes is a decided abstain"
        );
    }

    /// The vocabulary words `bound_by_callers` and `body_member_undecided`
    /// are decided on a bare top type at a call result and a response body,
    /// and never beside a printed shape.
    #[test]
    fn the_caller_bound_and_undecided_member_words_are_decided_abstains() {
        for reason in ["bound_by_callers", "body_member_undecided"] {
            for kind in [InferKind::CallResult, InferKind::ResponseBody] {
                let finding = || crate::services::type_sidecar::TypeProvenance {
                    path: String::new(),
                    kind: "unknown".to_string(),
                    reason: reason.to_string(),
                    detail: None,
                };
                let mut decided = inferred("Endpoint_x_Response", "unknown", None, None);
                decided.infer_kind = kind.clone();
                decided.any_provenance = vec![finding()];
                assert!(inference_decided_no_contract(&decided), "{reason} {kind:?}");

                let mut shaped = inferred("Endpoint_x_Response", "{ a: string }", None, None);
                shaped.infer_kind = kind.clone();
                shaped.any_provenance = vec![finding()];
                assert!(!inference_decided_no_contract(&shaped), "{reason} {kind:?}");
            }
        }
    }

    /// carrick#4231: the decision reads `type-reasons.json` and nothing else.
    /// Every word in the list decides a bare root `unknown` exactly as its
    /// `decided` value says, at a call result and at a response body, and never
    /// beside a printed shape. Literal pins keep the test from passing on a
    /// list that reads back what the function reads.
    #[test]
    fn every_listed_reason_decides_as_the_list_says() {
        let list: BTreeMap<String, serde_json::Value> = serde_json::from_str(TYPE_REASONS).unwrap();
        assert_eq!(list.len(), 35, "{:?}", list.keys());
        for (reason, row) in &list {
            let decided = row["decided"].as_str().unwrap();
            for kind in [InferKind::CallResult, InferKind::ResponseBody] {
                let finding = || crate::services::type_sidecar::TypeProvenance {
                    path: String::new(),
                    kind: "unknown".to_string(),
                    reason: reason.clone(),
                    detail: None,
                };
                let mut bare = inferred("Endpoint_x_Response", "unknown", None, None);
                bare.infer_kind = kind.clone();
                bare.any_provenance = vec![finding()];
                let want = match decided {
                    "always" => true,
                    "at_call_result" => kind == InferKind::CallResult,
                    "never" => false,
                    other => panic!("{reason}: decided is {other}"),
                };
                assert_eq!(
                    inference_decided_no_contract(&bare),
                    want,
                    "{reason} {kind:?}"
                );

                let mut shaped = inferred("Endpoint_x_Response", "{ a: string }", None, None);
                shaped.infer_kind = kind.clone();
                shaped.any_provenance = vec![finding()];
                assert!(!inference_decided_no_contract(&shaped), "{reason} {kind:?}");
            }
        }
        assert!(reason_decided("reply_state", &InferKind::RequestBody));
        let mut reply_state = inferred("Endpoint_x_Request", "unknown", None, None);
        reply_state.infer_kind = InferKind::RequestBody;
        reply_state.any_provenance = vec![crate::services::type_sidecar::TypeProvenance {
            path: String::new(),
            kind: "unknown".to_string(),
            reason: "reply_state".to_string(),
            detail: None,
        }];
        assert!(inference_decided_no_contract(&reply_state));
        assert!(reason_decided(
            "no_success_payload",
            &InferKind::ResponseBody
        ));
        assert!(reason_decided("no_success_payload", &InferKind::CallResult));
        assert!(reason_decided("machinery_envelope", &InferKind::CallResult));
        assert!(!reason_decided(
            "machinery_envelope",
            &InferKind::ResponseBody
        ));
        assert!(!reason_decided("declared", &InferKind::CallResult));
        // A stop is passing, never a decision that there is no contract
        // (carrick#5770).
        assert!(!reason_decided("compiler_stopped", &InferKind::CallResult));
        assert!(!reason_decided(
            "compiler_stopped",
            &InferKind::ResponseBody
        ));
        assert!(!reason_decided("not_a_listed_word", &InferKind::CallResult));
    }

    /// carrick#2628: a request locator on an argument of a call into a
    /// function that builds the body from it in a way the inferrer cannot
    /// type is answered `unknown` with `body_built_by_callee`. That is a
    /// decision: the capture's raw locator re-run would publish the
    /// argument (`string[]`) as the body the function wraps (`{ tags }`).
    #[test]
    fn derive_anchors_keeps_a_body_built_by_the_callee_decision() {
        let mut decided = inferred("Endpoint_tags_Request", "unknown", None, None);
        decided.infer_kind = InferKind::RequestBody;
        decided.any_provenance = vec![crate::services::type_sidecar::TypeProvenance {
            path: String::new(),
            kind: "unknown".to_string(),
            reason: "body_built_by_callee".to_string(),
            detail: None,
        }];
        assert!(
            inference_decided_no_contract(&decided),
            "a body the callee builds is a decided abstain"
        );

        let mut request = response_body_infer("Endpoint_tags_Request");
        request.infer_kind = InferKind::RequestBody;

        let anchors = derive_capture_anchors(&[], &[request], &[], &[decided], &[], "/repo");

        assert_eq!(anchors.len(), 1, "{anchors:?}");
        match &anchors[0] {
            CaptureAnchor::Literal {
                alias, type_text, ..
            } => {
                assert_eq!(alias, "Endpoint_tags_Request");
                assert_eq!(type_text, "unknown");
            }
            other => panic!("a body the callee builds must stay a literal unknown, got {other:?}"),
        }
    }

    /// carrick#1841: a consumer call whose result carries a library's own
    /// response object is answered `unknown` with `machinery_envelope` at the
    /// root. That is a decision: the capture's raw locator re-run would resolve
    /// the call and publish the carrier around the response object. A handler
    /// return with the same reason (carrick#166, some union branches unread)
    /// keeps its infer anchor, as before.
    #[test]
    fn derive_anchors_keeps_a_call_result_decided_as_transport() {
        let machinery = || crate::services::type_sidecar::TypeProvenance {
            path: String::new(),
            kind: "unknown".to_string(),
            reason: "machinery_envelope".to_string(),
            detail: None,
        };
        let mut call = inferred("Endpoint_ping_Response_Call1", "unknown", None, None);
        call.infer_kind = InferKind::CallResult;
        call.any_provenance = vec![machinery()];
        let mut handler = inferred("Endpoint_partial_Response", "unknown", None, None);
        handler.any_provenance = vec![machinery()];
        let mut call_request = response_body_infer("Endpoint_ping_Response_Call1");
        call_request.infer_kind = InferKind::CallResult;
        let infer = vec![
            call_request,
            response_body_infer("Endpoint_partial_Response"),
        ];

        let anchors = derive_capture_anchors(&[], &infer, &[], &[call, handler], &[], "/repo");

        assert_eq!(anchors.len(), 2, "{anchors:?}");
        assert!(
            matches!(
                &anchors[0],
                CaptureAnchor::Literal { alias, type_text, .. }
                    if alias == "Endpoint_ping_Response_Call1" && type_text == "unknown"
            ),
            "a call result decided as transport must stay a literal unknown, got {:?}",
            anchors[0]
        );
        assert!(
            matches!(&anchors[1], CaptureAnchor::Infer { alias, .. } if alias == "Endpoint_partial_Response"),
            "a handler return with unread branches keeps its infer anchor, got {:?}",
            anchors[1]
        );
    }

    /// carrick#1375: one operation is one alias, and a consumer's call sites
    /// for it are several inferences. A site the inferrer decided states no
    /// contract (a hook reading members off a query result) must not speak for
    /// the alias while a sibling site (the fetcher, which parses the declared
    /// envelope) answered it — the decision keeps a raw locator re-run away,
    /// it does not outrank a payload another site stated. Order matters: the
    /// abstain is listed first, as the file-order request that produced the
    /// live false mismatch was.
    #[test]
    fn derive_anchors_prefer_a_sighted_sibling_over_a_decided_abstain() {
        let mut abstained = inferred("Endpoint_prefs_Response", "unknown", None, None);
        abstained.any_provenance = vec![crate::services::type_sidecar::TypeProvenance {
            path: String::new(),
            kind: "unknown".to_string(),
            reason: "projected_value_only".to_string(),
            detail: None,
        }];
        let sighted = inferred(
            "Endpoint_prefs_Response",
            "{ flags: { [key: string]: boolean; }; version: string; }",
            Some("PreferenceEnvelope"),
            None,
        );
        let infer = vec![response_body_infer("Endpoint_prefs_Response")];

        let anchors = derive_capture_anchors(&[], &infer, &[], &[abstained, sighted], &[], "/repo");

        assert_eq!(anchors.len(), 1, "{anchors:?}");
        match &anchors[0] {
            CaptureAnchor::Literal {
                alias, type_text, ..
            } => {
                assert_eq!(alias, "Endpoint_prefs_Response");
                assert_eq!(
                    type_text, "{ flags: { [key: string]: boolean; }; version: string; }",
                    "the site that stated a payload owns the alias"
                );
            }
            other => panic!("a sighted sibling must carry the alias, got {other:?}"),
        }
    }

    /// `unknown` is the scrubbers' failed-inference placeholder and means the
    /// same thing as `any` here: nothing was seen.
    #[test]
    fn derive_anchors_drops_symbol_anchor_on_blind_unknown() {
        let explicit = vec![order_explicit("Endpoint_blind_Response")];
        let infer = vec![response_body_infer("Endpoint_blind_Response")];
        let inferred_types = vec![inferred("Endpoint_blind_Response", "unknown", None, None)];

        let anchors = derive_capture_anchors(&explicit, &infer, &[], &inferred_types, &[], "/repo");
        assert!(
            matches!(anchors.as_slice(), [CaptureAnchor::Infer { .. }]),
            "got {:?}",
            anchors
        );
    }

    /// The guard is blindness-only, and every other state keeps the anchor —
    /// this is what bounds the recall cost of the demotion.
    #[test]
    fn derive_anchors_keeps_symbol_anchor_whenever_the_inference_saw_anything() {
        // (a) Sighted inference that resolved a real shape: the depth join
        //     already ran upstream (depth Some(1) here), anchor kept.
        let sighted = derive_capture_anchors(
            &[SymbolRequest {
                array_depth: Some(1),
                ..order_explicit("Endpoint_a_Response")
            }],
            &[response_body_infer("Endpoint_a_Response")],
            &[],
            &[inferred(
                "Endpoint_a_Response",
                "{ id: number; }[]",
                Some("Order"),
                Some(1),
            )],
            &[],
            "/repo",
        );
        assert!(
            matches!(
                sighted.as_slice(),
                [CaptureAnchor::Symbol {
                    array_depth: Some(1),
                    ..
                }]
            ),
            "got {:?}",
            sighted
        );

        // (b) PARTIAL decay: a shape with an `any` member still witnesses the
        //     use site's array-ness, so it is not blindness. Using
        //     `contains_disqualifying_top_type` here instead would demote it
        //     and widen the blast radius well past the defect.
        let partial = derive_capture_anchors(
            &[order_explicit("Endpoint_b_Response")],
            &[response_body_infer("Endpoint_b_Response")],
            &[],
            &[inferred(
                "Endpoint_b_Response",
                "{ ok: boolean; count: any; }",
                None,
                None,
            )],
            &[],
            "/repo",
        );
        assert!(
            matches!(partial.as_slice(), [CaptureAnchor::Symbol { .. }]),
            "partial decay is not blindness; got {:?}",
            partial
        );

        // (c) No inference at all for the alias (socket/pub-sub explicit-only
        //     anchors): the guard is structurally inert.
        let no_inference = derive_capture_anchors(
            &[order_explicit("Endpoint_c_Response")],
            &[],
            &[],
            &[],
            &[],
            "/repo",
        );
        assert!(
            matches!(no_inference.as_slice(), [CaptureAnchor::Symbol { .. }]),
            "got {:?}",
            no_inference
        );

        // (d) One blind result but another sighted one for the SAME alias:
        //     something saw the use site, so the anchor is kept.
        let mixed = derive_capture_anchors(
            &[order_explicit("Endpoint_d_Response")],
            &[response_body_infer("Endpoint_d_Response")],
            &[],
            &[
                inferred("Endpoint_d_Response", "any", None, None),
                inferred("Endpoint_d_Response", "Order[]", Some("Order"), Some(1)),
            ],
            &[],
            "/repo",
        );
        assert!(
            matches!(mixed.as_slice(), [CaptureAnchor::Symbol { .. }]),
            "got {:?}",
            mixed
        );

        // (e) A caller-supplied depth (the GraphQL SDL list marker, #248) is
        //     evidence in its own right and survives a blind inference.
        let sdl_depth = derive_capture_anchors(
            &[SymbolRequest {
                array_depth: Some(1),
                ..order_explicit("Endpoint_e_Response")
            }],
            &[response_body_infer("Endpoint_e_Response")],
            &[],
            &[inferred("Endpoint_e_Response", "any", None, None)],
            &[],
            "/repo",
        );
        assert!(
            matches!(
                sdl_depth.as_slice(),
                [CaptureAnchor::Symbol {
                    array_depth: Some(1),
                    ..
                }]
            ),
            "got {:?}",
            sdl_depth
        );
    }

    // ---- contains_disqualifying_top_type ----------------------------------

    /// The shared notion: any/unknown as a TYPE token at any position
    /// disqualifies (adversarial-review finding 2); property names, string
    /// literals, and ordinary identifiers containing the words do not.
    #[test]
    fn disqualifying_top_type_token_scan() {
        for text in [
            "any",
            "unknown",
            "any[]",
            "Array<any>",
            "Promise<any>",
            "Record<string, any>",
            "{ [k: string]: any }",
            "{ orderId: string; metadata: any }",
            "{ a: { b: unknown } }",
            "{ items: any[] }",
            "Promise<{ data: unknown }>",
            "(string | any)[]",
        ] {
            assert!(
                contains_disqualifying_top_type(text),
                "must disqualify: {text}"
            );
        }
        for text in [
            "{ ok: boolean }",
            "string[]",
            "Promise<{ a: string }>",
            "{ kind: \"any\" }",
            "{ kind: 'unknown' }",
            "{ any: string }",
            "{ any?: string }",
            "{ unknown: number }",
            "{ company: string }",
            "Anything",
            "{ unknownField: number; anyhow: string }",
        ] {
            assert!(
                !contains_disqualifying_top_type(text),
                "must NOT disqualify: {text}"
            );
        }
    }

    /// Container-decayed v1 inference text (`Promise<any>`, `any[]`, member
    /// any) must NOT ride a literal anchor: pre-fix it became a literal
    /// surface alias that probed clean and read compatible. Rejected text
    /// falls back to the locator-based infer anchor.
    #[test]
    fn derive_anchors_rejects_container_decayed_inferred_text() {
        let infer_item = |alias: &str| crate::services::type_sidecar::InferRequestItem {
            member: None,
            result: None,
            file_path: "src/bus.ts".to_string(),
            line_number: 4,
            span_start: None,
            span_end: None,
            expression_text: Some("payload".to_string()),
            expression_line: Some(4),
            infer_kind: InferKind::Expression,
            alias: Some(alias.to_string()),
            param_name: None,
            route_path: None,
            at_registration: false,
            result_unanswered: false,
            through_call: None,
            handler_lines: None,
            place: None,
        };
        let inferred_type = |alias: &str, text: &str| crate::services::type_sidecar::InferredType {
            body_member: None,
            alias: alias.to_string(),
            type_string: text.to_string(),
            is_explicit: false,
            source_location: crate::services::type_sidecar::SourceLocation {
                file_path: "src/bus.ts".to_string(),
                start_line: 4,
                end_line: 4,
                start_column: None,
                end_column: None,
            },
            infer_kind: InferKind::Expression,
            primary_type_symbol: None,
            array_depth: None,
            type_home: None,
            declaring_package: None,
            member_return_type: None,
            any_provenance: Vec::new(),
            unwidened_type_string: None,
            unwidened_out_of_budget: false,
            stated_body: None,
            printed_names: Vec::new(),
            raw_text_read: false,
            place_member_read: false,
            absent_body_tolerated: false,
            response_modes: None,
            model_symbol_relation: None,
            machinery: false,
            anchor_machinery: false,
            read_spans: Vec::new(),
        };

        let infer = vec![
            infer_item("Pub_PromiseAny"),
            infer_item("Pub_ArrayAny"),
            infer_item("Pub_MemberAny"),
            infer_item("Pub_Clean"),
        ];
        let inferred = vec![
            inferred_type("Pub_PromiseAny", "Promise<any>"),
            inferred_type("Pub_ArrayAny", "any[]"),
            inferred_type("Pub_MemberAny", "{ orderId: string; metadata: any }"),
            inferred_type("Pub_Clean", "{ ok: boolean }"),
        ];

        let anchors = derive_capture_anchors(&[], &infer, &[], &inferred, &[], ".");
        assert_eq!(anchors.len(), 4);
        for (anchor, alias) in
            anchors
                .iter()
                .zip(["Pub_PromiseAny", "Pub_ArrayAny", "Pub_MemberAny"])
        {
            match anchor {
                CaptureAnchor::Infer { alias: a, .. } => assert_eq!(a, alias),
                other => {
                    panic!("{alias}: decayed text must fall back to an infer anchor, got {other:?}")
                }
            }
        }
        match &anchors[3] {
            CaptureAnchor::Literal {
                alias, type_text, ..
            } => {
                assert_eq!(alias, "Pub_Clean");
                assert_eq!(type_text, "{ ok: boolean }");
            }
            other => panic!("clean text must stay a literal anchor, got {other:?}"),
        }
    }

    /// #498: a subscriber's request is a `function_param` locator — a payload
    /// PARAMETER name, with no expression text (its collector sends none on
    /// purpose). That locator must reach the capture anchor. Dropping it left
    /// a bare line, whose capture locator resolves the enclosing registration
    /// CALL and captures that call's return type as the payload contract.
    ///
    /// An expression-kind request must never carry one: the gate is the kind,
    /// not the presence of the field.
    #[test]
    fn derive_anchors_carry_function_param_locator_for_subscribers() {
        let request = |alias: &str, kind: InferKind, param: Option<&str>| {
            crate::services::type_sidecar::InferRequestItem {
                member: None,
                result: None,
                file_path: "src/subscriber.ts".to_string(),
                line_number: 12,
                span_start: None,
                span_end: None,
                expression_text: None,
                expression_line: None,
                infer_kind: kind,
                alias: Some(alias.to_string()),
                param_name: param.map(str::to_string),
                route_path: None,
                at_registration: false,
                result_unanswered: false,
                through_call: None,
                handler_lines: None,
                place: None,
            }
        };

        let infer = vec![
            request("Sub_Producer", InferKind::FunctionParam, Some("msg")),
            request(
                "Sub_Destructured",
                InferKind::FunctionParam,
                Some("{ orderId, total }"),
            ),
            // Same field set on a non-param kind: must be dropped.
            request("Pub_Consumer", InferKind::Expression, Some("msg")),
        ];

        let anchors = derive_capture_anchors(&[], &infer, &[], &[], &[], ".");
        assert_eq!(anchors.len(), 3);
        let param_of = |index: usize| match &anchors[index] {
            CaptureAnchor::Infer {
                param_name,
                line_number,
                ..
            } => {
                assert_eq!(*line_number, Some(12));
                param_name.clone()
            }
            other => panic!("expected an infer anchor, got {other:?}"),
        };
        assert_eq!(param_of(0).as_deref(), Some("msg"));
        assert_eq!(param_of(1).as_deref(), Some("{ orderId, total }"));
        assert_eq!(param_of(2), None);
        // carrick#4232: every anchor carries its request's kind, so the
        // capture applies the call-result rule the inferrer does.
        let kinds: Vec<Option<InferKind>> = anchors
            .iter()
            .map(|anchor| match anchor {
                CaptureAnchor::Infer { infer_kind, .. } => infer_kind.clone(),
                other => panic!("expected an infer anchor, got {other:?}"),
            })
            .collect();
        assert_eq!(
            kinds,
            vec![
                Some(InferKind::FunctionParam),
                Some(InferKind::FunctionParam),
                Some(InferKind::Expression),
            ]
        );
    }

    /// An infer-request alias whose v1 inference produced a real shape rides
    /// a LITERAL anchor carrying that text (the kind-aware inference result);
    /// a placeholder text (`unknown`) keeps the locator-based infer anchor.
    #[test]
    fn derive_anchors_prefers_v1_inferred_text_for_infer_aliases() {
        let infer_item = |alias: &str| crate::services::type_sidecar::InferRequestItem {
            member: None,
            result: None,
            file_path: "src/bus.ts".to_string(),
            line_number: 4,
            span_start: None,
            span_end: None,
            expression_text: Some("payload".to_string()),
            expression_line: Some(4),
            infer_kind: InferKind::Expression,
            alias: Some(alias.to_string()),
            param_name: None,
            route_path: None,
            at_registration: false,
            result_unanswered: false,
            through_call: None,
            handler_lines: None,
            place: None,
        };
        let inferred_type = |alias: &str, text: &str| crate::services::type_sidecar::InferredType {
            body_member: None,
            alias: alias.to_string(),
            type_string: text.to_string(),
            is_explicit: false,
            source_location: crate::services::type_sidecar::SourceLocation {
                file_path: "src/bus.ts".to_string(),
                start_line: 4,
                end_line: 4,
                start_column: None,
                end_column: None,
            },
            infer_kind: InferKind::Expression,
            primary_type_symbol: None,
            array_depth: None,
            type_home: None,
            declaring_package: None,
            member_return_type: None,
            any_provenance: Vec::new(),
            unwidened_type_string: None,
            unwidened_out_of_budget: false,
            stated_body: None,
            printed_names: Vec::new(),
            raw_text_read: false,
            place_member_read: false,
            absent_body_tolerated: false,
            response_modes: None,
            model_symbol_relation: None,
            machinery: false,
            anchor_machinery: false,
            read_spans: Vec::new(),
        };

        let infer = vec![infer_item("Pub_Resolved"), infer_item("Pub_Unresolved")];
        let inferred = vec![
            inferred_type("Pub_Resolved", "{ time: string; item: string; }"),
            inferred_type("Pub_Unresolved", "unknown"),
        ];

        let anchors = derive_capture_anchors(&[], &infer, &[], &inferred, &[], ".");
        assert_eq!(anchors.len(), 2);
        match &anchors[0] {
            CaptureAnchor::Literal {
                alias,
                type_text,
                anchor_origin,
                source_file,
                ..
            } => {
                assert_eq!(alias, "Pub_Resolved");
                assert_eq!(type_text, "{ time: string; item: string; }");
                assert_eq!(*anchor_origin, AnchorOrigin::DeterministicInfer);
                // #1165: the file the text was printed from rides along, so
                // the capture's program declares the names the text prints.
                assert_eq!(source_file.as_deref(), Some("src/bus.ts"));
            }
            other => panic!(
                "expected literal anchor from inferred text, got {:?}",
                other
            ),
        }
        match &anchors[1] {
            CaptureAnchor::Infer { alias, .. } => assert_eq!(alias, "Pub_Unresolved"),
            other => panic!("expected locator infer anchor, got {:?}", other),
        }
    }

    // ---- literal backfill (demoted-at-capture re-anchor) ------------------

    fn record(
        alias: &str,
        anchor_kind: &str,
        self_check: &str,
        failure: Option<&str>,
    ) -> CaptureAliasRecord {
        CaptureAliasRecord {
            alias: alias.to_string(),
            anchor_kind: anchor_kind.to_string(),
            symbol_name: None,
            source_file: "src/routes.ts".to_string(),
            anchor_origin: "llm-symbol".to_string(),
            serialization: if failure.is_some() {
                "structural_fallback"
            } else {
                "emitted"
            }
            .to_string(),
            self_check: self_check.to_string(),
            self_check_detail: None,
            capture_failure_reason: failure.map(str::to_string),
            top_type_at_self_check: failure.is_some(),
            any_provenance: Vec::new(),
            dangling_specifiers: Vec::new(),
            undeclared_names: Vec::new(),
            unresolved_in_tree: Vec::new(),
            surface_hash: None,
            unread_cause: None,
        }
    }

    fn death(phase: Option<(&str, &str)>, end: Option<ProcessEnd>) -> CaptureDeath {
        CaptureDeath {
            progress: phase.map(|(phase, message)| OperationProgress {
                phase: phase.to_string(),
                message: message.to_string(),
            }),
            end,
            // An abort below is V8's heap running out unless a test says
            // otherwise: its line was on stderr.
            heap_line: true,
            oom_kills_rose: false,
        }
    }

    const ABORTED: Option<ProcessEnd> = Some(ProcessEnd::Signal(ProcessEnd::SIGABRT));
    const TWICE: &str =
        "the compiler engine ended during the capture and again on the retry in a fresh process";

    /// Two processes that aborted before any type was resolved are a
    /// program that does not fit the memory limit, and the failure says so
    /// with the limit (carrick#1916).
    #[test]
    fn two_aborts_while_building_the_program_say_the_limit() {
        let building = death(Some(("program", "building the program")), ABORTED);
        assert_eq!(
            two_deaths(&building, &building, Some(2048)),
            format!(
                "{TWICE}; both ran out of memory while building the service's program, \
                 before any type was resolved, with a memory limit of 2048 MB"
            )
        );
    }

    /// The stage is the last one the capture reported.
    #[test]
    fn two_aborts_name_the_stage_they_reached() {
        let checking = death(Some(("self-check", "checking the stub")), ABORTED);
        assert_eq!(
            two_deaths(&checking, &checking, Some(8192)),
            format!(
                "{TWICE}; both ran out of memory while type-checking the emitted \
                 declarations, with a memory limit of 8192 MB"
            )
        );
        let resolving = death(Some(("anchors", "412 of 817")), ABORTED);
        assert_eq!(
            two_deaths(&resolving, &resolving, None),
            format!(
                "{TWICE}; both ran out of memory while resolving types (last report 412 of \
                 817), with the default memory limit"
            )
        );
    }

    /// Nothing is said to have run out of heap unless the processes aborted:
    /// one the OS killed, or one that exited, is reported as that.
    #[test]
    fn a_death_that_was_not_an_abort_claims_no_heap() {
        let killed = death(
            Some(("emit", "emitting declarations")),
            Some(ProcessEnd::Signal(9)),
        );
        assert_eq!(
            two_deaths(&killed, &killed, Some(8192)),
            format!(
                "{TWICE}; both were killed by the system while emitting declarations, with a \
                 memory limit of 8192 MB"
            )
        );
        // A sidecar that writes no frames, and a platform that reports no
        // signal: the two deaths, and nothing guessed.
        let silent = death(None, Some(ProcessEnd::Code(134)));
        assert_eq!(
            two_deaths(&silent, &silent, Some(8192)),
            format!(
                "{TWICE}; both ended with exit code 134 before reporting any progress, with \
                 a memory limit of 8192 MB"
            )
        );
        let unknown = death(None, None);
        assert_eq!(
            two_deaths(&unknown, &unknown, None),
            format!(
                "{TWICE}; both ended before reporting any progress, with the default memory limit"
            )
        );
    }

    /// Two deaths at different stages, or of different kinds, are told apart
    /// and nothing is concluded from them.
    #[test]
    fn two_different_deaths_are_each_described() {
        let building = death(Some(("program", "building the program")), ABORTED);
        let resolving = death(Some(("anchors", "3 of 9")), Some(ProcessEnd::Signal(9)));
        assert_eq!(
            two_deaths(&building, &resolving, Some(4096)),
            format!(
                "{TWICE}; the first ran out of memory while building the service's program, \
                 before any type was resolved, the retry was killed by the system while \
                 resolving types (last report 3 of 9), with a memory limit of 4096 MB"
            )
        );
    }

    /// End to end through a stand-in sidecar: a capture whose process reports
    /// its stages and is killed, twice, fails with the stage it had reached
    /// and how it ended, read from the process and not guessed.
    #[test]
    fn a_capture_that_dies_twice_reports_the_stage_and_the_end_of_each_death() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let script = root.join("stand-in-sidecar.cjs");
        std::fs::write(
            &script,
            r#"
const fs = require('fs');
const write = (frame) => fs.writeSync(1, JSON.stringify(frame) + '\n');
require('readline').createInterface({ input: process.stdin, terminal: false }).on('line', (line) => {
  const request = JSON.parse(line);
  const request_id = request.request_id;
  if (request.action === 'shutdown') process.exit(0);
  if (request.action === 'init') return write({ request_id, status: 'ready' });
  write({ request_id, status: 'progress', phase: 'program', message: 'building the program the anchors are read in' });
  write({ request_id, status: 'progress', phase: 'anchors', message: '0 of 1' });
  write({ request_id, status: 'progress', phase: 'emit', message: 'emitting declarations' });
  process.kill(process.pid, 'SIGKILL');
});
"#,
        )
        .unwrap();
        let sidecar = TypeSidecar::spawn(&script).unwrap();
        sidecar.start_init(&root, None);
        sidecar
            .wait_ready(std::time::Duration::from_secs(20))
            .expect("the stand-in answers init");

        let failure = run_capture(
            &sidecar,
            root.to_str().unwrap(),
            "fixture",
            &[CaptureAnchor::Literal {
                alias: "Only".to_string(),
                type_text: "string".to_string(),
                anchor_origin: AnchorOrigin::DeterministicInfer,
                source_file: None,
                printed_names: Vec::new(),
                raw_text_read: false,
                absent_body_tolerated: false,
                unread_cause: None,
            }],
            &HashMap::new(),
            None,
        )
        .expect_err("a capture whose process dies twice produces no stub");

        let under = match crate::services::type_sidecar::heap_cap_mb() {
            Some(mb) => format!("with a memory limit of {mb} MB"),
            None => "with the default memory limit".to_string(),
        };
        // Unix says which signal; elsewhere the end is an exit code.
        let CaptureFailure::SidecarDied { detail, deaths } = failure else {
            panic!("expected the two deaths, got {failure:?}");
        };
        #[cfg(unix)]
        assert_eq!(
            detail,
            format!("{TWICE}; both were killed by the system while emitting declarations, {under}")
        );
        assert_eq!(deaths.len(), 2, "both deaths ride the failure");
        assert!(
            detail.contains("while emitting declarations") && detail.ends_with(&under),
            "{detail}"
        );
        assert!(
            sidecar.is_ready(),
            "a live sidecar is left for the rest of the scan"
        );
    }

    /// The capture retry's one rule (carrick#2209): a first death is asked
    /// again of a same-size process unless the run stops on a memory death
    /// and this death is one. Unset, every death is retried, as before.
    #[test]
    fn a_memory_death_is_retried_unless_the_run_stops_on_one() {
        let program = Some(("program", "building the program"));
        let killed = Some(ProcessEnd::Signal(9));
        // (end, heap line on stderr, OOM kills rose, fail_on_memory, retried)
        let cases = [
            (ABORTED, true, false, false, true),
            (ABORTED, true, false, true, false),
            // An abort without V8's line is not a memory death (carrick#2208).
            (ABORTED, false, false, true, true),
            (killed, false, false, true, true),
            // A kill the cgroup counted as an OOM kill is one.
            (killed, false, true, true, false),
            (killed, false, true, false, true),
            (Some(ProcessEnd::Code(1)), true, true, true, true),
            (None, true, true, true, true),
            (killed, false, false, false, true),
        ];
        for (end, heap_line, oom_kills_rose, fail_on_memory, retried) in cases {
            let death = CaptureDeath {
                heap_line,
                oom_kills_rose,
                ..death(program, end)
            };
            assert_eq!(
                crate::services::type_sidecar::retries_after(
                    &death.process_death(),
                    fail_on_memory
                ),
                retried,
                "end {end:?}, heap line {heap_line}, OOM kills rose {oom_kills_rose}, \
                 fail_on_memory {fail_on_memory}"
            );
        }
    }

    /// A memory death returned without its retry says so, with the stage
    /// and the limit.
    #[test]
    fn one_memory_death_names_the_stage_and_the_limit() {
        let building = death(Some(("program", "building the program")), ABORTED);
        assert_eq!(
            one_memory_death(&building, Some(8192)),
            "the compiler engine ran out of memory during the capture while building the \
             service's program, before any type was resolved, with a memory limit of 8192 MB, \
             so it was not retried at the same size"
        );
        let killed = death(
            Some(("program", "building the program")),
            Some(ProcessEnd::Signal(9)),
        );
        assert!(
            one_memory_death(&killed, Some(8192)).starts_with(
                "the compiler engine was killed by the system during the capture while building"
            ),
            "a kill is not the memory limit: {}",
            one_memory_death(&killed, Some(8192))
        );
        let silent = death(None, ABORTED);
        assert!(
            one_memory_death(&silent, None).ends_with(
                "before reporting any progress, with the default memory limit, so it was not \
                 retried at the same size"
            ),
            "{}",
            one_memory_death(&silent, None)
        );
    }

    /// End to end through a stand-in sidecar that aborts on every capture, as
    /// Node does when its heap is full: with the run stopping on a memory
    /// death the capture is asked once and fails with that one death; without
    /// it, it is asked twice, as before (carrick#2209). A live sidecar is left
    /// either way.
    #[cfg(unix)]
    #[test]
    fn a_capture_that_dies_of_memory_is_asked_once_when_the_run_stops_on_it() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let script = root.join("stand-in-sidecar.cjs");
        let attempts = root.join("attempts");
        std::fs::write(
            &script,
            format!(
                r#"
const fs = require('fs');
const write = (frame) => fs.writeSync(1, JSON.stringify(frame) + '\n');
require('readline').createInterface({{ input: process.stdin, terminal: false }}).on('line', (line) => {{
  const request = JSON.parse(line);
  const request_id = request.request_id;
  if (request.action === 'shutdown') process.exit(0);
  if (request.action === 'init') return write({{ request_id, status: 'ready' }});
  fs.appendFileSync({attempts:?}, 'capture\n');
  write({{ request_id, status: 'progress', phase: 'program', message: 'building the program the anchors are read in' }});
  fs.writeSync(2, 'FATAL ERROR: Reached heap limit Allocation failed - JavaScript heap out of memory\n');
  process.kill(process.pid, 'SIGABRT');
}});
"#
            ),
        )
        .unwrap();
        let sidecar = TypeSidecar::spawn(&script).unwrap();
        sidecar.start_init(&root, None);
        sidecar
            .wait_ready(std::time::Duration::from_secs(20))
            .expect("the stand-in answers init");
        let anchors = [CaptureAnchor::Literal {
            alias: "Only".to_string(),
            type_text: "string".to_string(),
            anchor_origin: AnchorOrigin::DeterministicInfer,
            source_file: None,
            printed_names: Vec::new(),
            raw_text_read: false,
            absent_body_tolerated: false,
            unread_cause: None,
        }];
        let asked = || {
            std::fs::read_to_string(&attempts)
                .unwrap_or_default()
                .lines()
                .count()
        };

        let failure = capture_in_a_fresh_process(
            &sidecar,
            &root,
            "fixture",
            &anchors,
            &HashMap::new(),
            None,
            true,
            None,
        )
        .expect_err("a capture whose process dies produces no stub");
        let CaptureFailure::SidecarDied { detail, deaths } = failure else {
            panic!("expected a death, got {failure:?}");
        };
        assert_eq!(asked(), 1, "no same-size retry after a memory death");
        assert_eq!(deaths.len(), 1);
        assert!(
            deaths[0].process_death().memory_death().is_some(),
            "{deaths:?}"
        );
        assert!(
            detail.contains("so it was not retried at the same size")
                && detail.contains("while building the service's program"),
            "{detail}"
        );
        assert!(
            sidecar.is_ready(),
            "a live sidecar is left for the rest of the scan"
        );

        std::fs::remove_file(&attempts).unwrap();
        let failure = capture_in_a_fresh_process(
            &sidecar,
            &root,
            "fixture",
            &anchors,
            &HashMap::new(),
            None,
            false,
            None,
        )
        .expect_err("a capture whose process dies twice produces no stub");
        let CaptureFailure::SidecarDied { detail, deaths } = failure else {
            panic!("expected the two deaths, got {failure:?}");
        };
        assert_eq!(asked(), 2, "unset, the capture is retried once, as before");
        assert_eq!(deaths.len(), 2);
        assert!(detail.starts_with(TWICE), "{detail}");
        assert!(
            sidecar.is_ready(),
            "a live sidecar is left for the rest of the scan"
        );
    }

    /// A stand-in sidecar that writes `action pid` to `log` for every request
    /// it gets. A `warm_capture` is answered after `warm_ms` (never, with
    /// `None`); a `capture_v2` is answered with a stub that names the process
    /// that wrote it.
    fn recording_stand_in(root: &Path, log: &Path, warm_ms: Option<u64>) -> PathBuf {
        let script = root.join("recording-stand-in.cjs");
        let warm = match warm_ms {
            Some(ms) => format!(
                "setTimeout(() => write({{ request_id, status: 'success', kept: 3 }}), {ms});"
            ),
            None => String::new(),
        };
        std::fs::write(
            &script,
            format!(
                r#"
const fs = require('fs');
const write = (frame) => fs.writeSync(1, JSON.stringify(frame) + '\n');
require('readline').createInterface({{ input: process.stdin, terminal: false }}).on('line', (line) => {{
  const request = JSON.parse(line);
  const request_id = request.request_id;
  if (request.action === 'shutdown') process.exit(0);
  fs.appendFileSync({log:?}, request.action + ' ' + process.pid + '\n');
  if (request.action === 'init') return write({{ request_id, status: 'ready' }});
  if (request.action === 'warm_capture') {{ {warm} return; }}
  if (request.action === 'capture_v2') {{
    return write({{ request_id, status: 'success', result: {{
      success: true, stub_dir: '/stub/' + process.pid, package_name: '@carrick/fixture',
      fidelity: {{ total_aliases: 1, by_serialization: {{}}, by_self_check: {{}}, by_anchor_origin: {{}}, usable_rate: 1 }},
      bare_checkout: false, ts_version: 'test' }} }});
  }}
  write({{ request_id, status: 'success', files: [] }});
}});
"#
            ),
        )
        .unwrap();
        script
    }

    fn logged(log: &Path) -> Vec<(String, String)> {
        std::fs::read_to_string(log)
            .unwrap_or_default()
            .lines()
            .filter_map(|line| line.split_once(' '))
            .map(|(action, pid)| (action.to_string(), pid.to_string()))
            .collect()
    }

    fn a_literal_anchor() -> [CaptureAnchor; 1] {
        [CaptureAnchor::Literal {
            alias: "Only".to_string(),
            type_text: "string".to_string(),
            anchor_origin: AnchorOrigin::DeterministicInfer,
            source_file: None,
            printed_names: Vec::new(),
            raw_text_read: false,
            absent_body_tolerated: false,
            unread_cause: None,
        }]
    }

    /// carrick#5422: the warm-up is asked while the sidecar stays free for
    /// the types stage, and the capture is then asked of the process that
    /// read the files, not of a fresh one; the stub's answer is the same in
    /// both orders.
    #[test]
    fn a_capture_is_asked_of_the_process_that_read_its_files_while_the_types_ran() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let log = root.join("requests.log");
        let script = recording_stand_in(&root, &log, Some(600));
        let anchors = a_literal_anchor();
        let ready = || {
            let sidecar = TypeSidecar::spawn(&script).unwrap();
            sidecar.start_init(&root, None);
            sidecar
                .wait_ready(std::time::Duration::from_secs(20))
                .unwrap();
            sidecar
        };

        // Serial, as before: a fresh process answers.
        let serial_sidecar = ready();
        let (serial, _) = capture_in_a_fresh_process(
            &serial_sidecar,
            &root,
            "fixture",
            &anchors,
            &HashMap::new(),
            None,
            false,
            None,
        )
        .expect("the capture answers");
        let serial_log = logged(&log);
        std::fs::remove_file(&log).unwrap();

        // Overlapped: the warm-up is sent and the sidecar answers meanwhile.
        let sidecar = ready();
        let started = std::time::Instant::now();
        let warmup = sidecar
            .start_capture_warmup(
                root.to_str().unwrap(),
                None,
                vec!["a.ts".to_string()],
                Box::new(()),
            )
            .unwrap()
            .expect("a second process is started");
        assert!(
            started.elapsed() < std::time::Duration::from_millis(500),
            "starting the warm-up does not wait for it ({:?})",
            started.elapsed()
        );
        sidecar
            .program_files()
            .expect("the first process answers while the warm-up runs");
        assert!(
            started.elapsed() < std::time::Duration::from_millis(600),
            "the warm-up (600 ms) was still running when the first process answered"
        );
        let (warmed, _) = capture_in_a_fresh_process(
            &sidecar,
            &root,
            "fixture",
            &anchors,
            &HashMap::new(),
            None,
            false,
            Some(warmup),
        )
        .expect("the capture answers");
        let lines = logged(&log);

        let warm_pid = &lines
            .iter()
            .find(|(action, _)| action == "warm_capture")
            .expect("the warm-up was asked")
            .1;
        let capture_pid = &lines
            .iter()
            .find(|(action, _)| action == "capture_v2")
            .expect("a capture was asked")
            .1;
        assert_eq!(
            capture_pid, warm_pid,
            "the capture went to the process that read the files"
        );
        let inits: Vec<&String> = lines
            .iter()
            .filter(|(action, _)| action == "init")
            .map(|(_, pid)| pid)
            .collect();
        assert_eq!(
            inits.len(),
            3,
            "the sidecar, the warm-up's process, and the sidecar's replacement: {lines:?}"
        );
        assert!(
            sidecar.is_ready(),
            "a live sidecar is left for the rest of the scan"
        );
        // The stub resolves only in the process that captured it: the
        // definitions asked next reach that process (a request to any other
        // reads the stub with nothing installed, and package types turn `any`).
        sidecar
            .resolve_definitions(
                &warmed.stub_dir,
                &[crate::services::type_sidecar::DefinitionAlias {
                    alias: "Only".to_string(),
                    protocol: ProbeProtocol::Http,
                    type_kind: crate::cloud_storage::ManifestTypeKind::Response,
                    side: ManifestRole::Producer,
                    procedure: false,
                    graphql_root: None,
                }],
                None,
            )
            .expect("the definitions answer");
        let definitions_pid = &logged(&log)
            .into_iter()
            .find(|(action, _)| action == "resolve_definitions")
            .expect("the definitions were asked")
            .1;
        assert_eq!(
            definitions_pid, capture_pid,
            "the definitions went to the process that captured the stub"
        );
        // Serial asked a fresh process, with no warm-up at all.
        assert!(
            !serial_log
                .iter()
                .any(|(action, _)| action == "warm_capture")
        );

        assert_eq!(warmed.package_name, serial.package_name);
        assert_eq!(warmed.ts_version, serial.ts_version);
        assert_eq!(warmed.success, serial.success);
        assert_eq!(warmed.fidelity.total_aliases, serial.fidelity.total_aliases);
        assert_eq!(warmed.emitted_files, serial.emitted_files);
    }

    /// carrick#5422: a warm-up process that never answers is dropped, and the
    /// capture is asked of the fresh process, as it was without one.
    #[test]
    fn a_warm_up_that_never_answers_leaves_the_capture_to_a_fresh_process() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let log = root.join("requests.log");
        let script = recording_stand_in(&root, &log, None);
        let sidecar = TypeSidecar::spawn(&script)
            .unwrap()
            .with_operation_timeout(std::time::Duration::from_secs(1));
        sidecar.start_init(&root, None);
        sidecar
            .wait_ready(std::time::Duration::from_secs(20))
            .unwrap();
        let warmup = sidecar
            .start_capture_warmup(
                root.to_str().unwrap(),
                None,
                vec!["a.ts".to_string()],
                Box::new(()),
            )
            .unwrap()
            .expect("a second process is started");
        capture_in_a_fresh_process(
            &sidecar,
            &root,
            "fixture",
            &a_literal_anchor(),
            &HashMap::new(),
            None,
            false,
            Some(warmup),
        )
        .expect("the capture answers");
        let lines = logged(&log);
        let warm_pid = &lines
            .iter()
            .find(|(action, _)| action == "warm_capture")
            .unwrap()
            .1;
        let capture_pid = &lines
            .iter()
            .find(|(action, _)| action == "capture_v2")
            .unwrap()
            .1;
        assert_ne!(capture_pid, warm_pid, "the silent process was not asked");
    }

    /// Acceptance is fail-closed: adopt only a clean backfill self-check with
    /// no sibling degradation; any miss keeps the demoted artifact.
    #[test]
    fn backfill_accepted_rules() {
        let backfilled: HashSet<String> = ["A".to_string()].into();
        let first = vec![
            record("A", "symbol", "decayed_internal", Some("emit skipped")),
            record("B", "symbol", "ok", None),
        ];

        // Clean re-run: backfilled alias ok, sibling unchanged.
        let clean = vec![
            record("A", "literal", "ok", None),
            record("B", "symbol", "ok", None),
        ];
        assert!(backfill_accepted(&backfilled, &first, &clean));

        // Backfilled alias still demoted (e.g. its text dangled) -> reject.
        let still_demoted = vec![
            record("A", "literal", "decayed_internal", Some("dangling")),
            record("B", "symbol", "ok", None),
        ];
        assert!(!backfill_accepted(&backfilled, &first, &still_demoted));

        // Backfilled alias merely allowlisted (not a clean ok) -> reject.
        let allowlisted = vec![
            record("A", "literal", "allowlisted_external", None),
            record("B", "symbol", "ok", None),
        ];
        assert!(!backfill_accepted(&backfilled, &first, &allowlisted));

        // Backfilled alias resolves but carries a top type -> reject.
        let mut top_typed = vec![
            record("A", "literal", "ok", None),
            record("B", "symbol", "ok", None),
        ];
        top_typed[0].top_type_at_self_check = true;
        assert!(!backfill_accepted(&backfilled, &first, &top_typed));

        // Backfilled alias carries a DEEP any/unknown -> reject.
        let mut deep = vec![
            record("A", "literal", "ok", None),
            record("B", "symbol", "ok", None),
        ];
        deep[0].any_provenance = vec![crate::services::type_sidecar::TypeProvenance {
            path: "meta".to_string(),
            kind: "any".to_string(),
            reason: "declared".to_string(),
            detail: None,
        }];
        assert!(!backfill_accepted(&backfilled, &first, &deep));

        // A previously-usable sibling degrades in the re-run -> reject.
        let sibling_degraded = vec![
            record("A", "literal", "ok", None),
            record("B", "symbol", "decayed_internal", None),
        ];
        assert!(!backfill_accepted(&backfilled, &first, &sibling_degraded));

        // A sibling newly gains a root top type while staying "usable" -> reject
        // (Copilot review on #426: still contradicts "no sibling degraded").
        let mut sibling_top_typed = vec![
            record("A", "literal", "ok", None),
            record("B", "symbol", "ok", None),
        ];
        sibling_top_typed[1].top_type_at_self_check = true;
        assert!(!backfill_accepted(&backfilled, &first, &sibling_top_typed));

        // A sibling record vanishes from the re-run -> reject.
        let sibling_missing = vec![record("A", "literal", "ok", None)];
        assert!(!backfill_accepted(&backfilled, &first, &sibling_missing));

        // The backfilled record vanishes from the re-run -> reject.
        let backfilled_missing = vec![record("B", "symbol", "ok", None)];
        assert!(!backfill_accepted(&backfilled, &first, &backfilled_missing));
    }

    /// Text sourcing mirrors the enrich join (explicit bundle text wins over
    /// inference) and rejects everything the scanner cannot stand behind:
    /// any/unknown at any position, and declaration-shaped bundle fallbacks
    /// that are not type expressions.
    /// carrick#1967: the source reads a body untyped and casts it to an array
    /// later, `const data: unknown = await response.json()` then
    /// `data as Order[]`. The model names `Order`; the inference follows the
    /// call to the body read and answers `unknown`, naming the transport's
    /// response object as its symbol. That symbol says nothing of the body, so
    /// nothing witnessed `Order` or how many of them there are, and the symbol
    /// anchor is withheld exactly as it is for an answer that names no symbol.
    #[test]
    fn derive_anchors_drops_symbol_anchor_when_the_body_was_read_untyped() {
        for top in ["unknown", "any"] {
            let explicit = vec![order_explicit("Endpoint_orders_Response")];
            let infer = vec![response_body_infer("Endpoint_orders_Response")];
            let answers = vec![inferred(
                "Endpoint_orders_Response",
                top,
                Some("Response"),
                None,
            )];
            let anchors = derive_capture_anchors(&explicit, &infer, &[], &answers, &[], "/repo");
            assert_eq!(anchors.len(), 1, "{top}: got {anchors:?}");
            assert!(
                matches!(&anchors[0], CaptureAnchor::Infer { alias, .. } if alias == "Endpoint_orders_Response"),
                "{top}: an untyped body read must leave the alias to its infer anchor, got {:?}",
                anchors[0]
            );
        }
    }

    /// The other side of that rule: a sighting keeps the anchor.
    #[test]
    fn derive_anchors_keeps_symbol_anchor_where_something_witnessed_it() {
        let alias = "Endpoint_orders_Response";
        let kept = |explicit: Vec<SymbolRequest>,
                    answers: Vec<crate::services::type_sidecar::InferredType>| {
            let anchors = derive_capture_anchors(
                &explicit,
                &[response_body_infer(alias)],
                &[],
                &answers,
                &[],
                "/repo",
            );
            matches!(&anchors[0], CaptureAnchor::Symbol { symbol_name, .. } if symbol_name == "Order")
        };
        // The answer names the anchor's own symbol: `type Order = any`.
        assert!(kept(
            vec![order_explicit(alias)],
            vec![inferred(alias, "any", Some("Order"), None)]
        ));
        // The caller knows the depth (a schema's list marker).
        assert!(kept(
            vec![SymbolRequest {
                array_depth: Some(1),
                ..order_explicit(alias)
            }],
            vec![inferred(alias, "unknown", Some("Response"), None)]
        ));
        // A second answer for the alias saw a shape.
        assert!(kept(
            vec![order_explicit(alias)],
            vec![
                inferred(alias, "unknown", Some("Response"), None),
                inferred(alias, "{ id: string; }", None, None),
            ]
        ));
        // No inference ran for the alias: nothing looked, so nothing is blind.
        assert!(kept(vec![order_explicit(alias)], Vec::new()));
    }

    /// carrick#1967: a backfill re-anchors a demoted alias with the scanner's
    /// own text for it, and the explicit bundle's text IS the model symbol's
    /// expansion. Where the symbol anchor is withheld because nothing
    /// witnessed the symbol, offering that text publishes the same guess one
    /// step later: one `Order` where the source reads a list of them.
    #[test]
    fn derive_backfill_texts_offers_no_symbol_text_nothing_witnessed() {
        let entry = |alias: &str| ManifestEntry {
            alias: alias.to_string(),
            original_name: "Order".to_string(),
            source_file: types_file(),
            type_string: "{ id: string; total: number; }".to_string(),
            is_explicit: true,
            home: None,
        };
        let manifest = vec![
            entry("Untyped"),
            entry("Blind"),
            entry("Named"),
            entry("Listed"),
            entry("Unasked"),
        ];
        let answers = vec![
            // The body read untyped: the transport's response object beside a bare top type.
            inferred("Untyped", "unknown", Some("Response"), None),
            // The answer that was blind before this rule: no symbol at all.
            inferred("Blind", "any", None, None),
            inferred("Named", "any", Some("Order"), None),
            inferred("Listed", "unknown", Some("Response"), None),
        ];
        let requests = vec![
            order_explicit("Untyped"),
            order_explicit("Blind"),
            order_explicit("Named"),
            SymbolRequest {
                array_depth: Some(1),
                ..order_explicit("Listed")
            },
            order_explicit("Unasked"),
        ];
        let texts = derive_backfill_texts(&manifest, &answers, &requests);
        let mut offered: Vec<&str> = texts.keys().map(String::as_str).collect();
        offered.sort_unstable();
        assert_eq!(offered, ["Listed", "Named", "Unasked"]);

        // And nothing is re-anchored for an alias with no text: the capture
        // is sent no text for it, and its demoted anchor stays the honest
        // unknown it was.
        assert!(!texts.contains_key("Untyped"));
    }

    #[test]
    fn derive_backfill_texts_precedence_and_filters() {
        let manifest_entry = |alias: &str, text: &str| ManifestEntry {
            alias: alias.to_string(),
            original_name: "T".to_string(),
            source_file: types_file(),
            type_string: text.to_string(),
            is_explicit: true,
            home: None,
        };
        let inferred_type = |alias: &str, text: &str| crate::services::type_sidecar::InferredType {
            body_member: None,
            alias: alias.to_string(),
            type_string: text.to_string(),
            is_explicit: false,
            source_location: crate::services::type_sidecar::SourceLocation {
                file_path: "src/routes.ts".to_string(),
                start_line: 4,
                end_line: 4,
                start_column: None,
                end_column: None,
            },
            infer_kind: InferKind::ResponseBody,
            primary_type_symbol: None,
            array_depth: None,
            type_home: None,
            declaring_package: None,
            member_return_type: None,
            any_provenance: Vec::new(),
            unwidened_type_string: None,
            unwidened_out_of_budget: false,
            stated_body: None,
            printed_names: Vec::new(),
            raw_text_read: false,
            place_member_read: false,
            absent_body_tolerated: false,
            response_modes: None,
            model_symbol_relation: None,
            machinery: false,
            anchor_machinery: false,
            read_spans: Vec::new(),
        };

        let explicit = vec![
            manifest_entry("A", "{ id: string; read: boolean; }"),
            manifest_entry("B", "interface Notification { id: string; }"), // declaration text
            manifest_entry("C", "{ metadata: any }"),                      // poisoned
        ];
        let inferred = vec![
            inferred_type("A", "{ id: string }"), // loses to the explicit text
            inferred_type("B", "{ id: string; }"),
            inferred_type("C", "unknown"),
            inferred_type("D", "{ ok: boolean; }"),
        ];

        let texts = derive_backfill_texts(&explicit, &inferred, &[]);
        assert_eq!(
            texts.get("A").map(String::as_str),
            Some("{ id: string; read: boolean; }"),
            "explicit bundle text wins"
        );
        assert_eq!(
            texts.get("B").map(String::as_str),
            Some("{ id: string; }"),
            "declaration-shaped explicit text is rejected; inference fills in"
        );
        assert!(!texts.contains_key("C"), "poisoned texts never backfill");
        assert_eq!(texts.get("D").map(String::as_str), Some("{ ok: boolean; }"));
    }

    /// carrick#1967: the sidecar reports an array level whether or not the
    /// element has a symbol, and the level can describe a value other than
    /// the one the text prints (a call's result beside a decayed read). Where
    /// the depth join copied nothing onto the request, a depth with no element
    /// named is no sighting of the model symbol: a read that decayed to a bare
    /// top type still withholds the symbol anchor, as it did before.
    #[test]
    fn an_unnamed_depth_beside_a_decayed_read_is_no_sighting() {
        let alias = "Endpoint_orders_Request";
        let mut read = inferred(alias, "unknown", None, Some(1));
        read.infer_kind = InferKind::RequestBody;
        let anchors = derive_capture_anchors(
            &[order_explicit(alias)],
            &[response_body_infer(alias)],
            &[],
            &[read],
            &[],
            "/repo",
        );
        assert!(
            !anchors
                .iter()
                .any(|anchor| matches!(anchor, CaptureAnchor::Symbol { .. })),
            "{anchors:?}"
        );
    }

    // ---- build_check_pairs ------------------------------------------------

    /// The `(producer alias, identity)` of each pair a `web` call
    /// `method path` builds against `api`'s routes, each route with a
    /// producer entry at its own site.
    fn http_pairs(routes: &[(&str, &str)], method: &str, path: &str) -> Vec<(String, String)> {
        let producers = routes
            .iter()
            .enumerate()
            .map(|(index, (route_method, route_path))| {
                entry(
                    OperationKey::http(route_method, *route_path),
                    ManifestRole::Producer,
                    ManifestTypeKind::Response,
                    &format!("P{index}"),
                    "src/routes.ts",
                    index as u32 + 1,
                    ManifestTypeState::Explicit,
                )
            })
            .collect();
        let consumer = entry(
            OperationKey::http(method, path),
            ManifestRole::Consumer,
            ManifestTypeKind::Response,
            "C",
            "src/client.ts",
            12,
            ManifestTypeState::Explicit,
        );
        build_check_pairs(&[
            repo("api", None, producers, Some(fake_artifact())),
            repo("web", None, vec![consumer], Some(fake_artifact())),
        ])
        .into_iter()
        .map(|pair| (pair.producer_alias, pair.identity))
        .collect()
    }

    /// carrick#3496 slice 3: the check pairs a call with the route the
    /// pairing pool says it reaches, so a route registered for every method
    /// serves a `POST` call (cloud#962), and the verdict lands on the edge
    /// the analyzer draws to it (`http|ALL|/graphql`).
    #[test]
    fn build_pairs_an_all_route_pairs_a_post_call_and_its_verdict_joins_the_edge() {
        let pairs = build_check_pairs(&[
            repo(
                "api",
                None,
                vec![entry(
                    OperationKey::http("ALL", "/graphql"),
                    ManifestRole::Producer,
                    ManifestTypeKind::Response,
                    "P_graphql",
                    "src/server.ts",
                    4,
                    ManifestTypeState::Explicit,
                )],
                Some(fake_artifact()),
            ),
            repo(
                "web",
                None,
                vec![entry(
                    OperationKey::http("POST", "/graphql"),
                    ManifestRole::Consumer,
                    ManifestTypeKind::Response,
                    "C_graphql",
                    "src/client.ts",
                    12,
                    ManifestTypeState::Explicit,
                )],
                Some(fake_artifact()),
            ),
        ]);
        assert_eq!(pairs.len(), 1, "the ALL route serves the POST call");
        assert_eq!(pairs[0].producer_alias, "P_graphql");
        assert_eq!(pairs[0].pseudo_method, "ALL");

        let outcome = outcome_for(
            &pairs[0],
            VerdictBucket::Compatible,
            None,
            None,
            true,
            None,
            Vec::new(),
        );
        let key = OperationKey::http("ALL", "/graphql").canonical();
        let mut edges = vec![crate::analyzer::CrossRepoMatch {
            producer_repo: "api".to_string(),
            producer_key: key.clone(),
            consumer_repo: "web".to_string(),
            consumer_key: key,
            consumer_location: Some("src/client.ts:12".to_string()),
            match_score: 1.0,
            type_compatible: None,
            type_verdict: None,
            mismatch_reason: None,
            producer_provenance: Default::default(),
            relationship: carrick_match::MatchRelationship::ProducerConsumer,
        }];
        crate::analyzer::apply_pair_outcomes(&[outcome], &mut edges);
        assert_eq!(edges[0].type_compatible, Some(true));
    }

    /// Routes the pairing pool says a call reaches are paired: a prefixed
    /// catch-all over a placeholder tail (a literal tail is not compared,
    /// carrick#4186), an optional placeholder the call leaves out, and a
    /// placeholder spelled `<id>` (carrick#3496 slice 3).
    #[test]
    fn build_pairs_pair_the_routes_the_pool_reaches() {
        for (route, call) in [
            ("/api/*", "/api/:userId"),
            ("/users/:id?", "/users"),
            ("/orders/<id>", "/orders/9"),
        ] {
            assert_eq!(
                http_pairs(&[("GET", route)], "GET", call),
                vec![("P0".to_string(), route.to_string())],
                "{route} serves {call}"
            );
        }
    }

    /// carrick#5658: a call keyed with a literal host that ANOTHER repo's
    /// carrick.json declares internal pairs by its path (carrick#3441 D2/D3),
    /// as the analyzer's join pairs it. The entry keeps its host. An
    /// undeclared host stays a third party and builds no pair.
    #[test]
    fn build_pairs_a_host_another_repo_declares_internal_pairs_by_its_path() {
        let pairs_for = |call_path: &str| {
            let mut api = repo(
                "api",
                None,
                vec![entry(
                    OperationKey::http("POST", "/oauth/register"),
                    ManifestRole::Producer,
                    ManifestTypeKind::Response,
                    "P_register",
                    "src/register.ts",
                    4,
                    ManifestTypeState::Explicit,
                )],
                Some(fake_artifact()),
            );
            api.config_json =
                Some(r#"{"internalDomains":["https://app.ledger.example"]}"#.to_string());
            build_check_pairs(&[
                api,
                repo(
                    "cli",
                    None,
                    vec![entry(
                        OperationKey::http("POST", call_path),
                        ManifestRole::Consumer,
                        ManifestTypeKind::Response,
                        "C_register",
                        "src/oauth.ts",
                        129,
                        ManifestTypeState::Explicit,
                    )],
                    Some(fake_artifact()),
                ),
            ])
            .into_iter()
            .map(|pair| (pair.producer_alias, pair.consumer_alias, pair.identity))
            .collect::<Vec<_>>()
        };
        assert_eq!(
            pairs_for("https://app.ledger.example/oauth/register"),
            vec![(
                "P_register".to_string(),
                "C_register".to_string(),
                "/oauth/register".to_string()
            )],
            "a declared-internal host pairs by its path"
        );
        assert!(
            pairs_for("https://api.mailer.example/oauth/register").is_empty(),
            "an undeclared host is a third party"
        );
    }

    /// Routes the pairing pool says a call does not reach, or reaches
    /// without corroborating a literal, build no pair: a param-only route,
    /// another case, a literal hole inside a segment, a trailing slash the
    /// call does not write (carrick#3496 slice 3).
    #[test]
    fn build_pairs_skip_the_routes_the_pool_does_not_pair() {
        for (route, call) in [
            ("/:slug", "/about"),
            ("/Users/Me", "/users/me"),
            ("/v${n}/users", "/v2/users"),
            ("/api/users/", "/api/users"),
        ] {
            assert_eq!(
                http_pairs(&[("GET", route)], "GET", call),
                Vec::<(String, String)>::new(),
                "{route} is not paired with {call}"
            );
        }
    }

    /// The call's placeholder stands where the most literal route states a
    /// literal (carrick#2004): that route wins the call, and is not
    /// compared. The all-placeholder route it outranks is not compared
    /// either: the call does not reach it.
    #[test]
    fn build_pairs_a_flagged_literal_route_outranks_an_all_param_route() {
        assert_eq!(
            http_pairs(&[("GET", "/a/b"), ("GET", "/:p/:q")], "GET", "/a/:x"),
            Vec::<(String, String)>::new()
        );
    }

    /// R10 (carrick#3496): the check ranks the routes the analyzer ranks,
    /// so a specific route with no producer entry wins the call over a
    /// vaguer route that has one, and nothing is compared: the call never
    /// reaches the vaguer route.
    #[test]
    fn build_pairs_rank_every_route_not_only_the_typed_ones() {
        let mut api = repo(
            "api",
            None,
            vec![entry(
                OperationKey::http("GET", "/users/:id"),
                ManifestRole::Producer,
                ManifestTypeKind::Response,
                "P_param",
                "src/routes.ts",
                9,
                ManifestTypeState::Explicit,
            )],
            Some(fake_artifact()),
        );
        let mut graph = crate::mount_graph::MountGraph::new();
        graph
            .endpoints
            .push(route_at("GET", "/users/me", "src/routes.ts:5", None));
        graph
            .endpoints
            .push(route_at("GET", "/users/:id", "src/routes.ts:9", None));
        api.mount_graph = Some(graph);
        let web = repo(
            "web",
            None,
            vec![entry(
                OperationKey::http("GET", "/users/me"),
                ManifestRole::Consumer,
                ManifestTypeKind::Response,
                "C_me",
                "src/client.ts",
                12,
                ManifestTypeState::Explicit,
            )],
            Some(fake_artifact()),
        );
        let pairs = build_check_pairs(&[api, web]);
        assert!(
            pairs.is_empty(),
            "{:?}",
            pairs
                .iter()
                .map(|pair| &pair.producer_alias)
                .collect::<Vec<_>>()
        );
    }

    /// HTTP keeps only the most specific producer for a consumer, and the
    /// consumer's own service is ranked with the rest (carrick#1945): a
    /// sibling's literal route beats the caller's own parameterized one, and
    /// the caller's own literal route beats a sibling's parameterized one, in
    /// which case the pair names one service twice.
    #[test]
    fn build_pairs_http_specificity_ranks_the_consumers_own_routes() {
        let surfaced = |name: &str, entries: Vec<TypeManifestEntry>| {
            repo(name, None, entries, Some(fake_artifact()))
        };
        let producer = |path: &str, alias: &str, line: u32| {
            entry(
                OperationKey::http("GET", path),
                ManifestRole::Producer,
                ManifestTypeKind::Response,
                alias,
                "src/routes.ts",
                line,
                ManifestTypeState::Explicit,
            )
        };
        let consumer = entry(
            OperationKey::http("GET", "/users/me"),
            ManifestRole::Consumer,
            ManifestTypeKind::Response,
            "C_me",
            "src/client.ts",
            12,
            ManifestTypeState::Explicit,
        );

        // The sibling states the literal route; the caller's own is a param.
        let pairs = build_check_pairs(&[
            surfaced("api", vec![producer("/users/me", "P_api_literal", 9)]),
            surfaced(
                "web",
                vec![producer("/users/:id", "P_web_param", 3), consumer.clone()],
            ),
        ]);
        assert_eq!(pairs.len(), 1, "one pair: the most specific producer wins");
        let pair = &pairs[0];
        assert_eq!(pair.producer_alias, "P_api_literal");
        assert_eq!(pair.producer_service, "api");
        assert_eq!(pair.consumer_alias, "C_me");
        assert_eq!(pair.consumer_service, "web");
        assert_eq!(pair.pseudo_method, "GET");
        assert_eq!(pair.identity, "/users/me");
        assert_eq!(pair.consumer_file, "src/client.ts");
        assert_eq!(pair.consumer_line, 12);
        assert!(pair.pre_verdict.is_none());
        assert_eq!(pair.spec.protocol, ProbeProtocol::Http);
        assert_eq!(pair.spec.topic, None);
        assert_eq!(pair.spec.type_kind, ProbeTypeKind::Response);

        // The caller's own route is the literal one: the pair is same-service.
        let pairs = build_check_pairs(&[
            surfaced("api", vec![producer("/users/:id", "P_api_param", 3)]),
            surfaced(
                "web",
                vec![producer("/users/me", "P_web_literal", 9), consumer.clone()],
            ),
        ]);
        assert_eq!(pairs.len(), 1, "one pair: the most specific producer wins");
        let pair = &pairs[0];
        assert_eq!(pair.producer_alias, "P_web_literal");
        assert_eq!(pair.producer_service, "web");
        assert_eq!(pair.consumer_service, "web");
        assert_eq!(pair.spec.producer.service_name, "web");
        assert_eq!(pair.spec.consumer.service_name, "web");
        assert!(pair.pre_verdict.is_none());

        // A one-service project: its call to its own route is paired.
        let pairs = build_check_pairs(&[surfaced(
            "web",
            vec![producer("/users/:id", "P_web_param", 3), consumer],
        )]);
        assert_eq!(pairs.len(), 1);
        assert_eq!(pairs[0].producer_alias, "P_web_param");
        assert_eq!(pairs[0].consumer_alias, "C_me");
    }

    /// carrick#1945: only a same-service `incompatible` is held back. Its
    /// half reads unverifiable with the one sentence; a same-service
    /// `compatible` and `unverifiable`, and a mismatch between two services,
    /// are exactly as the check left them.
    #[test]
    fn a_same_service_mismatch_is_published_as_not_reported_and_nothing_else_moves() {
        let outcome = |producer: &str, consumer: &str, bucket: VerdictBucket| PairCheckOutcome {
            pair_key: format!("{producer}~{consumer}~{bucket:?}"),
            pseudo_method: "GET".to_string(),
            identity: "/api/items".to_string(),
            consumer_file: "components/list.tsx".to_string(),
            consumer_line: 12,
            type_kind: ManifestTypeKind::Response,
            bucket,
            gate: (bucket == VerdictBucket::Unverifiable).then(|| "consumer:unknown".to_string()),
            diagnostic: (bucket != VerdictBucket::Compatible)
                .then(|| "the check's text".to_string()),
            producer_alias: "P".to_string(),
            consumer_alias: "C".to_string(),
            producer_service: producer.to_string(),
            consumer_service: consumer.to_string(),
            resolved: bucket != VerdictBucket::Unverifiable,
            unresolved_reason: (bucket == VerdictBucket::Unverifiable)
                .then(|| "the consumer type is 'unknown'".to_string()),
            notes: vec!["a note".to_string()],
            consumer_reads: if bucket == VerdictBucket::Incompatible {
                vec![14]
            } else {
                Vec::new()
            },
            spec_hash: String::new(),
            judged: true,
            producer_surface_hash: None,
            consumer_surface_hash: None,
            left_to_consumer: false,
            decided_by_pr_diff: false,
            judgement: None,
        };
        let before = vec![
            outcome("app", "app", VerdictBucket::Incompatible),
            outcome("app", "app", VerdictBucket::Compatible),
            outcome("app", "app", VerdictBucket::Unverifiable),
            outcome("api", "web", VerdictBucket::Incompatible),
        ];
        let mut after = before.clone();
        hold_back_same_service_mismatches(&mut after, &HashSet::new());

        let held = &after[0];
        assert_eq!(held.bucket, VerdictBucket::Unverifiable);
        assert_eq!(held.gate.as_deref(), Some("same_service"));
        assert_eq!(
            held.unresolved_reason.as_deref(),
            Some(SAME_SERVICE_MISMATCH_NOT_REPORTED)
        );
        assert!(!held.resolved);
        // What the check found stays on the outcome (carrick#2053), for the
        // run log. Its notes and the consumer lines do not ride a held-back
        // half, as before.
        assert_eq!(held.diagnostic.as_deref(), Some("the check's text"));
        assert!(held.notes.is_empty() && held.consumer_reads.is_empty());
        assert_eq!(
            format!("{:?}", &after[1..]),
            format!("{:?}", &before[1..]),
            "nothing else moves"
        );

        // Stored, the half reads unverifiable with the sentence, and the
        // edge carries no mismatch.
        let directions = crate::analyzer::PairDirections::from_outcomes(&after[..1]);
        let edge = crate::analyzer::CrossRepoMatch {
            producer_repo: "app".to_string(),
            producer_key: "http|GET|/api/items".to_string(),
            consumer_repo: "app".to_string(),
            consumer_key: "http|GET|/api/items".to_string(),
            consumer_location: Some("components/list.tsx:12".to_string()),
            match_score: 1.0,
            type_compatible: None,
            type_verdict: None,
            mismatch_reason: None,
            producer_provenance: Default::default(),
            relationship: carrick_match::MatchRelationship::ProducerConsumer,
        };
        let response = directions
            .for_edge(&edge)
            .response
            .expect("the half is stored");
        assert_eq!(
            response.verdict,
            crate::operation::TypeVerdict::Unverifiable
        );
        assert_eq!(response.reason, None);
        assert_eq!(
            response.unresolved_reason.as_deref(),
            Some(SAME_SERVICE_MISMATCH_NOT_REPORTED)
        );
        assert!(
            response.notes.is_empty(),
            "a note reaches agents; the finding is for the run log"
        );
        let mut edges = vec![edge];
        crate::analyzer::apply_pair_outcomes(&after[..1], &mut edges);
        assert_eq!(edges[0].type_compatible, None);
        assert_eq!(edges[0].mismatch_reason, None);
    }

    /// A same-service outcome built from the retype helper's pair, which
    /// pairs two services: the producer is moved onto the consumer's service.
    fn same_service_outcome(
        bucket: VerdictBucket,
        diagnostic: Option<&str>,
        notes: Vec<String>,
    ) -> PairCheckOutcome {
        let pair = retype_pair(ManifestTypeKind::Response, Some("{ y: number; }"));
        let mut outcome = outcome_for(
            &pair,
            bucket,
            None,
            diagnostic.map(str::to_string),
            bucket != VerdictBucket::Unverifiable,
            None,
            notes,
        );
        outcome.producer_service = outcome.consumer_service.clone();
        outcome
    }

    /// The half the blob stores for one outcome, as the stored row reads it.
    fn stored_response_half(outcome: &PairCheckOutcome) -> crate::cloud_storage::DirectionVerdict {
        let directions =
            crate::analyzer::PairDirections::from_outcomes(std::slice::from_ref(outcome));
        let key = format!("http|{}|{}", outcome.pseudo_method, outcome.identity);
        let edge = crate::analyzer::CrossRepoMatch {
            producer_repo: outcome.producer_service.clone(),
            producer_key: key.clone(),
            consumer_repo: outcome.consumer_service.clone(),
            consumer_key: key,
            consumer_location: Some(format!(
                "{}:{}",
                outcome.consumer_file, outcome.consumer_line
            )),
            match_score: 1.0,
            type_compatible: None,
            type_verdict: None,
            mismatch_reason: None,
            producer_provenance: Default::default(),
            relationship: carrick_match::MatchRelationship::ProducerConsumer,
        };
        let half = directions
            .for_edge(&edge)
            .response
            .expect("the half is stored");
        crate::cloud_storage::direction_verdict(&half)
    }

    /// carrick#2053: a same-service mismatch the check found is held back,
    /// and what it found stays on the outcome for the run log. What a reader
    /// of the index sees is exactly what it was: the half is unverifiable
    /// with the sentence as its reason, and carries no `reason` (a reason is
    /// read as a mismatch) and no note (a note reaches agents).
    #[test]
    fn a_held_back_mismatch_keeps_what_the_check_found_off_the_stored_half() {
        let mut outcomes = vec![same_service_outcome(
            VerdictBucket::Incompatible,
            Some("Property 'y' is missing in type '{ x: string; }'."),
            vec!["a note the check made".to_string()],
        )];
        hold_back_same_service_mismatches(&mut outcomes, &HashSet::new());

        assert_eq!(
            outcomes[0].diagnostic.as_deref(),
            Some("Property 'y' is missing in type '{ x: string; }'.")
        );
        assert_eq!(
            stored_response_half(&outcomes[0]),
            crate::cloud_storage::DirectionVerdict {
                verdict: crate::operation::TypeVerdict::Unverifiable,
                reason: None,
                resolved: false,
                unresolved_reason: Some(SAME_SERVICE_MISMATCH_NOT_REPORTED.to_string()),
                notes: Vec::new(),
                producer_wider: false,
                model: None,
            }
        );
    }

    /// carrick#2053: a mismatch the retype found names the consumer's own
    /// reads, and those lines stay in the outcome's text for the run log. The
    /// consumer lines are cleared as such, since a non-empty list is read as
    /// the places of a finding, which a held-back half is not.
    #[test]
    fn a_held_back_retype_mismatch_keeps_the_consumer_lines_in_its_text() {
        let mut outcome = same_service_outcome(VerdictBucket::Unverifiable, None, Vec::new());
        outcome.unresolved_reason = Some("the consumer type is 'unknown'".to_string());
        let item_id = outcome.pair_key.clone();
        apply_retype(
            &mut outcome,
            &RetypeOutcome {
                item_id,
                outcome: RetypeVerdict::Mismatch,
                diagnostics: vec![
                    crate::services::type_sidecar::RetypeDiagnostic {
                        line: 9,
                        code: 2339,
                        message: "Property 'x' does not exist on type '{ y: number; }'."
                            .to_string(),
                    },
                    crate::services::type_sidecar::RetypeDiagnostic {
                        line: 14,
                        code: 2339,
                        message: "Property 'z' does not exist on type '{ y: number; }'."
                            .to_string(),
                    },
                ],
                reason: None,
                run_failed: false,
            },
            STATED_FORM,
        );
        assert_eq!(outcome.consumer_reads, vec![9, 14]);
        let mut outcomes = vec![outcome];
        hold_back_same_service_mismatches(&mut outcomes, &HashSet::new());

        let held = &outcomes[0];
        assert_eq!(held.bucket, VerdictBucket::Unverifiable);
        assert!(held.consumer_reads.is_empty());
        assert_eq!(
            held.diagnostic.as_deref(),
            Some(
                "the consumer uses what the producer's response does not provide: \
                 src/client.ts:9: Property 'x' does not exist on type '{ y: number; }'.; \
                 src/client.ts:14: Property 'z' does not exist on type '{ y: number; }'."
            )
        );
        // The retype's note is cleared with the rest, as before.
        assert!(held.notes.is_empty());
        let stored = stored_response_half(held);
        assert_eq!(stored.verdict, crate::operation::TypeVerdict::Unverifiable);
        assert_eq!(stored.reason, None);
        assert!(stored.notes.is_empty());
    }

    /// carrick#2053: a mismatch that came back with no text has nothing to
    /// keep, so the outcome carries none rather than an empty string.
    #[test]
    fn a_held_back_mismatch_with_no_text_keeps_no_text() {
        for diagnostic in [None, Some("")] {
            let mut outcomes = vec![same_service_outcome(
                VerdictBucket::Incompatible,
                diagnostic,
                Vec::new(),
            )];
            hold_back_same_service_mismatches(&mut outcomes, &HashSet::new());
            assert_eq!(outcomes[0].bucket, VerdictBucket::Unverifiable);
            assert_eq!(outcomes[0].diagnostic, None, "{diagnostic:?}");
        }
    }

    /// carrick#2053: the CI log's line for a held-back pair says why it is
    /// held back, then what the check found. Another unverified pair's line is
    /// its reason alone, whatever its diagnostic holds.
    #[test]
    fn a_held_back_pair_is_logged_with_the_sentence_then_what_the_check_found() {
        let mut held = vec![same_service_outcome(
            VerdictBucket::Incompatible,
            Some("Property 'y' is missing"),
            Vec::new(),
        )];
        hold_back_same_service_mismatches(&mut held, &HashSet::new());
        assert_eq!(
            unresolved_pair_line(&held[0]).as_deref(),
            Some(
                "Types not verified: POST /p response (src/client.ts:8 in web against web): \
                 a mismatch between a call and a route of its own service, which Carrick does \
                 not report yet; what the check found: Property 'y' is missing"
            )
        );

        // A compiler's chain is one line in the log and verbatim on the outcome.
        let chain = "Type 'A' is not assignable to type 'B'.\n  Types of property 'id' are \
                     incompatible.\n    Type 'string' is not assignable to type 'number'.";
        let mut chained = vec![same_service_outcome(
            VerdictBucket::Incompatible,
            Some(chain),
            Vec::new(),
        )];
        hold_back_same_service_mismatches(&mut chained, &HashSet::new());
        let line = unresolved_pair_line(&chained[0]).expect("a line");
        assert!(!line.contains('\n'), "{line}");
        assert!(
            line.ends_with(
                "; what the check found: Type 'A' is not assignable to type 'B'. Types of \
                 property 'id' are incompatible. Type 'string' is not assignable to type 'number'."
            ),
            "{line}"
        );
        assert_eq!(chained[0].diagnostic.as_deref(), Some(chain));

        let mut nothing_found = vec![same_service_outcome(
            VerdictBucket::Incompatible,
            None,
            Vec::new(),
        )];
        hold_back_same_service_mismatches(&mut nothing_found, &HashSet::new());
        assert_eq!(
            unresolved_pair_line(&nothing_found[0]).as_deref(),
            Some(
                "Types not verified: POST /p response (src/client.ts:8 in web against web): \
                 a mismatch between a call and a route of its own service, which Carrick does \
                 not report yet"
            )
        );

        let mut other = same_service_outcome(
            VerdictBucket::GateCaughtBakedAny,
            Some("the check's text"),
            vec!["a note".to_string()],
        );
        other.gate = Some("capture:consumer:any".to_string());
        other.resolved = false;
        other.unresolved_reason = Some("the consumer type carries 'any' at '<1>'".to_string());
        assert_eq!(
            unresolved_pair_line(&other).as_deref(),
            Some(
                "Types not verified: POST /p response (src/client.ts:8 in web against web): \
                 the consumer type carries 'any' at '<1>'"
            )
        );
    }

    /// carrick#2004: a route that states a literal where the call has a
    /// placeholder is never paired, because which route the call reaches is
    /// unknown. A call path that is literal there keeps its pair, and a
    /// placeholder route at that position is still the call's route.
    #[test]
    fn a_call_placeholder_over_a_route_literal_makes_no_pair() {
        let producer = |method: &str, path: &str, alias: &str| {
            entry(
                OperationKey::http(method, path),
                ManifestRole::Producer,
                ManifestTypeKind::Request,
                alias,
                "pages/api/routes.ts",
                1,
                ManifestTypeState::Explicit,
            )
        };
        let consumer = |method: &str, path: &str, alias: &str| {
            entry(
                OperationKey::http(method, path),
                ManifestRole::Consumer,
                ManifestTypeKind::Request,
                alias,
                "components/form.tsx",
                9,
                ManifestTypeState::Explicit,
            )
        };
        let paired = |entries: Vec<TypeManifestEntry>| -> Vec<(String, String)> {
            build_check_pairs(&[repo("app", None, entries, Some(fake_artifact()))])
                .into_iter()
                .map(|pair| (pair.consumer_alias, pair.producer_alias))
                .collect()
        };
        let siblings = || {
            vec![
                producer("POST", "/api/orgs/:orgId/folders", "P_folders"),
                producer("POST", "/api/orgs/:orgId/documents", "P_documents"),
                producer("POST", "/api/orgs/:orgId/agreements", "P_agreements"),
            ]
        };

        // A placeholder last segment against three literal siblings: no pair.
        let mut entries = siblings();
        entries.push(consumer("POST", "/api/orgs/:id/:target", "C_target"));
        assert_eq!(paired(entries), vec![]);

        // The same call with its last segment literal keeps its one pair.
        let mut entries = siblings();
        entries.push(consumer("POST", "/api/orgs/:id/folders", "C_folders"));
        assert_eq!(
            paired(entries),
            vec![("C_folders".to_string(), "P_folders".to_string())]
        );

        // `:id` against a literal `move` alone: no pair.
        let move_only = vec![
            producer("PATCH", "/api/things/move", "P_move"),
            consumer("PATCH", "/api/things/:id", "C_thing"),
        ];
        assert_eq!(paired(move_only), vec![]);

        // With an `:id` route beside it, the `:id` route only.
        let both = vec![
            producer("PATCH", "/api/things/move", "P_move"),
            producer("PATCH", "/api/things/:thingId", "P_thing"),
            consumer("PATCH", "/api/things/:id", "C_thing"),
        ];
        assert_eq!(
            paired(both),
            vec![("C_thing".to_string(), "P_thing".to_string())]
        );
    }

    /// One HTTP row at `site` (`file:line`), as the index states an endpoint
    /// or a call, answering or sending `op = value` when given.
    fn dispatch_row(
        method: &str,
        path: &str,
        site: &str,
        value: Option<&str>,
    ) -> crate::analyzer::ApiEndpointDetails {
        crate::analyzer::ApiEndpointDetails {
            declared_at: None,
            procedure: None,
            view_module: false,
            owner: None,
            key: OperationKey::http(method, path),
            params: vec![],
            request_body: None,
            response_body: None,
            handler_name: None,
            request_type: None,
            response_type: None,
            file_path: PathBuf::from(site),
            repo_name: None,
            service_name: None,
            provenance: Default::default(),
            resolution_source: None,
            dispatch: value.map(|value| crate::dispatch::Dispatch {
                location: crate::dispatch::DispatchLocation::Body,
                field: "op".to_string(),
                value: value.to_string(),
            }),
            schema_binding: None,
            undeclared_selection: None,
            handler_span: None,
            handler_file: None,
            name_scope: None,
            library_semantics: Vec::new(),
            inference: None,
            claim: None,
        }
    }

    /// The pairs the check builds for one service whose `POST` route answers
    /// a different body for each value of `op` (carrick#2059). The case
    /// `confirm` has a site of its own; `cancel` and `refund` share the
    /// route's site, so one producer entry stands for both. Its calls send
    /// `confirm`, `refund`, a value no case answers (`archive`), and nothing.
    /// A plain `GET` beside it is called with a body that happens to carry
    /// `op` too.
    fn pairs_for_a_dispatching_route() -> Vec<BuiltPair> {
        const ROUTE: &str = "/api/orders/:orderId";
        const HANDLER: &str = "app/api/orders/[orderId]/route.ts";
        const CLIENT: &str = "components/OrderActions.tsx";
        let manifest_entry = |method: &str, role, alias: &str, file: &str, line| {
            entry(
                OperationKey::http(method, ROUTE),
                role,
                ManifestTypeKind::Response,
                alias,
                file,
                line,
                ManifestTypeState::Explicit,
            )
        };
        let site = |file: &str, line: u32| format!("{file}:{line}");
        let mut app = repo(
            "app",
            None,
            vec![
                manifest_entry("POST", ManifestRole::Producer, "P_confirm", HANDLER, 17),
                manifest_entry("POST", ManifestRole::Producer, "P_route", HANDLER, 9),
                manifest_entry("GET", ManifestRole::Producer, "P_get", HANDLER, 4),
                manifest_entry("POST", ManifestRole::Consumer, "C_confirm", CLIENT, 5),
                manifest_entry("POST", ManifestRole::Consumer, "C_refund", CLIENT, 6),
                manifest_entry("POST", ManifestRole::Consumer, "C_archive", CLIENT, 7),
                manifest_entry("POST", ManifestRole::Consumer, "C_none", CLIENT, 8),
                manifest_entry("GET", ManifestRole::Consumer, "C_get", CLIENT, 9),
            ],
            Some(fake_artifact()),
        );
        app.endpoints = vec![
            dispatch_row("POST", ROUTE, &site(HANDLER, 17), Some("confirm")),
            dispatch_row("POST", ROUTE, &site(HANDLER, 9), Some("cancel")),
            dispatch_row("POST", ROUTE, &site(HANDLER, 9), Some("refund")),
            dispatch_row("GET", ROUTE, &site(HANDLER, 4), None),
        ];
        app.calls = vec![
            dispatch_row("POST", ROUTE, &site(CLIENT, 5), Some("confirm")),
            dispatch_row("POST", ROUTE, &site(CLIENT, 6), Some("refund")),
            dispatch_row("POST", ROUTE, &site(CLIENT, 7), Some("archive")),
            dispatch_row("POST", ROUTE, &site(CLIENT, 8), None),
            dispatch_row("GET", ROUTE, &site(CLIENT, 9), Some("confirm")),
        ];
        build_check_pairs(&[app])
    }

    /// The check pairs a call to a dispatching route with what the analyzer's
    /// matcher pairs it with (`carrick_match::dispatch_outcome`), so every
    /// half it judges is a half the index stores (carrick#2059): the case the
    /// call sends, found through a producer entry that stands for two cases;
    /// nothing for a value no case answers; and a route that does not
    /// dispatch, whatever the call's body carries.
    #[test]
    fn a_call_to_a_dispatching_route_is_paired_as_the_matcher_pairs_it() {
        let mut paired: Vec<(String, String)> = pairs_for_a_dispatching_route()
            .into_iter()
            .filter(|pair| pair.pre_verdict.is_none())
            .map(|pair| (pair.consumer_alias, pair.producer_alias))
            .collect();
        paired.sort();
        assert_eq!(
            paired,
            vec![
                ("C_confirm".to_string(), "P_confirm".to_string()),
                ("C_get".to_string(), "P_get".to_string()),
                ("C_refund".to_string(), "P_route".to_string()),
            ]
        );
    }

    /// A call that states no case keeps its edge to the route with the case
    /// unknown, so it has one half per kind, not one per case. Nothing is
    /// probed: the half is stored unverifiable and says why, and it is never
    /// sent to the retype check, which would judge it against one case's type.
    #[test]
    fn a_call_that_states_no_case_has_one_unverifiable_half_and_no_probe() {
        let unknown: Vec<BuiltPair> = pairs_for_a_dispatching_route()
            .into_iter()
            .filter(|pair| pair.consumer_alias == "C_none")
            .collect();
        assert_eq!(unknown.len(), 1, "one half for the route, not one per case");
        assert_eq!(
            unknown[0].pre_verdict,
            Some(PreVerdict::NotCompared {
                reason:
                    "Not compared: this route returns a different response depending on `op` in \
                 the request, and Carrick cannot tell which one this call receives."
                        .to_string()
            })
        );
        assert_eq!(unknown[0].pre_verdict_side, None);
    }

    /// Only HTTP pairs a service with itself. The exact-key matcher drops a
    /// same-service edge for GraphQL, socket and pub/sub (#397/#410), so a
    /// pair of those would be judged against no edge (carrick#1945).
    #[test]
    fn build_pairs_exact_key_protocols_stay_between_two_services() {
        let keys = [
            OperationKey::graphql(crate::operation::GraphqlOperationKind::Query, "orders"),
            OperationKey::socket(
                "order:placed",
                crate::operation::SocketDirection::ClientToServer,
            ),
            OperationKey::pubsub("order.placed"),
        ];
        for key in keys {
            let one_service = repo(
                "orders",
                None,
                vec![
                    entry(
                        key.clone(),
                        ManifestRole::Producer,
                        ManifestTypeKind::Response,
                        "P",
                        "src/server.ts",
                        4,
                        ManifestTypeState::Explicit,
                    ),
                    entry(
                        key.clone(),
                        ManifestRole::Consumer,
                        ManifestTypeKind::Response,
                        "C",
                        "src/client.ts",
                        21,
                        ManifestTypeState::Explicit,
                    ),
                ],
                Some(fake_artifact()),
            );
            assert!(
                build_check_pairs(&[one_service]).is_empty(),
                "{key:?} pairs a service with itself"
            );
        }
    }

    /// Exact-key protocols pair on equal operation keys; socket/pubsub pairs
    /// probe as `both` (the direction table inverts them), and the identity
    /// matches what `parse_producer_key` recovers from an edge.
    #[test]
    fn build_pairs_exact_key_protocols() {
        let topic = OperationKey::pubsub("order.placed");
        let producer_repo = repo(
            "worker",
            Some("billing"),
            vec![entry(
                topic.clone(),
                ManifestRole::Producer,
                ManifestTypeKind::Response,
                "P_topic",
                "src/subscriber.ts",
                4,
                ManifestTypeState::Explicit,
            )],
            Some(fake_artifact()),
        );
        let consumer_repo = repo(
            "orders",
            Some("orders-engine"),
            vec![entry(
                topic.clone(),
                ManifestRole::Consumer,
                ManifestTypeKind::Response,
                "C_topic",
                "src/publisher.ts",
                21,
                ManifestTypeState::Explicit,
            )],
            Some(fake_artifact()),
        );

        let pairs = build_check_pairs(&[producer_repo, consumer_repo]);
        assert_eq!(pairs.len(), 1);
        assert_eq!(pairs[0].pseudo_method, "PUBSUB");
        assert_eq!(pairs[0].identity, "order.placed");
        assert_eq!(pairs[0].spec.protocol, ProbeProtocol::Pubsub);
        assert_eq!(pairs[0].spec.type_kind, ProbeTypeKind::Both);
        assert_eq!(pairs[0].spec.topic.as_deref(), Some("order.placed"));
        assert!(
            serde_json::to_string(&pairs[0].spec)
                .unwrap()
                .contains(r#""topic":"order.placed""#)
        );
        assert_eq!(pairs[0].producer_service, "billing");
        assert_eq!(pairs[0].consumer_service, "orders-engine");
    }

    /// An operation row at a manifest entry's site, stating `scope`.
    fn scoped_row(
        key: OperationKey,
        file: &str,
        line: u32,
        scope: Option<&str>,
    ) -> crate::analyzer::ApiEndpointDetails {
        crate::analyzer::ApiEndpointDetails {
            declared_at: None,
            procedure: None,
            view_module: false,
            owner: None,
            key,
            params: vec![],
            request_body: None,
            response_body: None,
            handler_name: None,
            request_type: None,
            response_type: None,
            file_path: PathBuf::from(format!("{file}:{line}")),
            repo_name: None,
            service_name: None,
            provenance: Default::default(),
            resolution_source: None,
            dispatch: None,
            schema_binding: None,
            undeclared_selection: None,
            handler_span: None,
            handler_file: None,
            name_scope: scope.map(|scope| carrick_match::NameScope {
                scope: scope.to_string(),
                namespace: None,
            }),
            library_semantics: Vec::new(),
            inference: None,
            claim: None,
        }
    }

    /// A producer in one service and a consumer in another, both on `key`,
    /// each stating `scope` on its operation row.
    fn two_service_repos(key: OperationKey, scope: Option<&str>) -> [CloudRepoData; 2] {
        let mut producer = repo(
            "worker",
            Some("billing"),
            vec![entry(
                key.clone(),
                ManifestRole::Producer,
                ManifestTypeKind::Response,
                "P",
                "src/subscriber.ts",
                4,
                ManifestTypeState::Explicit,
            )],
            Some(fake_artifact()),
        );
        producer
            .endpoints
            .push(scoped_row(key.clone(), "src/subscriber.ts", 4, scope));
        let mut consumer = repo(
            "orders",
            Some("orders-engine"),
            vec![entry(
                key.clone(),
                ManifestRole::Consumer,
                ManifestTypeKind::Response,
                "C",
                "src/publisher.ts",
                21,
                ManifestTypeState::Explicit,
            )],
            Some(fake_artifact()),
        );
        consumer
            .calls
            .push(scoped_row(key, "src/publisher.ts", 21, scope));
        [producer, consumer]
    }

    /// A name scoped to its own service pairs inside that service only, as the
    /// scanner's edges pair it (carrick#3520): the type check builds no pair
    /// across two services for a socket event or a topic. A global name, and a
    /// row that states no scope, still pair.
    #[test]
    fn build_pairs_service_scoped_names_do_not_cross_services() {
        let keys = [
            OperationKey::socket(
                "order:placed",
                crate::operation::SocketDirection::ClientToServer,
            ),
            OperationKey::pubsub("order.placed"),
        ];
        for key in keys {
            let scoped = two_service_repos(key.clone(), Some("service"));
            assert!(
                build_check_pairs(&scoped).is_empty(),
                "{key:?} pairs across services though its name is service-scoped"
            );
            for control in [Some("global"), None] {
                let repos = two_service_repos(key.clone(), control);
                assert_eq!(
                    build_check_pairs(&repos).len(),
                    1,
                    "{key:?} with scope {control:?} must still pair"
                );
            }
        }
    }

    /// A missing capture surface — and ONLY a missing surface — pre-verdicts
    /// the pair unverifiable before any probe. A manifest `type_state ==
    /// Unknown` on a side that HAS a surface no longer pre-verdicts: the
    /// manifest state is the stale v1 (pre-capture) signal, so a resolvable
    /// alias would be dropped; check_v2 reads the actual surface and judges it
    /// (baked any/unknown is caught by its own IsAny/IsUnknown gate).
    #[test]
    fn build_pairs_pre_verdicts_only_surfaceless() {
        let key = OperationKey::http("GET", "/orders");
        let no_surface_producer = repo(
            "api",
            None,
            vec![entry(
                key.clone(),
                ManifestRole::Producer,
                ManifestTypeKind::Response,
                "P",
                "src/routes.ts",
                3,
                ManifestTypeState::Explicit,
            )],
            None, // no capture stub: older scan or degraded capture
        );
        let consumer_ok = repo(
            "web",
            None,
            vec![entry(
                key.clone(),
                ManifestRole::Consumer,
                ManifestTypeKind::Response,
                "C",
                "src/client.ts",
                8,
                ManifestTypeState::Explicit,
            )],
            Some(fake_artifact()),
        );
        let pairs = build_check_pairs(&[no_surface_producer, consumer_ok.clone()]);
        assert_eq!(pairs.len(), 1);
        let Some(PreVerdict::NoSurface { reason }) = pairs[0].pre_verdict.as_ref() else {
            panic!(
                "expected a not-compared pre-verdict: {:?}",
                pairs[0].pre_verdict
            );
        };
        assert!(reason.contains("no v2 type surface"), "{reason}");

        // Unknown type_state on a side WITH a surface: NO pre-verdict. The
        // stale manifest state must not short-circuit a probe — check_v2 reads
        // the real surface and is the sole authority on resolved-ness.
        let unresolved_producer = repo(
            "api",
            None,
            vec![entry(
                key.clone(),
                ManifestRole::Producer,
                ManifestTypeKind::Response,
                "P",
                "src/routes.ts",
                3,
                ManifestTypeState::Unknown,
            )],
            Some(fake_artifact()),
        );
        let pairs = build_check_pairs(&[unresolved_producer, consumer_ok]);
        assert_eq!(pairs.len(), 1);
        assert!(
            pairs[0].pre_verdict.is_none(),
            "an Unknown-state side WITH a surface must probe, not pre-verdict: {:?}",
            pairs[0].pre_verdict
        );
    }

    /// The two sides of one `GET /orders` pair, the producer without a surface
    /// and with `degraded` as what its scan recorded of the loss.
    fn surfaceless_producer_pair(
        degraded: Option<crate::cloud_storage::TypeDegradation>,
    ) -> Vec<BuiltPair> {
        let key = OperationKey::http("GET", "/orders");
        let mut api = repo(
            "api",
            None,
            vec![entry(
                key.clone(),
                ManifestRole::Producer,
                ManifestTypeKind::Response,
                "P",
                "src/routes.ts",
                3,
                ManifestTypeState::Unknown,
            )],
            None,
        );
        api.types_degraded = degraded;
        let web = repo(
            "web",
            None,
            vec![entry(
                key,
                ManifestRole::Consumer,
                ManifestTypeKind::Response,
                "C",
                "src/client.ts",
                8,
                ManifestTypeState::Explicit,
            )],
            Some(fake_artifact()),
        );
        build_check_pairs(&[api, web])
    }

    /// LED-2: a side whose scan lost its types says at which stage and why,
    /// and not that the scan is old; a side with no record says what it did.
    #[test]
    fn a_pair_whose_producer_lost_its_types_names_the_stage() {
        let pairs = surfaceless_producer_pair(Some(crate::cloud_storage::TypeDegradation {
            stage: "resolve".to_string(),
            detail: "the process ran out of memory".to_string(),
        }));
        let Some(PreVerdict::NoSurface { reason }) = pre_verdict_of(&pairs) else {
            panic!(
                "expected a no-surface pre-verdict: {:?}",
                pairs[0].pre_verdict
            );
        };
        assert_eq!(
            reason,
            "producer service 'api' has no type surface because its types were lost (the \
             process ran out of memory)"
        );
        let pairs = surfaceless_producer_pair(None);
        let Some(PreVerdict::NoSurface { reason }) = pre_verdict_of(&pairs) else {
            panic!(
                "expected a no-surface pre-verdict: {:?}",
                pairs[0].pre_verdict
            );
        };
        assert_eq!(
            reason,
            "producer service 'api' has no v2 type surface (older scan or capture degraded) \
             — re-scan it"
        );
    }

    /// LED-2: a pair that was never compared for want of a surface is how the
    /// run went, not what the types are: stored not judged. A pair left
    /// uncompared for a reason of its own types (an unstated case) stays judged.
    #[test]
    fn a_no_surface_pair_is_not_judged() {
        let pairs = surfaceless_producer_pair(None);
        let pre = pairs[0].pre_verdict.as_ref().unwrap();
        let outcome = pre_verdict_outcome(&pairs[0], pre);
        assert!(!outcome.judged);
        assert_eq!(outcome.bucket, VerdictBucket::Unverifiable);
        let case_unknown = pre_verdict_outcome(
            &pairs[0],
            &PreVerdict::NotCompared {
                reason: "the case is unknown".to_string(),
            },
        );
        assert!(case_unknown.judged);
    }

    // ---- the request-body pre-verdicts (carrick#2674) ----------------------

    /// One side of a `POST /notes` pair as a manifest entry: its published
    /// text, and the root reasons the inferrer recorded for it.
    fn body_entry(
        role: ManifestRole,
        kind: ManifestTypeKind,
        text: Option<&str>,
        reason: Option<&str>,
    ) -> TypeManifestEntry {
        let (alias, file, line) = match role {
            ManifestRole::Producer => ("P", "src/routes.ts", 3),
            ManifestRole::Consumer => ("C", "src/client.ts", 8),
        };
        let mut e = entry(
            OperationKey::http("POST", "/notes"),
            role,
            kind,
            alias,
            file,
            line,
            ManifestTypeState::Implicit,
        );
        e.expanded_definition = text.map(str::to_string);
        if let Some(reason) = reason {
            e.any_provenance = vec![crate::services::type_sidecar::TypeProvenance {
                path: String::new(),
                kind: "unknown".to_string(),
                reason: reason.to_string(),
                detail: Some("decided".to_string()),
            }];
        }
        e
    }

    /// The pairs for one `POST /notes` call against its route. `producer` and
    /// `consumer` are `(published text, root reason)`; `source` is the
    /// producer row's resolution source.
    fn body_pairs(
        kind: ManifestTypeKind,
        producer: (Option<&str>, Option<&str>),
        consumer: (Option<&str>, Option<&str>),
        source: Option<crate::agents::file_analyzer_agent::ResolutionSource>,
    ) -> Vec<BuiltPair> {
        let mut api = repo(
            "api",
            None,
            vec![body_entry(
                ManifestRole::Producer,
                kind,
                producer.0,
                producer.1,
            )],
            Some(fake_artifact()),
        );
        let mut row = dispatch_row("POST", "/notes", "src/routes.ts:3", None);
        row.resolution_source = source;
        api.endpoints = vec![row];
        let web = repo(
            "web",
            None,
            vec![body_entry(
                ManifestRole::Consumer,
                kind,
                consumer.0,
                consumer.1,
            )],
            Some(fake_artifact()),
        );
        build_check_pairs(&[api, web])
    }

    const DECIDED: Option<&str> = Some("no_request_body");

    /// A route row a deterministic pass found (not the model's reading).
    fn deterministic_route() -> Option<crate::agents::file_analyzer_agent::ResolutionSource> {
        Some(crate::agents::file_analyzer_agent::ResolutionSource::DescriptorRoute)
    }

    fn pre_verdict_of(pairs: &[BuiltPair]) -> Option<PreVerdict> {
        assert_eq!(pairs.len(), 1, "one pair");
        pairs[0].pre_verdict.clone()
    }

    #[test]
    fn a_pair_decided_to_carry_no_body_on_both_sides_is_compatible_and_resolved() {
        let pairs = body_pairs(
            ManifestTypeKind::Request,
            (Some("unknown"), DECIDED),
            (None, DECIDED),
            None,
        );
        assert_eq!(pre_verdict_of(&pairs), Some(PreVerdict::NoBodyEitherSide));
        // The pair is never probed, and its outcome reads as a comparison.
        let outcome = pre_verdict_outcome(&pairs[0], pairs[0].pre_verdict.as_ref().unwrap());
        assert_eq!(outcome.bucket, VerdictBucket::Compatible);
        assert!(outcome.resolved);
        assert_eq!(outcome.unresolved_reason, None);
        assert_eq!(outcome.diagnostic, None);
        assert_eq!(outcome.notes, vec![NO_BODY_EITHER_SIDE_NOTE.to_string()]);
        assert_eq!(pairs[0].pre_verdict_side, None);
    }

    #[test]
    fn one_side_decided_against_a_typed_or_bare_side_gets_no_both_sides_verdict() {
        let typed = Some("{ name: string; }");
        // Consumer decided: the producer is typed or a bare top type.
        for producer in [typed, Some("unknown"), None] {
            let pairs = body_pairs(
                ManifestTypeKind::Request,
                (producer, None),
                (Some("unknown"), DECIDED),
                None,
            );
            assert_eq!(pre_verdict_of(&pairs), None, "producer {producer:?}");
        }
        // Producer decided: the consumer is typed or bare.
        for consumer in [typed, Some("unknown"), None] {
            let pairs = body_pairs(
                ManifestTypeKind::Request,
                (Some("unknown"), DECIDED),
                (consumer, None),
                deterministic_route(),
            );
            assert_eq!(pre_verdict_of(&pairs), None, "consumer {consumer:?}");
        }
    }

    #[test]
    fn a_root_reason_beside_a_printed_shape_is_not_a_decision() {
        let shaped = Some("{ name: string; }");
        for (producer, consumer) in [
            ((shaped, DECIDED), (Some("unknown"), DECIDED)),
            ((Some("unknown"), DECIDED), (shaped, DECIDED)),
        ] {
            let pairs = body_pairs(ManifestTypeKind::Request, producer, consumer, None);
            assert_eq!(pre_verdict_of(&pairs), None);
        }
    }

    #[test]
    fn another_decided_reason_on_both_sides_is_not_a_no_body_decision() {
        let pairs = body_pairs(
            ManifestTypeKind::Request,
            (Some("unknown"), Some("body_built_by_callee")),
            (Some("unknown"), Some("body_built_by_callee")),
            deterministic_route(),
        );
        assert_eq!(pre_verdict_of(&pairs), None);
    }

    #[test]
    fn a_response_pair_never_takes_a_request_body_verdict() {
        let pairs = body_pairs(
            ManifestTypeKind::Response,
            (Some("unknown"), Some("no_success_payload")),
            (Some("unknown"), Some("no_success_payload")),
            deterministic_route(),
        );
        assert_eq!(pre_verdict_of(&pairs), None);
        // Nor does a response pair carrying the request reason.
        let pairs = body_pairs(
            ManifestTypeKind::Response,
            (Some("unknown"), DECIDED),
            (Some("unknown"), DECIDED),
            deterministic_route(),
        );
        assert_eq!(pre_verdict_of(&pairs), None);
        let pairs = body_pairs(
            ManifestTypeKind::Response,
            (Some("{ name: string; }"), None),
            (Some("unknown"), DECIDED),
            deterministic_route(),
        );
        assert_eq!(pre_verdict_of(&pairs), None);
    }

    /// A `GET /notes` call (consumer request) against a route registered for
    /// every verb (producer request), each side with its text and root reason.
    fn get_call_against_all_route(
        producer: (Option<&str>, Option<&str>),
        consumer: (Option<&str>, Option<&str>),
    ) -> Vec<BuiltPair> {
        let side =
            |role: ManifestRole, method: &str, (text, reason): (Option<&str>, Option<&str>)| {
                let mut e = body_entry(role, ManifestTypeKind::Request, text, reason);
                e.key = OperationKey::http(method, "/notes");
                e
            };
        let mut api = repo(
            "api",
            None,
            vec![side(ManifestRole::Producer, "ALL", producer)],
            Some(fake_artifact()),
        );
        api.endpoints = vec![dispatch_row("ALL", "/notes", "src/routes.ts:3", None)];
        let web = repo(
            "web",
            None,
            vec![side(ManifestRole::Consumer, "GET", consumer)],
            Some(fake_artifact()),
        );
        build_check_pairs(&[api, web])
    }

    /// The one pair the stamp moves: a GET call against an every-verb route
    /// whose handler is itself decided to read no body now says so on both
    /// sides, which is the compatible both-sides verdict. Before, the call's
    /// side read `not_located` and the pair was probed.
    #[test]
    fn a_get_call_stating_no_body_against_a_route_reading_none_is_compatible() {
        let before =
            get_call_against_all_route((Some("unknown"), DECIDED), (Some("unknown"), None));
        let after =
            get_call_against_all_route((Some("unknown"), DECIDED), (Some("unknown"), DECIDED));
        assert_eq!(pre_verdict_of(&before), None);
        assert_eq!(pre_verdict_of(&after), Some(PreVerdict::NoBodyEitherSide));
    }

    /// carrick#4159: a GET call states `no_request_body` (nothing was left
    /// unlocated). Against a route whose request type expects a body, or one
    /// no scan read, the pair is judged exactly as it was before the call said
    /// so: there is no both-sides verdict.
    #[test]
    fn a_get_call_stating_no_body_against_a_route_expecting_one_is_still_probed() {
        for producer in [Some("{ name: string; }"), Some("unknown"), None] {
            let before = get_call_against_all_route((producer, None), (Some("unknown"), None));
            let after = get_call_against_all_route((producer, None), (Some("unknown"), DECIDED));
            assert_eq!(pre_verdict_of(&before), None, "producer {producer:?}");
            assert_eq!(pre_verdict_of(&after), None, "producer {producer:?}");
        }
    }

    #[test]
    fn a_side_with_no_surface_keeps_its_not_compared_verdict() {
        let mut api = repo(
            "api",
            None,
            vec![body_entry(
                ManifestRole::Producer,
                ManifestTypeKind::Request,
                Some("unknown"),
                DECIDED,
            )],
            None,
        );
        api.endpoints = vec![dispatch_row("POST", "/notes", "src/routes.ts:3", None)];
        let web = repo(
            "web",
            None,
            vec![body_entry(
                ManifestRole::Consumer,
                ManifestTypeKind::Request,
                Some("unknown"),
                DECIDED,
            )],
            Some(fake_artifact()),
        );
        let pairs = build_check_pairs(&[api, web]);
        assert!(matches!(
            pre_verdict_of(&pairs),
            Some(PreVerdict::NoSurface { .. })
        ));
    }

    /// A route found by a deterministic pass can still carry a misread body
    /// type: the route's source says how the route was found, not how its
    /// body was read. Against a call decided "no body" it gets no
    /// pre-verdict, so no incompatible is synthesised; the probe's top-type
    /// gate stores it unverifiable as before.
    #[test]
    fn a_misread_body_on_a_deterministically_found_route_is_not_incompatible() {
        for text in ["string", "{ name: string; }", "{ id: number; }[]"] {
            let pairs = body_pairs(
                ManifestTypeKind::Request,
                (Some(text), None),
                (Some("unknown"), DECIDED),
                deterministic_route(),
            );
            assert_eq!(pre_verdict_of(&pairs), None, "{text}");
        }
    }

    #[test]
    fn a_typed_call_body_against_a_required_body_is_probed() {
        let pairs = body_pairs(
            ManifestTypeKind::Request,
            (Some("{ name: string; }"), None),
            (Some("{ name: string; }"), None),
            deterministic_route(),
        );
        assert_eq!(pre_verdict_of(&pairs), None);
    }

    // ---- judge once -----------------------------------------------------

    fn kept_stub(root: &Path, name: &str, body: &str) -> CheckStubInput {
        let dir = root.join(name);
        std::fs::create_dir_all(dir.join("types")).unwrap();
        std::fs::write(dir.join("types/a.d.ts"), body).unwrap();
        CheckStubInput {
            graphql_types: None,
            service_name: name.to_string(),
            stub_dir: dir.to_string_lossy().into_owned(),
        }
    }

    fn one_spec(key: &str) -> CheckPairSpec {
        CheckPairSpec {
            graphql_root: None,
            pair_key: key.to_string(),
            protocol: ProbeProtocol::Http,
            type_kind: ProbeTypeKind::Response,
            producer: CheckPairEndpoint {
                service_name: "p".to_string(),
                alias: "A".to_string(),
            },
            consumer: CheckPairEndpoint {
                service_name: "c".to_string(),
                alias: "B".to_string(),
            },
            topic: None,
            procedure: false,
        }
    }

    fn answer(success: bool, ts: &str) -> CheckV2Result {
        serde_json::from_value(serde_json::json!({
            "success": success, "isolation": "pnpm", "install_ok": true, "ts_version": ts,
        }))
        .unwrap()
    }

    /// An answer that names the pair keys it was asked about in `ts_version`,
    /// so a test can tell which run's answer it was handed.
    fn timed_answer(asked: &[CheckPairSpec]) -> CheckV2Result {
        let asked: Vec<&str> = asked.iter().map(|s| s.pair_key.as_str()).collect();
        serde_json::from_value(serde_json::json!({
            "success": true, "isolation": "pnpm", "install_ok": true, "ts_version": asked.join(","),
            "phase_ms": {
                "assemble": 11, "probes": 12, "install": 13,
                "tsc": 14, "probe_program": 15, "classify": 16
            },
        }))
        .unwrap()
    }

    #[test]
    fn the_timing_line_names_every_phase_and_the_hash_line_counts_hashed_pairs() {
        let answer = timed_answer(&[]);
        let line = judge_timing_line(
            PreJudgeMs {
                build_and_hash: 1,
                stubs: 2,
            },
            3,
            answer.phase_ms,
            7,
            4,
            None,
        );
        assert_eq!(
            line,
            "v2 check timing: build+hash 1 ms, stubs 2 ms, key 3 ms, assemble 11 ms, probes 12 ms, install 13 ms, tsc 14 ms, probe program 15 ms, classify 16 ms (7 pairs, 4 stubs)"
        );
        let sampled = judge_timing_line(PreJudgeMs::default(), 0, None, 2, 4, Some(2));
        assert!(
            sampled.contains("(sample 2, 2 pairs, 4 stubs)"),
            "{sampled}"
        );
        assert!(sampled.contains("tsc n/a"), "{sampled}");

        let mut hashed = built_pair_for_timing("a");
        hashed.producer_surface_hash = Some("p".into());
        hashed.consumer_surface_hash = Some("c".into());
        let mut half = built_pair_for_timing("b");
        half.producer_surface_hash = Some("p".into());
        let none = built_pair_for_timing("c");
        assert_eq!(
            hash_ceiling_line(&[&hashed, &half, &none]),
            "1 of 3 probing pair(s) carry both side hashes"
        );
    }

    fn built_pair_for_timing(key: &str) -> BuiltPair {
        BuiltPair {
            spec: one_spec(key),
            pseudo_method: "GET".into(),
            identity: String::new(),
            consumer_file: String::new(),
            consumer_line: 0,
            type_kind: ManifestTypeKind::Response,
            producer_alias: "A".into(),
            consumer_alias: "B".into(),
            producer_service: "p".into(),
            consumer_service: "c".into(),
            pre_verdict: None,
            pre_verdict_side: None,
            producer_expanded: None,
            producer_unwidened: None,
            consumer_expanded: None,
            unstated_mode: None,
            unwidened_out_of_budget: false,
            producer_surface_hash: None,
            consumer_surface_hash: None,
            producer_graphql_types: None,
            consumer_procedure: false,
        }
    }

    #[test]
    fn a_timing_sample_judges_the_first_k_pairs_again_and_changes_no_answer() {
        let d = tempfile::tempdir().unwrap();
        let stubs = [kept_stub(d.path(), "svc", "export type A = number;")];
        let specs: Vec<CheckPairSpec> = ["c", "a", "d", "b"].iter().map(|k| one_spec(k)).collect();
        let seen: std::cell::RefCell<Vec<Vec<String>>> = Default::default();
        let lines: std::cell::RefCell<Vec<String>> = Default::default();
        let run = |sample: Option<usize>| {
            seen.borrow_mut().clear();
            lines.borrow_mut().clear();
            let out = judge_timed(
                None,
                "b",
                &stubs,
                &specs,
                JudgeTiming {
                    before: PreJudgeMs::default(),
                    sample,
                },
                |l| lines.borrow_mut().push(l.to_string()),
                |s| {
                    seen.borrow_mut()
                        .push(s.iter().map(|p| p.pair_key.clone()).collect());
                    Ok(timed_answer(s))
                },
            )
            .unwrap();
            (out, seen.borrow().clone(), lines.borrow().clone())
        };
        let (plain, plain_calls, plain_lines) = run(None);
        assert_eq!(plain_calls.len(), 1, "unset: nothing extra runs");
        assert_eq!(plain_lines.len(), 1, "{plain_lines:?}");
        assert!(
            plain_lines[0].contains("4 pairs, 1 stubs"),
            "{plain_lines:?}"
        );
        assert!(plain_lines[0].contains("tsc 14 ms"), "{plain_lines:?}");

        let (sampled, calls, lines) = run(Some(2));
        assert_eq!(calls.len(), 2);
        assert_eq!(calls[0].len(), 4, "the normal judge sees every pair");
        assert_eq!(calls[1], vec!["a".to_string(), "b".to_string()]);
        assert_eq!(lines.len(), 2, "{lines:?}");
        assert!(lines[1].contains("sample 2, 2 pairs"), "{lines:?}");
        assert_eq!(
            serde_json::to_string(&plain).unwrap(),
            serde_json::to_string(&sampled).unwrap(),
            "the returned answer is the normal judge's, byte for byte"
        );
        assert_eq!(sampled.ts_version, "c,a,d,b", "not the sample's answer");
    }

    #[test]
    fn a_reused_kept_answer_logs_a_timing_line_without_its_old_phases() {
        let kept = tempfile::tempdir().unwrap();
        let d = tempfile::tempdir().unwrap();
        let stubs = [kept_stub(d.path(), "svc", "export type A = number;")];
        let specs = [one_spec("k")];
        let lines: std::cell::RefCell<Vec<String>> = Default::default();
        let judge = || {
            judge_once_in(Some(kept.path()), "b", &stubs, &specs, || {
                Ok(timed_answer(&specs))
            })
        };
        judge().unwrap();
        // The second run answers from the kept file: no phases of its own.
        let reused = judge().unwrap();
        assert!(
            reused.phase_ms.is_some(),
            "the kept file holds the old phases"
        );
        let out = judge_timed(
            Some(kept.path()),
            "b",
            &stubs,
            &specs,
            JudgeTiming::default(),
            |l| lines.borrow_mut().push(l.to_string()),
            |_| panic!("a kept answer must not be judged again"),
        );
        out.unwrap();
        assert_eq!(lines.borrow().len(), 1);
        assert!(
            lines.borrow()[0].contains("tsc n/a"),
            "{:?}",
            lines.borrow()
        );
    }

    #[test]
    fn identical_input_is_judged_once_and_a_changed_input_is_judged_again() {
        let kept = tempfile::tempdir().unwrap();
        let dir = Some(kept.path());
        let calls = std::cell::Cell::new(0);
        let judge = |ts: &str| {
            calls.set(calls.get() + 1);
            Ok(answer(true, ts))
        };
        let a = tempfile::tempdir().unwrap();
        let b = tempfile::tempdir().unwrap();
        // Same content under two different temp paths: the same input.
        let stubs_a = [kept_stub(a.path(), "svc", "export type A = number;")];
        let stubs_b = [kept_stub(b.path(), "svc", "export type A = number;")];
        let specs = [one_spec("k")];

        let first = judge_once_in(dir, "build1", &stubs_a, &specs, || judge("5.9")).unwrap();
        let second = judge_once_in(dir, "build1", &stubs_b, &specs, || judge("OTHER")).unwrap();
        assert_eq!(calls.get(), 1, "the identical input must not judge twice");
        assert_eq!(first.ts_version, second.ts_version, "same answer returned");

        // The same stubs listed in another order are the same input.
        let d = tempfile::tempdir().unwrap();
        let two_a = [
            kept_stub(d.path(), "one", "export type A = 1;"),
            kept_stub(d.path(), "two", "export type A = 2;"),
        ];
        let two_b = [two_a[1].clone(), two_a[0].clone()];
        judge_once_in(dir, "build1", &two_a, &specs, || judge("x")).unwrap();
        judge_once_in(dir, "build1", &two_b, &specs, || judge("x")).unwrap();
        assert_eq!(calls.get(), 2, "a permuted stub list must not judge again");

        // Each part of the input, changed alone, judges again.
        let c = tempfile::tempdir().unwrap();
        let changed_stub = [kept_stub(c.path(), "svc", "export type A = string;")];
        judge_once_in(dir, "build1", &changed_stub, &specs, || judge("x")).unwrap();
        assert_eq!(calls.get(), 3, "a changed stub must be judged");
        judge_once_in(dir, "build1", &stubs_a, &[one_spec("other")], || judge("x")).unwrap();
        assert_eq!(calls.get(), 4, "a changed pair set must be judged");
        judge_once_in(dir, "build2", &stubs_a, &specs, || judge("x")).unwrap();
        assert_eq!(calls.get(), 5, "another sidecar build must be judged");
    }

    #[test]
    fn a_failed_check_is_not_kept_and_no_folder_keeps_nothing() {
        let kept = tempfile::tempdir().unwrap();
        let calls = std::cell::Cell::new(0);
        let a = tempfile::tempdir().unwrap();
        let stubs = [kept_stub(a.path(), "svc", "export type A = number;")];
        let specs = [one_spec("k")];
        for success in [false, false] {
            judge_once_in(Some(kept.path()), "b", &stubs, &specs, || {
                calls.set(calls.get() + 1);
                Ok(answer(success, "5.9"))
            })
            .unwrap();
        }
        assert_eq!(
            calls.get(),
            2,
            "a check that did not finish is judged again"
        );
        for _ in 0..2 {
            judge_once_in(None, "b", &stubs, &specs, || {
                calls.set(calls.get() + 1);
                Ok(answer(true, "5.9"))
            })
            .unwrap();
        }
        assert_eq!(calls.get(), 4, "with no folder every call judges");
    }

    // ---- end-to-end: capture_v2 -> check_v2 -> pair outcomes -> edge join --

    /// Full deterministic integration of the WP3 path against the corpus-2
    /// fixture pair (orders-engine's OrderPlaced.total is a Money object;
    /// billing-svc expects a bare number — the deliberate incompatibility):
    ///
    ///   1. capture_v2 both services through the Rust client,
    ///   2. artifacts ride CloudRepoData.capture_stub,
    ///   3. run_check builds the pair, materializes stubs, runs check_v2,
    ///   4. the incompatible verdict joins the CrossRepoMatch edge by
    ///      structured identity (pair-ID join, no label parsing), and
    ///   5. outcomes are stable across two independent check runs.
    ///
    /// The check path is deterministic given the anchors (no LLM anywhere);
    /// the pnpm install is local-only for these bare fixtures.
    #[test]
    #[serial(v2_capture_sidecar)]
    fn corpus_capture_check_join_end_to_end() {
        let Some((sidecar, key, all_repo_data)) = corpus_pair() else {
            return;
        };

        let outcomes = run_check(&sidecar, &all_repo_data, &LocalConsumers::new(), None);
        assert_eq!(outcomes.len(), 1, "exactly one matched pair");
        let outcome = &outcomes[0];
        assert_eq!(
            outcome.bucket,
            VerdictBucket::Incompatible,
            "the corpus-2 Money-object vs number mismatch must verdict \
             incompatible; diagnostic: {:?}",
            outcome.diagnostic
        );
        let diagnostic = outcome.diagnostic.as_deref().unwrap_or("");
        assert!(
            !diagnostic.contains("/tmp/") && !diagnostic.contains("/private/"),
            "diagnostic leaked a scratch path: {diagnostic}"
        );

        // Pair-ID join onto the CrossRepoMatch edge — structured identity,
        // no label parsing anywhere.
        let mut edges = vec![crate::analyzer::CrossRepoMatch {
            producer_repo: "orders-engine".to_string(),
            producer_key: key.canonical(),
            consumer_repo: "billing-svc".to_string(),
            consumer_key: key.canonical(),
            consumer_location: Some("src/billing-call.ts:5:9".to_string()),
            match_score: 1.0,
            type_compatible: None,
            type_verdict: None,
            mismatch_reason: None,
            producer_provenance: Default::default(),
            relationship: carrick_match::MatchRelationship::ProducerConsumer,
        }];
        crate::analyzer::apply_pair_outcomes(&outcomes, &mut edges);
        assert_eq!(
            edges[0].type_compatible,
            Some(false),
            "the incompatible verdict must land on the edge"
        );
        assert!(edges[0].mismatch_reason.is_some());

        // Determinism: a second independent check run yields the same
        // outcomes (pair keys, buckets, diagnostics).
        let outcomes_again = run_check(&sidecar, &all_repo_data, &LocalConsumers::new(), None);
        let flat = |v: &[PairCheckOutcome]| {
            v.iter()
                .map(|o| {
                    format!(
                        "{}|{:?}|{}",
                        o.pair_key,
                        o.bucket,
                        o.diagnostic.as_deref().unwrap_or("")
                    )
                })
                .collect::<Vec<_>>()
        };
        assert_eq!(
            flat(&outcomes),
            flat(&outcomes_again),
            "check outcomes must be byte-stable across runs"
        );
    }

    /// The split of `run_check` changes nothing. Seven pairs go through a
    /// stand-in sidecar that answers by pair key: one with a producer that has
    /// no surface (pre-verdict), a check that resolves, a check that leaves the
    /// call to the retype and the retype that agrees, one that finds a
    /// mismatch, and a same-service pair the check calls incompatible (held
    /// back). The run is then repeated as a pull request run with main's
    /// stored outcomes (settled pairs). What `run_check` returned for this
    /// input on origin/main, and what the stand-in was asked, is recorded in
    /// `tests/fixtures/run-check-pin/outcomes.txt` (the commit it came from is
    /// in `SOURCE`); the branch returns the same. Record with
    /// `RECORD_RUN_CHECK_PIN=1` on a checkout of the commit to pin against.
    /// Not covered here: the real `check_v2` probe (the stand-in answers it);
    /// the existing `run_check` tests over the real sidecar own that.
    #[test]
    fn run_check_returns_what_it_returned_before_the_split() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let log = root.join("asked.log");
        let script = root.join("pin-sidecar.cjs");
        std::fs::write(
            &script,
            format!(
                r#"
const fs = require('fs');
const log = {log:?};
const write = (frame) => fs.writeSync(1, JSON.stringify(frame) + '\n');
require('readline').createInterface({{ input: process.stdin, terminal: false }}).on('line', (line) => {{
  const request = JSON.parse(line);
  const request_id = request.request_id;
  if (request.action === 'shutdown') process.exit(0);
  if (request.action === 'init') return write({{ request_id, status: 'ready' }});
  if (request.action === 'add_program_files') return write({{ request_id, status: 'success', added: request.files.length }});
  if (request.action === 'check_v2') {{
    for (const pair of request.pairs) fs.appendFileSync(log, 'check ' + pair.pair_key + '\n');
    return write({{ request_id, status: 'success', result: {{
      success: true, isolation: 'pnpm', install_ok: true, ts_version: '5.9.0',
      verdicts: request.pairs.map((pair) => {{
        const key = pair.pair_key;
        const base = {{ pair_id: key, pair_key: key, gate: null }};
        if (key.includes('S1')) return {{ ...base, bucket: 'incompatible', resolved: true, diagnostic: 'a field is missing' }};
        if (key.includes('C10')) return {{ ...base, bucket: 'compatible', resolved: true }};
        return {{ ...base, bucket: 'unverifiable', resolved: false,
          unresolved_reason: "the consumer type is 'unknown'", unresolved_side: 'consumer' }};
      }}) }} }});
  }}
  if (request.action === 'retype_check') {{
    for (const item of request.items) fs.appendFileSync(log, 'retype ' + item.item_id + '\n');
    return write({{ request_id, status: 'success',
      outcomes: request.items.map((item) => item.item_id.includes('C9')
        ? {{ item_id: item.item_id, outcome: 'mismatch',
            diagnostics: [{{ line: 9, code: 2339, message: 'Property name does not exist' }}] }}
        : {{ item_id: item.item_id, outcome: 'agrees', diagnostics: [] }}) }});
  }}
  write({{ request_id, status: 'error', errors: ['unexpected ' + request.action] }});
}});
"#
            ),
        )
        .unwrap();
        let sidecar = TypeSidecar::spawn(&script).unwrap();
        sidecar.start_init(&root, None);
        sidecar
            .wait_ready(std::time::Duration::from_secs(20))
            .expect("the stand-in answers init");

        let post = OperationKey::http("POST", "/p");
        let consumer = |key: &OperationKey, alias: &str, line: u32, state: ManifestTypeState| {
            let mut call = entry(
                key.clone(),
                ManifestRole::Consumer,
                ManifestTypeKind::Response,
                alias,
                "src/client.ts",
                line,
                state,
            );
            if state == ManifestTypeState::Explicit {
                call.expanded_definition = Some("{ id: string; }".to_string());
            }
            call
        };
        let producer = |key: &OperationKey, alias: &str, file: &str| {
            let mut route = entry(
                key.clone(),
                ManifestRole::Producer,
                ManifestTypeKind::Response,
                alias,
                file,
                3,
                ManifestTypeState::Explicit,
            );
            route.expanded_definition = Some("{ id: string; }".to_string());
            route
        };
        let own = OperationKey::http("GET", "/self");
        let legacy = OperationKey::http("POST", "/ns");
        let mut repos = settle_repos();
        repos[0].type_manifest.as_mut().unwrap().extend([
            producer(&own, "SelfRoute", "src/self.ts"),
            consumer(&own, "S1", 20, ManifestTypeState::Unknown),
        ]);
        repos[1].type_manifest.as_mut().unwrap().extend([
            consumer(&post, "C10", 10, ManifestTypeState::Explicit),
            consumer(&legacy, "N1", 11, ManifestTypeState::Unknown),
        ]);
        let mut legacy_repo = repo(
            "mono",
            Some("legacy"),
            vec![producer(&legacy, "NsRoute", "src/ns.ts")],
            None,
        );
        legacy_repo.cache_version = Some(crate::engine::CACHE_VERSION);
        legacy_repo.scanner_build = crate::cloud_storage::ScannerBuild::current();
        repos.push(legacy_repo);

        let call = |file: &str, line: u32| CallLocator {
            file_path: root.join(file).to_string_lossy().into_owned(),
            line_number: line,
            span_start: None,
            span_end: None,
            expression_text: Some("api.post('/p')".to_string()),
            expression_line: Some(line),
            prescreen: None,
            prescreen_fresh_type: None,
            prescreen_undefined_free: None,
            procedure_path: None,
        };
        let local = LocalConsumers::from([
            (
                "web".to_string(),
                LocalConsumer {
                    root: root.clone(),
                    tsconfig: None,
                    calls: HashMap::from([
                        ("C8".to_string(), call("src/client.ts", 8)),
                        ("C9".to_string(), call("src/client.ts", 9)),
                        ("N1".to_string(), call("src/client.ts", 11)),
                    ]),
                },
            ),
            (
                "api".to_string(),
                LocalConsumer {
                    root: root.clone(),
                    tsconfig: None,
                    calls: HashMap::from([("S1".to_string(), call("src/self.ts", 20))]),
                },
            ),
        ]);

        let render = |label: &str, outcomes: &[PairCheckOutcome]| -> String {
            let mut text = format!("== {label}: outcomes\n");
            for outcome in outcomes {
                text.push_str(&format!("{outcome:#?}\n"));
            }
            text.push_str(&format!("== {label}: asked\n"));
            for line in asked(&log) {
                text.push_str(&line);
                text.push('\n');
            }
            text
        };
        let main = run_check(&sidecar, &repos, &local, None);
        let mut record = render("main run", &main);

        let mut blobs = repos.clone();
        crate::cloud_storage::attach_pair_outcomes(
            &mut blobs,
            &main,
            "test",
            crate::cloud_storage::ScannerBuild::current().as_ref(),
        );
        let reach = HashMap::from([(
            "web".to_string(),
            super::super::type_reach::ReachDecision::Partial {
                reached: ["C9"].map(String::from).into(),
                unreached: ["C8", "C10", "N1"].map(String::from).into(),
                unread_asks: Default::default(),
            },
        )]);
        let settle = settle_from(&blobs, &["api", "legacy"], reach);
        let pr = run_check(&sidecar, &repos, &local, Some(&settle));
        record.push_str(&render("pull request run", &pr));
        let record = record.replace(root.to_string_lossy().as_ref(), "<root>");

        let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/run-check-pin");
        if std::env::var_os("RECORD_RUN_CHECK_PIN").is_some() {
            std::fs::create_dir_all(&fixture).unwrap();
            std::fs::write(fixture.join("outcomes.txt"), &record).unwrap();
            return;
        }
        let recorded = std::fs::read_to_string(fixture.join("outcomes.txt")).unwrap();
        assert_eq!(
            record, recorded,
            "run_check no longer returns what it returned"
        );
    }

    /// The corpus-2 fixture pair captured through the Rust client, as
    /// `run_check` reads it: a sidecar init'd on the producer, the pair's
    /// operation, and both services' repo data. `None` when the sidecar is
    /// not built.
    fn corpus_pair() -> Option<(TypeSidecar, OperationKey, Vec<CloudRepoData>)> {
        corpus_pair_with(&[])
    }

    /// One more response pair beside the corpus-2 pair: its operation, and the
    /// literal type text each side is captured from.
    struct LiteralPair {
        key: OperationKey,
        producer_type: &'static str,
        consumer_type: &'static str,
    }

    /// `corpus_pair`, with each of `extra` captured into the same two stubs as
    /// one more matched pair.
    fn corpus_pair_with(
        extra: &[LiteralPair],
    ) -> Option<(TypeSidecar, OperationKey, Vec<CloudRepoData>)> {
        let manifest_dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let sidecar_path = manifest_dir.join("src/sidecar/dist/src/index.js");
        if !sidecar_path.exists() {
            eprintln!("Skipping test: sidecar not built (cd src/sidecar && npm run build)");
            return None;
        }
        let orders_repo = manifest_dir.join("tests/fixtures/xrepo-corpus-2/orders-engine");
        let billing_repo = manifest_dir.join("tests/fixtures/xrepo-corpus-2/billing-svc");
        assert!(orders_repo.exists(), "fixture missing: {orders_repo:?}");
        assert!(billing_repo.exists(), "fixture missing: {billing_repo:?}");

        let sidecar = TypeSidecar::spawn(&sidecar_path).expect("spawn sidecar");
        sidecar.start_init(&orders_repo, None);
        sidecar
            .wait_ready(crate::services::type_sidecar::ready_budget())
            .expect("sidecar init");

        // Aliases exactly as the manifest builder derives them.
        let key = OperationKey::http("GET", "/orders/latest");
        let producer_alias =
            build_manifest_type_alias(&key, ManifestRole::Producer, ManifestTypeKind::Response);
        let consumer_call_id = crate::type_manifest::build_site_id(
            "src/billing-call.ts",
            5,
            &key,
            billing_repo.to_str().unwrap(),
        );
        let consumer_alias = build_manifest_type_alias_with_site_id(
            &key,
            ManifestRole::Consumer,
            ManifestTypeKind::Response,
            Some(&consumer_call_id),
        );

        // Capture both services (symbol anchors on each side's OrderPlaced).
        let mut orders_anchors = vec![CaptureAnchor::Symbol {
            alias: producer_alias.clone(),
            symbol_name: "OrderPlaced".to_string(),
            source_file: "src/types/order.ts".to_string(),
            anchor_origin: AnchorOrigin::LlmSymbol,
            array_depth: None,
            consumer_response: false,
            absent_body_tolerated: false,
        }];
        let mut billing_anchors = vec![CaptureAnchor::Symbol {
            alias: consumer_alias.clone(),
            symbol_name: "OrderPlaced".to_string(),
            source_file: "src/types/billing.ts".to_string(),
            anchor_origin: AnchorOrigin::LlmSymbol,
            array_depth: None,
            consumer_response: false,
            absent_body_tolerated: false,
        }];
        let mut orders_manifest = vec![entry(
            key.clone(),
            ManifestRole::Producer,
            ManifestTypeKind::Response,
            &producer_alias,
            "src/routes.ts",
            3,
            ManifestTypeState::Explicit,
        )];
        let mut billing_manifest = vec![entry(
            key.clone(),
            ManifestRole::Consumer,
            ManifestTypeKind::Response,
            &consumer_alias,
            "src/billing-call.ts",
            5,
            ManifestTypeState::Explicit,
        )];
        for (index, pair) in extra.iter().enumerate() {
            let line = 100 + index as u32;
            let producer = build_manifest_type_alias(
                &pair.key,
                ManifestRole::Producer,
                ManifestTypeKind::Response,
            );
            let site = crate::type_manifest::build_site_id(
                "src/billing-call.ts",
                line,
                &pair.key,
                billing_repo.to_str().unwrap(),
            );
            let consumer = build_manifest_type_alias_with_site_id(
                &pair.key,
                ManifestRole::Consumer,
                ManifestTypeKind::Response,
                Some(&site),
            );
            orders_anchors.push(CaptureAnchor::Literal {
                alias: producer.clone(),
                type_text: pair.producer_type.to_string(),
                anchor_origin: AnchorOrigin::DeterministicInfer,
                source_file: None,
                printed_names: Vec::new(),
                raw_text_read: false,
                absent_body_tolerated: false,
                unread_cause: None,
            });
            billing_anchors.push(CaptureAnchor::Literal {
                alias: consumer.clone(),
                type_text: pair.consumer_type.to_string(),
                anchor_origin: AnchorOrigin::DeterministicInfer,
                source_file: None,
                printed_names: Vec::new(),
                raw_text_read: false,
                absent_body_tolerated: false,
                unread_cause: None,
            });
            orders_manifest.push(entry(
                pair.key.clone(),
                ManifestRole::Producer,
                ManifestTypeKind::Response,
                &producer,
                "src/routes.ts",
                line,
                ManifestTypeState::Explicit,
            ));
            billing_manifest.push(entry(
                pair.key.clone(),
                ManifestRole::Consumer,
                ManifestTypeKind::Response,
                &consumer,
                "src/billing-call.ts",
                line,
                ManifestTypeState::Explicit,
            ));
        }
        let (orders_stub, orders_artifact) = run_capture(
            &sidecar,
            orders_repo.to_str().unwrap(),
            "orders-engine",
            &orders_anchors,
            &HashMap::new(),
            None,
        )
        .expect("orders-engine capture");
        let (billing_stub, billing_artifact) = run_capture(
            &sidecar,
            billing_repo.to_str().unwrap(),
            "billing-svc",
            &billing_anchors,
            &HashMap::new(),
            None,
        )
        .expect("billing-svc capture");
        let _ = std::fs::remove_dir_all(&orders_stub);
        let _ = std::fs::remove_dir_all(&billing_stub);

        let all_repo_data = vec![
            repo(
                "orders-engine",
                None,
                orders_manifest,
                Some(orders_artifact),
            ),
            repo(
                "billing-svc",
                None,
                billing_manifest,
                Some(billing_artifact),
            ),
        ];
        Some((sidecar, key, all_repo_data))
    }

    /// carrick#1945, end to end through the real sidecar: a service whose
    /// calls reach its own route is checked with its one stub on both sides
    /// of each pair, by the same judge as two services. A consumer read as
    /// `any` is unverifiable and says why, never compatible; a consumer that
    /// agrees is compatible; one that disagrees is found by the check and
    /// published as unverifiable, not reported yet.
    #[test]
    #[serial(v2_capture_sidecar)]
    fn a_service_paired_with_itself_is_judged_by_the_same_check() {
        let manifest_dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let sidecar_path = manifest_dir.join("src/sidecar/dist/src/index.js");
        if !sidecar_path.exists() {
            eprintln!("Skipping test: sidecar not built (cd src/sidecar && npm run build)");
            return;
        }
        let root = manifest_dir.join("tests/fixtures/xrepo-corpus-2/orders-engine");
        let sidecar = TypeSidecar::spawn(&sidecar_path).expect("spawn sidecar");
        sidecar.start_init(&root, None);
        sidecar
            .wait_ready(crate::services::type_sidecar::ready_budget())
            .expect("sidecar init");

        let key = OperationKey::http("GET", "/api/items");
        let producer =
            build_manifest_type_alias(&key, ManifestRole::Producer, ManifestTypeKind::Response);
        let literal = |alias: &str, type_text: &str| CaptureAnchor::Literal {
            alias: alias.to_string(),
            type_text: type_text.to_string(),
            anchor_origin: AnchorOrigin::DeterministicInfer,
            source_file: None,
            printed_names: Vec::new(),
            raw_text_read: false,
            absent_body_tolerated: false,
            unread_cause: None,
        };
        let mut anchors = vec![literal(&producer, "{ items: { id: string; }[]; }")];
        let mut manifest = vec![entry(
            key.clone(),
            ManifestRole::Producer,
            ManifestTypeKind::Response,
            &producer,
            "app/api/items/route.ts",
            3,
            ManifestTypeState::Explicit,
        )];
        let consumers = [
            (10, "any"),
            (20, "{ items: { id: string; }[]; }"),
            (30, "{ items: { id: number; }[]; }"),
        ];
        for (line, type_text) in consumers {
            let site = crate::type_manifest::build_site_id(
                "components/list.tsx",
                line,
                &key,
                root.to_str().unwrap(),
            );
            let alias = build_manifest_type_alias_with_site_id(
                &key,
                ManifestRole::Consumer,
                ManifestTypeKind::Response,
                Some(&site),
            );
            anchors.push(literal(&alias, type_text));
            manifest.push(entry(
                key.clone(),
                ManifestRole::Consumer,
                ManifestTypeKind::Response,
                &alias,
                "components/list.tsx",
                line,
                ManifestTypeState::Explicit,
            ));
        }
        let (stub, artifact) = run_capture(
            &sidecar,
            root.to_str().unwrap(),
            "app",
            &anchors,
            &HashMap::new(),
            None,
        )
        .expect("capture");
        let _ = std::fs::remove_dir_all(&stub);
        let all_repo_data = vec![repo("app", None, manifest, Some(artifact))];

        let mut outcomes = run_check(&sidecar, &all_repo_data, &LocalConsumers::new(), None);
        outcomes.sort_by_key(|outcome| outcome.consumer_line);
        // A gate that caught the `any` is stored as unverifiable too.
        let stored = |bucket: VerdictBucket| match bucket {
            VerdictBucket::GateCaughtBakedAny => VerdictBucket::Unverifiable,
            other => other,
        };
        let read: Vec<(u32, &str, &str, VerdictBucket)> = outcomes
            .iter()
            .map(|o| {
                (
                    o.consumer_line,
                    o.producer_service.as_str(),
                    o.consumer_service.as_str(),
                    stored(o.bucket),
                )
            })
            .collect();
        assert_eq!(
            read,
            vec![
                (10, "app", "app", VerdictBucket::Unverifiable),
                (20, "app", "app", VerdictBucket::Compatible),
                (30, "app", "app", VerdictBucket::Unverifiable),
            ],
            "{outcomes:#?}"
        );
        // The mismatch the check found is published as not reported, and
        // says so; what it found stays on the outcome for the run log
        // (carrick#2053) and on neither the half's reason nor its notes.
        let held = &outcomes[2];
        assert_eq!(held.gate.as_deref(), Some("same_service"));
        assert_eq!(
            held.unresolved_reason.as_deref(),
            Some(SAME_SERVICE_MISMATCH_NOT_REPORTED)
        );
        assert!(!held.resolved && held.notes.is_empty() && held.consumer_reads.is_empty());
        let found = held.diagnostic.as_deref().unwrap_or_default();
        assert!(
            found.contains("'id'") && found.contains("string") && found.contains("number"),
            "the outcome names the field the check found: {held:#?}"
        );
        let line = unresolved_pair_line(held).expect("a held-back pair is logged");
        assert!(
            line.contains(SAME_SERVICE_MISMATCH_NOT_REPORTED)
                && line.contains("; what the check found: ")
                && line.contains("'id'")
                && !line.contains('\n'),
            "{line}"
        );
        let stored = stored_response_half(held);
        assert_eq!(stored.reason, None, "a finding is never the stored reason");
        assert!(stored.notes.is_empty(), "{stored:#?}");
        let any = &outcomes[0];
        assert!(!any.resolved);
        assert!(
            any.unresolved_reason
                .as_deref()
                .is_some_and(|reason| !reason.is_empty()),
            "an unverifiable pair says why: {any:#?}"
        );
        assert!(outcomes[1].resolved, "{outcomes:#?}");
    }

    /// carrick#1821: when the check workspace's install fails, every pair the
    /// check would have compared says why, in the installer's own words, not
    /// "sidecar returned an error with no detail". The producer's stub names a
    /// dependency at a directory that does not exist, which the vendored pnpm
    /// refuses before it reaches any registry.
    #[test]
    #[serial(v2_capture_sidecar)]
    fn a_failed_install_reaches_the_pair_in_the_installers_words() {
        let Some((sidecar, _key, mut all_repo_data)) = corpus_pair() else {
            return;
        };
        break_the_install(&mut all_repo_data);

        let outcomes = run_check(&sidecar, &all_repo_data, &LocalConsumers::new(), None);
        assert_eq!(outcomes.len(), 1, "exactly one matched pair");
        assert_reads_the_installers_words(&outcomes[0]);
    }

    /// carrick#1833: a failed install leaves standing every verdict the
    /// capture had already decided. The sidecar still answers one verdict per
    /// pair when its install fails; a pair whose consumer type carries a deep
    /// `any` the pre-gate still refuses (a callable's return, not a declared
    /// open member: carrick#2591) keeps `gate_caught_baked_any`, while the
    /// pair the check would have probed says the install stopped it.
    #[test]
    #[serial(v2_capture_sidecar)]
    fn a_failed_install_keeps_the_verdicts_the_capture_decided() {
        let Some((sidecar, _key, mut all_repo_data)) = corpus_pair_with(&[LiteralPair {
            key: OperationKey::http("GET", "/orders/summary"),
            producer_type: "{ id: string; total: number }",
            consumer_type: "{ id: string; total: () => any }",
        }]) else {
            return;
        };
        break_the_install(&mut all_repo_data);

        let outcomes = run_check(&sidecar, &all_repo_data, &LocalConsumers::new(), None);
        assert_eq!(outcomes.len(), 2, "two matched pairs: {outcomes:?}");
        let outcome_of = |path: &str| {
            outcomes
                .iter()
                .find(|o| o.identity == path)
                .unwrap_or_else(|| panic!("no outcome for {path}: {outcomes:?}"))
        };

        let decided = outcome_of("/orders/summary");
        assert_eq!(
            decided.bucket,
            VerdictBucket::GateCaughtBakedAny,
            "the capture's verdict stands: {decided:?}"
        );
        assert_eq!(decided.gate.as_deref(), Some("capture:consumer:any"));
        let reason = decided.unresolved_reason.as_deref().unwrap_or("");
        assert!(
            reason.contains("'any'") && !reason.contains("install"),
            "the reason is the capture's, not the install's: {reason}"
        );

        assert_reads_the_installers_words(outcome_of("/orders/latest"));
    }

    /// Gives the producer's stub a dependency at a directory that does not
    /// exist, which the vendored pnpm refuses before it reaches any registry.
    fn break_the_install(all_repo_data: &mut [CloudRepoData]) {
        let manifest = all_repo_data[0]
            .capture_stub
            .as_mut()
            .expect("producer artifact")
            .files
            .get_mut("package.json")
            .expect("stub package.json");
        let mut pkg: serde_json::Value = serde_json::from_str(manifest).expect("package.json");
        pkg["dependencies"]["carrick-absent-dependency"] =
            serde_json::json!("file:./does-not-exist");
        *manifest = pkg.to_string();
    }

    /// The pair the install stopped is unverifiable, and says why in the
    /// installer's own words with no scratch path.
    fn assert_reads_the_installers_words(outcome: &PairCheckOutcome) {
        assert_eq!(outcome.bucket, VerdictBucket::Unverifiable, "{outcome:?}");
        let reason = outcome.unresolved_reason.as_deref().unwrap_or("");
        assert!(
            reason.contains("workspace dependency install failed")
                && reason.contains("ERR_PNPM_LINKED_PKG_DIR_NOT_FOUND"),
            "the reason must carry the installer's output: {reason}"
        );
        assert!(!reason.contains("no detail"), "reason: {reason}");
        assert!(
            !reason.contains("/tmp/") && !reason.contains("/private/"),
            "reason leaked a scratch path: {reason}"
        );
    }

    /// carrick#1491, the two-case fixture the ticket requires, end to end
    /// against the real sidecar ($0, no model): a consumer reads
    /// `response.data.x` after (a) a typed call and (b) the same call with no
    /// type argument, on a synthetic client whose envelope carries an `any`
    /// beside its payload.
    ///
    /// Without the retype both pairs stay unverified, which is what a real
    /// scan reported. With it, both are flagged at the read against a
    /// producer returning `{ y }`, and neither against one returning `{ x }`.
    /// The sidecar is scoped to the PRODUCER service when the check runs, as
    /// it is after a monorepo scans its services in turn, so the pass has to
    /// re-scope it to the consumer.
    #[test]
    #[serial(v2_capture_sidecar)]
    fn untyped_consumer_call_is_judged_by_retyping_it() {
        let manifest_dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let sidecar_path = manifest_dir.join("src/sidecar/dist/src/index.js");
        if !sidecar_path.exists() {
            eprintln!("Skipping test: sidecar not built (cd src/sidecar && npm run build)");
            return;
        }
        let fixture = manifest_dir.join("tests/fixtures/retype-http-client");
        let api_root = fixture.join("api").canonicalize().expect("api fixture");
        let web_root = fixture.join("web").canonicalize().expect("web fixture");

        let sidecar = TypeSidecar::spawn(&sidecar_path).expect("spawn sidecar");
        sidecar.start_init(&web_root, None);
        sidecar
            .wait_ready(crate::services::type_sidecar::ready_budget())
            .expect("sidecar init");

        let key = OperationKey::http("POST", "/checkout");
        let producer_alias =
            build_manifest_type_alias(&key, ManifestRole::Producer, ManifestTypeKind::Response);
        let consumer_alias = |line: u32| {
            let site = crate::type_manifest::build_site_id(
                "src/checkout.ts",
                line,
                &key,
                web_root.to_str().unwrap(),
            );
            build_manifest_type_alias_with_site_id(
                &key,
                ManifestRole::Consumer,
                ManifestTypeKind::Response,
                Some(&site),
            )
        };
        let (typed_alias, untyped_alias) = (consumer_alias(6), consumer_alias(11));

        // The consumer's inference requests as a scan builds them: the call's
        // text and line, as the model reports them.
        let file = web_root
            .join("src/checkout.ts")
            .to_string_lossy()
            .into_owned();
        let call = |line: u32, text: &str, alias: &str| InferRequestItem {
            member: None,
            result: None,
            file_path: file.clone(),
            line_number: line,
            span_start: None,
            span_end: None,
            expression_text: Some(text.to_string()),
            expression_line: Some(line),
            infer_kind: InferKind::CallResult,
            alias: Some(alias.to_string()),
            param_name: None,
            route_path: None,
            at_registration: false,
            result_unanswered: false,
            through_call: None,
            handler_lines: None,
            place: None,
        };
        let infer = vec![
            call(6, "api.post<{ x: number }>(\"/checkout\")", &typed_alias),
            call(11, "api.post(\"/checkout\")", &untyped_alias),
        ];
        let inferred = sidecar
            .infer_types(&infer, None)
            .expect("infer")
            .inferred_types
            .unwrap_or_default();
        let consumer_anchors = derive_capture_anchors(
            &[],
            &infer,
            &[],
            &inferred,
            &[typed_alias.clone(), untyped_alias.clone()],
            web_root.to_str().unwrap(),
        );
        let (web_stub, web_artifact) = run_capture(
            &sidecar,
            web_root.to_str().unwrap(),
            "web",
            &consumer_anchors,
            &HashMap::new(),
            None,
        )
        .expect("web capture");
        let _ = std::fs::remove_dir_all(&web_stub);

        // The producer's response, published the way a scan publishes it: the
        // capture's expanded definition.
        let producer = |type_text: &str| {
            let (dir, artifact) = run_capture(
                &sidecar,
                api_root.to_str().unwrap(),
                "api",
                &[CaptureAnchor::Literal {
                    alias: producer_alias.clone(),
                    type_text: type_text.to_string(),
                    anchor_origin: AnchorOrigin::LlmSymbol,
                    source_file: None,
                    printed_names: Vec::new(),
                    raw_text_read: false,
                    absent_body_tolerated: false,
                    unread_cause: None,
                }],
                &HashMap::new(),
                None,
            )
            .expect("api capture");
            let expanded = sidecar
                .resolve_definitions(
                    dir.to_str().unwrap(),
                    &[crate::services::type_sidecar::DefinitionAlias {
                        graphql_root: None,
                        alias: producer_alias.clone(),
                        protocol: ProbeProtocol::Http,
                        type_kind: ManifestTypeKind::Response,
                        side: ManifestRole::Producer,
                        procedure: false,
                    }],
                    None,
                )
                .expect("definitions")
                .remove(0)
                .expanded;
            let _ = std::fs::remove_dir_all(&dir);
            let mut entry = entry(
                key.clone(),
                ManifestRole::Producer,
                ManifestTypeKind::Response,
                &producer_alias,
                "src/checkout.ts",
                1,
                ManifestTypeState::Explicit,
            );
            entry.expanded_definition = Some(expanded);
            vec![
                repo("api", None, vec![entry], Some(artifact)),
                repo(
                    "web",
                    None,
                    vec![
                        entry_for(&key, &typed_alias, 6),
                        entry_for(&key, &untyped_alias, 11),
                    ],
                    Some(web_artifact.clone()),
                ),
            ]
        };
        fn entry_for(key: &OperationKey, alias: &str, line: u32) -> TypeManifestEntry {
            entry(
                key.clone(),
                ManifestRole::Consumer,
                ManifestTypeKind::Response,
                alias,
                "src/checkout.ts",
                line,
                ManifestTypeState::Unknown,
            )
        }
        let local = LocalConsumers::from([(
            "web".to_string(),
            LocalConsumer {
                root: web_root.clone(),
                tsconfig: None,
                calls: consumer_call_locators(&infer),
            },
        )]);
        let by_line = |outcomes: &[PairCheckOutcome]| -> BTreeMap<u32, PairCheckOutcome> {
            outcomes
                .iter()
                .map(|o| (o.consumer_line, o.clone()))
                .collect()
        };

        let returns_y = producer("{ y: number }");

        // Control: no retype. Neither pair is established, which is the miss.
        let control = by_line(&run_check(
            &sidecar,
            &returns_y,
            &LocalConsumers::new(),
            None,
        ));
        assert_eq!(control.len(), 2, "{control:#?}");
        for (line, outcome) in &control {
            assert!(
                !outcome.resolved && outcome.bucket != VerdictBucket::Incompatible,
                "line {line} is unverified without the retype: {outcome:#?}"
            );
        }
        // Why the TYPED call was unverified too: with no wrapper rule, its
        // inferred type is the client's whole envelope, whose request-data
        // parameter defaults to `any`, so it cannot anchor a literal and the
        // capture re-reads the envelope. An installed client stops at the
        // capture pre-gate on that member; this fixture's ambient client
        // decays whole. Either way it is the consumer's `any`.
        let typed_gate = control[&6].gate.as_deref().unwrap_or_default();
        assert!(typed_gate.ends_with("consumer:any"), "{:#?}", control[&6]);
        // The untyped call only ever reads members off its result, so the
        // inferrer abstains (carrick#1375) and the consumer is `unknown`.
        assert_eq!(control[&11].gate.as_deref(), Some("consumer:unknown"));

        // A monorepo scans its services in turn; the sidecar is left on the
        // last one, not on the consumer.
        sidecar.start_init(&api_root, None);
        sidecar
            .wait_ready(crate::services::type_sidecar::ready_budget())
            .expect("re-init");

        let flagged = by_line(&run_check(&sidecar, &returns_y, &local, None));
        for line in [6, 11] {
            let outcome = &flagged[&line];
            assert_eq!(outcome.bucket, VerdictBucket::Incompatible, "{outcome:#?}");
            assert!(
                outcome.resolved,
                "a retyped verdict is a fact: {outcome:#?}"
            );
            assert_eq!(outcome.unresolved_reason, None);
            assert_eq!(outcome.gate.as_deref(), Some("retype:consumer"));
            let diagnostic = outcome.diagnostic.as_deref().unwrap_or_default();
            assert!(
                diagnostic.contains(&format!("src/checkout.ts:{}:", line + 1))
                    && diagnostic.contains("Property 'x' does not exist"),
                "the read of the missing field is named at its line: {diagnostic}"
            );
            assert!(outcome.notes.iter().any(|n| n == RETYPE_NOTE));
        }

        // A consumer whose own capture degraded has no surface at all, so the
        // pair never reaches a probe. Its file is still on disk, and the
        // retype still reads it.
        let mut no_surface = returns_y.clone();
        no_surface[1].capture_stub = None;
        let degraded = by_line(&run_check(&sidecar, &no_surface, &local, None));
        for line in [6, 11] {
            assert_eq!(
                degraded[&line].bucket,
                VerdictBucket::Incompatible,
                "{:#?}",
                degraded[&line]
            );
        }

        let returns_x = producer("{ x: number }");
        let agreed = by_line(&run_check(&sidecar, &returns_x, &local, None));
        for line in [6, 11] {
            let outcome = &agreed[&line];
            assert_eq!(outcome.bucket, VerdictBucket::Compatible, "{outcome:#?}");
            assert!(outcome.resolved, "{outcome:#?}");
            assert_eq!(outcome.diagnostic, None);
        }
    }

    /// carrick#1516, end to end against the real sidecar ($0, no model): a
    /// producer whose handler maps rows to `scope: 'specific' | 'all'`, which
    /// TypeScript infers as `scope: string`, and an untyped consumer that hands
    /// the response to a setter declaring the literal union.
    ///
    /// The inference reads the handler twice, the capture keeps both readings,
    /// the definitions pass publishes the unwidened one beside the expanded
    /// definition, and the retype files the pair as the producer's type being
    /// wider than what it sends. Without the reading the same pair is
    /// incompatible, which is what a real scan reported.
    #[test]
    #[serial(v2_capture_sidecar)]
    fn producer_type_wider_than_its_handler_returns_is_its_own_class() {
        let manifest_dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let sidecar_path = manifest_dir.join("src/sidecar/dist/src/index.js");
        if !sidecar_path.exists() {
            eprintln!("Skipping test: sidecar not built (cd src/sidecar && npm run build)");
            return;
        }
        let fixture = manifest_dir.join("tests/fixtures/producer-wider");
        let api_root = fixture.join("api").canonicalize().expect("api fixture");
        let web_root = fixture.join("web").canonicalize().expect("web fixture");

        let sidecar = TypeSidecar::spawn(&sidecar_path).expect("spawn sidecar");
        sidecar.start_init(&api_root, None);
        sidecar
            .wait_ready(crate::services::type_sidecar::ready_budget())
            .expect("sidecar init");

        let key = OperationKey::http("GET", "/holidays");
        let producer_alias =
            build_manifest_type_alias(&key, ManifestRole::Producer, ManifestTypeKind::Response);
        let producer_infer = vec![InferRequestItem {
            member: None,
            result: None,
            file_path: api_root
                .join("src/routes.ts")
                .to_string_lossy()
                .into_owned(),
            line_number: 6,
            span_start: None,
            span_end: None,
            expression_text: None,
            expression_line: None,
            infer_kind: InferKind::ResponseBody,
            alias: Some(producer_alias.clone()),
            param_name: None,
            route_path: None,
            at_registration: false,
            result_unanswered: false,
            through_call: None,
            handler_lines: None,
            place: None,
        }];
        let inferred = sidecar
            .infer_types(&producer_infer, None)
            .expect("infer")
            .inferred_types
            .unwrap_or_default();
        assert_eq!(inferred.len(), 1, "{inferred:#?}");
        assert!(
            inferred[0].type_string.contains("scope: string"),
            "{inferred:#?}"
        );
        let unwidened = inferred[0]
            .unwidened_type_string
            .clone()
            .unwrap_or_default();
        assert!(
            unwidened.contains("scope: \"all\" | \"specific\""),
            "{inferred:#?}"
        );

        let producer_anchors = derive_capture_anchors(
            &[],
            &producer_infer,
            &[],
            &inferred,
            std::slice::from_ref(&producer_alias),
            api_root.to_str().unwrap(),
        );
        let (api_stub, api_artifact) = run_capture(
            &sidecar,
            api_root.to_str().unwrap(),
            "api",
            &producer_anchors,
            &HashMap::new(),
            None,
        )
        .expect("api capture");
        let mut api = repo(
            "api",
            None,
            vec![entry(
                key.clone(),
                ManifestRole::Producer,
                ManifestTypeKind::Response,
                &producer_alias,
                "src/routes.ts",
                6,
                ManifestTypeState::Implicit,
            )],
            Some(api_artifact),
        );
        crate::engine::resolve_per_endpoint_definitions(
            &sidecar,
            &mut api,
            &api_stub,
            &|_| false,
            &Default::default(),
        );
        let _ = std::fs::remove_dir_all(&api_stub);
        let published = api.type_manifest.as_ref().unwrap()[0].clone();
        assert!(
            published
                .expanded_definition
                .as_deref()
                .is_some_and(|t| t.contains("scope: string")),
            "the published type is the compiler's inference: {published:#?}"
        );
        assert!(
            published
                .unwidened_definition
                .as_deref()
                .is_some_and(|t| t.contains("scope: \"all\" | \"specific\"")),
            "the handler's own return rides beside it: {published:#?}"
        );

        // The consumer, scanned in the same run.
        sidecar.start_init(&web_root, None);
        sidecar
            .wait_ready(crate::services::type_sidecar::ready_budget())
            .expect("re-init");
        let site = crate::type_manifest::build_site_id(
            "src/holidays.ts",
            13,
            &key,
            web_root.to_str().unwrap(),
        );
        let consumer_alias = build_manifest_type_alias_with_site_id(
            &key,
            ManifestRole::Consumer,
            ManifestTypeKind::Response,
            Some(&site),
        );
        let consumer_infer = vec![InferRequestItem {
            member: None,
            result: None,
            file_path: web_root
                .join("src/holidays.ts")
                .to_string_lossy()
                .into_owned(),
            line_number: 13,
            span_start: None,
            span_end: None,
            expression_text: Some("api.get(\"/holidays\")".to_string()),
            expression_line: Some(13),
            infer_kind: InferKind::CallResult,
            alias: Some(consumer_alias.clone()),
            param_name: None,
            route_path: None,
            at_registration: false,
            result_unanswered: false,
            through_call: None,
            handler_lines: None,
            place: None,
        }];
        let consumer_inferred = sidecar
            .infer_types(&consumer_infer, None)
            .expect("infer")
            .inferred_types
            .unwrap_or_default();
        let consumer_anchors = derive_capture_anchors(
            &[],
            &consumer_infer,
            &[],
            &consumer_inferred,
            std::slice::from_ref(&consumer_alias),
            web_root.to_str().unwrap(),
        );
        let (web_stub, web_artifact) = run_capture(
            &sidecar,
            web_root.to_str().unwrap(),
            "web",
            &consumer_anchors,
            &HashMap::new(),
            None,
        )
        .expect("web capture");
        let _ = std::fs::remove_dir_all(&web_stub);
        let web = repo(
            "web",
            None,
            vec![entry(
                key.clone(),
                ManifestRole::Consumer,
                ManifestTypeKind::Response,
                &consumer_alias,
                "src/holidays.ts",
                13,
                ManifestTypeState::Unknown,
            )],
            Some(web_artifact),
        );
        let local = LocalConsumers::from([(
            "web".to_string(),
            LocalConsumer {
                root: web_root.clone(),
                tsconfig: None,
                calls: consumer_call_locators(&consumer_infer),
            },
        )]);

        let outcomes = run_check(&sidecar, &[api.clone(), web.clone()], &local, None);
        assert_eq!(outcomes.len(), 1, "{outcomes:#?}");
        let outcome = &outcomes[0];
        assert_eq!(outcome.bucket, VerdictBucket::ProducerWider, "{outcome:#?}");
        assert!(outcome.resolved, "{outcome:#?}");
        assert_eq!(outcome.diagnostic, None);
        let note = outcome
            .notes
            .iter()
            .find(|n| n.starts_with(PRODUCER_WIDER_NOTE))
            .unwrap_or_else(|| panic!("the drift is stated: {outcome:#?}"));
        assert!(
            note.contains("src/holidays.ts:14:") && note.contains("scope"),
            "the note names where the declared type fails: {note}"
        );

        // Control: the same pair with no reading published is a mismatch.
        let mut widened_only = api.clone();
        widened_only.type_manifest.as_mut().unwrap()[0].unwidened_definition = None;
        let control = run_check(&sidecar, &[widened_only, web], &local, None);
        assert_eq!(
            control[0].bucket,
            VerdictBucket::Incompatible,
            "{control:#?}"
        );
    }

    /// carrick#1493: a consumer that calls `fetch` and reads the body with
    /// `res.json()` is judged through capture, check_v2 and the retype, end to
    /// end against the real sidecar ($0, no model).
    ///
    /// `fetch` takes no type argument and returns a typed `Response`, so the
    /// retype used to abstain on the call. The payload is the body read on
    /// its binding, and that read is what now carries the producer's type:
    /// a read of a field the producer does not return is flagged at its
    /// line, and one it does return is compatible.
    #[test]
    #[serial(v2_capture_sidecar)]
    fn fetch_body_read_is_judged_by_retyping_it() {
        let manifest_dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let sidecar_path = manifest_dir.join("src/sidecar/dist/src/index.js");
        if !sidecar_path.exists() {
            eprintln!("Skipping test: sidecar not built (cd src/sidecar && npm run build)");
            return;
        }
        let api_root = manifest_dir
            .join("tests/fixtures/retype-http-client/api")
            .canonicalize()
            .expect("api fixture");
        let web_dir = tempfile::tempdir().unwrap();
        let web_root = web_dir.path().canonicalize().unwrap();
        std::fs::create_dir_all(web_root.join("src")).unwrap();
        std::fs::write(
            web_root.join("tsconfig.json"),
            r#"{"compilerOptions":{"strict":true,"target":"es2022","module":"esnext","moduleResolution":"bundler","lib":["es2022","dom"],"skipLibCheck":true},"include":["src"]}"#,
        )
        .unwrap();
        // Line numbers are read off this text; keep the two in step.
        std::fs::write(
            web_root.join("src/checkout.ts"),
            "export async function loadCheckout(): Promise<number> {\n  \
             const res = await fetch(\"/checkout\");\n  \
             const body = await res.json();\n  \
             console.log(body.x);\n\
             }\n",
        )
        .unwrap();
        let (call_line, read_line) = (2, 4);

        let sidecar = TypeSidecar::spawn(&sidecar_path).expect("spawn sidecar");
        sidecar.start_init(&web_root, None);
        sidecar
            .wait_ready(crate::services::type_sidecar::ready_budget())
            .expect("sidecar init");

        let key = OperationKey::http("POST", "/checkout");
        let producer_alias =
            build_manifest_type_alias(&key, ManifestRole::Producer, ManifestTypeKind::Response);
        let site = crate::type_manifest::build_site_id(
            "src/checkout.ts",
            call_line,
            &key,
            web_root.to_str().unwrap(),
        );
        let consumer_alias = build_manifest_type_alias_with_site_id(
            &key,
            ManifestRole::Consumer,
            ManifestTypeKind::Response,
            Some(&site),
        );
        let infer = vec![InferRequestItem {
            member: None,
            result: None,
            file_path: web_root
                .join("src/checkout.ts")
                .to_string_lossy()
                .into_owned(),
            line_number: call_line,
            span_start: None,
            span_end: None,
            expression_text: Some("fetch(\"/checkout\")".to_string()),
            expression_line: Some(call_line),
            infer_kind: InferKind::CallResult,
            alias: Some(consumer_alias.clone()),
            param_name: None,
            route_path: None,
            at_registration: false,
            result_unanswered: false,
            through_call: None,
            handler_lines: None,
            place: None,
        }];
        let inferred = sidecar
            .infer_types(&infer, None)
            .expect("infer")
            .inferred_types
            .unwrap_or_default();
        let consumer_anchors = derive_capture_anchors(
            &[],
            &infer,
            &[],
            &inferred,
            std::slice::from_ref(&consumer_alias),
            web_root.to_str().unwrap(),
        );
        let (web_stub, web_artifact) = run_capture(
            &sidecar,
            web_root.to_str().unwrap(),
            "web",
            &consumer_anchors,
            &HashMap::new(),
            None,
        )
        .expect("web capture");
        let _ = std::fs::remove_dir_all(&web_stub);

        let producer = |type_text: &str| {
            let (dir, artifact) = run_capture(
                &sidecar,
                api_root.to_str().unwrap(),
                "api",
                &[CaptureAnchor::Literal {
                    alias: producer_alias.clone(),
                    type_text: type_text.to_string(),
                    anchor_origin: AnchorOrigin::LlmSymbol,
                    source_file: None,
                    printed_names: Vec::new(),
                    raw_text_read: false,
                    absent_body_tolerated: false,
                    unread_cause: None,
                }],
                &HashMap::new(),
                None,
            )
            .expect("api capture");
            let expanded = sidecar
                .resolve_definitions(
                    dir.to_str().unwrap(),
                    &[crate::services::type_sidecar::DefinitionAlias {
                        graphql_root: None,
                        alias: producer_alias.clone(),
                        protocol: ProbeProtocol::Http,
                        type_kind: ManifestTypeKind::Response,
                        side: ManifestRole::Producer,
                        procedure: false,
                    }],
                    None,
                )
                .expect("definitions")
                .remove(0)
                .expanded;
            let _ = std::fs::remove_dir_all(&dir);
            let mut producer_entry = entry(
                key.clone(),
                ManifestRole::Producer,
                ManifestTypeKind::Response,
                &producer_alias,
                "src/checkout.ts",
                1,
                ManifestTypeState::Explicit,
            );
            producer_entry.expanded_definition = Some(expanded);
            vec![
                repo("api", None, vec![producer_entry], Some(artifact)),
                repo(
                    "web",
                    None,
                    vec![entry(
                        key.clone(),
                        ManifestRole::Consumer,
                        ManifestTypeKind::Response,
                        &consumer_alias,
                        "src/checkout.ts",
                        call_line,
                        ManifestTypeState::Unknown,
                    )],
                    Some(web_artifact.clone()),
                ),
            ]
        };
        let local = LocalConsumers::from([(
            "web".to_string(),
            LocalConsumer {
                root: web_root.clone(),
                tsconfig: None,
                calls: consumer_call_locators(&infer),
            },
        )]);
        let only = |outcomes: Vec<PairCheckOutcome>| -> PairCheckOutcome {
            assert_eq!(outcomes.len(), 1, "{outcomes:#?}");
            outcomes.into_iter().next().unwrap()
        };

        let returns_y = producer("{ y: number }");

        // Control: no retype. The body read is `any`, so nothing is compared.
        let control = only(run_check(
            &sidecar,
            &returns_y,
            &LocalConsumers::new(),
            None,
        ));
        assert!(
            !control.resolved && control.bucket != VerdictBucket::Incompatible,
            "unverified without the retype: {control:#?}"
        );

        let flagged = only(run_check(&sidecar, &returns_y, &local, None));
        assert_eq!(flagged.bucket, VerdictBucket::Incompatible, "{flagged:#?}");
        assert!(flagged.resolved, "{flagged:#?}");
        assert_eq!(flagged.gate.as_deref(), Some("retype:consumer"));
        let diagnostic = flagged.diagnostic.as_deref().unwrap_or_default();
        assert!(
            diagnostic.contains(&format!("src/checkout.ts:{read_line}:"))
                && diagnostic.contains("Property 'x' does not exist"),
            "the read of the missing field is named at its line: {diagnostic}"
        );

        let agreed = only(run_check(
            &sidecar,
            &producer("{ x: number }"),
            &local,
            None,
        ));
        assert_eq!(agreed.bucket, VerdictBucket::Compatible, "{agreed:#?}");
        assert!(agreed.resolved, "{agreed:#?}");
        assert_eq!(agreed.diagnostic, None);
    }

    /// carrick#1842: a consumer that reads the body with `res.text()` states
    /// no structural contract, end to end against the real sidecar ($0, no
    /// model). The inferrer marks the `string` it publishes, the mark rides
    /// the literal anchor into the stub's record, and the check reads the pair
    /// unverifiable rather than comparing `string` with the producer's object.
    /// The retype does not reopen it. Without the mark the same pair is the
    /// false incompatible the ticket reports.
    #[test]
    #[serial(v2_capture_sidecar)]
    fn a_body_read_as_raw_text_is_not_judged_against_a_json_body() {
        let manifest_dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let sidecar_path = manifest_dir.join("src/sidecar/dist/src/index.js");
        if !sidecar_path.exists() {
            eprintln!("Skipping test: sidecar not built (cd src/sidecar && npm run build)");
            return;
        }
        let api_root = manifest_dir
            .join("tests/fixtures/retype-http-client/api")
            .canonicalize()
            .expect("api fixture");
        let web_dir = tempfile::tempdir().unwrap();
        let web_root = web_dir.path().canonicalize().unwrap();
        std::fs::create_dir_all(web_root.join("src")).unwrap();
        std::fs::write(
            web_root.join("tsconfig.json"),
            r#"{"compilerOptions":{"strict":true,"target":"es2022","module":"esnext","moduleResolution":"bundler","lib":["es2022","dom"],"skipLibCheck":true},"include":["src"]}"#,
        )
        .unwrap();
        // Line numbers are read off this text; keep the two in step.
        std::fs::write(
            web_root.join("src/ping.ts"),
            "export async function ping(): Promise<string> {\n  \
             const res = await fetch(\"/ping\");\n  \
             return res.text();\n\
             }\n",
        )
        .unwrap();
        let call_line = 2;

        let sidecar = TypeSidecar::spawn(&sidecar_path).expect("spawn sidecar");
        sidecar.start_init(&web_root, None);
        sidecar
            .wait_ready(crate::services::type_sidecar::ready_budget())
            .expect("sidecar init");

        let key = OperationKey::http("POST", "/ping");
        let producer_alias =
            build_manifest_type_alias(&key, ManifestRole::Producer, ManifestTypeKind::Response);
        let site = crate::type_manifest::build_site_id(
            "src/ping.ts",
            call_line,
            &key,
            web_root.to_str().unwrap(),
        );
        let consumer_alias = build_manifest_type_alias_with_site_id(
            &key,
            ManifestRole::Consumer,
            ManifestTypeKind::Response,
            Some(&site),
        );
        let infer = vec![InferRequestItem {
            member: None,
            result: None,
            file_path: web_root.join("src/ping.ts").to_string_lossy().into_owned(),
            line_number: call_line,
            span_start: None,
            span_end: None,
            expression_text: Some("fetch(\"/ping\")".to_string()),
            expression_line: Some(call_line),
            infer_kind: InferKind::CallResult,
            alias: Some(consumer_alias.clone()),
            param_name: None,
            route_path: None,
            at_registration: false,
            result_unanswered: false,
            through_call: None,
            handler_lines: None,
            place: None,
        }];
        let inferred = sidecar
            .infer_types(&infer, None)
            .expect("infer")
            .inferred_types
            .unwrap_or_default();
        assert_eq!(inferred.len(), 1, "{inferred:#?}");
        assert_eq!(inferred[0].type_string.trim(), "string", "{inferred:#?}");
        assert!(inferred[0].raw_text_read, "{inferred:#?}");

        let (api_stub, api_artifact) = run_capture(
            &sidecar,
            api_root.to_str().unwrap(),
            "api",
            &[CaptureAnchor::Literal {
                alias: producer_alias.clone(),
                type_text: "{ ok: boolean }".to_string(),
                anchor_origin: AnchorOrigin::LlmSymbol,
                source_file: None,
                printed_names: Vec::new(),
                raw_text_read: false,
                absent_body_tolerated: false,
                unread_cause: None,
            }],
            &HashMap::new(),
            None,
        )
        .expect("api capture");
        let _ = std::fs::remove_dir_all(&api_stub);
        let api = repo(
            "api",
            None,
            vec![entry(
                key.clone(),
                ManifestRole::Producer,
                ManifestTypeKind::Response,
                &producer_alias,
                "src/routes.ts",
                1,
                ManifestTypeState::Explicit,
            )],
            Some(api_artifact),
        );
        let web = |inferred: &[crate::services::type_sidecar::InferredType]| {
            let anchors = derive_capture_anchors(
                &[],
                &infer,
                &[],
                inferred,
                std::slice::from_ref(&consumer_alias),
                web_root.to_str().unwrap(),
            );
            let (dir, artifact) = run_capture(
                &sidecar,
                web_root.to_str().unwrap(),
                "web",
                &anchors,
                &HashMap::new(),
                None,
            )
            .expect("web capture");
            let _ = std::fs::remove_dir_all(&dir);
            repo(
                "web",
                None,
                vec![entry(
                    key.clone(),
                    ManifestRole::Consumer,
                    ManifestTypeKind::Response,
                    &consumer_alias,
                    "src/ping.ts",
                    call_line,
                    ManifestTypeState::Implicit,
                )],
                Some(artifact),
            )
        };
        let local = LocalConsumers::from([(
            "web".to_string(),
            LocalConsumer {
                root: web_root.clone(),
                tsconfig: None,
                calls: consumer_call_locators(&infer),
            },
        )]);
        let only = |outcomes: Vec<PairCheckOutcome>| -> PairCheckOutcome {
            assert_eq!(outcomes.len(), 1, "{outcomes:#?}");
            outcomes.into_iter().next().unwrap()
        };

        let text = only(run_check(
            &sidecar,
            &[api.clone(), web(&inferred)],
            &local,
            None,
        ));
        assert_eq!(text.bucket, VerdictBucket::Unverifiable, "{text:#?}");
        assert_eq!(text.gate.as_deref(), Some("consumer:text"), "{text:#?}");
        assert!(!text.resolved, "{text:#?}");

        // Control: the same read with no mark is compared, and reads as the
        // false incompatible the ticket reports.
        let mut unmarked = inferred.clone();
        unmarked[0].raw_text_read = false;
        let control = only(run_check(&sidecar, &[api, web(&unmarked)], &local, None));
        assert_eq!(control.bucket, VerdictBucket::Incompatible, "{control:#?}");
    }

    /// carrick#2054, end to end against the real sidecar ($0, no model): a
    /// route whose handler answers a different body for each value of a
    /// request field is judged, at each call, against the body the call's
    /// stated value selects. The producer's inference reads the modes, the
    /// capture publishes each case, the definitions pass writes the case
    /// texts onto the manifest, and the check probes (or the retype states)
    /// the case. A call that states no value reads unverifiable with the
    /// reason, never incompatible. A union no request read decides is judged
    /// as before.
    #[test]
    #[serial(v2_capture_sidecar)]
    fn a_moded_response_is_judged_against_the_case_each_call_states() {
        use crate::services::type_sidecar::MessageSource;
        let manifest_dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let sidecar_path = manifest_dir.join("src/sidecar/dist/src/index.js");
        if !sidecar_path.exists() {
            eprintln!("Skipping test: sidecar not built (cd src/sidecar && npm run build)");
            return;
        }
        let tsconfig = r#"{"compilerOptions":{"strict":true,"target":"es2022","module":"esnext","moduleResolution":"bundler","lib":["es2022","dom"],"skipLibCheck":true},"include":["src"]}"#;
        let api_dir = tempfile::tempdir().unwrap();
        let api_root = api_dir.path().canonicalize().unwrap();
        std::fs::create_dir_all(api_root.join("src")).unwrap();
        std::fs::write(api_root.join("tsconfig.json"), tsconfig).unwrap();
        // Line numbers are read off these texts; keep the two in step.
        std::fs::write(
            api_root.join("src/routes.ts"),
            "declare const flags: { beta: boolean };\n\
             export async function getItems(req: Request) {\n  \
             const mode = new URL(req.url).searchParams.get('mode');\n  \
             if (mode === 'a') return Response.json({ x: 1 });\n  \
             return Response.json({ y: 'z' });\n\
             }\n\
             export async function postItems(req: Request) {\n  \
             const { kind } = await req.json();\n  \
             switch (kind) {\n    \
             case 'p':\n    \
             case 'q':\n      \
             return Response.json({ p: true });\n    \
             case 'r':\n      \
             return Response.json({ r: 1 });\n    \
             default:\n      \
             return Response.json({ n: 0 });\n  \
             }\n\
             }\n\
             export async function getState() {\n  \
             if (flags.beta) return Response.json({ x: 1 });\n  \
             return Response.json({ y: 'z' });\n\
             }\n",
        )
        .unwrap();
        let web_dir = tempfile::tempdir().unwrap();
        let web_root = web_dir.path().canonicalize().unwrap();
        std::fs::create_dir_all(web_root.join("src")).unwrap();
        std::fs::write(web_root.join("tsconfig.json"), tsconfig).unwrap();
        std::fs::write(
            web_root.join("src/client.ts"),
            "export async function typedOnA() {\n  \
             const res = await fetch(\"/api/items?mode=a\");\n  \
             return (await res.json()) as { x: number };\n\
             }\n\
             export async function readsYOnA() {\n  \
             const res = await fetch(\"/api/items?mode=a\");\n  \
             const body = await res.json();\n  \
             console.log(body.y);\n\
             }\n\
             export async function readsYOnB() {\n  \
             const res = await fetch(\"/api/items?mode=b\");\n  \
             const body = await res.json();\n  \
             console.log(body.y);\n\
             }\n\
             export async function readsXUnstated() {\n  \
             const res = await fetch(\"/api/items\");\n  \
             const body = await res.json();\n  \
             console.log(body.x);\n\
             }\n\
             export async function postsR() {\n  \
             const res = await fetch(\"/api/items\", { method: \"POST\", body: JSON.stringify({ kind: \"r\" }) });\n  \
             const body = await res.json();\n  \
             console.log(body.r);\n\
             }\n\
             export async function readsXOnState() {\n  \
             const res = await fetch(\"/api/state\");\n  \
             const body = await res.json();\n  \
             console.log(body.x);\n\
             }\n",
        )
        .unwrap();

        // ---- the producer: inferred, captured, its definitions resolved ----
        let api_sidecar = TypeSidecar::spawn(&sidecar_path).expect("spawn sidecar");
        api_sidecar.start_init(&api_root, None);
        api_sidecar
            .wait_ready(crate::services::type_sidecar::ready_budget())
            .expect("api init");
        let items = OperationKey::http("GET", "/api/items");
        let post_items = OperationKey::http("POST", "/api/items");
        let state = OperationKey::http("GET", "/api/state");
        let routes = [(&items, 2u32), (&post_items, 7), (&state, 20)];
        let producer_alias = |key: &OperationKey| {
            build_manifest_type_alias(key, ManifestRole::Producer, ManifestTypeKind::Response)
        };
        let routes_file = api_root
            .join("src/routes.ts")
            .to_string_lossy()
            .into_owned();
        let api_infer: Vec<InferRequestItem> = routes
            .iter()
            .map(|(key, line)| InferRequestItem {
                member: None,
                result: None,
                file_path: routes_file.clone(),
                line_number: *line,
                span_start: None,
                span_end: None,
                expression_text: None,
                expression_line: None,
                infer_kind: InferKind::ResponseBody,
                alias: Some(producer_alias(key)),
                param_name: None,
                route_path: None,
                at_registration: false,
                result_unanswered: false,
                through_call: None,
                handler_lines: None,
                place: None,
            })
            .collect();
        let api_inferred = api_sidecar
            .infer_types(&api_infer, None)
            .expect("infer")
            .inferred_types
            .unwrap_or_default();
        let modes_of = |key: &OperationKey| {
            api_inferred
                .iter()
                .find(|inf| inf.alias == producer_alias(key))
                .and_then(|inf| inf.response_modes.clone())
        };
        assert!(modes_of(&items).is_some(), "{api_inferred:#?}");
        assert!(modes_of(&post_items).is_some(), "{api_inferred:#?}");
        assert_eq!(
            modes_of(&state),
            None,
            "a server-state branch reads no mode"
        );

        let mut api_manifest: Vec<TypeManifestEntry> = routes
            .iter()
            .map(|(key, line)| {
                entry(
                    (*key).clone(),
                    ManifestRole::Producer,
                    ManifestTypeKind::Response,
                    &producer_alias(key),
                    "src/routes.ts",
                    *line,
                    ManifestTypeState::Unknown,
                )
            })
            .collect();
        let api_aliases: Vec<String> = api_manifest.iter().map(|e| e.type_alias.clone()).collect();
        let anchors = derive_capture_anchors(
            &[],
            &api_infer,
            &[],
            &api_inferred,
            &api_aliases,
            api_root.to_str().unwrap(),
        );
        crate::engine::stamp_response_modes(&mut api_manifest, &api_inferred);
        let (api_stub, api_artifact) = run_capture(
            &api_sidecar,
            api_root.to_str().unwrap(),
            "api",
            &anchors,
            &HashMap::new(),
            None,
        )
        .expect("api capture");
        let records = crate::engine::read_capture_records(&api_stub);
        let aliases = crate::engine::aliases_to_resolve(&api_manifest, &records, &[]);
        let resolved = api_sidecar
            .resolve_definitions(api_stub.to_str().unwrap(), &aliases, None)
            .expect("definitions");
        crate::engine::apply_resolved_definitions(&mut api_manifest, resolved, &records);
        let _ = std::fs::remove_dir_all(&api_stub);
        let items_modes = api_manifest[0].response_modes.clone().expect("modes");
        assert!(
            items_modes.cases.iter().all(|case| case.expanded.is_some()),
            "every case is published: {items_modes:#?}"
        );
        assert_eq!(api_manifest[2].response_modes, None);
        drop(api_sidecar);

        // ---- the consumer: one call per row of the ticket's table ----
        let web_sidecar = TypeSidecar::spawn(&sidecar_path).expect("spawn sidecar");
        web_sidecar.start_init(&web_root, None);
        web_sidecar
            .wait_ready(crate::services::type_sidecar::ready_budget())
            .expect("web init");
        // (operation, line, call expression, body literals)
        type Call<'a> = (&'a OperationKey, u32, &'a str, &'a [(&'a str, &'a str)]);
        let calls: [Call; 6] = [
            (&items, 2, "fetch(\"/api/items?mode=a\")", &[]),
            (&items, 6, "fetch(\"/api/items?mode=a\")", &[]),
            (&items, 11, "fetch(\"/api/items?mode=b\")", &[]),
            (&items, 16, "fetch(\"/api/items\")", &[]),
            (
                &post_items,
                21,
                "fetch(\"/api/items\", { method: \"POST\", body: JSON.stringify({ kind: \"r\" }) })",
                &[("kind", "r")],
            ),
            (&state, 26, "fetch(\"/api/state\")", &[]),
        ];
        let client_file = web_root
            .join("src/client.ts")
            .to_string_lossy()
            .into_owned();
        let consumer_alias = |key: &OperationKey, line: u32| {
            let site = crate::type_manifest::build_site_id(
                "src/client.ts",
                line,
                key,
                web_root.to_str().unwrap(),
            );
            build_manifest_type_alias_with_site_id(
                key,
                ManifestRole::Consumer,
                ManifestTypeKind::Response,
                Some(&site),
            )
        };
        let web_infer: Vec<InferRequestItem> = calls
            .iter()
            .map(|(key, line, text, _)| InferRequestItem {
                member: None,
                result: None,
                file_path: client_file.clone(),
                line_number: *line,
                span_start: None,
                span_end: None,
                expression_text: Some((*text).to_string()),
                expression_line: Some(*line),
                infer_kind: InferKind::CallResult,
                alias: Some(consumer_alias(key, *line)),
                param_name: None,
                route_path: None,
                at_registration: false,
                result_unanswered: false,
                through_call: None,
                handler_lines: None,
                place: None,
            })
            .collect();
        let web_inferred = web_sidecar
            .infer_types(&web_infer, None)
            .expect("infer")
            .inferred_types
            .unwrap_or_default();
        let web_aliases: Vec<String> = web_infer.iter().filter_map(|i| i.alias.clone()).collect();
        let web_anchors = derive_capture_anchors(
            &[],
            &web_infer,
            &[],
            &web_inferred,
            &web_aliases,
            web_root.to_str().unwrap(),
        );
        let (web_stub, web_artifact) = run_capture(
            &web_sidecar,
            web_root.to_str().unwrap(),
            "web",
            &web_anchors,
            &HashMap::new(),
            None,
        )
        .expect("web capture");
        let _ = std::fs::remove_dir_all(&web_stub);
        let web_manifest: Vec<TypeManifestEntry> = calls
            .iter()
            .map(|(key, line, text, body)| {
                let mut consumer = entry(
                    (*key).clone(),
                    ManifestRole::Consumer,
                    ManifestTypeKind::Response,
                    &consumer_alias(key, *line),
                    "src/client.ts",
                    *line,
                    ManifestTypeState::Implicit,
                );
                let target = text
                    .trim_start_matches("fetch(\"")
                    .split('"')
                    .next()
                    .unwrap_or_default();
                let query = crate::engine::stated_query(target);
                if !query.is_empty() {
                    consumer.stated_values.insert(MessageSource::Query, query);
                }
                if !body.is_empty() {
                    consumer.stated_values.insert(
                        MessageSource::Body,
                        body.iter()
                            .map(|(k, v)| (k.to_string(), v.to_string()))
                            .collect(),
                    );
                }
                consumer
            })
            .collect();
        let local = LocalConsumers::from([(
            "web".to_string(),
            LocalConsumer {
                root: web_root.clone(),
                tsconfig: None,
                calls: consumer_call_locators(&web_infer),
            },
        )]);
        let repos = [
            repo("api", None, api_manifest, Some(api_artifact)),
            repo("web", None, web_manifest, Some(web_artifact)),
        ];
        let outcomes = run_check(&web_sidecar, &repos, &local, None);
        let at = |line: u32| -> &PairCheckOutcome {
            outcomes
                .iter()
                .find(|o| o.consumer_line == line)
                .unwrap_or_else(|| panic!("no outcome at line {line}: {outcomes:#?}"))
        };
        let verdicts: Vec<(u32, VerdictBucket, Option<&str>)> = calls
            .iter()
            .map(|(_, line, _, _)| (*line, at(*line).bucket, at(*line).gate.as_deref()))
            .collect();
        eprintln!("{verdicts:#?}");

        // `?mode=a`, typed `{ x: number }`: the check probes the case.
        assert_eq!(at(2).bucket, VerdictBucket::Compatible, "{:#?}", at(2));
        // `?mode=a`, reads `y`: a real break on a stated case is kept.
        assert_eq!(at(6).bucket, VerdictBucket::Incompatible, "{:#?}", at(6));
        // `?mode=b`, reads `y`: the case for any other value.
        assert_eq!(at(11).bucket, VerdictBucket::Compatible, "{:#?}", at(11));
        // No `mode`, reads `x`: not compared, with the reason.
        let unstated = at(16);
        assert_eq!(
            unstated.bucket,
            VerdictBucket::Unverifiable,
            "{unstated:#?}"
        );
        assert_eq!(unstated.gate.as_deref(), Some("producer:mode"));
        assert_eq!(
            unstated.unresolved_reason.as_deref(),
            Some(
                "Not compared: this route returns a different response for each value of `mode` in the request (`a`), and this call does not set `mode` to one of them."
            )
        );
        // Body `kind: 'r'`, reads `r`: the body field's case.
        assert_eq!(at(21).bucket, VerdictBucket::Compatible, "{:#?}", at(21));
        // Control: a union no request read decides reads as it did.
        assert_eq!(at(26).bucket, VerdictBucket::Incompatible, "{:#?}", at(26));
    }

    /// carrick#1980: a subscriber the inference left unanswered is captured
    /// by the parameter its request names, end to end against the real
    /// sidecar ($0, no model): the request this client writes, read by the
    /// sidecar process, answered by its capture.
    ///
    /// The anchor sits on a line inside the handler, where a comparison is
    /// the first expression. The sidecar's request schema used to drop the
    /// parameter name, so the capture typed that line and published
    /// `boolean` as what the subscriber receives, self-checked clean. A name
    /// no parameter has was typed the same way where it must abstain.
    ///
    /// No inference is handed to the derivation: the inferrer looks for the
    /// handler within two lines of the anchor and answers nothing this far
    /// into its body, which is the case that reaches the capture as a
    /// located anchor rather than as printed text.
    #[test]
    #[serial(v2_capture_sidecar)]
    fn a_subscriber_anchor_is_captured_by_the_parameter_it_names() {
        let sidecar_path =
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src/sidecar/dist/src/index.js");
        if !sidecar_path.exists() {
            eprintln!("Skipping test: sidecar not built (cd src/sidecar && npm run build)");
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        std::fs::create_dir_all(root.join("src")).unwrap();
        std::fs::write(
            root.join("tsconfig.json"),
            r#"{"compilerOptions":{"strict":true,"target":"es2022","module":"esnext","moduleResolution":"bundler","skipLibCheck":true},"include":["src"]}"#,
        )
        .unwrap();
        // Line numbers are read off this text; keep the two in step.
        std::fs::write(
            root.join("src/listener.ts"),
            "export interface PreviewMessage {\n  \
             origin: string;\n  \
             data?: { type: string };\n\
             }\n\
             \n\
             declare const expectedOrigin: string;\n\
             declare function setReady(ready: boolean): void;\n\
             \n\
             export function listener(message: PreviewMessage) {\n  \
             if (message.origin !== expectedOrigin) {\n    \
             return;\n  \
             }\n\
             \n  \
             if (message?.data?.type === 'ready') {\n    \
             setReady(true);\n  \
             }\n\
             }\n",
        )
        .unwrap();
        let comparison_line = 14;

        let sidecar = TypeSidecar::spawn(&sidecar_path).expect("spawn sidecar");
        sidecar.start_init(&root, None);
        sidecar
            .wait_ready(crate::services::type_sidecar::ready_budget())
            .expect("sidecar init");

        let (named, unnamed) = ("Named_Producer_Response", "Unnamed_Producer_Response");
        let request = |alias: &str, param_name: &str| InferRequestItem {
            member: None,
            result: None,
            file_path: root.join("src/listener.ts").to_string_lossy().into_owned(),
            line_number: comparison_line,
            span_start: None,
            span_end: None,
            expression_text: None,
            expression_line: None,
            infer_kind: InferKind::FunctionParam,
            alias: Some(alias.to_string()),
            param_name: Some(param_name.to_string()),
            route_path: None,
            at_registration: false,
            result_unanswered: false,
            through_call: None,
            handler_lines: None,
            place: None,
        };
        let infer = vec![request(named, "message"), request(unnamed, "message.data")];
        let anchors = derive_capture_anchors(
            &[],
            &infer,
            &[],
            &[],
            &[named.to_string(), unnamed.to_string()],
            root.to_str().unwrap(),
        );
        for (anchor, param) in anchors.iter().zip(["message", "message.data"]) {
            assert!(
                matches!(
                    anchor,
                    CaptureAnchor::Infer { param_name: Some(name), .. } if name == param
                ),
                "the request's parameter name rides its anchor: {anchor:#?}"
            );
        }

        let (stub, artifact) = run_capture(
            &sidecar,
            root.to_str().unwrap(),
            "listener",
            &anchors,
            &HashMap::new(),
            None,
        )
        .expect("capture");
        let _ = std::fs::remove_dir_all(&stub);
        let surface = artifact.files.get("types/surface.d.ts").unwrap();
        let published = |alias: &str| {
            surface
                .lines()
                .find_map(|line| line.strip_prefix(&format!("export type {alias} = ")))
                .unwrap_or_else(|| panic!("no surface line for {alias}: {surface}"))
        };
        assert!(
            published(named).contains("PreviewMessage"),
            "the handler's parameter is the subscriber's type: {surface}"
        );
        assert_eq!(
            published(unnamed),
            "unknown;",
            "a name no parameter has abstains: {surface}"
        );
        assert!(
            !surface.contains("boolean"),
            "neither is the comparison on the anchor's line: {surface}"
        );
        let records = artifact.files.get("carrick-manifest.json").unwrap();
        assert!(
            records.contains("no handler parameter 'message.data' resolved"),
            "the abstention says which name resolved nothing: {records}"
        );
    }

    #[test]
    #[serial(v2_capture_sidecar)]
    fn explicit_config_survives_initial_capture_and_backfill() {
        let sidecar_path =
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src/sidecar/dist/src/index.js");
        if !sidecar_path.exists() {
            eprintln!("Skipping test: sidecar not built");
            return;
        }
        let repo = tempfile::tempdir().unwrap();
        // Selecting this Deno config would fail; the explicit TS selection
        // must reach both stateless capture requests.
        std::fs::write(
            repo.path().join("deno.json"),
            r#"{"compilerOptions":{"lib":["deno.worker"]}}"#,
        )
        .unwrap();
        std::fs::write(repo.path().join("selected.json"),
            r#"{"compilerOptions":{"strict":true,"target":"ESNext","module":"ESNext","moduleResolution":"Bundler"},"include":["main.ts"]}"#).unwrap();
        std::fs::write(
            repo.path().join("main.ts"),
            "export interface Selected { id: string }",
        )
        .unwrap();
        let sidecar = TypeSidecar::spawn(&sidecar_path).expect("spawn sidecar");
        sidecar.start_init(repo.path(), Some("selected.json"));
        sidecar
            .wait_ready(crate::services::type_sidecar::ready_budget())
            .expect("sidecar init");
        let anchors = ["Selected", "Missing"].map(|name| CaptureAnchor::Symbol {
            alias: name.to_string(),
            symbol_name: name.to_string(),
            source_file: "main.ts".to_string(),
            anchor_origin: AnchorOrigin::LlmSymbol,
            array_depth: None,
            consumer_response: false,
            absent_body_tolerated: false,
        });
        let backfill = HashMap::from([("Missing".to_string(), "{ count: number }".to_string())]);
        let (dir, artifact) = run_capture(
            &sidecar,
            repo.path().to_str().unwrap(),
            "mixed",
            &anchors,
            &backfill,
            Some("selected.json"),
        )
        .expect("explicit config must survive both capture attempts");
        let surface = artifact.files.get("types/surface.d.ts").unwrap();
        assert!(
            surface.contains("count: number"),
            "backfill was not adopted: {surface}"
        );
        assert!(!surface.contains("unknown"), "capture degraded: {surface}");
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// The corpus-2 notifications-svc 4th-edge shape, end-to-end against the
    /// real sidecar ($0, no LLM):
    ///
    /// The routes file's declaration emit is skipped (TS4023: `export
    /// default app` is unnameable through the hand-rolled fastify
    /// `export =` ambient stub), so the first capture demotes the http
    /// producer alias to `unknown` (f2700a9 partial-emit keep). With the
    /// scanner's v1 literal text available, ONE backfill re-capture
    /// re-anchors the alias as a literal at `anchor-backfill` origin, and
    /// the GET /notifications/:id pair lands a REAL verdict (compatible
    /// against web-dashboard's matching Notification). Without the text
    /// the demoted surface ships as-is and the pair stays honestly
    /// unverifiable — never compatible.
    #[test]
    #[serial(v2_capture_sidecar)]
    fn demoted_alias_literal_backfill_end_to_end() {
        let manifest_dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let sidecar_path = manifest_dir.join("src/sidecar/dist/src/index.js");
        if !sidecar_path.exists() {
            eprintln!("Skipping test: sidecar not built (cd src/sidecar && npm run build)");
            return;
        }
        let notif_repo = manifest_dir.join("tests/fixtures/xrepo-corpus-2/notifications-svc");
        let dash_repo = manifest_dir.join("tests/fixtures/xrepo-corpus-2/web-dashboard");
        assert!(notif_repo.exists(), "fixture missing: {notif_repo:?}");
        assert!(dash_repo.exists(), "fixture missing: {dash_repo:?}");

        let sidecar = TypeSidecar::spawn(&sidecar_path).expect("spawn sidecar");
        sidecar.start_init(&notif_repo, None);
        sidecar
            .wait_ready(crate::services::type_sidecar::ready_budget())
            .expect("sidecar init");

        let key = OperationKey::http("GET", "/notifications/:id");
        let producer_alias =
            build_manifest_type_alias(&key, ManifestRole::Producer, ManifestTypeKind::Response);
        let consumer_call_id = crate::type_manifest::build_site_id(
            "lib/api.ts",
            30,
            &key,
            dash_repo.to_str().unwrap(),
        );
        let consumer_alias = build_manifest_type_alias_with_site_id(
            &key,
            ManifestRole::Consumer,
            ManifestTypeKind::Response,
            Some(&consumer_call_id),
        );

        // The producer anchors mirror the real scan: the http alias's symbol
        // lives in the TS4023-poisoned routes file; a pub/sub sibling lives
        // in the healthy events file.
        let producer_anchors = [
            CaptureAnchor::Symbol {
                alias: producer_alias.clone(),
                symbol_name: "Notification".to_string(),
                source_file: "src/http/routes.ts".to_string(),
                anchor_origin: AnchorOrigin::LlmSymbol,
                array_depth: None,
                consumer_response: false,
                absent_body_tolerated: false,
            },
            CaptureAnchor::Symbol {
                alias: "Pub_OrderPlacedEvent".to_string(),
                symbol_name: "OrderPlacedEvent".to_string(),
                source_file: "src/types/events.ts".to_string(),
                anchor_origin: AnchorOrigin::LlmSymbol,
                array_depth: None,
                consumer_response: false,
                absent_body_tolerated: false,
            },
        ];
        // The scanner-side literal text for the operation (what v1 resolution
        // knows for this alias — see the fixture's expected.json).
        let mut backfill_texts = HashMap::new();
        backfill_texts.insert(
            producer_alias.clone(),
            "{ id: string; message: string; read: boolean; }".to_string(),
        );

        // ---- Backfill path: the demoted alias is re-anchored ----
        let (notif_stub, notif_artifact) = run_capture(
            &sidecar,
            notif_repo.to_str().unwrap(),
            "notifications-svc",
            &producer_anchors,
            &backfill_texts,
            None,
        )
        .expect("notifications-svc capture");
        let surface = notif_artifact
            .files
            .get("types/surface.d.ts")
            .expect("surface in artifact");
        assert!(
            surface.contains(&format!("export type {} = {{", producer_alias))
                && surface.contains("read: boolean"),
            "backfilled alias must carry the literal shape, got:\n{surface}"
        );
        assert!(
            !surface.contains(&format!("export type {} = unknown;", producer_alias)),
            "backfilled alias must not stay unknown:\n{surface}"
        );
        assert!(
            surface.contains("OrderPlacedEvent"),
            "healthy sibling keeps its emitted import reference:\n{surface}"
        );

        // ---- Control: no literal text -> the demoted surface ships as-is ----
        let (control_stub, control_artifact) = run_capture(
            &sidecar,
            notif_repo.to_str().unwrap(),
            "notifications-svc",
            &producer_anchors,
            &HashMap::new(),
            None,
        )
        .expect("control capture");
        let control_surface = control_artifact
            .files
            .get("types/surface.d.ts")
            .expect("surface in control artifact");
        assert!(
            control_surface.contains(&format!("export type {} = unknown;", producer_alias)),
            "without literal text the demotion must stand:\n{control_surface}"
        );

        // ---- Consumer capture (web-dashboard's matching Notification) ----
        let (dash_stub, dash_artifact) = run_capture(
            &sidecar,
            dash_repo.to_str().unwrap(),
            "web-dashboard",
            &[CaptureAnchor::Symbol {
                alias: consumer_alias.clone(),
                symbol_name: "Notification".to_string(),
                source_file: "lib/api.ts".to_string(),
                anchor_origin: AnchorOrigin::LlmSymbol,
                array_depth: None,
                consumer_response: false,
                absent_body_tolerated: false,
            }],
            &HashMap::new(),
            None,
        )
        .expect("web-dashboard capture");
        let _ = std::fs::remove_dir_all(&notif_stub);
        let _ = std::fs::remove_dir_all(&control_stub);
        let _ = std::fs::remove_dir_all(&dash_stub);

        let producer_entry = entry(
            key.clone(),
            ManifestRole::Producer,
            ManifestTypeKind::Response,
            &producer_alias,
            "src/http/routes.ts",
            18,
            ManifestTypeState::Explicit,
        );
        let consumer_repo_data = repo(
            "web-dashboard",
            None,
            vec![entry(
                key.clone(),
                ManifestRole::Consumer,
                ManifestTypeKind::Response,
                &consumer_alias,
                "lib/api.ts",
                30,
                ManifestTypeState::Explicit,
            )],
            Some(dash_artifact),
        );

        // Backfilled producer: the pair lands a REAL verdict.
        let outcomes = run_check(
            &sidecar,
            &[
                repo(
                    "notifications-svc",
                    None,
                    vec![producer_entry.clone()],
                    Some(notif_artifact),
                ),
                consumer_repo_data.clone(),
            ],
            &LocalConsumers::new(),
            None,
        );
        assert_eq!(outcomes.len(), 1, "exactly one matched pair");
        assert_eq!(
            outcomes[0].bucket,
            VerdictBucket::Compatible,
            "the backfilled Notification shape must verdict compatible; \
             diagnostic: {:?}",
            outcomes[0].diagnostic
        );

        // Control producer: the demoted alias stays honestly unverifiable.
        let control_outcomes = run_check(
            &sidecar,
            &[
                repo(
                    "notifications-svc",
                    None,
                    vec![producer_entry],
                    Some(control_artifact),
                ),
                consumer_repo_data,
            ],
            &LocalConsumers::new(),
            None,
        );
        assert_eq!(control_outcomes.len(), 1);
        assert_eq!(
            control_outcomes[0].bucket,
            VerdictBucket::Unverifiable,
            "without a backfill the demotion must never read compatible; \
             diagnostic: {:?}",
            control_outcomes[0].diagnostic
        );
    }

    /// Regression for the order→notification verdict gap: a producer whose
    /// manifest `type_state` is `Unknown` (an inline-literal response v1 could
    /// not resolve — `primary_type_symbol` null) but whose v2 capture surface
    /// DID resolve the alias (self-check ok) must land a REAL verdict, not a
    /// pre-probe `Unverifiable`.
    ///
    /// Pre-fix, `build_pair` short-circuited any `type_state == Unknown` side
    /// to Unverifiable off the stale v1 signal, so `apply_pair_outcomes`
    /// collapsed the edge to `type_compatible: None` and the cloud read "not
    /// compared" — even though both sides had resolvable, mutually-compatible
    /// types. This test captures notifications-svc's inline-literal `GET
    /// /health` (`{ status: string }`) through an INFER anchor — v1 leaves it
    /// Unknown, the v2 locator resolves it — and pairs it with a matching
    /// consumer; the pair must verdict Compatible. The `type_state == Unknown`
    /// on the producer entry is the exact production state the fix must no
    /// longer gate on.
    #[test]
    #[serial(v2_capture_sidecar)]
    fn unknown_state_producer_with_resolved_surface_verifies_end_to_end() {
        let manifest_dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let sidecar_path = manifest_dir.join("src/sidecar/dist/src/index.js");
        if !sidecar_path.exists() {
            eprintln!("Skipping test: sidecar not built (cd src/sidecar && npm run build)");
            return;
        }
        let notif_repo = manifest_dir.join("tests/fixtures/xrepo-corpus-2/notifications-svc");
        let dash_repo = manifest_dir.join("tests/fixtures/xrepo-corpus-2/web-dashboard");
        assert!(notif_repo.exists(), "fixture missing: {notif_repo:?}");
        assert!(dash_repo.exists(), "fixture missing: {dash_repo:?}");

        let sidecar = TypeSidecar::spawn(&sidecar_path).expect("spawn sidecar");
        sidecar.start_init(&notif_repo, None);
        sidecar
            .wait_ready(crate::services::type_sidecar::ready_budget())
            .expect("sidecar init");

        let key = OperationKey::http("GET", "/health");
        let producer_alias =
            build_manifest_type_alias(&key, ManifestRole::Producer, ManifestTypeKind::Response);
        let consumer_call_id = crate::type_manifest::build_site_id(
            "lib/api.ts",
            40,
            &key,
            dash_repo.to_str().unwrap(),
        );
        let consumer_alias = build_manifest_type_alias_with_site_id(
            &key,
            ManifestRole::Consumer,
            ManifestTypeKind::Response,
            Some(&consumer_call_id),
        );

        // Producer: the inline-literal `/health` return, captured via an INFER
        // anchor at the return statement (line 27). v1 cannot resolve an inline
        // object literal (it stays Unknown in the manifest); the v2 capture
        // locator resolves `{ status: string }`.
        let (notif_stub, notif_artifact) = run_capture(
            &sidecar,
            notif_repo.to_str().unwrap(),
            "notifications-svc",
            &[CaptureAnchor::Infer {
                alias: producer_alias.clone(),
                source_file: "src/http/routes.ts".to_string(),
                anchor_origin: AnchorOrigin::DeterministicInfer,
                span_start: None,
                span_end: None,
                line_number: Some(27),
                expression_text: None,
                param_name: None,
                result: None,
                infer_kind: None,
                handler_lines: None,
            }],
            &HashMap::new(),
            None,
        )
        .expect("notifications-svc capture");
        let surface = notif_artifact
            .files
            .get("types/surface.d.ts")
            .expect("surface in artifact");
        assert!(
            surface.contains(&format!("export type {} =", producer_alias))
                && surface.contains("status"),
            "the inline-literal producer must RESOLVE in the surface, got:\n{surface}"
        );
        assert!(
            !surface.contains(&format!("export type {} = unknown", producer_alias))
                && !surface.contains(&format!("export type {} = any", producer_alias)),
            "the producer surface must not be a top-type placeholder:\n{surface}"
        );

        // Consumer: a matching `{ status: string }` expected type.
        let (dash_stub, dash_artifact) = run_capture(
            &sidecar,
            dash_repo.to_str().unwrap(),
            "web-dashboard",
            &[CaptureAnchor::Literal {
                alias: consumer_alias.clone(),
                type_text: "{ status: string }".to_string(),
                anchor_origin: AnchorOrigin::LlmSymbol,
                source_file: None,
                printed_names: Vec::new(),
                raw_text_read: false,
                absent_body_tolerated: false,
                unread_cause: None,
            }],
            &HashMap::new(),
            None,
        )
        .expect("web-dashboard capture");
        let _ = std::fs::remove_dir_all(&notif_stub);
        let _ = std::fs::remove_dir_all(&dash_stub);

        // The producer manifest entry carries `type_state = Unknown` — the exact
        // production state for an inline-literal producer response (v1 could not
        // resolve it; the v2 capture surface above DID). Pre-fix, this alone
        // pre-verdicted the pair Unverifiable before check_v2 ever ran.
        let producer_entry = entry(
            key.clone(),
            ManifestRole::Producer,
            ManifestTypeKind::Response,
            &producer_alias,
            "src/http/routes.ts",
            26,
            ManifestTypeState::Unknown,
        );
        let consumer_entry = entry(
            key.clone(),
            ManifestRole::Consumer,
            ManifestTypeKind::Response,
            &consumer_alias,
            "lib/api.ts",
            40,
            ManifestTypeState::Explicit,
        );

        let outcomes = run_check(
            &sidecar,
            &[
                repo(
                    "notifications-svc",
                    None,
                    vec![producer_entry],
                    Some(notif_artifact),
                ),
                repo(
                    "web-dashboard",
                    None,
                    vec![consumer_entry],
                    Some(dash_artifact),
                ),
            ],
            &LocalConsumers::new(),
            None,
        );
        assert_eq!(outcomes.len(), 1, "exactly one matched pair");
        assert_eq!(
            outcomes[0].bucket,
            VerdictBucket::Compatible,
            "an Unknown-state producer whose v2 surface resolved must verdict \
             compatible — never pre-verdicted Unverifiable off the stale \
             type_state; diagnostic: {:?}",
            outcomes[0].diagnostic
        );
    }

    /// carrick#2021: a retype the time limit cut short is counted, in the
    /// scan summary and in the consumer's boundary on the index, and a retype
    /// that finished counts nothing.
    ///
    /// Three consumer calls of `web` go to a stand-in sidecar that answers the
    /// way the real one does when its time limit passes before it reaches an
    /// item (`retype.ts`); the control stand-in judges every item. The check
    /// runs as a scan runs it, its outcomes are folded into the boundary as
    /// the engine folds them, and the summary is the run's total.
    #[test]
    fn a_retype_the_time_limit_cut_short_is_counted_in_the_summary_and_the_index() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let stand_in = |name: &str, answer: &str| -> TypeSidecar {
            let script = root.join(name);
            std::fs::write(
                &script,
                format!(
                    r#"
const fs = require('fs');
const write = (frame) => fs.writeSync(1, JSON.stringify(frame) + '\n');
require('readline').createInterface({{ input: process.stdin, terminal: false }}).on('line', (line) => {{
  const request = JSON.parse(line);
  const request_id = request.request_id;
  if (request.action === 'shutdown') process.exit(0);
  if (request.action === 'init') return write({{ request_id, status: 'ready' }});
  if (request.action === 'list_program_files') return write({{ request_id, status: 'success', files: [] }});
  if (request.action === 'add_program_files') return write({{ request_id, status: 'success', added: request.files.length }});
  write({{
    request_id,
    status: 'success',
    outcomes: request.items.map((item) => ({{ item_id: item.item_id, diagnostics: [], {answer} }})),
  }});
}});
"#
                ),
            )
            .unwrap();
            let sidecar = TypeSidecar::spawn(&script).unwrap();
            sidecar.start_init(&root, None);
            sidecar
                .wait_ready(std::time::Duration::from_secs(20))
                .expect("the stand-in answers init");
            sidecar
        };

        let key = OperationKey::http("GET", "/orders");
        let mut producer = entry(
            key.clone(),
            ManifestRole::Producer,
            ManifestTypeKind::Response,
            "Orders",
            "src/routes.ts",
            3,
            ManifestTypeState::Explicit,
        );
        producer.expanded_definition = Some("{ id: string; }".to_string());
        let calls: Vec<TypeManifestEntry> = [8, 9, 10]
            .into_iter()
            .map(|line| {
                entry(
                    key.clone(),
                    ManifestRole::Consumer,
                    ManifestTypeKind::Response,
                    &format!("Call{line}"),
                    "src/client.ts",
                    line,
                    ManifestTypeState::Unknown,
                )
            })
            .collect();
        let local = LocalConsumers::from([(
            "web".to_string(),
            LocalConsumer {
                root: root.clone(),
                tsconfig: None,
                calls: calls
                    .iter()
                    .map(|call| {
                        (
                            call.type_alias.clone(),
                            CallLocator {
                                file_path: root.join("src/client.ts").display().to_string(),
                                line_number: call.line_number,
                                span_start: None,
                                span_end: None,
                                expression_text: None,
                                expression_line: None,
                                prescreen: None,
                                prescreen_fresh_type: None,
                                prescreen_undefined_free: None,
                                procedure_path: None,
                            },
                        )
                    })
                    .collect(),
            },
        )]);
        // The consumer has no surface of its own, so every pair is its to
        // settle and only the retype can.
        let all_repo_data = [
            repo("api", None, vec![producer], Some(fake_artifact())),
            repo("web", None, calls, None),
        ];
        let scanned = |sidecar: &TypeSidecar| {
            let outcomes = run_check(sidecar, &all_repo_data, &local, None);
            let mut boundaries = vec![(
                "web".to_string(),
                crate::boundary::ServiceBoundary::default(),
            )];
            let summary = crate::time_limits::fold_check_outcomes(&mut boundaries, &outcomes);
            let index = serde_json::to_value(&boundaries[0].1).unwrap();
            (summary.lines(), index["time_limits_run_out"].clone())
        };

        let cut_short = stand_in(
            "cut-short.cjs",
            "outcome: 'abstain', reason: 'the retype check ran out of its 600000ms budget'",
        );
        assert_eq!(
            scanned(&cut_short),
            (
                vec!["3 response checks not reached: retype time limit".to_string()],
                serde_json::json!({ "retype": 3 })
            )
        );

        let finished = stand_in("finished.cjs", "outcome: 'agrees'");
        assert_eq!(scanned(&finished), (Vec::new(), serde_json::json!({})));
    }

    // ---- settling from main's stored outcomes (carrick#3104) ---------------

    /// `api` publishes `POST /p` and `web` calls it on lines 8 and 9, each
    /// call its own pair: `web/C8` and `web/C9`.
    fn settle_repos() -> Vec<CloudRepoData> {
        let key = OperationKey::http("POST", "/p");
        let mut producer = entry(
            key.clone(),
            ManifestRole::Producer,
            ManifestTypeKind::Response,
            "P",
            "src/routes.ts",
            3,
            ManifestTypeState::Explicit,
        );
        producer.expanded_definition = Some("{ id: string; }".to_string());
        let consumer = |alias: &str, line: u32| {
            entry(
                key.clone(),
                ManifestRole::Consumer,
                ManifestTypeKind::Response,
                alias,
                "src/client.ts",
                line,
                ManifestTypeState::Unknown,
            )
        };
        let mut repos = vec![
            repo("mono", Some("api"), vec![producer], Some(fake_artifact())),
            repo(
                "mono",
                Some("web"),
                vec![consumer("C8", 8), consumer("C9", 9)],
                Some(fake_artifact()),
            ),
        ];
        for blob in &mut repos {
            blob.cache_version = Some(crate::engine::CACHE_VERSION);
            blob.scanner_build = crate::cloud_storage::ScannerBuild::current();
        }
        repos
    }

    /// Both calls of [`settle_repos`] as the retype finds them.
    fn settle_consumers(root: &Path) -> LocalConsumers {
        let call = |line: u32| CallLocator {
            file_path: root.join("src/client.ts").to_string_lossy().into_owned(),
            line_number: line,
            span_start: None,
            span_end: None,
            expression_text: Some("api.post('/p')".to_string()),
            expression_line: Some(line),
            prescreen: None,
            prescreen_fresh_type: None,
            prescreen_undefined_free: None,
            procedure_path: None,
        };
        LocalConsumers::from([(
            "web".to_string(),
            LocalConsumer {
                root: root.to_path_buf(),
                tsconfig: None,
                calls: HashMap::from([("C8".to_string(), call(8)), ("C9".to_string(), call(9))]),
            },
        )])
    }

    /// A stand-in sidecar that writes each pair key the check and the retype
    /// are asked about to `log`, one `check <key>` or `retype <key>` line
    /// each. The check leaves every pair to the consumer, and the retype
    /// finds every call agrees.
    fn recording_sidecar(root: &Path, log: &Path) -> TypeSidecar {
        recording_sidecar_with(root, log, true, None)
    }

    /// [`recording_sidecar`] whose check run reports `success` and stamps
    /// every verdict with `gate`.
    fn recording_sidecar_with(
        root: &Path,
        log: &Path,
        success: bool,
        gate: Option<&str>,
    ) -> TypeSidecar {
        let gate = serde_json::to_string(&gate).unwrap();
        let script = root.join("recording-sidecar.cjs");
        std::fs::write(
            &script,
            format!(
                r#"
const fs = require('fs');
const log = {log:?};
const write = (frame) => fs.writeSync(1, JSON.stringify(frame) + '\n');
require('readline').createInterface({{ input: process.stdin, terminal: false }}).on('line', (line) => {{
  const request = JSON.parse(line);
  const request_id = request.request_id;
  if (request.action === 'shutdown') process.exit(0);
  if (request.action === 'init') return write({{ request_id, status: 'ready' }});
  if (request.action === 'check_v2') {{
    for (const pair of request.pairs) fs.appendFileSync(log, 'check ' + pair.pair_key + '\n');
    return write({{ request_id, status: 'success', result: {{
      success: {success}, isolation: 'pnpm', install_ok: {success}, ts_version: '5.9.0',
      verdicts: request.pairs.map((pair) => ({{
        pair_id: pair.pair_key, pair_key: pair.pair_key, bucket: 'unverifiable', gate: {gate},
        resolved: false, unresolved_reason: "the consumer type is 'unknown'",
        unresolved_side: 'consumer' }})) }} }});
  }}
  if (request.action === 'add_program_files') return write({{ request_id, status: 'success', added: request.files.length }});
  if (request.action === 'retype_check') {{
    for (const item of request.items) fs.appendFileSync(log, 'retype ' + item.item_id + '\n');
    return write({{ request_id, status: 'success',
      outcomes: request.items.map((item) => ({{ item_id: item.item_id, outcome: 'agrees', diagnostics: [] }})) }});
  }}
  write({{ request_id, status: 'error', errors: ['unexpected ' + request.action] }});
}});
"#
            ),
        )
        .unwrap();
        let sidecar = TypeSidecar::spawn(&script).unwrap();
        sidecar.start_init(root, None);
        sidecar
            .wait_ready(std::time::Duration::from_secs(20))
            .expect("the stand-in answers init");
        sidecar
    }

    fn asked(log: &Path) -> Vec<String> {
        let mut lines: Vec<String> = std::fs::read_to_string(log)
            .unwrap_or_default()
            .lines()
            .map(|line| line.to_string())
            .collect();
        lines.sort();
        let _ = std::fs::remove_file(log);
        lines
    }

    /// Main's blobs of [`settle_repos`] with the outcomes of `outcomes` stored
    /// as a main scan stores them.
    fn main_blobs(outcomes: &[PairCheckOutcome]) -> Vec<CloudRepoData> {
        let mut blobs = settle_repos();
        crate::cloud_storage::attach_pair_outcomes(
            &mut blobs,
            outcomes,
            "test",
            crate::cloud_storage::ScannerBuild::current().as_ref(),
        );
        blobs
    }

    fn settle_from(
        blobs: &[CloudRepoData],
        carried: &[&str],
        reach: HashMap<String, super::super::type_reach::ReachDecision>,
    ) -> super::super::pair_settle::SettleFrom {
        super::super::pair_settle::SettleFrom::new(
            blobs,
            carried.iter().map(|id| id.to_string()),
            reach,
            crate::cloud_storage::ScannerBuild::current().as_ref(),
            crate::engine::CACHE_VERSION,
        )
    }

    fn web_partial(unreached: &[&str]) -> HashMap<String, super::super::type_reach::ReachDecision> {
        let all = ["C8", "C9"];
        HashMap::from([(
            "web".to_string(),
            super::super::type_reach::ReachDecision::Partial {
                reached: all
                    .iter()
                    .filter(|alias| !unreached.contains(alias))
                    .map(|alias| alias.to_string())
                    .collect(),
                unreached: unreached.iter().map(|alias| alias.to_string()).collect(),
                unread_asks: Default::default(),
            },
        )])
    }

    /// carrick#3104 end to end through a stand-in sidecar: the pair whose two
    /// sides no change reaches takes main's stored outcome and is never sent
    /// to the check or the retype; the pair whose call the change reaches is
    /// judged and retyped as before, and both come out as the unsettled run's.
    #[test]
    fn a_settled_pair_is_neither_judged_nor_retyped() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let log = root.join("asked.log");
        let sidecar = recording_sidecar(&root, &log);
        let local = settle_consumers(&root);
        let repos = settle_repos();

        let main = run_check(&sidecar, &repos, &local, None);
        assert_eq!(main.len(), 2, "{main:#?}");
        assert!(
            main.iter()
                .all(|o| o.judged && o.bucket == VerdictBucket::Compatible)
        );
        assert!(
            main.iter().all(|o| o.left_to_consumer),
            "the check left both calls to the retype (carrick#3135)"
        );
        assert_eq!(
            asked(&log),
            [
                "check api/P~web/C8",
                "check api/P~web/C9",
                "retype api/P~web/C8",
                "retype api/P~web/C9"
            ]
        );
        let blobs = main_blobs(&main);
        let record = blobs[1]
            .pair_outcomes
            .as_ref()
            .expect("web stores its outcomes");
        assert_eq!(record.outcomes.len(), 2);
        assert!(blobs[0].pair_outcomes.is_none(), "api consumes nothing");

        // `api` carried, `web` analysed with the call on line 9 reached.
        let settle = settle_from(&blobs, &["api"], web_partial(&["C8"]));
        let pr = run_check(&sidecar, &repos, &local, Some(&settle));
        assert_eq!(
            asked(&log),
            ["check api/P~web/C9", "retype api/P~web/C9"],
            "only the reached pair is judged and retyped"
        );
        assert_eq!(format!("{pr:?}"), format!("{main:?}"));

        // Both services carried: nothing is asked at all.
        let settle = settle_from(&blobs, &["api", "web"], HashMap::new());
        let pr = run_check(&sidecar, &repos, &local, Some(&settle));
        assert_eq!(asked(&log), Vec::<String>::new(), "every pair settles");
        assert_eq!(format!("{pr:?}"), format!("{main:?}"));
    }

    /// carrick#5783: main's outcome is not taken when an end of the pair was
    /// lost for a passing reason; an end lost for a lasting one settles.
    #[test]
    fn a_pair_whose_end_main_lost_for_a_passing_reason_is_judged_again() {
        let pairs = build_check_pairs(&settle_repos());
        let c8 = pairs
            .iter()
            .find(|pair| pair.consumer_alias == "C8")
            .unwrap();
        let outcome = outcome_for(
            c8,
            VerdictBucket::Compatible,
            None,
            None,
            true,
            None,
            Vec::new(),
        );
        let settles = |blobs: &[CloudRepoData]| {
            settle_from(blobs, &["api", "web"], HashMap::new())
                .settled(c8)
                .is_some()
        };
        let lose = |blob: usize, alias: &str, reason: &str| {
            let mut blobs = main_blobs(std::slice::from_ref(&outcome));
            let rows = blobs[blob].type_manifest.as_mut().unwrap();
            rows.retain(|row| row.type_alias != alias);
            rows.push(crate::passing_loss::fixtures::row(
                alias,
                "src/x.ts",
                1,
                Some(reason),
            ));
            blobs
        };
        assert!(settles(&main_blobs(std::slice::from_ref(&outcome))));
        for reason in crate::passing_loss::PASSING {
            assert!(!settles(&lose(0, "P", reason)), "producer end, {reason}");
            assert!(!settles(&lose(1, "C8", reason)), "consumer end, {reason}");
        }
        assert!(settles(&lose(0, "P", "not_located")), "a lasting reason");
        assert!(
            settles(&lose(1, "C9", "compiler_stopped")),
            "another call's row is not this pair's end"
        );
    }

    /// carrick#3127: main's side settles the pairs of main's own copy from
    /// main's stored outcomes and judges a pair whose other side is a peer, or
    /// whose stored outcome was not judged.
    #[test]
    fn main_side_settles_mains_own_pairs_and_judges_a_peers() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let log = root.join("asked.log");
        let sidecar = recording_sidecar(&root, &log);
        let local = settle_consumers(&root);
        let repos = settle_repos();
        let main = run_check(&sidecar, &repos, &local, None);
        let mut blobs = main_blobs(&main);
        asked(&log);
        let build = crate::cloud_storage::ScannerBuild::current();
        let settle_main = |blobs: &[CloudRepoData], held: &[CloudRepoData]| {
            let settle = super::super::pair_settle::SettleFrom::main_side(
                held,
                build.as_ref(),
                crate::engine::CACHE_VERSION,
            );
            run_check(&sidecar, blobs, &LocalConsumers::new(), Some(&settle))
        };

        let out = settle_main(&blobs, &blobs);
        assert_eq!(asked(&log), Vec::<String>::new(), "every pair settles");
        assert_eq!(format!("{out:?}"), format!("{main:?}"));

        // `api` is a peer: main's copy holds `web` alone.
        settle_main(&blobs, &blobs[1..]);
        assert_eq!(asked(&log), ["check api/P~web/C8", "check api/P~web/C9"]);

        // A stored outcome that was not judged is judged again.
        let record = blobs[1].pair_outcomes.as_mut().unwrap();
        for outcome in &mut record.outcomes {
            if outcome.pair_key.contains("C8") {
                outcome.judged = false;
            }
        }
        settle_main(&blobs, &blobs);
        assert_eq!(asked(&log), ["check api/P~web/C8"]);
    }

    /// carrick#3104: what keeps a pair from settling. Each is judged.
    #[test]
    fn a_pair_settles_only_on_mains_own_judged_outcome_for_the_same_spec() {
        let pairs = build_check_pairs(&settle_repos());
        let c8 = pairs
            .iter()
            .find(|pair| pair.consumer_alias == "C8")
            .unwrap();
        let outcome = |judged: bool| PairCheckOutcome {
            judged,
            ..outcome_for(
                c8,
                VerdictBucket::Compatible,
                None,
                None,
                true,
                None,
                Vec::new(),
            )
        };
        let settles = |blobs: &[CloudRepoData], carried: &[&str], reach| {
            settle_from(blobs, carried, reach).settled(c8).is_some()
        };
        let both = ["api", "web"];

        let blobs = main_blobs(&[outcome(true)]);
        assert!(
            settles(&blobs, &both, HashMap::new()),
            "two carried services"
        );
        assert!(
            settles(&blobs, &["api"], web_partial(&["C8"])),
            "unreached alias"
        );
        assert!(
            !settles(&blobs, &["api"], web_partial(&["C9"])),
            "the call is reached"
        );
        assert!(
            !settles(&blobs, &["web"], HashMap::new()),
            "api has no decision"
        );
        // A service that kept main's types (carrick#3103) has main's rows,
        // whose aliases need not be the ones its decision named: it settles
        // as a carried service does.
        let kept = HashMap::from([(
            "web".to_string(),
            super::super::type_reach::ReachDecision::Partial {
                reached: Default::default(),
                unreached: ["C8 as this run spelled it".to_string()].into(),
                unread_asks: Default::default(),
            },
        )]);
        assert!(settles(&blobs, &["api"], kept), "web kept main's types");
        assert!(
            !settles(&main_blobs(&[outcome(false)]), &both, HashMap::new()),
            "an outcome the run caused"
        );

        let mut moved = outcome(true);
        moved.spec_hash = super::super::pair_settle::spec_hash(&retype_pair(
            ManifestTypeKind::Response,
            Some("{ id: number; }"),
        ));
        assert!(
            !settles(&main_blobs(&[moved]), &both, HashMap::new()),
            "spec_hash"
        );

        let mut other_commit = main_blobs(&[outcome(true)]);
        other_commit[0].commit_hash = "older".to_string();
        assert!(
            !settles(&other_commit, &both, HashMap::new()),
            "sides at two commits"
        );

        let mut restamped = main_blobs(&[outcome(true)]);
        for blob in &mut restamped {
            blob.commit_hash = "newer".to_string();
        }
        assert!(
            !settles(&restamped, &both, HashMap::new()),
            "record of another commit"
        );

        let mut other_build = main_blobs(&[outcome(true)]);
        other_build[1].pair_outcomes.as_mut().unwrap().scanner_build =
            Some(crate::cloud_storage::ScannerBuild {
                commit: "another".to_string(),
                dirty: false,
            });
        assert!(
            !settles(&other_build, &both, HashMap::new()),
            "record of another build"
        );

        let mut old_format = main_blobs(&[outcome(true)]);
        old_format[1].cache_version = Some(0);
        assert!(
            !settles(&old_format, &both, HashMap::new()),
            "blob of another format"
        );

        let mut dirty = main_blobs(&[outcome(true)]);
        dirty[0].dirty = Some(true);
        assert!(
            !settles(&dirty, &both, HashMap::new()),
            "blob of a dirty tree"
        );

        let mut twice = main_blobs(&[outcome(true)]);
        let record = twice[1].pair_outcomes.as_mut().unwrap();
        record.outcomes.push(record.outcomes[0].clone());
        assert!(
            !settles(&twice, &both, HashMap::new()),
            "a key stored twice"
        );
    }

    // ---- the join settles from the scans' stored outcomes (carrick#3884) ----

    fn join_from(blobs: &[CloudRepoData]) -> super::super::pair_settle::SettleFrom {
        super::super::pair_settle::SettleFrom::join(
            blobs,
            crate::cloud_storage::ScannerBuild::current().as_ref(),
            false,
        )
    }

    /// The C8 pair of [`settle_repos`], and a stored outcome for it that the
    /// judge left to the consumer and the retype decided.
    fn join_c8() -> (BuiltPair, PairCheckOutcome) {
        let c8 = build_check_pairs(&settle_repos())
            .into_iter()
            .find(|pair| pair.consumer_alias == "C8")
            .unwrap();
        let mut outcome = outcome_for(
            &c8,
            VerdictBucket::Incompatible,
            Some("retype:consumer".to_string()),
            None,
            true,
            None,
            Vec::new(),
        );
        outcome.left_to_consumer = true;
        (c8, outcome)
    }

    /// A `check --changed` tree is dirty and a retype-decided pair is left to
    /// the consumer: a pull request's terms refuse both, the join's take it.
    #[test]
    fn join_side_settles_a_dirty_tree_outcome_left_to_the_consumer() {
        let (c8, outcome) = join_c8();
        let mut blobs = main_blobs(&[outcome]);
        for blob in &mut blobs {
            blob.dirty = Some(true);
        }
        assert!(
            settle_from(&blobs, &["api", "web"], HashMap::new())
                .settled(&c8)
                .is_none(),
            "a pull request's terms refuse a dirty tree"
        );
        let join = join_from(&blobs);
        let (stored, how) = join.settled(&c8).expect("the join settles it");
        assert_eq!(how, super::super::pair_settle::Settled::ThisRun);
        assert_eq!(stored.bucket, VerdictBucket::Incompatible);
        assert!(stored.left_to_consumer);
    }

    /// What keeps the join from taking a stored outcome. Each is judged.
    #[test]
    fn join_side_refuses_each_guard() {
        use super::super::pair_settle::JoinMiss;
        let (c8, outcome) = join_c8();
        let miss = |blobs: &[CloudRepoData]| join_from(blobs).join_settled(&c8).err();
        assert_eq!(
            miss(&main_blobs(std::slice::from_ref(&outcome))),
            None,
            "the control"
        );

        let mut moved = outcome.clone();
        moved.spec_hash = "another".to_string();
        assert_eq!(miss(&main_blobs(&[moved])), Some(JoinMiss::Hash));

        let unjudged = PairCheckOutcome {
            judged: false,
            ..outcome.clone()
        };
        assert_eq!(miss(&main_blobs(&[unjudged])), Some(JoinMiss::NotJudged));

        let mut other_build = main_blobs(std::slice::from_ref(&outcome));
        other_build[1].pair_outcomes.as_mut().unwrap().scanner_build =
            Some(crate::cloud_storage::ScannerBuild {
                commit: "another".to_string(),
                dirty: false,
            });
        assert_eq!(miss(&other_build), Some(JoinMiss::OtherBuild));

        let mut other_commit = main_blobs(std::slice::from_ref(&outcome));
        other_commit[1].commit_hash = "newer".to_string();
        assert_eq!(miss(&other_commit), Some(JoinMiss::Unreadable));

        let mut twice = main_blobs(std::slice::from_ref(&outcome));
        let record = twice[1].pair_outcomes.as_mut().unwrap();
        record.outcomes.push(record.outcomes[0].clone());
        assert_eq!(miss(&twice), Some(JoinMiss::Unreadable));

        let mut old_format = main_blobs(std::slice::from_ref(&outcome));
        old_format[1].pair_outcomes.as_mut().unwrap().version = 0;
        assert_eq!(miss(&old_format), Some(JoinMiss::Unreadable));

        let blobs = main_blobs(std::slice::from_ref(&outcome));
        assert_eq!(miss(&blobs[1..]), Some(JoinMiss::NoProducer));

        let mut doubled = main_blobs(std::slice::from_ref(&outcome));
        doubled.push(doubled[1].clone());
        assert_eq!(
            miss(&doubled),
            Some(JoinMiss::Unreadable),
            "one id, two blobs"
        );

        let mut none = main_blobs(&[outcome]);
        none[1].pair_outcomes = None;
        assert_eq!(miss(&none), Some(JoinMiss::NoRecord));
    }

    /// The four kinds of consumer blob a join reads (carrick#3884 R3), each
    /// built as the scan writes it. Each settles; a carried consumer the
    /// child did not rewrite, whose record another build wrote, does not.
    #[test]
    fn join_side_reads_every_kind_of_consumer_blob() {
        let (c8, outcome) = join_c8();
        let build = crate::cloud_storage::ScannerBuild::current();
        let settles = |blobs: &[CloudRepoData]| join_from(blobs).join_settled(&c8).is_ok();

        // Analysed by this run: a dirty tree at head, its record this run's.
        let mut analysed = settle_repos();
        for blob in &mut analysed {
            blob.commit_hash = "head".to_string();
            blob.dirty = Some(true);
        }
        crate::cloud_storage::attach_pair_outcomes(
            &mut analysed,
            std::slice::from_ref(&outcome),
            "head",
            build.as_ref(),
        );
        assert!(settles(&analysed), "analysed");

        // Carried and rewritten: the stored blob restamped at head, dirty.
        let mut rewritten = main_blobs(std::slice::from_ref(&outcome));
        crate::cloud_storage::attach_pair_outcomes(
            &mut rewritten,
            std::slice::from_ref(&outcome),
            "head",
            build.as_ref(),
        );
        crate::change_scope::stamp_carried(&mut rewritten[1], "head", true);
        assert!(settles(&rewritten), "carried and rewritten");

        // Carried and not rewritten: the index's blob and record as stored,
        // at an older commit than the producer's.
        let mut kept = main_blobs(std::slice::from_ref(&outcome));
        kept[0].commit_hash = "head".to_string();
        kept[0].dirty = Some(true);
        assert!(settles(&kept), "carried, not rewritten, same build");
        kept[1].pair_outcomes.as_mut().unwrap().scanner_build =
            Some(crate::cloud_storage::ScannerBuild {
                commit: "another".to_string(),
                dirty: false,
            });
        assert!(!settles(&kept), "carried, not rewritten, another build");

        // Retained: a repo the run did not scan, as the index holds it.
        assert!(settles(&main_blobs(&[outcome])), "retained");
    }

    /// carrick#3884 through a stand-in compiler engine: a pair the join
    /// settles is never sent to the check, and comes out with the stored
    /// bucket. `verify` judges it as well and still returns the stored one.
    #[test]
    fn a_pair_the_join_settles_is_never_judged() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let log = root.join("asked.log");
        let sidecar = recording_sidecar(&root, &log);
        let repos = settle_repos();
        let main = run_check(&sidecar, &repos, &settle_consumers(&root), None);
        asked(&log);
        // The scan's retype decided C8 a break; C9 stays as judged.
        let decided: Vec<PairCheckOutcome> = main
            .iter()
            .cloned()
            .map(|mut outcome| {
                if outcome.pair_key.ends_with("C8") {
                    outcome.bucket = VerdictBucket::Incompatible;
                }
                outcome
            })
            .collect();
        let mut blobs = main_blobs(&decided);
        for blob in &mut blobs {
            blob.dirty = Some(true);
        }
        let joined = run_check(
            &sidecar,
            &blobs,
            &LocalConsumers::new(),
            Some(&join_from(&blobs)),
        );
        assert_eq!(asked(&log), Vec::<String>::new(), "no pair is judged");
        assert_eq!(format!("{joined:?}"), format!("{decided:?}"));

        let unsettled = run_check(&sidecar, &blobs, &LocalConsumers::new(), None);
        assert_eq!(asked(&log), ["check api/P~web/C8", "check api/P~web/C9"]);
        assert!(
            unsettled
                .iter()
                .all(|o| o.bucket == VerdictBucket::Unverifiable),
            "without the settle the join leaves both to the consumer"
        );

        let verify = super::super::pair_settle::SettleFrom::join(
            &blobs,
            crate::cloud_storage::ScannerBuild::current().as_ref(),
            true,
        );
        let verified = run_check(&sidecar, &blobs, &LocalConsumers::new(), Some(&verify));
        assert_eq!(asked(&log), ["check api/P~web/C8", "check api/P~web/C9"]);
        assert_eq!(format!("{verified:?}"), format!("{decided:?}"));
    }

    /// [`settle_repos`] with each stub's capture records carrying `hashes`
    /// (alias -> surface hash) and `package` as its `package.json`.
    fn hashed_repos(hashes: &[(&str, &str)], package: &str) -> Vec<CloudRepoData> {
        let manifest = serde_json::json!({
            "aliases": hashes.iter().map(|(alias, hash)| serde_json::json!({
                "alias": alias,
                "anchor_kind": "symbol",
                "source_file": "src/x.ts",
                "anchor_origin": "llm-symbol",
                "serialization": "node_builder",
                "self_check": "ok",
                "top_type_at_self_check": false,
                "surface_hash": hash,
            })).collect::<Vec<_>>()
        })
        .to_string();
        let mut repos = settle_repos();
        for blob in &mut repos {
            let stub = blob.capture_stub.as_mut().unwrap();
            stub.files
                .insert("carrick-manifest.json".to_string(), manifest.clone());
            stub.files
                .insert("package.json".to_string(), package.to_string());
        }
        repos
    }

    /// carrick#3135: a pair with a reached side settles when the judge would
    /// read main's input for it, and is judged when any of that input moved.
    #[test]
    fn a_reached_pair_settles_only_when_its_judge_input_is_mains() {
        let base = [("P", "p1"), ("C8", "c8"), ("C9", "c9")];
        let repos = hashed_repos(&base, "{}");
        let main_pairs = build_check_pairs(&repos);
        let outcomes: Vec<PairCheckOutcome> = main_pairs
            .iter()
            .map(|pair| {
                outcome_for(
                    pair,
                    VerdictBucket::Compatible,
                    None,
                    None,
                    true,
                    None,
                    Vec::new(),
                )
            })
            .collect();
        assert!(
            outcomes
                .iter()
                .all(|o| o.producer_surface_hash.is_some() && o.consumer_surface_hash.is_some()),
            "{outcomes:#?}"
        );
        let mut blobs = repos.clone();
        crate::cloud_storage::attach_pair_outcomes(
            &mut blobs,
            &outcomes,
            "test",
            crate::cloud_storage::ScannerBuild::current().as_ref(),
        );
        // `api` analysed and reached whole; `web` with the call on line 8
        // reached. No pair has an unreached pair of sides.
        let reach = || {
            let mut reach = web_partial(&["C9"]);
            reach.insert(
                "api".to_string(),
                super::super::type_reach::ReachDecision::Partial {
                    reached: ["P".to_string()].into(),
                    unreached: Default::default(),
                    unread_asks: Default::default(),
                },
            );
            reach
        };
        let settles = |blobs: &[CloudRepoData],
                       pr: &[CloudRepoData]|
         -> Option<super::super::pair_settle::Settled> {
            let pairs = build_check_pairs(pr);
            let c8 = pairs
                .iter()
                .find(|pair| pair.consumer_alias == "C8")
                .unwrap();
            settle_from(blobs, &[], reach())
                .settled(c8)
                .map(|(_, how)| how)
        };

        assert_eq!(
            settles(&blobs, &repos),
            Some(super::super::pair_settle::Settled::SameJudgeInput),
            "same hashes on both sides"
        );
        assert_eq!(
            settles(
                &blobs,
                &hashed_repos(&[("P", "p1"), ("C8", "c8"), ("C9", "moved")], "{}")
            ),
            Some(super::super::pair_settle::Settled::SameJudgeInput),
            "another call's hash moved"
        );
        assert_eq!(
            settles(
                &blobs,
                &hashed_repos(&[("P", "moved"), ("C8", "c8"), ("C9", "c9")], "{}")
            ),
            None,
            "the producer's hash moved"
        );
        assert_eq!(
            settles(
                &blobs,
                &hashed_repos(&[("P", "p1"), ("C8", "moved"), ("C9", "c9")], "{}")
            ),
            None,
            "the consumer's hash moved"
        );
        let unwidened = super::unwidened_alias("P");
        assert_eq!(
            settles(
                &blobs,
                &hashed_repos(
                    &[("P", "p1"), (&unwidened, "u"), ("C8", "c8"), ("C9", "c9")],
                    "{}"
                )
            ),
            None,
            "the producer gained an unwidened reading"
        );
        assert_eq!(
            settles(
                &blobs,
                &hashed_repos(&base, r#"{"dependencies":{"zod":"3.0.0"}}"#)
            ),
            None,
            "a stub's pins moved"
        );
        assert_eq!(settles(&blobs, &settle_repos()), None, "no hash recorded");

        let mut left = blobs.clone();
        for outcome in &mut left[1].pair_outcomes.as_mut().unwrap().outcomes {
            outcome.left_to_consumer = true;
        }
        assert_eq!(settles(&left, &repos), None, "main left it to the consumer");
    }

    /// carrick#3104: a consumer stores the outcomes of pairs with a producer
    /// written in the same run, and a stored clone's record never survives a
    /// run that has none for it.
    #[test]
    fn a_main_scan_stores_same_run_pairs_and_replaces_every_record() {
        let pairs = build_check_pairs(&settle_repos());
        let outcomes: Vec<PairCheckOutcome> = pairs
            .iter()
            .map(|pair| {
                outcome_for(
                    pair,
                    VerdictBucket::Compatible,
                    None,
                    None,
                    true,
                    None,
                    Vec::new(),
                )
            })
            .collect();
        let blobs = main_blobs(&outcomes);
        let record = blobs[1].pair_outcomes.clone().expect("web's record");
        assert_eq!(
            record
                .outcomes
                .iter()
                .map(|row| row.pair_key.as_str())
                .collect::<Vec<_>>(),
            ["api/P~web/C8", "api/P~web/C9"]
        );
        assert_eq!(record.commit, "test");
        assert_eq!(record.outcomes[0].spec_hash, outcomes[0].spec_hash);
        assert_eq!(record.outcomes[0].spec_hash.len(), 64);

        // `api` written by another repo's run: no pair of web's is stored.
        let mut web_alone = vec![blobs[1].clone()];
        crate::cloud_storage::attach_pair_outcomes(&mut web_alone, &outcomes, "next", None);
        assert_eq!(web_alone[0].pair_outcomes, None);
    }

    /// carrick#3104: an outcome from how the run went is marked so; one
    /// from the types is not.
    #[test]
    fn outcomes_the_run_caused_are_not_judged() {
        let mut outcome = outcome_for(
            &retype_pair(ManifestTypeKind::Response, Some("{ id: string; }")),
            VerdictBucket::Unverifiable,
            None,
            None,
            false,
            Some("the consumer type is 'unknown'".to_string()),
            Vec::new(),
        );
        assert!(outcome.judged);
        let item = RetypeItem {
            item_id: outcome.pair_key.clone(),
            file_path: "/repo/web/src/client.ts".to_string(),
            line_number: 8,
            span_start: None,
            span_end: None,
            expression_text: None,
            expression_line: None,
            producer_type: "{ id: string; }".to_string(),
            producer_unwidened_type: None,
            wire: true,
            procedure_path: None,
        };
        let mut decided = outcome.clone();
        apply_retype(
            &mut decided,
            &RetypeOutcome {
                item_id: item.item_id.clone(),
                outcome: RetypeVerdict::Abstain,
                diagnostics: Vec::new(),
                reason: Some("the consumer never reads the response".to_string()),
                run_failed: false,
            },
            STATED_FORM,
        );
        assert!(decided.judged, "the call decided it");
        apply_retype(
            &mut outcome,
            &abstained(&[item], RETYPE_UNSENT)[0],
            STATED_FORM,
        );
        assert!(!outcome.judged, "no process was left to judge it");
    }

    /// carrick#3104: main's check returned `success`, every verdict stamped
    /// `gate`; each stored outcome is `judged: false`, and a pull request
    /// run with both services carried judges the pairs again rather than
    /// settling them.
    fn a_run_caused_check_is_judged_again(success: bool, gate: Option<&str>) {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let log = root.join("asked.log");
        let sidecar = recording_sidecar_with(&root, &log, success, gate);
        let local = settle_consumers(&root);
        let repos = settle_repos();

        let main = run_check(&sidecar, &repos, &local, None);
        assert_eq!(main.len(), 2, "{main:#?}");
        assert!(
            main.iter().all(|o| !o.judged),
            "a verdict the run caused is not judged: {main:#?}"
        );
        let blobs = main_blobs(&main);
        let record = blobs[1].pair_outcomes.as_ref().expect("web's record");
        assert!(record.outcomes.iter().all(|row| !row.judged));
        let _ = asked(&log);

        let settle = settle_from(&blobs, &["api", "web"], HashMap::new());
        let _pr = run_check(&sidecar, &repos, &local, Some(&settle));
        let pr_asked = asked(&log);
        assert!(
            pr_asked.contains(&"check api/P~web/C8".to_string())
                && pr_asked.contains(&"check api/P~web/C9".to_string()),
            "both pairs are judged again: {pr_asked:?}"
        );
    }

    /// carrick#3104: a check run that failed (its compiler ended abnormally,
    /// say) says how the run went, whatever gate a verdict carries.
    #[test]
    fn a_failed_check_run_stores_no_judged_outcome() {
        a_run_caused_check_is_judged_again(false, None);
    }

    /// carrick#3104: an install the registry could not serve says how the
    /// run went, not what the types are, even on a run that reports success.
    #[test]
    fn an_install_gate_stores_no_judged_outcome() {
        a_run_caused_check_is_judged_again(true, Some("install:registry-unreachable"));
    }

    /// carrick#3104: the gates from the two types settle; the run's do not.
    #[test]
    fn only_the_runs_gates_are_run_caused() {
        for gate in [
            "install:timeout",
            "install:registry-unreachable",
            "install:failed",
            "isolation:unavailable",
            "tsc:abnormal-termination",
            "walk:timeout",
            "walk:failed",
            "missing:stub",
        ] {
            assert!(run_caused(true, Some(gate)), "{gate}");
        }
        for gate in [
            "capture:consumer:unknown",
            "capture:producer:any",
            "consumer:any",
            "producer:unknown",
            "poison:producer",
            "import:consumer",
            "assignment:other",
            "producer:mode",
            "same_service",
            "retype:consumer",
            "producer:unwidened_out_of_budget",
        ] {
            assert!(!run_caused(true, Some(gate)), "{gate}");
        }
        assert!(!run_caused(true, None));
        assert!(run_caused(false, Some("capture:consumer:unknown")));
    }
}
