use crate::{
    agents::{file_analyzer_agent::FileAnalysisResult, framework_guidance_agent::ProtocolGuidance},
    analyzer::ApiEndpointDetails,
    app_context::AppContext,
    external_call_candidates::ExternalCallCandidate,
    framework_detector::DetectionResult,
    mount_graph::MountGraph,
    multi_agent_orchestrator::MultiAgentAnalysisResult,
    operation::OperationKey,
    packages::Packages,
    services::type_sidecar::InferKind,
    visitor::{FunctionDefinition, Mount, OwnerType},
};
use async_trait::async_trait;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::error::Error;
use std::path::PathBuf;
use tracing::debug;

mod mock_storage;
pub use mock_storage::MockStorage;
mod aws_storage;
pub use aws_storage::{AwsStorage, RUN_REPO_COUNT_ENV};
pub(crate) use aws_storage::{
    INLINE_PAYLOAD_LIMIT_BYTES, handler_may_still_run, indexed_service_slug,
};
mod local_dir_storage;
pub(crate) use local_dir_storage::blob_stem;
pub use local_dir_storage::{CACHE_DIR_ENV, ISOLATE_ENV, LocalDirStorage, PEERS_ENV};
mod pair_outcomes;
pub use pair_outcomes::{
    PAIR_OUTCOMES_CAP_BYTES, PAIR_OUTCOMES_VERSION, StoredPairOutcome, StoredPairOutcomes,
    attach_pair_outcomes,
};
mod position_rows_record;
pub use position_rows_record::{
    NotSent as PositionRowsNotSent, POSITION_ROWS_CAP_BYTES, PositionRowsObject, PositionRowsRef,
    position_rows_match,
};
mod type_reach;
pub use type_reach::{
    TYPE_REACH_CAP_BYTES, TYPE_REACH_RECORD_VERSION, TypeReachObject, TypeReachRecord,
    TypeReachRef, decode_type_reach, service_id as type_reach_service_id,
};

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[serde(rename_all = "snake_case")]
pub enum ManifestRole {
    Producer,
    Consumer,
}

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[serde(rename_all = "snake_case")]
pub enum ManifestTypeKind {
    Request,
    Response,
}

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ManifestTypeState {
    Explicit,
    Implicit,
    Unknown,
}

/// Evidence metadata for how a manifest entry was derived.
#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct TypeEvidence {
    /// Source file path where the type was found
    pub file_path: String,
    /// Start byte offset in the source file
    pub span_start: Option<u32>,
    /// End byte offset in the source file
    pub span_end: Option<u32>,
    /// The call's text as the inference located it, when it was located by
    /// text rather than by span. With `span_start`/`span_end` this is the
    /// locator a later run retypes a carried consumer's call by
    /// (carrick#2567), so it names the node the type came from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expression_text: Option<String>,
    /// The line `expression_text` starts on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expression_line: Option<u32>,
    /// Line number in the source file
    pub line_number: u32,
    /// Kind of inference performed for this type
    pub infer_kind: InferKind,
    /// Whether the type was explicitly annotated
    pub is_explicit: bool,
    /// Current state of the type extraction
    pub type_state: ManifestTypeState,
    /// The values a producer's published type was read from: each success
    /// send or returned value, or the one body read, as the compiler engine
    /// reported them (carrick#4244). `span_start`/`span_end` name the ask on
    /// a producer (the registration), so the values sit here. Written by
    /// `read_place::store_read_places` only; empty on every other entry.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub value_spans: Vec<ValueSpan>,
}

/// One value a producer's type was read from: a node in a repo file, as
/// TypeScript positions (UTF-16 code units from 0, `[start, end)`), the unit
/// of `TypeEvidence::span_start`. The file is repo-relative and may differ
/// from the entry's own (an imported handler's values sit in its file).
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct ValueSpan {
    pub file_path: String,
    pub span_start: u32,
    pub span_end: u32,
}

/// Entry in the type manifest mapping endpoints to their type information
#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct TypeManifestEntry {
    /// Operation identity. Flattened so the JSON keeps the flat
    /// `protocol`/`method`/`path` fields the manifest matcher reads.
    #[serde(flatten)]
    pub key: OperationKey,
    /// Whether this is a producer or consumer
    pub role: ManifestRole,
    /// Whether this entry represents request or response
    pub type_kind: ManifestTypeKind,
    /// The type alias used in the bundled .d.ts file
    pub type_alias: String,
    /// Source file path where the type was found
    pub file_path: String,
    /// Line number in the source file
    pub line_number: u32,
    /// Whether the type was explicitly annotated
    pub is_explicit: bool,
    /// Current state of the type extraction
    pub type_state: ManifestTypeState,
    /// Evidence metadata for this entry
    pub evidence: TypeEvidence,
    /// Original declaration text as written (preserves named types for readability).
    /// Generated at CI time by the sidecar's DefinitionResolver.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub resolved_definition: Option<String>,
    /// Compiler-expanded form with all types fully inlined.
    /// Generated at CI time via ts-morph's type.getText() with NoTruncation.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expanded_definition: Option<String>,
    /// The LLM-emitted type-anchor symbol for this op (e.g. `StatusResponse`),
    /// joined from the file-analyzer result by `(file_path, line_number)`. Unlike
    /// `type_alias` (the synthetic `Endpoint_<hash>_Response` name), this is the
    /// real source symbol the eval anchor metric scores against. `None` when the
    /// model emitted no anchor for this op.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub primary_type_symbol: Option<String>,
    /// Where the type the entry's published text was printed from is DECLARED
    /// (carrick#649, carrick#2148).
    ///
    /// `file_path`/`line_number` above are the site the operation was extracted
    /// at: where the type is USED, which answers "where is this type defined"
    /// wrongly. This states the declaration itself. The compiler engine reports
    /// it with each answer (past any barrel, at the declaration's name), and
    /// one scanner pass, `type_home::store_type_homes`, is its only writer. An
    /// entry with a symbol states a home only when the home names that symbol;
    /// an entry with no symbol states the engine's, and only this field then
    /// carries the name. A request or response validated by a schema `const`
    /// is homed at that const, marked [`TypeHomeKind::Schema`] (H3).
    ///
    /// `None` for a shape nobody named, a TypeScript lib type, framework
    /// machinery, a type declared in a package's own typings, a decided
    /// abstain, a declaration outside the repo, and a home that names another
    /// type than the entry's symbol. Never a guess.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub defined_in: Option<TypeHome>,
    /// Why this entry's type carries `any`/`unknown`, and where (carrick#376).
    ///
    /// A bare `any` in a published endpoint type answers nothing: a reader
    /// cannot tell "this field really is untyped" from "the dependency that
    /// declares it was not installed when the scan ran". Each entry names the
    /// member path and the cause the layer that produced it actually knew —
    /// the inferrer's reason for declining to read a payload, and the capture
    /// self-check's structural findings, merged and sorted by path.
    ///
    /// Empty when the type carries no top type, and empty is not a claim that
    /// it does not: a layer with no cause records `not_recorded` rather than
    /// guessing, and an entry with no type at all has nothing to walk.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub any_provenance: Vec<crate::services::type_sidecar::TypeProvenance>,
    /// A producer response's type as its handler returns it, fully inlined,
    /// with no literal widened (carrick#1516).
    ///
    /// `expanded_definition` is what the compiler infers for the handler, and
    /// TypeScript widens a literal the handler returns in an object property,
    /// an array element or a return (`scope: row.parentId ? 'specific' :
    /// 'all'` is inferred `scope: string`). This is the same inference with
    /// those literals kept (`scope: "all" | "specific"`). The published type is
    /// still `expanded_definition`; this only tells a consumer that accepts
    /// every value the handler sends from one the published type really
    /// breaks.
    ///
    /// `None` unless it differs from `expanded_definition`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unwidened_definition: Option<String>,
    /// carrick#2100, a producer response only: the response was owed an
    /// unwidened reading and the sidecar ran out of time before making it, so
    /// `unwidened_definition` is absent for want of time. A pair judged
    /// incompatible against `expanded_definition` alone is then published
    /// unverifiable: the mismatch may be a literal the compiler widened.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub unwidened_out_of_budget: bool,
    /// A producer response whose union the handler chooses by a field of the
    /// incoming message (carrick#2054): which fields it reads, and the type
    /// each stated value of one placed field receives. The published type is
    /// still `expanded_definition`; the check narrows it to the case a call
    /// states. `None` on every entry whose union no request read decides.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub response_modes: Option<ResponseModes>,
    /// What a consumer call states about the incoming message it sends
    /// (carrick#2054), by where it states it: the literal values of the
    /// request body's top-level keys and of its query string, read by the
    /// request summaries. Empty on every call they did not state.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub stated_values: StatedValues,
    /// The root field a GraphQL producer response is read from
    /// (carrick#4403): `{"type":"Query","field":"invoice"}`, where `type` is
    /// a key of the service's [`CloudRepoData::graphql_types`]. Stamped on
    /// the SDL producer's Response entry only; `None` on every other entry.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub graphql_root: Option<crate::graphql::GraphqlRoot>,
    /// Where the entry's type was read, when that is not the scan's own
    /// locator (model-built index T3): `model_place` for a type read at a
    /// place a model found. Such a type is stated: a finding on a pair that
    /// reads it folds to `candidate` ([`Self::read_at_model_place`]). Absent
    /// on every other entry.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "ManifestAnchorOrigin::read_leniently"
    )]
    pub anchor_origin: Option<ManifestAnchorOrigin>,
    /// What v1 printed for this entry before a top type inside its printed
    /// shape demoted it to `Unknown` (carrick#1752). `None` on every entry
    /// v1 did not answer with a shape. Scan-local: never written to the blob.
    #[serde(skip)]
    pub v1_before_demotion: Option<V1Demotion>,
}

/// Where a manifest entry's type was read ([`TypeManifestEntry::anchor_origin`]).
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ManifestAnchorOrigin {
    /// At a place a model found for the side (model-built index T3).
    ModelPlace,
}

impl ManifestAnchorOrigin {
    /// A value this build does not know (a later release's) reads as none,
    /// never as an unreadable manifest.
    fn read_leniently<'de, D>(deserializer: D) -> Result<Option<Self>, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let value = Option::<serde_json::Value>::deserialize(deserializer)?;
        Ok(value.and_then(|value| serde_json::from_value(value).ok()))
    }
}

impl TypeManifestEntry {
    /// True when the entry's type was read at a place a model found: the one
    /// test every fold of a finding's source reads (R7).
    pub fn read_at_model_place(&self) -> bool {
        self.anchor_origin == Some(ManifestAnchorOrigin::ModelPlace)
    }
}

/// What a demoted v1 shape said, kept for the rest of the scan
/// ([`TypeManifestEntry::v1_before_demotion`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct V1Demotion {
    /// The state v1 gave the entry. v1's text cannot say who put the top type
    /// there; the capture's record can, later in the same scan, and when it
    /// shows the source declared it, this is the state the entry returns to.
    pub state: ManifestTypeState,
    /// v1's text holds `any` as a type (carrick#3995). When nothing places
    /// the top type, the entry's root finding says `any` rather than
    /// `unknown`, because that is what a reader of the printed shape sees.
    pub holds_any: bool,
    /// v1 printed a bare top type with no shape (carrick#4046), so there is no
    /// shape to place a top type in: `state` is `Implicit`, the state an entry
    /// with no demotion record settles to, and `holds_any` is the bare word.
    pub bare: bool,
}

/// A producer response's modes (carrick#2054): see
/// [`TypeManifestEntry::response_modes`].
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct ResponseModes {
    /// Every message field the union depends on, sorted.
    pub reads: Vec<crate::services::type_sidecar::MessageRead>,
    /// One case per value the handler compares the one placed field with,
    /// and `value: None` for any other value, when the handler has a body for
    /// one. Empty when `reads` is not one placed field whose every test was
    /// read: such a union depends on the message in a way no stated value
    /// selects.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cases: Vec<ResponseModeCase>,
}

/// The union one stated value receives (carrick#2054).
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct ResponseModeCase {
    /// The value; `None` for any value no other case names.
    #[serde(default)]
    pub value: Option<String>,
    /// The capture alias that carries this case's type in the stub.
    pub alias: String,
    /// The case's type, fully inlined. `None` when the capture could not
    /// publish it, and then no call is narrowed to it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expanded: Option<String>,
}

/// What a call states about the message it sends, by source (carrick#2054):
/// field name to the literal value the source writes.
pub type StatedValues = std::collections::BTreeMap<
    crate::services::type_sidecar::MessageSource,
    std::collections::BTreeMap<String, String>,
>;

/// The declaration site of a manifest entry's anchor symbol (carrick#649).
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct TypeHome {
    /// Repo-root-relative path of the file that DECLARES the symbol, in the
    /// same form the rest of the manifest's paths take.
    pub file_path: String,
    /// 1-based line of the declaration.
    pub line_number: u32,
    /// The declared symbol, named as the declaring file names it.
    pub symbol: String,
    /// What the declaration is, where it is not a type (carrick#2148 H3).
    /// Absent for a type declaration: an interface, a type alias, a class or
    /// an enum. A reader that prints the home names it by this.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<TypeHomeKind>,
}

/// What a [`TypeHome`] declares, where it is not a type.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[serde(rename_all = "snake_case")]
pub enum TypeHomeKind {
    /// The `const` of a schema value a request or response is validated by
    /// (`guard('json', NewTicket)`, `NewTicket.safeParse(body)`). The contract
    /// is the schema's input or output type; the const is a value, never a type
    /// a reader can import as one.
    Schema,
}

/// One DIRECTION of a pairing's type check: the request types compared against
/// each other, or the response types (carrick#822).
///
/// A pairing is two independent comparisons that happen to share a producer
/// and a consumer. Folding them into one verdict lost the only thing a reader
/// needs to act: which half the answer is about. On a real pair the request
/// halves proved a mismatch (`passwordHash` missing) while the response halves
/// compared nothing (the consumer's response type is `any`), and the folded row
/// stated both side by side with no way to tell them apart — a proven mismatch
/// read as "the check compared nothing".
///
/// `verdict` and `resolved` answer different questions and both are needed.
/// `verdict` is what the probe returned. `resolved` is whether it returned it
/// over two KNOWN types: the probe gates are whole-type only, so a side
/// carrying `any` three members down clears every gate and then reads
/// compatible against any counterparty shape. A `compatible` verdict with
/// `resolved: false` establishes nothing.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct DirectionVerdict {
    /// What the check returned for THIS direction: `compatible`,
    /// `incompatible`, or `unverifiable` (reached and could not verify).
    pub verdict: crate::operation::TypeVerdict,
    /// The mismatch diagnostic, present iff `verdict == incompatible`. Named
    /// `reason` and not `mismatch_reason` because on this struct there is only
    /// one reason a verdict can carry, and it is this direction's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    /// Whether `verdict` is a comparison between two KNOWN types on this
    /// direction, or the absence of one (carrick#730/#734). True only when the
    /// check's deep walk over both sides of THIS direction found no
    /// `any`/`unknown` at any depth. One exception: a request direction where
    /// the inferrer decided the call sends no body (root reason
    /// `no_request_body`, carrick#2674) is resolved though its type prints
    /// `unknown`, because the decision is the reading. A bare `unknown` with
    /// no such reason stays unresolved.
    pub resolved: bool,
    /// Which side, and where in it, left this direction unresolved. Present
    /// only alongside `resolved: false`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unresolved_reason: Option<String>,
    /// Statements about this direction's comparison that are neither the
    /// verdict nor an unresolution (carrick#1341): an optionality gap that is
    /// legal and still a drift, and the note that the comparison was made
    /// against the serialised form.
    ///
    /// This field exists because `reason` cannot hold either of them. `reason`
    /// is present iff the verdict is `incompatible`, and both statements are
    /// true of pairs the check called COMPATIBLE — an always-sent field the
    /// receiver declares optional assigns, and the wire allowance
    /// (carrick#1340) is precisely what made a producer `Date` read as a
    /// `string` agree. Putting either in `reason` would make a compatible row
    /// read as a mismatch on the cloud side.
    ///
    /// Empty on a row with nothing to add, and `skip_serializing_if` keeps it
    /// off the wire there, so an unchanged verdict is byte-identical to what
    /// the pre-#1341 scanner wrote. A NOTE NEVER MOVES A VERDICT: readers
    /// render it as an observation beside the direction's sentence, and the
    /// verdict comes from the judge (carrick#730/#734).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub notes: Vec<String>,
    /// carrick#1516: the producer's published type does not fit what the
    /// consumer does with it, and what its handler actually returns does.
    /// TypeScript widened a literal the handler returns (`scope: 'all' |
    /// 'specific'` published as `scope: string`), so the declared contract is
    /// wider than the values sent. Set only on a `compatible` verdict, which is
    /// what it is: the values fit. A note says where the published type fails.
    ///
    /// A field beside the verdict, not a verdict value of its own, so a reader
    /// that does not know it reads the row as the compatible it is (an older
    /// scanner parsing a peer's blob included). `false` stays off the wire, so
    /// every other row is byte-identical to what the pre-#1516 scanner wrote.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub producer_wider: bool,
    /// What a model reading both ends said of this direction, and what it
    /// did to the verdict (contract F-V,
    /// [`crate::engine::type_compat_v2::pair_judge`]). A `decided` verdict is
    /// the model's, unsure: `resolved` is false. Absent on every direction no
    /// answer reached, so those rows are byte-identical to before; an object
    /// this build cannot read is no model.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "crate::engine::type_compat_v2::pair_judge::read_model_leniently"
    )]
    pub model: Option<crate::engine::type_compat_v2::pair_judge::ModelVerdict>,
}

impl Ord for DirectionVerdict {
    /// Field order only, so the structs that embed this stay sortable. NOT the
    /// verdict precedence — that is [`crate::operation::TypeVerdict::combine`]
    /// (incompatible > unverifiable > compatible), and nothing may derive a
    /// worst-wins fold from this ordering.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        fn rank(v: crate::operation::TypeVerdict) -> u8 {
            match v {
                crate::operation::TypeVerdict::Compatible => 0,
                crate::operation::TypeVerdict::Incompatible => 1,
                crate::operation::TypeVerdict::Unverifiable => 2,
            }
        }
        // Every field is in the tuple, `notes` included: `SdkEdge` derives
        // `Ord`, so two verdicts differing only in their notes must not
        // compare `Equal` while `PartialEq` calls them different. A field
        // added here and not there breaks the Ord/Eq contract silently.
        (
            rank(self.verdict),
            &self.reason,
            self.resolved,
            &self.unresolved_reason,
            &self.notes,
            self.producer_wider,
            &self.model,
        )
            .cmp(&(
                rank(other.verdict),
                &other.reason,
                other.resolved,
                &other.unresolved_reason,
                &other.notes,
                other.producer_wider,
                &other.model,
            ))
    }
}

impl PartialOrd for DirectionVerdict {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

/// A persisted per-pair type-compatibility verdict, keyed by CANONICAL pair
/// identity (never display labels — that is the #324 fail-open trap). Emitted at
/// scan time from the cross-repo [`crate::analyzer::CrossRepoMatch`] edges this
/// repo's calls participate in as the consumer, so the cloud MCP
/// `check_compatibility` tool can surface the REAL type-compat verdict CI
/// already computes instead of a structural-matching-only answer.
///
/// Only edges the check actually REACHED are persisted, so no verdict here is
/// ever a fabricated `compatible`: a pair with no stored row is "not compared",
/// which is a different state from a pair the check reached and could not
/// verify (carrick#811). The four key fields are the exact
/// `OperationKey::canonical()` / `service_name ?? repo_name` strings the cloud
/// reconstructs from the same persisted blob it already reads, so the join is
/// byte-identical and drift-free.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct CompatVerdict {
    /// Producer repo id (`service_name ?? repo_name`).
    pub producer_repo: String,
    /// Producer endpoint `OperationKey::canonical()` (e.g. `http|GET|/orders/:id`).
    pub producer_key: String,
    /// Consumer repo id (`service_name ?? repo_name`).
    pub consumer_repo: String,
    /// Consumer call `OperationKey::canonical()` (host-free, URL-normalized;
    /// equal to the persisted `DataFetchingCall::canonical_path` for every edge
    /// that yields a match).
    pub consumer_key: String,
    /// The check's answer for the REQUEST direction — the consumer's request
    /// body against the producer's declared request type.
    ///
    /// Absent when the check filed no outcome for this direction (no request
    /// type on one side, so there was nothing to compare), which is not a
    /// verdict of any kind. A row with neither direction present is never
    /// persisted: an absent row means nothing was compared, and that is the
    /// only thing absence means.
    ///
    /// Replaces the folded `verdict`/`compatible`/`mismatch_reason`/`resolved`
    /// pair-level fields (carrick#822). A blob written by a scanner that
    /// predates the split carries those instead and neither direction here; the
    /// old keys are gone from this struct, so such a row deserializes with both
    /// directions `None` and states nothing, never "compatible".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub request: Option<DirectionVerdict>,
    /// The check's answer for the RESPONSE direction — the producer's declared
    /// response type against what the consumer's call site expects back. Absent
    /// on the same terms as [`CompatVerdict::request`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub response: Option<DirectionVerdict>,
    /// Every consumer CALL SITE this row folded, with that site's own answer
    /// (carrick#1385).
    ///
    /// The four key fields above name a canonical pair, and several call sites
    /// routinely land on one: a hook that sets a request up, the client method
    /// it calls, and the line that issues the request are three sites on one
    /// `(METHOD, path)`. The fold above is what a reader with one row and
    /// several sites to attach it to needs; it is not what a reader listing
    /// those sites needs, and quoting the folded row against each of them
    /// states the worst site's verdict about sites that never produced it.
    ///
    /// The scan already files every outcome per site — the verdict key is
    /// `(producer method, normalized producer path, (consumer file, consumer
    /// line))` — so this field retains what the fold collapses rather than
    /// computing anything new.
    ///
    /// INVARIANT, and the test `the_pair_row_is_the_fold_of_its_sites` asserts
    /// it: the pair-level `request`/`response` are the worst-wins fold of the
    /// sites listed here. A reader that ignores this field reads exactly what
    /// it read before the field existed.
    ///
    /// Empty only on a blob written before the field existed: a persisted row
    /// folded at least one site by construction.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sites: Vec<CompatVerdictSite>,
    /// Scanner release that produced this verdict (`CARGO_PKG_VERSION`), so a
    /// reader can see how stale the verdict is relative to the current scanner.
    pub scanner_version: String,
}

/// One consumer call site's own answer, inside the pair row that folds it
/// (carrick#1385).
///
/// The directions are read exactly as [`CompatVerdict::request`] and
/// [`CompatVerdict::response`] are: absent means the check filed no outcome
/// for that half of THIS site, which is not a verdict of any kind.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct CompatVerdictSite {
    /// The call site, `"<file>:<line>"`, repo-relative.
    ///
    /// Written as the canonical `(file, line)` identity the check filed the
    /// outcome under, so any column suffix an edge carried is gone and the
    /// string joins byte-for-byte against `parse_file_location` of the
    /// consumer row's own `file_location`. Repo-relative because
    /// `attach_compat_verdicts` runs after `relativize_cloud_paths`.
    pub consumer_location: String,
    /// This site's REQUEST direction. See [`CompatVerdict::request`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub request: Option<DirectionVerdict>,
    /// This site's RESPONSE direction. See [`CompatVerdict::response`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub response: Option<DirectionVerdict>,
    /// Which layer the rows behind this site's pairing come from (plan B1,
    /// cloud#1421): `fact` when the producer rows and this call are all
    /// stated by the source, `candidate` when any is the model's or the scan
    /// holds no row for the call. The same fold the site's `type_mismatch`
    /// finding carries as `edge_source`, so a reader of the blob never
    /// re-derives it from the routes' and calls' `resolution_source`.
    ///
    /// Absent when unstated (a row recorded no source), and on a blob written
    /// before the field: readers take absence as "not stated", never
    /// "candidate", as they do on the finding. Per site, not per pair: two
    /// sites on one pair can rest on different rows.
    ///
    /// Whether the type side was reached is already per direction
    /// (`resolved`), so no `verdict_state` is stored beside it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub edge_source: Option<crate::findings::EdgeSource>,
}

/// A consumer call that reaches a producer endpoint through a published npm
/// client rather than over a URL the consumer writes (carrick#466, cloud#370).
///
/// The consumer's own source contains no route at all — it writes
/// `ledger.payments.create(...)` — so the direct HTTP matcher can never see
/// the pair. This edge is that relationship recorded explicitly: the candidate
/// call site, the SDK member it lands on, and the producer endpoint the SDK's
/// own outbound call at that member already matched. It is deliberately its
/// own relationship and never folded into `endpoints`/`calls`: projecting SDK
/// traffic into HTTP matching is the known false-positive class the
/// [`crate::external_call_candidates`] design exists to avoid.
///
/// Stored on the CONSUMER's blob, keyed by the same canonical identities as
/// [`CompatVerdict`] (`OperationKey::canonical()` and `service_name ??
/// repo_name`), so the cloud joins it to the producer endpoint by exact match.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct SdkEdge {
    /// Consumer service id (`service_name ?? repo_name`).
    pub consumer_repo: String,
    /// `"file:line"` of the consumer's call, repo-relative.
    pub consumer_location: String,
    /// The npm package the client was imported from, exactly as the
    /// `package.json` names it.
    pub package: String,
    /// Which export of the package the receiver came from: `default`, or the
    /// named export. `None` for a namespace import, which never produces an
    /// edge (it resolves to no single member).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub import_symbol: Option<String>,
    /// The callee as written at the consumer's call site: `ledger.payments.create`.
    pub callee: String,
    /// Service id of the repo publishing `package`.
    pub sdk_repo: String,
    /// The member path inside the SDK, without the root binding:
    /// `payments.create`.
    pub sdk_member: String,
    /// `"file:line"` of that member in the SDK repo, repo-relative to it.
    pub sdk_location: String,
    /// Producer service id (`service_name ?? repo_name`).
    pub producer_repo: String,
    /// Producer endpoint `OperationKey::canonical()` (e.g.
    /// `http|POST|/v1/payments`), byte-identical to the producer endpoint's own
    /// key so the cloud de-orphans by exact match.
    pub producer_key: String,
    /// The REQUEST direction of the SDK→producer pair, carried verbatim from
    /// the `CrossRepoMatch` the SDK's own call formed — or, when the SDK repo
    /// is not a current service this run, from the [`CompatVerdict`] the SDK
    /// repo's own scan persisted for the same canonical pair.
    ///
    /// `None` = nothing was compared for this direction, never "compatible"
    /// (#324). That includes an edge whose verdict came off a peer blob written
    /// before the per-direction split: those rows state no direction at all,
    /// and nothing is what this edge then says until the peer rescans.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub request: Option<DirectionVerdict>,
    /// The RESPONSE direction of the same pair, on the same terms as
    /// [`SdkEdge::request`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub response: Option<DirectionVerdict>,
    /// Scanner release that produced this edge (`CARGO_PKG_VERSION`).
    pub scanner_version: String,
}

/// SDK-mediated calls the join could not turn into an edge, aggregated per
/// package and reason.
///
/// Recorded rather than dropped so the surface can say "this package is
/// called, and here is why nothing is known about where those calls land"
/// instead of silently showing nothing. `reason` is one of
/// `no_sdk_repo_in_project`, `member_not_found`, `receiver_unresolved`,
/// `no_matching_producer`.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct SdkUnresolved {
    pub package: String,
    pub count: usize,
    pub reason: String,
}

/// One file the model was asked about and did not answer for.
///
/// Sent with the write actions so the cloud can apply its first-scan partial
/// rule: a service with no hosted rows accepts the partial index and echoes
/// this list back, and a service that already has rows refuses it. `reason` is
/// [`crate::agent_service::AgentCallError::code`] verbatim, or the scanner's
/// own code for a file it never sent (`file_too_large`).
///
/// The same shape names a file lost for good (`final_losses`, carrick#2488),
/// which the partial rule never counts.
///
/// A file a budget refused is never in this list (carrick#555): nothing failed
/// there, so there is nothing for the cloud to decide about.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct UnanalysedFile {
    pub path: String,
    pub reason: String,
}

/// What the engine knows about this run before it opens it.
pub struct RunContext {
    /// `owner/repo` from the git remote, when this clone has one. The laptop
    /// gate keys on it; the CI path derives repo identity from the signed
    /// OIDC claims instead and never reads this.
    pub repo_full_name: Option<String>,
    /// HEAD's commit.
    pub commit: String,
    /// The working tree carries changes HEAD does not describe.
    pub dirty: bool,
}

/// What opening the run told the scanner.
#[derive(Debug, Default)]
pub struct RunStart {
    /// The cloud's "candidates not refreshed since …" sentence, or `None`.
    /// Printed before the scan starts, so a capped run says so at the top
    /// rather than surprising the user at the end.
    pub allowance_sentence: Option<String>,
    /// Services of this repo that already have hosted rows, or `None` when
    /// this is not a laptop run and the question was never asked. An empty
    /// list means every service is a first index, which is what lets the
    /// scanner skip its own lost-file abort and let the cloud decide (§4).
    pub indexed_services: Option<Vec<String>>,
}

impl RunStart {
    /// Whether this run is a laptop scan.
    ///
    /// Read off `indexed_services` rather than a second flag, because only
    /// `start-scan` answers that question and only the laptop path asks it —
    /// two fields could disagree, and this one cannot.
    pub fn is_laptop(&self) -> bool {
        self.indexed_services.is_some()
    }
}

/// Why one service's type extraction failed. Structured rather than a
/// prose string so the finding, the terminal report, and the index all read
/// the same two fields.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct TypeDegradation {
    /// Which stage lost the types: `spawn`, `init`, `resolve`, `capture`.
    pub stage: String,
    /// The underlying error, verbatim.
    pub detail: String,
}

/// Which build of the scanner wrote a blob; see [`CloudRepoData::scanner_build`].
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct ScannerBuild {
    /// The scanner repo's commit the binary was compiled from (full object id).
    pub commit: String,
    /// The binary's sources (`src`, `crates`, `build.rs`, `Cargo.toml`,
    /// `Cargo.lock`) had tracked changes that commit does not hold.
    pub dirty: bool,
}

impl ScannerBuild {
    /// The running binary's own build, compiled in by `build.rs`, or `None`
    /// for a debug build (carrick#2157) or one made where no commit could be
    /// named.
    pub fn current() -> Option<Self> {
        let commit = env!("CARRICK_BUILD_COMMIT");
        (!commit.is_empty()).then(|| Self {
            commit: commit.to_string(),
            dirty: env!("CARRICK_BUILD_DIRTY") == "true",
        })
    }
}

/// Writes a hash map with its keys sorted (carrick#1847).
///
/// Whatever stores the blob compares it byte for byte, and a `HashMap` writes
/// its entries in an order that differs with every process and every map, so
/// two scans of one tree uploaded different bytes for the same index. The
/// three maps this is used on stay `HashMap`s in memory, because the passes
/// that fill them share the type; only what is written is ordered. The wire
/// shape does not move: the same object, with the same keys and values.
mod sorted_keys {
    use serde::{Serialize, Serializer};
    use std::collections::{BTreeMap, HashMap};

    pub fn map<S, V>(map: &HashMap<String, V>, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
        V: Serialize,
    {
        serializer.collect_map(map.iter().collect::<BTreeMap<_, _>>())
    }

    pub fn optional_map<S, V>(
        map: &Option<HashMap<String, V>>,
        serializer: S,
    ) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
        V: Serialize,
    {
        map.as_ref()
            .map(|map| map.iter().collect::<BTreeMap<_, _>>())
            .serialize(serializer)
    }
}

#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct CloudRepoData {
    pub repo_name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub service_name: Option<String>, // Service name from carrick.json for cross-repo resolution
    pub endpoints: Vec<ApiEndpointDetails>,
    pub calls: Vec<ApiEndpointDetails>,
    pub mounts: Vec<Mount>,
    #[serde(serialize_with = "sorted_keys::map")]
    pub apps: HashMap<String, AppContext>,
    #[serde(default)]
    pub imported_handlers: Vec<(String, String, String, String)>,
    #[serde(serialize_with = "sorted_keys::map")]
    pub function_definitions: HashMap<String, FunctionDefinition>,
    pub config_json: Option<String>,
    pub package_json: Option<String>,
    pub packages: Option<Packages>, // Structured package data for dependency analysis
    pub last_updated: DateTime<Utc>,
    pub commit_hash: String,
    /// The working tree carried changes `commit_hash` does not describe.
    ///
    /// In the blob rather than on the envelope because it QUALIFIES
    /// `commit_hash`, which is already here: the blob's sentence is "this is
    /// the index at 4f2a1c9", and for a dirty tree that sentence is false
    /// without this field — every later reader of `previous_data` would
    /// inherit the false version. Absent on a CI scan and on every blob
    /// written before the field existed, both of which mean "clean".
    ///
    /// Wire contract: carrick-cloud
    /// `docs/internal/reference/laptop-scan-seam.md` §2.2.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dirty: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mount_graph: Option<MountGraph>, // Mount graph for framework-agnostic analysis
    /// Bundled TypeScript type definitions (.d.ts content)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bundled_types: Option<String>,
    /// Type manifest mapping endpoints/calls to their type aliases
    #[serde(skip_serializing_if = "Option::is_none")]
    pub type_manifest: Option<Vec<TypeManifestEntry>>,
    /// Cached per-file LLM analysis results for incremental re-analysis
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "sorted_keys::optional_map"
    )]
    pub file_results: Option<HashMap<String, FileAnalysisResult>>,
    /// Cached framework detection result
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cached_detection: Option<DetectionResult>,
    /// Cached per-protocol framework guidance
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cached_guidance: Option<ProtocolGuidance>,
    /// Cached machinery-unwrap rules from the extraction_config task.
    /// Reusable under the same `package_json_hash` gate as detection/guidance
    /// (its inputs are the detected stack + dependency names).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cached_extraction_config: Option<crate::services::type_sidecar::ExtractionConfig>,
    /// Hash of package.json content — if it matches, cached detection/guidance are reusable
    #[serde(skip_serializing_if = "Option::is_none")]
    pub package_json_hash: Option<String>,
    /// Cache format version — discard cached data if mismatched
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cache_version: Option<u32>,
    /// Set when this service's type extraction FAILED outright: the sidecar
    /// was missing, never became ready, died mid-run, or the resolution /
    /// capture call errored. `None` means types were resolved (possibly with
    /// per-symbol failures, which are not a degradation of the whole
    /// service). Drives the loud `degraded_types` finding and `has_types`
    /// on the PR-result payload (carrick#535) — before it existed, a dead
    /// sidecar cost the run every type verdict and said so in one log line.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub types_degraded: Option<TypeDegradation>,
    /// Why type extraction was skipped or failed for this service, if it was.
    /// `None` means types were resolved normally. Set so the index records
    /// that this service's data is degraded (endpoints without types) instead
    /// of that being indistinguishable from "endpoints have no types".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub type_extraction_status: Option<String>,
    /// Per-pair type-compat verdicts for cross-repo edges where THIS
    /// repo's calls are the consumer, keyed by canonical pair identity (#351).
    /// Additive and optional: blobs scanned before this field carry `None`, and
    /// the MCP `check_compatibility` tool falls back to structural-matching-only
    /// (fail closed) for any pair without a stored verdict. Populated after
    /// cross-repo type checking by `attach_compat_verdicts`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub compat_verdicts: Option<Vec<CompatVerdict>>,
    /// The operation sides a matched pair waits on whose type the scan could
    /// not place (model-built index T2,
    /// [`crate::engine::type_compat_v2::type_queue`]): each a question the
    /// runner may ask. Ranked by waiting calls, at most
    /// [`crate::engine::type_compat_v2::type_queue::MAX_PER_SERVICE`].
    /// Never an input to a verdict, a row or a finding. Additive and
    /// optional: absent on a service with none and on older blobs.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "crate::engine::type_compat_v2::type_queue::read_leniently"
    )]
    pub type_queue: Option<Vec<crate::engine::type_compat_v2::type_queue::TypeQueueEntry>>,
    /// How many queued sides the cap left out of `type_queue`. Absent when none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub type_queue_not_listed: Option<u32>,
    /// The answers to this service's type-place questions the scan read
    /// (model-built index T3, [`crate::engine::type_compat_v2::type_places`]):
    /// each queued side's status, and for an answered side the place a model
    /// found, never the type read there. Carried from scan to scan, and read
    /// back from the base blob by a pull request run. At most
    /// [`crate::engine::type_compat_v2::type_places::MAX_PER_SERVICE`].
    /// Additive and optional: absent on a service with none and on older
    /// blobs.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "crate::engine::type_compat_v2::type_places::read_leniently"
    )]
    pub type_places: Option<Vec<crate::engine::type_compat_v2::type_places::StoredTypePlace>>,
    /// How many answers the cap left out of `type_places`. Absent when none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub type_places_not_listed: Option<u32>,
    /// The kept pair-judge answers about this consumer's pairs (contract
    /// F-A, [`crate::engine::type_compat_v2::pair_judge`]): each answer with
    /// the packet hash it was given for, and whether it was about this scan's
    /// code. Carried from scan to scan and read back by a pull request run.
    /// At most [`crate::engine::type_compat_v2::pair_judge::MAX_PER_SERVICE`].
    /// Additive and optional: absent on a service with none and on older
    /// blobs; a record this build cannot read is dropped.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "crate::engine::type_compat_v2::pair_judge::read_leniently"
    )]
    pub pair_judgements:
        Option<Vec<crate::engine::type_compat_v2::pair_judge::StoredPairJudgement>>,
    /// How many answers the cap left out of `pair_judgements`. Absent when
    /// none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pair_judgements_not_listed: Option<u32>,
    /// v2 capture stub package for this service ("tsc as the serializer"):
    /// the compiler-emitted declaration tree + pinned deps, captured at scan
    /// time and re-assembled into the synthetic check workspace at cross-repo
    /// time. Inline file map for now; WP5 replaces the transport with
    /// content-addressed S3 tarballs + descriptors. A peer with `None` (or a
    /// mismatched `artifact_version`) is treated as having no surface: its
    /// pairs verdict unverifiable with a re-scan reason, never compatible.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub capture_stub: Option<CaptureStubArtifact>,
    /// Deterministic, AST-only outbound call candidates for this service
    /// (carrick#510). A parallel data channel, not part of the operation
    /// index: these rows are never projected into `endpoints` or `calls`, and
    /// nothing in matching or type compatibility reads them. The downstream
    /// consumer is an egress-inventory surface that enumerates where a service
    /// talks to something it does not own.
    ///
    /// Additive and optional: blobs scanned before the field existed carry
    /// `None`, which reads as "this scan predates the channel", not as "this
    /// service makes no external calls".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub external_call_candidates: Option<Vec<ExternalCallCandidate>>,
    /// The callable surface THIS repo publishes as an npm package
    /// (carrick#466): every member path its entry module exports, anchored to
    /// the source span implementing it. Computed deterministically by
    /// [`crate::sdk_surface`], and read only by the SDK-edge join — nothing in
    /// matching or type compatibility touches it.
    ///
    /// `None` on a repo that publishes no resolvable TypeScript entry, and on
    /// every blob written before the field existed; the join treats the second
    /// case as "member not found" and logs it, because a peer that predates
    /// the channel cannot be told from one with no surface.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sdk_surface: Option<Vec<crate::sdk_surface::SdkMember>>,
    /// SDK-mediated consumer edges where THIS repo is the consumer, computed
    /// at cross-repo time by [`crate::sdk_edges`]. Same storage convention as
    /// `compat_verdicts`: consumer-side only, canonical keys, additive.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sdk_edges: Option<Vec<SdkEdge>>,
    /// Why this repo's remaining SDK calls produced no edge, per package and
    /// reason. Kept beside `sdk_edges` so "no edges" is distinguishable from
    /// "no SDK calls".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sdk_unresolved: Option<Vec<SdkUnresolved>>,
    /// The scanner release (`CARGO_PKG_VERSION`) that produced this upload.
    /// The cloud treats a stored row as current only when the commit hash AND
    /// the `scanner_version` match, so a scanner release re-indexes an
    /// unchanged repo once instead of being short-circuited forever by the hash
    /// alone. Without it, a release that fixes extraction could never refresh a
    /// repo whose code had not moved: the run printed "Uploaded" and the index
    /// kept the rows the previous scanner wrote.
    ///
    /// Additive and optional: blobs written before the field existed carry
    /// `None`. Set on every production upload; test fixtures leave it `None`,
    /// and it is deliberately absent from the placeholder blob the download
    /// path builds for an adjacent repo with no metadata — that row is someone
    /// else's scan, not this scanner's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scanner_version: Option<String>,
    /// The build of the scanner that produced this upload (carrick#1739):
    /// the scanner repo's commit and whether its sources matched it.
    /// `scanner_version` only moves at a release, so a build of main between
    /// two releases stamps the previous one; this field is what says which
    /// code wrote a blob. A release build carries the tag's commit.
    ///
    /// Nothing pairs, gates or ranks on it, on either side: reuse pairing and
    /// the version gate read `scanner_version` and are unchanged. It sits in a
    /// struct of its own because the blob's top-level `dirty` is a different
    /// claim (the scanned tree's, read by the cloud as upload provenance).
    ///
    /// Additive and optional: `None` on blobs written before the field
    /// existed, on test fixtures, and on a binary built outside a git checkout
    /// of the scanner, where no commit can be named without guessing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scanner_build: Option<ScannerBuild>,
    /// What this service's scan could not classify (carrick#705): the files it
    /// lost, the calls it could not place, the operations it has no type for,
    /// each with its reasons capped and its exact total kept.
    ///
    /// Additive and optional. A blob written before the field existed carries
    /// `None`, which reads as "this scanner does not state its boundary" — the
    /// one thing it must never read as is "this scan had no boundary".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub boundary: Option<crate::boundary::ServiceBoundary>,
    /// Handlers in this service that switch on a request field, with the
    /// values each answers (carrick#831).
    ///
    /// A fact about the HANDLER, kept beside the operations rather than inside
    /// them, because a handler states it whether or not it declares a route.
    /// For a routed handler the same fact is also on each operation row as its
    /// own `dispatch` case; for a ROUTELESS one — an API-gateway lambda, where
    /// the route lives in infrastructure and not in the source — this array is
    /// the only place the nine operations behind it are stated at all, and no
    /// operation row is invented for them. Promotion to rows is the
    /// `operations` block in `carrick.json`.
    ///
    /// Nothing in matching reads it. Additive and optional: a blob written
    /// before the field existed carries `None`, which reads as "this scanner
    /// does not state dispatch tables", never as "this service has none".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dispatch_tables: Option<Vec<crate::dispatch::DispatchTable>>,
    /// The service's GraphQL type table (carrick#4403): every object,
    /// interface and union its schemas declare, by name, each field's type
    /// with its wrappers. A producer Response entry's `graphql_root` names
    /// the root type and field it is read from. One table per service, built
    /// by [`crate::graphql::graphql_types`] on every scan from all its schema
    /// files, so it grows with the schema and not with its paths.
    ///
    /// Additive and optional: `None` on a service whose schemas declare no
    /// output type, and on blobs written before the field existed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub graphql_types: Option<crate::graphql::GraphqlTypes>,
    /// Calls the scan saw but could not name (carrick#2438): a library call
    /// whose path, event name or method the code does not state. Labelled
    /// leads for the agent, never rows; nothing in matching, the type check,
    /// the findings or the PR result reads them. At most
    /// [`crate::possible_calls::MAX_PER_SERVICE`] per service. The projection
    /// of [`Self::unread_sites`]'s listed rows (carrick#3688 U3) until that
    /// field's readers are deployed.
    ///
    /// Written wherever the site pass reads the service, on both scan
    /// branches. Additive and optional: `None` is "this scan did not write
    /// the field" (the site pass did not read the service, or the blob
    /// predates it), never "no possible calls".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub possible_calls: Option<Vec<crate::possible_calls::PossibleCall>>,
    /// How many possible calls were left out past the cap. Absent when none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub possible_calls_omitted: Option<u32>,
    /// Every call site the fact layer considered and did not state as a row,
    /// each with the one reason it stopped (carrick#3688 U3,
    /// [`crate::unread_sites`]): the possible calls, and the calls whose walk
    /// stopped with no labelled library call. At most
    /// [`crate::unread_sites::MAX_PER_SERVICE`] per service, labelled rows
    /// first, then whole files in a fixed sample order. Never a row, never an input to matching, findings or the PR
    /// result. Written wherever the site pass reads the service. Additive
    /// and optional: `None` is "this scanner did not state it", never "none".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unread_sites: Option<Vec<crate::unread_sites::UnreadSite>>,
    /// The exact count of unread sites, past the cap too. Absent when none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unread_sites_total: Option<u32>,
    /// The exact count of unread sites per reason, past the cap too. Absent
    /// when none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unread_sites_by_reason:
        Option<std::collections::BTreeMap<crate::request_summary::Stop, u32>>,
    /// Per file, how many unread sites the cap left out of `unread_sites`
    /// (carrick#3688 U7). Keys are spelled exactly as `UnreadSite.file`.
    /// Present only when the cap cut rows, never empty, never a zero entry;
    /// then `unread_sites_total` is the listed rows plus the sum of these.
    /// Absent with `unread_sites_total` above the listed rows is a blob
    /// from before this key: which files were cut is unknown. Top level,
    /// never inside `boundary`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unread_sites_not_listed: Option<std::collections::BTreeMap<String, u32>>,
    /// The service's own definitions that waiting call sites stop on, busiest
    /// first, at most [`crate::claim_queue::MAX_PER_SERVICE`]
    /// ([`crate::claim_queue`]). Never a row, never an input to matching,
    /// findings or the PR result. Additive and optional: absent when no
    /// definition waits, and on blobs written before the field existed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub claim_queue: Option<Vec<crate::claim_queue::ClaimQueueEntry>>,
    /// How many definitions the cap left out of `claim_queue`. Absent when
    /// none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub claim_queue_not_listed: Option<u32>,
    /// How many waiting call sites have no definition to ask about (the
    /// rows do not resolve the call, or it is written at module level).
    /// Absent when none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub claim_queue_unresolved: Option<u32>,
    /// The same sites by why, one word each ([`crate::claim_queue::cause`]):
    /// the counts sum to `claim_queue_unresolved`. Absent when none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub claim_queue_unresolved_by_cause: Option<std::collections::BTreeMap<String, u32>>,
    /// The kept answers about the service's own wrappers this scan read,
    /// with every queue entry's status, at most
    /// [`crate::house_claims::MAX_PER_SERVICE`] ([`crate::house_claims`]):
    /// what its rows with an `inference.claim` mark were stated from. Never
    /// an input to matching. Additive and optional: absent when the scan
    /// read none, and on blobs written before the field existed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub house_claims: Option<crate::house_claims::ClaimsFile>,
    /// What the call-through pass reads of this service from another one
    /// (carrick#2378): its model rows at calls through its own code, its
    /// definitions that hand back a request's parsed body, and its calls
    /// whose value is not handed back. Written for an analysed service and
    /// read back when `--changed-only` carries it, so the rows of the
    /// services analysed beside it settle as a full scan settles them.
    ///
    /// Scanner-only: the cloud stores it and hands it back. Absent on a
    /// service with none, and on blobs written before the field existed,
    /// which read as a service with none: what a carried service stated
    /// before.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub call_through: Option<crate::call_through::StoredCallThrough>,
    /// Where this service's route chains leave it (carrick#2474 R5c): the
    /// route segments that end at a parameter nothing in the service calls
    /// or at a callback option, the calls it hands to another service's
    /// functions, and the callbacks its functions call. Written for an
    /// analysed service and read back when `--changed-only` carries it, so
    /// the routes of the services analysed beside it resolve across services
    /// as a full scan resolves them.
    ///
    /// Scanner-only: the cloud stores it and hands it back unread, as it
    /// does `call_through`. Absent on a service with none, with the receiver
    /// trace off, and on blobs written before the field existed, which read
    /// as a service with none: what a carried service recorded before.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub route_boundaries: Option<crate::request_summary::decided_sites::RouteBoundaries>,
    /// What this service's sidecars held at their peak when it was analysed
    /// (carrick#3083). Written for every analysed service; a carried service
    /// keeps its stored blob, peaks included. Nothing reads it yet: the next
    /// scan will size its width by it (carrick#3084).
    ///
    /// Scanner-only: the cloud stores it and hands it back unread. Absent on
    /// blobs written before the field existed, which read as "no peak
    /// known". Not part of `CACHE_VERSION`. Peaks differ from run to run, so
    /// a compare of two blobs drops it as it drops `last_updated`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub memory_peaks: Option<MemoryPeaks>,
    /// Member calls the scan saw and could not tie to a definition of the
    /// service ([`crate::unfollowed_calls`], carrick#813): `store.read()` on
    /// an interface-typed receiver, a call on a value typed `any`. Labelled
    /// leads for `get_callers`, never edges and never an input to matching,
    /// the type check or findings. Sorted by file then line, at most
    /// [`crate::unfollowed_calls::MAX_PER_SERVICE`]; the exact count is
    /// `unfollowed_member_calls_total`.
    ///
    /// Written only when the run walks the compiler's position rows. Absent
    /// otherwise, and on blobs written before the field existed, so a blob
    /// with none is byte for byte what it was. Wire contract:
    /// `tests/fixtures/unfollowed-calls/contract.json`, pinned by hash on
    /// both sides.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unfollowed_member_calls: Vec<crate::unfollowed_calls::UnfollowedMemberCall>,
    /// How many unfollowed member calls the scan saw: exact, beside the
    /// capped list. Absent when there are none.
    #[serde(default, skip_serializing_if = "crate::unfollowed_calls::is_zero")]
    pub unfollowed_member_calls_total: u32,
    /// The service's type-reach record, stored as its own object beside this
    /// blob (carrick#3101): the gzipped object's digest and length.
    ///
    /// Set by the store, never by the scan: the cloud stamps it after it has
    /// checked the object it holds (carrick-cloud#2785), and the local
    /// stores after they wrote it. So a blob never names a record its store
    /// does not hold. A struct, not an enum, because [`read_peer_blob`]
    /// refuses an enum value it does not know. Not part of `CACHE_VERSION`;
    /// a blob without it makes a PR scan re-type the service whole.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub type_reach: Option<TypeReachRef>,
    /// The service's position-rows record, stored as its own object beside
    /// this blob (carrick#3086): the gzipped walk file's digest and length,
    /// and the two strings that say what walked it. Set by the store like
    /// [`Self::type_reach`], never by the scan, and never carried forward by
    /// the cloud. A blob without it makes a scan walk the service.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub position_rows: Option<PositionRowsRef>,
    /// The service's final pair outcomes as a consumer, written by a main
    /// scan (carrick#3104): a pull request scan takes main's outcome for a
    /// pair its change cannot reach. Set from the run on every payload a
    /// main scan writes, carried ones included; never on a PR run's.
    ///
    /// Read leniently: a record this build cannot read is no record, and
    /// settles nothing. Not part of `CACHE_VERSION`.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "pair_outcomes::lenient_pair_outcomes"
    )]
    pub pair_outcomes: Option<StoredPairOutcomes>,
    /// The implementations answers of the service's calls through an
    /// interface member, saved by a writing scan with the build and commit
    /// that asked them: a pull request run takes the ones its change cannot
    /// move instead of asking again
    /// ([`crate::request_summary::saved_implementations`]). `None` on a
    /// blob written before the field, or with nothing to save.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub implementation_answers:
        Option<crate::request_summary::saved_implementations::SavedImplementations>,
    /// The service's library verification answer (the request and one
    /// verdict per check), saved by a writing scan with the build and commit
    /// that asked it: a pull request run whose request is the same takes it
    /// instead of asking again
    /// ([`crate::request_summary::saved_library_verdicts`]). `None` on a
    /// blob written before the field, or with nothing to save.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub library_verdicts:
        Option<crate::request_summary::saved_library_verdicts::SavedLibraryVerdicts>,
    /// What a writing scan already tried on this service's unchanged inputs
    /// and lost the same way (carrick#5784, carrick#3245 L10 S3b): at most
    /// one mark per [`TriedOutcome`], each naming the build that tried. A
    /// later run of that build carries the copy instead of trying again; a
    /// new build, or a change to the service, tries once more. Written by
    /// the scanner and carried forward with the blob by its own carry; the
    /// cloud stores it as sent. Read leniently: a mark this build cannot
    /// read is no mark, and a blob written before the field has none, so
    /// it is tried as before. Not part of `CACHE_VERSION`.
    #[serde(
        default,
        skip_serializing_if = "Vec::is_empty",
        deserialize_with = "lenient_tried"
    )]
    pub tried: Vec<TriedMark>,
}

/// One "already tried at this build" mark on a blob ([`CloudRepoData::tried`]).
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct TriedMark {
    /// What was tried and lost.
    pub outcome: TriedOutcome,
    /// The build that tried: [`crate::change_scope::ThisRun::tried_key`] for
    /// an analysis, the walk stamp ([`crate::position_rows::walk_stamp`])
    /// for a rows walk.
    pub at: String,
}

/// What a [`TriedMark`] says was tried and lost.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum TriedOutcome {
    /// An analysis run for a stored passing loss ([`crate::passing_loss`])
    /// that held a passing loss again.
    PassingLoss,
    /// A walk of a carried service whose rows could not be sent (the walk
    /// failed, its rows were over the record cap, or it left no record).
    RowsNotSent,
}

impl CloudRepoData {
    /// Whether this blob says the build `at` already tried it for `outcome`.
    pub fn tried_at(&self, outcome: TriedOutcome, at: &str) -> bool {
        self.tried
            .iter()
            .any(|mark| mark.outcome == outcome && mark.at == at)
    }

    /// Record that the build `at` tried this blob's service for `outcome`,
    /// replacing any earlier mark for that outcome.
    pub fn mark_tried(&mut self, outcome: TriedOutcome, at: &str) {
        self.clear_tried(outcome);
        self.tried.push(TriedMark {
            outcome,
            at: at.to_string(),
        });
    }

    /// Drop the mark for `outcome`, if any.
    pub fn clear_tried(&mut self, outcome: TriedOutcome) {
        self.tried.retain(|mark| mark.outcome != outcome);
    }
}

/// [`CloudRepoData::tried`] read leniently: a value that is not a list of
/// marks this build reads is no mark, and so is any single mark it cannot
/// read (an outcome word a later build added).
fn lenient_tried<'de, D>(deserializer: D) -> Result<Vec<TriedMark>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let value = Option::<serde_json::Value>::deserialize(deserializer).unwrap_or(None);
    Ok(match value {
        Some(serde_json::Value::Array(items)) => items
            .into_iter()
            .filter_map(|item| serde_json::from_value(item).ok())
            .collect(),
        _ => Vec::new(),
    })
}

/// The measured memory peaks of one service's analysis (carrick#3083), in MB.
#[derive(Serialize, Deserialize, Debug, Clone, Default, PartialEq, Eq)]
pub struct MemoryPeaks {
    /// The service's analysis sidecar at its peak, restarts folded in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub analysis_mb: Option<u64>,
    /// Its compiler walk at its peak. `None` when the service was not walked
    /// or the walk's kept rows were reused.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub walk_mb: Option<u64>,
    /// The V8 old-space cap the analysis sidecar ran under: a peak at the cap
    /// may have been clipped by it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub heap_cap_mb: Option<u64>,
}

/// Version of the v2 capture stub artifact schema. Bumped on incompatible
/// changes; the check phase treats a peer scanned with a different version as
/// having no surface (its pairs are unverifiable with a re-scan reason).
///
/// This is the capture half of the cache story, and it is NOT `CACHE_VERSION`.
/// A service's own stub is rebuilt from the AST on every scan and nothing reads
/// the previous blob's copy, so a capture change needs no analysis-cache bump.
/// What IS read back is a PEER's stored artifact: [`crate::engine::type_compat_v2`]
/// materialises the files of every other service's `capture_stub` into the
/// check workspace, and the sidecar reads each one's `carrick-manifest.json`
/// (`capture/check.ts`, `readStubAliasRecords`) to pre-gate pairs. A stale
/// artifact therefore answers today's gate with yesterday's record.
///
/// 2 (0.3.73): three changes to what an artifact says, in one release.
/// carrick#1174 rewrites absolute installed-package specifiers in the
/// declaration text and carrick#1204 scrubs any machine path the rewrite
/// missed, so a version-1 artifact can name a path that exists only on the
/// machine that captured it — materialised anywhere else, those imports
/// resolve to nothing. carrick#1165 and carrick#1164 added the record fields
/// the publish gate and the provenance labels read (`dangling_specifiers`,
/// `undeclared_names`, `unresolved_import`), and a version-1 manifest carries
/// none of them, so its aliases pre-gate exactly as they did before the gate
/// existed. Rather than judge against either, a peer still on version 1 is
/// unverifiable until it re-scans.
pub const CAPTURE_ARTIFACT_VERSION: u32 = 2;

/// The v2 capture stub package as it travels between scan time and check
/// time: a types-only npm package (package.json + tsconfig.snapshot.json +
/// carrick-manifest.json + types/ declaration tree) flattened to a file map.
#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct CaptureStubArtifact {
    pub artifact_version: u32,
    /// `@carrick/<sanitized-service>` package name the stub was emitted as.
    pub package_name: String,
    pub ts_version: String,
    /// True when the source repo had no node_modules at capture time.
    pub bare_checkout: bool,
    /// Stub-relative path -> file content. BTreeMap for stable serialization.
    pub files: std::collections::BTreeMap<String, String>,
}

impl CaptureStubArtifact {
    /// Read a capture stub directory (as produced by `capture_v2`) into the
    /// wire artifact.
    pub fn from_stub_dir(
        stub_dir: &std::path::Path,
        package_name: &str,
        ts_version: &str,
        bare_checkout: bool,
    ) -> std::io::Result<Self> {
        let mut files = std::collections::BTreeMap::new();
        collect_stub_files(stub_dir, stub_dir, &mut files)?;
        Ok(Self {
            artifact_version: CAPTURE_ARTIFACT_VERSION,
            package_name: package_name.to_string(),
            ts_version: ts_version.to_string(),
            bare_checkout,
            files,
        })
    }

    /// Write the artifact back out as a stub directory under `dest`.
    pub fn materialize(&self, dest: &std::path::Path) -> std::io::Result<()> {
        for (rel, content) in &self.files {
            let path = dest.join(rel);
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent)?;
            }
            std::fs::write(path, content)?;
        }
        Ok(())
    }
}

fn collect_stub_files(
    root: &std::path::Path,
    dir: &std::path::Path,
    files: &mut std::collections::BTreeMap<String, String>,
) -> std::io::Result<()> {
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        if path.is_dir() {
            // node_modules only appears transiently (self-check symlink); it
            // must never ride the artifact.
            if entry.file_name() == "node_modules" {
                continue;
            }
            collect_stub_files(root, &path, files)?;
        } else {
            let rel = path
                .strip_prefix(root)
                .map_err(|e| std::io::Error::other(e.to_string()))?
                .to_string_lossy()
                .replace('\\', "/");
            files.insert(rel, std::fs::read_to_string(&path)?);
        }
    }
    Ok(())
}

impl CloudRepoData {
    /// Create CloudRepoData directly from multi-agent analysis results
    /// This bypasses the legacy Analyzer adapter layer
    pub fn from_multi_agent_results(
        repo_name: String,
        repo_path: &str,
        analysis_result: &MultiAgentAnalysisResult,
        config_json: Option<String>,
        package_json: Option<String>,
        packages: Option<Packages>,
        function_definitions: HashMap<String, FunctionDefinition>,
    ) -> Self {
        // Extract service_name from config_json if present
        let service_name = config_json.as_ref().and_then(|json| {
            serde_json::from_str::<serde_json::Value>(json)
                .ok()
                .and_then(|v| {
                    v.get("serviceName")
                        .and_then(|s| s.as_str())
                        .map(String::from)
                })
        });
        let mount_graph = &analysis_result.mount_graph;

        // Project endpoints + consumer calls through the shared helper so the
        // consumer key is the pre-computed `canonical_path` (identical to the
        // manifest join key).
        let (endpoints, calls) = mount_graph_to_api_details(mount_graph);

        // Convert MountEdges to Mount
        let mounts: Vec<Mount> = mount_graph
            .get_mounts()
            .iter()
            .map(|mount| Mount {
                parent: OwnerType::App(mount.parent.clone()),
                child: OwnerType::Router(mount.child.clone()),
                prefix: mount.path_prefix.clone(),
            })
            .collect();

        debug!(
            endpoints = endpoints.len(),
            calls = calls.len(),
            mounts = mounts.len(),
            function_definitions = function_definitions.len(),
            "Created CloudRepoData directly from multi-agent results"
        );

        Self {
            repo_name,
            service_name,
            endpoints,
            calls,
            mounts,
            apps: HashMap::new(),
            imported_handlers: vec![],
            function_definitions,
            config_json,
            package_json,
            packages,
            last_updated: Utc::now(),
            commit_hash: get_current_commit_hash(repo_path),
            dirty: None,
            mount_graph: Some(mount_graph.clone()), // Store mount graph for cross-repo analysis
            bundled_types: None,
            type_manifest: None,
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
            capture_stub: None,
            external_call_candidates: None,
            sdk_surface: None,
            sdk_edges: None,
            sdk_unresolved: None,
            // Stamp the release that produced this blob so the cloud can tell
            // "same commit, same scanner" (skip) from "same commit, newer
            // scanner" (re-index).
            scanner_version: Some(env!("CARGO_PKG_VERSION").to_string()),
            // And the build, which names the code even between releases.
            scanner_build: ScannerBuild::current(),
            // Collected once the blob is complete and its paths are relative;
            // see `crate::boundary::ServiceBoundary::collect`.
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
            implementation_answers: None,
            library_verdicts: None,
            tried: Vec::new(),
        }
    }
}

/// Read one sibling's index blob, or say whose blob could not be read and
/// why (carrick#1740).
///
/// Every reader of another service's blob goes through here or
/// [`read_peer_blob_value`]: the cloud download, the offline and laptop peer
/// directories, the local index's cache, and the hosted read. A field this
/// build does not know is ignored (carrick#1516), but a VALUE it does not know
/// is not: every enum on the blob is strict, so a `resolution_source` added by
/// a later release fails the parse here. That is deliberate. A catch-all
/// variant would drop rows the sibling stated and change the cross-service
/// findings without a word, and on `ResolutionSource` it would itself be a
/// new value, which the cloud's vocabulary check refuses. Mixed versions are
/// not supported, so the reader stops, and the error names the sibling, the
/// release that wrote it and, when that release is newer, the upgrade.
///
/// The one exception is a reason word ([`crate::request_summary::Stop`]) on
/// `unread_sites`, `unread_sites_by_reason`, `possible_calls` or
/// `unfollowed_member_calls` (carrick#3989 S0): never an input, so a word a
/// later release added reads as `Stop::Unknown` with the raw word, and is
/// written back as it was read.
pub(crate) fn read_peer_blob(text: &str) -> Result<CloudRepoData, UnreadablePeerBlob> {
    serde_json::from_str(text).map_err(|error| {
        let writer = serde_json::from_str(text).unwrap_or_default();
        UnreadablePeerBlob::new(writer, &error, env!("CARGO_PKG_VERSION"))
    })
}

/// [`read_peer_blob`], for a blob the caller already holds as a JSON value.
pub(crate) fn read_peer_blob_value(
    blob: serde_json::Value,
) -> Result<CloudRepoData, UnreadablePeerBlob> {
    let writer = PeerBlobWriter::deserialize(&blob).unwrap_or_default();
    serde_json::from_value(blob)
        .map_err(|error| UnreadablePeerBlob::new(writer, &error, env!("CARGO_PKG_VERSION")))
}

/// Who wrote a sibling's blob, read apart from the blob so that a blob this
/// build cannot read can still be named.
#[derive(Debug, Default, Deserialize)]
struct PeerBlobWriter {
    repo_name: Option<String>,
    service_name: Option<String>,
    scanner_version: Option<String>,
}

/// A sibling's index blob this build could not read (carrick#1740).
#[derive(Debug)]
pub(crate) struct UnreadablePeerBlob {
    /// The sibling, as a reader names it: "`org/api`", or "service `billing`
    /// of `org/platform`" for one service of several.
    sibling: String,
    /// The release that wrote the blob, when the blob states one.
    written_by: Option<String>,
    /// Whether that release is later than this one.
    written_by_a_later_release: bool,
    /// This build's release.
    this_release: String,
    /// The parse error's first clause. An unknown enum value's message goes on
    /// to list every value this build knows, which is no use to the reader.
    detail: String,
}

impl UnreadablePeerBlob {
    fn new(writer: PeerBlobWriter, error: &serde_json::Error, this_release: &str) -> Self {
        let sibling = match (writer.repo_name, writer.service_name) {
            (Some(repo), Some(service)) if service != repo => {
                format!("service `{service}` of `{repo}`")
            }
            (Some(repo), _) => format!("`{repo}`"),
            (None, Some(service)) => format!("service `{service}`"),
            (None, None) => "a sibling service".to_string(),
        };
        let written_by_a_later_release = writer
            .scanner_version
            .as_deref()
            .and_then(|theirs| semver::Version::parse(theirs).ok())
            .zip(semver::Version::parse(this_release).ok())
            .is_some_and(|(theirs, ours)| theirs > ours);
        let message = error.to_string();
        let mut detail = message
            .split(", expected")
            .next()
            .and_then(|clause| clause.split(" at line ").next())
            .unwrap_or(&message)
            .to_string();
        if error.line() > 0 {
            detail.push_str(&format!(
                " at line {} column {}",
                error.line(),
                error.column()
            ));
        }
        Self {
            sibling,
            written_by: writer.scanner_version,
            written_by_a_later_release,
            this_release: this_release.to_string(),
            detail,
        }
    }

    /// What to do about it, when the answer is to upgrade: the blob was
    /// written by a later release than this one. Nothing from the parse error
    /// is in it, so a reader that never echoes what the server sent can still
    /// print it.
    pub(crate) fn upgrade_sentence(&self) -> Option<String> {
        let theirs = self.written_by.as_deref()?;
        self.written_by_a_later_release.then(|| {
            format!(
                "The index of {} was written by carrick {theirs}, which is newer than this \
                 carrick ({}) and states something this version cannot read. Upgrade carrick \
                 to {theirs} or later: the CLI, or the ref the workflow pins the Carrick Action \
                 to.",
                self.sibling, self.this_release
            )
        })
    }
}

impl std::fmt::Display for UnreadablePeerBlob {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if let Some(upgrade) = self.upgrade_sentence() {
            return write!(f, "{upgrade} ({})", self.detail);
        }
        match &self.written_by {
            Some(theirs) => write!(
                f,
                "The index of {}, written by carrick {theirs}, could not be read: {}",
                self.sibling, self.detail
            ),
            None => write!(
                f,
                "The index of {} could not be read: {}",
                self.sibling, self.detail
            ),
        }
    }
}

/// A sibling's blob as a later release would write it: one data call whose
/// `resolution_source` no value of this build's enum spells, stamped with
/// `scanner_version` when one is given (carrick#1740). `source` swaps the
/// value, so a test can show the same blob reads when the value is known.
#[cfg(test)]
pub(crate) fn sibling_blob_with_source(
    scanner_version: Option<&str>,
    source: &str,
) -> serde_json::Value {
    let mut blob = serde_json::json!({
        "repo_name": "org/ledger",
        "service_name": "ledger",
        "endpoints": [], "calls": [], "mounts": [], "apps": {},
        "imported_handlers": [], "function_definitions": {},
        "last_updated": "2026-10-01T00:00:00Z",
        "commit_hash": "4f2a1c9",
        "mount_graph": {
            "nodes": {}, "mounts": [], "endpoints": [],
            "data_calls": [{
                "method": "POST",
                "target_url": "/v1/quote",
                "canonical_path": "/v1/quote",
                "client": "fetch",
                "file_location": "src/quote.ts:31",
                "resolution_source": source
            }]
        }
    });
    if let Some(version) = scanner_version {
        blob["scanner_version"] = serde_json::json!(version);
    }
    blob
}

/// Project a `MountGraph`'s endpoints and consumer calls into the
/// `ApiEndpointDetails` shape shared by the cloud index. Returns
/// `(endpoints, calls)`.
///
/// This is the single place both cloud projections
/// (`CloudRepoData::from_multi_agent_results` and the engine's
/// `build_cloud_data_from_mount_graph`) key their operations, so a producer
/// endpoint keys on `full_path` and a consumer call keys on the pre-computed
/// `canonical_path` — the same key the type manifest joins on.
pub fn mount_graph_to_api_details(
    mount_graph: &MountGraph,
) -> (Vec<ApiEndpointDetails>, Vec<ApiEndpointDetails>) {
    let endpoints: Vec<ApiEndpointDetails> = mount_graph
        .get_resolved_endpoints()
        .iter()
        .map(endpoint_details)
        .collect();

    let calls: Vec<ApiEndpointDetails> = mount_graph
        .get_data_calls()
        .iter()
        .map(call_details)
        .collect();

    (endpoints, calls)
}

/// One endpoint of a `MountGraph` as the cloud index keys it: on its
/// `full_path`, the same string its producer manifest entries carry.
pub fn endpoint_details(endpoint: &crate::mount_graph::ResolvedEndpoint) -> ApiEndpointDetails {
    ApiEndpointDetails {
        owner: Some(OwnerType::App(endpoint.owner.clone())),
        key: OperationKey::http(&endpoint.method, endpoint.full_path.clone()),
        handler_name: endpoint.handler.clone(),
        file_path: PathBuf::from(&endpoint.file_location),
        provenance: endpoint.provenance,
        resolution_source: endpoint.resolution_source,
        view_module: endpoint.view_module,
        // The case this operation answers (carrick#831). Part of the
        // operation's identity, so it travels onto the index row: without
        // it, nine operations behind one route are one row on the wire.
        dispatch: endpoint.dispatch.clone(),
        procedure: endpoint.procedure.clone(),
        handler_span: endpoint.handler_span,
        handler_file: endpoint.handler_file.clone(),
        declared_at: endpoint.declared_at.clone(),
        ..Default::default()
    }
}

/// One consumer call of a `MountGraph` as the cloud index keys it: on its
/// pre-computed `canonical_path` ([`mount_graph_to_api_details`]).
pub fn call_details(call: &crate::mount_graph::DataFetchingCall) -> ApiEndpointDetails {
    ApiEndpointDetails {
        key: OperationKey::http(&call.method, call.canonical_path.clone()),
        handler_name: Some(call.client.clone()),
        file_path: PathBuf::from(&call.file_location),
        // Provenance is producer-side metadata; calls keep the default.
        provenance: Default::default(),
        resolution_source: call.resolution_source,
        // Likewise: a view module is a property of a route's module.
        view_module: false,
        // The value this call sends for the field its target dispatches
        // on (carrick#831): the consumer half of the same identity.
        dispatch: call.dispatch.clone(),
        procedure: call.procedure.clone(),
        // A call has no handler.
        handler_span: None,
        ..Default::default()
    }
}

/// A write action that failed AFTER an attempt whose outcome nobody saw, so
/// the index may or may not carry what this run computed (carrick#1067).
///
/// The shape of the 2026-09-14 incident: `complete-upload` ran for 57 s, the
/// gateway cut the response at 30 s, the one retry was answered 400, and the
/// original handler committed the write 25 s after the cut. A bare error there
/// says "the upload failed" about a write that succeeded, which is why this is
/// a state of its own and not a message.
#[derive(Debug, Clone, PartialEq)]
pub struct UncertainWrite {
    /// The action whose response was lost: `complete-upload` or
    /// `store-metadata`.
    pub action: String,
    /// The lost attempt died on a transport error or a 5xx, so the handler
    /// behind it can still be running. Decides whether the landed-check polls
    /// or asks once: a refusal the cloud answered promptly leaves nothing to
    /// wait for.
    pub handler_may_still_run: bool,
    /// What the transport said, for the run summary.
    pub message: String,
}

#[derive(Debug)]
pub enum StorageError {
    ConnectionError(String),
    /// A refusal the cloud stated in its own words: the JSON envelope, with a
    /// code the reader can act on (carrick#1471).
    ///
    /// Separate from [`StorageError::ConnectionError`] because of what the
    /// reader does with it. A held repo, a daily limit and a credential that
    /// needs renewing are decisions about the request, each carrying the one
    /// sentence that says what to do next, and printing them behind "Connection
    /// error" says the network failed and that the sentence is noise.
    Refused(String),
    SerializationError(String),
    NotFound(String),
    DatabaseError(String),
    /// A write whose outcome is unknown rather than failed. The engine answers
    /// it by asking the cloud what it holds, never by ending the run.
    UncertainWrite(UncertainWrite),
}

impl StorageError {
    /// The lost write behind this error, when that is what it is.
    pub fn uncertain_write(&self) -> Option<&UncertainWrite> {
        match self {
            StorageError::UncertainWrite(write) => Some(write),
            _ => None,
        }
    }
}

impl std::fmt::Display for StorageError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            StorageError::ConnectionError(msg) => write!(f, "Connection error: {}", msg),
            // Nothing in front of it: the cloud's sentence names what happened
            // and what to do about it, and a prefix of ours would only argue
            // with it.
            StorageError::Refused(msg) => write!(f, "{}", msg),
            StorageError::SerializationError(msg) => write!(f, "Serialization error: {}", msg),
            StorageError::NotFound(msg) => write!(f, "Not found: {}", msg),
            StorageError::DatabaseError(msg) => write!(f, "Database error: {}", msg),
            StorageError::UncertainWrite(write) => write!(
                f,
                "Lost the response to '{}': {}",
                write.action, write.message
            ),
        }
    }
}

impl Error for StorageError {}

/// What the cloud did with one uploaded payload.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct UploadOutcome {
    /// The cloud already held a row for this (repo, service) carrying both this
    /// commit hash and this scanner version, so it skipped re-indexing and
    /// nothing this run computed was stored. Only ever true for `AwsStorage`;
    /// the mock and local-dir backends always write, so they report `false`.
    pub already_current: bool,
}

// `async_trait` marks each generated future `#[must_use]`, and clippy then
// reports the attribute as redundant on a method that returns a `Result`.
#[allow(clippy::double_must_use)]
#[async_trait]
pub trait CloudStorage {
    /// Upload one service's payload.
    ///
    /// `final_in_run` marks the last write action of the whole run. A
    /// multi-service repo sends N of these, and only the last releases the
    /// cloud's in-flight scan slot — releasing on the first would leave the
    /// rest of the run unprotected. The engine materialises every payload
    /// before it uploads any, so it is the only place that knows which is
    /// last (carrick-cloud `docs/internal/reference/laptop-scan-seam.md`
    /// §2.2).
    async fn upload_repo_data(
        &self,
        data: &CloudRepoData,
        final_in_run: bool,
    ) -> Result<UploadOutcome, StorageError>;

    /// Upload one service's payload with its records beside it, in the same
    /// write: the type-reach record (carrick#3101) and the position-rows
    /// record (carrick#3086). The cloud stamps the blob's `type_reach` and
    /// `position_rows` only on the write that names the object it checked.
    ///
    /// Records are best-effort. A store that cannot keep one, or a cloud
    /// that offers no place for it, stores the blob without it: a PR scan
    /// then re-types that service whole, or walks it. The engine calls this
    /// for every write; the default stores the blob alone, which is what a
    /// test store that does not model records wants. A store that keeps
    /// records overrides it, and one that wraps another forwards it.
    async fn upload_repo_data_with_records(
        &self,
        data: &CloudRepoData,
        _type_reach: Option<&TypeReachObject>,
        _position_rows: Option<&PositionRowsObject>,
        final_in_run: bool,
    ) -> Result<UploadOutcome, StorageError> {
        self.upload_repo_data(data, final_in_run).await
    }

    /// The type-reach record of each of `stored` that names one, keyed by
    /// its service id ([`type_reach::service_id`]), for a PR scan to read
    /// main's (carrick#3101, read by carrick#3102).
    ///
    /// `stored` is ONE repo's blobs (the run's own main copy): the answer is
    /// keyed by service alone, and the cloud read names one repo. A blob of
    /// another repo than the first is not asked about.
    ///
    /// Best-effort and never an error: a service whose record cannot be
    /// fetched, does not match the length and digest its blob names, or
    /// does not parse, is absent from the answer, and a PR scan re-types it
    /// whole. A blob without `type_reach` is never asked about, so when no
    /// blob names a record nothing is read. The default holds none.
    async fn type_reach_records(
        &self,
        _stored: &[CloudRepoData],
    ) -> HashMap<String, TypeReachRecord> {
        HashMap::new()
    }

    /// The stored position-rows bytes of each of `stored` that names a
    /// record, keyed by service id ([`type_reach::service_id`]), each
    /// checked against its blob's digest and length (carrick#3086). The
    /// general fetch: the caller decides where the bytes go.
    ///
    /// `stored` is ONE repo's blobs, as for [`Self::type_reach_records`].
    /// Best-effort and never an error: a service whose record cannot be
    /// fetched or does not match is absent from the answer. A blob without
    /// `position_rows` is never asked about. The default holds none.
    async fn position_rows_records(&self, _stored: &[CloudRepoData]) -> HashMap<String, Vec<u8>> {
        HashMap::new()
    }

    /// Whether THIS run's write of this payload reached the stored index — the
    /// question a [`StorageError::UncertainWrite`] leaves open (carrick#1067).
    ///
    /// A read, and a cheap one: the engine asks it only after a write it did
    /// not see the outcome of, and answers `true` by treating that write as
    /// delivered. So it must be exact, and the commit alone is not exact
    /// enough: a `--no-cache` run, or a second scan of a dirty tree, rewrites
    /// a row that ALREADY carries this commit, and a row the previous
    /// generation left there would confirm a write that never happened.
    /// `written_after` is when this run's attempt began, and a row that has
    /// not moved since is not this run's.
    ///
    /// `false` means "this run's index is not what the cloud holds for this
    /// service", which includes every case the check could not settle, so an
    /// unconfirmed write is reported rather than assumed.
    ///
    /// Required rather than defaulted: an `async_trait` default body forces
    /// `Self: Sync` on every generic caller (carrick#956), and each backend
    /// knows its own store.
    async fn index_landed(
        &self,
        data: &CloudRepoData,
        written_after: chrono::DateTime<chrono::Utc>,
    ) -> Result<bool, StorageError>;

    /// Open the run: prove connectivity, and on the laptop path claim the
    /// scan slot and resolve the project before a single model call is paid
    /// for.
    ///
    /// Replaces the health-check probe on that path rather than joining it.
    /// The probe is a `check-or-upload` with `repo: "health"`, which a
    /// workspace-scoped credential cannot reach, and the engine `?`s it — so
    /// the first thing a laptop run did was fail. `start-scan` proves the
    /// same things and more (C9).
    ///
    /// The default is today's probe, which is what every non-cloud backend
    /// and the whole CI path keep doing.
    async fn begin_run(&self, _run: &RunContext) -> Result<RunStart, StorageError> {
        self.health_check().await.map(|()| RunStart::default())
    }

    /// Tell this backend that the run sent at least one file to the analyzer,
    /// so its write actions must replace the stored generation rather than be
    /// short-circuited on the commit hash (carrick#1306).
    ///
    /// The cloud dedupes a write on (commit, scanner version), and neither
    /// moves when a user prepares the checkout the way the pre-flight refusal
    /// told them to: the generated output is gitignored, so the tree is clean
    /// by git's measure and `--no-cache` was not passed. The scan then
    /// re-analyses, reports better numbers locally, and the index every agent
    /// reads is unchanged. A run that analysed a file knows its answers are
    /// not the stored generation's, and this is it saying so.
    ///
    /// A property of the RUN: called once, before any write action, and every
    /// write action of the run carries the flag afterwards. Not async, so the
    /// default body puts no `Sync` bound on generic callers (carrick#956).
    /// The default does nothing, because only a backend that talks to the
    /// freshness guard has anything to say to it — but a backend that WRAPS
    /// one must forward this or the wrapped cloud never hears it.
    fn note_analyzed_files(&self) {}

    /// Ask the run's final write (the one [`Self::upload_repo_data`] gets with
    /// `final_in_run`) to name the services this run leaves pending, and say
    /// whether it will.
    ///
    /// A laptop scan's final write closes the scan, and the cloud stamps the
    /// repo's first index complete on it. A run that still owes some services
    /// their model analysis must not be stamped, or the re-run that fills them
    /// in is metered under the monthly pool instead of the first-index ceiling
    /// (carrick-cloud#892). `true` means this backend will carry
    /// `pending_services` on that write and the cloud said at `start-scan` it
    /// reads them. `false` means the caller must not mark any write final and
    /// closes the scan with [`Self::report_scan_failed`] instead, which frees
    /// the slot and stamps nothing.
    ///
    /// The default is `false`: only a laptop run against a cloud that answered
    /// `accepts_pending_services` has a first index to keep open. Not async,
    /// so the default puts no `Sync` bound on generic callers (carrick#956).
    fn name_pending_on_final_write(&self, _pending_services: &[String]) -> bool {
        false
    }

    /// State the repo's full declared service set for this run
    /// (carrick-cloud#909): every service the run's config resolution
    /// produced, before `--changed-only` and any service filter, each as the
    /// `service_name` that service's own write sends (`None` where it sends
    /// none). The cloud retires the repo's rows whose service is not in it.
    ///
    /// Called once, only by a run that resolved its set from a clean tree. A
    /// backend that talks to the cloud carries it on its write actions and on
    /// the close of a run that wrote nothing because no service changed; the
    /// default ignores it, and a backend that WRAPS one must forward it.
    fn note_declared_services(&self, _declared: &[Option<String>]) {}

    /// Whether this backend can store more than one service per git repo
    /// without collision. The production index keys on
    /// (workspace, project, repo) only — no service discriminator — so real
    /// uploads of multiple services from one repo would overwrite each other.
    /// Mock storage records uploads in memory and is safe, so it overrides
    /// this. Gates multi-service index upload in the engine.
    fn supports_multi_service(&self) -> bool {
        false
    }

    /// Whether this backend can carry a `CloudRepoData` that exceeds
    /// [`INLINE_PAYLOAD_LIMIT_BYTES`] without dropping anything from it.
    ///
    /// `AwsStorage` PUTs oversized payloads to a presigned staging object
    /// (carrick#486), which has no request-size wall, so the incremental
    /// caches survive at any size. The engine's payload-size guard reads this:
    /// when it is false the caches are dropped to fit the request under the
    /// wall, and the next scan re-analyzes every file (carrick#536).
    fn stages_oversized_payloads(&self) -> bool {
        false
    }

    async fn download_all_repo_data(
        &self,
    ) -> Result<(Vec<CloudRepoData>, HashMap<String, String>), StorageError>;
    async fn upload_type_file(
        &self,
        repo_name: &str,
        file_name: &str,
        content: &str,
    ) -> Result<(), StorageError>;
    async fn health_check(&self) -> Result<(), StorageError>;
    async fn upload_logs(&self, repo: &str, log_content: &str) -> Result<(), StorageError>;

    /// Whether this run's debug log is shipped to the cloud at all.
    ///
    /// True everywhere. It was false on the laptop path, where the log was a
    /// 0644 file naming the developer's machine and logging every dependency
    /// at debug — so the one run whose log anyone needed, a first index that
    /// died at minute 66, left the cloud nothing to read (carrick#1063). The
    /// file is now filtered to this crate's own debug lines, and what leaves
    /// the machine is redacted first ([`crate::logging::Redaction`]).
    fn uploads_run_logs(&self) -> bool {
        true
    }

    /// Say that this run died, and in which stage, before it could upload.
    ///
    /// The other half of carrick#1063: a run that ends badly leaves a scan
    /// slot the cloud can only time out, and no row anywhere says what the
    /// run had been doing. `stage` is one of
    /// [`crate::scan_stage::Stage`]'s tokens and `reason` is the error's own
    /// words, redacted and truncated.
    ///
    /// Best-effort by contract, and it takes no `Result` for that reason:
    /// there is nothing a caller could do with a failure to report a failure,
    /// and the run's exit code is the analysis's, never this call's. A default
    /// no-op, because only the laptop path has a slot to mark.
    async fn report_scan_failed(&self, _stage: &str, _reason: &str) {}

    /// Say that this run died before `start-scan` opened a scan (carrick#1096).
    ///
    /// The half [`CloudStorage::report_scan_failed`] cannot cover: a laptop
    /// run that stops at a missing runtime, a service manifest it cannot
    /// read, or a repository `start-scan` never accepted holds no slot, so
    /// there is nothing to mark and the cloud saw nothing at all. This event
    /// claims no slot and counts against no allowance. `repo` is `owner/repo`
    /// when the checkout's origin names one; `stage` and `reason` are shaped
    /// exactly as the fail marker's are.
    ///
    /// Best-effort for the same reasons, and a default no-op for the same
    /// reason: only the laptop credential has anyone to tell.
    async fn report_preflight_failed(&self, _repo: Option<&str>, _stage: &str, _reason: &str) {}

    /// Say that this run ended without replacing the index, which hands the
    /// scan slot back (carrick#1262, carrick#2207). `reason` is a
    /// `[a-z_]{1,64}` token.
    ///
    /// Best-effort and a default no-op, for the reasons
    /// [`CloudStorage::report_scan_failed`] gives: only the laptop credential
    /// holds a slot.
    async fn report_scan_closed(&self, _reason: &str) {}

    /// Relay a PR run's structured findings to the cloud, which renders and
    /// posts (and updates in place on later pushes) a single GitHub App
    /// comment + check run on the PR. Only called on `pull_request` runs —
    /// index data is deliberately not uploaded there, so this is the one
    /// signal a PR run sends.
    ///
    /// The payload's `run_id` lets the cloud re-run this exact workflow run
    /// when a sibling repo's main changes (see carrick-cloud
    /// docs/internal/fanout-pr-rerun.md), and `head_sha` anchors the check
    /// run. Wire shape: docs/internal/pr-result-pipeline.md in carrick-cloud.
    async fn post_pr_result(
        &self,
        payload: &crate::findings::PrResultPayload,
    ) -> Result<(), StorageError>;
}

/// The wire form of one direction's outcome. The two structs are deliberately
/// separate: [`crate::analyzer::PairDirectionOutcome`] is scan-internal and may
/// gain fields no reader is promised, this one is the contract.
pub(crate) fn direction_verdict(
    outcome: &crate::analyzer::PairDirectionOutcome,
) -> DirectionVerdict {
    DirectionVerdict {
        verdict: outcome.verdict,
        reason: outcome.reason.clone(),
        resolved: outcome.resolved,
        unresolved_reason: outcome.unresolved_reason.clone(),
        notes: outcome.notes.clone(),
        producer_wider: outcome.producer_wider,
        model: outcome.model.clone(),
    }
}

/// Worst-wins rank of one direction: the verdict first, then whether it
/// compared two KNOWN types (carrick#839).
///
/// The verdict half is exactly [`crate::operation::TypeVerdict::combine`]'s
/// precedence (incompatible > unverifiable > compatible) written as an order,
/// so a strict increase here is the same replacement decision the fold made
/// before this function existed.
///
/// The resolution half is the tie-break it was missing. Two call sites on one
/// pair and one direction, both `compatible`, one that compared two known
/// types and one that compared over an `any`, used to store whichever arrived
/// first — deterministic, because `matches` is sorted, but not honest: the row
/// could say the check compared two known types while a sibling call site on
/// the same contract compared nothing. An unresolved sibling degrades the
/// stored direction instead, which is the rule
/// [`crate::analyzer::PairDirections::from_outcomes`] already applies WITHIN a
/// direction, and the precedence the cloud's own reader already ranks rows by.
fn direction_rank(direction: &DirectionVerdict) -> (u8, u8) {
    use crate::operation::TypeVerdict;
    let verdict = match direction.verdict {
        TypeVerdict::Compatible => 0,
        TypeVerdict::Unverifiable => 1,
        TypeVerdict::Incompatible => 2,
    };
    (verdict, u8::from(!direction.resolved))
}

/// Fold an incoming direction into a stored one, worst-wins by
/// [`direction_rank`]. A direction only one side states is kept as stated: the
/// other call site compared nothing there, and nothing never overrides an
/// answer.
///
/// `notes` survives the fold either way (carrick#1341), on the same rule
/// [`crate::analyzer::PairDirections::from_outcomes`] uses: worst-wins picks
/// which VERDICT this direction is, and an observation is not a candidate for
/// that. Both call sites really did compare, so both their observations stay,
/// deduped and sorted so the stored bytes do not depend on fold order.
fn merge_direction(stored: &mut Option<DirectionVerdict>, incoming: &Option<DirectionVerdict>) {
    let Some(incoming) = incoming else { return };
    match stored {
        None => *stored = Some(incoming.clone()),
        Some(existing) => {
            let mut notes = std::mem::take(&mut existing.notes);
            notes.extend(incoming.notes.iter().cloned());
            // Like a note, true of a comparison that happened, so a sibling
            // site that agreed outright does not erase it (carrick#1516). It
            // means something only on a compatible fold.
            let producer_wider = existing.producer_wider || incoming.producer_wider;
            if direction_rank(incoming) > direction_rank(existing) {
                *existing = incoming.clone();
            }
            notes.sort();
            notes.dedup();
            existing.notes = notes;
            existing.producer_wider =
                producer_wider && existing.verdict == crate::operation::TypeVerdict::Compatible;
        }
    }
}

/// Fold an incoming site into the list a pair row carries, by call-site
/// identity (carrick#1385).
///
/// Two edges at one location is a duplicate, not two sites, and it folds
/// through exactly the same [`merge_direction`] the pair row does — otherwise
/// the pair row would stop being the fold of the sites it lists.
fn merge_site(sites: &mut Vec<CompatVerdictSite>, incoming: CompatVerdictSite) {
    if let Some(existing) = sites
        .iter_mut()
        .find(|s| s.consumer_location == incoming.consumer_location)
    {
        merge_direction(&mut existing.request, &incoming.request);
        merge_direction(&mut existing.response, &incoming.response);
        existing.edge_source =
            crate::findings::EdgeSource::combine(existing.edge_source, incoming.edge_source);
        return;
    }
    sites.push(incoming);
}

/// Attach per-pair type-compat verdicts to each service payload, for the cross-repo
/// edges where that service is the CONSUMER. Reads the verdicts off the
/// `CrossRepoMatch` edges `get_results` produced (compat already overlaid), and
/// keys each by the canonical pair identity the cloud reconstructs (#351/#324).
///
/// Fail-closed by construction: only edges the check actually REACHED
/// (`type_verdict.is_some()`) become a `CompatVerdict`; an unreached or
/// unmatched pair simply has no stored verdict, which the cloud reads as "not
/// compared", never "compatible". A pair the check reached and could not
/// verify IS stored, as `verdict: unverifiable` with the reason that says why
/// (carrick#811) — before that, the two states were the same absence, and 74
/// of 82 judged edges on a real service pair reached the cloud as silence.
/// Multiple call sites collapsing onto one producer/consumer canonical pair
/// are deduped worst-wins via [`TypeVerdict::combine`] (incompatible >
/// unverifiable > compatible), so a real mismatch is never masked by a sibling
/// call site that happened to agree, and a pair that compared nothing is never
/// upgraded by one that did. That dedup runs PER DIRECTION (carrick#822): a
/// sibling call site that resolved the response half cannot upgrade this row's
/// request half, and vice versa. Within a direction it ranks on the verdict
/// AND on whether the site compared two known types (carrick#839), so a
/// `compatible` produced over an `any` no longer masks a sibling's.
///
/// What the dedup collapses is retained beside it: each row lists the call
/// sites it folded and their own answers (`sites`, carrick#1385), so a reader
/// listing an operation's consumers can say what the check found AT a site
/// instead of quoting the worst site's verdict against all of them.
pub fn attach_compat_verdicts(
    payloads: &mut [CloudRepoData],
    matches: &[crate::analyzer::CrossRepoMatch],
    directions: &crate::analyzer::PairDirections,
) {
    let scanner_version = env!("CARGO_PKG_VERSION");
    for payload in payloads.iter_mut() {
        let service_id = payload
            .service_name
            .clone()
            .unwrap_or_else(|| payload.repo_name.clone());

        // Dedup by canonical pair key; incompatible wins if call sites disagree.
        let mut by_pair: std::collections::BTreeMap<
            (String, String, String, String),
            CompatVerdict,
        > = std::collections::BTreeMap::new();

        for m in matches {
            if m.consumer_repo != service_id {
                continue;
            }
            // The directions this run filed for the edge, joined by the same
            // key the per-edge overlay used, so a reader never has to pair a
            // verdict with its resolution itself.
            let dirs = directions.for_edge(m);
            if dirs.is_empty() {
                // No pair outcome reached this edge — persist nothing, so an
                // absent row means "not compared" and nothing else (fail
                // closed).
                continue;
            }
            // The call site this edge's outcome was filed for. Every edge that
            // filed one has a location — `verdict_key_of_edge` returns `None`
            // without it, and an edge with no key files nothing — so this is
            // the same condition as the `dirs.is_empty()` check above, stated
            // where the site needs it. Reduced to the canonical `(file, line)`
            // the check keyed on, so a column suffix cannot split one site in
            // two and the string joins against the consumer row's own
            // `file_location`.
            let Some(location) = m.consumer_location.as_deref() else {
                continue;
            };
            let (file, line) = crate::type_manifest::parse_file_location(location);
            let pair = (
                m.producer_repo.clone(),
                m.producer_key.clone(),
                m.consumer_repo.clone(),
                m.consumer_key.clone(),
            );
            let site = CompatVerdictSite {
                consumer_location: format!("{file}:{line}"),
                request: dirs.request.as_ref().map(direction_verdict),
                response: dirs.response.as_ref().map(direction_verdict),
                edge_source: dirs.edge_source,
            };
            let row = CompatVerdict {
                producer_repo: m.producer_repo.clone(),
                producer_key: m.producer_key.clone(),
                consumer_repo: m.consumer_repo.clone(),
                consumer_key: m.consumer_key.clone(),
                request: dirs.request.as_ref().map(direction_verdict),
                response: dirs.response.as_ref().map(direction_verdict),
                sites: vec![site.clone()],
                scanner_version: scanner_version.to_string(),
            };
            by_pair
                .entry(pair)
                .and_modify(|existing| {
                    // The site keeps its OWN answer; only the pair-level
                    // fields below fold. The two are written from one `dirs`,
                    // and the same `merge_direction` runs over both, which is
                    // what makes the pair row the fold of this list.
                    merge_site(&mut existing.sites, site.clone());
                    // Worst-wins on the same canonical pair, PER DIRECTION, by
                    // the one precedence the scanner states
                    // ([`direction_rank`]): a direction is replaced only when
                    // the incoming one ranks strictly worse than the stored
                    // one, so two sites that tie on verdict AND on resolution
                    // keep the first — and `matches` is sorted, so that is
                    // deterministic. Folding the two directions together here
                    // would put back exactly the conflation carrick#822
                    // removed.
                    merge_direction(&mut existing.request, &row.request);
                    merge_direction(&mut existing.response, &row.response);
                })
                .or_insert(row);
        }

        payload.compat_verdicts = if by_pair.is_empty() {
            None
        } else {
            Some(
                by_pair
                    .into_values()
                    .map(|mut row| {
                        // By location, so the stored bytes do not depend on
                        // the order the edges arrived in.
                        row.sites.sort();
                        row
                    })
                    .collect(),
            )
        };
    }
}

pub fn get_current_commit_hash(repo_path: &str) -> String {
    std::process::Command::new("git")
        .args(["rev-parse", "HEAD"])
        .current_dir(repo_path)
        // Clear inherited git env so the repo is discovered from repo_path, not
        // an ambient GIT_DIR / GIT_WORK_TREE (e.g. a pre-commit hook or the eval
        // harness subprocess running inside a worktree) — otherwise this records
        // the wrong repo's commit hash. Mirrors `git_state::unchanged_since`.
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .env_remove("GIT_INDEX_FILE")
        .output()
        .map(|output| String::from_utf8_lossy(&output.stdout).trim().to_string())
        .unwrap_or_else(|_| "unknown".to_string())
}

#[cfg(test)]
mod tests {

    /// carrick#3086: a blob written before the record reads, and one that
    /// names none writes no key.
    #[test]
    fn a_blob_without_position_rows_reads_and_one_with_none_writes_no_key() {
        let json = serde_json::json!({
            "repo_name": "orders",
            "endpoints": [], "calls": [], "mounts": [], "apps": {},
            "imported_handlers": [], "function_definitions": {},
            "last_updated": "2026-10-31T00:00:00Z",
            "commit_hash": "4f2a1c9"
        });
        let mut blob: CloudRepoData = serde_json::from_value(json).unwrap();
        assert_eq!(blob.position_rows, None);
        assert!(
            serde_json::to_value(&blob)
                .unwrap()
                .get("position_rows")
                .is_none()
        );
        blob.position_rows = Some(PositionRowsRef {
            sha256: "ab".repeat(32),
            bytes: 7,
            walked_by: "0.3.198 abc".to_string(),
            walked_at: "b".repeat(40),
        });
        let round: CloudRepoData =
            serde_json::from_value(serde_json::to_value(&blob).unwrap()).unwrap();
        assert_eq!(round.position_rows, blob.position_rows);
    }

    /// A blob written before the saved implementations answers reads, one
    /// with none writes no key, and one with a record reads back as written.
    #[test]
    fn a_blob_without_implementation_answers_reads_and_none_writes_no_key() {
        let json = serde_json::json!({
            "repo_name": "orders",
            "endpoints": [], "calls": [], "mounts": [], "apps": {},
            "imported_handlers": [], "function_definitions": {},
            "last_updated": "2026-10-31T00:00:00Z",
            "commit_hash": "4f2a1c9"
        });
        let mut blob: CloudRepoData = serde_json::from_value(json).unwrap();
        assert_eq!(blob.implementation_answers, None);
        let written = serde_json::to_value(&blob).unwrap();
        assert!(written.get("implementation_answers").is_none());
        let record = serde_json::json!({
            "made_by": "0.3.200 abc",
            "made_at": "a".repeat(40),
            "answers": [{
                "declaration": {"symbol": "notify", "decl_file": "src/ports.ts", "decl_line": 3},
                "implementations": [{"symbol": "notify", "decl_file": "src/http.ts", "decl_line": 7}]
            }],
            "calls": {"src/caller.ts": [[40, 52, 0]]}
        });
        blob.implementation_answers = Some(serde_json::from_value(record.clone()).unwrap());
        let written = serde_json::to_value(&blob).unwrap();
        assert_eq!(written["implementation_answers"], record);
    }

    /// A blob written before the saved library verdicts reads, one with
    /// none writes no key, and one with a record reads back as written.
    #[test]
    fn a_blob_without_library_verdicts_reads_and_none_writes_no_key() {
        let json = serde_json::json!({
            "repo_name": "orders",
            "endpoints": [], "calls": [], "mounts": [], "apps": {},
            "imported_handlers": [], "function_definitions": {},
            "last_updated": "2026-10-31T00:00:00Z",
            "commit_hash": "4f2a1c9"
        });
        let mut blob: CloudRepoData = serde_json::from_value(json).unwrap();
        assert_eq!(blob.library_verdicts, None);
        let written = serde_json::to_value(&blob).unwrap();
        assert!(written.get("library_verdicts").is_none());
        let record = serde_json::json!({
            "made_by": "0.3.200 abc",
            "made_at": "a".repeat(40),
            "checks": [{
                "claim_id": "@fixture/bus:bus:send:0",
                "package": "@fixture/bus",
                "export": "bus",
                "role": "broker",
                "receiver": "export",
                "claim": {"kind": "make", "form": "call", "member": "createBus"}
            }],
            "verdicts": [{
                "claim_id": "@fixture/bus:bus:send:0",
                "receiver": "export",
                "verdict": "verified"
            }]
        });
        blob.library_verdicts = Some(serde_json::from_value(record.clone()).unwrap());
        let written = serde_json::to_value(&blob).unwrap();
        assert_eq!(written["library_verdicts"], record);
    }
    use super::*;
    use crate::services::type_sidecar::InferKind;

    /// carrick#3083: peaks ride the wire as `memory_peaks`, an older blob
    /// without the field reads `None`, and an unset field is absent, not null.
    #[test]
    fn memory_peaks_ride_the_wire_and_an_older_blob_reads_none() {
        let mut repo = empty_repo("orders-service", None);
        let bare = serde_json::to_value(&repo).unwrap();
        assert!(bare.get("memory_peaks").is_none(), "unset is absent");
        let older: CloudRepoData = serde_json::from_value(bare).unwrap();
        assert_eq!(older.memory_peaks, None);

        repo.memory_peaks = Some(MemoryPeaks {
            analysis_mb: Some(412),
            walk_mb: None,
            heap_cap_mb: Some(12288),
        });
        let json = serde_json::to_value(&repo).unwrap();
        assert_eq!(
            json["memory_peaks"],
            serde_json::json!({ "analysis_mb": 412, "heap_cap_mb": 12288 })
        );
        let back: CloudRepoData = serde_json::from_value(json).unwrap();
        assert_eq!(back.memory_peaks, repo.memory_peaks);
    }

    /// A blob serialises identically whatever order its maps were filled in.
    #[test]
    fn a_blob_with_peaks_serialises_the_same_whatever_order_its_maps_fill() {
        let build = |keys: [&str; 3]| {
            let mut repo = empty_repo("orders-service", None);
            repo.memory_peaks = Some(MemoryPeaks::default());
            repo.last_updated = DateTime::UNIX_EPOCH;
            for key in keys {
                repo.apps.insert(
                    key.to_string(),
                    AppContext {
                        name: key.to_string(),
                    },
                );
            }
            serde_json::to_string(&repo).unwrap()
        };
        assert_eq!(build(["a", "b", "c"]), build(["c", "a", "b"]));
    }

    /// The cloud compares the stored row's scanner version against this field,
    /// so it has to survive the wire under exactly that name — and stay absent
    /// (not `null`) when unset, so a blob written by an older scanner still
    /// deserializes into `None` rather than failing the whole download.
    #[test]
    fn scanner_version_rides_the_wire_and_is_omitted_when_unset() {
        let mut repo = empty_repo("orders-service", None);
        repo.scanner_version = Some("1.2.3".to_string());

        let json = serde_json::to_value(&repo).unwrap();
        assert_eq!(json["scanner_version"], "1.2.3");

        let back: CloudRepoData = serde_json::from_str(&serde_json::to_string(&repo).unwrap())
            .expect("a stamped blob round-trips");
        assert_eq!(back.scanner_version.as_deref(), Some("1.2.3"));

        // Unset: the key is absent from the payload, which is exactly the
        // shape of every blob the cloud stored before this field existed.
        let unstamped = empty_repo("orders-service", None);
        let json = serde_json::to_string(&unstamped).unwrap();
        assert!(
            !json.contains("scanner_version"),
            "an unset scanner_version must be omitted, not serialized as null"
        );
        let back: CloudRepoData =
            serde_json::from_str(&json).expect("old cloud data (no field) still deserializes");
        assert!(back.scanner_version.is_none());
    }

    /// The full-analysis upload path stamps the running release. Without this
    /// the cloud can never tell "same commit, newer scanner" from "same commit,
    /// same scanner" and a release would never re-index an unchanged repo.
    #[test]
    fn from_multi_agent_results_stamps_the_running_scanner_version() {
        let analysis_result = MultiAgentAnalysisResult {
            framework_detection: DetectionResult {
                frameworks: vec![],
                data_fetchers: vec![],
                messaging_clients: vec![],
                socket_clients: vec![],
                notes: String::new(),
                client_semantics: None,
            },
            framework_guidance: ProtocolGuidance::new(),
            mount_graph: MountGraph::new(),
            file_results: HashMap::new(),
            raw_model_results: HashMap::new(),
            builds_graphql_schema_in_code: false,
            unread_route_sites: Vec::new(),
            held_at_module_calls: Vec::new(),
            stats: Default::default(),
        };

        let data = CloudRepoData::from_multi_agent_results(
            "orders-service".to_string(),
            ".",
            &analysis_result,
            None,
            None,
            None,
            HashMap::new(),
        );

        assert_eq!(
            data.scanner_version.as_deref(),
            Some(env!("CARGO_PKG_VERSION"))
        );
        assert_eq!(data.scanner_build, ScannerBuild::current());
    }

    /// carrick#1847: every map in the blob is written with its keys sorted, so
    /// one index is one sequence of bytes whatever order its maps were filled
    /// in. Forty entries a map: two hash maps of that size do not share an
    /// order by chance.
    ///
    /// The shape on the wire is what it was: each map is still a JSON object
    /// keyed by the same strings, and the blob reads back and writes the same
    /// bytes again.
    #[test]
    fn a_blob_serializes_identically_whatever_order_its_maps_were_filled_in() {
        use crate::mount_graph::{GraphNode, NodeType};
        use crate::visitor::Json;

        let blob = |names: &[String]| {
            let mut data = empty_repo("org/api", Some("api"));
            data.last_updated = DateTime::UNIX_EPOCH;
            data.apps = names
                .iter()
                .map(|name| (name.clone(), AppContext { name: name.clone() }))
                .collect();
            data.function_definitions = names
                .iter()
                .map(|name| {
                    let definition = serde_json::json!({
                        "name": name,
                        "file_path": format!("src/{name}.ts"),
                        "node_type": "Placeholder",
                        "arguments": [],
                    });
                    (name.clone(), serde_json::from_value(definition).unwrap())
                })
                .collect();
            data.file_results = Some(
                names
                    .iter()
                    .map(|name| (format!("src/{name}.ts"), FileAnalysisResult::default()))
                    .collect(),
            );
            let mut graph = MountGraph::new();
            graph.nodes = names
                .iter()
                .map(|name| {
                    let node = GraphNode {
                        name: name.clone(),
                        node_type: NodeType::Mountable,
                        creation_site: None,
                        file_location: format!("src/{name}.ts:1"),
                    };
                    (name.clone(), node)
                })
                .collect();
            let fields = || {
                Json::Object(
                    names
                        .iter()
                        .map(|name| (name.clone(), Json::Null))
                        .collect(),
                )
            };
            data.endpoints = vec![ApiEndpointDetails {
                key: OperationKey::http("POST", "/orders".to_string()),
                request_body: Some(fields()),
                response_body: Some(fields()),
                file_path: PathBuf::from("src/orders.ts:1"),
                ..Default::default()
            }];
            data.mount_graph = Some(graph);
            data
        };

        let names: Vec<String> = (0..40).map(|n| format!("entry{n:02}")).collect();
        let reversed: Vec<String> = names.iter().rev().cloned().collect();
        let forward = serde_json::to_string(&blob(&names)).unwrap();
        let backward = serde_json::to_string(&blob(&reversed)).unwrap();
        assert_eq!(
            forward, backward,
            "one index filled in two orders must be written as the same bytes"
        );

        let wire: serde_json::Value = serde_json::from_str(&forward).unwrap();
        for map in [
            &wire["apps"],
            &wire["function_definitions"],
            &wire["file_results"],
            &wire["mount_graph"]["nodes"],
            &wire["endpoints"][0]["request_body"]["Object"],
            &wire["endpoints"][0]["response_body"]["Object"],
        ] {
            let object = map.as_object().expect("each map is a JSON object");
            assert_eq!(object.len(), 40, "every entry is written: {map}");
        }
        assert_eq!(wire["apps"]["entry07"]["name"], "entry07");
        assert_eq!(wire["function_definitions"]["entry07"]["name"], "entry07");
        assert!(wire["file_results"]["src/entry07.ts"]["endpoints"].is_array());
        assert_eq!(wire["mount_graph"]["nodes"]["entry07"]["name"], "entry07");

        let back: CloudRepoData = serde_json::from_str(&forward).expect("the blob reads back");
        assert_eq!(
            serde_json::to_string(&back).unwrap(),
            forward,
            "a blob read back and written again is the same bytes"
        );
    }

    /// The build stamp (carrick#1739) rides the wire as its own nested object
    /// and touches neither the field the cloud pairs on (`scanner_version`)
    /// nor the blob's top-level `dirty`, which is the scanned tree's claim and
    /// which the cloud reads as upload provenance. Unset, the key is absent,
    /// so every blob stored before the field existed still reads as `None`.
    #[test]
    fn scanner_build_rides_the_wire_beside_scanner_version_and_is_omitted_when_unset() {
        let unstamped = empty_repo("orders-service", None);
        let unstamped_json = serde_json::to_value(&unstamped).unwrap();
        let mut repo = empty_repo("orders-service", None);
        repo.scanner_build = Some(ScannerBuild {
            commit: "7b220a47".repeat(5),
            dirty: true,
        });

        let json = serde_json::to_value(&repo).unwrap();
        assert_eq!(
            json["scanner_build"],
            serde_json::json!({ "commit": "7b220a47".repeat(5), "dirty": true })
        );
        assert_eq!(
            json.get("scanner_version"),
            unstamped_json.get("scanner_version")
        );
        assert_eq!(json.get("dirty"), unstamped_json.get("dirty"));

        let back: CloudRepoData = serde_json::from_value(json).expect("a stamped blob round-trips");
        assert_eq!(back.scanner_build, repo.scanner_build);

        let json = serde_json::to_string(&unstamped).unwrap();
        assert!(
            !json.contains("scanner_build"),
            "an unset scanner_build must be omitted, not serialized as null"
        );
        let back: CloudRepoData =
            serde_json::from_str(&json).expect("old cloud data (no field) still deserializes");
        assert!(back.scanner_build.is_none());
    }

    /// The stamp names the commit this binary was built from, not one a
    /// cached `target/` remembers: `build.rs` has to rerun whenever HEAD moves.
    /// Run against the checkout the test binary was built in; skipped where
    /// `build.rs` could not name a commit either (no git, or the package is
    /// not the root of its checkout). `dirty` is not compared against the live
    /// tree: tests in this crate write to tracked fixtures.
    #[test]
    fn scanner_build_names_the_commit_the_binary_was_built_from() {
        // Debug builds are not stamped (carrick#2157), so there is no commit
        // to compare; `cargo test --release` runs the check below.
        if cfg!(debug_assertions) {
            assert_eq!(ScannerBuild::current(), None);
            return;
        }
        let manifest_dir = env!("CARGO_MANIFEST_DIR");
        let git = |args: &[&str]| {
            std::process::Command::new("git")
                .args(args)
                .current_dir(manifest_dir)
                .env_remove("GIT_DIR")
                .env_remove("GIT_WORK_TREE")
                .env_remove("GIT_INDEX_FILE")
                .output()
                .ok()
                .filter(|output| output.status.success())
                .map(|output| String::from_utf8_lossy(&output.stdout).trim().to_string())
        };
        let own_checkout = git(&["rev-parse", "--show-toplevel"])
            .and_then(|top| std::fs::canonicalize(top).ok())
            .is_some_and(|top| std::fs::canonicalize(manifest_dir).ok() == Some(top));
        let Some(head) = git(&["rev-parse", "HEAD"]).filter(|_| own_checkout) else {
            return;
        };

        assert_eq!(
            ScannerBuild::current().map(|build| build.commit),
            Some(head),
            "the compiled-in build commit is not the checkout's HEAD: build.rs did not rerun \
             when HEAD moved, or did not stamp at all"
        );
    }

    /// The flattened key is the wire contract with the manifest matcher:
    /// entries must serialize with flat `protocol`/`method`/`path` fields,
    /// and round-trip back into the tagged key.
    #[test]
    fn manifest_entry_serializes_flat_protocol_fields() {
        let key = OperationKey::http("GET", "/api/users/:id");
        let entry = TypeManifestEntry {
            key: key.clone(),
            role: ManifestRole::Producer,
            type_kind: ManifestTypeKind::Response,
            type_alias: "Endpoint_abc_Response".to_string(),
            file_path: "src/routes.ts".to_string(),
            line_number: 12,
            is_explicit: false,
            type_state: ManifestTypeState::Unknown,
            evidence: TypeEvidence {
                file_path: "src/routes.ts".to_string(),
                span_start: None,
                span_end: None,
                expression_text: None,
                expression_line: None,
                line_number: 12,
                infer_kind: InferKind::ResponseBody,
                is_explicit: false,
                type_state: ManifestTypeState::Unknown,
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
        };

        let json: serde_json::Value = serde_json::to_value(&entry).unwrap();
        assert_eq!(json["protocol"], "http");
        assert_eq!(json["method"], "GET");
        assert_eq!(json["path"], "/api/users/:id");

        let back: TypeManifestEntry = serde_json::from_value(json.clone()).unwrap();
        assert_eq!(back.key, key);

        // carrick#2054: an entry with no modes and no stated values writes
        // neither field, so its bytes are what they were before them.
        assert!(json.get("response_modes").is_none(), "{json}");
        assert!(json.get("stated_values").is_none(), "{json}");

        // Both fields round-trip.
        use crate::services::type_sidecar::{MessageRead, MessageSource};
        let mut moded = entry.clone();
        moded.response_modes = Some(ResponseModes {
            reads: vec![MessageRead {
                location: MessageSource::Query,
                field: "mode".to_string(),
            }],
            cases: vec![
                ResponseModeCase {
                    value: Some("a".to_string()),
                    alias: "Endpoint_abc_Response_Mode1".to_string(),
                    expanded: Some("{ x: number; }".to_string()),
                },
                ResponseModeCase {
                    value: None,
                    alias: "Endpoint_abc_Response_ModeOther".to_string(),
                    expanded: None,
                },
            ],
        });
        moded.stated_values = StatedValues::from([(
            MessageSource::Body,
            std::collections::BTreeMap::from([("kind".to_string(), "r".to_string())]),
        )]);
        let json = serde_json::to_value(&moded).unwrap();
        assert_eq!(
            json["response_modes"],
            serde_json::json!({
                "reads": [{ "location": "query", "field": "mode" }],
                "cases": [
                    { "value": "a", "alias": "Endpoint_abc_Response_Mode1", "expanded": "{ x: number; }" },
                    { "value": null, "alias": "Endpoint_abc_Response_ModeOther" },
                ],
            })
        );
        assert_eq!(
            json["stated_values"],
            serde_json::json!({ "body": { "kind": "r" } })
        );
        let back: TypeManifestEntry = serde_json::from_value(json).unwrap();
        assert_eq!(back.response_modes, moded.response_modes);
        assert_eq!(back.stated_values, moded.stated_values);
    }

    /// The uploaded index (extraction output) must carry each endpoint's
    /// provenance so downstream matching/rendering can tell a mock producer
    /// from a real route (#380). Calls keep the `Route` default.
    #[test]
    fn mount_graph_projection_carries_endpoint_provenance() {
        use crate::mount_graph::ResolvedEndpoint;
        use crate::operation::EndpointProvenance;

        let mut graph = MountGraph::new();
        graph.endpoints.push(ResolvedEndpoint {
            method: "GET".to_string(),
            path: "/api/widgets".to_string(),
            full_path: "/api/widgets".to_string(),
            handler: Some("handler".to_string()),
            owner: "http".to_string(),
            file_location: "src/mocks/handlers.ts:5".to_string(),
            provenance: EndpointProvenance::Mock,
            evidence: carrick_match::MatchEvidence::RouteDefinition,
            ..Default::default()
        });

        let (endpoints, _calls) = mount_graph_to_api_details(&graph);
        assert_eq!(endpoints.len(), 1);
        assert_eq!(endpoints[0].provenance, EndpointProvenance::Mock);

        // And it is on the serialized wire (the index blob).
        let json = serde_json::to_value(&endpoints[0]).unwrap();
        assert_eq!(json["provenance"], "mock");
    }

    /// The uploaded index carries which layer stated each row (carrick#660):
    /// the projection copies it off the mount-graph row on both sides, and a
    /// row that predates the field reads as "not stated", never as the model's.
    #[test]
    fn mount_graph_projection_carries_the_resolution_source() {
        use crate::agents::file_analyzer_agent::ResolutionSource;
        use crate::mount_graph::{DataFetchingCall, ResolvedEndpoint};

        let mut graph = MountGraph::new();
        graph.endpoints.push(ResolvedEndpoint {
            method: "GET".to_string(),
            path: "/api/widgets".to_string(),
            full_path: "/api/widgets".to_string(),
            handler: Some("loader".to_string()),
            owner: "http".to_string(),
            file_location: "app/routes/api.widgets.ts:4".to_string(),
            evidence: carrick_match::MatchEvidence::RouteDefinition,
            resolution_source: Some(ResolutionSource::FileBasedRoute),
            ..Default::default()
        });
        // A route whose module also renders a view (carrick#704).
        graph.endpoints.push(ResolvedEndpoint {
            method: "GET".to_string(),
            path: "/admin".to_string(),
            full_path: "/admin".to_string(),
            handler: Some("loader".to_string()),
            owner: "http".to_string(),
            file_location: "app/routes/admin._index.tsx:7".to_string(),
            evidence: carrick_match::MatchEvidence::RouteDefinition,
            resolution_source: Some(ResolutionSource::FileBasedRoute),
            view_module: true,
            ..Default::default()
        });
        graph.data_calls.push(DataFetchingCall {
            procedure: None,
            method: "POST".to_string(),
            target_url: "${process.env.GATEWAY_URL}/v1/quote".to_string(),
            canonical_path: "/v1/quote".to_string(),
            client: "gatewayClient".to_string(),
            file_location: "src/ledger.ts:31".to_string(),
            call_kind: None,
            repo_name: None,
            service_name: None,
            host: None,
            line: Some(31),
            base: None,
            consumers_not_resolved: None,
            resolution_source: Some(ResolutionSource::WholeUrlEnv),
            dispatch: None,
            role: None,
            reaches_request: None,
            library_semantics: Vec::new(),
            own_route: false,
            static_asset: None,
            claim: None,
        });

        let (endpoints, calls) = mount_graph_to_api_details(&graph);
        assert_eq!(
            endpoints[0].resolution_source,
            Some(ResolutionSource::FileBasedRoute)
        );
        assert_eq!(
            calls[0].resolution_source,
            Some(ResolutionSource::WholeUrlEnv)
        );

        // And on the serialized wire, under the snake_case enum spelling.
        assert_eq!(
            serde_json::to_value(&endpoints[0]).unwrap()["resolution_source"],
            "file_based_route"
        );
        assert_eq!(
            serde_json::to_value(&calls[0]).unwrap()["resolution_source"],
            "whole_url_env"
        );
    }

    /// carrick#831: the dispatch case survives the one projection both cloud
    /// paths go through, on the producer side and the consumer side, and
    /// reaches the wire only where a row has one.
    #[test]
    fn mount_graph_projection_carries_the_dispatch_case() {
        use crate::dispatch::{Dispatch, DispatchLocation};
        use crate::mount_graph::{DataFetchingCall, ResolvedEndpoint};

        let case = |value: &str| Dispatch {
            location: DispatchLocation::Body,
            field: "action".to_string(),
            value: value.to_string(),
        };
        let mut graph = MountGraph::new();
        let route = |dispatch: Option<Dispatch>| ResolvedEndpoint {
            method: "POST".to_string(),
            path: "/types/check-or-upload".to_string(),
            full_path: "/types/check-or-upload".to_string(),
            handler: Some("handler".to_string()),
            owner: "http".to_string(),
            file_location: "lambdas/check-or-upload/index.ts:0".to_string(),
            evidence: carrick_match::MatchEvidence::RouteDefinition,
            dispatch,
            ..Default::default()
        };
        graph.endpoints.push(route(Some(case("search-by-intent"))));
        graph.endpoints.push(route(None));
        graph.data_calls.push(DataFetchingCall {
            procedure: None,
            method: "POST".to_string(),
            target_url: "${API}/types/check-or-upload".to_string(),
            canonical_path: "/types/check-or-upload".to_string(),
            client: "fetch".to_string(),
            file_location: "lambdas/mcp-server/src/api-client.ts:115".to_string(),
            call_kind: None,
            repo_name: None,
            service_name: None,
            host: None,
            line: Some(115),
            base: None,
            consumers_not_resolved: None,
            resolution_source: None,
            dispatch: Some(case("search-by-intent")),
            role: None,
            reaches_request: None,
            library_semantics: Vec::new(),
            own_route: false,
            static_asset: None,
            claim: None,
        });

        let (endpoints, calls) = mount_graph_to_api_details(&graph);
        assert_eq!(endpoints[0].dispatch, Some(case("search-by-intent")));
        assert_eq!(endpoints[1].dispatch, None, "a plain route states none");
        assert_eq!(calls[0].dispatch, Some(case("search-by-intent")));

        // On the wire: the three fields verbatim, and no key at all on a row
        // without a case — the majority of rows pay nothing for this field.
        let producer = serde_json::to_value(&endpoints[0]).unwrap();
        assert_eq!(producer["dispatch"]["location"], "body");
        assert_eq!(producer["dispatch"]["field"], "action");
        assert_eq!(producer["dispatch"]["value"], "search-by-intent");
        assert!(
            serde_json::to_value(&endpoints[1]).unwrap()["dispatch"].is_null(),
            "a plain route writes no dispatch key"
        );
        assert_eq!(
            serde_json::to_value(&calls[0]).unwrap()["dispatch"]["value"],
            "search-by-intent"
        );
    }

    /// carrick#831: a blob written before the field existed reads exactly as
    /// it did — every dispatch-shaped field absent, and absence meaning a
    /// plain route rather than an unknown one.
    #[test]
    fn a_blob_without_dispatch_reads_as_it_always_did() {
        let old_blob = serde_json::json!({
            "repo_name": "old",
            "endpoints": [{
                "owner": null,
                "key": { "protocol": "http", "method": "GET", "path": "/things" },
                "params": [],
                "request_body": null,
                "response_body": null,
                "handler_name": "list",
                "request_type": null,
                "response_type": null,
                "file_path": "src/routes.ts:4"
            }],
            "calls": [],
            "mounts": [],
            "apps": {},
            "imported_handlers": [],
            "function_definitions": {},
            "last_updated": "2026-01-01T00:00:00Z",
            "commit_hash": "abc123"
        });

        let data: CloudRepoData =
            serde_json::from_value(old_blob).expect("an old blob still deserializes");
        assert_eq!(data.endpoints[0].dispatch, None);
        assert_eq!(
            data.dispatch_tables, None,
            "absence says this scanner stated no tables, never that there are none"
        );

        // And the same blob with an explicit null, which is what a hand-rolled
        // or partially-migrated writer produces.
        let with_nulls = serde_json::json!({
            "repo_name": "old",
            "endpoints": [],
            "calls": [],
            "mounts": [],
            "apps": {},
            "imported_handlers": [],
            "function_definitions": {},
            "last_updated": "2026-01-01T00:00:00Z",
            "commit_hash": "abc123",
            "dispatch_tables": null
        });
        let data: CloudRepoData =
            serde_json::from_value(with_nulls).expect("an explicit null deserializes too");
        assert_eq!(data.dispatch_tables, None);
    }

    /// carrick#704: `view_module` survives the one projection both cloud paths
    /// go through, and reaches the wire only where it is true. The cloud reads
    /// the mount-graph row for HTTP and this top-level copy as the fallback, so
    /// both halves are asserted.
    #[test]
    fn mount_graph_projection_carries_the_view_module_marker() {
        use crate::agents::file_analyzer_agent::ResolutionSource;
        use crate::mount_graph::{DataFetchingCall, ResolvedEndpoint};

        let mut graph = MountGraph::new();
        let row = |path: &str, file: &str, view_module: bool| ResolvedEndpoint {
            method: "GET".to_string(),
            path: path.to_string(),
            full_path: path.to_string(),
            handler: Some("loader".to_string()),
            owner: "http".to_string(),
            file_location: file.to_string(),
            evidence: carrick_match::MatchEvidence::RouteDefinition,
            resolution_source: Some(ResolutionSource::FileBasedRoute),
            view_module,
            ..Default::default()
        };
        graph
            .endpoints
            .push(row("/admin", "app/routes/admin._index.tsx:7", true));
        graph.endpoints.push(row(
            "/resources/things",
            "app/routes/resources.things.tsx:9",
            false,
        ));
        graph.data_calls.push(DataFetchingCall {
            procedure: None,
            method: "GET".to_string(),
            target_url: "/internal/audit".to_string(),
            canonical_path: "/internal/audit".to_string(),
            client: "fetch".to_string(),
            file_location: "app/routes/settings.builds.tsx:19".to_string(),
            call_kind: None,
            repo_name: None,
            service_name: None,
            host: None,
            line: Some(19),
            base: None,
            consumers_not_resolved: None,
            resolution_source: None,
            dispatch: None,
            role: None,
            reaches_request: None,
            library_semantics: Vec::new(),
            own_route: false,
            static_asset: None,
            claim: None,
        });

        let (endpoints, calls) = mount_graph_to_api_details(&graph);
        assert!(endpoints[0].view_module, "the view module keeps its marker");
        assert!(!endpoints[1].view_module, "a resource route is not one");
        assert!(!calls[0].view_module, "a call is never a view module");

        // On the wire: present only where it is true, so the field costs
        // nothing on the rows that are the majority.
        let wire = serde_json::to_value(&endpoints[0]).unwrap();
        assert_eq!(wire["view_module"], true);
        assert!(
            serde_json::to_value(&endpoints[1])
                .unwrap()
                .get("view_module")
                .is_none(),
            "a false marker is absent, not written onto every row"
        );
        assert!(
            serde_json::to_value(&graph.endpoints[0])
                .unwrap()
                .get("view_module")
                .is_some_and(|v| v == true),
            "and the mount-graph row the cloud actually reads carries it too"
        );
    }

    use crate::analyzer::CrossRepoMatch;

    fn empty_repo(repo_name: &str, service_name: Option<&str>) -> CloudRepoData {
        CloudRepoData {
            implementation_answers: None,
            library_verdicts: None,
            tried: Vec::new(),
            repo_name: repo_name.to_string(),
            service_name: service_name.map(String::from),
            endpoints: vec![],
            calls: vec![],
            mounts: vec![],
            apps: HashMap::new(),
            imported_handlers: vec![],
            function_definitions: HashMap::new(),
            config_json: None,
            package_json: None,
            packages: None,
            last_updated: Utc::now(),
            commit_hash: "deadbeef".to_string(),
            dirty: None,
            mount_graph: None,
            bundled_types: None,
            type_manifest: None,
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
            capture_stub: None,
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

    fn edge(
        producer_repo: &str,
        producer_key: &str,
        consumer_repo: &str,
        consumer_key: &str,
        type_compatible: Option<bool>,
        mismatch_reason: Option<&str>,
    ) -> CrossRepoMatch {
        CrossRepoMatch {
            producer_repo: producer_repo.to_string(),
            producer_key: producer_key.to_string(),
            consumer_repo: consumer_repo.to_string(),
            consumer_key: consumer_key.to_string(),
            consumer_location: Some("src/client.ts".to_string()),
            match_score: 1.0,
            type_compatible,
            // The overlay sets both halves together, so a test edge that
            // states one states the other. Since carrick#822 the stored row is
            // built from the check outcomes, not from these fields: use
            // `directions(&[...])` to state what the check found.
            type_verdict: type_compatible.map(|c| {
                if c {
                    crate::operation::TypeVerdict::Compatible
                } else {
                    crate::operation::TypeVerdict::Incompatible
                }
            }),
            mismatch_reason: mismatch_reason.map(String::from),
            producer_provenance: Default::default(),
            relationship: carrick_match::MatchRelationship::ProducerConsumer,
        }
    }

    /// The same edge at a different call site. Two call sites on one canonical
    /// producer/consumer pair is the shape the per-pair dedup exists for, and
    /// they are only distinct edges when their locations differ.
    fn edge_at(
        producer_repo: &str,
        producer_key: &str,
        consumer_repo: &str,
        consumer_key: &str,
        location: &str,
    ) -> CrossRepoMatch {
        let mut e = edge(
            producer_repo,
            producer_key,
            consumer_repo,
            consumer_key,
            None,
            None,
        );
        e.consumer_location = Some(location.to_string());
        e
    }

    /// One check outcome for one direction of one edge, keyed exactly as the v2
    /// checker keys it: the producer key's method and path, and the edge's own
    /// call-site file. Production feeds `attach_compat_verdicts` from these; a
    /// test states the edge and its outcomes in one place rather than setting a
    /// verdict on the edge and hoping the two agree.
    #[allow(clippy::too_many_arguments)]
    fn outcome(
        e: &CrossRepoMatch,
        type_kind: ManifestTypeKind,
        bucket: crate::services::type_sidecar::VerdictBucket,
        diagnostic: Option<&str>,
        resolved: bool,
        unresolved_reason: Option<&str>,
    ) -> crate::analyzer::PairCheckOutcome {
        let rest = e.producer_key.split_once('|').expect("http key").1;
        let (method, path) = rest.split_once('|').expect("http key");
        // The manifest entry production fills these from states the file and
        // the line separately, so a test edge whose location packs a line (or
        // a line and a column) has to be split the same way — the edge side of
        // the key runs the location through `parse_file_location`, and a
        // verbatim `consumer_file` would silently file the outcome under a key
        // no edge can recover.
        let (consumer_file, consumer_line) = crate::type_manifest::parse_file_location(
            e.consumer_location.as_deref().unwrap_or("src/client.ts"),
        );
        crate::analyzer::PairCheckOutcome {
            pair_key: format!("{}~{}", e.producer_key, e.consumer_key),
            pseudo_method: method.to_uppercase(),
            identity: path.to_string(),
            consumer_file,
            consumer_line,
            type_kind,
            bucket,
            gate: None,
            diagnostic: diagnostic.map(String::from),
            producer_alias: "P".to_string(),
            consumer_alias: "C".to_string(),
            producer_service: e.producer_repo.clone(),
            consumer_service: e.consumer_repo.clone(),
            resolved,
            unresolved_reason: unresolved_reason.map(String::from),
            // Set per test with struct-update syntax where a note is the
            // thing under test; every other fixture states none.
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

    /// A compatible outcome that compared two known types.
    fn compatible_outcome(
        e: &CrossRepoMatch,
        type_kind: ManifestTypeKind,
    ) -> crate::analyzer::PairCheckOutcome {
        outcome(
            e,
            type_kind,
            crate::services::type_sidecar::VerdictBucket::Compatible,
            None,
            true,
            None,
        )
    }

    /// An incompatible outcome carrying its diagnostic.
    fn incompatible_outcome(
        e: &CrossRepoMatch,
        type_kind: ManifestTypeKind,
        diagnostic: &str,
    ) -> crate::analyzer::PairCheckOutcome {
        outcome(
            e,
            type_kind,
            crate::services::type_sidecar::VerdictBucket::Incompatible,
            Some(diagnostic),
            true,
            None,
        )
    }

    /// A gate-caught outcome: the check reached this direction and could not
    /// verify it, and says which side carried the `any`.
    fn unverifiable_outcome(
        e: &CrossRepoMatch,
        type_kind: ManifestTypeKind,
        reason: &str,
    ) -> crate::analyzer::PairCheckOutcome {
        outcome(
            e,
            type_kind,
            crate::services::type_sidecar::VerdictBucket::GateCaughtBakedAny,
            None,
            false,
            Some(reason),
        )
    }

    fn directions(
        outcomes: &[crate::analyzer::PairCheckOutcome],
    ) -> crate::analyzer::PairDirections {
        crate::analyzer::PairDirections::from_outcomes(outcomes)
    }

    /// The wire spelling of `notes` and the two statements it exists to carry
    /// (carrick#1341). A COMPATIBLE direction carries the note, and it reaches
    /// the blob under the key `notes` as a list of strings.
    ///
    /// This is the test the ticket is about: before the field, both statements
    /// were true of a compatible row and had nowhere to go, because `reason`
    /// is present iff the verdict is `incompatible`.
    #[test]
    fn a_compatible_direction_carries_its_notes_to_the_blob() {
        let wire_note = "The producer's type is compared in the form JSON puts \
             on the wire: a value with a toJSON() method (a Date, for example) \
             travels as what it serialises to.";
        let gap_note = "'createdBy' is always sent by the producer and optional \
             on the consumer.";
        let e = edge(
            "order-service",
            "http|GET|/orders/:id",
            "payments-svc",
            "http|GET|/orders/:id",
            None,
            None,
        );
        let outcomes = vec![crate::analyzer::PairCheckOutcome {
            notes: vec![wire_note.to_string(), gap_note.to_string()],
            ..compatible_outcome(&e, ManifestTypeKind::Response)
        }];
        let mut payloads = vec![empty_repo("org/payments-svc", Some("payments-svc"))];
        attach_compat_verdicts(&mut payloads, &[e], &directions(&outcomes));

        let response = payloads[0].compat_verdicts.as_ref().unwrap()[0]
            .response
            .as_ref()
            .unwrap();
        assert_eq!(
            response.verdict,
            crate::operation::TypeVerdict::Compatible,
            "a note must never move the verdict: the judge decides it"
        );
        assert_eq!(response.reason, None, "a note is not a mismatch reason");

        let wire = serde_json::to_value(response).unwrap();
        assert_eq!(
            wire["notes"],
            serde_json::json!([gap_note, wire_note]),
            "spelled `notes`, a list of strings, sorted"
        );
        assert_eq!(
            wire["verdict"], "compatible",
            "the serialised verdict is untouched by the note"
        );
    }

    /// A direction with nothing to observe writes NO `notes` key at all, so a
    /// row whose verdict has not changed is byte-identical to what the
    /// pre-#1341 scanner wrote. Without `skip_serializing_if` this would put
    /// `"notes":[]` on every stored verdict in every blob.
    #[test]
    fn a_direction_with_no_notes_writes_no_notes_key() {
        let e = edge(
            "order-service",
            "http|GET|/orders/:id",
            "payments-svc",
            "http|GET|/orders/:id",
            None,
            None,
        );
        let outcomes = vec![compatible_outcome(&e, ManifestTypeKind::Response)];
        let mut payloads = vec![empty_repo("org/payments-svc", Some("payments-svc"))];
        attach_compat_verdicts(&mut payloads, &[e], &directions(&outcomes));

        let response = payloads[0].compat_verdicts.as_ref().unwrap()[0]
            .response
            .clone()
            .unwrap();
        assert!(response.notes.is_empty());
        let wire = serde_json::to_string(&response).unwrap();
        assert!(
            !wire.contains("notes"),
            "an empty list must not reach the wire; got: {wire}"
        );
        assert_eq!(
            wire, r#"{"verdict":"compatible","resolved":true}"#,
            "byte-identical to the pre-#1341 spelling"
        );
    }

    /// A stored direction written before the field existed reads as NO notes,
    /// and states nothing (carrick#1341). The peer-blob path makes this
    /// reachable in production: an `SdkEdge` takes its directions off a peer's
    /// stored `CompatVerdict`, which may have been written by any older
    /// scanner.
    #[test]
    fn a_stored_direction_without_notes_reads_as_none() {
        let old: DirectionVerdict = serde_json::from_value(serde_json::json!({
            "verdict": "incompatible",
            "reason": "Property 'passwordHash' is missing",
            "resolved": true
        }))
        .expect("a pre-#1341 direction still deserializes");
        assert!(
            old.notes.is_empty(),
            "absence is no notes, never a fabricated one"
        );

        // And the same row inside a whole stored verdict, which is the shape
        // the peer-blob path actually reads back.
        let stored: CompatVerdict = serde_json::from_value(serde_json::json!({
            "producer_repo": "order-service",
            "producer_key": "http|GET|/orders/:id",
            "consumer_repo": "payments-svc",
            "consumer_key": "http|GET|/orders/:id",
            "response": { "verdict": "compatible", "resolved": true },
            "scanner_version": "0.3.82"
        }))
        .expect("a pre-#1341 stored verdict still deserializes");
        assert!(stored.response.unwrap().notes.is_empty());
    }

    /// Several call sites collapsing onto one direction keep EVERY
    /// observation, deduped and sorted, even when worst-wins picks a different
    /// call site's verdict (carrick#1341). A note is a statement about a
    /// comparison that happened, not a candidate for the verdict fold, so the
    /// losing call site's note must survive.
    #[test]
    fn collapsing_call_sites_union_their_notes() {
        let note_a = "'a' is always sent by the producer and optional on the consumer.";
        let note_b = "'b' is always sent by the producer and optional on the consumer.";
        let e = edge(
            "order-service",
            "http|GET|/orders/:id",
            "payments-svc",
            "http|GET|/orders/:id",
            None,
            None,
        );
        let outcomes = vec![
            crate::analyzer::PairCheckOutcome {
                notes: vec![note_b.to_string(), note_a.to_string()],
                ..compatible_outcome(&e, ManifestTypeKind::Response)
            },
            crate::analyzer::PairCheckOutcome {
                notes: vec![note_a.to_string()],
                ..incompatible_outcome(&e, ManifestTypeKind::Response, "shapes disagree")
            },
        ];
        let mut payloads = vec![empty_repo("org/payments-svc", Some("payments-svc"))];
        attach_compat_verdicts(&mut payloads, &[e], &directions(&outcomes));

        let response = payloads[0].compat_verdicts.as_ref().unwrap()[0]
            .response
            .clone()
            .unwrap();
        assert_eq!(
            response.verdict,
            crate::operation::TypeVerdict::Incompatible,
            "worst-wins still decides the verdict"
        );
        assert_eq!(
            response.notes,
            vec![note_a.to_string(), note_b.to_string()],
            "both call sites' observations survive, deduped and sorted"
        );
    }

    /// carrick#822, the row this ticket is about: the request halves proved a
    /// mismatch while the response halves compared nothing. The blob states
    /// both, each on its own direction, so a reader can act on the mismatch
    /// without the unresolved response taking the whole row down with it.
    #[test]
    fn each_direction_carries_its_own_verdict_and_resolution() {
        let broken = edge(
            "order-service",
            "http|POST|/users/managers",
            "notification-service",
            "http|POST|/users/managers",
            None,
            None,
        );
        let clean = edge(
            "order-service",
            "http|GET|/health",
            "notification-service",
            "http|GET|/health",
            None,
            None,
        );
        // Checked by nobody this run: no direction, so no row at all.
        let unchecked = edge(
            "order-service",
            "http|GET|/unchecked",
            "notification-service",
            "http|GET|/unchecked",
            None,
            None,
        );
        let dirs = directions(&[
            incompatible_outcome(
                &broken,
                ManifestTypeKind::Request,
                "Property 'passwordHash' is missing",
            ),
            unverifiable_outcome(
                &broken,
                ManifestTypeKind::Response,
                "the consumer type carries `any` at `<0>`",
            ),
            compatible_outcome(&clean, ManifestTypeKind::Request),
            compatible_outcome(&clean, ManifestTypeKind::Response),
        ]);

        let mut payloads = vec![empty_repo(
            "org/notification-service",
            Some("notification-service"),
        )];
        let matches = vec![broken, clean, unchecked];
        attach_compat_verdicts(&mut payloads, &matches, &dirs);

        // Round-trip: the directions are the wire, not just the struct.
        let json = serde_json::to_string(&payloads[0]).unwrap();
        let back: CloudRepoData = serde_json::from_str(&json).unwrap();
        let verdicts = back.compat_verdicts.unwrap();
        let by_key = |key: &str| {
            verdicts
                .iter()
                .find(|v| v.producer_key == key)
                .unwrap_or_else(|| panic!("no verdict for {key}"))
                .clone()
        };

        let split = by_key("http|POST|/users/managers");
        let request = split.request.expect("the request direction is stated");
        assert_eq!(request.verdict, crate::operation::TypeVerdict::Incompatible);
        assert_eq!(
            request.reason.as_deref(),
            Some("Property 'passwordHash' is missing"),
            "the proven mismatch keeps its diagnostic"
        );
        assert!(request.resolved, "the request halves were both known types");
        let response = split.response.expect("the response direction is stated");
        assert_eq!(
            response.verdict,
            crate::operation::TypeVerdict::Unverifiable
        );
        assert!(!response.resolved);
        assert_eq!(
            response.unresolved_reason.as_deref(),
            Some("the consumer type carries `any` at `<0>`"),
            "and the unresolved side names itself, on its own half"
        );

        let clean_row = by_key("http|GET|/health");
        assert_eq!(
            clean_row.request.as_ref().map(|d| d.verdict),
            Some(crate::operation::TypeVerdict::Compatible)
        );
        assert!(clean_row.response.as_ref().is_some_and(|d| d.resolved));

        // A direction the check never reached is omitted from the wire rather
        // than sent as `null` or as a claim that nothing resolved.
        assert!(
            !verdicts
                .iter()
                .any(|v| v.producer_key == "http|GET|/unchecked"),
            "an unchecked pair has no row"
        );
        let raw: serde_json::Value = serde_json::from_str(&json).unwrap();
        let clean_raw = raw["compat_verdicts"]
            .as_array()
            .unwrap()
            .iter()
            .find(|v| v["producer_key"] == "http|GET|/health")
            .unwrap();
        assert_eq!(clean_raw["request"]["verdict"], "compatible");
        assert_eq!(clean_raw["request"]["resolved"], true);
        assert!(
            clean_raw["request"].get("reason").is_none(),
            "a compatible direction carries no diagnostic: {clean_raw}"
        );
        assert!(
            clean_raw["request"].get("unresolved_reason").is_none(),
            "nor an unresolution: {clean_raw}"
        );
        for gone in ["verdict", "compatible", "mismatch_reason", "resolved"] {
            assert!(
                clean_raw.get(gone).is_none(),
                "the folded field `{gone}` is replaced, not kept beside: {clean_raw}"
            );
        }
    }

    /// A verdict written before the per-direction split (carrick#822) still
    /// deserializes, and states NOTHING: its folded fields are not on this
    /// struct, and there is no direction to reconstruct them into — the row
    /// never said which half its verdict was about. Nothing is the honest read,
    /// and it is never "compatible" (#324).
    #[test]
    fn a_folded_verdict_from_an_older_scan_states_no_direction() {
        let older = serde_json::json!({
            "producer_repo": "order-service",
            "producer_key": "http|GET|/orders/:id",
            "consumer_repo": "notification-service",
            "consumer_key": "http|GET|/orders/:id",
            "verdict": "incompatible",
            "compatible": false,
            "mismatch_reason": "Order[] vs Order",
            "resolved": false,
            "unresolved_reason": "the consumer type carries `any` at `<0>`",
            "scanner_version": "0.3.48"
        });
        let verdict: CompatVerdict = serde_json::from_value(older).unwrap();
        assert_eq!(verdict.request, None);
        assert_eq!(verdict.response, None);
        // The identity survives, so the row still joins and still says which
        // scanner wrote it.
        assert_eq!(verdict.producer_key, "http|GET|/orders/:id");
        assert_eq!(verdict.scanner_version, "0.3.48");
    }

    /// An old blob that predates `compat_verdicts` deserializes with the field
    /// defaulted to `None` — additive and backwards compatible.
    #[test]
    fn cloud_repo_data_without_compat_verdicts_deserializes_to_none() {
        let json = r#"{
            "repo_name": "org/api",
            "endpoints": [],
            "calls": [],
            "mounts": [],
            "apps": {},
            "imported_handlers": [],
            "function_definitions": {},
            "config_json": null,
            "package_json": null,
            "packages": null,
            "last_updated": "2026-01-01T00:00:00Z",
            "commit_hash": "abc123"
        }"#;
        let data: CloudRepoData = serde_json::from_str(json).unwrap();
        assert!(data.compat_verdicts.is_none());
    }

    /// `calls[].schema_binding` on the wire (carrick#1134): the two values in
    /// snake case on GraphQL call rows, and no key at all on a row that has
    /// none, so HTTP rows and every endpoint keep their exact shape.
    #[test]
    fn schema_binding_rides_graphql_call_rows_only() {
        use crate::graphql::SchemaBinding;
        use crate::operation::{GraphqlOperationKind, OperationKey};
        let row = |key: OperationKey, binding: Option<SchemaBinding>| ApiEndpointDetails {
            key,
            file_path: std::path::PathBuf::from("src/doc.graphql:2"),
            schema_binding: binding,
            ..Default::default()
        };
        let mut data = empty_repo("org/web", Some("web"));
        data.calls = vec![
            row(
                OperationKey::graphql(GraphqlOperationKind::Query, "products"),
                Some(SchemaBinding::Served),
            ),
            row(
                OperationKey::graphql(GraphqlOperationKind::Mutation, "retire"),
                Some(SchemaBinding::NoLocalSchema),
            ),
            row(OperationKey::http("GET", "/health".to_string()), None),
        ];
        data.endpoints = vec![row(OperationKey::http("GET", "/health".to_string()), None)];

        let wire = serde_json::to_value(&data).unwrap();
        assert_eq!(wire["calls"][0]["schema_binding"], "served");
        assert_eq!(wire["calls"][1]["schema_binding"], "no_local_schema");
        assert!(wire["calls"][2].get("schema_binding").is_none());
        assert!(wire["endpoints"][0].get("schema_binding").is_none());

        let back: CloudRepoData = serde_json::from_value(wire).unwrap();
        assert_eq!(back.calls[0].schema_binding, Some(SchemaBinding::Served));
        assert_eq!(
            back.calls[1].schema_binding,
            Some(SchemaBinding::NoLocalSchema)
        );
        assert_eq!(back.calls[2].schema_binding, None);
    }

    /// A blob from a scanner that predates `schema_binding` reads with the
    /// field absent on its GraphQL call rows.
    #[test]
    fn cloud_repo_data_without_schema_binding_deserializes_to_none() {
        let json = r#"{
            "repo_name": "org/web",
            "endpoints": [],
            "calls": [{
                "owner": null,
                "key": {"protocol": "graphql", "kind": "query", "field": "products"},
                "params": [],
                "request_body": null,
                "response_body": null,
                "handler_name": null,
                "request_type": null,
                "response_type": null,
                "file_path": "src/graphql/catalog.gql:2"
            }],
            "mounts": [],
            "apps": {},
            "imported_handlers": [],
            "function_definitions": {},
            "config_json": null,
            "package_json": null,
            "packages": null,
            "last_updated": "2026-01-01T00:00:00Z",
            "commit_hash": "abc123"
        }"#;
        let data: CloudRepoData = serde_json::from_str(json).expect("an older blob still reads");
        assert!(data.calls[0].schema_binding.is_none());
    }

    /// A blob from a scanner that predates `resolution_source` (v20/v21)
    /// deserializes with the field absent on every row it carries — the
    /// operations, and the mount-graph rows behind them. Absence is the
    /// scanner never having stated it, which is why nothing here defaults to
    /// `Model`.
    #[test]
    fn cloud_repo_data_without_resolution_source_deserializes_to_none() {
        let json = r#"{
            "repo_name": "org/api",
            "endpoints": [{
                "owner": {"App": "http"},
                "key": {"protocol": "http", "method": "GET", "path": "/api/widgets"},
                "params": [],
                "request_body": null,
                "response_body": null,
                "handler_name": "loader",
                "request_type": null,
                "response_type": null,
                "file_path": "app/routes/api.widgets.ts:4"
            }],
            "calls": [],
            "mounts": [],
            "apps": {},
            "imported_handlers": [],
            "function_definitions": {},
            "config_json": null,
            "package_json": null,
            "packages": null,
            "last_updated": "2026-01-01T00:00:00Z",
            "commit_hash": "abc123",
            "mount_graph": {
                "nodes": {},
                "mounts": [],
                "endpoints": [{
                    "method": "GET",
                    "path": "/api/widgets",
                    "full_path": "/api/widgets",
                    "handler": "loader",
                    "owner": "http",
                    "file_location": "app/routes/api.widgets.ts:4",
                    "middleware_chain": []
                }],
                "data_calls": [{
                    "method": "POST",
                    "target_url": "/v1/quote",
                    "canonical_path": "/v1/quote",
                    "client": "gatewayClient",
                    "file_location": "src/ledger.ts:31"
                }]
            }
        }"#;
        let data: CloudRepoData = serde_json::from_str(json).expect("an older blob still reads");
        assert!(data.endpoints[0].resolution_source.is_none());
        let graph = data.mount_graph.expect("the blob carries its mount graph");
        assert!(graph.endpoints[0].resolution_source.is_none());
        assert!(graph.data_calls[0].resolution_source.is_none());

        // carrick#704's field the same way: a blob with no `view_module` key
        // reads as "not a view module" on the operation and on the mount-graph
        // row behind it, never as missing data.
        assert!(!data.endpoints[0].view_module);
        assert!(!graph.endpoints[0].view_module);
    }

    /// The stored rows carry the canonical pair identity the cloud
    /// reconstructs, and survive the wire round trip.
    #[test]
    fn compat_verdicts_round_trip_keyed_canonically() {
        let mut payloads = vec![empty_repo(
            "org/notification-service",
            Some("notification-service"),
        )];
        let broken = edge(
            "order-service",
            "http|GET|/orders/:id",
            "notification-service",
            "http|GET|/orders/:id",
            None,
            None,
        );
        let clean = edge(
            "order-service",
            "http|GET|/health",
            "notification-service",
            "http|GET|/health",
            None,
            None,
        );
        let unchecked = edge(
            "order-service",
            "http|POST|/orders",
            "notification-service",
            "http|POST|/orders",
            None,
            None,
        );
        let dirs = directions(&[
            incompatible_outcome(&broken, ManifestTypeKind::Response, "Order[] vs Order"),
            compatible_outcome(&clean, ManifestTypeKind::Response),
        ]);
        let matches = vec![broken, clean, unchecked];

        attach_compat_verdicts(&mut payloads, &matches, &dirs);
        let verdicts = payloads[0]
            .compat_verdicts
            .clone()
            .expect("verdicts present");
        assert_eq!(verdicts.len(), 2, "only evaluated edges are persisted");

        // Round-trips through the wire.
        let json = serde_json::to_string(&payloads[0]).unwrap();
        let back: CloudRepoData = serde_json::from_str(&json).unwrap();
        let back_verdicts = back.compat_verdicts.unwrap();
        let incompat = back_verdicts
            .iter()
            .find(|v| v.producer_key == "http|GET|/orders/:id")
            .unwrap();
        let response = incompat.response.as_ref().expect("response direction");
        assert_eq!(
            response.verdict,
            crate::operation::TypeVerdict::Incompatible
        );
        assert_eq!(response.reason.as_deref(), Some("Order[] vs Order"));
        assert!(
            incompat.request.is_none(),
            "no request outcome was filed, so no request direction is claimed"
        );
        assert_eq!(incompat.consumer_repo, "notification-service");
        assert_eq!(incompat.scanner_version, env!("CARGO_PKG_VERSION"));

        let compat = back_verdicts
            .iter()
            .find(|v| v.producer_key == "http|GET|/health")
            .unwrap();
        let compat_response = compat.response.as_ref().expect("response direction");
        assert_eq!(
            compat_response.verdict,
            crate::operation::TypeVerdict::Compatible
        );
        assert!(compat_response.reason.is_none());

        // The unevaluated POST /orders pair is absent — the cloud reads its
        // absence as "not compared", never "compatible".
        assert!(
            !back_verdicts
                .iter()
                .any(|v| v.producer_key == "http|POST|/orders"),
            "unevaluated edge must not be persisted"
        );
    }

    /// Verdicts are attributed CONSUMER-side: an edge whose consumer is a
    /// different repo is not stored on this payload.
    #[test]
    fn attach_compat_verdicts_only_stores_consumer_side_edges() {
        let mut payloads = vec![empty_repo("org/order-service", Some("order-service"))];
        // order-service is the PRODUCER here, notification-service the consumer:
        // this verdict belongs on notification-service's blob, not order-service's.
        let e = edge(
            "order-service",
            "http|GET|/orders/:id",
            "notification-service",
            "http|GET|/orders/:id",
            None,
            None,
        );
        let dirs = directions(&[incompatible_outcome(
            &e,
            ManifestTypeKind::Response,
            "Order[] vs Order",
        )]);
        attach_compat_verdicts(&mut payloads, &[e], &dirs);
        assert!(payloads[0].compat_verdicts.is_none());
    }

    /// When two call sites hit the same producer/consumer canonical pair and
    /// disagree, the incompatible verdict wins on that DIRECTION (a real risk
    /// is never masked), and the other direction is untouched by it.
    #[test]
    fn attach_compat_verdicts_dedup_incompatible_wins() {
        let mut payloads = vec![empty_repo("org/consumer", Some("consumer"))];
        let agrees = edge_at("producer", "http|GET|/x", "consumer", "http|GET|/x", "a.ts");
        let breaks = edge_at("producer", "http|GET|/x", "consumer", "http|GET|/x", "b.ts");
        let dirs = directions(&[
            compatible_outcome(&agrees, ManifestTypeKind::Request),
            compatible_outcome(&agrees, ManifestTypeKind::Response),
            incompatible_outcome(&breaks, ManifestTypeKind::Request, "mismatch"),
            compatible_outcome(&breaks, ManifestTypeKind::Response),
        ]);
        attach_compat_verdicts(&mut payloads, &[agrees, breaks], &dirs);
        let verdicts = payloads[0].compat_verdicts.clone().unwrap();
        assert_eq!(verdicts.len(), 1);
        let request = verdicts[0].request.as_ref().unwrap();
        assert_eq!(request.verdict, crate::operation::TypeVerdict::Incompatible);
        assert_eq!(request.reason.as_deref(), Some("mismatch"));
        assert_eq!(
            verdicts[0].response.as_ref().unwrap().verdict,
            crate::operation::TypeVerdict::Compatible,
            "the request-side break does not smear onto the response half"
        );
    }

    /// Two EDGES landing on one canonical pair union their notes too
    /// (carrick#1341), which is a different code path from two outcomes on one
    /// edge: this one runs through [`merge_direction`], where worst-wins
    /// REPLACES the whole stored struct. The losing edge's observation has to
    /// survive that replacement, because its comparison happened as much as
    /// the winner's did.
    #[test]
    fn merging_two_edges_unions_their_notes() {
        let winner_note = "'b' is always sent by the producer and optional on the consumer.";
        let loser_note = "'a' is always sent by the producer and optional on the consumer.";
        let mut payloads = vec![empty_repo("org/consumer", Some("consumer"))];
        let agrees = edge_at("producer", "http|GET|/x", "consumer", "http|GET|/x", "a.ts");
        let breaks = edge_at("producer", "http|GET|/x", "consumer", "http|GET|/x", "b.ts");
        let dirs = directions(&[
            // The COMPATIBLE edge, which worst-wins discards, is the one whose
            // note must not be discarded with it.
            crate::analyzer::PairCheckOutcome {
                notes: vec![loser_note.to_string()],
                ..compatible_outcome(&agrees, ManifestTypeKind::Request)
            },
            crate::analyzer::PairCheckOutcome {
                notes: vec![winner_note.to_string()],
                ..incompatible_outcome(&breaks, ManifestTypeKind::Request, "mismatch")
            },
        ]);
        attach_compat_verdicts(&mut payloads, &[agrees, breaks], &dirs);

        let verdicts = payloads[0].compat_verdicts.clone().unwrap();
        assert_eq!(verdicts.len(), 1);
        let request = verdicts[0].request.as_ref().unwrap();
        assert_eq!(
            request.verdict,
            crate::operation::TypeVerdict::Incompatible,
            "worst-wins still decides the verdict across edges"
        );
        assert_eq!(
            request.notes,
            vec![loser_note.to_string(), winner_note.to_string()],
            "the discarded edge's observation survives the replacement, sorted"
        );
    }

    /// carrick#811: a direction the check reached and could not verify is
    /// PERSISTED, as the third state — not dropped into the same silence as a
    /// pair nobody checked.
    #[test]
    fn an_unverifiable_direction_is_persisted_as_the_third_state() {
        let mut payloads = vec![empty_repo("org/consumer", Some("consumer"))];
        let e = edge(
            "producer",
            "http|GET|/orders/:id",
            "consumer",
            "http|GET|/orders/:id",
            None,
            None,
        );
        // The judge's own flag and sentence, joined to the same pair.
        let dirs = directions(&[unverifiable_outcome(
            &e,
            ManifestTypeKind::Response,
            "the producer type carries 'any' at 'tenant'",
        )]);
        attach_compat_verdicts(&mut payloads, &[e], &dirs);

        let verdicts = payloads[0].compat_verdicts.clone().unwrap();
        assert_eq!(verdicts.len(), 1, "the reached pair is stored");
        let response = verdicts[0].response.as_ref().unwrap();
        assert_eq!(
            response.verdict,
            crate::operation::TypeVerdict::Unverifiable
        );
        assert_eq!(response.reason, None);
        assert!(!response.resolved);
        assert_eq!(
            response.unresolved_reason.as_deref(),
            Some("the producer type carries 'any' at 'tenant'")
        );
        assert!(
            verdicts[0].request.is_none(),
            "the request half was never reached and claims nothing"
        );
    }

    /// The wire, read as the cloud reads it: each direction's `verdict`
    /// serializes to the exact three strings the mcp-server types declare, and
    /// a direction that compared nothing carries no diagnostic to mistake for
    /// one.
    #[test]
    fn each_direction_rides_the_wire_as_the_three_declared_strings() {
        let mut payloads = vec![empty_repo("org/consumer", Some("consumer"))];
        let a = edge(
            "producer",
            "http|GET|/a",
            "consumer",
            "http|GET|/a",
            None,
            None,
        );
        let b = edge(
            "producer",
            "http|GET|/b",
            "consumer",
            "http|GET|/b",
            None,
            None,
        );
        let c = edge(
            "producer",
            "http|GET|/c",
            "consumer",
            "http|GET|/c",
            None,
            None,
        );
        let dirs = directions(&[
            compatible_outcome(&a, ManifestTypeKind::Request),
            incompatible_outcome(&b, ManifestTypeKind::Request, "A vs B"),
            unverifiable_outcome(&c, ManifestTypeKind::Request, "a side carries `any`"),
        ]);
        attach_compat_verdicts(&mut payloads, &[a, b, c], &dirs);

        let raw: serde_json::Value =
            serde_json::from_str(&serde_json::to_string(&payloads[0]).unwrap()).unwrap();
        let row = |key: &str| -> serde_json::Value {
            raw["compat_verdicts"]
                .as_array()
                .unwrap()
                .iter()
                .find(|v| v["producer_key"] == key)
                .unwrap()
                .clone()
        };
        assert_eq!(row("http|GET|/a")["request"]["verdict"], "compatible");
        assert_eq!(row("http|GET|/b")["request"]["verdict"], "incompatible");
        assert_eq!(row("http|GET|/b")["request"]["reason"], "A vs B");

        let unverifiable = row("http|GET|/c");
        assert_eq!(unverifiable["request"]["verdict"], "unverifiable");
        assert_eq!(unverifiable["request"]["resolved"], false);
        assert!(
            unverifiable["request"].get("reason").is_none(),
            "a direction that compared nothing has no mismatch to state: {unverifiable}"
        );
        assert!(
            unverifiable.get("response").is_none(),
            "and the unreached half is absent from the wire: {unverifiable}"
        );
    }

    /// An edge no pair outcome reached carries no direction, and absence from
    /// `compat_verdicts` therefore means exactly one thing: not compared.
    #[test]
    fn an_unreached_edge_is_still_absent() {
        let mut payloads = vec![empty_repo("org/consumer", Some("consumer"))];
        let matches = vec![edge(
            "producer",
            "http|GET|/x",
            "consumer",
            "http|GET|/x",
            None,
            None,
        )];
        attach_compat_verdicts(&mut payloads, &matches, &Default::default());
        assert!(payloads[0].compat_verdicts.is_none());
    }

    /// Worst-wins across call sites spans all three states, per direction: a
    /// direction that compared nothing is never upgraded by a sibling call site
    /// that agreed.
    #[test]
    fn attach_compat_verdicts_dedup_unverifiable_beats_compatible() {
        let mut payloads = vec![empty_repo("org/consumer", Some("consumer"))];
        let agrees = edge_at("producer", "http|GET|/x", "consumer", "http|GET|/x", "a.ts");
        let blind = edge_at("producer", "http|GET|/x", "consumer", "http|GET|/x", "b.ts");
        let dirs = directions(&[
            compatible_outcome(&agrees, ManifestTypeKind::Request),
            unverifiable_outcome(&blind, ManifestTypeKind::Request, "a side carries `any`"),
        ]);
        attach_compat_verdicts(&mut payloads, &[agrees, blind], &dirs);
        let verdicts = payloads[0].compat_verdicts.clone().unwrap();
        assert_eq!(verdicts.len(), 1);
        assert_eq!(
            verdicts[0].request.as_ref().unwrap().verdict,
            crate::operation::TypeVerdict::Unverifiable
        );
    }

    /// ...and an incompatible verdict still wins over an unverifiable one,
    /// whichever order the call sites arrive in.
    #[test]
    fn attach_compat_verdicts_dedup_incompatible_beats_unverifiable() {
        let mut payloads = vec![empty_repo("org/consumer", Some("consumer"))];
        let blind = edge_at("producer", "http|GET|/x", "consumer", "http|GET|/x", "a.ts");
        let breaks = edge_at("producer", "http|GET|/x", "consumer", "http|GET|/x", "b.ts");
        let dirs = directions(&[
            unverifiable_outcome(&blind, ManifestTypeKind::Request, "a side carries `any`"),
            incompatible_outcome(&breaks, ManifestTypeKind::Request, "mismatch"),
        ]);
        attach_compat_verdicts(&mut payloads, &[blind, breaks], &dirs);
        let verdicts = payloads[0].compat_verdicts.clone().unwrap();
        assert_eq!(verdicts.len(), 1);
        let request = verdicts[0].request.as_ref().unwrap();
        assert_eq!(request.verdict, crate::operation::TypeVerdict::Incompatible);
        assert_eq!(request.reason.as_deref(), Some("mismatch"));
    }

    /// A `compatible` outcome that compared over an `any` (carrick#839).
    fn compatible_but_unresolved_outcome(
        e: &CrossRepoMatch,
        type_kind: ManifestTypeKind,
        reason: &str,
    ) -> crate::analyzer::PairCheckOutcome {
        outcome(
            e,
            type_kind,
            crate::services::type_sidecar::VerdictBucket::Compatible,
            None,
            false,
            Some(reason),
        )
    }

    fn compatible_direction(producer_wider: bool) -> DirectionVerdict {
        DirectionVerdict {
            verdict: crate::operation::TypeVerdict::Compatible,
            reason: None,
            resolved: true,
            unresolved_reason: None,
            notes: Vec::new(),
            producer_wider,
            model: None,
        }
    }

    /// carrick#1516, the wire: the class rides beside a `compatible` verdict,
    /// and a row without it serializes exactly as the pre-#1516 scanner wrote
    /// it, byte for byte.
    #[test]
    fn producer_wider_rides_beside_a_compatible_verdict() {
        let flagged = serde_json::to_string(&compatible_direction(true)).unwrap();
        assert_eq!(
            flagged,
            r#"{"verdict":"compatible","resolved":true,"producer_wider":true}"#
        );
        let plain = serde_json::to_string(&compatible_direction(false)).unwrap();
        assert_eq!(plain, r#"{"verdict":"compatible","resolved":true}"#);
    }

    /// carrick#1516, the old blob: a direction written before the field
    /// existed reads as not flagged.
    #[test]
    fn a_direction_from_before_producer_wider_reads_unflagged() {
        let old: DirectionVerdict =
            serde_json::from_str(r#"{"verdict":"compatible","resolved":true}"#).unwrap();
        assert!(!old.producer_wider);
        assert_eq!(old, compatible_direction(false));
    }

    /// carrick#1516, the other way round: a blob carrying a field this reader
    /// does not know still parses. That is what lets a scanner released
    /// before `producer_wider` read a peer's blob that carries it, and what
    /// lets the NEXT field ship without waiting on every reader: nothing on
    /// the blob's path may deny an unknown field.
    #[test]
    fn a_blob_carrying_fields_this_reader_does_not_know_still_parses() {
        let mut repo = empty_repo("org/consumer", Some("consumer"));
        repo.compat_verdicts = Some(vec![CompatVerdict {
            producer_repo: "producer".to_string(),
            producer_key: "http|GET|/x".to_string(),
            consumer_repo: "consumer".to_string(),
            consumer_key: "http|GET|/x".to_string(),
            request: None,
            response: Some(compatible_direction(false)),
            sites: vec![CompatVerdictSite {
                consumer_location: "src/a.ts:1".to_string(),
                request: None,
                response: Some(compatible_direction(false)),
                edge_source: None,
            }],
            scanner_version: "0.3.93".to_string(),
        }]);
        let mut blob = serde_json::to_value(&repo).unwrap();
        blob["a_field_from_a_later_release"] = serde_json::json!(1);
        let row = &mut blob["compat_verdicts"][0];
        row["a_field_from_a_later_release"] = serde_json::json!(true);
        row["response"]["a_field_from_a_later_release"] = serde_json::json!("x");
        row["sites"][0]["response"]["a_field_from_a_later_release"] = serde_json::json!([]);
        let back: CloudRepoData = serde_json::from_value(blob).expect("unknown fields are ignored");
        assert_eq!(
            back.compat_verdicts.unwrap()[0].response,
            Some(compatible_direction(false))
        );
    }

    /// carrick#1740: an unknown VALUE is not an unknown field. A sibling's
    /// blob carrying a `resolution_source` this build has no variant for does
    /// not read, and when a later release wrote it the error names the
    /// sibling, both releases and the upgrade, from either entry point.
    #[test]
    fn a_sibling_blob_from_a_later_release_names_the_sibling_and_the_upgrade() {
        let known = sibling_blob_with_source(Some("99.0.0"), "whole_url_env");
        assert!(read_peer_blob_value(known.clone()).is_ok());
        assert!(read_peer_blob(&known.to_string()).is_ok());

        let later = sibling_blob_with_source(Some("99.0.0"), "a_source_from_a_later_release");
        let from_value = read_peer_blob_value(later.clone()).unwrap_err();
        let from_text = read_peer_blob(&later.to_string()).unwrap_err();
        for error in [&from_value, &from_text] {
            let message = error.to_string();
            assert!(
                message.starts_with(
                    "The index of service `ledger` of `org/ledger` was written by carrick 99.0.0, \
                     which is newer than this carrick"
                ),
                "{message}"
            );
            assert!(
                message.contains(&format!("({})", env!("CARGO_PKG_VERSION"))),
                "{message}"
            );
            assert!(
                message.contains("Upgrade carrick to 99.0.0 or later"),
                "{message}"
            );
            assert!(
                message.contains("unknown variant `a_source_from_a_later_release`"),
                "{message}"
            );
            // The first clause only: not the list of every value this build knows.
            assert!(!message.contains("expected one of"), "{message}");
            // The sentence a reader that never echoes the server prints.
            let upgrade = error
                .upgrade_sentence()
                .expect("a later release says upgrade");
            assert!(message.starts_with(&upgrade), "{message}");
            assert!(!upgrade.contains("a_source_from_a_later_release"));
        }
        // The text entry point keeps where in the blob the value sits.
        assert!(from_text.to_string().contains(" at line 1 column "));
    }

    /// carrick#3989 S0: a reason word a later release added does not stop
    /// the read. Every place a reason word sits on the blob keeps the raw
    /// word, and writes it back as it read it; a known word reads as today.
    #[test]
    fn a_sibling_blob_with_a_reason_word_from_a_later_release_reads_and_keeps_the_word() {
        const LATER: &str = "a_word_from_a_later_release";
        let mut blob = serde_json::to_value(empty_repo("org/ledger", Some("ledger"))).unwrap();
        let known = serde_json::json!({
            "file": "src/known.ts", "line": 3, "span_start": 10, "span_end": 20,
            "reason": "value_callee", "slot": "callee", "depth": 0,
        });
        let later = serde_json::json!({
            "file": "src/later.ts", "line": 7, "span_start": 30, "span_end": 40,
            "reason": LATER, "also": ["recursion", "another_word_from_a_later_release"],
            "slot": "path", "depth": 1,
        });
        blob["unread_sites"] = serde_json::json!([known, later]);
        blob["unread_sites_total"] = serde_json::json!(2);
        blob["unread_sites_by_reason"] = serde_json::json!({ "value_callee": 1, LATER: 1 });
        blob["possible_calls"] = serde_json::json!([{
            "file_path": "src/later.ts", "line_number": 7, "span_start": 30, "span_end": 40,
            "kind": null, "role": null, "labelled_end": null,
            "unread": { "slot": "path", "reason": LATER }, "trace_depth": 1,
        }]);
        blob["unfollowed_member_calls"] = serde_json::json!([{
            "file": "src/later.ts", "line": 9, "caller": "src/later.ts::send",
            "member": "send", "receiver": "bus", "reason": LATER,
        }]);

        let from_text = read_peer_blob(&blob.to_string()).expect("an unknown reason word reads");
        let from_value = read_peer_blob_value(blob.clone()).expect("an unknown reason word reads");
        for back in [from_text, from_value] {
            let written = serde_json::to_value(&back).unwrap();
            for key in [
                "unread_sites",
                "unread_sites_total",
                "unread_sites_by_reason",
                "possible_calls",
                "unfollowed_member_calls",
            ] {
                assert_eq!(written[key], blob[key], "`{key}` is written back as read");
            }
            assert_eq!(back.unread_sites.as_ref().unwrap().len(), 2);
            assert_eq!(
                back.unread_sites.unwrap()[0].reason,
                crate::request_summary::Stop::ValueCallee,
                "a known word reads as today"
            );
        }
    }

    /// carrick#1740: a blob from this release or an earlier one that does not
    /// read is a defect, not a version skew, so it is named with its release
    /// and the error, and says nothing about upgrading.
    #[test]
    fn a_sibling_blob_from_this_or_an_earlier_release_is_named_without_an_upgrade() {
        for version in [env!("CARGO_PKG_VERSION"), "0.0.1", "not-a-version"] {
            let error = read_peer_blob_value(sibling_blob_with_source(
                Some(version),
                "a_source_from_a_later_release",
            ))
            .unwrap_err();
            assert!(error.upgrade_sentence().is_none(), "{version}");
            assert_eq!(
                error.to_string(),
                format!(
                    "The index of service `ledger` of `org/ledger`, written by carrick {version}, \
                     could not be read: unknown variant `a_source_from_a_later_release`"
                )
            );
        }
        let unstamped = read_peer_blob_value(sibling_blob_with_source(
            None,
            "a_source_from_a_later_release",
        ))
        .unwrap_err();
        assert!(unstamped.upgrade_sentence().is_none());
        assert_eq!(
            unstamped.to_string(),
            "The index of service `ledger` of `org/ledger` could not be read: \
             unknown variant `a_source_from_a_later_release`"
        );
    }

    /// carrick#1516: folding call sites keeps the class when a sibling site
    /// agreed outright, and drops it when a sibling decides the direction
    /// another way, in either arrival order.
    #[test]
    fn the_site_fold_keeps_producer_wider_only_on_a_compatible_direction() {
        let broken = DirectionVerdict {
            verdict: crate::operation::TypeVerdict::Incompatible,
            reason: Some("Type 'A' is not assignable to type 'B'".to_string()),
            resolved: true,
            unresolved_reason: None,
            notes: Vec::new(),
            producer_wider: false,
            model: None,
        };
        for (first, second, wider) in [
            (
                compatible_direction(true),
                compatible_direction(false),
                true,
            ),
            (
                compatible_direction(false),
                compatible_direction(true),
                true,
            ),
            (compatible_direction(true), broken.clone(), false),
            (broken.clone(), compatible_direction(true), false),
        ] {
            let mut stored = Some(first);
            merge_direction(&mut stored, &Some(second));
            assert_eq!(stored.unwrap().producer_wider, wider);
        }
    }

    /// The pair-level fold, recomputed from the sites a row lists.
    fn fold_of_sites(
        sites: &[CompatVerdictSite],
    ) -> (Option<DirectionVerdict>, Option<DirectionVerdict>) {
        let mut request = None;
        let mut response = None;
        for site in sites {
            merge_direction(&mut request, &site.request);
            merge_direction(&mut response, &site.response);
        }
        (request, response)
    }

    /// carrick#839: two call sites on one pair and one direction, both
    /// `compatible`, one that compared two known types and one that compared
    /// over an `any`. The stored direction is the unresolved one WHICHEVER
    /// order they arrive in — before the resolution tie-break the fold ranked
    /// on the verdict alone, so the row kept whichever came first and could
    /// say the check compared two known types while a sibling call site on the
    /// same contract compared nothing.
    #[test]
    fn a_resolved_site_never_masks_an_unresolved_sibling() {
        for reversed in [false, true] {
            let mut payloads = vec![empty_repo("org/consumer", Some("consumer"))];
            let known = edge_at("producer", "http|GET|/x", "consumer", "http|GET|/x", "a.ts");
            let blind = edge_at("producer", "http|GET|/x", "consumer", "http|GET|/x", "b.ts");
            let dirs = directions(&[
                compatible_outcome(&known, ManifestTypeKind::Response),
                compatible_but_unresolved_outcome(
                    &blind,
                    ManifestTypeKind::Response,
                    "consumer side carries `any` at `data`",
                ),
            ]);
            let mut edges = vec![known, blind];
            if reversed {
                edges.reverse();
            }
            attach_compat_verdicts(&mut payloads, &edges, &dirs);

            let verdicts = payloads[0].compat_verdicts.clone().unwrap();
            assert_eq!(verdicts.len(), 1);
            let response = verdicts[0].response.as_ref().unwrap();
            assert_eq!(
                response.verdict,
                crate::operation::TypeVerdict::Compatible,
                "the verdict axis is untouched: both sites answered compatible"
            );
            assert!(
                !response.resolved,
                "arrival order {reversed}: an unresolved sibling degrades the \
                 stored direction instead of being dropped"
            );
            assert_eq!(
                response.unresolved_reason.as_deref(),
                Some("consumer side carries `any` at `data`"),
                "the unresolution travels with the verdict it qualifies"
            );
        }
    }

    /// carrick#1385: the row lists every call site it folded, each with its own
    /// answer, so a reader listing an operation's consumers can say what the
    /// check found AT a site. The sites here disagree, which is the whole
    /// reported shape: one operation-level `incompatible` was quoted against
    /// four call sites, one of which agreed with the producer.
    #[test]
    fn a_verdict_row_lists_each_call_sites_own_answer() {
        let mut payloads = vec![empty_repo("org/consumer", Some("consumer"))];
        let agrees = edge_at(
            "producer",
            "http|GET|/x",
            "consumer",
            "http|GET|/x",
            "src/lib/client.ts:124",
        );
        let breaks = edge_at(
            "producer",
            "http|GET|/x",
            "consumer",
            "http|GET|/x",
            "src/hooks/use-thing.ts:17:9",
        );
        let dirs = directions(&[
            compatible_outcome(&agrees, ManifestTypeKind::Response),
            incompatible_outcome(&breaks, ManifestTypeKind::Response, "not assignable"),
        ]);
        attach_compat_verdicts(&mut payloads, &[agrees, breaks], &dirs);

        let verdicts = payloads[0].compat_verdicts.clone().unwrap();
        assert_eq!(verdicts.len(), 1, "still one row per canonical pair");
        let sites = &verdicts[0].sites;
        assert_eq!(sites.len(), 2, "both call sites are listed");

        // Sorted by location, and the column suffix the edge carried is gone:
        // a site's identity is the `(file, line)` the check keyed on, which is
        // what the consumer row's own `file_location` reduces to.
        assert_eq!(sites[0].consumer_location, "src/hooks/use-thing.ts:17");
        assert_eq!(sites[1].consumer_location, "src/lib/client.ts:124");

        let broken = sites[0].response.as_ref().expect("the site that broke");
        assert_eq!(broken.verdict, crate::operation::TypeVerdict::Incompatible);
        assert_eq!(broken.reason.as_deref(), Some("not assignable"));

        let fine = sites[1].response.as_ref().expect("the site that agreed");
        assert_eq!(
            fine.verdict,
            crate::operation::TypeVerdict::Compatible,
            "the site that agreed keeps its own answer instead of inheriting \
             the worst site's"
        );
        assert!(fine.reason.is_none());
    }

    /// Plan B1 (cloud#1421): each stored site carries the scanner's
    /// `edge_source` fold, it survives the blob round trip, a site whose
    /// source is unstated writes no key, and a site from a blob written
    /// before the field reads as unstated.
    #[test]
    fn a_stored_site_carries_its_edge_source() {
        use crate::findings::EdgeSource;
        let mut payloads = vec![empty_repo("org/consumer", Some("consumer"))];
        let stated = edge_at(
            "producer",
            "http|POST|/x",
            "consumer",
            "http|POST|/x",
            "src/a.ts:3",
        );
        let unstated = edge_at(
            "producer",
            "http|POST|/x",
            "consumer",
            "http|POST|/x",
            "src/b.ts:9",
        );
        let dirs = directions(&[
            incompatible_outcome(&stated, ManifestTypeKind::Request, "request mismatch"),
            compatible_outcome(&unstated, ManifestTypeKind::Request),
        ])
        .with_edge_source(&stated, Some(EdgeSource::Fact))
        .with_edge_source(&unstated, None);
        attach_compat_verdicts(&mut payloads, &[stated, unstated], &dirs);

        let raw = serde_json::to_value(&payloads[0]).unwrap();
        let sites = raw["compat_verdicts"][0]["sites"].as_array().unwrap();
        assert_eq!(sites[0]["consumer_location"], "src/a.ts:3");
        assert_eq!(sites[0]["edge_source"], "fact");
        assert!(
            !sites[1].as_object().unwrap().contains_key("edge_source"),
            "an unstated source writes no key: {}",
            sites[1]
        );

        let back: CloudRepoData = serde_json::from_value(raw).unwrap();
        let row = &back.compat_verdicts.unwrap()[0];
        assert_eq!(row.sites[0].edge_source, Some(EdgeSource::Fact));
        assert_eq!(row.sites[1].edge_source, None);

        let old: CompatVerdictSite = serde_json::from_str(
            r#"{"consumer_location":"src/a.ts:3","request":{"verdict":"compatible","resolved":true}}"#,
        )
        .unwrap();
        assert_eq!(old.edge_source, None);
    }

    /// THE PIN: the pair-level directions are the worst-wins fold of the sites
    /// the row lists. A reader that ignores `sites` reads exactly what it read
    /// before the field existed, and a reader that reads them can recover how
    /// the fold got its answer. Asserted over sites that disagree on BOTH
    /// directions in opposite senses, so neither half can pass by accident.
    #[test]
    fn the_pair_row_is_the_fold_of_its_sites() {
        let mut payloads = vec![empty_repo("org/consumer", Some("consumer"))];
        let first = edge_at(
            "producer",
            "http|POST|/x",
            "consumer",
            "http|POST|/x",
            "src/a.ts:3",
        );
        let second = edge_at(
            "producer",
            "http|POST|/x",
            "consumer",
            "http|POST|/x",
            "src/b.ts:9",
        );
        let dirs = directions(&[
            incompatible_outcome(&first, ManifestTypeKind::Request, "request mismatch"),
            compatible_outcome(&first, ManifestTypeKind::Response),
            compatible_outcome(&second, ManifestTypeKind::Request),
            unverifiable_outcome(
                &second,
                ManifestTypeKind::Response,
                "producer side carries `any`",
            ),
        ]);
        attach_compat_verdicts(&mut payloads, &[first, second], &dirs);

        let row = payloads[0].compat_verdicts.clone().unwrap().remove(0);
        assert_eq!(row.sites.len(), 2);
        let (request, response) = fold_of_sites(&row.sites);
        assert_eq!(
            row.request, request,
            "the stored request direction is the fold of the sites' request halves"
        );
        assert_eq!(
            row.response, response,
            "the stored response direction is the fold of the sites' response halves"
        );
        // Stated outright as well, so the pin cannot pass by both sides being
        // empty or by both being computed the same wrong way.
        assert_eq!(
            row.request.as_ref().unwrap().verdict,
            crate::operation::TypeVerdict::Incompatible
        );
        assert_eq!(
            row.response.as_ref().unwrap().verdict,
            crate::operation::TypeVerdict::Unverifiable
        );
    }

    /// carrick#1945: a call to a route of its own service is checked like any
    /// other pair, and its verdict is stored like any other: one row whose
    /// `producer_repo` equals its `consumer_repo`, with its sites, and no
    /// field that marks it. The pair row is still the fold of its sites.
    #[test]
    fn a_service_paired_with_itself_stores_one_row_with_equal_ids_and_its_sites() {
        let mut payloads = vec![empty_repo("org/app", Some("app"))];
        let first = edge_at(
            "app",
            "http|POST|/api/items",
            "app",
            "http|POST|/api/items",
            "components/form.tsx:9",
        );
        let second = edge_at(
            "app",
            "http|POST|/api/items",
            "app",
            "http|POST|/api/items",
            "lib/items-api.ts:20",
        );
        let dirs = directions(&[
            incompatible_outcome(&first, ManifestTypeKind::Request, "request mismatch"),
            compatible_outcome(&first, ManifestTypeKind::Response),
            compatible_outcome(&second, ManifestTypeKind::Request),
            unverifiable_outcome(
                &second,
                ManifestTypeKind::Response,
                "consumer side carries `any`",
            ),
        ]);
        attach_compat_verdicts(&mut payloads, &[first, second], &dirs);

        let rows = payloads[0].compat_verdicts.clone().unwrap();
        assert_eq!(rows.len(), 1, "two sites of one pair are one row");
        let row = &rows[0];
        assert_eq!(
            (row.producer_repo.as_str(), row.consumer_repo.as_str()),
            ("app", "app")
        );
        assert_eq!(
            row.sites
                .iter()
                .map(|site| site.consumer_location.as_str())
                .collect::<Vec<_>>(),
            vec!["components/form.tsx:9", "lib/items-api.ts:20"]
        );
        let (request, response) = fold_of_sites(&row.sites);
        assert_eq!(row.request, request);
        assert_eq!(row.response, response);
        assert_eq!(
            row.request.as_ref().unwrap().verdict,
            crate::operation::TypeVerdict::Incompatible
        );
        assert_eq!(
            row.response.as_ref().unwrap().verdict,
            crate::operation::TypeVerdict::Unverifiable
        );
        let written = serde_json::to_value(row).unwrap();
        let mut keys: Vec<&str> = written
            .as_object()
            .unwrap()
            .keys()
            .map(String::as_str)
            .collect();
        keys.sort_unstable();
        assert_eq!(
            keys,
            vec![
                "consumer_key",
                "consumer_repo",
                "producer_key",
                "producer_repo",
                "request",
                "response",
                "scanner_version",
                "sites"
            ],
            "no field marks a same-service row"
        );
    }

    /// The wire spelling, and the two things a blob written before the field
    /// existed must still do (carrick#1385).
    #[test]
    fn sites_ride_the_wire_and_an_older_row_reads_without_them() {
        let mut payloads = vec![empty_repo("org/consumer", Some("consumer"))];
        let e = edge_at(
            "producer",
            "http|GET|/x",
            "consumer",
            "http|GET|/x",
            "src/a.ts:3",
        );
        let dirs = directions(&[compatible_outcome(&e, ManifestTypeKind::Response)]);
        attach_compat_verdicts(&mut payloads, &[e], &dirs);

        let json = serde_json::to_value(&payloads[0].compat_verdicts).unwrap();
        assert_eq!(
            json[0]["sites"],
            serde_json::json!([{
                "consumer_location": "src/a.ts:3",
                "response": { "verdict": "compatible", "resolved": true },
            }]),
            "the site list reaches the blob under `sites`, with the site's own \
             directions spelled exactly as the pair-level ones are"
        );

        // A row the field never touched: absent from the wire, not `null`, so
        // a row with nothing to list is byte-identical to a pre-#1385 one.
        let empty = CompatVerdict {
            producer_repo: "p".to_string(),
            producer_key: "http|GET|/x".to_string(),
            consumer_repo: "c".to_string(),
            consumer_key: "http|GET|/x".to_string(),
            request: None,
            response: None,
            sites: Vec::new(),
            scanner_version: "0.0.0-test".to_string(),
        };
        let text = serde_json::to_string(&empty).unwrap();
        assert!(
            !text.contains("sites"),
            "an empty site list must be omitted, not serialized as []"
        );

        // And a stored row written before the field existed still reads, with
        // the pair-level directions it has always carried.
        let older: CompatVerdict = serde_json::from_str(
            r#"{"producer_repo":"p","producer_key":"http|GET|/x","consumer_repo":"c",
                "consumer_key":"http|GET|/x",
                "response":{"verdict":"compatible","resolved":true},
                "scanner_version":"0.3.48"}"#,
        )
        .expect("a blob written before `sites` existed still deserializes");
        assert!(older.sites.is_empty());
        assert_eq!(
            older.response.as_ref().unwrap().verdict,
            crate::operation::TypeVerdict::Compatible
        );
    }

    /// carrick-cloud#3422 S4: the index row keeps the declaring line.
    #[test]
    fn mount_graph_projection_carries_declared_at() {
        use crate::mount_graph::ResolvedEndpoint;

        let mut graph = MountGraph::new();
        graph.endpoints.push(ResolvedEndpoint {
            declared_at: Some("carrick.json:12".to_string()),
            method: "POST".to_string(),
            path: "/rpc".to_string(),
            full_path: "/rpc".to_string(),
            owner: "rpc".to_string(),
            file_location: "src/a.ts:3".to_string(),
            evidence: carrick_match::MatchEvidence::RouteDefinition,
            ..Default::default()
        });
        let (endpoints, _calls) = mount_graph_to_api_details(&graph);
        assert_eq!(endpoints[0].declared_at.as_deref(), Some("carrick.json:12"));
        let json = serde_json::to_value(&endpoints[0]).unwrap();
        assert_eq!(json["declared_at"], "carrick.json:12");
    }

    /// carrick#4253 step 1: a blob without `imported_handlers` reads, so a later
    /// release can stop writing the field once the reader floor passes this one.
    #[test]
    fn a_blob_without_imported_handlers_reads() {
        let mut blob = serde_json::to_value(empty_repo("orders-service", None)).unwrap();
        assert!(
            blob.as_object_mut()
                .unwrap()
                .remove("imported_handlers")
                .is_some()
        );
        let read: CloudRepoData = serde_json::from_value(blob).unwrap();
        assert!(read.imported_handlers.is_empty());
    }
}
