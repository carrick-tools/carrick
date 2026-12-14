//! Lightweight SWC Scanner - AST Gatekeeper for file-centric analysis.
//!
//! This module implements the first stage of the AST-Gated architecture:
//! scan files using SWC to find potential API call sites BEFORE sending
//! to the LLM. If no candidates are found, the file is skipped entirely
//! (Cost: $0).
//!
//! The scanner is intentionally broad - it's better to have false positives
//! (which the LLM will filter out) than false negatives (which would cause
//! missed API patterns).
//!
//! Note: Type extraction is now handled by the TypeSidecar (src/sidecar).
//! The legacy TypePositionFinder and related code has been removed as part
//! of the compiler sidecar architecture migration.

use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::Path;
use swc_common::{
    SourceMap, SourceMapper, Spanned,
    errors::{ColorConfig, Handler},
    sync::Lrc,
};
use swc_ecma_ast::*;

use swc_ecma_visit::{Visit, VisitWith};

use crate::binding_scope::Declarations;
use crate::local_http_wrapper::{LocalWrapperCall, collect_local_wrapper_calls};
use crate::operation::{Protocol, PubsubRole};
use crate::parser::parse_file;
use crate::type_manifest::is_http_method;
use crate::uri_versioning::{RawVersion, RouteVersion, controller_version, handler_version};
use crate::wrapper_request_shape::{RequestShapeSignal, call_request_shape};

/// A candidate API call site detected by the SWC scanner.
/// This is passed as a "hint" to the LLM to ensure 100% recall.
///
/// The byte position SWC gives a file's FIRST byte. Every scan here parses one
/// file into a SourceMap of its own, so a span's raw position is that file's
/// offset plus this — subtract it to get a file-relative one.
///
/// Nothing inside the scanner does: the raw positions are the join keys
/// (`candidate_id` is `span:<start>-<end>`, and it keys the raw model-result
/// cache). The subtraction belongs at the boundary where a span is handed to
/// something that counts from zero, which is the type sidecar
/// ([`crate::utils::utf16_offset`] converts the units at the same point).
pub const SWC_SPAN_BASE: u32 = 1;

#[derive(Debug, Clone, Serialize)]
pub struct CandidateTarget {
    /// Protocol family this call site belongs to. Routes the candidate to
    /// that protocol's analyze-file prompt (or skips it when no prompt is
    /// registered). Not serialized: the JSON candidate context the HTTP
    /// prompt receives stays exactly as before.
    #[serde(skip)]
    pub protocol: Protocol,
    /// Stable identifier for this call site within the file
    pub candidate_id: String,
    /// Start byte offset of the call expression, in SWC's own numbering (see
    /// [`SWC_SPAN_BASE`]).
    pub span_start: u32,
    /// End byte offset of the call expression, in SWC's own numbering (see
    /// [`SWC_SPAN_BASE`]).
    pub span_end: u32,
    /// 1-based line number where the call was detected
    pub line_number: usize,
    /// 1-based line the call expression ENDS on. Equal to `line_number` for a
    /// single-line call; for a registration written across several lines it is
    /// the closing line, so `line_number..=end_line` is the range of lines this
    /// site occupies.
    ///
    /// Read by the model-row join to ask whether a row the model reported at
    /// its own line was reported AT this site (carrick#1395). Not serialized:
    /// the JSON candidate context the prompt receives stays exactly as before,
    /// for the same reason as `request_spec`.
    #[serde(skip)]
    pub end_line: usize,
    /// The callee object (e.g., "app", "router", "fetch")
    pub callee_object: String,
    /// The callee property/method (e.g., "get", "post", "use")
    pub callee_property: Option<String>,
    /// Name of the enclosing function (if any)
    pub enclosing_function: Option<String>,
    /// First-argument snippet (e.g., URL/path literal/template). For a
    /// request-spec call (see [`CandidateTarget::request_spec`]) this is the
    /// quoted `url`/`path` literal read off the object, not the object's own
    /// source text — the raw snippet of a multi-line config object is just
    /// `{`, which anchors nothing.
    pub path_snippet: Option<String>,
    /// A snippet of the code at this location
    pub code_snippet: String,
    /// Method and URL read structurally off a single object-literal argument
    /// that carries both (`client({ method: "post", url: "/api/v1/login" })`).
    /// Present only for that shape. Not serialized: the JSON candidate
    /// context the HTTP prompt receives stays exactly as before, and these
    /// facts are used to overrule the model's answer after it replies (#537).
    #[serde(skip)]
    pub request_spec: Option<RequestSpec>,
    /// What this call site says about the request shape of the module it lives
    /// in — the literal HTTP method and body presence, when they are readable
    /// off the AST (carrick-cloud#386). Read only when this module is another
    /// file's imported HTTP wrapper, to resolve the METHOD of the delegating
    /// site the same way #369/#370 resolves its target. Where `request_spec`
    /// reads a call that declares its whole request as data, this reads the
    /// options bag of a call whose URL is an expression — the shape a request
    /// wrapper is built out of. Not serialized, for the same reason.
    #[serde(skip)]
    pub request_shape: RequestShapeSignal,
    /// The IMMEDIATE receiver of this call, when it is a bare identifier: `c`
    /// in `c.retrieveThing(id)`, and the callee itself in `retrieveThing(id)`.
    /// `None` when the receiver is any other expression — a `this` chain, or
    /// the result of an earlier call (`client.cancelRun(id).catch(fn)`, whose
    /// receiver is a promise and not the client).
    ///
    /// `callee_object` cannot answer this: it reports the chain's ROOT, so it
    /// names the client for both of those and would let a join keyed on the
    /// receiver read `.catch` as a method of the client. Not serialized, for
    /// the same reason as `request_spec`. Read by the package-surface member
    /// join (carrick#666).
    #[serde(skip)]
    pub receiver_ident: Option<String>,
    /// The base binding and literal path this call's target states, when it is
    /// written as a template literal or a concatenation (carrick#733). Read
    /// off the AST because the raw first-argument snippet is one truncated
    /// line of source; not serialized, for the same reason as `request_spec` —
    /// the JSON candidate context the prompt receives is unchanged.
    #[serde(skip)]
    pub base_path_target: Option<BasePathTarget>,
    /// The binding that leads this call's URL argument (`url` in
    /// `fetch(url)`, `API` in `` `${API}/users` ``, `config` in
    /// `fetch(config.url)`), when it is the one declaration the file makes of
    /// that name (carrick#1648). The env-alias and literal-base tables a base
    /// is read through are keyed by name alone, so a deterministic row reads
    /// one only for this binding: a block that declares the name again, or a
    /// second function with one of its own, holds a different value. Not
    /// serialized, for the same reason as `request_spec`.
    #[serde(skip)]
    pub url_binding: Option<String>,
}

/// The HTTP method and URL a call declares as data on one object-literal
/// argument, rather than positionally. Both are string literals; the URL is
/// route-shaped. Structural: the shape is the signal, no client library is
/// named anywhere.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RequestSpec {
    /// The HTTP verb, upper-cased. Read from the object's `method` literal, or
    /// from the invoked member name when the object carries only a `url` (see
    /// `method_from_callee`).
    pub method: String,
    /// The `url` (or `path`) literal, with OpenAPI-style `{param}` segments
    /// rewritten to the router spelling `:param` (see
    /// [`normalize_path_params`]).
    pub url: String,
    /// True when the verb came from the invoked member name
    /// (`client.post({ url: "/v1/things" })`) rather than a `method` property.
    ///
    /// That form is unambiguously a REQUEST: the verb is the operation being
    /// performed, and `url` is the request-side spelling of the target (a
    /// declarative route registration spells it `path` and carries a handler).
    /// The consumer backfill emits only this form deterministically; a
    /// `{ method, url }` object alone can equally be a producer's route
    /// descriptor, so it stays an anchor for the analyzer's answer.
    pub method_from_callee: bool,
}

/// Rewrite OpenAPI-style path parameters (`/v1/sessions/{sessionId}/release`)
/// to the router spelling the rest of Carrick keys on (`/v1/sessions/:sessionId/release`),
/// so a call written in the OpenAPI spelling joins the producer route that
/// declares the same path.
///
/// Whole segments only: `${BASE}` and `foo{bar}baz` are left alone, so a
/// target that interpolates an env-var base survives untouched.
pub fn normalize_path_params(path: &str) -> String {
    let mut out = String::with_capacity(path.len());
    for (i, segment) in path.split('/').enumerate() {
        if i > 0 {
            out.push('/');
        }
        let inner = segment
            .strip_prefix('{')
            .and_then(|s| s.strip_suffix('}'))
            .map(str::trim)
            .filter(|inner| !inner.is_empty() && !inner.contains(['{', '}']));
        match inner {
            Some(inner) => {
                out.push(':');
                out.push_str(inner);
            }
            None => out.push_str(segment),
        }
    }
    out
}

impl CandidateTarget {
    /// Format as a hint string for the LLM prompt
    pub fn format_hint(&self) -> String {
        let callee = match &self.callee_property {
            Some(prop) => format!("{}.{}", self.callee_object, prop),
            None => self.callee_object.clone(),
        };
        let func = self
            .enclosing_function
            .as_deref()
            .unwrap_or("unknown_function");
        let path = self.path_snippet.as_deref().unwrap_or("<path unavailable>");

        format!(
            "- Candidate {}: Line {} (span {}-{}) {} [fn: {}] [path: {}] - `{}`",
            self.candidate_id,
            self.line_number,
            self.span_start,
            self.span_end,
            callee,
            func,
            path,
            self.code_snippet
        )
    }
}

/// Result of scanning a file for API candidates
#[derive(Debug)]
pub struct ScanResult {
    /// List of candidate API call sites
    pub candidates: Vec<CandidateTarget>,
    /// True when the file could not be parsed at all. Callers must surface
    /// this: a parse failure excludes the whole file from the index, which is
    /// very different from a healthy file with no API candidates.
    pub parse_failed: bool,
    /// Module-specifier strings of every `import ... from '<source>'` in the
    /// file (e.g. `"nats"`, `"@nats-io/nats-core"`, `"./local"`). Collected from
    /// the same parse that produces candidates so the orchestrator can decide,
    /// without re-parsing, whether a zero-candidate file imports a recognized
    /// messaging-client package and should be force-analyzed (pub/sub Part B).
    pub import_sources: Vec<String>,
    /// Pub/sub operations whose identity is fully derivable from the AST
    /// (carrick#387). Merged into the file's LLM extraction after the analyzer
    /// pass so an extraction-recall flake cannot lose the operation — the same
    /// authoritative-structural-facts contract as file-based route endpoints.
    /// Empty whenever Signal 7's messaging-client gates are off.
    pub pubsub_anchor_ops: Vec<PubsubAnchorOp>,
    /// Outbound calls that reach their endpoint through a request wrapper
    /// declared in THIS file, with the path passed in as an argument
    /// (carrick#588). The site raises no candidate of its own and the wrapper's
    /// own URL resolves to nothing, so the join is read off the AST and merged
    /// into the file's extraction afterwards. See `crate::local_http_wrapper`.
    pub local_wrapper_calls: Vec<LocalWrapperCall>,
    /// The register signals ([`RegisterSignal`]) that raised each call span,
    /// by `(span_start, span_end)`, including a span another signal raised
    /// first. Read by the orchestrator's file-selection log only
    /// (carrick#2613); nothing else reads it.
    pub register_signals: BTreeMap<(u32, u32), BTreeSet<RegisterSignal>>,
    /// Every call span a signal outside the register raised. A candidate
    /// whose span is in `register_signals` and not here was raised by the
    /// register signals alone (carrick#2613, ticket T3).
    pub kept_spans: BTreeSet<(u32, u32)>,
}

/// The hand-written call-site signals in the #2440 register. Each is deleted
/// once the fact layer selects its files without it (carrick#2613).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum RegisterSignal {
    /// Signal 4: an awaited call with a string argument.
    C2,
    /// Signal 5: the method-name and object-name lists.
    C3,
    /// Signal 2: a call rooted at an import from a detected package.
    C4,
}

impl RegisterSignal {
    pub const ALL: [Self; 3] = [Self::C2, Self::C3, Self::C4];

    pub fn label(self) -> &'static str {
        match self {
            Self::C2 => "C2",
            Self::C3 => "C3",
            Self::C4 => "C4",
        }
    }
}

/// A pub/sub operation asserted deterministically from the AST (carrick#387):
/// a statement/initializer-position member call literally named `publish` or
/// `subscribe` whose ONLY argument resolves to a literal topic string (inline
/// literal, top-level const-string reference, or a template literal whose every
/// interpolation is such a reference). Payload-less by construction — a call
/// with a payload argument stays on the LLM path so the type-capture judgment
/// (locators, envelope unwrapping) is never preempted. The measured gap this
/// closes: the file-analyzer sometimes omits no-payload template-literal-topic
/// ops entirely (4/20 passes on the messenger-template-topic-nopayload
/// fixture), and with no payload there is no judgment left for the LLM to add —
/// the topic, role, and line are structural facts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PubsubAnchorOp {
    /// The fully resolved literal topic string (e.g. "PollController:pollingStarted").
    pub topic: String,
    /// publish -> Publisher, subscribe -> Subscriber (the protocol vocabulary
    /// is the only method-name shape the anchor accepts).
    pub role: PubsubRole,
    /// 1-based line number of the call site.
    pub line_number: usize,
    /// First parameter of an inline handler function passed alongside the
    /// topic (`subscribe("topic", (msg) => …)`, carrick#402 shape c) — the one
    /// shape where the handler param IS the decoded payload binding, so the
    /// backfill records it as a FunctionParam payload locator. Recorded only
    /// when the param is a simple identifier. `None` for every other anchor
    /// shape: the single-arg call has no handler, and the options-object
    /// shape (kafkajs `eachMessage`) passes an ENVELOPE to the
    /// handler, where a deterministic param locator would replace an honest
    /// Unknown with a wrong type.
    pub handler_param: Option<String>,
    /// 1-based line of that parameter (the handler may start on a later line
    /// than the call the op is keyed on).
    pub handler_param_line: Option<usize>,
}

/// A value exported from a module. Used by file-based routing to recover the
/// HTTP method of an app-router handler (`export async function GET(...)`),
/// which is structural information the call-site scanner does not capture.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExportedHandler {
    /// The exported binding name (`GET`, `POST`, …), or `"default"` for a
    /// default export.
    pub name: String,
    /// The module-scope binding the export names: the declared name, the
    /// local an export list renames (`export { run as action }` is `run`),
    /// and `"default"` for a default export (carrick#2740).
    pub binding: String,
    /// 1-based line number of the export.
    pub line_number: usize,
    /// Start byte offset of the exported declaration.
    pub span_start: u32,
    /// End byte offset of the exported declaration.
    pub span_end: u32,
    /// HTTP-method literals the call that BUILT this handler was given as an
    /// option (carrick#665). A route-builder factory takes an options object,
    /// and a `method` on it is the route's verb stated outright: the module
    /// says PUT and the convention's default for the export name says POST.
    /// Empty when the binding is not built by a call, or the call states no
    /// literal method.
    pub declared_methods: Vec<String>,
    /// The call that built this binding and the function it hands in last,
    /// when the binding is a helper call's result (carrick#5494):
    /// `export const loader = makeLoader(opts, async () => …)`, or `const {
    /// action } = makeRoute(opts, async () => …); export { action }`. The
    /// handler a request reaches is that function, not the export line.
    pub built_by: Option<BuilderCallback>,
}

/// A route helper call and the function written inline as its last argument
/// (carrick#5494), as byte offsets in the module's own parse.
///
/// A route module that builds its handler with a helper hands the helper its
/// options and a callback, and exports what the helper returns. The export
/// line names no function; the callback is the code that reads the request
/// and returns the response. Read structurally: the call's last argument is a
/// function written at the call, the way a registration hands its handler in
/// last ([`crate::handler_span`]). An argument that is a name, a spread, or
/// anything else is not read, and neither is a call result that a pattern
/// splits into more than one binding: which of them the callback serves
/// cannot be told.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BuilderCallback {
    /// Start byte offset of the helper call.
    pub call_start: u32,
    /// End byte offset of the helper call.
    pub call_end: u32,
    /// 1-based line the helper call opens on: a registration the type layer
    /// finds by line, as it finds one on an export's own line.
    pub call_line: u32,
    /// Start byte offset of the callback function.
    pub callback_start: u32,
    /// End byte offset of the callback function.
    pub callback_end: u32,
}

/// Everything one module's top-level export list says, read in a single parse.
///
/// The handlers are the reason this exists; `reexports_all` is the reason it is
/// a struct. A module that writes `export * from "./route.server"` exports
/// bindings this reader cannot name — they are in another file — so its handler
/// list is a lower bound rather than the module's whole surface, and a caller
/// that treats "no handler here" as "this module serves nothing" would be wrong
/// about it (carrick#704).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ModuleExports {
    /// One entry per exported binding this module names itself.
    pub handlers: Vec<ExportedHandler>,
    /// Whether the module re-exports another module wholesale (`export * from`),
    /// which makes `handlers` incomplete by construction.
    pub reexports_all: bool,
}

/// A top-level call statement of a module
/// ([`SwcScanner::top_level_function_calls`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TopLevelCall {
    /// 1-based line the call opens on.
    pub line_number: usize,
    /// Start byte offset of the call expression.
    pub span_start: u32,
    /// End byte offset of the call expression.
    pub span_end: u32,
    /// The one function the call is handed, when it is handed exactly one.
    pub handler: Option<HandedFunction>,
    /// What the call is handed in place of a function this module declares,
    /// as written, when `handler` is `None`: a name the module does not
    /// declare as a function (`importedHandler`), or a call (`wrap(...)`).
    pub passed: Option<String>,
}

/// The function a top-level call is handed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HandedFunction {
    /// The name the function was handed by, or `"anonymous"` for a function
    /// written inline.
    pub name: String,
    /// 1-based line the function's own declaration opens on: the call's line
    /// for an inline function, the declaration's line for a name.
    pub line: usize,
}

/// A route declared as data in a registry array
/// (`{ method: 'GET', path: '/health', handler: healthCheckHandler }`). The
/// HTTP method, path, and handler owner are all structural facts — no call site
/// the candidate scanner can see — so they are emitted as a deterministic
/// endpoint instead of being routed through the LLM (#234). Only descriptors
/// whose method *and* path are string literals are reported; dynamic-handler
/// cases stay on the recall-boost candidate path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RouteDescriptorEndpoint {
    /// The HTTP method literal (`GET`, `POST`, …), verbatim from the object.
    pub method: String,
    /// The route path literal (`/gateway/health`), verbatim from the object.
    pub path: String,
    /// The handler identifier (`healthCheckHandler`) — the route's real owner.
    /// `None` when the handler is absent or not a bare identifier.
    pub handler: Option<String>,
    /// Whether the descriptor's `handler` value is one the type layer follows
    /// to a function: an inline function or a bare identifier (carrick#2094).
    /// A descriptor without one (a documentation entry, a `handler` read off
    /// a member) states no body anywhere on the object, so its row asks for
    /// no type rather than have the object literal read as the response.
    pub handler_followable: bool,
    /// 1-based line number of the descriptor object literal.
    pub line_number: usize,
    /// Start byte offset of the descriptor object literal.
    pub span_start: u32,
    /// End byte offset of the descriptor object literal.
    pub span_end: u32,
}

/// What [`SwcScanner::route_descriptor_endpoints`] read from one file.
#[derive(Debug, Default)]
pub struct RouteDescriptors {
    /// The descriptors that are routes.
    pub endpoints: Vec<RouteDescriptorEndpoint>,
    /// The arrays whose handler-less records were read as data, not routes.
    pub data_arrays: Vec<DescriptorDataArray>,
}

impl RouteDescriptors {
    /// The `(start, end)` span of every record read as data.
    pub fn data_spans(&self) -> impl Iterator<Item = (u32, u32)> + '_ {
        self.data_arrays
            .iter()
            .flat_map(|array| array.spans.iter().copied())
    }
}

/// An array of `{ method, path }` records read as data (carrick#3082).
#[derive(Debug)]
pub struct DescriptorDataArray {
    /// 1-based line of the array literal.
    pub line_number: usize,
    /// The `(start, end)` span of each handler-less record left out.
    pub spans: Vec<(u32, u32)>,
    /// Why the table is not a route declaration.
    pub reason: DescriptorDataReason,
}

/// The clause of the route-table rule a table of records failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DescriptorDataReason {
    /// The array is built inside a function body.
    InsideFunction,
    /// A handler-less record states nothing beyond its method and path, or
    /// only scalar values.
    NoContractMember,
}

impl DescriptorDataReason {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::InsideFunction => "array inside a function body",
            Self::NoContractMember => "a record states only scalar values beside method and path",
        }
    }
}

/// A request target written as a base binding followed by a literal path
/// (carrick#733): `` `${API_URL}/api/users/${id}` ``, or the same statement
/// written as a concatenation.
///
/// Structural only. Whether the base is backed by the ENVIRONMENT is a
/// property of the file's bindings, not of this expression, so it is settled
/// by the caller against the env-alias map — see
/// [`SwcScanner::base_path_target`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BasePathTarget {
    /// The base slot as the source spells it: a binding name (`API_URL`), or
    /// the environment read itself (`process.env.API_URL`).
    pub base: String,
    /// True when `base` IS the environment read, so no binding has to be
    /// resolved to know where the origin comes from.
    pub base_reads_env: bool,
    /// Everything after the base, opening with `/`, with interpolations left
    /// in the source's own spelling (`/api/users/${id}`). The URL normalizer
    /// is the one place that turns those into path parameters.
    pub path: String,
}

impl BasePathTarget {
    /// The target this states, in the spelling a row persists.
    pub fn target(&self) -> String {
        format!("${{{}}}{}", self.base, self.path)
    }
}

/// A route a class declares with decorators (carrick#732): the prefix on the
/// class, the verb and the path on the method.
///
/// Read from the shape and never from a package name: see
/// [`SwcScanner::decorator_routes`] for the rule.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DecoratorRoute {
    /// The HTTP method the verb-named method decorator states, uppercased.
    pub method: String,
    /// The full route: the class decorator's prefix joined to the method
    /// decorator's path, in the router's canonical spelling.
    pub path: String,
    /// The declaring class — the route's owner. A class name matches no mount,
    /// so the path above stands as written.
    pub class_name: String,
    /// The method's own name: the route's handler.
    pub handler: String,
    /// 1-based line number of the method's NAME. The method's span opens at
    /// its first decorator, which would report the route a line or two above
    /// the handler a reader is being sent to.
    pub line_number: usize,
    /// 1-based line the method's DECLARATION opens on — its first decorator,
    /// or the method itself when it carries none. See
    /// [`class_member_declaration_line`].
    pub declaration_line: usize,
    /// Whether the method's own annotation states that it returns no value.
    /// See [`declares_no_payload_return`].
    pub returns_no_payload: bool,
    /// Start byte offset of the method.
    pub span_start: u32,
    /// End byte offset of the method.
    pub span_end: u32,
    /// The module the verb decorator came from. The service's versioning
    /// statements count only when they come from one of these.
    pub origin: String,
    /// The version the handler or the controller states for this route
    /// (carrick#3422). See [`crate::uri_versioning`].
    pub version: crate::uri_versioning::RouteVersion,
    /// The position of this route's path in the verb decorator's array of
    /// paths (`@Post(['/a', '/b'])`), `None` for a single string or no
    /// argument. Two routes of one method share its span, so this is what
    /// tells their ids apart.
    pub array_index: Option<usize>,
}

/// One element of a verb decorator's array of paths that is not a string
/// literal (a name, a call, a spread): it states no route, and the engine
/// saves it as an unread site rather than guessing its value. See
/// [`SwcScanner::decorator_routes`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnreadDecoratorPath {
    /// The verb decorator's name as written, for the site's callee.
    pub decorator: String,
    /// 1-based line of the element.
    pub line_number: usize,
    pub span_start: u32,
    pub span_end: u32,
}

/// What [`SwcScanner::decorator_routes`] reads from one file.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DecoratorRouteReading {
    pub routes: Vec<DecoratorRoute>,
    pub unread: Vec<UnreadDecoratorPath>,
}

/// A route bound to an imported handler in a route table
/// (`router('/widget', widget)`), #580.
///
/// Half a route: the path is here, the method and handler are in the module
/// `binding` was imported from. See
/// [`SwcScanner::controller_route_bindings`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ControllerRouteBinding {
    /// The route path literal (`/widget/:id`), verbatim from the call.
    pub path: String,
    /// Local name of the LAST argument — the handler, whatever middleware
    /// precedes it.
    pub binding: String,
    /// Module specifier `binding` was imported from, to be resolved through
    /// the module graph.
    pub import_source: String,
    /// 1-based line number of the binding call.
    pub line_number: usize,
    /// Start byte offset of the binding call.
    pub span_start: u32,
    /// End byte offset of the binding call.
    pub span_end: u32,
}

/// A controller-class method that answers an HTTP method (#580).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ControllerMethod {
    /// The method's own name (`get`, `exportCsv`) — the route's handler.
    pub name: String,
    /// The HTTP method it answers, uppercased.
    pub http_method: String,
    /// 1-based line number of the method, in the controller's own file.
    pub line_number: usize,
    /// 1-based line the method's DECLARATION opens on — its first decorator,
    /// or the method itself when it carries none. See
    /// [`class_member_declaration_line`].
    pub declaration_line: usize,
    /// Whether the method's own annotation states that it returns no value.
    /// See [`declares_no_payload_return`].
    pub returns_no_payload: bool,
    /// Start byte offset of the method.
    pub span_start: u32,
    /// End byte offset of the method.
    pub span_end: u32,
}

/// The controller class a module default-exports (#580). Only the methods that
/// answer an HTTP method are carried; a class with none is not a controller and
/// contributes no routes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ControllerClass {
    /// The class name — the owner of every route bound to this controller.
    pub name: String,
    pub methods: Vec<ControllerMethod>,
}

/// Lightweight SWC-based scanner for detecting potential API patterns.
///
/// This scanner looks for method call expressions that match common
/// API patterns across frameworks. It's intentionally broad to avoid
/// missing any potential API calls.
pub struct SwcScanner {
    source_map: Lrc<SourceMap>,
}

impl Default for SwcScanner {
    fn default() -> Self {
        Self::new()
    }
}

impl SwcScanner {
    pub fn new() -> Self {
        Self {
            source_map: Lrc::new(SourceMap::default()),
        }
    }

    /// Scan a file for potential API call sites.
    ///
    /// Returns a ScanResult with candidates and whether the file should be analyzed.
    /// If no candidates are found, the file can be skipped.
    #[allow(dead_code)]
    pub fn scan_file(
        &self,
        file_path: &Path,
        data_fetchers: &[String],
        messaging_clients: &[String],
    ) -> ScanResult {
        let handler = Handler::with_tty_emitter(
            ColorConfig::Never,
            true,
            false,
            Some(self.source_map.clone()),
        );

        let module = match parse_file(file_path, &self.source_map, &handler) {
            Some(m) => m,
            None => {
                return ScanResult {
                    candidates: Vec::new(),
                    parse_failed: true,
                    import_sources: Vec::new(),
                    pubsub_anchor_ops: Vec::new(),
                    local_wrapper_calls: Vec::new(),
                    register_signals: BTreeMap::new(),
                    kept_spans: BTreeSet::new(),
                };
            }
        };

        let import_sources = collect_import_sources(&module);
        let imports_messaging_client =
            file_imports_messaging_client(&import_sources, messaging_clients);
        let repo_has_messaging_clients = !messaging_clients.is_empty();
        // Const-string topic bindings are only needed for the gated Signal 7, so
        // skip the pre-pass entirely when both gate tiers are off.
        let const_string_values = if imports_messaging_client || repo_has_messaging_clients {
            collect_const_string_values(&module)
        } else {
            HashMap::new()
        };
        let local_wrapper_calls = collect_local_wrapper_calls(&module, &self.source_map);
        let mut visitor = CandidateVisitor::new(
            self.source_map.clone(),
            package_import_locals(&module, data_fetchers),
            imports_messaging_client,
            const_string_values,
            repo_has_messaging_clients,
            Declarations::of(&module),
        );
        module.visit_with(&mut visitor);

        ScanResult {
            candidates: visitor.candidates,
            parse_failed: false,
            import_sources,
            pubsub_anchor_ops: visitor.pubsub_anchor_ops,
            local_wrapper_calls,
            register_signals: visitor.register_hits,
            kept_spans: visitor.kept_hits,
        }
    }

    /// Scan file content directly (useful for testing or when content is already loaded).
    ///
    /// Creates a fresh SourceMap for each call to ensure per-file byte offsets.
    /// Previously, reusing `self.source_map` caused cumulative offset accumulation
    /// when scanning multiple files, breaking span-based type inference in the sidecar.
    pub fn scan_content(
        &self,
        file_path: &Path,
        content: &str,
        data_fetchers: &[String],
        messaging_clients: &[String],
    ) -> ScanResult {
        self.scan_content_with(
            file_path,
            content,
            data_fetchers,
            messaging_clients,
            None,
            false,
        )
    }

    /// Every candidate [`SwcScanner::scan_content`] raises, plus one at each
    /// other call expression, with no detection list. The edited-file carry
    /// (`model_carry`) places a model row by the call it stands on, and a row
    /// can stand on a call no signal raises without the detection lists
    /// (an import-gated messaging subscribe), so it enumerates calls instead
    /// of re-running the gated scanner.
    pub fn scan_every_call(&self, file_path: &Path, content: &str) -> ScanResult {
        self.scan_content_with(file_path, content, &[], &[], None, true)
    }

    /// The HTTP candidates at the calls the fact layer found in a file
    /// (carrick#2613, ticket T3), at `spans` in SWC's numbering, built as
    /// [`SwcScanner::scan_content`] builds any candidate, on the same fresh
    /// source map, whatever signal would or would not raise them. A span that
    /// is no call expression (a `new` construction) gets none. The file's
    /// same-module wrapper calls come back with them, as they do from a scan.
    pub fn scan_sites(
        &self,
        file_path: &Path,
        content: &str,
        spans: &BTreeSet<(u32, u32)>,
    ) -> ScanResult {
        let mut result =
            self.scan_content_with(file_path, content, &[], &[], Some(spans.clone()), false);
        result
            .candidates
            .retain(|candidate| spans.contains(&(candidate.span_start, candidate.span_end)));
        for candidate in &mut result.candidates {
            candidate.protocol = Protocol::Http;
        }
        result
    }

    fn scan_content_with(
        &self,
        file_path: &Path,
        content: &str,
        data_fetchers: &[String],
        messaging_clients: &[String],
        wanted: Option<BTreeSet<(u32, u32)>>,
        every_call: bool,
    ) -> ScanResult {
        use swc_common::{FileName, GLOBALS, Globals, Mark};
        use swc_ecma_parser::{Parser, StringInput, lexer::Lexer};
        use swc_ecma_transforms_base::resolver;
        use swc_ecma_visit::VisitMutWith;

        let (syntax, is_typescript) = crate::parser::syntax_for_path(file_path);

        // Create a fresh SourceMap for each file to ensure per-file byte offsets.
        // SWC's SourceMap maintains cumulative offsets across new_source_file() calls,
        // so reusing a single map across files would shift all spans by the total size
        // of previously scanned files.
        let file_source_map: Lrc<SourceMap> = Default::default();
        let source_file = file_source_map.new_source_file(
            Lrc::new(FileName::Real(file_path.to_path_buf())),
            content.to_string(),
        );

        let lexer = Lexer::new(
            syntax,
            Default::default(),
            StringInput::from(&*source_file),
            None,
        );
        let mut parser = Parser::new_from(lexer);

        let mut module = match parser.parse_module() {
            Ok(m) => m,
            Err(_) => {
                return ScanResult {
                    candidates: Vec::new(),
                    parse_failed: true,
                    import_sources: Vec::new(),
                    pubsub_anchor_ops: Vec::new(),
                    local_wrapper_calls: Vec::new(),
                    register_signals: BTreeMap::new(),
                    kept_spans: BTreeSet::new(),
                };
            }
        };

        // Apply resolver for proper scope handling
        GLOBALS.set(&Globals::new(), || {
            let unresolved_mark = Mark::new();
            let top_level_mark = Mark::new();
            let mut pass = resolver(unresolved_mark, top_level_mark, is_typescript);
            module.visit_mut_with(&mut pass);
        });

        let import_sources = collect_import_sources(&module);
        let imports_messaging_client =
            file_imports_messaging_client(&import_sources, messaging_clients);
        let repo_has_messaging_clients = !messaging_clients.is_empty();
        // Const-string topic bindings are only needed for the gated Signal 7, so
        // skip the pre-pass entirely when both gate tiers are off.
        let const_string_values = if imports_messaging_client || repo_has_messaging_clients {
            collect_const_string_values(&module)
        } else {
            HashMap::new()
        };
        let local_wrapper_calls = collect_local_wrapper_calls(&module, &file_source_map);
        let mut visitor = CandidateVisitor::new(
            file_source_map,
            package_import_locals(&module, data_fetchers),
            imports_messaging_client,
            const_string_values,
            repo_has_messaging_clients,
            Declarations::of(&module),
        );
        visitor.wanted = wanted;
        visitor.every_call = every_call;
        module.visit_with(&mut visitor);

        ScanResult {
            candidates: visitor.candidates,
            parse_failed: false,
            import_sources,
            pubsub_anchor_ops: visitor.pubsub_anchor_ops,
            local_wrapper_calls,
            register_signals: visitor.register_hits,
            kept_spans: visitor.kept_hits,
        }
    }

    /// Extract the top-level exported bindings of a module.
    ///
    /// This powers file-based routing: an app-router endpoint declares its HTTP
    /// method as the *name* of an exported handler (`export function GET`), which
    /// never appears as a call site, so the candidate scanner alone cannot see
    /// it. Returns one [`ExportedHandler`] per exported binding; `export default`
    /// is reported with the name `"default"`.
    pub fn exported_handlers(&self, file_path: &Path, content: &str) -> Vec<ExportedHandler> {
        self.module_exports(file_path, content).handlers
    }

    /// The same parse, with the one fact about the export list that the handler
    /// vector cannot carry: whether the module re-exports another wholesale.
    /// See [`ModuleExports`].
    pub fn module_exports(&self, file_path: &Path, content: &str) -> ModuleExports {
        match parse_standalone_module(file_path, content) {
            Some((sm, module)) => Self::exports_of(&sm, &module),
            None => ModuleExports::default(),
        }
    }

    /// [`Self::module_exports`] over a module already parsed on its own
    /// source map ([`module_exports_of`]).
    fn exports_of(sm: &SourceMap, module: &Module) -> ModuleExports {
        use swc_common::Spanned;

        // The verbs the call that built a binding was given as an option
        // (carrick#665), read per top-level binding, exported or not: the
        // builder call and the `export` of its result are routinely two
        // statements apart.
        let mut declared_by_binding: HashMap<String, Vec<String>> = HashMap::new();
        // Bindings taken as a MEMBER of another binding (`const action =
        // route.action`), with the binding they came off. A route module that
        // parks the builder's result and exports one handler out of it states
        // its verb one hop further away than the destructuring form does.
        let mut handlers_off_a_binding: Vec<(String, String)> = Vec::new();
        // The helper call each binding is the result of, with the callback it
        // hands in last (carrick#5494). Like the verb, read per top-level
        // binding: `const { action } = helper(…)` and `export { action }` are
        // two statements.
        let mut built_by_binding: HashMap<String, BuilderCallback> = HashMap::new();
        for item in &module.body {
            let decl = match item {
                ModuleItem::Stmt(Stmt::Decl(d)) => d,
                ModuleItem::ModuleDecl(ModuleDecl::ExportDecl(e)) => &e.decl,
                _ => continue,
            };
            let Decl::Var(var) = decl else {
                continue;
            };
            for d in &var.decls {
                let Some(init) = &d.init else {
                    continue;
                };
                for (binding, methods) in declared_route_methods(&d.name, init) {
                    declared_by_binding.insert(binding, methods);
                }
                if let Some((binding, built_by)) = builder_callback(sm, &d.name, init) {
                    built_by_binding.insert(binding, built_by);
                }
                if let (Pat::Ident(ident), Some(root)) = (&d.name, member_root_binding(init)) {
                    handlers_off_a_binding.push((ident.id.sym.to_string(), root));
                }
            }
        }

        // A builder result one hop away carries its declared verb to the ONE
        // handler taken off it. Two handlers off the same result are the same
        // ambiguity the destructuring form has — the option cannot say which of
        // them it belongs to — so neither is narrowed.
        for (binding, root) in &handlers_off_a_binding {
            let Some(methods) = declared_by_binding.get(root) else {
                continue;
            };
            if handlers_off_a_binding
                .iter()
                .filter(|(_, other)| other == root)
                .count()
                != 1
            {
                continue;
            }
            let methods = methods.clone();
            declared_by_binding.insert(binding.clone(), methods);
        }

        let mut out = Vec::new();
        let mut reexports_all = false;
        let mut push = |name: String,
                        binding: String,
                        span: swc_common::Span,
                        declared_methods: Vec<String>| {
            let built_by = built_by_binding.get(&binding).copied();
            out.push(ExportedHandler {
                name,
                binding,
                line_number: sm.lookup_char_pos(span.lo).line,
                span_start: span.lo.0,
                span_end: span.hi.0,
                declared_methods,
                built_by,
            });
        };
        let declared_of = |binding: &str| -> Vec<String> {
            declared_by_binding
                .get(binding)
                .cloned()
                .unwrap_or_default()
        };

        for item in &module.body {
            let ModuleItem::ModuleDecl(decl) = item else {
                continue;
            };
            match decl {
                // `export function GET() {}`, `export const POST = ...`, `export class X {}`
                ModuleDecl::ExportDecl(export) => match &export.decl {
                    Decl::Fn(f) => {
                        let name = f.ident.sym.to_string();
                        let declared = declared_of(&name);
                        push(name.clone(), name, export.span(), declared);
                    }
                    Decl::Class(c) => {
                        let name = c.ident.sym.to_string();
                        push(name.clone(), name, export.span(), Vec::new());
                    }
                    Decl::Var(var) => {
                        for d in &var.decls {
                            // `export const { action } = builder(...)` exports
                            // the destructured binding as surely as a named one
                            // does, and until carrick#665 it yielded no handler
                            // at all.
                            for name in destructured_binding_names(&d.name) {
                                let declared = declared_of(&name);
                                push(name.clone(), name, export.span(), declared);
                            }
                        }
                    }
                    _ => {}
                },
                // `export { GET, POST as handler }`
                ModuleDecl::ExportNamed(named) => {
                    for spec in &named.specifiers {
                        if let ExportSpecifier::Named(n) = spec {
                            // Prefer the exported alias if present (`as handler`).
                            let name = match n.exported.as_ref().unwrap_or(&n.orig) {
                                ModuleExportName::Ident(id) => id.sym.to_string(),
                                ModuleExportName::Str(s) => s.value.to_string_lossy().into_owned(),
                            };
                            // The declared verb lives on the *local* binding the
                            // specifier renames, not on the exported alias.
                            let declared = match &n.orig {
                                ModuleExportName::Ident(id) => declared_of(id.sym.as_ref()),
                                ModuleExportName::Str(s) => declared_of(&s.value.to_string_lossy()),
                            };
                            let binding = match &n.orig {
                                ModuleExportName::Ident(id) => id.sym.to_string(),
                                ModuleExportName::Str(s) => s.value.to_string_lossy().into_owned(),
                            };
                            push(name, binding, n.span(), declared);
                        }
                    }
                }
                // `export default function () {}` / `export default expr`
                ModuleDecl::ExportDefaultDecl(d) => {
                    push(
                        "default".to_string(),
                        "default".to_string(),
                        d.span(),
                        Vec::new(),
                    );
                }
                ModuleDecl::ExportDefaultExpr(e) => {
                    let declared = call_declared_methods(&e.expr);
                    push(
                        "default".to_string(),
                        "default".to_string(),
                        e.span(),
                        declared,
                    );
                }
                // `export * from "./x"`: the bindings are named in another
                // module, so nothing is pushed and the list is recorded as
                // incomplete.
                ModuleDecl::ExportAll(_) => reexports_all = true,
                _ => {}
            }
        }

        ModuleExports {
            handlers: out,
            reexports_all,
        }
    }

    /// Every top-level call STATEMENT of a module, in source order, with the
    /// one function it is handed when it is handed exactly one: the shape of a
    /// module that serves its one handler by passing it to a call
    /// (`serve(async (req) => ...)`, `Deno.serve(handler)`), read for
    /// [`crate::file_based_router::MethodSource::ModuleCall`].
    ///
    /// Structure only, never the callee's name: an argument counts when it is
    /// a function written inline, or a bare name the module declares at its
    /// top level as a function (`function handler() {}`, `const handler =
    /// async () => ...`). Other arguments (an options object) are not counted,
    /// so `serve({ port }, handler)` is still one function. A call whose
    /// value is kept (`const server = serve(...)`) or awaited is not a
    /// statement of this shape and is not read.
    pub fn top_level_function_calls(&self, file_path: &Path, content: &str) -> Vec<TopLevelCall> {
        use swc_common::Spanned;
        let Some((sm, module)) = parse_standalone_module(file_path, content) else {
            return Vec::new();
        };
        // Module-scope names bound to a function, with the span of the
        // function itself (where its declaration opens).
        let mut functions: HashMap<String, swc_common::Span> = HashMap::new();
        for item in &module.body {
            let decl = match item {
                ModuleItem::Stmt(Stmt::Decl(d)) => d,
                ModuleItem::ModuleDecl(ModuleDecl::ExportDecl(e)) => &e.decl,
                _ => continue,
            };
            match decl {
                Decl::Fn(f) => {
                    functions.insert(f.ident.sym.to_string(), f.function.span);
                }
                Decl::Var(var) => {
                    for d in &var.decls {
                        let (Pat::Ident(ident), Some(init)) = (&d.name, &d.init) else {
                            continue;
                        };
                        if let Some(span) = inline_function_span(init) {
                            functions.insert(ident.id.sym.to_string(), span);
                        }
                    }
                }
                _ => {}
            }
        }

        let mut out = Vec::new();
        for item in &module.body {
            let ModuleItem::Stmt(Stmt::Expr(statement)) = item else {
                continue;
            };
            let Expr::Call(call) = &*statement.expr else {
                continue;
            };
            if !matches!(call.callee, Callee::Expr(_)) {
                continue;
            }
            let args: Vec<&Expr> = call
                .args
                .iter()
                .filter(|arg| arg.spread.is_none())
                .map(|arg| &*arg.expr)
                .collect();
            let handed: Vec<(String, swc_common::Span)> = args
                .iter()
                .filter_map(|arg| match arg {
                    Expr::Ident(name) => functions
                        .get(name.sym.as_ref())
                        .map(|span| (name.sym.to_string(), *span)),
                    other => {
                        inline_function_span(other).map(|span| ("anonymous".to_string(), span))
                    }
                })
                .collect();
            let handler = match handed.as_slice() {
                [(name, function)] => Some(HandedFunction {
                    name: name.clone(),
                    line: sm.lookup_char_pos(function.lo).line,
                }),
                _ => None,
            };
            // What stands where a function would, as written: a name the
            // module does not declare as one, or a call that builds one.
            let passed = handler
                .is_none()
                .then(|| {
                    args.iter().find_map(|arg| match arg {
                        Expr::Ident(name) => Some(name.sym.to_string()),
                        Expr::Call(inner) => match &inner.callee {
                            Callee::Expr(callee) => sm
                                .span_to_snippet(callee.span())
                                .ok()
                                .map(|text| format!("{text}(...)")),
                            _ => None,
                        },
                        _ => None,
                    })
                })
                .flatten();
            out.push(TopLevelCall {
                line_number: sm.lookup_char_pos(call.span.lo).line,
                span_start: call.span.lo.0,
                span_end: call.span.hi.0,
                handler,
                passed,
            });
        }
        out
    }

    /// Extract route-descriptor endpoints declared as data in a registry array
    /// (`{ method: 'GET', path: '/health', handler: healthCheckHandler }`).
    ///
    /// This powers deterministic route-descriptor extraction (#234): the method,
    /// path, and handler owner are all structural facts with no call site the
    /// candidate scanner can see, and the file-analyzer prompt only matches
    /// framework-call patterns — so the orchestrator builds the endpoint from
    /// these facts directly, bypassing the LLM. Only descriptors whose method
    /// *and* path are string literals are returned; the rest stay on the
    /// recall-boost candidate path.
    ///
    /// A handler-less table is routes only when it declares them (carrick#3082):
    /// see [`RouteDescriptorVisitor`]. The records of a table read as data are
    /// returned as spans, so the caller keeps their recall candidates off the
    /// emitted set exactly as it keeps the emitted rows'.
    pub fn route_descriptor_endpoints(&self, file_path: &Path, content: &str) -> RouteDescriptors {
        let Some((sm, module)) = parse_standalone_module(file_path, content) else {
            return RouteDescriptors::default();
        };

        let mut visitor = RouteDescriptorVisitor {
            source_map: sm,
            function_depth: 0,
            endpoints: Vec::new(),
            data_arrays: Vec::new(),
        };
        module.visit_with(&mut visitor);
        RouteDescriptors {
            endpoints: visitor.endpoints,
            data_arrays: visitor.data_arrays,
        }
    }

    /// The routes the classes in `content` declare with decorators
    /// (carrick#732).
    ///
    /// A class that carries a decorator with a path argument, and whose
    /// methods carry decorators named after HTTP verbs, states its whole route
    /// set in one file: the prefix, the verb and the method path are literals
    /// beside the handler. Nothing here names a package or a framework — the
    /// shape is the signal:
    ///
    /// * the METHOD decorator's callee name is one of the seven verbs
    ///   [`VERB_NAMED_METHODS`] holds (case-insensitive), and it takes zero
    ///   arguments or one string literal. Zero is the prefix's own route
    ///   (`@Get()` under `@Controller("api/users")` serves `/api/users`); one
    ///   is the path below the prefix. Reading the NAME is what a verb
    ///   decorator states and a content-type or role decorator does not.
    /// * the CLASS decorator is a call with exactly one string-literal
    ///   argument, and it comes from the same place as the verbs — the module
    ///   they were all imported from, or this module when they are declared
    ///   here. That is what tells the routing decorator from a documentation
    ///   tag that also takes one string, with no name appearing here. Two
    ///   candidates from the verbs' own module state two prefixes and the
    ///   class states nothing: the same "two statements disagree, so drop"
    ///   rule the rest of the scanner applies.
    ///
    /// A class with no verb-decorated method contributes nothing, and neither
    /// does one whose decorator carries no string argument: `@Controller()`
    /// with the prefix left implicit is a real shape, but reading it would
    /// mean treating every no-argument class decorator as a routing claim.
    ///
    /// The verb decorator's path may be an array of paths
    /// (`@Post(['/a', '/b'])`): each string-literal element is one route of
    /// the same method and handler. An element that is not a literal states
    /// no route and is returned in `unread`, never guessed.
    pub fn decorator_routes(&self, file_path: &Path, content: &str) -> DecoratorRouteReading {
        if !may_declare_decorators(content) {
            return DecoratorRouteReading::default();
        }
        let Some((sm, module)) = parse_standalone_module(file_path, content) else {
            return DecoratorRouteReading::default();
        };

        let mut visitor = DecoratorRouteVisitor {
            source_map: sm,
            imports: collect_import_locals(&module),
            routes: Vec::new(),
            unread: Vec::new(),
        };
        module.visit_with(&mut visitor);
        DecoratorRouteReading {
            routes: visitor.routes,
            unread: visitor.unread,
        }
    }

    /// Collect every `router('/path', …, controller)` binding in `content`
    /// (#580 part b).
    ///
    /// A class-controller service keeps its paths in one route table and its
    /// handlers in controller modules that never name their own path, so
    /// single-file analysis can see neither half of a route. This is the
    /// route-table half: the literal path, and the local binding the path was
    /// bound to, with the module specifier that binding was imported from so
    /// the caller can follow it.
    ///
    /// The shape is recognised structurally, with no framework names involved:
    ///
    /// * the callee is a *bare identifier this file imported* — a route binder
    ///   is a callable another module supplies, not a method on an object and
    ///   not a local closure;
    /// * the first argument is a string literal that is a producer path (see
    ///   [`is_producer_route_path`]);
    /// * the last argument is a bare identifier this file imported, which is
    ///   the handler even when middleware sits in front of it
    ///   (`router('/token', errorHandler, token)`).
    ///
    /// Recognising the *shape* is deliberately not the whole gate: what makes
    /// this a route is that the binding resolves to a module default-exporting
    /// a controller class (see
    /// [`default_export_controller_class`](Self::default_export_controller_class)),
    /// which is the caller's step. A call that merely looks like this but
    /// binds something else emits nothing.
    pub fn controller_route_bindings(
        &self,
        file_path: &Path,
        content: &str,
    ) -> Vec<ControllerRouteBinding> {
        let Some((sm, module)) = parse_standalone_module(file_path, content) else {
            return Vec::new();
        };

        let mut visitor = ControllerRouteVisitor {
            source_map: sm,
            imports: collect_import_locals(&module),
            bindings: Vec::new(),
        };
        module.visit_with(&mut visitor);
        visitor.bindings
    }

    /// The controller class `content` default-exports, with the methods that
    /// answer an HTTP method (#580 part b).
    ///
    /// The controller half of a class-controller route. Three default-export
    /// shapes reach a class, and nothing else does:
    ///
    /// * `export default class Foo {}` — the class itself;
    /// * `export default new Foo()` — an instance of a class declared here;
    /// * `export default foo` where `foo` is a local binding for either of the
    ///   above (`const foo = new Foo(); export default foo;`).
    ///
    /// A default export that is a function, an object, an instance of a class
    /// from another module, or an anonymous class returns `None`: without a
    /// class declared in this module there is no method list to enumerate and
    /// no name to own the routes.
    ///
    /// A method answers an HTTP method when its NAME is an HTTP verb
    /// (`get`, `post`, …) or when it carries a decorator whose single argument
    /// is a string literal naming one (`@method('GET')`). The two tests are
    /// deliberately asymmetric: a name is weak evidence, so only the seven
    /// verbs a handler is realistically named after count, while an explicit
    /// literal is a declaration and is taken at face value for any method
    /// [`crate::type_manifest::is_http_method`] accepts. Reading the literal
    /// rather than the decorator's name is what keeps this framework-agnostic
    /// AND rejects `@accept('text/csv')`, whose literal is a content type.
    pub fn default_export_controller_class(
        &self,
        file_path: &Path,
        content: &str,
    ) -> Option<ControllerClass> {
        let (sm, module) = parse_standalone_module(file_path, content)?;
        let (name, class) = default_exported_class(&module)?;
        let methods = class
            .body
            .iter()
            .filter_map(|member| match member {
                ClassMember::Method(method) => controller_method(method, &sm),
                _ => None,
            })
            .collect();
        Some(ControllerClass { name, methods })
    }
}

/// Every binding a declarator pattern introduces at its top level: the name
/// itself, or the names a destructuring pattern picks out of the initialiser.
///
/// Nested patterns and rest elements are not descended into. A route module
/// names the handler it exports at the top level of the pattern, and a binding
/// reached any deeper is not the thing the builder returned.
fn destructured_binding_names(pat: &Pat) -> Vec<String> {
    match pat {
        Pat::Ident(ident) => vec![ident.id.sym.to_string()],
        Pat::Object(object) => object
            .props
            .iter()
            .filter_map(|prop| match prop {
                ObjectPatProp::Assign(assign) => Some(assign.key.sym.to_string()),
                ObjectPatProp::KeyValue(kv) => match &*kv.value {
                    Pat::Ident(ident) => Some(ident.id.sym.to_string()),
                    _ => None,
                },
                ObjectPatProp::Rest(_) => None,
            })
            .collect(),
        _ => Vec::new(),
    }
}

/// The HTTP-method literals a call states on an object-literal argument
/// (carrick#665): `builder({ params, method: "PUT" }, handler)`.
///
/// A route builder takes its options as data, and `method` on that data is the
/// verb the route serves, stated outright. Read structurally, with no builder
/// or framework named anywhere: any object-literal argument of the call, its
/// own `method` property, and a value that is a string literal or an array of
/// them. A value that is anything else — a variable, a conditional — states no
/// verb, and neither does a `method` nested inside another object.
///
/// One `method` per call. Two object arguments that disagree state nothing.
fn call_declared_methods(init: &Expr) -> Vec<String> {
    let Expr::Call(call) = init else {
        return Vec::new();
    };
    let mut found: Option<Vec<String>> = None;
    for arg in &call.args {
        let Expr::Object(object) = &*arg.expr else {
            continue;
        };
        for prop in &object.props {
            let PropOrSpread::Prop(prop) = prop else {
                continue;
            };
            let Prop::KeyValue(kv) = &**prop else {
                continue;
            };
            let key = match &kv.key {
                PropName::Ident(id) => id.sym.to_string(),
                PropName::Str(s) => s.value.to_string_lossy().into_owned(),
                _ => continue,
            };
            if key != "method" {
                continue;
            }
            let methods = method_literals(&kv.value);
            if methods.is_empty() {
                continue;
            }
            if found.is_some_and(|existing| existing != methods) {
                return Vec::new();
            }
            found = Some(methods);
        }
    }
    found.unwrap_or_default()
}

/// The HTTP methods an expression states as literals: one string, or an array
/// of them (`["PATCH", "DELETE"]`). Anything that is not a method per
/// [`crate::type_manifest::is_http_method`] makes the whole expression state
/// nothing, so a half-read list can never narrow a route.
fn method_literals(expr: &Expr) -> Vec<String> {
    let one = |expr: &Expr| -> Option<String> {
        let Expr::Lit(Lit::Str(s)) = expr else {
            return None;
        };
        let value = s.value.to_string_lossy().into_owned();
        is_http_method(&value).then(|| value.trim().to_uppercase())
    };
    match expr {
        Expr::Array(array) => {
            let mut methods = Vec::new();
            for element in &array.elems {
                let Some(element) = element else {
                    return Vec::new();
                };
                let Some(method) = one(&element.expr) else {
                    return Vec::new();
                };
                if !methods.contains(&method) {
                    methods.push(method);
                }
            }
            methods
        }
        other => one(other).into_iter().collect(),
    }
}

/// The binding a member-access initialiser is taken off: `route` in `const
/// action = route.action`. `None` for anything else, including a call — a
/// handler the module CALLS to build states its own options, and those are
/// read where the call is.
fn member_root_binding(init: &Expr) -> Option<String> {
    let Expr::Member(member) = init else {
        return None;
    };
    let mut cursor = &*member.obj;
    loop {
        match cursor {
            Expr::Ident(ident) => return Some(ident.sym.to_string()),
            Expr::Member(inner) => cursor = &inner.obj,
            Expr::Paren(paren) => cursor = &paren.expr,
            Expr::TsNonNull(non_null) => cursor = &non_null.expr,
            _ => return None,
        }
    }
}

/// The declared route methods a top-level declarator states, per binding it
/// introduces. Every binding of one declarator shares its initialiser, so a
/// pattern that picks out more than one thing cannot say which of them the
/// verb belongs to and states nothing for any of them.
fn declared_route_methods(pat: &Pat, init: &Expr) -> Vec<(String, Vec<String>)> {
    let methods = call_declared_methods(init);
    if methods.is_empty() {
        return Vec::new();
    }
    let bindings = destructured_binding_names(pat);
    if bindings.len() != 1 {
        return Vec::new();
    }
    bindings
        .into_iter()
        .map(|binding| (binding, methods.clone()))
        .collect()
}

/// The binding a top-level declarator binds to a helper call's result, and
/// that call with the function it is handed last (carrick#5494, see
/// [`BuilderCallback`]). `None` unless the initialiser is a call whose last
/// argument is a function written at the call, and the pattern binds exactly
/// one name: `const { action, loader } = helper(opts, cb)` cannot say which
/// handler `cb` is.
fn builder_callback(sm: &SourceMap, pat: &Pat, init: &Expr) -> Option<(String, BuilderCallback)> {
    let mut init = init;
    while let Expr::Paren(inner) = init {
        init = &inner.expr;
    }
    let Expr::Call(call) = init else {
        return None;
    };
    if !matches!(call.callee, Callee::Expr(_)) {
        return None;
    }
    let last = call.args.last().filter(|arg| arg.spread.is_none())?;
    let callback = inline_function_span(&last.expr)?;
    let [binding] = <[String; 1]>::try_from(destructured_binding_names(pat)).ok()?;
    Some((
        binding,
        BuilderCallback {
            call_start: call.span.lo.0,
            call_end: call.span.hi.0,
            call_line: sm.lookup_char_pos(call.span.lo).line as u32,
            callback_start: callback.lo.0,
            callback_end: callback.hi.0,
        },
    ))
}

/// [`SwcScanner::module_exports`] over a module the caller already parsed on
/// its own source map, so a pass reading the same file for another reason
/// (the handler placement, [`crate::handler_span`]) reads the export list by
/// this one reader rather than its own.
pub(crate) fn module_exports_of(sm: &SourceMap, module: &Module) -> ModuleExports {
    SwcScanner::exports_of(sm, module)
}

/// Parse `content` as a module with its OWN source map, so a caller that only
/// needs an AST (and the line numbers that go with it) is not entangled with
/// the scanner's own map. Returns `None` when the file does not parse; every
/// deterministic pass built on this treats a parse failure as "no facts here",
/// which is what the scanner's candidate pass does too.
/// The span of a function written inline as `expr` (an arrow or a function
/// expression, through parentheses), or `None`.
fn inline_function_span(expr: &Expr) -> Option<swc_common::Span> {
    match expr {
        Expr::Arrow(arrow) => Some(arrow.span),
        Expr::Fn(f) => Some(f.function.span),
        Expr::Paren(inner) => inline_function_span(&inner.expr),
        _ => None,
    }
}

pub(crate) fn parse_standalone_module(
    file_path: &Path,
    content: &str,
) -> Option<(Lrc<SourceMap>, Module)> {
    use swc_common::FileName;
    use swc_ecma_parser::{Parser, StringInput, lexer::Lexer};

    let (syntax, _) = crate::parser::syntax_for_path(file_path);

    let sm: Lrc<SourceMap> = Default::default();
    let source_file = sm.new_source_file(
        Lrc::new(FileName::Real(file_path.to_path_buf())),
        content.to_string(),
    );
    let lexer = Lexer::new(
        syntax,
        Default::default(),
        StringInput::from(&*source_file),
        None,
    );
    let mut parser = Parser::new_from(lexer);
    parser.parse_module().ok().map(|module| (sm, module))
}

/// Local binding name -> the module specifier it was imported from, for every
/// value import in `module`. Type-only imports bind nothing at runtime, so a
/// route can never be bound to one.
pub(crate) fn collect_import_locals(module: &Module) -> HashMap<String, String> {
    let mut imports = HashMap::new();
    for item in &module.body {
        let ModuleItem::ModuleDecl(ModuleDecl::Import(decl)) = item else {
            continue;
        };
        if decl.type_only {
            continue;
        }
        let specifier = decl.src.value.to_string_lossy().into_owned();
        for spec in &decl.specifiers {
            let local = match spec {
                ImportSpecifier::Default(s) => s.local.sym.to_string(),
                ImportSpecifier::Named(s) if !s.is_type_only => s.local.sym.to_string(),
                // `import * as ns from` binds a namespace OBJECT, which is not
                // a callable a route can be bound to.
                _ => continue,
            };
            imports.insert(local, specifier.clone());
        }
    }
    imports
}

/// The class a module default-exports, as `(name, class)`, following a local
/// binding and a `new` expression to the declaration in the SAME module. See
/// [`SwcScanner::default_export_controller_class`] for the shapes covered.
fn default_exported_class(module: &Module) -> Option<(String, &Class)> {
    let mut classes: HashMap<String, &ClassDecl> = HashMap::new();
    let mut locals: HashMap<String, &Expr> = HashMap::new();
    let mut default_export: Option<&Expr> = None;

    for item in &module.body {
        let decl = match item {
            ModuleItem::Stmt(Stmt::Decl(decl)) => Some(decl),
            ModuleItem::ModuleDecl(ModuleDecl::ExportDecl(export)) => Some(&export.decl),
            // `export default class Foo {}` — the class is the export. An
            // anonymous default class has no name to own the routes it would
            // serve, so it is not a controller here.
            ModuleItem::ModuleDecl(ModuleDecl::ExportDefaultDecl(export)) => {
                if let DefaultDecl::Class(class) = &export.decl
                    && let Some(ident) = &class.ident
                {
                    return Some((ident.sym.to_string(), &class.class));
                }
                None
            }
            ModuleItem::ModuleDecl(ModuleDecl::ExportDefaultExpr(export)) => {
                default_export = Some(&export.expr);
                None
            }
            _ => None,
        };
        match decl {
            Some(Decl::Class(class)) => {
                classes.insert(class.ident.sym.to_string(), class);
            }
            Some(Decl::Var(var)) => {
                for declarator in &var.decls {
                    if let Pat::Ident(ident) = &declarator.name
                        && let Some(init) = &declarator.init
                    {
                        locals.insert(ident.id.sym.to_string(), init);
                    }
                }
            }
            _ => {}
        }
    }

    // Depth cap: a default export chained through more local bindings than
    // this is indistinguishable from a mis-resolution, and each hop is a
    // guess about a value we cannot evaluate.
    const MAX_BINDING_HOPS: usize = 4;
    let mut expr = default_export?;
    for _ in 0..MAX_BINDING_HOPS {
        match unwrap_expr(expr) {
            // `export default new Foo()`
            Expr::New(new_expr) => {
                let Expr::Ident(ident) = unwrap_expr(&new_expr.callee) else {
                    return None;
                };
                let class = classes.get(&ident.sym.to_string())?;
                return Some((class.ident.sym.to_string(), &class.class));
            }
            // `export default Foo` (the class) or `export default foo` (a
            // local binding for one).
            Expr::Ident(ident) => {
                let name = ident.sym.to_string();
                if let Some(class) = classes.get(&name) {
                    return Some((class.ident.sym.to_string(), &class.class));
                }
                expr = locals.get(&name)?;
            }
            _ => return None,
        }
    }
    None
}

/// Strip the wrappers that do not change which value an expression names, so
/// `export default (new Foo() as Controller)` reads like `new Foo()`.
pub(crate) fn unwrap_expr(expr: &Expr) -> &Expr {
    match expr {
        Expr::Paren(inner) => unwrap_expr(&inner.expr),
        Expr::TsAs(inner) => unwrap_expr(&inner.expr),
        Expr::TsNonNull(inner) => unwrap_expr(&inner.expr),
        Expr::TsSatisfies(inner) => unwrap_expr(&inner.expr),
        other => other,
    }
}

/// The HTTP method a controller method answers, or `None` when it answers
/// none — a helper, not a route. See
/// [`SwcScanner::default_export_controller_class`] for the rule.
/// The 1-based line a class member's own DECLARATION opens on: its first
/// decorator when it carries any, and the member itself otherwise
/// (carrick#745).
///
/// A route emitted from a controller class states no response expression, so
/// the type layer resolves the handler FUNCTION and reads its return. The line
/// it resolves that function by has to be the declaration's first line: the
/// row's own `line_number` is the method's NAME (where a reader is sent), and
/// anchoring a function lookup there lets an arrow one line below the name tie
/// with the method and win on being smaller. The member's own span start is
/// the same line in every AST seen so far, but that is a property of the
/// parser rather than a statement, so the two are compared here and the
/// earlier one is taken.
fn class_member_declaration_line(method: &ClassMethod, source_map: &Lrc<SourceMap>) -> usize {
    let member = source_map.lookup_char_pos(method.span.lo).line;
    method
        .function
        .decorators
        .iter()
        .map(|decorator| source_map.lookup_char_pos(decorator.span.lo).line)
        .min()
        .map_or(member, |first| first.min(member))
}

/// Whether a handler's DECLARED return states that it returns no value
/// (carrick#745).
///
/// A controller handler annotated `: void` writes its payload somewhere this
/// layer cannot read — an assignment onto a context object, a helper, a
/// stream. Its return type is therefore the truth about the FUNCTION and a
/// falsehood about the ROUTE, and publishing it as the response contract is
/// the failure carrick#498 already caught on the subscriber side: a `void`
/// contract self-checks clean and reads incompatible against every correctly
/// typed consumer. The row says "no payload" instead, and the manifest keeps
/// its honest unknown.
///
/// Only an ANNOTATION counts. An unannotated handler states nothing here and
/// is left to the compiler, which is the better instrument for what a body
/// returns. `Promise<void>` is the same statement written by an async
/// handler — the wrapper is TypeScript's own, not a library's.
fn declares_no_payload_return(function: &Function) -> bool {
    fn states_no_value(ts_type: &TsType) -> bool {
        match ts_type {
            TsType::TsKeywordType(keyword) => matches!(
                keyword.kind,
                TsKeywordTypeKind::TsVoidKeyword
                    | TsKeywordTypeKind::TsUndefinedKeyword
                    | TsKeywordTypeKind::TsNeverKeyword
            ),
            TsType::TsTypeRef(reference) => {
                let TsEntityName::Ident(name) = &reference.type_name else {
                    return false;
                };
                if name.sym.as_ref() != "Promise" {
                    return false;
                }
                reference
                    .type_params
                    .as_ref()
                    .and_then(|params| params.params.first())
                    .is_some_and(|inner| states_no_value(inner))
            }
            _ => false,
        }
    }

    function
        .return_type
        .as_ref()
        .is_some_and(|annotation| states_no_value(&annotation.type_ann))
}

fn controller_method(
    method: &ClassMethod,
    source_map: &Lrc<SourceMap>,
) -> Option<ControllerMethod> {
    // Constructors, getters and setters are not request handlers.
    if method.kind != MethodKind::Method {
        return None;
    }
    let name = match &method.key {
        PropName::Ident(id) => id.sym.to_string(),
        PropName::Str(s) => s.value.to_string_lossy().into_owned(),
        _ => return None,
    };
    let http_method = declared_http_method(&method.function.decorators).or_else(|| {
        VERB_NAMED_METHODS
            .contains(&name.as_str())
            .then(|| name.to_uppercase())
    })?;
    let span = method.span;
    Some(ControllerMethod {
        name,
        http_method,
        // The method's NAME, not its span: a decorated method's span opens at
        // the first decorator, which would report the route a line or two
        // above the handler a reader is being sent to.
        line_number: source_map.lookup_char_pos(method.key.span().lo).line,
        declaration_line: class_member_declaration_line(method, source_map),
        returns_no_payload: declares_no_payload_return(&method.function),
        span_start: span.lo.0,
        span_end: span.hi.0,
    })
}

/// The HTTP method a decorator declares outright: a call with exactly one
/// argument, a plain string literal, naming an HTTP method. One argument is
/// required so a multi-argument decorator (`@roles('GET', 'admin')`) cannot
/// contribute a method by accident.
fn declared_http_method(decorators: &[Decorator]) -> Option<String> {
    decorators.iter().find_map(|decorator| {
        let Expr::Call(call) = &*decorator.expr else {
            return None;
        };
        let [arg] = call.args.as_slice() else {
            return None;
        };
        if arg.spread.is_some() {
            return None;
        }
        let Expr::Lit(Lit::Str(literal)) = &*arg.expr else {
            return None;
        };
        let value = literal.value.to_string_lossy().into_owned();
        crate::type_manifest::is_http_method(&value).then(|| value.trim().to_uppercase())
    })
}

/// Method names that are strong enough evidence on their own to make a
/// controller method a route. Deliberately the seven verbs a handler is
/// realistically named after — not every method
/// [`crate::type_manifest::is_http_method`] accepts, because a class is far
/// more likely to have a `connect` or `trace` helper than to serve one.
const VERB_NAMED_METHODS: &[&str] = &["get", "post", "put", "patch", "delete", "head", "options"];

/// The origin a decorator declared in the scanned module itself carries, so a
/// class decorator and a verb decorator that are both local compare equal.
/// A module specifier can never be this: it is not a path.
const LOCAL_DECORATOR_ORIGIN: &str = "<declared in this module>";

/// The HTTP method a ROUTE DECORATOR's name states, or `None` when the name
/// states no method.
///
/// The seven verbs [`VERB_NAMED_METHODS`] holds, plus one more word: `sse`.
/// A server-sent-events route is served over an ordinary GET whose response
/// is a stream, so a decorator named after it states a route and states GET —
/// and until it is read here such a route can only ever be the model's
/// reading, which means it can never enforce.
///
/// `sse` is protocol vocabulary, the same standing `publish` and `subscribe`
/// already have in the pub/sub gate: a transport's own name for a thing, not a
/// library's. No package supplies it and no list of libraries is consulted
/// here. This is deliberately narrower than the method NAME rule
/// [`VERB_NAMED_METHODS`] serves: a method merely NAMED `sse` is not a route,
/// while a decorator is a registration by construction.
fn decorator_http_method(decorator_name: &str) -> Option<String> {
    let name = decorator_name.trim().to_lowercase();
    if VERB_NAMED_METHODS.contains(&name.as_str()) {
        return Some(name.to_uppercase());
    }
    (name == "sse").then(|| "GET".to_string())
}

/// The cooked text of one template-literal chunk, falling back to its raw
/// text when the chunk carries an escape the parser did not cook.
fn quasi_text(quasi: &TplElement) -> String {
    quasi
        .cooked
        .as_ref()
        .map(|cooked| cooked.to_string_lossy().into_owned())
        .unwrap_or_else(|| quasi.raw.to_string())
}

/// The identifier a URL expression opens with: the expression itself, the
/// root of a member chain (`config` in `config.url`), the first interpolation
/// of a template that opens with one, or the left-most operand of a `+`.
fn leading_ident(expr: &Expr) -> Option<&Ident> {
    match unwrap_expr(expr) {
        Expr::Ident(ident) => Some(ident),
        Expr::Member(member) => leading_ident(&member.obj),
        Expr::Tpl(tpl) if quasi_text(tpl.quasis.first()?).is_empty() => {
            leading_ident(tpl.exprs.first()?)
        }
        Expr::Bin(bin) if bin.op == BinaryOp::Add => leading_ident(&bin.left),
        _ => None,
    }
}

/// Flatten a left-associated `a + b + c` into its parts, in source order.
/// Anything that is not an addition is one part.
fn flatten_add_parts<'a>(expr: &'a Expr, parts: &mut Vec<&'a Expr>) {
    match unwrap_expr(expr) {
        Expr::Bin(bin) if bin.op == BinaryOp::Add => {
            flatten_add_parts(&bin.left, parts);
            flatten_add_parts(&bin.right, parts);
        }
        other => parts.push(other),
    }
}

/// Whether `content` could carry a decorator at all, without parsing it.
///
/// A decorator's `@` opens a line or follows whitespace and is followed by an
/// identifier. An import specifier's `@scope/pkg` follows a quote, and an
/// address in a string follows the local part, so both fall out. A necessary
/// condition only: the parse decides.
fn may_declare_decorators(content: &str) -> bool {
    let bytes = content.as_bytes();
    bytes.iter().enumerate().any(|(index, byte)| {
        *byte == b'@'
            && bytes
                .get(index + 1)
                .is_some_and(|next| next.is_ascii_alphabetic() || *next == b'_')
            && match index.checked_sub(1) {
                None => true,
                Some(previous) => bytes[previous].is_ascii_whitespace(),
            }
    })
}

/// A decorator's callee name and its arguments, for the `@Name(args)` form.
/// A decorator that is a bare identifier (`@Injectable`) or a member
/// expression states nothing this reads.
pub(crate) fn decorator_call(decorator: &Decorator) -> Option<(String, &[ExprOrSpread])> {
    let Expr::Call(call) = &*decorator.expr else {
        return None;
    };
    let Callee::Expr(callee) = &call.callee else {
        return None;
    };
    let Expr::Ident(ident) = unwrap_expr(callee) else {
        return None;
    };
    Some((ident.sym.to_string(), call.args.as_slice()))
}

/// The single string-literal argument a decorator carries, `Some("")` for a
/// decorator called with no arguments at all, and `None` for anything else.
fn decorator_string_argument(args: &[ExprOrSpread]) -> Option<String> {
    match args {
        [] => Some(String::new()),
        [arg] if arg.spread.is_none() => literal_string(&arg.expr),
        _ => None,
    }
}

/// What a verb decorator's arguments state as the method's path: the
/// literal paths, one route each, and the array elements that are no
/// literal.
struct MethodPaths<'a> {
    /// Each literal path, with its position when it came from an array.
    literals: Vec<(Option<usize>, String)>,
    unread: Vec<&'a Expr>,
}

/// The paths a verb decorator states: what [`decorator_string_argument`]
/// reads, or an array of them. `None` for any other argument.
fn decorator_path_arguments(args: &[ExprOrSpread]) -> Option<MethodPaths<'_>> {
    if let Some(path) = decorator_string_argument(args) {
        return Some(MethodPaths {
            literals: vec![(None, path)],
            unread: Vec::new(),
        });
    }
    let [arg] = args else {
        return None;
    };
    if arg.spread.is_some() {
        return None;
    }
    let Expr::Array(array) = unwrap_expr(&arg.expr) else {
        return None;
    };
    let mut paths = MethodPaths {
        literals: Vec::new(),
        unread: Vec::new(),
    };
    for (index, element) in array.elems.iter().enumerate() {
        match element {
            Some(element) if element.spread.is_none() => match literal_string(&element.expr) {
                Some(text) => paths.literals.push((Some(index), text)),
                None => paths.unread.push(&element.expr),
            },
            Some(element) => paths.unread.push(&element.expr),
            None => {}
        }
    }
    Some(paths)
}

/// The text of a string literal or of a template literal with no
/// substitution, `None` for any other expression.
pub(crate) fn literal_string(expr: &Expr) -> Option<String> {
    match expr {
        Expr::Lit(Lit::Str(literal)) => Some(literal.value.to_string_lossy().into_owned()),
        Expr::Tpl(tpl) if tpl.exprs.is_empty() && tpl.quasis.len() == 1 => tpl.quasis[0]
            .cooked
            .as_ref()
            .map(|cooked| cooked.to_string_lossy().into_owned()),
        _ => None,
    }
}

/// What a class decorator's one argument states about the controller prefix
/// (carrick#3422): a literal, or an object whose `path` is a literal, states
/// it; an object with no `path` key states the empty prefix, as a call with no
/// argument does; anything else (a `path` that is an array, an identifier, a
/// substitution template, a spread or a computed key) states nothing.
enum ClassPrefixStatement {
    Stated(String),
    Empty,
}

fn class_prefix_statement(arg: &ExprOrSpread) -> Option<ClassPrefixStatement> {
    if arg.spread.is_some() {
        return None;
    }
    if let Some(text) = literal_string(&arg.expr) {
        return Some(ClassPrefixStatement::Stated(text));
    }
    let Expr::Object(object) = unwrap_expr(&arg.expr) else {
        return None;
    };
    let mut path: Option<&Expr> = None;
    for prop in &object.props {
        let PropOrSpread::Prop(prop) = prop else {
            return None;
        };
        let Prop::KeyValue(kv) = &**prop else {
            // A shorthand `path`, a method or an accessor named `path` is not a literal.
            if matches!(&**prop, Prop::Shorthand(id) if &*id.sym == "path") {
                return None;
            }
            continue;
        };
        match &kv.key {
            PropName::Ident(id) if &*id.sym == "path" => path = Some(&kv.value),
            PropName::Str(s) if s.value.to_string_lossy() == "path" => path = Some(&kv.value),
            PropName::Computed(_) => return None,
            _ => {}
        }
    }
    match path {
        None => Some(ClassPrefixStatement::Empty),
        Some(value) => literal_string(value).map(ClassPrefixStatement::Stated),
    }
}

/// Join a class decorator's prefix to a method decorator's path, in the
/// router's canonical spelling. Either half may be empty; the result always
/// opens with a slash.
fn join_decorator_path(prefix: &str, path: &str) -> String {
    let prefix = prefix.trim().trim_matches('/');
    let path = path.trim().trim_matches('/');
    match (prefix.is_empty(), path.is_empty()) {
        (true, true) => "/".to_string(),
        (true, false) => format!("/{path}"),
        (false, true) => format!("/{prefix}"),
        (false, false) => format!("/{prefix}/{path}"),
    }
}

/// Collects the routes a decorated class declares. See
/// [`SwcScanner::decorator_routes`] for the rule and why it names no
/// framework.
struct DecoratorRouteVisitor {
    source_map: Lrc<SourceMap>,
    /// Local binding name -> module specifier, for this file's value imports.
    /// Read to tell whether a class decorator and the verbs on its methods
    /// come from the same place.
    imports: HashMap<String, String>,
    routes: Vec<DecoratorRoute>,
    unread: Vec<UnreadDecoratorPath>,
}

/// One verb-decorated method of a class: what its decorator states, and where
/// the method itself is.
struct VerbDecoratedMethod {
    http_method: String,
    /// Each literal path the decorator states, one route each.
    paths: Vec<(Option<usize>, String)>,
    /// The array elements of the decorator's path that are no literal.
    unread: Vec<UnreadDecoratorPath>,
    /// Where the verb decorator came from: the module it was imported from,
    /// or this module when it is declared here.
    decorator_origin: String,
    name: String,
    line_number: usize,
    declaration_line: usize,
    returns_no_payload: bool,
    span_start: u32,
    span_end: u32,
    /// What `@Version(...)` on the method states (carrick#3422).
    version: RawVersion,
}

impl DecoratorRouteVisitor {
    /// Every route a decorated method of `class` states, before the prefix is
    /// known. A method carrying two verb decorators serves two routes and is
    /// reported twice.
    fn verb_decorated_methods(&self, class: &Class) -> Vec<VerbDecoratedMethod> {
        let mut methods = Vec::new();
        for member in &class.body {
            let ClassMember::Method(method) = member else {
                continue;
            };
            // Constructors, getters and setters are not request handlers.
            if method.kind != MethodKind::Method {
                continue;
            }
            let name = match &method.key {
                PropName::Ident(id) => id.sym.to_string(),
                PropName::Str(s) => s.value.to_string_lossy().into_owned(),
                _ => continue,
            };
            for decorator in &method.function.decorators {
                let Some((decorator_name, args)) = decorator_call(decorator) else {
                    continue;
                };
                // Not every method [`is_http_method`] accepts: `@Trace()` and
                // `@Connect()` are far likelier to be observability or
                // lifecycle than a route, which is the same call
                // `VERB_NAMED_METHODS` already makes for method NAMES.
                let Some(http_method) = decorator_http_method(&decorator_name) else {
                    continue;
                };
                let Some(stated) = decorator_path_arguments(args) else {
                    continue;
                };
                let unread = stated
                    .unread
                    .iter()
                    .map(|expr| UnreadDecoratorPath {
                        decorator: decorator_name.clone(),
                        line_number: self.source_map.lookup_char_pos(expr.span().lo).line,
                        span_start: expr.span().lo.0,
                        span_end: expr.span().hi.0,
                    })
                    .collect();
                let decorator_origin = self.origin(&decorator_name);
                let version = handler_version(
                    &method.function.decorators,
                    &self.imports,
                    &decorator_origin,
                    |name| self.origin(name),
                );
                methods.push(VerbDecoratedMethod {
                    http_method,
                    paths: stated.literals,
                    unread,
                    decorator_origin,
                    name: name.clone(),
                    // The method's NAME, not its span: the span opens at the
                    // first decorator, which would report the route a line or
                    // two above the handler a reader is being sent to.
                    line_number: self.source_map.lookup_char_pos(method.key.span().lo).line,
                    declaration_line: class_member_declaration_line(method, &self.source_map),
                    returns_no_payload: declares_no_payload_return(&method.function),
                    span_start: method.span.lo.0,
                    span_end: method.span.hi.0,
                    version,
                });
            }
        }
        methods
    }

    /// Where a decorator's name comes from: the module it was imported from,
    /// or this module when nothing imports it.
    fn origin(&self, name: &str) -> String {
        self.imports
            .get(name)
            .cloned()
            .unwrap_or_else(|| LOCAL_DECORATOR_ORIGIN.to_string())
    }

    /// The prefix the class decorator states, or `None` when the class states
    /// no single one.
    ///
    /// The routing decorator is the one that comes from the same place as the
    /// verbs on the methods. That is what tells `@Controller("api/users")`
    /// from the `@ApiTags("people")` beside it, without either name appearing
    /// here.
    ///
    /// Two tiers, and the first one that has any candidate at all decides
    /// (carrick#804, settling carrick#743):
    ///
    /// 1. a same-origin decorator carrying ONE string literal — the prefix it
    ///    states;
    /// 2. failing that, a same-origin decorator carrying NO arguments — the
    ///    empty prefix, so the class's routes hang off the root. `@Controller()`
    ///    is as common a shape as `@Controller("users")`, and declining it did
    ///    not leave those routes unread: it left them to the model, which named
    ///    one after its handler and put a path the application does not serve
    ///    into the index. An invented route is worse than a missing one — a
    ///    consumer call that matches nothing is visible, a producer nothing
    ///    serves is not.
    ///
    /// The tiers do not compete, which is what keeps this from costing recall:
    /// a class whose routing decorator states a string is read exactly as
    /// before, however many argument-less decorators sit beside it. Only a
    /// class where NOTHING states a string reaches tier 2.
    ///
    /// Within a tier, two candidates state two prefixes and the class states
    /// nothing: the same "two statements disagree, so drop" rule the rest of
    /// the scanner applies.
    ///
    /// The corroboration is what makes tier 2 a reading rather than a guess:
    /// an argument-less class decorator on its own says nothing, and the verbs
    /// beside it are what say this class routes. A class with no
    /// verb-decorated method never reaches here.
    fn class_prefix<'a>(
        &self,
        class: &'a Class,
        methods: &[VerbDecoratedMethod],
    ) -> Option<(String, RawVersion)> {
        let verb_origins: HashSet<&str> = methods
            .iter()
            .map(|method| method.decorator_origin.as_str())
            .collect();
        let same_origin_arguments = |decorator: &'a Decorator| -> Option<&'a [ExprOrSpread]> {
            let (name, args) = decorator_call(decorator)?;
            verb_origins
                .contains(self.origin(&name).as_str())
                .then_some(args)
        };
        let stated: Vec<(String, RawVersion)> = class
            .decorators
            .iter()
            .filter_map(same_origin_arguments)
            .filter_map(|args| {
                let [arg] = args else {
                    return None;
                };
                match class_prefix_statement(arg)? {
                    ClassPrefixStatement::Stated(text) => {
                        Some((text, controller_version(arg, &self.imports)))
                    }
                    ClassPrefixStatement::Empty => None,
                }
            })
            .collect();
        let candidates = if stated.is_empty() {
            class
                .decorators
                .iter()
                .filter_map(same_origin_arguments)
                .filter_map(|args| match args {
                    [] => Some((String::new(), RawVersion::Absent)),
                    [arg] => matches!(
                        class_prefix_statement(arg),
                        Some(ClassPrefixStatement::Empty)
                    )
                    .then(|| (String::new(), controller_version(arg, &self.imports))),
                    _ => None,
                })
                .collect()
        } else {
            stated
        };
        match candidates.len() {
            1 => candidates.into_iter().next(),
            0 => None,
            _ => {
                tracing::debug!(
                    "A class carries two decorators from the verbs' own module that each \
                     state a prefix: no decorator route emitted"
                );
                None
            }
        }
    }
}

impl Visit for DecoratorRouteVisitor {
    fn visit_class_decl(&mut self, node: &ClassDecl) {
        node.visit_children_with(self);

        let methods = self.verb_decorated_methods(&node.class);
        if methods.is_empty() {
            return;
        }
        let Some((prefix, class_version)) = self.class_prefix(&node.class, &methods) else {
            return;
        };
        let class_name = node.ident.sym.to_string();
        for method in methods {
            // The nearest statement wins: the handler's, then the controller's.
            let version = match method.version.for_origin(&method.decorator_origin) {
                RouteVersion::Inherit => class_version.for_origin(&method.decorator_origin),
                stated => stated,
            };
            self.unread.extend(method.unread);
            for (array_index, path) in method.paths {
                self.routes.push(DecoratorRoute {
                    path: join_decorator_path(&prefix, &path),
                    method: method.http_method.clone(),
                    class_name: class_name.clone(),
                    handler: method.name.clone(),
                    line_number: method.line_number,
                    declaration_line: method.declaration_line,
                    returns_no_payload: method.returns_no_payload,
                    span_start: method.span_start,
                    span_end: method.span_end,
                    origin: method.decorator_origin.clone(),
                    version: version.clone(),
                    array_index,
                });
            }
        }
    }
}

/// Collects `router('/path', …, controller)` bindings. See
/// [`SwcScanner::controller_route_bindings`] for the shape and why it is gated
/// on imports rather than on any framework name.
struct ControllerRouteVisitor {
    source_map: Lrc<SourceMap>,
    /// Local binding name -> module specifier, for this file's value imports.
    imports: HashMap<String, String>,
    bindings: Vec<ControllerRouteBinding>,
}

impl Visit for ControllerRouteVisitor {
    fn visit_call_expr(&mut self, node: &CallExpr) {
        node.visit_children_with(self);

        let Callee::Expr(callee) = &node.callee else {
            return;
        };
        // The binder is a callable another module supplies.
        let Expr::Ident(callee_ident) = unwrap_expr(callee) else {
            return;
        };
        if !self.imports.contains_key(&callee_ident.sym.to_string()) {
            return;
        }
        // `binder(path, handler)` at minimum; middleware may sit between them.
        let ([first, .., last], false) = (
            node.args.as_slice(),
            node.args.iter().any(|arg| arg.spread.is_some()),
        ) else {
            return;
        };
        let Expr::Lit(Lit::Str(path)) = &*first.expr else {
            return;
        };
        let path = path.value.to_string_lossy().into_owned();
        if !is_producer_route_path(&path) {
            return;
        }
        let Expr::Ident(handler) = unwrap_expr(&last.expr) else {
            return;
        };
        let binding = handler.sym.to_string();
        let Some(import_source) = self.imports.get(&binding).cloned() else {
            return;
        };
        let span = node.span;
        self.bindings.push(ControllerRouteBinding {
            path,
            binding,
            import_source,
            line_number: self.source_map.lookup_char_pos(span.lo).line,
            span_start: span.lo.0,
            span_end: span.hi.0,
        });
    }
}

/// Whether `path` can be the path of a PRODUCER — a route this service serves.
///
/// A served route is a path on this origin, so it is absolute: it starts with
/// `/`. A template literal counts when its *static head* does
/// (`` `/orders/${id}` ``), which is what the leading-backtick strip covers.
///
/// The contrast with [`RouteDescriptorVisitor::is_route_shaped_path`] is the
/// whole point of having two predicates, and it is directional (#580). A
/// CONSUMER names someone else's origin, so a full `http(s)://` URL is a
/// legitimate outbound target. A producer never serves one: a string that is
/// a full URL under a server-side route call is a schema `$id`, a redirect
/// target, or a validator argument — never the path the route is mounted at.
/// Bare tokens are rejected on the same reasoning (`GET` is a method literal,
/// `text/csv` a content type; neither is a path).
pub fn is_producer_route_path(path: &str) -> bool {
    let trimmed = path.trim();
    trimmed
        .strip_prefix('`')
        .unwrap_or(trimmed)
        .starts_with('/')
}

/// Collects deterministic route descriptors (`{ method, path, handler }` with
/// literal method + path) for the no-LLM emission path (#234). The shape guard
/// is shared with the recall-boost candidate via
/// [`CandidateVisitor::route_descriptor`], but the deterministic gate is
/// strictly narrower (#241): a descriptor is emitted only when it is a *direct
/// element of an array literal* (a routes registry, not a standalone config
/// object) and its path is *producer-route-shaped* (leading `/`, not a bare
/// token like `some-message` and not a full URL, #580). Anything failing this
/// gate is left for the LLM extraction path; only genuine route registries are
/// authoritative.
struct RouteDescriptorVisitor {
    source_map: Lrc<SourceMap>,
    /// How many function bodies enclose the node being visited.
    function_depth: usize,
    endpoints: Vec<RouteDescriptorEndpoint>,
    data_arrays: Vec<DescriptorDataArray>,
}

impl RouteDescriptorVisitor {
    /// A path is route-shaped when it is an absolute path (`/widgets`) or an
    /// http(s) URL. This rejects bare tokens (`some-message`), RPC method names,
    /// and other non-route strings that happen to sit under a `path` key.
    ///
    /// CONSUMER-side only. A producer's path must additionally be absolute —
    /// see [`is_producer_route_path`], which owns that direction.
    fn is_route_shaped_path(path: &str) -> bool {
        let trimmed = path.trim();
        trimmed.starts_with('/')
            || trimmed.starts_with("http://")
            || trimmed.starts_with("https://")
    }

    /// The endpoint for `node` when it carries a literal method + a
    /// route-shaped literal path. Used only for object literals that are
    /// direct elements of an array literal (the registry context, #241).
    fn gated_endpoint(&self, node: &ObjectLit) -> Option<RouteDescriptorEndpoint> {
        let descriptor = CandidateVisitor::route_descriptor(node)?;
        // The deterministic path requires literal method *and* path; a
        // descriptor missing either keeps only its recall-boost candidate.
        let (Some(method), Some(path)) = (descriptor.method, descriptor.path) else {
            return None;
        };
        // #241: reject non-route paths (bare tokens, RPC method names) so a
        // config object that merely carries `method`/`path` keys is not
        // fabricated as an endpoint. #580: this is the PRODUCER side, so a
        // full URL is rejected too — it is never the path a route is served
        // at.
        if !is_producer_route_path(&path) {
            return None;
        }
        let span = node.span;
        Some(RouteDescriptorEndpoint {
            method,
            path,
            handler: descriptor.handler,
            handler_followable: descriptor.handler_followable,
            line_number: self.source_map.lookup_char_pos(span.lo).line,
            span_start: span.lo.0,
            span_end: span.hi.0,
        })
    }

    /// The name a property is declared under, when it is a plain name.
    fn property_name(prop: &Prop) -> Option<String> {
        let key = match prop {
            Prop::KeyValue(kv) => &kv.key,
            Prop::Method(method) => &method.key,
            Prop::Getter(getter) => &getter.key,
            Prop::Setter(setter) => &setter.key,
            Prop::Shorthand(ident) => return Some(ident.sym.to_string()),
            Prop::Assign(assign) => return Some(assign.key.sym.to_string()),
        };
        match key {
            PropName::Ident(id) => Some(id.sym.to_string()),
            PropName::Str(s) => Some(s.value.to_string_lossy().into_owned()),
            _ => None,
        }
    }

    /// Whether the record names a handler: a property called `handler` in any
    /// case, with any value.
    fn names_a_handler(record: &ObjectLit) -> bool {
        record.props.iter().any(|prop| {
            matches!(prop, PropOrSpread::Prop(prop)
                if Self::property_name(prop).is_some_and(|name| name.eq_ignore_ascii_case("handler")))
        })
    }

    /// Whether `expr`, past the wrappers that only restate its type, is a
    /// scalar literal: a string, number, bigint, boolean, `null`,
    /// `undefined`, a template literal, or a signed number.
    fn is_scalar_literal(expr: &Expr) -> bool {
        match expr {
            Expr::Paren(inner) => Self::is_scalar_literal(&inner.expr),
            Expr::TsAs(inner) => Self::is_scalar_literal(&inner.expr),
            Expr::TsSatisfies(inner) => Self::is_scalar_literal(&inner.expr),
            Expr::TsNonNull(inner) => Self::is_scalar_literal(&inner.expr),
            Expr::TsTypeAssertion(inner) => Self::is_scalar_literal(&inner.expr),
            Expr::TsConstAssertion(inner) => Self::is_scalar_literal(&inner.expr),
            Expr::Lit(Lit::Str(_) | Lit::Num(_) | Lit::BigInt(_) | Lit::Bool(_) | Lit::Null(_)) => {
                true
            }
            Expr::Tpl(_) => true,
            Expr::Ident(id) => &*id.sym == "undefined",
            Expr::Unary(unary) => {
                matches!(unary.op, UnaryOp::Minus | UnaryOp::Plus)
                    && matches!(Self::strip_wrappers(&unary.arg), Expr::Lit(Lit::Num(_)))
            }
            _ => false,
        }
    }

    fn strip_wrappers(expr: &Expr) -> &Expr {
        match expr {
            Expr::Paren(inner) => Self::strip_wrappers(&inner.expr),
            Expr::TsAs(inner) => Self::strip_wrappers(&inner.expr),
            Expr::TsSatisfies(inner) => Self::strip_wrappers(&inner.expr),
            Expr::TsNonNull(inner) => Self::strip_wrappers(&inner.expr),
            Expr::TsTypeAssertion(inner) => Self::strip_wrappers(&inner.expr),
            Expr::TsConstAssertion(inner) => Self::strip_wrappers(&inner.expr),
            other => other,
        }
    }

    /// Whether the record carries a member that states something beyond
    /// identity: a property other than `method`/`path` whose value is not a
    /// scalar literal, a shorthand, a method, a getter or setter, or a spread.
    /// A documentation entry states its responses, parameters or a body; a
    /// record of bookkeeping carries only scalars.
    fn states_a_contract(record: &ObjectLit) -> bool {
        record.props.iter().any(|prop| {
            let PropOrSpread::Prop(prop) = prop else {
                return true;
            };
            match &**prop {
                Prop::KeyValue(kv) => {
                    let identity = Self::property_name(prop)
                        .is_some_and(|name| name == "method" || name == "path");
                    !identity && !Self::is_scalar_literal(&kv.value)
                }
                _ => true,
            }
        })
    }
}

impl Visit for RouteDescriptorVisitor {
    fn visit_array_lit(&mut self, node: &ArrayLit) {
        // #241: only object literals that are *direct elements* of an array
        // (a routes registry) qualify for deterministic emission. A standalone
        // config object — e.g. an axios `{ method, path, headers }` options bag
        // — never reaches the gate, so it falls through to the LLM path.
        //
        // carrick#3082: a record naming a handler is a route. A handler-less
        // record is one only in a table that declares routes: every
        // handler-less record states a contract beyond its identity, and the
        // array is a declaration of the module, not a value a function builds
        // (a test expectation, a payload, a list of calls to make).
        let mut handled = Vec::new();
        let mut handler_less: Vec<(RouteDescriptorEndpoint, &ObjectLit)> = Vec::new();
        for element in node.elems.iter().flatten() {
            let Expr::Object(obj) = &*element.expr else {
                continue;
            };
            let Some(endpoint) = self.gated_endpoint(obj) else {
                continue;
            };
            if Self::names_a_handler(obj) {
                handled.push(endpoint);
            } else {
                handler_less.push((endpoint, obj));
            }
        }
        self.endpoints.extend(handled);

        let reason = if handler_less.is_empty() {
            None
        } else if self.function_depth > 0 {
            Some(DescriptorDataReason::InsideFunction)
        } else if !handler_less
            .iter()
            .all(|(_, record)| Self::states_a_contract(record))
        {
            Some(DescriptorDataReason::NoContractMember)
        } else {
            None
        };
        match reason {
            None => self
                .endpoints
                .extend(handler_less.into_iter().map(|(endpoint, _)| endpoint)),
            Some(reason) => self.data_arrays.push(DescriptorDataArray {
                line_number: self.source_map.lookup_char_pos(node.span.lo).line,
                spans: handler_less
                    .iter()
                    .map(|(endpoint, _)| (endpoint.span_start, endpoint.span_end))
                    .collect(),
                reason,
            }),
        }
        node.visit_children_with(self);
    }

    fn visit_function(&mut self, node: &Function) {
        self.function_depth += 1;
        node.visit_children_with(self);
        self.function_depth -= 1;
    }

    fn visit_arrow_expr(&mut self, node: &ArrowExpr) {
        self.function_depth += 1;
        node.visit_children_with(self);
        self.function_depth -= 1;
    }

    fn visit_constructor(&mut self, node: &Constructor) {
        self.function_depth += 1;
        node.visit_children_with(self);
        self.function_depth -= 1;
    }

    fn visit_getter_prop(&mut self, node: &GetterProp) {
        self.function_depth += 1;
        node.visit_children_with(self);
        self.function_depth -= 1;
    }

    fn visit_setter_prop(&mut self, node: &SetterProp) {
        self.function_depth += 1;
        node.visit_children_with(self);
        self.function_depth -= 1;
    }
}

/// The salient parts of a route-descriptor object literal
/// (`{ method, path, handler }`): the HTTP method literal (when it is a string
/// literal), the path literal snippet (when present) and the handler identifier
/// (when it is a bare identifier reference).
struct RouteDescriptor {
    method: Option<String>,
    path: Option<String>,
    handler: Option<String>,
    /// See [`RouteDescriptorEndpoint::handler_followable`].
    handler_followable: bool,
}

/// Visitor that collects potential API call sites.
struct CandidateVisitor {
    candidates: Vec<CandidateTarget>,
    source_map: Lrc<SourceMap>,
    function_stack: Vec<String>,
    /// Local binding names imported from a known network/data-fetching package
    /// (e.g. `axios` from `import axios from 'axios'`). Calls rooted at one of
    /// these are emitted as candidates regardless of method name, so bespoke
    /// client wrappers (`client.users.list()`) are not missed.
    network_import_locals: HashSet<String>,
    /// Span ranges already emitted, so the broadened signals below don't push
    /// the same call site twice (candidate ids are span-based).
    seen_spans: HashSet<(u32, u32)>,
    /// Depth of enclosing `await` expressions. An awaited call with a string
    /// argument is a strong network-call signal even when the callee name is
    /// unknown.
    await_depth: usize,
    /// True when this file imports a package the cloud /framework-detect step
    /// flagged as a messaging client (NATS, Redis, Kafka, …). This is the gate
    /// for Signal 7 (pub/sub call-site surfacing): the publish/subscribe shape
    /// (`obj.method("topic", payload)`) is indistinguishable from
    /// `socket.emit('x')` / `logger.info('x')`, so surfacing it unconditionally
    /// broke the socket-skip invariant and risked corpus-1. Socket libraries are
    /// listed in `socket_clients`, NOT here — that list gates the deterministic
    /// socket pass (`crate::socket_io`) and the two are disjoint by contract, so
    /// socket files never gate in and this signal stays inert there
    /// (carrick#1281). Empty `messaging_clients` → always false → Signal 7 never
    /// fires.
    file_imports_messaging_client: bool,
    /// Top-level `const <id> = "<literal>"` bindings (name -> literal value),
    /// so a pub/sub call whose topic is referenced by name (`const SUBJECT =
    /// "user.registered"; … nc.publish(SUBJECT, …)`) still counts as having a
    /// string-literal topic for the Signal 7 first-arg check, and so the
    /// anchor-op path (carrick#387) can resolve const-ref and template-literal
    /// topics to their literal strings. Only string-literal initializers are
    /// recorded; this is a recall booster, not a full constant-folder.
    const_string_values: HashMap<String, String>,
    /// True while visiting a call expression that sits directly in a
    /// statement-expression (`nc.publish(SUBJECT, payload);`) or a variable
    /// initializer (`const sub = nc.subscribe("topic");`). Signal 7 only fires
    /// in these two positions — the fire-and-forget publish/subscribe shapes —
    /// so call sites nested inside other expressions are not surfaced.
    in_pubsub_call_position: bool,
    /// True when the REPO's framework detection found any messaging client,
    /// regardless of this file's imports. Second tier of the Signal 7 gate:
    /// a file that receives its messaging client by constructor injection or
    /// inheritance (`this.messenger` from a base class) has no gating import,
    /// so the call SHAPE gates instead — but only for member calls literally
    /// named `publish`/`subscribe`, the protocol vocabulary itself, so
    /// `logger.info('msg')` / `socket.emit('evt')` stay inert (carrick#317).
    repo_has_messaging_clients: bool,
    /// Deterministically asserted pub/sub operations (carrick#387): the
    /// payload-less publish/subscribe sites whose topic resolves to a literal
    /// string. Collected alongside the Signal 7 candidates (same gates, same
    /// position rule) and merged into the file's extraction after the LLM pass.
    pubsub_anchor_ops: Vec<PubsubAnchorOp>,
    /// Every declaration in the file, for [`CandidateTarget::url_binding`].
    declarations: Declarations,
    /// The signal whose block is running ([`RegisterSignal`]), set at the
    /// block's edges in `visit_call_expr`.
    register_signal: Option<RegisterSignal>,
    /// Every call span each register signal raised, whether or not another
    /// signal raised it first (`seen_spans` drops the second push).
    register_hits: BTreeMap<(u32, u32), BTreeSet<RegisterSignal>>,
    /// Every call span a signal outside the register raised
    /// ([`ScanResult::kept_spans`]).
    kept_hits: BTreeSet<(u32, u32)>,
    /// Set by [`SwcScanner::scan_sites`]: no signal runs, and a candidate is
    /// raised at each of these call spans and nowhere else.
    wanted: Option<BTreeSet<(u32, u32)>>,
    /// Set by [`SwcScanner::scan_every_call`]: the signals run, then a
    /// candidate is raised at every call they left alone.
    every_call: bool,
}

impl CandidateVisitor {
    #[allow(clippy::too_many_arguments)]
    fn new(
        source_map: Lrc<SourceMap>,
        network_import_locals: HashSet<String>,
        file_imports_messaging_client: bool,
        const_string_values: HashMap<String, String>,
        repo_has_messaging_clients: bool,
        declarations: Declarations,
    ) -> Self {
        Self {
            candidates: Vec::new(),
            source_map,
            function_stack: Vec::new(),
            network_import_locals,
            seen_spans: HashSet::new(),
            await_depth: 0,
            file_imports_messaging_client,
            const_string_values,
            in_pubsub_call_position: false,
            repo_has_messaging_clients,
            pubsub_anchor_ops: Vec::new(),
            declarations,
            register_signal: None,
            register_hits: BTreeMap::new(),
            kept_hits: BTreeSet::new(),
            wanted: None,
            every_call: false,
        }
    }

    // FROZEN (old path, 2026-10-21): Signal 5's name lists,
    // `is_potential_api_object` and `is_potential_api_method`. Deletions and
    // safety fixes only. Fixes for wrong or missing rows go in discovery (a
    // call that reaches a labelled library export). Delete when discovery is
    // on by default and the four-repo replay shows no site only this signal
    // raised (carrick#2440, target 3).
    /// Check if an identifier looks like an API-related object
    fn is_potential_api_object(&self, name: &str) -> bool {
        // Common API object patterns (framework-agnostic)
        let api_objects = [
            // Generic router/app patterns
            "app",
            "router",
            "server",
            "api",
            "route",
            "routes",
            // HTTP client patterns
            "fetch",
            "axios",
            "http",
            "https",
            "request",
            "client",
            "response",
            "res",
            "resp",
            // Common variations
            "apiRouter",
            "appRouter",
            "mainRouter",
            "authRouter",
            "userRouter",
            "v1Router",
            "v2Router",
        ];

        // Check exact matches
        if api_objects.contains(&name) {
            return true;
        }

        // Check if name ends with common API suffixes
        let lower = name.to_lowercase();
        lower.ends_with("router")
            || lower.ends_with("route")
            || lower.ends_with("routes")
            || lower.ends_with("app")
            || lower.ends_with("server")
            || lower.ends_with("api")
            || lower.ends_with("client")
            || lower.ends_with("handler")
            || lower.ends_with("controller")
    }

    // FROZEN (old path, 2026-10-21): Signal 5's name lists. Deletions and
    // safety fixes only. Fixes for wrong or missing rows go in discovery (a
    // call that reaches a labelled library export). Delete when discovery is
    // on by default and the four-repo replay shows no site only this signal
    // raised (carrick#2440, target 3).
    /// Check if a method name looks like an API method
    fn is_potential_api_method(&self, name: &str) -> bool {
        let api_methods = [
            // HTTP methods
            "get",
            "post",
            "put",
            "delete",
            "patch",
            "head",
            "options",
            "all",
            // Mounting/middleware
            "use",
            "mount",
            "register",
            "plugin",
            "route",
            // Data fetching
            "fetch",
            "json",
            "text",
            "blob",
            "send",
            "request",
            // Common framework patterns
            "listen",
            "handle",
            "handler",
            "middleware",
            "define",
        ];

        api_methods.contains(&name.to_lowercase().as_str())
    }

    /// Check if this is a call to a global network primitive (`fetch(...)`).
    /// Other primitives (`WebSocket`, `EventSource`, `XMLHttpRequest`) are
    /// constructed with `new` and handled in `visit_new_expr`.
    fn is_global_network_call(&self, callee: &Callee) -> bool {
        if let Callee::Expr(expr) = callee
            && let Expr::Ident(ident) = &**expr
        {
            return matches!(ident.sym.as_ref(), "fetch");
        }
        false
    }

    /// Is this a `navigator.sendBeacon(url, ...)` call? This is a web-platform
    /// data-transmitting primitive (a fire-and-forget HTTP POST), the same
    /// family as `fetch`/`XMLHttpRequest`. Matching the syntactic shape
    /// `navigator.sendBeacon(...)` keeps the scanner free of any third-party
    /// client allowlist. This is shape-based, not resolution-based: it keys off
    /// a receiver named `navigator`, which a local could shadow, so it does not
    /// prove the actual browser built-in is being called.
    fn is_navigator_send_beacon(callee: &Callee) -> bool {
        let Callee::Expr(expr) = callee else {
            return false;
        };
        let Expr::Member(member) = &**expr else {
            return false;
        };
        let MemberProp::Ident(prop) = &member.prop else {
            return false;
        };
        prop.sym.as_ref() == "sendBeacon"
            && matches!(&*member.obj, Expr::Ident(obj) if obj.sym.as_ref() == "navigator")
    }

    /// Root identifier of a callee expression, e.g. `client` in
    /// `client.users.list()` or `client(...)`.
    fn callee_root_ident(expr: &Expr) -> Option<String> {
        match expr {
            Expr::Ident(ident) => Some(ident.sym.to_string()),
            Expr::Member(member) => Self::callee_root_ident(&member.obj),
            Expr::Call(call) => match &call.callee {
                Callee::Expr(e) => Self::callee_root_ident(e),
                _ => None,
            },
            _ => None,
        }
    }

    /// Does the first argument look like a URL (has a network scheme)? This is a
    /// low-noise structural signal that catches bespoke clients without naming
    /// them, e.g. `httpClient('https://api.example.com/users')`.
    fn first_arg_has_url_scheme(call: &CallExpr) -> bool {
        let Some(arg) = call.args.first() else {
            return false;
        };
        let starts_with_scheme = |s: &str| {
            let s = s.trim_start();
            s.starts_with("http://")
                || s.starts_with("https://")
                || s.starts_with("ws://")
                || s.starts_with("wss://")
                || s.starts_with("//")
        };
        match &*arg.expr {
            Expr::Lit(Lit::Str(s)) => starts_with_scheme(&s.value.to_string_lossy()),
            Expr::Tpl(tpl) => tpl
                .quasis
                .first()
                .map(|q| starts_with_scheme(q.raw.as_ref()))
                .unwrap_or(false),
            _ => false,
        }
    }

    // FROZEN (old path, 2026-10-21): Signal 4, the await gate. Deletions and
    // safety fixes only. Fixes for wrong or missing rows go in discovery (a
    // call that reaches a labelled library export). Delete when discovery is
    // on by default and the four-repo replay shows no site only this signal
    // raised (carrick#2440, target 2).
    /// Is the first argument a string or template literal? Combined with an
    /// enclosing `await`, this flags awaited calls like `await load('/data')`.
    fn first_arg_is_stringish(call: &CallExpr) -> bool {
        matches!(
            call.args.first().map(|a| &*a.expr),
            Some(Expr::Lit(Lit::Str(_))) | Some(Expr::Tpl(_))
        )
    }

    /// Signal-7 topic check: is the first argument a string/template literal, or
    /// a bare identifier bound to a top-level `const <id> = "<literal>"`? The
    /// const-ref case (`const SUBJECT = "user.registered"; nc.publish(SUBJECT,
    /// …)`) is the publisher idiom that an inline-literal-only check would miss.
    fn first_arg_is_stringish_or_const_string(&self, call: &CallExpr) -> bool {
        match call.args.first().map(|a| &*a.expr) {
            Some(Expr::Lit(Lit::Str(_))) | Some(Expr::Tpl(_)) => true,
            Some(Expr::Ident(ident)) => self.const_string_values.contains_key(ident.sym.as_ref()),
            _ => false,
        }
    }

    /// Resolve a topic expression to its literal string, or `None` when it is
    /// not deterministically resolvable (carrick#387 anchor-op path). Handles
    /// exactly the shapes the const-string pre-pass supports: an inline string
    /// literal, a reference to a top-level `const <id> = "<literal>"`, and a
    /// template literal whose every interpolation is such a reference
    /// (`` `${name}:pollingStarted` `` with `export const name = '...'`).
    /// Anything else — call results, member expressions, parameters — returns
    /// `None` and the site stays on the LLM path.
    fn resolve_topic_string(&self, expr: &Expr) -> Option<String> {
        match expr {
            Expr::Lit(Lit::Str(s)) => Some(s.value.to_string_lossy().into_owned()),
            Expr::Ident(ident) => self.const_string_values.get(ident.sym.as_ref()).cloned(),
            Expr::Tpl(tpl) => {
                let mut resolved = String::new();
                for (i, quasi) in tpl.quasis.iter().enumerate() {
                    // A quasi with no cooked value contains an invalid
                    // escape — not a resolvable literal.
                    let cooked = quasi.cooked.as_ref()?;
                    resolved.push_str(&cooked.to_string_lossy());
                    if let Some(interp) = tpl.exprs.get(i) {
                        let Expr::Ident(ident) = &**interp else {
                            return None;
                        };
                        let value = self.const_string_values.get(ident.sym.as_ref())?;
                        resolved.push_str(value);
                    }
                }
                Some(resolved)
            }
            _ => None,
        }
    }

    /// Does this expression occupy a Signal-7 position when it forms a whole
    /// statement expression or variable initializer? Directly a call
    /// (`nc.publish(SUBJECT, payload);`), or under a single `await` (`await
    /// consumer.subscribe({ topic });`) — the idiom every promise-returning
    /// subscribe API forces, which the bare-call check missed (carrick#402).
    fn is_pubsub_positioned_expr(expr: &Expr) -> bool {
        match expr {
            Expr::Call(_) => true,
            Expr::Await(awaited) => matches!(&*awaited.arg, Expr::Call(_)),
            _ => false,
        }
    }

    /// The first argument as an object literal (`subscribe({ topic: 'x',
    /// fromBeginning: false })`), or `None` when absent, spread, or any other
    /// shape.
    fn first_arg_object_literal(call: &CallExpr) -> Option<&ObjectLit> {
        let arg = call.args.first()?;
        if arg.spread.is_some() {
            return None;
        }
        match &*arg.expr {
            Expr::Object(obj) => Some(obj),
            _ => None,
        }
    }

    /// Topic values carried by a publish/subscribe options object (carrick#402
    /// shape a): a `topic: <t>` property or a `topics: [<t>, …]` array, where
    /// each `<t>` resolves via [`Self::resolve_topic_string`]. Returns `Some`
    /// when the object carries a protocol-vocabulary topic key at all — the
    /// shape that qualifies the site as a candidate — with the vec holding
    /// only the deterministically resolvable values (used for anchor ops; may
    /// be empty when e.g. the topic is a parameter). Sibling properties
    /// (`fromBeginning`, `groupId`, …) are deliberately tolerated: the key
    /// vocabulary is the signal, not the whole object shape.
    fn object_literal_topic_values(&self, obj: &ObjectLit) -> Option<Vec<String>> {
        let mut has_topic_key = false;
        let mut topics = Vec::new();
        for prop in &obj.props {
            let PropOrSpread::Prop(prop) = prop else {
                continue;
            };
            match &**prop {
                Prop::KeyValue(kv) => {
                    let name = match &kv.key {
                        PropName::Ident(id) => id.sym.to_string(),
                        PropName::Str(s) => s.value.to_string_lossy().into_owned(),
                        _ => continue,
                    };
                    match name.as_str() {
                        "topic" => {
                            has_topic_key = true;
                            if let Some(topic) = self.resolve_topic_string(&kv.value) {
                                topics.push(topic);
                            }
                        }
                        "topics" => {
                            has_topic_key = true;
                            if let Expr::Array(arr) = &*kv.value {
                                for elem in arr.elems.iter().flatten() {
                                    if elem.spread.is_none()
                                        && let Some(topic) = self.resolve_topic_string(&elem.expr)
                                    {
                                        topics.push(topic);
                                    }
                                }
                            }
                        }
                        _ => {}
                    }
                }
                // Shorthand `{ topic }` references a local binding; resolvable
                // exactly when it is a recorded top-level const string.
                Prop::Shorthand(id) => {
                    if matches!(id.sym.as_ref(), "topic" | "topics") {
                        has_topic_key = true;
                        if let Some(value) = self.const_string_values.get(id.sym.as_ref()) {
                            topics.push(value.clone());
                        }
                    }
                }
                _ => {}
            }
        }
        has_topic_key.then_some(topics)
    }

    /// First parameter of an inline handler function expression, when it is a
    /// simple identifier (`(msg) => …`, `function (msg) { … }`, incl. a typed
    /// `(msg: T)`). `None` for non-function expressions, param-less handlers,
    /// and destructured params — a deterministic locator is only recorded for
    /// the binding shape the sidecar matches by name.
    fn handler_first_ident_param(expr: &Expr) -> Option<(String, swc_common::Span)> {
        let pat = match expr {
            Expr::Arrow(arrow) => arrow.params.first(),
            Expr::Fn(fn_expr) => fn_expr.function.params.first().map(|p| &p.pat),
            _ => None,
        }?;
        match pat {
            Pat::Ident(binding) => Some((binding.id.sym.to_string(), binding.id.span)),
            _ => None,
        }
    }

    /// The base-plus-path target this call's first argument states
    /// (carrick#733), or `None` for any other shape.
    ///
    /// Two spellings of one statement are read: a template literal that OPENS
    /// with an interpolation, and a `+` concatenation that opens with the same
    /// expression. The base slot must be a bare binding name or a
    /// `process.env` read; everything after it must be path text opening with
    /// `/`, so a target that states no path of its own (the whole-URL binding
    /// shape, carrick#572) is left to the rule that owns it, and a target
    /// whose very next part is another expression states no literal path at
    /// all.
    ///
    /// Interpolations inside the path are kept verbatim, in the source's own
    /// spelling: they are path parameters, and the URL normalizer is the one
    /// place that turns them into `:param`.
    fn base_path_target(&self, call: &CallExpr) -> Option<BasePathTarget> {
        let arg = call.args.first()?;
        if arg.spread.is_some() {
            return None;
        }
        let (base_expr, path) = match unwrap_expr(&arg.expr) {
            Expr::Tpl(tpl) => {
                // The template opens with its first interpolation: anything
                // before it is text the base does not begin.
                if !quasi_text(tpl.quasis.first()?).is_empty() {
                    return None;
                }
                let base: &Expr = tpl.exprs.first()?;
                let mut path = String::new();
                for index in 1..tpl.quasis.len() {
                    path.push_str(&quasi_text(&tpl.quasis[index]));
                    if let Some(expr) = tpl.exprs.get(index) {
                        path.push_str(&self.interpolation_text(expr)?);
                    }
                }
                (base, path)
            }
            expr @ Expr::Bin(bin) if bin.op == BinaryOp::Add => {
                let mut parts = Vec::new();
                flatten_add_parts(expr, &mut parts);
                let (base, rest) = parts.split_first()?;
                let mut path = String::new();
                for part in rest {
                    match unwrap_expr(part) {
                        Expr::Lit(Lit::Str(literal)) => {
                            path.push_str(&literal.value.to_string_lossy())
                        }
                        other => path.push_str(&self.interpolation_text(other)?),
                    }
                }
                (*base, path)
            }
            _ => return None,
        };

        if !path.starts_with('/') {
            return None;
        }
        let (base, base_reads_env) = match unwrap_expr(base_expr) {
            Expr::Ident(ident) => (ident.sym.to_string(), false),
            other => (
                format!("process.env.{}", crate::env_alias::env_read_name(other)?),
                true,
            ),
        };
        Some(BasePathTarget {
            base,
            base_reads_env,
            path,
        })
    }

    /// One interpolation of a base-plus-path target, in the source's own
    /// spelling. `None` when the expression's own text cannot stand inside a
    /// target: it spans lines, or it carries the delimiters a target uses.
    fn interpolation_text(&self, expr: &Expr) -> Option<String> {
        let snippet = self.source_map.span_to_snippet(expr.span()).ok()?;
        let snippet = snippet.trim();
        if snippet.is_empty() || snippet.contains(['\n', '`', '{', '}']) {
            return None;
        }
        Some(format!("${{{snippet}}}"))
    }

    /// Emit a candidate for `call`, deduplicating by span so the multiple
    /// broadened signals never double-count one call site.
    fn push_candidate(
        &mut self,
        call: &CallExpr,
        callee_object: String,
        callee_property: Option<String>,
    ) {
        let (span_start, span_end) = self.span_range(call.span);
        match self.register_signal {
            Some(signal) => {
                self.register_hits
                    .entry((span_start, span_end))
                    .or_default()
                    .insert(signal);
            }
            None => {
                self.kept_hits.insert((span_start, span_end));
            }
        }
        if !self.seen_spans.insert((span_start, span_end)) {
            return;
        }
        let line_number = self.get_line_number(call.span);
        let end_line = self.get_end_line(call.span);
        let candidate_id = self.candidate_id(span_start, span_end);
        let code_snippet = self.get_code_snippet(call.span);
        // A request-spec call carries its URL as a property, not positionally.
        // Its raw first-arg snippet is the opening brace of the object, so the
        // literal has to come off the AST or the candidate anchors nothing.
        let request_spec = Self::call_request_spec(call);
        let path_snippet = match &request_spec {
            Some(spec) => Some(format!("'{}'", spec.url)),
            None => self.extract_first_arg_snippet(call),
        };
        // What this site says about its own module's request shape, for when
        // another file imports this module as its HTTP wrapper
        // (carrick-cloud#386).
        let request_shape = call_request_shape(call, callee_property.as_deref());
        let receiver_ident = Self::receiver_ident(&call.callee);
        // A target written as a base binding plus a literal path
        // (carrick#733). Structural, and read here rather than from the
        // snippet above: the snippet is one truncated line.
        let base_path_target = self.base_path_target(call);
        let url_binding = self.url_binding(call);

        self.candidates.push(CandidateTarget {
            protocol: Protocol::Http,
            candidate_id,
            span_start,
            span_end,
            line_number,
            end_line,
            callee_object,
            callee_property,
            enclosing_function: self.current_function(),
            path_snippet,
            code_snippet,
            request_spec,
            request_shape,
            receiver_ident,
            base_path_target,
            url_binding,
        });
    }

    /// The binding that leads `call`'s URL argument, when the file declares
    /// its name once and this identifier is that declaration
    /// ([`CandidateTarget::url_binding`]).
    fn url_binding(&self, call: &CallExpr) -> Option<String> {
        let arg = call.args.first()?;
        if arg.spread.is_some() {
            return None;
        }
        let ident = leading_ident(&arg.expr)?;
        self.declarations
            .is_sole_binding(ident)
            .then(|| ident.sym.to_string())
    }

    /// Emit a candidate from a raw span (for nodes that are not call
    /// expressions, e.g. `new WebSocket(...)` or a route-descriptor object
    /// literal). Deduplicates by span like [`push_candidate`].
    #[allow(clippy::too_many_arguments)]
    fn push_span_candidate(
        &mut self,
        span: swc_common::Span,
        protocol: Protocol,
        callee_object: String,
        callee_property: Option<String>,
        path_snippet: Option<String>,
    ) {
        let (span_start, span_end) = self.span_range(span);
        if !self.seen_spans.insert((span_start, span_end)) {
            return;
        }
        let line_number = self.get_line_number(span);
        let end_line = self.get_end_line(span);
        let candidate_id = self.candidate_id(span_start, span_end);
        let code_snippet = self.get_code_snippet(span);
        self.candidates.push(CandidateTarget {
            protocol,
            candidate_id,
            span_start,
            span_end,
            line_number,
            end_line,
            callee_object,
            callee_property,
            enclosing_function: self.current_function(),
            path_snippet,
            code_snippet,
            request_spec: None,
            // Not a call expression, so there are no request arguments to read.
            request_shape: RequestShapeSignal::NotARequest,
            receiver_ident: None,
            base_path_target: None,
            url_binding: None,
        });
    }

    /// Extract a code snippet for the given span
    fn get_code_snippet(&self, span: swc_common::Span) -> String {
        self.source_map
            .span_to_snippet(span)
            .unwrap_or_else(|_| "<snippet unavailable>".to_string())
            .lines()
            .next()
            .unwrap_or("")
            .chars()
            .take(80)
            .collect::<String>()
    }

    /// Get line number from span
    fn get_line_number(&self, span: swc_common::Span) -> usize {
        self.source_map.lookup_char_pos(span.lo).line
    }

    /// The line the span CLOSES on. Read off the same source map as
    /// [`Self::get_line_number`], so the two are always in the same numbering.
    fn get_end_line(&self, span: swc_common::Span) -> usize {
        self.source_map.lookup_char_pos(span.hi).line
    }

    fn span_range(&self, span: swc_common::Span) -> (u32, u32) {
        (span.lo.0, span.hi.0)
    }

    fn candidate_id(&self, span_start: u32, span_end: u32) -> String {
        format!("span:{}-{}", span_start, span_end)
    }

    fn current_function(&self) -> Option<String> {
        self.function_stack.last().cloned()
    }

    fn extract_first_arg_snippet(&self, call: &CallExpr) -> Option<String> {
        let arg = call.args.first()?;
        self.source_map
            .span_to_snippet(arg.expr.span())
            .ok()
            .map(|s| s.lines().next().unwrap_or("").to_string())
            .map(|s| s.chars().take(120).collect())
    }

    /// The request spec of a call that declares its method and URL as data on
    /// its first argument (`client({ method: "post", url: "/api/v1/login" })`,
    /// `axios({ ... })`, `client.request({ ... })`), or that names its method
    /// as the member it invokes and carries the URL on that object
    /// (`client.post({ url: "/v1/things" })`, see
    /// [`Self::verb_call_request_spec`]). `None` for every other call shape.
    ///
    /// This is the config-object form of an outbound HTTP call. A candidate
    /// at such a call reads its URL here, because the object's raw first-line
    /// snippet is `{`.
    ///
    /// Purely structural — the property names on the object are the whole
    /// signal, and no client library is named. A producer route declared the
    /// same way (`server.route({ method, url, handler })`) satisfies it too,
    /// which is correct: the candidate carries the route literal either way
    /// and the analyzer decides which side of the contract it is on.
    fn call_request_spec(call: &CallExpr) -> Option<RequestSpec> {
        let arg = call.args.first()?;
        if arg.spread.is_some() {
            return None;
        }
        let Expr::Object(obj) = &*arg.expr else {
            return None;
        };
        if let Some(spec) = Self::request_spec(obj) {
            return Some(spec);
        }
        // The verb-named form: the method is the member being invoked and the
        // object carries only the URL (#529).
        let Callee::Expr(callee) = &call.callee else {
            return None;
        };
        let verb = Self::callee_member_prop(callee)?;
        Self::verb_call_request_spec(&verb, obj)
    }

    /// The request spec of `client.post({ url: "/v1/things" })` — a verb-named
    /// method on a receiver, handed one object literal that carries the URL.
    /// This is how generated OpenAPI clients issue every operation, and until
    /// #529 nothing saw them: the object is the only argument, so no string
    /// argument exists for the URL-scheme or stringish signals to read, and
    /// the receiver is routinely an expression (`(options?.client ?? client)`)
    /// rather than a name the receiver heuristics recognise.
    ///
    /// Three structural guards keep this off producer-side route
    /// registrations, which are the one other thing that puts a route literal
    /// on an object argument of a verb-named method:
    ///
    /// - the URL key must be `url`, the request-side spelling — a declarative
    ///   route spells it `path` (and #241 pins that a `{ method, path }`
    ///   object is never a deterministic route by itself);
    /// - the object may carry no `handler` property and no function value —
    ///   both are the registration side declaring what answers the route,
    ///   which a request has no use for;
    /// - the URL must be route-shaped, so an options bag whose `url` holds a
    ///   bare token is not a request.
    ///
    /// Structural throughout: the shape is the whole signal and no client
    /// library, generator, or framework is named.
    fn verb_call_request_spec(verb: &str, obj: &ObjectLit) -> Option<RequestSpec> {
        if !crate::type_manifest::is_http_method(verb) {
            return None;
        }

        let mut url = None;
        for prop in &obj.props {
            // A spread (`{ ...options, url: "/x" }`) carries no key to read and
            // no handler to fear; the generated clients all pass one.
            let PropOrSpread::Prop(prop) = prop else {
                continue;
            };
            let Prop::KeyValue(kv) = &**prop else {
                continue;
            };
            if matches!(&*kv.value, Expr::Arrow(_) | Expr::Fn(_)) {
                return None;
            }
            let key = match &kv.key {
                PropName::Ident(id) => id.sym.to_string(),
                PropName::Str(s) => s.value.to_string_lossy().into_owned(),
                _ => continue,
            };
            if key == "handler" {
                return None;
            }
            if key == "url"
                && let Expr::Lit(Lit::Str(value)) = &*kv.value
            {
                url = Some(value.value.to_string_lossy().into_owned());
            }
        }

        let url = url?;
        if !RouteDescriptorVisitor::is_route_shaped_path(&url) {
            return None;
        }
        Some(RequestSpec {
            method: verb.trim().to_uppercase(),
            url: normalize_path_params(&url),
            method_from_callee: true,
        })
    }

    /// The `{ method, url }` pair of an object literal, when both are string
    /// literals, the method is an HTTP verb, and the URL is route-shaped
    /// (leading `/` or an http(s) URL). `path` is accepted as the URL key for
    /// the clients that spell it that way.
    ///
    /// The three guards are what keep this off ordinary config objects: an
    /// options bag with a `method` naming an RPC operation, or a `url` holding
    /// a bare token, is not a request. Deliberately separate from
    /// [`Self::route_descriptor`], which owns the producer-side registry shape
    /// and must not start recognising `url` (#241 pins that a standalone
    /// `{ method, path }` object is never a deterministic endpoint).
    fn request_spec(node: &ObjectLit) -> Option<RequestSpec> {
        let mut method = None;
        let mut url = None;

        for prop in &node.props {
            let PropOrSpread::Prop(prop) = prop else {
                continue;
            };
            let Prop::KeyValue(kv) = &**prop else {
                continue;
            };
            let key = match &kv.key {
                PropName::Ident(id) => id.sym.to_string(),
                PropName::Str(s) => s.value.to_string_lossy().into_owned(),
                _ => continue,
            };
            let Expr::Lit(Lit::Str(value)) = &*kv.value else {
                continue;
            };
            match key.as_str() {
                "method" => method = Some(value.value.to_string_lossy().into_owned()),
                // `url` wins over `path` when a config carries both.
                "url" => url = Some(value.value.to_string_lossy().into_owned()),
                "path" if url.is_none() => url = Some(value.value.to_string_lossy().into_owned()),
                _ => {}
            }
        }

        let (method, url) = (method?, url?);
        if !crate::type_manifest::is_http_method(&method) {
            return None;
        }
        if !RouteDescriptorVisitor::is_route_shaped_path(&url) {
            return None;
        }
        Some(RequestSpec {
            method: method.trim().to_uppercase(),
            url: normalize_path_params(&url),
            method_from_callee: false,
        })
    }

    /// Inspect an object literal for the route-descriptor shape
    /// (`{ method, path, handler }`). Returns the path literal snippet and the
    /// handler identifier when the object carries *both* a `method` and a
    /// `path` property; otherwise `None`. Only string-keyed (ident or string)
    /// properties are considered, so spread/computed config objects don't
    /// accidentally match.
    fn route_descriptor(node: &ObjectLit) -> Option<RouteDescriptor> {
        let key_name = |key: &PropName| -> Option<String> {
            match key {
                PropName::Ident(id) => Some(id.sym.to_string()),
                PropName::Str(s) => Some(s.value.to_string_lossy().into_owned()),
                _ => None,
            }
        };

        let mut has_method = false;
        let mut has_path = false;
        let mut method = None;
        let mut path = None;
        let mut handler = None;
        let mut handler_followable = false;

        for prop in &node.props {
            let PropOrSpread::Prop(prop) = prop else {
                continue;
            };
            let Prop::KeyValue(kv) = &**prop else {
                continue;
            };
            let Some(name) = key_name(&kv.key) else {
                continue;
            };
            match name.as_str() {
                "method" => {
                    has_method = true;
                    // Keep the method literal so the route can be emitted
                    // deterministically (#234). A non-literal method (computed
                    // expr) still satisfies the shape guard but yields no
                    // deterministic emission — only the recall-boost candidate.
                    if let Expr::Lit(Lit::Str(s)) = &*kv.value {
                        method = Some(s.value.to_string_lossy().into_owned());
                    }
                }
                "path" => {
                    has_path = true;
                    if let Expr::Lit(Lit::Str(s)) = &*kv.value {
                        path = Some(s.value.to_string_lossy().into_owned());
                    }
                }
                "handler" => {
                    if let Expr::Ident(id) = &*kv.value {
                        handler = Some(id.sym.to_string());
                    }
                }
                _ => {}
            }
            // The type layer reads a descriptor's response off a property
            // named `handler` in any case, through the wrappers it strips,
            // when the value is an inline function or an identifier
            // (carrick#2094). This states the same rule, so a row is asked
            // for a type exactly when the answer can be the handler's.
            if name.eq_ignore_ascii_case("handler") {
                let mut value = &*kv.value;
                loop {
                    value = match value {
                        Expr::Paren(inner) => &inner.expr,
                        Expr::Await(inner) => &inner.arg,
                        Expr::TsAs(inner) => &inner.expr,
                        Expr::TsNonNull(inner) => &inner.expr,
                        _ => break,
                    };
                }
                handler_followable |=
                    matches!(value, Expr::Arrow(_) | Expr::Fn(_) | Expr::Ident(_));
            }
        }

        (has_method && has_path).then_some(RouteDescriptor {
            method,
            path,
            handler,
            handler_followable,
        })
    }

    /// Property name of a member-expression callee (`axios.post(...)` ->
    /// "post", `w['post'](...)` -> "post"). `None` for non-member callees and
    /// non-literal computed properties. Used by the structural signals (URL
    /// scheme, awaited stringish call) so the candidate hint carries the full
    /// `object.property` callee even when the package is absent from the
    /// LLM-detected `data_fetchers` list — without this, the same call site's
    /// hint flips between `axios.post` and bare `axios` depending on a per-run
    /// LLM detection output, which is exactly the kind of prompt variance the
    /// candidate layer exists to prevent.
    fn callee_member_prop(expr: &Expr) -> Option<String> {
        let Expr::Member(member) = expr else {
            return None;
        };
        match &member.prop {
            MemberProp::Ident(id) => Some(id.sym.to_string()),
            MemberProp::Computed(c) => match &*c.expr {
                Expr::Lit(Lit::Str(s)) => Some(s.value.to_string_lossy().into_owned()),
                _ => None,
            },
            MemberProp::PrivateName(_) => None,
        }
    }

    /// Extract callee object name from expression
    /// The dotted text of a member chain rooted at `this`
    /// (`this.options.client`), when every step is a plain identifier
    /// property. A computed step, a call in the chain, or a root that is not
    /// `this` is `None`: nothing is named that the source does not spell.
    fn this_receiver_chain(expr: &Expr) -> Option<String> {
        let mut parts: Vec<String> = Vec::new();
        let mut cursor = expr;
        loop {
            match cursor {
                Expr::This(_) => break,
                Expr::Member(member) => {
                    let MemberProp::Ident(prop) = &member.prop else {
                        return None;
                    };
                    parts.push(prop.sym.to_string());
                    cursor = &member.obj;
                }
                _ => return None,
            }
        }
        parts.push("this".to_string());
        parts.reverse();
        Some(parts.join("."))
    }

    /// The immediate receiver of a call, when it is a bare identifier. See
    /// [`CandidateTarget::receiver_ident`] for why this is not
    /// `extract_callee_object`.
    fn receiver_ident(callee: &Callee) -> Option<String> {
        let Callee::Expr(expr) = callee else {
            return None;
        };
        fn unwrap(expr: &Expr) -> &Expr {
            match expr {
                Expr::Paren(paren) => unwrap(&paren.expr),
                Expr::TsNonNull(non_null) => unwrap(&non_null.expr),
                Expr::TsAs(as_expr) => unwrap(&as_expr.expr),
                other => other,
            }
        }
        match unwrap(expr) {
            Expr::Ident(ident) => Some(ident.sym.to_string()),
            Expr::Member(member) => match unwrap(&member.obj) {
                Expr::Ident(ident) => Some(ident.sym.to_string()),
                _ => None,
            },
            _ => None,
        }
    }

    fn extract_callee_object(expr: &Expr) -> Option<String> {
        match expr {
            Expr::Ident(ident) => Some(ident.sym.to_string()),
            Expr::Member(member) => Self::extract_callee_object(&member.obj),
            Expr::Call(call) => {
                // Handle chained calls like createApp().get()
                if let Callee::Expr(callee_expr) = &call.callee {
                    Self::extract_callee_object(callee_expr)
                } else {
                    None
                }
            }
            _ => None,
        }
    }
}

impl Visit for CandidateVisitor {
    fn visit_fn_decl(&mut self, node: &FnDecl) {
        let name = Some(node.ident.sym.to_string());
        self.function_stack.push(name.clone().unwrap());
        node.visit_children_with(self);
        self.function_stack.pop();
    }

    fn visit_fn_expr(&mut self, node: &FnExpr) {
        if let Some(ident) = &node.ident {
            self.function_stack.push(ident.sym.to_string());
        }
        node.visit_children_with(self);
        if node.ident.is_some() {
            self.function_stack.pop();
        }
    }

    fn visit_arrow_expr(&mut self, node: &ArrowExpr) {
        self.function_stack.push("<arrow>".to_string());
        node.visit_children_with(self);
        self.function_stack.pop();
    }

    fn visit_class_method(&mut self, node: &ClassMethod) {
        if let Some(name) = match &node.key {
            PropName::Ident(id) => Some(id.sym.to_string()),
            PropName::Str(s) => Some(s.value.to_string_lossy().into_owned()),
            _ => None,
        } {
            self.function_stack.push(name);
            node.visit_children_with(self);
            self.function_stack.pop();
        } else {
            node.visit_children_with(self);
        }
    }

    fn visit_method_prop(&mut self, node: &MethodProp) {
        if let Some(name) = match &node.key {
            PropName::Ident(id) => Some(id.sym.to_string()),
            PropName::Str(s) => Some(s.value.to_string_lossy().into_owned()),
            _ => None,
        } {
            self.function_stack.push(name);
            node.visit_children_with(self);
            self.function_stack.pop();
        } else {
            node.visit_children_with(self);
        }
    }

    fn visit_decorator(&mut self, node: &Decorator) {
        // Emit a candidate for any decorator call expression. This is the
        // framework-agnostic path for class-method routing (NestJS) — the
        // scanner stays free of framework names; the LLM classifies the
        // decorator by its identifier via the Import Table.
        if let Expr::Call(call) = &*node.expr
            && let Callee::Expr(callee_expr) = &call.callee
            && let Some(name) = Self::extract_callee_object(callee_expr)
        {
            self.push_candidate(call, name, None);
        }
        node.visit_children_with(self);
    }

    // FROZEN (old path, 2026-10-21): Signal 4, the await gate (this visitor
    // only keeps `await_depth`). Deletions and safety fixes only. Fixes for
    // wrong or missing rows go in discovery (a call that reaches a labelled
    // library export). Delete when discovery is on by default and the
    // four-repo replay shows no site only this signal raised (carrick#2440,
    // target 2).
    fn visit_await_expr(&mut self, node: &AwaitExpr) {
        self.await_depth += 1;
        node.visit_children_with(self);
        self.await_depth -= 1;
    }

    fn visit_expr_stmt(&mut self, node: &ExprStmt) {
        // A statement-expression that *is* a call (`nc.publish(SUBJECT, payload);`)
        // is one of the two Signal-7 positions. Mark it so the call expr it wraps
        // is eligible; `visit_call_expr` clears the flag before descending so
        // nested calls don't inherit the position.
        if Self::is_pubsub_positioned_expr(&node.expr) {
            self.in_pubsub_call_position = true;
        }
        node.visit_children_with(self);
        self.in_pubsub_call_position = false;
    }

    fn visit_var_declarator(&mut self, node: &VarDeclarator) {
        // A variable initializer that *is* a call (`const sub = nc.subscribe("topic");`)
        // is the other Signal-7 position. Same flag-clearing discipline as
        // `visit_expr_stmt`.
        if node
            .init
            .as_deref()
            .is_some_and(Self::is_pubsub_positioned_expr)
        {
            self.in_pubsub_call_position = true;
        }
        node.visit_children_with(self);
        self.in_pubsub_call_position = false;
    }

    fn visit_new_expr(&mut self, node: &NewExpr) {
        // Clear the Signal-7 position flag as `visit_call_expr` does, so a call
        // nested in the arguments does not inherit the position.
        self.in_pubsub_call_position = false;

        // Network primitives constructed with `new`: `new WebSocket(url)`,
        // `new EventSource(url)`, `new XMLHttpRequest()`. Emitting these as
        // candidates keeps files using them from being skipped by the gate.
        if let Expr::Ident(ident) = &*node.callee
            && matches!(
                ident.sym.as_ref(),
                "WebSocket" | "EventSource" | "XMLHttpRequest"
            )
        {
            let path_snippet = node
                .args
                .as_ref()
                .and_then(|args| args.first())
                .and_then(|a| self.source_map.span_to_snippet(a.expr.span()).ok())
                .map(|s| s.lines().next().unwrap_or("").chars().take(120).collect());
            // XMLHttpRequest is an HTTP client; WebSocket and EventSource
            // belong to the socket family (SSE rides the socket model) and
            // must not reach the HTTP prompt.
            let protocol = if ident.sym.as_ref() == "XMLHttpRequest" {
                Protocol::Http
            } else {
                Protocol::Websocket
            };
            self.push_span_candidate(
                node.span,
                protocol,
                ident.sym.to_string(),
                None,
                path_snippet,
            );
        }
        node.visit_children_with(self);
    }

    fn visit_object_lit(&mut self, node: &ObjectLit) {
        // Signal 6: route-descriptor object literals — a declarative routing
        // shape where the method, path, and handler are *data*, not a method
        // call (`{ method: 'GET', path: '/health', handler: healthCheckHandler }`,
        // typically collected in a `routeRegistry`-style array and registered
        // in a loop). None of the call-site signals fire on such a file, so the
        // gate would skip it and the endpoint would be missed entirely.
        //
        // The shape guard requires *both* a `method` and a `path` property to
        // avoid flagging ordinary config objects. The candidate is keyed on the
        // `handler` identifier when present so the hint points the LLM at the
        // real owner (the handler fn), not the HTTP method string — the
        // owner-fabrication trap.
        //
        // When the method and path are both string literals the route is now
        // emitted deterministically by the orchestrator (`route_descriptor_endpoints`,
        // #234), bypassing the LLM. This candidate stays as a recall booster for
        // the dynamic-handler cases the deterministic path can't own (e.g. a
        // computed method/path, or a handler that isn't a bare identifier): the
        // gate still keeps the file and the LLM classifies it.
        if let Some(descriptor) = Self::route_descriptor(node) {
            let path_snippet = descriptor.path.map(|p| format!("'{}'", p));
            self.push_span_candidate(
                node.span,
                Protocol::Http,
                descriptor
                    .handler
                    .unwrap_or_else(|| "<route-descriptor>".to_string()),
                None,
                path_snippet,
            );
        }
        node.visit_children_with(self);
    }

    fn visit_call_expr(&mut self, call: &CallExpr) {
        // The fact layer's calls (carrick#2613): a candidate at each, built
        // as any signal builds one, and no signal runs.
        if let Some(wanted) = &self.wanted {
            if wanted.contains(&self.span_range(call.span)) {
                let (obj, prop) = match &call.callee {
                    Callee::Expr(e) => (
                        Self::extract_callee_object(e).unwrap_or_else(|| "<fact-site>".to_string()),
                        Self::callee_member_prop(e),
                    ),
                    _ => ("<fact-site>".to_string(), None),
                };
                self.push_candidate(call, obj, prop);
            }
            call.visit_children_with(self);
            return;
        }
        // Snapshot the Signal-7 position flag set by the enclosing
        // `visit_expr_stmt` / `visit_var_declarator`, then clear it so calls
        // nested inside this call's arguments/callee don't inherit the position.
        let in_pubsub_call_position = self.in_pubsub_call_position;
        self.in_pubsub_call_position = false;

        // Signal 1: global fetch primitive.
        if self.is_global_network_call(&call.callee) {
            self.push_candidate(call, "fetch".to_string(), None);
        }

        // Signal 1b: `navigator.sendBeacon(url, ...)` — a web-platform HTTP POST
        // primitive. Its first argument is the URL, so the existing
        // `push_candidate` (which records the first-arg path snippet and tags
        // Protocol::Http) routes it through the HTTP prompt, where the method is
        // inferred as POST. Recognized by structural shape, no client allowlist.
        if Self::is_navigator_send_beacon(&call.callee) {
            self.push_candidate(
                call,
                "navigator".to_string(),
                Some("sendBeacon".to_string()),
            );
        }

        self.register_signal = Some(RegisterSignal::C4);
        // FROZEN (old path, 2026-10-21): Signal 2's detection-list gate, this
        // block and the `network_import_locals` field (`package_import_locals`
        // stays: the messaging gate reads it). Deletions and safety fixes
        // only. Fixes for wrong or missing rows go in discovery (a call that
        // reaches a labelled library export). Delete when discovery is on by
        // default and the four-repo replay shows no site only this signal
        // raised (carrick#2440, target 4).
        // Signal 2: call rooted at an identifier imported from a known
        // network/data-fetching package (covers wrappers regardless of method
        // name), or direct invocation of such an import (`client(url)`).
        if let Callee::Expr(callee_expr) = &call.callee
            && let Some(root) = Self::callee_root_ident(callee_expr)
            && self.network_import_locals.contains(&root)
        {
            // Same member-property extraction as Signals 3/4 (incl. computed
            // string properties like `client["post"](url)`), so every signal
            // that can emit this span first labels it identically.
            let property = Self::callee_member_prop(callee_expr);
            self.push_candidate(call, root, property);
        }

        self.register_signal = None;

        // Signal 3: first argument is a URL with a network scheme.
        if Self::first_arg_has_url_scheme(call) {
            let (obj, prop) = match &call.callee {
                Callee::Expr(e) => (
                    Self::extract_callee_object(e).unwrap_or_else(|| "<url-call>".to_string()),
                    Self::callee_member_prop(e),
                ),
                _ => ("<url-call>".to_string(), None),
            };
            self.push_candidate(call, obj, prop);
        }

        self.register_signal = Some(RegisterSignal::C2);
        // FROZEN (old path, 2026-10-21): Signal 4, the await gate, this block,
        // `await_depth`, `visit_await_expr` and `first_arg_is_stringish`.
        // Deletions and safety fixes only. Fixes for wrong or missing rows go
        // in discovery (a call that reaches a labelled library export). Delete
        // when discovery is on by default and the four-repo replay shows no
        // site only this signal raised (carrick#2440, target 2).
        // Signal 4: awaited call with a string/template argument.
        if self.await_depth > 0 && Self::first_arg_is_stringish(call) {
            let (obj, prop) = match &call.callee {
                Callee::Expr(e) => (
                    Self::extract_callee_object(e).unwrap_or_else(|| "<awaited-call>".to_string()),
                    Self::callee_member_prop(e),
                ),
                _ => ("<awaited-call>".to_string(), None),
            };
            self.push_candidate(call, obj, prop);
        }

        self.register_signal = Some(RegisterSignal::C3);
        // FROZEN (old path, 2026-10-21): Signal 5, the name lists. Deletions
        // and safety fixes only. Fixes for wrong or missing rows go in
        // discovery (a call that reaches a labelled library export). Delete
        // when discovery is on by default and the four-repo replay shows no
        // site only this signal raised (carrick#2440, target 3).
        // Signal 5 (existing): method calls matching the API name heuristics.
        if let Callee::Expr(callee_expr) = &call.callee
            && let Expr::Member(member) = &**callee_expr
        {
            let method_name = match &member.prop {
                MemberProp::Ident(ident) => Some(ident.sym.to_string()),
                MemberProp::Computed(computed) => {
                    if let Expr::Lit(Lit::Str(s)) = &*computed.expr {
                        Some(s.value.to_string_lossy().into_owned())
                    } else {
                        None
                    }
                }
                MemberProp::PrivateName(_) => None,
            };

            if let Some(method) = method_name {
                // A receiver reached off `this` has no root identifier, so
                // `extract_callee_object` names nothing for it and the site
                // was judged on its method name alone. The chain's own text
                // (`this.options.client`) is the name the receiver has, and
                // the same suffix test applies to it that applies to a local
                // called `client` (carrick#655).
                let obj_name = Self::extract_callee_object(&member.obj)
                    .or_else(|| Self::this_receiver_chain(&member.obj));

                let is_api_call = match &obj_name {
                    Some(name) => {
                        self.is_potential_api_object(name) || self.is_potential_api_method(&method)
                    }
                    None => self.is_potential_api_method(&method),
                };

                if is_api_call {
                    self.push_candidate(
                        call,
                        obj_name.unwrap_or_else(|| "<chain>".to_string()),
                        Some(method),
                    );
                }
            }
        }

        self.register_signal = None;

        // Signal 8 (UNGATED): web-platform cross-context messaging. postMessage
        // sends a message envelope to another browsing context (parent window,
        // iframe contentWindow, worker, message port, broadcast channel);
        // addEventListener('message', …) registers the receiving side. Like
        // `navigator.sendBeacon` (Signal 1b) these are web-platform primitives
        // with no package import to gate on, so they are recognized purely by
        // shape: the `postMessage` property name, and the literal 'message'
        // event name on the listener side. Unlike Signal 7 the topic is NOT the
        // first argument — it is a string literal on the envelope's
        // `action`/`type` property (send side) or in the handler's dispatch
        // cases (receive side) — so topic extraction is LLM-side; the shape
        // only routes the file. Topicless transfers (`worker.postMessage(buf)`)
        // surface as candidates too and are rejected there.
        if let Callee::Expr(callee_expr) = &call.callee {
            // The callee name comes from a member property (`window.parent
            // .postMessage`, incl. computed string form `w['postMessage']`) or
            // a bare identifier (`postMessage(...)` / `addEventListener(
            // 'message', ...)` in worker/global scope, where the receiver is
            // the implicit global).
            let (receiver, prop_name): (Option<&Expr>, Option<String>) = match &**callee_expr {
                Expr::Member(member) => {
                    let name = match &member.prop {
                        MemberProp::Ident(id) => Some(id.sym.to_string()),
                        MemberProp::Computed(c) => match &*c.expr {
                            Expr::Lit(Lit::Str(s)) => Some(s.value.to_string_lossy().into_owned()),
                            _ => None,
                        },
                        MemberProp::PrivateName(_) => None,
                    };
                    (Some(&*member.obj), name)
                }
                Expr::Ident(id) => (None, Some(id.sym.to_string())),
                _ => (None, None),
            };
            // Receiver must not be a string/number literal (a `"str".method()`
            // chain is never a messaging context).
            let receiver_ok = !matches!(
                receiver,
                Some(Expr::Lit(Lit::Str(_))) | Some(Expr::Lit(Lit::Num(_)))
            );
            if receiver_ok && let Some(prop_name) = prop_name {
                let is_post_message = prop_name == "postMessage";
                let is_message_listener = prop_name == "addEventListener"
                    && matches!(
                        call.args.first().map(|a| &*a.expr),
                        Some(Expr::Lit(Lit::Str(s))) if s.value == "message"
                    );
                if is_post_message || is_message_listener {
                    let obj_name = receiver
                        .and_then(Self::extract_callee_object)
                        .unwrap_or_else(|| "<global>".to_string());
                    self.push_candidate(call, obj_name, Some(prop_name));
                }
            }
        }

        // Signal 7 (GATED): fire-and-forget pub/sub call sites. The
        // publish/subscribe shape (`nc.publish(SUBJECT, payload);`,
        // `const sub = nc.subscribe("topic")`) is a member call with a
        // string/const-string topic as its first argument, but unlike an HTTP
        // call it is not awaited and the method name is library-specific
        // (publish/subscribe/emit/produce/…), so the other signals miss it
        // inconsistently. Surfacing is TWO-TIER (carrick#317): tier 1 — the
        // file imports a messaging-client package
        // (`file_imports_messaging_client`), any member-call shape qualifies;
        // tier 2 — no gating import but the repo detected messaging clients
        // (`repo_has_messaging_clients`, the injected/inherited-client case),
        // then only calls literally named publish/subscribe qualify. The shape
        // is identical to `socket.emit('x')` and `logger.info('x')`; the
        // gating is what keeps this from firing on socket.io / logging files
        // (socket.io is not a messaging client, and tier 2's method-name
        // constraint excludes emit/info), so it has zero socket-skip /
        // corpus-1 collateral. With empty `messaging_clients` both tiers are
        // off and this branch is inert.
        if (self.file_imports_messaging_client || self.repo_has_messaging_clients)
            && in_pubsub_call_position
            && let Callee::Expr(callee_expr) = &call.callee
            && let Expr::Member(member) = &**callee_expr
            // Receiver must not be a string/number literal — that would be a
            // `"str".method()` / `(123).method()` chain, not a pub/sub client.
            && !matches!(&*member.obj, Expr::Lit(Lit::Str(_)) | Expr::Lit(Lit::Num(_)))
        {
            let method = match &member.prop {
                MemberProp::Ident(id) => Some(id.sym.to_string()),
                MemberProp::Computed(c) => match &*c.expr {
                    Expr::Lit(Lit::Str(s)) => Some(s.value.to_string_lossy().into_owned()),
                    _ => None,
                },
                MemberProp::PrivateName(_) => None,
            };
            let role = match method.as_deref() {
                Some("publish") => Some(PubsubRole::Publisher),
                Some("subscribe") => Some(PubsubRole::Subscriber),
                _ => None,
            };
            // First-argument shapes that qualify the site: the direct
            // stringish/const-string topic (unchanged), or — on calls literally
            // named publish/subscribe only — an options object carrying a
            // protocol-vocabulary `topic`/`topics` key, the kafkajs
            // `subscribe({ topic, fromBeginning })` idiom (carrick#402 shape a).
            // Restricting the object shape to the vocabulary-named methods
            // keeps `client.run({ eachMessage })` / arbitrary `configure({...})`
            // config calls inert.
            let stringish_topic = self.first_arg_is_stringish_or_const_string(call);
            let object_topics = if role.is_some() {
                Self::first_arg_object_literal(call)
                    .and_then(|obj| self.object_literal_topic_values(obj))
            } else {
                None
            };
            // Two-tier gate (carrick#317). Tier 1: the file imports a detected
            // messaging client — any member-call shape qualifies (unchanged).
            // Tier 2: the file has NO gating import (injected/inherited client,
            // e.g. `this.messenger` provided by a base class) but the repo has
            // detected messaging clients — then the method NAME must be the
            // pub/sub protocol vocabulary itself (`publish`/`subscribe`), which
            // keeps `logger.info('msg')` / `socket.emit('evt')` / RxJS
            // `.subscribe(fn)` (function arg, already excluded by the
            // first-argument shape checks) inert.
            let gates_in = self.file_imports_messaging_client || role.is_some();
            if (stringish_topic || object_topics.is_some()) && gates_in {
                let obj_name = Self::extract_callee_object(&member.obj)
                    .unwrap_or_else(|| "<pubsub>".to_string());

                // Anchor-op path (carrick#387 + #402), a strict subset of the
                // sites gated in above: only calls literally named
                // publish/subscribe (the protocol vocabulary — stricter than
                // tier 1's any-method candidate) whose topic resolves to a
                // literal are structural facts. Assert them deterministically
                // so an LLM extraction omission cannot lose them;
                // payload-carrying calls stay LLM-owned (locator judgment,
                // envelope unwrapping).
                if let Some(role) = role {
                    // The method name's line: a call written across lines
                    // starts on its receiver's, which names nothing
                    // (carrick#1626).
                    let line_number = self.get_line_number(member.prop.span());
                    if let Some(topics) = &object_topics {
                        // Options-object shape (#402 a): every resolvable
                        // topic anchors, payload-less — the message handler is
                        // registered elsewhere (`run({ eachMessage })`) and
                        // receives an envelope, so there is no deterministic
                        // payload locator to record. SUBSCRIBER role only
                        // (Copilot review on #409): a `publish({ topic, ... })`
                        // options object may carry the payload as a sibling
                        // property, so a payload-less publisher assertion could
                        // put a typeless op on the wire where the LLM's locator
                        // judgment should own the site. Publisher object shapes
                        // keep the candidate below but stay LLM-owned.
                        if role == PubsubRole::Subscriber && call.args.len() == 1 {
                            for topic in topics {
                                self.pubsub_anchor_ops.push(PubsubAnchorOp {
                                    topic: topic.clone(),
                                    role,
                                    line_number,
                                    handler_param: None,
                                    handler_param_line: None,
                                });
                            }
                        }
                    } else if call.args.len() == 1
                        && call.args[0].spread.is_none()
                        && let Some(topic) = self.resolve_topic_string(&call.args[0].expr)
                    {
                        // Payload-less single-arg call (#387, unchanged).
                        self.pubsub_anchor_ops.push(PubsubAnchorOp {
                            topic,
                            role,
                            line_number,
                            handler_param: None,
                            handler_param_line: None,
                        });
                    } else if role == PubsubRole::Subscriber
                        && call.args.len() == 2
                        && call.args.iter().all(|a| a.spread.is_none())
                        && matches!(&*call.args[1].expr, Expr::Arrow(_) | Expr::Fn(_))
                        && let Some(topic) = self.resolve_topic_string(&call.args[0].expr)
                    {
                        // Two-arg `subscribe("topic", handler)` (#402 c): the
                        // inline function second argument is a handler, not a
                        // payload, so the op is still structurally certain.
                        // Its first param — when a simple identifier — is the
                        // decoded-payload binding, recorded as a FunctionParam
                        // locator for the sidecar. A function REFERENCE second
                        // arg stays LLM-owned: an identifier could be an
                        // options object.
                        let handler = Self::handler_first_ident_param(&call.args[1].expr);
                        self.pubsub_anchor_ops.push(PubsubAnchorOp {
                            topic,
                            role,
                            line_number,
                            handler_param: handler.as_ref().map(|(name, _)| name.clone()),
                            handler_param_line: handler.map(|(_, span)| self.get_line_number(span)),
                        });
                    }
                }

                self.push_candidate(call, obj_name, method);
            }
        }

        if self.every_call {
            self.register_signal = None;
            let (obj, prop) = match &call.callee {
                Callee::Expr(e) => (
                    Self::extract_callee_object(e).unwrap_or_else(|| "<call>".to_string()),
                    Self::callee_member_prop(e),
                ),
                _ => ("<call>".to_string(), None),
            };
            self.push_candidate(call, obj, prop);
        }

        // Continue visiting child nodes
        call.visit_children_with(self);
    }
}

/// Collect the module-specifier string of every `import ... from '<source>'`
/// declaration in the module (e.g. `"nats"`, `"@nats-io/nats-core"`). Used by
/// the file-orchestrator to force-analyze zero-candidate files that import a
/// recognized messaging-client package (pub/sub Part B).
pub(crate) fn collect_import_sources(module: &Module) -> Vec<String> {
    module
        .body
        .iter()
        .filter_map(|item| match item {
            ModuleItem::ModuleDecl(ModuleDecl::Import(import)) => {
                Some(import.src.value.to_string_lossy().into_owned())
            }
            _ => None,
        })
        .collect()
}

/// Does any of this module's import specifiers match a `messaging_clients`
/// entry? Gate for the pub/sub call-site Signal 7.
///
/// An import source matches when it is exactly the entry (`"nats"` matches
/// `"nats"`) or a subpath under it (`"nats"` matches `"nats/foo"`). Matching is
/// strictly exact-or-`"<entry>/"`-prefix, so `"nats"` does NOT match
/// `"@nats-io/nats-core"` — a scoped client gates only when that scoped name
/// (e.g. `"@nats-io/nats-core"`, or `"@nats-io"` as a `"@nats-io/"` prefix) is
/// itself a `messaging_clients` entry.
/// This is the same matching convention as
/// `FileOrchestrator::imports_messaging_client` and the data-fetcher
/// import-recall check, kept in sync deliberately so a package gates the same
/// way everywhere without a hardcoded list. Empty `messaging_clients` → false.
fn file_imports_messaging_client(import_sources: &[String], messaging_clients: &[String]) -> bool {
    if messaging_clients.is_empty() {
        return false;
    }
    import_sources.iter().any(|src| {
        messaging_clients
            .iter()
            .any(|pkg| src == pkg || src.starts_with(&format!("{}/", pkg)))
    })
}

/// Collect top-level `const <id> = "<string-literal>"` bindings (name ->
/// literal value) so a pub/sub call whose topic is a const reference (`const
/// SUBJECT = "user.registered"; nc.publish(SUBJECT, …)`) still counts as having
/// a string-literal topic for Signal 7, and so the anchor-op path (carrick#387)
/// can resolve const-ref and template-literal topics to their literal strings.
/// Only module-body `const` declarators with an identifier pattern and a bare
/// string-literal initializer are recorded — this is a targeted recall booster,
/// not a general constant-folder, so template literals, member exprs, and
/// nested scopes are intentionally ignored.
pub(crate) fn collect_const_string_values(module: &Module) -> HashMap<String, String> {
    let mut bindings = HashMap::new();
    for item in &module.body {
        let var = match item {
            ModuleItem::Stmt(Stmt::Decl(Decl::Var(var))) => var,
            ModuleItem::ModuleDecl(ModuleDecl::ExportDecl(export)) => match &export.decl {
                Decl::Var(var) => var,
                _ => continue,
            },
            _ => continue,
        };
        if var.kind != VarDeclKind::Const {
            continue;
        }
        for decl in &var.decls {
            let Pat::Ident(ident) = &decl.name else {
                continue;
            };
            if let Some(init) = &decl.init
                && let Expr::Lit(Lit::Str(value)) = &**init
            {
                bindings.insert(
                    ident.id.sym.to_string(),
                    value.value.to_string_lossy().into_owned(),
                );
            }
        }
    }
    bindings
}

/// Collect the local binding names introduced by imports from any of the
/// listed packages, covering default, named (incl. aliases), and namespace
/// imports. Matched exactly or as a scope/subpath prefix
/// (`pkg`, `@scope/pkg`, `pkg/sub`).
///
/// The package list comes from framework detection — the LLM decides which of
/// the repo's dependencies are data-fetching libraries / messaging clients —
/// so the scanner carries no hardcoded package list. Called with
/// `data_fetchers` for the network-call Signal 2 and with `messaging_clients`
/// for the NewExpr subscriber gate (carrick#402). This is a recall booster for
/// the gatekeeper, not an authoritative classification: the LLM still decides
/// what each call is. Matching is the same exact-or-`"<pkg>/"`-prefix
/// convention as `file_imports_messaging_client`.
fn package_import_locals(module: &Module, packages: &[String]) -> HashSet<String> {
    let is_listed = |src: &str| {
        packages
            .iter()
            .any(|pkg| src == pkg || src.starts_with(&format!("{}/", pkg)))
    };
    let mut locals = HashSet::new();
    for item in &module.body {
        let ModuleItem::ModuleDecl(ModuleDecl::Import(import)) = item else {
            continue;
        };
        if !is_listed(&import.src.value.to_string_lossy()) {
            continue;
        }
        for spec in &import.specifiers {
            match spec {
                ImportSpecifier::Default(d) => {
                    locals.insert(d.local.sym.to_string());
                }
                ImportSpecifier::Named(n) => {
                    locals.insert(n.local.sym.to_string());
                }
                ImportSpecifier::Namespace(ns) => {
                    locals.insert(ns.local.sym.to_string());
                }
            }
        }
    }
    locals
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn scan_test_content(content: &str) -> ScanResult {
        scan_test_content_with_fetchers(content, &[])
    }

    /// [`SWC_SPAN_BASE`] is a claim about SWC's numbering that every span sent
    /// to the type sidecar subtracts (carrick#805). Nothing else asserts it:
    /// the sidecar's span lookup allows two units of slack, so a base off by
    /// one is absorbed there and only surfaces once that slack goes.
    #[test]
    fn a_candidate_span_is_the_files_byte_offset_plus_the_base() {
        let content = "fetch('/a');";
        let result = scan_test_content(content);
        let candidate = result
            .candidates
            .first()
            .expect("the call raises a candidate");

        let call = content.find("fetch").expect("the call is in the source") as u32;
        assert_eq!(candidate.span_start, call + SWC_SPAN_BASE);
        assert_eq!(candidate.span_end, content.len() as u32 - 1 + SWC_SPAN_BASE);
    }

    fn scan_test_content_with_fetchers(content: &str, data_fetchers: &[String]) -> ScanResult {
        let scanner = SwcScanner::new();
        let path = PathBuf::from("test.ts");
        scanner.scan_content(&path, content, data_fetchers, &[])
    }

    fn handler_names(content: &str) -> Vec<String> {
        let scanner = SwcScanner::new();
        let mut names: Vec<String> = scanner
            .exported_handlers(&PathBuf::from("route.ts"), content)
            .into_iter()
            .map(|h| h.name)
            .collect();
        names.sort();
        names
    }

    /// carrick#2613: every register signal that raises a call is recorded,
    /// including one whose push `seen_spans` dropped because another signal
    /// raised the span first; a call only a kept signal raises records none.
    #[test]
    fn register_signals_record_every_signal_that_raises_a_span() {
        let source = "import axios from \"axios\";\n\
                      export async function load() {\n\
                      \x20 await axios.get(\"/orders\");\n\
                      \x20 fetch(\"/health\");\n\
                      }\n";
        let result = scan_test_content_with_fetchers(source, &["axios".to_string()]);
        let span_of = |needle: &str| {
            let call = result
                .candidates
                .iter()
                .find(|candidate| candidate.code_snippet.contains(needle))
                .unwrap_or_else(|| panic!("no candidate for {needle}"));
            (call.span_start, call.span_end)
        };
        assert_eq!(
            result.candidates.len(),
            2,
            "one candidate per span, whatever raised it"
        );
        let axios = result
            .register_signals
            .get(&span_of("axios.get"))
            .expect("the register signals raised the axios call");
        assert_eq!(
            axios.iter().copied().collect::<Vec<_>>(),
            vec![RegisterSignal::C2, RegisterSignal::C3, RegisterSignal::C4],
            "the await gate, the name lists and the detected import all raised it"
        );
        assert!(
            !result.register_signals.contains_key(&span_of("fetch(")),
            "the global fetch primitive is no register signal"
        );
        // carrick#2613 (T3): the kept signal's span is recorded as kept, the
        // span only register signals raised is not.
        assert!(result.kept_spans.contains(&span_of("fetch(")));
        assert!(!result.kept_spans.contains(&span_of("axios.get")));
    }

    /// carrick#2613 (T3): the fact layer's calls get candidates built as any
    /// signal builds one, whatever signal would raise them, and nothing else
    /// in the file does.
    #[test]
    fn scan_sites_builds_a_candidate_at_each_given_call_only() {
        let source = "import relay from \"relay\";\n\
                      export function ping(url: string): void {\n\
                      \x20 relay(url);\n\
                      \x20 fetch(\"/health\");\n\
                      }\n";
        let start = source.find("relay(url)").unwrap() as u32 + 1;
        let span = (start, start + "relay(url)".len() as u32);
        let scanner = SwcScanner::new();
        let result = scanner.scan_sites(
            Path::new("ping.ts"),
            source,
            &std::collections::BTreeSet::from([span]),
        );
        assert_eq!(result.candidates.len(), 1, "{:?}", result.candidates);
        let candidate = &result.candidates[0];
        assert_eq!((candidate.span_start, candidate.span_end), span);
        assert_eq!(
            candidate.candidate_id,
            format!("span:{}-{}", span.0, span.1)
        );
        assert_eq!(candidate.callee_object, "relay");
        assert_eq!(candidate.line_number, 3);
        assert_eq!(candidate.enclosing_function.as_deref(), Some("ping"));
    }

    #[test]
    fn scan_content_flags_parse_failures() {
        let result = scan_test_content("function broken( {{{");
        assert!(result.parse_failed);
        assert!(result.candidates.is_empty());

        let healthy = scan_test_content("const x = 1;");
        assert!(!healthy.parse_failed);
        assert!(healthy.candidates.is_empty());
    }

    #[test]
    fn candidate_hint_is_stable_across_data_fetcher_detection() {
        // carrick#359: the candidate for a member call must carry the same
        // `object.property` callee whether or not the package appears in the
        // LLM-detected data_fetchers list. Before this guard, `axios.post`
        // (Signal 2, import-gated) degraded to bare `axios` with a null
        // property (Signal 4, awaited-stringish) whenever a scan's detect
        // output omitted axios — a per-run LLM output mutating the candidate
        // hint the file-analyzer prompt presents.
        let content = r#"
import axios from "axios";
export async function record(event: unknown): Promise<void> {
  await axios.post(`${process.env.HOOK_URL ?? "http://localhost:3099"}/audit/events`, event);
}
"#;

        let with_fetcher = scan_test_content_with_fetchers(content, &["axios".to_string()]);
        let without_fetcher = scan_test_content(content);

        let pick = |r: &ScanResult| {
            let c = r
                .candidates
                .iter()
                .find(|c| c.callee_object == "axios")
                .expect("axios candidate must be emitted")
                .clone();
            (
                c.candidate_id.clone(),
                c.callee_object.clone(),
                c.callee_property.clone(),
                c.path_snippet.clone(),
            )
        };
        let a = pick(&with_fetcher);
        let b = pick(&without_fetcher);
        assert_eq!(a, b, "candidate must not depend on data_fetchers");
        assert_eq!(a.2.as_deref(), Some("post"));
    }

    #[test]
    fn imported_fetcher_computed_property_call_carries_property() {
        // Signal 2 (import-gated) must extract computed string properties the
        // same way Signals 3/4 do, so whichever signal emits a span first
        // labels it identically.
        let content = r#"
import client from "client-lib";
export async function load() {
  await client["post"]("/things", {});
}
"#;
        let result = scan_test_content_with_fetchers(content, &["client-lib".to_string()]);
        let c = result
            .candidates
            .iter()
            .find(|c| c.callee_object == "client")
            .expect("imported-fetcher candidate must be emitted");
        assert_eq!(c.callee_property.as_deref(), Some("post"));
    }

    #[test]
    fn url_scheme_candidate_carries_member_property() {
        // Signal 3 (URL-scheme first arg) on a member callee that is neither a
        // known API object nor a detected data-fetcher import: the hint should
        // still name the full callee, not just the root object.
        let content = r#"
export function ping(myTransport: { fire(u: string): void }) {
  myTransport.fire("https://example.com/ping");
}
"#;
        let result = scan_test_content(content);
        let c = result
            .candidates
            .iter()
            .find(|c| c.callee_object == "myTransport")
            .expect("url-scheme candidate must be emitted");
        assert_eq!(c.callee_property.as_deref(), Some("fire"));
    }

    fn declared_methods(content: &str, export: &str) -> Vec<String> {
        let scanner = SwcScanner::new();
        scanner
            .exported_handlers(&PathBuf::from("route.ts"), content)
            .into_iter()
            .find(|h| h.name == export)
            .unwrap_or_else(|| panic!("export {export} not found"))
            .declared_methods
    }

    // --- Declared route methods (carrick#665) ---

    #[test]
    fn a_declared_method_is_read_off_the_builders_options() {
        let content = r#"
const { action } = createWriteRoute({ params: Params, method: "PUT" }, handler);
export { action };
"#;
        assert_eq!(declared_methods(content, "action"), vec!["PUT"]);
    }

    #[test]
    fn a_declared_method_list_is_read_whole() {
        let content = r#"
const { action } = createWriteRoute({ method: ["PATCH", "DELETE"] }, handler);
export { action };
"#;
        assert_eq!(declared_methods(content, "action"), vec!["PATCH", "DELETE"]);
    }

    #[test]
    fn a_declared_method_survives_an_export_at_its_declaration() {
        let content = r#"
export const { action } = createWriteRoute({ method: "DELETE" }, handler);
"#;
        assert_eq!(declared_methods(content, "action"), vec!["DELETE"]);
    }

    #[test]
    fn a_declared_method_reaches_one_handler_taken_off_the_result() {
        let content = r#"
const route = createWriteRoute({ method: "PUT" }, handler);
export const action = route.action;
"#;
        assert_eq!(declared_methods(content, "action"), vec!["PUT"]);
    }

    #[test]
    fn a_declared_method_reaches_neither_of_two_handlers_off_one_result() {
        let content = r#"
const route = createResourceRoute({ method: "PUT" }, handler);
export const loader = route.loader;
export const action = route.action;
"#;
        assert!(declared_methods(content, "action").is_empty());
        assert!(declared_methods(content, "loader").is_empty());
    }

    #[test]
    fn a_declared_method_reaches_neither_of_two_destructured_handlers() {
        let content = r#"
const { loader, action } = createResourceRoute({ method: "PUT" }, handler);
export { loader, action };
"#;
        assert!(declared_methods(content, "action").is_empty());
        assert!(declared_methods(content, "loader").is_empty());
    }

    #[test]
    fn a_method_that_is_not_a_literal_declares_nothing() {
        let content = r#"
const { action } = createWriteRoute({ method: configuredMethod }, handler);
export { action };
"#;
        assert!(declared_methods(content, "action").is_empty());
    }

    #[test]
    fn a_method_nested_in_another_option_declares_nothing() {
        let content = r#"
const { action } = createWriteRoute({ retry: { method: "DELETE" } }, handler);
export { action };
"#;
        assert!(declared_methods(content, "action").is_empty());
    }

    #[test]
    fn two_object_arguments_that_disagree_declare_nothing() {
        let content = r#"
const { action } = createWriteRoute({ method: "PUT" }, { method: "PATCH" });
export { action };
"#;
        assert!(declared_methods(content, "action").is_empty());
    }

    #[test]
    fn a_half_readable_method_list_declares_nothing() {
        let content = r#"
const { action } = createWriteRoute({ method: ["PATCH", verb] }, handler);
export { action };
"#;
        assert!(declared_methods(content, "action").is_empty());
    }

    #[test]
    fn exported_handlers_finds_app_router_methods() {
        let content = r#"
export async function GET(req: Request) { return Response.json({}); }
export function POST() {}
const helper = 1;
function notExported() {}
"#;
        assert_eq!(handler_names(content), vec!["GET", "POST"]);
    }

    #[test]
    fn exported_handlers_finds_const_and_named_and_default() {
        let content = r#"
export const PUT = async () => {};
function handlePatch() {}
export { handlePatch as PATCH };
export default function handler() {}
"#;
        assert_eq!(handler_names(content), vec!["PATCH", "PUT", "default"]);
    }

    #[test]
    fn exported_handlers_empty_when_no_exports() {
        let content = "const x = 1; function f() {}";
        assert!(handler_names(content).is_empty());
    }

    #[test]
    fn detects_imported_client_wrapper_calls() {
        // `sdk`/`doThing` match none of the name heuristics; only the
        // import-based signal catches this, and only because detection flagged
        // `got` as a data fetcher (no hardcoded package list in the scanner).
        let content = r#"
import sdk from 'got';
async function run() { return sdk.doThing(); }
"#;
        let fetchers = vec!["got".to_string()];
        assert!(
            !scan_test_content_with_fetchers(content, &fetchers)
                .candidates
                .is_empty()
        );
        // Without detection flagging the package, the wrapper call is invisible
        // to the import signal (the other signals don't apply here either).
        assert!(scan_test_content(content).candidates.is_empty());
    }

    #[test]
    fn detects_url_scheme_first_arg() {
        let content = r#"function run() { return notanapi('https://api.example.com/users'); }"#;
        assert!(!scan_test_content(content).candidates.is_empty());
    }

    #[test]
    fn detects_new_network_primitives() {
        let content =
            r#"function run() { const ws = new WebSocket('wss://example.com'); return ws; }"#;
        assert!(!scan_test_content(content).candidates.is_empty());
    }

    #[test]
    fn detects_navigator_send_beacon_relative_url() {
        // `navigator.sendBeacon('/collect', payload)` is a web-platform HTTP
        // POST primitive. None of the name heuristics match `navigator` or
        // `sendBeacon`, and a relative `/collect` has no URL scheme, so only the
        // dedicated shape signal keeps this file from being skipped by the gate.
        let content = r#"function track() { const ok = navigator.sendBeacon('/collect', payload); return ok; }"#;
        let result = scan_test_content(content);
        let beacon = result.candidates.iter().find(|c| {
            c.callee_object == "navigator" && c.callee_property.as_deref() == Some("sendBeacon")
        });
        assert!(
            beacon.is_some(),
            "expected a navigator.sendBeacon candidate, got {:?}",
            result
                .candidates
                .iter()
                .map(|c| (&c.callee_object, &c.callee_property))
                .collect::<Vec<_>>()
        );
        let beacon = beacon.unwrap();
        assert_eq!(beacon.callee_property.as_deref(), Some("sendBeacon"));
        assert_eq!(beacon.protocol, Protocol::Http);
        assert_eq!(beacon.path_snippet.as_deref(), Some("'/collect'"));
    }

    #[test]
    fn detects_navigator_send_beacon_absolute_url() {
        let content = r#"function track() {
    navigator.sendBeacon('https://metrics.example.com/collect', JSON.stringify(data));
}"#;
        let result = scan_test_content(content);
        assert!(
            result
                .candidates
                .iter()
                .any(|c| c.callee_object == "navigator"
                    && c.callee_property.as_deref() == Some("sendBeacon")),
            "expected a navigator.sendBeacon candidate for an absolute URL"
        );
    }

    #[test]
    fn ignores_unrelated_send_beacon_member() {
        // A `sendBeacon` method on some other object is NOT the web-platform
        // primitive; the shape guard requires the `navigator` receiver.
        let content = r#"function f() { return tracker.sendBeacon('/x'); }"#;
        let result = scan_test_content(content);
        assert!(
            !result
                .candidates
                .iter()
                .any(|c| c.callee_object == "navigator"
                    && c.callee_property.as_deref() == Some("sendBeacon")),
            "non-navigator.sendBeacon must not be tagged as the navigator primitive"
        );
    }

    #[test]
    fn detects_window_parent_post_message() {
        // `window.parent.postMessage({action: 'x'}, '*')` is the web-platform
        // cross-context messaging send primitive. No name heuristic matches
        // `window.parent` or `postMessage`, the first arg is an object literal
        // (no URL scheme, not stringish), and the file has no messaging-client
        // import — only the Signal 8 shape surfaces it.
        let content = r#"function notify() {
    window.parent.postMessage({ action: 'document-completed', data: null }, '*');
}"#;
        let result = scan_test_content(content);
        assert!(
            result.candidates.iter().any(|c| {
                c.callee_object == "window" && c.callee_property.as_deref() == Some("postMessage")
            }),
            "expected a window.parent.postMessage candidate, got {:?}",
            result
                .candidates
                .iter()
                .map(|c| (&c.callee_object, &c.callee_property))
                .collect::<Vec<_>>()
        );
    }

    #[test]
    fn detects_arbitrary_receiver_post_message() {
        // The receiver is arbitrary (iframe.contentWindow, worker, port) —
        // the property name is the signal; the LLM rejects topicless
        // transfers downstream.
        let content = r#"function send(worker) { worker.postMessage({ lines }); }"#;
        let result = scan_test_content(content);
        assert!(
            result
                .candidates
                .iter()
                .any(|c| c.callee_property.as_deref() == Some("postMessage")),
            "expected a postMessage candidate for a non-window receiver"
        );
    }

    #[test]
    fn detects_message_event_listener() {
        // `window.addEventListener('message', handler)` is the receiving side
        // of the postMessage channel. The literal 'message' first argument is
        // required — see ignores_non_message_event_listener.
        let content = r#"function mount(handler) { window.addEventListener('message', handler); }"#;
        let result = scan_test_content(content);
        assert!(
            result.candidates.iter().any(|c| {
                c.callee_object == "window"
                    && c.callee_property.as_deref() == Some("addEventListener")
            }),
            "expected a window.addEventListener('message') candidate"
        );
    }

    #[test]
    fn detects_bare_global_post_message_and_listener() {
        // Worker/global scope uses the implicit global: `postMessage(...)` and
        // `addEventListener('message', ...)` with no receiver at all.
        let content = r#"addEventListener('message', (event) => {
    postMessage({ type: 'result', data: event.data });
});"#;
        let result = scan_test_content(content);
        assert!(
            result
                .candidates
                .iter()
                .any(|c| c.callee_property.as_deref() == Some("addEventListener")
                    && c.callee_object == "<global>"),
            "expected a bare addEventListener('message') candidate"
        );
        assert!(
            result
                .candidates
                .iter()
                .any(|c| c.callee_property.as_deref() == Some("postMessage")
                    && c.callee_object == "<global>"),
            "expected a bare postMessage candidate"
        );
    }

    #[test]
    fn ignores_non_message_event_listener() {
        // addEventListener with any other event name is generic DOM wiring,
        // not the messaging channel.
        let content = r#"function mount(el, onClick) {
    el.addEventListener('click', onClick);
    document.addEventListener('keydown', onClick);
}"#;
        let result = scan_test_content(content);
        assert!(
            !result
                .candidates
                .iter()
                .any(|c| c.callee_property.as_deref() == Some("addEventListener")),
            "non-'message' addEventListener must not produce candidates"
        );
    }

    #[test]
    fn detects_awaited_stringish_call() {
        let content = r#"async function run() { return await loadData('/data.json'); }"#;
        assert!(!scan_test_content(content).candidates.is_empty());
    }

    #[test]
    fn ignores_non_network_code() {
        let content = r#"
function run() {
    console.log('hello');
    const x = compute(1, 2);
    return x;
}
"#;
        assert!(scan_test_content(content).candidates.is_empty());
    }

    #[test]
    fn dedupes_candidate_spans_across_signals() {
        // `await axios.get('https://x.com/y')` matches the import-local,
        // url-scheme, awaited-stringish, and name heuristics simultaneously,
        // but the single call site must yield exactly one candidate.
        let content = r#"
import axios from 'axios';
async function run() { return await axios.get('https://x.com/y'); }
"#;
        let result = scan_test_content(content);
        assert_eq!(result.candidates.len(), 1);
    }

    /// carrick#5494: an export that is a helper call's result names the call
    /// and the function it hands in last; any other form names none.
    #[test]
    fn a_helper_made_export_names_the_callback_it_hands_in_last() {
        let content = "const { action } = make({ body: B, check: async () => true }, async ({ body }) => body);\n\
                       export { action };\n\
                       export const loader = load({}, async () => 1);\n\
                       const { a, b } = both({}, async () => 2);\n\
                       export { a, b };\n\
                       const route = make({}, async () => 3);\n\
                       const member = route.action;\n\
                       export { member };\n\
                       const named = make({}, handler);\n\
                       export { named };\n\
                       export async function plain() {}\n";
        let scanner = SwcScanner::new();
        let handlers = scanner.exported_handlers(&PathBuf::from("route.ts"), content);
        let text = |start: u32, end: u32| {
            content[(start - SWC_SPAN_BASE) as usize..(end - SWC_SPAN_BASE) as usize].to_string()
        };
        let built: Vec<(String, Option<(String, String)>)> = handlers
            .iter()
            .map(|h| {
                (
                    h.name.clone(),
                    h.built_by.map(|built| {
                        (
                            text(built.call_start, built.call_end),
                            text(built.callback_start, built.callback_end),
                        )
                    }),
                )
            })
            .collect();
        assert_eq!(
            built,
            vec![
                (
                    "action".to_string(),
                    Some((
                        "make({ body: B, check: async () => true }, async ({ body }) => body)"
                            .to_string(),
                        "async ({ body }) => body".to_string()
                    ))
                ),
                (
                    "loader".to_string(),
                    Some((
                        "load({}, async () => 1)".to_string(),
                        "async () => 1".to_string()
                    ))
                ),
                ("a".to_string(), None),
                ("b".to_string(), None),
                ("member".to_string(), None),
                ("named".to_string(), None),
                ("plain".to_string(), None),
            ]
        );
    }

    #[test]
    fn exported_handlers_reports_line_numbers() {
        let content = "\n\nexport function GET() {}\n";
        let scanner = SwcScanner::new();
        let handlers = scanner.exported_handlers(&PathBuf::from("route.ts"), content);
        assert_eq!(handlers.len(), 1);
        assert_eq!(handlers[0].name, "GET");
        assert_eq!(handlers[0].line_number, 3);
    }

    #[test]
    fn detects_route_descriptor_object_literal() {
        // The gateway owner-fabrication trap (#227): a raw-handler block where
        // the route is declarative *data* in a registry array, not a method
        // call. No call-site signal fires, so without the object-literal signal
        // the whole file is skipped and `GET /gateway/health` is missed.
        let content = r#"
export const healthCheckHandler = async (_req: unknown, _res: unknown) => {
  return { ok: true, ts: Date.now() };
};

const routeRegistry = [
  { method: 'GET', path: '/gateway/health', handler: healthCheckHandler },
];

export { routeRegistry };
"#;
        let result = scan_test_content(content);
        let descriptor = result
            .candidates
            .iter()
            .find(|c| c.path_snippet.as_deref() == Some("'/gateway/health'"));
        assert!(
            descriptor.is_some(),
            "expected a route-descriptor candidate for the registry object, got {:?}",
            result
                .candidates
                .iter()
                .map(|c| (&c.callee_object, &c.path_snippet))
                .collect::<Vec<_>>()
        );
        let descriptor = descriptor.unwrap();
        assert_eq!(descriptor.protocol, Protocol::Http);
        // The candidate must be keyed on the real handler fn, never the HTTP
        // method string — the owner-fabrication bait.
        assert_eq!(descriptor.callee_object, "healthCheckHandler");
        assert_ne!(descriptor.callee_object, "GET");
    }

    #[test]
    fn route_descriptor_without_handler_still_flagged() {
        // `method` + `path` is enough for the gate to keep the file; a missing
        // or non-identifier handler falls back to a sentinel so the LLM still
        // sees and classifies the route.
        let content = r#"
const routes = [
  { method: 'POST', path: '/widgets' },
];
export { routes };
"#;
        let result = scan_test_content(content);
        let descriptor = result
            .candidates
            .iter()
            .find(|c| c.path_snippet.as_deref() == Some("'/widgets'"));
        assert!(
            descriptor.is_some(),
            "expected a route-descriptor candidate"
        );
        assert_eq!(descriptor.unwrap().callee_object, "<route-descriptor>");
    }

    #[test]
    fn plain_config_object_is_not_a_route_descriptor() {
        // An object with only one of the two required keys (or neither) is
        // ordinary config and must not be flagged, or the gate would light up
        // on every options bag in the codebase.
        let only_method = scan_test_content(r#"const a = { method: 'GET' };"#);
        let only_path = scan_test_content(r#"const b = { path: '/x' };"#);
        let neither = scan_test_content(r#"const c = { timeout: 5000, retries: 3 };"#);
        assert!(only_method.candidates.is_empty());
        assert!(only_path.candidates.is_empty());
        assert!(neither.candidates.is_empty());
    }

    #[test]
    fn route_descriptor_endpoints_extracts_method_path_handler() {
        // #234: the route declared as data carries the full method/path/handler
        // structurally, so it is emitted deterministically (no LLM). The owner is
        // the handler identifier `healthCheckHandler`, never the method literal
        // "GET" (the owner-fabrication trap).
        let content = r#"
export const healthCheckHandler = async (_req: unknown, _res: unknown) => {
  return { ok: true, ts: Date.now() };
};

const routeRegistry = [
  { method: 'GET', path: '/gateway/health', handler: healthCheckHandler },
];

export { routeRegistry };
"#;
        let scanner = SwcScanner::new();
        let endpoints = scanner
            .route_descriptor_endpoints(&PathBuf::from("health.handler.ts"), content)
            .endpoints;
        assert_eq!(endpoints.len(), 1, "expected one route descriptor endpoint");
        let ep = &endpoints[0];
        assert_eq!(ep.method, "GET");
        assert_eq!(ep.path, "/gateway/health");
        assert_eq!(ep.handler.as_deref(), Some("healthCheckHandler"));
        assert_ne!(ep.handler.as_deref(), Some("GET"));
        assert!(ep.span_end > ep.span_start);
    }

    /// What `route_descriptor_endpoints` reads from `content`: the paths it
    /// emits, in order, and the number of records it sets aside as data.
    fn read_descriptors(content: &str) -> (Vec<String>, usize, RouteDescriptors) {
        let read =
            SwcScanner::new().route_descriptor_endpoints(&PathBuf::from("routes.ts"), content);
        let paths = read.endpoints.iter().map(|d| d.path.clone()).collect();
        let data = read.data_spans().count();
        (paths, data, read)
    }

    /// Every record of `content` that is not emitted is a data span.
    fn assert_read_as_data(content: &str, reason: DescriptorDataReason, records: usize) {
        let (paths, data, read) = read_descriptors(content);
        assert!(paths.is_empty(), "no row expected, got {paths:?}");
        assert_eq!(data, records, "{read:?}");
        assert!(read.data_arrays.iter().all(|array| array.reason == reason));
    }

    #[test]
    fn a_table_of_scalar_records_is_data_not_routes() {
        // carrick#3082: bookkeeping about routes (a line number, a label).
        assert_read_as_data(
            r#"
const RECORDS = [
  { method: 'GET', path: '/orders/:id', line: 12, source: 'fixture' },
  { method: 'POST', path: '/orders', line: -3, source: `x${y}`, ok: true, none: null },
];
export const all = () => RECORDS;
"#,
            DescriptorDataReason::NoContractMember,
            2,
        );
    }

    #[test]
    fn a_table_whose_only_extras_are_identity_is_data_not_routes() {
        assert_read_as_data(
            "const T = [{ method: 'GET', path: '/a' }, { method: 'GET', path: '/b' }];",
            DescriptorDataReason::NoContractMember,
            2,
        );
    }

    #[test]
    fn a_table_nested_in_a_plain_object_is_judged_on_its_own_records() {
        // The hash-input shape: the outer object is no record, the inner
        // array holds scalars only.
        assert_read_as_data(
            r#"
const HASH_INPUT = {
  routes: [{ service: 'orders', repo: 'acme/orders', method: 'POST', path: '/orders' }],
};
"#,
            DescriptorDataReason::NoContractMember,
            1,
        );
    }

    #[test]
    fn a_table_with_a_nested_property_in_every_record_is_routes() {
        // A table whose records all state a contract is kept.
        let (paths, data, _) = read_descriptors(
            r#"
const docs = [
  { method: 'GET', path: '/a', responses: { 200: {} } },
  { method: 'GET', path: '/b', parameters: [{ name: 'id' }] },
  { method: 'GET', path: '/c', schema: (x as Schema) },
];
"#,
        );
        assert_eq!(paths, ["/a", "/b", "/c"]);
        assert_eq!(data, 0);
    }

    #[test]
    fn a_table_with_one_scalar_only_record_among_nested_ones_is_data() {
        // One record that states nothing beyond scalars makes the table
        // bookkeeping: the table is judged as one.
        assert_read_as_data(
            r#"
const CALLS = [
  { method: 'POST', path: '/session', auth: false, body: { user: u } },
  { method: 'GET', path: '/orders', auth: true },
];
"#,
            DescriptorDataReason::NoContractMember,
            2,
        );
    }

    #[test]
    fn a_table_built_inside_a_function_body_is_data() {
        for content in [
            "function f() { const r = [{ method: 'GET', path: '/a', responses: {} }]; return r; }",
            "const f = () => [{ method: 'GET', path: '/a', responses: {} }];",
            "const f = function () { return [{ method: 'GET', path: '/a', responses: {} }]; };",
            "class C { m() { return [{ method: 'GET', path: '/a', responses: {} }]; } }",
            "class C { constructor() { this.t = [{ method: 'GET', path: '/a', responses: {} }]; } }",
            "class C { get t() { return [{ method: 'GET', path: '/a', responses: {} }]; } }",
            "const o = { get t() { return [{ method: 'GET', path: '/a', responses: {} }]; } };",
            "const o = { set t(v) { this.x = [{ method: 'GET', path: '/a', responses: {} }]; } };",
        ] {
            assert_read_as_data(content, DescriptorDataReason::InsideFunction, 1);
        }
    }

    #[test]
    fn a_table_at_module_scope_or_in_a_class_field_is_routes() {
        for content in [
            "const t = [{ method: 'GET', path: '/a', responses: {} }];",
            "class C { static t = [{ method: 'GET', path: '/a', responses: {} }]; }",
            "register([{ method: 'GET', path: '/a', responses: {} }]);",
        ] {
            let (paths, data, _) = read_descriptors(content);
            assert_eq!(paths, ["/a"], "{content}");
            assert_eq!(data, 0, "{content}");
        }
    }

    #[test]
    fn a_record_naming_a_handler_is_a_route_in_any_table() {
        // A string `handler` and a handler in a table of scalars or in a
        // function body: emitted exactly as before.
        let (paths, data, _) = read_descriptors(
            r#"
const t = [
  { method: 'GET', path: '/a', handler: 'orders.list' },
  { method: 'GET', path: '/b', Handler: 3 },
];
function f() {
  return [{ method: 'GET', path: '/c', handler: h }];
}
"#,
        );
        assert_eq!(paths, ["/a", "/b", "/c"]);
        assert_eq!(data, 0);
    }

    #[test]
    fn handler_records_stay_routes_when_their_table_has_data_records() {
        let (paths, data, read) = read_descriptors(
            r#"
const t = [
  { method: 'GET', path: '/a', handler: h },
  { method: 'GET', path: '/b', line: 3 },
];
"#,
        );
        assert_eq!(paths, ["/a"]);
        assert_eq!(data, 1);
        assert_eq!(read.data_arrays[0].line_number, 2);
    }

    #[test]
    fn a_shorthand_method_getter_or_spread_record_states_a_contract() {
        let (paths, data, _) = read_descriptors(
            r#"
const t = [
  { method: 'GET', path: '/a', summary },
  { method: 'GET', path: '/b', ...base },
  { method: 'GET', path: '/c', run() { return 1; } },
  { method: 'GET', path: '/d', get info() { return 1; } },
];
"#,
        );
        assert_eq!(paths, ["/a", "/b", "/c", "/d"]);
        assert_eq!(data, 0);
    }

    #[test]
    fn route_descriptor_endpoints_skips_dynamic_method_or_path() {
        // A computed method/path can't be emitted deterministically — it stays on
        // the recall-boost candidate path, so no deterministic endpoint is built.
        let dynamic = r#"
const verb = 'GET';
const routes = [
  { method: verb, path: '/widgets', handler: listWidgets },
];
export { routes };
"#;
        let scanner = SwcScanner::new();
        let endpoints = scanner
            .route_descriptor_endpoints(&PathBuf::from("routes.ts"), dynamic)
            .endpoints;
        assert!(
            endpoints.is_empty(),
            "non-literal method must not yield a deterministic endpoint, got {endpoints:?}"
        );
    }

    #[test]
    fn route_descriptor_endpoints_allows_missing_handler() {
        // Literal method + path with no (or non-identifier) handler still emits a
        // deterministic endpoint; the owner is left unresolved for the caller.
        let content = r#"
const routes = [
  { method: 'POST', path: '/widgets', responses: { 201: {} } },
];
export { routes };
"#;
        let scanner = SwcScanner::new();
        let endpoints = scanner
            .route_descriptor_endpoints(&PathBuf::from("routes.ts"), content)
            .endpoints;
        assert_eq!(endpoints.len(), 1);
        assert_eq!(endpoints[0].method, "POST");
        assert_eq!(endpoints[0].path, "/widgets");
        assert_eq!(endpoints[0].handler, None);
        assert!(!endpoints[0].handler_followable);
    }

    #[test]
    fn route_descriptor_handler_is_followable_only_as_a_function_or_identifier() {
        // carrick#2094: the type layer reads a descriptor's response off its
        // handler only when that is an inline function or an identifier.
        let content = r#"
const routes = [
  { method: 'GET', path: '/a', handler: getA },
  { method: 'GET', path: '/b', handler: async () => ({ b: 1 }) },
  { method: 'GET', path: '/c', handler: function () { return 1; } },
  { method: 'GET', path: '/d', Handler: (getD as Fn) },
  { method: 'GET', path: '/e', handler: controller.getE },
  { method: 'GET', path: '/f', handler: makeHandler() },
  { method: 'GET', path: '/g', summary: 'documented only', responses: {} },
];
"#;
        let scanner = SwcScanner::new();
        let followable: Vec<(String, bool)> = scanner
            .route_descriptor_endpoints(&PathBuf::from("routes.ts"), content)
            .endpoints
            .into_iter()
            .map(|d| (d.path, d.handler_followable))
            .collect();
        let expected: Vec<(String, bool)> = [
            ("/a", true),
            ("/b", true),
            ("/c", true),
            ("/d", true),
            ("/e", false),
            ("/f", false),
            ("/g", false),
        ]
        .into_iter()
        .map(|(path, followable)| (path.to_string(), followable))
        .collect();
        assert_eq!(followable, expected);
    }

    #[test]
    fn standalone_two_key_config_object_is_not_a_deterministic_endpoint() {
        // #241 (the real gap): a *standalone* config object that happens to carry
        // string-literal `method` + `path` keys — an axios-style request spec — is
        // NOT a route registry. It must not be emitted as a deterministic endpoint
        // (which would also suppress the LLM that classifies the file correctly).
        // The one-key case was already covered; this is the two-key misfire.
        let axios_config = r#"
const response = await client({
  method: 'GET',
  path: '/data',
  headers: { 'x-api-key': key },
});
"#;
        let scanner = SwcScanner::new();
        let endpoints = scanner
            .route_descriptor_endpoints(&PathBuf::from("client.ts"), axios_config)
            .endpoints;
        assert!(
            endpoints.is_empty(),
            "standalone {{ method, path, headers }} config must not be a route descriptor, got {endpoints:?}"
        );

        // The recall-boost candidate still fires (the object has the shape), so
        // `http_candidates` stays non-empty and the file is NOT suppressed: it
        // falls through to the LLM extraction path, which is the whole point.
        let result = scan_test_content(axios_config);
        assert!(
            !result.candidates.is_empty(),
            "the LLM fall-through candidate must survive so the file is not skipped"
        );
    }

    #[test]
    fn registry_descriptor_with_non_route_path_is_not_a_deterministic_endpoint() {
        // #241: even inside an array, a `path` that is a bare token (`some-message`)
        // — an RPC channel name, message key, etc. — is not route-shaped, so it must
        // not be fabricated as a `GET some-message` endpoint. It falls through.
        let content = r#"
const handlers = [
  { method: 'GET', path: 'some-message', handler: onMessage },
];
export { handlers };
"#;
        let scanner = SwcScanner::new();
        let endpoints = scanner
            .route_descriptor_endpoints(&PathBuf::from("handlers.ts"), content)
            .endpoints;
        assert!(
            endpoints.is_empty(),
            "a non-route path (bare token) must not yield a deterministic endpoint, got {endpoints:?}"
        );
    }

    #[test]
    fn registry_descriptor_with_url_path_is_not_a_producer_endpoint() {
        // #580 (revises #241): an http(s) URL names someone else's origin, so
        // it can be a CONSUMER target but never the path a producer serves its
        // route at. In a registry it is a webhook target being called out to, a
        // schema `$id`, or a redirect — not a route this service answers.
        let content = r#"
const routes = [
  { method: 'POST', path: 'https://api.example.com/webhook', handler: onHook },
];
export { routes };
"#;
        let scanner = SwcScanner::new();
        let endpoints = scanner
            .route_descriptor_endpoints(&PathBuf::from("routes.ts"), content)
            .endpoints;
        assert!(
            endpoints.is_empty(),
            "an absolute URL must not be emitted as a producer route path, got {endpoints:?}"
        );
    }

    #[test]
    fn producer_route_path_requires_a_leading_slash() {
        // #580: the three shapes the OAuth2-server scan mis-emitted as paths.
        assert!(!is_producer_route_path("GET"), "a method literal");
        assert!(!is_producer_route_path("text/csv"), "a content type");
        assert!(
            !is_producer_route_path("https://example.invalid/schemas/x.json"),
            "a schema $id URL"
        );
        assert!(!is_producer_route_path("http://example.invalid/x"));
        assert!(!is_producer_route_path(""));

        // Absolute paths, including a template literal whose static head is
        // absolute, are producer paths.
        assert!(is_producer_route_path("/"));
        assert!(is_producer_route_path("/users/:id"));
        assert!(is_producer_route_path("  /users  "), "surrounding space");
        assert!(is_producer_route_path("`/orders/${id}`"));
        assert!(
            !is_producer_route_path("`https://x.invalid/${id}`"),
            "a template whose static head is a URL is still not a producer path"
        );
    }

    #[test]
    fn consumer_request_spec_still_accepts_an_absolute_url() {
        // #580 guard: splitting the producer predicate must not narrow the
        // CONSUMER side, where a full URL is the ordinary outbound target.
        let content = r#"
const response = await client.post({
  url: 'https://api.example.com/v1/things',
  body: payload,
});
"#;
        let result = scan_test_content(content);
        let spec = result
            .candidates
            .iter()
            .find_map(|c| c.request_spec.as_ref())
            .expect("an absolute-URL request spec must still be captured");
        assert_eq!(spec.method, "POST");
        assert_eq!(spec.url, "https://api.example.com/v1/things");
    }

    #[test]
    fn controller_route_bindings_take_the_last_argument() {
        // #580 part b: the handler is the LAST argument, whatever middleware
        // sits in front of it. Taking the first identifier argument would
        // attribute `/token` to the error handler — and fail silently, because
        // a middleware module has no controller class to enumerate.
        let content = r#"
import { router } from './framework';
import errorHandler from './middleware/error-handler';
import token from './controllers/token';
import widget from './controllers/widget';

export default [
  router('/widget', widget),
  router('/token', errorHandler, token),
];
"#;
        let scanner = SwcScanner::new();
        let bindings = scanner.controller_route_bindings(&PathBuf::from("routes.ts"), content);
        let bound: Vec<(&str, &str, &str)> = bindings
            .iter()
            .map(|b| {
                (
                    b.path.as_str(),
                    b.binding.as_str(),
                    b.import_source.as_str(),
                )
            })
            .collect();
        assert_eq!(
            bound,
            vec![
                ("/widget", "widget", "./controllers/widget"),
                ("/token", "token", "./controllers/token"),
            ]
        );
    }

    #[test]
    fn controller_route_bindings_reject_non_route_shapes() {
        // Each call below fails exactly one leg of the gate. None is a route.
        let content = r#"
import { router } from './framework';
import widget from './controllers/widget';

const local = (path, handler) => handler;

export default [
  // path is not absolute
  router('widget', widget),
  // handler is not an imported binding
  router('/inline', (ctx) => ctx),
  // the binder is a local closure, not an imported callable
  local('/local', widget),
  // the binder is a method on an object
  suite.describe('/described', widget),
  // one argument only: nothing is bound
  router('/lonely'),
];
"#;
        let scanner = SwcScanner::new();
        assert_eq!(
            scanner.controller_route_bindings(&PathBuf::from("routes.ts"), content),
            Vec::new()
        );
    }

    #[test]
    fn default_export_controller_class_follows_every_class_shape() {
        // #580 part b: the three default-export shapes that reach a class
        // declared in the same module.
        let scanner = SwcScanner::new();
        let class_of = |content: &str| {
            scanner
                .default_export_controller_class(&PathBuf::from("controller.ts"), content)
                .map(|c| c.name)
        };

        assert_eq!(
            class_of("export default class Health { get(ctx) {} }"),
            Some("Health".to_string()),
            "the class itself"
        );
        assert_eq!(
            class_of("class Widget { get(ctx) {} }\nexport default new Widget();"),
            Some("Widget".to_string()),
            "an instance of a local class"
        );
        assert_eq!(
            class_of(
                "class Session { get(ctx) {} }\nconst session = new Session();\nexport default session;"
            ),
            Some("Session".to_string()),
            "an instance through a local binding"
        );
        assert_eq!(
            class_of("class Widget { get(ctx) {} }\nexport default Widget;"),
            Some("Widget".to_string()),
            "the class through a local binding"
        );

        // Everything else emits nothing: there is no method list to enumerate
        // and no class name to own the routes.
        assert_eq!(
            class_of(
                "const errorHandler = async (ctx, next) => next();\nexport default errorHandler;"
            ),
            None,
            "a middleware function"
        );
        assert_eq!(
            class_of("import Widget from './widget';\nexport default new Widget();"),
            None,
            "an instance of a class from another module"
        );
        assert_eq!(
            class_of("export default class { get(ctx) {} }"),
            None,
            "an anonymous class has no name to own a route"
        );
        assert_eq!(class_of("export const widget = 1;"), None, "no default");
    }

    #[test]
    fn controller_methods_are_verb_named_or_verb_decorated() {
        // #580 part b: `@method('GET')` declares the method of a handler that
        // is not verb-named; `@accept('text/csv')` declares a content type and
        // must contribute nothing; a plain helper is not a route at all.
        let content = r#"
import { Controller, accept, method } from '../framework';

class ReportController extends Controller {
  get(ctx) {}

  @method('GET')
  @accept('text/csv')
  exportCsv(ctx) {}

  buildRows() { return []; }

  @accept('text/csv')
  renderCsv(ctx) {}

  @roles('GET', 'admin')
  audit(ctx) {}

  constructor() { super(); }
}

export default new ReportController();
"#;
        let scanner = SwcScanner::new();
        let class = scanner
            .default_export_controller_class(&PathBuf::from("report.ts"), content)
            .expect("a default-exported controller class");
        assert_eq!(class.name, "ReportController");
        let methods: Vec<(&str, &str)> = class
            .methods
            .iter()
            .map(|m| (m.name.as_str(), m.http_method.as_str()))
            .collect();
        assert_eq!(
            methods,
            vec![("get", "GET"), ("exportCsv", "GET")],
            "only a verb-named method and a verb-decorated one are routes"
        );
        // The decorated method is reported at its own line, not at the first
        // decorator's, so the index points at the handler.
        assert_eq!(class.methods[1].line_number, 9);
        // Its DECLARATION opens at the first decorator, two lines above
        // (carrick#745): that is the line the type layer resolves the handler
        // function by. Neither method annotates its return, so neither states
        // anything about a payload.
        assert_eq!(class.methods[1].declaration_line, 7);
        assert_eq!(class.methods[0].declaration_line, 5);
        assert!(class.methods.iter().all(|m| !m.returns_no_payload));
    }

    /// Old-path row N22 deleted: a call whose single object argument states a
    /// method and a URL is no candidate because of that shape. The call the
    /// fact layer names still gets its candidate through `scan_sites`, and it
    /// carries the structural request spec: the path is read off the object,
    /// not left to the model (#537).
    #[test]
    fn a_config_object_call_is_a_candidate_from_the_fact_layer_not_from_its_shape() {
        let content = r#"
export const login = async ({ apiClient }) => {
  return apiClient({
    method: "post",
    url: "/api/v1/auth/login",
    data: {}
  });
};
"#;
        assert!(
            scan_test_content(content).candidates.is_empty(),
            "the object shape raises no candidate by itself"
        );
        let start = content.find("apiClient({").unwrap() as u32 + 1;
        let end = content.find("  });").unwrap() as u32 + 1 + 4;
        let named = SwcScanner::new().scan_sites(
            Path::new("login.ts"),
            content,
            &std::collections::BTreeSet::from([(start, end)]),
        );
        assert_eq!(named.candidates.len(), 1, "{:?}", named.candidates);
        let spec = named.candidates[0]
            .request_spec
            .as_ref()
            .expect("the candidate carries the structural request spec");
        assert_eq!(spec.method, "POST");
        assert_eq!(spec.url, "/api/v1/auth/login");
        assert_eq!(
            named.candidates[0].path_snippet.as_deref(),
            Some("'/api/v1/auth/login'")
        );
    }

    /// #537: the config-object call form. The client is a bare binding (here a
    /// destructured parameter), no argument is a string, and the object spans
    /// several lines, so the candidate reads the URL off the object.
    #[test]
    fn config_object_call_yields_a_candidate_carrying_method_and_url() {
        let content = r#"
export const login = async ({ clientId, apiClient }) => {
  const response = await apiClient({
    method: "post",
    url: "/api/v1/auth/universal-auth/login",
    headers: { "Content-Type": "application/x-www-form-urlencoded" },
    data: loginData
  });
  return response.data.accessToken;
};
"#;
        let result = SwcScanner::new().scan_every_call(Path::new("test.ts"), content);
        let candidate = result
            .candidates
            .iter()
            .find(|c| c.callee_object == "apiClient")
            .unwrap_or_else(|| {
                panic!(
                    "config-object call must raise a candidate: {:#?}",
                    result.candidates
                )
            });

        let spec = candidate
            .request_spec
            .as_ref()
            .expect("the candidate must carry the structural request spec");
        assert_eq!(spec.method, "POST");
        assert_eq!(spec.url, "/api/v1/auth/universal-auth/login");
        // The hint must show the URL, not the object's opening brace.
        assert_eq!(
            candidate.path_snippet.as_deref(),
            Some("'/api/v1/auth/universal-auth/login'")
        );
    }

    /// The same shape written on one line, called on a member and on a plain
    /// module binding. Structural, so the callee spelling is irrelevant.
    #[test]
    fn config_object_call_is_recognised_whatever_the_callee_is() {
        let content = r#"
import axios from "axios";
export async function run() {
  await axios({ method: "GET", url: "/api/v1/status" });
  await client.request({ method: 'delete', url: '/api/v1/sessions/current' });
}
"#;
        let result = SwcScanner::new().scan_every_call(Path::new("test.ts"), content);
        let mut seen: Vec<(String, String)> = result
            .candidates
            .iter()
            .filter_map(|c| {
                c.request_spec
                    .as_ref()
                    .map(|s| (s.method.clone(), s.url.clone()))
            })
            .collect();
        seen.sort();
        assert_eq!(
            seen,
            vec![
                ("DELETE".to_string(), "/api/v1/sessions/current".to_string()),
                ("GET".to_string(), "/api/v1/status".to_string()),
            ]
        );
    }

    /// The three guards that keep this off ordinary options bags: a method
    /// that is not an HTTP verb, a URL that is not route-shaped, and a
    /// non-literal value for either.
    #[test]
    fn non_request_config_objects_carry_no_spec() {
        let cases = [
            // `method` names an RPC operation, not an HTTP verb.
            r#"await rpc({ method: "workspace.list", url: "/rpc" });"#,
            // `url` is a bare token, not a route.
            r#"await send({ method: "post", url: "queue-name" });"#,
            // Method is computed.
            r#"await client({ method: verb, url: "/api/v1/things" });"#,
            // URL is a template literal, so no unambiguous literal to anchor.
            r#"await client({ method: "post", url: `${base}/things` });"#,
            // No URL key at all.
            r#"await client({ method: "post", body: payload });"#,
        ];
        for case in cases {
            let content = format!("export async function run() {{ {case} }}");
            let result = scan_test_content(&content);
            assert!(
                result.candidates.iter().all(|c| c.request_spec.is_none()),
                "must carry no request spec: {case}"
            );
        }
    }

    /// A producer route declared the same way (`server.route({ method, url })`,
    /// the config-object route registration form) is recognised by the same
    /// structural reader, so its path literal anchors the candidate too —
    /// including the SPA-fallback wildcard, which must be read verbatim rather
    /// than guessed at.
    #[test]
    fn config_object_route_registration_anchors_its_path_literal() {
        let content = r#"
export function register(server) {
  server.route({
    method: "GET",
    url: "/*",
    handler: (request, reply) => reply.send(indexHtml)
  });
}
"#;
        let result = scan_test_content(content);
        let candidate = result
            .candidates
            .iter()
            .find(|c| c.request_spec.is_some())
            .unwrap_or_else(|| {
                panic!(
                    "route registration must raise a candidate: {:#?}",
                    result.candidates
                )
            });
        let spec = candidate.request_spec.as_ref().expect("checked above");
        assert_eq!((spec.method.as_str(), spec.url.as_str()), ("GET", "/*"));
        assert_eq!(candidate.path_snippet.as_deref(), Some("'/*'"));
    }

    /// #529: a generated OpenAPI client issues every operation as a verb-named
    /// method handed one object that carries the URL, on a receiver that is an
    /// expression rather than a name. No argument is a string and the callee
    /// heuristics have nothing to read, so before this the call raised no
    /// candidate carrying its path and the operation never reached the index.
    #[test]
    fn verb_named_object_call_yields_a_candidate_carrying_method_and_url() {
        let content = r#"
export const releaseSession = <ThrowOnError extends boolean = false>(options?: Options) => {
  return (options?.client ?? client).post<ReleaseResponse, ReleaseError, ThrowOnError>({
    ...options,
    url: "/v1/sessions/{sessionId}/release",
  });
};
"#;
        let result = scan_test_content(content);
        let candidate = result
            .candidates
            .iter()
            .find(|c| c.request_spec.is_some())
            .unwrap_or_else(|| {
                panic!(
                    "verb-named object call must raise a candidate: {:#?}",
                    result.candidates
                )
            });

        let spec = candidate.request_spec.as_ref().expect("checked above");
        assert_eq!(spec.method, "POST");
        // OpenAPI `{param}` placeholders arrive in the router spelling so the
        // call joins the route the producer declares.
        assert_eq!(spec.url, "/v1/sessions/:sessionId/release");
        assert!(spec.method_from_callee);
        // The hint must show the URL, not the object's opening brace.
        assert_eq!(
            candidate.path_snippet.as_deref(),
            Some("'/v1/sessions/:sessionId/release'")
        );
    }

    /// The same shape on a plainly named receiver, with and without the
    /// leading spread. Structural, so the callee spelling is irrelevant.
    #[test]
    fn verb_named_object_call_is_recognised_whatever_the_callee_is() {
        let content = r#"
export async function run() {
  await client.get({ ...options, url: "/v1/sessions" });
  await sdk.http.delete({ url: "/v1/sessions/{sessionId}" });
}
"#;
        let result = scan_test_content(content);
        let mut seen: Vec<(String, String)> = result
            .candidates
            .iter()
            .filter_map(|c| {
                c.request_spec
                    .as_ref()
                    .map(|s| (s.method.clone(), s.url.clone()))
            })
            .collect();
        seen.sort();
        assert_eq!(
            seen,
            vec![
                ("DELETE".to_string(), "/v1/sessions/:sessionId".to_string()),
                ("GET".to_string(), "/v1/sessions".to_string()),
            ]
        );
    }

    /// The guards that keep the verb-named form off route registrations and
    /// ordinary options bags.
    #[test]
    fn non_request_verb_named_object_calls_carry_no_spec() {
        let cases = [
            // `path`, not `url`: the declarative route-registration spelling.
            r#"await router.get({ path: "/v1/things", handler: onThings });"#,
            // Carries a handler, so it registers a route rather than issuing one.
            r#"await api.get({ url: "/v1/things", handler: onThings });"#,
            r#"await api.get({ url: "/v1/things", onError: (e) => log(e) });"#,
            // The member is not an HTTP verb.
            r#"await queue.send({ url: "/v1/things" });"#,
            // `url` is a bare token, not a route.
            r#"await client.post({ url: "queue-name" });"#,
            // Shorthand property: no literal to read.
            r#"await client.post({ url });"#,
            // Template literal, so no unambiguous literal to anchor.
            r#"await client.post({ url: `${base}/things` });"#,
        ];
        for case in cases {
            let content = format!("export async function run() {{ {case} }}");
            let result = scan_test_content(&content);
            assert!(
                result.candidates.iter().all(|c| c.request_spec.is_none()),
                "must carry no request spec: {case}"
            );
        }
    }

    #[test]
    fn normalize_path_params_rewrites_whole_segments_only() {
        assert_eq!(
            normalize_path_params("/v1/sessions/{sessionId}/release"),
            "/v1/sessions/:sessionId/release"
        );
        // Already in the router spelling, and idempotent.
        assert_eq!(
            normalize_path_params("/v1/sessions/:id"),
            "/v1/sessions/:id"
        );
        // An interpolated base is not a path param.
        assert_eq!(
            normalize_path_params("${API_URL}/v1/sessions/{id}"),
            "${API_URL}/v1/sessions/:id"
        );
        // Partial-segment braces are left alone.
        assert_eq!(normalize_path_params("/v1/a{b}c"), "/v1/a{b}c");
        assert_eq!(normalize_path_params("/v1/{}"), "/v1/{}");
    }

    #[test]
    fn test_detects_express_style_endpoints() {
        let content = r#"
import express from 'express';
const app = express();

app.get('/users', getUsers);
app.post('/users', createUser);
router.delete('/users/:id', deleteUser);
"#;

        let result = scan_test_content(content);
        assert!(!result.candidates.is_empty());
        assert!(result.candidates.len() >= 3);

        // Should detect app.get, app.post, router.delete
        let methods: Vec<_> = result
            .candidates
            .iter()
            .filter_map(|c| c.callee_property.as_ref())
            .collect();
        assert!(methods.contains(&&"get".to_string()));
        assert!(methods.contains(&&"post".to_string()));
        assert!(methods.contains(&&"delete".to_string()));
    }

    #[test]
    fn test_detects_fetch_calls() {
        let content = r#"
async function getData() {
    const response = await fetch('/api/data');
    const data = await response.json();
    return data;
}
"#;

        let result = scan_test_content(content);
        assert!(!result.candidates.is_empty());

        // Should detect fetch and response.json
        let has_fetch = result.candidates.iter().any(|c| c.callee_object == "fetch");
        let has_json = result.candidates.iter().any(|c| {
            c.callee_property
                .as_ref()
                .map(|p| p == "json")
                .unwrap_or(false)
        });

        assert!(has_fetch, "Should detect global fetch call");
        assert!(has_json, "Should detect response.json() call");
    }

    #[test]
    fn test_candidate_spans_and_ids() {
        let content = "fetch('/api/users');";
        let result = scan_test_content(content);
        assert!(!result.candidates.is_empty());
        assert!(!result.candidates.is_empty());

        let candidate = &result.candidates[0];
        assert!(candidate.span_start < candidate.span_end);
        assert_eq!(
            candidate.candidate_id,
            format!("span:{}-{}", candidate.span_start, candidate.span_end)
        );
    }

    #[test]
    fn test_detects_router_mounts() {
        let content = r#"
import userRouter from './routes/users';
import authRouter from './routes/auth';

app.use('/api/users', userRouter);
app.use('/api/auth', authRouter);
router.use('/v1', v1Router);
"#;

        let result = scan_test_content(content);
        assert!(!result.candidates.is_empty());

        // Should detect all .use() calls
        let use_calls: Vec<_> = result
            .candidates
            .iter()
            .filter(|c| {
                c.callee_property
                    .as_ref()
                    .map(|p| p == "use")
                    .unwrap_or(false)
            })
            .collect();

        assert!(use_calls.len() >= 3, "Should detect all router mounts");
    }

    #[test]
    fn test_skips_irrelevant_files() {
        let content = r#"
// A utility file with no API patterns
export function formatDate(date: Date): string {
    return date.toISOString();
}

export function calculateSum(numbers: number[]): number {
    return numbers.reduce((a, b) => a + b, 0);
}

const arr = [1, 2, 3];
arr.map(x => x * 2);
arr.filter(x => x > 1);
console.log('test');
"#;

        let result = scan_test_content(content);
        // This should have few or no candidates (map, filter, reduce, log are not API patterns)
        assert!(
            result.candidates.len() <= 1,
            "Utility files should have minimal candidates"
        );
    }

    #[test]
    fn test_detects_axios_calls() {
        let content = r#"
import axios from 'axios';

async function fetchUser(id: string) {
    const response = await axios.get(`/users/${id}`);
    return response.data;
}
"#;

        let result = scan_test_content(content);
        assert!(!result.candidates.is_empty());

        let has_axios = result.candidates.iter().any(|c| c.callee_object == "axios");
        assert!(has_axios, "Should detect axios calls");
    }

    #[test]
    fn test_candidate_format_hint() {
        let candidate = CandidateTarget {
            protocol: Protocol::Http,
            candidate_id: "span:100-140".to_string(),
            span_start: 100,
            span_end: 140,
            line_number: 15,
            end_line: 15,
            callee_object: "app".to_string(),
            callee_property: Some("get".to_string()),
            enclosing_function: Some("handler".to_string()),
            path_snippet: Some("'/users'".to_string()),
            code_snippet: "app.get('/users', handler)".to_string(),
            request_spec: None,
            request_shape: RequestShapeSignal::NotARequest,
            receiver_ident: Some("app".to_string()),
            base_path_target: None,
            url_binding: None,
        };

        let hint = candidate.format_hint();
        assert!(hint.contains("Line 15"));
        assert!(hint.contains("span:100-140"));
        assert!(hint.contains("app.get"));
        assert!(hint.contains("handler"));
        assert!(hint.contains("[path: '/users']"));
        assert!(hint.contains("app.get('/users', handler)"));
    }

    #[test]
    fn test_detects_chained_calls() {
        let content = r#"
createRouter()
    .get('/health', healthCheck)
    .post('/data', handleData);
"#;

        let result = scan_test_content(content);
        assert!(!result.candidates.is_empty());

        // Should detect the HTTP methods even in chained form
        let methods: Vec<_> = result
            .candidates
            .iter()
            .filter_map(|c| c.callee_property.as_ref())
            .collect();
        assert!(methods.contains(&&"get".to_string()));
        assert!(methods.contains(&&"post".to_string()));
    }

    #[test]
    fn test_scan_content_per_file_offsets_no_accumulation() {
        // Regression test: verify that scanning multiple files with the same SwcScanner
        // produces per-file byte offsets (not cumulative offsets).
        let scanner = SwcScanner::new();

        let file_a_content = "fetch('/api/a');";
        let file_b_content = "fetch('/api/b');";

        let result_a = scanner.scan_content(&PathBuf::from("a.ts"), file_a_content, &[], &[]);
        let result_b = scanner.scan_content(&PathBuf::from("b.ts"), file_b_content, &[], &[]);

        assert!(
            !result_a.candidates.is_empty(),
            "file a should have candidates"
        );
        assert!(
            !result_b.candidates.is_empty(),
            "file b should have candidates"
        );

        let span_a = (
            result_a.candidates[0].span_start,
            result_a.candidates[0].span_end,
        );
        let span_b = (
            result_b.candidates[0].span_start,
            result_b.candidates[0].span_end,
        );

        // Both files have the same content structure, so spans should be identical
        // (both start at offset 0-based within their own file).
        assert_eq!(
            span_a, span_b,
            "Spans should be identical for identically-structured files (per-file offsets). \
             Got a={:?}, b={:?}. If b is offset, SourceMap accumulation bug is present.",
            span_a, span_b
        );

        // Spans should be within the file size
        assert!(
            (span_b.1 as usize) <= file_b_content.len() + 1,
            "span_end {} should not exceed file size {}",
            span_b.1,
            file_b_content.len()
        );
    }

    fn decorator_routes(content: &str) -> Vec<(String, String, String, usize)> {
        let scanner = SwcScanner::new();
        let mut routes: Vec<(String, String, String, usize)> = scanner
            .decorator_routes(&PathBuf::from("controller.ts"), content)
            .routes
            .into_iter()
            .map(|route| (route.method, route.path, route.handler, route.line_number))
            .collect();
        routes.sort();
        routes
    }

    fn base_path_targets(content: &str) -> Vec<(String, bool, String)> {
        scan_test_content(content)
            .candidates
            .into_iter()
            .filter_map(|candidate| candidate.base_path_target)
            .map(|target| (target.base, target.base_reads_env, target.path))
            .collect()
    }

    /// carrick#732: the prefix on the class, the verb and the path on each
    /// method, and the line of the method's own name.
    #[test]
    fn a_decorated_class_declares_the_routes_its_decorators_state() {
        let content = r#"
import { Controller, Get, Post } from './framework';

@Controller('api/users')
export class UsersController {
  @Get()
  list() { return []; }

  @Get(':id')
  find() { return null; }

  @Post(':id/rename')
  rename() { return null; }

  helper() { return 1; }
}
"#;
        assert_eq!(
            decorator_routes(content),
            vec![
                (
                    "GET".to_string(),
                    "/api/users".to_string(),
                    "list".to_string(),
                    7
                ),
                (
                    "GET".to_string(),
                    "/api/users/:id".to_string(),
                    "find".to_string(),
                    10
                ),
                (
                    "POST".to_string(),
                    "/api/users/:id/rename".to_string(),
                    "rename".to_string(),
                    13
                ),
            ]
        );
    }

    fn decorator_reading(content: &str) -> DecoratorRouteReading {
        SwcScanner::new().decorator_routes(&PathBuf::from("controller.ts"), content)
    }

    #[test]
    fn an_array_of_literal_paths_is_one_route_per_path() {
        let content = r#"
import { Controller, Post } from "./framework";
@Controller("api")
class C {
  @Post(["/a", "/b"])
  hook() {}
}
"#;
        let reading = decorator_reading(content);
        let routes: Vec<(&str, &str, &str)> = reading
            .routes
            .iter()
            .map(|r| (r.method.as_str(), r.path.as_str(), r.handler.as_str()))
            .collect();
        assert_eq!(
            routes,
            vec![("POST", "/api/a", "hook"), ("POST", "/api/b", "hook")]
        );
        assert_eq!(reading.routes[0].span_start, reading.routes[1].span_start);
        assert_eq!(
            [reading.routes[0].array_index, reading.routes[1].array_index],
            [Some(0), Some(1)]
        );
        assert!(reading.unread.is_empty());
    }

    #[test]
    fn a_non_literal_array_element_is_unread_never_guessed() {
        let content = r#"
import { Controller, Post } from "./framework";
const NAME = "/x";
@Controller("api")
class C {
  @Post(["/a", NAME, ...more])
  hook() {}
}
"#;
        let reading = decorator_reading(content);
        let paths: Vec<&str> = reading.routes.iter().map(|r| r.path.as_str()).collect();
        assert_eq!(paths, vec!["/api/a"]);
        let lines: Vec<usize> = reading.unread.iter().map(|u| u.line_number).collect();
        assert_eq!(lines, vec![6, 6]);
        assert_eq!(reading.unread[0].decorator, "Post");
        let text = &content
            [reading.unread[0].span_start as usize - 1..reading.unread[0].span_end as usize - 1];
        assert_eq!(text, "NAME");
    }

    #[test]
    fn a_single_string_path_has_no_array_position() {
        let content = r#"
import { Controller, Post } from "./framework";
@Controller("api")
class C {
  @Post("/a")
  hook() {}
}
"#;
        let reading = decorator_reading(content);
        assert_eq!(reading.routes.len(), 1);
        assert_eq!(reading.routes[0].array_index, None);
        assert!(reading.unread.is_empty());
    }

    /// carrick#3422: a class decorator whose one argument is an object states
    /// its prefix in `path`; the other keys are not read here.
    #[test]
    fn object_form_controller_states_its_path_as_the_prefix() {
        let content = r#"
import { Controller, Get } from './framework';

@Controller({ path: 'orders', version: '2' })
export class OrdersController {
  @Get(':id')
  find() { return null; }
}

@Controller({ version: '1' })
export class RootController {
  @Get('ping')
  ping() { return 1; }
}
"#;
        let paths: Vec<String> = decorator_routes(content)
            .into_iter()
            .map(|(_, path, _, _)| path)
            .collect();
        assert_eq!(paths, vec!["/orders/:id".to_string(), "/ping".to_string()]);
    }

    /// carrick#3422: a template literal with no substitution is a string.
    #[test]
    fn no_substitution_template_prefix_and_path_read_as_literals() {
        let content = r#"
import { Controller, Get } from './framework';

@Controller(`reports`)
export class ReportsController {
  @Get(`daily`)
  daily() { return 1; }
}

@Controller({ path: `layouts` })
export class LayoutsController {
  @Get(`:id`)
  find() { return 1; }
}
"#;
        let paths: Vec<String> = decorator_routes(content)
            .into_iter()
            .map(|(_, path, _, _)| path)
            .collect();
        assert_eq!(
            paths,
            vec!["/layouts/:id".to_string(), "/reports/daily".to_string()]
        );
    }

    #[test]
    fn object_form_from_another_module_states_nothing() {
        let content = r#"
import { Get } from './framework';
import { Docs } from './docs';

@Docs({ path: 'x', version: '9' })
export class Documented {
  @Get('one')
  one() { return 1; }
}
"#;
        assert!(decorator_routes(content).is_empty());
    }

    #[test]
    fn object_form_path_that_is_not_a_literal_states_nothing() {
        let content = r#"
import { Controller, Get } from './framework';
const base = 'x';

@Controller({ path: base })
export class A { @Get('a') a() { return 1; } }

@Controller({ path: ['a', 'b'] })
export class B { @Get('b') b() { return 1; } }

@Controller({ path: `${base}/c` })
export class C { @Get('c') c() { return 1; } }

@Controller({ ...base })
export class D { @Get('d') d() { return 1; } }

@Controller({ [base]: 'e' })
export class E { @Get('e') e() { return 1; } }
"#;
        assert!(decorator_routes(content).is_empty());
    }

    /// carrick#745: the route also carries where its HANDLER declares itself
    /// and what that declaration says about a payload, because the row's own
    /// line is the method's NAME and its span is the whole member — neither of
    /// which resolves to the handler function on its own.
    #[test]
    fn a_decorated_route_carries_its_handler_declaration_and_payload_claim() {
        let content = r#"
import { Controller, Get, Post } from './framework';
import { Tag } from './docs';
import { User } from './types';

@Controller('api/users')
export class UsersController {
  @Tag('people')
  @Get()
  list(): User[] { return []; }

  @Post(':id/audit')
  audit(): Promise<void> { return Promise.resolve(); }

  @Get(':id')
  find() { return null; }
}
"#;
        let routes = SwcScanner::new()
            .decorator_routes(&PathBuf::from("controller.ts"), content)
            .routes;
        let stated: Vec<(&str, usize, usize, bool)> = routes
            .iter()
            .map(|route| {
                (
                    route.handler.as_str(),
                    route.line_number,
                    route.declaration_line,
                    route.returns_no_payload,
                )
            })
            .collect();
        assert_eq!(
            stated,
            vec![
                // Two decorators above the name: the declaration opens at the
                // first of them, three lines above the method's body.
                ("list", 10, 8, false),
                // `Promise<void>` is the async spelling of "no value", so the
                // route states no payload rather than publishing `void`.
                ("audit", 13, 12, true),
                // No annotation states nothing: the compiler answers.
                ("find", 16, 15, false),
            ]
        );
    }

    /// A decorator that is not named after an HTTP method states no route.
    #[test]
    fn only_a_verb_named_decorator_is_a_route() {
        // `@All()` is a real routing decorator and deliberately falls out: it
        // names no HTTP method, so there is no verb to index the route under.
        let content = r#"
import { Controller, All, Accept } from './framework';

@Controller('api/things')
export class ThingsController {
  @All()
  any() { return null; }

  @Accept('text/csv')
  csv() { return null; }
}
"#;
        assert!(decorator_routes(content).is_empty());
    }

    /// carrick#804, settling carrick#743: a routing decorator called with no
    /// argument states the EMPTY prefix, so the class's routes hang off the
    /// root. The verbs beside it are the corroboration; a class with none
    /// never reaches the rule.
    #[test]
    fn a_class_decorator_with_no_argument_states_the_empty_prefix() {
        let content = r#"
import { Controller, Get } from './framework';

@Controller()
export class ThingsController {
  @Get('thing')
  thing() { return null; }

  @Get()
  root() { return null; }
}
"#;
        assert_eq!(
            decorator_routes(content),
            vec![
                ("GET".to_string(), "/".to_string(), "root".to_string(), 10),
                (
                    "GET".to_string(),
                    "/thing".to_string(),
                    "thing".to_string(),
                    7
                ),
            ]
        );

        // Two argument-less decorators from the verbs' own module state two
        // prefixes, and nothing on the declaration says which one routes.
        let ambiguous = content
            .replace(
                "import { Controller, Get }",
                "import { Controller, Scoped, Get }",
            )
            .replace("@Controller()", "@Controller()\n@Scoped()");
        assert!(decorator_routes(&ambiguous).is_empty());

        // A class with no decorator of its own states no prefix, whatever its
        // methods carry: reading one there would make every undecorated class
        // a routing claim.
        let undecorated = content.replace("@Controller()\n", "");
        assert!(decorator_routes(&undecorated).is_empty());
    }

    /// carrick#804: a server-sent-events route is a GET whose response is a
    /// stream. `sse` is protocol vocabulary, so the decorator states a route
    /// and states the verb, without a package being named.
    #[test]
    fn a_server_sent_events_decorator_states_a_get_route() {
        let content = r#"
import { Controller, Sse } from './framework';

@Controller('realtime')
export class RealtimeController {
  @Sse('stream')
  stream() { return null; }
}
"#;
        assert_eq!(
            decorator_routes(content),
            vec![(
                "GET".to_string(),
                "/realtime/stream".to_string(),
                "stream".to_string(),
                7
            )]
        );
    }

    /// Two class decorators that both state a string: the routing one is the
    /// one imported from the same module as the verbs.
    #[test]
    fn a_second_class_decorator_is_broken_by_the_verb_decorators_module() {
        let content = r#"
import { Controller, Get } from './framework';
import { ApiTags } from './docs';

@ApiTags('people')
@Controller('api/users')
export class UsersController {
  @Get(':id')
  find() { return null; }
}
"#;
        assert_eq!(
            decorator_routes(content),
            vec![(
                "GET".to_string(),
                "/api/users/:id".to_string(),
                "find".to_string(),
                9
            )]
        );

        // Both from the same module: nothing singles one out, so the class
        // states two prefixes and no route is reported.
        let ambiguous = content.replace("from './docs'", "from './framework'");
        assert!(decorator_routes(&ambiguous).is_empty());

        // The trap the same-module rule exists for: the routing decorator
        // takes no argument, so the only string on the class is the
        // documentation tag's. Reading that string would serve `/people/:id`,
        // which nothing registers; reading the argument-less decorator from
        // the verbs' own module serves `/:id`, which is what the class
        // declares (carrick#804).
        let implicit_prefix = content.replace("@Controller('api/users')", "@Controller()");
        assert_eq!(
            decorator_routes(&implicit_prefix),
            vec![("GET".to_string(), "/:id".to_string(), "find".to_string(), 9)]
        );
    }

    /// carrick#733: a target written as an env-backed base plus a literal
    /// path, in either spelling.
    #[test]
    fn a_base_plus_path_target_is_read_off_the_call() {
        let template = r#"
const API_URL = process.env.API_URL || 'http://localhost:3001';
async function find(id: string) {
  return axios.get(`${API_URL}/api/users/${id}`);
}
"#;
        assert_eq!(
            base_path_targets(template),
            vec![("API_URL".to_string(), false, "/api/users/${id}".to_string())]
        );

        let concatenated = r#"
async function list() {
  return axios.get(API_URL + '/api/users');
}
"#;
        assert_eq!(
            base_path_targets(concatenated),
            vec![("API_URL".to_string(), false, "/api/users".to_string())]
        );

        let at_the_site = r#"
async function health() {
  return fetch(`${process.env.API_URL}/api/health`, { method: 'GET' });
}
"#;
        assert_eq!(
            base_path_targets(at_the_site),
            vec![(
                "process.env.API_URL".to_string(),
                true,
                "/api/health".to_string()
            )]
        );
    }

    /// carrick#1648: the binding a call's URL opens with is named only when it
    /// is the file's one declaration of that name, in every spelling the
    /// name-keyed base tables are read for.
    #[test]
    fn the_url_binding_is_named_only_where_the_file_declares_it_once() {
        let url_bindings = |content: &str| -> Vec<Option<String>> {
            scan_test_content(content)
                .candidates
                .into_iter()
                .map(|candidate| candidate.url_binding)
                .collect()
        };
        let sole = r#"
import { config } from './config';
const API = process.env.API_URL;
const answer = process.env.ANSWER_URL ?? 'http://localhost:7100/api/answer';
async function run(id: string) {
  await fetch(`${API}/users/${id}`, { method: 'GET' });
  await fetch(API + '/users', { method: 'POST' });
  await fetch(answer, { method: 'POST' });
  return fetch(config.url, { method: 'PUT' });
}
"#;
        assert_eq!(
            url_bindings(sole),
            vec![
                Some("API".to_string()),
                Some("API".to_string()),
                Some("answer".to_string()),
                Some("config".to_string()),
            ]
        );

        let shadowed = r#"
const API = process.env.API_URL;
async function outer() {
  return fetch(`${API}/users`, { method: 'GET' });
}
async function inner(internal: boolean) {
  if (internal) {
    const API = '/internal';
    return fetch(`${API}/users`, { method: 'POST' });
  }
}
async function global() {
  return fetch(`${process.env.API_URL}/users`, { method: 'GET' });
}
"#;
        assert_eq!(url_bindings(shadowed), vec![None, None, None]);
    }

    /// The shapes that state no base-plus-path: a bare literal, a target that
    /// states no path of its own (the whole-URL binding), and one whose text
    /// does not open with the base.
    #[test]
    fn a_target_that_is_not_a_base_plus_a_path_states_none() {
        for content in [
            "async function bare() { return axios.get('/api/users/1'); }",
            "async function whole() { return axios.get(`${url}`); }",
            "async function binding() { return axios.get(url); }",
            "async function origin() { return axios.get(`https://${host}/api/x`); }",
            "async function query() { return axios.get(`${API_URL}?q=1`); }",
        ] {
            assert!(
                base_path_targets(content).is_empty(),
                "expected no base-plus-path target in {content}"
            );
        }
    }

    #[test]
    fn test_detects_decorator_calls_for_nestjs_style() {
        // Regression for the gap verified in the carrick-cloud repo's docs/internal/framework-coverage.md §2.3:
        // prior to Move 2, decorator calls produced zero candidates because the
        // visitor only fired on member calls. After widening the scanner, a
        // @Controller('users') class with @Get/@Post/@Get(':id') methods must
        // produce non-zero candidates — the LLM decides which are routing
        // decorators via the Import Table.
        let content = r#"
import { Controller, Get, Post } from '@nestjs/common';

@Controller('users')
export class UsersController {
  @Get()
  findAll() { return []; }

  @Get(':id')
  findOne() { return null; }

  @Post()
  create() { return { id: 1 }; }
}
"#;

        let result = scan_test_content(content);
        assert!(
            !result.candidates.is_empty(),
            "NestJS controller should analyze"
        );

        // At least four decorator candidates (one Controller + three method decorators).
        let decorator_candidates: Vec<_> = result
            .candidates
            .iter()
            .filter(|c| {
                matches!(
                    c.callee_object.as_str(),
                    "Controller" | "Get" | "Post" | "Put" | "Patch" | "Delete"
                )
            })
            .collect();
        assert!(
            decorator_candidates.len() >= 4,
            "expected >=4 decorator candidates, got {}: {:?}",
            decorator_candidates.len(),
            decorator_candidates
                .iter()
                .map(|c| &c.callee_object)
                .collect::<Vec<_>>()
        );
    }

    #[test]
    fn test_detects_custom_router_names() {
        let content = r#"
const userRouter = createRouter();
const authRouter = createRouter();
const apiHandler = createHandler();

userRouter.get('/profile', getProfile);
authRouter.post('/login', login);
apiHandler.route('/data', handleData);
"#;

        let result = scan_test_content(content);
        assert!(!result.candidates.is_empty());

        // Should detect calls on userRouter, authRouter, apiHandler
        assert!(
            result.candidates.len() >= 3,
            "Should detect custom-named router calls"
        );
    }

    /// Gating proof for the pub/sub call-site Signal 7. The critical property is
    /// that the publish/subscribe shape is surfaced ONLY in files that import a
    /// messaging-client package, and that the shape-identical `socket.emit(...)`
    /// is never surfaced (socket.io is not a messaging client), so the gate has
    /// zero socket-skip / corpus-1 collateral.
    #[test]
    fn pubsub_candidate_surfacing_is_gated_by_messaging_client_import() {
        use std::fs;

        let fixtures = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");

        // --- Real NATS publisher fixture: `nc.publish(SUBJECT, ...)` with a
        //     const-string topic (`const SUBJECT = "user.registered"`). ---
        let publisher_path = fixtures.join("xrepo-corpus-2/analytics-worker/src/nats/publisher.ts");
        let publisher_src = fs::read_to_string(&publisher_path)
            .unwrap_or_else(|e| panic!("read {}: {}", publisher_path.display(), e));
        let publisher_scanner = SwcScanner::new();

        // Gated in (messaging_clients=["nats"]): the publish call is surfaced,
        // proving const-string topic resolution works (`SUBJECT` -> literal).
        let gated_in = publisher_scanner.scan_content(
            &publisher_path,
            &publisher_src,
            &[],
            &["nats".to_string()],
        );
        assert!(
            gated_in
                .candidates
                .iter()
                .any(|c| c.callee_property.as_deref() == Some("publish")),
            "gated in (messaging_clients=[nats]): nc.publish(SUBJECT,…) must be surfaced, got {:?}",
            gated_in.candidates
        );

        // Gated out (messaging_clients=[]): the file is inert — zero candidates.
        let gated_out = publisher_scanner.scan_content(&publisher_path, &publisher_src, &[], &[]);
        assert!(
            gated_out.candidates.is_empty(),
            "gated out (messaging_clients=[]): publisher file must surface 0 candidates, got {:?}",
            gated_out.candidates
        );

        // --- Real NATS subscriber fixture: `const sub = nc.subscribe("user.registered")`
        //     (variable initializer position, inline string literal). ---
        let subscriber_path =
            fixtures.join("xrepo-corpus-2/notifications-svc/src/nats/subscriber.ts");
        let subscriber_src = fs::read_to_string(&subscriber_path)
            .unwrap_or_else(|e| panic!("read {}: {}", subscriber_path.display(), e));
        let subscriber_scanner = SwcScanner::new();

        let sub_gated_in = subscriber_scanner.scan_content(
            &subscriber_path,
            &subscriber_src,
            &[],
            &["nats".to_string()],
        );
        assert!(
            sub_gated_in
                .candidates
                .iter()
                .any(|c| c.callee_property.as_deref() == Some("subscribe")),
            "gated in: const sub = nc.subscribe(\"…\") must be surfaced, got {:?}",
            sub_gated_in.candidates
        );

        let sub_gated_out =
            subscriber_scanner.scan_content(&subscriber_path, &subscriber_src, &[], &[]);
        assert!(
            sub_gated_out.candidates.is_empty(),
            "gated out: subscriber file must surface 0 candidates, got {:?}",
            sub_gated_out.candidates
        );

        // --- Socket gate exclusion: socket.io is NOT a messaging client, so even
        //     with messaging_clients=["nats"] set, `socket.emit('x', d)` (the
        //     shape-identical publish look-alike) must NOT be surfaced by
        //     Signal 7. This is the socket-skip invariant the ungated version
        //     broke. ---
        let socket_src = r#"
import { Server } from 'socket.io';
const io = new Server();
io.on('connection', (socket) => {
  socket.emit('payment:settled', { id: 1 });
});
"#;
        let socket_path = PathBuf::from("realtime.ts");
        let socket_scanner = SwcScanner::new();
        let socket_scan =
            socket_scanner.scan_content(&socket_path, socket_src, &[], &["nats".to_string()]);
        assert!(
            !socket_scan
                .candidates
                .iter()
                .any(|c| c.callee_property.as_deref() == Some("emit")),
            "socket.emit must NOT be surfaced — socket.io is not a messaging client, so the gate \
             excludes socket files even when messaging_clients=[nats], got {:?}",
            socket_scan.candidates
        );
    }

    /// carrick#317: a file that receives its messaging client by constructor
    /// injection or inheritance (`this.messenger` from a base class) has no
    /// gating import. Tier 2 of the Signal 7 gate surfaces its call sites by
    /// SHAPE — member calls literally named publish/subscribe with a stringish
    /// topic — while logger/socket/emit shapes stay inert.
    #[test]
    fn pubsub_shape_gate_surfaces_injected_messenger_without_import() {
        let src = r#"
import type { Messenger } from './types';

declare const logger: { info: (m: string) => void };
declare const socket: { emit: (e: string, p: unknown) => void };

export class NetworkMonitor {
  constructor(private readonly messenger: Messenger) {}

  notifyDegraded(url: string): void {
    this.messenger.publish('NetworkController:rpcEndpointDegraded', { url });
  }

  watch(handler: (payload: unknown) => void): void {
    this.messenger.subscribe('NetworkController:networkDidChange', handler);
  }

  log(): void {
    logger.info('a plain log line');
    socket.emit('user:connected', { id: 1 });
  }
}
"#;
        let scanner = SwcScanner::new();

        // Repo-level clients detected; this file imports none of them.
        let result = scanner.scan_content(
            &PathBuf::from("network-monitor.ts"),
            src,
            &[],
            &["@metamask/messenger".to_string()],
        );
        let props: Vec<&str> = result
            .candidates
            .iter()
            .filter_map(|c| c.callee_property.as_deref())
            .collect();
        assert!(
            props.contains(&"publish"),
            "shape gate must surface the injected messenger publish, got {props:?}"
        );
        assert!(
            props.contains(&"subscribe"),
            "shape gate must surface the injected messenger subscribe, got {props:?}"
        );
        assert!(
            !props.contains(&"info") && !props.contains(&"emit"),
            "logger.info / socket.emit must stay inert under the shape gate, got {props:?}"
        );

        // Empty messaging_clients: both tiers off, file fully inert.
        let inert = scanner.scan_content(&PathBuf::from("network-monitor.ts"), src, &[], &[]);
        assert!(
            inert.candidates.is_empty(),
            "with no detected messaging clients the file must surface 0 candidates, got {:?}",
            inert.candidates
        );
    }

    /// carrick#387: a payload-less publish/subscribe with a deterministically
    /// resolvable topic is a structural fact — emit it as an anchor op so an
    /// LLM extraction omission cannot lose the operation. The template-literal
    /// case (`` this.messenger.publish(`${name}:started`) `` with
    /// `export const name = '...'`) is the measured 4/20 recall gap.
    #[test]
    fn pubsub_anchor_ops_resolve_template_and_literal_topics() {
        use crate::operation::PubsubRole;

        let src = r#"
export const name = 'PollController';
const CHANNEL = 'jobs.retry';
export class PollController {
  start() {
    this.messenger.publish(`${name}:pollingStarted`);
  }
  stop() {
    this.messenger.publish('PollController:stopped');
  }
  listen() {
    const sub = this.messenger.subscribe(CHANNEL);
  }
}
"#;
        let scanner = SwcScanner::new();
        let result = scanner.scan_content(
            &PathBuf::from("poll.ts"),
            src,
            &[],
            &["fakebus".to_string()],
        );
        let ops = &result.pubsub_anchor_ops;
        assert_eq!(ops.len(), 3, "expected 3 anchor ops, got {ops:?}");
        assert!(
            ops.iter()
                .any(|op| op.topic == "PollController:pollingStarted"
                    && op.role == PubsubRole::Publisher
                    && op.line_number == 6),
            "template topic with exported same-file const must resolve, got {ops:?}"
        );
        assert!(
            ops.iter().any(|op| op.topic == "PollController:stopped"
                && op.role == PubsubRole::Publisher
                && op.line_number == 9),
            "inline string-literal topic must resolve, got {ops:?}"
        );
        assert!(
            ops.iter().any(|op| op.topic == "jobs.retry"
                && op.role == PubsubRole::Subscriber
                && op.line_number == 12),
            "const-ref topic in initializer position must resolve, got {ops:?}"
        );
    }

    /// carrick#1626: a pub/sub call written across lines sits on the line of
    /// its method name, not the line its receiver chain
    /// starts on, so a row and anything joined to it by line name the call.
    #[test]
    fn pubsub_anchor_ops_sit_on_the_method_line() {
        use crate::operation::PubsubRole;

        let src = r#"
import { connect } from "fakebus";
const client = connect();
export async function start() {
  await client
    .subscribe("feed.updated");
  client
    .publish(
      "feed.refreshed",
    );
}
"#;
        let scanner = SwcScanner::new();
        let result = scanner.scan_content(
            &PathBuf::from("feed.ts"),
            src,
            &[],
            &["fakebus".to_string()],
        );
        let mut ops: Vec<(String, PubsubRole, usize)> = result
            .pubsub_anchor_ops
            .iter()
            .map(|op| (op.topic.clone(), op.role, op.line_number))
            .collect();
        ops.sort_by_key(|op| op.2);
        assert_eq!(
            ops,
            vec![
                ("feed.updated".to_string(), PubsubRole::Subscriber, 6),
                ("feed.refreshed".to_string(), PubsubRole::Publisher, 8),
            ]
        );
    }

    /// The anchor path only asserts what is structurally certain: gated off with
    /// no detected messaging clients; never for payload-carrying calls (those
    /// stay LLM-owned so the type-capture path is undisturbed); never for
    /// unresolvable or non-publish/subscribe-named calls; never in nested
    /// (non-statement/initializer) positions.
    #[test]
    fn pubsub_anchor_ops_stay_inert_outside_the_guarded_shape() {
        let src = r#"
export const name = 'PollController';
import { bus } from 'fakebus';
function localTopic(): string { return 'x'; }
export function run(payload: object, dynamic: string) {
  bus.publish('with.payload', payload);
  bus.publish(`${dynamic}:started`);
  bus.emit('not.protocol.vocab');
  wrap(bus.publish('nested.position'));
  bus.publish(localTopic());
}
"#;
        let scanner = SwcScanner::new();
        let gated_in = scanner.scan_content(
            &PathBuf::from("guarded.ts"),
            src,
            &[],
            &["fakebus".to_string()],
        );
        assert!(
            gated_in.pubsub_anchor_ops.is_empty(),
            "payload-carrying / unresolvable / nested / non-vocab calls must not anchor, got {:?}",
            gated_in.pubsub_anchor_ops
        );

        // Gate off entirely: no messaging clients detected.
        let no_payload_src = r#"
import { bus } from 'fakebus';
bus.publish('plain.topic');
"#;
        let gated_out =
            scanner.scan_content(&PathBuf::from("guarded.ts"), no_payload_src, &[], &[]);
        assert!(
            gated_out.pubsub_anchor_ops.is_empty(),
            "empty messaging_clients must keep the anchor path inert, got {:?}",
            gated_out.pubsub_anchor_ops
        );
    }

    /// carrick#402 shape a, on the exact corpus-2 file that flaked (kafkajs
    /// `await consumer.subscribe({ topic: TOPIC, fromBeginning: false })` with
    /// a const-ref topic): the site must surface as a candidate AND emit a
    /// payload-less subscriber anchor op, so an LLM extraction miss is
    /// backfilled deterministically. With no detected messaging clients the
    /// file stays fully inert.
    #[test]
    fn kafkajs_object_literal_subscribe_is_candidate_and_anchor() {
        use crate::operation::PubsubRole;
        use std::fs;

        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/xrepo-corpus-2/notifications-svc/src/kafka/consumer.ts");
        let src =
            fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {}: {}", path.display(), e));
        let scanner = SwcScanner::new();

        let gated_in = scanner.scan_content(&path, &src, &[], &["kafkajs".to_string()]);
        assert!(
            gated_in
                .candidates
                .iter()
                .any(|c| c.callee_property.as_deref() == Some("subscribe")),
            "awaited consumer.subscribe({{ topic }}) must surface as a candidate, got {:?}",
            gated_in.candidates
        );
        let ops = &gated_in.pubsub_anchor_ops;
        assert_eq!(
            ops.len(),
            1,
            "expected exactly the subscribe anchor, got {ops:?}"
        );
        let op = &ops[0];
        assert_eq!(op.topic, "order.placed");
        assert_eq!(op.role, PubsubRole::Subscriber);
        assert_eq!(
            (op.handler_param.as_deref(), op.handler_param_line),
            (None, None),
            "options-object subscribe registers its handler elsewhere; the anchor must be payload-less"
        );

        let gated_out = scanner.scan_content(&path, &src, &[], &[]);
        assert!(
            gated_out.pubsub_anchor_ops.is_empty(),
            "empty messaging_clients must keep the kafkajs file anchor-inert, got {:?}",
            gated_out.pubsub_anchor_ops
        );
    }

    /// carrick#402 shape a: `subscribe({ topics: ['a','b'] })` anchors every
    /// resolvable topic; a vocabulary key on a NON-vocabulary method
    /// (`configure({ topic })`), the handler-registration object
    /// (`run({ eachMessage })`), and a `publish({ topic, ... })` options
    /// object (whose sibling property may be the payload — Copilot review on
    /// #409) stay anchor-inert. The publish object shape still surfaces as a
    /// candidate so the LLM owns the site.
    #[test]
    fn object_literal_topics_array_anchors_each_topic() {
        use crate::operation::PubsubRole;

        let src = r#"
import { Kafka } from 'fakekafka';
const consumer = new Kafka({ brokers: [] }).consumer({ groupId: 'g' });
declare const bus: { publish: (opts: object) => void };
export async function start(): Promise<void> {
  await consumer.subscribe({ topics: ['order.created', 'order.cancelled'], fromBeginning: true });
  await consumer.configure({ topic: 'not.a.subscription' });
  await consumer.run({ eachMessage: async () => {} });
  bus.publish({ topic: 'order.audited', payload: { id: 1 } });
}
"#;
        let scanner = SwcScanner::new();
        let result = scanner.scan_content(
            &PathBuf::from("consumer.ts"),
            src,
            &[],
            &["fakekafka".to_string()],
        );
        let ops = &result.pubsub_anchor_ops;
        assert_eq!(
            ops.len(),
            2,
            "expected one anchor per topics[] entry and nothing else, got {ops:?}"
        );
        for topic in ["order.created", "order.cancelled"] {
            assert!(
                ops.iter()
                    .any(|op| op.topic == topic && op.role == PubsubRole::Subscriber),
                "topics[] entry {topic} must anchor, got {ops:?}"
            );
        }
        assert!(
            result
                .candidates
                .iter()
                .any(|c| c.callee_property.as_deref() == Some("publish")),
            "publish({{ topic }}) must still surface as a candidate, got {:?}",
            result.candidates
        );
    }

    /// Old-path row N20 deleted: `new X("queue", fn)` is no subscriber
    /// candidate and no anchor op because `X` is imported from a detected
    /// messaging package. A construction is a site through discovery, which
    /// reads the queue name at the construction and forces it (proved by
    /// `request_summary::discovery::tests::
    /// a_queue_opened_in_a_constructor_chain_is_a_site`).
    #[test]
    fn a_queue_construction_raises_no_candidate_from_the_import_list() {
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/xrepo-corpus-3/fulfillment-worker/src/worker.ts");
        let src = std::fs::read_to_string(&path)
            .unwrap_or_else(|e| panic!("read {}: {}", path.display(), e));
        let result = SwcScanner::new().scan_content(&path, &src, &[], &["bullmq".to_string()]);
        assert!(
            !result
                .candidates
                .iter()
                .any(|c| c.callee_object == "Worker"),
            "a construction from a listed package is no candidate: {:?}",
            result.candidates
        );
        assert!(
            result.pubsub_anchor_ops.is_empty(),
            "a construction anchors no op: {:?}",
            result.pubsub_anchor_ops
        );
    }

    /// carrick#402 shape c: two-arg `subscribe("topic", handler)` with an
    /// INLINE function anchors and records the handler's first param (simple
    /// identifier only) as the FunctionParam payload locator; a destructured
    /// param anchors payload-less; a function REFERENCE second arg (could be
    /// an options object) does not anchor at all.
    #[test]
    fn two_arg_subscribe_records_inline_handler_param() {
        use crate::operation::PubsubRole;

        let src = r#"
import { bus } from 'fakebus';
declare function handlerRef(msg: unknown): void;
bus.subscribe('user.created', (msg) => { console.log(msg); });
bus.subscribe('user.updated', function (payload: { id: string }) { void payload; });
bus.subscribe('user.enriched', ({ data }) => { void data; });
bus.subscribe('user.deleted', handlerRef);
"#;
        let scanner = SwcScanner::new();
        let result = scanner.scan_content(
            &PathBuf::from("subscriber.ts"),
            src,
            &[],
            &["fakebus".to_string()],
        );
        let ops = &result.pubsub_anchor_ops;
        assert_eq!(
            ops.len(),
            3,
            "expected the three inline-handler anchors, got {ops:?}"
        );
        assert!(
            ops.iter().any(|op| op.topic == "user.created"
                && op.role == PubsubRole::Subscriber
                && op.handler_param.as_deref() == Some("msg")
                && op.handler_param_line == Some(4)),
            "arrow handler's ident param must be recorded, got {ops:?}"
        );
        assert!(
            ops.iter()
                .any(|op| op.topic == "user.updated"
                    && op.handler_param.as_deref() == Some("payload")),
            "function-expression handler's typed ident param must be recorded, got {ops:?}"
        );
        assert!(
            ops.iter()
                .any(|op| op.topic == "user.enriched" && op.handler_param.is_none()),
            "destructured handler param must anchor payload-less, got {ops:?}"
        );
        assert!(
            !ops.iter().any(|op| op.topic == "user.deleted"),
            "a function-reference second arg must not anchor, got {ops:?}"
        );
    }

    /// carrick#655: a receiver reached off `this` is named by its chain, so
    /// `this.options.client.getEnvironmentVariables(ref)` raises a candidate
    /// the way `projectClient.client.getEnvironmentVariables(ref)` does. A
    /// chain that ends in nothing api-shaped still raises none.
    #[test]
    fn a_receiver_reached_off_this_is_named_by_its_chain() {
        let content = r#"
class Supervisor {
  constructor(private readonly options: { client: ApiClient; store: Map<string, string> }) {}

  async sync(ref: string) {
    const env = await this.options.client.getEnvironmentVariables(ref);
    const cached = this.options.store.lookup(ref);
    return [env, cached];
  }
}
"#;
        let result = scan_test_content(content);
        let client_site = result
            .candidates
            .iter()
            .find(|c| c.callee_property.as_deref() == Some("getEnvironmentVariables"))
            .expect("the call through the client field must raise a candidate");
        assert_eq!(client_site.callee_object, "this.options.client");
        assert!(
            !result
                .candidates
                .iter()
                .any(|c| c.callee_property.as_deref() == Some("lookup")),
            "a chain naming nothing api-shaped raises no candidate: {:?}",
            result.candidates
        );
    }
}
