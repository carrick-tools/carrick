//! The compiler engine's pass over the pairs a model placed after the scan.
//!
//! A model finds which call reaches which server code for the calls the scan
//! did not pair, and the cloud runner stores them as one `carrick.matched/1`
//! record (`tests/fixtures/matched-record/README.md` pins its shape). This
//! pass reads that record and the repository at the record's commit, and
//! writes the record back with what the compiler engine says of each pair:
//!
//! - `sides.<side>.compiler` on the four sides of every pair. The response
//!   sides (`caller_expects`, `server_returns`) are read by the scan's own
//!   type stage ([`crate::engine::matched_types`]); the request sides are not
//!   read in this build and say `request_side_not_read`, so a model's
//!   reading can fill them.
//! - `verdicts.compiler`: the one judge's verdict, or `cannot_tell` with the
//!   reason it was not judged in `detail`. A verdict never gates.
//! - `wrapper`: where the caller's call sits inside a function of the
//!   repository's own code, that function and the calls of it the compiler's
//!   position rows name, one level up.
//! - the top-level `engine` block.
//!
//! Which kinds are read ([`reading_of`]): a `route` and a `function` (a call
//! to a deployed function) at both ends, judged; a `table` and a
//! `database_function` at the caller only, never judged; a `graphql_field`,
//! `procedure`, `event`, `topic`, `queue` or `other` pair at neither end in
//! this build, each end saying `protocol_not_read`.
//!
//! A `carrick.matched/2` record (ends, not pairs) is read end by end
//! ([`annotate_ends`]): each HTTP end gets a `type`, the response type the
//! same type stage reads at its `file:line`, or the reason it has none.
//!
//! Nothing else in the record is changed. The pass writes no blob, rows file
//! or store entry: those are read, never rewritten. The compiler processes
//! it starts may leave their own caches under the repository root, as they
//! do in a scan (a Deno project's dependency cache). It runs in the cloud
//! runner after the model step and in the offline harness, never in a local
//! check.
//!
//! What decides each end:
//!
//! - **Which service reads a file** ([`owner_of`]): the deepest service whose
//!   directory holds it, else the first in `carrick.json` order whose
//!   `include` holds it, else the first sharing the longest leading path.
//! - **Which call the caller's line names** ([`locate_call`]): the outermost
//!   call, `new` or tagged template that starts on the line; a `.then`,
//!   `.catch` or `.finally` on a call is read as that call. A line two pairs
//!   name with different operations names no one call: both say
//!   `several_sites_on_line`.
//! - **Whether the caller's call goes through the repository's own code**:
//!   the compiler's `call` row at the call names the callee's declaration;
//!   a callee in the repository's own source is judged only when it hands
//!   back the parsed body ([`crate::call_through::OwnCode`]).

use std::cell::RefCell;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use serde_json::{Map, Value, json};
use swc_common::{
    BytePos, SourceMap, Span, Spanned,
    errors::{ColorConfig, Handler},
    sync::Lrc,
};
use swc_ecma_ast::{
    CallExpr, Callee, ClassMethod, ClassProp, Expr, FnDecl, KeyValueProp, MemberProp, MethodProp,
    NewExpr, OptCall, Pat, PrivateMethod, PropName, TaggedTpl, VarDeclarator,
};
use swc_ecma_visit::{Visit, VisitWith};
use tracing::warn;

use crate::call_through::OwnCode;
use crate::cloud_storage::CloudRepoData;
use crate::config::Config;
use crate::engine::matched_types::{
    MatchedEnd, MatchedEndTypes, MatchedPair, MatchedPairTypes, MatchedProtocol, MatchedService,
    MatchedVerdict, PassLimits, SERVICE_OVER_BUDGET, ServiceEnd, ServiceRun, repo_file,
    type_matched_pairs,
};
use crate::engine::type_reach::{REACH_ANSWER_VERSION, ReachAnswerFile, root_key};
use crate::position_rows::{FileRows, Kind, POSITIONS_DIR, Row};
use crate::services::type_sidecar::VerdictBucket;
use crate::swc_scanner::SWC_SPAN_BASE;

/// The command the cloud runner and the offline harness run:
/// `carrick __matched-pass <record> --repo <dir> --out <file> [--store <dir>]
/// [--ceiling-secs <n>] [--base <commit>] [--reach <file>]`. Internal, so it
/// is listed in no help text.
pub const COMMAND: &str = "__matched-pass";

/// How long the pass may run: its share of the runner's window after the
/// model step. The pass owns this deadline. A service not started by then
/// states `budget_exhausted` at each end; the service running at it is
/// stopped (its compiler process killed), and states `service_over_budget`
/// when it was the first one started, `budget_exhausted` otherwise. The
/// record is written either way.
pub const CEILING: Duration = Duration::from_secs(540);

/// The record's word for a request side, which this build does not read.
pub const REQUEST_SIDE_NOT_READ: &str = "request_side_not_read";

/// Wrapper reasons: the caller's call sits in no function of its file; no
/// rows file holds the repository's calls; the caller's call was not found.
const NOT_IN_WRAPPER: &str = "not_in_wrapper";
const ROWS_MISSING: &str = "rows_missing";
const NOT_LOCATED: &str = "not_located";
const SEVERAL_SITES_ON_LINE: &str = "several_sites_on_line";
const PROTOCOL_NOT_READ: &str = "protocol_not_read";
const NOT_TYPESCRIPT_SOURCE: &str = "not_typescript_source";

/// A record's type text is at most this many UTF-8 bytes, and a verdict's
/// `detail` at most this many UTF-16 units: the cloud refuses the whole record
/// past either (`lambdas/_shared/matched_record_core.ts` in carrick-cloud).
const MAX_TYPE_TEXT_BYTES: usize = 16_384;
const MAX_DETAIL_UNITS: usize = 500;
const MAX_WRAPPER_CALLERS: usize = 200;

/// The most pairs a record holds (the cloud refuses more).
const MAX_PAIRS: usize = 5_000;

/// Why a caller's verdict was skipped when the compiler's rows do not say
/// where its call goes: the own-code sentence would claim more than is known.
pub(crate) const CALLEE_NOT_READ: &str = "the compiler's rows do not say which function the call reaches, so whether it hands back the response unchanged is not known and the pair was not judged";

/// Why a pair whose server is a table or a database function is not judged.
pub(crate) const SERVER_NOT_READ: &str = "the server end is a table or a database function, which the compiler engine does not read as a response body, so the pair was not judged";

/// How the engine reads a pair of one `operation.kind`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Reading {
    /// Both response sides are read and the pair is judged: a route, and a
    /// call to a deployed function whose handler is TypeScript source.
    BothEnds,
    /// Only the caller's response side is read; the server end and the
    /// verdict are not: a table or a database function.
    CallerOnly,
    /// Neither end is read in this build: a GraphQL field, a procedure, an
    /// event, a topic, a queue, or any other kind. Each says
    /// `protocol_not_read`.
    Neither,
}

pub(crate) fn reading_of(kind: &str) -> Reading {
    match kind {
        "route" | "function" => Reading::BothEnds,
        "table" | "database_function" => Reading::CallerOnly,
        _ => Reading::Neither,
    }
}

/// How a file's service was decided ([`owner_of`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Owner {
    Directory,
    Include,
    Nearest,
}

/// The one gate every file name of the record passes before it is read,
/// probed or handed to the type stage. The record is written by a model, so
/// a name is refused when it is absolute, holds a `.`, `..` or empty segment,
/// a backslash, a NUL or a `.git` segment, or when the file it names, with
/// every symlink followed, sits outside `root` or under a `.git` folder. A
/// name that passes comes back as that canonical path. A refused or absent
/// file is [`NOT_LOCATED`]: no new reason word. The rule itself is the type
/// stage's [`repo_file`], so both ask one function.
fn checked_path(root: &Path, file: &str) -> Result<PathBuf, &'static str> {
    repo_file(root, file).ok_or(NOT_LOCATED)
}

fn trim_dir(dir: &str) -> &str {
    let dir = dir.trim_matches('/');
    let dir = dir.strip_prefix("./").unwrap_or(dir);
    if dir == "." { "" } else { dir }
}

fn holds(dir: &str, file: &str) -> bool {
    dir.is_empty() || file == dir || file.starts_with(&format!("{dir}/"))
}

/// The service whose program reads `file` (repo-relative): the deepest whose
/// `directory` holds it; else the first, in `carrick.json` order, whose
/// `include` holds it; else the first sharing the longest leading path with
/// it. `None` only with no service at all.
pub(crate) fn owner_of(file: &str, services: &[Config]) -> Option<(usize, Owner)> {
    let by_directory = services
        .iter()
        .enumerate()
        .filter_map(|(index, service)| {
            let dir = trim_dir(service.directory.as_deref().unwrap_or(""));
            holds(dir, file).then_some((index, dir.len()))
        })
        // The deepest; on a tie, the first declared.
        .min_by_key(|(index, depth)| (std::cmp::Reverse(*depth), *index));
    if let Some((index, _)) = by_directory {
        return Some((index, Owner::Directory));
    }
    if let Some(index) = services.iter().position(|service| {
        service
            .include
            .iter()
            .any(|include| holds(trim_dir(include), file))
    }) {
        return Some((index, Owner::Include));
    }
    let segments: Vec<&str> = file.split('/').collect();
    services
        .iter()
        .enumerate()
        .map(|(index, service)| {
            let dir = trim_dir(service.directory.as_deref().unwrap_or(""));
            let shared = dir
                .split('/')
                .zip(&segments)
                .take_while(|(a, b)| a == *b)
                .count();
            (index, shared)
        })
        .min_by_key(|(index, shared)| (std::cmp::Reverse(*shared), *index))
        .map(|(index, _)| (index, Owner::Nearest))
}

/// One call, `new` or tagged template of a file, in SWC positions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Site {
    lo: u32,
    hi: u32,
    line: u32,
    /// For `X.then(..)`, `X.catch(..)` or `X.finally(..)` where `X` is a
    /// call: `X`'s span.
    peel: Option<(u32, u32)>,
}

impl Site {
    fn contains(&self, other: &Site) -> bool {
        self.lo <= other.lo && other.hi <= self.hi && (self.lo, self.hi) != (other.lo, other.hi)
    }
}

/// A function of a file a call can resolve to: where it runs, and the lines
/// its declaration is written on (the node's first line and its name's).
#[derive(Debug, Clone, PartialEq, Eq)]
struct Definition {
    lo: u32,
    hi: u32,
    name: String,
    start_line: u32,
    name_line: u32,
}

struct FileSites<'a> {
    cm: &'a Lrc<SourceMap>,
    sites: Vec<Site>,
    definitions: Vec<Definition>,
}

impl FileSites<'_> {
    fn offset(&self, pos: BytePos) -> u32 {
        self.cm.lookup_byte_offset(pos).pos.0 + SWC_SPAN_BASE
    }

    fn line(&self, pos: BytePos) -> u32 {
        self.cm.lookup_char_pos(pos).line as u32
    }

    fn site(&mut self, span: Span, peel: Option<Span>) {
        let site = Site {
            lo: self.offset(span.lo),
            hi: self.offset(span.hi),
            line: self.line(span.lo),
            peel: peel.map(|span| (self.offset(span.lo), self.offset(span.hi))),
        };
        self.sites.push(site);
    }

    fn definition(&mut self, body: Span, start: BytePos, name: String, name_at: BytePos) {
        let definition = Definition {
            lo: self.offset(body.lo),
            hi: self.offset(body.hi),
            name,
            start_line: self.line(start),
            name_line: self.line(name_at),
        };
        self.definitions.push(definition);
    }
}

fn unwrap(expr: &Expr) -> &Expr {
    match expr {
        Expr::Paren(inner) => unwrap(&inner.expr),
        Expr::TsAs(inner) => unwrap(&inner.expr),
        Expr::TsSatisfies(inner) => unwrap(&inner.expr),
        Expr::TsNonNull(inner) => unwrap(&inner.expr),
        Expr::TsTypeAssertion(inner) => unwrap(&inner.expr),
        Expr::TsConstAssertion(inner) => unwrap(&inner.expr),
        other => other,
    }
}

fn is_function(expr: &Expr) -> bool {
    matches!(unwrap(expr), Expr::Arrow(_) | Expr::Fn(_))
}

fn is_call(expr: &Expr) -> bool {
    matches!(
        unwrap(expr),
        Expr::Call(_) | Expr::New(_) | Expr::TaggedTpl(_) | Expr::OptChain(_)
    )
}

fn prop_name(key: &PropName) -> Option<String> {
    match key {
        PropName::Ident(ident) => Some(ident.sym.to_string()),
        PropName::Str(text) => Some(text.value.to_string_lossy().into_owned()),
        _ => None,
    }
}

impl Visit for FileSites<'_> {
    fn visit_call_expr(&mut self, node: &CallExpr) {
        let peel = match &node.callee {
            Callee::Expr(callee) => match unwrap(callee) {
                Expr::Member(member)
                    if matches!(&member.prop, MemberProp::Ident(prop)
                        if matches!(prop.sym.as_ref(), "then" | "catch" | "finally"))
                        && is_call(&member.obj) =>
                {
                    Some(unwrap(&member.obj).span())
                }
                _ => None,
            },
            _ => None,
        };
        self.site(node.span, peel);
        node.visit_children_with(self);
    }

    fn visit_opt_call(&mut self, node: &OptCall) {
        self.site(node.span, None);
        node.visit_children_with(self);
    }

    fn visit_new_expr(&mut self, node: &NewExpr) {
        self.site(node.span, None);
        node.visit_children_with(self);
    }

    fn visit_tagged_tpl(&mut self, node: &TaggedTpl) {
        self.site(node.span, None);
        node.visit_children_with(self);
    }

    fn visit_fn_decl(&mut self, node: &FnDecl) {
        let start = node.ident.span.lo.min(node.function.span.lo);
        self.definition(
            node.function.span,
            start,
            node.ident.sym.to_string(),
            node.ident.span.lo,
        );
        node.visit_children_with(self);
    }

    fn visit_class_method(&mut self, node: &ClassMethod) {
        if let Some(name) = prop_name(&node.key) {
            self.definition(node.span, node.span.lo, name, node.key.span().lo);
        }
        node.visit_children_with(self);
    }

    fn visit_private_method(&mut self, node: &PrivateMethod) {
        let name = format!("#{}", node.key.name);
        self.definition(node.span, node.span.lo, name, node.key.span.lo);
        node.visit_children_with(self);
    }

    fn visit_method_prop(&mut self, node: &MethodProp) {
        if let Some(name) = prop_name(&node.key) {
            let start = node.key.span().lo;
            self.definition(node.function.span, start, name, start);
        }
        node.visit_children_with(self);
    }

    fn visit_key_value_prop(&mut self, node: &KeyValueProp) {
        if is_function(&node.value)
            && let Some(name) = prop_name(&node.key)
        {
            let start = node.key.span().lo;
            self.definition(unwrap(&node.value).span(), start, name, start);
        }
        node.visit_children_with(self);
    }

    fn visit_class_prop(&mut self, node: &ClassProp) {
        if let Some(value) = node.value.as_deref()
            && is_function(value)
            && let Some(name) = prop_name(&node.key)
        {
            self.definition(unwrap(value).span(), node.span.lo, name, node.key.span().lo);
        }
        node.visit_children_with(self);
    }

    fn visit_var_declarator(&mut self, node: &VarDeclarator) {
        if let (Pat::Ident(binding), Some(init)) = (&node.name, node.init.as_deref()) {
            let name = binding.id.sym.to_string();
            let body = match unwrap(init) {
                function @ (Expr::Arrow(_) | Expr::Fn(_)) => Some(function.span()),
                // `const load = useCallback(async () => .., [])`: the
                // function handed first to the call that makes the value.
                Expr::Call(call) => call
                    .args
                    .first()
                    .filter(|arg| arg.spread.is_none() && is_function(&arg.expr))
                    .map(|arg| unwrap(&arg.expr).span()),
                _ => None,
            };
            if let Some(body) = body {
                self.definition(body, node.span.lo, name, binding.id.span.lo);
            }
        }
        node.visit_children_with(self);
    }
}

#[cfg(test)]
thread_local! {
    /// Every file [`read_file_sites`] was asked to parse on this thread, for
    /// the tests that prove a file is parsed once and nothing outside the
    /// repository is opened.
    static PARSED: RefCell<Vec<PathBuf>> = const { RefCell::new(Vec::new()) };
}

/// A file's calls and functions, as the scanner's parser reads it. `None` for
/// a file that does not parse.
fn read_file_sites(path: &Path) -> Option<(Vec<Site>, Vec<Definition>)> {
    #[cfg(test)]
    PARSED.with(|parsed| parsed.borrow_mut().push(path.to_path_buf()));
    let cm: Lrc<SourceMap> = Default::default();
    let handler = Handler::with_tty_emitter(ColorConfig::Never, false, false, Some(cm.clone()));
    let module = crate::parser::parse_file(path, &cm, &handler)?;
    let mut sites = FileSites {
        cm: &cm,
        sites: Vec::new(),
        definitions: Vec::new(),
    };
    module.visit_with(&mut sites);
    Some((sites.sites, sites.definitions))
}

/// Which call a caller's line names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Located {
    /// The call, in SWC positions.
    Call { lo: u32, hi: u32 },
    /// No call starts on the line.
    NoCall,
    /// More than one outermost call starts on the line.
    Several,
}

/// The call `line` names among `sites`: the outermost starting on it, read
/// through `.then`, `.catch` and `.finally` to the call they are chained on.
fn locate_call(sites: &[Site], line: u32) -> Located {
    let on_line: Vec<&Site> = sites.iter().filter(|site| site.line == line).collect();
    let outermost: Vec<&Site> = on_line
        .iter()
        .copied()
        .filter(|site| !on_line.iter().any(|outer| outer.contains(site)))
        .collect();
    let mut chosen = match outermost.as_slice() {
        [] => return Located::NoCall,
        [one] => **one,
        _ => return Located::Several,
    };
    while let Some((lo, hi)) = chosen.peel {
        match sites.iter().find(|site| (site.lo, site.hi) == (lo, hi)) {
            Some(inner) => chosen = *inner,
            None => break,
        }
    }
    Located::Call {
        lo: chosen.lo,
        hi: chosen.hi,
    }
}

/// The innermost function of `definitions` the call at `lo..hi` runs in.
fn enclosing(definitions: &[Definition], lo: u32, hi: u32) -> Option<&Definition> {
    definitions
        .iter()
        .filter(|definition| definition.lo <= lo && hi <= definition.hi)
        .min_by_key(|definition| definition.hi - definition.lo)
}

/// The line a UTF-16 offset of `content` falls on, as the compiler counts
/// both (a leading BOM dropped).
fn line_of_utf16(content: &str, offset: u32) -> u32 {
    let body = content.strip_prefix('\u{feff}').unwrap_or(content);
    let mut units = 0u32;
    let mut line = 1u32;
    for character in body.chars() {
        if units >= offset {
            break;
        }
        units += character.len_utf16() as u32;
        if character == '\n' {
            line += 1;
        }
    }
    line
}

/// Every service's compiler rows the scan landed, by repo-relative file. A
/// file whose bytes on disk hash otherwise than its rows' holds stale rows
/// and is left out: it reads as a file with no rows, never as a guess.
pub(crate) struct Rows {
    files: HashMap<String, Vec<Row>>,
    /// Whether any rows file was read at all.
    any: bool,
    /// The repository root the callers' files are read under.
    root: PathBuf,
    /// Built once: for each file the compiler declares a callee in, the
    /// calls of it as `(declaration line, caller file, call start)`.
    callers_by_declaration: HashMap<String, Vec<(u32, String, u32)>>,
    /// Each caller file's text, read the first time a wrapper asks for it.
    texts: RefCell<HashMap<String, Option<String>>>,
}

impl Rows {
    fn new(root: &Path, files: HashMap<String, Vec<Row>>, any: bool) -> Self {
        let mut callers_by_declaration: HashMap<String, Vec<(u32, String, u32)>> = HashMap::new();
        for (caller, rows) in &files {
            for row in rows.iter().filter(|row| row.kind() == Kind::Call) {
                if let (Some(file), Some(line)) = (row.decl_file(), row.decl_line()) {
                    callers_by_declaration
                        .entry(file.to_string())
                        .or_default()
                        .push((line, caller.clone(), row.start()));
                }
            }
        }
        Self {
            files,
            any,
            root: root.to_path_buf(),
            callers_by_declaration,
            texts: RefCell::new(HashMap::new()),
        }
    }

    fn read(repo: &Path, paths: &[PathBuf]) -> Self {
        let mut files: HashMap<String, Vec<Row>> = HashMap::new();
        let mut any = false;
        for path in paths {
            let rows = match crate::position_rows::read_rows_file(path) {
                Ok(rows) => rows,
                Err(e) => {
                    warn!("matched pass: rows not read: {e}");
                    continue;
                }
            };
            any = true;
            for FileRows { f, h, r, .. } in rows.files {
                let fresh = checked_path(repo, &f)
                    .ok()
                    .and_then(|path| std::fs::read(path).ok())
                    .is_some_and(|bytes| {
                        h.as_deref() == Some(crate::position_rows::content_hash(&bytes).as_str())
                    });
                if fresh {
                    files.entry(f).or_default().extend(r);
                }
            }
        }
        Self::new(repo, files, any)
    }

    /// The `call` row at the UTF-16 span `start..end` of `file`.
    fn call_at(&self, file: &str, start: u32, end: u32) -> Option<&Row> {
        self.files
            .get(file)?
            .iter()
            .find(|row| row.kind() == Kind::Call && row.start() == start && row.end() == end)
    }

    /// The calls whose callee the compiler declares at `file` on one of
    /// `lines`: `(file, line)` of each, sorted, once each.
    fn callers_of(&self, file: &str, lines: &[u32]) -> Vec<(String, u32)> {
        let mut found: BTreeSet<(String, u32)> = BTreeSet::new();
        let Some(calls) = self.callers_by_declaration.get(file) else {
            return Vec::new();
        };
        let mut texts = self.texts.borrow_mut();
        for (_, caller, start) in calls.iter().filter(|(line, ..)| lines.contains(line)) {
            let text = texts.entry(caller.clone()).or_insert_with(|| {
                let path = checked_path(&self.root, caller).ok()?;
                std::fs::read_to_string(path).ok()
            });
            if let Some(content) = text {
                found.insert((caller.clone(), line_of_utf16(content, *start)));
            }
        }
        found.into_iter().collect()
    }
}

fn is_declaration_file(file: &str) -> bool {
    [".d.ts", ".d.mts", ".d.cts"]
        .iter()
        .any(|suffix| file.ends_with(suffix))
}

/// Whether the compiler engine reads `file` as source: a source extension
/// ([`crate::file_finder::has_source_extension`]), not a declaration file.
fn is_compiler_source(file: &str) -> bool {
    crate::file_finder::has_source_extension(Path::new(file)) && !is_declaration_file(file)
}

/// Whether a declaration the compiler records sits in the repository's own
/// source: not the default library, not an installed package, not a
/// declaration file.
fn is_own_source(decl_file: &str) -> bool {
    !decl_file.starts_with("lib:")
        && !decl_file.starts_with("pkg:")
        && !decl_file
            .split('/')
            .any(|segment| segment == "node_modules")
        && !is_declaration_file(decl_file)
}

/// One pair of the record as the pass reads it.
#[derive(Debug, Clone)]
struct PairIn {
    caller_file: String,
    caller_line: u32,
    server_file: String,
    server_line: u32,
    kind: String,
    method: String,
    name: String,
}

fn pair_in(pair: &Value) -> Option<PairIn> {
    let end = |key: &str| -> Option<(String, u32)> {
        let end = pair.get(key)?;
        let file = end.get("file")?.as_str()?.to_string();
        let line = u32::try_from(end.get("line")?.as_u64()?).ok()?;
        (line >= 1).then_some((file, line))
    };
    let (caller_file, caller_line) = end("caller")?;
    let (server_file, server_line) = end("server")?;
    let operation = pair.get("operation")?;
    Some(PairIn {
        caller_file,
        caller_line,
        server_file,
        server_line,
        kind: operation.get("kind")?.as_str()?.to_string(),
        method: operation.get("method")?.as_str()?.to_string(),
        name: operation.get("name")?.as_str()?.to_string(),
    })
}

/// What the scanner read at a pair's caller before any type is asked.
#[derive(Debug, Clone, PartialEq, Eq)]
struct CallerRead {
    /// The located call in compiler positions, or why there is none.
    span: Result<(u32, u32), &'static str>,
    /// See [`MatchedEnd::hands_back_body`].
    hands_back_body: Option<bool>,
    /// Whether the compiler's rows named no callee at the located call.
    callee_unread: bool,
    wrapper: Value,
}

/// The service each pair's ends belong to, and the services' own settings.
struct Repo<'a> {
    services: &'a [Config],
    names: Vec<String>,
}

impl Repo<'_> {
    fn service_of(&self, file: &str) -> String {
        owner_of(file, self.services)
            .map(|(index, _)| self.names[index].clone())
            .unwrap_or_default()
    }
}

fn read_caller(
    repo: &Path,
    pair: &PairIn,
    several: bool,
    rows: &Rows,
    own: &OwnCode,
    parsed: &mut HashMap<String, Option<ParsedFile>>,
) -> CallerRead {
    let unread = |reason: &'static str| CallerRead {
        span: Err(reason),
        hands_back_body: None,
        callee_unread: false,
        wrapper: json!({ "reason": reason }),
    };
    let file = parsed.entry(pair.caller_file.clone()).or_insert_with(|| {
        let path = checked_path(repo, &pair.caller_file).ok()?;
        let content = std::fs::read_to_string(&path).ok()?;
        let (sites, definitions) = read_file_sites(&path)?;
        Some((content, sites, definitions))
    });
    let Some((content, sites, definitions)) = file.as_ref() else {
        return unread(NOT_LOCATED);
    };
    if several {
        return unread(SEVERAL_SITES_ON_LINE);
    }
    let (lo, hi) = match locate_call(sites, pair.caller_line) {
        Located::Call { lo, hi } => (lo, hi),
        Located::NoCall => return unread(NOT_LOCATED),
        Located::Several => return unread(SEVERAL_SITES_ON_LINE),
    };
    let start = crate::utils::sidecar_position(content, lo);
    let end = crate::utils::sidecar_position(content, hi);

    let wrapper = match enclosing(definitions, lo, hi) {
        _ if !rows.any => json!({ "reason": ROWS_MISSING }),
        None => json!({ "reason": NOT_IN_WRAPPER }),
        Some(definition) => {
            let mut lines = vec![definition.name_line, definition.start_line];
            lines.dedup();
            let callers = rows.callers_of(&pair.caller_file, &lines);
            json!({
                "name": definition.name,
                "file": pair.caller_file,
                "line": definition.name_line,
                "callers": callers
                    .iter()
                    .take(MAX_WRAPPER_CALLERS)
                    .map(|(file, line)| json!({ "file": file, "line": line }))
                    .collect::<Vec<_>>(),
                "callers_total": callers.len(),
            })
        }
    };

    // Where the call goes: a callee of the repository's own source is
    // judged only when it hands back the parsed body; a library's or the
    // platform's call is the client's own and is judged; a call the rows do
    // not name is not judged.
    let (hands_back_body, callee_unread) = match rows.call_at(&pair.caller_file, start, end) {
        Some(row) => match (row.decl_file(), row.decl_line()) {
            (Some(file), Some(line)) if is_own_source(file) => {
                (Some(own.hands_back_parse(file, line)), false)
            }
            (Some(_), _) => (None, false),
            _ => (Some(false), true),
        },
        None => (Some(false), true),
    };
    CallerRead {
        span: Ok((start, end)),
        hands_back_body,
        callee_unread,
        wrapper,
    }
}

/// A caller file as read once: its text, its calls and its functions.
type ParsedFile = (String, Vec<Site>, Vec<Definition>);

/// A pair's operation: kind, method, name.
type Operation<'a> = (&'a str, &'a str, &'a str);

/// A stored blob of one of the repository's services, with its rows file.
struct Stored {
    /// `None` for a service whose rows alone are in the store: the cloud
    /// runner lands rows without blobs ([`crate::position_rows::RUNNER_ROWS_DIR_ENV`]).
    blob: Option<CloudRepoData>,
    rows: PathBuf,
}

/// The blobs of `services` in `store`, matched by the repository's name
/// (`owner/name` or `name`) and the service's.
fn read_store(
    store: &Path,
    repo_name: &str,
    names: &[String],
    service_names: &[Option<String>],
) -> HashMap<String, Stored> {
    let short = repo_name.rsplit('/').next().unwrap_or(repo_name);
    let mut found = HashMap::new();
    let Ok(entries) = std::fs::read_dir(store) else {
        return found;
    };
    for path in entries.filter_map(|entry| entry.ok().map(|entry| entry.path())) {
        if path.extension().is_none_or(|ext| ext != "json") {
            continue;
        }
        let Ok(bytes) = std::fs::read(&path) else {
            continue;
        };
        let Ok(blob) = serde_json::from_slice::<CloudRepoData>(&bytes) else {
            continue;
        };
        if blob.repo_name != repo_name && blob.repo_name != short {
            continue;
        }
        let service = blob
            .service_name
            .clone()
            .unwrap_or_else(|| short.to_string());
        if !names.contains(&service) {
            continue;
        }
        let stem = crate::cloud_storage::blob_stem(&blob.repo_name, blob.service_name.as_deref());
        let rows = store.join(POSITIONS_DIR).join(format!("{stem}.jsonl.gz"));
        found.insert(
            service,
            Stored {
                blob: Some(blob),
                rows,
            },
        );
    }
    // A service with rows and no blob (the cloud runner keeps rows only).
    for (name, service_name) in names.iter().zip(service_names) {
        if found.contains_key(name) {
            continue;
        }
        for repo in [repo_name, short] {
            let stem = crate::cloud_storage::blob_stem(repo, service_name.as_deref());
            let rows = store.join(POSITIONS_DIR).join(format!("{stem}.jsonl.gz"));
            if rows.exists() {
                found.insert(name.clone(), Stored { blob: None, rows });
                break;
            }
        }
    }
    found
}

/// `text` cut to at most `units` UTF-16 units.
fn cut_utf16(text: &str, units: usize) -> String {
    let mut used = 0;
    text.chars()
        .take_while(|character| {
            used += character.len_utf16();
            used <= units
        })
        .collect()
}

/// The compiler's reading of a response side. A type is stored as text when
/// nothing is said beside it, or when the only top types inside it are ones
/// the source writes (`declared`: a member typed `unknown`), since that is
/// the type the source states. Any other reason beside a type leaves the side
/// to that reason, so a model's reading can fill it.
fn reading(end: &MatchedEndTypes, file: &str, line: u32) -> Value {
    if let Some(read) = &end.type_read {
        let text = read.expanded.trim();
        let concrete = !text.is_empty() && !matches!(text, "any" | "unknown");
        if concrete && matches!(end.reason.as_deref(), None | Some("declared")) {
            if text.len() <= MAX_TYPE_TEXT_BYTES {
                return json!({ "text": text, "evidence": { "file": file, "line": line } });
            }
            return json!({ "reason": "type_too_large" });
        }
    }
    json!({ "reason": end.reason.clone().unwrap_or_else(|| "not_recorded".to_string()) })
}

/// The compiler's verdict on a pair, graded on the record's scale.
fn skipped_verdict(detail: &str) -> Value {
    json!({
        "grade": "cannot_tell",
        "compiler_verdict": "unverifiable",
        "detail": cut_utf16(detail, MAX_DETAIL_UNITS),
    })
}

fn verdict(row: &MatchedPairTypes, callee_unread: bool) -> Value {
    let cannot_tell = skipped_verdict;
    let Some(judged) = &row.verdict else {
        return cannot_tell(
            row.verdict_reason
                .unwrap_or(crate::engine::matched_types::ENDS_NOT_READ),
        );
    };
    if let Some(skipped) = judged.skipped {
        return cannot_tell(if callee_unread {
            CALLEE_NOT_READ
        } else {
            skipped
        });
    }
    graded(judged)
}

fn graded(judged: &MatchedVerdict) -> Value {
    let detail = judged
        .diagnostic
        .as_deref()
        .or(judged.unresolved_reason.as_deref());
    let mut verdict = match judged.bucket {
        // A producer wider than its handler's return is never a break
        // (`VerdictBucket::ProducerWider`): on the wire it is compatible.
        VerdictBucket::Compatible | VerdictBucket::ProducerWider => {
            json!({ "grade": "agree", "compiler_verdict": "compatible" })
        }
        VerdictBucket::Incompatible => {
            json!({ "grade": Value::Null, "compiler_verdict": "incompatible" })
        }
        VerdictBucket::Unverifiable | VerdictBucket::GateCaughtBakedAny => {
            json!({ "grade": "cannot_tell", "compiler_verdict": "unverifiable" })
        }
    };
    if let Some(detail) = detail.filter(|detail| !detail.is_empty()) {
        verdict["detail"] = Value::String(cut_utf16(detail, MAX_DETAIL_UNITS));
    }
    verdict
}

/// The record's schema word, the only one this pass annotates.
const SCHEMA: &str = "carrick.matched/1";

/// The model step's record since carrick-cloud MR-4: ends, not pairs. Each end
/// is typed on its own by [`annotate_ends`].
const ENDS_SCHEMA: &str = "carrick.matched/2";

/// The four sides of a pair.
const SIDES: [&str; 4] = [
    "caller_expects",
    "caller_sends",
    "server_reads",
    "server_returns",
];

/// Whether the pass may write into `pair`: it is an object, and `sides`, each
/// side and `verdicts` are objects where present. Never replaces a value.
fn writable(pair: &Value) -> bool {
    let object_or_absent = |value: Option<&Value>| value.is_none_or(Value::is_object);
    let sides = pair.get("sides");
    pair.is_object()
        && object_or_absent(sides)
        && SIDES
            .iter()
            .all(|side| object_or_absent(sides.and_then(|sides| sides.get(*side))))
        && object_or_absent(pair.get("verdicts"))
}

/// Put `value` at `pair.sides.<side>.compiler`, keeping whatever else the
/// side holds (a model's reading). `pair` passed [`writable`].
fn put_side(pair: &mut Map<String, Value>, side: &str, value: Value) {
    let sides = pair
        .entry("sides")
        .or_insert_with(|| Value::Object(Map::new()));
    let slot = sides
        .as_object_mut()
        .expect("sides is an object")
        .entry(side)
        .or_insert_with(|| Value::Object(Map::new()));
    slot.as_object_mut()
        .expect("the side is an object")
        .insert("compiler".to_string(), value);
}

fn put_verdict(pair: &mut Map<String, Value>, value: Value) {
    let verdicts = pair
        .entry("verdicts")
        .or_insert_with(|| Value::Object(Map::new()));
    verdicts
        .as_object_mut()
        .expect("verdicts is an object")
        .insert("compiler".to_string(), value);
}

/// The reason a pair's server end is not asked, if any.
fn server_reason(root: &Path, server_file: &str, kind: Reading) -> Option<&'static str> {
    // A table's or database function's server end is never asked: a schema
    // written in TypeScript is not a response body.
    match kind {
        Reading::CallerOnly if !is_compiler_source(server_file) => Some(NOT_TYPESCRIPT_SOURCE),
        Reading::CallerOnly => Some(PROTOCOL_NOT_READ),
        _ if !checked_path(root, server_file).is_ok_and(|path| path.is_file()) => Some(NOT_LOCATED),
        _ => None,
    }
}

/// Where the pass finds what it reads.
pub struct Inputs<'a> {
    /// The repository checked out at the record's commit.
    pub repo: &'a Path,
    /// The local store the scan wrote its blobs and rows to; `None` when
    /// there is none (every wrapper is `rows_missing`, every caller that
    /// goes through a call the rows do not name is not judged).
    pub store: Option<&'a Path>,
    /// The engine's entry point; `None` when it was not found.
    pub sidecar: Option<&'a Path>,
    pub ceiling: Duration,
    /// The commit the types the record's ends hold were read at (`--base`).
    /// `None`: no type is kept, every end is read again.
    pub base: Option<&'a str>,
    /// The scan's file-level reach of this commit (`--reach`), when it wrote
    /// one.
    pub reach: Option<&'a ReachAnswerFile>,
}

/// What both record formats read before any end is asked: the repository's
/// services, what the scan stored for them, and the engine's service list.
struct Prepared {
    root: PathBuf,
    services: Vec<Config>,
    names: Vec<String>,
    rows: Rows,
    own: OwnCode,
    engine_services: Vec<MatchedService>,
}

impl Prepared {
    fn repo(&self) -> Repo<'_> {
        Repo {
            services: &self.services,
            names: self.names.clone(),
        }
    }
}

fn prepare(repo_name: &str, inputs: &Inputs<'_>) -> Result<Prepared, String> {
    let root = inputs
        .repo
        .canonicalize()
        .map_err(|e| format!("{}: {e}", inputs.repo.display()))?;
    let services = crate::service_derivation::resolve(&root)?.services;
    let short = repo_name
        .rsplit('/')
        .next()
        .unwrap_or(repo_name)
        .to_string();
    let names: Vec<String> = services
        .iter()
        .map(|service| {
            service
                .service_name
                .clone()
                .unwrap_or_else(|| short.clone())
        })
        .collect();

    let stored = inputs
        .store
        .map(|store| {
            let service_names: Vec<Option<String>> =
                services.iter().map(|s| s.service_name.clone()).collect();
            read_store(store, repo_name, &names, &service_names)
        })
        .unwrap_or_default();
    let mut row_paths: Vec<PathBuf> = stored.values().map(|s| s.rows.clone()).collect();
    row_paths.sort();
    row_paths.retain(|path| path.exists());
    let rows = Rows::read(&root, &row_paths);
    let mut blobs: Vec<&Stored> = stored.values().collect();
    blobs.retain(|stored| stored.blob.is_some());
    blobs.sort_by(|a, b| {
        let name = |s: &&Stored| s.blob.as_ref().and_then(|b| b.service_name.clone());
        name(a).cmp(&name(b))
    });
    let own = OwnCode::of(blobs.iter().filter_map(|stored| stored.blob.as_ref()));
    // What each service was read with, for the runner's log: the pass runs
    // before any log sink, so it says so on stderr.
    for name in &names {
        let held = stored.get(name);
        crate::errln!(
            "carrick {COMMAND}: {name}: extraction config {}, rows {}",
            if held.is_some_and(|s| {
                s.blob
                    .as_ref()
                    .is_some_and(|b| b.cached_extraction_config.is_some())
            }) {
                "stored"
            } else {
                "absent"
            },
            if held.is_some_and(|s| s.rows.exists()) {
                "read"
            } else {
                "missing"
            },
        );
    }

    let engine_services: Vec<MatchedService> = services
        .iter()
        .zip(&names)
        .map(|(service, name)| MatchedService {
            service_id: name.clone(),
            root: crate::engine::service_sidecar_root(&root.to_string_lossy(), service),
            scan_root: root.clone(),
            tsconfig: service.tsconfig.clone(),
            extraction_config: stored
                .get(name)
                .and_then(|stored| stored.blob.as_ref()?.cached_extraction_config.clone()),
            server_claims: None,
            graphql_types: None,
        })
        .collect();

    Ok(Prepared {
        root,
        services,
        names,
        rows,
        own,
        engine_services,
    })
}

/// Annotate `record` in place. An error is a record this pass cannot read at
/// all (no `pairs` array); everything else is stated in the record. A
/// `carrick.matched/2` record holds no pairs and is left exactly as it came.
pub fn annotate(record: &mut Value, inputs: &Inputs<'_>) -> Result<(), String> {
    let started = Instant::now();
    if record.get("schema").and_then(Value::as_str) == Some(ENDS_SCHEMA) {
        return annotate_ends(record, inputs, started);
    }
    if record.get("schema").and_then(Value::as_str) != Some(SCHEMA) {
        return Err(format!(
            "the record's `schema` is not `{SCHEMA}` or `{ENDS_SCHEMA}`"
        ));
    }
    let repo_name = record
        .get("repo")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    let raw_pairs = record
        .get("pairs")
        .and_then(Value::as_array)
        .ok_or("the record has no `pairs` array")?;
    if raw_pairs.len() > MAX_PAIRS {
        return Err(format!(
            "the record holds {} pairs, more than the {MAX_PAIRS} a record may hold",
            raw_pairs.len()
        ));
    }
    // A pair the pass cannot read, or one whose `sides`, a side or `verdicts`
    // is not an object, is left exactly as it came and counted.
    let pairs_in: Vec<Option<PairIn>> = raw_pairs
        .iter()
        .map(|pair| pair_in(pair).filter(|_| writable(pair)))
        .collect();
    let skipped = pairs_in.iter().filter(|pair| pair.is_none()).count();
    if skipped > 0 {
        crate::errln!("carrick {COMMAND}: {skipped} pair(s) left untouched: not readable");
    }

    let prepared = prepare(&repo_name, inputs)?;
    let Prepared {
        root,
        names: _,
        rows,
        own,
        engine_services,
        ..
    } = &prepared;
    let repo = prepared.repo();

    // A caller line two pairs name with different operations names no one
    // call.
    let mut operations_on_line: HashMap<(&str, u32), BTreeSet<Operation<'_>>> = HashMap::new();
    for pair in pairs_in.iter().flatten() {
        operations_on_line
            .entry((pair.caller_file.as_str(), pair.caller_line))
            .or_default()
            .insert((&pair.kind, &pair.method, &pair.name));
    }

    let mut parsed = HashMap::new();
    let callers: Vec<Option<CallerRead>> = pairs_in
        .iter()
        .map(|pair| {
            let pair = pair.as_ref()?;
            let several =
                operations_on_line[&(pair.caller_file.as_str(), pair.caller_line)].len() > 1;
            Some(read_caller(root, pair, several, rows, own, &mut parsed))
        })
        .collect();

    // The engine's asks: one per readable pair, in record order.
    let mut indexes: Vec<usize> = Vec::new();
    let mut matched: Vec<MatchedPair> = Vec::new();
    for (index, (pair, caller)) in pairs_in.iter().zip(&callers).enumerate() {
        let (Some(pair), Some(caller)) = (pair, caller) else {
            continue;
        };
        let kind = reading_of(&pair.kind);
        let server_reason = server_reason(root, &pair.server_file, kind);
        indexes.push(index);
        matched.push(MatchedPair {
            pair_id: index.to_string(),
            verb: pair.method.clone(),
            operation: pair.name.clone(),
            protocol: MatchedProtocol::default(),
            // A kind this build reads at at least one end (see [`reading_of`]).
            asked: kind != Reading::Neither,
            caller: MatchedEnd {
                service: repo.service_of(&pair.caller_file),
                file: pair.caller_file.clone(),
                line: pair.caller_line,
                span: caller.span.ok(),
                reason: caller.span.err(),
                hands_back_body: caller.hands_back_body,
            },
            server: MatchedEnd {
                service: repo.service_of(&pair.server_file),
                file: pair.server_file.clone(),
                line: pair.server_line,
                span: None,
                reason: server_reason,
                hands_back_body: None,
            },
        });
    }
    let (types, status): (Option<Vec<MatchedPairTypes>>, (&str, Option<&str>)) =
        match inputs.sidecar {
            None => (None, ("failed", Some("engine_not_found"))),
            Some(sidecar) => {
                let (rows, runs) = type_matched_pairs(
                    sidecar,
                    engine_services,
                    &matched,
                    inputs.ceiling.saturating_sub(started.elapsed()),
                    &PassLimits {
                        skip: &HashSet::new(),
                    },
                );
                summary_line(&runs, 0);
                let status = status_of(&rows);
                (Some(rows), status)
            }
        };

    let pairs = record
        .get_mut("pairs")
        .and_then(Value::as_array_mut)
        .expect("checked above");
    for (position, &index) in indexes.iter().enumerate() {
        let (Some(pair), Some(caller)) = (&pairs_in[index], &callers[index]) else {
            continue;
        };
        let Some(out) = pairs[index].as_object_mut() else {
            continue;
        };
        out.insert("wrapper".to_string(), caller.wrapper.clone());
        let Some(types) = types.as_ref() else {
            continue;
        };
        let row = &types[position];
        put_side(
            out,
            "caller_expects",
            reading(&row.caller, &pair.caller_file, pair.caller_line),
        );
        for side in ["caller_sends", "server_reads"] {
            put_side(out, side, json!({ "reason": REQUEST_SIDE_NOT_READ }));
        }
        if reading_of(&pair.kind) == Reading::CallerOnly {
            // Whatever the engine was given for the server end, it is not
            // this kind's to state, and neither is a verdict.
            let reason = matched[position]
                .server
                .reason
                .unwrap_or("protocol_not_read");
            put_side(out, "server_returns", json!({ "reason": reason }));
            put_verdict(out, skipped_verdict(SERVER_NOT_READ));
            continue;
        }
        put_side(
            out,
            "server_returns",
            reading(&row.server, &pair.server_file, pair.server_line),
        );
        put_verdict(out, verdict(row, caller.callee_unread));
    }

    record
        .as_object_mut()
        .ok_or("the record is not an object")?
        .insert("engine".to_string(), engine_block(started, status));
    Ok(())
}

/// The record's top-level `engine` block.
fn engine_block(started: Instant, status: (&str, Option<&str>)) -> Value {
    let mut engine = json!({
        "status": status.0,
        "ms": u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX),
        "scanner_version": env!("CARGO_PKG_VERSION"),
    });
    if let Some(reason) = status.1 {
        engine["reason"] = Value::String(reason.to_string());
    }
    engine
}

/// The TS/JS source files under a service's directory, declaration files and
/// the folders no scan reads (installed packages, build output) left out.
fn source_file_count(root: &Path) -> usize {
    crate::file_finder::source_files_below(root, &crate::packages::MANIFEST_SKIP_DIRS)
        .iter()
        .filter(|file| file.to_str().is_some_and(is_compiler_source))
        .count()
}

/// The order the pass reads services in, as a sort key for each name in
/// `services`: those whose ends were cut last time first (they now get the
/// whole budget), then the rest by source file count, smallest first, ties
/// in declared order. A service that is large no longer holds up the others
/// on a first pass. A name the repository does not declare goes last.
fn service_order<'a>(
    prepared: &Prepared,
    cut_before: &HashSet<String>,
    services: impl Iterator<Item = &'a String>,
) -> HashMap<String, (bool, usize, usize)> {
    let mut rank: HashMap<String, (bool, usize, usize)> = HashMap::new();
    for name in services {
        if rank.contains_key(name) {
            continue;
        }
        let key = match prepared.names.iter().position(|declared| declared == name) {
            Some(declared) => (
                !cut_before.contains(name),
                source_file_count(&prepared.engine_services[declared].root),
                declared,
            ),
            None => (true, usize::MAX, usize::MAX),
        };
        rank.insert(name.clone(), key);
    }
    rank
}

/// The pass's one line of counts on stderr (no names, paths or types).
fn summary_line(runs: &[ServiceRun], kept: usize) {
    let count = |end: ServiceEnd| runs.iter().filter(|run| run.end == end).count();
    let (finished, cut, over) = (
        count(ServiceEnd::Finished),
        count(ServiceEnd::Cut),
        count(ServiceEnd::OverBudget),
    );
    let ms: Vec<String> = runs
        .iter()
        .filter(|run| {
            matches!(
                run.end,
                ServiceEnd::Finished | ServiceEnd::Cut | ServiceEnd::OverBudget
            )
        })
        .map(|run| run.ms.to_string())
        .collect();
    crate::errln!(
        "carrick {COMMAND}: summary services_started={} finished={finished} cut={cut} over_budget={over} asks={} kept={kept} ms_per_service=[{}]",
        finished + cut + over,
        runs.iter().map(|run| run.asks).sum::<usize>(),
        ms.join(",")
    );
}

/// `done`, or `partial` when a service's time ran out: before it started, or
/// while it ran.
fn status_of(types: &[MatchedPairTypes]) -> (&'static str, Option<&'static str>) {
    let cut = types.iter().any(|row| {
        [&row.caller, &row.server].iter().any(|end| {
            matches!(
                end.reason.as_deref(),
                Some("budget_exhausted" | SERVICE_OVER_BUDGET)
            )
        })
    });
    if cut {
        ("partial", Some("budget_exhausted"))
    } else {
        ("done", None)
    }
}

/// One end of a `carrick.matched/2` record as the pass reads it.
#[derive(Debug, Clone)]
struct EndIn {
    /// A call site (`call`) or a serving side (`endpoint`).
    call: bool,
    http: bool,
    kind: String,
    method: String,
    /// The key's name: an http end's path, any other protocol's name.
    name: String,
    file: String,
    line: u32,
}

fn end_in(end: &Value) -> Option<EndIn> {
    let call = match end.get("side")?.as_str()? {
        "call" => true,
        "endpoint" => false,
        _ => return None,
    };
    let line = u32::try_from(end.get("line")?.as_u64()?).ok()?;
    let text = |key: &str| end.get(key).and_then(Value::as_str).map(str::to_string);
    (line >= 1)
        .then(|| EndIn {
            call,
            http: end.get("protocol").and_then(Value::as_str) == Some("http"),
            kind: text("kind").unwrap_or_default(),
            method: text("method").unwrap_or_default(),
            name: text("path").or_else(|| text("name")).unwrap_or_default(),
            file: text("file").unwrap_or_default(),
            line,
        })
        .filter(|end| !end.file.is_empty())
}

/// What is decided about an end before the engine is asked: a reason it is
/// not asked, or (a call end) where its call sits.
fn end_decided(
    root: &Path,
    end: &EndIn,
    several: bool,
    rows: &Rows,
    own: &OwnCode,
    parsed: &mut HashMap<String, Option<ParsedFile>>,
) -> (Option<&'static str>, Option<(u32, u32)>) {
    let reading = if end.http {
        reading_of(&end.kind)
    } else {
        Reading::Neither
    };
    if reading == Reading::Neither {
        return (Some(PROTOCOL_NOT_READ), None);
    }
    if !end.call {
        return (server_reason(root, &end.file, reading), None);
    }
    if !is_compiler_source(&end.file) {
        return (Some(NOT_TYPESCRIPT_SOURCE), None);
    }
    let pair = PairIn {
        caller_file: end.file.clone(),
        caller_line: end.line,
        server_file: end.file.clone(),
        server_line: end.line,
        kind: end.kind.clone(),
        method: end.method.clone(),
        name: end.name.clone(),
    };
    let read = read_caller(root, &pair, several, rows, own, parsed);
    match read.span {
        Ok(span) => (None, Some(span)),
        Err(reason) => (Some(reason), None),
    }
}

// ---- Keeping a type the change cannot reach (carrick#5343) ----------------

/// Words an end's type never keeps. The words decided before the engine is
/// asked are worked out again on every pass; `site_unreadable` is also what
/// a failed service writes on every end; `budget_exhausted` is retried;
/// `service_over_budget` is the over-budget skip's, not a type; and
/// `compiler_stopped` is a passing loss ([`crate::passing_loss`]), read again.
const NEVER_KEPT: [&str; 11] = [
    PROTOCOL_NOT_READ,
    NOT_TYPESCRIPT_SOURCE,
    NOT_LOCATED,
    SEVERAL_SITES_ON_LINE,
    ROWS_MISSING,
    NOT_IN_WRAPPER,
    REQUEST_SIDE_NOT_READ,
    "site_unreadable",
    "budget_exhausted",
    SERVICE_OVER_BUDGET,
    crate::passing_loss::COMPILER_STOPPED,
];

/// Whether the types the input's ends hold may be kept at all: read by this
/// scanner version, by a run whose install did not fail.
fn types_keepable(record: &Value) -> bool {
    record
        .pointer("/engine/scanner_version")
        .and_then(Value::as_str)
        == Some(env!("CARGO_PKG_VERSION"))
        && record.pointer("/engine/reason").and_then(Value::as_str) != Some("install_incomplete")
}

/// Whether an end's earlier `type` is one a pass may keep: a compiler type
/// read at the end's own `file:line`, or an engine word.
fn keepable_type(held: &Value, end: &EndIn) -> bool {
    if held.get("basis").and_then(Value::as_str) != Some("compiler") {
        return false;
    }
    match held.get("reason") {
        Some(reason) => reason
            .as_str()
            .is_some_and(|reason| !reason.is_empty() && !NEVER_KEPT.contains(&reason)),
        None => {
            held.get("alias").and_then(Value::as_str).is_some()
                && held.pointer("/read_at/file").and_then(Value::as_str) == Some(&end.file)
                && held.pointer("/read_at/line").and_then(Value::as_u64)
                    == Some(u64::from(end.line))
        }
    }
}

/// Whether the change from `base` to `commit` cannot reach `file`, read in
/// the service at `root` with `tsconfig`. `base == commit` holds whatever
/// the answer. Otherwise the scan's answer must be of this version and
/// commit, and every answer of the service (matched on root and tsconfig)
/// must leave the file: a missing, stale or unmatched answer reaches it.
fn unreached(
    base: &str,
    commit: &str,
    reach: Option<&ReachAnswerFile>,
    root: &str,
    tsconfig: Option<&str>,
    file: &str,
) -> bool {
    if !commit.is_empty() && base == commit {
        return true;
    }
    let Some(reach) = reach.filter(|reach| {
        reach.version == REACH_ANSWER_VERSION
            && reach.scanner_version == env!("CARGO_PKG_VERSION")
            && !commit.is_empty()
            && reach.head == commit
    }) else {
        return false;
    };
    let mut services = reach
        .services
        .iter()
        .filter(|service| service.root == root && service.tsconfig.as_deref() == tsconfig)
        .peekable();
    services.peek().is_some() && services.all(|service| service.leaves(base, file))
}

/// The ends whose earlier `type` this pass keeps, by index, with that type
/// byte for byte. An end keeps it only when all of these hold:
/// 1. the record's types were read at this version, by an install that did
///    not fail ([`types_keepable`]), and `--base` names where;
/// 2. the end is an HTTP end the engine would ask: nothing decided before
///    the engine stops it, worked out again over the whole record;
/// 3. its type is a compiler type read at its own place, or an engine word
///    ([`keepable_type`]);
/// 4. the change cannot reach its file ([`unreached`]);
/// 5. every other end at its `file:line` keeps its type too: one end read
///    again reads the whole site again.
fn kept_types(
    record: &Value,
    raw: &[Value],
    ends_in: &[Option<EndIn>],
    indexes: &[usize],
    stated: &[(usize, &'static str)],
    prepared: &Prepared,
    inputs: &Inputs<'_>,
) -> HashMap<usize, Value> {
    let mut kept: HashMap<usize, Value> = HashMap::new();
    let Some(base) = inputs.base.filter(|_| types_keepable(record)) else {
        return kept;
    };
    let commit = record
        .get("commit")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let root = prepared.root.to_string_lossy();
    for &index in indexes {
        let Some(end) = &ends_in[index] else { continue };
        if stated.iter().any(|(at, _)| *at == index) || !takes_type(&raw[index]) {
            continue;
        }
        let Some(held) = raw[index]
            .get("type")
            .filter(|held| keepable_type(held, end))
        else {
            continue;
        };
        let Some((service, _)) = owner_of(&end.file, &prepared.services) else {
            continue;
        };
        let config = &prepared.services[service];
        if unreached(
            base,
            commit,
            inputs.reach,
            &root_key(&root, config),
            config.tsconfig.as_deref(),
            &end.file,
        ) {
            kept.insert(index, held.clone());
        }
    }
    let read_again: HashSet<(&str, u32)> = indexes
        .iter()
        .filter(|index| !kept.contains_key(index))
        .filter_map(|&index| ends_in[index].as_ref())
        .map(|end| (end.file.as_str(), end.line))
        .collect();
    kept.retain(|&index, _| {
        ends_in[index]
            .as_ref()
            .is_some_and(|end| !read_again.contains(&(end.file.as_str(), end.line)))
    });
    kept
}

/// The longest type text, in characters, the cloud stores on an end
/// (carrick-cloud `model_record_core.ts`).
const MAX_END_TYPE_CHARS: usize = 16_000;

/// Whether an end may carry a `type`: an HTTP end with no procedure. The
/// cloud refuses any other end that carries one.
fn takes_type(end: &Value) -> bool {
    end.get("protocol").and_then(Value::as_str) == Some("http") && end.get("procedure").is_none()
}

/// Text the cloud accepts: no control character but newline and tab, and at
/// most [`MAX_END_TYPE_CHARS`] characters.
fn storable(text: &str) -> bool {
    text.chars().count() <= MAX_END_TYPE_CHARS
        && !text
            .chars()
            .any(|c| c.is_control() && c != '\n' && c != '\t')
}

/// An alias the cloud accepts as a manifest type alias.
fn storable_alias(alias: &str) -> bool {
    let mut chars = alias.chars();
    alias.len() <= 200
        && chars
            .next()
            .is_some_and(|c| c.is_ascii_alphabetic() || c == '_' || c == '$')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '$')
}

/// A type text that says nothing about what the end carries, so it is stated
/// as a stop and never as a type. A call end whose result is `any` or
/// `unknown` is `type_is_any`. A serving end whose response reads `void`,
/// `undefined`, `never`, `Promise<void>`, `any` or `unknown` is
/// `response_not_read`: the handler may answer through its response object
/// (`res.json(body)`), which the scan reads only with the extraction config
/// it stores, and the pass has none. The compiler cannot tell that apart from
/// a handler that returns nothing, and a wrong concrete type is worse than a
/// stop. The one rule for both formats' ends; the pairs path has its own
/// [`reading`].
fn empty_reading(text: &str, call: bool) -> Option<&'static str> {
    let squeezed: String = text.chars().filter(|c| !c.is_whitespace()).collect();
    if matches!(squeezed.as_str(), "any" | "unknown") {
        return Some(if call {
            "type_is_any"
        } else {
            "response_not_read"
        });
    }
    if !call
        && matches!(
            squeezed.as_str(),
            "void" | "undefined" | "never" | "Promise<void>"
        )
    {
        return Some("response_not_read");
    }
    None
}

/// The `type` of one end, in the shape the cloud's record validator enforces:
/// a read (`basis`, `type_kind`, `alias`, `resolved_definition`, optional
/// `expanded_definition`, `read_at`), or `basis`, `type_kind` and `reason`
/// alone. The reader stamps key, file and line from the end. The side is read
/// by [`reading`], the rule the pairs path uses, so both formats state the
/// same type. Nothing is cut: a text the cloud would refuse is a reason.
fn type_of(read: &MatchedEndTypes, call: bool, file: &str, line: u32) -> Value {
    let unread =
        |reason: &str| json!({ "basis": "compiler", "type_kind": "response", "reason": reason });
    // The type stage states a top type the source itself declares (`any`,
    // `unknown`) as `declared` with no type: the same fact as a text of `any`.
    let text = match (&read.type_read, read.reason.as_deref()) {
        (Some(t), _) => Some(t.expanded.trim()),
        (None, Some("declared")) => Some("any"),
        _ => None,
    };
    if let Some(reason) = text.and_then(|t| empty_reading(t, call)) {
        return unread(reason);
    }
    let side = reading(read, file, line);
    let (Some(text), Some(type_read)) = (side.get("text").and_then(Value::as_str), &read.type_read)
    else {
        let reason = side["reason"].as_str().unwrap_or("not_recorded");
        let valid = !reason.is_empty()
            && reason.len() <= 64
            && reason.chars().all(|c| c.is_ascii_lowercase() || c == '_');
        return unread(if valid { reason } else { "not_recorded" });
    };
    if !storable_alias(&type_read.alias) {
        return unread("site_unreadable");
    }
    if !storable(text) || !storable(&type_read.definition) {
        return unread("type_text_over_limit");
    }
    json!({
        "basis": "compiler",
        "type_kind": "response",
        "alias": type_read.alias,
        "resolved_definition": type_read.definition,
        "expanded_definition": text,
        "read_at": { "file": file, "line": line },
    })
}

/// Type each end of a `carrick.matched/2` record on its own: a call end gets
/// the type the call's result has, a serving end the type its handler
/// responds with, both read by the scan's own type stage at the end's
/// `file:line` ([`type_matched_pairs`], with the other half of each pair left
/// unasked). Writes `ends[i].type` and the top-level `engine` block;
/// nothing else in the record changes. The cloud accepts a `type` on an HTTP
/// end with no procedure only: any other end (GraphQL, socket, pub/sub, a
/// procedure) gets none, and its stop reason (`protocol_not_read`) goes to
/// stderr. An HTTP end this build does not read says why in its `type`
/// (`protocol_not_read` for a kind other than route, function, table and
/// database function; `not_typescript_source` for a serving end in a
/// table's or function's schema file; `not_located`,
/// `several_sites_on_line`, the type stage's own words). A request side is
/// not an end and is not read here (carrick#4996). A `type` an end holds in
/// the input was read at the input's `engine.scanner_version` and commit
/// `--base`; it is kept only by [`kept_types`] (carrick#5343), and every
/// other end is read again or stated.
fn annotate_ends(record: &mut Value, inputs: &Inputs<'_>, started: Instant) -> Result<(), String> {
    let repo_name = record
        .get("repo")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    let raw = record
        .get("ends")
        .and_then(Value::as_array)
        .ok_or("the record has no `ends` array")?;
    if raw.len() > MAX_PAIRS {
        return Err(format!(
            "the record holds {} ends, more than the {MAX_PAIRS} a record may hold",
            raw.len()
        ));
    }
    let ends_in: Vec<Option<EndIn>> = raw
        .iter()
        .map(|end| end_in(end).filter(|_| end.is_object()))
        .collect();
    let skipped = ends_in.iter().filter(|end| end.is_none()).count();
    if skipped > 0 {
        crate::errln!("carrick {COMMAND}: {skipped} end(s) left untouched: not readable");
    }

    let prepared = prepare(&repo_name, inputs)?;
    let repo = prepared.repo();

    // A call line two ends name with different operations names no one call.
    let mut operations_on_line: HashMap<(&str, u32), BTreeSet<Operation<'_>>> = HashMap::new();
    for end in ends_in.iter().flatten().filter(|end| end.call) {
        operations_on_line
            .entry((end.file.as_str(), end.line))
            .or_default()
            .insert((&end.kind, &end.method, &end.name));
    }

    // What the record held at each end from an earlier pass decides the
    // order the services run in and which are not started again.
    let same_version = record
        .pointer("/engine/scanner_version")
        .and_then(Value::as_str)
        == Some(env!("CARGO_PKG_VERSION"));
    let mut cut_before: HashSet<String> = HashSet::new();
    let mut over_before: HashSet<String> = HashSet::new();

    let mut parsed = HashMap::new();
    let mut indexes: Vec<usize> = Vec::new();
    let mut matched: Vec<MatchedPair> = Vec::new();
    let mut stated: Vec<(usize, &'static str)> = Vec::new();
    for (index, end) in ends_in.iter().enumerate() {
        let Some(end) = end else { continue };
        match raw[index].pointer("/type/reason").and_then(Value::as_str) {
            Some("budget_exhausted") => {
                cut_before.insert(repo.service_of(&end.file));
            }
            Some(SERVICE_OVER_BUDGET) if same_version => {
                over_before.insert(repo.service_of(&end.file));
            }
            _ => {}
        }
        let several = end.call && operations_on_line[&(end.file.as_str(), end.line)].len() > 1;
        let (reason, span) = end_decided(
            &prepared.root,
            end,
            several,
            &prepared.rows,
            &prepared.own,
            &mut parsed,
        );
        let this = MatchedEnd {
            service: repo.service_of(&end.file),
            file: end.file.clone(),
            line: end.line,
            span,
            reason,
            hands_back_body: None,
        };
        // The pair's other half is never asked, so no verdict is judged.
        let other = MatchedEnd {
            service: this.service.clone(),
            file: end.file.clone(),
            line: end.line,
            span: None,
            reason: Some(PROTOCOL_NOT_READ),
            hands_back_body: None,
        };
        let (caller, server) = if end.call {
            (this, other)
        } else {
            (other, this)
        };
        indexes.push(index);
        matched.push(MatchedPair {
            pair_id: index.to_string(),
            verb: end.method.clone(),
            operation: end.name.clone(),
            protocol: MatchedProtocol::default(),
            asked: true,
            caller,
            server,
        });
        if let Some(reason) = reason {
            stated.push((index, reason));
        }
    }

    // An end the engine would ask keeps the type it holds when that type was
    // read at this version and the change cannot reach the end's file; it is
    // then not asked, and a service with nothing left to ask never starts.
    let kept = kept_types(record, raw, &ends_in, &indexes, &stated, &prepared, inputs);
    let mut at = 0;
    matched.retain(|_| {
        at += 1;
        !kept.contains_key(&indexes[at - 1])
    });
    indexes.retain(|index| !kept.contains_key(index));

    // The services run in the order their ends first appear, so the ends go
    // in the order the services should run (a stable sort keeps the record's
    // order within a service). A service of no known name goes last.
    let rank = service_order(
        &prepared,
        &cut_before,
        matched.iter().map(|m| &m.caller.service),
    );
    let mut order: Vec<usize> = (0..matched.len()).collect();
    order.sort_by_key(|&at| rank[&matched[at].caller.service]);
    let mut slots: Vec<Option<MatchedPair>> = matched.into_iter().map(Some).collect();
    let matched: Vec<MatchedPair> = order
        .iter()
        .map(|&at| slots[at].take().expect("each end once"))
        .collect();
    let indexes: Vec<usize> = order.iter().map(|&at| indexes[at]).collect();

    let (types, status): (Option<Vec<MatchedPairTypes>>, (&str, Option<&str>)) =
        match inputs.sidecar {
            None => (None, ("failed", Some("engine_not_found"))),
            Some(sidecar) => {
                let (rows, runs) = type_matched_pairs(
                    sidecar,
                    &prepared.engine_services,
                    &matched,
                    inputs.ceiling.saturating_sub(started.elapsed()),
                    &PassLimits { skip: &over_before },
                );
                summary_line(&runs, kept.len());
                let status = status_of(&rows);
                (Some(rows), status)
            }
        };

    let out = record
        .get_mut("ends")
        .and_then(Value::as_array_mut)
        .expect("checked above");
    // A type is kept only by the rule above: every other end's goes, read or
    // not.
    for (index, end) in out.iter_mut().enumerate() {
        if let Some(slot) = end.as_object_mut() {
            match kept.get(&index) {
                Some(held) => slot.insert("type".to_string(), held.clone()),
                None => slot.remove("type"),
            };
        }
    }
    for (position, &index) in indexes.iter().enumerate() {
        let Some(end) = &ends_in[index] else { continue };
        let takes = takes_type(&out[index]);
        let Some(slot) = out[index].as_object_mut() else {
            continue;
        };
        if !takes {
            // The cloud refuses a `type` on any other end: the stop reason
            // stays in the log.
            if let Some((_, reason)) = stated.iter().find(|(at, _)| *at == index) {
                crate::errln!(
                    "carrick {COMMAND}: end {}:{} not typed: {reason}",
                    end.file,
                    end.line
                );
            }
            continue;
        }
        let value = match &types {
            Some(types) => {
                let row = &types[position];
                let read = if end.call { &row.caller } else { &row.server };
                type_of(read, end.call, &end.file, end.line)
            }
            // No engine: only what was decided without it is stated.
            None => match stated.iter().find(|(at, _)| *at == index) {
                Some((_, reason)) => type_of(
                    &MatchedEndTypes {
                        service: String::new(),
                        alias: None,
                        type_read: None,
                        reason: Some((*reason).to_string()),
                    },
                    end.call,
                    &end.file,
                    end.line,
                ),
                None => continue,
            },
        };
        slot.insert("type".to_string(), value);
    }
    record
        .as_object_mut()
        .ok_or("the record is not an object")?
        .insert("engine".to_string(), engine_block(started, status));
    Ok(())
}

struct Args {
    record: PathBuf,
    repo: PathBuf,
    out: PathBuf,
    store: Option<PathBuf>,
    ceiling: Duration,
    base: Option<String>,
    reach: Option<PathBuf>,
}

fn parse_args(args: &[String]) -> Result<Args, String> {
    let mut record = None;
    let mut repo = None;
    let mut out = None;
    let mut store = std::env::var_os(crate::cloud_storage::CACHE_DIR_ENV)
        .map(PathBuf::from)
        .filter(|dir| !dir.as_os_str().is_empty());
    let mut ceiling = CEILING;
    let mut base = None;
    let mut reach = None;
    let mut words = args.iter();
    while let Some(word) = words.next() {
        let mut value = || {
            words
                .next()
                .cloned()
                .ok_or_else(|| format!("{word} needs a value"))
        };
        match word.as_str() {
            "--repo" => repo = Some(PathBuf::from(value()?)),
            "--out" => out = Some(PathBuf::from(value()?)),
            "--store" => store = Some(PathBuf::from(value()?)),
            "--ceiling-secs" => {
                let secs: u64 = value()?
                    .parse()
                    .map_err(|_| "--ceiling-secs takes a whole number of seconds".to_string())?;
                ceiling = Duration::from_secs(secs);
            }
            "--base" => base = Some(value()?),
            "--reach" => reach = Some(PathBuf::from(value()?)),
            flag if flag.starts_with('-') => return Err(format!("unknown flag {flag}")),
            path if record.is_none() => record = Some(PathBuf::from(path)),
            extra => return Err(format!("unexpected argument {extra}")),
        }
    }
    Ok(Args {
        record: record.ok_or("no record file given")?,
        repo: repo.ok_or("--repo is required")?,
        out: out.ok_or("--out is required")?,
        store,
        ceiling,
        base,
        reach,
    })
}

/// Run [`COMMAND`] with the arguments after it. Exit 0 when the record was
/// written, 2 for a usage error, 1 when the record could not be read or
/// written.
pub fn run(args: &[String], sidecar: Option<&Path>) -> i32 {
    let usage = format!(
        "usage: carrick {COMMAND} <record.json> --repo <dir> --out <file> [--store <dir>] [--ceiling-secs <n>] [--base <commit>] [--reach <file>]\n  --ceiling-secs: the pass's own deadline: a service running at it is stopped and the record is written\n  --base: the commit the types the record's ends hold were read at; without it every end is read again\n  --reach: the scan's reach answer for this commit ({})",
        crate::engine::type_reach::TYPE_REACH_ANSWER_ENV
    );
    let args = match parse_args(args) {
        Ok(args) => args,
        Err(problem) => {
            crate::errln!("carrick {COMMAND}: {problem}\n{usage}");
            return 2;
        }
    };
    let mut record: Value = match std::fs::read(&args.record)
        .map_err(|e| e.to_string())
        .and_then(|bytes| serde_json::from_slice(&bytes).map_err(|e| e.to_string()))
    {
        Ok(record) => record,
        Err(e) => {
            crate::errln!("carrick {COMMAND}: {}: {e}", args.record.display());
            return 1;
        }
    };
    // An answer that cannot be read keeps nothing by reach: every end it
    // would have kept is read again.
    let reach: Option<ReachAnswerFile> =
        args.reach.as_ref().and_then(|path| {
            match std::fs::read(path)
                .map_err(|e| e.to_string())
                .and_then(|bytes| serde_json::from_slice(&bytes).map_err(|e| e.to_string()))
            {
                Ok(reach) => Some(reach),
                Err(e) => {
                    crate::errln!(
                        "carrick {COMMAND}: {}: {e}; no type kept by reach",
                        path.display()
                    );
                    None
                }
            }
        });
    let inputs = Inputs {
        repo: &args.repo,
        store: args.store.as_deref(),
        sidecar,
        ceiling: args.ceiling,
        base: args.base.as_deref(),
        reach: reach.as_ref(),
    };
    if let Err(e) = annotate(&mut record, &inputs) {
        crate::errln!("carrick {COMMAND}: {e}");
        return 1;
    }
    // Compact: the cloud caps a record's size.
    let text = serde_json::to_string(&record).expect("a JSON value serializes");
    if let Err(e) = std::fs::write(&args.out, text + "\n") {
        crate::errln!("carrick {COMMAND}: {}: {e}", args.out.display());
        return 1;
    }
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    fn services(spec: &[(&str, Option<&str>, &[&str])]) -> Vec<Config> {
        spec.iter()
            .map(|(name, directory, include)| Config {
                service_name: Some(name.to_string()),
                directory: directory.map(str::to_string),
                include: include.iter().map(|s| s.to_string()).collect(),
                ..Config::default()
            })
            .collect()
    }

    #[test]
    fn service_of_file() {
        let services = services(&[
            ("web", Some("apps/web"), &["shared/ui"]),
            ("admin", Some("apps/web/admin"), &[]),
            ("api", Some("apps/api"), &["shared"]),
        ]);
        // The deepest directory first.
        assert_eq!(
            owner_of("apps/web/admin/src/a.ts", &services),
            Some((1, Owner::Directory))
        );
        assert_eq!(
            owner_of("apps/web/src/a.ts", &services),
            Some((0, Owner::Directory))
        );
        // A prefix that is not a whole segment is not a directory of it.
        assert_eq!(
            owner_of("apps/webhooks/a.ts", &services).map(|(_, owner)| owner),
            Some(Owner::Nearest)
        );
        // An include, the first service in order that names it.
        assert_eq!(
            owner_of("shared/ui/button.ts", &services),
            Some((0, Owner::Include))
        );
        assert_eq!(
            owner_of("shared/lib/x.ts", &services),
            Some((2, Owner::Include))
        );
        // Nearest: the longest shared leading path, the first on a tie.
        assert_eq!(
            owner_of("apps/clients/x.ts", &services),
            Some((0, Owner::Nearest))
        );
        assert_eq!(owner_of("tools/x.ts", &services), Some((0, Owner::Nearest)));
        // A root service holds every file.
        let root = super::tests::services(&[("app", None, &[])]);
        assert_eq!(owner_of("any/where.ts", &root), Some((0, Owner::Directory)));
        assert_eq!(owner_of("a.ts", &[]), None);
    }

    fn located(source: &str, line: u32) -> Option<String> {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.ts");
        std::fs::write(&path, source).unwrap();
        let (sites, _) = read_file_sites(&path).unwrap();
        match locate_call(&sites, line) {
            Located::Call { lo, hi } => {
                let lo = (lo - SWC_SPAN_BASE) as usize;
                let hi = (hi - SWC_SPAN_BASE) as usize;
                Some(source[lo..hi].to_string())
            }
            Located::NoCall => None,
            Located::Several => Some("<several>".to_string()),
        }
    }

    #[test]
    fn locate_caller_call_on_line() {
        let source = "\
const a = await (await fetch('/a')).json();
const b = await fetch('/b').then((r) => r.json()).catch(() => null);
const c = await Promise.all([fetch('/c1'), fetch('/c2')]);
const d = { tunnel: true, retries: 2 };
const e = new URL('/e', base);
const f = sql`select 1`;
load('/g'); load('/h');
const i = client.get(
  '/i',
);
";
        // The outermost call on the line.
        assert_eq!(
            located(source, 1).as_deref(),
            Some("(await fetch('/a')).json()")
        );
        // A `.then` / `.catch` chain is read as the call it is chained on.
        assert_eq!(located(source, 2).as_deref(), Some("fetch('/b')"));
        // The combinator is the one outermost call: the pair rule decides.
        assert_eq!(
            located(source, 3).as_deref(),
            Some("Promise.all([fetch('/c1'), fetch('/c2')])")
        );
        // An options object holds no call.
        assert_eq!(located(source, 4), None);
        // `new` and a tagged template are calls.
        assert_eq!(located(source, 5).as_deref(), Some("new URL('/e', base)"));
        assert_eq!(located(source, 6).as_deref(), Some("sql`select 1`"));
        // Two outermost calls on one line name no one call.
        assert_eq!(located(source, 7).as_deref(), Some("<several>"));
        // A call that starts on the line and ends below it.
        assert_eq!(
            located(source, 8).as_deref(),
            Some("client.get(\n  '/i',\n)")
        );
        // A line past the calls.
        assert_eq!(located(source, 9), None);
    }

    #[test]
    fn a_utf16_offset_is_placed_on_its_line() {
        let content = "\u{feff}a\u{1F600}\nbc\nd";
        // `a` 1, the emoji 2 units, the newline 1: `b` is at unit 4.
        assert_eq!(line_of_utf16(content, 0), 1);
        assert_eq!(line_of_utf16(content, 4), 2);
        assert_eq!(line_of_utf16(content, 7), 3);
    }

    #[test]
    fn a_declaration_outside_the_repository_is_not_own_code() {
        assert!(is_own_source("apps/web/src/api.ts"));
        for outside in [
            "lib:lib.dom.d.ts",
            "pkg:ky/distribution/index.d.ts",
            "apps/web/node_modules/ky/index.js",
            "apps/web/src/types.d.ts",
        ] {
            assert!(!is_own_source(outside), "{outside}");
        }
    }

    #[test]
    fn a_detail_is_cut_to_the_records_limit_in_utf16_units() {
        let long = "\u{1F600}".repeat(300);
        let cut = cut_utf16(&long, MAX_DETAIL_UNITS);
        assert_eq!(cut.encode_utf16().count(), 500);
        assert_eq!(cut_utf16("short", MAX_DETAIL_UNITS), "short");
    }

    fn end_types(type_text: Option<&str>, reason: Option<&str>) -> MatchedEndTypes {
        MatchedEndTypes {
            service: "web".to_string(),
            alias: Some("A".to_string()),
            type_read: type_text.map(|text| crate::engine::matched_types::MatchedType {
                alias: "A".to_string(),
                definition: text.to_string(),
                expanded: text.to_string(),
            }),
            reason: reason.map(str::to_string),
        }
    }

    #[test]
    fn a_response_that_says_nothing_is_a_stop_never_a_type() {
        for text in [
            "void",
            "undefined",
            "never",
            "Promise<void>",
            "any",
            "unknown",
            " Promise< void > ",
        ] {
            let value = type_of(&end_types(Some(text), None), false, "a.ts", 3);
            assert_eq!(
                value,
                json!({ "basis": "compiler", "type_kind": "response", "reason": "response_not_read" }),
                "{text}"
            );
        }
        // The type stage's word for a top type the source declares.
        let declared = type_of(&end_types(None, Some("declared")), false, "a.ts", 3);
        assert_eq!(declared["reason"], "response_not_read");
        // A handler that returns its body keeps its type.
        let body = type_of(&end_types(Some("{ id: number }"), None), false, "a.ts", 3);
        assert_eq!(body["expanded_definition"], "{ id: number }");
        assert!(body["reason"].is_null());
    }

    #[test]
    fn a_call_result_typed_any_is_type_is_any() {
        for text in ["any", "unknown"] {
            let value = type_of(&end_types(Some(text), None), true, "a.ts", 3);
            assert_eq!(value["reason"], "type_is_any", "{text}");
        }
        assert_eq!(
            type_of(&end_types(None, Some("declared")), true, "a.ts", 3)["reason"],
            "type_is_any"
        );
        // `void` is a legitimate call result.
        let void = type_of(&end_types(Some("void"), None), true, "a.ts", 3);
        assert_eq!(void["expanded_definition"], "void");
    }

    #[test]
    fn a_compiler_reading_is_one_the_cloud_stores() {
        let typed = reading(&end_types(Some("{ id: string }"), None), "a.ts", 3);
        assert_eq!(
            typed,
            json!({ "text": "{ id: string }", "evidence": { "file": "a.ts", "line": 3 } })
        );
        // A text that is not concrete is a reason, so a model's reading can
        // fill the side.
        assert_eq!(
            reading(&end_types(Some("any"), None), "a.ts", 3),
            json!({ "reason": "not_recorded" })
        );
        assert_eq!(
            reading(&end_types(Some("any"), Some("site_unreadable")), "a.ts", 3),
            json!({ "reason": "site_unreadable" })
        );
        let huge = format!("{{ a: \"{}\" }}", "x".repeat(MAX_TYPE_TEXT_BYTES));
        assert_eq!(
            reading(&end_types(Some(&huge), None), "a.ts", 3),
            json!({ "reason": "type_too_large" })
        );
        assert_eq!(
            reading(&end_types(None, Some("not_typescript_source")), "a.ts", 3),
            json!({ "reason": "not_typescript_source" })
        );
    }

    /// A type whose only top types inside are ones the source writes (a
    /// member declared `unknown`) is the type the source states, so its text
    /// is stored; any other reason beside a type leaves the side to it.
    #[test]
    fn a_type_the_source_declares_open_inside_is_stored() {
        let text = "{ id: string; meta: unknown; }";
        assert_eq!(
            reading(&end_types(Some(text), Some("declared")), "a.ts", 3),
            json!({ "text": text, "evidence": { "file": "a.ts", "line": 3 } })
        );
        assert_eq!(
            reading(
                &end_types(Some("{ id: Missing; }"), Some("unresolved_import")),
                "a.ts",
                3
            ),
            json!({ "reason": "unresolved_import" })
        );
        assert_eq!(
            reading(&end_types(Some("unknown"), Some("declared")), "a.ts", 3),
            json!({ "reason": "declared" })
        );
    }

    fn pair_row(verdict: Option<MatchedVerdict>, reason: Option<&'static str>) -> MatchedPairTypes {
        MatchedPairTypes {
            pair_id: "0".to_string(),
            caller: end_types(None, Some("not_located")),
            server: end_types(None, Some("not_located")),
            verdict,
            verdict_reason: reason,
        }
    }

    fn judged(bucket: VerdictBucket, diagnostic: Option<&str>) -> MatchedVerdict {
        MatchedVerdict {
            bucket,
            gate: None,
            diagnostic: diagnostic.map(str::to_string),
            resolved: true,
            unresolved_reason: None,
            unresolved_side: None,
            judged: true,
            skipped: None,
        }
    }

    #[test]
    fn a_compiler_verdict_is_graded_as_the_record_reads_it() {
        assert_eq!(
            verdict(
                &pair_row(Some(judged(VerdictBucket::Compatible, None)), None),
                false
            ),
            json!({ "grade": "agree", "compiler_verdict": "compatible" })
        );
        assert_eq!(
            verdict(
                &pair_row(Some(judged(VerdictBucket::ProducerWider, None)), None),
                false
            ),
            json!({ "grade": "agree", "compiler_verdict": "compatible" })
        );
        let long = "x".repeat(900);
        let bad = verdict(
            &pair_row(Some(judged(VerdictBucket::Incompatible, Some(&long))), None),
            false,
        );
        assert_eq!(bad["grade"], Value::Null);
        assert_eq!(bad["compiler_verdict"], "incompatible");
        assert_eq!(bad["detail"].as_str().unwrap().len(), MAX_DETAIL_UNITS);
        // No verdict: cannot tell, with the reason.
        let none = verdict(
            &pair_row(None, Some(crate::engine::matched_types::ENDS_NOT_READ)),
            false,
        );
        assert_eq!(none["grade"], "cannot_tell");
        assert_eq!(none["compiler_verdict"], "unverifiable");
        assert_eq!(none["detail"], crate::engine::matched_types::ENDS_NOT_READ);
        // A skip says why: the own-code sentence only where the rows named
        // the own code.
        let mut skip = judged(VerdictBucket::Unverifiable, None);
        skip.skipped = Some(crate::engine::matched_types::OWN_CODE_SKIP);
        let row = pair_row(Some(skip), None);
        assert_eq!(
            verdict(&row, false)["detail"],
            crate::engine::matched_types::OWN_CODE_SKIP
        );
        assert_eq!(verdict(&row, true)["detail"], CALLEE_NOT_READ);
        assert_eq!(verdict(&row, true)["grade"], "cannot_tell");
    }

    #[test]
    fn the_compiler_slot_is_added_beside_a_models_reading() {
        let mut pair = json!({
            "sides": { "caller_expects": { "model": { "text": "{ id: string }" } } },
            "verdicts": { "model": { "grade": "agree" } }
        });
        let out = pair.as_object_mut().unwrap();
        put_side(out, "caller_expects", json!({ "reason": "not_located" }));
        put_side(
            out,
            "server_reads",
            json!({ "reason": REQUEST_SIDE_NOT_READ }),
        );
        put_verdict(
            out,
            json!({ "grade": "cannot_tell", "compiler_verdict": "unverifiable" }),
        );
        assert_eq!(
            pair,
            json!({
                "sides": {
                    "caller_expects": {
                        "model": { "text": "{ id: string }" },
                        "compiler": { "reason": "not_located" }
                    },
                    "server_reads": { "compiler": { "reason": REQUEST_SIDE_NOT_READ } }
                },
                "verdicts": {
                    "model": { "grade": "agree" },
                    "compiler": { "grade": "cannot_tell", "compiler_verdict": "unverifiable" }
                }
            })
        );
    }

    #[test]
    fn with_no_rows_the_wrapper_is_rows_missing_and_the_call_is_not_judged() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join("a.ts"),
            "export async function apiGet(p: string) {\n  return (await fetch(p)).json();\n}\n",
        )
        .unwrap();
        let pair = PairIn {
            caller_file: "a.ts".to_string(),
            caller_line: 2,
            server_file: "b.ts".to_string(),
            server_line: 1,
            kind: "route".to_string(),
            method: "GET".to_string(),
            name: "/x".to_string(),
        };
        let rows = Rows::new(dir.path(), HashMap::new(), false);
        let read = read_caller(
            dir.path(),
            &pair,
            false,
            &rows,
            &OwnCode::of(std::iter::empty()),
            &mut HashMap::new(),
        );
        assert_eq!(read.wrapper, json!({ "reason": ROWS_MISSING }));
        assert!(read.span.is_ok());
        // No row names the callee: the own-code question is open, so the
        // pair is not judged, and says so in its own words.
        assert_eq!(read.hands_back_body, Some(false));
        assert!(read.callee_unread);
    }

    #[test]
    fn the_kinds_the_engine_reads() {
        assert_eq!(reading_of("route"), Reading::BothEnds);
        assert_eq!(reading_of("function"), Reading::BothEnds);
        assert_eq!(reading_of("table"), Reading::CallerOnly);
        assert_eq!(reading_of("database_function"), Reading::CallerOnly);
        for kind in [
            "graphql_field",
            "procedure",
            "event",
            "topic",
            "queue",
            "other",
            "new_kind",
        ] {
            assert_eq!(reading_of(kind), Reading::Neither, "{kind}");
        }
    }

    /// The sites and functions of a file, as a test reads them.
    fn definitions_of(source: &str) -> (Vec<Site>, Vec<Definition>) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.ts");
        std::fs::write(&path, source).unwrap();
        read_file_sites(&path).unwrap()
    }

    #[test]
    fn the_function_a_call_runs_in_is_the_innermost_named_one() {
        let source = "\
export async function apiGet(url: string) {
  return (await fetch(url)).json();
}
export const api = {
  list: async () => (await fetch('/l')).json(),
};
const load = useCallback(async () => {
  await fetch('/u');
}, []);
await fetch('/top');
";
        let (sites, definitions) = definitions_of(source);
        let name_at = |line: u32| -> Option<(String, u32)> {
            let Located::Call { lo, hi } = locate_call(&sites, line) else {
                panic!("line {line} holds a call");
            };
            enclosing(&definitions, lo, hi).map(|d| (d.name.clone(), d.name_line))
        };
        assert_eq!(name_at(2), Some(("apiGet".to_string(), 1)));
        assert_eq!(name_at(5), Some(("list".to_string(), 5)));
        assert_eq!(name_at(8), Some(("load".to_string(), 7)));
        assert_eq!(name_at(10), None);
    }

    // The record is written outside this process by a model: every path it
    // names, the shape of its pairs and its size are checked here.

    fn record_of(pairs: Vec<Value>) -> Value {
        json!({
            "schema": "carrick.matched/1",
            "repo": "example-org/sample",
            "commit": "0".repeat(40),
            "run": { "id": "r1", "mode": "full", "note": ["kept"] },
            "pairs": pairs,
            "dropped": { "line_moved": 2 },
            "unknown_top": { "keep": [1, 2, 3] },
        })
    }

    fn route_pair(caller_file: &str, line: u32, server_file: &str) -> Value {
        json!({
            "id": format!("p{line}"),
            "caller": { "file": caller_file, "line": line, "line_sha256": "x" },
            "server": { "file": server_file, "line": 1, "line_sha256": "y" },
            "operation": { "kind": "route", "method": "GET", "name": "/x" },
            "basis": "text",
            "model_confidence": "stated",
            "carried_from": null,
            "unknown_pair_field": { "keep": true },
        })
    }

    fn annotate_offline(root: &Path, record: &mut Value) -> Result<(), String> {
        PARSED.with(|parsed| parsed.borrow_mut().clear());
        annotate(
            record,
            &Inputs {
                repo: root,
                store: None,
                sidecar: None,
                ceiling: CEILING,
                base: None,
                reach: None,
            },
        )
    }

    fn parsed_files() -> Vec<PathBuf> {
        PARSED.with(|parsed| parsed.borrow().clone())
    }

    /// A repository holding `a.ts` (one call on line 1) and, beside it, a
    /// folder that is not part of it holding a file with a call.
    fn sandbox() -> (tempfile::TempDir, PathBuf, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let repo = dir.path().join("repo");
        let outside = dir.path().join("outside");
        std::fs::create_dir_all(&repo).unwrap();
        std::fs::create_dir_all(&outside).unwrap();
        std::fs::write(repo.join("a.ts"), "await fetch('/ok');\n").unwrap();
        std::fs::write(outside.join("secret.ts"), "await fetch('/secret');\n").unwrap();
        (dir, repo, outside)
    }

    /// One refused name beside one good pair: the refused end is not
    /// located, nothing outside the root nor under `.git` is parsed, and the
    /// good pair is still processed.
    fn refuses(repo: &Path, bad: &str) {
        let mut record = record_of(vec![
            route_pair(bad, 1, "a.ts"),
            route_pair("a.ts", 1, "a.ts"),
        ]);
        annotate_offline(repo, &mut record).unwrap();
        assert_eq!(
            record["pairs"][0]["wrapper"]["reason"], NOT_LOCATED,
            "{bad}"
        );
        assert_eq!(
            record["pairs"][1]["wrapper"]["reason"], ROWS_MISSING,
            "the other pair is still read"
        );
        let root = repo.canonicalize().unwrap();
        let parsed = parsed_files();
        assert!(!parsed.is_empty(), "the good pair's file is parsed");
        for path in parsed {
            let path = path.canonicalize().unwrap_or(path);
            assert!(path.starts_with(&root), "{} left the root", path.display());
            assert!(
                !path.components().any(|c| c.as_os_str() == ".git"),
                "{} is under .git",
                path.display()
            );
        }
        // The server end, on a file that exists.
        assert_eq!(
            server_reason(repo, bad, Reading::BothEnds),
            Some(NOT_LOCATED),
            "{bad}"
        );
    }

    #[test]
    fn an_absolute_name_is_refused_at_both_ends() {
        let (_dir, repo, outside) = sandbox();
        refuses(&repo, outside.join("secret.ts").to_str().unwrap());
    }

    #[test]
    fn a_dot_dot_name_is_refused_at_both_ends() {
        let (_dir, repo, _outside) = sandbox();
        refuses(&repo, "../outside/secret.ts");
        refuses(&repo, "sub/../a.ts");
    }

    #[cfg(unix)]
    #[test]
    fn a_symlink_leaving_the_repository_is_refused_at_both_ends() {
        let (dir, repo, outside) = sandbox();
        std::os::unix::fs::symlink(&outside, repo.join("link")).unwrap();
        std::os::unix::fs::symlink(outside.join("secret.ts"), repo.join("file.ts")).unwrap();
        refuses(&repo, "link/secret.ts");
        refuses(&repo, "file.ts");
        drop(dir);
    }

    #[test]
    fn a_git_segment_is_refused_at_both_ends() {
        let (_dir, repo, _outside) = sandbox();
        std::fs::create_dir_all(repo.join(".git")).unwrap();
        std::fs::write(repo.join(".git/config"), "[core]\n").unwrap();
        refuses(&repo, ".git/config");
    }

    #[test]
    fn the_other_odd_names_are_refused() {
        let (_dir, repo, _outside) = sandbox();
        for bad in ["", "./a.ts", "a//b.ts", "a/.", "a\\b.ts", "a\0b.ts", "a/"] {
            refuses(&repo, bad);
        }
    }

    #[test]
    fn a_name_inside_the_root_is_read() {
        let (_dir, repo, _outside) = sandbox();
        std::fs::create_dir_all(repo.join("src")).unwrap();
        std::fs::write(repo.join("src/b.ts"), "await fetch('/b');\n").unwrap();
        let mut record = record_of(vec![route_pair("src/b.ts", 1, "a.ts")]);
        annotate_offline(&repo, &mut record).unwrap();
        assert_eq!(record["pairs"][0]["wrapper"]["reason"], ROWS_MISSING);
        assert_eq!(server_reason(&repo, "a.ts", Reading::BothEnds), None);
    }

    fn end_of(side: &str, protocol: &str, kind: &str, file: &str, line: u32) -> Value {
        json!({
            "id": format!("e{line}"),
            "side": side,
            "protocol": protocol,
            "kind": kind,
            "method": "GET",
            "path": "/x",
            "file": file,
            "line": line,
            "line_sha256": "x",
            "confidence": "stated",
            "basis": "text",
            "carried_from": null,
            "unknown_end_field": { "keep": true },
        })
    }

    fn ends_record(ends: Vec<Value>) -> Value {
        json!({
            "schema": ENDS_SCHEMA,
            "repo": "example-org/sample",
            "commit": "0".repeat(40),
            "run": { "id": "r1", "mode": "full" },
            "ends": ends,
            "dropped": {},
        })
    }

    /// `record` with the two things the pass inserts taken out.
    fn without_end_insertions(record: &Value) -> Value {
        let mut stripped = record.clone();
        stripped.as_object_mut().unwrap().remove("engine");
        for end in stripped["ends"].as_array_mut().unwrap() {
            end.as_object_mut().unwrap().remove("type");
        }
        stripped
    }

    /// Without an engine, what each end states is what is decided before the
    /// engine is asked, and the record says the engine was not found.
    #[test]
    fn an_end_the_build_does_not_read_states_why() {
        let (_dir, repo, _outside) = sandbox();
        std::fs::write(repo.join("m.sql"), "create table t (id int);\n").unwrap();
        let mut two = end_of("call", "http", "route", "a.ts", 1);
        two["path"] = json!("/other");
        let ends = vec![
            end_of("call", "graphql", "graphql_field", "a.ts", 1),
            end_of("endpoint", "http", "table", "m.sql", 1),
            end_of("call", "http", "route", "a.ts", 1),
            two,
            end_of("call", "pubsub", "topic", "a.ts", 1),
            end_of("endpoint", "http", "route", "gone.ts", 1),
        ];
        let input = ends_record(ends);
        let mut record = input.clone();
        annotate_offline(&repo, &mut record).unwrap();
        let reason = |i: usize| record["ends"][i]["type"]["reason"].clone();
        assert!(
            record["ends"][0]["type"].is_null(),
            "a GraphQL end takes no type"
        );
        assert_eq!(reason(1), "not_typescript_source", "a table's .sql end");
        assert_eq!(reason(2), "several_sites_on_line");
        assert_eq!(reason(3), "several_sites_on_line");
        assert!(
            record["ends"][4]["type"].is_null(),
            "a pub/sub end takes no type"
        );
        assert_eq!(reason(5), "not_located", "a serving end with no file");
        assert_eq!(record["ends"][1]["type"]["basis"], "compiler");
        assert_eq!(record["ends"][1]["type"]["type_kind"], "response");
        assert_eq!(
            record["ends"][1]["type"].as_object().unwrap().len(),
            3,
            "a type not read holds basis, type_kind and reason only"
        );
        assert_eq!(record["engine"]["status"], "failed");
        assert_eq!(without_end_insertions(&record), input);
    }

    #[test]
    fn an_ends_record_with_no_ends_array_is_refused_and_written_nowhere() {
        let (dir, repo, _outside) = sandbox();
        let mut record = ends_record(vec![]);
        record.as_object_mut().unwrap().remove("ends");
        let before = record.clone();
        assert!(annotate_offline(&repo, &mut record).is_err());
        assert_eq!(record, before);
        let input = dir.path().join("in.json");
        let out = dir.path().join("out.json");
        std::fs::write(&input, record.to_string()).unwrap();
        let args: Vec<String> = [
            input.to_str().unwrap(),
            "--repo",
            repo.to_str().unwrap(),
            "--out",
            out.to_str().unwrap(),
        ]
        .map(String::from)
        .to_vec();
        assert_eq!(run(&args, None), 1);
        assert!(!out.exists());
    }

    /// The cloud's contract record is read end by end: every end it holds is
    /// kept and the pass adds only `compiler` and `engine`.
    #[test]
    fn the_contract_record_is_read_end_by_end() {
        let (_dir, repo, _outside) = sandbox();
        let contract: Value = serde_json::from_str(include_str!(
            "../tests/fixtures/matched-record/contract.json"
        ))
        .unwrap();
        assert_eq!(contract["schema"], ENDS_SCHEMA);
        let mut record = contract.clone();
        annotate_offline(&repo, &mut record).expect("a v2 record is read");
        // The contract carries an `engine` block of its own (`not_run`); the
        // pass replaces it.
        assert_eq!(
            without_end_insertions(&record),
            without_end_insertions(&contract)
        );
        assert_ne!(record["engine"], contract["engine"]);
        // The cloud refuses a `type` on a GraphQL end: none is written, and
        // a type the contract holds on an end the pass could not read again
        // is not kept.
        for end in record["ends"].as_array().unwrap() {
            if end["protocol"] != "http" || end.get("procedure").is_some() {
                assert!(end.get("type").is_none(), "{end}");
            }
        }
    }

    #[test]
    fn the_schema_must_be_the_matched_record_one() {
        let (dir, repo, _outside) = sandbox();
        for schema in [json!("carrick.matched/3"), Value::Null] {
            let mut record = record_of(vec![route_pair("a.ts", 1, "a.ts")]);
            record["schema"] = schema;
            let before = record.clone();
            let error = annotate_offline(&repo, &mut record).unwrap_err();
            assert!(error.contains("carrick.matched/1"), "{error}");
            assert!(error.contains("carrick.matched/2"), "{error}");
            assert_eq!(record, before, "a refused record is not touched");
        }
        // `run` writes nothing for it and exits non-zero.
        let input = dir.path().join("in.json");
        let out = dir.path().join("out.json");
        let mut record = record_of(vec![]);
        record["schema"] = json!("other/1");
        std::fs::write(&input, record.to_string()).unwrap();
        let args: Vec<String> = [
            input.to_str().unwrap(),
            "--repo",
            repo.to_str().unwrap(),
            "--out",
            out.to_str().unwrap(),
        ]
        .map(String::from)
        .to_vec();
        assert_eq!(run(&args, None), 1);
        assert!(!out.exists());
    }

    /// `value` with the four things the pass inserts taken out.
    fn without_insertions(value: &Value) -> Value {
        let mut value = value.clone();
        value.as_object_mut().unwrap().remove("engine");
        for pair in value["pairs"].as_array_mut().unwrap() {
            let pair = pair.as_object_mut().unwrap();
            pair.remove("wrapper");
            if let Some(sides) = pair.get_mut("sides").and_then(Value::as_object_mut) {
                for side in sides.values_mut() {
                    if let Some(side) = side.as_object_mut() {
                        side.remove("compiler");
                    }
                }
            }
            if let Some(verdicts) = pair.get_mut("verdicts").and_then(Value::as_object_mut) {
                verdicts.remove("compiler");
            }
        }
        value
    }

    #[test]
    fn the_output_is_the_input_but_for_the_four_insertions() {
        let (dir, repo, _outside) = sandbox();
        let with_model = |line: u32| {
            let mut pair = route_pair("a.ts", line, "a.ts");
            pair["sides"] = json!({
                "caller_expects": { "model": { "text": "T" }, "own_field": 1 },
                "server_returns": { "model": { "text": "U" } },
                "caller_sends": { "model": { "reason": "none" } },
                "server_reads": { "model": { "reason": "none" } },
            });
            pair["verdicts"] = json!({ "model": { "grade": "agree" }, "own": 2 });
            pair
        };
        let input = record_of(vec![with_model(2), with_model(1)]);
        // A bogus engine path and no time: every end states
        // `budget_exhausted` without a process started.
        let path = dir.path().join("in.json");
        let out = dir.path().join("out.json");
        std::fs::write(&path, input.to_string()).unwrap();
        let args: Vec<String> = [
            path.to_str().unwrap(),
            "--repo",
            repo.to_str().unwrap(),
            "--out",
            out.to_str().unwrap(),
            "--ceiling-secs",
            "0",
        ]
        .map(String::from)
        .to_vec();
        assert_eq!(run(&args, Some(Path::new("/nonexistent/engine.js"))), 0);
        let text = std::fs::read_to_string(&out).unwrap();
        assert_eq!(text.trim_end().lines().count(), 1, "compact JSON");
        let output: Value = serde_json::from_str(&text).unwrap();
        assert!(output["engine"].is_object());
        assert!(output["pairs"][1]["sides"]["caller_expects"]["compiler"].is_object());
        assert_eq!(without_insertions(&output), input);
        assert_eq!(
            output["pairs"][1]["sides"]["caller_expects"]["own_field"],
            1
        );
    }

    #[test]
    fn a_pair_whose_parts_are_not_objects_is_left_untouched() {
        let (_dir, repo, _outside) = sandbox();
        let mut sides_array = route_pair("a.ts", 1, "a.ts");
        sides_array["sides"] = json!([1, 2]);
        let mut side_text = route_pair("a.ts", 1, "a.ts");
        side_text["sides"] = json!({ "caller_expects": "text" });
        let mut verdicts_null = route_pair("a.ts", 1, "a.ts");
        verdicts_null["verdicts"] = Value::Null;
        let good = route_pair("a.ts", 1, "a.ts");
        let input = record_of(vec![
            sides_array,
            side_text,
            verdicts_null,
            json!("not a pair"),
            good,
        ]);
        let mut record = input.clone();
        annotate_offline(&repo, &mut record).unwrap();
        for index in 0..4 {
            assert_eq!(record["pairs"][index], input["pairs"][index], "{index}");
        }
        assert!(record["pairs"][4]["wrapper"].is_object());
    }

    #[test]
    fn a_record_of_more_than_the_cap_is_refused() {
        let (_dir, repo, _outside) = sandbox();
        let pairs: Vec<Value> = (0..MAX_PAIRS + 1)
            .map(|_| route_pair("a.ts", 1, "a.ts"))
            .collect();
        let mut record = record_of(pairs);
        let error = annotate_offline(&repo, &mut record).unwrap_err();
        assert!(error.contains("5000"), "{error}");
        assert!(parsed_files().is_empty());
    }

    #[test]
    fn without_an_engine_the_status_is_failed_engine_not_found() {
        let (_dir, repo, _outside) = sandbox();
        let mut record = record_of(vec![route_pair("a.ts", 1, "a.ts")]);
        annotate_offline(&repo, &mut record).unwrap();
        assert_eq!(record["engine"]["status"], "failed");
        assert_eq!(record["engine"]["reason"], "engine_not_found");
    }

    #[test]
    fn a_spent_ceiling_states_budget_exhausted_at_each_end() {
        let (_dir, repo, _outside) = sandbox();
        let mut record = record_of(vec![route_pair("a.ts", 1, "a.ts")]);
        annotate(
            &mut record,
            &Inputs {
                repo: &repo,
                store: None,
                sidecar: Some(Path::new("/nonexistent/engine.js")),
                ceiling: Duration::ZERO,
                base: None,
                reach: None,
            },
        )
        .unwrap();
        assert_eq!(record["engine"]["status"], "partial");
        assert_eq!(record["engine"]["reason"], "budget_exhausted");
        let pair = &record["pairs"][0];
        assert_eq!(
            pair["sides"]["caller_expects"]["compiler"]["reason"],
            "budget_exhausted"
        );
        assert_eq!(
            pair["sides"]["server_returns"]["compiler"]["reason"],
            "budget_exhausted"
        );
    }

    #[test]
    fn many_pairs_on_one_file_parse_it_once() {
        let (_dir, repo, _outside) = sandbox();
        let source: String = (1..=300)
            .map(|n| format!("await fetch('/p{n}');\n"))
            .collect();
        std::fs::write(repo.join("big.ts"), source).unwrap();
        let pairs: Vec<Value> = (1..=300).map(|n| route_pair("big.ts", n, "a.ts")).collect();
        let mut record = record_of(pairs);
        annotate_offline(&repo, &mut record).unwrap();
        let parsed = parsed_files();
        assert_eq!(parsed.len(), 1, "{parsed:?}");
        assert_eq!(record["pairs"][299]["wrapper"]["reason"], ROWS_MISSING);
    }

    /// A repository of services `(name, source file count)`, each a directory
    /// of that many files with one call on line 1, and a fake compiler
    /// process: it logs the root of every service it is started for, answers
    /// `init`, and then never answers a service whose name starts `slow` and
    /// refuses any other. Returns the repository, the fake and its log.
    fn services_repo(services: &[(&str, usize)]) -> (tempfile::TempDir, PathBuf, PathBuf, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let repo = dir.path().join("repo");
        let mut config = Vec::new();
        for (name, files) in services {
            std::fs::create_dir_all(repo.join(name)).unwrap();
            for n in 0..*files {
                std::fs::write(
                    repo.join(name).join(format!("f{n}.ts")),
                    "await fetch('/ok');\n",
                )
                .unwrap();
            }
            config.push(json!({ "name": name, "directory": name }));
        }
        std::fs::write(
            repo.join("carrick.json"),
            json!({ "services": config }).to_string(),
        )
        .unwrap();
        let log = dir.path().join("started.log");
        let fake = dir.path().join("fake.cjs");
        std::fs::write(
            &fake,
            format!(
                r#"
                const fs = require('fs');
                let slow = false;
                require('readline').createInterface({{input: process.stdin}}).on('line', line => {{
                  const r = JSON.parse(line);
                  if (r.action === 'shutdown') process.exit(0);
                  if (r.action === 'init') {{
                    fs.appendFileSync({log}, r.repo_root.split('/').pop() + '\n');
                    slow = r.repo_root.split('/').pop().startsWith('slow');
                    console.log(JSON.stringify({{request_id: r.request_id, status: 'ready'}}));
                    return;
                  }}
                  if (slow) return;
                  console.log(JSON.stringify({{request_id: r.request_id, status: 'error', errors: ['fixture stop']}}));
                }});
                "#,
                log = serde_json::to_string(&log).unwrap()
            ),
        )
        .unwrap();
        (dir, repo, fake, log)
    }

    /// The services the fake was started for, in order. The type stage
    /// starts a fresh process for the capture, so a service logs twice in a
    /// row: it is counted once.
    fn started_services(log: &Path) -> Vec<String> {
        let mut started: Vec<String> = std::fs::read_to_string(log)
            .unwrap_or_default()
            .lines()
            .map(str::to_string)
            .collect();
        started.dedup();
        started
    }

    fn one_end_in_each(services: &[&str]) -> Vec<Value> {
        services
            .iter()
            .map(|name| end_of("call", "http", "route", &format!("{name}/f0.ts"), 1))
            .collect()
    }

    fn run_pass(repo: &Path, fake: &Path, record: &mut Value, ceiling: Duration) {
        annotate(
            record,
            &Inputs {
                repo,
                store: None,
                sidecar: Some(fake),
                ceiling,
                base: None,
                reach: None,
            },
        )
        .unwrap();
    }

    fn reasons(record: &Value) -> Vec<String> {
        record["ends"]
            .as_array()
            .unwrap()
            .iter()
            .map(|end| end["type"]["reason"].as_str().unwrap_or("").to_string())
            .collect()
    }

    /// F: a service that overruns the ceiling is stopped, the record is
    /// written with the service that finished before it, and the status says
    /// the pass was cut.
    #[test]
    fn a_service_running_at_the_ceiling_is_stopped_and_the_record_is_written() {
        // `aa` is smaller, so it runs first and ends; `slow` then hangs.
        let (_dir, repo, fake, log) = services_repo(&[("slow", 3), ("aa", 1)]);
        let mut record = ends_record(one_end_in_each(&["slow", "aa"]));
        let began = Instant::now();
        run_pass(&repo, &fake, &mut record, Duration::from_secs(8));
        assert!(
            began.elapsed() < Duration::from_secs(20),
            "{:?}",
            began.elapsed()
        );
        assert_eq!(started_services(&log), ["aa", "slow"]);
        // `aa` ended inside the ceiling, with the stop its process gave.
        assert_eq!(reasons(&record), ["budget_exhausted", "site_unreadable"]);
        assert_eq!(record["engine"]["status"], "partial");
        assert_eq!(record["engine"]["reason"], "budget_exhausted");
    }

    /// G: the first service started is stopped with the whole budget: it
    /// says `service_over_budget`; a pass at the same version leaves it
    /// unstarted and keeps the word, and a pass at another version retries it.
    #[test]
    fn a_first_service_that_overran_is_marked_and_not_started_again() {
        let (_dir, repo, fake, log) = services_repo(&[("slow", 1), ("zz", 3)]);
        let mut record = ends_record(one_end_in_each(&["slow", "zz"]));
        run_pass(&repo, &fake, &mut record, Duration::from_secs(8));
        assert_eq!(started_services(&log), ["slow"]);
        assert_eq!(
            reasons(&record),
            ["service_over_budget", "budget_exhausted"]
        );
        assert_eq!(record["engine"]["reason"], "budget_exhausted");

        // Same version: `slow` is not started, `zz` is (and ends).
        let mut again = record.clone();
        run_pass(&repo, &fake, &mut again, Duration::from_secs(30));
        assert_eq!(started_services(&log), ["slow", "zz"]);
        assert_eq!(reasons(&again), ["service_over_budget", "site_unreadable"]);
        assert_eq!(again["engine"]["status"], "partial");

        // Another scanner version: it is retried.
        let mut newer = record.clone();
        newer["engine"]["scanner_version"] = json!("0.0.0");
        run_pass(&repo, &fake, &mut newer, Duration::from_secs(8));
        assert_eq!(started_services(&log)[2], "slow");
    }

    /// A ceiling of zero starts nothing and writes no `service_over_budget`.
    #[test]
    fn a_ceiling_of_zero_starts_no_service() {
        let (_dir, repo, fake, log) = services_repo(&[("aa", 1), ("slow", 2)]);
        let mut record = ends_record(one_end_in_each(&["aa", "slow"]));
        run_pass(&repo, &fake, &mut record, Duration::ZERO);
        assert!(started_services(&log).is_empty());
        assert_eq!(reasons(&record), ["budget_exhausted", "budget_exhausted"]);
        assert_eq!(record["engine"]["status"], "partial");
    }

    /// The order: services cut last time first, then the rest smallest
    /// first, ties in declared order.
    #[test]
    fn services_run_cut_first_then_smallest_first() {
        let (_dir, repo, fake, log) = services_repo(&[("c3", 3), ("a1", 1), ("b2", 2), ("d2", 2)]);
        let ends = one_end_in_each(&["c3", "a1", "b2", "d2"]);
        let mut record = ends_record(ends.clone());
        run_pass(&repo, &fake, &mut record, Duration::from_secs(30));
        assert_eq!(started_services(&log), ["a1", "b2", "d2", "c3"]);

        // `c3` was cut last time: it goes first.
        std::fs::remove_file(&log).unwrap();
        let mut held = ends;
        held[0]["type"] =
            json!({ "basis": "compiler", "type_kind": "response", "reason": "budget_exhausted" });
        let mut record = ends_record(held);
        run_pass(&repo, &fake, &mut record, Duration::from_secs(30));
        assert_eq!(started_services(&log), ["c3", "a1", "b2", "d2"]);
    }

    // ---- keeping a type the change cannot reach (carrick#5343) -------------

    /// The record's commit in [`ends_record`].
    fn commit() -> String {
        "0".repeat(40)
    }

    const BASE: &str = "1111111111111111111111111111111111111111";

    /// A read type no engine reading of the fixtures could give.
    fn sentinel(file: &str, line: u32) -> Value {
        json!({
            "basis": "compiler",
            "type_kind": "response",
            "alias": "Sentinel",
            "resolved_definition": "{ sentinel: true }",
            "expanded_definition": "{ sentinel: true }",
            "read_at": { "file": file, "line": line },
        })
    }

    /// One call end in each service, each holding the sentinel type, in a
    /// record read at this version.
    fn held_record(services: &[&str]) -> Value {
        let ends = one_end_in_each(services)
            .into_iter()
            .map(|mut end| {
                let file = end["file"].as_str().unwrap().to_string();
                end["type"] = sentinel(&file, 1);
                end
            })
            .collect();
        let mut record = ends_record(ends);
        record["engine"] = json!({
            "status": "done",
            "ms": 1,
            "scanner_version": env!("CARGO_PKG_VERSION"),
        });
        record
    }

    /// The scan's answer for `repo` at the record's commit, from `BASE`: each
    /// service `(name, reached files)`, every `<name>/f*.ts` a node.
    fn answer_for(repo: &Path, reached: &[(&str, &[&str])]) -> ReachAnswerFile {
        let root = repo.canonicalize().unwrap();
        let services = crate::service_derivation::resolve(&root).unwrap().services;
        let root_text = root.to_string_lossy().into_owned();
        ReachAnswerFile {
            version: REACH_ANSWER_VERSION,
            scanner_version: env!("CARGO_PKG_VERSION").to_string(),
            head: commit(),
            services: reached
                .iter()
                .map(|(name, files)| {
                    let config = services
                        .iter()
                        .find(|s| s.service_name.as_deref() == Some(name))
                        .unwrap();
                    let nodes = std::fs::read_dir(repo.join(name))
                        .unwrap()
                        .map(|e| format!("{name}/{}", e.unwrap().file_name().to_string_lossy()))
                        .collect();
                    crate::engine::type_reach::ServiceReach {
                        id: name.to_string(),
                        root: root_key(&root_text, config),
                        tsconfig: config.tsconfig.clone(),
                        base: BASE.to_string(),
                        whole: None,
                        nodes,
                        reached: files.iter().map(|f| f.to_string()).collect(),
                    }
                })
                .collect(),
        }
    }

    fn keep_pass(
        repo: &Path,
        fake: &Path,
        record: &mut Value,
        base: Option<&str>,
        reach: Option<&ReachAnswerFile>,
    ) {
        annotate(
            record,
            &Inputs {
                repo,
                store: None,
                sidecar: Some(fake),
                ceiling: Duration::from_secs(30),
                base,
                reach,
            },
        )
        .unwrap();
    }

    fn type_at(record: &Value, at: usize) -> &Value {
        &record["ends"][at]["type"]
    }

    /// A and B: an end whose file the change does not reach keeps its type
    /// byte for byte, and its service is never started; an end whose file
    /// is reached (its own edit, or the file defining its type) is read
    /// again.
    #[test]
    fn an_unreached_end_keeps_its_type_and_a_reached_one_is_read_again() {
        let (_dir, repo, fake, log) = services_repo(&[("aa", 2), ("bb", 1)]);
        let mut record = held_record(&["aa", "bb"]);
        // `aa/f1.ts` changed and reaches nothing of `aa/f0.ts`; the change to
        // `bb`'s type reaches `bb/f0.ts`.
        let reach = answer_for(&repo, &[("aa", &["aa/f1.ts"]), ("bb", &["bb/f0.ts"])]);
        keep_pass(&repo, &fake, &mut record, Some(BASE), Some(&reach));
        assert_eq!(type_at(&record, 0), &sentinel("aa/f0.ts", 1));
        assert_eq!(type_at(&record, 1)["reason"], "site_unreadable");
        assert_eq!(started_services(&log), ["bb"]);
    }

    /// C: with no `--base`, every end is read again, as before.
    #[test]
    fn with_no_base_every_end_is_read_again() {
        let (_dir, repo, fake, log) = services_repo(&[("aa", 2), ("bb", 1)]);
        let mut record = held_record(&["aa", "bb"]);
        let reach = answer_for(&repo, &[("aa", &[]), ("bb", &[])]);
        keep_pass(&repo, &fake, &mut record, None, Some(&reach));
        assert_eq!(reasons(&record), ["site_unreadable", "site_unreadable"]);
        assert_eq!(started_services(&log), ["bb", "aa"]);
    }

    /// D: `--base` at the record's own commit keeps every type, with no
    /// answer, and starts no service.
    #[test]
    fn a_base_at_the_records_commit_keeps_every_type_and_starts_nothing() {
        let (_dir, repo, fake, log) = services_repo(&[("aa", 1), ("bb", 1)]);
        let input = held_record(&["aa", "bb"]);
        let mut record = input.clone();
        keep_pass(&repo, &fake, &mut record, Some(&commit()), None);
        assert_eq!(record["ends"], input["ends"]);
        assert!(started_services(&log).is_empty());
        assert_eq!(record["engine"]["status"], "done");
    }

    /// E: a new end on a kept end's line makes the line name two calls:
    /// both state `several_sites_on_line`, the kept type is not kept.
    #[test]
    fn a_new_end_on_a_kept_ends_line_states_several_sites_for_both() {
        let (_dir, repo, fake, _log) = services_repo(&[("aa", 1)]);
        let mut record = held_record(&["aa"]);
        let mut added = end_of("call", "http", "route", "aa/f0.ts", 1);
        added["path"] = json!("/other");
        record["ends"].as_array_mut().unwrap().push(added);
        keep_pass(&repo, &fake, &mut record, Some(&commit()), None);
        assert_eq!(
            reasons(&record),
            [SEVERAL_SITES_ON_LINE, SEVERAL_SITES_ON_LINE]
        );
    }

    /// Another scanner version, a failed install, no answer, a stale answer
    /// or a whole reason: every end is read again.
    #[test]
    fn every_doubt_reads_the_end_again() {
        let (_dir, repo, fake, _log) = services_repo(&[("aa", 1)]);
        let unreached = answer_for(&repo, &[("aa", &[])]);
        let mut stale = unreached.clone();
        stale.head = BASE.to_string();
        let mut whole = unreached.clone();
        whole.services[0].whole = Some("no_record".to_string());
        let mut other_base = unreached.clone();
        other_base.services[0].base = "2".repeat(40);
        let mut other_root = unreached.clone();
        other_root.services[0].root = "elsewhere".to_string();
        let older = |record: &mut Value| record["engine"]["scanner_version"] = json!("0.0.0");
        let failed = |record: &mut Value| record["engine"]["reason"] = json!("install_incomplete");
        let none = |_: &mut Value| {};
        type Case<'a> = (&'a str, &'a dyn Fn(&mut Value), Option<&'a ReachAnswerFile>);
        let cases: [Case<'_>; 7] = [
            ("older version", &older, Some(&unreached)),
            ("failed install", &failed, Some(&unreached)),
            ("no answer", &none, None),
            ("stale answer", &none, Some(&stale)),
            ("whole", &none, Some(&whole)),
            ("other base", &none, Some(&other_base)),
            ("other root", &none, Some(&other_root)),
        ];
        // The control: the same pass keeps the type.
        let mut control = held_record(&["aa"]);
        keep_pass(&repo, &fake, &mut control, Some(BASE), Some(&unreached));
        assert_eq!(type_at(&control, 0), &sentinel("aa/f0.ts", 1));
        for (name, change, reach) in cases {
            let mut record = held_record(&["aa"]);
            change(&mut record);
            keep_pass(&repo, &fake, &mut record, Some(BASE), reach);
            assert_eq!(reasons(&record), ["site_unreadable"], "{name}");
        }
    }

    /// The words never kept are read again; an engine word is kept.
    #[test]
    fn only_a_read_type_or_an_engine_word_is_kept() {
        let (_dir, repo, fake, _log) = services_repo(&[("aa", 1)]);
        let word = |reason: &str| json!({ "basis": "compiler", "type_kind": "response", "reason": reason });
        // `compiler_stopped`: a passing loss is read again (carrick#5773).
        for reason in [
            "budget_exhausted",
            "site_unreadable",
            NOT_LOCATED,
            "compiler_stopped",
        ] {
            let mut record = held_record(&["aa"]);
            record["ends"][0]["type"] = word(reason);
            keep_pass(&repo, &fake, &mut record, Some(&commit()), None);
            assert_eq!(reasons(&record), ["site_unreadable"], "{reason}");
        }
        let mut record = held_record(&["aa"]);
        record["ends"][0]["type"] = word("unresolved_import");
        keep_pass(&repo, &fake, &mut record, Some(&commit()), None);
        assert_eq!(type_at(&record, 0), &word("unresolved_import"));
        // A read type read at another place is not this end's.
        let mut record = held_record(&["aa"]);
        record["ends"][0]["type"] = sentinel("aa/f0.ts", 2);
        keep_pass(&repo, &fake, &mut record, Some(&commit()), None);
        assert_eq!(reasons(&record), ["site_unreadable"]);
    }

    /// One end read again at a `file:line` reads every end there again.
    #[test]
    fn an_end_read_again_reads_its_whole_site_again() {
        let (_dir, repo, fake, log) = services_repo(&[("aa", 1)]);
        let mut record = held_record(&["aa"]);
        // A serving end on the same line, with no type held.
        record["ends"]
            .as_array_mut()
            .unwrap()
            .push(end_of("endpoint", "http", "route", "aa/f0.ts", 1));
        keep_pass(&repo, &fake, &mut record, Some(&commit()), None);
        assert_ne!(type_at(&record, 0), &sentinel("aa/f0.ts", 1));
        assert_eq!(started_services(&log), ["aa"]);
    }

    /// The pure answer: only a node outside the reached files, at the same
    /// base, with no whole reason, is left.
    #[test]
    fn an_answer_leaves_only_an_unreached_node() {
        let reach = crate::engine::type_reach::ServiceReach {
            id: "aa".to_string(),
            root: "aa".to_string(),
            tsconfig: None,
            base: BASE.to_string(),
            whole: None,
            nodes: vec!["aa/a.ts".to_string(), "aa/b.ts".to_string()],
            reached: vec!["aa/b.ts".to_string()],
        };
        assert!(reach.leaves(BASE, "aa/a.ts"));
        assert!(!reach.leaves(BASE, "aa/b.ts"));
        assert!(!reach.leaves(BASE, "aa/c.ts"));
        assert!(!reach.leaves(&commit(), "aa/a.ts"));
        let whole = crate::engine::type_reach::ServiceReach {
            whole: Some("setup_differs".to_string()),
            ..reach
        };
        assert!(!whole.leaves(BASE, "aa/a.ts"));
    }
}
