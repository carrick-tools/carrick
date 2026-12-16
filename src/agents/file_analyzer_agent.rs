//! File-centric analyzer agent for high-speed static analysis using Gemini 3.0 Flash.
//!
//! NOTE: This module is part of a refactoring effort. The public API will be integrated
//! with the orchestrator in subsequent commits.
#![allow(dead_code)]
//!
//! This agent implements a "one-shot" analysis approach where an entire file is sent
//! to the LLM along with framework-specific patterns. The LLM returns structured
//! findings that can be directly deserialized into graph structures.
//!
//! Key features:
//! - Framework agnostic: All detection logic derives from injected patterns
//! - Alias resolution: Import sources are tracked for cross-file linking
//! - Flat schema: Avoids recursion errors and ensures deterministic parsing

use crate::agents::source_parts::ShownLines;
use crate::{
    agent_service::{AgentService, GuidanceRef},
    agents::{framework_guidance_agent::FrameworkGuidance, schemas::AgentSchemas},
    visitor::{ImportedSymbol, SymbolKind},
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use tracing::{debug, trace, warn};

/// Result of analyzing a single mount relationship
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MountResult {
    pub line_number: i32,
    pub parent_node: String,
    pub child_node: String,
    pub mount_path: String,
    pub import_source: Option<String>,
    pub pattern_matched: String,
}

/// How an endpoint handler emits its response payload. Classified by the
/// analyze-file model (the cloud prompt teaches the semantics; this enum and
/// the response schema define the wire values). Drives which inference kind
/// `collect_type_requests` asks the sidecar for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum EmissionStyle {
    /// The payload is the argument of a send call — `res.json(users)`,
    /// `reply.send(users)`, and also `return c.json(users)` /
    /// `return NextResponse.json(users)` (the payload is the argument,
    /// never the framework Response wrapper).
    ImperativeSend,
    /// The handler's return value IS the payload (Fastify return-style,
    /// `return users`). The response contract is the handler's return type.
    ReturnValue,
    /// No recoverable payload expression: zero-arg sends (`res.json()`),
    /// streams/buffers handed to send calls, or payloads written by helpers
    /// invisible at the call site (`renderUsers(res)`).
    NoPayload,
}

impl EmissionStyle {
    /// Parse a model-emitted style string leniently: case-insensitive, with
    /// `_`/space separators tolerated. Returns `None` for anything off-enum —
    /// one junk value must not fail deserialization of the whole file (every
    /// other endpoint field is similarly absorbed rather than rejected).
    fn parse_lenient(value: &str) -> Option<Self> {
        let normalized = value.trim().to_ascii_lowercase().replace(['_', ' '], "-");
        match normalized.as_str() {
            "imperative-send" => Some(EmissionStyle::ImperativeSend),
            "return-value" => Some(EmissionStyle::ReturnValue),
            "no-payload" => Some(EmissionStyle::NoPayload),
            _ => None,
        }
    }
}

fn deserialize_emission_style<'de, D>(deserializer: D) -> Result<Option<EmissionStyle>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    // Deserialize as a raw JSON value, not Option<String>: a non-string value
    // (number, bool, object) from the model must degrade to None like any
    // other junk, not fail the whole file's parse.
    let raw: Option<serde_json::Value> = Option::deserialize(deserializer)?;
    Ok(raw
        .as_ref()
        .and_then(serde_json::Value::as_str)
        .and_then(EmissionStyle::parse_lenient))
}

fn deserialize_call_kind<'de, D>(
    deserializer: D,
) -> Result<Option<crate::operation::CallKind>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    // Absorb off-enum / non-string call_kind values to None instead of failing
    // the whole file's parse (mirrors emission_style; supports fail-closed).
    let raw: Option<serde_json::Value> = Option::deserialize(deserializer)?;
    Ok(raw
        .as_ref()
        .and_then(serde_json::Value::as_str)
        .and_then(crate::operation::CallKind::parse_lenient))
}

/// Absorb an off-shape `dispatch` object to `None` instead of failing the
/// whole file's parse (mirrors `call_kind` and `emission_style`).
///
/// A dispatch is three strings and it is worth nothing without all three: a
/// case with no value names no operation, and a case with no field names
/// nothing to compare it against. Junk is silence, never a partial fact.
fn deserialize_dispatch<'de, D>(
    deserializer: D,
) -> Result<Option<crate::dispatch::Dispatch>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let raw: Option<serde_json::Value> = Option::deserialize(deserializer)?;
    Ok(raw.and_then(|value| parse_dispatch(&value)))
}

/// One dispatch object, or `None` when it is not three usable strings.
fn parse_dispatch(value: &serde_json::Value) -> Option<crate::dispatch::Dispatch> {
    let location = match value.get("location")?.as_str()?.trim() {
        "body" => crate::dispatch::DispatchLocation::Body,
        "header" => crate::dispatch::DispatchLocation::Header,
        _ => return None,
    };
    let field = value.get("field")?.as_str()?.trim().to_string();
    let dispatch_value = value.get("value")?.as_str()?.to_string();
    if field.is_empty() || dispatch_value.trim().is_empty() {
        return None;
    }
    Some(crate::dispatch::Dispatch {
        location,
        field,
        value: dispatch_value,
    })
}

/// Absorb off-shape `dispatch_tables` entries item by item.
///
/// A table the model got wrong drops itself, not the file: this array sits
/// beside the endpoints and the calls, and one malformed object must not cost
/// a file its whole analysis.
fn deserialize_dispatch_tables<'de, D>(
    deserializer: D,
) -> Result<Vec<crate::dispatch::DispatchTable>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let raw: Option<Vec<serde_json::Value>> = Option::deserialize(deserializer)?;
    Ok(raw
        .unwrap_or_default()
        .iter()
        .filter_map(parse_dispatch_table)
        .collect())
}

/// One dispatch table, or `None` when it states no field or no value.
fn parse_dispatch_table(value: &serde_json::Value) -> Option<crate::dispatch::DispatchTable> {
    let location = match value.get("location")?.as_str()?.trim() {
        "body" => crate::dispatch::DispatchLocation::Body,
        "header" => crate::dispatch::DispatchLocation::Header,
        _ => return None,
    };
    let field = value.get("field")?.as_str()?.to_string();
    let values = value
        .get("values")?
        .as_array()?
        .iter()
        .filter_map(|v| v.as_str().map(str::to_string))
        .collect();
    crate::dispatch::DispatchTable {
        location,
        field,
        values,
        handler_name: value
            .get("handler_name")
            .and_then(serde_json::Value::as_str)
            .map(str::to_string)
            .filter(|h| !h.trim().is_empty()),
        file_path: String::new(),
        line_number: value
            .get("line_number")
            .and_then(serde_json::Value::as_u64)
            .and_then(|n| u32::try_from(n).ok()),
        service_name: None,
        repo_name: None,
    }
    .normalized()
}

fn deserialize_pubsub_role<'de, D>(
    deserializer: D,
) -> Result<Option<crate::operation::PubsubRole>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    // Absorb off-enum / non-string role values to None instead of failing the
    // whole file's parse (mirrors call_kind). A role of None means the op can't
    // be placed on either side, so engine ingestion drops it with a debug log.
    let raw: Option<serde_json::Value> = Option::deserialize(deserializer)?;
    Ok(raw
        .as_ref()
        .and_then(serde_json::Value::as_str)
        .and_then(crate::operation::PubsubRole::parse_lenient))
}

/// Which layer stated a row, and — for a deterministic row — which pass.
///
/// Every HTTP candidate is resolved before the model is called, and the row
/// the deterministic layer emits for it is the substrate the model's answer is
/// joined onto (see `FileOrchestrator::emit_resolved_rows` and
/// `FileOrchestrator::join_model_rows`). This field records who stated the
/// row, for the cache, the scan log and the tests.
///
/// It also rides the wire (carrick#660): the mount-graph row and the uploaded
/// operation both carry it, so a reader of the index can tell a row the source
/// states outright from one that is the model's own reading. Absence there
/// means the scan did not state it, never that the row is the model's.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ResolutionSource {
    /// A verb-named request spec: `client.post({ url: "/v1/things" })` (#529).
    RequestSpec,
    /// A request wrapper declared in the same file, called with the path as an
    /// argument (carrick#588).
    SameFileWrapper,
    /// A request member of an imported same-repo module (carrick#588/#623).
    ImportedMember,
    /// What a call's callee sends, read off the callee's body and composed
    /// over the call graph (carrick#1555): the request's own line when its URL
    /// is determined there, the site that fills the last hole a wrapper
    /// leaves open, or a call through a declaration in another module. See
    /// [`crate::request_summary`].
    RequestSummary,
    /// A binding holding the WHOLE request URL, read from an environment
    /// variable (carrick#572/#632).
    WholeUrlEnv,
    /// A request whose target is an env-backed base binding followed by a
    /// literal path (carrick#733): `` axios.get(`${API_URL}/api/users/${id}`) ``.
    EnvBasePath,
    /// A request whose target is a base declared in the source as a plain
    /// string literal, followed by a literal path (carrick#627/#641):
    /// `` const BASE = "http://localhost:8080" `` and then
    /// `` fetch(`${BASE}/status`, { method: "DELETE" }) ``.
    ///
    /// Named apart from [`Self::EnvBasePath`] because it is a different claim:
    /// there the origin is the environment's to supply at runtime, here the
    /// whole URL is spelled out in the file, a binding away. Only a base whose
    /// literal states an absolute http(s) origin qualifies — a base declared
    /// as a PATH is a route prefix, and what is written after it is not
    /// another service's route.
    LiteralBasePath,
    /// Retired: the `new URL(path, base)` rule is deleted (C11); the request
    /// summaries state these rows. Kept until the paired variant retirement.
    NewUrl,
    /// A route declared by file location (Next.js app router, etc.).
    FileBasedRoute,
    /// A route declared as data: `{ method, path, handler }` (#234).
    DescriptorRoute,
    /// A route table binding a literal path to an imported controller (#580).
    ClassController,
    /// A route a class declares with decorators: a prefix on the class, a verb
    /// and a path on the method (carrick#732).
    DecoratorRoute,
    /// A row an older scanner stated from the type of a bare
    /// `x.verb("/lit", arg)` site's receiver (carrick#695). No scanner states
    /// it any more; it stays so an index written by one still reads (a stored
    /// index with this value fails to load without it).
    ReceiverType,
    /// The candidate's own route-shaped first-argument literal. The one source
    /// that states no row of its own: a bare `x.verb("/lit", arg)` carries no
    /// role, so whether it registers a route or requests one is the model's to
    /// decide. It overrules the path of the row the model does return (#332).
    /// The verb a call is spelled with is read the same way: no row of its
    /// own, only the method of the model's row at that site
    /// (carrick-cloud#1365).
    InlineLiteral,
    /// A pub/sub or socket row read through the claims a package's library
    /// entry makes, each verified against the package's own declarations
    /// (carrick#1662, contract carrick#1564 section 4). A fact: the row
    /// carries the claim ids it rests on (`library_semantics`) and where its
    /// name means something (`name_scope`).
    LibraryClaim,
    /// The row is the model's, with no deterministic twin at its span.
    Model,
    /// An operation the REPO declares, in the `operations` block of
    /// `carrick.json` (carrick#831): a case of a body-dispatching handler,
    /// stated rather than read.
    ///
    /// The only source on this list that no pass over the source produces. It
    /// is what a routeless handler — a lambda whose route lives in
    /// infrastructure — can have, since the scanner may not invent a route the
    /// source does not contain, and it is a fact for the same reason a
    /// declared internal domain is: the repo said so.
    DeclaredOperation,
    /// A GraphQL field the schema states (carrick#3091): a root field of the
    /// SDL the `graphqlSchemas` setting names, or a code-first schema read as
    /// printed SDL. The source names who stated the key, so a producer whose
    /// resolver line the model located is still the schema's row.
    GraphqlSchema,
    /// A GraphQL operation a client document states (carrick#3091): the
    /// consumer side of [`Self::GraphqlSchema`].
    GraphqlDocument,
    /// A socket listener or emitter the socket pass reads (carrick#3091),
    /// with no library row stating the same call.
    SocketCall,
    /// A publish or subscribe on an in-process event bus the bus pass reads
    /// (carrick#3091).
    EventBus,
    /// An HTTP request a function builds and returns for a caller to send
    /// (carrick#3470): `return { url: `${base}/v2/orders/${id}`, method:
    /// "GET", headers }` in a function nothing in its service calls. A
    /// candidate: the code states the target, not that anything sends it,
    /// and its base is a parameter nothing fills. See
    /// [`crate::request_summary::descriptors`].
    RequestDescriptor,
}

impl ResolutionSource {
    /// Whether a row with this source is a candidate rather than a fact: the
    /// one place the scanner decides it, read by the pull-request fold
    /// ([`crate::findings::EdgeSource::fold`]) and the local index
    /// (`local_mode::read_model::Source::of`) (carrick#1642).
    ///
    /// `InlineLiteral` is a candidate: the literal fixes the path of a row the
    /// model returned (#332), so the row exists because the model stated it.
    /// `RequestDescriptor` is one because the code builds the request and
    /// sends it nowhere the scan sees (carrick#3470).
    ///
    /// The cloud's `isCandidateSource` (carrick-cloud
    /// `lambdas/mcp-server/src/utils/resolution-source.ts`) states the same
    /// split, and `lambdas/mcp-server/scripts/check-resolution-sources.mjs`
    /// parses this body at the pinned sha to compare the two. Keep it one
    /// `matches!` over the candidate variants; any other shape fails that
    /// check.
    pub fn is_candidate(self) -> bool {
        matches!(
            self,
            Self::Model | Self::InlineLiteral | Self::RequestDescriptor
        )
    }

    /// Whether a row with this source is a request line's own reading of
    /// its call: the model's, or a base-path rule's ([`Self::EnvBasePath`],
    /// [`Self::LiteralBasePath`]). Where the line leaves its path to its
    /// callers and their rows state the request (carrick#3961,
    /// carrick#4121), such a row is that request stated once more, and goes
    /// (carrick#4531). The one test the PHASE 3 join, the held request lines,
    /// the site fold's held-open step and the removal after it read.
    pub fn reads_its_own_line(self) -> bool {
        matches!(
            self,
            Self::Model | Self::EnvBasePath | Self::LiteralBasePath
        )
    }
}

/// Result of analyzing a single endpoint definition
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EndpointResult {
    pub candidate_id: String,
    pub line_number: i32,
    pub owner_node: String,
    pub method: String,
    pub path: String,
    pub handler_name: String,
    pub pattern_matched: String,
    /// Start byte offset of the endpoint definition call expression (from SWC via apply_candidate_map)
    #[serde(default)]
    pub call_expression_span_start: Option<u32>,
    /// End byte offset of the endpoint definition call expression (from SWC via apply_candidate_map)
    #[serde(default)]
    pub call_expression_span_end: Option<u32>,
    /// Verbatim code text of the request payload expression (from Gemini)
    pub payload_expression_text: Option<String>,
    /// Line number where the payload expression starts (from Gemini)
    pub payload_expression_line: Option<i32>,
    /// Verbatim code text of the response payload subexpression (from Gemini).
    /// This is the value whose type we want — e.g., `users` in `res.json(users)`,
    /// `ctx.body = users`, `h.response(users)`, `return users`, `reply.send(users)`,
    /// `c.json(users)`. Framework-agnostic; set to null for payload-less handlers
    /// (redirects, 204s, streaming).
    pub response_expression_text: Option<String>,
    /// Line number where the payload expression starts (from Gemini)
    pub response_expression_line: Option<i32>,
    /// How the handler emits its response payload (from Gemini). `None` when
    /// the field is missing or carries an off-enum string (the lenient
    /// deserializer absorbs model junk instead of failing the whole file);
    /// treated as `ImperativeSend` downstream.
    #[serde(default, deserialize_with = "deserialize_emission_style")]
    pub emission_style: Option<EmissionStyle>,
    /// The primary type symbol name without wrappers (e.g., "User" from "Response<User[]>")
    pub primary_type_symbol: Option<String>,
    /// Import path where the type is defined (e.g., "./types/user"), null if inline or same file
    pub type_import_source: Option<String>,
    /// The request field this operation switches on and the literal this case
    /// answers, when the handler behind the route dispatches on one
    /// (carrick#831). `None` is a plain route, which is nearly every row.
    ///
    /// FROM THE MODEL, unlike `view_module` and `handler_declaration_line`
    /// beside it: which field a handler reads off the body and which literal a
    /// branch answers is a reading of the handler, the same kind of reading
    /// the route itself is. Lenient on the way in — an off-shape object is
    /// silence, not a partial case.
    #[serde(default, deserialize_with = "deserialize_dispatch")]
    pub dispatch: Option<crate::dispatch::Dispatch>,
    /// Which layer stated this row. Never from the model — set by the
    /// emit/join pass. See [`ResolutionSource`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resolution_source: Option<ResolutionSource>,
    /// Whether the module serving this route ALSO renders a view: it exports a
    /// handler (which is why the route exists) and a default export (which is
    /// the component). A fact read off the module's export list, never from
    /// the model, and set only by the file-based route pass — every other
    /// emitter leaves it `false`.
    ///
    /// It exists because route-ness is the exported handler and not the file
    /// extension (carrick#704): once a page module's read handler is
    /// recognised as the GET it is, a reader needs to tell a page's own data
    /// endpoint from an API surface a sibling service is expected to call.
    /// `skip_deserializing` is what makes "never from the model" true rather
    /// than merely intended: `file_results` holds the model's raw answers, so
    /// this field is on a shape the model's JSON is parsed into, and a
    /// hallucinated key would otherwise be believed on a model-only row. The
    /// value is recomputed from the module's exports on every scan, cold or
    /// incremental, so nothing needs to round-trip. Skipped when false on the
    /// way out for the same reason `resolution_source` is: `file_results` is
    /// the bulk of the blob and the first thing the size limit drops.
    #[serde(skip_deserializing, skip_serializing_if = "std::ops::Not::not")]
    pub view_module: bool,
    /// The 1-based line the route's HANDLER declaration opens on, when this
    /// row was emitted from a controller class (carrick#745).
    ///
    /// A controller route states no response expression: the handler is a
    /// method beside the route, and its RETURN is the response. The row's
    /// span is that whole method declaration, which the response-body and
    /// request-body locators read as the declaring CLASS — a class's member
    /// list published as a route's contract. This is the anchor the type
    /// layer resolves the handler function by instead, and it is the
    /// declaration's own first line rather than the row's `line_number` (the
    /// method's NAME) because a lookup by line tolerates a couple of lines
    /// either way, and an arrow one line below the name would tie with the
    /// method and win on being smaller.
    ///
    /// A fact of the class's AST, never the model's: `skip_deserializing` is
    /// what makes that true rather than intended, exactly as it does for
    /// `view_module`. Re-derived from the source on every scan, cold or
    /// incremental, so nothing round-trips — and `file_results` holds the
    /// model's raw answers, where this is always absent.
    #[serde(skip_deserializing, skip_serializing_if = "Option::is_none")]
    pub handler_declaration_line: Option<u32>,
    /// The route literal the registration call itself states, when the kept
    /// `path` extends it with a prefix the model wrote in front
    /// (`/tasks/:taskId` for a `router.get("/:taskId")` registration)
    /// (carrick#1145).
    ///
    /// Such a prefix is either baked in by the router itself (a constructor
    /// base path, a class decorator), which the mount graph never states, or
    /// a copy of the segment the router is MOUNTED under, which the mount
    /// graph states again. Only the mount chain can tell the two apart, so the
    /// join keeps the model's path and records the literal here for
    /// `resolve_endpoint_paths` to decide.
    ///
    /// A fact of the candidate, never the model's, and only read in-process
    /// by the graph build that follows the join on the same run, so it never
    /// goes on the wire.
    #[serde(skip)]
    pub registration_literal: Option<String>,
}

/// Result of analyzing a single data-fetching call
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DataCallResult {
    pub candidate_id: String,
    pub line_number: i32,
    pub target: String,
    pub method: Option<String>,
    /// LLM classification of the call target (internal_http / external_http /
    /// sdk / unresolved). `None` when the model omitted it or emitted an off-enum
    /// value (lenient, like emission_style); downstream gating treats that as
    /// unclassified. See `crate::operation::CallKind`.
    #[serde(default, deserialize_with = "deserialize_call_kind")]
    pub call_kind: Option<crate::operation::CallKind>,
    pub pattern_matched: String,
    /// Start byte offset of the data call expression (from SWC via apply_candidate_map)
    #[serde(default)]
    pub call_expression_span_start: Option<u32>,
    /// End byte offset of the data call expression (from SWC via apply_candidate_map)
    #[serde(default)]
    pub call_expression_span_end: Option<u32>,
    /// Verbatim code text of the call expression itself (from Gemini)
    #[serde(default)]
    pub call_expression_text: Option<String>,
    /// Line number where the call expression starts (from Gemini)
    #[serde(default)]
    pub call_expression_line: Option<i32>,
    /// Verbatim code text of the request payload expression (from Gemini)
    pub payload_expression_text: Option<String>,
    /// Line number where the payload expression starts (from Gemini)
    pub payload_expression_line: Option<i32>,
    /// The primary type symbol name without wrappers (e.g., "User" from "Promise<User>")
    pub primary_type_symbol: Option<String>,
    /// Import path where the type is defined (e.g., "./types/user"), null if inline or same file
    pub type_import_source: Option<String>,
    /// The concrete URL the SOURCE states this request falls back to when the
    /// environment supplies nothing, for a target whose whole origin is an
    /// environment variable with a LOOPBACK fallback
    /// (`process.env.SUPPORT_URL ?? "http://localhost:3939/api/ask"`).
    ///
    /// Never from the model — set by `merge_whole_url_env_calls` from the
    /// binding's own AST, alongside `target`. `target` states the deployed
    /// request (the env var supplies the origin) and is what the row displays;
    /// this states the default, and it is what the canonical key is computed
    /// from, because a loopback origin is a structural prefix to strip rather
    /// than an opaque base to keep verbatim. See
    /// [`crate::env_alias::whole_url_local_default`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub loopback_default_url: Option<String>,
    /// How this call's BASE resolves (carrick#649): the expression it was
    /// written against, whether that expression reads the environment, and the
    /// default the source states for it.
    ///
    /// Never from the model — stamped by `stamp_call_bases` from the file's own
    /// AST once every base-resolution pass has run, so it reads the SAME target
    /// the row persists. Absent when the target's base is not one the scanner
    /// reads (a literal absolute origin, an unreadable base slot). See
    /// [`crate::call_base::CallBaseResolution`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base: Option<crate::call_base::CallBaseResolution>,
    /// What the member join could not follow for the client method this row
    /// reaches (carrick#656): the method's name, and how many call sites named
    /// it in this service without resolving to it.
    ///
    /// Never from the model — stamped by `stamp_unfollowed_member_sites` once
    /// every file's join outcome is in, on the rows the join produced for that
    /// member and on the member's own request row. Absent whenever the count is
    /// zero, which is also what a scan that saw no such site records: absence
    /// says nothing was counted, never that the consumer list is complete.
    ///
    /// Cached with the rest of the row, so on an incremental scan it states
    /// what the last scan to re-analyse these files counted. That lags the
    /// source in both directions — an uncounted new site, or a fixed one still
    /// counted — until those files change or `CACHE_VERSION` moves.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub consumers_not_resolved: Option<crate::imported_request_member::UnfollowedMemberSites>,
    /// The literal this call sends for the field the target dispatches on
    /// (carrick#831), read off the call site's own request body. `None` says
    /// the call states nothing — which, against a dispatching producer, keeps
    /// the pair unmatched rather than guessing which of its cases was meant.
    ///
    /// FROM THE MODEL, like the target itself.
    #[serde(default, deserialize_with = "deserialize_dispatch")]
    pub dispatch: Option<crate::dispatch::Dispatch>,
    /// Which layer stated this row. Never from the model — set by the
    /// emit/join pass. See [`ResolutionSource`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resolution_source: Option<ResolutionSource>,
    /// The site the request this call reaches is WRITTEN at (carrick#1402),
    /// `"<file>:<line>"` in the same spelling `file_location` carries, when
    /// this row is a call through a declaration in another module.
    ///
    /// Never from the model — set by [`crate::call_through`] once every
    /// file's rows are in. Absent on every row that IS the request, and on
    /// every call through a declaration this scan could not read.
    ///
    /// Carrying it makes the row a `wrapper_call` in the graph
    /// ([`crate::mount_graph::ConsumerRole`]) and names the row it should be
    /// grouped with, which is what a reader needs to count one request once.
    ///
    /// Unlike `consumers_not_resolved`, this cannot go stale on an incremental
    /// scan: the cache holds the model's RAW answer, so it is computed again
    /// over every file's rows on every scan.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reaches_request: Option<String>,
    /// The request body's plain keys whose values are literals the source
    /// writes, as read by [`crate::request_summary`] (carrick#1555). What a
    /// body-dispatching producer's declared field is looked up in, on either
    /// side of the seam, so the value a call sends is a fact rather than the
    /// model's reading.
    ///
    /// Never from the model. Empty on every row the summaries did not state.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub body_literals: std::collections::BTreeMap<String, String>,
    /// The library-semantics claim ids this row was read through
    /// (carrick#1564): the client-library facts framework detection stated and
    /// the package's own declarations verified, which said where the source's
    /// literals sit. Sorted.
    ///
    /// Never from the model. Empty on every row the summaries did not read
    /// through a library client.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub library_semantics: Vec<String>,
    /// The row is restated at a call to a function the service declares,
    /// which makes the request inside it ([`crate::request_summary`],
    /// carrick#1601). The call expression this row carries is that
    /// function's call, so its value is the function's return value, not the
    /// response body: the type layer infers no consumer response type here.
    ///
    /// Never from the model. False on every row the summaries did not
    /// restate at a caller.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub at_caller: bool,
    /// What the request body is at this row's call, when the call is a call
    /// to a function the service declares that makes the request inside it
    /// ([`crate::forwarded_body`], carrick#1782): no body the site states, or
    /// the declared parameter the function sends unchanged. The type layer
    /// reads the site's request type from it, not from the payload a model
    /// row folded onto the site, which is one of the function's arguments.
    ///
    /// Never from the model: set by the request summaries at a caller and by
    /// the imported-member join. Absent everywhere else, and where the
    /// function sends a parameter whose declaration states no type, or the
    /// options a caller writes the body into: there the site's own payload is
    /// the body, as on a request's own line.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub call_body: Option<crate::forwarded_body::CallBody>,
    /// The repo-relative file this call requests when the service serves it
    /// from a static folder its routing convention names
    /// ([`crate::file_based_router::StaticRoot`], carrick#1989): the call is
    /// a request for a static asset of the service, not a call to a route.
    ///
    /// Never from the model: stamped by `stamp_static_assets` on every scan
    /// over the folded rows (so it is rewritten, never carried), and absent
    /// unless the file exists, so a blob without it is unchanged. The cloud
    /// reads it as the unmatched reason `static_asset`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub static_asset: Option<String>,
    /// The type anchors of the request this row's call reaches, at the
    /// request's own line, where that line states no row of its own because
    /// its callers' rows state the request (carrick#3961). The model's row
    /// there carried them, and they move to every caller row that states the
    /// request: the alias is this row's, the place the type is read is the
    /// request line. A side this row already types from its own call keeps
    /// its own anchor. The response moves only where the caller's function
    /// hands back the request's own value ([`RequestLineAnchors::response`]).
    ///
    /// Never from the model and never on the wire: set after the join, read
    /// by the type requests and the manifest on the same run.
    #[serde(skip)]
    pub request_line: Option<Box<RequestLineAnchors>>,
    /// A row at a caller whose function can hand back its request's
    /// transport response held inside its value: a member, an element, an
    /// argument, or what a `.then` callback returns, here or through a
    /// function it calls ([`crate::request_summary::SummaryRow::holds_transport`],
    /// carrick#4270). Only such a row's own call is worth asking for the body
    /// member it read: any other caller's value holds no wire response.
    ///
    /// Never from the model and never on the wire: the request summaries set
    /// it on the rows they rebuild every scan, read by the type requests on
    /// the same run.
    #[serde(skip)]
    pub holds_transport: bool,
    /// A row at a call of a wrapper that hands back a value it makes itself
    /// (an envelope, a flag, a member its label does not name) rather than
    /// the request's response ([`crate::request_summary::ReturnChains::caller_holds`],
    /// carrick#4371): the call's value is the wrapper's own, so the row
    /// states no response type from it. Its response side is left unplaced
    /// with the reason `inside_wrapper`, which the type queue asks about.
    ///
    /// Never from the model and never on the wire: the member join sets it
    /// on the rows it rebuilds every scan, read by the type requests on the
    /// same run.
    #[serde(skip)]
    pub wrapper_own_value: bool,
}

/// The model's row at a request line its callers' rows state
/// ([`DataCallResult::request_line`], carrick#3961), with the file it sits
/// in: its call span, call text, payload and type symbol locate the request
/// and response types there.
#[derive(Debug, Clone)]
pub struct RequestLineAnchors {
    /// The request line's file, as the scan keys its results.
    pub file: String,
    /// The model's row at the request line.
    pub call: DataCallResult,
    /// The response read at the request line is the one the caller's row
    /// holds: the caller's function hands back the request's own value
    /// unread ([`crate::request_summary::SummaryRow::returns_request_value`]).
    /// A function that hands back anything else (an envelope, a field, a
    /// `Response`) leaves its callers no response type and no response
    /// verdict; only the request moves.
    pub response: bool,
}

/// Where the model read the body a request line sends: its line, the
/// payload's text, and the line that text is written on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RequestLineBody<'a> {
    pub line: u32,
    pub text: &'a str,
    pub expression_line: Option<u32>,
}

impl RequestLineAnchors {
    /// The body the request line sends, as the model read it there
    /// (carrick#3961, carrick#4121): the one place a caller's row that
    /// states no body of its own asks its request type. `None` where the
    /// model read no payload text. A payload line not above zero is the
    /// request line's own.
    pub fn request_body(&self) -> Option<RequestLineBody<'_>> {
        let line = u32::try_from(self.call.line_number.max(1)).unwrap_or(1);
        let text = self
            .call
            .payload_expression_text
            .as_deref()
            .filter(|text| !text.is_empty())?;
        let expression_line = self
            .call
            .payload_expression_line
            .map(|at| u32::try_from(at).ok().filter(|at| *at > 0).unwrap_or(line));
        Some(RequestLineBody {
            line,
            text,
            expression_line,
        })
    }
}

/// A request line whose every caller is read, save calls the summaries state
/// no row for (carrick#4121, carrick#4127,
/// [`crate::request_summary::RequestSummaryIndex::held_at_fact_calls`]). The
/// model's row there stays through the analysis: whether it goes is decided
/// by the site fold, once it knows whether each such call's fact row
/// stands. Files are spelled as the analysis keys its results until the
/// engine normalises them, once.
#[derive(Debug, Clone)]
pub struct HeldRequestLine {
    /// The request line's file.
    pub file: String,
    pub span_start: u32,
    pub line: u32,
    /// The row that reads the request line itself: the model's, or a
    /// base-path rule's ([`ResolutionSource::reads_its_own_line`]). Its type
    /// anchors move to the stating callers.
    pub model: DataCallResult,
    /// The calls whose summary rows state the request and take its type
    /// anchors, by file and span start, each with whether its function hands
    /// back the request's own value ([`RequestLineAnchors::response`]) and
    /// the verb of its row there, which picks the call's one result row that
    /// takes them (carrick#4532). A stating call whose verb another row at
    /// it shares keeps the line out of the held set: it keeps its model row.
    pub stating: Vec<(String, u32, bool, String)>,
    /// The calls the summaries state no row for, by file and line.
    pub fact_calls: Vec<(String, u32)>,
}

/// A GraphQL resolver the file-analyzer found: the schema field it answers and
/// the resolver function's declared return type (resolved downstream into the
/// producer-side response contract). Mirrors the `graphql_operations` array in
/// `AgentSchemas::file_analysis_schema`. The `kind` wire values (query /
/// mutation / subscription) come from `crate::operation::GraphqlOperationKind`,
/// the single source of truth shared with the operation graph; the schema enum
/// is kept in lockstep by `graphql_operations_schema_enum_matches_serde_wire_values`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GraphqlOperation {
    /// The GraphQL root operation this resolver implements.
    pub kind: crate::operation::GraphqlOperationKind,
    /// The schema field name this resolver answers (e.g., "order").
    pub field: String,
    /// Name of the resolver function (e.g., "resolveOrder"). `None` only when no
    /// function in this file resolves the field (the #248 type-locate fallback,
    /// which carries `backing_type_symbol` instead).
    #[serde(default)]
    pub resolver_function: Option<String>,
    /// Line number where the resolver function is defined. `None` whenever
    /// `resolver_function` is `None`.
    #[serde(default)]
    pub resolver_line: Option<i32>,
    /// The primary return type symbol without wrappers (e.g. "ApiResponse" from
    /// "Promise<ApiResponse>"). `None` for untyped or inline-object resolver
    /// returns. Describes the RESOLVER's return type only — the resolver-less
    /// fallback uses `backing_type_symbol`.
    pub primary_type_symbol: Option<String>,
    /// Import path where `primary_type_symbol` is defined (e.g., "./types/order"),
    /// null if inline or same file. Null whenever `primary_type_symbol` is null.
    pub type_import_source: Option<String>,
    /// #248 type-locate fallback: the co-located TS type describing a
    /// resolver-less field's response shape (e.g. "Order" for `orders: [Order!]!`
    /// with no `resolveOrders`). `None` whenever a resolver was linked — kept
    /// separate from `primary_type_symbol` so the resolver-linking path stays
    /// undisturbed.
    #[serde(default)]
    pub backing_type_symbol: Option<String>,
    /// Import path where `backing_type_symbol` is defined, or `None` if declared
    /// in this file. `None` whenever `backing_type_symbol` is `None`.
    #[serde(default)]
    pub backing_type_source: Option<String>,
}

/// A co-located consumer result type the file-analyzer located for a GraphQL
/// document with no explicit call-site generic (#268 — the consumer mirror of
/// the producer `backing_type_symbol` fallback, #248). Mirrors the
/// `graphql_consumer_locates` array in `AgentSchemas::file_analysis_schema`.
///
/// Kept as an entirely separate top-level array from `graphql_operations`
/// (producer-only) rather than overloading a shared field — the 186cb27
/// lesson: cramming two purposes onto one field made the model null out an
/// unrelated signal (a resolver-backed op's `resolver_function`) as a side
/// effect of teaching the resolver-less case. Isolation here is structural:
/// there is no field this array could collide with.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GraphqlConsumerLocate {
    /// The GraphQL operation kind of the document being located.
    pub kind: crate::operation::GraphqlOperationKind,
    /// The document's top-level field name (e.g., "order", "orderUpdated") —
    /// matches the consumer op this entry locates a type for.
    pub field: String,
    /// The co-located TS type bound to the document's RESULT shape (e.g.
    /// "OrderUpdate"). Never a request/variables type.
    pub result_type_symbol: String,
    /// Import path where `result_type_symbol` is defined (e.g.,
    /// "./types/order"), or `None` if declared in this file.
    pub result_type_source: Option<String>,
}

/// A pub/sub operation the file-analyzer found: the topic it targets and which
/// side (subscriber = producer, publisher = consumer) the code sits on. Mirrors
/// the `pubsub_operations` array in `AgentSchemas::file_analysis_schema`. The
/// `role` wire values (subscriber / publisher) come from
/// `crate::operation::PubsubRole`, the single source of truth; the schema enum
/// is kept in lockstep by `pubsub_operations_schema_enum_matches_serde_wire_values`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PubsubOperation {
    /// The exact topic/channel name (literal string).
    pub topic: String,
    /// Which side of the topic this op sits on. `None` when the model omitted it
    /// or emitted an off-enum value (lenient, like call_kind); such an op can't
    /// be placed on either side and is dropped during engine ingestion.
    #[serde(default, deserialize_with = "deserialize_pubsub_role")]
    pub role: Option<crate::operation::PubsubRole>,
    /// Line number where the operation appears.
    pub line_number: i32,
    /// The primary payload type symbol without wrappers (e.g., "PageViewEvent").
    /// `None` for untyped or inline-object payloads.
    #[serde(default)]
    pub primary_type_symbol: Option<String>,
    /// Import path where the type is defined, null if inline or same file. Null
    /// whenever `primary_type_symbol` is null.
    #[serde(default)]
    pub type_import_source: Option<String>,
    /// Diagnostic only: the pub/sub library/transport if evident (e.g., "redis").
    /// Not part of the operation's identity.
    #[serde(default)]
    pub broker: Option<String>,
    /// Verbatim text of the value holding the decoded payload at this site: a
    /// publisher's payload expression, or a subscriber handler's payload
    /// parameter/binding. The locator for the sidecar's location-based
    /// inference when `primary_type_symbol` is null (wrapper patterns whose
    /// payload type is carried by a generic binding, never a bare identifier).
    #[serde(default)]
    pub payload_expression_text: Option<String>,
    /// Line where the payload expression starts. Null whenever
    /// `payload_expression_text` is null.
    #[serde(default)]
    pub payload_expression_line: Option<i32>,
    /// Whether the scanner's own pub/sub pass put this op on the list, where
    /// the model's answer missed it (`FileOrchestrator::merge_pubsub_anchor_ops`,
    /// carrick#387/#402), rather than the model stating it.
    ///
    /// A row the model stated is labelled `model` on the wire; one the scanner
    /// backfilled is not the model's and states no source (carrick#1626).
    ///
    /// Never read from or written to JSON: every op that is deserialized is
    /// the model's answer (the analyzer response, the analysis cache, a
    /// resumed job), and the backfill runs again on each of them in the same
    /// process. Skipping it keeps the extraction response type and the cached
    /// answer byte-identical, so nothing outside this process can set it.
    #[serde(skip)]
    pub backfilled: bool,
}

/// Complete analysis result for a single file
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct FileAnalysisResult {
    pub mounts: Vec<MountResult>,
    pub endpoints: Vec<EndpointResult>,
    pub data_calls: Vec<DataCallResult>,
    /// GraphQL resolvers found in the file. Optional on the wire (a model may
    /// omit it for non-GraphQL files), so default to empty rather than failing
    /// the whole file's parse.
    #[serde(default)]
    pub graphql_operations: Vec<GraphqlOperation>,
    /// Pub/sub operations found in the file. Optional on the wire (a model may
    /// omit it for files with no pub/sub), so default to empty rather than
    /// failing the whole file's parse.
    #[serde(default)]
    pub pubsub_operations: Vec<PubsubOperation>,
    /// Co-located consumer result types the file-analyzer located for GraphQL
    /// documents with no explicit call-site generic (#268). Optional on the
    /// wire (a model may omit it for files with no such documents), so default
    /// to empty rather than failing the whole file's parse.
    #[serde(default)]
    pub graphql_consumer_locates: Vec<GraphqlConsumerLocate>,
    /// Handlers in this file that switch on a request field, with the values
    /// each answers (carrick#831).
    ///
    /// Stated whether or not the handler declares a route, and it is the ONLY
    /// thing a routeless handler can state: the route of an API-gateway lambda
    /// is not in the source, so no operation row may be invented for it. A
    /// reader gets the fact that nine operations live behind this handler; the
    /// `operations` block in `carrick.json` is what turns them into rows.
    #[serde(default, deserialize_with = "deserialize_dispatch_tables")]
    pub dispatch_tables: Vec<crate::dispatch::DispatchTable>,
}

/// One file's analyze-file prompt, and where its shared front block ends.
///
/// `guidance_prefix_bytes` counts the leading UTF-8 bytes of `text` that came
/// from framework guidance — always from byte 0, always a whole number of
/// characters, since the block is assembled before the body is appended. The
/// analyzer sends it with the guidance id so the cloud can key the guidance by
/// identity instead of by text (carrick-cloud#871). Nothing about it reaches
/// the model: `text` is what is sent.
pub struct AnalysisPrompt {
    pub text: String,
    pub guidance_prefix_bytes: usize,
}

impl AnalysisPrompt {
    /// The shared front block: the bytes a dispatched job carries once in its
    /// header instead of once per file.
    pub fn guidance_block(&self) -> &str {
        &self.text[..self.guidance_prefix_bytes]
    }

    /// The bytes that vary per file — what the cloud's cache key hashes, and
    /// what a dispatched row carries and a resume re-derives to join on
    /// (carrick#1229).
    pub fn body(&self) -> &str {
        &self.text[self.guidance_prefix_bytes..]
    }
}

/// The target the per-file prompt fingerprint is logged under, so a reader can
/// pull every one of them out of a run log with a single filter and join two
/// runs on `file`.
pub const PROMPT_FINGERPRINT_TARGET: &str = "carrick::prompt_fingerprint";

/// Name the prompt bytes without reproducing them.
///
/// Hex sha256 of the whole rendered message — the same digest shape the cloud's
/// analysis cache keys on, so two runs whose fingerprints match for a file
/// cannot have keyed differently on the message, and two that differ did.
fn prompt_fingerprint(user_message: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(user_message.as_bytes());
    format!("{:x}", hasher.finalize())
}

/// Agent that performs file-centric analysis using framework-agnostic patterns.
///
/// This agent sends the full content of a file to the LLM along with patterns
/// derived from framework guidance. The LLM acts purely as a pattern matcher
/// and alias resolver.
#[derive(Clone)]
pub struct FileAnalyzerAgent {
    agent_service: AgentService,
}

impl FileAnalyzerAgent {
    pub fn new(agent_service: AgentService) -> Self {
        Self { agent_service }
    }

    /// The same agent, sending each request once: no retry, no re-send
    /// after a lease wait or a refusal ([`crate::agent_service::RetryPolicy::ONCE`]).
    pub fn once(&self) -> Self {
        Self::new(
            self.agent_service
                .clone()
                .with_retry_policy(crate::agent_service::RetryPolicy::ONCE),
        )
    }

    /// The policy this agent's requests retry under.
    pub fn retry_policy(&self) -> crate::agent_service::RetryPolicy {
        self.agent_service.retry_policy()
    }

    /// Eval-harness diagnostics (off in normal runs). When `CARRICK_EVAL_DUMP_DIR`
    /// is set, write the file-analyzer's input (`request_user_message` — which
    /// embeds the framework guidance + candidates the model received) and its
    /// `raw_response` to `<dir>/<file>.json`. This makes prompt-hardening
    /// evidence-driven: we read what the model actually emitted (owner_node,
    /// mount_path, whether the endpoint was extracted at all) rather than guess.
    /// One request per file, so one dump per file.
    ///
    /// A file asked in parts (carrick#1898) sends one request per part, and
    /// each is dumped beside the others as `<file>.part-<part>.json` with the
    /// part named in the payload. A whole-file dump is the name and the bytes
    /// it always was.
    fn dump_eval_artifact(file_path: &str, part: Option<&str>, user_message: &str, response: &str) {
        let Ok(dir) = std::env::var("CARRICK_EVAL_DUMP_DIR") else {
            return;
        };
        let dir = std::path::Path::new(&dir);
        if std::fs::create_dir_all(dir).is_err() {
            return;
        }
        let stem = file_path.replace(['/', '\\'], "_");
        let (name, payload) = match part {
            None => (
                format!("{stem}.json"),
                serde_json::json!({
                    "file_path": file_path,
                    "request_user_message": user_message,
                    "raw_response": response,
                }),
            ),
            Some(part) => (
                format!("{stem}.part-{part}.json"),
                serde_json::json!({
                    "file_path": file_path,
                    "part": part,
                    "request_user_message": user_message,
                    "raw_response": response,
                }),
            ),
        };
        if let Ok(s) = serde_json::to_string_pretty(&payload) {
            let _ = std::fs::write(dir.join(name), s);
        }
    }

    /// This file's prompt, built and not sent.
    ///
    /// The bytes are the same ones [`Self::analyze_prompt`] would put on the
    /// wire, which is the whole point: a dispatched scan ships them and a
    /// resume re-derives them to join an answer by content (carrick#1229).
    /// `None` for a file with nothing in it — the same skip the live path
    /// makes, stated once so both paths skip the same files.
    #[allow(clippy::too_many_arguments)]
    pub fn prompt_for(
        &self,
        file_path: &str,
        file_content: &str,
        guidance: &FrameworkGuidance,
        candidate_hints: &[String],
        candidate_contexts: &[String],
        imported_symbols: &HashMap<String, ImportedSymbol>,
        graphql_producer_hints: &[String],
        graphql_consumer_hints: &[String],
        wrapper_context: &[String],
    ) -> Option<AnalysisPrompt> {
        if file_content.trim().is_empty() {
            return None;
        }
        Some(self.build_user_message_with_candidates(
            file_path,
            file_content,
            guidance,
            candidate_hints,
            candidate_contexts,
            imported_symbols,
            graphql_producer_hints,
            graphql_consumer_hints,
            wrapper_context,
        ))
    }

    /// Send one built prompt and read the answer back.
    pub async fn analyze_prompt(
        &self,
        file_path: &str,
        prompt: &AnalysisPrompt,
        guidance: &FrameworkGuidance,
    ) -> Result<FileAnalysisResult, Box<dyn std::error::Error + Send + Sync>> {
        self.send_prompt(file_path, None, prompt, guidance).await
    }

    /// Send the prompt of one part of a file and read its answer back
    /// (carrick#1898).
    ///
    /// The same request a whole file makes, to the same route under the same
    /// guidance key. `part` names the part where the whole-file call names
    /// only the file: in the prompt fingerprint's log line and in the eval
    /// dump, so a file's parts sit beside each other and never under the name
    /// of its whole prompt.
    pub async fn analyze_part_prompt(
        &self,
        file_path: &str,
        part: &str,
        prompt: &AnalysisPrompt,
        guidance: &FrameworkGuidance,
    ) -> Result<FileAnalysisResult, Box<dyn std::error::Error + Send + Sync>> {
        self.send_prompt(file_path, Some(part), prompt, guidance)
            .await
    }

    async fn send_prompt(
        &self,
        file_path: &str,
        part: Option<&str>,
        prompt: &AnalysisPrompt,
        guidance: &FrameworkGuidance,
    ) -> Result<FileAnalysisResult, Box<dyn std::error::Error + Send + Sync>> {
        let user_message = prompt.text.clone();
        // Present only when every guidance answer carried an id; without one
        // the cloud keys the whole message, exactly as it did before
        // (carrick-cloud#871).
        let guidance_ref = guidance.guidance_key.as_deref().map(|key| GuidanceRef {
            key,
            prefix_bytes: prompt.guidance_prefix_bytes,
        });

        // The one fact a cache-miss investigation needs and no log has carried.
        //
        // The cloud keys its analysis cache on these exact bytes, so a run that
        // re-pays for work an earlier run already did differs HERE and nowhere
        // else a log can show: the cloud never records a prompt (by design) and
        // the scanner never recorded what it sent. Two runs' logs now join on
        // `file` and answer it per file, offline, for free — instead of
        // inferring from byte sizes, which cannot say WHICH file moved, or
        // whether anything moved at all when two files happen to share a length
        // (carrick#1220 spent five rounds on exactly that).
        //
        // Both lengths are here because they localise the difference: a
        // `guidance_prefix` that moved is the shared front block regenerating
        // for the whole service, and a body that moved is this file's own
        // inputs. The digest names the bytes without putting a line of the
        // scanned repo into a log file the run uploads (#61).
        //
        // A part's line carries the part after the fields a whole file's line
        // has, so a file asked in parts reads as one line for the request
        // that was cut and one per part (carrick#1898).
        match part {
            None => debug!(
                target: PROMPT_FINGERPRINT_TARGET,
                "analyze-file prompt file={} sha256={} bytes={} guidance_prefix_bytes={}",
                file_path,
                prompt_fingerprint(&user_message),
                user_message.len(),
                prompt.guidance_prefix_bytes,
            ),
            Some(part) => debug!(
                target: PROMPT_FINGERPRINT_TARGET,
                "analyze-file prompt file={} sha256={} bytes={} guidance_prefix_bytes={} part={}",
                file_path,
                prompt_fingerprint(&user_message),
                user_message.len(),
                prompt.guidance_prefix_bytes,
                part,
            ),
        }

        debug!("=== FILE ANALYZER AGENT (AST-GATED) ===");
        debug!("Analyzing file: {}", file_path);
        debug!("Prompt size: {} bytes", user_message.len());

        let schema = AgentSchemas::file_analysis_schema();
        let response = self
            .agent_service
            .analyze_with_lambda("/analyze-file", &user_message, Some(schema), guidance_ref)
            .await?;

        // Raw bodies at trace only — debug logs are persisted and uploaded,
        // and the response quotes source snippets from the scanned repo (#61).
        trace!("=== RAW FILE ANALYSIS RESPONSE ===");
        trace!("{}", response);
        trace!("=== END RAW RESPONSE ===");
        debug!("File analysis response: {} chars", response.len());

        // Eval diagnostics: when CARRICK_EVAL_DUMP_DIR is set (the eval harness's
        // capture mode), persist the analyzer's input (the guidance/candidates it
        // received) and raw output so prompt-hardening can be driven by what the
        // model actually emitted, not by guesswork. Off unless the env is set.
        Self::dump_eval_artifact(file_path, part, &user_message, &response);

        Ok(Self::result_from_answer(file_path, &response)?)
    }

    /// Read one model answer into the rows the join folds onto.
    ///
    /// Apart from the live call: an answer that arrives through a dispatched
    /// job's answer bundle is the same bytes `/analyze-file` would have
    /// returned, so it must take the same path into a result — including the
    /// sanitising below, which is what keeps a "+null" out of the index
    /// whichever way the answer reached this machine (carrick#1229).
    pub fn result_from_answer(
        file_path: &str,
        response: &str,
    ) -> Result<FileAnalysisResult, String> {
        let mut result: FileAnalysisResult = serde_json::from_str(response).map_err(|e| {
            format!(
                "Failed to parse file analysis response: {}. Raw response: {}",
                e, response
            )
        })?;

        // Sanitize LLM response: Gemini sometimes returns "+null" as a string
        // instead of null. There is no retry when it drops a field
        // (carrick#1071): the cloud caches every parseable answer under the
        // request's key before returning it, so re-sending the same request is
        // a guaranteed hit that returns these same bytes. The sanitised result
        // is the answer.
        if Self::sanitize_result(&mut result) {
            warn!(
                "[FileAnalyzerAgent] Dropped suspicious fields from the model's answer for {}; not retried, a re-send would replay the cached answer",
                file_path
            );
        }

        debug!(
            "File analysis complete: {} mounts, {} endpoints, {} data_calls",
            result.mounts.len(),
            result.endpoints.len(),
            result.data_calls.len()
        );

        Ok(result)
    }

    /// Sanitize the LLM response to fix common issues like "+null" strings.
    /// Returns whether a suspicious value (not merely a null placeholder) was
    /// dropped, so the caller can say so.
    fn sanitize_result(result: &mut FileAnalysisResult) -> bool {
        // Helper to check if a string represents null. Covers the placeholder /
        // null-like literals the model intermittently emits ("null", "+null",
        // "-null", "NULL", "undefined", "-", "").
        fn is_null_string(s: &str) -> bool {
            s == "+null"
                || s == "-null"
                || s == "null"
                || s == "NULL"
                || s == "undefined"
                || s == "-"
                || s.is_empty()
        }

        fn normalize_optional_string(value: &mut Option<String>) {
            let Some(current) = value.as_deref() else {
                return;
            };
            let trimmed = current.trim();
            if is_null_string(trimmed) {
                *value = None;
            } else if trimmed != current {
                *value = Some(trimmed.to_string());
            }
        }

        /// Strip balanced ENCLOSING parenthesis pairs from a locator string:
        /// `(decision)` → `decision`, `(({ payload }))` → `{ payload }`.
        /// Only strips when the leading `(` matches the trailing `)` around the
        /// WHOLE string — `(a).b(c)` is untouched (its first paren closes
        /// mid-string). Pure syntax normalization for the model's habit of
        /// copying an arrow-function parameter with its parameter-list parens.
        fn strip_enclosing_parens(text: &str) -> &str {
            let mut current = text.trim();
            loop {
                let inner = current
                    .strip_prefix('(')
                    .and_then(|rest| rest.strip_suffix(')'));
                let Some(inner) = inner else {
                    return current;
                };
                // The stripped pair must enclose the whole string: scan the
                // candidate inner text and reject if depth ever goes negative
                // (that means the leading paren closed before the end).
                let mut depth = 0i32;
                let balanced = inner.chars().all(|ch| {
                    match ch {
                        '(' => depth += 1,
                        ')' => depth -= 1,
                        _ => {}
                    }
                    depth >= 0
                }) && depth == 0;
                if !balanced {
                    return current;
                }
                current = inner.trim();
            }
        }

        fn is_suspicious_import_source(value: &str) -> bool {
            if value.contains("primary_type_symbol") || value.contains("type_import_source") {
                return true;
            }

            value.chars().any(|ch| {
                ch.is_whitespace()
                    || ch == '"'
                    || ch == '\''
                    || ch == '`'
                    || ch == '{'
                    || ch == '}'
                    || ch == '('
                    || ch == ')'
                    || ch == ':'
                    || ch == ','
                    || ch == '['
                    || ch == ']'
            })
        }

        fn is_invalid_relative_source(value: &str) -> bool {
            value.starts_with('.')
                && !value.starts_with("./")
                && !value.starts_with("../")
                && !value.starts_with(".\\")
                && !value.starts_with("..\\")
        }

        fn is_valid_identifier(value: &str) -> bool {
            let mut chars = value.chars();
            let Some(first) = chars.next() else {
                return false;
            };
            if !(first.is_ascii_alphabetic() || first == '_' || first == '$') {
                return false;
            }
            chars.all(|ch| ch.is_ascii_alphanumeric() || ch == '_' || ch == '$')
        }

        fn normalize_import_source(value: &mut Option<String>) -> bool {
            let mut suspicious = false;
            normalize_optional_string(value);
            if let Some(source) = value.as_deref() {
                if source.starts_with("node:") {
                    *value = None;
                } else if is_suspicious_import_source(source) || is_invalid_relative_source(source)
                {
                    *value = None;
                    suspicious = true;
                }
            }
            suspicious
        }

        let mut dropped_suspicious = false;

        // Sanitize endpoints
        for endpoint in &mut result.endpoints {
            // Pairing invariant: no-payload means "no recoverable payload
            // expression". When the model contradicts itself and ships a
            // usable response expression anyway, keep the recoverable
            // contract — downgrade to imperative-send instead of discarding
            // the expression on the strength of a contradicted claim.
            if endpoint.emission_style == Some(EmissionStyle::NoPayload)
                && endpoint
                    .response_expression_text
                    .as_deref()
                    .is_some_and(|text| !is_null_string(text.trim()))
            {
                debug!(
                    "Endpoint {} {} claims no-payload but carries response expression {:?}; \
                     treating as imperative-send",
                    endpoint.method, endpoint.path, endpoint.response_expression_text
                );
                endpoint.emission_style = Some(EmissionStyle::ImperativeSend);
            }
            normalize_optional_string(&mut endpoint.primary_type_symbol);
            if normalize_import_source(&mut endpoint.type_import_source) {
                dropped_suspicious = true;
            }
            if let Some(ref symbol) = endpoint.primary_type_symbol
                && !is_valid_identifier(symbol)
            {
                endpoint.primary_type_symbol = None;
            }
        }

        // Sanitize data calls
        for data_call in &mut result.data_calls {
            // Fix method field
            if let Some(ref mut s) = data_call.method {
                let trimmed = s.trim();
                if is_null_string(trimmed) {
                    data_call.method = None;
                } else if trimmed != s.as_str() {
                    *s = trimmed.to_string();
                }
            }
            normalize_optional_string(&mut data_call.primary_type_symbol);
            if normalize_import_source(&mut data_call.type_import_source) {
                dropped_suspicious = true;
            }
            if let Some(ref symbol) = data_call.primary_type_symbol
                && !is_valid_identifier(symbol)
            {
                data_call.primary_type_symbol = None;
            }
        }

        // Sanitize pub/sub operations (#283): trim/normalize the topic, payload
        // type symbol, and its import source the same way data_calls are handled.
        result.pubsub_operations.retain_mut(|op| {
            let trimmed_topic = op.topic.trim();
            // Drop the op when the topic is a null-like placeholder the model
            // sometimes emits ("null", "+null", "-null", "undefined", "", "-"):
            // a topicless pub/sub op has no identity and can't be placed on
            // either side, so it must not survive into the engine.
            if is_null_string(trimmed_topic) {
                return false;
            }
            if trimmed_topic != op.topic.as_str() {
                op.topic = trimmed_topic.to_string();
            }
            normalize_optional_string(&mut op.primary_type_symbol);
            if normalize_import_source(&mut op.type_import_source) {
                dropped_suspicious = true;
            }
            if let Some(ref symbol) = op.primary_type_symbol
                && !is_valid_identifier(symbol)
            {
                op.primary_type_symbol = None;
            }
            normalize_optional_string(&mut op.broker);
            // Payload locator hygiene: a blank/null-like text is no locator,
            // and a non-positive line is not a valid 1-based anchor. The line
            // is a PRECISION aid, not a prerequisite — the sidecar's text
            // search runs file-wide without one — so a valid text with a
            // missing/invalid line is kept, and the infer collector
            // (`collect_pubsub_infer_requests`) anchors the search to the
            // operation's own line instead (the payload expression starts at
            // the publish call; the handler starts at the subscribe call). A
            // line WITHOUT a text is meaningless, so that direction nulls.
            normalize_optional_string(&mut op.payload_expression_text);
            // The model frequently copies a subscriber handler's payload
            // parameter WITH its arrow-parameter-list parens (`(decision)`,
            // `({ time, run })`) — measured 12/20 on the wrapper-relay harness
            // fixture. Enclosing parens are pure syntax, never part of the
            // binding or expression the sidecar must locate, so strip balanced
            // outer pairs deterministically here rather than fighting the
            // model's copy granularity in the schema description.
            if let Some(text) = op.payload_expression_text.take() {
                let stripped = strip_enclosing_parens(&text);
                op.payload_expression_text = if stripped.is_empty() {
                    None
                } else {
                    Some(stripped.to_string())
                };
            }
            if op.payload_expression_line.is_some_and(|line| line <= 0) {
                op.payload_expression_line = None;
            }
            if op.payload_expression_text.is_none() {
                op.payload_expression_line = None;
            }
            true
        });

        dropped_suspicious
    }

    // The system prompt for the Carrick Static Analysis Engine lives in
    // the private carrick-cloud file-analyzer lambda
    // (lambdas/file-analyzer/system_prompt.txt). This orchestrator only
    // builds the structured user_message and POSTs to /analyze-file via
    // AgentService::analyze_with_lambda.

    /// Build the dynamic user message with patterns and file content (legacy).
    #[allow(dead_code)]
    fn build_user_message(
        &self,
        file_path: &str,
        file_content: &str,
        guidance: &FrameworkGuidance,
    ) -> AnalysisPrompt {
        self.build_user_message_with_candidates(
            file_path,
            file_content,
            guidance,
            &[],
            &[],
            &HashMap::new(),
            &[],
            &[],
            &[],
        )
    }

    /// Build the dynamic user message with patterns, file content, and candidate targets.
    #[allow(clippy::too_many_arguments)]
    fn build_user_message_with_candidates(
        &self,
        file_path: &str,
        file_content: &str,
        guidance: &FrameworkGuidance,
        candidate_hints: &[String],
        candidate_contexts: &[String],
        imported_symbols: &HashMap<String, ImportedSymbol>,
        graphql_producer_hints: &[String],
        graphql_consumer_hints: &[String],
        wrapper_context: &[String],
    ) -> AnalysisPrompt {
        // Add line-number prefixes to file content so Gemini can read line numbers directly
        let mut numbered_content =
            String::with_capacity(file_content.len() + file_content.lines().count() * 7);
        for (i, line) in file_content.lines().enumerate() {
            use std::fmt::Write;
            if i > 0 {
                numbered_content.push('\n');
            }
            let _ = write!(numbered_content, "{:4}| {}", i + 1, line);
        }
        self.render_user_message(
            file_path,
            &numbered_content,
            "",
            guidance,
            candidate_hints,
            candidate_contexts,
            imported_symbols,
            graphql_producer_hints,
            graphql_consumer_hints,
            wrapper_context,
        )
    }

    /// The sentence a part's prompt carries under the FILE CONTENT header,
    /// with the newline that ends it (carrick#2308).
    ///
    /// It is the only place a part says it is a part. The header line above
    /// it is the whole file's, byte for byte, because the cloud reads the
    /// path off that line (carrick-cloud#2266). The cloud's own instruction
    /// calls the file content complete, so this says what is not shown and
    /// that nothing is owed for it.
    fn window_sentence((first, last): (u32, u32)) -> String {
        format!(
            "This request covers lines {first} to {last} of the file. Return entries only for \
             what lines {first} to {last} hold. Every other line shown is there only because \
             lines {first} to {last} use it, the rest of the file is not shown, and no entry is \
             owed for anything outside lines {first} to {last}.\n"
        )
    }

    /// The lines a part shows, each under its number in the whole file, as
    /// the whole prompt numbers them (carrick#2308).
    ///
    /// Between two runs, when the part writes such lines at all
    /// ([`ShownLines::markers`]), one line with an empty number column says
    /// which lines are not shown. It carries no number, so nothing that
    /// strips the numbers reads it as a line of the file.
    fn numbered_lines(file_content: &str, shown: &ShownLines) -> String {
        use std::fmt::Write;
        let lines: Vec<&str> = file_content.lines().collect();
        let mut numbered = String::new();
        let mut shown_to: Option<u32> = None;
        for (first, last) in &shown.runs {
            if let Some(before) = shown_to
                && shown.markers
            {
                let _ = writeln!(
                    numbered,
                    "    | lines {} to {} are not shown",
                    before + 1,
                    first - 1
                );
            }
            for number in *first..=*last {
                let Some(line) = lines.get(number as usize - 1) else {
                    break;
                };
                let _ = writeln!(numbered, "{number:4}| {line}");
            }
            shown_to = Some(*last);
        }
        // The fence's own newline follows, as it follows a whole file.
        numbered.truncate(numbered.trim_end_matches('\n').len());
        numbered
    }

    /// The prompt of one part of a file (carrick#2308): the whole prompt's
    /// template, showing `shown` of the file's lines in place of the file.
    ///
    /// The caller hands over what belongs to the part: its candidates' hints
    /// and contexts, the imports its shown lines name, and the modules its
    /// candidates name. `None` for a file with nothing in it, as
    /// [`Self::prompt_for`] answers.
    #[allow(clippy::too_many_arguments)]
    pub fn prompt_for_part(
        &self,
        file_path: &str,
        file_content: &str,
        shown: &ShownLines,
        guidance: &FrameworkGuidance,
        candidate_hints: &[String],
        candidate_contexts: &[String],
        imported_symbols: &HashMap<String, ImportedSymbol>,
        graphql_producer_hints: &[String],
        graphql_consumer_hints: &[String],
        wrapper_context: &[String],
    ) -> Option<AnalysisPrompt> {
        if file_content.trim().is_empty() {
            return None;
        }
        Some(self.render_user_message(
            file_path,
            &Self::numbered_lines(file_content, shown),
            &Self::window_sentence(shown.window),
            guidance,
            candidate_hints,
            candidate_contexts,
            imported_symbols,
            graphql_producer_hints,
            graphql_consumer_hints,
            wrapper_context,
        ))
    }

    /// The one template of an analyze-file user message.
    ///
    /// `numbered_content` is what the fence holds. `window_sentence` is
    /// empty for a whole file, which makes the message byte for byte what it
    /// always was, and a part's sentence for a part.
    #[allow(clippy::too_many_arguments)]
    fn render_user_message(
        &self,
        file_path: &str,
        numbered_content: &str,
        window_sentence: &str,
        guidance: &FrameworkGuidance,
        candidate_hints: &[String],
        candidate_contexts: &[String],
        imported_symbols: &HashMap<String, ImportedSymbol>,
        graphql_producer_hints: &[String],
        graphql_consumer_hints: &[String],
        wrapper_context: &[String],
    ) -> AnalysisPrompt {
        let mount_patterns = self.format_patterns(&guidance.mount_patterns);
        let endpoint_patterns = self.format_patterns(&guidance.endpoint_patterns);
        let data_patterns = self.format_patterns(&guidance.data_fetching_patterns);

        // Format candidate targets section
        let candidates_section = if candidate_hints.is_empty() {
            "No specific candidates provided - analyze the entire file for patterns.".to_string()
        } else {
            format!(
                "The following lines triggered the AST parser. Analyze these specific locations:\n{}",
                candidate_hints.join("\n")
            )
        };

        let candidate_contexts_section = if candidate_contexts.is_empty() {
            "No structured candidate contexts provided.".to_string()
        } else {
            format!(
                "Structured candidate contexts (JSON, one per candidate):\n{}",
                candidate_contexts.join("\n")
            )
        };

        let imports_section = Self::format_import_table(imported_symbols);

        // GraphQL producer context (Stage B2): the SDL root fields this service
        // exposes. Repo-global (one list per scan, identical across files), so it
        // sits in the cacheable front block alongside the guidance. When the
        // service has no SDL producers this is empty and the section is omitted,
        // leaving every non-GraphQL prompt byte-identical to before.
        //
        // The section string carries its OWN leading `\n` (the blank line that
        // separates it from the triage hints above) and its own trailing `\n`. The
        // template therefore interpolates it ADJACENT to the triage-hints
        // placeholder with no surrounding newline of its own — so an empty section
        // contributes exactly zero bytes and the non-GraphQL message is byte-for-byte
        // the pre-feature prompt, preserving the Vertex implicit prefix-cache hit.
        let graphql_producers_section = if graphql_producer_hints.is_empty() {
            String::new()
        } else {
            format!(
                "\n### GRAPHQL SCHEMA PRODUCERS (from this repo's SDL)\n\
                 The fields below are this service's GraphQL schema root fields. If a function in \
                 this file resolves one of them, emit a `graphql_operations` entry linking the \
                 resolver function to its `kind`/`field` and its return type. A function that \
                 RETURNS a field's value is its resolver even when the return is wrapped (Promise, \
                 a response envelope, an async iterator) — always link it. ONLY for a listed field \
                 that NO function in this file returns, emit an entry with just `kind`/`field` and \
                 set `backing_type_symbol` (+ `backing_type_source`) to a co-located type that \
                 declares the field's response shape (leave `resolver_function` null; unwrap \
                 list/`[]` wrappers to the bare element type, e.g. `Order` for `[Order!]!`).\n{}\n",
                graphql_producer_hints
                    .iter()
                    .map(|line| format!("- {}", line))
                    .collect::<Vec<_>>()
                    .join("\n")
            )
        };

        // GraphQL consumer context (#268 — the consumer mirror of the producer
        // section above): document consumers the deterministic pass
        // (`TaggedTplVisitor::capture_request_call`) could NOT anchor because
        // there was no explicit call-site generic. Repo-global and stable
        // across every file in the scan, same caching rationale as
        // `graphql_producers_section` — an empty section contributes zero
        // bytes so a non-GraphQL (or fully-anchored) prompt stays byte-for-byte
        // identical to before.
        let graphql_consumers_section = if graphql_consumer_hints.is_empty() {
            String::new()
        } else {
            format!(
                "\n### GRAPHQL DOCUMENT CONSUMERS WITH NO EXPLICIT RESULT TYPE\n\
                 The operations below are executable GraphQL documents (`gql`/`graphql` tagged \
                 templates) this repo consumes whose result type has NO explicit call-site generic \
                 (e.g. `client.request<T>(DOC)`) anywhere in the codebase. For each one listed below \
                 that belongs to the file being analyzed, if a type declared or imported in THIS file \
                 describes the operation's RESULT shape, emit a `graphql_consumer_locates` entry with \
                 its `kind`/`field` and set `result_type_symbol` (+ `result_type_source`) to that \
                 type. NEVER use a request/variables type — only the type describing the data the \
                 operation returns. If you are not confident which type is co-located, omit the entry \
                 entirely rather than guessing.\n{}\n",
                graphql_consumer_hints
                    .iter()
                    .map(|line| format!("- {}", line))
                    .collect::<Vec<_>>()
                    .join("\n")
            )
        };

        // Imported HTTP wrapper definitions (#369 — cross-file wrapper-site
        // resolution): same-repo modules this file imports whose exported
        // functions perform the actual HTTP request. Without their source the
        // model cannot know a call like `apiRequest("GET", "/things")` is an
        // outbound HTTP call, or what base path the wrapper prepends. Empty
        // for files with no such imports, contributing zero bytes so every
        // existing prompt stays byte-for-byte identical (cache-safe).
        let wrapper_context_section = if wrapper_context.is_empty() {
            String::new()
        } else {
            format!(
                "\n### IMPORTED HTTP WRAPPER DEFINITIONS (same-repo modules imported by this file)\n\
                 The source below defines HTTP request wrapper function(s) that live in OTHER \
                 files of this repo and are IMPORTED by the file being analyzed. A call in THIS \
                 file to one of these imported wrappers (directly, or via `.call(...)`/`.apply(...)`) \
                 is a real outbound HTTP data call happening at that call site. For each such call \
                 site, emit a data_call whose method and target are RESOLVED through the wrapper. \
                 The target MUST be the full request URL the wrapper builds: the wrapper's base \
                 (keep any `${{...}}` host/config interpolation verbatim) + the wrapper's path \
                 prefix + the site's path argument. Example: the wrapper's options carry baseURL \
                 `${{cfg.host}}/api/v1` and the site passes \"/things\" -> target \
                 `${{cfg.host}}/api/v1/things`. Emitting only the site's argument (\"/things\") \
                 or dropping the wrapper's path prefix is WRONG — always prepend the wrapper's \
                 full base. Take the method from the site's arguments when the wrapper \
                 parameterizes it. Report the site's own line numbers and call_expression_text. \
                 Do NOT report the wrapper's internal request line here — it belongs to the \
                 wrapper's own file.\n{}\n",
                wrapper_context.join("\n")
            )
        };

        // Web postMessage channel guidance (#372): emitted ONLY when this
        // file's candidates include a `.postMessage(...)` send or an
        // `addEventListener('message', …)` listener (the Signal-8 shapes).
        // The pubsub schema descriptions define topics as first-argument
        // strings; postMessage carries its topic inside the envelope, so the
        // mapping is taught here instead of in the (globally shared) schema
        // text — description edits there measurably perturb unrelated
        // messenger/broker extraction on flash-lite. Files without
        // postMessage candidates contribute zero bytes, so every existing
        // prompt stays byte-for-byte identical (cache-safe).
        let has_postmessage_candidates = candidate_hints
            .iter()
            .any(|h| h.contains(".postMessage [fn:") || h.contains(".addEventListener [fn:"));
        let postmessage_section = if !has_postmessage_candidates {
            String::new()
        } else {
            "\n### WEB POSTMESSAGE CHANNEL (candidates above include postMessage / 'message'-listener sites)\n\
             The browser postMessage channel is a pub/sub surface; extract pubsub_operations from \
             these candidate sites. A `.postMessage(...)` call whose message object carries a string \
             literal under an `action` or `type` key PUBLISHES that string as the topic \
             (`parent.postMessage({ action: 'doc-ready', data }, '*')` -> one operation, role \
             `publisher`, topic 'doc-ready'). A listener registered with \
             `addEventListener('message', handler)` SUBSCRIBES: each string-literal dispatch case \
             over that envelope key inside the handler (`case 'doc-ready':`) is one operation, role \
             `subscriber`, with that case's string as the topic — follow the handler function \
             reference to its body, and emit one operation per case. A postMessage call whose \
             message has no literal `action`/`type` key is a raw data transfer: emit nothing for \
             it. The DOM event name 'message' is never itself a topic — a catch-all listener whose \
             handler does not dispatch on envelope keys yields NO operations. For \
             `primary_type_symbol` use the payload's named type when evident (e.g. the declared \
             type of the callback receiving `event.data.data`), else null; `broker` is null.\n"
                .to_string()
        };

        // The guidance-derived front block, built on its own so the analyzer can
        // say how many leading bytes of the message it occupies. The cloud's
        // analysis cache keys those bytes as the guidance's ID rather than as
        // its text, so guidance that regenerates into different words under the
        // same id stops re-analysing every file in the repo
        // (carrick-cloud#871). Contiguous is the whole contract: everything the
        // guidance produced is in here, and nothing else is.
        let guidance_block = format!(
            r#"### ACTIVE PATTERNS (Derived from Framework Guidance)
{{
  "mount_patterns": [
    {}
  ],
  "endpoint_patterns": [
    {}
  ],
  "data_fetching_patterns": [
    {}
  ]
}}

### FRAMEWORK-SPECIFIC HINTS
{}
### FRAMEWORK-SPECIFIC PARSING NOTES
These notes are generated per-scan by the framework guidance layer and describe how to correctly extract endpoints, mounts, owners, and prefixes for the exact framework(s) detected in this repo. Read them carefully — they override any generic rule in the system prompt when they conflict.
{}
"#,
            mount_patterns,
            endpoint_patterns,
            data_patterns,
            guidance.triage_hints,
            guidance.parsing_notes
        );

        // Section order is load-bearing twice over. The guidance block above and
        // the two repo-global GraphQL sections below are byte-identical across
        // every file in a scan (one FrameworkGuidance is fetched once and
        // reused), so keeping them as a contiguous front block — before any
        // per-file content (candidates, imports, source) — lets Vertex's
        // cacheable request prefix extend past the systemInstruction to cover
        // them too. Per-file content stays last so it never breaks the prefix.
        // Do not interleave stable and per-file sections.
        //
        // The GraphQL sections sit AFTER the guidance rather than inside it so
        // the guidance bytes are one run at offset 0 (carrick-cloud#871). Both
        // are empty strings for a repo without an SDL, so a non-GraphQL prompt
        // is byte-for-byte what it was before the move.
        let text = format!(
            r#"{}{}{}
### CANDIDATE TARGETS (AST-Detected Hints)
{}

### CANDIDATE CONTEXT (Structured JSON)
{}  // Use these JSON blobs to decide method/path/consumer vs non-consumer. If missing path/method, set them to null.

### IMPORT TABLE (Do not hallucinate sources)
{}
{}{}
### FILE CONTENT (Path: {})
Lines are prefixed with line numbers. Use these numbers for *_expression_line fields.
{}```
{}
```

Analyze this file and return a JSON object with:
- "mounts": array of mount relationships found
- "endpoints": array of HTTP endpoint definitions found
- "data_calls": array of data fetching calls found
- "pubsub_operations": array of pub/sub publish/subscribe operations found

For each mount, include: line_number, parent_node, child_node, mount_path, import_source (null if local), pattern_matched

For each endpoint, include: candidate_id, line_number, owner_node, method, path, handler_name, pattern_matched,
response_expression_text, response_expression_line, payload_expression_text, payload_expression_line,
primary_type_symbol, type_import_source
  - Echo candidate_id from the candidate context
  - MUST emit response_expression_text: copy the EXACT payload subexpression (e.g., "users" from res.json(users), ctx.body = users, h.response(users), or return users). Emit null for payload-less handlers.
  - MUST emit response_expression_line: read the line number from the prefix in the source code (line where the payload subexpression appears)
  - For payload_expression_text: copy the EXACT expression for the request payload (e.g., "req.body")
  - For payload_expression_line: read the line number from the prefix

For each data_call, include: candidate_id, line_number, target, method (null if unknown), pattern_matched,
call_expression_text, call_expression_line, payload_expression_text, payload_expression_line,
primary_type_symbol, type_import_source
  - Echo candidate_id from the candidate context
  - MUST emit call_expression_text: copy the EXACT text of the fetch/axios/HTTP call (e.g., 'fetch("/api/users")')
  - MUST emit call_expression_line: read the line number from the prefix
  - For payload_expression_text: copy the EXACT payload argument text if detected; emit null when the call sends no payload
  - For payload_expression_line: read the line number from the prefix; null whenever payload_expression_text is null

For each pubsub_operation, include: topic, role, line_number, primary_type_symbol, type_import_source, broker, payload_expression_text, payload_expression_line
  - topic: the literal topic/channel/subject string (resolve a named const like TOPIC to its string literal)
  - role: "publisher" if the code SENDS a payload to a topic, "subscriber" if it REGISTERS a handler for a topic
  - line_number: read the line number from the prefix in the source code
  - primary_type_symbol: the DECODED application payload type (unwrap envelope/transport wrappers and wire types down to the inner named type); null if untyped
  - type_import_source: import path where primary_type_symbol is defined (from the import table), or null if local; null whenever primary_type_symbol is null
  - broker: the messaging library/transport if evident (e.g. "kafka"), else null
  - COMPLETENESS: the pub/sub candidates in CANDIDATE TARGETS are an exhaustive checklist. For EVERY candidate whose pattern is a publish/subscribe call, either emit a pubsub_operations entry (resolving same-file consts and `${{name}}:event` template topics to their literal string) or skip it ONLY because it is a request/response action invocation (e.g. .call / registerActionHandler / registerMethodActionHandlers) or its topic cannot be resolved to a literal. Never omit one because the file is long or the call site is late in the file.

Return ONLY the JSON object, no explanations."#,
            guidance_block,
            graphql_producers_section,
            graphql_consumers_section,
            candidates_section,
            candidate_contexts_section,
            imports_section,
            wrapper_context_section,
            postmessage_section,
            file_path,
            window_sentence,
            numbered_content
        );

        AnalysisPrompt {
            guidance_prefix_bytes: guidance_block.len(),
            text,
        }
    }

    /// Format pattern examples as JSON array items.
    fn format_patterns(
        &self,
        patterns: &[crate::agents::framework_guidance_agent::PatternExample],
    ) -> String {
        if patterns.is_empty() {
            return "// No patterns provided".to_string();
        }

        patterns
            .iter()
            .map(|p| {
                format!(
                    r#"    // {} ({}): {}
    "{}""#,
                    p.framework, p.description, p.pattern, p.pattern
                )
            })
            .collect::<Vec<_>>()
            .join(",\n")
    }

    /// Format the AST-derived imports grouped by source module with kind
    /// annotations. This is Move 3 (§9.3) in framework-coverage.md: richer
    /// per-file grounding so the LLM reads symbols against real imports
    /// rather than a pattern list.
    ///
    /// Format:
    /// ```text
    /// Imports resolved from the AST (grouped by source):
    ///   - From '@nestjs/common': Get, Post, Controller [named]
    ///   - From 'koa': Koa [default]
    ///   - From 'express': express [namespace]
    ///   - From './user.service': UserService [named]
    /// ```
    fn format_import_table(imported_symbols: &HashMap<String, ImportedSymbol>) -> String {
        if imported_symbols.is_empty() {
            return "No imports detected by AST; treat all symbols as local unless resolved in code.".to_string();
        }

        // Group by (source, kind). Named imports can batch per source;
        // default/namespace are one-per-source in practice but we handle it
        // uniformly for deterministic output.
        use std::collections::BTreeMap;
        let mut groups: BTreeMap<(String, &'static str), Vec<(String, String)>> = BTreeMap::new();
        for symbol in imported_symbols.values() {
            let kind_label = match symbol.kind {
                SymbolKind::Named => "named",
                SymbolKind::Default => "default",
                SymbolKind::Namespace => "namespace",
            };
            groups
                .entry((symbol.source.clone(), kind_label))
                .or_default()
                .push((symbol.local_name.clone(), symbol.imported_name.clone()));
        }

        // Stable per-group ordering by local name.
        for entries in groups.values_mut() {
            entries.sort();
        }

        let lines: Vec<String> = groups
            .iter()
            .map(|((source, kind_label), entries)| {
                let pretty: Vec<String> = entries
                    .iter()
                    .map(|(local, imported)| {
                        if local == imported {
                            local.clone()
                        } else {
                            // `import { Foo as Bar }` → Bar (as Foo)
                            format!("{local} (as {imported})")
                        }
                    })
                    .collect();
                format!(
                    "  - From '{source}': {names} [{kind_label}]",
                    names = pretty.join(", "),
                )
            })
            .collect();

        format!(
            "Imports resolved from the AST (grouped by source):\n{}\n\n\
             Use this table to interpret candidates. An identifier used in this file that appears above is the imported symbol from that module; an identifier NOT listed is either local to this file or globally available. Do NOT invent sources.",
            lines.join("\n"),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agents::framework_guidance_agent::PatternExample;
    use std::collections::HashMap;

    /// An index an older scanner wrote can carry `receiver_type`; no scanner
    /// states it now, and reading that index must still work.
    #[test]
    fn a_stored_receiver_type_source_still_reads() {
        let source: ResolutionSource = serde_json::from_str("\"receiver_type\"").unwrap();
        assert_eq!(source, ResolutionSource::ReceiverType);
    }

    fn endpoint_json(extra_fields: &str) -> String {
        format!(
            r#"{{
                "candidate_id": "span:1-2",
                "line_number": 5,
                "owner_node": "app",
                "method": "GET",
                "path": "/users",
                "handler_name": "anonymous",
                "pattern_matched": ".get(",
                "payload_expression_text": null,
                "payload_expression_line": null,
                "response_expression_text": null,
                "response_expression_line": null,
                "primary_type_symbol": null,
                "type_import_source": null{}
            }}"#,
            extra_fields
        )
    }

    fn data_call_json(extra_fields: &str) -> String {
        format!(
            r#"{{
                "candidate_id": "span:1-2",
                "line_number": 5,
                "target": "/api/users",
                "method": "GET",
                "pattern_matched": "fetch(",
                "payload_expression_text": null,
                "payload_expression_line": null,
                "primary_type_symbol": null,
                "type_import_source": null{}
            }}"#,
            extra_fields
        )
    }

    #[test]
    fn call_kind_absorbs_model_junk_instead_of_failing_the_file() {
        // An off-enum call_kind must degrade to None, not fail the whole file's
        // parse (which would drop every data call in the file); this is the
        // fail-closed behavior the field is meant to provide.
        for junk in ["internal-http", "INTERNAL_HTTP", "datastore", "", "???"] {
            let json = data_call_json(&format!(r#", "call_kind": "{}""#, junk));
            let call: DataCallResult = serde_json::from_str(&json)
                .unwrap_or_else(|e| panic!("junk {:?} failed the parse: {}", junk, e));
            assert_eq!(
                call.call_kind,
                crate::operation::CallKind::parse_lenient(junk),
                "junk {:?}",
                junk
            );
        }
        // Non-string JSON values degrade to None the same way.
        for junk in ["0", "false", "{}", "[\"sdk\"]"] {
            let json = data_call_json(&format!(r#", "call_kind": {}"#, junk));
            let call: DataCallResult = serde_json::from_str(&json)
                .unwrap_or_else(|e| panic!("non-string {:?} failed the parse: {}", junk, e));
            assert_eq!(call.call_kind, None, "non-string {:?}", junk);
        }
        // Valid wire values still parse.
        let json = data_call_json(r#", "call_kind": "sdk""#);
        let call: DataCallResult = serde_json::from_str(&json).unwrap();
        assert_eq!(call.call_kind, Some(crate::operation::CallKind::Sdk));
    }

    #[test]
    fn emission_style_deserializes_wire_values() {
        for (wire, expected) in [
            ("imperative-send", EmissionStyle::ImperativeSend),
            ("return-value", EmissionStyle::ReturnValue),
            ("no-payload", EmissionStyle::NoPayload),
        ] {
            let json = endpoint_json(&format!(r#", "emission_style": "{}""#, wire));
            let endpoint: EndpointResult = serde_json::from_str(&json).unwrap();
            assert_eq!(endpoint.emission_style, Some(expected), "wire {}", wire);
        }
    }

    #[test]
    fn emission_style_absorbs_model_junk_instead_of_failing_the_file() {
        // One off-enum string must not fail deserialization of the whole
        // FileAnalysisResult (which would drop every endpoint in the file).
        for junk in ["return_value", "Imperative-Send", "NO PAYLOAD", "", "???"] {
            let json = endpoint_json(&format!(r#", "emission_style": "{}""#, junk));
            let endpoint: EndpointResult = serde_json::from_str(&json)
                .unwrap_or_else(|e| panic!("junk {:?} failed the parse: {}", junk, e));
            let expected = EmissionStyle::parse_lenient(junk);
            assert_eq!(endpoint.emission_style, expected, "junk {:?}", junk);
        }
        // Non-string JSON values degrade to None the same way.
        for junk in ["0", "false", "{}", "[\"return-value\"]"] {
            let json = endpoint_json(&format!(r#", "emission_style": {}"#, junk));
            let endpoint: EndpointResult = serde_json::from_str(&json)
                .unwrap_or_else(|e| panic!("non-string {:?} failed the parse: {}", junk, e));
            assert_eq!(endpoint.emission_style, None, "non-string {:?}", junk);
        }
        // Lenient parsing still recovers obvious separator/case variants.
        assert_eq!(
            EmissionStyle::parse_lenient("return_value"),
            Some(EmissionStyle::ReturnValue)
        );
        assert_eq!(EmissionStyle::parse_lenient("???"), None);

        // Missing and null both map to None.
        for json in [
            endpoint_json(""),
            endpoint_json(r#", "emission_style": null"#),
        ] {
            let endpoint: EndpointResult = serde_json::from_str(&json).unwrap();
            assert_eq!(endpoint.emission_style, None);
        }
    }

    #[test]
    fn sanitize_downgrades_contradictory_no_payload_to_imperative_send() {
        let json = endpoint_json(r#", "emission_style": "no-payload""#);
        let mut endpoint: EndpointResult = serde_json::from_str(&json).unwrap();
        endpoint.response_expression_text = Some("users".to_string());
        endpoint.response_expression_line = Some(6);
        let mut result = FileAnalysisResult {
            graphql_consumer_locates: vec![],
            mounts: vec![],
            endpoints: vec![endpoint],
            data_calls: vec![],
            graphql_operations: vec![],
            pubsub_operations: vec![],
            dispatch_tables: Vec::new(),
        };

        FileAnalyzerAgent::sanitize_result(&mut result);

        assert_eq!(
            result.endpoints[0].emission_style,
            Some(EmissionStyle::ImperativeSend),
            "a contradicted no-payload claim must not discard a recoverable contract"
        );

        // An honest no-payload claim (null expression) is left alone.
        let json = endpoint_json(r#", "emission_style": "no-payload""#);
        let endpoint: EndpointResult = serde_json::from_str(&json).unwrap();
        let mut result = FileAnalysisResult {
            graphql_consumer_locates: vec![],
            mounts: vec![],
            endpoints: vec![endpoint],
            data_calls: vec![],
            graphql_operations: vec![],
            pubsub_operations: vec![],
            dispatch_tables: Vec::new(),
        };
        FileAnalyzerAgent::sanitize_result(&mut result);
        assert_eq!(
            result.endpoints[0].emission_style,
            Some(EmissionStyle::NoPayload)
        );
    }

    fn create_test_guidance() -> FrameworkGuidance {
        FrameworkGuidance {
            mount_patterns: vec![
                PatternExample {
                    pattern: ".use(".to_string(),
                    description: "Mount middleware or router".to_string(),
                    framework: "express".to_string(),
                },
                PatternExample {
                    pattern: ".register(".to_string(),
                    description: "Register plugin or router".to_string(),
                    framework: "fastify".to_string(),
                },
            ],
            endpoint_patterns: vec![
                PatternExample {
                    pattern: ".get(".to_string(),
                    description: "GET endpoint".to_string(),
                    framework: "express".to_string(),
                },
                PatternExample {
                    pattern: ".post(".to_string(),
                    description: "POST endpoint".to_string(),
                    framework: "express".to_string(),
                },
            ],
            middleware_patterns: vec![],
            data_fetching_patterns: vec![
                PatternExample {
                    pattern: "fetch(".to_string(),
                    description: "Fetch API call".to_string(),
                    framework: "native".to_string(),
                },
                PatternExample {
                    pattern: "axios.".to_string(),
                    description: "Axios HTTP call".to_string(),
                    framework: "axios".to_string(),
                },
            ],
            triage_hints: "Look for router.use() for mounts, router.get/post/etc for endpoints"
                .to_string(),
            parsing_notes: "Express uses chained methods".to_string(),
            guidance_key: None,
        }
    }

    #[test]
    fn test_file_analysis_result_default() {
        let result = FileAnalysisResult::default();
        assert!(result.mounts.is_empty());
        assert!(result.endpoints.is_empty());
        assert!(result.data_calls.is_empty());
    }

    #[test]
    fn test_mount_result_serialization() {
        let mount = MountResult {
            line_number: 10,
            parent_node: "app".to_string(),
            child_node: "userRouter".to_string(),
            mount_path: "/users".to_string(),
            import_source: Some("./routes/users".to_string()),
            pattern_matched: ".use(".to_string(),
        };

        let json = serde_json::to_string(&mount).unwrap();
        assert!(json.contains("parent_node"));
        assert!(json.contains("import_source"));
        assert!(json.contains("./routes/users"));

        let deserialized: MountResult = serde_json::from_str(&json).unwrap();
        assert_eq!(deserialized.parent_node, "app");
        assert_eq!(
            deserialized.import_source,
            Some("./routes/users".to_string())
        );
    }

    #[test]
    fn test_endpoint_result_serialization() {
        let endpoint = EndpointResult {
            handler_declaration_line: None,
            registration_literal: None,
            view_module: false,
            candidate_id: "span:100-140".to_string(),
            line_number: 15,
            owner_node: "router".to_string(),
            method: "GET".to_string(),
            path: "/users/:id".to_string(),
            handler_name: "getUserById".to_string(),
            pattern_matched: ".get(".to_string(),
            call_expression_span_start: None,
            call_expression_span_end: None,
            payload_expression_text: None,
            payload_expression_line: None,
            response_expression_text: None,
            response_expression_line: None,
            emission_style: None,
            primary_type_symbol: Some("User".to_string()),
            type_import_source: Some("./types/user".to_string()),
            resolution_source: None,
            dispatch: None,
        };

        let json = serde_json::to_string(&endpoint).unwrap();
        assert!(json.contains("owner_node"));
        assert!(json.contains("GET"));

        let deserialized: EndpointResult = serde_json::from_str(&json).unwrap();
        assert_eq!(deserialized.method, "GET");
        assert_eq!(deserialized.handler_name, "getUserById");
    }

    #[test]
    fn test_data_call_result_serialization() {
        let data_call = DataCallResult {
            call_kind: None,
            candidate_id: "span:200-260".to_string(),
            line_number: 25,
            target: "https://api.example.com/data".to_string(),
            method: Some("POST".to_string()),
            pattern_matched: "fetch(".to_string(),
            call_expression_span_start: None,
            call_expression_span_end: None,
            call_expression_text: None,
            call_expression_line: None,
            payload_expression_text: None,
            payload_expression_line: None,
            primary_type_symbol: Some("Comment".to_string()),
            type_import_source: None,

            loopback_default_url: None,
            base: None,
            consumers_not_resolved: None,
            resolution_source: None,
            dispatch: None,
            reaches_request: None,
            body_literals: Default::default(),
            library_semantics: Vec::new(),
            at_caller: false,
            call_body: None,
            static_asset: None,
            request_line: None,
            holds_transport: false,
            wrapper_own_value: false,
        };

        let json = serde_json::to_string(&data_call).unwrap();
        assert!(json.contains("target"));
        assert!(json.contains("POST"));

        let deserialized: DataCallResult = serde_json::from_str(&json).unwrap();
        assert_eq!(deserialized.target, "https://api.example.com/data");
        assert_eq!(deserialized.method, Some("POST".to_string()));
    }

    #[test]
    fn test_sanitize_result_filters_placeholders() {
        let mut result = FileAnalysisResult {
            graphql_consumer_locates: vec![],
            mounts: vec![],
            endpoints: vec![EndpointResult {
                handler_declaration_line: None,
                registration_literal: None,
                view_module: false,
                candidate_id: "span:10-50".to_string(),
                line_number: 1,
                owner_node: "app".to_string(),
                method: "GET".to_string(),
                path: "/test".to_string(),
                handler_name: "handler".to_string(),
                pattern_matched: ".get(".to_string(),
                call_expression_span_start: None,
                call_expression_span_end: None,
                payload_expression_text: None,
                payload_expression_line: None,
                response_expression_text: None,
                response_expression_line: None,
                emission_style: None,
                primary_type_symbol: Some("-".to_string()),
                type_import_source: Some(".repo-a_types.ts".to_string()),
                resolution_source: None,
                dispatch: None,
            }],
            data_calls: vec![DataCallResult {
                call_kind: None,
                candidate_id: "span:60-120".to_string(),
                line_number: 2,
                target: "https://example.com".to_string(),
                method: Some("  POST  ".to_string()),
                pattern_matched: "fetch(".to_string(),
                call_expression_span_start: None,
                call_expression_span_end: None,
                call_expression_text: None,
                call_expression_line: None,
                payload_expression_text: None,
                payload_expression_line: None,
                primary_type_symbol: Some("NULL".to_string()),
                type_import_source: Some("bad import (oops)".to_string()),

                loopback_default_url: None,
                base: None,
                consumers_not_resolved: None,
                resolution_source: None,
                dispatch: None,
                reaches_request: None,
                body_literals: Default::default(),
                library_semantics: Vec::new(),
                at_caller: false,
                call_body: None,
                static_asset: None,
                request_line: None,
                holds_transport: false,
                wrapper_own_value: false,
            }],
            graphql_operations: vec![],
            pubsub_operations: vec![],
            dispatch_tables: Vec::new(),
        };

        let dropped_suspicious = FileAnalyzerAgent::sanitize_result(&mut result);
        assert!(dropped_suspicious);

        let endpoint = &result.endpoints[0];
        assert!(endpoint.primary_type_symbol.is_none());
        assert!(endpoint.type_import_source.is_none());

        let data_call = &result.data_calls[0];
        assert_eq!(data_call.method, Some("POST".to_string()));
        assert!(data_call.primary_type_symbol.is_none());
        assert!(data_call.type_import_source.is_none());
    }

    #[test]
    fn sanitize_normalizes_pubsub_payload_locators() {
        let op = |text: Option<&str>, line: Option<i32>| PubsubOperation {
            topic: "itemArchived".to_string(),
            role: Some(crate::operation::PubsubRole::Subscriber),
            line_number: 13,
            primary_type_symbol: None,
            type_import_source: None,
            broker: None,
            payload_expression_text: text.map(String::from),
            payload_expression_line: line,
            backfilled: false,
        };
        let mut result = FileAnalysisResult {
            pubsub_operations: vec![
                // Arrow-param-list parens stripped (the measured 12/20 shape).
                op(Some("(decision)"), Some(36)),
                op(Some("({ time, item })"), Some(13)),
                // Non-enclosing parens untouched.
                op(Some("(a).b(c)"), Some(1)),
                // Null-like text nulls the pair; line-only never survives alone.
                op(Some("null"), Some(5)),
                op(None, Some(7)),
                // Non-positive line dropped, text kept.
                op(Some("payload"), Some(0)),
            ],
            ..Default::default()
        };
        FileAnalyzerAgent::sanitize_result(&mut result);
        let texts: Vec<Option<&str>> = result
            .pubsub_operations
            .iter()
            .map(|o| o.payload_expression_text.as_deref())
            .collect();
        let lines: Vec<Option<i32>> = result
            .pubsub_operations
            .iter()
            .map(|o| o.payload_expression_line)
            .collect();
        assert_eq!(
            texts,
            vec![
                Some("decision"),
                Some("{ time, item }"),
                Some("(a).b(c)"),
                None,
                None,
                Some("payload"),
            ]
        );
        assert_eq!(lines, vec![Some(36), Some(13), Some(1), None, None, None]);
    }

    /// carrick#1626: every op read from JSON is the model's (the analyzer's
    /// answer, the analysis cache, a resumed job). The scanner's backfill
    /// marker is never read from the payload nor written to it, so a cached
    /// answer stays byte-identical and cannot claim a row is the scanner's.
    #[test]
    fn a_pubsub_op_read_from_json_is_the_models() {
        let op: PubsubOperation = serde_json::from_value(serde_json::json!({
            "topic": "orders.created",
            "role": "publisher",
            "line_number": 3,
            "backfilled": true
        }))
        .expect("a pub/sub op reads");
        assert!(!op.backfilled);
        let written = serde_json::to_value(&op).expect("a pub/sub op writes");
        assert!(written.get("backfilled").is_none(), "{written}");
    }

    #[test]
    fn sanitize_drops_pubsub_ops_with_null_like_topic() {
        let pubsub_op = |topic: &str| PubsubOperation {
            topic: topic.to_string(),
            role: Some(crate::operation::PubsubRole::Publisher),
            line_number: 1,
            primary_type_symbol: None,
            type_import_source: None,
            broker: None,
            payload_expression_text: None,
            payload_expression_line: None,
            backfilled: false,
        };

        let mut result = FileAnalysisResult {
            pubsub_operations: vec![
                pubsub_op("null"),
                pubsub_op("+null"),
                pubsub_op("-null"),
                pubsub_op("undefined"),
                pubsub_op(""),
                pubsub_op("  -  "),
                pubsub_op("  orders.created  "),
            ],
            ..Default::default()
        };

        FileAnalyzerAgent::sanitize_result(&mut result);

        // Only the real topic survives, and it is trimmed.
        assert_eq!(result.pubsub_operations.len(), 1);
        assert_eq!(result.pubsub_operations[0].topic, "orders.created");
    }

    #[test]
    fn test_file_analysis_result_serialization() {
        let result = FileAnalysisResult {
            graphql_consumer_locates: vec![],
            mounts: vec![MountResult {
                line_number: 5,
                parent_node: "app".to_string(),
                child_node: "apiRouter".to_string(),
                mount_path: "/api".to_string(),
                import_source: Some("./api".to_string()),
                pattern_matched: ".use(".to_string(),
            }],
            endpoints: vec![EndpointResult {
                handler_declaration_line: None,
                registration_literal: None,
                view_module: false,
                candidate_id: "span:80-120".to_string(),
                line_number: 10,
                owner_node: "router".to_string(),
                method: "GET".to_string(),
                path: "/health".to_string(),
                handler_name: "healthCheck".to_string(),
                pattern_matched: ".get(".to_string(),
                call_expression_span_start: None,
                call_expression_span_end: None,
                payload_expression_text: None,
                payload_expression_line: None,
                response_expression_text: None,
                response_expression_line: None,
                emission_style: None,
                primary_type_symbol: None,
                type_import_source: None,
                resolution_source: None,
                dispatch: None,
            }],
            data_calls: vec![],
            graphql_operations: vec![],
            pubsub_operations: vec![],
            dispatch_tables: Vec::new(),
        };

        let json = serde_json::to_string(&result).unwrap();
        assert!(json.contains("mounts"));
        assert!(json.contains("endpoints"));
        assert!(json.contains("data_calls"));

        let deserialized: FileAnalysisResult = serde_json::from_str(&json).unwrap();
        assert_eq!(deserialized.mounts.len(), 1);
        assert_eq!(deserialized.endpoints.len(), 1);
        assert!(deserialized.data_calls.is_empty());
    }

    #[test]
    fn graphql_operations_deserialize_from_model_shape() {
        // The exact wire shape the file-analyzer emits for a GraphQL resolver.
        let json = r#"{
            "mounts": [],
            "endpoints": [],
            "data_calls": [],
            "graphql_operations": [
                {
                    "kind": "query",
                    "field": "order",
                    "resolver_function": "resolveOrder",
                    "resolver_line": 38,
                    "primary_type_symbol": "ApiResponse",
                    "type_import_source": null
                }
            ]
        }"#;

        let result: FileAnalysisResult = serde_json::from_str(json).unwrap();
        assert_eq!(result.graphql_operations.len(), 1);
        let op = &result.graphql_operations[0];
        assert_eq!(op.kind, crate::operation::GraphqlOperationKind::Query);
        assert_eq!(op.field, "order");
        assert_eq!(op.resolver_function.as_deref(), Some("resolveOrder"));
        assert_eq!(op.resolver_line, Some(38));
        assert_eq!(op.primary_type_symbol.as_deref(), Some("ApiResponse"));
        assert_eq!(op.type_import_source, None);
    }

    #[test]
    fn graphql_operations_deserialize_resolverless_type_locate() {
        // #248: a resolver-less field the LLM locates by its backing type omits
        // resolver_function/resolver_line entirely and carries the type in the
        // dedicated backing_type_symbol. #[serde(default)] must yield None for the
        // missing resolver locators rather than failing the parse.
        let json = r#"{
            "mounts": [],
            "endpoints": [],
            "data_calls": [],
            "graphql_operations": [
                {
                    "kind": "query",
                    "field": "orders",
                    "backing_type_symbol": "Order",
                    "backing_type_source": null
                }
            ]
        }"#;

        let result: FileAnalysisResult = serde_json::from_str(json).unwrap();
        let op = &result.graphql_operations[0];
        assert_eq!(op.field, "orders");
        assert_eq!(op.resolver_function, None);
        assert_eq!(op.resolver_line, None);
        assert_eq!(op.primary_type_symbol, None);
        assert_eq!(op.backing_type_symbol.as_deref(), Some("Order"));
    }

    #[test]
    fn graphql_operations_default_empty_when_omitted() {
        // A non-GraphQL file omits graphql_operations entirely; #[serde(default)]
        // must yield an empty vec rather than failing the whole file's parse.
        let json = r#"{ "mounts": [], "endpoints": [], "data_calls": [] }"#;
        let result: FileAnalysisResult = serde_json::from_str(json).unwrap();
        assert!(result.graphql_operations.is_empty());

        // mutation / subscription wire values round-trip too.
        let json = r#"{
            "mounts": [], "endpoints": [], "data_calls": [],
            "graphql_operations": [
                { "kind": "mutation", "field": "createOrder", "resolver_function": "createOrder", "resolver_line": 7, "primary_type_symbol": null, "type_import_source": null },
                { "kind": "subscription", "field": "orderUpdated", "resolver_function": "orderUpdated", "resolver_line": 9, "primary_type_symbol": null, "type_import_source": null }
            ]
        }"#;
        let result: FileAnalysisResult = serde_json::from_str(json).unwrap();
        assert_eq!(
            result.graphql_operations[0].kind,
            crate::operation::GraphqlOperationKind::Mutation
        );
        assert_eq!(
            result.graphql_operations[1].kind,
            crate::operation::GraphqlOperationKind::Subscription
        );
    }

    #[test]
    fn pubsub_operations_deserialize_from_model_shape() {
        // The exact wire shape the file-analyzer emits for a pub/sub operation.
        let json = r#"{
            "mounts": [],
            "endpoints": [],
            "data_calls": [],
            "pubsub_operations": [
                {
                    "topic": "metrics.page_view",
                    "role": "subscriber",
                    "line_number": 5,
                    "primary_type_symbol": "PageViewEvent",
                    "type_import_source": "./types/events",
                    "broker": "redis"
                },
                {
                    "topic": "metrics.page_view",
                    "role": "publisher",
                    "line_number": 7,
                    "primary_type_symbol": null,
                    "type_import_source": null,
                    "broker": null
                }
            ]
        }"#;

        let result: FileAnalysisResult = serde_json::from_str(json).unwrap();
        assert_eq!(result.pubsub_operations.len(), 2);
        let sub = &result.pubsub_operations[0];
        assert_eq!(sub.topic, "metrics.page_view");
        assert_eq!(sub.role, Some(crate::operation::PubsubRole::Subscriber));
        assert_eq!(sub.line_number, 5);
        assert_eq!(sub.primary_type_symbol.as_deref(), Some("PageViewEvent"));
        assert_eq!(sub.type_import_source.as_deref(), Some("./types/events"));
        assert_eq!(sub.broker.as_deref(), Some("redis"));
        assert_eq!(
            result.pubsub_operations[1].role,
            Some(crate::operation::PubsubRole::Publisher)
        );
    }

    #[test]
    fn pubsub_operations_default_empty_and_role_absorbs_junk() {
        // A file with no pub/sub omits the array entirely; #[serde(default)]
        // yields an empty vec rather than failing the whole file's parse.
        let json = r#"{ "mounts": [], "endpoints": [], "data_calls": [] }"#;
        let result: FileAnalysisResult = serde_json::from_str(json).unwrap();
        assert!(result.pubsub_operations.is_empty());

        // An off-enum / non-string role degrades to None (lenient, like call_kind)
        // instead of failing the parse; the optional type/broker slots default.
        for junk in [
            r#""SUBSCRIBE""#,
            r#""listener""#,
            r#""""#,
            "0",
            "false",
            "{}",
        ] {
            let json = format!(
                r#"{{ "mounts": [], "endpoints": [], "data_calls": [],
                    "pubsub_operations": [
                        {{ "topic": "t", "role": {}, "line_number": 1 }}
                    ] }}"#,
                junk
            );
            let result: FileAnalysisResult = serde_json::from_str(&json)
                .unwrap_or_else(|e| panic!("junk role {:?} failed the parse: {}", junk, e));
            assert_eq!(result.pubsub_operations[0].role, None, "junk {:?}", junk);
            assert_eq!(result.pubsub_operations[0].primary_type_symbol, None);
            assert_eq!(result.pubsub_operations[0].broker, None);
        }
    }

    #[test]
    fn test_format_patterns_empty() {
        let agent = FileAnalyzerAgent::new(AgentService::new());
        let result = agent.format_patterns(&[]);
        assert_eq!(result, "// No patterns provided");
    }

    #[test]
    fn test_format_patterns_with_items() {
        let agent = FileAnalyzerAgent::new(AgentService::new());
        let patterns = vec![
            PatternExample {
                pattern: ".get(".to_string(),
                description: "GET endpoint".to_string(),
                framework: "express".to_string(),
            },
            PatternExample {
                pattern: ".post(".to_string(),
                description: "POST endpoint".to_string(),
                framework: "express".to_string(),
            },
        ];

        let result = agent.format_patterns(&patterns);
        assert!(result.contains(".get("));
        assert!(result.contains(".post("));
        assert!(result.contains("express"));
        assert!(result.contains("GET endpoint"));
    }

    #[test]
    fn test_build_user_message() {
        let agent = FileAnalyzerAgent::new(AgentService::new());
        let guidance = create_test_guidance();
        let file_content = r#"
import express from 'express';
const app = express();
app.get('/health', (req, res) => res.json({ status: 'ok' }));
"#;

        let message = agent
            .build_user_message("test.ts", file_content, &guidance)
            .text;

        assert!(message.contains("ACTIVE PATTERNS"));
        assert!(message.contains("mount_patterns"));
        assert!(message.contains("endpoint_patterns"));
        assert!(message.contains("data_fetching_patterns"));
        assert!(message.contains("test.ts"));
        assert!(message.contains("express"));
    }

    #[test]
    fn build_user_message_instructs_pubsub_operations() {
        // The response schema requires `pubsub_operations`, so the message must
        // also teach it: with no instruction (and nothing in the system prompt)
        // the lite model omitted the array in 9/12 harness runs on the
        // corpus-2 Kafka subscriber, silently dropping every pub/sub op in the
        // file. Instruction and schema were each independently sufficient in
        // the paired harness experiment (12/12 emission); both ship together.
        let agent = FileAnalyzerAgent::new(AgentService::new());
        let guidance = create_test_guidance();

        let message = agent
            .build_user_message("test.ts", "const x = 1;", &guidance)
            .text;

        assert!(message.contains(
            "- \"pubsub_operations\": array of pub/sub publish/subscribe operations found"
        ));
        assert!(message.contains("For each pubsub_operation, include: topic, role, line_number"));
        assert!(
            message.contains("resolve a named const like TOPIC to its string literal"),
            "topic instruction must teach const-reference resolution"
        );
    }

    fn named(local: &str, source: &str) -> ImportedSymbol {
        ImportedSymbol {
            local_name: local.to_string(),
            imported_name: local.to_string(),
            source: source.to_string(),
            kind: SymbolKind::Named,
        }
    }

    fn default_import(local: &str, source: &str) -> ImportedSymbol {
        ImportedSymbol {
            local_name: local.to_string(),
            imported_name: local.to_string(),
            source: source.to_string(),
            kind: SymbolKind::Default,
        }
    }

    fn namespace_import(local: &str, source: &str) -> ImportedSymbol {
        ImportedSymbol {
            local_name: local.to_string(),
            imported_name: local.to_string(),
            source: source.to_string(),
            kind: SymbolKind::Namespace,
        }
    }

    /// #369: the wrapper-context section appears exactly when context is
    /// supplied, and an empty context leaves the message byte-identical to
    /// the pre-#369 shape (the cache-safety contract of every optional
    /// section).
    #[test]
    fn test_wrapper_context_section_present_iff_supplied() {
        let agent = FileAnalyzerAgent::new(AgentService::new());
        let guidance = create_test_guidance();
        let file_content = r#"import { apiRequest } from "./GenericFunctions";
const r = await apiRequest.call(this, "GET", "/webhooks", {});"#;

        let without = agent
            .build_user_message_with_candidates(
                "node.ts",
                file_content,
                &guidance,
                &[],
                &[],
                &HashMap::new(),
                &[],
                &[],
                &[],
            )
            .text;
        assert!(!without.contains("IMPORTED HTTP WRAPPER DEFINITIONS"));

        let wrapper = vec![
            "--- wrapper module: nodes/GenericFunctions.ts ---\nexport async function apiRequest(method, resource) { /* baseURL: `${credentials.host}/api/v1` */ }".to_string(),
        ];
        let with = agent
            .build_user_message_with_candidates(
                "node.ts",
                file_content,
                &guidance,
                &[],
                &[],
                &HashMap::new(),
                &[],
                &[],
                &wrapper,
            )
            .text;
        assert!(with.contains("### IMPORTED HTTP WRAPPER DEFINITIONS"));
        assert!(with.contains("wrapper module: nodes/GenericFunctions.ts"));
        // The section sits in the per-file zone: after the import table,
        // before the file content (cache-prefix invariant).
        let sec = with.find("### IMPORTED HTTP WRAPPER DEFINITIONS").unwrap();
        assert!(with.find("### IMPORT TABLE").unwrap() < sec);
        assert!(sec < with.find("### FILE CONTENT").unwrap());
    }

    /// #372: the postMessage-channel section appears exactly when a Signal-8
    /// candidate (`.postMessage` / `.addEventListener` on a 'message' event)
    /// is among the hints; any other candidate mix leaves the message
    /// byte-identical to the pre-#372 shape (cache-safety contract).
    #[test]
    fn test_postmessage_section_present_iff_candidates_match() {
        let agent = FileAnalyzerAgent::new(AgentService::new());
        let guidance = create_test_guidance();
        let file_content = r#"window.parent.postMessage({ action: 'done' }, '*');"#;

        let http_only = vec![
            "- Candidate span:0-10: Line 1 (span 0-10) fetch [fn: <module>] [path: '/x'] - `fetch('/x')`"
                .to_string(),
        ];
        let without = agent
            .build_user_message_with_candidates(
                "page.tsx",
                file_content,
                &guidance,
                &http_only,
                &[],
                &HashMap::new(),
                &[],
                &[],
                &[],
            )
            .text;
        assert!(!without.contains("WEB POSTMESSAGE CHANNEL"));

        let pm = vec![
            "- Candidate span:0-10: Line 1 (span 0-10) window.postMessage [fn: notify] [path: <path unavailable>] - `window.parent.postMessage(`"
                .to_string(),
        ];
        let with = agent
            .build_user_message_with_candidates(
                "page.tsx",
                file_content,
                &guidance,
                &pm,
                &[],
                &HashMap::new(),
                &[],
                &[],
                &[],
            )
            .text;
        assert!(with.contains("### WEB POSTMESSAGE CHANNEL"));
        // Listener-shape hints gate it too.
        let listener = vec![
            "- Candidate span:0-10: Line 1 (span 0-10) window.addEventListener [fn: mount] [path: <path unavailable>] - `window.addEventListener('message', handleMessage);`"
                .to_string(),
        ];
        let with_listener = agent
            .build_user_message_with_candidates(
                "sdk.ts",
                file_content,
                &guidance,
                &listener,
                &[],
                &HashMap::new(),
                &[],
                &[],
                &[],
            )
            .text;
        assert!(with_listener.contains("### WEB POSTMESSAGE CHANNEL"));
        // Per-file zone: after the import table, before the file content.
        let sec = with.find("### WEB POSTMESSAGE CHANNEL").unwrap();
        assert!(with.find("### IMPORT TABLE").unwrap() < sec);
        assert!(sec < with.find("### FILE CONTENT").unwrap());
    }

    #[test]
    fn test_build_user_message_includes_import_table_and_candidates() {
        let agent = FileAnalyzerAgent::new(AgentService::new());
        let guidance = create_test_guidance();
        let file_content = r#"
import { User } from './types';
const data = await fetch('/api/users').then(resp => resp.json());
"#;

        let candidates = vec!["- Line 3: fetch(...) - `fetch('/api/users')`".to_string()];
        let candidate_contexts: Vec<String> =
            vec![r#"{"line":3,"callee":"fetch","path":"/api/users","fn":"getData"}"#.to_string()];
        let mut imported = HashMap::new();
        imported.insert("User".to_string(), named("User", "./types"));
        imported.insert("useUsers".to_string(), named("useUsers", "../hooks"));

        let message = agent
            .build_user_message_with_candidates(
                "test.ts",
                file_content,
                &guidance,
                &candidates,
                &candidate_contexts,
                &imported,
                &[],
                &[],
                &[],
            )
            .text;

        assert!(message.contains("IMPORT TABLE"));
        // Grouped-by-source format: "From './types': User [named]".
        assert!(
            message.contains("From './types': User [named]"),
            "expected grouped import line, got: {message}"
        );
        assert!(message.contains("CANDIDATE TARGETS"));
        assert!(message.contains("Line 3"));
        assert!(message.contains("CANDIDATE CONTEXT"));
        assert!(message.contains("/api/users"));

        // Cache-prefix invariant (Vertex implicit caching): the per-scan-stable
        // guidance blocks must precede every per-file block, so the cacheable
        // request prefix can extend across them. A regression here silently
        // strands triage hints / parsing notes after per-file content, killing
        // the within-scan prefix cache. See the format! comment.
        // Key off the structural `### ` headers, not bare phrases: a phrase like
        // "IMPORT TABLE" can occur inside guidance text or file source, which would
        // make `find` match the wrong offset as the guidance evolves.
        let pos = |needle: &str| {
            message
                .find(needle)
                .unwrap_or_else(|| panic!("section `{needle}` missing from message:\n{message}"))
        };
        let last_stable = pos("### FRAMEWORK-SPECIFIC PARSING NOTES");
        for per_file in [
            "### CANDIDATE TARGETS",
            "### CANDIDATE CONTEXT",
            "### IMPORT TABLE",
            "### FILE CONTENT",
        ] {
            assert!(
                last_stable < pos(per_file),
                "stable guidance must precede per-file `{per_file}` for prefix caching"
            );
        }
    }

    // -----------------------------------------------------------------------
    // The guidance-block split (carrick-cloud#871)
    // -----------------------------------------------------------------------

    /// Guidance whose every field is a sentinel, so a test can say exactly
    /// which bytes of the prompt came from guidance and which did not.
    fn sentinel_guidance() -> FrameworkGuidance {
        FrameworkGuidance {
            mount_patterns: vec![PatternExample {
                pattern: "MOUNT_SENTINEL".to_string(),
                description: "d".to_string(),
                framework: "f".to_string(),
            }],
            endpoint_patterns: vec![PatternExample {
                pattern: "ENDPOINT_SENTINEL".to_string(),
                description: "d".to_string(),
                framework: "f".to_string(),
            }],
            middleware_patterns: vec![],
            data_fetching_patterns: vec![PatternExample {
                pattern: "FETCH_SENTINEL".to_string(),
                description: "d".to_string(),
                framework: "f".to_string(),
            }],
            triage_hints: "TRIAGE_SENTINEL".to_string(),
            parsing_notes: "NOTES_SENTINEL".to_string(),
            guidance_key: Some("k".repeat(64)),
        }
    }

    fn sentinel_prompt(
        graphql_producer_hints: &[String],
        guidance: &FrameworkGuidance,
    ) -> AnalysisPrompt {
        FileAnalyzerAgent::new(AgentService::new()).build_user_message_with_candidates(
            "src/routes/users.ts",
            "export const get = () => {};\n",
            guidance,
            &[],
            &[],
            &HashMap::new(),
            graphql_producer_hints,
            &[],
            &[],
        )
    }

    /// The bytes a repo without an SDL sees did not move when the GraphQL
    /// sections did. Every stored analysis entry is keyed on this text, so one
    /// stray newline here re-pays a full scan for every repo already indexed —
    /// which is the cost this change exists to avoid.
    #[test]
    fn the_prompt_a_non_graphql_repo_sees_is_byte_for_byte_what_it_was() {
        let prompt = sentinel_prompt(&[], &sentinel_guidance());
        let expected = "\n### FRAMEWORK-SPECIFIC HINTS\nTRIAGE_SENTINEL\n\
             ### FRAMEWORK-SPECIFIC PARSING NOTES\nThese notes are generated per-scan by the \
             framework guidance layer and describe how to correctly extract endpoints, mounts, \
             owners, and prefixes for the exact framework(s) detected in this repo. Read them \
             carefully — they override any generic rule in the system prompt when they conflict.\n\
             NOTES_SENTINEL\n\n### CANDIDATE TARGETS (AST-Detected Hints)\n";
        assert!(
            prompt.text.contains(expected),
            "the guidance-to-candidates seam moved:\n{}",
            prompt.text
        );
    }

    /// What `guidance_prefix_bytes` promises the cloud: everything the
    /// guidance produced is inside `[0, n)`, and nothing else is.
    #[test]
    fn the_guidance_prefix_holds_every_guidance_byte_and_no_others() {
        let prompt = sentinel_prompt(&[], &sentinel_guidance());
        let (block, body) = prompt.text.split_at(prompt.guidance_prefix_bytes);

        assert!(block.starts_with("### ACTIVE PATTERNS (Derived from Framework Guidance)"));
        for sentinel in [
            "MOUNT_SENTINEL",
            "ENDPOINT_SENTINEL",
            "FETCH_SENTINEL",
            "TRIAGE_SENTINEL",
            "NOTES_SENTINEL",
        ] {
            assert!(
                block.contains(sentinel),
                "{sentinel} is not in the guidance block"
            );
            assert!(
                !body.contains(sentinel),
                "{sentinel} leaked into the per-file body"
            );
        }
        assert!(
            body.starts_with("\n### CANDIDATE TARGETS (AST-Detected Hints)"),
            "the body should begin at the first per-file section, got:\n{body}"
        );
        // The per-file material has to be in the hashed body, or two different
        // files could share one cache entry.
        assert!(body.contains("### FILE CONTENT (Path: src/routes/users.ts)"));
    }

    /// The GraphQL sections are repo-global but not guidance, so they sit
    /// after the block, in the hashed body: a repo whose SDL changes must miss.
    #[test]
    fn the_graphql_sections_sit_after_the_guidance_block_not_inside_it() {
        let hints = vec!["query order: Order".to_string()];
        let prompt = sentinel_prompt(&hints, &sentinel_guidance());
        let (block, body) = prompt.text.split_at(prompt.guidance_prefix_bytes);

        assert!(!block.contains("### GRAPHQL SCHEMA PRODUCERS"));
        assert!(body.starts_with("\n### GRAPHQL SCHEMA PRODUCERS (from this repo's SDL)"));
        assert!(body.contains("- query order: Order"));
        // Still ahead of every per-file section, which is what the Vertex
        // prefix cache needs.
        let pos = |needle: &str| prompt.text.find(needle).expect(needle);
        assert!(pos("### GRAPHQL SCHEMA PRODUCERS") < pos("### CANDIDATE TARGETS"));
        assert!(pos("### CANDIDATE TARGETS") < pos("### FILE CONTENT"));
        // And the guidance block itself is unchanged by their presence: the
        // same guidance keys the same bytes whether or not the repo has an SDL.
        let plain = sentinel_prompt(&[], &sentinel_guidance());
        assert_eq!(block, &plain.text[..plain.guidance_prefix_bytes]);
    }

    /// The count is BYTES, and the cloud slices a utf-8 buffer at it. A
    /// character count would cut inside a character and drag guidance bytes
    /// into the hashed body — a silent miss for every file in the repo.
    #[test]
    fn the_prefix_is_a_byte_count_that_lands_on_a_character_boundary() {
        let mut guidance = sentinel_guidance();
        guidance.parsing_notes = "NOTES_SENTINEL: mise en œuvre, 日本語, ✅".to_string();
        let prompt = sentinel_prompt(&[], &guidance);

        assert!(
            prompt.text.is_char_boundary(prompt.guidance_prefix_bytes),
            "the offset must be a character boundary"
        );
        assert!(
            prompt.guidance_prefix_bytes
                > prompt.text[..prompt.guidance_prefix_bytes].chars().count(),
            "the fixture has to contain multi-byte characters to test anything"
        );
        let body = &prompt.text[prompt.guidance_prefix_bytes..];
        assert!(
            !body.contains("日本語"),
            "multi-byte guidance leaked into the body"
        );
        assert!(body.starts_with("\n### CANDIDATE TARGETS (AST-Detected Hints)"));
    }

    /// No guidance id, no split: the analyzer must not name a guidance entry
    /// it cannot identify, and the cloud keys the whole message instead.
    #[test]
    fn a_guidance_answer_with_no_id_still_builds_the_same_prompt() {
        let mut guidance = sentinel_guidance();
        guidance.guidance_key = None;
        let without = sentinel_prompt(&[], &guidance);
        let with = sentinel_prompt(&[], &sentinel_guidance());
        assert_eq!(without.text, with.text);
        assert_eq!(without.guidance_prefix_bytes, with.guidance_prefix_bytes);
    }

    #[test]
    fn build_user_message_includes_graphql_producers_when_hints_present() {
        let agent = FileAnalyzerAgent::new(AgentService::new());
        let guidance = create_test_guidance();
        let file_content = "export function resolveOrder() { return {}; }\n";
        let hints = vec![
            "query order: Order".to_string(),
            "mutation refundOrder: Order!".to_string(),
        ];

        let message = agent
            .build_user_message_with_candidates(
                "resolvers.ts",
                file_content,
                &guidance,
                &[],
                &[],
                &HashMap::new(),
                &hints,
                &[],
                &[],
            )
            .text;

        assert!(
            message.contains("### GRAPHQL SCHEMA PRODUCERS (from this repo's SDL)"),
            "expected GraphQL producers section, got:\n{message}"
        );
        assert!(
            message.contains("- query order: Order"),
            "expected formatted producer field line, got:\n{message}"
        );
        assert!(
            message.contains("- mutation refundOrder: Order!"),
            "expected second producer field line, got:\n{message}"
        );
        assert!(
            message.contains("graphql_operations"),
            "expected pointer to the graphql_operations output channel, got:\n{message}"
        );

        // The producer block is repo-global (stable across files), so it must sit
        // in the cacheable front block, before any per-file section.
        let pos = |needle: &str| {
            message
                .find(needle)
                .unwrap_or_else(|| panic!("section `{needle}` missing:\n{message}"))
        };
        assert!(
            pos("### GRAPHQL SCHEMA PRODUCERS (from this repo's SDL)") < pos("### FILE CONTENT"),
            "stable GraphQL producer block must precede per-file content for prefix caching"
        );
    }

    #[test]
    fn build_user_message_omits_graphql_producers_when_hints_empty() {
        let agent = FileAnalyzerAgent::new(AgentService::new());
        let guidance = create_test_guidance();
        let file_content = "const x = 1;\n";

        let message = agent
            .build_user_message_with_candidates(
                "plain.ts",
                file_content,
                &guidance,
                &[],
                &[],
                &HashMap::new(),
                &[],
                &[],
                &[],
            )
            .text;

        assert!(
            !message.contains("GRAPHQL SCHEMA PRODUCERS"),
            "GraphQL producers section must be absent when no hints are passed, got:\n{message}"
        );

        // Byte-identity guard (Vertex implicit prefix caching): an empty hint list
        // must contribute ZERO bytes to the assembled message — i.e. the prompt is
        // byte-for-byte what the pre-feature template produced. The pre-feature form
        // joined the triage hints directly to the PARSING NOTES header with a SINGLE
        // newline. A stray blank line here (the `{}\n{}` template bug Copilot flagged)
        // would shift the cacheable prefix and tank the within-scan cache hit rate.
        let triage_hints = &guidance.triage_hints;
        let pre_feature_join = format!(
            "### FRAMEWORK-SPECIFIC HINTS\n{triage_hints}\n### FRAMEWORK-SPECIFIC PARSING NOTES"
        );
        assert!(
            message.contains(&pre_feature_join),
            "empty hints must render the pre-feature single-newline join, got:\n{message}"
        );
        // And explicitly: no doubled blank line where the section would have gone.
        let doubled_join = format!(
            "### FRAMEWORK-SPECIFIC HINTS\n{triage_hints}\n\n### FRAMEWORK-SPECIFIC PARSING NOTES"
        );
        assert!(
            !message.contains(&doubled_join),
            "empty hints must NOT leave a doubled blank line before PARSING NOTES, got:\n{message}"
        );
    }

    /// #268: the consumer mirror of
    /// `build_user_message_includes_graphql_producers_when_hints_present` — a
    /// non-empty `graphql_consumer_hints` list renders the consumer section,
    /// formats each hint line, points at the `graphql_consumer_locates` output
    /// channel, and (being repo-global/stable) sits in the cacheable front
    /// block before any per-file content.
    #[test]
    fn build_user_message_includes_graphql_consumers_when_hints_present() {
        let agent = FileAnalyzerAgent::new(AgentService::new());
        let guidance = create_test_guidance();
        let file_content = "export interface OrderUpdate { id: string }\n";
        let hints = vec!["subscription|orderUpdated @ lib/graphql.ts".to_string()];

        let message = agent
            .build_user_message_with_candidates(
                "lib/graphql.ts",
                file_content,
                &guidance,
                &[],
                &[],
                &HashMap::new(),
                &[],
                &hints,
                &[],
            )
            .text;

        assert!(
            message.contains("### GRAPHQL DOCUMENT CONSUMERS WITH NO EXPLICIT RESULT TYPE"),
            "expected GraphQL consumers section, got:\n{message}"
        );
        assert!(
            message.contains("- subscription|orderUpdated @ lib/graphql.ts"),
            "expected formatted consumer hint line, got:\n{message}"
        );
        assert!(
            message.contains("graphql_consumer_locates"),
            "expected pointer to the graphql_consumer_locates output channel, got:\n{message}"
        );

        let pos = |needle: &str| {
            message
                .find(needle)
                .unwrap_or_else(|| panic!("section `{needle}` missing:\n{message}"))
        };
        assert!(
            pos("### GRAPHQL DOCUMENT CONSUMERS WITH NO EXPLICIT RESULT TYPE")
                < pos("### FILE CONTENT"),
            "stable GraphQL consumer block must precede per-file content for prefix caching"
        );
    }

    /// #268 mirror of `build_user_message_omits_graphql_producers_when_hints_empty`:
    /// an empty `graphql_consumer_hints` list must omit the section entirely and
    /// contribute zero bytes, preserving the pre-feature byte-identical prompt.
    #[test]
    fn build_user_message_omits_graphql_consumers_when_hints_empty() {
        let agent = FileAnalyzerAgent::new(AgentService::new());
        let guidance = create_test_guidance();
        let file_content = "const x = 1;\n";

        let message = agent
            .build_user_message_with_candidates(
                "plain.ts",
                file_content,
                &guidance,
                &[],
                &[],
                &HashMap::new(),
                &[],
                &[],
                &[],
            )
            .text;

        assert!(
            !message.contains("GRAPHQL DOCUMENT CONSUMERS"),
            "GraphQL consumers section must be absent when no hints are passed, got:\n{message}"
        );

        let triage_hints = &guidance.triage_hints;
        let pre_feature_join = format!(
            "### FRAMEWORK-SPECIFIC HINTS\n{triage_hints}\n### FRAMEWORK-SPECIFIC PARSING NOTES"
        );
        assert!(
            message.contains(&pre_feature_join),
            "empty hints must render the pre-feature single-newline join, got:\n{message}"
        );
    }

    #[test]
    fn test_format_import_table_groups_by_source_and_kind() {
        // Named imports from the same module batch together (NestJS style).
        let mut imports = HashMap::new();
        imports.insert("Get".to_string(), named("Get", "@nestjs/common"));
        imports.insert("Post".to_string(), named("Post", "@nestjs/common"));
        imports.insert(
            "Controller".to_string(),
            named("Controller", "@nestjs/common"),
        );
        imports.insert("Koa".to_string(), default_import("Koa", "koa"));
        imports.insert(
            "express".to_string(),
            namespace_import("express", "express"),
        );

        let out = FileAnalyzerAgent::format_import_table(&imports);
        // @nestjs/common should list all three named imports on one line, sorted.
        assert!(
            out.contains("From '@nestjs/common': Controller, Get, Post [named]"),
            "named imports should group & sort: {out}"
        );
        // Default & namespace annotated explicitly.
        assert!(
            out.contains("From 'koa': Koa [default]"),
            "default import annotation: {out}"
        );
        assert!(
            out.contains("From 'express': express [namespace]"),
            "namespace import annotation: {out}"
        );
    }

    #[test]
    fn test_format_import_table_aliased_named_import() {
        // `import { Foo as Bar } from 'mod'` — show both.
        let mut imports = HashMap::new();
        imports.insert(
            "Bar".to_string(),
            ImportedSymbol {
                local_name: "Bar".to_string(),
                imported_name: "Foo".to_string(),
                source: "mod".to_string(),
                kind: SymbolKind::Named,
            },
        );
        let out = FileAnalyzerAgent::format_import_table(&imports);
        assert!(
            out.contains("From 'mod': Bar (as Foo) [named]"),
            "aliased import should show `local (as imported)`: {out}"
        );
    }

    #[test]
    fn test_format_import_table_empty() {
        let imports = HashMap::new();
        let out = FileAnalyzerAgent::format_import_table(&imports);
        assert!(out.contains("No imports detected"));
    }

    // test_system_message_is_framework_agnostic was deleted: the system
    // prompt now lives in carrick-cloud/lambdas/file-analyzer/system_prompt.txt
    // and is no longer accessible from this Rust crate.

    /// The fingerprint has to answer "are these the same bytes the cloud would
    /// key on" — so equal messages share it and a single byte splits it. A
    /// digest that missed a one-byte change would report a cache-missing run
    /// as a matching one, which is the exact failure carrick#1220 chased.
    #[test]
    fn the_prompt_fingerprint_names_the_bytes() {
        let message = "### FILE CONTENT\nconst a = 1;\n";
        assert_eq!(prompt_fingerprint(message), prompt_fingerprint(message));
        assert_ne!(
            prompt_fingerprint(message),
            prompt_fingerprint("### FILE CONTENT\nconst a = 2;\n")
        );
        // A trailing byte is the drift a byte-size comparison is blindest to
        // when two files happen to share a length.
        assert_ne!(
            prompt_fingerprint(message),
            prompt_fingerprint(&format!("{message} "))
        );
        assert_eq!(prompt_fingerprint("").len(), 64, "hex sha256 is 64 chars");
    }

    /// The target is what a reader filters a run log on, so it is part of the
    /// diagnostic's contract with whoever is reading two logs side by side.
    #[test]
    fn the_fingerprint_target_is_the_documented_one() {
        assert_eq!(PROMPT_FINGERPRINT_TARGET, "carrick::prompt_fingerprint");
    }

    // -----------------------------------------------------------------------
    // The body a dispatched row is named by, with every optional section in it
    // (carrick#1332)
    // -----------------------------------------------------------------------

    /// A file that raises every optional section at once.
    ///
    /// `tests/bundle_row_id_golden_test.rs` pins the ids a real fixture
    /// dispatches, but a plain HTTP fixture renders five of this builder's
    /// sections as the EMPTY string — the GraphQL producer and consumer hints,
    /// the imported-wrapper sources, the postMessage block, and the non-empty
    /// branch of the candidate list and contexts. Every byte inside those
    /// branches could be rewritten and that golden would still pass. This is
    /// the body that covers them.
    fn every_section_prompt() -> AnalysisPrompt {
        let candidate_hints = vec![
            "- Candidate span:0-24: Line 1 (span 0-24) app.get [fn: mount] [path: /users] - \
             `app.get('/users', handler)`"
                .to_string(),
            // Gates the postMessage section, which keys off the hint text.
            "- Candidate span:25-60: Line 3 (span 25-60) parent.postMessage [fn: notify] \
             [path: <path unavailable>] - `parent.postMessage({ action: 'ready' }, '*')`"
                .to_string(),
        ];
        let candidate_contexts =
            vec![r#"{"candidate_id":"span:0-24","method":"GET","path":"/users"}"#.to_string()];
        let imported_symbols = HashMap::from([
            (
                "apiRequest".to_string(),
                ImportedSymbol {
                    local_name: "apiRequest".to_string(),
                    imported_name: "apiRequest".to_string(),
                    source: "../lib/http".to_string(),
                    kind: SymbolKind::Named,
                },
            ),
            (
                "Order".to_string(),
                ImportedSymbol {
                    local_name: "Order".to_string(),
                    imported_name: "OrderRecord".to_string(),
                    source: "./types".to_string(),
                    kind: SymbolKind::Named,
                },
            ),
        ]);

        FileAnalyzerAgent::new(AgentService::new()).build_user_message_with_candidates(
            "src/routes/orders.ts",
            "export const get = () => {};\nparent.postMessage({ action: 'ready' }, '*');\n",
            &sentinel_guidance(),
            &candidate_hints,
            &candidate_contexts,
            &imported_symbols,
            &["query order: Order".to_string()],
            &["query orderSummary: OrderSummary".to_string()],
            &["export async function apiRequest(method: string, path: string) {}".to_string()],
        )
    }

    /// The body of a prompt carrying every optional section, named the way a
    /// dispatched row names it.
    ///
    /// The digest is `sha256` of the bytes after the guidance prefix — exactly
    /// `analysis_job::body_id`, exactly what the cloud's analysis cache hashes,
    /// and exactly the `id` a job's answers come back under. A byte moved
    /// anywhere in one of these sections renames every prompt that carries it,
    /// so a job in flight misses on those rows and the model is asked the whole
    /// question over again (carrick#1248).
    ///
    /// A deliberate change updates this constant in the same PR, and the PR
    /// body says in-flight jobs will miss.
    #[test]
    fn the_body_with_every_optional_section_is_named_by_these_bytes() {
        let prompt = every_section_prompt();
        let id = crate::analysis_job::body_id(prompt.body());
        assert_eq!(
            id,
            "3dcb4efafcbd9c6e3cc0cb8e7e9b48080e2d57fb8eaa97e4dddf78b4373a70c9",
            "an optional prompt section moved; every dispatched row carrying it is renamed \
             and every answer already held for it is orphaned.\n\nIf that is deliberate, \
             this is the digest to check in:\n{id}\nBody was:\n{}",
            prompt.body()
        );
    }

    /// The golden above is only worth the sections it actually renders.
    ///
    /// Without this, dropping a section from `every_section_prompt` (or gating
    /// one behind an input the fixture stopped supplying) would leave the
    /// digest test green over a body that covers nothing — the failure mode
    /// where a test passes with the code it defends deleted.
    #[test]
    fn the_golden_body_really_carries_every_optional_section() {
        let body = every_section_prompt().text;
        for section in [
            "### GRAPHQL SCHEMA PRODUCERS",
            "### GRAPHQL DOCUMENT CONSUMERS WITH NO EXPLICIT RESULT TYPE",
            "### IMPORTED HTTP WRAPPER DEFINITIONS",
            "### WEB POSTMESSAGE CHANNEL",
            "### CANDIDATE TARGETS",
            "### CANDIDATE CONTEXT",
            "### IMPORT TABLE",
            "### FILE CONTENT",
        ] {
            assert!(
                body.contains(section),
                "the pinned body renders no `{section}`, so the digest defends nothing there"
            );
        }
        // And the branches, not just the headers: an empty candidate list and
        // an empty import table have their own wording, and a body carrying
        // those pins the wrong thing.
        for empty_branch in [
            "No specific candidates provided",
            "No structured candidate contexts provided",
            "No imports detected by AST",
        ] {
            assert!(
                !body.contains(empty_branch),
                "the pinned body took the EMPTY branch (`{empty_branch}`), so the digest \
                 defends the placeholder rather than the rendered section"
            );
        }
    }

    // -----------------------------------------------------------------------
    // The prompt of one part of a file (carrick#2308)
    // -----------------------------------------------------------------------

    /// Twelve lines, each naming its own number.
    fn twelve_lines() -> String {
        (1..=12)
            .map(|n| format!("const line{n} = {n};\n"))
            .collect()
    }

    /// The part prompt of `twelve_lines` showing `runs` around the window
    /// 6 to 8, and the whole prompt of the same file with the same inputs.
    fn part_and_whole(runs: &[(u32, u32)], markers: bool) -> (String, String) {
        let agent = FileAnalyzerAgent::new(AgentService::new());
        let source = twelve_lines();
        let hints = vec!["- Candidate span:1-9: Line 6 (span 1-9) app.get".to_string()];
        let contexts = vec![r#"{"candidate_id":"span:1-9"}"#.to_string()];
        let shown = ShownLines {
            window: (6, 8),
            runs: runs.to_vec(),
            markers,
        };
        let part = agent
            .prompt_for_part(
                "src/routes/(group)/orders.ts",
                &source,
                &shown,
                &sentinel_guidance(),
                &hints,
                &contexts,
                &HashMap::new(),
                &[],
                &[],
                &[],
            )
            .expect("a part prompt");
        let whole = agent
            .prompt_for(
                "src/routes/(group)/orders.ts",
                &source,
                &sentinel_guidance(),
                &hints,
                &contexts,
                &HashMap::new(),
                &[],
                &[],
                &[],
            )
            .expect("a whole prompt");
        assert_eq!(part.guidance_prefix_bytes, whole.guidance_prefix_bytes);
        (part.text, whole.text)
    }

    /// The lines of a prompt from its FILE CONTENT header to the fence's
    /// close, and the text on either side of them.
    fn around_the_fence(prompt: &str) -> (&str, Vec<&str>, &str) {
        let header = prompt.find("### FILE CONTENT").expect("the header");
        let close = prompt
            .find("\n```\n\nAnalyze this file")
            .expect("the close");
        (
            &prompt[..header],
            prompt[header..close].lines().collect(),
            &prompt[close..],
        )
    }

    /// What the cloud's pre-call gate strips off a line of the fence before
    /// it reads the source (carrick-cloud#2266).
    fn carries_a_line_number(line: &str) -> bool {
        regex::Regex::new(r"^\s*\d+[:|] ?").unwrap().is_match(line)
    }

    #[test]
    fn a_part_prompt_is_the_whole_prompt_around_its_own_lines() {
        let (part, whole) = part_and_whole(&[(2, 2), (6, 8), (11, 12)], true);
        let (part_before, part_lines, part_after) = around_the_fence(&part);
        let (whole_before, whole_lines, whole_after) = around_the_fence(&whole);
        assert_eq!(part_before, whole_before, "every section above the file");
        assert_eq!(
            part_after, whole_after,
            "the fence's close and the instructions"
        );

        // The header and the line under it are the whole prompt's, byte for
        // byte: the cloud reads the path off the header.
        assert_eq!(
            part_lines[0],
            "### FILE CONTENT (Path: src/routes/(group)/orders.ts)"
        );
        assert_eq!(part_lines[..2], whole_lines[..2]);
        assert_eq!(whole_lines[2], "```", "a whole prompt says nothing more");

        // One sentence, on a line of its own between that line and the fence.
        assert_eq!(
            part_lines[2],
            "This request covers lines 6 to 8 of the file. Return entries only for what lines \
             6 to 8 hold. Every other line shown is there only because lines 6 to 8 use it, the \
             rest of the file is not shown, and no entry is owed for anything outside lines 6 \
             to 8."
        );
        assert_eq!(part_lines[3], "```");

        // The shown lines under their numbers in the whole file, written as
        // the whole prompt writes them, with one line between two runs.
        assert_eq!(
            part_lines[4..],
            [
                "   2| const line2 = 2;",
                "    | lines 3 to 5 are not shown",
                "   6| const line6 = 6;",
                "   7| const line7 = 7;",
                "   8| const line8 = 8;",
                "    | lines 9 to 10 are not shown",
                "  11| const line11 = 11;",
                "  12| const line12 = 12;",
            ]
        );
        for line in &part_lines[4..] {
            assert_eq!(
                carries_a_line_number(line),
                !line.contains("are not shown"),
                "{line}"
            );
            if carries_a_line_number(line) {
                assert!(whole_lines.contains(line), "{line}");
            }
        }
    }

    #[test]
    fn a_part_that_writes_no_marker_shows_only_numbered_lines() {
        let (part, _) = part_and_whole(&[(2, 2), (6, 8)], false);
        let (_, lines, _) = around_the_fence(&part);
        assert_eq!(
            lines[4..],
            [
                "   2| const line2 = 2;",
                "   6| const line6 = 6;",
                "   7| const line7 = 7;",
                "   8| const line8 = 8;",
            ]
        );
    }

    fn bare_call_json() -> serde_json::Value {
        serde_json::json!({
            "candidate_id": "c1",
            "line_number": 3,
            "target": "/images/banner.svg",
            "method": "GET",
            "pattern_matched": "fetch",
            "payload_expression_text": null,
            "payload_expression_line": null,
            "primary_type_symbol": null,
            "type_import_source": null
        })
    }

    /// The blob spelling of the static-asset mark (carrick#1989): the cloud
    /// reads `static_asset` as written here.
    #[test]
    fn a_static_asset_row_serialises_its_file_under_static_asset() {
        let mut json = bare_call_json();
        json["static_asset"] = serde_json::json!("public/images/banner.svg");
        let call: DataCallResult = serde_json::from_value(json).unwrap();
        let out = serde_json::to_value(&call).unwrap();
        assert_eq!(out["static_asset"], "public/images/banner.svg");
    }

    /// A row from before the field existed reads, and a row without a mark
    /// writes nothing, so a blob without it is unchanged.
    #[test]
    fn a_row_without_a_static_asset_reads_and_writes_no_field() {
        let call: DataCallResult = serde_json::from_value(bare_call_json()).unwrap();
        assert_eq!(call.static_asset, None);
        let out = serde_json::to_value(&call).unwrap();
        assert!(out.get("static_asset").is_none(), "{out}");
    }
}
