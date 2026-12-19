//! The bridge's checker surface: one tsrs program over the compiler engine's
//! shadow, one generation alive at a time, and generation-tagged handles for
//! the types, symbols, signatures and index infos it hands out.
//!
//! Every call takes and returns JSON (the sidecar's facade, `tsrs/facade.ts`,
//! is the one caller). A call either answers or names a signal
//! (`{"signal": "..."}`); the facade turns a signal into a fall-back of the
//! whole `infer` request to the TypeScript 6 path (READY-tsrs-infer D5).
//!
//! Handles: `(generation << 24) | index`. A handle from an older generation is
//! re-anchored: the call that made it is run again on the current program
//! (its node arguments looked up again, which needs their file unchanged), so
//! a symbol of an unchanged file survives the unwidened pass's rebuilds. A
//! handle that cannot be re-anchored is the `stale_handle` signal.
//!
//! Memory: every build follows tsrs's own free-everything recipe (the one
//! `tsc -b` uses): `route_by_owner()` once, loader + checker + checker
//! diagnostic regions per program, the checker handle and every handle of the
//! old generation dropped before the next build, then `free_unshared_program`
//! on the old program (READY-tsrs-infer T5 "Leak result"). The checker is
//! taken inside a region of the generation's own (`build_region`), as tsrs's
//! API builds enter one on their calling thread (`enter_api_region`): the
//! checker's region is a scratch region, and what the checker allocates while
//! the node builder runs (`typeToTypeNode`) goes one level out of it, to the
//! target that was current when the checker was taken. Without the build
//! region that was the thread's arena, which is never freed: a held process
//! grew by about 15 MB per golden-a request (#5448).

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Once};

use serde_json::{Value, json};
use tsrs_ast::{Kind, Node, SourceFile, SourceFileParseOptions, Symbol, SymbolFlags};
use tsrs_checker::{
    Checker, ContextFlags, Flags as NodeBuilderFlags, IndexInfo, ObjectFlags, Signature,
    SignatureKind, Type, TypeFlags, TypeFormatFlags, UnionReduction,
};
use tsrs_compiler::{
    CheckerHandle, CompilerHost, Program, ProgramOptions, ProgramRegions,
    new_cached_fs_compiler_host, new_program,
};
use tsrs_contentmapper::{self as contentmapper, Mapper, Project};
use tsrs_core::arena::Region;
use tsrs_core::context::{CheckerLifetime, Context, with_checker_lifetime};
use tsrs_core::{P, ensure_script_kind_from_file_name};
use tsrs_diagnostics::Message;
use tsrs_tsoptions::{ParseConfigHost, ParsedCommandLine};
use tsrs_vfs::FS;

/// A named reason to leave the request on TypeScript 6.
#[derive(Debug, Clone)]
pub struct Signal(pub String);

impl Signal {
    fn new(s: impl Into<String>) -> Signal {
        Signal(s.into())
    }
}

type R<T> = Result<T, Signal>;

#[derive(Clone, Copy)]
enum Obj {
    T(P<Type>),
    S(P<Symbol>),
    G(P<Signature>),
    I(P<IndexInfo>),
}

/// An argument as the facade sends it.
#[derive(Clone, Debug)]
enum Arg {
    /// A handle.
    H(u64),
    /// A node: shadow path, UTF-16 start and end in the shadow's text, kind name.
    N {
        path: String,
        start: u32,
        end: u32,
        kind: String,
    },
    /// A default library node by a named declaration, whose file's text the two engines need not share: that
    /// declaration, its name, or a node inside it.
    L(LibNode),
    /// A list of arguments.
    A(Vec<Arg>),
    /// Anything else (string, number, bool, null).
    V(Value),
}

#[derive(Clone, Debug)]
struct LibNode {
    file: String,
    kind: String,
    name: String,
    ordinal: usize,
    part: LibPart,
}

/// Which node of a named library declaration is meant.
#[derive(Clone, Debug)]
enum LibPart {
    Declaration,
    Name,
    /// The node at this place among the declaration's descendants of this kind.
    Inside(String, usize),
}

/// How a handle was made, so it can be made again on a later generation.
#[derive(Clone)]
struct Recipe {
    generation: u32,
    m: String,
    a: Vec<Arg>,
    idx: Option<usize>,
    /// For a member of a list: the symbol's name or the type's print, preferred over `idx` on re-anchoring.
    key: Option<String>,
}

struct ConfigHost {
    fs: Arc<dyn FS>,
    cwd: String,
}
impl ParseConfigHost for ConfigHost {
    fn fs(&self) -> &dyn FS {
        &*self.fs
    }
    fn get_current_directory(&self) -> &str {
        &self.cwd
    }
}

pub struct Engine {
    ctx: Context,
    ctx_api: Context,
    cfg: P<ParsedCommandLine>,
    cwd: String,
    base_fs: &'static dyn FS,
    generation: u32,
    builds: u32,
    program: Option<&'static Program>,
    regions: Option<Arc<ProgramRegions>>,
    /// The target the checker's allocations escape to (see the module comment); freed after the checker and
    /// the program, which point into it.
    build_region: Option<Region>,
    checker: Option<CheckerHandle>,
    /// Shadow path -> text, the files of this generation whose text is not the shadow's.
    overlay: HashMap<String, String>,
    /// TypeScript 6's text for the bundled library files that differ from it, by the bundled path (see `lib_overlay`).
    libs: Arc<HashMap<String, &'static str>>,
    /// Per generation, a hash of each overlaid file's text (a node argument is valid on a later
    /// generation only when its file's entry is the same).
    hist: Vec<HashMap<String, u64>>,
    objs: Vec<Obj>,
    types: HashMap<P<Type>, u32>,
    symbols: HashMap<P<Symbol>, u32>,
    sigs: HashMap<P<Signature>, u32>,
    infos: HashMap<P<IndexInfo>, u32>,
    recipes: HashMap<u64, Recipe>,
    reanchored: HashMap<u64, u64>,
    lib_ordinals: HashMap<String, LibIndex>,
    stats: Stats,
}

/// What the engine counts about its own use, for one session: the crossings the facade makes (per method,
/// with the engine's own time in them) and how often an older generation's handle was made again.
#[derive(Default)]
struct Stats {
    /// Method key (`@prop` and `@info` split by what they read) -> (calls, microseconds inside the engine).
    methods: HashMap<String, (u64, u64)>,
    /// Microseconds the whole crossing took on the addon side, argument parsing and answer writing included.
    wrapper_us: u64,
    /// Handles of an older generation made again on the current one.
    reanchors: u64,
    /// Older-generation handles answered from the table of earlier re-anchorings.
    reanchor_hits: u64,
    /// Handles that could not be made again (each is a fall-back signal).
    reanchor_failed: u64,
    /// Handles made for an object the generation had not handed out yet, and handles answered again for one it had.
    handles_new: u64,
    handles_reused: u64,
}

/// A default library file's named declarations, by place and by name: the two engines bundle different texts
/// of these files, so a declaration crosses as its kind, its name and its ordinal among those with both.
#[derive(Default)]
struct LibIndex {
    ordinal: HashMap<P<Node>, u32>,
    by_name: HashMap<(String, String), Vec<P<Node>>>,
}

thread_local! {
    static LAST_PANIC: RefCell<String> = const { RefCell::new(String::new()) };
}
static PANIC_HOOK: Once = Once::new();
static ROUTE: Once = Once::new();

fn last_panic() -> String {
    LAST_PANIC.with(|p| p.borrow().clone())
}

/// Runs `f`, turning a tsrs panic into the `panic:<location>` signal.
pub fn guarded<T>(f: impl FnOnce() -> R<T>) -> R<T> {
    PANIC_HOOK.call_once(|| {
        let prev = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            let loc = info
                .location()
                .map(|l| format!("{}:{}", l.file().rsplit('/').next().unwrap_or(""), l.line()))
                .unwrap_or_default();
            LAST_PANIC.with(|p| *p.borrow_mut() = loc);
            if std::env::var_os("CARRICK_TSRS_SHOW_PANIC").is_some() {
                prev(info);
            }
        }));
    });
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(f))
        .unwrap_or_else(|_| Err(Signal::new(format!("panic:{}", last_panic()))))
}

fn hash_text(s: &str) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    s.hash(&mut h);
    h.finish()
}

/// The library files the engine reads as TypeScript 6 has them. tsrs bundles TypeScript 7.1's library, and a file
/// of it can differ from TypeScript 6's in what it declares: `lib.dom.d.ts` lists `"json"` among the request
/// destinations, which 6.0 does not, so an expanded DOM `Request` printed nine characters longer (#5436).
/// Where a bundled file and TypeScript 6's of the same name differ in more than comments, the engine parses
/// TypeScript 6's (`LibHost`). A file that tsrs does not bundle is left out, and so is one whose `/// <reference`
/// lines differ: those umbrella files (`lib.esnext.d.ts`) name libraries tsrs files under other names. The texts
/// are chosen once per process and kept for its life, as the bundled ones are, so a rebuild parses them in place.
fn lib_overlay(
    base: &'static dyn FS,
    libs: HashMap<String, String>,
) -> Arc<HashMap<String, &'static str>> {
    // Chosen once per process: the texts are leaked, and a restart at the build cap opens the engine again.
    static CHOSEN: std::sync::OnceLock<Arc<HashMap<String, &'static str>>> =
        std::sync::OnceLock::new();
    CHOSEN
        .get_or_init(|| {
            let dir = tsrs_vfs::bundled::default_lib_path();
            Arc::new(
                libs.into_iter()
                    .filter_map(|(name, text)| {
                        let path = format!("{dir}/{name}");
                        let ours = base.read_file(&path)?;
                        (references(&ours) == references(&text)
                            && declarations(&ours) != declarations(&text))
                        .then(|| (path, &*Box::leak(text.into_boxed_str())))
                    })
                    .collect(),
            )
        })
        .clone()
}

/// The compiler host with the library files `lib_overlay` chose: they are parsed from TypeScript 6's text, and
/// everything else is the wrapped host's.
struct LibHost {
    inner: Arc<dyn CompilerHost>,
    libs: Arc<HashMap<String, &'static str>>,
}

impl CompilerHost for LibHost {
    fn fs(&self) -> &dyn FS {
        self.inner.fs()
    }
    fn default_library_path(&self) -> &str {
        self.inner.default_library_path()
    }
    fn get_current_directory(&self) -> &str {
        self.inner.get_current_directory()
    }
    fn trace(&self, msg: &'static Message, args: &[&dyn std::fmt::Display]) {
        self.inner.trace(msg, args)
    }
    fn get_source_file(&self, opts: SourceFileParseOptions) -> Option<P<SourceFile>> {
        match self.libs.get(&opts.file_name) {
            Some(&text) => {
                let kind = ensure_script_kind_from_file_name(&opts.file_name);
                Some(tsrs_parser::parse_source_file_embedded(opts, text, kind))
            }
            None => self.inner.get_source_file(opts),
        }
    }
    fn get_content_mapped_source_files(
        &self,
        parse_options: SourceFileParseOptions,
        mapper: &Mapper,
    ) -> Result<contentmapper::SourceFiles, contentmapper::Error> {
        self.inner
            .get_content_mapped_source_files(parse_options, mapper)
    }
    fn content_mapper_project(&self) -> Option<Arc<dyn Project>> {
        self.inner.content_mapper_project()
    }
    fn get_resolved_project_reference(
        &self,
        file_name: &str,
        path: tsrs_core::tspath::Path,
    ) -> Option<P<ParsedCommandLine>> {
        self.inner.get_resolved_project_reference(file_name, path)
    }
}

/// The `/// <reference` lines of a library file.
fn references(text: &str) -> Vec<&str> {
    text.lines()
        .map(str::trim)
        .filter(|l| l.starts_with("/// <reference"))
        .collect()
}

/// A library file's text without comments or any white space: what it declares. Strings are kept whole, so a `//`
/// inside one is not a comment.
fn declarations(text: &str) -> String {
    let mut out = String::with_capacity(text.len() / 2);
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '/' if chars.peek() == Some(&'/') => while chars.next_if(|&n| n != '\n').is_some() {},
            '/' if chars.peek() == Some(&'*') => {
                chars.next();
                let mut last = ' ';
                for n in chars.by_ref() {
                    if last == '*' && n == '/' {
                        break;
                    }
                    last = n;
                }
            }
            '"' | '\'' | '`' => {
                out.push(c);
                while let Some(n) = chars.next() {
                    out.push(n);
                    if n == '\\' {
                        out.extend(chars.next());
                    } else if n == c {
                        break;
                    }
                }
            }
            c if c.is_whitespace() => {}
            c => out.push(c),
        }
    }
    out
}

fn overlay_fs(base: &'static dyn FS, ov: HashMap<String, String>) -> Arc<dyn FS> {
    let ov = Arc::new(ov);
    let ov2 = ov.clone();
    Arc::new(tsrs_vfs::wrapvfs::wrap(
        base,
        tsrs_vfs::wrapvfs::Replacements {
            read_file: Some(Box::new(move |p: &str| {
                ov.get(p).cloned().or_else(|| base.read_file(p))
            })),
            file_exists: Some(Box::new(move |p: &str| {
                ov2.contains_key(p) || base.file_exists(p)
            })),
            ..Default::default()
        },
    ))
}

fn kind_name(n: P<Node>) -> String {
    format!("{:?}", n.kind())
}

fn text_pos(p: tsrs_core::TextPos) -> Option<u32> {
    p.source_offset().map(|v| v as u32)
}

/// What TypeScript 7 parses a name in a type's heritage (`interface A extends b.C<D>`, `implements b.C`) as, by the
/// kind TypeScript 6 gives it: a type reference, where TypeScript 6 has an expression.
fn heritage_kind(kind: &str) -> Option<&'static str> {
    match kind {
        "ExpressionWithTypeArguments" => Some("TypeReference"),
        "PropertyAccessExpression" => Some("QualifiedName"),
        _ => None,
    }
}

/// The node of `kind` spanning exactly `[pos, end)` (UTF-8) in `sf`, outermost first.
fn find_node(sf: P<SourceFile>, pos: u32, end: u32, kind: &str) -> Option<P<Node>> {
    let root = sf.as_node();
    if text_pos(root.pos()) == Some(pos)
        && text_pos(root.end()) == Some(end)
        && kind_name(root) == kind
    {
        return Some(root);
    }
    let mut stack = vec![root];
    while let Some(n) = stack.pop() {
        let mut found = None;
        n.for_each_child(&mut |c: P<Node>| {
            let (cp, ce) = (text_pos(c.pos()), text_pos(c.end()));
            if let (Some(cp), Some(ce)) = (cp, ce)
                && cp <= pos
                && ce >= end
            {
                if cp == pos && ce == end && kind_name(c) == kind {
                    found = Some(c);
                    return true;
                }
                stack.push(c);
            }
            false
        });
        if found.is_some() {
            return found;
        }
    }
    None
}

/// The node of `kind` at `[pos, end)` that a JavaScript file's doc comment wrote: the parser hangs a copy of it on the
/// declaration it types, whose own span does not hold it.
fn find_doc_comment_node(sf: P<SourceFile>, pos: u32, end: u32, kind: &str) -> Option<P<Node>> {
    if !tsrs_ast::is_source_file_js(sf) {
        return None;
    }
    descendants(sf.as_node()).into_iter().find(|n| {
        text_pos(n.pos()) == Some(pos) && text_pos(n.end()) == Some(end) && kind_name(*n) == kind
    })
}

fn source_file_of(n: P<Node>) -> Option<P<SourceFile>> {
    tsrs_ast::get_source_file_of_node(n)
}

fn parse_arg(v: &Value) -> R<Arg> {
    Ok(match v {
        Value::Object(o) if o.contains_key("h") => {
            Arg::H(o["h"].as_u64().ok_or_else(|| Signal::new("arg:handle"))?)
        }
        Value::Object(o) if o.contains_key("n") => {
            let n = o["n"].as_array().ok_or_else(|| Signal::new("arg:node"))?;
            Arg::N {
                path: n
                    .first()
                    .and_then(Value::as_str)
                    .ok_or_else(|| Signal::new("arg:node"))?
                    .to_string(),
                start: n
                    .get(1)
                    .and_then(Value::as_u64)
                    .ok_or_else(|| Signal::new("arg:node"))? as u32,
                end: n
                    .get(2)
                    .and_then(Value::as_u64)
                    .ok_or_else(|| Signal::new("arg:node"))? as u32,
                kind: n.get(3).and_then(Value::as_str).unwrap_or("").to_string(),
            }
        }
        Value::Object(o) if o.contains_key("l") => {
            let l = o["l"]
                .as_array()
                .ok_or_else(|| Signal::new("arg:library_node"))?;
            let text = |i: usize| {
                l.get(i)
                    .and_then(Value::as_str)
                    .map(str::to_string)
                    .ok_or_else(|| Signal::new("arg:library_node"))
            };
            let number = |i: usize| {
                l.get(i)
                    .and_then(Value::as_u64)
                    .map(|v| v as usize)
                    .ok_or_else(|| Signal::new("arg:library_node"))
            };
            Arg::L(LibNode {
                file: text(0)?,
                kind: text(1)?,
                name: text(2)?,
                ordinal: number(3)?,
                part: match l.get(4) {
                    Some(Value::Bool(true)) => LibPart::Name,
                    Some(Value::String(kind)) => LibPart::Inside(kind.clone(), number(5)?),
                    _ => LibPart::Declaration,
                },
            })
        }
        Value::Array(a) => Arg::A(a.iter().map(parse_arg).collect::<R<_>>()?),
        other => Arg::V(other.clone()),
    })
}

/// tsrs marks an internal symbol name (`__call`, `__object`, `__@iterator@12`) with a leading `\u{7f}` where
/// TypeScript 6 writes `__`.
const INTERNAL: char = '\u{7f}';

/// TypeScript 6's `escapedName` for a tsrs name: internal markers become `__`, and a user name that starts
/// with two underscores gains a third.
fn ts6_escaped_name(name: &str) -> String {
    if name.starts_with(INTERNAL) {
        return name.replace(INTERNAL, "__");
    }
    if name.starts_with("__") {
        return format!("_{name}");
    }
    name.to_string()
}

/// TypeScript 6's `symbolName` (`Symbol.getName()`): the escaped name with a user name's third underscore removed.
fn ts6_name(name: &str) -> String {
    if name.starts_with(INTERNAL) {
        name.replace(INTERNAL, "__")
    } else {
        name.to_string()
    }
}

/// TypeScript 6's `isReservedMemberName` on the escaped name: an internal name other than `__@...`, `__#...`
/// and `___...`.
fn is_reserved_member_name(name: &str) -> bool {
    let mut chars = name.chars();
    chars.next() == Some(INTERNAL) && !matches!(chars.next(), Some('@' | '#' | '_'))
}

/// A declaration's name as both engines write it, for matching a default library declaration by name: an
/// identifier or literal's text, or `[Symbol.iterator]` for a well-known symbol's computed name.
fn declaration_name(name: P<Node>) -> Option<String> {
    match name.kind() {
        Kind::Identifier | Kind::PrivateIdentifier | Kind::StringLiteral | Kind::NumericLiteral => {
            Some(name.text().to_string())
        }
        Kind::ComputedPropertyName => {
            // `expression()` panics on a kind it does not know: check each kind before asking.
            let e = name.expression()?;
            if e.kind() != Kind::PropertyAccessExpression {
                return None;
            }
            let target = e.expression()?;
            let member = e.name()?;
            (target.kind() == Kind::Identifier && member.kind() == Kind::Identifier)
                .then(|| format!("[{}.{}]", target.text(), member.text()))
        }
        _ => None,
    }
}

/// The nodes under `root`, in source order (TypeScript 6's `forEachChild` order).
fn descendants(root: P<Node>) -> Vec<P<Node>> {
    let mut out = vec![];
    let mut stack = vec![root];
    while let Some(x) = stack.pop() {
        if x != root {
            out.push(x);
        }
        let mut kids = vec![];
        x.for_each_child(&mut |k: P<Node>| {
            kids.push(k);
            false
        });
        stack.extend(kids.into_iter().rev());
    }
    out
}

impl Engine {
    /// Opens the shadow's `w/tsconfig.json` and builds generation 1.
    pub fn open(shadow_dir: &str, libs: HashMap<String, String>) -> R<Engine> {
        ROUTE.call_once(tsrs_core::arena::route_by_owner);
        let cwd = format!("{shadow_dir}/w");
        let base_fs: &'static dyn FS =
            Box::leak(Box::new(tsrs_vfs::bundled::wrap_fs(tsrs_vfs::osvfs::fs())));
        let host = ConfigHost {
            fs: Arc::new(tsrs_vfs::bundled::wrap_fs(tsrs_vfs::osvfs::fs())),
            cwd: cwd.clone(),
        };
        let tsconfig = format!("{cwd}/tsconfig.json");
        let ctx = Context::default();
        let (cfg, diags) = tsrs_tsoptions::get_parsed_command_line_of_config_file(
            &tsconfig, None, None, &host, None,
        );
        let cfg = P::new(cfg.ok_or_else(|| Signal::new(format!("shadow_config:{}", diags.len())))?);
        let ctx_api = with_checker_lifetime(&ctx, CheckerLifetime::API);
        let mut e = Engine {
            ctx,
            ctx_api,
            cfg,
            cwd,
            base_fs,
            generation: 0,
            builds: 0,
            program: None,
            regions: None,
            build_region: None,
            checker: None,
            overlay: HashMap::new(),
            libs: lib_overlay(base_fs, libs),
            hist: vec![HashMap::new()],
            objs: vec![],
            types: HashMap::new(),
            symbols: HashMap::new(),
            sigs: HashMap::new(),
            infos: HashMap::new(),
            recipes: HashMap::new(),
            reanchored: HashMap::new(),
            lib_ordinals: HashMap::new(),
            stats: Stats::default(),
        };
        e.build(HashMap::new())?;
        Ok(e)
    }

    pub fn generation(&self) -> u32 {
        self.generation
    }

    /// A new generation over the shadow with `overlay` (shadow path -> text) in place of those files.
    pub fn build(&mut self, overlay: HashMap<String, String>) -> R<u32> {
        // Drop the checker (it keeps its region entered) and every handle of the old generation first.
        self.checker = None;
        self.objs.clear();
        self.types.clear();
        self.symbols.clear();
        self.sigs.clear();
        self.infos.clear();
        self.reanchored.clear();
        self.lib_ordinals.clear();
        if let Some(old) = self.program.take() {
            // SAFETY: every handle into `old` (checker, objects, interning maps) was dropped above.
            unsafe { tsrs_compiler::free_unshared_program(old) };
        }
        self.regions = None;
        self.build_region = None;
        let build_region = Region::new(1 << 20);
        // Entered while the checker is taken, so that it is the checker region's outer target; the handle
        // keeps its own region entered for the calls that follow.
        let _build_scope = build_region.enter();
        let regions = Arc::new(ProgramRegions::default());
        let inner: Arc<dyn CompilerHost> = new_cached_fs_compiler_host(
            &self.cwd,
            overlay_fs(self.base_fs, overlay.clone()),
            &tsrs_vfs::bundled::default_lib_path(),
            None,
            None,
            None,
        );
        let host: Arc<dyn CompilerHost> = Arc::new(LibHost {
            inner,
            libs: self.libs.clone(),
        });
        let mut opts = ProgramOptions::new(self.cfg.clone(), host);
        opts.regions = Some(regions.clone());
        opts.checker_regions = true;
        opts.checker_diagnostic_regions = true;
        let program: &'static Program =
            new_program(&self.ctx, opts).map_err(|_| Signal::new("program_failed"))?;
        self.builds += 1;
        self.generation += 1;
        // A recipe is only read to make an older handle again, and only the generation before this one is
        // kept for that (an older handle falls back to TypeScript 6, as a file that changed does): without
        // this the table grew by every handle of every generation the process ever built.
        let oldest = self.generation.saturating_sub(1);
        self.recipes.retain(|h, _| (h >> 24) as u32 >= oldest);
        self.hist.truncate(self.generation as usize);
        for then in self.hist.iter_mut().take(oldest as usize) {
            *then = HashMap::new();
        }
        self.hist.push(
            overlay
                .iter()
                .map(|(k, v)| (k.clone(), hash_text(v)))
                .collect(),
        );
        self.overlay = overlay;
        self.checker = Some(program.get_type_checker(&self.ctx_api));
        self.program = Some(program);
        self.regions = Some(regions);
        self.build_region = Some(build_region);
        Ok(self.generation)
    }

    fn diagnostics(&mut self, path: &str) -> R<Value> {
        let program = self.program()?;
        let sf = program
            .get_source_file(path)
            .ok_or_else(|| Signal::new("diagnostics_file_not_in_program"))?;
        let mut found = program.get_syntactic_diagnostics(&self.ctx_api, Some(sf));
        let checker = self
            .checker
            .as_deref_mut()
            .ok_or_else(|| Signal::new("no_checker"))?;
        found.extend(program.get_semantic_diagnostics_with_checker(&self.ctx_api, checker, sf));
        let positions = sf.get_position_map();
        let list: Vec<Value> = found
            .iter()
            .filter(|d| d.file().is_some_and(|f| f == sf))
            .filter_map(|d| {
                d.pos()
                    .map(|p| json!([positions.utf8_to_utf16(p), d.code()]))
            })
            .collect();
        Ok(Value::Array(list))
    }

    /// Go-to-implementation at `name`. The language service takes the program's checker itself, through the pool's
    /// lock, which is not reentrant: the engine gives its own hold up for the call and takes the same checker back
    /// after it, so every handle stays good. Both are done inside the generation's `build_region`, the target the
    /// checker's allocations escape to (see the module comment).
    fn implementations(&mut self, name: P<Node>) -> R<Vec<P<Node>>> {
        let program = self.program()?;
        let file = source_file_of(name).ok_or_else(|| Signal::new("implementations_no_file"))?;
        let region = self
            .build_region
            .clone()
            .ok_or_else(|| Signal::new("no_program"))?;
        let _scope = region.enter();
        self.checker = None;
        // A panic inside the service must not leave the engine without its checker: the next question needs it.
        let found = guarded(|| {
            crate::implementations::implementations(program, &self.ctx_api, file, name)
                .map_err(Signal)
        });
        self.checker = Some(program.get_type_checker(&self.ctx_api));
        found
    }

    fn program(&self) -> R<&'static Program> {
        self.program.ok_or_else(|| Signal::new("no_program"))
    }

    fn handle_of(&self, idx: u32) -> u64 {
        ((self.generation as u64) << 24) | idx as u64
    }

    fn intern(&mut self, o: Obj, recipe: Option<Recipe>) -> u64 {
        let existing = match o {
            Obj::T(t) => self.types.get(&t).copied(),
            Obj::S(s) => self.symbols.get(&s).copied(),
            Obj::G(g) => self.sigs.get(&g).copied(),
            Obj::I(i) => self.infos.get(&i).copied(),
        };
        if let Some(i) = existing {
            self.stats.handles_reused += 1;
            return self.handle_of(i);
        }
        self.stats.handles_new += 1;
        let i = self.objs.len() as u32;
        self.objs.push(o);
        match o {
            Obj::T(t) => self.types.insert(t, i),
            Obj::S(s) => self.symbols.insert(s, i),
            Obj::G(g) => self.sigs.insert(g, i),
            Obj::I(x) => self.infos.insert(x, i),
        };
        let h = self.handle_of(i);
        if let Some(r) = recipe {
            self.recipes.insert(h, r);
        }
        h
    }

    fn checker(&mut self) -> R<&mut Checker> {
        self.checker
            .as_deref_mut()
            .ok_or_else(|| Signal::new("no_checker"))
    }

    /// The object behind `h`, re-anchored on the current generation when it is older.
    fn obj(&mut self, h: u64) -> R<Obj> {
        let generation = (h >> 24) as u32;
        let idx = (h & 0xff_ffff) as usize;
        if generation == self.generation {
            return self
                .objs
                .get(idx)
                .copied()
                .ok_or_else(|| Signal::new("handle_unknown"));
        }
        if generation > self.generation {
            return Err(Signal::new("handle_unknown"));
        }
        if let Some(&n) = self.reanchored.get(&h) {
            self.stats.reanchor_hits += 1;
            return self.obj(n);
        }
        let Some(r) = self.recipes.get(&h).cloned() else {
            self.stats.reanchor_failed += 1;
            return Err(Signal::new("stale_handle:no_recipe"));
        };
        let now = match self.reanchor(&r) {
            Ok(now) => now,
            Err(signal) => {
                self.stats.reanchor_failed += 1;
                return Err(signal);
            }
        };
        self.stats.reanchors += 1;
        self.reanchored.insert(h, now);
        self.obj(now)
    }

    fn reanchor(&mut self, r: &Recipe) -> R<u64> {
        // A node argument names the same node only if its file has the same text now.
        fn nodes_valid(a: &[Arg], then: &HashMap<String, u64>, now: &HashMap<String, u64>) -> bool {
            a.iter().all(|x| match x {
                Arg::N { path, .. } => then.get(path) == now.get(path),
                Arg::A(v) => nodes_valid(v, then, now),
                _ => true,
            })
        }
        let then = self
            .hist
            .get(r.generation as usize)
            .cloned()
            .unwrap_or_default();
        let now = self
            .hist
            .get(self.generation as usize)
            .cloned()
            .unwrap_or_default();
        if !nodes_valid(&r.a, &then, &now) {
            return Err(Signal::new("stale_handle:file_changed"));
        }
        let res = self.call(&r.m, &r.a)?;
        let pick = |v: &Value| v.as_u64();
        let h = match (&res, r.idx) {
            (Value::Array(list), Some(i)) => {
                let by_key = match &r.key {
                    Some(k) => {
                        let mut found = None;
                        for v in list {
                            if let Some(h) = pick(v)
                                && self.key_of(h)?.as_deref() == Some(k.as_str())
                            {
                                found = Some(h);
                                break;
                            }
                        }
                        found
                    }
                    None => None,
                };
                by_key.or_else(|| list.get(i).and_then(pick))
            }
            (v, None) => pick(v),
            _ => None,
        };
        h.ok_or_else(|| Signal::new("stale_handle:gone"))
    }

    /// What identifies a list member across generations: a symbol's name or a type's print.
    fn key_of(&mut self, h: u64) -> R<Option<String>> {
        Ok(match self.obj(h)? {
            Obj::S(s) => Some(s.name().to_string()),
            Obj::T(t) => {
                let c = self.checker()?;
                Some(c.type_to_string_ex_exported(t, None, TypeFormatFlags::NoTruncation, None))
            }
            _ => None,
        })
    }

    fn ty(&mut self, a: &[Arg], i: usize) -> R<P<Type>> {
        match a.get(i) {
            Some(Arg::H(h)) => match self.obj(*h)? {
                Obj::T(t) => Ok(t),
                _ => Err(Signal::new("arg:not_a_type")),
            },
            _ => Err(Signal::new("arg:type")),
        }
    }
    fn sym(&mut self, a: &[Arg], i: usize) -> R<P<Symbol>> {
        match a.get(i) {
            Some(Arg::H(h)) => match self.obj(*h)? {
                Obj::S(s) => Ok(s),
                _ => Err(Signal::new("arg:not_a_symbol")),
            },
            _ => Err(Signal::new("arg:symbol")),
        }
    }
    fn sig(&mut self, a: &[Arg], i: usize) -> R<P<Signature>> {
        match a.get(i) {
            Some(Arg::H(h)) => match self.obj(*h)? {
                Obj::G(s) => Ok(s),
                _ => Err(Signal::new("arg:not_a_signature")),
            },
            _ => Err(Signal::new("arg:signature")),
        }
    }
    fn node(&mut self, a: &[Arg], i: usize) -> R<P<Node>> {
        match a.get(i) {
            Some(Arg::N {
                path,
                start,
                end,
                kind,
            }) => {
                let sf = self
                    .program()?
                    .get_source_file(path)
                    .ok_or_else(|| Signal::new("node_file_not_in_program"))?;
                let pm = sf.get_position_map();
                let (p8, e8) = (pm.utf16_to_utf8(*start), pm.utf16_to_utf8(*end));
                find_node(sf, p8, e8, kind)
                    .or_else(|| find_node(sf, p8, e8, heritage_kind(kind)?))
                    .or_else(|| find_doc_comment_node(sf, p8, e8, kind))
                    .ok_or_else(|| Signal::new(format!("node_not_found:{kind}")))
            }
            Some(Arg::L(node)) => self.lib_node(&node.clone()),
            _ => Err(Signal::new("arg:node")),
        }
    }
    fn opt_node(&mut self, a: &[Arg], i: usize) -> R<Option<P<Node>>> {
        match a.get(i) {
            None | Some(Arg::V(Value::Null)) => Ok(None),
            _ => self.node(a, i).map(Some),
        }
    }
    fn num(a: &[Arg], i: usize) -> R<u64> {
        match a.get(i) {
            Some(Arg::V(v)) => v.as_u64().ok_or_else(|| Signal::new("arg:number")),
            _ => Err(Signal::new("arg:number")),
        }
    }
    fn string(a: &[Arg], i: usize) -> R<String> {
        match a.get(i) {
            Some(Arg::V(Value::String(s))) => Ok(s.clone()),
            _ => Err(Signal::new("arg:string")),
        }
    }

    fn rec(&self, m: &str, a: &[Arg], idx: Option<usize>, key: Option<String>) -> Option<Recipe> {
        Some(Recipe {
            generation: self.generation,
            m: m.to_string(),
            a: a.to_vec(),
            idx,
            key,
        })
    }

    fn one(&mut self, m: &str, a: &[Arg], o: Option<Obj>) -> Value {
        match o {
            None => Value::Null,
            Some(o) => {
                let r = self.rec(m, a, None, None);
                json!(self.intern(o, r))
            }
        }
    }

    fn many(&mut self, m: &str, a: &[Arg], v: Vec<Obj>) -> R<Value> {
        let mut out = Vec::with_capacity(v.len());
        for (i, o) in v.into_iter().enumerate() {
            let key = match o {
                Obj::S(s) => Some(s.name().to_string()),
                _ => None,
            };
            let r = self.rec(m, a, Some(i), key);
            out.push(json!(self.intern(o, r)));
        }
        Ok(Value::Array(out))
    }

    /// One facade call: `m` with JSON arguments. Counted per method (see [`Engine::stats_json`]).
    pub fn call_json(&mut self, m: &str, args: &Value) -> R<Value> {
        let started = std::time::Instant::now();
        let a: Vec<Arg> = match args {
            Value::Array(v) => v.iter().map(parse_arg).collect::<R<_>>()?,
            Value::Null => vec![],
            _ => return Err(Signal::new("arg:list")),
        };
        let answer = self.call(m, &a);
        let key = match (m, &answer) {
            ("@prop", _) => match a.get(1) {
                Some(Arg::V(Value::String(name))) => format!("@prop:{name}"),
                _ => m.to_string(),
            },
            ("@info", Ok(v)) => match v.get("k").and_then(Value::as_str) {
                Some(kind) => format!("@info:{kind}"),
                None => m.to_string(),
            },
            _ => m.to_string(),
        };
        let entry = self.stats.methods.entry(key).or_insert((0, 0));
        entry.0 += 1;
        entry.1 += started.elapsed().as_micros() as u64;
        answer
    }

    /// Adds the time the addon spent around one crossing (argument parsing and answer writing included).
    pub fn note_wrapper_us(&mut self, us: u64) {
        self.stats.wrapper_us += us;
    }

    /// The session's counters: calls per method with their microseconds inside the engine (busiest first),
    /// the crossings' total time on the addon side, the re-anchorings, and the programs built.
    pub fn stats_json(&self) -> Value {
        let mut rows: Vec<(&String, &(u64, u64))> = self.stats.methods.iter().collect();
        rows.sort_by(|x, y| y.1.1.cmp(&x.1.1).then_with(|| x.0.cmp(y.0)));
        let calls: u64 = rows.iter().map(|r| r.1.0).sum();
        let us: u64 = rows.iter().map(|r| r.1.1).sum();
        let mut lib_names: Vec<&str> = self
            .libs
            .keys()
            .map(|p| p.rsplit('/').next().unwrap_or(p))
            .collect();
        lib_names.sort_unstable();
        json!({
            "methods": rows.iter().map(|r| json!({ "m": r.0, "count": r.1.0, "us": r.1.1 })).collect::<Vec<_>>(),
            "calls": calls,
            "engine_us": us,
            "wrapper_us": self.stats.wrapper_us,
            "reanchors": self.stats.reanchors,
            "reanchor_hits": self.stats.reanchor_hits,
            "reanchor_failed": self.stats.reanchor_failed,
            "handles_new": self.stats.handles_new,
            "handles_reused": self.stats.handles_reused,
            "builds": self.builds,
            "recipes": self.recipes.len(),
            "lib_overlay": lib_names,
        })
    }

    fn call(&mut self, m: &str, a: &[Arg]) -> R<Value> {
        use Obj::*;
        Ok(match m {
            "getTypeAtLocation" => {
                let n = self.node(a, 0)?;
                let t = self.checker()?.get_type_at_location(n);
                self.one(m, a, Some(T(t)))
            }
            "getTypeOfSymbolAtLocation" => {
                let s = self.sym(a, 0)?;
                let n = self.node(a, 1)?;
                let t = self.checker()?.get_type_of_symbol_at_location(s, Some(n));
                self.one(m, a, t.map(T))
            }
            "getTypeOfSymbol" => {
                let s = self.sym(a, 0)?;
                let t = self.checker()?.get_type_of_symbol_exported(s);
                self.one(m, a, Some(T(t)))
            }
            "getDeclaredTypeOfSymbol" => {
                let s = self.sym(a, 0)?;
                let t = self.checker()?.get_declared_type_of_symbol_exported(s);
                self.one(m, a, Some(T(t)))
            }
            "getPropertiesOfType" => {
                let t = self.ty(a, 0)?;
                let props = self.checker()?.get_properties_of_type_exported(t);
                let v: Vec<Obj> = self
                    .stable_property_order(t, props)?
                    .into_iter()
                    .map(S)
                    .collect();
                self.many(m, a, v)?
            }
            "getAugmentedPropertiesOfType" => {
                let t = self.ty(a, 0)?;
                let v = self.augmented_properties(t)?.into_iter().map(S).collect();
                self.many(m, a, v)?
            }
            "getPropertyOfType" => {
                let t = self.ty(a, 0)?;
                let name = Self::string(a, 1)?;
                let s = self.checker()?.get_property_of_type_exported(t, &name);
                self.one(m, a, s.map(S))
            }
            "getSignaturesOfType" => {
                let t = self.ty(a, 0)?;
                let kind = if Self::num(a, 1)? == 1 {
                    SignatureKind::Construct
                } else {
                    SignatureKind::Call
                };
                let v = self
                    .checker()?
                    .get_signatures_of_type_exported(t, kind)
                    .iter()
                    .map(|s| G(*s))
                    .collect();
                self.many(m, a, v)?
            }
            "getTypeArguments" => {
                // TypeScript 6 answers any object; tsrs asserts a type reference (READY-tsrs-infer 2.1).
                let t = self.ty(a, 0)?;
                if t.flags().intersects(TypeFlags::Object)
                    && t.object_flags().intersects(ObjectFlags::Reference)
                {
                    let v = self
                        .checker()?
                        .get_type_arguments_exported(t)
                        .iter()
                        .map(|x| T(*x))
                        .collect();
                    self.many(m, a, v)?
                } else {
                    json!([])
                }
            }
            "getNonNullableType" => {
                let t = self.ty(a, 0)?;
                let r = self.checker()?.get_non_nullable_type(t);
                self.one(m, a, Some(T(r)))
            }
            "getResolvedSignature" => {
                let n = self.node(a, 0)?;
                let s = self.checker()?.get_resolved_signature_exported(n);
                self.one(m, a, Some(G(s)))
            }
            "getContextualType" => {
                let n = self.node(a, 0)?;
                let t = self
                    .checker()?
                    .get_contextual_type_exported(n, ContextFlags::None);
                self.one(m, a, t.map(T))
            }
            "getBaseConstraintOfType" => {
                let t = self.ty(a, 0)?;
                let r = self.checker()?.get_base_constraint_of_type_exported(t);
                self.one(m, a, r.map(T))
            }
            "getAwaitedType" => {
                let t = self.ty(a, 0)?;
                let r = self.checker()?.get_awaited_type_exported(t);
                self.one(m, a, r.map(T))
            }
            "getReturnTypeOfSignature" => {
                let s = self.sig(a, 0)?;
                let r = self.checker()?.get_return_type_of_signature_exported(s);
                self.one(m, a, Some(T(r)))
            }
            "getSymbolAtLocation" => {
                let n = self.node(a, 0)?;
                let s = self.checker()?.get_symbol_at_location_exported(n);
                self.one(m, a, s.map(S))
            }
            "getAliasedSymbol" => {
                let s = self.sym(a, 0)?;
                let r = self.checker()?.get_aliased_symbol(s);
                self.one(m, a, Some(S(r)))
            }
            "resolveName" => {
                let name = Self::string(a, 0)?;
                let loc = self.opt_node(a, 1)?;
                let meaning = SymbolFlags::from_bits_retain(Self::num(a, 2)? as u32);
                let exclude = matches!(a.get(3), Some(Arg::V(Value::Bool(true))));
                let s = self
                    .checker()?
                    .resolve_name_exported(&name, loc, meaning, exclude);
                self.one(m, a, s.map(S))
            }
            "getExportsOfModule" => {
                let s = self.sym(a, 0)?;
                let v = self
                    .checker()?
                    .get_exports_of_module_exported(s)
                    .into_iter()
                    .map(S)
                    .collect();
                self.many(m, a, v)?
            }
            "getIndexTypeOfType" => {
                let t = self.ty(a, 0)?;
                let number = Self::num(a, 1)? == 1;
                let c = self.checker()?;
                let key = if number { c.number_type } else { c.string_type };
                let r = c.get_index_type_of_type(t, key);
                self.one(m, a, r.map(T))
            }
            "getIndexInfosOfType" => {
                let t = self.ty(a, 0)?;
                let v = self
                    .checker()?
                    .get_index_infos_of_type_exported(t)
                    .iter()
                    .map(|x| I(*x))
                    .collect();
                self.many(m, a, v)?
            }
            "getSignatureFromDeclaration" => {
                let n = self.node(a, 0)?;
                let s = self.checker()?.get_signature_from_declaration_exported(n);
                self.one(m, a, Some(G(s)))
            }
            "getShorthandAssignmentValueSymbol" => {
                let n = self.opt_node(a, 0)?;
                let s = self.checker()?.get_shorthand_assignment_value_symbol(n);
                self.one(m, a, s.map(S))
            }
            "isTypeAssignableTo" => {
                let s = self.ty(a, 0)?;
                let t = self.ty(a, 1)?;
                json!(self.checker()?.is_type_assignable_to_exported(s, t))
            }
            "isArrayType" => {
                let t = self.ty(a, 0)?;
                json!(self.checker()?.is_array_type_exported(t))
            }
            "isTupleType" => {
                let t = self.ty(a, 0)?;
                json!(tsrs_checker::is_tuple_type_exported(t))
            }
            "getUnionType" => {
                let list = match a.first() {
                    Some(Arg::A(v)) => v.clone(),
                    _ => return Err(Signal::new("arg:list")),
                };
                let mut ts = vec![];
                for i in 0..list.len() {
                    ts.push(self.ty(&list, i)?);
                }
                // TypeScript 6's `UnionReduction` numbers: None 0, Literal 1 (its default), Subtype 2.
                let reduction = match a.get(1) {
                    None | Some(Arg::V(Value::Null)) => UnionReduction::Literal,
                    _ => match Self::num(a, 1)? {
                        0 => UnionReduction::None,
                        1 => UnionReduction::Literal,
                        2 => UnionReduction::Subtype,
                        _ => return Err(Signal::new("getUnionType:reduction")),
                    },
                };
                let r = self.checker()?.get_union_type_ex_exported(&ts, reduction);
                self.one(m, a, Some(T(r)))
            }
            "getFullyQualifiedName" => {
                let s = self.sym(a, 0)?;
                json!(self.checker()?.get_fully_qualified_name_exported(s))
            }
            "typeToString" => {
                let t = self.ty(a, 0)?;
                let encl = self.opt_node(a, 1)?;
                let flags = match a.get(2) {
                    Some(Arg::V(Value::Number(n))) => {
                        TypeFormatFlags::from_bits_retain(n.as_u64().unwrap_or(0) as u32)
                    }
                    _ => {
                        TypeFormatFlags::AllowUniqueESSymbolType
                            | TypeFormatFlags::UseAliasDefinedOutsideCurrentScope
                    }
                };
                let c = self.checker()?;
                c.no_host_module_specifiers = false;
                json!(c.type_to_string_ex_exported(t, encl, flags, None))
            }
            "typeToTypeNode" => self.type_to_type_node(a)?,
            "typeText" => {
                let t = self.ty(a, 0)?;
                let flags = TypeFormatFlags::from_bits_retain(Self::num(a, 1)? as u32);
                // Where the shadow's two folders stand in the print: the scan root, and the root of the disk.
                let folders = vec![
                    (self.cwd.clone(), Self::num(a, 2)? as usize),
                    (format!("{}v", self.cwd.trim_end_matches('w')), 0),
                ];
                let c = self.checker()?;
                c.no_host_module_specifiers = true;
                c.cut_prints_in_lists_only = true;
                c.counted_folders = folders;
                let text = c.type_to_string_ex_exported(t, None, flags, None);
                c.no_host_module_specifiers = false;
                c.cut_prints_in_lists_only = false;
                c.counted_folders = Vec::new();
                json!(text)
            }
            // A symbol's own entry in its `exports` table, by name (`export=`, `default`), aliases not followed.
            "@export" => {
                let s = self.sym(a, 0)?;
                let name = Self::string(a, 1)?;
                let found = s.exports().and_then(|table| table.lookup(&name));
                self.one(m, a, found.map(S))
            }
            // The symbol TypeScript 6's binder gave a declaration, for a symbol the engine was handed that did not
            // come from the facade (a node's own `symbol`).
            // Each bundled library file and the `lib` names that load it: tsrs files a name under a newer year
            // (`esnext.typedarrays` is `lib.es2026.typedarrays.d.ts`) where TypeScript 6 has a file per name.
            "@libAliases" => {
                let mut by_file: serde_json::Map<String, Value> = serde_json::Map::new();
                for name in tsrs_tsoptions::enummaps::LIBS.iter() {
                    if let Some(file) = tsrs_tsoptions::enummaps::get_lib_file_name(name) {
                        let names = by_file.entry(file).or_insert_with(|| json!([]));
                        if let Value::Array(v) = names {
                            v.push(json!(name));
                        }
                    }
                }
                Value::Object(by_file)
            }
            // The syntactic and semantic diagnostics of one file of this generation, as `[start, code]` pairs (start
            // in UTF-16 units of the shadow's text): the unwidened pass's before and after check (T5).
            "@diagnostics" => self.diagnostics(&Self::string(a, 0)?)?,
            "@declSymbol" => {
                let n = self.node(a, 0)?;
                self.one(m, a, n.symbol().map(S))
            }
            // ts-morph's `getDefinitionNodes` without TypeScript 6's language service (T6): the declarations
            // go-to-definition answers for an identifier, as locations; the facade picks ts-morph's node of each.
            "definitions" => {
                let n = self.node(a, 0)?;
                let decls = crate::definitions::definitions(self.checker()?, n).map_err(Signal)?;
                Value::Array(decls.into_iter().map(|d| self.loc(d)).collect())
            }
            // Go-to-implementation at a declaration's name, as the nodes the walk reached (`implementations.rs`).
            "implementations" => {
                let name = self.node(a, 0)?;
                let found = self.implementations(name)?;
                Value::Array(found.into_iter().map(|n| self.loc(n)).collect())
            }
            // Property reads the facade makes once per object.
            "@info" => self.info(a)?,
            "@prop" => self.prop(a)?,
            _ => return Err(Signal::new(format!("method:{m}"))),
        })
    }

    /// TypeScript 6's `getAugmentedPropertiesOfType` (a services helper tsrs does not have): the apparent
    /// type's properties, then `CallableFunction`'s or `NewableFunction`'s for a callable or constructable
    /// type, by first name, keeping only named value members.
    fn augmented_properties(&mut self, t: P<Type>) -> R<Vec<P<Symbol>>> {
        let strict = {
            let o = self
                .cfg
                .compiler_options()
                .ok_or_else(|| Signal::new("no_options"))?;
            o.get_strict_option_value(o.strict_bind_call_apply)
        };
        let c = self.checker()?;
        let t = c.get_apparent_type_exported(t);
        let mut props: Vec<P<Symbol>> = c.get_properties_of_type_exported(t).to_vec();
        let callable = !c
            .get_signatures_of_type_exported(t, SignatureKind::Call)
            .is_empty();
        let newable = !callable
            && !c
                .get_signatures_of_type_exported(t, SignatureKind::Construct)
                .is_empty();
        if callable || newable {
            let name = match (strict, callable) {
                (true, true) => "CallableFunction",
                (true, false) => "NewableFunction",
                (false, _) => "Function",
            };
            if let Some(g) = c.resolve_name_exported(name, None, SymbolFlags::Type, false) {
                let ft = c.get_declared_type_of_symbol_exported(g);
                let mut seen: HashSet<&'static str> = props.iter().map(|p| p.name()).collect();
                for p in c.get_properties_of_type_exported(ft).iter() {
                    if seen.insert(p.name()) {
                        props.push(*p);
                    }
                }
            }
        }
        let mut out = Vec::with_capacity(props.len());
        for p in props {
            if is_reserved_member_name(p.name()) {
                continue;
            }
            let value = p.flags().intersects(SymbolFlags::Value)
                || (p.flags().intersects(SymbolFlags::Alias)
                    && c.get_symbol_flags_exported(p)
                        .intersects(SymbolFlags::Value));
            if value {
                out.push(p);
            }
        }
        // TypeScript 6 reads the table through `getNamedMembers(table, undefined)`: with no container every member is
        // sorted by where it is declared, the own members of the type too.
        tsrs_core::goslices::sort_func(&mut out, |&x, &y| {
            c.compare_symbols_exported(Some(x), Some(y))
        });
        Ok(out)
    }

    /// The members of `t` in the order TypeScript 6 lists them with `stableTypeOrdering`, which every project here
    /// is built with (`getNamedMembers(members, type.symbol)`, typescript.js): for a class or interface, the members
    /// declared inside the type's own declarations come first, then every other (inherited) member, each group
    /// sorted by where it is declared (the file's place in the program, then the position). tsrs lays a class or
    /// interface out as the own members and then each base's layout as it stands, so a type built on a chain of
    /// bases lists them in the chain's order, not in declaration order (#5436). Any other object type is sorted
    /// whole, which tsrs already does; a union or an intersection is left as it is.
    ///
    /// "Inside" is TypeScript 6's own test, positions only: the member's `valueDeclaration` lies between the
    /// `pos` and `end` of one of the container's declarations, in whichever file.
    fn stable_property_order(&mut self, t: P<Type>, props: &[P<Symbol>]) -> R<Vec<P<Symbol>>> {
        let c = self.checker()?;
        let t = c.get_apparent_type_exported(t);
        if !t.flags().intersects(TypeFlags::Object) {
            return Ok(props.to_vec());
        }
        let container = t.symbol().filter(|s| {
            s.flags()
                .intersects(SymbolFlags::Class | SymbolFlags::Interface)
        });
        let spans: Vec<(Option<u32>, Option<u32>)> = container
            .map(|s| {
                s.declarations()
                    .iter()
                    .map(|d| (text_pos(d.pos()), text_pos(d.end())))
                    .collect()
            })
            .unwrap_or_default();
        let (mut inside, mut outside): (Vec<P<Symbol>>, Vec<P<Symbol>>) =
            props.iter().copied().partition(|p| {
                let Some(decl) = p.value_declaration() else {
                    return false;
                };
                let (Some(pos), Some(end)) = (text_pos(decl.pos()), text_pos(decl.end())) else {
                    return false;
                };
                spans.iter().any(|&(from, to)| {
                    matches!((from, to), (Some(from), Some(to)) if from <= pos && to >= end)
                })
            });
        for group in [&mut inside, &mut outside] {
            tsrs_core::goslices::sort_func(group, |&x, &y| {
                c.compare_symbols_exported(Some(x), Some(y))
            });
        }
        inside.extend(outside);
        Ok(inside)
    }

    /// `typeToTypeNode`: the print and, in print order, every identifier with the symbol the node builder
    /// wrote for it. The facade parses the print back into TypeScript 6 nodes and sets those symbols.
    fn type_to_type_node(&mut self, a: &[Arg]) -> R<Value> {
        let t = self.ty(a, 0)?;
        let encl = self.opt_node(a, 1)?;
        let nb = NodeBuilderFlags::from_bits_retain(Self::num(a, 2).unwrap_or(0) as u32);
        let mut tf = TypeFormatFlags::from_bits_retain(
            nb.bits() & TypeFormatFlags::NodeBuilderFlagsMask.bits(),
        );
        if nb.intersects(NodeBuilderFlags::NoTruncation) {
            tf |= TypeFormatFlags::NoTruncation;
        }
        // Argument 3 is TypeScript 6's tracker with no module-resolver host (print-type.ts): the builder then
        // writes a module as the file that declares it. Set at the start of every print that reads it, so a print
        // that panicked cannot leave it on.
        let no_host = matches!(a.get(3), Some(Arg::V(Value::Bool(true))));
        let c = self.checker()?;
        c.no_host_module_specifiers = no_host;
        let text = c.type_to_string_ex_exported(t, encl, tf, None);
        let map = P::new(RefCell::new(Default::default()));
        let node = c.type_to_type_node(t, encl, nb | NodeBuilderFlags::IgnoreErrors, Some(map));
        c.no_host_module_specifiers = false;
        let mut ids: Vec<(String, Option<P<Symbol>>)> = vec![];
        if let Some(node) = node {
            let map = map.borrow();
            let mut stack = vec![node];
            while let Some(n) = stack.pop() {
                if n.kind() == Kind::Identifier {
                    ids.push((n.text().to_string(), map.get(&n).copied()));
                }
                let mut kids = vec![];
                n.for_each_child(&mut |k: P<Node>| {
                    kids.push(k);
                    false
                });
                stack.extend(kids.into_iter().rev());
            }
        }
        let mut out = vec![];
        for (name, s) in ids {
            let h = s.map(|s| {
                let r = self.rec("@idsym", &[], None, None).map(|mut r| {
                    r.m = "@none".into();
                    r
                });
                self.intern(Obj::S(s), r)
            });
            out.push(json!([name, h]));
        }
        Ok(json!({ "text": text, "ids": out }))
    }

    /// Where a declaration is: `[shadow path, UTF-16 start, UTF-16 end, kind, name text, ordinal]`. The ordinal
    /// (among nodes of the same kind and name in the file) is for library files, whose text differs between
    /// TypeScript 6 and tsrs.
    fn loc(&mut self, n: P<Node>) -> Value {
        let Some(sf) = source_file_of(n) else {
            return Value::Null;
        };
        let pm = sf.get_position_map();
        let (Some(p), Some(e)) = (text_pos(n.pos()), text_pos(n.end())) else {
            return Value::Null;
        };
        let file = sf.file_name().to_string();
        let lib = file.starts_with(&tsrs_vfs::bundled::default_lib_path());
        // In a default library file: the nearest named declaration at or above the node (its name and ordinal),
        // and, when that is an ancestor, its kind and the node's index among its descendants of the node's kind.
        let (mut name, mut ordinal, mut anchor_kind, mut sub) = (None, None, None, None);
        if lib {
            let mut at = Some(n);
            while let Some(x) = at {
                if let Some(o) = self.lib_ordinal(sf, x) {
                    name = tsrs_ast::get_name_of_declaration(x).and_then(declaration_name);
                    ordinal = Some(o);
                    if x != n {
                        anchor_kind = Some(kind_name(x));
                        sub = descendants(x)
                            .into_iter()
                            .filter(|d| d.kind() == n.kind())
                            .position(|d| d == n);
                    }
                    break;
                }
                at = x.parent();
            }
        } else {
            name = tsrs_ast::get_name_of_declaration(n).and_then(declaration_name);
        }
        json!([
            file,
            pm.utf8_to_utf16(p),
            pm.utf8_to_utf16(e),
            kind_name(n),
            name,
            ordinal,
            anchor_kind,
            sub
        ])
    }

    fn lib_ordinal(&mut self, sf: P<SourceFile>, n: P<Node>) -> Option<u32> {
        self.lib_index(sf).ordinal.get(&n).copied()
    }

    fn lib_index(&mut self, sf: P<SourceFile>) -> &LibIndex {
        let key = sf.file_name().to_string();
        if !self.lib_ordinals.contains_key(&key) {
            let mut index = LibIndex::default();
            let mut stack = vec![sf.as_node()];
            while let Some(x) = stack.pop() {
                if let Some(nm) = tsrs_ast::get_name_of_declaration(x)
                    && x.symbol().is_some()
                    && let Some(text) = declaration_name(nm)
                {
                    let same = index
                        .by_name
                        .entry((kind_name(x).to_string(), text))
                        .or_default();
                    index.ordinal.insert(x, same.len() as u32);
                    same.push(x);
                }
                let mut kids = vec![];
                x.for_each_child(&mut |k: P<Node>| {
                    kids.push(k);
                    false
                });
                stack.extend(kids.into_iter().rev());
            }
            self.lib_ordinals.insert(key.clone(), index);
        }
        &self.lib_ordinals[&key]
    }

    fn lib_node(&mut self, node: &LibNode) -> R<P<Node>> {
        let LibNode {
            file,
            kind,
            name,
            ordinal,
            part,
        } = node;
        let lib = tsrs_vfs::bundled::default_lib_path();
        // TypeScript 6's file name for a `lib` name may be tsrs's file under another name (a newer year's).
        let file = file
            .strip_prefix("lib.")
            .and_then(|f| f.strip_suffix(".d.ts"))
            .and_then(tsrs_tsoptions::enummaps::get_lib_file_name)
            .unwrap_or_else(|| file.to_string());
        let sf = self
            .program()?
            .get_source_files()
            .iter()
            .copied()
            .find(|f| {
                f.file_name().starts_with(&lib) && f.file_name().ends_with(&format!("/{file}"))
            })
            .ok_or_else(|| Signal::new(format!("library_file_not_in_program:{file}")))?;
        let decl = self
            .lib_index(sf)
            .by_name
            .get(&(kind.clone(), name.clone()))
            .and_then(|v| v.get(*ordinal).copied())
            .ok_or_else(|| Signal::new(format!("library_node_not_found:{kind}:{name}")))?;
        match part {
            LibPart::Declaration => Ok(decl),
            LibPart::Name => tsrs_ast::get_name_of_declaration(decl)
                .ok_or_else(|| Signal::new("library_node_not_found:name")),
            LibPart::Inside(kind, at) => descendants(decl)
                .into_iter()
                .filter(|n| kind_name(*n) == *kind)
                .nth(*at)
                .ok_or_else(|| Signal::new(format!("library_node_not_found:{kind}"))),
        }
    }

    fn info(&mut self, a: &[Arg]) -> R<Value> {
        let h = match a.first() {
            Some(Arg::H(h)) => *h,
            _ => return Err(Signal::new("arg:handle")),
        };
        Ok(match self.obj(h)? {
            Obj::T(t) => {
                let flags = t.flags();
                let mut v = json!({ "k": "T", "flags": flags.bits(), "objectFlags": t.object_flags().bits(), "id": t.id().0 });
                if flags.intersects(TypeFlags::Intrinsic) {
                    v["intrinsicName"] = json!(t.as_intrinsic_type().intrinsic_name());
                }
                if flags.intersects(TypeFlags::Literal)
                    && !flags.intersects(TypeFlags::BooleanLiteral)
                {
                    v["value"] = match t.as_literal_type().value() {
                        Some(tsrs_checker::LiteralValue::String(s)) => json!(s),
                        Some(tsrs_checker::LiteralValue::Number(n)) => json!(n.0),
                        Some(tsrs_checker::LiteralValue::BigInt(b)) => {
                            json!({ "negative": b.negative, "base10Value": b.base10_value.to_string() })
                        }
                        Some(tsrs_checker::LiteralValue::Boolean(b)) => json!(b),
                        None => Value::Null,
                    };
                }
                if flags.intersects(TypeFlags::TypeParameter) {
                    v["isThisType"] = json!(t.as_type_parameter().is_this_type());
                }
                v
            }
            Obj::S(s) => {
                let decls: Vec<Value> = s
                    .declarations()
                    .to_vec()
                    .into_iter()
                    .map(|d| self.loc(d))
                    .collect();
                let vd = s
                    .value_declaration()
                    .map(|d| self.loc(d))
                    .unwrap_or(Value::Null);
                json!({ "k": "S", "name": ts6_name(s.name()), "escapedName": ts6_escaped_name(s.name()), "flags": s.flags().bits(), "declarations": decls, "valueDeclaration": vd })
            }
            Obj::G(g) => {
                let d = g.declaration().map(|d| self.loc(d)).unwrap_or(Value::Null);
                json!({ "k": "G", "declaration": d })
            }
            Obj::I(i) => {
                json!({ "k": "I", "isReadonly": i.is_readonly(), "declaration": i.declaration().map(|d| self.loc(d)).unwrap_or(Value::Null) })
            }
        })
    }

    /// An object-valued property of a handle's object: `[handle, name]`.
    fn prop(&mut self, a: &[Arg]) -> R<Value> {
        use Obj::*;
        let h = match a.first() {
            Some(Arg::H(h)) => *h,
            _ => return Err(Signal::new("arg:handle")),
        };
        let name = Self::string(a, 1)?;
        let o = self.obj(h)?;
        let m = "@prop";
        Ok(match (o, name.as_str()) {
            (T(t), "symbol") => self.one(m, a, t.symbol().map(S)),
            (T(t), "aliasSymbol") => self.one(m, a, t.alias().and_then(|x| x.symbol()).map(S)),
            (T(t), "aliasTypeArguments") => match t.alias() {
                Some(al) if !al.type_arguments().is_empty() => {
                    let v = al.type_arguments().iter().map(|x| T(*x)).collect();
                    self.many(m, a, v)?
                }
                _ => Value::Null,
            },
            (T(t), "types") => {
                if t.flags().intersects(TypeFlags::UnionOrIntersection) {
                    let ms: Vec<P<Type>> = t.types().to_vec();
                    let mut out = vec![];
                    for (i, x) in ms.into_iter().enumerate() {
                        let key = {
                            let c = self.checker()?;
                            Some(c.type_to_string_ex_exported(
                                x,
                                None,
                                TypeFormatFlags::NoTruncation,
                                None,
                            ))
                        };
                        let r = self.rec(m, a, Some(i), key);
                        out.push(json!(self.intern(T(x), r)));
                    }
                    Value::Array(out)
                } else {
                    Value::Null
                }
            }
            (T(t), "target") => {
                let target = t.try_as_type_reference().and_then(|_| t.target());
                self.one(m, a, target.map(T))
            }
            (T(t), "typeParameters") => match t.try_as_interface_type() {
                Some(_) => {
                    let v = t
                        .as_interface_type()
                        .type_parameters()
                        .iter()
                        .map(|x| T(*x))
                        .collect();
                    self.many(m, a, v)?
                }
                None => Value::Null,
            },
            (T(t), "checkType") => {
                let checked = t
                    .flags()
                    .intersects(TypeFlags::Conditional)
                    .then(|| t.as_conditional_type().check_type())
                    .flatten();
                self.one(m, a, checked.map(T))
            }
            // The conditional type node the type was written as.
            (T(t), "root.node") => {
                let node = t
                    .flags()
                    .intersects(TypeFlags::Conditional)
                    .then(|| t.as_conditional_type().root().and_then(|r| r.node()))
                    .flatten();
                node.map(|n| self.loc(n)).unwrap_or(Value::Null)
            }
            (G(g), "typeParameters") => {
                let v = g.type_parameters().iter().map(|x| T(*x)).collect();
                self.many(m, a, v)?
            }
            (G(g), "parameters") => {
                let v = g.parameters().iter().map(|x| S(*x)).collect();
                self.many(m, a, v)?
            }
            (I(i), "keyType") => self.one(m, a, Some(T(i.key_type()))),
            (I(i), "type") => self.one(m, a, Some(T(i.value_type()))),
            _ => return Err(Signal::new(format!("prop:{name}"))),
        })
    }
}

/// Single-bit flag names and values, so the facade can translate TypeScript 6's numbers by name.
pub fn flag_table() -> Value {
    fn names<F: bitflags::Flags<Bits = u32>>() -> Value {
        let mut m = serde_json::Map::new();
        for f in F::FLAGS {
            let b = f.value().bits();
            if b.count_ones() == 1 {
                m.insert(f.name().to_string(), json!(b));
            }
        }
        Value::Object(m)
    }
    json!({
        "TypeFlags": names::<TypeFlags>(),
        "ObjectFlags": names::<ObjectFlags>(),
        "SymbolFlags": names::<SymbolFlags>(),
        "TypeFormatFlags": names::<TypeFormatFlags>(),
        "NodeBuilderFlags": names::<NodeBuilderFlags>(),
    })
}

impl Drop for Engine {
    fn drop(&mut self) {
        self.checker = None;
        self.objs.clear();
        self.types.clear();
        self.symbols.clear();
        self.sigs.clear();
        self.infos.clear();
        if let Some(old) = self.program.take() {
            // SAFETY: the checker and every handle into `old` were dropped above.
            unsafe { tsrs_compiler::free_unshared_program(old) };
        }
        self.regions = None;
        self.build_region = None;
    }
}

#[cfg(test)]
mod tests {
    use super::{Engine, declarations, references};
    use std::collections::HashMap;

    /// A shadow folder `w/` with one file.
    fn shadow() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        let w = dir.path().canonicalize().unwrap().join("w");
        std::fs::create_dir_all(&w).unwrap();
        let a = w.join("a.ts").to_str().unwrap().to_string();
        let config = serde_json::json!({
            "compilerOptions": { "strict": true, "target": "esnext", "module": "esnext", "moduleResolution": "bundler", "lib": ["esnext"], "types": [], "noEmit": true },
            "files": [a],
            "include": [],
        });
        std::fs::write(w.join("tsconfig.json"), config.to_string()).unwrap();
        std::fs::write(&a, "export const x = 1;\n").unwrap();
        dir
    }

    // #5448: the checker's region is a scratch region, and the node builder moves the checker's allocations one
    // level out of it (tsrs_checker `CheckerSlot::with`). That target must be a region the next build frees: the
    // thread's arena is never freed, and a held process grew by every typeToTypeNode.
    #[test]
    fn what_the_checker_moves_out_of_its_region_goes_to_one_the_next_build_frees() {
        let dir = shadow();
        let e = Engine::open(dir.path().to_str().unwrap(), HashMap::new()).unwrap();
        let _out = tsrs_core::arena::escape_scratch_one_level();
        let target = tsrs_core::arena::current_region().expect("a region, not the thread's arena");
        assert!(target.ptr_eq(e.build_region.as_ref().unwrap()));
    }

    // The same after go-to-implementation, which gives the checker up and takes it back.
    #[test]
    fn the_checker_taken_back_after_implementations_still_moves_out_to_the_build_region() {
        let dir = shadow();
        let mut e = Engine::open(dir.path().to_str().unwrap(), HashMap::new()).unwrap();
        let a = dir.path().canonicalize().unwrap().join("w/a.ts");
        let name = serde_json::json!([{ "n": [a, 12, 14, "Identifier"] }]);
        e.call_json("implementations", &name).unwrap();
        let _out = tsrs_core::arena::escape_scratch_one_level();
        let target = tsrs_core::arena::current_region().expect("a region, not the thread's arena");
        assert!(target.ptr_eq(e.build_region.as_ref().unwrap()));
    }

    #[test]
    fn declarations_ignore_comments_and_spacing_but_not_strings() {
        let a = "/** docs */\ninterface A {\n  // note\n  x: \"//kept\" | 'b';\n}\n";
        let b = "interface A { /* other docs */ x:\"//kept\"|'b'; }";
        assert_eq!(declarations(a), declarations(b));
        // A union member is a declaration: the text that differs by one is a different file.
        assert_ne!(
            declarations(a),
            declarations("interface A { x: \"//kept\" | 'b' | 'c'; }")
        );
        // A quote inside a string does not end it early.
        assert_eq!(declarations(r#"type T = "a\"//b";"#), r#"typeT="a\"//b";"#);
    }

    #[test]
    fn references_are_the_triple_slash_reference_lines_only() {
        let text = "/// <reference lib=\"es2015\" />\n  /// <reference lib=\"dom\" />\n// not one\ninterface A {}\n";
        assert_eq!(
            references(text),
            [
                "/// <reference lib=\"es2015\" />",
                "/// <reference lib=\"dom\" />"
            ]
        );
    }
}
