//! The pair packet's spans: what a reader of one pair part is shown, and the
//! two hashes that say whether an answer about it still holds (pair judge,
//! ticket PJ-S1).
//!
//! This is the one answerer of "what does the packet show". The scan lists
//! the spans in the pair queue ([`super::pair_queue`]); the runner reads the
//! files and lays them out. A later run asks the same function whether a kept
//! answer's packet is unchanged, so the scanner never builds packet text.

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::OnceLock;

use regex::Regex;
use serde::{Deserialize, Serialize};
use swc_common::{FileName, SourceMap, Spanned, errors::Handler, sync::Lrc};
use swc_ecma_ast::{
    ArrowExpr, CallExpr, Callee, ClassMethod, ClassProp, DefaultDecl, ExportDefaultDecl,
    ExportSpecifier, Expr, FnDecl, FnExpr, GetterProp, ImportSpecifier, KeyValueProp, MemberExpr,
    MemberProp, MethodKind, MethodProp, ModuleDecl, ModuleExportName, ModuleItem, OptCall, Pat,
    PrivateMethod, PrivateProp, PropName, Str, Tpl, TsEnumDecl, TsInterfaceDecl, TsTypeAliasDecl,
    VarDecl,
};
use swc_ecma_visit::{Visit, VisitWith};

use super::type_queue::{holder_definition, service_id};
use crate::analyzer::PairCheckOutcome;
use crate::cloud_storage::{CloudRepoData, ManifestTypeKind};
use crate::import_bindings::BindingResolver;
use crate::operation::OperationKey;
use crate::workspace_resolver::WorkspaceIndex;

/// The preimage tag of [`packet_sha256`].
pub(crate) const PACKET_TAG: &str = "pair-packet/1";

/// The preimage tag of [`stale_key`].
pub(crate) const STALE_TAG: &str = "pair-stale/1";

/// What a span is for.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub(crate) enum SpanRole {
    Call,
    Helper,
    Route,
    Type,
}

impl SpanRole {
    pub(crate) fn word(self) -> &'static str {
        match self {
            SpanRole::Call => "call",
            SpanRole::Helper => "helper",
            SpanRole::Route => "route",
            SpanRole::Type => "type",
        }
    }
}

/// Which end a type span belongs to.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub(crate) enum TypeSide {
    Consumer,
    Producer,
}

impl TypeSide {
    pub(crate) fn word(self) -> &'static str {
        match self {
            TypeSide::Consumer => "consumer",
            TypeSide::Producer => "producer",
        }
    }
}

/// One span of source the packet shows. `start` and `end` are 1-based and
/// inclusive; `mark` is the line the question is about (the call span only).
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub(crate) struct PacketSpan {
    pub role: SpanRole,
    /// A type span's end. Named `side` on the wire because `end` is the last
    /// line (the plan's example repeats the key).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub side: Option<TypeSide>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    pub file: String,
    pub start: u32,
    pub end: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mark: Option<u32>,
    /// sha256 of the span's lines joined by `\n`, with no line numbers.
    pub sha256: String,
    /// The sibling repository the span was read from, when the other end of
    /// the pair is in another repository ([`SiblingCheckouts`]). Absent for
    /// a span of this checkout.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repo: Option<String>,
}

/// The tag of a sibling checkouts file.
pub(crate) const SIBLINGS_VERSION: &str = "carrick.sibling-checkouts/1";

/// Names the file the runner writes when it has fetched the project's other
/// repositories beside this checkout, each at the commit its index was made
/// at.
pub(crate) const SIBLINGS_ENV: &str = "CARRICK_SIBLING_CHECKOUTS";

/// One sibling repository's checkout.
#[derive(Deserialize, Debug, Clone, PartialEq, Eq)]
pub(crate) struct SiblingCheckout {
    pub repo_name: String,
    pub commit: String,
    pub path: PathBuf,
}

#[derive(Deserialize)]
struct SiblingsFile {
    version: String,
    #[serde(default)]
    checkouts: Vec<SiblingCheckout>,
}

/// The other repositories of the project that this run holds on disk. An end
/// of a pair in one of them is read there, but only when the checkout is at
/// the commit the end's blob was indexed at: the blob's lines name that
/// commit's code.
#[derive(Debug, Clone, Default)]
pub(crate) struct SiblingCheckouts {
    by_repo: HashMap<String, SiblingCheckout>,
}

impl SiblingCheckouts {
    pub(crate) fn new(checkouts: Vec<SiblingCheckout>) -> Self {
        Self {
            by_repo: checkouts
                .into_iter()
                .map(|c| (c.repo_name.clone(), c))
                .collect(),
        }
    }

    /// The checkouts the file [`SIBLINGS_ENV`] names; none when the variable
    /// is unset or the file does not read.
    pub(crate) fn from_env() -> Self {
        let Some(path) = std::env::var_os(SIBLINGS_ENV) else {
            return Self::default();
        };
        let read = std::fs::read_to_string(&path)
            .map_err(|e| e.to_string())
            .and_then(|text| {
                serde_json::from_str::<SiblingsFile>(&text).map_err(|e| e.to_string())
            });
        match read {
            Ok(file) if file.version == SIBLINGS_VERSION => Self::new(file.checkouts),
            Ok(file) => {
                tracing::warn!(
                    "sibling checkouts: version {} is not {SIBLINGS_VERSION}; none used",
                    file.version
                );
                Self::default()
            }
            Err(e) => {
                tracing::warn!("sibling checkouts: the file could not be read ({e}); none used");
                Self::default()
            }
        }
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.by_repo.is_empty()
    }

    /// The checkout that holds `repo`'s code at its indexed commit.
    pub(crate) fn of(&self, repo: &CloudRepoData) -> Option<&SiblingCheckout> {
        self.by_repo
            .get(&repo.repo_name)
            .filter(|c| c.commit == repo.commit_hash && repo.dirty != Some(true))
    }
}

/// Every span of one pair part's packet, in the order the packet shows them:
/// the call, its helpers, the route, then the consumer's types and the
/// producer's.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PacketSpans {
    pub pair_id: String,
    /// `request` or `response`.
    pub part: String,
    pub spans: Vec<PacketSpan>,
    /// The call's holder as [`stale_key`] reads it.
    pub call_holder: String,
    /// The characters of every span's text, before the runner cuts any.
    pub pre_cut_chars: usize,
    /// Each end's own hash, when the other end was read in a sibling
    /// checkout: a run that holds only one end re-reads that one.
    pub ends: Option<EndHashes>,
}

/// The preimage tag of one end's hash.
pub(crate) const END_TAG: &str = "pair-end/1";

/// The hash of each end of a pair whose ends are in two repositories, over
/// the same rows as [`packet_sha256`] for that end's spans alone. Kept on the
/// answer by the scanner (contract F-A), never written by the runner.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct EndHashes {
    pub consumer: String,
    pub producer: String,
    /// The commit of the producer's blob the route was read at (its sibling
    /// checkout's commit). A run that holds only the call cannot re-read the
    /// route, so an answer is stale there once the producer's blob names
    /// another commit (carrick#5657). Absent on an answer kept before it was
    /// written, which reads as before.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub producer_commit: Option<String>,
}

impl EndHashes {
    pub(crate) fn of(&self, side: TypeSide) -> &str {
        match side {
            TypeSide::Consumer => &self.consumer,
            TypeSide::Producer => &self.producer,
        }
    }
}

/// One end of a packet as read, before the two ends are joined.
struct EndRead {
    /// The call and its helpers, or the code that registers the operation.
    spans: Vec<PacketSpan>,
    /// The types the end names, in order, each with its span when it read.
    types: Vec<(Spot, Option<(PacketSpan, usize)>)>,
    chars: usize,
    call_holder: String,
    /// The sibling repository the end was read in.
    repo: Option<String>,
}

impl EndRead {
    /// The end's spans as the joined packet shows them, types once each.
    fn end_spans(&self) -> Vec<PacketSpan> {
        let mut shown: HashSet<(&str, u32)> = HashSet::new();
        let mut out = self.spans.clone();
        for (spot, span) in &self.types {
            if !shown.insert((spot.file.as_str(), spot.start)) {
                continue;
            }
            if let Some((span, _)) = span {
                out.push(span.clone());
            }
        }
        out
    }
}

fn part_of(outcome: &PairCheckOutcome) -> &'static str {
    match outcome.type_kind {
        ManifestTypeKind::Request => "request",
        ManifestTypeKind::Response => "response",
    }
}

/// One packet row of the hash preimage. A span read in a sibling repository
/// names it; a span of this checkout has the row it always had.
fn hash_row(s: &PacketSpan, with_repo: bool) -> serde_json::Value {
    let mut row = serde_json::json!([
        s.role.word(),
        s.file,
        s.name,
        s.side.map(TypeSide::word),
        s.sha256,
        s.mark.map(|m| m.saturating_sub(s.start)),
    ]);
    if with_repo && let (Some(repo), Some(items)) = (&s.repo, row.as_array_mut()) {
        items.push(serde_json::Value::String(repo.clone()));
    }
    row
}

/// sha256 over `["pair-end/1", pair_id, part, side, rows]`. A row does not
/// name its repository: each end is hashed where it lives, so a run reading
/// it in its own checkout and one reading it as a sibling agree.
fn end_hash(pair_id: &str, part: &str, side: TypeSide, spans: &[PacketSpan]) -> String {
    let rows: Vec<serde_json::Value> = spans.iter().map(|s| hash_row(s, false)).collect();
    let preimage = serde_json::json!([END_TAG, pair_id, part, side.word(), rows]);
    super::type_queue::sha256_hex(&preimage.to_string())
}

/// Why a pair part has no packet.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum NotListed {
    /// An end is in a service this checkout does not hold.
    OtherCheckout,
    /// The route's code could not be placed.
    NoRouteSpan,
    /// The call's file could not be read.
    Unreadable,
}

/// The call's holder is shown whole up to this many lines.
const CALL_WHOLE_LINES: u32 = 161;
/// A longer holder is cut to this many lines either side of the call.
const CALL_RADIUS: u32 = 60;
/// Lines either side of a call that no function holds.
const LOOSE_RADIUS: u32 = 25;
/// Helper bodies a packet shows, at most.
const MAX_HELPERS: usize = 2;
/// A helper body is cut to this many lines from its first.
const MAX_HELPER_LINES: u32 = 120;
/// The route's span is cut to this many lines.
const MAX_ROUTE_LINES: u32 = 250;
/// The call holding the route's path is cut to this many lines (the kit's
/// `start + 150`).
const MAX_PATH_CALL_LINES: u32 = 151;
/// A type declaration is cut to this many lines.
const MAX_TYPE_LINES: u32 = 80;
/// Characters of type text per end.
const MAX_TYPE_CHARS: usize = 9_000;
/// How many declarations deep a name is followed.
const TYPE_DEPTH: u32 = 2;
/// Re-export hops followed from an import to its declaration.
const MAX_REEXPORT_HOPS: usize = 8;
/// Files searched for a name that is neither in its file nor imported.
const MAX_FILES_SEARCHED: usize = 12;

/// Callee names that are the language's and the platform's own, never a
/// helper the code declares: the kit's skip list less the names of one
/// project's own fetch helpers, which [`Spanner::senders`] replaces.
const NOT_HELPERS: [&str; 58] = [
    "fetch",
    "json",
    "then",
    "catch",
    "stringify",
    "parse",
    "safeParse",
    "toString",
    "push",
    "map",
    "filter",
    "log",
    "debug",
    "info",
    "warn",
    "error",
    "set",
    "get",
    "has",
    "resolve",
    "reject",
    "assign",
    "keys",
    "entries",
    "values",
    "from",
    "join",
    "split",
    "slice",
    "includes",
    "find",
    "some",
    "every",
    "reduce",
    "forEach",
    "now",
    "encodeURIComponent",
    "URL",
    "URLSearchParams",
    "Headers",
    "String",
    "Number",
    "Boolean",
    "Promise",
    "setTimeout",
    "await",
    "text",
    "append",
    "toISOString",
    "Date",
    "trim",
    "replace",
    "startsWith",
    "endsWith",
    "concat",
    "apply",
    "call",
    "bind",
];

/// Names the kit never treats as the code's own types.
const BUILT_INS: [&str; 55] = [
    "Promise",
    "Array",
    "Record",
    "Partial",
    "Omit",
    "Pick",
    "Response",
    "Request",
    "Error",
    "Date",
    "String",
    "Number",
    "Boolean",
    "Object",
    "JSON",
    "Map",
    "Set",
    "URL",
    "URLSearchParams",
    "Headers",
    "ReadonlyArray",
    "Readonly",
    "Required",
    "ReturnType",
    "Awaited",
    "Parameters",
    "NonNullable",
    "Exclude",
    "Extract",
    "InstanceType",
    "TypeError",
    "Buffer",
    "AbortController",
    "AbortSignal",
    "FormData",
    "Blob",
    "ReadableStream",
    "Uint8Array",
    "Math",
    "Symbol",
    "BigInt",
    "Infinity",
    "NaN",
    "Infer",
    "TypeOf",
    "ZodType",
    "ZodSchema",
    "ApiError",
    "GET",
    "POST",
    "PUT",
    "DELETE",
    "PATCH",
    "HEAD",
    "OPTIONS",
];

/// The identifiers of `text` that look like type names, after comments and
/// strings are blanked, minus the built-ins, in first-seen order.
fn type_names(text: &str) -> Vec<String> {
    static BLOCK: OnceLock<Regex> = OnceLock::new();
    static LINE: OnceLock<Regex> = OnceLock::new();
    static STRINGS: OnceLock<Regex> = OnceLock::new();
    static NAME: OnceLock<Regex> = OnceLock::new();
    let block = BLOCK.get_or_init(|| Regex::new(r"(?s)/\*.*?\*/").unwrap());
    let line = LINE.get_or_init(|| Regex::new(r"(?m)//.*$").unwrap());
    let strings = STRINGS.get_or_init(|| {
        Regex::new(r#"(?s)`(?:\\.|[^`\\])*`|"(?:\\.|[^"\\])*"|'(?:\\.|[^'\\])*'"#).unwrap()
    });
    let name = NAME.get_or_init(|| Regex::new(r"\b[A-Z][A-Za-z0-9_]{2,}\b").unwrap());
    let text = block.replace_all(text, " ");
    let text = line.replace_all(&text, " ");
    let text = strings.replace_all(&text, "\"\"");
    let mut seen = HashSet::new();
    name.find_iter(&text)
        .map(|m| m.as_str())
        .filter(|n| !BUILT_INS.contains(n))
        .filter(|n| seen.insert(*n))
        .map(str::to_string)
        .collect()
}

/// A declaration's name and lines.
#[derive(Debug, Clone)]
struct DeclAt {
    name: String,
    start: u32,
    end: u32,
}

/// A function the source writes: an arrow or function expression, a
/// function or method declaration, or a getter.
#[derive(Debug, Clone)]
struct FnAt {
    /// The name it is declared by, when it is declared by one.
    name: Option<String>,
    /// A function or method declaration, or a function value that is the
    /// whole initialiser of a variable, a property or a class field: the kit's
    /// "named" holder. Its lines are the declaration's.
    named: bool,
    /// A declaration with a body that a call can name: a function or method
    /// declaration, or a variable or class field holding a function. Its
    /// lines run from the statement's first line.
    declares: bool,
    start: u32,
    end: u32,
}

/// A call expression: the name it calls (the identifier, or the member's
/// last name) and its first and last line.
#[derive(Debug, Clone)]
struct CallAt {
    name: String,
    start: u32,
    end: u32,
}

/// One file's declarations, functions, calls and imports.
#[derive(Debug, Default)]
struct Parsed {
    /// Type declarations anywhere in the file: `type`, `interface`, `enum`,
    /// and a `const` or `let` that holds a schema value.
    decls: Vec<DeclAt>,
    fns: Vec<FnAt>,
    /// In source order, an outer call before the calls inside it.
    calls: Vec<CallAt>,
    /// Local name -> (module specifier, name exported there).
    imports: HashMap<String, (String, String)>,
    /// `export { A as B } from "m"`: exported name -> (specifier, name in m).
    reexports: HashMap<String, (String, String)>,
    /// `export * from "m"`.
    stars: Vec<String>,
}

/// A place in a file, with the name it was found by.
#[derive(Debug, Clone)]
struct Spot {
    file: String,
    start: u32,
    end: u32,
    name: Option<String>,
}

/// Whether a variable's initialiser makes it a type name's declaration: a
/// call or member read (a schema built by any library), or a bare name that
/// starts upper case (one schema given a second name).
fn holds_schema(init: &Expr) -> bool {
    match crate::graphql_document_sites::unwrap_expression(init) {
        Expr::Call(_) | Expr::Member(_) => true,
        Expr::Ident(id) => id.sym.starts_with(|c: char| c.is_ascii_uppercase()),
        _ => false,
    }
}

fn prop_name(key: &PropName) -> Option<String> {
    match key {
        PropName::Ident(i) => Some(i.sym.to_string()),
        PropName::Str(s) => Some(s.value.to_string_lossy().into_owned()),
        _ => None,
    }
}

/// A function value with nothing around it (`const f = () => {}`, not
/// `const f = wrap(() => {})`).
fn is_function_value(expr: &Expr) -> bool {
    matches!(expr, Expr::Arrow(_) | Expr::Fn(_))
}

/// The name a call calls: `f(…)` is `f`, `a.b.f(…)` is `f`.
fn callee_name(callee: &Expr) -> Option<String> {
    match callee {
        Expr::Ident(i) => Some(i.sym.to_string()),
        Expr::Member(MemberExpr { prop, .. }) => match prop {
            MemberProp::Ident(i) => Some(i.sym.to_string()),
            MemberProp::PrivateName(p) => Some(format!("#{}", p.name)),
            MemberProp::Computed(_) => None,
        },
        _ => None,
    }
}

/// Walks one file for [`Parsed`]'s declarations, functions and calls.
struct Collector<'a> {
    source_map: &'a SourceMap,
    out: &'a mut Parsed,
}

impl Collector<'_> {
    fn line(&self, at: swc_common::BytePos) -> u32 {
        self.source_map.lookup_char_pos(at).line as u32
    }

    fn function(
        &mut self,
        name: Option<String>,
        named: bool,
        declares: bool,
        span: swc_common::Span,
    ) {
        let (start, end) = (self.line(span.lo), self.line(span.hi));
        self.out.fns.push(FnAt {
            name,
            named,
            declares,
            start,
            end,
        });
    }

    fn type_decl(&mut self, name: String, span: swc_common::Span) {
        let (start, end) = (self.line(span.lo), self.line(span.hi));
        self.out.decls.push(DeclAt { name, start, end });
    }
}

impl Visit for Collector<'_> {
    fn visit_fn_decl(&mut self, decl: &FnDecl) {
        let declares = decl.function.body.is_some();
        self.function(
            Some(decl.ident.sym.to_string()),
            true,
            declares,
            decl.function.span,
        );
        decl.visit_children_with(self);
    }

    fn visit_export_default_decl(&mut self, decl: &ExportDefaultDecl) {
        // `export default function name() {}` is a declaration, not a value.
        if let DefaultDecl::Fn(f) = &decl.decl {
            let declares = f.function.body.is_some();
            let name = f.ident.as_ref().map(|i| i.sym.to_string());
            self.function(name, true, declares, decl.span);
            f.function.visit_children_with(self);
            return;
        }
        decl.visit_children_with(self);
    }

    fn visit_class_method(&mut self, method: &ClassMethod) {
        match method.kind {
            MethodKind::Method => {
                let declares = method.function.body.is_some();
                self.function(prop_name(&method.key), true, declares, method.span);
            }
            MethodKind::Getter => self.function(None, false, false, method.span),
            MethodKind::Setter => {}
        }
        method.visit_children_with(self);
    }

    fn visit_private_method(&mut self, method: &PrivateMethod) {
        match method.kind {
            MethodKind::Method => {
                let declares = method.function.body.is_some();
                let name = Some(format!("#{}", method.key.name));
                self.function(name, true, declares, method.span);
            }
            MethodKind::Getter => self.function(None, false, false, method.span),
            MethodKind::Setter => {}
        }
        method.visit_children_with(self);
    }

    fn visit_method_prop(&mut self, method: &MethodProp) {
        let span = swc_common::Span::new(method.key.span().lo, method.function.span.hi);
        self.function(prop_name(&method.key), true, false, span);
        method.visit_children_with(self);
    }

    fn visit_getter_prop(&mut self, getter: &GetterProp) {
        self.function(None, false, false, getter.span);
        getter.visit_children_with(self);
    }

    fn visit_arrow_expr(&mut self, arrow: &ArrowExpr) {
        self.function(None, false, false, arrow.span);
        arrow.visit_children_with(self);
    }

    fn visit_fn_expr(&mut self, f: &FnExpr) {
        self.function(None, false, false, f.function.span);
        f.visit_children_with(self);
    }

    fn visit_var_decl(&mut self, var: &VarDecl) {
        for d in &var.decls {
            let (Pat::Ident(id), Some(init)) = (&d.name, &d.init) else {
                continue;
            };
            let name = id.id.sym.to_string();
            if is_function_value(init) {
                // Named by the variable for the holder; declared from the
                // statement's first line for a helper.
                self.function(Some(name.clone()), true, false, d.span);
                self.function(Some(name), false, true, var.span);
            } else if holds_schema(init) {
                self.type_decl(name, var.span);
            }
        }
        var.visit_children_with(self);
    }

    fn visit_key_value_prop(&mut self, prop: &KeyValueProp) {
        if is_function_value(&prop.value) {
            self.function(prop_name(&prop.key), true, false, prop.span());
        }
        prop.visit_children_with(self);
    }

    fn visit_class_prop(&mut self, prop: &ClassProp) {
        if prop.value.as_deref().is_some_and(is_function_value) {
            self.function(prop_name(&prop.key), true, true, prop.span);
        }
        prop.visit_children_with(self);
    }

    fn visit_private_prop(&mut self, prop: &PrivateProp) {
        if prop.value.as_deref().is_some_and(is_function_value) {
            let name = Some(format!("#{}", prop.key.name));
            self.function(name, true, true, prop.span);
        }
        prop.visit_children_with(self);
    }

    fn visit_ts_type_alias_decl(&mut self, decl: &TsTypeAliasDecl) {
        self.type_decl(decl.id.sym.to_string(), decl.span);
        decl.visit_children_with(self);
    }

    fn visit_ts_interface_decl(&mut self, decl: &TsInterfaceDecl) {
        self.type_decl(decl.id.sym.to_string(), decl.span);
        decl.visit_children_with(self);
    }

    fn visit_ts_enum_decl(&mut self, decl: &TsEnumDecl) {
        self.type_decl(decl.id.sym.to_string(), decl.span);
        decl.visit_children_with(self);
    }

    fn visit_call_expr(&mut self, call: &CallExpr) {
        if let Callee::Expr(callee) = &call.callee
            && let Some(name) = callee_name(callee)
        {
            let (start, end) = (self.line(call.span.lo), self.line(call.span.hi));
            self.out.calls.push(CallAt { name, start, end });
        }
        call.visit_children_with(self);
    }

    fn visit_opt_call(&mut self, call: &OptCall) {
        if let Some(name) = callee_name(&call.callee) {
            let (start, end) = (self.line(call.span.lo), self.line(call.span.hi));
            self.out.calls.push(CallAt { name, start, end });
        }
        call.visit_children_with(self);
    }
}

fn parse_file(file: &str, text: String) -> Option<Parsed> {
    let source_map: Lrc<SourceMap> = Default::default();
    let handler = Handler::with_emitter_writer(Box::new(std::io::sink()), None);
    let path = Path::new(file);
    let module = crate::parser::parse_source(
        path,
        FileName::Real(path.to_path_buf()),
        text,
        &source_map,
        &handler,
        None,
    )?;
    let mut parsed = Parsed::default();
    module.visit_with(&mut Collector {
        source_map: &source_map,
        out: &mut parsed,
    });
    // An exported declaration starts at `export`.
    let line = |at: swc_common::BytePos| source_map.lookup_char_pos(at).line as u32;
    for item in &module.body {
        match item {
            ModuleItem::ModuleDecl(ModuleDecl::ExportDecl(export)) => {
                let (lo, hi) = (line(export.span.lo), line(export.span.hi));
                let inner = line(export.decl.span().lo);
                for d in parsed.decls.iter_mut() {
                    if d.start == inner && d.end == hi {
                        d.start = lo;
                    }
                }
                for f in parsed.fns.iter_mut() {
                    if f.start == inner && f.end == hi {
                        f.start = lo;
                    }
                }
            }
            ModuleItem::ModuleDecl(ModuleDecl::Import(import)) => {
                let specifier = import.src.value.to_string_lossy().into_owned();
                for spec in &import.specifiers {
                    match spec {
                        ImportSpecifier::Named(named) => {
                            let local = named.local.sym.to_string();
                            let imported = match &named.imported {
                                Some(ModuleExportName::Ident(i)) => i.sym.to_string(),
                                Some(ModuleExportName::Str(s)) => {
                                    s.value.to_string_lossy().into_owned()
                                }
                                None => local.clone(),
                            };
                            parsed.imports.insert(local, (specifier.clone(), imported));
                        }
                        ImportSpecifier::Default(d) => {
                            parsed.imports.insert(
                                d.local.sym.to_string(),
                                (specifier.clone(), "default".to_string()),
                            );
                        }
                        ImportSpecifier::Namespace(_) => {}
                    }
                }
            }
            ModuleItem::ModuleDecl(ModuleDecl::ExportNamed(named)) => {
                let Some(src) = &named.src else { continue };
                let specifier = src.value.to_string_lossy().into_owned();
                for spec in &named.specifiers {
                    if let ExportSpecifier::Named(n) = spec {
                        let name_of = |name: &ModuleExportName| match name {
                            ModuleExportName::Ident(i) => i.sym.to_string(),
                            ModuleExportName::Str(s) => s.value.to_string_lossy().into_owned(),
                        };
                        let original = name_of(&n.orig);
                        let exported = n
                            .exported
                            .as_ref()
                            .map_or_else(|| original.clone(), name_of);
                        parsed
                            .reexports
                            .insert(exported, (specifier.clone(), original));
                    }
                }
            }
            ModuleItem::ModuleDecl(ModuleDecl::ExportAll(all)) => {
                parsed
                    .stars
                    .push(all.src.value.to_string_lossy().into_owned());
            }
            _ => {}
        }
    }
    Some(parsed)
}

/// Finds the lines of the call or property that holds a string literal.
struct PathFinder<'a> {
    source_map: &'a SourceMap,
    path: &'a str,
    /// The open calls and properties, innermost last, as (first, last) line.
    open: Vec<(u32, u32)>,
    hit: Option<(u32, u32)>,
}

impl PathFinder<'_> {
    fn line(&self, at: swc_common::BytePos) -> u32 {
        self.source_map.lookup_char_pos(at).line as u32
    }

    fn found(&mut self) {
        if self.hit.is_none() {
            self.hit = self.open.last().copied();
        }
    }
}

impl Visit for PathFinder<'_> {
    fn visit_call_expr(&mut self, call: &CallExpr) {
        if self.hit.is_some() {
            return;
        }
        // A member call opens at its method's name: `app\n  .post("/x", ...)`.
        let head = match &call.callee {
            Callee::Expr(callee) => match &**callee {
                Expr::Member(MemberExpr {
                    prop: MemberProp::Ident(name),
                    ..
                }) => name.span.lo,
                _ => call.span.lo,
            },
            _ => call.span.lo,
        };
        self.open.push((self.line(head), self.line(call.span.hi)));
        call.visit_children_with(self);
        self.open.pop();
    }

    fn visit_key_value_prop(&mut self, prop: &KeyValueProp) {
        if self.hit.is_some() {
            return;
        }
        let span = prop.span();
        self.open.push((self.line(span.lo), self.line(span.hi)));
        prop.visit_children_with(self);
        self.open.pop();
    }

    fn visit_str(&mut self, text: &Str) {
        if text.value.to_string_lossy() == self.path {
            self.found();
        }
    }

    fn visit_tpl(&mut self, tpl: &Tpl) {
        if tpl.exprs.is_empty() && tpl.quasis.len() == 1 && &*tpl.quasis[0].raw == self.path {
            self.found();
        }
        tpl.visit_children_with(self);
    }
}

/// Every call or property that holds a name, as a string literal or as the
/// property's own key: (the name's line, the holder's first and last line).
/// A topic, an event or a resolver field is registered this way.
struct NameSites<'a> {
    source_map: &'a SourceMap,
    name: &'a str,
    /// The open calls and properties, innermost last, as (first, last) line.
    open: Vec<(u32, u32)>,
    hits: Vec<(u32, (u32, u32))>,
}

impl NameSites<'_> {
    fn line(&self, at: swc_common::BytePos) -> u32 {
        self.source_map.lookup_char_pos(at).line as u32
    }

    fn found(&mut self, at: swc_common::BytePos) {
        if let Some(&holder) = self.open.last() {
            let line = self.line(at);
            self.hits.push((line, holder));
        }
    }
}

impl Visit for NameSites<'_> {
    fn visit_call_expr(&mut self, call: &CallExpr) {
        // A member call opens at its method's name, as [`PathFinder`] reads it.
        let head = match &call.callee {
            Callee::Expr(callee) => match &**callee {
                Expr::Member(MemberExpr {
                    prop: MemberProp::Ident(name),
                    ..
                }) => name.span.lo,
                _ => call.span.lo,
            },
            _ => call.span.lo,
        };
        self.open.push((self.line(head), self.line(call.span.hi)));
        call.visit_children_with(self);
        self.open.pop();
    }

    fn visit_key_value_prop(&mut self, prop: &KeyValueProp) {
        let span = prop.span();
        self.open.push((self.line(span.lo), self.line(span.hi)));
        if prop_name(&prop.key).as_deref() == Some(self.name) {
            self.found(span.lo);
        }
        prop.visit_children_with(self);
        self.open.pop();
    }

    fn visit_str(&mut self, text: &Str) {
        if text.value.to_string_lossy() == self.name {
            self.found(text.span.lo);
        }
    }

    fn visit_tpl(&mut self, tpl: &Tpl) {
        if tpl.exprs.is_empty() && tpl.quasis.len() == 1 && &*tpl.quasis[0].raw == self.name {
            self.found(tpl.span.lo);
        }
        tpl.visit_children_with(self);
    }
}

/// The name an operation is registered under in source, for the protocols
/// whose other end is found by its rows: the topic, the event, the field.
/// `None` for HTTP, whose route is found by [`Spanner::route_of`] alone.
fn registered_name(key: &OperationKey) -> Option<&str> {
    match key {
        OperationKey::Http { .. } => None,
        OperationKey::Pubsub { topic } => Some(topic),
        OperationKey::Socket { event, .. } => Some(event),
        OperationKey::Graphql { field, .. } => Some(field),
    }
}

/// A message (a pub/sub topic, or a socket event) reaches every receiver the
/// service registers for it, so its packet shows each one, as the tested
/// pub/sub packets did.
fn is_message(key: &OperationKey) -> bool {
    matches!(
        key,
        OperationKey::Pubsub { .. } | OperationKey::Socket { .. }
    )
}

type Lines = Rc<Vec<String>>;

/// Reads the files a packet is cut from, once each, under one repository
/// root.
pub(crate) struct Spanner<'a> {
    repos: &'a [&'a CloudRepoData],
    /// The project's other repositories on disk, read for a pair's other end.
    siblings: Option<&'a SiblingCheckouts>,
    /// A reader per sibling repository, made on first use.
    children: HashMap<String, Spanner<'a>>,
    /// The sibling repository this reader reads; stamped on its spans.
    repo_tag: Option<String>,
    root: &'a Path,
    root_str: String,
    root_canonical: PathBuf,
    files: HashMap<String, Option<Lines>>,
    parsed: HashMap<String, Option<Rc<Parsed>>>,
    resolver: BindingResolver,
    workspace: WorkspaceIndex,
    /// Name -> the files that declare it at the start of a line, by path.
    declared: Option<HashMap<String, Vec<String>>>,
    /// The checkout's source files under a directory prefix, by path.
    files_under: HashMap<String, Rc<Vec<String>>>,
    /// The definitions a kept house answer says send a request whose name the
    /// caller passes in, as (file, first line): a client, not code about one
    /// operation.
    senders: HashSet<(String, u32)>,
}

impl<'a> Spanner<'a> {
    pub(crate) fn new(repos: &'a [&'a CloudRepoData], root: &'a Path) -> Self {
        // The index every type request resolves specifiers through: packages
        // and aliases as well as relative paths.
        let workspace = WorkspaceIndex::build_with_aliases(root, None);
        Self {
            repos,
            siblings: None,
            children: HashMap::new(),
            repo_tag: None,
            root,
            root_str: root.to_string_lossy().to_string(),
            root_canonical: root.canonicalize().unwrap_or_else(|_| root.to_path_buf()),
            files: HashMap::new(),
            parsed: HashMap::new(),
            resolver: BindingResolver::with_workspace(workspace.clone()),
            workspace,
            declared: None,
            files_under: HashMap::new(),
            senders: senders_of(repos),
        }
    }

    /// A reader that also reads a pair's other end in a sibling checkout.
    pub(crate) fn with_siblings(
        repos: &'a [&'a CloudRepoData],
        root: &'a Path,
        siblings: &'a SiblingCheckouts,
    ) -> Self {
        let mut spanner = Self::new(repos, root);
        if !siblings.is_empty() {
            spanner.siblings = Some(siblings);
        }
        spanner
    }

    /// The sibling checkout `producer`'s code is read in, when it is in
    /// another repository than `consumer` and a checkout at its indexed
    /// commit is on disk.
    fn sibling_of(
        &self,
        consumer: &CloudRepoData,
        producer: &CloudRepoData,
    ) -> Option<&'a SiblingCheckout> {
        if producer.repo_name == consumer.repo_name {
            return None;
        }
        self.siblings?.of(producer)
    }

    fn relative(&self, file: &str) -> String {
        crate::utils::repo_relative_source_path(file, &self.root_str).replace('\\', "/")
    }

    fn repo(&self, service: &str) -> Option<&'a CloudRepoData> {
        self.repos
            .iter()
            .copied()
            .find(|r| service_id(r) == service)
    }

    fn lines(&mut self, file: &str) -> Option<Lines> {
        let root = self.root;
        self.files
            .entry(file.to_string())
            .or_insert_with(|| {
                std::fs::read_to_string(root.join(file))
                    .ok()
                    .map(|text| Rc::new(text.lines().map(str::to_string).collect()))
            })
            .clone()
    }

    fn len(&mut self, file: &str) -> u32 {
        self.lines(file).map_or(0, |l| l.len() as u32)
    }

    fn text(&mut self, file: &str, start: u32, end: u32) -> Option<String> {
        let lines = self.lines(file)?;
        let (a, b) = (start.checked_sub(1)? as usize, end as usize);
        (a < b && b <= lines.len()).then(|| lines[a..b].join("\n"))
    }

    fn parsed(&mut self, file: &str) -> Option<Rc<Parsed>> {
        if let Some(known) = self.parsed.get(file) {
            return known.clone();
        }
        let parsed = self
            .lines(file)
            .and_then(|lines| parse_file(file, lines.join("\n")))
            .map(Rc::new);
        self.parsed.insert(file.to_string(), parsed.clone());
        parsed
    }

    /// A span of `file`, hashed, or `None` when its lines do not read.
    fn span(
        &mut self,
        role: SpanRole,
        spot: &Spot,
        side: Option<TypeSide>,
        mark: Option<u32>,
    ) -> Option<(PacketSpan, usize)> {
        let text = self.text(&spot.file, spot.start, spot.end)?;
        let chars = text.chars().count();
        Some((
            PacketSpan {
                role,
                side,
                name: spot.name.clone(),
                file: spot.file.clone(),
                start: spot.start,
                end: spot.end,
                mark,
                sha256: super::type_queue::sha256_hex(&text),
                repo: self.repo_tag.clone(),
            },
            chars,
        ))
    }

    pub(crate) fn spans_of(
        &mut self,
        outcome: &PairCheckOutcome,
    ) -> Result<PacketSpans, NotListed> {
        let consumer = self
            .repo(&outcome.consumer_service)
            .ok_or(NotListed::OtherCheckout)?;
        let producer = self
            .repo(&outcome.producer_service)
            .ok_or(NotListed::OtherCheckout)?;
        let here = self.consumer_end(consumer, outcome)?;
        let (there, read_apart) = match self.sibling_of(consumer, producer) {
            Some(sibling) => (self.child(sibling).producer_end(producer, outcome)?, true),
            None => (self.producer_end(producer, outcome)?, false),
        };
        let pair_id = crate::analyzer::type_pair_key(outcome);
        let part = part_of(outcome);
        let ends = read_apart.then(|| EndHashes {
            consumer: end_hash(&pair_id, part, TypeSide::Consumer, &here.end_spans()),
            producer: end_hash(&pair_id, part, TypeSide::Producer, &there.end_spans()),
            producer_commit: Some(producer.commit_hash.clone()),
        });
        let mut chars = here.chars + there.chars;
        let mut spans = here.spans;
        spans.extend(there.spans);
        let mut shown: HashSet<(Option<String>, String, u32)> = HashSet::new();
        for (repo, types) in [(here.repo, here.types), (there.repo, there.types)] {
            for (spot, span) in types {
                if !shown.insert((repo.clone(), spot.file, spot.start)) {
                    continue;
                }
                if let Some((span, n)) = span {
                    chars += n;
                    spans.push(span);
                }
            }
        }
        Ok(PacketSpans {
            pair_id,
            part: part.to_string(),
            spans,
            call_holder: here.call_holder,
            pre_cut_chars: chars,
            ends,
        })
    }

    /// One end's hash, read in this checkout alone: for a run that holds this
    /// end of a pair and not the other, so an edit here makes a kept answer
    /// stale. The same rows [`Self::spans_of`] hashes for that end.
    pub(crate) fn end_sha256(
        &mut self,
        outcome: &PairCheckOutcome,
        side: TypeSide,
    ) -> Result<String, NotListed> {
        let end = match side {
            TypeSide::Consumer => {
                let consumer = self
                    .repo(&outcome.consumer_service)
                    .ok_or(NotListed::OtherCheckout)?;
                self.consumer_end(consumer, outcome)?
            }
            TypeSide::Producer => {
                let producer = self
                    .repo(&outcome.producer_service)
                    .ok_or(NotListed::OtherCheckout)?;
                self.producer_end(producer, outcome)?
            }
        };
        Ok(end_hash(
            &crate::analyzer::type_pair_key(outcome),
            part_of(outcome),
            side,
            &end.end_spans(),
        ))
    }

    /// The reader of one sibling checkout, made on first use.
    fn child(&mut self, sibling: &'a SiblingCheckout) -> &mut Spanner<'a> {
        let repos = self.repos;
        self.children
            .entry(sibling.repo_name.clone())
            .or_insert_with(|| {
                let mut child = Spanner::new(repos, &sibling.path);
                child.repo_tag = Some(sibling.repo_name.clone());
                child
            })
    }

    /// The calling end: the call, the helpers it goes into, and the types
    /// they name.
    fn consumer_end(
        &mut self,
        consumer: &CloudRepoData,
        outcome: &PairCheckOutcome,
    ) -> Result<EndRead, NotListed> {
        let call_file = self.relative(&outcome.consumer_file);
        let line = outcome.consumer_line;
        let file_len = self.len(&call_file);
        if line == 0 || line > file_len {
            return Err(NotListed::Unreadable);
        }
        // The call: the function that holds it, whole or cut around the call.
        let holder = holder_definition(
            &consumer.function_definitions,
            &call_file,
            line,
            &self.root_str,
        );
        let (start, end) = match self.enclosing(&call_file, line) {
            Some((a, b)) => {
                let b = b.min(file_len);
                if b < a || b - a < CALL_WHOLE_LINES {
                    (a, b.max(a))
                } else {
                    (
                        a.max(line.saturating_sub(CALL_RADIUS)),
                        b.min(line + CALL_RADIUS),
                    )
                }
            }
            None => (
                line.saturating_sub(LOOSE_RADIUS).max(1),
                (line + LOOSE_RADIUS).min(file_len),
            ),
        };
        let call_spot = Spot {
            file: call_file.clone(),
            start,
            end,
            name: None,
        };
        let (call_span, call_chars) = self
            .span(SpanRole::Call, &call_spot, None, Some(line))
            .ok_or(NotListed::Unreadable)?;
        let call_holder = match holder.and_then(|h| {
            crate::claim_queue::definition_at(
                &consumer.function_definitions,
                self.root,
                &call_file,
                &h.name,
            )
            .ok()
        }) {
            Some(found) => format!("{}#{}", found.name, found.occurrence),
            None => {
                let text = self
                    .lines(&call_file)
                    .and_then(|l| l.get(line as usize - 1).cloned())
                    .unwrap_or_default();
                format!("line:{}", text.trim())
            }
        };
        let mut chars = call_chars;
        let mut spans = vec![call_span];
        let mut consumer_texts: Vec<(String, String)> = Vec::new();
        if let Some(text) = self.text(&call_file, start, end) {
            consumer_texts.push((call_file.clone(), text));
        }
        // The helpers the call goes into.
        for helper in self.helpers_at(consumer, &call_file, line) {
            if spans
                .iter()
                .any(|s| s.file == helper.file && s.start == helper.start)
            {
                continue;
            }
            let Some((span, n)) = self.span(SpanRole::Helper, &helper, None, None) else {
                continue;
            };
            chars += n;
            if let Some(text) = self.text(&helper.file, helper.start, helper.end) {
                consumer_texts.push((helper.file.clone(), text));
            }
            spans.push(span);
        }
        let types = self.typed(&consumer_texts, TypeSide::Consumer);
        Ok(EndRead {
            spans,
            types,
            chars,
            call_holder,
            repo: self.repo_tag.clone(),
        })
    }

    /// The other end: the code that registers the operation, and the types
    /// it names.
    fn producer_end(
        &mut self,
        producer: &CloudRepoData,
        outcome: &PairCheckOutcome,
    ) -> Result<EndRead, NotListed> {
        let mut chars = 0;
        let mut spans: Vec<PacketSpan> = Vec::new();
        // The route. A non-HTTP operation the route rules cannot place (a
        // resolver in a map) is placed by its first served row.
        let (key, rows) = self.operation_rows(producer, outcome);
        let route = match self.route_of(producer, outcome) {
            Some(route) => route,
            None => rows
                .iter()
                .find_map(|(file, line, name)| self.registration_at(file, *line, name))
                .ok_or(NotListed::NoRouteSpan)?,
        };
        let mut routes = vec![route];
        // A message: every other receiver of it in the producer service, in
        // file and line order, each shown once.
        if key.as_ref().is_some_and(is_message) {
            let mut others: Vec<Spot> = Vec::new();
            for (file, line, name) in &rows {
                let Some(spot) = self.registration_at(file, *line, name) else {
                    continue;
                };
                let covered = routes
                    .iter()
                    .chain(others.iter())
                    .any(|r| r.file == spot.file && r.start <= spot.start && spot.end <= r.end);
                if !covered {
                    others.push(spot);
                }
            }
            others.sort_by(|a, b| (&a.file, a.start).cmp(&(&b.file, b.start)));
            routes.extend(others);
        }
        let mut producer_texts: Vec<(String, String)> = Vec::new();
        for (i, route) in routes.iter().enumerate() {
            let Some((route_span, n)) = self.span(SpanRole::Route, route, None, None) else {
                if i == 0 {
                    return Err(NotListed::NoRouteSpan);
                }
                continue;
            };
            chars += n;
            producer_texts.push((
                route.file.clone(),
                self.text(&route.file, route.start, route.end)
                    .unwrap_or_default(),
            ));
            spans.push(route_span);
        }
        let types = self.typed(&producer_texts, TypeSide::Producer);
        Ok(EndRead {
            spans,
            types,
            chars,
            call_holder: String::new(),
            repo: self.repo_tag.clone(),
        })
    }

    /// The type declarations `texts` name, each with its span when its lines
    /// read.
    fn typed(
        &mut self,
        texts: &[(String, String)],
        side: TypeSide,
    ) -> Vec<(Spot, Option<(PacketSpan, usize)>)> {
        self.types_for(texts)
            .into_iter()
            .map(|spot| {
                let span = self.span(SpanRole::Type, &spot, Some(side), None);
                (spot, span)
            })
            .collect()
    }

    /// The lines of the function that holds `line`: the innermost function
    /// declared by a name (a function or method declaration, or a function
    /// that is the whole value of a variable, property or class field), else
    /// the innermost function of any kind. `None` when no function holds it
    /// or the file does not parse.
    fn enclosing(&mut self, file: &str, line: u32) -> Option<(u32, u32)> {
        let parsed = self.parsed(file)?;
        let holding = parsed
            .fns
            .iter()
            .filter(|f| (f.named || !f.declares) && f.start <= line && line <= f.end);
        let innermost = |named_only: bool| {
            holding
                .clone()
                .filter(|f| !named_only || f.named)
                .min_by_key(|f| (f.end - f.start, std::cmp::Reverse(f.start)))
                .map(|f| (f.start, f.end))
        };
        innermost(true).or_else(|| innermost(false))
    }

    /// The bodies the call goes into: every call that starts on the call's
    /// line or the line before and runs to the call's line, outer first, by
    /// the name it calls; each name's declarations with a body, at most
    /// [`MAX_HELPERS`] in all, each cut to [`MAX_HELPER_LINES`] from its
    /// first line. A declaration that holds the call is not a helper, and
    /// neither is a client: a definition a kept house answer says sends a
    /// request its caller names.
    fn helpers_at(&mut self, repo: &CloudRepoData, call_file: &str, line: u32) -> Vec<Spot> {
        let Some(parsed) = self.parsed(call_file) else {
            return Vec::new();
        };
        let mut names: Vec<String> = Vec::new();
        for call in &parsed.calls {
            if call.start <= line
                && call.start + 1 >= line
                && call.end >= line
                && !NOT_HELPERS.contains(&call.name.as_str())
                && !names.contains(&call.name)
            {
                names.push(call.name.clone());
            }
        }
        let mut found: Vec<Spot> = Vec::new();
        for name in names {
            for decl in self.fn_decls(repo, &name, call_file) {
                if found.len() >= MAX_HELPERS {
                    break;
                }
                let holds_call = decl.file == call_file && decl.start <= line && line <= decl.end;
                let shown = found
                    .iter()
                    .any(|f| f.file == decl.file && f.start == decl.start);
                if holds_call || shown || self.senders.contains(&(decl.file.clone(), decl.start)) {
                    continue;
                }
                let len = self.len(&decl.file);
                found.push(Spot {
                    end: decl.end.min(decl.start + MAX_HELPER_LINES - 1).min(len),
                    ..decl
                });
            }
            if found.len() >= MAX_HELPERS {
                break;
            }
        }
        found
    }

    /// The declarations with a body that `name` calls, from `near`: every one
    /// in the first files that hold any, searched in this order, at most
    /// [`MAX_FILES_SEARCHED`] files, stopping after the file that brings the
    /// count to two:
    /// 1. `near` itself;
    /// 2. the files under `near`'s first two path segments that write a
    ///    declaration of the name, by path;
    /// 3. the module `near` imports the name from, then the files the scan's
    ///    call graph says `near`'s calls of that name go to.
    fn fn_decls(&mut self, repo: &CloudRepoData, name: &str, near: &str) -> Vec<Spot> {
        let declares = fn_declaration_pattern(name);
        let writes = |this: &mut Self, file: &str| {
            !is_test_file(file)
                && this
                    .lines(file)
                    .is_some_and(|lines| lines.iter().any(|l| declares.is_match(l)))
        };
        let mut files: Vec<String> = Vec::new();
        if writes(self, near) {
            files.push(near.to_string());
        }
        let prefix = dir_prefix(near);
        for file in self.files_under(&prefix).iter() {
            if file != near && writes(self, file) {
                files.push(file.clone());
            }
        }
        let mut elsewhere: Vec<String> = Vec::new();
        if let Some((specifier, imported)) =
            self.parsed(near).and_then(|p| p.imports.get(name).cloned())
            && let Some(file) = self.resolve_import(near, &specifier, &imported)
        {
            elsewhere.push(file);
        }
        for def in repo.function_definitions.values() {
            if crate::site_rows::relative(self.root, &def.file_path.to_string_lossy()) != near {
                continue;
            }
            for call in &def.calls {
                if call.name.rsplit('.').next() == Some(name) {
                    elsewhere.push(crate::site_rows::relative(self.root, &call.file_path));
                }
            }
        }
        elsewhere.sort();
        for file in elsewhere {
            if !files.contains(&file) && writes(self, &file) {
                files.push(file);
            }
        }
        let mut out: Vec<Spot> = Vec::new();
        for file in files.into_iter().take(MAX_FILES_SEARCHED) {
            if let Some(parsed) = self.parsed(&file) {
                out.extend(
                    parsed
                        .fns
                        .iter()
                        .filter(|f| f.declares && f.name.as_deref() == Some(name))
                        .map(|f| Spot {
                            file: file.clone(),
                            start: f.start,
                            end: f.end,
                            name: Some(name.to_string()),
                        }),
                );
            }
            if out.len() >= 2 {
                break;
            }
        }
        out
    }

    /// The checkout's TypeScript source files under `prefix`, by path, with
    /// tests, dependencies and build output left out.
    fn files_under(&mut self, prefix: &str) -> Rc<Vec<String>> {
        if let Some(known) = self.files_under.get(prefix) {
            return known.clone();
        }
        let files = Rc::new(source_files(self.root, prefix));
        self.files_under.insert(prefix.to_string(), files.clone());
        files
    }

    /// The code that registers the route, by the first rule that applies.
    /// The operation's key, from the producer's manifest entry, and the rows
    /// the producer service serves it at, as (file, line, registered name).
    /// No rows for HTTP.
    fn operation_rows(
        &self,
        producer: &CloudRepoData,
        outcome: &PairCheckOutcome,
    ) -> (Option<OperationKey>, Vec<(String, u32, String)>) {
        let Some(key) = producer
            .type_manifest
            .iter()
            .flatten()
            .find(|e| e.type_alias == outcome.producer_alias)
            .map(|e| e.key.clone())
        else {
            return (None, Vec::new());
        };
        let Some(name) = registered_name(&key).map(str::to_string) else {
            return (Some(key), Vec::new());
        };
        let rows = producer
            .endpoints
            .iter()
            .filter(|ep| ep.key == key)
            .map(|ep| {
                let (file, line) =
                    crate::type_manifest::parse_file_location(&ep.file_path.to_string_lossy());
                (self.relative(&file), line, name.clone())
            })
            .collect();
        (Some(key), rows)
    }

    /// The lines that register `name` at a served row: the call or property
    /// holding the name nearest the row's line (the tested pub/sub packets'
    /// rule), else the function holding the line, cut to
    /// [`MAX_PATH_CALL_LINES`].
    fn registration_at(&mut self, file: &str, line: u32, name: &str) -> Option<Spot> {
        let len = self.len(file);
        if len == 0 || line == 0 || line > len {
            return None;
        }
        let nearest = self.name_sites(file, name).and_then(|hits| {
            hits.into_iter()
                .min_by_key(|(at, _)| at.abs_diff(line))
                .map(|(_, holder)| holder)
        });
        let (start, end) = nearest.or_else(|| self.enclosing(file, line))?;
        Some(Spot {
            file: file.to_string(),
            start,
            end: end.min(start + MAX_PATH_CALL_LINES - 1).min(len),
            name: None,
        })
    }

    /// Every place `file` holds `name` (see [`NameSites`]).
    fn name_sites(&mut self, file: &str, name: &str) -> Option<Vec<(u32, (u32, u32))>> {
        let text = self.lines(file)?.join("\n");
        let source_map: Lrc<SourceMap> = Default::default();
        let handler = Handler::with_emitter_writer(Box::new(std::io::sink()), None);
        let p = Path::new(file);
        let module = crate::parser::parse_source(
            p,
            FileName::Real(p.to_path_buf()),
            text,
            &source_map,
            &handler,
            None,
        )?;
        let mut sites = NameSites {
            source_map: &source_map,
            name,
            open: Vec::new(),
            hits: Vec::new(),
        };
        module.visit_with(&mut sites);
        Some(sites.hits)
    }

    fn route_of(&mut self, producer: &CloudRepoData, outcome: &PairCheckOutcome) -> Option<Spot> {
        let entry = producer
            .type_manifest
            .iter()
            .flatten()
            .find(|e| e.type_alias == outcome.producer_alias);
        let entry_at = entry.map(|e| (self.relative(&e.file_path), e.line_number));
        // Several routes can share one location (a chain of registrations
        // reports the chain's first line): the row for this operation there
        // first, then this operation anywhere, then the location alone.
        let endpoint = producer.mount_graph.as_ref().and_then(|graph| {
            let at_entry = |ep: &&crate::mount_graph::ResolvedEndpoint| {
                crate::handler_span::split_location(&ep.file_location)
                    .is_some_and(|(file, line)| Some((self.relative(&file), line)) == entry_at)
            };
            let this_operation = |ep: &&crate::mount_graph::ResolvedEndpoint| {
                ep.method.eq_ignore_ascii_case(&outcome.pseudo_method)
                    && (ep.full_path == outcome.identity || ep.path == outcome.identity)
            };
            graph
                .endpoints
                .iter()
                .find(|ep| at_entry(ep) && this_operation(ep))
                .or_else(|| graph.endpoints.iter().find(this_operation))
                .or_else(|| graph.endpoints.iter().find(at_entry))
        });
        let registering = endpoint
            .and_then(|ep| crate::handler_span::split_location(&ep.file_location))
            .map(|(file, _)| self.relative(&file))
            .or_else(|| entry_at.as_ref().map(|(file, _)| file.clone()))?;
        let whole = |file: &str, len: u32| Spot {
            file: file.to_string(),
            start: 1,
            end: len.min(MAX_ROUTE_LINES),
            name: None,
        };
        let capped = |file: &str, start: u32, end: u32, cap: u32, len: u32| Spot {
            file: file.to_string(),
            start,
            end: end.min(start + cap - 1).min(len),
            name: None,
        };
        // 1. An imported handler: the file that declares it.
        if let Some(handler_file) = endpoint.and_then(|ep| ep.handler_file.as_deref()) {
            let file = self.relative(handler_file);
            let len = self.len(&file);
            if len > 0 {
                if len <= MAX_ROUTE_LINES {
                    return Some(whole(&file, len));
                }
                return Some(match endpoint.and_then(|ep| ep.handler_span) {
                    Some(span) => {
                        capped(&file, span.start_line, span.end_line, MAX_ROUTE_LINES, len)
                    }
                    None => whole(&file, len),
                });
            }
        }
        let len = self.len(&registering);
        if len == 0 {
            return None;
        }
        // 2. A short registering file, whole.
        if len <= MAX_ROUTE_LINES {
            return Some(whole(&registering, len));
        }
        // 3. The call or property that holds the route's path. When the row
        // has a handler span, a path string outside it is another use of the
        // path (a form posting to its own route), not the registration.
        let path = endpoint.map_or(outcome.identity.as_str(), |ep| ep.path.as_str());
        let handler_span = endpoint.and_then(|ep| ep.handler_span);
        if let Some((start, end)) = self.path_call(&registering, path)
            && handler_span.is_none_or(|h| start <= h.end_line && h.start_line <= end)
        {
            return Some(capped(&registering, start, end, MAX_PATH_CALL_LINES, len));
        }
        // 4. The endpoint row's handler span.
        let span = handler_span?;
        Some(capped(
            &registering,
            span.start_line,
            span.end_line,
            MAX_ROUTE_LINES,
            len,
        ))
    }

    /// The lines of the first call or property holding the string `path`.
    fn path_call(&mut self, file: &str, path: &str) -> Option<(u32, u32)> {
        let text = self.lines(file)?.join("\n");
        let source_map: Lrc<SourceMap> = Default::default();
        let handler = Handler::with_emitter_writer(Box::new(std::io::sink()), None);
        let p = Path::new(file);
        let module = crate::parser::parse_source(
            p,
            FileName::Real(p.to_path_buf()),
            text,
            &source_map,
            &handler,
            None,
        )?;
        let mut finder = PathFinder {
            source_map: &source_map,
            path,
            open: Vec::new(),
            hit: None,
        };
        module.visit_with(&mut finder);
        finder.hit
    }

    /// The type declarations the names in `texts` resolve to, each text read
    /// from its file, within [`MAX_TYPE_CHARS`].
    fn types_for(&mut self, texts: &[(String, String)]) -> Vec<Spot> {
        let mut seen: HashSet<String> = HashSet::new();
        let mut out: Vec<Spot> = Vec::new();
        let mut used = 0usize;
        let mut queue: VecDeque<(String, u32, String)> = texts
            .iter()
            .flat_map(|(file, text)| {
                type_names(text)
                    .into_iter()
                    .map(|name| (name, 0, file.clone()))
            })
            .collect();
        while let Some((name, depth, origin)) = queue.pop_front() {
            if !seen.insert(name.clone()) {
                continue;
            }
            for decl in self.find_decls(&name, &origin) {
                let end = decl.end.min(decl.start + MAX_TYPE_LINES - 1);
                let Some(text) = self.text(&decl.file, decl.start, end) else {
                    continue;
                };
                let n = text.chars().count();
                if used + n > MAX_TYPE_CHARS {
                    continue;
                }
                used += n;
                out.push(Spot {
                    file: decl.file.clone(),
                    start: decl.start,
                    end,
                    name: Some(name.clone()),
                });
                if depth < TYPE_DEPTH {
                    queue.extend(
                        type_names(&text)
                            .into_iter()
                            .map(|n| (n, depth + 1, decl.file.clone())),
                    );
                }
            }
        }
        out
    }

    /// Every declaration of `name` in the first file that has one: the file
    /// itself, the module it imports the name from, files under its first two
    /// path segments, then any file, at most [`MAX_FILES_SEARCHED`] of them.
    fn find_decls(&mut self, name: &str, near: &str) -> Vec<Spot> {
        let in_file = |this: &mut Self, file: &str, name: &str| -> Vec<Spot> {
            this.parsed(file)
                .map(|p| {
                    p.decls
                        .iter()
                        .filter(|d| d.name == name)
                        .map(|d| Spot {
                            file: file.to_string(),
                            start: d.start,
                            end: d.end,
                            name: None,
                        })
                        .collect()
                })
                .unwrap_or_default()
        };
        let own = in_file(self, near, name);
        if !own.is_empty() {
            return own;
        }
        if let Some((specifier, imported)) =
            self.parsed(near).and_then(|p| p.imports.get(name).cloned())
            && let Some(target) = self.resolve_import(near, &specifier, &imported)
        {
            let found = in_file(self, &target, &imported);
            if !found.is_empty() {
                return found;
            }
        }
        let prefix = dir_prefix(near);
        let candidates = self.files_declaring(name);
        let (near_by, rest): (Vec<String>, Vec<String>) = candidates
            .into_iter()
            .filter(|f| f != near)
            .partition(|f| f.starts_with(&prefix));
        for file in near_by.into_iter().chain(rest).take(MAX_FILES_SEARCHED) {
            let found = in_file(self, &file, name);
            if !found.is_empty() {
                return found;
            }
        }
        Vec::new()
    }

    /// The repo-relative file that declares `imported`, as `near` imports it
    /// from `specifier`. The binding resolver follows values and
    /// `export type`; a barrel's plain `export { Name } from` of an interface
    /// is followed here.
    fn resolve_import(&mut self, near: &str, specifier: &str, imported: &str) -> Option<String> {
        let importer = self.root.join(near);
        let through_bindings = self
            .resolver
            .resolve_type(&importer, specifier, imported)
            .or_else(|| {
                self.resolver
                    .resolve(&importer, specifier, imported)
                    .map(|b| b.file)
            })
            .and_then(|target| self.relative_to_root(&target));
        if let Some(file) = through_bindings
            && self
                .parsed(&file)
                .is_some_and(|p| p.decls.iter().any(|d| d.name == imported))
        {
            return Some(file);
        }
        let mut visited = HashSet::new();
        self.declaring_file(near, specifier, imported, &mut visited)
    }

    fn relative_to_root(&self, target: &Path) -> Option<String> {
        let relative = target
            .strip_prefix(&self.root_canonical)
            .or_else(|_| target.strip_prefix(self.root))
            .ok()?;
        Some(relative.to_string_lossy().replace('\\', "/"))
    }

    /// Follow `name` from `importer` through re-exports to the file that
    /// declares it, each (file, name) once and at most
    /// [`MAX_REEXPORT_HOPS`] files deep.
    fn declaring_file(
        &mut self,
        importer: &str,
        specifier: &str,
        name: &str,
        visited: &mut HashSet<(String, String)>,
    ) -> Option<String> {
        if visited.len() > MAX_REEXPORT_HOPS {
            return None;
        }
        let target = self
            .workspace
            .resolve_module_path(&self.root.join(importer), specifier)?;
        let file = self.relative_to_root(&target)?;
        if !visited.insert((file.clone(), name.to_string())) {
            return None;
        }
        let parsed = self.parsed(&file)?;
        if parsed.decls.iter().any(|d| d.name == name) {
            return Some(file);
        }
        if let Some((next, original)) = parsed.reexports.get(name)
            && let Some(found) = self.declaring_file(&file, next, original, visited)
        {
            return Some(found);
        }
        for star in &parsed.stars {
            if let Some(found) = self.declaring_file(&file, star, name, visited) {
                return Some(found);
            }
        }
        None
    }

    /// The files whose source declares `name` at the start of a line, by path.
    fn files_declaring(&mut self, name: &str) -> Vec<String> {
        if self.declared.is_none() {
            let declared = declarations_by_name(self.root);
            self.declared = Some(declared);
        }
        self.declared
            .as_ref()
            .and_then(|d| d.get(name))
            .cloned()
            .unwrap_or_default()
    }
}

/// The first two directory segments of a file, with a trailing `/`.
fn dir_prefix(file: &str) -> String {
    let dirs: Vec<&str> = file.split('/').collect();
    let dirs = &dirs[..dirs.len().saturating_sub(1)];
    let kept: Vec<&str> = dirs.iter().copied().take(2).collect();
    if kept.is_empty() {
        String::new()
    } else {
        format!("{}/", kept.join("/"))
    }
}

/// Whether a path is a test file, which neither end's packet reads.
fn is_test_file(rel: &str) -> bool {
    rel.contains(".test.")
        || rel.contains(".spec.")
        || rel.contains("__tests__")
        || rel.contains("/test/")
}

/// The TypeScript source files under `root/prefix`, repo-relative, by path.
/// Tests, dependencies and build output are not listed.
fn source_files(root: &Path, prefix: &str) -> Vec<String> {
    let mut files: Vec<String> = ignore::WalkBuilder::new(root.join(prefix))
        .require_git(false)
        .follow_links(false)
        .filter_entry(|e| {
            !(e.file_type().is_some_and(|t| t.is_dir())
                && e.file_name().to_str().is_some_and(|name| {
                    matches!(
                        name,
                        "node_modules" | "dist" | "build" | "generated" | "target"
                    )
                }))
        })
        .build()
        .flatten()
        .filter(|e| e.file_type().is_some_and(|t| t.is_file()))
        .filter_map(|e| {
            let rel = e
                .path()
                .strip_prefix(root)
                .ok()?
                .to_string_lossy()
                .replace('\\', "/");
            let ext = e.path().extension()?.to_str()?;
            (matches!(ext, "ts" | "tsx" | "mts" | "cts") && !is_test_file(&rel)).then_some(rel)
        })
        .collect();
    files.sort();
    files
}

/// A line that declares a function or method `name`, or a variable it may be:
/// `function name(`, `name(` not after a dot, `name<T>(`, `const name =`.
fn fn_declaration_pattern(name: &str) -> Regex {
    let name = regex::escape(name);
    Regex::new(&format!(
        r"(?:^|[^.A-Za-z0-9_$])(?:async\s+)?(?:function\s+)?{name}\s*(?:<[^>]*>)?\s*\(|(?:const|let)\s+{name}\s*="
    ))
    .expect("an escaped name makes a valid pattern")
}

/// The definitions every service's kept house answers say send a request
/// whose name (its path, event or topic) the caller passes in, as (file,
/// first line).
fn senders_of(repos: &[&CloudRepoData]) -> HashSet<(String, u32)> {
    use crate::house_claims::{Slot, Status};
    repos
        .iter()
        .filter_map(|r| r.house_claims.as_ref())
        .flat_map(|file| file.claims.iter())
        .filter(|claim| claim.status == Status::Answered)
        .filter(|claim| {
            claim.answer.as_ref().is_some_and(|a| {
                a.wire == "sends"
                    && !a.ops.is_empty()
                    && a.ops
                        .iter()
                        .all(|op| matches!(op.name, Some(Slot::Param(_))))
            })
        })
        .map(|claim| {
            (
                claim.definition.file.replace('\\', "/"),
                claim.definition.line,
            )
        })
        .collect()
}

/// Every name a source file under `root` declares (`type`, `interface`,
/// `enum`, `class`, `const`, `let`), with its files in path order. Tests,
/// dependencies and build output are not read.
fn declarations_by_name(root: &Path) -> HashMap<String, Vec<String>> {
    static DECL: OnceLock<Regex> = OnceLock::new();
    let decl = DECL.get_or_init(|| {
        Regex::new(r"\b(?:type|interface|enum|class|const|let)\s+([A-Z][A-Za-z0-9_]{2,})\b")
            .unwrap()
    });
    let mut by_name: HashMap<String, Vec<String>> = HashMap::new();
    for file in source_files(root, "") {
        let Ok(text) = std::fs::read_to_string(root.join(&file)) else {
            continue;
        };
        if text.len() > 1_000_000 {
            continue;
        }
        let mut names: HashSet<&str> = HashSet::new();
        for caps in decl.captures_iter(&text) {
            if let Some(m) = caps.get(1) {
                names.insert(m.as_str());
            }
        }
        for name in names {
            by_name
                .entry(name.to_string())
                .or_default()
                .push(file.clone());
        }
    }
    by_name
}

/// The spans of `outcome`'s packet, read under `repo_root`. The queue reads a
/// whole run through one [`Spanner`]; a single question (a later run asking
/// whether a kept answer's packet is unchanged) calls this.
#[allow(dead_code)]
pub(crate) fn spans_of(
    outcome: &PairCheckOutcome,
    repos: &[&CloudRepoData],
    repo_root: &Path,
) -> Result<PacketSpans, NotListed> {
    Spanner::new(repos, repo_root).spans_of(outcome)
}

/// sha256 over the canonical JSON of the preimage the plan's F-Q names.
pub(crate) fn packet_sha256(spans: &PacketSpans) -> String {
    let rows: Vec<serde_json::Value> = spans.spans.iter().map(|s| hash_row(s, true)).collect();
    let preimage = serde_json::json!([PACKET_TAG, spans.pair_id, spans.part, rows]);
    super::type_queue::sha256_hex(&preimage.to_string())
}

/// sha256 over `["pair-stale/1", pair_id, call holder]`: the same for every
/// edit of the packet, so an edited answer is stale and not unknown.
pub(crate) fn stale_key(spans: &PacketSpans) -> String {
    let preimage = serde_json::json!([STALE_TAG, spans.pair_id, spans.call_holder]);
    super::type_queue::sha256_hex(&preimage.to_string())
}
