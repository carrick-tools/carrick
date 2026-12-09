//! Resolve collected call sites to the functions they actually call.
//!
//! The scanner used to build its call graph by substring-searching each
//! function's raw body text for every function name in the repo (#581). A name
//! that occurred in a string literal, a template interpolation or a comment
//! became a call edge, and a bare name matched a same-named function in an
//! unrelated file because nothing consulted the file's imports. Callee lists —
//! the input to every reverse-caller and blast-radius answer — were therefore
//! full of edges the code does not contain.
//!
//! This module replaces that with structural resolution. [`CalleeRef`]s come
//! from the AST (see `visitor::CalleeCollector`), so text can never produce
//! one, and each is resolved against the importing file's own scope:
//!
//! - `foo(...)` — a definition in the SAME file wins; otherwise the file's
//!   import bindings are followed to the defining module (through barrels, via
//!   [`BindingResolver`]) and matched against that module's definitions.
//!   Nothing else. A name that resolves to neither is a global, a builtin or a
//!   package function, and produces no edge.
//! - `this.foo(...)` — the enclosing class's `Class.foo` key, in the same
//!   file. A same-named method on another class cannot match.
//! - `obj.foo(...)` where the file states no class for `obj` at all, only
//!   where its value came FROM — a local whose initialiser traces back to an
//!   imported binding whose specifier is a workspace package
//!   ([`crate::receiver_origin`], carrick#781). The class is then the one the
//!   package's published surface declares that member on, accepted only when
//!   exactly ONE class in the surface declares it. This is the one receiver
//!   form that is an inference rather than a statement the file makes, so it
//!   is tried last and drops on any conflict.
//! - `this.field.foo(...)` — the receiver is a field of the enclosing class,
//!   and the class body declares which class the field is
//!   ([`crate::receiver_type::class_field_types`], carrick#782). The field's
//!   class identifier is then resolved exactly as one named directly at the
//!   call site is. An unannotated field declares nothing and produces no edge.
//! - `obj.foo(...)` — `obj` as a class in the same file (`Class.staticFn()`),
//!   an imported class, a namespace import (`import * as ns`), a named
//!   import of a namespace RE-export (`export * as ns from "./m"` in the
//!   module it comes from, carrick#679), or a receiver the file DECLARES the
//!   class of — `client: ApiClient`, `const client = new ApiClient()`
//!   ([`crate::receiver_type`], carrick#776). Anything else produces no edge.
//!
//! An import is followed through a relative specifier and through a WORKSPACE
//! PACKAGE one (`@scope/core/v3`), because in a monorepo the class a package
//! publishes is the one its siblings actually call and a relative-only walk
//! cannot reach it (carrick#776). The package's own manifest says which file
//! the specifier names ([`crate::workspace_resolver`]); an external
//! dependency has no source in this repo and still produces no edge. A target
//! outside the service being scanned is read on demand, since only this
//! service's files are in the per-file index — and the edge it produces
//! carries the sibling's file, which is exactly what the cross-service join
//! needs to invert it.
//!
//! A call site's OWNER is the innermost function that contains it, and where
//! no function does — `const logger = createLogger("x")` at module scope — the
//! file itself ([`crate::visitor::MODULE_SCOPE_KEY`], carrick#965). Without
//! that owner the call was recorded nowhere, so a function called only from
//! module scope read as having no callers at all, which is the shape loggers,
//! clients and database handles are usually used in. The file's row is
//! qualified with its path by [`merge_definitions`] and kept only where it
//! resolved at least one edge.
//!
//! Resolution is keyed on **(file, definition key)** throughout, taken from the
//! per-file extractor output rather than from the merged function map, so a
//! correct call edge never depends on which file happened to be walked last.
//!
//! The same per-file output is what [`merge_definitions`] merges into the one
//! map the rest of the scan reads. That merge is collision-aware (#582): two
//! files defining the same key each keep a row, instead of the second silently
//! overwriting the first.

use crate::agents::file_orchestrator::FileOrchestrator;
use crate::import_bindings::{BindingResolver, DEFAULT_EXPORT, Lookup, ResolvedBinding};
use crate::parser::parse_file;
use crate::receiver_type::{
    FactoryCall, FactoryTables, ReceiverTypes, StatedReturn, factory_tables, module_scope_types,
};
use crate::visitor::{
    CalleeRef, CalleeShape, FunctionCallRef, FunctionDefinition, FunctionDefinitionExtractor,
    ImportSymbolExtractor, ImportedSymbol, SymbolKind,
};
use crate::workspace_resolver::{Resolution, WorkspaceIndex};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use swc_common::{
    SourceMap,
    errors::{ColorConfig, Handler},
    sync::Lrc,
};
use swc_ecma_ast::Module;
use swc_ecma_visit::VisitWith;
use tracing::debug;

/// The import table CALL RESOLUTION reads for one file: the ESM declarations
/// `esm` already holds, plus the module-scope `require` bindings that state
/// the same thing (carrick#1348). Also returns how many `require` calls in
/// the file name a computed specifier, for the caller to count.
///
/// The ESM facts are passed in rather than widened in place, and they are
/// merged LAST so a name declared both ways keeps its ESM meaning. The
/// analyzer's import-table section is built from exactly those facts and from
/// nothing this adds: a require binding reaching it would move the prompt
/// bytes of every CommonJS file, and every cached answer for one would stop
/// replaying, for no gain. The framework-detect sample reads requires on its
/// own ([`crate::framework_detector::ImportSample`], carrick#1727).
pub fn call_resolution_imports(
    module: &Module,
    esm: HashMap<String, ImportedSymbol>,
) -> (HashMap<String, ImportedSymbol>, usize) {
    let required = crate::commonjs::require_bindings(module);
    let mut imports = required.bindings;
    imports.extend(esm);
    (imports, required.computed_specifiers)
}

/// Everything one source file contributes to call resolution.
///
/// Built per file during discovery, before the per-file definition maps are
/// merged, so same-named definitions in different files are still distinct.
#[derive(Debug, Default)]
pub struct FileCallIndex {
    /// The file as walked (NOT canonicalized): what `FunctionDefinition`s are
    /// stamped with and what call edges must report, so path relativization at
    /// the cloud boundary still strips the repo root.
    pub path: PathBuf,
    /// Definition key (`foo`, `Class.method`, `Class.static.method`) → the
    /// line it is defined on.
    pub definitions: HashMap<String, u32>,
    /// Definition key → the call sites inside its body.
    pub callees: HashMap<String, Vec<CalleeRef>>,
    /// Local binding → the import that introduced it. ESM declarations and
    /// the `require` forms that say the same thing (carrick#1348), which is
    /// the one table call resolution reads; the ESM facts the analyzer prompt
    /// and framework detection are built from stay separate.
    pub imports: HashMap<String, ImportedSymbol>,
    /// `require(expr)` calls in this file whose specifier is not a literal:
    /// they name no module, so the edges they would carry are a counted limit
    /// rather than a silence ([`UnresolvedImports::computed_requires`]).
    pub computed_requires: usize,
    /// Class name → the classes that class declares its own FIELDS to be, for
    /// a `this.field.foo()` receiver (carrick#782). Keyed by class, not by
    /// definition: a field belongs to the class and every method sees it.
    pub field_types: HashMap<String, ReceiverTypes>,
    /// Module-scope binding → the class the file declares its value to be
    /// ([`module_scope_types`], carrick#1147): `export const tokens = new
    /// TokenService()`. What lets `tokens.issue()` in an importing file
    /// resolve to `TokenService.issue`.
    pub instances: ReceiverTypes,
    /// What each module-scope function states it returns, and the module-scope
    /// bindings a factory call initialises ([`factory_tables`], carrick#1146).
    pub factories: FactoryTables,
}

/// What resolution reads from a file OUTSIDE the scanned service, parsed on
/// first use: the same three tables [`FileCallIndex`] carries for a file
/// inside it, minus the call sites nothing here resolves.
struct ExternalModule {
    definitions: HashMap<String, u32>,
    imports: HashMap<String, ImportedSymbol>,
    instances: ReceiverTypes,
    factories: FactoryTables,
}

/// One class member a workspace package's surface publishes.
struct SurfaceMember {
    file: PathBuf,
    key: String,
    line: u32,
}

/// The class members one package's published surface declares (carrick#781),
/// indexed by member name, with the names more than one class declares held
/// separately: those are ambiguous and answer nothing.
#[derive(Default)]
struct PackageSurface {
    members: HashMap<String, SurfaceMember>,
    conflicting: HashSet<String>,
}

/// The class and member a definition key names, for the keys that are class
/// members. `Class.static.member` and a bare `foo` both answer `None`.
fn class_member(key: &str) -> Option<(&str, &str)> {
    let (class, member) = key.split_once('.')?;
    if class.is_empty() || member.is_empty() || member.contains('.') {
        return None;
    }
    Some((class, member))
}

/// How many functions a factory may hand its result through before one states
/// the class: `getClient()` returning `createClient()` returning `new C()` is
/// three functions, two hops (carrick#1146).
const FACTORY_CHAIN_DEPTH: usize = 2;

/// One module's resolution tables, wherever the module sits: in the scanned
/// service's index, or outside it and parsed on first use.
#[derive(Clone)]
enum ModuleRef<'a> {
    Indexed(&'a FileCallIndex),
    External(PathBuf),
}

impl ModuleRef<'_> {
    /// The path an import written in this module resolves from.
    fn importer(&self) -> PathBuf {
        match self {
            Self::Indexed(index) => index.path.clone(),
            Self::External(file) => file.clone(),
        }
    }
}

/// Where a resolved call lands.
///
/// Owns its path rather than borrowing the per-file index: a target may sit in
/// a workspace sibling that is not in the index at all and was parsed on
/// demand to answer this one call.
struct Target {
    file: PathBuf,
    key: String,
    line: u32,
}

/// The merged definition map, plus the table that translates a
/// (definition key, defining file) pair into the key the map actually holds.
pub struct MergedDefinitions {
    pub definitions: HashMap<String, FunctionDefinition>,
    pub keys: RekeyIndex,
}

/// Merged-map keys for the definition keys that more than one file defines.
///
/// Empty on almost every scan: an entry appears only when two files define the
/// same `foo` or `Class.member`.
#[derive(Debug, Default)]
pub struct RekeyIndex {
    by_key: HashMap<String, HashMap<PathBuf, String>>,
}

impl RekeyIndex {
    /// The key the merged map holds for `key` as defined in `file`. Returns
    /// `key` unchanged when nothing collided with it, which is the case for
    /// every definition on a repo with no same-named functions.
    pub fn merged_key<'a>(&'a self, key: &'a str, file: &Path) -> &'a str {
        self.by_key
            .get(key)
            .and_then(|by_file| by_file.get(file))
            .map(String::as_str)
            .unwrap_or(key)
    }
}

/// The separator between a colliding definition key and the file that
/// disambiguates it. `@` cannot occur in a definition key (identifiers and the
/// `.` that joins a class to its member), so `<key>@<path>` is injective and a
/// plain key can never be mistaken for a re-keyed one.
const FILE_QUALIFIER: char = '@';

/// Merge the per-file definition maps into the single map the rest of the scan
/// reads, giving every same-named definition its own row.
///
/// The map used to be a plain `extend` per file, keyed by definition key alone
/// (`foo`, `Class.member`). Two files defining `foo` — or two `MFAController`
/// classes in a controller-per-resource layout — collapsed onto one row, last
/// writer wins, and the loser's methods vanished from the index along with
/// their call edges (#582).
///
/// A key claimed by more than one file is re-keyed PER FILE as
/// `<key>@<repo-relative path>`, the incumbent included, so neither row wins by
/// walk order. A key claimed by one file — nearly every key, on nearly every
/// repo — is stored byte-identically to before, so the intent cache, the
/// embedding sidecar and the cloud rows keyed by it do not churn.
///
/// `FunctionDefinition::name` deliberately keeps the PLAIN key even when the
/// row is re-keyed. That field is what the index displays, filters and embeds,
/// and `get_callers` matches a qualified name only when it matches whole — so
/// a path-bearing name would make the row unfindable by the name it has in the
/// source. Two rows sharing a name are told apart there by `file_path`, which
/// those tools already compare. The same holds for `FunctionCallRef`: a callee
/// ref is a `(name, file_path)` locator, never a merged-map key. Use
/// [`RekeyIndex::merged_key`] to go from a locator to a key.
pub fn merge_definitions(
    per_file: Vec<(PathBuf, HashMap<String, FunctionDefinition>)>,
    repo_root: &str,
) -> MergedDefinitions {
    // Sorted so the merged map, and the log line below, never depend on the
    // order files came off the walker.
    let mut per_file = per_file;
    per_file.sort_by(|a, b| a.0.cmp(&b.0));

    let mut owners: HashMap<&str, Vec<&Path>> = HashMap::new();
    for (path, definitions) in &per_file {
        for key in definitions.keys() {
            owners.entry(key.as_str()).or_default().push(path.as_path());
        }
    }

    let mut colliding: HashMap<String, Vec<PathBuf>> = owners
        .into_iter()
        .filter(|(_, files)| files.len() > 1)
        .map(|(key, files)| {
            (
                key.to_string(),
                files.into_iter().map(Path::to_path_buf).collect(),
            )
        })
        .collect();

    let mut keys = RekeyIndex::default();
    let mut definitions: HashMap<String, FunctionDefinition> = HashMap::new();
    for (path, file_definitions) in per_file {
        let relative = crate::engine::repo_relative(&path.to_string_lossy(), repo_root);
        for (key, definition) in file_definitions {
            // The module-scope owner IS a file (carrick#965), so its key
            // carries one whether or not a second file also has one: an
            // unqualified `<module>` would be one key making a different
            // statement in every file it appears in, and a reader of a caller
            // row could not tell which file it named.
            if colliding.contains_key(&key) || key == crate::visitor::MODULE_SCOPE_KEY {
                let merged = format!("{key}{FILE_QUALIFIER}{relative}");
                keys.by_key
                    .entry(key)
                    .or_default()
                    .insert(path.clone(), merged.clone());
                definitions.insert(merged, definition);
            } else {
                definitions.insert(key, definition);
            }
        }
    }

    if !colliding.is_empty() {
        let mut collided: Vec<(String, Vec<PathBuf>)> = colliding.drain().collect();
        collided.sort_by(|a, b| a.0.cmp(&b.0));
        let mut rekeyed = 0usize;
        for (key, files) in &collided {
            rekeyed += files.len();
            debug!(
                "Definition key '{}' is defined in {} files: {}",
                key,
                files.len(),
                files
                    .iter()
                    .map(|f| f.to_string_lossy().into_owned())
                    .collect::<Vec<_>>()
                    .join(", ")
            );
        }
        debug!(
            "re-keyed {} colliding definitions across {} definition keys",
            rekeyed,
            collided.len()
        );
    }

    MergedDefinitions { definitions, keys }
}

/// Resolve every collected call site and write the results onto
/// `FunctionDefinition::calls`.
///
/// `per_file` is keyed by CANONICAL path: import specifiers resolve to
/// canonical paths, and a repo reached through a symlinked directory would
/// otherwise miss every cross-file lookup silently.
///
/// `keys` comes from [`merge_definitions`]: a caller whose definition key
/// collided with another file's is stored under a re-keyed row, and looking it
/// up under its plain key would find nothing and silently drop its edges.
///
/// `workspace` is the repo's manifest index. `per_file` holds only the service
/// being scanned, so a call into a sibling workspace package would otherwise
/// resolve to nothing however plainly the source names it (carrick#776); the
/// index says which file the package specifier means, and the target is parsed
/// on demand.
///
/// Returns the imports the pass could not follow (carrick#1104), for the
/// caller to report: an edge that was not recorded because its specifier
/// resolved to nothing must be counted, not silently absent.
///
/// `bindings_wanted` names, per file (keyed like `per_file`), the import
/// bindings a later pass reads the VALUE of rather than calls a function
/// through, and the modules the file loads other than through an import
/// binding (carrick#1568). Each is resolved by the same resolver the edges
/// used, after them, and answered in [`CallResolution::bindings`].
pub fn resolve_call_edges(
    function_definitions: &mut HashMap<String, FunctionDefinition>,
    per_file: &HashMap<PathBuf, FileCallIndex>,
    keys: &RekeyIndex,
    workspace: &WorkspaceIndex,
    repo_root: &Path,
    bindings_wanted: &HashMap<PathBuf, BindingsWanted>,
) -> CallResolution {
    let mut resolver = CallResolver::new(per_file, workspace, repo_root);
    let mut sites = CallSiteTargets::default();

    // Sorted so a resolution cache built while walking one file cannot make a
    // later file's result depend on HashMap iteration order.
    let mut files: Vec<&PathBuf> = per_file.keys().collect();
    files.sort();

    for canonical in files {
        let index = &per_file[canonical];
        resolver.unresolved.computed_requires += index.computed_requires;
        let mut callers: Vec<&String> = index.callees.keys().collect();
        callers.sort();

        for caller_key in callers {
            // The row this file's definition was merged under — its plain key,
            // or the re-keyed one when another file defines the same key. The
            // file check is the invariant that makes the translation right, not
            // a filter: a row reached this way is always this file's.
            let caller_row = keys.merged_key(caller_key, &index.path);
            match function_definitions.get(caller_row) {
                Some(def) if def.file_path == index.path => {}
                _ => continue,
            }

            let mut edges: Vec<FunctionCallRef> = Vec::new();
            for callee in &index.callees[caller_key] {
                let Some(target) = resolver.resolve(index, callee) else {
                    continue;
                };
                // Every resolved site, recursion included: a request summary
                // is composed per call site, and a function calling itself is
                // one the composition has to see to widen it.
                sites.record(&index.path, callee.span, &target);
                // Direct recursion is not a dependency: it would make the
                // function its own topological predecessor.
                if target.file == index.path && target.key == *caller_key {
                    continue;
                }
                edges.push(FunctionCallRef {
                    name: target.key,
                    file_path: target.file.to_string_lossy().to_string(),
                    line_number: target.line,
                    call_site_line: callee.line,
                    call_count: 1,
                    possible_through: None,
                });
            }

            dedupe_edges(&mut edges);

            // The file-level owner exists only where it holds an edge
            // (carrick#965). Module-scope calls into an external package or
            // into a global resolve to nothing, and a row carrying an empty
            // list says nothing a reader can use — it would just be one more
            // row in every blob.
            if caller_key == crate::visitor::MODULE_SCOPE_KEY && edges.is_empty() {
                function_definitions.remove(caller_row);
                continue;
            }

            if let Some(def) = function_definitions.get_mut(caller_row) {
                def.calls = edges;
            }
        }
    }

    debug!(
        "call_graph: package-surface origins resolved {} receiver(s), dropped {} on a member more than one class in the surface declares (carrick#781)",
        resolver.origin_resolved, resolver.origin_conflicts
    );

    // The unresolved-import report counts imports a CALL needed; a binding
    // read only for its value adds nothing to it.
    let unresolved = std::mem::take(&mut resolver.unresolved);
    let mut bindings = ImportedBindings::default();
    let mut wanted: Vec<&PathBuf> = bindings_wanted.keys().collect();
    wanted.sort();
    for canonical in wanted {
        let Some(index) = per_file.get(canonical) else {
            continue;
        };
        let wanted = &bindings_wanted[canonical];
        for local in &wanted.locals {
            if let Some(symbol) = index.imports.get(local) {
                bindings
                    .sources
                    .entry(index.path.clone())
                    .or_default()
                    .insert(local.clone(), symbol.source.clone());
            }
            if index.imports.get(local).is_some_and(|symbol| {
                resolver
                    .workspace
                    .names_only_a_package(&index.path, &symbol.source)
            }) {
                bindings
                    .packages
                    .entry(index.path.clone())
                    .or_default()
                    .insert(local.clone());
            }
            if let Some(binding) = resolver.imported_binding(index, local) {
                bindings
                    .by_file
                    .entry(index.path.clone())
                    .or_default()
                    .insert(local.clone(), binding);
            }
        }
        for specifier in &wanted.loads {
            if let Some(module) = resolver.loaded_module(index, specifier) {
                bindings
                    .loads
                    .entry(index.path.clone())
                    .or_default()
                    .insert(specifier.clone(), module);
            }
        }
        for specifier in &wanted.specifiers {
            if resolver.names_nothing_found(&index.path, specifier) {
                bindings
                    .unresolved
                    .entry(index.path.clone())
                    .or_default()
                    .insert(specifier.clone());
            }
        }
    }

    CallResolution {
        unresolved,
        sites,
        bindings,
    }
}

/// The edges the compiler's `call` rows state where resolution by name
/// stated none: every call site the resolver left without a target. A
/// member-shaped call (`obj.m()`, `this.m()`, `this.f.m()`, `make().m()`,
/// `a.b.m()`) whatever declares the receiver's type: a `const` a call
/// initialised, a destructured or union-typed binding, a property chain
/// (carrick#2615, carrick#813). A bare call (`foo()`) whose binding only the
/// compiler can follow, such as a require of a path that names no file, cast
/// to `typeof import(...)` of the module that holds the function
/// (carrick#3446). The row's declaration names the function the compiler
/// resolved, joined to the definition that opens at its file and line
/// ([`crate::request_summary`]'s `RowCalls`).
///
/// `row_target` is what the rows say the call spanning `lo..hi` in a file
/// reaches; it is only consulted where [`CallSiteTargets`] holds nothing for
/// the site, so every edge resolution stated is unchanged. A target the
/// merged definitions do not hold (a file outside the service) adds nothing,
/// and neither does a call at module scope whose row the resolver dropped for
/// want of an edge. Returns how many edges were added (and how many of them
/// at bare calls), and the member calls that took none: where the rows name
/// no target, `row_unfollowed` says why the call is left unfollowed, if it is
/// ([`crate::unfollowed_calls`]). A bare call is never one of them; that list
/// is member calls only. A call the rows do name a target for, whose edge the
/// filters above drop (a recursive call, a definition outside the service),
/// is not one of them either.
pub fn add_row_edges(
    function_definitions: &mut HashMap<String, FunctionDefinition>,
    per_file: &HashMap<PathBuf, FileCallIndex>,
    keys: &RekeyIndex,
    sites: &CallSiteTargets,
    row_target: impl Fn(&Path, u32, u32) -> Option<(PathBuf, String)>,
    row_unfollowed: impl Fn(&Path, u32, u32) -> Option<crate::request_summary::Unfollowed>,
) -> RowEdges {
    let mut added = 0;
    let mut added_bare = 0;
    let mut unfollowed: Vec<crate::unfollowed_calls::UnfollowedMemberCall> = Vec::new();
    let mut files: Vec<&PathBuf> = per_file.keys().collect();
    files.sort();
    for canonical in files {
        let index = &per_file[canonical];
        let mut callers: Vec<&String> = index.callees.keys().collect();
        callers.sort();
        for caller_key in callers {
            let mut edges: Vec<FunctionCallRef> = Vec::new();
            let mut bare_edges = 0;
            for callee in &index.callees[caller_key] {
                // Every call the resolver left without a target asks the
                // compiler, bare or member-shaped.
                if callee.span.is_dummy()
                    || sites
                        .target_at(&index.path, callee.span.lo.0, callee.span.hi.0)
                        .is_some()
                {
                    continue;
                }
                let bare = matches!(callee.shape, CalleeShape::Bare);
                let Some((file, key)) = row_target(&index.path, callee.span.lo.0, callee.span.hi.0)
                else {
                    if bare {
                        continue;
                    }
                    if let Some(why) =
                        row_unfollowed(&index.path, callee.span.lo.0, callee.span.hi.0)
                    {
                        unfollowed.push(crate::unfollowed_calls::UnfollowedMemberCall {
                            file: index.path.to_string_lossy().to_string(),
                            line: callee.line,
                            caller: caller_key.clone(),
                            member: callee.name.clone(),
                            receiver: callee.receiver_text.clone(),
                            reason: why.reason,
                            declared_at: why
                                .declared_at
                                .map(|(file, line)| format!("{}:{line}", file.to_string_lossy())),
                        });
                    }
                    continue;
                };
                let Some(edge) = edge_to(
                    function_definitions,
                    keys,
                    (index, caller_key.as_str(), callee),
                    &file,
                    key,
                ) else {
                    continue;
                };
                edges.push(edge);
                if bare {
                    bare_edges += 1;
                }
            }
            if edges.is_empty() {
                continue;
            }
            let Some(def) = caller_row(function_definitions, keys, index, caller_key)
                .and_then(|row| function_definitions.get_mut(&row))
            else {
                continue;
            };
            added += edges.len();
            added_bare += bare_edges;
            def.calls.append(&mut edges);
            dedupe_edges(&mut def.calls);
        }
    }
    RowEdges {
        added,
        added_bare,
        unfollowed,
    }
}

/// What [`add_row_edges`] produced.
#[derive(Debug, Default)]
pub struct RowEdges {
    /// Edges written into the definitions.
    pub added: usize,
    /// Of those, the edges at bare calls (`foo()`) (carrick#3446).
    pub added_bare: usize,
    /// Member calls that took no edge and say why, paths as walked.
    pub unfollowed: Vec<crate::unfollowed_calls::UnfollowedMemberCall>,
}

/// The edge the call `callee`, written in `caller_key` of `index`, takes to
/// the function `key` of `file`: none to the caller itself (recursion), and
/// none to a function the merged definitions do not hold in that file (one
/// outside the service).
fn edge_to(
    function_definitions: &HashMap<String, FunctionDefinition>,
    keys: &RekeyIndex,
    (index, caller_key, callee): (&FileCallIndex, &str, &CalleeRef),
    file: &Path,
    key: String,
) -> Option<FunctionCallRef> {
    if file == index.path && key == caller_key {
        return None;
    }
    let definition = function_definitions
        .get(keys.merged_key(&key, file))
        .filter(|definition| definition.file_path == file)?;
    Some(FunctionCallRef {
        name: key,
        file_path: file.to_string_lossy().to_string(),
        line_number: definition.line_number,
        call_site_line: callee.line,
        call_count: 1,
        possible_through: None,
    })
}

/// The merged key of the definition `caller_key` of `index`, where the
/// merged definitions hold it in that file.
fn caller_row(
    function_definitions: &HashMap<String, FunctionDefinition>,
    keys: &RekeyIndex,
    index: &FileCallIndex,
    caller_key: &str,
) -> Option<String> {
    let row = keys.merged_key(caller_key, &index.path);
    function_definitions
        .get(row)
        .filter(|def| def.file_path == index.path)
        .map(|_| row.to_string())
}

/// What a scan keeps of discovery to write the edges its walk entered
/// ([`plan_edges`]) once the intents are in: the per-file call sites and the
/// merged keys, as [`add_row_edges`] read them.
#[derive(Debug, Default)]
pub struct CallIndex {
    pub per_file: HashMap<PathBuf, FileCallIndex>,
    pub keys: RekeyIndex,
}

/// The edges discovery's walk entered where neither resolution by name nor
/// the rows state one ([`plan_edges`]), not yet written.
#[derive(Debug, Default)]
pub struct PlannedEdges {
    /// Each edge, by the merged key of the caller it is written into.
    pub edges: Vec<(String, FunctionCallRef)>,
    /// The member calls that took one, as their unfollowed row would name
    /// them: (file as walked, line, caller key, member).
    pub took: HashSet<(String, u32, String, String)>,
    /// Calls that took at least one edge.
    pub calls: usize,
    /// Edges by how the walk entered the function.
    pub by_kind: BTreeMap<&'static str, usize>,
    /// Functions entered that no definition holds (a constructor, a function
    /// no definition opens at, one outside the service): no edge.
    pub dropped: usize,
    /// Calls whose callee may hold more functions than the walk follows:
    /// no edge.
    pub over_cap: usize,
    /// Edges to a function a value callee may hold that the walk did not
    /// prove it is ([`crate::request_summary::discovery::Entered::value_proven`]):
    /// written as possible callers ([`FunctionCallRef::possible_through`]).
    pub possible: usize,
}

impl PlannedEdges {
    /// The edges with each callee's file as `relative` writes it: the payload
    /// they are written into is repo-relative by then.
    pub fn relativized(mut self, relative: impl Fn(&str) -> String) -> Self {
        for (_, edge) in &mut self.edges {
            edge.file_path = relative(&edge.file_path);
        }
        self
    }

    /// Write the edges into `function_definitions`, each only where its
    /// caller holds no edge to that callee already: every edge written
    /// before is kept as it was, its first call line included. Returns how
    /// many were written.
    pub fn write(&self, function_definitions: &mut HashMap<String, FunctionDefinition>) -> usize {
        let mut written = 0;
        let mut touched: BTreeSet<&str> = BTreeSet::new();
        // The edges each caller held before: a callee one of them names
        // takes nothing more.
        let callers: BTreeSet<&str> = self
            .edges
            .iter()
            .map(|(caller, _)| caller.as_str())
            .collect();
        let held: HashSet<(&str, String, String)> = callers
            .into_iter()
            .filter_map(|caller| Some((caller, function_definitions.get(caller)?)))
            .flat_map(|(caller, def)| {
                def.calls
                    .iter()
                    .map(move |kept| (caller, kept.file_path.clone(), kept.name.clone()))
            })
            .collect();
        for (caller, edge) in &self.edges {
            if held.contains(&(caller.as_str(), edge.file_path.clone(), edge.name.clone())) {
                continue;
            }
            let Some(def) = function_definitions.get_mut(caller) else {
                continue;
            };
            def.calls.push(edge.clone());
            touched.insert(caller);
            written += 1;
        }
        for caller in touched {
            if let Some(def) = function_definitions.get_mut(caller) {
                dedupe_edges(&mut def.calls);
            }
        }
        written
    }
}

/// A file's definition keys by the line each opens on; `None` where two do.
type OpeningLines<'a> = HashMap<u32, Option<&'a String>>;

/// The edges each call takes to the functions of the repository
/// discovery's walk entered from it (`entered`, [`crate::request_summary`]'s
/// `Discovery::entered`), where neither resolution by name (`sites`) nor
/// the compiler's rows (`stated`) give the call a target: one edge per
/// definition entered, so an interface member two classes implement takes
/// both. A call through a value (a parameter, a local, a key) takes a proven
/// edge only where the walk proved the value is the one function it entered
/// ([`crate::request_summary::discovery::Entered::value_proven`],
/// carrick-cloud#4322); a value that may hold two functions, or one function
/// and something the walk could not read, takes a possible edge to each
/// function it entered ([`FunctionCallRef::possible_through`]). A call whose
/// callee may hold more than `cap` functions takes none
/// (`docs/reference/module-resolution.md`, "Proven and possible callers"). A
/// function written as a value takes the edge of the definition that opens
/// at its line, when exactly one does. The same filters as
/// [`add_row_edges`]: no edge to the caller itself, none to a function
/// outside the service.
pub fn plan_edges(
    function_definitions: &HashMap<String, FunctionDefinition>,
    index: &CallIndex,
    sites: &CallSiteTargets,
    stated: impl Fn(&Path, u32, u32) -> bool,
    entered: &[crate::request_summary::discovery::Entered],
    cap: usize,
) -> PlannedEdges {
    use crate::request_summary::discovery::{EnteredFunction, EnteredKind};
    let mut planned = PlannedEdges::default();
    if entered.is_empty() {
        return planned;
    }
    let at: HashMap<(&Path, u32, u32), &crate::request_summary::discovery::Entered> = entered
        .iter()
        .map(|call| ((call.file.as_path(), call.lo, call.hi), call))
        .collect();
    // Each file's definitions by the line they open on; a line two open on
    // names neither.
    let mut opening: HashMap<&Path, OpeningLines<'_>> = HashMap::new();
    for file in index.per_file.values() {
        let lines = opening.entry(file.path.as_path()).or_default();
        for (key, line) in &file.definitions {
            lines
                .entry(*line)
                .and_modify(|held| *held = None)
                .or_insert(Some(key));
        }
    }
    let mut files: Vec<&PathBuf> = index.per_file.keys().collect();
    files.sort();
    for canonical in files {
        let file_index = &index.per_file[canonical];
        let mut callers: Vec<&String> = file_index.callees.keys().collect();
        callers.sort();
        for caller_key in callers {
            let Some(caller) =
                caller_row(function_definitions, &index.keys, file_index, caller_key)
            else {
                continue;
            };
            for callee in &file_index.callees[caller_key] {
                let (lo, hi) = (callee.span.lo.0, callee.span.hi.0);
                if callee.span.is_dummy()
                    || sites.target_at(&file_index.path, lo, hi).is_some()
                    || stated(&file_index.path, lo, hi)
                {
                    continue;
                }
                let Some(call) = at.get(&(file_index.path.as_path(), lo, hi)) else {
                    continue;
                };
                let functions: BTreeSet<(&PathBuf, &EnteredFunction)> = call
                    .targets
                    .iter()
                    .map(|target| (&target.file, &target.function))
                    .collect();
                if functions.len() > cap {
                    planned.over_cap += 1;
                    continue;
                }
                let mut took = 0;
                let mut seen: BTreeSet<(String, String)> = BTreeSet::new();
                // A value the walk did not prove is the function it entered
                // takes a possible edge, named by the callee as written.
                let possible = (!call.value_proven).then(|| {
                    if callee.receiver_text.is_empty() {
                        callee.name.clone()
                    } else {
                        format!("{}.{}", callee.receiver_text, callee.name)
                    }
                });
                for target in &call.targets {
                    let key = match &target.function {
                        EnteredFunction::Keyed(key) => Some(key.clone()),
                        EnteredFunction::Written { line } => opening
                            .get(target.file.as_path())
                            .and_then(|lines| lines.get(line).copied().flatten())
                            .cloned(),
                    };
                    let edge = key.and_then(|key| {
                        edge_to(
                            function_definitions,
                            &index.keys,
                            (file_index, caller_key.as_str(), callee),
                            &target.file,
                            key,
                        )
                    });
                    let Some(mut edge) = edge else {
                        planned.dropped += 1;
                        continue;
                    };
                    if target.kind == EnteredKind::Value && possible.is_some() {
                        edge.possible_through = possible.clone();
                        planned.possible += 1;
                    }
                    // One function reached two ways (a value and the
                    // implementation it is) is one edge.
                    if !seen.insert((edge.file_path.clone(), edge.name.clone())) {
                        continue;
                    }
                    let kind = match target.kind {
                        EnteredKind::Named => "named",
                        EnteredKind::Constructor => "constructor",
                        EnteredKind::Implementation => "implementation",
                        EnteredKind::Value => "value",
                        EnteredKind::Handed => "handed",
                    };
                    *planned.by_kind.entry(kind).or_default() += 1;
                    planned.edges.push((caller.clone(), edge));
                    took += 1;
                }
                if took > 0 {
                    planned.calls += 1;
                    planned.took.insert((
                        file_index.path.to_string_lossy().to_string(),
                        callee.line,
                        caller_key.clone(),
                        callee.name.clone(),
                    ));
                }
            }
        }
    }
    planned
}

/// What [`resolve_call_edges`] produces besides the edges it writes into the
/// definitions: the imports it could not follow, where each call site it DID
/// follow lands, and what each wanted import binding names.
#[derive(Debug, Default)]
pub struct CallResolution {
    pub unresolved: UnresolvedImports,
    pub sites: CallSiteTargets,
    pub bindings: ImportedBindings,
}

/// What one import binding names in the service being scanned, for a pass
/// that reads the value a module's binding HOLDS rather than a function it
/// defines (carrick#1568): `import { api } from "./lib/api"` where `lib/api.ts`
/// writes `export const api = http.create(...)`.
///
/// Resolved by the same walk call edges take (barrels, aliases, workspace
/// packages), so the two can never disagree about which module an import
/// means. Only a declaring module inside the service is named: a sibling's
/// other importers are not in the scan, so nothing could say what they do to
/// the value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ImportedBinding {
    /// One module-scope binding: the file that declares it (as walked) and
    /// the name it is declared under there, `"default"` for an anonymous
    /// default export.
    Binding { file: PathBuf, name: String },
    /// A whole module: `import * as lib`, or a name bound to `export * as lib
    /// from`. Every binding it publishes, as a [`PublishedBinding`].
    Module(Vec<PublishedBinding>),
    /// The walk stopped at one of the resolver's caps before it could say
    /// what the import names. It may be anything in the service.
    Unfollowable,
    /// The specifier names a module nothing the scan reads can find: an
    /// alias no config it reads maps, a mapping whose target is missing, an
    /// undeclared package. Not a runtime builtin, and not a package the
    /// manifests declare. It may be a module of the service under a name the
    /// scan does not know.
    Unresolved,
}

/// One binding a module publishes, under the name it publishes it as.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PublishedBinding {
    pub published: String,
    pub file: PathBuf,
    pub name: String,
}

/// What one file asks [`resolve_call_edges`] to resolve for it.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct BindingsWanted {
    /// Import bindings, by local name.
    pub locals: BTreeSet<String>,
    /// Specifiers of modules the file loads other than through an import
    /// binding.
    pub loads: BTreeSet<String>,
    /// Every specifier the file names in a position that loads a module at
    /// run time: those that name a module nothing here can find are
    /// answered in [`ImportedBindings::unresolved_in`].
    pub specifiers: BTreeSet<String>,
}

/// The answers to [`resolve_call_edges`]'s `bindings_wanted`, keyed by the
/// importing file as walked (like [`FileCallIndex::path`]) and the local name
/// or the specifier.
#[derive(Debug, Default)]
pub struct ImportedBindings {
    by_file: HashMap<PathBuf, HashMap<String, ImportedBinding>>,
    loads: HashMap<PathBuf, HashMap<String, ImportedBinding>>,
    unresolved: BTreeMap<PathBuf, BTreeSet<String>>,
    /// The locals each file imports from a specifier that names only a
    /// package ([`WorkspaceIndex::names_only_a_package`]).
    packages: HashMap<PathBuf, BTreeSet<String>>,
    /// The specifier each wanted local was imported from, kept so a debug
    /// line can name the import that holds an object open.
    sources: HashMap<PathBuf, BTreeMap<String, String>>,
}

impl ImportedBindings {
    /// Whether `local`, imported by `importer`, comes from a specifier that
    /// names only a package: it cannot reach a module of the repo.
    pub fn names_only_a_package(&self, importer: &Path, local: &str) -> bool {
        self.packages
            .get(importer)
            .is_some_and(|locals| locals.contains(local))
    }

    /// The specifier `local` was imported from in `importer`, for logs only.
    pub fn source_of(&self, importer: &Path, local: &str) -> Option<&str> {
        self.sources.get(importer)?.get(local).map(String::as_str)
    }

    /// What `local`, imported by `importer`, names, when resolution reached a
    /// module of the service.
    pub fn get(&self, importer: &Path, local: &str) -> Option<&ImportedBinding> {
        self.by_file.get(importer)?.get(local)
    }

    /// The file and name `local`, imported by `importer`, is declared under,
    /// when it is one module-scope binding (as walked, like [`Self::get`]).
    pub fn declaration(&self, importer: &Path, local: &str) -> Option<(&Path, &str)> {
        match self.get(importer, local)? {
            ImportedBinding::Binding { file, name } => Some((file.as_path(), name.as_str())),
            _ => None,
        }
    }

    /// What the module `importer` loads by `specifier` publishes, when it
    /// resolved.
    pub fn load(&self, importer: &Path, specifier: &str) -> Option<&ImportedBinding> {
        self.loads.get(importer)?.get(specifier)
    }

    /// Every file that loads a module by a specifier that names nothing the
    /// scan can find ([`WorkspaceIndex::names_an_unknown_module`]), with those
    /// specifiers.
    pub fn unresolved_in(&self) -> &BTreeMap<PathBuf, BTreeSet<String>> {
        &self.unresolved
    }
}

/// The definition each resolved call site reaches, keyed by the file the site
/// is written in (as walked, like [`FileCallIndex::path`]) and the site's
/// span start in the discovery source map.
///
/// The edge list on a [`FunctionDefinition`] says WHICH functions a function
/// calls; it cannot say which call reaches which, because it is deduplicated
/// and carries a line, not a span. A request summary is instantiated per call
/// site with that site's own arguments (carrick#1555), so it needs the site.
#[derive(Debug, Default)]
pub struct CallSiteTargets {
    /// Span start -> the site's span end and the definition it reaches.
    by_file: HashMap<PathBuf, HashMap<u32, ReachedAt>>,
}

/// A resolved call site's span end, the definition (file as walked,
/// definition key) it reaches, and the line that definition opens on.
type ReachedAt = (u32, (PathBuf, String), u32);

impl CallSiteTargets {
    fn record(&mut self, file: &Path, span: swc_common::Span, target: &Target) {
        if span.is_dummy() {
            return;
        }
        self.by_file.entry(file.to_path_buf()).or_default().insert(
            span.lo.0,
            (
                span.hi.0,
                (target.file.clone(), target.key.clone()),
                target.line,
            ),
        );
    }

    /// Every call site of `file` that resolution followed: its span start and
    /// end in the discovery source map, and the file and opening line of the
    /// definition it reaches. The file and line are how a definition is named
    /// across services, where a definition key is one service's own
    /// (carrick#1146).
    pub fn sites_in(&self, file: &Path) -> impl Iterator<Item = (u32, u32, &Path, u32)> {
        self.by_file.get(file).into_iter().flat_map(|sites| {
            sites
                .iter()
                .map(|(lo, (hi, (target, _), line))| (*lo, *hi, target.as_path(), *line))
        })
    }

    /// The definition (file as walked, definition key) the call whose span
    /// starts at `span_lo` in `file` reaches, if resolution followed it.
    ///
    /// A call made on what another call returns (`make().send()`) starts
    /// where that call does, so this names the inner call's definition for
    /// both; [`Self::target_at`] tells them apart. The request summaries
    /// still read this one (carrick#1695).
    pub fn target(&self, file: &Path, span_lo: u32) -> Option<&(PathBuf, String)> {
        self.by_file
            .get(file)?
            .get(&span_lo)
            .map(|(_, target, _)| target)
    }

    /// Every resolved call site: the file it is written in, its span start
    /// and end in the discovery source map, and the definition (file as
    /// walked, definition key) it reaches. Inverted, it names each
    /// definition's in-repo callers (carrick#2386).
    pub fn every_site(&self) -> impl Iterator<Item = (&Path, u32, u32, &(PathBuf, String))> {
        self.by_file.iter().flat_map(|(file, sites)| {
            sites
                .iter()
                .map(move |(lo, (hi, target, _))| (file.as_path(), *lo, *hi, target))
        })
    }

    /// The definition the call spanning exactly `span_lo..span_hi` reaches
    /// (carrick#1562): never the call before it in a chain.
    pub fn target_at(&self, file: &Path, span_lo: u32, span_hi: u32) -> Option<&(PathBuf, String)> {
        self.by_file
            .get(file)?
            .get(&span_lo)
            .filter(|(hi, _, _)| *hi == span_hi)
            .map(|(_, target, _)| target)
    }
}

/// Imports a call depended on whose specifier resolved to no file and no
/// declared package, grouped by specifier (carrick#1104). Counted per imported
/// binding, since that is the unit an edge is resolved from.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct UnresolvedImports {
    /// Specifiers that cannot name a package (`@/x`, `~/x`, `#x`, `$lib/x`),
    /// so something aliased them and no config the scan reads says to what:
    /// a bundler or build-tool alias set in code, or config the resolver does
    /// not follow. Each is a caller `get_callers` cannot see.
    pub aliases: std::collections::BTreeMap<String, usize>,
    /// Package-shaped specifiers no manifest declares AND no config maps:
    /// runtime builtins written without `node:`, undeclared dependencies, and
    /// a `baseUrl`-style alias set only in bundler code. Counted, not listed:
    /// the common members are builtins, which are not a loss.
    ///
    /// A specifier the repo's own config maps to a missing path is NOT here —
    /// it is in [`UnresolvedImports::missing_mappings`], because it is a
    /// different fact and the only one of the two a user can act on
    /// (carrick#1273).
    pub undeclared_packages: usize,
    /// Mappings the repo's config declares whose target is not on disk, keyed
    /// by the config key as written, with the number of imports that went
    /// through each.
    ///
    /// Deterministic and repeatable, so a logged limit rather than a
    /// `scan_health` loss, for the same reason [`UnresolvedImports::aliases`]
    /// is: a repo that has not run a code generator would otherwise be
    /// permanently red.
    pub missing_mappings: std::collections::BTreeMap<String, MissingMapping>,
    /// `require(expr)` calls whose specifier is computed (carrick#1348).
    /// Nothing in the source says which module they load, so they bind no
    /// name and their calls record no edge. Counted, like every other limit
    /// here, rather than guessed at.
    pub computed_requires: usize,
}

/// One config mapping that points at nothing, and what went through it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MissingMapping {
    /// The path the mapping names, repo-relative, with its `*` removed —
    /// `src/db/generated/client/`. The MAPPING's target, so it is the same
    /// for every import through the key and needs no example.
    pub target_root: String,
    /// The target is absent entirely — every import through this mapping
    /// fails, and a build step that was never run looks like this.
    pub directory_missing: bool,
    /// How many imports resolved to nothing through it.
    pub imports: usize,
}

impl UnresolvedImports {
    /// Count one import through a mapping whose target is not on disk. The
    /// specifier is not kept: every specifier under the mapping fails the same
    /// way, and the mapping is the line the user wrote.
    fn record_missing_mapping(&mut self, missing: crate::workspace_resolver::MissingAliasTarget) {
        // Both facts belong to the mapping rather than to the specifier, so
        // they are the same whichever import gets here first and the row is
        // only ever counted up.
        self.missing_mappings
            .entry(missing.declared_by)
            .or_insert_with(|| MissingMapping {
                target_root: missing.target_root,
                directory_missing: missing.directory_missing,
                imports: 0,
            })
            .imports += 1;
    }

    fn record(&mut self, specifier: &str) {
        match specifier_kind(specifier) {
            SpecifierKind::Scheme => {}
            SpecifierKind::Package => self.undeclared_packages += 1,
            SpecifierKind::Alias => *self.aliases.entry(specifier.to_string()).or_default() += 1,
        }
    }
}

enum SpecifierKind {
    /// `node:fs`, `npm:x`, `jsr:@std/x`, `https://…`: a runtime or registry
    /// specifier, resolved outside the repo by design.
    Scheme,
    /// A string a registry package could be named by.
    Package,
    /// A string no registry package can be named by.
    Alias,
}

/// Classify a non-relative specifier by the npm package-name grammar: a
/// lowercase-or-legacy name of URL-safe characters that does not start with
/// `.` or `_`, optionally under a non-empty `@scope/`. This is the registry's
/// own rule, not a list of alias spellings, so a new alias character needs no
/// change here.
fn specifier_kind(specifier: &str) -> SpecifierKind {
    let first = specifier.split('/').next().unwrap_or_default();
    if first.contains(':') {
        return SpecifierKind::Scheme;
    }
    let valid = |segment: &str| {
        !segment.is_empty()
            && !segment.starts_with('.')
            && !segment.starts_with('_')
            && segment
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '.' | '_'))
    };
    let package = match first.strip_prefix('@') {
        Some(scope) => valid(scope) && specifier.split('/').nth(1).is_some_and(valid),
        None => valid(first),
    };
    if package {
        SpecifierKind::Package
    } else {
        SpecifierKind::Alias
    }
}

/// One entry per called function, reporting its FIRST call site and how many
/// call sites it folds, in a stable order. A function called three times is one
/// edge with `call_count: 3`, not three edges: every reader of `calls` (the
/// dependency order, callee intent context, the function listings) wants the
/// callee once, and the count keeps what the fold would otherwise lose
/// (carrick#1159).
fn dedupe_edges(edges: &mut Vec<FunctionCallRef>) {
    edges.sort_by(|a, b| {
        (&a.file_path, &a.name, a.call_site_line).cmp(&(&b.file_path, &b.name, b.call_site_line))
    });
    let mut folded: Vec<FunctionCallRef> = Vec::with_capacity(edges.len());
    for edge in edges.drain(..) {
        match folded.last_mut() {
            Some(kept) if kept.file_path == edge.file_path && kept.name == edge.name => {
                kept.call_count += edge.call_count;
                // One proven call makes the caller a proven caller.
                if edge.possible_through.is_none() {
                    kept.possible_through = None;
                }
            }
            _ => folded.push(edge),
        }
    }
    folded.sort_by(|a, b| (&a.name, &a.file_path).cmp(&(&b.name, &b.file_path)));
    *edges = folded;
}

/// Resolves call sites against the per-file index, caching import lookups.
struct CallResolver<'a> {
    per_file: &'a HashMap<PathBuf, FileCallIndex>,
    workspace: &'a WorkspaceIndex,
    repo_root: PathBuf,
    bindings: BindingResolver,
    /// (importer, local binding) → the module that declares it. Every function
    /// in a file that calls the same import would otherwise re-walk the barrel
    /// chain; `None` is cached too, so an unresolvable specifier is paid for
    /// once.
    resolved_imports: HashMap<(PathBuf, String), Option<ResolvedBinding>>,
    /// Definition tables for files OUTSIDE the scanned service, parsed the
    /// first time an edge reaches one. `None` for a file that does not parse,
    /// so a broken sibling costs one parse rather than one per call site.
    external: HashMap<PathBuf, Option<ExternalModule>>,
    /// Quiet diagnostics for those parses: a sibling that fails to parse is a
    /// resolution miss, not something to shout about mid-scan.
    source_map: Lrc<SourceMap>,
    handler: Handler,
    /// Package specifier → the class members its published surface declares
    /// (carrick#781). Built once per specifier; an external one indexes to an
    /// empty surface and is paid for once.
    surfaces: HashMap<String, PackageSurface>,
    /// Module → the specifiers it re-exports, shared across surface walks.
    reexport_cache: HashMap<PathBuf, Vec<String>>,
    /// How many receivers the origin join answered, and how many it declined
    /// because more than one class in the surface declares the member. Both
    /// are reported at the end of the pass: the second is the known limit
    /// carrick#781 records, not a silence.
    origin_resolved: usize,
    origin_conflicts: usize,
    /// Imports a call needed that resolved to nothing (carrick#1104).
    unresolved: UnresolvedImports,
    /// (importer directory, specifier) -> whether it names a module nothing
    /// the scan can find ([`CallResolver::names_nothing_found`]).
    unresolved_specifiers: HashMap<(PathBuf, String), bool>,
}

impl<'a> CallResolver<'a> {
    fn new(
        per_file: &'a HashMap<PathBuf, FileCallIndex>,
        workspace: &'a WorkspaceIndex,
        repo_root: &Path,
    ) -> Self {
        let source_map: Lrc<SourceMap> = Default::default();
        let handler =
            Handler::with_tty_emitter(ColorConfig::Never, false, false, Some(source_map.clone()));
        Self {
            per_file,
            workspace,
            repo_root: repo_root.to_path_buf(),
            // Every re-export hop resolves through the same index as the
            // import that entered it, so a barrel reached through `@/` that
            // itself re-exports through `@/` is followed (carrick#1104).
            // Reading CommonJS export assignments too, because the binding
            // side reads `require` (carrick#1348): resolving one without the
            // other answers nothing for a module that uses both.
            bindings: BindingResolver::with_workspace(workspace.clone()).reading_commonjs(),
            resolved_imports: HashMap::new(),
            external: HashMap::new(),
            source_map,
            handler,
            surfaces: HashMap::new(),
            reexport_cache: HashMap::new(),
            origin_resolved: 0,
            origin_conflicts: 0,
            unresolved: UnresolvedImports::default(),
            unresolved_specifiers: HashMap::new(),
        }
    }

    /// The first key that names a definition in `file`, whether the file is in
    /// the scanned service or a workspace sibling read on demand.
    fn lookup_in_file(
        &mut self,
        file: &Path,
        keys: impl IntoIterator<Item = String>,
    ) -> Option<Target> {
        if let Some(index) = self.per_file.get(file) {
            let path = index.path.clone();
            return keys
                .into_iter()
                .find_map(|key| index.definitions.get(&key).map(|line| (key, *line)))
                .map(|(key, line)| Target {
                    file: path,
                    key,
                    line,
                });
        }
        let definitions = self.external_definitions(file)?;
        keys.into_iter()
            .find_map(|key| definitions.get(&key).map(|line| (key, *line)))
            .map(|(key, line)| Target {
                file: file.to_path_buf(),
                key,
                line,
            })
    }

    /// The definition table for a file OUTSIDE the scanned service, parsed on
    /// first use. `None` for a file that does not parse.
    fn external_definitions(&mut self, file: &Path) -> Option<&HashMap<String, u32>> {
        self.external_module(file).map(|module| &module.definitions)
    }

    /// Everything resolution reads from a file OUTSIDE the scanned service,
    /// parsed on first use. `None` for a file that does not parse.
    fn external_module(&mut self, file: &Path) -> Option<&ExternalModule> {
        if !self.external.contains_key(file) {
            let parsed = parse_file(file, &self.source_map, &self.handler).map(|module| {
                let mut extractor =
                    FunctionDefinitionExtractor::new(file.to_path_buf(), self.source_map.clone());
                module.visit_with(&mut extractor);
                extractor.finalize_exports();
                let mut imports = ImportSymbolExtractor::new();
                module.visit_with(&mut imports);
                ExternalModule {
                    definitions: extractor
                        .function_definitions
                        .iter()
                        .map(|(key, def)| (key.clone(), def.line_number))
                        .collect(),
                    imports: call_resolution_imports(&module, imports.imported_symbols).0,
                    instances: module_scope_types(&module),
                    factories: factory_tables(&module),
                }
            });
            self.external.insert(file.to_path_buf(), parsed);
        }
        self.external.get(file)?.as_ref()
    }

    /// The class `file` declares its module-scope binding `binding` to be,
    /// and the import that class name is bound by in that file, if any
    /// (carrick#1147).
    fn module_instance(
        &mut self,
        file: &Path,
        binding: &str,
    ) -> Option<(String, Option<ImportedSymbol>)> {
        let (instances, imports) = match self.per_file.get(file) {
            Some(index) => (&index.instances, &index.imports),
            None => {
                let module = self.external_module(file)?;
                (&module.instances, &module.imports)
            }
        };
        let class = instances.get(binding)?.clone();
        let import = imports.get(&class).cloned();
        Some((class, import))
    }

    /// One file's definition table, wherever the file sits, plus the path an
    /// edge into it must report — the walked path for a file in the scanned
    /// service, so relativization at the cloud boundary still works.
    fn file_definitions(&mut self, file: &Path) -> Option<(PathBuf, HashMap<String, u32>)> {
        if let Some(index) = self.per_file.get(file) {
            return Some((index.path.clone(), index.definitions.clone()));
        }
        let definitions = self.external_definitions(file)?.clone();
        Some((file.to_path_buf(), definitions))
    }

    fn resolve(&mut self, index: &'a FileCallIndex, callee: &CalleeRef) -> Option<Target> {
        match &callee.shape {
            CalleeShape::Bare => self.resolve_bare(index, &callee.name),
            // `this.x()` is the enclosing class's own member, so it can only
            // be defined in this file. A same-named method on another class
            // has a different key and never matches.
            CalleeShape::ThisMember(class) => {
                let key = format!("{class}.{}", callee.name);
                same_file(index, key)
            }
            // `this.field.x()`: the class body says what the field is, and
            // that class identifier resolves like any other (carrick#782).
            CalleeShape::ThisFieldMember { class, field } => {
                let declared = index.field_types.get(class)?.get(field)?.clone();
                self.resolve_class_member(index, &declared, &callee.name)
            }
            CalleeShape::Member(_) => self.resolve_member(index, callee),
            // What the inner call returns is the compiler's to say.
            CalleeShape::CallResult => None,
            // A member chain needs the value of its inner member, which the
            // file does not state; only the compiler's row can.
            CalleeShape::Chain => None,
        }
    }

    /// `foo(...)`: a same-file definition, else the module the file imports
    /// `foo` from, else nothing.
    fn resolve_bare(&mut self, index: &'a FileCallIndex, name: &str) -> Option<Target> {
        if let Some(target) = same_file(index, name.to_string()) {
            return Some(target);
        }

        let symbol = index.imports.get(name)?.clone();
        let binding = self.resolve_import(&index.path, &symbol)?;

        // The module may declare the export under a different local name
        // (`function impl() {}; export { impl as helper }`), so try the name
        // the defining module used first, then the published names.
        let candidates: Vec<String> = [
            binding.local_name.clone(),
            Some(symbol.imported_name.clone()),
            Some(name.to_string()),
        ]
        .into_iter()
        .flatten()
        .collect();
        self.lookup_in_file(&binding.file, candidates)
    }

    /// `obj.foo(...)`: `obj` as a class in this file, an imported class, a
    /// namespace import, or a receiver whose class the file declares.
    ///
    /// The three receiver forms are tried in the order the file states them
    /// most directly. A receiver the file says nothing about — a destructured
    /// binding, the result of an untyped call — still produces no edge rather
    /// than a guess.
    fn resolve_member(&mut self, index: &'a FileCallIndex, callee: &CalleeRef) -> Option<Target> {
        if let Some(member) = &callee.receiver.local_member {
            return same_file(index, member.clone());
        }
        // An import resolves through its module even when a nested class has
        // the same name. Local shadows carry neither an import nor its origin.
        if let Some(imported) = &callee.receiver.imported_name
            && let Some(target) = self.resolve_imported_member(index, imported, &callee.name)
        {
            return Some(target);
        }
        if callee.receiver.declared {
            return None;
        }
        if let Some(specifier) = callee.receiver.origin.as_deref()
            && let Some(target) = self.resolve_surface_member(specifier, &callee.name)
        {
            return Some(target);
        }
        let factory = callee.receiver.factory.as_ref()?;
        self.resolve_factory_member(&ModuleRef::Indexed(index), factory, &callee.name)
    }

    /// `client.foo(...)` where `const client = createClient()`: the member of
    /// the class the declaration of `createClient` states it returns
    /// (carrick#1146).
    ///
    /// Tried last, so every edge the forms above already state is unchanged.
    /// The class name is resolved in the module that WRITES it, the factory's
    /// own: a class that module declares, or the one its import names. So two
    /// classes of one name in two files are never confused, and a name that
    /// is an interface, a type alias or a type parameter reaches no member
    /// and states no edge.
    ///
    /// A factory whose call yields a promise states the class only where the
    /// binding awaits it.
    fn resolve_factory_member(
        &mut self,
        module: &ModuleRef<'a>,
        factory: &FactoryCall,
        member: &str,
    ) -> Option<Target> {
        let (module, class, promised) =
            self.factory_class(module, &factory.callee, FACTORY_CHAIN_DEPTH)?;
        if promised && !factory.awaited {
            return None;
        }
        self.resolve_named_class_member(&module, &class, member)
    }

    /// `member` of the class `class` names in `module`: one the module
    /// declares, or the one its import names.
    fn resolve_named_class_member(
        &mut self,
        module: &ModuleRef<'a>,
        class: &str,
        member: &str,
    ) -> Option<Target> {
        if let Some(target) = self.definition_in(module, member_keys(class, member)) {
            return Some(target);
        }
        let symbol = self.import_in(module, class)?;
        let binding = self.resolve_import(&module.importer(), &symbol)?;
        let declaring_class = binding
            .local_name
            .clone()
            .unwrap_or_else(|| symbol.imported_name.clone());
        self.lookup_in_file(&binding.file, member_keys(&declaring_class, member))
    }

    /// The class a call to `function`, as `module` names it, returns: the
    /// module that writes the class name, the name, and whether the caller
    /// receives a promise of it. `hops` is how many more functions the walk
    /// may pass through when one returns another's call.
    fn factory_class(
        &mut self,
        module: &ModuleRef<'a>,
        function: &str,
        hops: usize,
    ) -> Option<(ModuleRef<'a>, String, bool)> {
        let (module, stated) = match self.stated_return(module, function) {
            Some(stated) => (module.clone(), stated),
            // Not a function of this module: the one its import names.
            None => {
                let symbol = self.import_in(module, function)?;
                if matches!(symbol.kind, SymbolKind::Namespace) {
                    return None;
                }
                let binding = self.resolve_import(&module.importer(), &symbol)?;
                let declared = binding
                    .local_name
                    .clone()
                    .unwrap_or_else(|| symbol.imported_name.clone());
                let module = self.module_ref(binding.file);
                let stated = self.stated_return(&module, &declared)?;
                (module, stated)
            }
        };
        match stated {
            StatedReturn::Class { name, promised } => Some((module, name, promised)),
            StatedReturn::Call { callee, promised } => {
                let hops = hops.checked_sub(1)?;
                let (module, class, inner) = self.factory_class(&module, &callee, hops)?;
                Some((module, class, promised || inner))
            }
        }
    }

    fn module_ref(&self, file: PathBuf) -> ModuleRef<'a> {
        match self.per_file.get(&file) {
            Some(index) => ModuleRef::Indexed(index),
            None => ModuleRef::External(file),
        }
    }

    fn stated_return(&mut self, module: &ModuleRef<'a>, function: &str) -> Option<StatedReturn> {
        self.factories_in(module)?.returns.get(function).cloned()
    }

    fn factories_in<'m>(&'m mut self, module: &'m ModuleRef<'a>) -> Option<&'m FactoryTables> {
        match module {
            ModuleRef::Indexed(index) => Some(&index.factories),
            ModuleRef::External(file) => Some(&self.external_module(file)?.factories),
        }
    }

    fn import_in(&mut self, module: &ModuleRef<'a>, local: &str) -> Option<ImportedSymbol> {
        match module {
            ModuleRef::Indexed(index) => index.imports.get(local).cloned(),
            ModuleRef::External(file) => self.external_module(file)?.imports.get(local).cloned(),
        }
    }

    fn definition_in(
        &mut self,
        module: &ModuleRef<'a>,
        keys: impl IntoIterator<Item = String>,
    ) -> Option<Target> {
        match module {
            ModuleRef::Indexed(index) => keys.into_iter().find_map(|key| same_file(index, key)),
            ModuleRef::External(file) => self.lookup_in_file(file, keys),
        }
    }

    /// `obj.foo(...)` where `obj`'s value traces back to a workspace package:
    /// the member that package's published surface declares (carrick#781).
    ///
    /// Accepted only when exactly ONE class across the surface declares the
    /// member. `list`, `get` and `create` are what every client calls its
    /// methods, and the origin is a reason to believe the receiver belongs to
    /// the package rather than proof of which class it is — so a member two
    /// classes declare is dropped outright rather than guessed at. The same
    /// conflict rule `FileOrchestrator::resolve_package_surface_members` uses
    /// for the HTTP-candidate join.
    fn resolve_surface_member(&mut self, specifier: &str, name: &str) -> Option<Target> {
        self.build_surface(specifier);
        let (target, conflicted) = {
            let surface = self.surfaces.get(specifier)?;
            if surface.conflicting.contains(name) {
                (None, true)
            } else {
                let target = surface.members.get(name).map(|member| Target {
                    file: member.file.clone(),
                    key: member.key.clone(),
                    line: member.line,
                });
                (target, false)
            }
        };
        if conflicted {
            self.origin_conflicts += 1;
        }
        if target.is_some() {
            self.origin_resolved += 1;
        }
        target
    }

    /// Index one package specifier's published surface by member name. An
    /// external specifier reaches no modules and indexes to an empty surface,
    /// which is cached like any other so it costs one lookup.
    fn build_surface(&mut self, specifier: &str) {
        if self.surfaces.contains_key(specifier) {
            return;
        }
        let modules = FileOrchestrator::package_surface_modules(
            specifier,
            self.workspace,
            &self.repo_root,
            &mut self.reexport_cache,
            &self.source_map,
            &self.handler,
        );

        let mut members: HashMap<String, SurfaceMember> = HashMap::new();
        // Counted per (file, class): two files declaring one class NAME are two
        // different classes, and a member both declare is as ambiguous as a
        // member two differently-named classes declare.
        let mut declarers: HashMap<String, HashSet<(PathBuf, String)>> = HashMap::new();
        for module in modules {
            let Some((path, definitions)) = self.file_definitions(&module) else {
                continue;
            };
            let mut keys: Vec<(String, u32)> = definitions.into_iter().collect();
            keys.sort();
            for (key, line) in keys {
                let Some((class, member)) = class_member(&key) else {
                    continue;
                };
                declarers
                    .entry(member.to_string())
                    .or_default()
                    .insert((path.clone(), class.to_string()));
                members.entry(member.to_string()).or_insert(SurfaceMember {
                    file: path.clone(),
                    key: key.clone(),
                    line,
                });
            }
        }
        let conflicting = declarers
            .into_iter()
            .filter(|(_, declarers)| declarers.len() > 1)
            .map(|(member, _)| member)
            .collect();
        self.surfaces.insert(
            specifier.to_string(),
            PackageSurface {
                members,
                conflicting,
            },
        );
    }

    /// `class.foo(...)` where `class` is a binding that NAMES a class or a
    /// module: declared here, imported, or a namespace.
    fn resolve_class_member(
        &mut self,
        index: &'a FileCallIndex,
        class: &str,
        name: &str,
    ) -> Option<Target> {
        // `Class.staticFn()` on a class declared in this file.
        if let Some(target) = member_keys(class, name)
            .into_iter()
            .find_map(|key| same_file(index, key))
        {
            return Some(target);
        }

        self.resolve_imported_member(index, class, name)
    }

    fn resolve_imported_member(
        &mut self,
        index: &'a FileCallIndex,
        class: &str,
        name: &str,
    ) -> Option<Target> {
        let symbol = index.imports.get(class)?.clone();

        // `import { queues } from "./index.js"` where the entry writes
        // `export * as queues from "./queues.js"`: the name binds a MODULE one
        // hop away, so `queues.list()` is that module's own `list`. Tried
        // first because the value walk below answers `None` for such a name
        // and caches that answer (carrick#679).
        if let Some(target) = self.resolve_namespace_member(&index.path, &symbol, name) {
            return Some(target);
        }

        let binding = self.resolve_import(&index.path, &symbol)?;

        if matches!(symbol.kind, SymbolKind::Namespace) {
            // `import * as helpers` → `helpers.foo()` is the module's own
            // top-level `foo`.
            return self.lookup_in_file(&binding.file, [name.to_string()]);
        }

        // A binding with no local name is published under its export name. A
        // default import's `imported_name` is the importer's own local name,
        // so an anonymous `export default { … }` is named `default` here, the
        // key its members are indexed under (carrick#2396). A named export
        // with no local binding (`exports.table = { … }`) keeps its own name.
        let declaring_class = match (&binding.local_name, &symbol.kind) {
            (Some(local), _) => local.clone(),
            (None, SymbolKind::Default) => DEFAULT_EXPORT.to_string(),
            (None, _) => symbol.imported_name.clone(),
        };
        if let Some(target) =
            self.lookup_in_file(&binding.file, member_keys(&declaring_class, name))
        {
            return Some(target);
        }
        self.resolve_instance_member(&binding, name)
    }

    /// `tokens.issue(...)` where the imported `tokens` is a module-scope
    /// binding its module declares the class of — `export const tokens = new
    /// TokenService()`, `export const tokens: TokenService = …`, or an
    /// anonymous `export default new TokenService()` (carrick#1147).
    ///
    /// The declaring module is the scope the class name is written in, so the
    /// class resolves there exactly as it would at a call site in that file:
    /// a class the module declares itself, or the one its own import names.
    /// A binding the module states no class for — a factory's result, a
    /// destructured value — still resolves to nothing.
    fn resolve_instance_member(&mut self, binding: &ResolvedBinding, name: &str) -> Option<Target> {
        // A binding with no local name is an anonymous default export.
        let local = binding.local_name.as_deref().unwrap_or(DEFAULT_EXPORT);
        let Some((class, import)) = self.module_instance(&binding.file, local) else {
            // `export const tokens = makeTokens()`: the module states no class
            // for the binding, and the factory's declaration may
            // (carrick#1146).
            let module = self.module_ref(binding.file.clone());
            let factory = match &module {
                ModuleRef::Indexed(index) => index.factories.bindings.get(local).cloned(),
                ModuleRef::External(file) => self
                    .external_module(file)?
                    .factories
                    .bindings
                    .get(local)
                    .cloned(),
            }?;
            return self.resolve_factory_member(&module, &factory, name);
        };
        let Some(symbol) = import else {
            return self.lookup_in_file(&binding.file, member_keys(&class, name));
        };
        let class_binding = self.resolve_import(&binding.file, &symbol)?;
        let declaring_class = class_binding
            .local_name
            .clone()
            .unwrap_or_else(|| symbol.imported_name.clone());
        self.lookup_in_file(&class_binding.file, member_keys(&declaring_class, name))
    }

    /// What `local`, as `index`'s file imports it, names in the service
    /// (carrick#1568): the module-scope binding it resolves to, or the whole
    /// module a namespace import or a namespace re-export stands for. `None`
    /// for anything that resolves outside the service or not at all, and
    /// [`ImportedBinding::Unfollowable`] or [`ImportedBinding::Unresolved`]
    /// where a cap, or a hop to a module nothing resolves, stopped the walk.
    ///
    /// The same order [`resolve_imported_member`](Self::resolve_imported_member)
    /// takes: a named import is tried as a namespace re-export first, because
    /// the value walk answers `None` for one.
    fn imported_binding(&mut self, index: &FileCallIndex, local: &str) -> Option<ImportedBinding> {
        let symbol = index.imports.get(local)?.clone();
        let Some(target) = self.resolve_specifier(&index.path, &symbol.source) else {
            return self
                .workspace
                .names_an_unknown_module(&index.path, &symbol.source)
                .then_some(ImportedBinding::Unresolved);
        };
        let export = match symbol.kind {
            SymbolKind::Namespace => return Some(self.module_binding(&target)),
            SymbolKind::Named => {
                match self
                    .bindings
                    .resolve_namespace_export_bounded(&target, &symbol.imported_name)
                {
                    Lookup::Found(module) => return Some(self.module_binding(&module)),
                    Lookup::Capped => return Some(ImportedBinding::Unfollowable),
                    Lookup::Unresolved => return Some(ImportedBinding::Unresolved),
                    Lookup::Absent => symbol.imported_name.as_str(),
                }
            }
            SymbolKind::Default => DEFAULT_EXPORT,
        };
        match self.bindings.resolve_export_bounded(&target, export) {
            Lookup::Found(binding) => Some(ImportedBinding::Binding {
                file: self.per_file.get(&binding.file)?.path.clone(),
                name: binding
                    .local_name
                    .unwrap_or_else(|| DEFAULT_EXPORT.to_string()),
            }),
            Lookup::Capped => Some(ImportedBinding::Unfollowable),
            Lookup::Unresolved => Some(ImportedBinding::Unresolved),
            Lookup::Absent => None,
        }
    }

    /// What a module `index`'s file loads by `specifier` other than through an
    /// import binding (`require("./m")` inside a function, `import("./m")`)
    /// publishes: the whole module, as a namespace import sees it.
    fn loaded_module(&mut self, index: &FileCallIndex, specifier: &str) -> Option<ImportedBinding> {
        let Some(target) = self.resolve_specifier(&index.path, specifier) else {
            return self
                .workspace
                .names_an_unknown_module(&index.path, specifier)
                .then_some(ImportedBinding::Unresolved);
        };
        Some(self.module_binding(&target))
    }

    /// Whether `specifier`, as `importer` writes it, names a module nothing
    /// the scan can find. Answered once per directory and specifier: every
    /// file of a directory resolves a specifier the same way.
    fn names_nothing_found(&mut self, importer: &Path, specifier: &str) -> bool {
        let key = (
            importer.parent().map(Path::to_path_buf).unwrap_or_default(),
            specifier.to_string(),
        );
        if let Some(known) = self.unresolved_specifiers.get(&key) {
            return *known;
        }
        let unknown = self.workspace.names_an_unknown_module(importer, specifier);
        self.unresolved_specifiers.insert(key, unknown);
        unknown
    }

    /// Everything `module` publishes, or why the walk could not list it all.
    fn module_binding(&mut self, module: &Path) -> ImportedBinding {
        let mut seen = HashSet::from([module.to_path_buf()]);
        match self.published(module, &mut seen) {
            Ok(published) => ImportedBinding::Module(published),
            Err(stopped) => stopped,
        }
    }

    /// Every binding `module` publishes that a module of the service
    /// declares, under the name `module` publishes it as. A namespace
    /// re-export it publishes contributes the bindings of the module it
    /// stands for, under its own name. The error is why a walk stopped:
    /// [`ImportedBinding::Unfollowable`] or [`ImportedBinding::Unresolved`].
    fn published(
        &mut self,
        module: &Path,
        seen: &mut HashSet<PathBuf>,
    ) -> Result<Vec<PublishedBinding>, ImportedBinding> {
        fn stopped<T>(lookup: &Lookup<T>) -> Option<ImportedBinding> {
            match lookup {
                Lookup::Capped => Some(ImportedBinding::Unfollowable),
                Lookup::Unresolved => Some(ImportedBinding::Unresolved),
                Lookup::Found(_) | Lookup::Absent => None,
            }
        }
        let names = match self.bindings.export_names_bounded(module) {
            Lookup::Found(names) => names,
            other => return Err(stopped(&other).unwrap_or(ImportedBinding::Unfollowable)),
        };
        let mut published = Vec::new();
        for name in names {
            let value = self.bindings.resolve_export_bounded(module, &name);
            if let Some(stop) = stopped(&value) {
                return Err(stop);
            }
            if let Lookup::Found(binding) = value {
                if let Some(index) = self.per_file.get(&binding.file) {
                    published.push(PublishedBinding {
                        published: name.clone(),
                        file: index.path.clone(),
                        name: binding
                            .local_name
                            .unwrap_or_else(|| DEFAULT_EXPORT.to_string()),
                    });
                }
                continue;
            }
            let namespace = self
                .bindings
                .resolve_namespace_export_bounded(module, &name);
            if let Some(stop) = stopped(&namespace) {
                return Err(stop);
            }
            if let Lookup::Found(inner) = namespace
                && seen.insert(inner.clone())
            {
                for binding in self.published(&inner, seen)? {
                    published.push(PublishedBinding {
                        published: name.clone(),
                        ..binding
                    });
                }
            }
        }
        Ok(published)
    }

    /// `ns.foo(...)` where `ns` is a NAMED import of a namespace re-export
    /// (`export * as ns from "./m"` in the module it comes from).
    ///
    /// The importing file names neither `./m` nor `foo`, so nothing else here
    /// can reach the definition: the receiver is resolved to the module the
    /// namespace stands for, and `foo` is then followed out of that module the
    /// way any export is — a group is commonly a barrel, so the function is
    /// often declared one hop further on.
    fn resolve_namespace_member(
        &mut self,
        importer: &Path,
        symbol: &ImportedSymbol,
        name: &str,
    ) -> Option<Target> {
        if !matches!(symbol.kind, SymbolKind::Named) {
            return None;
        }
        let target = self.resolve_specifier(importer, &symbol.source)?;
        let module = self
            .bindings
            .resolve_namespace_export(&target, &symbol.imported_name)?;
        let binding = self.bindings.resolve_export(&module, name)?;
        // The declaring module may name it differently (`function impl() {};
        // export { impl as list }`).
        let candidates: Vec<String> = binding
            .local_name
            .clone()
            .into_iter()
            .chain([name.to_string()])
            .collect();
        self.lookup_in_file(&binding.file, candidates)
    }

    /// The module that declares `symbol` as imported by `importer`, or `None`
    /// for an external package, a specifier nothing the scan reads resolves,
    /// or an unresolvable export.
    ///
    /// A WORKSPACE package specifier resolves: the repo's own manifests say
    /// which file `@scope/core/v3` names, and the file is in this checkout
    /// (carrick#776). So does an alias the repo's config declares (tsconfig
    /// `paths`, package.json `imports`, a Deno import map; carrick#1104). Both
    /// are tried only after the relative resolver declines, so a relative
    /// specifier keeps the answer it always had.
    fn resolve_import(
        &mut self,
        importer: &Path,
        symbol: &ImportedSymbol,
    ) -> Option<ResolvedBinding> {
        let cache_key = (importer.to_path_buf(), symbol.local_name.clone());
        if let Some(cached) = self.resolved_imports.get(&cache_key) {
            return cached.clone();
        }

        let resolved = self
            .resolve_specifier(importer, &symbol.source)
            .and_then(|target| match symbol.kind {
                // A namespace import names the module itself, not one export.
                SymbolKind::Namespace => Some(ResolvedBinding {
                    file: target,
                    local_name: None,
                }),
                SymbolKind::Default => self.bindings.resolve_export(&target, DEFAULT_EXPORT),
                SymbolKind::Named => self.bindings.resolve_export(&target, &symbol.imported_name),
            });

        self.resolved_imports.insert(cache_key, resolved.clone());
        resolved
    }

    /// The file a specifier names, through the same resolver every re-export
    /// hop uses ([`WorkspaceIndex::resolve_module_path`]). A non-relative
    /// specifier that resolves to nothing is counted, not dropped silently.
    /// The path is canonical when that stays inside the repo: it is what
    /// `per_file` is keyed by, so an in-service target is found rather than
    /// re-parsed.
    fn resolve_specifier(&mut self, importer: &Path, specifier: &str) -> Option<PathBuf> {
        if let Some(target) = FileOrchestrator::resolve_relative_import(importer, specifier) {
            return Some(target);
        }
        match self.workspace.resolve(importer, specifier) {
            Resolution::Internal(relative) => self.workspace.source_path(&relative),
            Resolution::External { .. } => None,
            // The repo said where this module lives and it is not there. A
            // relative specifier can never reach here: nothing maps one.
            Resolution::AliasTargetMissing(missing) => {
                self.unresolved.record_missing_mapping(missing);
                None
            }
            Resolution::Unresolved => {
                if !(specifier.starts_with("./") || specifier.starts_with("../")) {
                    self.unresolved.record(specifier);
                }
                None
            }
        }
    }
}

/// Exact-key lookup in one file's definitions. Keys are matched whole, so a
/// bare `foo()` can never reach a `Class.foo` method.
fn same_file(index: &FileCallIndex, key: String) -> Option<Target> {
    let line = *index.definitions.get(&key)?;
    Some(Target {
        file: index.path.clone(),
        key,
        line,
    })
}

/// Both keys a `Class.member` can be stored under: the plain one, and the
/// `Class.static.member` form the extractor uses when a static and an instance
/// member share a name.
fn member_keys(class: &str, member: &str) -> [String; 2] {
    [
        format!("{class}.{member}"),
        format!("{class}.static.{member}"),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parser::parse_file;
    use crate::visitor::{FunctionDefinitionExtractor, ImportSymbolExtractor};
    use std::fs;
    use swc_common::sync::Lrc;
    use swc_common::{
        SourceMap,
        errors::{ColorConfig, Handler},
    };
    use swc_ecma_visit::VisitWith;
    use tempfile::TempDir;

    /// Parse each `(relative path, source)` pair into the same shape discovery
    /// builds: the merged definition map plus the per-file call index.
    fn scan(files: &[(&str, &str)]) -> (TempDir, HashMap<String, FunctionDefinition>) {
        scan_service(files, "")
    }

    /// The same, with the scan scoped to ONE service: only files whose
    /// relative path starts with `scope` are indexed, exactly as a multi-service
    /// `carrick.json` scopes discovery. Everything else is written to disk and
    /// reachable only the way production reaches it — through the repo's own
    /// manifests.
    fn scan_service(
        files: &[(&str, &str)],
        scope: &str,
    ) -> (TempDir, HashMap<String, FunctionDefinition>) {
        let (dir, definitions, _) = scan_reporting(files, scope);
        (dir, definitions)
    }

    /// [`scan_service`], plus the imports the pass reported as unresolved.
    fn scan_reporting(
        files: &[(&str, &str)],
        scope: &str,
    ) -> (
        TempDir,
        HashMap<String, FunctionDefinition>,
        UnresolvedImports,
    ) {
        let (dir, definitions, resolution) = scan_resolving(files, scope, &[]);
        (dir, definitions, resolution.unresolved)
    }

    /// [`scan_service`], asking for the import bindings `wanted` names as
    /// (file, local name), and returning the whole resolution.
    fn scan_resolving(
        files: &[(&str, &str)],
        scope: &str,
        wanted: &[(&str, &str)],
    ) -> (TempDir, HashMap<String, FunctionDefinition>, CallResolution) {
        let dir = TempDir::new().expect("tempdir");
        let root = dir.path().canonicalize().expect("canonical tempdir");
        let mut paths = Vec::new();
        for (name, source) in files {
            let path = root.join(name);
            if let Some(parent) = path.parent() {
                fs::create_dir_all(parent).expect("mkdir");
            }
            fs::write(&path, source).expect("write");
            if name.starts_with(scope) && !name.ends_with(".json") {
                paths.push(path);
            }
        }

        let cm: Lrc<SourceMap> = Default::default();
        let handler = Handler::with_tty_emitter(ColorConfig::Never, false, false, Some(cm.clone()));
        let mut per_file_definitions: Vec<(PathBuf, HashMap<String, FunctionDefinition>)> =
            Vec::new();
        let mut per_file: HashMap<PathBuf, FileCallIndex> = HashMap::new();

        for path in &paths {
            let module = parse_file(path, &cm, &handler).expect("parse");

            let mut imports = ImportSymbolExtractor::new();
            module.visit_with(&mut imports);

            let mut functions = FunctionDefinitionExtractor::new(path.clone(), cm.clone());
            module.visit_with(&mut functions);
            functions.finalize_exports();

            // The same merge discovery performs, so a require binding is in
            // the table here exactly when production has it there.
            let (call_imports, computed_requires) =
                call_resolution_imports(&module, imports.imported_symbols);

            let index = FileCallIndex {
                path: path.clone(),
                definitions: functions
                    .function_definitions
                    .iter()
                    .map(|(key, def)| (key.clone(), def.line_number))
                    .collect(),
                callees: functions.callee_refs,
                imports: call_imports,
                computed_requires,
                field_types: functions.field_types,
                instances: module_scope_types(&module),
                factories: factory_tables(&module),
            };
            per_file.insert(path.clone(), index);
            per_file_definitions.push((path.clone(), functions.function_definitions));
        }

        // The same merge discovery runs, so a test can never pass against a
        // merge production does not perform.
        let MergedDefinitions {
            mut definitions,
            keys,
        } = merge_definitions(per_file_definitions, &root.to_string_lossy());

        // The index production builds for this pass, aliases included.
        let workspace = WorkspaceIndex::build_with_aliases(&root, None);
        let mut bindings_wanted: HashMap<PathBuf, BindingsWanted> = HashMap::new();
        for (file, local) in wanted {
            bindings_wanted
                .entry(root.join(file))
                .or_default()
                .locals
                .insert(local.to_string());
        }
        let resolution = resolve_call_edges(
            &mut definitions,
            &per_file,
            &keys,
            &workspace,
            &root,
            &bindings_wanted,
        );
        (dir, definitions, resolution)
    }

    /// carrick#1568: an import binding a pass reads the value of resolves,
    /// by the walk call edges take, to the module-scope binding its module
    /// declares: named, renamed, through a barrel's `export { default as x }`
    /// and `export *`, and an anonymous default, which is named `default`. A
    /// namespace import, and a name bound to `export * as`, is the whole module
    /// with every binding it publishes. A declared package, a runtime builtin
    /// and a module outside the service are nothing; an undeclared package and
    /// an alias nothing maps may be a module of the service under a name the
    /// scan does not know, and say so. Resolving a binding no call needed adds
    /// nothing to the unresolved-import report.
    #[test]
    fn a_wanted_import_binding_resolves_to_the_binding_its_module_declares() {
        let files = [
            (
                "svc/lib/api.ts",
                "export const api = make();\nconst hidden = make();\nexport { hidden as renamed };\n",
            ),
            ("svc/lib/anon.ts", "export default make();\n"),
            (
                "svc/lib/index.ts",
                "export { default as anon } from \"./anon\";\nexport * from \"./api\";\nexport * as grouped from \"./api\";\n",
            ),
            ("other/outside.ts", "export const far = make();\n"),
            (
                "package.json",
                "{ \"name\": \"svc\", \"dependencies\": { \"declared-package\": \"^1.0.0\" } }\n",
            ),
            (
                "svc/use.ts",
                "import { api, renamed as r } from \"./lib/api\";\n\
                 import { anon, grouped } from \"./lib\";\n\
                 import * as whole from \"./lib/api\";\n\
                 import pkg from \"some-package\";\n\
                 import { far } from \"../other/outside\";\n\
                 import { value } from \"@/unmapped\";\n\
                 import declared from \"declared-package\";\n\
                 import fs from \"fs\";\n\
                 import { readFile } from \"node:fs/promises\";\n\
                 export const all = [api, r, anon, grouped, whole, pkg, far, value, declared, fs, readFile];\n",
            ),
        ];
        let wanted: Vec<(&str, &str)> = [
            "api", "r", "anon", "grouped", "whole", "pkg", "far", "value", "declared", "fs",
            "readFile",
        ]
        .into_iter()
        .map(|local| ("svc/use.ts", local))
        .collect();
        let (dir, _, resolution) = scan_resolving(&files, "svc/", &wanted);
        let root = dir.path().canonicalize().unwrap();
        let use_file = root.join("svc/use.ts");
        let binding = |local: &str| resolution.bindings.get(&use_file, local).cloned();
        let named = |file: &str, name: &str| {
            Some(ImportedBinding::Binding {
                file: root.join(file),
                name: name.to_string(),
            })
        };
        assert_eq!(binding("api"), named("svc/lib/api.ts", "api"));
        assert_eq!(binding("r"), named("svc/lib/api.ts", "hidden"));
        assert_eq!(binding("anon"), named("svc/lib/anon.ts", DEFAULT_EXPORT));
        let module = |published: &[(&str, &str)]| {
            Some(ImportedBinding::Module(
                published
                    .iter()
                    .map(|(published, name)| PublishedBinding {
                        published: published.to_string(),
                        file: root.join("svc/lib/api.ts"),
                        name: name.to_string(),
                    })
                    .collect(),
            ))
        };
        let both = module(&[("api", "api"), ("renamed", "hidden")]);
        assert_eq!(binding("grouped"), both);
        assert_eq!(binding("whole"), both);
        for outside in ["far", "declared", "fs", "readFile"] {
            assert_eq!(binding(outside), None, "{outside}");
        }
        for unknown in ["pkg", "value"] {
            assert_eq!(
                binding(unknown),
                Some(ImportedBinding::Unresolved),
                "{unknown}"
            );
        }
        assert_eq!(
            resolution.unresolved,
            UnresolvedImports::default(),
            "no call needed any of these imports"
        );
    }

    /// A barrel reached through a tsconfig alias that itself re-exports
    /// through the alias: both hops resolve through the same index, so the
    /// edge lands on the declaring module (carrick#1104).
    #[test]
    fn an_alias_import_through_an_aliased_barrel_records_the_edge() {
        let (_dir, defs) = scan(&[
            (
                "tsconfig.json",
                "{ // JSONC, as tsconfig allows\n  \"compilerOptions\": { \"paths\": { \"@/*\": [\"./src/*\"] }, },\n}\n",
            ),
            (
                "src/slots/availability.ts",
                "export function checkSlot(id: string) {\n  return id.length > 0;\n}\n",
            ),
            (
                "src/slots/index.ts",
                "export { checkSlot } from \"@/slots/availability\";\n",
            ),
            (
                "src/returns/accept.ts",
                "import { checkSlot } from \"@/slots\";\n\
                 export function accept(id: string) {\n  return checkSlot(id);\n}\n",
            ),
        ]);
        assert_eq!(callee_names(&defs, "accept"), vec!["checkSlot".to_string()]);
        assert!(callee_files(&defs, "accept")[0].ends_with("src/slots/availability.ts"));
    }

    /// `ns.fn()` where `ns` is a namespace re-export imported through an
    /// alias resolves like the relative form.
    #[test]
    fn a_namespace_re_export_imported_through_an_alias_resolves() {
        let (_dir, defs) = scan(&[
            ("deno.json", "{ \"imports\": { \"@/\": \"./src/\" } }\n"),
            (
                "src/queues/pickup.ts",
                "export function enqueue(id: string) {\n  return id;\n}\n",
            ),
            (
                "src/queues.ts",
                "export * as queues from \"./queues/pickup.ts\";\n",
            ),
            (
                "src/worker.ts",
                "import { queues } from \"@/queues.ts\";\n\
                 export function work(id: string) {\n  return queues.enqueue(id);\n}\n",
            ),
        ]);
        assert_eq!(callee_names(&defs, "work"), vec!["enqueue".to_string()]);
    }

    /// An alias no config declares records no edge and is counted by
    /// specifier; a builtin and a declared package are not aliases.
    #[test]
    fn an_undeclared_alias_is_counted_not_dropped_silently() {
        let (_dir, defs, unresolved) = scan_reporting(
            &[
                (
                    "package.json",
                    "{ \"name\": \"app\", \"dependencies\": { \"hono\": \"^4\" } }\n",
                ),
                (
                    "src/queue.ts",
                    "export function enqueue(id: string) {\n  return id;\n}\n",
                ),
                (
                    "src/legacy.ts",
                    "import { enqueue } from \"~/queue\";\n\
                     import { readFileSync } from \"fs\";\n\
                     import { statSync } from \"node:fs\";\n\
                     import { Hono } from \"hono\";\n\
                     export function legacy(id: string) {\n  readFileSync(id);\n  statSync(id);\n  new Hono();\n  return enqueue(id);\n}\n",
                ),
            ],
            "",
        );
        assert!(callee_names(&defs, "legacy").is_empty());
        assert_eq!(
            unresolved.aliases,
            std::collections::BTreeMap::from([("~/queue".to_string(), 1)])
        );
        assert_eq!(unresolved.undeclared_packages, 1, "`fs` without `node:`");
    }

    /// An import through a config mapping whose target was never generated is
    /// counted against the MAPPING, not against each specifier that went
    /// through it, and not as an undeclared package (carrick#1273).
    ///
    /// The specifier here is a legal npm package name, which is why the old
    /// classification put it in `undeclared_packages` beside `fs`: a bare
    /// integer at `debug!`, holding the one fact that explained why every type
    /// through it was `any`.
    #[test]
    fn imports_through_an_ungenerated_mapping_are_counted_against_the_mapping() {
        let (_dir, _defs, unresolved) = scan_reporting(
            &[
                (
                    "deno.json",
                    "{ \"imports\": { \"@generated-client/\": \"./src/db/generated/client/\" } }\n",
                ),
                (
                    "src/users.ts",
                    "import { findUser } from \"@generated-client/models.ts\";\n                     export function user(id: string) {\n  return findUser(id);\n}\n",
                ),
                (
                    "src/orders.ts",
                    "import { findOrder } from \"@generated-client/orders.ts\";\n                     export function order(id: string) {\n  return findOrder(id);\n}\n",
                ),
            ],
            "",
        );
        assert_eq!(
            unresolved.missing_mappings,
            std::collections::BTreeMap::from([(
                "@generated-client/".to_string(),
                crate::call_graph::MissingMapping {
                    target_root: "src/db/generated/client/".to_string(),
                    directory_missing: true,
                    imports: 2,
                }
            )]),
            "one row per mapping, carrying the count of everything that went through it"
        );
        assert_eq!(
            unresolved.undeclared_packages, 0,
            "and it is no longer indistinguishable from a builtin"
        );
        assert!(unresolved.aliases.is_empty());
    }

    #[test]
    fn specifier_kind_follows_the_package_name_grammar() {
        for alias in [
            "@/x",
            "~/x",
            "#internal/x",
            "$lib/x",
            "@scope",
            "_private/x",
            ".hidden",
        ] {
            assert!(
                matches!(specifier_kind(alias), SpecifierKind::Alias),
                "{alias} cannot name a package"
            );
        }
        for package in [
            "fs",
            "lodash/fp",
            "@scope/pkg",
            "@scope/pkg/sub",
            "src/utils",
        ] {
            assert!(
                matches!(specifier_kind(package), SpecifierKind::Package),
                "{package} can name a package"
            );
        }
        for scheme in ["node:fs", "npm:hono@4", "jsr:@std/path", "https://esm.sh/x"] {
            assert!(matches!(specifier_kind(scheme), SpecifierKind::Scheme));
        }
    }

    /// The file where a caller's first edge lands, repo-relative-ish (the
    /// tempdir root is stripped by suffix matching at the assert).
    fn callee_files(defs: &HashMap<String, FunctionDefinition>, caller: &str) -> Vec<String> {
        defs.get(caller)
            .unwrap_or_else(|| panic!("no definition for {caller}"))
            .calls
            .iter()
            .map(|c| c.file_path.clone())
            .collect()
    }

    fn callee_names(defs: &HashMap<String, FunctionDefinition>, caller: &str) -> Vec<String> {
        defs.get(caller)
            .unwrap_or_else(|| panic!("no definition for {caller}"))
            .calls
            .iter()
            .map(|c| c.name.clone())
            .collect()
    }

    /// The fixture carrick#1348 was filed with: two CommonJS files, a
    /// destructured `require` and a `module.exports = { … }` on the other
    /// side. Before the fix `handleOrder` recorded no edge at all, while the
    /// same pair written as ESM recorded one.
    #[test]
    fn a_destructured_require_records_the_same_edge_an_import_does() {
        let commonjs = scan(&[
            (
                "svc/helpers.js",
                "function computeTotal(items) {\n  return items.reduce((sum, item) => sum + item.price, 0);\n}\nmodule.exports = { computeTotal };\n",
            ),
            (
                "svc/index.js",
                "const { computeTotal } = require(\"./helpers\");\n\
                 function handleOrder(order) {\n  return computeTotal(order.items);\n}\nmodule.exports = { handleOrder };\n",
            ),
        ]);
        let (root, defs) = (commonjs.0.path().canonicalize().unwrap(), commonjs.1);
        let calls = &defs["handleOrder"].calls;
        assert_eq!(calls.len(), 1, "exactly one edge, got {calls:?}");
        assert_eq!(calls[0].name, "computeTotal");
        assert_eq!(
            PathBuf::from(&calls[0].file_path),
            root.join("svc/helpers.js")
        );

        // The control arm: the identical pair as ESM, which recorded its edge
        // before the fix and must still record exactly the same one.
        let esm = scan(&[
            (
                "svc/helpers.js",
                "export function computeTotal(items) {\n  return items.reduce((sum, item) => sum + item.price, 0);\n}\n",
            ),
            (
                "svc/index.js",
                "import { computeTotal } from \"./helpers.js\";\n\
                 export function handleOrder(order) {\n  return computeTotal(order.items);\n}\n",
            ),
        ]);
        assert_eq!(callee_names(&esm.1, "handleOrder"), vec!["computeTotal"]);
    }

    /// `const helpers = require("./helpers")` binds the whole module, so
    /// `helpers.computeTotal()` is that module's own `computeTotal` — the same
    /// answer `import * as helpers` gives.
    #[test]
    fn a_whole_module_require_resolves_its_members() {
        let (_dir, defs) = scan(&[
            (
                "svc/helpers.js",
                "function computeTotal(items) {\n  return items.length;\n}\nmodule.exports = { computeTotal };\n",
            ),
            (
                "svc/index.js",
                "const helpers = require(\"./helpers\");\n\
                 function handleOrder(order) {\n  return helpers.computeTotal(order.items);\n}\nmodule.exports = { handleOrder };\n",
            ),
        ]);
        assert_eq!(callee_names(&defs, "handleOrder"), vec!["computeTotal"]);
    }

    /// A renamed destructure names the EXPORT on one side and a local on the
    /// other, so only the export table can join them.
    #[test]
    fn a_renamed_require_resolves_through_the_export_table() {
        let (_dir, defs) = scan(&[
            (
                "svc/helpers.js",
                "function computeTotalImpl(items) {\n  return items.length;\n}\nmodule.exports = { computeTotal: computeTotalImpl };\n",
            ),
            (
                "svc/index.js",
                "const { computeTotal: total } = require(\"./helpers\");\n\
                 function handleOrder(order) {\n  return total(order.items);\n}\nmodule.exports = { handleOrder };\n",
            ),
        ]);
        assert_eq!(callee_names(&defs, "handleOrder"), vec!["computeTotalImpl"]);
    }

    /// `exports.x = …` publishes one name at a time, and a `.ts` file states a
    /// require exactly as a `.js` one does.
    #[test]
    fn a_member_export_assignment_resolves_from_a_typescript_file() {
        let (_dir, defs) = scan(&[
            (
                "svc/helpers.js",
                "function computeTotal(items) {\n  return items.length;\n}\nexports.computeTotal = computeTotal;\n",
            ),
            (
                "svc/index.ts",
                "const { computeTotal } = require(\"./helpers\");\n\
                 export function handleOrder(order: { items: number[] }) {\n  return computeTotal(order.items);\n}\n",
            ),
        ]);
        assert_eq!(callee_names(&defs, "handleOrder"), vec!["computeTotal"]);
    }

    /// `module.exports = require("./other")` republishes another module's
    /// whole table, which is what a CommonJS barrel is.
    #[test]
    fn a_commonjs_barrel_is_followed_to_the_declaring_module() {
        let (dir, defs) = scan(&[
            (
                "svc/helpers.js",
                "function computeTotal(items) {\n  return items.length;\n}\nmodule.exports = { computeTotal };\n",
            ),
            ("svc/index.js", "module.exports = require(\"./helpers\");\n"),
            (
                "svc/orders.js",
                "const { computeTotal } = require(\"./index\");\n\
                 function handleOrder(order) {\n  return computeTotal(order.items);\n}\nmodule.exports = { handleOrder };\n",
            ),
        ]);
        let root = dir.path().canonicalize().unwrap();
        let calls = &defs["handleOrder"].calls;
        assert_eq!(calls.len(), 1, "exactly one edge, got {calls:?}");
        assert_eq!(
            PathBuf::from(&calls[0].file_path),
            root.join("svc/helpers.js"),
            "the edge must point past the barrel"
        );
    }

    /// A computed specifier names no module, so the call records no edge and
    /// the require is counted as a limit rather than guessed at.
    #[test]
    fn a_computed_require_records_no_edge_and_is_counted() {
        let (_dir, defs, unresolved) = scan_reporting(
            &[
                (
                    "svc/helpers.js",
                    "function computeTotal(items) {\n  return items.length;\n}\nmodule.exports = { computeTotal };\n",
                ),
                (
                    "svc/index.js",
                    "const name = \"./helpers\";\nconst { computeTotal } = require(name);\n\
                     function handleOrder(order) {\n  return computeTotal(order.items);\n}\nmodule.exports = { handleOrder };\n",
                ),
            ],
            "",
        );
        assert_eq!(callee_names(&defs, "handleOrder"), Vec::<String>::new());
        assert_eq!(unresolved.computed_requires, 1);
    }

    /// Two files define `helper`; a third imports ONE of them and calls it.
    /// Exactly one edge, pointing at the imported file — never at whichever
    /// same-named definition happened to win the merged map.
    #[test]
    fn bare_call_follows_imports_not_names() {
        let (dir, defs) = scan(&[
            (
                "alpha.ts",
                "export function helper(n: number) {\n  return n + 1;\n}\n",
            ),
            (
                "beta.ts",
                "export function helper(n: number) {\n  return n - 1;\n}\n",
            ),
            (
                "caller.ts",
                "import { helper } from \"./alpha\";\n\
                 export function useHelper(n: number) {\n  const doubled = n * 2;\n  return helper(doubled);\n}\n",
            ),
        ]);

        let root = dir.path().canonicalize().unwrap();
        // Two files define `helper`, so each keeps its own row (#582) and the
        // plain key is gone. The edge must point at the imported one.
        assert!(!defs.contains_key("helper"));
        assert_eq!(defs["helper@alpha.ts"].file_path, root.join("alpha.ts"));
        assert_eq!(defs["helper@beta.ts"].file_path, root.join("beta.ts"));

        let calls = &defs["useHelper"].calls;
        assert_eq!(calls.len(), 1, "exactly one edge, got {calls:?}");
        assert_eq!(calls[0].name, "helper");
        assert_eq!(
            PathBuf::from(&calls[0].file_path),
            root.join("alpha.ts"),
            "the edge must point at the IMPORTED helper"
        );
    }

    /// Two files, each with a class of the same name — the controller-per-
    /// resource layout #582 was found in. Both classes' methods keep a row of
    /// their own, with their own file and line, and each method's edges stay
    /// inside its own file. Before the collision-aware merge the index held one
    /// `MFAController.post`, and the caller inside the losing one was invisible
    /// to every reverse-caller answer.
    #[test]
    fn same_named_classes_in_two_files_both_keep_rows() {
        let (dir, defs) = scan(&[
            (
                "login/mfa.ts",
                "export function isValidRedirect(url: string) {\n                   return url.startsWith(\"/\");\n}\n                 export class MFAController {\n                   post(url: string) {\n    return isValidRedirect(url);\n  }\n}\n",
            ),
            (
                "register/mfa.ts",
                "export function isRegistered(user: string) {\n                   return user.length > 0;\n}\n\n                 export class MFAController {\n                   post(user: string) {\n    return isRegistered(user);\n  }\n}\n",
            ),
        ]);

        let root = dir.path().canonicalize().unwrap();
        assert!(
            !defs.contains_key("MFAController.post"),
            "a key two files claim is held per file, never under the bare key"
        );

        let login = &defs["MFAController.post@login/mfa.ts"];
        let register = &defs["MFAController.post@register/mfa.ts"];
        assert_eq!(login.file_path, root.join("login/mfa.ts"));
        assert_eq!(register.file_path, root.join("register/mfa.ts"));
        assert_eq!(login.line_number, 5);
        assert_eq!(register.line_number, 6, "each row carries its own line");
        assert_eq!(
            (login.name.as_str(), register.name.as_str()),
            ("MFAController.post", "MFAController.post"),
            "the NAME stays plain: it is what the index displays, filters and \
             embeds, and it is compared against `file_path` to tell the two apart"
        );

        assert_eq!(
            callee_names(&defs, "MFAController.post@login/mfa.ts"),
            vec!["isValidRedirect".to_string()],
            "a re-keyed row still gets its edges"
        );
        assert_eq!(
            callee_names(&defs, "MFAController.post@register/mfa.ts"),
            vec!["isRegistered".to_string()]
        );
        assert_eq!(
            PathBuf::from(&defs["MFAController.post@login/mfa.ts"].calls[0].file_path),
            root.join("login/mfa.ts"),
        );

        // Nothing else collided, so every other key is byte-identical to what
        // the old merge produced — the property that keeps cached intents,
        // embedding vectors and cloud rows from churning.
        assert!(defs.contains_key("isValidRedirect"));
        assert!(defs.contains_key("isRegistered"));
        assert_eq!(
            defs.keys().filter(|k| k.contains('@')).count(),
            2,
            "only the colliding key is re-keyed; got {:?}",
            defs.keys().collect::<Vec<_>>()
        );
    }

    /// The same collapse, with free functions rather than class members: two
    /// files defining `helper` are two functions, not one.
    #[test]
    fn same_named_free_functions_both_keep_rows() {
        let (dir, defs) = scan(&[
            (
                "a.ts",
                "export function helper(n: number) {\n  return n + 1;\n}\n",
            ),
            (
                "nested/b.ts",
                "export function helper(n: number) {\n  return n - 1;\n}\n",
            ),
        ]);

        let root = dir.path().canonicalize().unwrap();
        assert_eq!(defs.len(), 2, "got {:?}", defs.keys().collect::<Vec<_>>());
        assert_eq!(defs["helper@a.ts"].file_path, root.join("a.ts"));
        assert_eq!(
            defs["helper@nested/b.ts"].file_path,
            root.join("nested/b.ts"),
            "the qualifier is the repo-relative path, so it survives the \
             relativization the cloud payload goes through"
        );
    }

    /// A bare name that is defined nowhere the file can see — a different
    /// file's function it does not import — is not an edge.
    #[test]
    fn bare_call_without_an_import_is_not_an_edge() {
        let (_dir, defs) = scan(&[
            (
                "lib.ts",
                "export function helper(n: number) {\n  return n + 1;\n}\n",
            ),
            (
                "caller.ts",
                "export function useHelper(n: number) {\n  const doubled = n * 2;\n  return helper(doubled);\n}\n",
            ),
        ]);

        assert!(
            callee_names(&defs, "useHelper").is_empty(),
            "a repo-wide name match must not produce an edge"
        );
    }

    /// A same-file definition wins without needing an import.
    #[test]
    fn bare_call_resolves_within_the_file() {
        let (_dir, defs) = scan(&[(
            "app.ts",
            "function helper(n: number) {\n  return n + 1;\n}\n\
             export function useHelper(n: number) {\n  const doubled = n * 2;\n  return helper(doubled);\n}\n",
        )]);

        assert_eq!(callee_names(&defs, "useHelper"), vec!["helper".to_string()]);
    }

    /// Globals and builtins resolve to nothing.
    #[test]
    fn unresolvable_identifiers_produce_no_edge() {
        let (_dir, defs) = scan(&[(
            "app.ts",
            "export function readConfig() {\n  const raw = JSON.parse(\"{}\");\n  setTimeout(() => {}, 10);\n  return structuredClone(raw);\n}\n",
        )]);

        assert!(callee_names(&defs, "readConfig").is_empty());
    }

    /// A name that only ever appears inside a string or template literal is
    /// not a call. This is the `formatOrientation` shape from #581: a body
    /// that slices a string and returns a template naming three other
    /// functions.
    #[test]
    fn string_and_template_mentions_are_never_edges() {
        let (_dir, defs) = scan(&[(
            "format.ts",
            "export function ask() {\n  return \"asked\";\n}\n\
             export function skeleton() {\n  return \"bones\";\n}\n\
             export function $() {\n  return \"dollar\";\n}\n\
             export function formatOrientation(text: string) {\n\
             \x20 const head = text.slice(0, 10);\n\
             \x20 // ask() and skeleton() are named here in a comment too\n\
             \x20 return `run ask then skeleton, then $ ${head}`;\n}\n",
        )]);

        assert!(
            callee_names(&defs, "formatOrientation").is_empty(),
            "string, template and comment mentions must produce no callees, got {:?}",
            callee_names(&defs, "formatOrientation")
        );
    }

    /// `this.method()` binds to the enclosing class. A same-named method on a
    /// different class in the same file is not a candidate.
    #[test]
    fn this_calls_bind_to_the_enclosing_class() {
        let (_dir, defs) = scan(&[(
            "controllers.ts",
            "export class OrderController {\n\
             \x20 create(payload: string) {\n    const trimmed = payload.trim();\n    return this.persist(trimmed);\n  }\n\
             \x20 persist(value: string) {\n    const stamped = value + \"!\";\n    return stamped;\n  }\n}\n\
             export class UserController {\n\
             \x20 persist(value: string) {\n    const upper = value.toUpperCase();\n    return upper;\n  }\n}\n",
        )]);

        assert_eq!(
            callee_names(&defs, "OrderController.create"),
            vec!["OrderController.persist".to_string()],
            "this.persist() must not reach UserController.persist"
        );
    }

    /// A private method call keeps its `#` in the key.
    #[test]
    fn this_calls_resolve_private_methods() {
        let (_dir, defs) = scan(&[(
            "job.ts",
            "export class Job {\n\
             \x20 async run() {\n    const started = Date.now();\n    await this.#reload();\n    return started;\n  }\n\
             \x20 async #reload() {\n    const now = Date.now();\n    return now;\n  }\n}\n",
        )]);

        assert_eq!(
            callee_names(&defs, "Job.run"),
            vec!["Job.#reload".to_string()]
        );
    }

    /// `Class.staticMethod()` on a class declared in the same file resolves —
    /// the shape the deleted text matcher covered via "class evidence".
    #[test]
    fn static_calls_through_the_class_name_resolve() {
        let (_dir, defs) = scan(&[(
            "presenter.ts",
            "export class Presenter {\n\
             \x20 static isFinished(status: string) {\n    const done = status === \"done\";\n    return done;\n  }\n}\n\
             export function serialiseRun(status: string) {\n  const label = status.trim();\n  return Presenter.isFinished(label);\n}\n",
        )]);

        assert_eq!(
            callee_names(&defs, "serialiseRun"),
            vec!["Presenter.isFinished".to_string()]
        );
    }

    /// A namespace import calls the module's own top-level functions.
    #[test]
    fn namespace_imports_resolve_through_the_module() {
        let (_dir, defs) = scan(&[
            (
                "helpers.ts",
                "export function normalise(value: string) {\n  return value.trim();\n}\n",
            ),
            (
                "caller.ts",
                "import * as helpers from \"./helpers\";\n\
                 export function run(value: string) {\n  const raw = value + \"\";\n  return helpers.normalise(raw);\n}\n",
            ),
        ]);

        assert_eq!(callee_names(&defs, "run"), vec!["normalise".to_string()]);
    }

    /// A barrel re-export is followed to the module that declares the binding.
    #[test]
    fn imports_are_followed_through_barrels() {
        let (dir, defs) = scan(&[
            (
                "lib/impl.ts",
                "export function compute(n: number) {\n  return n * 3;\n}\n",
            ),
            ("lib/index.ts", "export { compute } from \"./impl\";\n"),
            (
                "caller.ts",
                "import { compute } from \"./lib\";\n\
                 export function run(n: number) {\n  const doubled = n * 2;\n  return compute(doubled);\n}\n",
            ),
        ]);

        let calls = &defs["run"].calls;
        assert_eq!(calls.len(), 1);
        assert_eq!(
            PathBuf::from(&calls[0].file_path),
            dir.path().canonicalize().unwrap().join("lib/impl.ts"),
        );
    }

    /// `line_number` locates the callee's definition; `call_site_line` locates
    /// the call in the caller's file.
    #[test]
    fn call_site_line_is_the_callers_line() {
        let (_dir, defs) = scan(&[(
            "app.ts",
            // 1: blank marker comment
            "// header\n\
             function helper(n: number) {\n  return n + 1;\n}\n\
             export function useHelper(n: number) {\n  const doubled = n * 2;\n  return helper(doubled);\n}\n",
        )]);

        let call = &defs["useHelper"].calls[0];
        assert_eq!(call.line_number, 2, "callee is defined on line 2");
        assert_eq!(call.call_site_line, 7, "the call is written on line 7");
    }

    /// Repeat calls to one callee from one body fold into one edge that keeps
    /// the first call site and counts the rest (carrick#1159). Before the count,
    /// every edge in an index read as one call, whatever the source said.
    #[test]
    fn repeat_calls_fold_into_one_edge_that_counts_them() {
        let (_dir, defs) = scan(&[(
            "app.ts",
            "function helper(n: number) {\n  return n + 1;\n}\n\
             function other() {}\n\
             export function run(n: number) {\n\
               const a = helper(n);\n\
               other();\n\
               const b = helper(a);\n\
               return helper(b);\n\
             }\n",
        )]);

        let calls = &defs["run"].calls;
        assert_eq!(callee_names(&defs, "run"), vec!["helper", "other"]);
        let helper = calls.iter().find(|c| c.name == "helper").unwrap();
        assert_eq!(helper.call_site_line, 6, "the first call site is kept");
        assert_eq!(helper.call_count, 3);
        let other = calls.iter().find(|c| c.name == "other").unwrap();
        assert_eq!(other.call_count, 1);
    }

    /// The wire spelling, the omission of the common case, and an index row
    /// written before the field existed.
    #[test]
    fn call_count_wire_spelling_and_old_rows() {
        let folded = FunctionCallRef {
            name: "helper".to_string(),
            file_path: "src/app.ts".to_string(),
            line_number: 1,
            call_site_line: 6,
            call_count: 3,
            possible_through: None,
        };
        let json = serde_json::to_value(&folded).unwrap();
        assert_eq!(json["call_count"], 3);

        let single = FunctionCallRef {
            call_count: 1,
            ..folded.clone()
        };
        let text = serde_json::to_string(&single).unwrap();
        assert!(!text.contains("call_count"), "got: {text}");

        let old: FunctionCallRef = serde_json::from_value(serde_json::json!({
            "name": "helper",
            "file_path": "src/app.ts",
            "line_number": 1,
            "call_site_line": 6
        }))
        .unwrap();
        assert_eq!(old.call_count, 1);
        assert_eq!(old.possible_through, None);
        assert!(!text.contains("possible_through"), "got: {text}");
    }

    /// A caller with a proven call and a possible call (through a value) to
    /// one function folds into one proven edge counting both
    /// (carrick-cloud#4322); possible calls alone stay possible.
    #[test]
    fn a_proven_call_makes_a_folded_edge_proven() {
        let call = |line: u32, through: Option<&str>| FunctionCallRef {
            name: "helper".to_string(),
            file_path: "src/app.ts".to_string(),
            line_number: 1,
            call_site_line: line,
            call_count: 1,
            possible_through: through.map(str::to_string),
        };
        let mut edges = vec![call(4, Some("fn")), call(9, None)];
        dedupe_edges(&mut edges);
        assert_eq!(edges.len(), 1);
        assert_eq!(edges[0].call_count, 2);
        assert_eq!(edges[0].possible_through, None);

        let mut edges = vec![call(4, Some("fn")), call(9, Some("fn"))];
        dedupe_edges(&mut edges);
        assert_eq!(edges[0].possible_through.as_deref(), Some("fn"));
        let json = serde_json::to_value(&edges[0]).unwrap();
        assert_eq!(json["possible_through"], "fn");
    }

    #[test]
    fn nested_call_sites_have_one_indexed_owner() {
        let (_dir, defs) = scan(&[(
            "app.ts",
            "function target() {}\n\
             export function outer() {\n\
               function nested() { target(); }\n\
               const arrow = () => target();\n\
               const expression = function () { target(); };\n\
               class Local { method() { target(); } field = () => target(); }\n\
               return [nested, arrow, expression, Local];\n\
             }\n",
        )]);
        assert!(defs["outer"].calls.is_empty());
        for owner in [
            "nested",
            "arrow",
            "expression",
            "Local.method",
            "Local.field",
        ] {
            assert_eq!(callee_names(&defs, owner), vec!["target"], "{owner}");
        }
    }

    #[test]
    fn anonymous_callbacks_keep_the_nearest_indexed_owner() {
        let (_dir, defs) = scan(&[(
            "app.ts",
            "function arrowTarget() {}\nfunction expressionTarget() {}\n\
             export function outer() {\n\
               const nested = () => {\n\
                 return [() => arrowTarget(),\n\
                   function () { expressionTarget(); }];\n\
               };\n\
               return nested;\n\
             }\n",
        )]);
        assert!(defs["outer"].calls.is_empty());
        assert_eq!(
            callee_names(&defs, "nested"),
            vec!["arrowTarget", "expressionTarget"]
        );
        for call in &defs["nested"].calls {
            assert_eq!(
                call.call_site_line,
                if call.name == "arrowTarget" { 5 } else { 6 }
            );
        }
    }

    #[test]
    fn indexed_callbacks_own_their_calls_and_unindexed_callbacks_are_retained() {
        let (_dir, defs) = scan(&[(
            "app.ts",
            "function target() {}\n\
             export function outer() {\n\
               register(() => target());\n\
               register(function () { target(); });\n\
             }\n",
        )]);
        // The existing extractor names the first callback register_handler;
        // the second callback has no indexed row because that key is taken.
        assert_eq!(callee_names(&defs, "register_handler"), vec!["target"]);
        assert_eq!(defs["register_handler"].calls[0].call_site_line, 3);
        assert_eq!(callee_names(&defs, "outer"), vec!["target"]);
        assert_eq!(defs["outer"].calls[0].call_site_line, 4);
    }

    /// A call written in a parameter default runs as part of the function, so
    /// the function owns it, not the file's module-scope row (carrick#1159).
    #[test]
    fn parameter_default_calls_belong_to_their_function() {
        let (_dir, defs) = scan(&[(
            "app.ts",
            "function target() {}\n\
             export function declared(value = target()) { return value; }\n\
             export const arrow = (value = target()) => value;\n\
             export class Service {\n\
               method({ value } = { value: target() }) { return value; }\n\
             }\n",
        )]);
        for owner in ["declared", "arrow", "Service.method"] {
            assert_eq!(callee_names(&defs, owner), vec!["target"], "{owner}");
        }
        assert!(
            !defs
                .keys()
                .any(|key| key.starts_with(crate::visitor::MODULE_SCOPE_KEY)),
            "no call is left at module scope: {:?}",
            defs.keys().collect::<Vec<_>>()
        );
    }

    #[test]
    fn separate_same_line_calls_keep_both_owners() {
        let (_dir, defs) = scan(&[(
            "app.ts",
            "function target() {}\n\
             export function outer() { function nested() { target(); } target(); return nested; }\n",
        )]);
        for owner in ["outer", "nested"] {
            assert_eq!(callee_names(&defs, owner), vec!["target"]);
            assert_eq!(defs[owner].calls[0].call_site_line, 2);
        }
    }

    #[test]
    fn nested_owner_resolves_a_captured_receiver() {
        let (_dir, defs) = scan(&[(
            "app.ts",
            "class Client { send() {} }\n\
             export function outer() {\n\
               const client = new Client();\n\
               const nested = () => client.send();\n\
               return nested;\n\
             }\n",
        )]);
        assert!(defs["outer"].calls.is_empty());
        assert_eq!(callee_names(&defs, "nested"), vec!["Client.send"]);
    }

    #[test]
    fn captured_receivers_keep_lexical_shadowing() {
        let (_dir, defs) = scan(&[(
            "app.ts",
            r#"
            class Client { send() {} }
            class Other { send() {} }
            export function outer() {
                const client = new Client();
                const captured = () => client.send();
                const typed = (client: Other) => client.send();
                const unknown = (client) => client.send();
                const destructured = ({ client }) => client.send();
                const defaulted = ({ client } = source) => client.send();
                const array = ([client]) => client.send();
                const rest = (...client) => client.send();
                const local = () => { const { client } = source; client.send(); };
                const block = () => {
                    { const client = new Other(); client.send(); }
                    client.send();
                };
                const caught = () => { try {} catch (client) { client.send(); } };
                const loop = () => { for (const client of source) { client.send(); } };
                const hoisted = () => { client.send(); var client; };
                const before = () => client.send();
                const sibling = () => { const client = new Other(); client.send(); };
                return [captured, typed, unknown, destructured, defaulted, array,
                    rest, local, block, caught, loop, hoisted, before, sibling];
            }
        "#,
        )]);
        assert!(defs["outer"].calls.is_empty());
        for owner in ["captured", "before"] {
            assert_eq!(callee_names(&defs, owner), ["Client.send"], "{owner}");
        }
        for owner in ["typed", "sibling"] {
            assert_eq!(callee_names(&defs, owner), ["Other.send"], "{owner}");
        }
        assert_eq!(callee_names(&defs, "block"), ["Client.send", "Other.send"]);
        for owner in [
            "unknown",
            "destructured",
            "defaulted",
            "array",
            "rest",
            "local",
            "caught",
            "loop",
            "hoisted",
        ] {
            assert!(
                defs[owner].calls.is_empty(),
                "{owner}: {:?}",
                defs[owner].calls
            );
        }
    }

    #[test]
    fn already_resolved_type_declarations_keep_their_lexical_receivers() {
        let (_dir, defs) = scan(&[(
            "app.ts",
            r#"
            declare module "vendor" {
                interface Client { send<T>(value: T): Promise<T>; }
                function create(): Client;
                export = create;
            }
            class Client { send() {} }
            export function outer<T>(value: T) {
                const client = new Client();
                const nested = () => client.send();
                return [nested, value];
            }
        "#,
        )]);
        assert!(defs["outer"].calls.is_empty());
        assert_eq!(callee_names(&defs, "nested"), ["Client.send"]);
    }

    #[test]
    fn repeated_declarations_preserve_agreeing_type_facts() {
        let (_dir, defs) = scan(&[(
            "app.ts",
            r#"
            class Client { send() {} }
            export function outer() {
                var client: Client = first();
                var client: Client = second();
                const nested = () => client.send();
                return nested;
            }
        "#,
        )]);
        assert!(defs["outer"].calls.is_empty());
        assert_eq!(callee_names(&defs, "nested"), ["Client.send"]);
    }

    #[test]
    fn local_receivers_do_not_borrow_shadowed_class_or_import_names() {
        let (_dir, defs) = scan(&[
            ("client.ts", "export class Imported { static send() {} }"),
            (
                "app.ts",
                r#"
                import { Imported } from "./client";
                class Client { static send() {} }
                export function outer() {
                    const direct = () => { Client.send(); Imported.send(); };
                    const unknown = (Client, Imported) => { Client.send(); Imported.send(); };
                    const destructured = ({ Client, Imported }) => { Client.send(); Imported.send(); };
                    return [direct, unknown, destructured];
                }
            "#,
            ),
        ]);
        assert_eq!(
            callee_names(&defs, "direct"),
            ["Client.send", "Imported.send"]
        );
        for owner in ["outer", "unknown", "destructured"] {
            assert!(defs[owner].calls.is_empty(), "{owner}");
        }
    }

    #[test]
    fn captured_object_literal_members_keep_their_definition() {
        let (_dir, defs) = scan(&[(
            "app.ts",
            r#"
            export const client = { send() {} };
            export function outer() {
                const captured = () => client.send();
                const unknown = (client) => client.send();
                return [captured, unknown];
            }
        "#,
        )]);
        assert_eq!(callee_names(&defs, "captured"), ["client.send"]);
        assert!(defs["outer"].calls.is_empty());
        assert!(defs["unknown"].calls.is_empty());
    }

    #[test]
    fn declared_receivers_do_not_borrow_shadowed_class_members() {
        let (_dir, defs) = scan(&[(
            "app.ts",
            r#"
            class Client { send() {} }
            export function outer() {
                class Client {}
                const client = new Client();
                const constructed = () => client.send();
                const annotated = (client: Client) => client.send();
                return [constructed, annotated];
            }
            export function original() {
                const client = new Client();
                const captured = () => { class Client {}; client.send(); };
                return captured;
            }
        "#,
        )]);
        for owner in ["outer", "constructed", "annotated", "original"] {
            assert!(
                defs[owner].calls.is_empty(),
                "{owner}: {:?}",
                defs[owner].calls
            );
        }
        assert_eq!(callee_names(&defs, "captured"), ["Client.send"]);
    }

    #[test]
    fn empty_local_declarations_do_not_borrow_outer_members() {
        let (_dir, defs) = scan(&[
            ("client.ts", "export class Imported { static send() {} }"),
            (
                "app.ts",
                r#"
                import { Imported } from "./client";
                class Client { static send() {} }
                export function outer() {
                    const objectShadow = () => { const Client = {}; Client.send(); };
                    const classShadow = () => { class Imported {} Imported.send(); };
                    return [objectShadow, classShadow];
                }
            "#,
            ),
        ]);
        for owner in ["outer", "objectShadow", "classShadow"] {
            assert!(defs[owner].calls.is_empty(), "{owner}");
        }
    }

    #[test]
    fn anonymous_captures_and_optional_calls_use_their_own_receiver_bindings() {
        let (_dir, defs) = scan(&[(
            "app.ts",
            r#"
            class Client { send() {} }
            export function outer() {
                const client = new Client();
                const nested = () => [() => client.send?.(), (client) => client.send()];
                return nested;
            }
        "#,
        )]);
        assert!(defs["outer"].calls.is_empty());
        assert_eq!(callee_names(&defs, "nested"), ["Client.send"]);
    }

    #[test]
    fn captured_package_origins_resolve_without_sibling_or_parameter_leaks() {
        let (_dir, defs) = scan_origin(
            &[],
            r#"
            import { runClientManager } from "@fixture/core/v2";
            export function outer() {
                const client = runClientManager.clientOrThrow();
                const captured = () => client.subscribeToRun("id");
                const aliased = () => { const alias = client; alias.subscribeToRun("id"); };
                const unknown = (client) => client.subscribeToRun("id");
                const destructured = ({ client }) => client.subscribeToRun("id");
                const local = () => { const { client } = source; client.subscribeToRun("id"); };
                const sibling = () => { const client = other(); client.subscribeToRun("id"); };
                const managerShadow = (runClientManager) => {
                    const client = runClientManager.clientOrThrow();
                    client.subscribeToRun("id");
                };
                return [captured, aliased, unknown, destructured, local, sibling, managerShadow];
            }
        "#,
        );
        assert_eq!(
            callee_names(&defs, "outer"),
            ["runClientManager.clientOrThrow"]
        );
        for owner in ["captured", "aliased"] {
            assert_eq!(
                callee_names(&defs, owner),
                ["RunClient.subscribeToRun"],
                "{owner}"
            );
        }
        for owner in [
            "unknown",
            "destructured",
            "local",
            "sibling",
            "managerShadow",
        ] {
            assert!(
                defs[owner].calls.is_empty(),
                "{owner}: {:?}",
                defs[owner].calls
            );
        }
    }

    /// A function called several times is one edge, reported at its first
    /// call site.
    #[test]
    fn repeated_calls_collapse_to_one_edge() {
        let (_dir, defs) = scan(&[(
            "app.ts",
            "function helper(n: number) {\n  return n + 1;\n}\n\
             export function useHelper(n: number) {\n  const a = helper(n);\n  const b = helper(a);\n  return a + b;\n}\n",
        )]);

        let calls = &defs["useHelper"].calls;
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].call_site_line, 5);
    }

    /// Optional calls (`obj?.method()`) are real calls.
    #[test]
    fn optional_calls_are_collected() {
        let (_dir, defs) = scan(&[(
            "app.ts",
            "export class Runner {\n\
             \x20 start(flag: boolean) {\n    const ready = flag === true;\n    return this.finish?.(ready);\n  }\n\
             \x20 finish(ready: boolean) {\n    const done = ready;\n    return done;\n  }\n}\n",
        )]);

        assert_eq!(
            callee_names(&defs, "Runner.start"),
            vec!["Runner.finish".to_string()]
        );
    }

    /// Direct recursion is not a dependency edge.
    #[test]
    fn self_recursion_is_not_an_edge() {
        let (_dir, defs) = scan(&[(
            "app.ts",
            "export function countdown(n: number): number {\n  if (n <= 0) {\n    return 0;\n  }\n  return countdown(n - 1);\n}\n",
        )]);

        assert!(callee_names(&defs, "countdown").is_empty());
    }

    /// carrick#776: the receiver is an INSTANCE, and the class it is an
    /// instance of is stated by the parameter's own type annotation. The class
    /// is published by a sibling WORKSPACE package under a manifest subpath,
    /// and that package is not in the scanned service's file list at all.
    #[test]
    fn a_typed_receiver_resolves_through_a_workspace_subpath() {
        let (dir, defs) = scan_service(
            &[
                (
                    "package.json",
                    r#"{"name":"root","private":true,"workspaces":["packages/*"]}"#,
                ),
                (
                    "packages/core/package.json",
                    r#"{"name":"@fixture/core","exports":{"./v2":{"import":{"@fixture/source":"./src/v2/index.ts","default":"./dist/v2/index.js"}}}}"#,
                ),
                (
                    "packages/core/src/v2/index.ts",
                    "export * from \"./client.js\";\n",
                ),
                (
                    "packages/core/src/v2/client.ts",
                    "export class RunClient {\n  subscribeToRun(id: string) {\n    return id;\n  }\n}\n",
                ),
                (
                    "packages/app/package.json",
                    r#"{"name":"@fixture/app","dependencies":{"@fixture/core":"workspace:*"}}"#,
                ),
                (
                    "packages/app/src/reader.ts",
                    "import type { RunClient } from \"@fixture/core/v2\";\n\
                     export function readRun(id: string, client: RunClient) {\n  \
                     return client.subscribeToRun(id);\n}\n",
                ),
            ],
            "packages/app",
        );

        assert_eq!(callee_names(&defs, "readRun"), ["RunClient.subscribeToRun"]);
        assert!(
            callee_files(&defs, "readRun")[0].ends_with("packages/core/src/v2/client.ts"),
            "the edge must point at the sibling package's source, not its build output: {:?}",
            callee_files(&defs, "readRun")
        );
        drop(dir);
    }

    /// A receiver constructed on the spot states its class as flatly as an
    /// annotation does.
    #[test]
    fn a_constructed_receiver_resolves_to_its_class() {
        let (dir, defs) = scan(&[
            (
                "client.ts",
                "export class RunClient {\n  fetchStream(id: string) {\n    return id;\n  }\n}\n",
            ),
            (
                "reader.ts",
                "import { RunClient } from \"./client\";\n\
                 export function readStream(id: string) {\n  \
                 const client = new RunClient();\n  \
                 return client.fetchStream(id);\n}\n",
            ),
        ]);

        assert_eq!(callee_names(&defs, "readStream"), ["RunClient.fetchStream"]);
        drop(dir);
    }

    /// An imported module-scope instance resolves to the class its module
    /// constructs it from (carrick#1147): through a relative import, through
    /// a `@/` alias and a barrel, and when the class is itself imported into
    /// the module that constructs it.
    #[test]
    fn an_imported_singleton_instance_resolves_to_its_class() {
        let (dir, defs) = scan(&[
            (
                "tsconfig.json",
                "{ \"compilerOptions\": { \"paths\": { \"@/*\": [\"./src/*\"] } } }\n",
            ),
            (
                "src/auth/token.service.ts",
                "export class TokenService {\n  issue(id: string) {\n    return id;\n  }\n}\n",
            ),
            (
                "src/auth/tokens.ts",
                "import { TokenService } from \"./token.service\";\n\
                 export const tokens = new TokenService();\n",
            ),
            (
                "src/auth/index.ts",
                "export { tokens } from \"./tokens\";\n",
            ),
            (
                "src/mail/mailer.ts",
                "class Mailer {\n  send(to: string) {\n    return to;\n  }\n}\n\
                 export const mailer = new Mailer();\n",
            ),
            (
                "src/login.ts",
                "import { tokens } from \"./auth/tokens\";\n\
                 import { mailer } from \"@/mail/mailer\";\n\
                 export function login(id: string) {\n  mailer.send(id);\n  return tokens.issue(id);\n}\n",
            ),
            (
                "src/refresh.ts",
                "import { tokens as issuer } from \"@/auth\";\n\
                 export const refresh = (id: string) => issuer.issue(id);\n",
            ),
        ]);

        assert_eq!(
            callee_names(&defs, "login"),
            ["Mailer.send", "TokenService.issue"]
        );
        let files = callee_files(&defs, "login");
        assert!(files[0].ends_with("src/mail/mailer.ts"), "{files:?}");
        assert!(files[1].ends_with("src/auth/token.service.ts"), "{files:?}");
        assert_eq!(callee_names(&defs, "refresh"), ["TokenService.issue"]);
        drop(dir);
    }

    /// An annotated module-scope binding states its class as a construction
    /// does, and an anonymous `export default new X()` resolves through a
    /// default import.
    #[test]
    fn an_annotated_or_default_exported_instance_resolves_to_its_class() {
        let (dir, defs) = scan(&[
            (
                "src/jobs/cache.ts",
                "export class CacheStore {\n  read(key: string) {\n    return key;\n  }\n}\n\
                 function createCache(): CacheStore {\n  return new CacheStore();\n}\n\
                 export const cache: CacheStore = createCache();\n",
            ),
            (
                "src/jobs/queue.ts",
                "export class JobQueue {\n  push(job: string) {\n    return job;\n  }\n}\n\
                 export default new JobQueue();\n",
            ),
            (
                "src/jobs/worker.ts",
                "import { cache } from \"./cache\";\n\
                 import queue from \"./queue\";\n\
                 export function work(key: string) {\n  queue.push(key);\n  return cache.read(key);\n}\n",
            ),
        ]);

        assert_eq!(
            callee_names(&defs, "work"),
            ["CacheStore.read", "JobQueue.push"]
        );
        drop(dir);
    }

    /// A member call through a default import of an anonymous `export default
    /// { … }` reaches the member, which is keyed `default.<member>`: the
    /// importer's own local name is not the key (carrick#2396). A default
    /// import of a named const object reaches it under the declared name.
    #[test]
    fn a_member_of_a_default_exported_object_resolves_through_the_import() {
        let (dir, defs) = scan(&[
            (
                "src/worker.ts",
                "export default {\n  async fetch(request: Request) {\n    return request;\n  },\n};\n",
            ),
            (
                "src/bound.ts",
                "const handler = {\n  handle(request: Request) {\n    return request;\n  },\n};\n\
                 export default handler;\n",
            ),
            (
                "src/probe.ts",
                "import worker from \"./worker\";\n\
                 import bound from \"./bound\";\n\
                 export function probe(request: Request) {\n  bound.handle(request);\n  return worker.fetch(request);\n}\n",
            ),
        ]);

        assert_eq!(
            callee_names(&defs, "probe"),
            ["default.fetch", "handler.handle"]
        );
        drop(dir);
    }

    /// A module-scope singleton published by a sibling workspace package that
    /// is not in the scanned service: the declaring module and the module it
    /// imports the class from are both read on demand.
    #[test]
    fn a_singleton_in_a_sibling_workspace_package_resolves() {
        let (dir, defs) = scan_service(
            &[
                (
                    "package.json",
                    r#"{"name":"root","private":true,"workspaces":["packages/*"]}"#,
                ),
                (
                    "packages/core/package.json",
                    r#"{"name":"@fixture/core","exports":{".":"./src/index.ts"}}"#,
                ),
                (
                    "packages/core/src/index.ts",
                    "export { ledger } from \"./ledger.instance\";\n",
                ),
                (
                    "packages/core/src/ledger.ts",
                    "export class Ledger {\n  post(entry: string) {\n    return entry;\n  }\n}\n",
                ),
                (
                    "packages/core/src/ledger.instance.ts",
                    "import { Ledger } from \"./ledger\";\n\
                     export const ledger = new Ledger();\n",
                ),
                (
                    "packages/app/package.json",
                    r#"{"name":"@fixture/app","dependencies":{"@fixture/core":"workspace:*"}}"#,
                ),
                (
                    "packages/app/src/billing.ts",
                    "import { ledger } from \"@fixture/core\";\n\
                     export function bill(entry: string) {\n  return ledger.post(entry);\n}\n",
                ),
            ],
            "packages/app",
        );

        assert_eq!(callee_names(&defs, "bill"), ["Ledger.post"]);
        assert!(callee_files(&defs, "bill")[0].ends_with("packages/core/src/ledger.ts"));
        drop(dir);
    }

    /// What a module does NOT state resolves to nothing: a factory's
    /// unannotated result, a same-named binding inside a function, an
    /// instance of a class this repo does not declare, and a name bound to
    /// two classes at module scope.
    #[test]
    fn an_instance_its_module_states_no_class_for_resolves_to_nothing() {
        let (dir, defs) = scan(&[
            (
                "src/reports/service.ts",
                "export class ReportService {\n  build(id: string) {\n    return id;\n  }\n}\n\
                 export class AuditService {\n  build(id: string) {\n    return id;\n  }\n}\n\
                 function makeReports() {\n  const reports = new ReportService();\n  return reports;\n}\n\
                 export const reports = makeReports();\n\
                 export const registry = new Map<string, string>();\n\
                 export var contested = new ReportService();\n\
                 export var contested = new AuditService();\n",
            ),
            (
                "src/reports/reader.ts",
                "import { reports, registry, contested } from \"./service\";\n\
                 export function read(id: string) {\n  \
                 registry.get(id);\n  contested.build(id);\n  return reports.build(id);\n}\n",
            ),
        ]);

        assert!(
            callee_names(&defs, "read").is_empty(),
            "{:?}",
            callee_names(&defs, "read")
        );
        drop(dir);
    }

    /// A receiver bound from a factory call takes the class the factory's
    /// declaration states (carrick#1146), and the class name is read in the
    /// module that writes it: two files each declare a `Client`, and each
    /// factory reaches its own.
    #[test]
    fn a_factory_bound_receiver_resolves_to_the_class_its_factory_states() {
        let (dir, defs) = scan(&[
            (
                "src/runs/client.ts",
                "export class Client {\n  get(id: string) {\n    return id;\n  }\n}\n",
            ),
            (
                "src/runs/factory.ts",
                "import { Client } from \"./client\";\n\
                 export function createRuns(): Client {\n  return new Client();\n}\n",
            ),
            (
                "src/mail/client.ts",
                "export class Client {\n  get(id: string) {\n    return id;\n  }\n}\n\
                 export const createMail = () => new Client();\n\
                 export const mail = createMail();\n",
            ),
            (
                "src/read.ts",
                "import { createRuns } from \"./runs/factory\";\n\
                 import { createMail, mail } from \"./mail/client\";\n\
                 export function readRun(id: string) {\n  \
                 const runs = createRuns();\n  return runs.get(id);\n}\n\
                 export function readMail(id: string) {\n  \
                 const client = createMail();\n  return client.get(id);\n}\n\
                 export function readShared(id: string) {\n  return mail.get(id);\n}\n",
            ),
        ]);

        let run = callee_names(&defs, "readRun");
        assert_eq!(run, ["Client.get", "createRuns"]);
        let files = callee_files(&defs, "readRun");
        assert!(files[0].ends_with("src/runs/client.ts"), "{files:?}");

        let files = callee_files(&defs, "readMail");
        assert_eq!(
            callee_names(&defs, "readMail"),
            ["Client.get", "createMail"]
        );
        assert!(files[0].ends_with("src/mail/client.ts"), "{files:?}");

        // An imported module-scope binding its module initialises from a
        // factory call.
        let files = callee_files(&defs, "readShared");
        assert_eq!(callee_names(&defs, "readShared"), ["Client.get"]);
        assert!(files[0].ends_with("src/mail/client.ts"), "{files:?}");
        drop(dir);
    }

    /// A name the file states nothing about still resolves to nothing, and a
    /// name bound to two classes in one scope resolves to neither.
    #[test]
    fn an_undeclared_or_contested_receiver_resolves_to_nothing() {
        let (dir, defs) = scan(&[
            (
                "client.ts",
                "export class RunClient {\n  subscribeToRun(id: string) {\n    return id;\n  }\n}\n\
                 export class BatchClient {\n  subscribeToRun(id: string) {\n    return id;\n  }\n}\n",
            ),
            (
                "reader.ts",
                "import { RunClient, BatchClient } from \"./client\";\n\
                 export function readUnbound(id: string, client) {\n  \
                 return client.subscribeToRun(id);\n}\n\
                 export function readContested(id: string, client: RunClient) {\n  \
                 const inner = (client: BatchClient) => client.subscribeToRun(id);\n  \
                 return inner;\n}\n",
            ),
        ]);

        assert!(callee_names(&defs, "readUnbound").is_empty());
        assert!(callee_names(&defs, "readContested").is_empty());
        drop(dir);
    }

    /// An EXTERNAL package has no source in this repo, so a receiver typed by
    /// one produces no edge however plainly the file names the class.
    #[test]
    fn a_receiver_typed_by_an_external_package_resolves_to_nothing() {
        let (dir, defs) = scan_service(
            &[
                (
                    "package.json",
                    r#"{"name":"root","private":true,"workspaces":["packages/*"]}"#,
                ),
                (
                    "packages/app/package.json",
                    r#"{"name":"@fixture/app","dependencies":{"vendor-runs":"^1.0.0"}}"#,
                ),
                (
                    "packages/app/src/reader.ts",
                    "import type { VendorClient } from \"vendor-runs\";\n\
                     export function readRun(id: string, client: VendorClient) {\n  \
                     return client.subscribeToRun(id);\n}\n",
                ),
            ],
            "packages/app",
        );

        assert!(callee_names(&defs, "readRun").is_empty());
        drop(dir);
    }

    /// A bare call into a sibling workspace package resolves too: the gap was
    /// the specifier, not the call shape.
    #[test]
    fn a_bare_call_resolves_through_a_workspace_package_name() {
        let (dir, defs) = scan_service(
            &[
                (
                    "package.json",
                    r#"{"name":"root","private":true,"workspaces":["packages/*"]}"#,
                ),
                (
                    "packages/core/package.json",
                    r#"{"name":"@fixture/core","main":"./src/index.ts"}"#,
                ),
                (
                    "packages/core/src/index.ts",
                    "export function formatRun(id: string) {\n  return id;\n}\n",
                ),
                (
                    "packages/app/package.json",
                    r#"{"name":"@fixture/app","dependencies":{"@fixture/core":"workspace:*"}}"#,
                ),
                (
                    "packages/app/src/reader.ts",
                    "import { formatRun } from \"@fixture/core\";\n\
                     export function readRun(id: string) {\n  return formatRun(id);\n}\n",
                ),
            ],
            "packages/app",
        );

        assert_eq!(callee_names(&defs, "readRun"), ["formatRun"]);
        drop(dir);
    }

    /// `this.field.member()` inside a class: the class body declares the
    /// field, through a constructor parameter property, and the class it names
    /// is published by a sibling workspace package (carrick#782).
    #[test]
    fn a_this_field_receiver_resolves_through_the_class_body() {
        let (dir, defs) = scan_service(
            &[
                (
                    "package.json",
                    r#"{"name":"root","private":true,"workspaces":["packages/*"]}"#,
                ),
                (
                    "packages/core/package.json",
                    r#"{"name":"@fixture/core","exports":{"./v2":"./src/v2/client.ts"}}"#,
                ),
                (
                    "packages/core/src/v2/client.ts",
                    "export class RunClient {\n  fetchStream(id: string) {\n    return id;\n  }\n}\n",
                ),
                (
                    "packages/app/package.json",
                    r#"{"name":"@fixture/app","dependencies":{"@fixture/core":"workspace:*"}}"#,
                ),
                (
                    "packages/app/src/manager.ts",
                    "import type { RunClient } from \"@fixture/core/v2\";\n\
                     export class RunMetadataManager {\n  \
                     constructor(private readonly apiClient: RunClient) {}\n  \
                     read(id: string) {\n    \
                     return this.apiClient.fetchStream(id);\n  }\n}\n",
                ),
            ],
            "packages/app",
        );

        assert_eq!(
            callee_names(&defs, "RunMetadataManager.read"),
            ["RunClient.fetchStream"]
        );
        assert!(
            callee_files(&defs, "RunMetadataManager.read")[0]
                .ends_with("packages/core/src/v2/client.ts"),
            "the edge must point at the sibling package's source: {:?}",
            callee_files(&defs, "RunMetadataManager.read")
        );
        drop(dir);
    }

    /// An annotated property declares the field just as a parameter property
    /// does, a private one is reached under its `#` key, and a non-null
    /// assertion on the receiver is unwrapped rather than dropped.
    #[test]
    fn an_annotated_property_and_a_private_one_both_resolve() {
        let (dir, defs) = scan(&[
            (
                "client.ts",
                "export class RunClient {\n  fetchStream(id: string) {\n    return id;\n  }\n}\n",
            ),
            (
                "manager.ts",
                "import type { RunClient } from \"./client\";\n\
                 export class Manager {\n  \
                 private client: RunClient;\n  \
                 #backup: RunClient;\n  \
                 read(id: string) {\n    \
                 return this.client.fetchStream(id);\n  }\n  \
                 readBackup(id: string) {\n    \
                 return this.#backup.fetchStream(id);\n  }\n  \
                 readAsserted(id: string) {\n    \
                 return this.client!.fetchStream(id);\n  }\n}\n",
            ),
        ]);

        assert_eq!(
            callee_names(&defs, "Manager.read"),
            ["RunClient.fetchStream"]
        );
        assert_eq!(
            callee_names(&defs, "Manager.readBackup"),
            ["RunClient.fetchStream"]
        );
        assert_eq!(
            callee_names(&defs, "Manager.readAsserted"),
            ["RunClient.fetchStream"]
        );
        drop(dir);
    }

    /// The negatives this shape must keep: a field the class body leaves
    /// unannotated states nothing however it is initialised, a chain one level
    /// deeper is not read at all, and a `this` inside a nested class is that
    /// class's `this`, not the outer one's.
    #[test]
    fn an_unannotated_field_and_a_deeper_chain_resolve_to_nothing() {
        let (dir, defs) = scan(&[
            (
                "client.ts",
                "export class RunClient {\n  fetchStream(id: string) {\n    return id;\n  }\n}\n",
            ),
            (
                "manager.ts",
                "import { RunClient } from \"./client\";\n\
                 export class Manager {\n  \
                 client = new RunClient();\n  \
                 deps: Deps;\n  \
                 readUnannotated(id: string) {\n    \
                 return this.client.fetchStream(id);\n  }\n  \
                 readDeeper(id: string) {\n    \
                 return this.deps.client.fetchStream(id);\n  }\n}\n",
            ),
        ]);

        assert!(callee_names(&defs, "Manager.readUnannotated").is_empty());
        assert!(callee_names(&defs, "Manager.readDeeper").is_empty());
        drop(dir);
    }

    /// The workspace a package-surface origin test needs: a core package
    /// publishing a client and the manager that hands one over, plus an app
    /// that imports the manager BY NAME and never names the client's class.
    fn origin_workspace(extra_core: &[(&str, &str)], reader: &str) -> Vec<(String, String)> {
        let mut files: Vec<(String, String)> = vec![
            (
                "package.json".into(),
                r#"{"name":"root","private":true,"workspaces":["packages/*"]}"#.into(),
            ),
            (
                "packages/core/package.json".into(),
                r#"{"name":"@fixture/core","exports":{"./v2":"./src/v2/index.ts"}}"#.into(),
            ),
            (
                "packages/core/src/v2/index.ts".into(),
                "export * from \"./client.js\";\n\
                 export * from \"./manager.js\";\n\
                 export * from \"./batch.js\";\n\
                 export * from \"./mirror.js\";\n"
                    .into(),
            ),
            (
                "packages/core/src/v2/client.ts".into(),
                "export class RunClient {\n  subscribeToRun(id: string) {\n    return id;\n  }\n}\n"
                    .into(),
            ),
            (
                "packages/core/src/v2/manager.ts".into(),
                "import { RunClient } from \"./client.js\";\n\
                 export const runClientManager = {\n  \
                 clientOrThrow(): RunClient {\n    return new RunClient();\n  },\n};\n"
                    .into(),
            ),
            (
                "packages/core/src/v2/batch.ts".into(),
                "export class BatchClient {\n  runBatch(id: string) {\n    return id;\n  }\n}\n"
                    .into(),
            ),
            (
                "packages/app/package.json".into(),
                r#"{"name":"@fixture/app","dependencies":{"@fixture/core":"workspace:*","vendor-runs":"^1.0.0"}}"#
                    .into(),
            ),
            ("packages/app/src/reader.ts".into(), reader.into()),
        ];
        for (name, source) in extra_core {
            files.push(((*name).into(), (*source).into()));
        }
        files
    }

    /// Run a scan over `origin_workspace`, scoped to the app service.
    fn scan_origin(
        extra_core: &[(&str, &str)],
        reader: &str,
    ) -> (TempDir, HashMap<String, FunctionDefinition>) {
        let owned = origin_workspace(extra_core, reader);
        let files: Vec<(&str, &str)> = owned
            .iter()
            .map(|(name, source)| (name.as_str(), source.as_str()))
            .collect();
        scan_service(&files, "packages/app")
    }

    /// The file states no class for the receiver — only that its value came out
    /// of a binding imported from a workspace package. Exactly one class in
    /// that package's surface declares the member, so the edge is answerable
    /// (carrick#781).
    #[test]
    fn an_origin_receiver_resolves_a_member_one_class_declares() {
        let (dir, defs) = scan_origin(
            &[],
            "import { runClientManager } from \"@fixture/core/v2\";\n\
             export function readRun(id: string) {\n  \
             const client = runClientManager.clientOrThrow();\n  \
             return client.subscribeToRun(id);\n}\n",
        );

        // `runClientManager.clientOrThrow` is itself an indexed definition
        // since carrick#830 — the manager is an exported object literal — so it
        // is a resolved callee here. What this test is about is the member
        // called on the RECEIVER it returns.
        assert_eq!(
            callee_names(&defs, "readRun"),
            ["RunClient.subscribeToRun", "runClientManager.clientOrThrow"]
        );
        assert!(
            callee_files(&defs, "readRun")[0].ends_with("packages/core/src/v2/client.ts"),
            "{:?}",
            callee_files(&defs, "readRun")
        );
        drop(dir);
    }

    /// Two classes in one surface declaring the member make the join
    /// ambiguous, and an ambiguous origin answers nothing rather than picking.
    #[test]
    fn an_origin_receiver_drops_a_member_two_classes_declare() {
        let (dir, defs) = scan_origin(
            &[(
                "packages/core/src/v2/mirror.ts",
                "export class MirrorClient {\n  subscribeToRun(id: string) {\n    return id;\n  }\n}\n",
            )],
            "import { runClientManager } from \"@fixture/core/v2\";\n\
             export function readRun(id: string) {\n  \
             const client = runClientManager.clientOrThrow();\n  \
             return client.subscribeToRun(id);\n}\n",
        );

        // `runClientManager.clientOrThrow` is itself an indexed definition
        // since carrick#830 — the manager is an exported object literal — so it
        // is a resolved callee here. What this test is about is the member
        // called on the RECEIVER it returns.
        assert_eq!(
            callee_names(&defs, "readRun"),
            ["runClientManager.clientOrThrow"],
            "the ambiguous member on the receiver answers nothing"
        );
        drop(dir);
    }

    /// A DECLARED class settles the question either way: a type this repo has
    /// no source for resolves to nothing rather than falling through to the
    /// origin inference.
    #[test]
    fn a_declared_external_class_does_not_fall_through_to_the_origin() {
        let (dir, defs) = scan_origin(
            &[],
            "import type { VendorClient } from \"vendor-runs\";\n\
             import { runClientManager } from \"@fixture/core/v2\";\n\
             export function readRun(id: string) {\n  \
             const client: VendorClient = runClientManager.clientOrThrow();\n  \
             return client.subscribeToRun(id);\n}\n",
        );

        // `runClientManager.clientOrThrow` is itself an indexed definition
        // since carrick#830 — the manager is an exported object literal — so it
        // is a resolved callee here. What this test is about is the member
        // called on the RECEIVER it returns.
        assert_eq!(
            callee_names(&defs, "readRun"),
            ["runClientManager.clientOrThrow"],
            "a type this repo has no source for answers nothing"
        );
        drop(dir);
    }

    /// An origin in an EXTERNAL package reaches no modules, so its surface is
    /// empty and answers nothing.
    #[test]
    fn an_origin_in_an_external_package_resolves_to_nothing() {
        let (dir, defs) = scan_origin(
            &[],
            "import { vendorManager } from \"vendor-runs\";\n\
             export function readRun(id: string) {\n  \
             const client = vendorManager.clientOrThrow();\n  \
             return client.subscribeToRun(id);\n}\n",
        );

        assert!(callee_names(&defs, "readRun").is_empty());
        drop(dir);
    }

    /// Origins are scoped per FUNCTION: a file that binds `client` from a
    /// workspace package in one helper and takes it as a parameter in another
    /// states two different things, and a module-wide table would drop both.
    #[test]
    fn an_origin_in_one_function_does_not_contest_another() {
        let (dir, defs) = scan_origin(
            &[],
            "import { runClientManager } from \"@fixture/core/v2\";\n\
             export function readRun(id: string) {\n  \
             const client = runClientManager.clientOrThrow();\n  \
             return client.subscribeToRun(id);\n}\n\
             export function readOther(id: string, client) {\n  \
             return client.subscribeToRun(id);\n}\n",
        );

        // `runClientManager.clientOrThrow` is itself an indexed definition
        // since carrick#830 — the manager is an exported object literal — so it
        // is a resolved callee here. What this test is about is the member
        // called on the RECEIVER it returns.
        assert_eq!(
            callee_names(&defs, "readRun"),
            ["RunClient.subscribeToRun", "runClientManager.clientOrThrow"]
        );
        // A parameter shadows the module scope and carries no origin of its own.
        assert!(callee_names(&defs, "readOther").is_empty());
        drop(dir);
    }

    /// A nested parameter introduces a separate binding with no package origin.
    #[test]
    fn a_nested_parameter_shadows_an_origin() {
        let (dir, defs) = scan_origin(
            &[],
            "import type { VendorClient } from \"vendor-runs\";\n\
             import { runClientManager } from \"@fixture/core/v2\";\n\
             export function readContested(id: string) {\n  \
             const client = runClientManager.clientOrThrow();\n  \
             const inner = (client: VendorClient) => client.subscribeToRun(id);\n  \
             return inner;\n}\n",
        );

        // `runClientManager.clientOrThrow` is itself an indexed definition
        // since carrick#830 — the manager is an exported object literal — so it
        // is a resolved callee here. What this test is about is the member
        // called on the RECEIVER it returns.
        assert_eq!(
            callee_names(&defs, "readContested"),
            ["runClientManager.clientOrThrow"],
            "the shadowed receiver answers nothing"
        );
        assert!(callee_names(&defs, "inner").is_empty());
        drop(dir);
    }

    /// A field of the OUTER class is not in scope for a class declared inside
    /// a method: `this` there is the inner class's.
    #[test]
    fn a_this_field_inside_a_nested_class_resolves_to_nothing() {
        let (dir, defs) = scan(&[
            (
                "client.ts",
                "export class RunClient {\n  fetchStream(id: string) {\n    return id;\n  }\n}\n",
            ),
            (
                "manager.ts",
                "import type { RunClient } from \"./client\";\n\
                 export class Manager {\n  \
                 private client: RunClient;\n  \
                 read(id: string) {\n    \
                 return class Inner {\n      \
                 run() {\n        \
                 return this.client.fetchStream(id);\n      }\n    };\n  }\n}\n",
            ),
        ]);

        assert!(callee_names(&defs, "Manager.read").is_empty());
        drop(dir);
    }

    /// Every definition key the merged map holds for a file's module scope.
    fn module_scope_keys(defs: &HashMap<String, FunctionDefinition>) -> Vec<String> {
        let mut keys: Vec<String> = defs
            .keys()
            .filter(|key| key.starts_with(crate::visitor::MODULE_SCOPE_KEY))
            .cloned()
            .collect();
        keys.sort();
        keys
    }

    /// A call written at MODULE SCOPE, through a workspace package import —
    /// the shape a service entry point uses for its logger, its clients and
    /// its database handle (carrick#965). It sits inside no function, so
    /// before the file itself became an owner nothing recorded it and
    /// `createLogger` read as having no callers at all.
    #[test]
    fn a_module_scope_call_is_recorded_against_the_file() {
        let (dir, defs) = scan_service(
            &[
                (
                    "package.json",
                    r#"{"name":"root","private":true,"workspaces":["packages/*"]}"#,
                ),
                (
                    "packages/core/package.json",
                    r#"{"name":"@fixture/core","main":"./src/index.ts"}"#,
                ),
                (
                    "packages/core/src/index.ts",
                    "export function createLogger(name: string) {\n  return name;\n}\n",
                ),
                (
                    "packages/app/package.json",
                    r#"{"name":"@fixture/app","dependencies":{"@fixture/core":"workspace:*"}}"#,
                ),
                (
                    "packages/app/src/index.ts",
                    "import { createLogger } from \"@fixture/core\";\n\n\
                     export const logger = createLogger(\"app\");\n",
                ),
            ],
            "packages/app",
        );

        let key = "<module>@packages/app/src/index.ts";
        assert_eq!(module_scope_keys(&defs), [key]);
        assert_eq!(callee_names(&defs, key), ["createLogger"]);
        assert_eq!(defs[key].calls[0].call_site_line, 3);
        assert!(
            callee_files(&defs, key)[0].ends_with("packages/core/src/index.ts"),
            "the edge must point into the sibling package: {:?}",
            callee_files(&defs, key)
        );
        drop(dir);
    }

    /// A JSX element renders the component its name binds, so it is recorded
    /// as a call to it (carrick#1149): imported by name or by default, used
    /// self-closing or with children, from a function component, an arrow
    /// component, a class method, and module scope.
    #[test]
    fn a_jsx_element_is_a_call_to_the_component_it_renders() {
        let (dir, defs) = scan(&[
            (
                "src/components/Badge.tsx",
                "export function Badge(props: { label: string }) {\n  return <span>{props.label}</span>;\n}\n",
            ),
            (
                "src/components/Panel.tsx",
                "export default function Panel(props: { children: unknown }) {\n  return <section>{props.children}</section>;\n}\n",
            ),
            (
                "src/pages/Home.tsx",
                "import { Badge } from \"../components/Badge\";\n\
                 import Panel from \"../components/Panel\";\n\
                 export function Home() {\n  return (\n    <Panel>\n      <Badge label=\"home\" />\n    </Panel>\n  );\n}\n",
            ),
            (
                "src/pages/About.tsx",
                "import { Badge } from \"../components/Badge\";\n\
                 export const About = () => <Badge label=\"about\" />;\n",
            ),
            (
                "src/pages/Legacy.tsx",
                "import { Badge } from \"../components/Badge\";\n\
                 export class Legacy {\n  render() {\n    return <Badge label=\"legacy\" />;\n  }\n}\n",
            ),
            (
                "src/main.tsx",
                "import { Home } from \"./pages/Home\";\n\
                 import { mount } from \"renderer\";\n\
                 mount(<Home />);\n",
            ),
        ]);

        assert_eq!(callee_names(&defs, "Home"), ["Badge", "Panel"]);
        assert_eq!(defs["Home"].calls[1].call_site_line, 5);
        assert!(callee_files(&defs, "Home")[0].ends_with("src/components/Badge.tsx"));
        assert_eq!(callee_names(&defs, "About"), ["Badge"]);
        assert_eq!(callee_names(&defs, "Legacy.render"), ["Badge"]);
        assert_eq!(callee_names(&defs, "<module>@src/main.tsx"), ["Home"]);
        drop(dir);
    }

    /// `<Card.Header />` resolves like `Card.Header()`: through a namespace
    /// import, a local object of components, and `this` in a class.
    #[test]
    fn a_jsx_member_element_resolves_like_a_member_call() {
        let (dir, defs) = scan(&[
            (
                "src/card.tsx",
                "export function Header() {\n  return <h1 />;\n}\n",
            ),
            (
                "src/page.tsx",
                "import * as Card from \"./card\";\n\
                 export const Layout = {\n  Sidebar() {\n    return <nav />;\n  },\n};\n\
                 export function Page() {\n  return (\n    <main>\n      <Card.Header />\n      <Layout.Sidebar />\n    </main>\n  );\n}\n\
                 export class Table {\n  Row() {\n    return <tr />;\n  }\n  render() {\n    return <this.Row />;\n  }\n}\n",
            ),
        ]);

        assert_eq!(callee_names(&defs, "Page"), ["Header", "Layout.Sidebar"]);
        assert_eq!(callee_names(&defs, "Table.render"), ["Table.Row"]);
        drop(dir);
    }

    /// An intrinsic element names no binding, whatever is in scope under the
    /// same name: `<header>` is the host element even beside a function called
    /// `header`, and so is a custom element with a `-`. A namespaced name and
    /// a component that resolves to nothing record no edge either.
    #[test]
    fn an_intrinsic_jsx_element_is_never_a_call() {
        let (dir, defs) = scan(&[(
            "src/shell.jsx",
            "function header() {\n  return null;\n}\n\
             export function Shell() {\n  return (\n    <div>\n      <header />\n      <my-widget />\n      <svg:rect />\n      <Unknown />\n    </div>\n  );\n}\n",
        )]);

        assert!(
            callee_names(&defs, "Shell").is_empty(),
            "{:?}",
            callee_names(&defs, "Shell")
        );
        drop(dir);
    }

    /// The file is the owner of LAST resort. A call inside a function belongs
    /// to that function and must not be recorded twice, and a file whose calls
    /// all have a function around them gets no row of its own.
    #[test]
    fn a_call_inside_a_function_leaves_the_file_no_row() {
        let (dir, defs) = scan(&[
            ("helper.ts", "export function helper() {\n  return 1;\n}\n"),
            (
                "app.ts",
                "import { helper } from \"./helper\";\n\
                 export function run() {\n  return helper();\n}\n",
            ),
        ]);

        assert_eq!(callee_names(&defs, "run"), ["helper"]);
        assert!(
            module_scope_keys(&defs).is_empty(),
            "no file owns a call here: {:?}",
            module_scope_keys(&defs)
        );
        drop(dir);
    }

    /// A module-scope call inside a construct that carries no definition row —
    /// an anonymous IIFE — has no function to belong to either, so the file
    /// keeps it, once.
    #[test]
    fn a_module_scope_iife_leaves_its_calls_with_the_file() {
        let (dir, defs) = scan(&[
            ("helper.ts", "export function helper() {\n  return 1;\n}\n"),
            (
                "boot.ts",
                "import { helper } from \"./helper\";\n\
                 (() => {\n  helper();\n})();\n",
            ),
        ]);

        let key = "<module>@boot.ts";
        assert_eq!(module_scope_keys(&defs), [key]);
        assert_eq!(callee_names(&defs, key), ["helper"]);
        drop(dir);
    }

    /// Module-scope calls that resolve to nothing — an external package, a
    /// global — leave no row behind: a file-level owner holding an empty list
    /// states nothing.
    #[test]
    fn module_scope_calls_that_resolve_to_nothing_leave_no_row() {
        let (dir, defs) = scan(&[
            ("package.json", r#"{"name":"root"}"#),
            (
                "index.ts",
                "import express from \"express\";\n\
                 export const app = express();\n\
                 console.log(\"listening\");\n",
            ),
        ]);

        assert!(
            module_scope_keys(&defs).is_empty(),
            "nothing resolved, so nothing should be recorded: {:?}",
            module_scope_keys(&defs)
        );
        drop(dir);
    }

    /// Two files calling at module scope keep one row each, and the key says
    /// which file it is — the module key is always qualified, however many
    /// files have one.
    #[test]
    fn each_file_owns_its_own_module_scope_row() {
        let (dir, defs) = scan(&[
            (
                "helper.ts",
                "export function helper() {\n  return 1;\n}\n\
                 export function other() {\n  return 2;\n}\n",
            ),
            (
                "first.ts",
                "import { helper } from \"./helper\";\nexport const a = helper();\n",
            ),
            (
                "second.ts",
                "import { other } from \"./helper\";\nexport const b = other();\n",
            ),
        ]);

        assert_eq!(
            module_scope_keys(&defs),
            ["<module>@first.ts", "<module>@second.ts"]
        );
        assert_eq!(callee_names(&defs, "<module>@first.ts"), ["helper"]);
        assert_eq!(callee_names(&defs, "<module>@second.ts"), ["other"]);
        drop(dir);
    }
}
