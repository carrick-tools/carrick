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
    CallExpr, Callee, Decl, ExportSpecifier, Expr, ImportSpecifier, KeyValueProp, MemberExpr,
    MemberProp, ModuleDecl, ModuleExportName, ModuleItem, Pat, Stmt, Str, Tpl,
};
use swc_ecma_visit::{Visit, VisitWith};

use super::type_queue::{holder_definition, service_id};
use crate::analyzer::PairCheckOutcome;
use crate::cloud_storage::{CloudRepoData, ManifestTypeKind};
use crate::import_bindings::BindingResolver;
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
/// The call holding the route's path is cut to this many lines.
const MAX_PATH_CALL_LINES: u32 = 150;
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

/// One file's top-level declarations and imports.
#[derive(Debug, Default)]
struct Parsed {
    decls: Vec<DeclAt>,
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

fn decl_names(decl: &Decl) -> Vec<String> {
    match decl {
        Decl::TsInterface(i) => vec![i.id.sym.to_string()],
        Decl::TsTypeAlias(t) => vec![t.id.sym.to_string()],
        Decl::TsEnum(e) => vec![e.id.sym.to_string()],
        Decl::Class(c) => vec![c.ident.sym.to_string()],
        // A `const NAME =` whose value is a call or a member read: a schema
        // built by any library.
        Decl::Var(v) => v
            .decls
            .iter()
            .filter_map(|d| match (&d.name, &d.init) {
                (Pat::Ident(id), Some(init))
                    if matches!(
                        crate::graphql_document_sites::unwrap_expression(init),
                        Expr::Call(_) | Expr::Member(_)
                    ) =>
                {
                    Some(id.id.sym.to_string())
                }
                _ => None,
            })
            .collect(),
        _ => Vec::new(),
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
    let line = |at: swc_common::BytePos| source_map.lookup_char_pos(at).line as u32;
    let mut parsed = Parsed::default();
    for item in &module.body {
        match item {
            ModuleItem::Stmt(Stmt::Decl(decl)) => {
                for name in decl_names(decl) {
                    let span = decl.span();
                    parsed.decls.push(DeclAt {
                        name,
                        start: line(span.lo),
                        end: line(span.hi),
                    });
                }
            }
            ModuleItem::ModuleDecl(ModuleDecl::ExportDecl(export)) => {
                for name in decl_names(&export.decl) {
                    parsed.decls.push(DeclAt {
                        name,
                        start: line(export.span.lo),
                        end: line(export.span.hi),
                    });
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

type Lines = Rc<Vec<String>>;

/// Reads the files a packet is cut from, once each, under one repository
/// root.
pub(crate) struct Spanner<'a> {
    repos: &'a [&'a CloudRepoData],
    root: &'a Path,
    root_str: String,
    root_canonical: PathBuf,
    files: HashMap<String, Option<Lines>>,
    parsed: HashMap<String, Option<Rc<Parsed>>>,
    resolver: BindingResolver,
    workspace: WorkspaceIndex,
    /// Name -> the files that declare it at the start of a line, by path.
    declared: Option<HashMap<String, Vec<String>>>,
}

impl<'a> Spanner<'a> {
    pub(crate) fn new(repos: &'a [&'a CloudRepoData], root: &'a Path) -> Self {
        // The index every type request resolves specifiers through: packages
        // and aliases as well as relative paths.
        let workspace = WorkspaceIndex::build_with_aliases(root, None);
        Self {
            repos,
            root,
            root_str: root.to_string_lossy().to_string(),
            root_canonical: root.canonicalize().unwrap_or_else(|_| root.to_path_buf()),
            files: HashMap::new(),
            parsed: HashMap::new(),
            resolver: BindingResolver::with_workspace(workspace.clone()),
            workspace,
            declared: None,
        }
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
        let call_file = self.relative(&outcome.consumer_file);
        let line = outcome.consumer_line;
        let file_len = self.len(&call_file);
        if line == 0 || line > file_len {
            return Err(NotListed::Unreadable);
        }
        // The call: its holder, whole or cut around the call.
        let holder = holder_definition(
            &consumer.function_definitions,
            &call_file,
            line,
            &self.root_str,
        );
        let (start, end) = match holder {
            Some(h) => {
                let (a, b) = (h.line_number.max(1), h.end_line.min(file_len));
                if b < a || b - a + 1 <= CALL_WHOLE_LINES {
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
        let call_text = self
            .lines(&call_file)
            .and_then(|l| l.get(line as usize - 1).cloned())
            .unwrap_or_default();
        if let Some(holder) = holder {
            for helper in self.helpers_of(consumer, holder, &call_text, line) {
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
        }
        // The route.
        let route = self
            .route_of(producer, outcome)
            .ok_or(NotListed::NoRouteSpan)?;
        let (route_span, n) = self
            .span(SpanRole::Route, &route, None, None)
            .ok_or(NotListed::NoRouteSpan)?;
        chars += n;
        let route_text = self
            .text(&route.file, route.start, route.end)
            .unwrap_or_default();
        spans.push(route_span);
        // The types each end names.
        let consumer_types = self.types_for(&consumer_texts);
        let producer_types = self.types_for(&[(route.file.clone(), route_text)]);
        let mut shown: HashSet<(String, u32)> = HashSet::new();
        for (side, found) in [
            (TypeSide::Consumer, consumer_types),
            (TypeSide::Producer, producer_types),
        ] {
            for spot in found {
                if !shown.insert((spot.file.clone(), spot.start)) {
                    continue;
                }
                if let Some((span, n)) = self.span(SpanRole::Type, &spot, Some(side), None) {
                    chars += n;
                    spans.push(span);
                }
            }
        }
        let part = match outcome.type_kind {
            ManifestTypeKind::Request => "request",
            ManifestTypeKind::Response => "response",
        };
        Ok(PacketSpans {
            pair_id: crate::analyzer::type_pair_key(outcome),
            part: part.to_string(),
            spans,
            call_holder,
            pre_cut_chars: chars,
        })
    }

    /// The same-repo bodies the holder's call goes into: at most
    /// [`MAX_HELPERS`], each cut to [`MAX_HELPER_LINES`] from its first line.
    fn helpers_of(
        &mut self,
        repo: &CloudRepoData,
        holder: &crate::visitor::FunctionDefinition,
        call_text: &str,
        line: u32,
    ) -> Vec<Spot> {
        let holder_file =
            crate::site_rows::relative(self.root, &holder.file_path.to_string_lossy());
        let own = |call: &&crate::visitor::FunctionCallRef| {
            call.possible_through.is_none()
                && !(call.name == holder.name
                    && crate::site_rows::relative(self.root, &call.file_path) == holder_file)
        };
        let named_on_line = |call: &&crate::visitor::FunctionCallRef| {
            let last = call.name.rsplit('.').next().unwrap_or(&call.name);
            !last.is_empty() && call_text.contains(&format!("{last}("))
        };
        let mut chosen: Vec<&crate::visitor::FunctionCallRef> = holder
            .calls
            .iter()
            .filter(own)
            .filter(|c| c.call_site_line == line)
            .collect();
        if chosen.is_empty() {
            chosen = holder
                .calls
                .iter()
                .filter(own)
                .filter(named_on_line)
                .collect();
        }
        let mut found = Vec::new();
        for call in chosen {
            let file = crate::site_rows::relative(self.root, &call.file_path);
            let Ok(def) = crate::claim_queue::definition_at(
                &repo.function_definitions,
                self.root,
                &file,
                &call.name,
            ) else {
                continue;
            };
            let end = repo
                .function_definitions
                .values()
                .find(|d| {
                    d.name == def.name
                        && d.line_number == def.line
                        && crate::site_rows::relative(self.root, &d.file_path.to_string_lossy())
                            == def.file
                })
                .map_or(def.line, |d| d.end_line);
            let len = self.len(&def.file);
            found.push(Spot {
                end: end.min(def.line + MAX_HELPER_LINES - 1).min(len),
                start: def.line,
                name: Some(def.name),
                file: def.file,
            });
            if found.len() >= MAX_HELPERS {
                break;
            }
        }
        found
    }

    /// The code that registers the route, by the first rule that applies.
    fn route_of(&mut self, producer: &CloudRepoData, outcome: &PairCheckOutcome) -> Option<Spot> {
        let entry = producer
            .type_manifest
            .iter()
            .flatten()
            .find(|e| e.type_alias == outcome.producer_alias);
        let entry_at = entry.map(|e| (self.relative(&e.file_path), e.line_number));
        let endpoint = producer.mount_graph.as_ref().and_then(|graph| {
            graph
                .endpoints
                .iter()
                .find(|ep| {
                    crate::handler_span::split_location(&ep.file_location)
                        .is_some_and(|(file, line)| Some((self.relative(&file), line)) == entry_at)
                })
                .or_else(|| {
                    graph.endpoints.iter().find(|ep| {
                        ep.method.eq_ignore_ascii_case(&outcome.pseudo_method)
                            && (ep.full_path == outcome.identity || ep.path == outcome.identity)
                    })
                })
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
        // 3. The call or property that holds the route's path.
        let path = endpoint.map_or(outcome.identity.as_str(), |ep| ep.path.as_str());
        if let Some((start, end)) = self.path_call(&registering, path) {
            return Some(capped(&registering, start, end, MAX_PATH_CALL_LINES, len));
        }
        // 4. The endpoint row's handler span.
        let span = endpoint.and_then(|ep| ep.handler_span)?;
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

/// Every name a source file under `root` declares at the start of a line
/// (`type`, `interface`, `enum`, `class`, `const`), with its files in path
/// order. Tests, dependencies and build output are not read.
fn declarations_by_name(root: &Path) -> HashMap<String, Vec<String>> {
    static DECL: OnceLock<Regex> = OnceLock::new();
    let decl = DECL.get_or_init(|| {
        Regex::new(
            r"(?m)^[ \t]*(?:export[ \t]+)?(?:declare[ \t]+)?(?:abstract[ \t]+)?(?:type|interface|enum|class|const)[ \t]+([A-Z][A-Za-z0-9_]{2,})\b",
        )
        .unwrap()
    });
    let mut files: Vec<String> = ignore::WalkBuilder::new(root)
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
            let is_test = rel.contains(".test.")
                || rel.contains(".spec.")
                || rel.contains("__tests__")
                || rel.contains("/test/");
            (matches!(ext, "ts" | "tsx" | "mts" | "cts") && !is_test).then_some(rel)
        })
        .collect();
    files.sort();
    let mut by_name: HashMap<String, Vec<String>> = HashMap::new();
    for file in files {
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
    let rows: Vec<serde_json::Value> = spans
        .spans
        .iter()
        .map(|s| {
            serde_json::json!([
                s.role.word(),
                s.file,
                s.name,
                s.side.map(TypeSide::word),
                s.sha256,
                s.mark.map(|m| m.saturating_sub(s.start)),
            ])
        })
        .collect();
    let preimage = serde_json::json!([PACKET_TAG, spans.pair_id, spans.part, rows]);
    super::type_queue::sha256_hex(&preimage.to_string())
}

/// sha256 over `["pair-stale/1", pair_id, call holder]`: the same for every
/// edit of the packet, so an edited answer is stale and not unknown.
pub(crate) fn stale_key(spans: &PacketSpans) -> String {
    let preimage = serde_json::json!([STALE_TAG, spans.pair_id, spans.call_holder]);
    super::type_queue::sha256_hex(&preimage.to_string())
}
