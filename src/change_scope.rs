//! Which services a `--changed-only` scan analyses, and which it carries
//! (carrick#2227). Contract: `docs/reference/runner.md`.
//!
//! A carried service is not analysed: its stored generation stands in for it
//! in the run, exactly as a held-back service's does. A service is carried
//! only when nothing it reads has changed since the commit its own stored
//! blob names. What it reads (its [`ServiceInputs`]) is computed on the tree
//! being scanned: its roots, the transitive closure of its imports as the
//! scanner's own resolver reads them, the workspace packages that closure
//! enters, its tsconfig's `extends` chain and the directories that config
//! includes, its manifest and its declared GraphQL schemas. A service's inputs
//! at its stored commit can differ from these only when one of its own files
//! changed, which already counts as a change.
//!
//! When carrick.json names no `tsconfig` for a service, its tsconfig is the
//! nearest `tsconfig.json` at or above its directory.
//!
//! [`decide`] is the rule, over a stored blob, this run's config, the paths
//! changed since that blob's commit and the service's inputs. [`plan`] runs it
//! for every service of a scan and logs each answer.

use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Instant;

use tracing::{debug, info};

use crate::cloud_storage::CloudRepoData;
use crate::config::Config;
use crate::dependency_move::{DependencyMove, DependencyReach, dependency_move, loaded_packages};
use crate::git_state::{ChangedPath, Hunk};
use crate::graphql::CatalogueReading;

/// What `--changed-only` together with `--no-cache` is told: a usage error.
pub const NO_CACHE_CONFLICT: &str =
    "--changed-only cannot be combined with --no-cache, which re-analyses every service.";

/// The `close-scan` reason of a `--changed-only` run that writes nothing.
pub const NO_CHANGE_REASON: &str = "no_change";

static REQUESTED: AtomicBool = AtomicBool::new(false);

/// Record `--changed-only` for the run.
pub fn request() {
    REQUESTED.store(true, Ordering::SeqCst);
}

/// Set or clear `--changed-only` for the scans that follow in this process.
/// Only tests call it: they scan one pull request as the runner does, with
/// `--changed-only`, beside scans that run without it.
#[doc(hidden)]
pub fn set_requested(on: bool) {
    REQUESTED.store(on, Ordering::SeqCst);
}

/// Whether this run was told `--changed-only`.
pub fn requested() -> bool {
    REQUESTED.load(Ordering::SeqCst)
}

/// How many services [`plan`] analysed and carried in this process, in that
/// order. Read by the tests that prove a pull request re-reads only what it
/// changed (F1).
static PLANNED: [AtomicUsize; 2] = [AtomicUsize::new(0), AtomicUsize::new(0)];

pub fn planned_services() -> (usize, usize) {
    (
        PLANNED[0].load(Ordering::SeqCst),
        PLANNED[1].load(Ordering::SeqCst),
    )
}

/// Why a service is analysed rather than carried.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reason {
    NoStored,
    OtherScanner,
    StoredDirty,
    StoredIncomplete,
    ConfigChanged,
    CommitMissing,
    UnresolvedImport,
    ExtendsUnfollowed,
    RepoInputChanged,
    InputsChanged,
    /// A per-edit re-check named this service ([`RECHECK_SERVICES_ENV`]).
    RecheckScope,
}

impl Reason {
    pub fn as_str(self) -> &'static str {
        match self {
            Reason::NoStored => "no_stored",
            Reason::OtherScanner => "other_scanner",
            Reason::StoredDirty => "stored_dirty",
            Reason::StoredIncomplete => "stored_incomplete",
            Reason::ConfigChanged => "config_changed",
            Reason::CommitMissing => "commit_missing",
            Reason::UnresolvedImport => "unresolved_import",
            Reason::ExtendsUnfollowed => "extends_unfollowed",
            Reason::RepoInputChanged => "repo_input_changed",
            Reason::InputsChanged => "inputs_changed",
            Reason::RecheckScope => "recheck_scope",
        }
    }
}

/// What a `--changed-only` scan does with one service.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Scope {
    /// Its stored generation, written at `commit`, stands in for it.
    /// `main_changed`: a pull request's change reaches nothing it reads, but
    /// main changed something it reads between `commit` and the pull
    /// request's base (F1). Its stored generation is then not main at the
    /// base, so no finding naming it is compared with main and its calls are
    /// not typed again from this tree.
    Carried { commit: String, main_changed: bool },
    /// It is analysed as a full scan would, for `reason`.
    Analysed {
        reason: Reason,
        detail: String,
        /// What the plan judged to move nothing this service reads
        /// (carrick#3126): a pull request's type-reach decision keeps reach
        /// through exactly these changes.
        ruled_out: RuledOut,
    },
}

/// The repo-input changes the plan ruled out for one service, so type reach
/// does not judge them a second time.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RuledOut {
    /// The service loads nothing the dependency-only change moved.
    pub dependencies: bool,
    /// Top-relative paths of changed `.gitignore` files that move no
    /// untracked path the service reads.
    pub gitignores: BTreeSet<String>,
}

impl Scope {
    pub fn is_carried(&self) -> bool {
        matches!(self, Scope::Carried { .. })
    }

    fn analysed(reason: Reason, detail: impl Into<String>) -> Self {
        Scope::Analysed {
            reason,
            detail: detail.into(),
            ruled_out: RuledOut::default(),
        }
    }

    fn analysed_ruling(reason: Reason, detail: impl Into<String>, ruled_out: RuledOut) -> Self {
        Scope::Analysed {
            reason,
            detail: detail.into(),
            ruled_out,
        }
    }
}

/// The scanner release and cache format this run writes.
#[derive(Debug, Clone, Copy)]
pub struct ThisRun<'a> {
    pub scanner_version: &'a str,
    pub cache_version: u32,
    /// Whether this run asks the model: only such a run can ask for an
    /// extraction config a stored blob went without.
    pub asks_model: bool,
    /// A pull request run: it reads what it always read, so a stored
    /// "already tried" mark ([`crate::cloud_storage::TriedMark`]) never
    /// carries a service for it.
    pub pr_run: bool,
}

impl ThisRun<'_> {
    /// The build an analysis mark names ([`crate::cloud_storage::TriedOutcome::PassingLoss`]):
    /// the scanner release and cache format, the two things [`stored_gate`]
    /// compares before it carries a stored blob.
    pub fn tried_key(&self) -> String {
        format!(
            "carrick {} cache {}",
            self.scanner_version, self.cache_version
        )
    }

    /// Whether `stored` says this build already analysed its unchanged inputs
    /// for a stored passing loss and lost again, so the loss is carried
    /// (carrick#5784). Never on a pull request run.
    fn already_retried(&self, stored: &CloudRepoData) -> bool {
        !self.pr_run
            && stored.tried_at(
                crate::cloud_storage::TriedOutcome::PassingLoss,
                &self.tried_key(),
            )
    }
}

/// One root a service's walk reads: a directory relative to the repository's
/// top level (`""` for all of it), minus the directories of services nested
/// inside it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Root {
    pub dir: String,
    pub left_out: Vec<String>,
}

/// What one service reads, every path relative to the repository's top level
/// with `/` separators, so it compares with what `git diff` lists.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ServiceInputs {
    pub roots: Vec<Root>,
    /// Files outside the roots that the service reads: its import closure,
    /// its config chain, its manifest, its declared schemas.
    pub files: BTreeSet<String>,
    /// Directories read whole: a workspace package the closure enters, a
    /// directory its tsconfig includes.
    pub dirs: BTreeSet<String>,
    /// Directories where a path appearing or disappearing can change what an
    /// unchanged import resolves to: each holds a closure file, or is where a
    /// relative specifier was looked up.
    pub lookup_dirs: BTreeSet<String>,
    /// Every import nothing accounts for, with what it could resolve to.
    pub unresolved: Vec<UnresolvedImport>,
    /// `extends` values a config it reads could not follow.
    pub unfollowed_extends: Vec<String>,
    /// Changed schema files the repository's schema catalogue gives this
    /// service nothing from ([`catalogue_gives`]): such a file counts only
    /// when it is one of the service's own inputs ([`Self::reads`]). Every
    /// other changed schema file counts as a repo input, so an empty set is
    /// the fail-closed default.
    pub schemas_catalogue_quiet: BTreeSet<String>,
    /// Whether a file in its closure imports a schema file by a specifier
    /// that is not relative. Such an import is not always placed on the
    /// changed path (a bare specifier no resolver places is matched without
    /// its extension), so a service that has one reads every changed schema
    /// file. A relative import is a closure file, or an unresolved path.
    pub imports_schema_files: bool,
}

/// An import the resolver could not follow, and the files it could name.
///
/// It keeps a service from being carried only when a changed path is one of
/// them (carrick#2826): an import that cannot reach a changed file cannot
/// have changed what the service reads. A build-time copy that is not on disk
/// (`./shared/log`) or a package that is not installed is the ordinary case on
/// a checkout nobody built, and it used to analyse every service in the repo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnresolvedImport {
    /// `<file> imports <specifier>`.
    pub at: String,
    pub could_be: CouldBe,
}

/// A specifier or probe path without the extension a source file is written
/// under: `./x.js` names `./x.ts` too.
fn written_base(path: &str) -> &str {
    [".js", ".jsx", ".mjs", ".cjs"]
        .iter()
        .find_map(|ext| path.strip_suffix(ext))
        .unwrap_or(path)
}

/// The repo paths an unresolved import could name, top-relative.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CouldBe {
    /// Nothing narrows it: any change could be it.
    Anything,
    /// A relative specifier, or an internal path with no file: the path
    /// itself, with any extension, or a directory index under it.
    Path(String),
    /// A config mapping whose target is missing and which probed no path:
    /// anything under its root.
    Under(String),
    /// A bare specifier no manifest declares: a file whose path, extension
    /// dropped, ends with it (a `baseUrl` import the resolver missed). A
    /// package changes through its manifest or lockfile, which is a repo
    /// input of every service already, or a dependency-only move the service
    /// loads ([`crate::dependency_move`]).
    Named(String),
}

impl CouldBe {
    fn names(&self, path: &str) -> bool {
        match self {
            CouldBe::Anything => true,
            CouldBe::Path(base) => {
                path == base
                    || path
                        .strip_prefix(base.as_str())
                        .is_some_and(|rest| rest.starts_with('.') || rest.starts_with('/'))
            }
            CouldBe::Under(root) => under(path, root.trim_end_matches('/')),
            CouldBe::Named(specifier) => {
                let stem = path.rsplit_once('.').map_or(path, |(stem, _)| stem);
                let stem = stem.strip_suffix("/index").unwrap_or(stem);
                stem == specifier || stem.ends_with(&format!("/{specifier}"))
            }
        }
    }
}

/// Says whether a changed test source moves nothing a scan reads: an edited
/// one still loads what it loaded and declares nothing program-wide
/// ([`test_edit_keeps_imports`]); an added one declares nothing program-wide
/// and moves no file's test-only status ([`added_test_moves_nothing`]).
type KeepsImports<'a> = &'a mut dyn FnMut(&ChangedPath) -> bool;

impl ServiceInputs {
    /// Whether `change` touches an input of this service that is not under
    /// one of its roots.
    fn reads_outside_roots(&self, change: &ChangedPath, keeps_imports: KeepsImports) -> bool {
        let in_root = self.roots.iter().any(|root| {
            under(&change.path, &root.dir)
                && !root.left_out.iter().any(|dir| under(&change.path, dir))
        });
        !in_root && self.reads(change, keeps_imports)
    }

    /// Whether `change` touches an input of this service (carrick#3114).
    ///
    /// Under a root or a directory read whole, only a file some pass reads
    /// counts ([`read_by_input_rule`]), and a test source counts unless it was
    /// edited and still loads what it loaded, or was added and moves nothing
    /// ([`added_test_moves_nothing`]). An exact closure file, and an add or
    /// delete beside one, always count.
    fn reads(&self, change: &ChangedPath, keeps_imports: KeepsImports) -> bool {
        let path = change.path.as_str();
        if self.files.contains(path)
            || (change.adds_or_deletes() && self.lookup_dirs.contains(parent_of(path)))
        {
            return true;
        }
        let roots = self
            .roots
            .iter()
            .filter(|root| {
                under(path, &root.dir) && !root.left_out.iter().any(|dir| under(path, dir))
            })
            .map(|root| root.dir.as_str());
        let dirs = self
            .dirs
            .iter()
            .filter(|dir| under(path, dir))
            .map(String::as_str);
        let bases: Vec<&str> = roots.chain(dirs).collect();
        if bases.is_empty() || !read_by_input_rule(path) {
            return false;
        }
        let is_test =
            |base: &&str| crate::file_finder::is_test_source(Path::new(path), Path::new(base));
        if bases.iter().all(is_test) {
            return !(matches!(change.status, 'M' | 'A') && keeps_imports(change));
        }
        true
    }
}

/// The basename a type capture gives the surface entry it places inside the
/// service's `rootDir` for as long as it runs (the sidecar's
/// `SURFACE_ENTRY_BASENAME`, `src/sidecar/src/capture/index.ts`).
const SURFACE_ENTRY_BASENAME: &str = "__carrick_surface__";

/// Whether `path` is a capture's transient surface entry: another scan's
/// file, never the user's change (carrick#2928, carrick#2931). A run killed
/// at its budget can leave one behind, and it must not read as an input change
/// (carrick#3246). The one statement of it: `local_mode::query` filters its
/// changed-file listing with it too.
pub(crate) fn is_surface_entry(path: &str) -> bool {
    path.rsplit('/')
        .next()
        .is_some_and(|name| name.starts_with(SURFACE_ENTRY_BASENAME))
}

/// Whether a scan reads `path` under the published input rule
/// (`carrickInputs`, [`INPUT_RULE`] 1): a repo-input or deploy-config name, a
/// source, GraphQL or config extension, or no extension. The one statement of
/// the rule in Rust; `the_published_rule_reads_what_the_scanner_reads` holds it
/// to the published field. Tests count as read here, as the rule says.
pub fn read_by_input_rule(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path).to_lowercase();
    let extension = name
        .rsplit_once('.')
        .filter(|(stem, ext)| !stem.is_empty() && !ext.is_empty())
        .map(|(_, ext)| ext);
    let named = REPO_INPUT_NAMES
        .iter()
        .chain(&crate::service_derivation::DEPLOY_CONFIG)
        .any(|known| known.to_lowercase() == name);
    let by_extension = extension.is_some_and(|ext| {
        crate::file_finder::is_source_extension(ext)
            || REPO_INPUT_EXTENSIONS.contains(&ext)
            || CONFIG_EXTENSIONS.contains(&ext)
    });
    named || by_extension || extension.is_none()
}

/// Whether an edit to the test source at `path` left its module edges alone:
/// both copies parse as modules, neither augments types program-wide, and both
/// load the same specifiers (carrick#3114). The receiver trace reads which
/// files only tests import, and the type program loads augmentations and
/// scripts from tests, so only an edit that moves neither is skippable. A copy
/// that cannot be read says no.
fn test_edit_keeps_imports(
    reads: &ClosureReads,
    path: &str,
    before: Option<String>,
    after: Option<String>,
) -> bool {
    let (Some(before), Some(after)) = (before, after) else {
        return false;
    };
    let file = Path::new(path);
    let mut reader = reads.reader.borrow_mut();
    let before = reader.module_shape_of_text(file, "before", before);
    let after = reader.module_shape_of_text(file, "after", after);
    match (before, after) {
        (Some(before), Some(after)) => {
            before.is_module
                && after.is_module
                && !before.augments_types
                && !after.augments_types
                && before.reach == after.reach
        }
        _ => false,
    }
}

/// Whether the test source added at `path` (top-relative, on disk now) moves
/// nothing a scan of `service` reads (carrick#3114). The test files a scan
/// leaves unread still decide two things: which files only tests import,
/// which the receiver trace reads, and what the type program loads from them.
/// So an added test is skippable only when both hold:
///
/// - it parses as a module and declares nothing program-wide, so the program
///   gains no augmentation or script;
/// - the files only tests import are the same with it as without it
///   ([`crate::test_only_files::adding_moves_the_set`]), so no source file
///   gains its first importer (it would turn test-only and lose its rows).
///
/// A relative import the resolver cannot place says no: a file this service
/// has not got yet may be what it names. A copy that cannot be read says no.
fn added_test_moves_nothing(
    reads: &ClosureReads,
    cache: &crate::test_only_files::Cache,
    repo_path: &str,
    top: &Path,
    service: &Config,
    path: &str,
) -> bool {
    let file = top.join(path);
    let Ok(text) = std::fs::read_to_string(&file) else {
        return false;
    };
    let shape = reads
        .reader
        .borrow_mut()
        .module_shape_of_text(&file, "added", text);
    let Some(shape) = shape else {
        return false;
    };
    if !shape.is_module || shape.augments_types {
        return false;
    }
    let root = Path::new(repo_path);
    let workspace = crate::workspace_resolver::WorkspaceIndex::build_with_aliases(
        root,
        service.alias_scope(root).as_ref(),
    );
    let unplaced = reads.loaded_specifiers(&file).iter().any(|specifier| {
        (specifier.starts_with("./") || specifier.starts_with("../"))
            && workspace.resolve_module_path(&file, specifier).is_none()
    });
    !unplaced
        && !crate::test_only_files::adding_moves_the_set(
            cache,
            root,
            &workspace,
            &crate::engine::service_ignore_patterns(service),
            &file,
        )
}

/// Whether `path` is a `.gitignore`, wherever it sits.
pub(crate) fn is_gitignore(path: &str) -> bool {
    path.rsplit('/').next() == Some(".gitignore")
}

impl ServiceInputs {
    /// Whether a `.gitignore` is in a workspace package the service reads
    /// whole. An install that copies the package by its pack list reads the
    /// package's `.gitignore` when it has no `files` field and no `.npmignore`.
    fn reads_the_dir_of(&self, gitignore: &str) -> bool {
        let dir = parent_of(gitignore);
        self.dirs.iter().any(|read| under(dir, read))
    }
}

/// Whether an edit to `gitignore` can move what this service reads
/// (carrick#3113).
///
/// A `.gitignore` decides only which untracked paths a walk leaves out: a
/// tracked file is read whatever it says, and an untracked file it does not
/// ignore is already listed as added. So an edit counts against a service when
/// an untracked path under the `.gitignore`'s folder is one the service reads
/// and its walk could enter, or when the service reads the folder whole
/// ([`ServiceInputs::reads_the_dir_of`]).
///
/// `untracked` is every untracked path, ignored or not
/// ([`crate::git_state::untracked_paths`]); `None` when git could not list
/// them, and then the edit counts. `walk_enters(base, path, is_dir)` says
/// whether a walk reading `base` could enter `path` below it.
fn gitignore_moves(
    gitignore: &str,
    inputs: &ServiceInputs,
    untracked: Option<&[String]>,
    mut walk_enters: impl FnMut(&str, &str, bool) -> bool,
) -> bool {
    let Some(untracked) = untracked else {
        return true;
    };
    if inputs.reads_the_dir_of(gitignore) {
        return true;
    }
    let governed = parent_of(gitignore);
    untracked.iter().any(|entry| {
        let is_dir = entry.ends_with('/');
        let path = entry.trim_end_matches('/');
        if !(under(path, governed) || is_dir && under(governed, path)) {
            return false;
        }
        // An untracked folder that holds something the service reads whole
        // (a root, a directory, a closure file) is not narrowed.
        if is_dir
            && (inputs.roots.iter().any(|root| under(&root.dir, path))
                || inputs.dirs.iter().any(|dir| under(dir, path))
                || inputs.files.iter().any(|file| under(file, path)))
        {
            return true;
        }
        if inputs.files.contains(path) {
            return true;
        }
        let bases = inputs
            .roots
            .iter()
            .filter(|root| {
                under(path, &root.dir) && !root.left_out.iter().any(|dir| under(path, dir))
            })
            .map(|root| root.dir.as_str())
            .chain(
                inputs
                    .dirs
                    .iter()
                    .filter(|dir| under(path, dir))
                    .map(String::as_str),
            );
        let mut bases: Vec<&str> = bases.collect();
        bases.sort_unstable();
        bases.dedup();
        bases
            .into_iter()
            .any(|base| walk_enters(base, path, is_dir))
    })
}

/// Whether a walk rooted at `base` (repository-relative) could enter `path`
/// below it: none of the folders between is one the walk skips by name
/// (`skip`), and none is a stop the walk makes whatever `.gitignore` says
/// ([`crate::file_finder::boundary_other_than_ignored`]). The walk's own root
/// is never a stop. `stops` remembers each folder's answer.
fn walk_could_enter(
    top: &Path,
    skip: &[&str],
    base: &str,
    path: &str,
    is_dir: bool,
    stops: &mut HashMap<PathBuf, bool>,
) -> bool {
    let below = path
        .strip_prefix(base)
        .unwrap_or(path)
        .trim_start_matches('/');
    if below.is_empty() {
        return true;
    }
    let segments: Vec<&str> = below.split('/').collect();
    let folders = if is_dir {
        segments.len()
    } else {
        segments.len() - 1
    };
    let mut at = top.join(base);
    for segment in &segments[..folders] {
        if skip.contains(segment) {
            return false;
        }
        at.push(segment);
        let stopped = *stops.entry(at.clone()).or_insert_with(|| {
            crate::file_finder::boundary_other_than_ignored(&at, true).is_some()
        });
        if stopped {
            return false;
        }
    }
    true
}

/// Whether `path` is `dir` or under it. `""` is the whole repository.
pub(crate) fn under(path: &str, dir: &str) -> bool {
    dir.is_empty()
        || path == dir
        || path
            .strip_prefix(dir)
            .is_some_and(|rest| rest.starts_with('/'))
}

pub(crate) fn parent_of(path: &str) -> &str {
    path.rsplit_once('/').map_or("", |(parent, _)| parent)
}

/// The file names that are an input of every service wherever they sit: the
/// lockfiles, every manifest (internal package names are read across the
/// whole repository), the workspace files, what the walk ignores, and the
/// scan's own config.
///
/// The package-manager and git config files are named too, because they
/// decide what the scan reads: `.npmrc`, `.yarnrc`, `.yarnrc.yml` and
/// `bunfig.toml` shape the installs and so `node_modules`, `.gitmodules`
/// decides which directories are separate checkouts, and `.gitattributes` is
/// applied by git when it writes the checkout.
///
/// With [`REPO_INPUT_EXTENSIONS`], [`CONFIG_EXTENSIONS`],
/// [`crate::file_finder::SOURCE_EXTENSIONS`] and a service's
/// [`ServiceInputs`] (its tsconfig chain, its declared GraphQL schemas), this
/// is the one definition of the files a scan reads (carrick#2227). It is
/// published as `carrickInputs` in `npm/carrick/package.json` (carrick#2234,
/// held equal by `npm_manifest_inputs_equal_the_constants`) so a filter that
/// decides whether a push needs a scan reads it from there rather than
/// restating it.
pub const REPO_INPUT_NAMES: &[&str] = &[
    "package-lock.json",
    "npm-shrinkwrap.json",
    "yarn.lock",
    "pnpm-lock.yaml",
    "bun.lock",
    "bun.lockb",
    "deno.lock",
    "package.json",
    "pnpm-workspace.yaml",
    "deno.json",
    "deno.jsonc",
    ".gitignore",
    "carrick.json",
    // Read by the npm and pnpm installs and the library store
    // (`library_store.rs`, `scripts/install-scanned-deps.sh`).
    ".npmrc",
    // Read by the classic Yarn install.
    ".yarnrc",
    // Read by the Yarn installs (`library_store.rs`, `untrusted_yarn.rs`).
    ".yarnrc.yml",
    // Read by the bun install.
    "bunfig.toml",
    // `file_finder::declared_submodules` decides `is_separate_checkout`.
    ".gitmodules",
    // Git applies it (eol, filters) when it writes the checkout.
    ".gitattributes",
];

/// The extensions whose files are an input of every service: the GraphQL
/// schema catalogue covers the whole repository.
pub const REPO_INPUT_EXTENSIONS: &[&str] = &["graphql", "gql", "graphqls"];

/// The extensions of files a service reads by name: its tsconfig chain, a
/// Deno import map, a JSON module it imports. These are per service
/// (`service_inputs`), so the published rule reads every one. It is not a
/// repo input: [`is_repo_input`] does not read it, and a JSON change
/// re-analyses only the services whose inputs hold that file.
pub const CONFIG_EXTENSIONS: &[&str] = &["json", "jsonc"];

/// The version of the published input rule (`carrickInputs.rule`).
///
/// Rule 1, over repository-relative `/` paths: the basename is the text
/// after the last `/`, compared lowercased on both sides. A path is read when
/// its basename equals an entry of `repo_input_names` or `derive_names`, when
/// its extension equals an entry of `source_extensions`,
/// `repo_input_extensions` or `config_extensions`, or when its basename has no
/// extension. The extension is the text after the basename's last `.` when
/// that `.` is neither its first nor its last character. A push needs a scan
/// when any path it adds, modifies, removes or renames from is read.
///
/// Bump it when the rule changes, not when a list does.
pub const INPUT_RULE: u32 = 1;

/// Whether a change to `path` re-analyses every service
/// ([`REPO_INPUT_NAMES`], [`REPO_INPUT_EXTENSIONS`]).
pub fn is_repo_input(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path);
    REPO_INPUT_NAMES.contains(&name) || is_schema_file(path)
}

/// Whether `path` is a GraphQL schema file ([`REPO_INPUT_EXTENSIONS`]): a repo
/// input that moves no package and that the type pass reads only when the
/// TypeScript program imports it.
pub fn is_schema_file(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path);
    name.rsplit_once('.')
        .is_some_and(|(_, extension)| REPO_INPUT_EXTENSIONS.contains(&extension))
}

/// What the repository's GraphQL schema catalogue
/// ([`crate::graphql::SchemaCatalogue`]) may give a service from one changed
/// schema file, beyond what the service reads of it by path.
///
/// The catalogue reads every tracked schema file for every service: a
/// document in any service is attributed against each file's root fields,
/// and a kept consumer row's selection is read against the types a served
/// file states. It reads nothing else from a file
/// ([`crate::graphql::CatalogueReading`]). Documented in
/// `docs/reference/runner.md` (the `repo_input_changed` row).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CatalogueGives {
    /// Neither side states a root field or a type (an executable document,
    /// an empty file, text that is not GraphQL, or a side that is absent):
    /// only the services that read the file by path read it.
    Nothing,
    /// The root fields are the same on both sides, so no document's
    /// attribution can move; the types may differ, so a service with a kept
    /// GraphQL consumer row reads it.
    Types,
    /// The root fields moved, or a side could not be read: every service
    /// reads it, as a document whose rows the attribution removed is not in
    /// any stored index.
    Everything,
}

impl CatalogueGives {
    /// Whether a service with this stored index reads nothing of the file
    /// through the catalogue. With no stored index there is no evidence, so
    /// only [`Self::Nothing`] is quiet.
    fn quiet_for(self, stored: Option<&CloudRepoData>) -> bool {
        match self {
            CatalogueGives::Nothing => true,
            // Quiet only for a service whose stored index neither calls nor
            // serves a GraphQL operation: a server whose schema loads in a
            // way the readers rule cannot see still serves the changed types.
            CatalogueGives::Types => stored.is_some_and(|stored| {
                !stored
                    .calls
                    .iter()
                    .chain(&stored.endpoints)
                    .any(|row| row.key.protocol() == crate::operation::Protocol::Graphql)
            }),
            CatalogueGives::Everything => false,
        }
    }
}

/// [`CatalogueGives`] for a schema file at `path` from its text before and
/// after the change: `None` for a side where the file is absent (added or
/// deleted), `Some(None)` for a side that could not be read.
pub(crate) fn catalogue_gives(
    path: &str,
    before: Option<Option<String>>,
    after: Option<Option<String>>,
) -> CatalogueGives {
    let read = |side: Option<Option<String>>| -> Result<Option<CatalogueReading>, ()> {
        match side {
            None => Ok(None),
            Some(None) => Err(()),
            Some(Some(text)) => Ok(Some(CatalogueReading::of(&text, Path::new(path)))),
        }
    };
    let (Ok(before), Ok(after)) = (read(before), read(after)) else {
        return CatalogueGives::Everything;
    };
    let gives_nothing =
        |side: &Option<CatalogueReading>| side.as_ref().is_none_or(CatalogueReading::gives_nothing);
    if gives_nothing(&before) && gives_nothing(&after) {
        return CatalogueGives::Nothing;
    }
    let root_keys = |side: Option<CatalogueReading>| side.map(|r| r.root_keys).unwrap_or_default();
    if root_keys(before) == root_keys(after) {
        CatalogueGives::Types
    } else {
        CatalogueGives::Everything
    }
}

/// Whether `path` is a repo input that decides which version of a package is
/// installed: a manifest, a lockfile, or a package manager's settings. Not a
/// schema, `carrick.json`, or a git file.
pub(crate) fn is_package_input(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path);
    REPO_INPUT_NAMES.contains(&name)
        && !matches!(
            name,
            "carrick.json" | ".gitignore" | ".gitmodules" | ".gitattributes"
        )
}

/// Whether `service` is carried or analysed.
///
/// `stored` is its stored generation, `config_json` this run's carrick.json
/// entry for it serialized as a blob stores it, `changed` the paths changed
/// since the stored commit (`Err` when git could not compare), and `inputs`
/// computes what it reads, asked only when nothing cheaper decides.
/// `version_only` says whether a changed manifest moved nothing but its
/// top-level `version` ([`only_version_differs`]); it is asked only of a
/// repo input, and such a manifest is read only by the services that import
/// its package, not by the one whose manifest it is (carrick#2566).
/// `gitignore_moves` says whether an edit to a `.gitignore` can move what the
/// service reads ([`gitignore_moves`]); a `.gitignore` is judged by it alone,
/// not as a repo input or a path under a root (carrick#3113).
/// `keeps_imports` says whether an edited test source still loads what it
/// loaded ([`test_edit_keeps_imports`]) or an added one moves nothing
/// ([`added_test_moves_nothing`]); it is asked only of a modified or added
/// test source the service reads by a root or a directory (carrick#3114).
/// `dependencies` says whether the service loads a package the other repo
/// input changes moved, when they are a dependency-only move
/// ([`crate::dependency_move`], carrick#3115); it is asked only when such a
/// change is listed, and those manifests and lockfiles then count like a
/// version-only manifest.
///
/// A service carried under that rule, or under the dependency-only rule,
/// keeps a stored manifest projection (`packages`, `package_json`) older
/// than HEAD's (under the dependency rule, older dependency versions);
/// `refreshed_carried` writes it with HEAD's projection, so an uploading
/// push rescan leaves what a full scan would. It keeps the stored setup hash
/// ([`ManifestProjection`] says why).
///
/// A run that asks no model carries a blob another scanner release wrote in
/// this cache format, the test `current_hosted_blobs` reads a hosted blob in
/// with: such a run uploads nothing, and the release CI scanned with is
/// rarely the CLI on a laptop (carrick#2840). A run that asks the model
/// analyses it, so what it writes is its own release's.
#[allow(clippy::too_many_arguments)]
pub fn decide(
    stored: Option<&CloudRepoData>,
    this_run: ThisRun<'_>,
    config_json: Option<&str>,
    changed: Result<&[ChangedPath], &str>,
    version_only: impl FnMut(&ChangedPath) -> bool,
    gitignore_moves: impl FnMut(&str, &ServiceInputs) -> bool,
    keeps_imports: impl FnMut(&ChangedPath) -> bool,
    dependencies: impl FnOnce(&ServiceInputs) -> DependencyReach,
    inputs: impl FnOnce() -> ServiceInputs,
) -> Scope {
    let stored = match stored_gate(stored, this_run, config_json) {
        Ok(stored) => stored,
        Err(analysed) => return analysed,
    };
    decide_change(
        &stored.commit_hash,
        changed,
        version_only,
        gitignore_moves,
        keeps_imports,
        dependencies,
        inputs,
    )
}

/// Why a service whose inputs did not change is still analysed: the printed
/// GraphQL schemas this run finds it serves (carrick#5307,
/// [`crate::graphql::PrintedSchemas`]) are not the ones its stored index
/// serves. Which printed schema a service serves is read from every
/// service's code and every committed schema, not from its own inputs or its
/// `config_json`, so a change outside them (a sibling that now defines one
/// of the fields, a print that moved below the share) would otherwise carry
/// rows the run no longer states. The stored side is its GraphQL rows among
/// the root fields this run asked about; they must be exactly the ones it
/// serves now. A service that declares a schema finds none, and is judged
/// as before. A changed schema file is a `repo_input_changed` for each
/// service that reads it ([`catalogue_gives`]); this check is what keeps a
/// carried service's printed schema current whatever else moved. Documented in
/// `docs/reference/runner.md` (the `config_changed` row).
fn printed_schemas_moved(service: &Config, stored: &CloudRepoData) -> Option<Scope> {
    let printed = &service.printed_graphql;
    if printed.asked.is_empty() && printed.served.is_empty() {
        return None;
    }
    let stored_served: BTreeSet<String> = stored
        .endpoints
        .iter()
        .filter(|endpoint| endpoint.key.protocol() == crate::operation::Protocol::Graphql)
        .map(|endpoint| endpoint.key.canonical())
        .filter(|key| printed.asked.contains(key))
        .collect();
    (stored_served != printed.served).then(|| {
        Scope::analysed(
            Reason::ConfigChanged,
            "the printed GraphQL schema it serves is not the one its stored index serves",
        )
    })
}

/// The part of [`decide`] that reads the stored blob alone: `Err` with why
/// the service is analysed whatever changed (no blob, another scanner or
/// cache, read from uncommitted changes, owed work, another config), else
/// the blob [`decide_change`] judges from. A check that stands kept copies
/// in for a `--changed-only` scan asks it of every service the change does
/// not reach (`local_mode::recheck`), so both answer "what does this scan
/// read again" with one rule.
pub fn stored_gate<'a>(
    stored: Option<&'a CloudRepoData>,
    this_run: ThisRun<'_>,
    config_json: Option<&str>,
) -> Result<&'a CloudRepoData, Scope> {
    let Some(stored) = stored else {
        return Err(Scope::analysed(
            Reason::NoStored,
            "no stored index for this service",
        ));
    };
    let other_release =
        this_run.asks_model && stored.scanner_version.as_deref() != Some(this_run.scanner_version);
    if other_release || stored.cache_version != Some(this_run.cache_version) {
        return Err(Scope::analysed(
            Reason::OtherScanner,
            format!(
                "stored by Carrick {} with cache {}, this run is Carrick {} with cache {}",
                stored
                    .scanner_version
                    .as_deref()
                    .unwrap_or("of unknown version"),
                stored
                    .cache_version
                    .map_or_else(|| "unknown".to_string(), |v| v.to_string()),
                this_run.scanner_version,
                this_run.cache_version
            ),
        ));
    }
    if stored.dirty == Some(true) {
        return Err(Scope::analysed(
            Reason::StoredDirty,
            "the stored index was read from uncommitted changes",
        ));
    }
    if let Some(owed) = owed_work(stored, this_run) {
        return Err(Scope::analysed(Reason::StoredIncomplete, owed));
    }
    if stored.config_json.as_deref() != config_json {
        return Err(Scope::analysed(
            Reason::ConfigChanged,
            "its carrick.json entry differs from the stored one",
        ));
    }
    // A questions run's answers are an input the stored index did not read
    // (model-built index T3, R23): carried, the service would drop them.
    if crate::engine::type_compat_v2::type_places::file_answers_differ(stored) {
        return Err(Scope::analysed(
            Reason::ConfigChanged,
            "the type-place answers it reads differ from the stored ones",
        ));
    }
    // So are the wrapper answers (W2, R23).
    if crate::house_claims::file_answers_differ(stored) {
        return Err(Scope::analysed(
            Reason::ConfigChanged,
            "the wrapper answers it reads differ from the stored ones",
        ));
    }
    Ok(stored)
}

/// The part of [`decide`] that reads the change since `commit`: carried at
/// `commit` when nothing the service reads changed, else analysed and why.
/// A pull request asks it against its base, with no stored blob to gate on
/// ([`untouched_since`], carrick#3170).
fn decide_change(
    commit: &str,
    changed: Result<&[ChangedPath], &str>,
    mut version_only: impl FnMut(&ChangedPath) -> bool,
    mut gitignore_moves: impl FnMut(&str, &ServiceInputs) -> bool,
    mut keeps_imports: impl FnMut(&ChangedPath) -> bool,
    dependencies: impl FnOnce(&ServiceInputs) -> DependencyReach,
    inputs: impl FnOnce() -> ServiceInputs,
) -> Scope {
    let changed = match changed {
        Ok(changed) => changed,
        Err(reason) => {
            return Scope::analysed(
                Reason::CommitMissing,
                format!("git could not compare {}: {}", short(commit), reason.trim()),
            );
        }
    };
    // A leftover surface entry is not a change anyone made.
    let listed: Vec<ChangedPath> = changed
        .iter()
        .filter(|change| !is_surface_entry(&change.path))
        .cloned()
        .collect();
    let changed = listed.as_slice();
    let inputs = inputs();
    for unresolved in &inputs.unresolved {
        if let Some(change) = changed
            .iter()
            .find(|change| unresolved.could_be.names(&change.path))
        {
            return Scope::analysed(
                Reason::UnresolvedImport,
                format!("{}, which could be {}", unresolved.at, change.path),
            );
        }
    }
    // The same rule for an `extends` nothing could follow: it keeps the
    // service from being carried only when a changed file is one it could
    // name. The specifier is all a config's `extends` leaves, so the file
    // name is what is compared.
    let blocking: Vec<&str> = inputs
        .unfollowed_extends
        .iter()
        .map(String::as_str)
        .filter(|spec| {
            changed
                .iter()
                .any(|change| extends_could_name(spec, &change.path))
        })
        .collect();
    if !blocking.is_empty() {
        return Scope::analysed(
            Reason::ExtendsUnfollowed,
            format!(
                "tsconfig extends {} could not be followed",
                blocking.join(", ")
            ),
        );
    }
    // A changed schema file is judged once, on its own: it counts when it is
    // one of the service's inputs (its SDL walk, its import closure, its
    // declared schemas) or when the schema catalogue may give the service
    // something from it ([`ServiceInputs::schemas_catalogue_quiet`]). It
    // moves no package, so the dependency rule never reads it.
    let schema_read: Option<&ChangedPath> = changed.iter().find(|change| {
        is_schema_file(&change.path)
            && (!inputs.schemas_catalogue_quiet.contains(&change.path)
                || inputs.reads(change, &mut keeps_imports))
    });
    let others: Vec<&ChangedPath> = changed
        .iter()
        .filter(|change| !is_gitignore(&change.path) && !is_schema_file(&change.path))
        .collect();
    let version_only: Vec<bool> = others
        .iter()
        .map(|change| is_repo_input(&change.path) && version_only(change))
        .collect();
    // Each changed `.gitignore` is judged once: the verdict decides this
    // plan, and the ones that move nothing are kept for type reach.
    let moving_gitignores: Vec<(&str, bool)> = changed
        .iter()
        .filter(|change| is_gitignore(&change.path))
        .map(|change| (change.path.as_str(), gitignore_moves(&change.path, &inputs)))
        .collect();
    let ruled_out = |dependencies: bool| RuledOut {
        dependencies,
        gitignores: moving_gitignores
            .iter()
            .filter(|(_, moves)| !moves)
            .map(|(path, _)| path.to_string())
            .collect(),
    };
    let mut moved_dependencies = false;
    if let Some((change, _)) = others
        .iter()
        .zip(&version_only)
        .find(|(change, only)| is_repo_input(&change.path) && !**only)
    {
        match dependencies(&inputs) {
            DependencyReach::Unread => {
                return Scope::analysed(Reason::RepoInputChanged, change.path.clone());
            }
            DependencyReach::Reaches { file, package } => {
                return Scope::analysed_ruling(
                    Reason::InputsChanged,
                    format!("{file}: {package}"),
                    ruled_out(false),
                );
            }
            DependencyReach::Nothing => {
                moved_dependencies = true;
                // A schema file beside the bump that the service reads is a
                // repo input the dependency rule does not judge: the service
                // is analysed for it, with this ruling attached.
                if let Some(schema) = schema_read {
                    return Scope::analysed_ruling(
                        Reason::RepoInputChanged,
                        schema.path.clone(),
                        ruled_out(true),
                    );
                }
            }
        }
    } else if let Some(schema) = schema_read {
        return Scope::analysed(Reason::RepoInputChanged, schema.path.clone());
    }
    if let Some((change, _)) = others.iter().zip(&version_only).find(|(change, only)| {
        if **only || (moved_dependencies && is_repo_input(&change.path)) {
            inputs.reads_outside_roots(change, &mut keeps_imports)
        } else {
            inputs.reads(change, &mut keeps_imports)
        }
    }) {
        return Scope::analysed_ruling(
            Reason::InputsChanged,
            change.path.clone(),
            ruled_out(moved_dependencies),
        );
    }
    if let Some((path, _)) = moving_gitignores.iter().find(|(_, moves)| *moves) {
        return Scope::analysed_ruling(
            Reason::InputsChanged,
            path.to_string(),
            ruled_out(moved_dependencies),
        );
    }
    Scope::Carried {
        commit: commit.to_string(),
        main_changed: false,
    }
}

/// Whether a config `extends` nothing could follow could name `path`: the
/// file its last segment names, with `.json` when it states no extension. A
/// package that changed shows as a `repo_input_changed` too.
fn extends_could_name(spec: &str, path: &str) -> bool {
    let last = spec.rsplit('/').next().unwrap_or(spec);
    if last.is_empty() || last == "." || last == ".." {
        return true;
    }
    let file = if last.contains('.') {
        last.to_string()
    } else {
        format!("{last}.json")
    };
    path.rsplit('/').next() == Some(file.as_str())
}

/// What a stored blob says it still owed when it was written: degraded types,
/// a passing loss ([`crate::passing_loss`]), an extraction config that never arrived, files the model never answered,
/// candidates no model was asked about.
fn owed_work(stored: &CloudRepoData, this_run: ThisRun<'_>) -> Option<String> {
    if let Some(degraded) = &stored.types_degraded {
        return Some(format!(
            "the stored index lost its types ({})",
            degraded.stage
        ));
    }
    // The extraction config was asked for and did not arrive, so the blob's
    // types kept their machinery wrappers and are what a contract check would
    // compare. A blob keeps the config it was analysed with, an empty rule
    // set included, so a recorded status beside no config is the one case an
    // analysis repairs: it asks for the config again (carrick#2301). A status
    // beside a config (a capture that produced no stub) is not: nothing an
    // analysis asks for would change it. A run that asks no model cannot ask
    // for the config either.
    if this_run.asks_model
        && stored.type_extraction_status.is_some()
        && stored.cached_extraction_config.is_none()
    {
        return Some("the stored index was written without its extraction config".to_string());
    }
    // What remains is model work: files and candidates no model answered. A
    // run that asks no model would leave the same owed, so it is no reason to
    // analyse the service again (`check --changed`, carrick#2826).
    if !this_run.asks_model {
        return None;
    }
    // A loss for a passing reason (the compiler stopped, the walk was lost)
    // is not carried: the next try usually reads it (carrick#5773). A fresh
    // scan that loses it again is stored as it is. Only a run that stores
    // its result owes it: a run that asks no model (`check --changed` on a
    // machine) cannot repair the stored copy, so it would pay for the re-read
    // on every check and keep the loss; it shows the stored reason instead.
    // Once per build: a stored copy this build wrote when it tried again
    // for the loss, and lost again, is carried (carrick#5784); a new build,
    // or a change to what the service reads, tries once more.
    let passing = crate::passing_loss::held(stored);
    if passing.any() && !this_run.already_retried(stored) {
        return Some(format!(
            "the stored index has {} site(s) and {} type(s) the compiler stopped on, or a lost walk",
            passing.sites, passing.types
        ));
    }
    let boundary = stored.boundary.as_ref()?;
    // A file whose answer was final is lost the same way by every scan of
    // its bytes, so it is not owed (carrick#2488): a changed file is
    // analysed afresh through the changed-file path, not through this one.
    let final_losses = boundary.final_losses.as_ref().map_or(0, |f| f.total);
    let owed_files = boundary.files_lost.total.saturating_sub(final_losses);
    if owed_files > 0 {
        return Some(format!(
            "the stored index owes {owed_files} file(s) model analysis"
        ));
    }
    match boundary.candidates_awaiting_model {
        Some(waiting) if waiting > 0 => Some(format!(
            "the stored index has {waiting} candidate(s) no model was asked about"
        )),
        _ => None,
    }
}

/// Whether `scope` analyses a service again for a passing loss its stored
/// copy holds (carrick#5773): the passing-loss branch of [`owed_work`],
/// which names its reason `stored_incomplete`.
pub fn analysed_for_passing_loss(scope: &Scope, stored: Option<&CloudRepoData>) -> bool {
    matches!(
        scope,
        Scope::Analysed {
            reason: Reason::StoredIncomplete,
            ..
        }
    ) && stored.is_some_and(|stored| crate::passing_loss::held(stored).any())
}

/// carrick#5784: mark a fresh blob as tried at this build
/// ([`ThisRun::tried_key`]) when this run analysed it again for a stored
/// passing loss (`retried`, [`analysed_for_passing_loss`]) and it holds a
/// passing loss again, so the next run of this build carries it
/// ([`owed_work`]). Any other fresh blob holds no such mark: its loss, if
/// any, is tried once more. A pull request run writes no blob.
pub fn mark_passing_retry(blob: &mut CloudRepoData, retried: bool, this_run: ThisRun<'_>) {
    use crate::cloud_storage::TriedOutcome::PassingLoss;
    if retried && crate::passing_loss::held(blob).any() {
        blob.mark_tried(PassingLoss, &this_run.tried_key());
    } else {
        blob.clear_tried(PassingLoss);
    }
}

fn short(commit: &str) -> &str {
    commit.get(..7).unwrap_or(commit)
}

/// Whether a changed path is left out of a [`ChangedSince`] listing.
/// The paths changed since each commit, or why git could not list them.
type ListedByCommit = HashMap<String, Result<Vec<ChangedPath>, String>>;
/// The paths changed between two commits, by (from, to).
type ListedByPair = HashMap<(String, String), Result<Vec<ChangedPath>, String>>;
/// One file's hunks, by (from, to or the working tree, file).
type HunksByFile = HashMap<(String, Option<String>, String), Result<Vec<Hunk>, String>>;
/// Asked of a listed path relative to the scan root, `None` for one outside it.
type DroppedPaths = Box<dyn Fn(Option<&str>) -> bool + Send + Sync>;

/// The paths changed since each stored commit, listed once per commit for the
/// whole run: [`plan`] reads them, and so does a pull request scan's type-reach
/// decision (carrick#3102), so git is asked once.
///
/// It is the one lister of what changed on a run (carrick#3697): the PR
/// delta's diff and main's row places ([`crate::pr_delta_anchor::run`]), the
/// copy judge ([`CopyAgainstBase`]) and the pull request's fork point all read it,
/// each listing and each file's hunks asked of git once per commit pair. The
/// rename policy is [`crate::git_state::changed_paths`]'s.
///
/// An untracked `carrick.json` the runner wrote is no changed path when it
/// names exactly the services this repository has a stored index for
/// ([`scaffold_config_is_the_stored_one`]).
pub struct ChangedSince {
    repo_path: String,
    scaffold_config: Option<String>,
    /// Paths this listing leaves out ([`ChangedSince::without`]).
    dropped: Option<std::sync::Arc<DroppedPaths>>,
    /// The scan root beside the git top level ([`crate::git_state::RootPaths`]),
    /// read when a view first filters and shared by every view (carrick#4390).
    scan_root: std::sync::Arc<std::sync::OnceLock<Option<crate::git_state::RootPaths>>>,
    /// The listing per commit before `dropped` applies, shared by every
    /// [`ChangedSince::view`] of this one.
    listed: std::sync::Arc<std::sync::Mutex<ListedByCommit>>,
    /// The listing per commit pair ([`ChangedSince::between`]), shared as
    /// `listed` is.
    pairs: std::sync::Arc<std::sync::Mutex<ListedByPair>>,
    /// Each file's hunks per commit pair ([`ChangedSince::hunks`]).
    hunks: std::sync::Arc<std::sync::Mutex<HunksByFile>>,
    /// The pull request's fork point per base ([`ChangedSince::fork_point`]).
    forks: std::sync::Arc<std::sync::Mutex<HashMap<String, Result<String, String>>>>,
    /// How many times git was asked for a listing, a file's hunks or a fork
    /// point, across every view.
    listings: std::sync::Arc<std::sync::atomic::AtomicUsize>,
    moved: std::sync::Mutex<HashMap<String, Option<std::sync::Arc<DependencyMove>>>>,
}

impl ChangedSince {
    /// `stored_services` names every service this repository has a stored
    /// index for.
    pub fn new(repo_path: &str, services: &[Config], stored_services: &[Option<String>]) -> Self {
        Self {
            repo_path: repo_path.to_string(),
            scaffold_config: scaffold_config_is_the_stored_one(services, stored_services)
                .then(|| crate::git_state::untracked_root_config(repo_path))
                .flatten(),
            dropped: None,
            scan_root: Default::default(),
            listed: Default::default(),
            pairs: Default::default(),
            hunks: Default::default(),
            forks: Default::default(),
            listings: Default::default(),
            moved: Default::default(),
        }
    }

    /// The same listing without the paths `dropped` names, sharing this one's
    /// git listings: a caller that asks what each service reads of the
    /// changes other than its own (the per-edit re-check,
    /// `local_mode::recheck`) asks git once, not once per service.
    ///
    /// `dropped` is asked each listed path relative to the scan root
    /// (`repo_path`), the form a local query holds
    /// ([`crate::git_state::RootPaths`]), and `None` for a path outside it,
    /// which each caller keeps or drops by its own question. What the view
    /// lists stays relative to the top level, the form [`untouched_since`]
    /// reads. A view whose scan root git cannot place is `Err`, never an
    /// unfiltered listing (carrick#4390).
    pub fn view(&self, dropped: impl Fn(Option<&str>) -> bool + Send + Sync + 'static) -> Self {
        Self {
            repo_path: self.repo_path.clone(),
            scaffold_config: self.scaffold_config.clone(),
            dropped: Some(std::sync::Arc::new(Box::new(dropped))),
            scan_root: self.scan_root.clone(),
            listed: self.listed.clone(),
            pairs: self.pairs.clone(),
            hunks: self.hunks.clone(),
            forks: self.forks.clone(),
            listings: self.listings.clone(),
            moved: Default::default(),
        }
    }

    /// How many git listings this and every view of it have run.
    pub fn listings_run(&self) -> usize {
        self.listings.load(std::sync::atomic::Ordering::Relaxed)
    }

    /// What the manifests and lockfiles changed since `commit` moved, read
    /// once per commit and shared by [`plan`] and a pull request's
    /// type-reach decision (carrick#3126). `None` when the change is not
    /// dependency-only or git could not compare.
    pub fn dependency_move(
        &self,
        commit: &str,
        top: &Path,
    ) -> Option<std::sync::Arc<DependencyMove>> {
        let mut moved = self.moved.lock().unwrap_or_else(|p| p.into_inner());
        if let Some(held) = moved.get(commit) {
            return held.clone();
        }
        let paths = self.since(commit).ok()?;
        let read = dependency_move(&self.repo_path, top, commit, None, &paths);
        if let Err(exit) = &read {
            // Names the changed repo inputs, so a run log says which kind of
            // change the rule could not read (a lockfile it does not parse, a
            // manifest edit outside the dependency maps, a manifest without
            // its lockfile).
            let inputs: Vec<String> = paths
                .iter()
                .filter(|change| is_repo_input(&change.path))
                .map(|change| format!("{} {}", change.path, change.status))
                .collect();
            info!(
                "dependency move unread since {} ({}): {}",
                short(commit),
                exit.as_str(),
                inputs.join(", ")
            );
        }
        let read = read.ok().map(std::sync::Arc::new);
        moved.insert(commit.to_string(), read.clone());
        read
    }

    /// Every path that differs between `commit` and the working tree,
    /// relative to the repository's top level ([`crate::git_state::changed_paths`]),
    /// without the runner's own `carrick.json`. `Err` when git could not
    /// compare.
    pub fn since(&self, commit: &str) -> Result<Vec<ChangedPath>, String> {
        let paths = self
            .listed
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .entry(commit.to_string())
            .or_insert_with(|| {
                self.listings
                    .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                let mut paths = crate::git_state::changed_paths(&self.repo_path, commit, None);
                if let (Ok(paths), Some(config)) = (&mut paths, &self.scaffold_config) {
                    paths.retain(|change| !(change.status == 'A' && &change.path == config));
                }
                paths
            })
            .clone();
        self.kept(paths)
    }

    /// `listed` without the paths this view drops (carrick#4390).
    fn kept(&self, listed: Result<Vec<ChangedPath>, String>) -> Result<Vec<ChangedPath>, String> {
        let Some(dropped) = &self.dropped else {
            return listed;
        };
        let mut paths = listed?;
        let root = self
            .scan_root
            .get_or_init(|| crate::git_state::RootPaths::of(&self.repo_path).ok())
            .as_ref()
            .ok_or_else(|| format!("git named no top level for {}", self.repo_path))?;
        paths.retain(|change| !dropped(root.scan_relative(&change.path).as_deref()));
        Ok(paths)
    }

    /// Every path that differs between commits `from` and `to`, relative to
    /// the repository's top level, listed once per pair. `Err` when git could
    /// not compare.
    pub fn between(&self, from: &str, to: &str) -> Result<Vec<ChangedPath>, String> {
        let paths = self
            .pairs
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .entry((from.to_string(), to.to_string()))
            .or_insert_with(|| {
                self.listings
                    .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                crate::git_state::changed_paths(&self.repo_path, from, Some(to))
            })
            .clone();
        self.kept(paths)
    }

    /// The hunks that turn `file` (relative to the scan root) as `from` holds
    /// it into the copy `to` holds, or the working tree's when `None`
    /// ([`crate::git_state::changed_hunks`]), read once per pair and file.
    pub fn hunks(&self, from: &str, to: Option<&str>, file: &str) -> Result<Vec<Hunk>, String> {
        self.hunks
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .entry((from.to_string(), to.map(str::to_string), file.to_string()))
            .or_insert_with(|| {
                self.listings
                    .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                crate::git_state::changed_hunks(&self.repo_path, from, file, to)
            })
            .clone()
    }

    /// Where the pull request's branch left `pr_base`
    /// ([`crate::git_state::pr_fork_point`]), read once per base: the commit
    /// every reader of what the pull request changed diffs from.
    pub fn fork_point(&self, pr_base: &str) -> Result<String, String> {
        self.forks
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .entry(pr_base.to_string())
            .or_insert_with(|| {
                self.listings
                    .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                crate::git_state::pr_fork_point(&self.repo_path, pr_base)
            })
            .clone()
    }
}

/// What a service's inputs are compared against.
#[derive(Clone, Copy)]
enum Against<'a> {
    /// Its stored generation, gated by [`decide`], with the paths changed
    /// since that blob's commit.
    Stored(Option<&'a CloudRepoData>, ThisRun<'a>),
    /// A commit, with no blob to gate on: a pull request's base
    /// ([`untouched_since`]).
    Base(&'a str),
    /// A commit, read for what moves how the scanner reads a service whose
    /// source the diff leaves to the line rules: the paths changed since it
    /// without source files and schemas ([`reading_moved_since`]).
    Inputs(&'a str),
    /// A commit, read for a package a service loads that moved since it:
    /// the paths changed since it that install packages
    /// ([`is_package_input`], [`packages_moved_since`]).
    Packages(&'a str),
    /// Main's copy of a service, stored at `from`, against a pull request's
    /// base `to` ([`CopyAgainstBase`]): both sides are commits, so every fact
    /// of the new side is read at `to`, never from the working tree. An
    /// added test and a `.gitignore` are read as they always were for this
    /// question: an added test counts, and a `.gitignore` counts where the
    /// service reads its directory. `loads_unread` says the pull request's
    /// own change edits a repository input or a file the service reads, so
    /// what it loads, read on this tree, may not be the base's.
    Between {
        from: &'a str,
        to: &'a str,
        loads_unread: bool,
    },
}

/// What the closure walks over one tree share across its services. Services
/// in one repository share files (a contracts package every service imports),
/// so what a file reads is read once for all of them.
struct Walks<'r> {
    repo_path: &'r str,
    changes: &'r ChangedSince,
    top: Option<PathBuf>,
    version_only: HashMap<(String, String), bool>,
    /// Listed once, and only when a `.gitignore` changed (carrick#3113).
    untracked: std::cell::OnceCell<Option<Vec<String>>>,
    stops: HashMap<PathBuf, bool>,
    keeps_imports_of: HashMap<(String, String, String), bool>,
    /// What an added test's imports say, shared by the services of a repo.
    test_only: crate::test_only_files::Cache,
    /// What the package inputs alone moved since each commit
    /// ([`Against::Packages`]).
    package_moves: HashMap<String, Option<std::sync::Arc<DependencyMove>>>,
    /// What the schema catalogue may give from each changed schema file,
    /// per comparison ([`catalogue_gives`]).
    catalogue_gives_of: HashMap<(String, String), CatalogueGives>,
    reads: ClosureReads,
    closure_took: std::time::Duration,
    walked: usize,
    /// The exact closure files of the service last judged, when the caller
    /// asked to keep them ([`untouched_since_reading`]).
    keep_files: bool,
    last_files: Option<BTreeSet<String>>,
}

impl<'r> Walks<'r> {
    fn new(repo_path: &'r str, changes: &'r ChangedSince) -> Self {
        Self {
            repo_path,
            changes,
            top: crate::git_state::toplevel(repo_path).ok(),
            version_only: HashMap::new(),
            untracked: std::cell::OnceCell::new(),
            stops: HashMap::new(),
            keeps_imports_of: HashMap::new(),
            test_only: Default::default(),
            package_moves: HashMap::new(),
            catalogue_gives_of: HashMap::new(),
            reads: ClosureReads::default(),
            closure_took: std::time::Duration::ZERO,
            walked: 0,
            keep_files: false,
            last_files: None,
        }
    }

    /// `service`'s scope against `against`.
    fn scope(&mut self, service: &Config, against: Against<'_>) -> Scope {
        let Walks {
            repo_path,
            changes,
            top,
            version_only,
            untracked,
            stops,
            keeps_imports_of,
            test_only,
            package_moves,
            catalogue_gives_of,
            reads,
            closure_took,
            walked,
            keep_files,
            last_files,
        } = self;
        let keep_files: bool = *keep_files;
        let repo_path: &str = repo_path;
        let top: &Option<PathBuf> = top;
        let reads: &ClosureReads = reads;
        let untracked: &std::cell::OnceCell<_> = untracked;
        let commit: Option<&str> = match against {
            Against::Stored(stored, _) => stored.map(|blob| blob.commit_hash.as_str()),
            Against::Base(commit) | Against::Inputs(commit) | Against::Packages(commit) => {
                Some(commit)
            }
            Against::Between { from, .. } => Some(from),
        };
        // The new side: a commit for `Between`, else the working tree.
        let to: Option<&str> = match against {
            Against::Between { to, .. } => Some(to),
            _ => None,
        };
        // What the per-pair answers below are kept under: the commit alone
        // names a comparison with the working tree.
        let key = |commit: &str| match to {
            Some(to) => format!("{commit}..{to}"),
            None => commit.to_string(),
        };
        let changed = match (commit, to) {
            (Some(from), Some(to)) => Some(changes.between(from, to)),
            (commit, _) => commit.map(|commit| changes.since(commit)),
        };
        // The rows of a source file or a schema are placed by the diff's
        // lines, so only the other inputs say the reading moved.
        let changed = match against {
            Against::Inputs(_) => changed.map(|listed| {
                listed.map(|paths| {
                    paths
                        .into_iter()
                        .filter(|change| !places_rows_by_line(&change.path))
                        .collect::<Vec<_>>()
                })
            }),
            Against::Packages(_) => changed.map(|listed| {
                listed.map(|paths| {
                    paths
                        .into_iter()
                        .filter(|change| is_package_input(&change.path))
                        .collect::<Vec<_>>()
                })
            }),
            _ => changed,
        };
        let changed = match &changed {
            Some(Ok(paths)) => Ok(paths.as_slice()),
            Some(Err(reason)) => Err(reason.as_str()),
            None => Ok(&[][..]),
        };
        let version_only = |change: &ChangedPath| {
            let (Some(commit), Some(top)) = (commit, top) else {
                return false;
            };
            *version_only
                .entry((key(commit), change.path.clone()))
                .or_insert_with(|| manifest_moves_only_version(repo_path, top, commit, to, change))
        };
        let keeps_imports = |change: &ChangedPath| {
            let (Some(commit), Some(top)) = (commit, top) else {
                return false;
            };
            if let Some(to) = to {
                // An added test is placed by what this tree resolves, which
                // need not be the base's: it counts.
                return change.status != 'A'
                    && *keeps_imports_of
                        .entry((key(commit), change.path.clone(), String::new()))
                        .or_insert_with(|| {
                            test_edit_keeps_imports(
                                reads,
                                &change.path,
                                crate::git_state::file_at_commit(repo_path, commit, &change.path),
                                crate::git_state::file_at_commit(repo_path, to, &change.path),
                            )
                        });
            }
            // An edit is read the same whichever service asks; an added test
            // is placed by the aliases of the service that asks.
            let asker = if change.status == 'A' {
                service.directory.clone().unwrap_or_default()
            } else {
                String::new()
            };
            *keeps_imports_of
                .entry((commit.to_string(), change.path.clone(), asker))
                .or_insert_with(|| {
                    if change.status == 'A' {
                        return added_test_moves_nothing(
                            reads,
                            test_only,
                            repo_path,
                            top,
                            service,
                            &change.path,
                        );
                    }
                    test_edit_keeps_imports(
                        reads,
                        &change.path,
                        crate::git_state::file_at_commit(repo_path, commit, &change.path),
                        std::fs::read_to_string(top.join(&change.path)).ok(),
                    )
                })
        };
        let dependencies = |inputs: &ServiceInputs| {
            let (Some(commit), Some(top), Ok(paths)) = (commit, top, changed) else {
                return DependencyReach::Unread;
            };
            // Read from the package inputs alone, so a schema or a source
            // file beside them does not make the move one this rule cannot
            // read.
            let moved = match against {
                Against::Between {
                    to, loads_unread, ..
                } => {
                    let moved = package_moves
                        .entry(key(commit))
                        .or_insert_with(|| {
                            dependency_move(repo_path, top, commit, Some(to), paths)
                                .ok()
                                .map(std::sync::Arc::new)
                        })
                        .clone();
                    // A move of no package reaches no service, whatever it
                    // loads (carrick#3176); what it loads is read on this
                    // tree, so a pull request that edits it leaves it unread.
                    return match moved {
                        Some(moved) if moved.moves_nothing() => DependencyReach::Nothing,
                        Some(moved) if !loads_unread => moved.reach(inputs, |moved| {
                            loaded_packages(repo_path, top, service, inputs, reads, moved)
                        }),
                        _ => DependencyReach::Unread,
                    };
                }
                Against::Packages(_) => package_moves
                    .entry(commit.to_string())
                    .or_insert_with(|| {
                        dependency_move(repo_path, top, commit, None, paths)
                            .ok()
                            .map(std::sync::Arc::new)
                    })
                    .clone(),
                _ => changes.dependency_move(commit, top),
            };
            match moved {
                Some(moved) => moved.reach(inputs, |moved| {
                    loaded_packages(repo_path, top, service, inputs, reads, moved)
                }),
                None => DependencyReach::Unread,
            }
        };
        let gitignore_edit_moves = |gitignore: &str, inputs: &ServiceInputs| {
            if to.is_some() {
                // Both sides are commits: only what a service reads under the
                // ignore file's directory can move.
                return inputs.reads_the_dir_of(gitignore);
            }
            let untracked = untracked
                .get_or_init(|| crate::git_state::untracked_paths(repo_path).ok())
                .as_deref();
            let Some(top) = top else {
                return true;
            };
            let skip = crate::engine::service_ignore_patterns(service);
            gitignore_moves(gitignore, inputs, untracked, |base, path, is_dir| {
                walk_could_enter(top, &skip, base, path, is_dir, stops)
            })
        };
        let inputs = || {
            let started = Instant::now();
            *walked += 1;
            let inputs = match top {
                Some(top) => service_inputs(repo_path, top, service, reads),
                // No top level, no paths to compare: nothing vouches.
                None => ServiceInputs {
                    unresolved: vec![UnresolvedImport {
                        at: "git named no top level for this checkout".to_string(),
                        could_be: CouldBe::Anything,
                    }],
                    ..ServiceInputs::default()
                },
            };
            *closure_took += started.elapsed();
            if keep_files {
                *last_files = Some(inputs.files.clone());
            }
            let mut inputs = inputs;
            // A service that declares a schema, serves a printed one, or
            // imports a schema file reads every changed schema file (fail
            // closed).
            if service.served_graphql_schemas().is_empty()
                && !inputs.imports_schema_files
                && let (Ok(paths), Some(commit), Some(top)) = (changed, commit, top.as_deref())
            {
                let stored = match against {
                    Against::Stored(stored, _) => stored,
                    _ => None,
                };
                for change in paths.iter().filter(|change| is_schema_file(&change.path)) {
                    let gives = *catalogue_gives_of
                        .entry((key(commit), change.path.clone()))
                        .or_insert_with(|| {
                            let at = |commit: &str| {
                                crate::git_state::file_at_commit(repo_path, commit, &change.path)
                            };
                            let now = || match to {
                                Some(to) => at(to),
                                None => std::fs::read_to_string(top.join(&change.path)).ok(),
                            };
                            match change.status {
                                'M' => catalogue_gives(&change.path, Some(at(commit)), Some(now())),
                                'A' => catalogue_gives(&change.path, None, Some(now())),
                                'D' => catalogue_gives(&change.path, Some(at(commit)), None),
                                _ => CatalogueGives::Everything,
                            }
                        });
                    if gives.quiet_for(stored) {
                        inputs.schemas_catalogue_quiet.insert(change.path.clone());
                    }
                }
            }
            inputs
        };
        match against {
            Against::Stored(stored, this_run) => {
                let scope = decide(
                    stored,
                    this_run,
                    serde_json::to_string(service).ok().as_deref(),
                    changed,
                    version_only,
                    gitignore_edit_moves,
                    keeps_imports,
                    dependencies,
                    inputs,
                );
                match (scope.is_carried(), stored) {
                    (true, Some(stored)) => printed_schemas_moved(service, stored).unwrap_or(scope),
                    _ => scope,
                }
            }
            Against::Base(commit)
            | Against::Inputs(commit)
            | Against::Packages(commit)
            | Against::Between { from: commit, .. } => decide_change(
                commit,
                changed,
                version_only,
                gitignore_edit_moves,
                keeps_imports,
                dependencies,
                inputs,
            ),
        }
    }
}

/// For each of `services`, index for index, the first changed path the
/// service reads (`None` when the change since `base` touches nothing it
/// reads), by the rule that carries a service
/// under `--changed-only` once its stored blob passes the gate
/// ([`decide`]): its roots and import closure, the workspace packages and
/// tsconfig chain it reads, its manifest and schemas, and, when the change
/// is a dependency-only move, the packages it loads
/// ([`crate::dependency_move`]). Whenever git cannot compare, or the rule
/// cannot say, the answer is `Some` with the rule's own detail (never a
/// service proven untouched). A pull request's finding whose two sides read
/// nothing it changed is main's (carrick#3170); a per-edit re-check names the
/// services that read the edit and it did not re-read
/// (`local_mode::recheck`).
pub fn untouched_since(
    repo_path: &str,
    services: &[Config],
    changes: &ChangedSince,
    base: &str,
) -> Vec<Option<String>> {
    read_since(repo_path, services, changes, base, None)
        .into_iter()
        .map(|(read, _)| read)
        .collect()
}

/// [`untouched_since`] with one more fact per service: whether the closure
/// the same decision walked holds `file` (a path relative to the scan root,
/// the form `changes` compares in). Only the exact closure files count: the
/// directories a service reads whole, its roots and its lookup directories
/// never do, so a tsconfig `include` over a sibling's folder does not make a
/// service an importer of every file in it. A service whose closure was not
/// walked (git could not compare, or the decision needed no walk) reads
/// `false`.
pub fn untouched_since_reading(
    repo_path: &str,
    services: &[Config],
    changes: &ChangedSince,
    base: &str,
    file: &str,
) -> Vec<(Option<String>, bool)> {
    read_since(repo_path, services, changes, base, Some(file))
}

fn read_since(
    repo_path: &str,
    services: &[Config],
    changes: &ChangedSince,
    base: &str,
    file: Option<&str>,
) -> Vec<(Option<String>, bool)> {
    let mut walks = Walks::new(repo_path, changes);
    walks.keep_files = file.is_some();
    let reads: Vec<(Option<String>, bool)> = services
        .iter()
        .map(|service| {
            walks.last_files = None;
            let scope = walks.scope(service, Against::Base(base));
            let imports = match (file, walks.last_files.take()) {
                (Some(file), Some(files)) => {
                    let root = changes
                        .scan_root
                        .get_or_init(|| crate::git_state::RootPaths::of(repo_path).ok())
                        .as_ref();
                    root.is_some_and(|root| {
                        files
                            .iter()
                            .any(|path| root.scan_relative(path).as_deref() == Some(file))
                    })
                }
                _ => false,
            };
            let label = service.service_name.as_deref().unwrap_or("(root)");
            match &scope {
                Scope::Carried { .. } => {
                    debug!(
                        "pr base: {label} reads nothing changed since {}",
                        short(base)
                    )
                }
                Scope::Analysed { reason, detail, .. } => debug!(
                    "pr base: {label} reads a change since {} ({}: {detail})",
                    short(base),
                    reason.as_str()
                ),
            }
            let read = match scope {
                Scope::Carried { .. } => None,
                Scope::Analysed { detail, .. } => Some(detail),
            };
            (read, imports)
        })
        .collect();
    info!(
        "pr base: {} of {} service(s) read nothing changed since {}; the closure walk took {:.2}s over {} service(s)",
        reads.iter().filter(|(read, _)| read.is_none()).count(),
        reads.len(),
        short(base),
        walks.closure_took.as_secs_f64(),
        walks.walked
    );
    reads
}

/// Whether the rows a change to `path` moves are the ones the diff places by
/// line: a source file, or a GraphQL schema file.
fn places_rows_by_line(path: &str) -> bool {
    crate::file_finder::has_source_extension(Path::new(path)) || is_schema_file(path)
}

/// For each of `services`, index for index, whether the change since `base`
/// moves an input other than source files and schemas that the service reads
/// (its manifest, lockfile, tsconfig chain, `carrick.json`, the packages it
/// loads: the rule of [`untouched_since`], on the changed paths that are not
/// source files or schemas). A reading that moved on such an input lists a
/// route the PR did not touch, so the PR's delta does not list a row it
/// places only by the file and the line it shares with main's
/// (carrick#1712). `true` whenever git cannot compare.
pub fn reading_moved_since(
    repo_path: &str,
    services: &[Config],
    changes: &ChangedSince,
    base: &str,
) -> Vec<bool> {
    // A change of source files alone moves no input: no closure is walked.
    if changes
        .since(base)
        .is_ok_and(|paths| paths.iter().all(|change| places_rows_by_line(&change.path)))
    {
        return vec![false; services.len()];
    }
    let mut walks = Walks::new(repo_path, changes);
    let moved: Vec<bool> = services
        .iter()
        .map(|service| {
            let scope = walks.scope(service, Against::Inputs(base));
            if let Scope::Analysed { reason, detail, .. } = &scope {
                debug!(
                    "pr base: {} reads an input changed since {} ({}: {detail})",
                    service.service_name.as_deref().unwrap_or("(root)"),
                    short(base),
                    reason.as_str()
                );
            }
            !scope.is_carried()
        })
        .collect();
    info!(
        "pr base: {} of {} service(s) read an input other than source changed since {}",
        moved.iter().filter(|moved| **moved).count(),
        moved.len(),
        short(base)
    );
    moved
}

/// The names of the `services` whose reading may have moved since `base`
/// ([`reading_moved_since`]); every service when the run holds no listing of
/// the change (`changes` is `None`).
pub fn reading_moved_services(
    repo_path: &str,
    services: &[Config],
    changes: Option<&ChangedSince>,
    base: &str,
) -> BTreeSet<Option<String>> {
    let moved = match changes {
        Some(changes) => reading_moved_since(repo_path, services, changes, base),
        None => vec![true; services.len()],
    };
    services
        .iter()
        .zip(moved)
        .filter(|(_, moved)| *moved)
        .map(|(service, _)| service.service_name.clone())
        .collect()
}

/// For each of `services`, index for index, whether the change since `base`
/// moves a package the service loads: the dependency-move rule of
/// [`untouched_since`], read on the changed manifests, lockfiles and package
/// manager settings alone ([`is_package_input`]). The library store keeps an
/// answer per package version, so such a move can change how the scanner
/// reads code the change left alone (carrick#3230); an edit to any other file
/// is the change's own. `true` whenever git cannot compare, or the rule cannot
/// read the move.
pub fn packages_moved_since(
    repo_path: &str,
    services: &[Config],
    changes: &ChangedSince,
    base: &str,
) -> Vec<bool> {
    if changes
        .since(base)
        .is_ok_and(|paths| !paths.iter().any(|change| is_package_input(&change.path)))
    {
        return vec![false; services.len()];
    }
    let mut walks = Walks::new(repo_path, changes);
    let moved: Vec<bool> = services
        .iter()
        .map(|service| {
            let scope = walks.scope(service, Against::Packages(base));
            if let Scope::Analysed { reason, detail, .. } = &scope {
                debug!(
                    "pr base: {} loads a package moved since {} ({}: {detail})",
                    service.service_name.as_deref().unwrap_or("(root)"),
                    short(base),
                    reason.as_str()
                );
            }
            !scope.is_carried()
        })
        .collect();
    info!(
        "pr base: {} of {} service(s) load a package moved since {}",
        moved.iter().filter(|moved| **moved).count(),
        moved.len(),
        short(base)
    );
    moved
}

/// The names of the `services` that load a package moved since `base`
/// ([`packages_moved_since`]).
pub fn packages_moved_services(
    repo_path: &str,
    services: &[Config],
    changes: &ChangedSince,
    base: &str,
) -> BTreeSet<Option<String>> {
    services
        .iter()
        .zip(packages_moved_since(repo_path, services, changes, base))
        .filter(|(_, moved)| *moved)
        .map(|(service, _)| service.service_name.clone())
        .collect()
}

/// The services a per-edit re-check re-reads, as a JSON list of service ids
/// (`service_name`, or the repo's directory name for an unnamed one).
///
/// Only the per-edit re-check (`local_mode::recheck`) sets it. When it is set,
/// [`plan`] analyses exactly the listed services and carries every other one
/// from its stored generation, without computing what it reads. When it is
/// unset the rule is the change-scope rule above, unchanged: `check --changed`
/// and the CI runner never set it. Documented in `docs/local-mode-output.md`
/// ("`recheck`").
pub const RECHECK_SERVICES_ENV: &str = "CARRICK_RECHECK_SERVICES";

/// The ids [`RECHECK_SERVICES_ENV`] names, or `None` when it is unset or not a
/// JSON list of strings.
fn recheck_services() -> Option<BTreeSet<String>> {
    serde_json::from_str(&std::env::var(RECHECK_SERVICES_ENV).ok()?).ok()
}

/// What [`plan`] decided for a scan's services.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plan {
    /// Each service's scope, index for index with the services.
    pub scopes: Vec<Scope>,
    /// On a pull request whose fork point git could name: the one answer to
    /// "did the pull request touch this service" (F1-D8).
    pub pr: Option<PrReads>,
}

/// What a pull request's own change reaches, judged from where its branch
/// left its base.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PrReads {
    /// Where the pull request's branch left its base ([`ChangedSince::fork_point`]).
    pub fork: String,
    /// For each service, index for index, the first changed path it reads,
    /// or `None` when the pull request's change reaches nothing it reads
    /// ([`untouched_since`]'s answer).
    pub reads: Vec<Option<String>>,
}

/// Each service's scope, index for index with `services`, logged one line
/// per service with a summary and the closure walk's wall time. `changes`
/// lists what changed since each stored commit.
///
/// On a pull request (`pr_base`, the commit its tree is based on), a service
/// its own change leaves alone is carried at its stored copy, whatever main
/// changed since that copy (F1): re-reading it would show main's later
/// commits, not the pull request's, and findings naming a service main
/// changed are not compared with main anyway. Push scans, `check --changed`
/// and the per-edit re-check pass no base and judge every service against
/// its stored copy. Documented in `docs/reference/runner.md` ("What
/// `--changed-only` analyses").
pub fn plan<'a>(
    repo_path: &str,
    services: &[Config],
    changes: &ChangedSince,
    stored: impl Fn(&Config) -> Option<&'a CloudRepoData>,
    this_run: ThisRun<'_>,
    pr_base: Option<&str>,
) -> Plan {
    plan_in(
        repo_path,
        services,
        changes,
        stored,
        this_run,
        recheck_services().as_ref(),
        pr_base,
    )
}

/// [`plan`], with the re-check's service list passed rather than read from the
/// environment.
fn plan_in<'a>(
    repo_path: &str,
    services: &[Config],
    changes: &ChangedSince,
    stored: impl Fn(&Config) -> Option<&'a CloudRepoData>,
    this_run: ThisRun<'_>,
    rechecking: Option<&BTreeSet<String>>,
    pr_base: Option<&str>,
) -> Plan {
    let mut walks = Walks::new(repo_path, changes);
    // The name an unnamed service's id carries, as its blob's `repo_name`
    // does: a re-scan of a linked worktree is named as its repo, not by the
    // worktree's folder (carrick#3595). Read only under a re-check.
    let repo_label = rechecking.map(|_| crate::utils::get_repository_name(repo_path));
    // A pull request's base and where its branch left it. With no fork point
    // (a shallow head checkout) every service is judged as on a push.
    let pr = match (rechecking, pr_base) {
        (None, Some(base)) => match changes.fork_point(base) {
            Ok(fork) => Some((base, fork)),
            Err(reason) => {
                debug!(
                    "scope: no fork point for the base {}, so each service is judged against \
                     its stored copy: {}",
                    short(base),
                    reason.trim()
                );
                None
            }
        },
        _ => None,
    };
    let mut pr_reads = Vec::new();
    let scopes: Vec<Scope> = services
        .iter()
        .map(|service| {
            let scope = match (rechecking, &pr) {
                (Some(listed), _) => {
                    let id = service
                        .service_name
                        .as_deref()
                        .or(repo_label.as_deref())
                        .unwrap_or(repo_path);
                    recheck_scope(listed.contains(id), stored(service))
                }
                (None, Some((base, fork))) => {
                    let touched = walks.scope(service, Against::Base(fork));
                    pr_reads.push(match &touched {
                        Scope::Carried { .. } => None,
                        Scope::Analysed { detail, .. } => Some(detail.clone()),
                    });
                    pr_scope(
                        &mut walks,
                        services,
                        service,
                        stored(service),
                        this_run,
                        base,
                        touched.is_carried(),
                    )
                }
                (None, None) => walks.scope(service, Against::Stored(stored(service), this_run)),
            };
            let label = service.service_name.as_deref().unwrap_or("(root)");
            match &scope {
                Scope::Carried {
                    commit,
                    main_changed: false,
                } => info!(
                    "scope: {label} carried (inputs unchanged since {})",
                    short(commit)
                ),
                Scope::Carried {
                    commit,
                    main_changed: true,
                } => info!(
                    "scope: {label} carried (the PR changes nothing it reads; main changed it \
                     since its index at {})",
                    short(commit)
                ),
                // A stored index that lacks something is a gap in the index: the
                // person reading the scan is not told why, the debug log is.
                Scope::Analysed {
                    reason: Reason::StoredIncomplete,
                    detail,
                    ..
                } => {
                    info!("scope: {label} analysed");
                    debug!(
                        "scope: {label} analysed ({}: {detail})",
                        Reason::StoredIncomplete.as_str()
                    );
                }
                Scope::Analysed { reason, detail, .. } => {
                    info!("scope: {label} analysed ({}: {detail})", reason.as_str())
                }
            }
            scope
        })
        .collect();
    let carried = scopes.iter().filter(|scope| scope.is_carried()).count();
    let main_changed = scopes
        .iter()
        .filter(|scope| {
            matches!(
                scope,
                Scope::Carried {
                    main_changed: true,
                    ..
                }
            )
        })
        .count();
    PLANNED[0].fetch_add(scopes.len() - carried, Ordering::SeqCst);
    PLANNED[1].fetch_add(carried, Ordering::SeqCst);
    if main_changed > 0 {
        info!(
            "scope: {} analysed, {carried} carried, of {} service(s), {main_changed} of them \
             changed on main since their index",
            scopes.len() - carried,
            scopes.len()
        );
    } else {
        info!(
            "scope: {} analysed, {carried} carried, of {} service(s)",
            scopes.len() - carried,
            scopes.len()
        );
    }
    info!(
        "scope: the closure walk took {:.2}s over {} service(s)",
        walks.closure_took.as_secs_f64(),
        walks.walked
    );
    Plan {
        scopes,
        pr: pr.map(|(_, fork)| PrReads {
            fork,
            reads: pr_reads,
        }),
    }
}

/// A service's scope on a pull request (F1-D6). A service the pull request's
/// own change reaches (`untouched` false), or one its stored copy cannot
/// stand in for (`stored_gate`, a printed GraphQL schema that moved), is
/// judged against its stored copy exactly as on a push. Any other is carried
/// at its stored copy, marked `main_changed` when main changed something it
/// reads between that copy and `base` ([`Walks::copy_differs`], the answer
/// [`crate::pr_baseline::main_copy`] reads too). When git cannot list that
/// gap (the copy's commit is not in the clone), it is judged as on a push.
fn pr_scope(
    walks: &mut Walks<'_>,
    services: &[Config],
    service: &Config,
    stored: Option<&CloudRepoData>,
    this_run: ThisRun<'_>,
    base: &str,
    untouched: bool,
) -> Scope {
    let on_push = |walks: &mut Walks<'_>| walks.scope(service, Against::Stored(stored, this_run));
    if !untouched {
        return on_push(walks);
    }
    let config_json = serde_json::to_string(service).ok();
    let Ok(copy) = stored_gate(stored, this_run, config_json.as_deref()) else {
        return on_push(walks);
    };
    if printed_schemas_moved(service, copy).is_some() {
        return on_push(walks);
    }
    match walks.copy_differs(services, copy, base) {
        Some(main_changed) => Scope::Carried {
            commit: copy.commit_hash.clone(),
            main_changed,
        },
        None => on_push(walks),
    }
}

/// A service's scope under a per-edit re-check: analysed when the re-check
/// named it, else carried at the commit its stored generation was written at.
/// What the service reads is never computed: the re-check carries the newest
/// known copy of every service it was not asked about.
fn recheck_scope(listed: bool, stored: Option<&CloudRepoData>) -> Scope {
    match (listed, stored) {
        (true, _) => Scope::analysed(Reason::RecheckScope, "the re-check re-reads this service"),
        (false, Some(stored)) => Scope::Carried {
            commit: stored.commit_hash.clone(),
            main_changed: false,
        },
        (false, None) => Scope::analysed(Reason::NoStored, "no stored index for this service"),
    }
}

/// Whether the `carrick.json` an untracked-config run found names the
/// services the repository has stored: the same set, so each entry is judged
/// by `ConfigChanged` alone. A different list changes which directories nest
/// in which, and the stored `config_json` does not show that
/// (`Config::nested_directories`).
fn scaffold_config_is_the_stored_one(
    services: &[Config],
    stored_services: &[Option<String>],
) -> bool {
    let named: BTreeSet<&Option<String>> = services.iter().map(|s| &s.service_name).collect();
    let stored: BTreeSet<&Option<String>> = stored_services.iter().collect();
    !services.is_empty() && named == stored
}

/// Whether a modified `package.json` differs from the stored commit's copy in
/// its top-level `version` alone, read against commit `to`, or the working
/// tree when `None`. Anything else (another file, an added or deleted
/// manifest, a copy that cannot be read or parsed) is `false`.
fn manifest_moves_only_version(
    repo_path: &str,
    top: &Path,
    commit: &str,
    to: Option<&str>,
    change: &ChangedPath,
) -> bool {
    if change.status != 'M' || change.path.rsplit('/').next() != Some("package.json") {
        return false;
    }
    let Some(stored) = crate::git_state::file_at_commit(repo_path, commit, &change.path) else {
        return false;
    };
    let head = match to {
        Some(to) => crate::git_state::file_at_commit(repo_path, to, &change.path),
        None => std::fs::read_to_string(top.join(&change.path)).ok(),
    };
    let Some(head) = head else {
        return false;
    };
    only_version_differs(&stored, &head)
}

/// A manifest's text split into its top-level `version` and every other key,
/// or `None` unless it parses as an object that states `version`. A version
/// is no type input (carrick#3126), so what a manifest means for the scan is
/// the rest.
pub(crate) fn split_version(
    text: &str,
) -> Option<(
    serde_json::Value,
    serde_json::Map<String, serde_json::Value>,
)> {
    let serde_json::Value::Object(mut object) = serde_json::from_str(text).ok()? else {
        return None;
    };
    let version = object.remove("version")?;
    Some((version, object))
}

/// Whether two manifests parse as objects that both state a top-level
/// `version`, differ in it, and are equal in every other key.
pub(crate) fn only_version_differs(stored: &str, head: &str) -> bool {
    match (split_version(stored), split_version(head)) {
        (Some((before, stored)), Some((after, head))) => before != after && stored == head,
        _ => false,
    }
}

/// What the import-closure walks of one tree read from a file, kept for every
/// service the tree's walks run for: a file's specifiers, a path relative to
/// the top level, a path's canonical form. Each is a property of the file on
/// disk alone, never of the service whose walk reached it.
pub struct ClosureReads {
    reader: std::cell::RefCell<crate::parser::ModuleReader>,
    specifiers: std::cell::RefCell<HashMap<PathBuf, Vec<String>>>,
    relative: std::cell::RefCell<HashMap<(PathBuf, PathBuf), Option<String>>>,
    canonical: std::cell::RefCell<HashMap<PathBuf, PathBuf>>,
    /// How many files were parsed: what sharing the reads saves.
    #[cfg(test)]
    parsed: std::cell::Cell<usize>,
}

impl Default for ClosureReads {
    fn default() -> Self {
        Self {
            // A file that does not parse is reported by the pass that reads
            // it for analysis, not by this walk.
            reader: std::cell::RefCell::new(crate::parser::ModuleReader::quiet()),
            specifiers: Default::default(),
            relative: Default::default(),
            canonical: Default::default(),
            #[cfg(test)]
            parsed: Default::default(),
        }
    }
}

impl ClosureReads {
    /// Keyed by the file's real path: one walk reaches a file by the path it
    /// walked, another through a link or by the resolver's real path.
    pub(crate) fn loaded_specifiers(&self, file: &Path) -> Vec<String> {
        let key = self.canonical(file);
        if let Some(known) = self.specifiers.borrow().get(&key) {
            return known.clone();
        }
        #[cfg(test)]
        self.parsed.set(self.parsed.get() + 1);
        // Includes types named through `import('./x').T` or a `/// <reference>`.
        let loaded = self.reader.borrow_mut().reach_specifiers(file);
        self.specifiers.borrow_mut().insert(key, loaded.clone());
        loaded
    }

    fn top_relative(&self, top: &Path, path: &Path) -> Option<String> {
        let key = (top.to_path_buf(), path.to_path_buf());
        if let Some(known) = self.relative.borrow().get(&key) {
            return known.clone();
        }
        let relative = top_relative(top, path);
        self.relative.borrow_mut().insert(key, relative.clone());
        relative
    }

    fn canonical(&self, path: &Path) -> PathBuf {
        if let Some(known) = self.canonical.borrow().get(path) {
            return known.clone();
        }
        let canonical = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
        self.canonical
            .borrow_mut()
            .insert(path.to_path_buf(), canonical.clone());
        canonical
    }
}

/// The files whose compiler rows a change to `seeds` can move: the seeds
/// and every file that imports one of them, directly or through other files
/// (walk P4). The edges are `service_inputs`' own: the same specifiers, read
/// through the same resolver, inverted.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct ReverseClosure {
    /// Canonical paths: the seeds, the files that import them through any
    /// number of imports (type-only imports and re-exports included), and,
    /// when there is a seed, every file in `unresolved` with its importers.
    pub files: BTreeSet<PathBuf>,
    /// Files with an import this resolver cannot place (a relative path it
    /// finds no file for, or a module no manifest declares). The compiler may
    /// read it as any file, so the file and its importers are re-read
    /// whenever anything changed.
    pub unresolved: BTreeSet<PathBuf>,
}

impl ReverseClosure {
    /// The first source file of the closure, read from the working tree, that
    /// is not a module, adds types program-wide (`declare global`, `declare
    /// module`) or does not parse. Such a file moves the types of files that
    /// do not import it, which sit outside the closure with unchanged bytes:
    /// the closure then says nothing about what a change moves. The test is
    /// the one the rows reach applies to a changed file
    /// (`engine::type_reach::rows_reach_with`), here for every file the change
    /// reaches.
    pub fn global_declaration(&self) -> Option<&PathBuf> {
        let mut reader = crate::parser::ModuleReader::quiet();
        self.files
            .iter()
            .filter(|file| crate::file_finder::has_source_extension(file))
            .find(|file| {
                let shape = std::fs::read_to_string(file).ok().and_then(|text| {
                    reader.module_shape_of_text(file, &file.to_string_lossy(), text)
                });
                !matches!(shape, Some(shape) if shape.is_module && !shape.augments_types)
            })
    }
}

/// [`ReverseClosure`] of `seeds` (absolute paths) over the import closure of
/// `service` at `repo_path`, which includes files outside the service that it
/// imports (a workspace package).
pub fn reverse_closure(
    repo_path: &str,
    service: &Config,
    reads: &ClosureReads,
    seeds: &BTreeSet<PathBuf>,
) -> ReverseClosure {
    let root = Path::new(repo_path);
    let walk =
        crate::file_finder::walk_service(repo_path, service, &crate::packages::MANIFEST_SKIP_DIRS);
    let index = crate::workspace_resolver::WorkspaceIndex::build_with_aliases(
        root,
        service.alias_scope(root).as_ref(),
    );
    let canonical = |path: &Path| reads.canonical(path);
    let mut seen: BTreeSet<PathBuf> = walk.files.iter().map(|file| canonical(file)).collect();
    let mut queue: Vec<PathBuf> = walk.files.clone();
    // Each file, with the files that import it.
    let mut importers: HashMap<PathBuf, BTreeSet<PathBuf>> = HashMap::new();
    let mut unresolved: BTreeSet<PathBuf> = BTreeSet::new();
    // Each workspace package directory a file imports by name, with those
    // files: the resolver may pick another file than the compiler does (an
    // `exports` map), so a change anywhere in the package reaches them, as
    // `service_inputs` reads it.
    let mut package_importers: HashMap<PathBuf, BTreeSet<PathBuf>> = HashMap::new();
    while let Some(importer) = queue.pop() {
        let importer_key = canonical(&importer);
        for specifier in reads.loaded_specifiers(&importer) {
            let relative_specifier = specifier.starts_with("./") || specifier.starts_with("../");
            if let Some(package) = index.package_dir_of(&importer, &specifier) {
                package_importers
                    .entry(canonical(&root.join(package)))
                    .or_default()
                    .insert(importer_key.clone());
            }
            let Some(target) = index.resolve_module_path(&importer, &specifier) else {
                // A file the resolver does not read as source (a JSON file, a
                // stylesheet) is still read: its change moves its importers.
                let asset = importer
                    .parent()
                    .filter(|_| relative_specifier)
                    .map(|parent| parent.join(specifier.split(['?', '#']).next().unwrap_or("")))
                    .filter(|file| file.is_file());
                if let Some(asset) = asset {
                    importers
                        .entry(canonical(&asset))
                        .or_default()
                        .insert(importer_key.clone());
                } else if index.names_an_unknown_module(&importer, &specifier)
                    && !index.declares_types_for(&specifier)
                {
                    unresolved.insert(importer_key.clone());
                }
                continue;
            };
            importers
                .entry(canonical(&target))
                .or_default()
                .insert(importer_key.clone());
            if seen.insert(canonical(&target)) {
                queue.push(target);
            }
        }
    }
    let mut files: BTreeSet<PathBuf> = BTreeSet::new();
    let mut pending: Vec<PathBuf> = seeds.iter().map(|seed| canonical(seed)).collect();
    if !pending.is_empty() {
        pending.extend(unresolved.iter().cloned());
    }
    while let Some(file) = pending.pop() {
        if files.insert(file.clone()) {
            pending.extend(importers.get(&file).into_iter().flatten().cloned());
            for (dir, by) in &package_importers {
                if file.starts_with(dir) {
                    pending.extend(by.iter().cloned());
                }
            }
        }
    }
    ReverseClosure { files, unresolved }
}

/// What `service` reads on the tree at `repo_path`, relative to the
/// repository's top level `top`. `reads` keeps what one file read gives, for
/// the next service whose walk reaches the same file.
pub fn service_inputs(
    repo_path: &str,
    top: &Path,
    service: &Config,
    reads: &ClosureReads,
) -> ServiceInputs {
    let root = Path::new(repo_path);
    let top = top.canonicalize().unwrap_or_else(|_| top.to_path_buf());
    let relative = |path: &Path| -> Option<String> { reads.top_relative(&top, path) };
    let mut roots: Vec<Root> = Vec::new();
    let mut unresolved: Vec<UnresolvedImport> = Vec::new();

    // Its roots, as the walk reads them.
    let service_root = match &service.directory {
        Some(dir) => root.join(dir),
        None => root.to_path_buf(),
    };
    let own = crate::config::directory_segments(service.directory.as_deref());
    let left_out: Vec<String> = service
        .nested_directories
        .iter()
        .filter(|nested| {
            let nested = crate::config::directory_segments(Some(nested));
            nested.len() > own.len() && nested.starts_with(&own)
        })
        .filter_map(|nested| relative(&root.join(nested)))
        .collect();
    roots.extend(relative(&service_root).map(|dir| Root { dir, left_out }));
    for include in &service.include {
        roots.extend(relative(&root.join(include)).map(|dir| Root {
            dir,
            left_out: Vec::new(),
        }));
    }
    let scanned_in_a_root = |path: &str| {
        roots.iter().any(|root| {
            under(path, &root.dir)
                && !root.left_out.iter().any(|dir| under(path, dir))
                && crate::file_finder::is_scanned_source(Path::new(path), Path::new(&root.dir))
        })
    };

    // Its import closure: every walked file's imports, and the imports of
    // every file they reach, resolved by the scanner's own resolver.
    let walk =
        crate::file_finder::walk_service(repo_path, service, &crate::packages::MANIFEST_SKIP_DIRS);
    let index = crate::workspace_resolver::WorkspaceIndex::build_with_aliases(
        root,
        service.alias_scope(root).as_ref(),
    );
    let canonical = |path: &Path| reads.canonical(path);
    let mut seen: BTreeSet<PathBuf> = walk.files.iter().map(|file| canonical(file)).collect();
    let mut queue: Vec<PathBuf> = walk.files.clone();
    let mut files: BTreeSet<String> = BTreeSet::new();
    let mut lookup_dirs: BTreeSet<String> = BTreeSet::new();
    let mut dirs: BTreeSet<String> = BTreeSet::new();
    let mut imports_schema_files = false;
    while let Some(importer) = queue.pop() {
        for specifier in reads.loaded_specifiers(&importer) {
            let relative_specifier = specifier.starts_with("./") || specifier.starts_with("../");
            // A relative import is placed on its path below (a closure
            // file, or an unresolved path); any other is not always.
            imports_schema_files |= !relative_specifier
                && is_schema_file(specifier.split(['?', '#']).next().unwrap_or(""));
            if relative_specifier && let Some(parent) = importer.parent() {
                // Where the lookup happens: a file appearing beside the one
                // it found can take its place.
                let looked_up = crate::workspace_resolver::normalize(&parent.join(&specifier));
                if let Some(dir) = looked_up.parent().and_then(relative) {
                    lookup_dirs.insert(dir);
                }
            }
            if let Some(package) = index.package_dir_of(&importer, &specifier)
                && let Some(dir) = relative(&root.join(package))
            {
                // The resolver may pick another file than the compiler does
                // (an `exports` map), so the whole package is the safe unit.
                dirs.insert(dir);
            }
            let Some(target) = index.resolve_module_path(&importer, &specifier) else {
                // A file the resolver does not read as source (a JSON file, a
                // stylesheet) is still read.
                let asset = importer
                    .parent()
                    .filter(|_| relative_specifier)
                    .map(|parent| parent.join(specifier.split(['?', '#']).next().unwrap_or("")))
                    .filter(|file| file.is_file());
                if let Some(asset) = asset {
                    files.extend(relative(&asset));
                } else if index.names_an_unknown_module(&importer, &specifier)
                    && !index.declares_types_for(&specifier)
                {
                    let bare = specifier.split(['?', '#']).next().unwrap_or("");
                    let could_be: Vec<CouldBe> = if relative_specifier {
                        // `./x.js` names `./x.ts` too, so the base drops it.
                        vec![
                            importer
                                .parent()
                                .and_then(|parent| relative(&parent.join(written_base(bare))))
                                .map_or(CouldBe::Anything, CouldBe::Path),
                        ]
                    } else {
                        match index.resolve(&importer, bare) {
                            crate::workspace_resolver::Resolution::Internal(path) => {
                                vec![
                                    relative(&root.join(path))
                                        .map_or(CouldBe::Anything, CouldBe::Path),
                                ]
                            }
                            crate::workspace_resolver::Resolution::AliasTargetMissing(missing) => {
                                // The mapping's probes are the only paths a
                                // change could make this import resolve; its
                                // whole root is named only when it probed none.
                                let probes: Vec<CouldBe> = missing
                                    .probed
                                    .iter()
                                    .map(|probe| {
                                        relative(&root.join(written_base(probe)))
                                            .map_or(CouldBe::Anything, CouldBe::Path)
                                    })
                                    .collect();
                                if probes.is_empty() {
                                    vec![
                                        relative(&root.join(&missing.target_root))
                                            .map_or(CouldBe::Anything, CouldBe::Under),
                                    ]
                                } else {
                                    probes
                                }
                            }
                            _ => vec![CouldBe::Named(bare.to_string())],
                        }
                    };
                    let at = format!(
                        "{} imports {specifier}",
                        relative(&importer).unwrap_or_else(|| importer.display().to_string())
                    );
                    unresolved.extend(could_be.into_iter().map(|could_be| UnresolvedImport {
                        at: at.clone(),
                        could_be,
                    }));
                }
                continue;
            };
            let Some(path) = relative(&target) else {
                continue;
            };
            if let Some(dir) = Path::new(&path).parent() {
                lookup_dirs.insert(dir.to_string_lossy().replace('\\', "/"));
            }
            // A target a scan reads is read by its root; one it does not (a
            // test source, an asset) is read only because this file imports
            // it, so it is a closure file (carrick#3114).
            if !scanned_in_a_root(&path) {
                files.insert(path);
            }
            if seen.insert(canonical(&target)) {
                queue.push(target);
            }
        }
    }
    let mut unfollowed_extends = index.unfollowed_extends();

    // Its config chain, and what that config includes beyond the roots.
    if let Some(tsconfig) = service_tsconfig_path(root, &service_root, service) {
        let (chain, unfollowed) =
            crate::module_aliases::tsconfig_chain(root, &tsconfig, &index.internal_package_dirs());
        for spec in unfollowed {
            if !unfollowed_extends.contains(&spec) {
                unfollowed_extends.push(spec);
            }
        }
        for (key, is_files) in [("include", false), ("files", true)] {
            // The nearest config that states the key is the one that counts.
            let Some((config, entries)) = chain.iter().find_map(|(config, json)| {
                json.get(key)
                    .and_then(|value| value.as_array())
                    .map(|entries| (config, entries))
            }) else {
                continue;
            };
            let base = root.join(config.parent().unwrap_or(Path::new("")));
            for entry in entries.iter().filter_map(|entry| entry.as_str()) {
                let target = base.join(static_prefix(entry));
                let Some(path) = relative(&target) else {
                    continue;
                };
                if is_files || target.is_file() {
                    files.insert(path);
                } else {
                    dirs.insert(path);
                }
            }
        }
        for (config, _) in &chain {
            files.extend(relative(&root.join(config)));
        }
    }
    files.extend(walk.manifest.as_deref().and_then(relative));
    files.extend(
        crate::graphql::resolve_declared_schemas(root, &service.served_graphql_schemas())
            .files
            .iter()
            .filter_map(|file| relative(file)),
    );

    ServiceInputs {
        roots,
        files,
        dirs,
        lookup_dirs,
        unresolved,
        unfollowed_extends,
        imports_schema_files,
        // Named by the plan, which knows the change ([`Walks::scope`]).
        schemas_catalogue_quiet: BTreeSet::new(),
    }
}

/// The tsconfig that governs `service`: the one carrick.json names, else the
/// nearest `tsconfig.json` at or above its directory. Repo-relative.
pub(crate) fn service_tsconfig_path(
    root: &Path,
    service_root: &Path,
    service: &Config,
) -> Option<PathBuf> {
    let found = match &service.tsconfig {
        Some(named) => Some(service_root.join(named)).filter(|path| path.is_file()),
        None => service_root
            .ancestors()
            .take_while(|dir| dir.starts_with(root))
            .map(|dir| dir.join("tsconfig.json"))
            .find(|path| path.is_file()),
    }?;
    found.strip_prefix(root).ok().map(Path::to_path_buf)
}

/// The part of a tsconfig `include` entry before its first wildcard.
pub(crate) fn static_prefix(entry: &str) -> PathBuf {
    entry
        .trim_start_matches("./")
        .split('/')
        .take_while(|segment| !segment.contains(['*', '?', '{', '[']))
        .filter(|segment| !segment.is_empty())
        .collect()
}

/// `path` relative to the canonical top level `top`, with `/` separators.
/// `None` for a path outside it. A path that is not on disk is placed by its
/// nearest existing ancestor.
fn top_relative(top: &Path, path: &Path) -> Option<String> {
    let mut normalized = crate::workspace_resolver::normalize(path);
    if normalized.as_os_str().is_empty() {
        // `.` (the Action's path, a root service) normalises to nothing and
        // names the working directory, not a path outside the tree.
        normalized = PathBuf::from(".");
    }
    let (existing, rest): (PathBuf, PathBuf) = {
        let mut existing = normalized.clone();
        let mut rest = Vec::new();
        while !existing.exists() {
            rest.push(existing.file_name()?.to_os_string());
            existing = existing.parent()?.to_path_buf();
        }
        (existing, rest.into_iter().rev().collect())
    };
    let canonical = existing.canonicalize().ok()?.join(rest);
    let relative = canonical.strip_prefix(top).ok()?;
    Some(relative.to_string_lossy().replace('\\', "/"))
}

/// Whether each stored copy of a service differs from the pull request's
/// base, judged by what that service reads (carrick#2228, F1): the rule that
/// carries a service across commits on every push scan ([`decide`]), asked of
/// the copy's commit against the base ([`Against::Between`]). A pull-request
/// run compares its findings with main's stored copy, and a copy stored at an
/// older commit than the base is still main's when nothing its service reads
/// changed in between, whatever else main changed.
///
/// A service's inputs are computed on the scanned tree, which can differ from
/// the base's where the pull request itself edits a file outside the
/// service's roots that the service reads: then, and for a copy whose service
/// this tree does not configure, the whole trees are compared.
pub struct CopyAgainstBase<'a> {
    services: &'a [Config],
    /// The closure walks, shared between the copies.
    walks: std::cell::RefCell<Walks<'a>>,
}

impl<'a> CopyAgainstBase<'a> {
    pub fn new(repo_path: &'a str, services: &'a [Config], changes: &'a ChangedSince) -> Self {
        Self {
            services,
            walks: std::cell::RefCell::new(Walks::new(repo_path, changes)),
        }
    }

    /// Whether `copy` differs from `base` in anything its service reads.
    /// `None` when git cannot list the paths changed between them.
    pub fn differs(&self, copy: &CloudRepoData, base: &str) -> Option<bool> {
        self.walks
            .borrow_mut()
            .copy_differs(self.services, copy, base)
    }
}

impl Walks<'_> {
    /// [`CopyAgainstBase::differs`], on these walks: the one answer to whether
    /// main's `copy` of a service is main at the pull request's `base`, which
    /// [`plan`] asks too for a service it carries on a pull request (F1).
    fn copy_differs(
        &mut self,
        services: &[Config],
        copy: &CloudRepoData,
        base: &str,
    ) -> Option<bool> {
        if copy.commit_hash == base {
            return Some(false);
        }
        let repo_path = self.repo_path;
        let changes = self.changes;
        changes.between(&copy.commit_hash, base).ok()?;
        let label = copy.service_name.as_deref().unwrap_or("(root)");
        let whole_tree = |why: &str| {
            let differs = crate::git_state::differs_under(repo_path, &copy.commit_hash, base).ok();
            if differs == Some(true) {
                debug!(
                    "main's copy: {label} at {} is judged by the whole tree ({why}), which \
                     differs from the base {}",
                    short(&copy.commit_hash),
                    short(base)
                );
            }
            differs
        };
        let (Some(service), Some(top)) = (
            services
                .iter()
                .find(|service| service.service_name == copy.service_name),
            self.top.clone(),
        ) else {
            return whole_tree("this tree does not configure it");
        };
        // Which printed GraphQL schema a service serves is read from its
        // siblings' code, so its own inputs say nothing of it.
        if printed_schemas_moved(service, copy).is_some() {
            debug!(
                "main's copy: {label} at {} serves another printed GraphQL schema than this run",
                short(&copy.commit_hash)
            );
            return Some(true);
        }
        let inputs = service_inputs(repo_path, &top, service, &self.reads);
        // The pull request's own changes: from where its branch left `base`
        // to the scanned tree. On a checkout of the PR's head, `base` holds
        // main's later commits, which are no edit of the PR's (carrick#3697).
        let pr_changes = &changes
            .fork_point(base)
            .and_then(|fork| changes.since(&fork));
        let pr_edits_an_outside_input = match pr_changes {
            Ok(pr_changes) => pr_changes
                .iter()
                .any(|change| inputs.reads_outside_roots(change, &mut |_| false)),
            Err(_) => true,
        };
        if pr_edits_an_outside_input {
            return whole_tree("the pull request edits a file it reads outside its roots");
        }
        // What the service loads is read on this tree, so a pull request that
        // edits anything it reads, or a repository input, leaves a
        // dependency-only move unread (carrick#3115).
        let loads_unread = match pr_changes {
            Ok(pr_changes) => pr_changes
                .iter()
                .any(|change| is_repo_input(&change.path) || inputs.reads(change, &mut |_| false)),
            Err(_) => true,
        };
        let scope = self.scope(
            service,
            Against::Between {
                from: &copy.commit_hash,
                to: base,
                loads_unread,
            },
        );
        match scope {
            Scope::Carried { .. } => Some(false),
            Scope::Analysed { reason, detail, .. } => {
                debug!(
                    "main's copy: {label} at {} differs from the base {} in what it reads ({}: \
                     {detail})",
                    short(&copy.commit_hash),
                    short(base),
                    reason.as_str()
                );
                Some(true)
            }
        }
    }
}

/// Whether a carried service's join fields differ from its stored blob's: its
/// type verdicts and pair outcomes, its SDK edges and what they left
/// unresolved, and its boundary (carrick#2227, carrick#3104). Read on the payload as the upload would send it,
/// before it is stamped. An absent list and an empty one are the same answer,
/// and order is not a difference.
pub fn join_fields_changed(payload: &CloudRepoData, stored: &CloudRepoData) -> bool {
    fn rows<T: serde::Serialize>(value: &Option<Vec<T>>) -> Vec<String> {
        let mut rows: Vec<String> = value
            .iter()
            .flatten()
            .map(|row| serde_json::to_string(row).unwrap_or_default())
            .collect();
        rows.sort();
        rows
    }
    // The stored pair outcomes by their rows, not their commit and build
    // stamps: those move on every run (carrick#3104).
    let outcomes = |data: &CloudRepoData| {
        rows(
            &data
                .pair_outcomes
                .as_ref()
                .map(|record| record.outcomes.clone()),
        )
    };
    rows(&payload.compat_verdicts) != rows(&stored.compat_verdicts)
        || outcomes(payload) != outcomes(stored)
        || rows(&payload.sdk_edges) != rows(&stored.sdk_edges)
        || rows(&payload.sdk_unresolved) != rows(&stored.sdk_unresolved)
        || payload.boundary != stored.boundary
        || rows(&payload.pair_judgements) != rows(&stored.pair_judgements)
        || payload.pair_judgements_not_listed != stored.pair_judgements_not_listed
}

/// A carried service's payload, when this run's join changed what its stored
/// blob says: `payload` is the stored blob with this run's verdicts and SDK
/// edges attached, `stored` the blob itself. `None` when nothing changed, so
/// nothing is written.
///
/// Its boundary is the stored one with this run's SDK join folded in: the
/// rest of it states the run that analysed the service, which this run did
/// not repeat.
///
/// A run that writes to a local folder (`writes_locally`) also writes it when
/// the stored record of its pair outcomes is another build's, so the
/// workspace join can take this build's outcomes for its pairs
/// (carrick#3884): the join reads a record only of its own build. A run that
/// writes the hosted index does not, so a CI scan writes what it did before.
///
/// A run that writes the hosted index writes every carried service whose
/// stored blob is at another commit than `head`, stamped at `head`
/// (carrick-cloud#4182): its inputs are unchanged since, so the blob is what
/// a full scan at `head` would write, and every row of the repo then names
/// one commit. Readers that need one commit per repo (the Matched store, the
/// fact file's peer proof, the model-only rescan) take a repo whose services
/// name several as unindexed or stale. A blob already at `head` with nothing
/// moved is left unwritten, so a retry at the same commit still closes
/// `no_change`.
///
/// `head_manifest` is the service's manifest projection read at HEAD. A
/// service carried under the version-only or the dependency-only rule keeps
/// its rows, but a full scan would write HEAD's projection (carrick#2566), so
/// a projection that differs from the stored one is written, at HEAD. `None`
/// (not read) keeps the stored projection.
pub fn refreshed_carried(
    mut payload: CloudRepoData,
    stored: &CloudRepoData,
    sdk_unresolved: &[crate::cloud_storage::SdkUnresolved],
    head: &str,
    dirty: bool,
    writes_locally: bool,
    head_manifest: Option<&ManifestProjection>,
) -> Option<CloudRepoData> {
    payload.boundary = stored.boundary.clone().map(|mut boundary| {
        boundary.fold_sdk_unresolved(sdk_unresolved);
        boundary
    });
    let this_build = crate::cloud_storage::ScannerBuild::current();
    let record_of_another_build = stored.pair_outcomes.as_ref().is_some_and(|record| {
        record.scanner_build.as_ref().map(|build| &build.commit)
            != this_build.as_ref().map(|build| &build.commit)
    });
    let manifest_moved = head_manifest.filter(|head| head.differs_from(stored));
    if let Some(head) = manifest_moved {
        head.apply(&mut payload);
    }
    let restamp = !writes_locally && stored.commit_hash != head;
    if !join_fields_changed(&payload, stored)
        && !(writes_locally && record_of_another_build)
        && manifest_moved.is_none()
        && !restamp
    {
        return None;
    }
    stamp_carried(&mut payload, head, dirty);
    Some(payload)
}

/// What a scan writes of a service's manifests, read at HEAD: `packages` and
/// its serialized `package_json`, and the component files its walk does not
/// open (carrick#5824). A changed component file is no input of the service,
/// so without the last a carried blob keeps the count of an older tree: a
/// service that gained its first `.vue` file would still state none.
///
/// The setup gate's `package_json_hash` is not part of it. It says which
/// manifests the stored detection, guidance and extraction config were made
/// from, and a carry makes none of them again: a carried blob keeps the
/// stored hash, so the next analysis of the service sees the manifests moved
/// and asks its setup again, as a full scan would have now.
#[derive(Debug, Clone)]
pub struct ManifestProjection {
    pub packages: crate::packages::Packages,
    pub package_json: Option<String>,
    pub component_files_unread: crate::boundary::Counted,
}

impl ManifestProjection {
    /// Whether a full scan would write another projection than `stored`
    /// holds. `package_json` is the sorted serialization of `packages`.
    fn differs_from(&self, stored: &CloudRepoData) -> bool {
        self.package_json != stored.package_json
            || stored.boundary.as_ref().is_some_and(|boundary| {
                boundary.component_files_unread.as_ref() != Some(&self.component_files_unread)
            })
    }

    fn apply(&self, payload: &mut CloudRepoData) {
        payload.packages = Some(self.packages.clone());
        payload.package_json = self.package_json.clone();
        if let Some(boundary) = payload.boundary.as_mut() {
            boundary.component_files_unread = Some(self.component_files_unread.clone());
        }
    }
}

/// Stamp a carried payload this run writes as this run's: its
/// inputs are unchanged since its stored commit, so its answers describe
/// `head` too, and a new commit keeps the cloud's (commit, scanner) write
/// dedupe from discarding it. It sent no file to the analyzer.
pub fn stamp_carried(payload: &mut CloudRepoData, head: &str, dirty: bool) {
    payload.commit_hash = head.to_string();
    payload.dirty = dirty.then_some(true);
    payload.last_updated = chrono::Utc::now();
    payload.scanner_build = crate::cloud_storage::ScannerBuild::current();
    if let Some(boundary) = payload.boundary.as_mut() {
        boundary.commit_hash = head.to_string();
        boundary.files_attempted = 0;
    }
}

#[cfg(test)]
mod tests {
    /// The untracked-entry gate in the gitignore check was rewritten for
    /// clippy::nonminimal_bool; every input combination keeps its result.
    #[test]
    fn untracked_entry_gate_rewrite_keeps_every_case() {
        for bits in 0..8u8 {
            let (path_under_governed, is_dir, governed_under_path) =
                (bits & 1 != 0, bits & 2 != 0, bits & 4 != 0);
            let old = !path_under_governed && !(is_dir && governed_under_path);
            let new = !(path_under_governed || is_dir && governed_under_path);
            assert_eq!(old, new, "inputs {bits:03b}");
        }
    }

    use super::*;

    const THIS: ThisRun<'static> = ThisRun {
        scanner_version: "1.0.0",
        cache_version: 7,
        asks_model: true,
        pr_run: false,
    };

    fn stored(commit: &str) -> CloudRepoData {
        let mut blob: CloudRepoData = serde_json::from_value(serde_json::json!({
            "repo_name": "mono",
            "service_name": "api",
            "endpoints": [],
            "calls": [],
            "mounts": [],
            "apps": {},
            "imported_handlers": [],
            "function_definitions": {},
            "config_json": "{\"serviceName\":\"api\"}",
            "package_json": null,
            "packages": null,
            "last_updated": "2026-10-01T00:00:00Z",
            "commit_hash": commit,
        }))
        .unwrap();
        blob.scanner_version = Some("1.0.0".to_string());
        blob.cache_version = Some(7);
        blob
    }

    fn changed(entries: &[(char, &str)]) -> Vec<ChangedPath> {
        entries
            .iter()
            .map(|(status, path)| ChangedPath {
                status: *status,
                path: path.to_string(),
            })
            .collect()
    }

    fn api_inputs() -> ServiceInputs {
        ServiceInputs {
            roots: vec![Root {
                dir: "apps/api".to_string(),
                left_out: vec!["apps/api/nested".to_string()],
            }],
            files: ["packages/types/x.ts".to_string()].into(),
            dirs: ["packages/shared".to_string()].into(),
            lookup_dirs: ["libs/util".to_string()].into(),
            ..ServiceInputs::default()
        }
    }

    fn decide_with(
        blob: Option<&CloudRepoData>,
        changes: Result<&[ChangedPath], &str>,
        inputs: ServiceInputs,
    ) -> Scope {
        decide(
            blob,
            THIS,
            Some("{\"serviceName\":\"api\"}"),
            changes,
            |_| false,
            |gitignore, inputs| gitignore_moves(gitignore, inputs, Some(&[]), |_, _, _| true),
            |_| false,
            |_| DependencyReach::Unread,
            || inputs,
        )
    }

    fn reason(scope: &Scope) -> Option<Reason> {
        match scope {
            Scope::Analysed { reason, .. } => Some(*reason),
            Scope::Carried { .. } => None,
        }
    }

    /// carrick#5307 review: a sibling whose code now defines a field of the
    /// printed schema the server was found to serve takes it away though no
    /// input of the server changed; its stored rows are not carried.
    #[test]
    fn a_service_whose_found_printed_schema_moved_is_not_carried() {
        use crate::operation::{GraphqlOperationKind, OperationKey};
        let key = |field: &str| OperationKey::graphql(GraphqlOperationKind::Query, field);
        let mut blob = stored("abcdef1234");
        blob.endpoints = ["widgets", "widget", "health"]
            .iter()
            .map(|field| crate::analyzer::ApiEndpointDetails {
                key: key(field),
                ..Default::default()
            })
            .collect();
        let asked: BTreeSet<String> = ["widgets", "widget", "health", "rates"]
            .iter()
            .map(|field| key(field).canonical())
            .collect();
        let served: BTreeSet<String> = ["widgets", "widget", "health"]
            .iter()
            .map(|field| key(field).canonical())
            .collect();
        let mut service = Config::default();
        service.printed_graphql.asked = asked.clone();
        service.printed_graphql.served = served.clone();
        assert_eq!(printed_schemas_moved(&service, &blob), None, "same reading");

        service.printed_graphql.served.clear();
        service.printed_graphql.files.clear();
        assert_eq!(
            printed_schemas_moved(&service, &blob)
                .as_ref()
                .and_then(reason),
            Some(Reason::ConfigChanged),
            "the print was taken away"
        );

        blob.endpoints.clear();
        service.printed_graphql.served = served;
        assert_eq!(
            printed_schemas_moved(&service, &blob)
                .as_ref()
                .and_then(reason),
            Some(Reason::ConfigChanged),
            "the print was gained"
        );

        // A service that declares its schema asks about none: as before.
        assert_eq!(printed_schemas_moved(&Config::default(), &blob), None);
    }

    #[test]
    fn a_stale_surface_entry_in_a_service_folder_changes_no_scope() {
        // A check killed at its budget left this in the tree (carrick#3246).
        let blob = stored("abcdef1234");
        let changes = changed(&[('A', "apps/api/src/__carrick_surface__.88794.1.ts")]);
        assert_eq!(
            decide_with(Some(&blob), Ok(&changes), api_inputs()),
            Scope::Carried {
                commit: "abcdef1234".to_string(),
                main_changed: false,
            }
        );
    }

    #[test]
    fn a_service_whose_inputs_did_not_change_is_carried() {
        let blob = stored("abcdef1234");
        let changes = changed(&[('M', "README.md"), ('M', "apps/web/src/a.ts")]);
        assert_eq!(
            decide_with(Some(&blob), Ok(&changes), api_inputs()),
            Scope::Carried {
                commit: "abcdef1234".to_string(),
                main_changed: false,
            }
        );
    }

    #[test]
    fn each_input_kind_analyses_the_service() {
        let blob = stored("abcdef1234");
        for (change, expected) in [
            (('M', "apps/api/src/server.ts"), Some(Reason::InputsChanged)),
            (('M', "apps/api/nested/src/a.ts"), None),
            (('M', "packages/types/x.ts"), Some(Reason::InputsChanged)),
            (
                ('M', "packages/shared/src/deep/y.ts"),
                Some(Reason::InputsChanged),
            ),
            (('A', "libs/util/index.tsx"), Some(Reason::InputsChanged)),
            (('M', "libs/util/other.ts"), None),
            (('D', "libs/util/other.ts"), Some(Reason::InputsChanged)),
            (('M', "apps/api2/x.ts"), None),
            (('M', "yarn.lock"), Some(Reason::RepoInputChanged)),
            (
                ('M', "apps/web/package.json"),
                Some(Reason::RepoInputChanged),
            ),
            (('M', "schema/a.graphqls"), Some(Reason::RepoInputChanged)),
            (('M', "apps/web/.gitignore"), None),
            (('M', "carrick.json"), Some(Reason::RepoInputChanged)),
            (('M', ".npmrc"), Some(Reason::RepoInputChanged)),
            (
                ('M', "apps/web/.yarnrc.yml"),
                Some(Reason::RepoInputChanged),
            ),
            (('M', ".yarnrc"), Some(Reason::RepoInputChanged)),
            (('M', "bunfig.toml"), Some(Reason::RepoInputChanged)),
            (('M', ".gitmodules"), Some(Reason::RepoInputChanged)),
            (('M', ".gitattributes"), Some(Reason::RepoInputChanged)),
            // CONFIG_EXTENSIONS is not a repo input.
            (('M', "packages/x/tsconfig.base.json"), None),
        ] {
            let changes = changed(&[change]);
            assert_eq!(
                reason(&decide_with(Some(&blob), Ok(&changes), api_inputs())),
                expected,
                "{change:?}"
            );
        }
    }

    /// The npm manifest publishes the input rule so carrick-cloud's push
    /// filter reads it rather than restating it (carrick#2234). It must equal
    /// the constants. On failure the message prints the whole expected field.
    #[test]
    fn npm_manifest_inputs_equal_the_constants() {
        let expected = serde_json::json!({
            "rule": INPUT_RULE,
            "source_extensions": crate::file_finder::SOURCE_EXTENSIONS,
            "repo_input_names": REPO_INPUT_NAMES,
            "repo_input_extensions": REPO_INPUT_EXTENSIONS,
            "config_extensions": CONFIG_EXTENSIONS,
            "derive_names": crate::service_derivation::DEPLOY_CONFIG,
        });
        assert_eq!(
            published_inputs(),
            expected,
            "npm/carrick/package.json carrickInputs differs from the constants; set it to:\n{}",
            serde_json::to_string_pretty(&expected).unwrap()
        );
    }

    fn published_inputs() -> serde_json::Value {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/npm/carrick/package.json");
        let manifest: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(path).expect("read npm manifest"))
                .expect("parse npm manifest");
        manifest["carrickInputs"].clone()
    }

    /// Rule 1 (see [`INPUT_RULE`]) over the parsed manifest field, which is
    /// what the cloud reads.
    fn rule_reads(field: &serde_json::Value, path: &str) -> bool {
        let list = |key: &str| -> Vec<String> {
            field[key]
                .as_array()
                .unwrap_or_else(|| panic!("{key} is not a list"))
                .iter()
                .map(|v| v.as_str().unwrap().to_lowercase())
                .collect()
        };
        let name = path.rsplit('/').next().unwrap_or(path).to_lowercase();
        let extension = name
            .rsplit_once('.')
            .filter(|(stem, ext)| !stem.is_empty() && !ext.is_empty())
            .map(|(_, ext)| ext);
        let named = list("repo_input_names")
            .into_iter()
            .chain(list("derive_names"))
            .any(|n| n == name);
        let by_extension = extension.is_some_and(|ext| {
            [
                "source_extensions",
                "repo_input_extensions",
                "config_extensions",
            ]
            .iter()
            .any(|key| list(key).iter().any(|e| e == ext))
        });
        named || by_extension || extension.is_none()
    }

    #[test]
    fn the_published_rule_reads_what_the_scanner_reads() {
        let field = published_inputs();
        let read = [
            "apps/api/src/server.ts",
            "SRC/A.TS",
            "src/__tests__/a.test.ts",
            "tests/fixtures/seed.ts",
            "e2e/y.ts",
            "src/a.stories.tsx",
            "packages/x/tsconfig.build.json",
            "deno/import_map.json",
            "src/data/fixture.json",
            "config.jsonc",
            "schema/a.graphqls",
            "deep/.gitignore",
            ".npmrc",
            "apps/web/.yarnrc.yml",
            ".yarnrc",
            "bunfig.toml",
            ".gitmodules",
            ".gitattributes",
            "services/api/Dockerfile",
            "vendor/submodule",
            "bin/cli",
        ];
        let not_read = [
            "docs/a.md",
            "img.png",
            "src/style.css",
            "src/lib.rs",
            "README.md",
            ".github/workflows/ci.yml",
        ];
        for p in read {
            assert!(rule_reads(&field, p), "{p} should be read");
            assert!(read_by_input_rule(p), "{p} should be read");
            // The scanner never reads less than the rule says.
            let scanner = is_repo_input(p)
                || crate::file_finder::is_scanned_source(Path::new(p), Path::new(""));
            assert!(!scanner || rule_reads(&field, p), "{p}");
        }
        for p in not_read {
            assert!(!rule_reads(&field, p), "{p} should not be read");
            assert!(!read_by_input_rule(p), "{p} should not be read");
            assert!(
                !is_repo_input(p)
                    && !crate::file_finder::is_scanned_source(Path::new(p), Path::new("")),
                "{p}"
            );
        }
    }

    /// carrick#5773: a stored generation that lost something for a passing
    /// reason is scanned again, by a run that asks a model and one that asks
    /// none; one whose losses all last is still carried.
    #[test]
    fn a_passing_loss_is_owed_and_a_lasting_one_is_carried() {
        use crate::passing_loss::fixtures::{row, site};
        use crate::request_summary::Stop;
        let changes: Vec<ChangedPath> = Vec::new();
        let no_model = ThisRun {
            asks_model: false,
            ..THIS
        };
        let scope = |blob: &CloudRepoData, run: ThisRun<'_>| {
            reason(&decide(
                Some(blob),
                run,
                Some("{\"serviceName\":\"api\"}"),
                Ok(&changes),
                |_| false,
                |_, _| false,
                |_| false,
                |_| DependencyReach::Unread,
                api_inputs,
            ))
        };
        let mut walk_lost = stored("abcdef1234");
        walk_lost.unread_sites_by_reason = Some([(Stop::WalkLost, 1)].into_iter().collect());
        let mut stopped_site = stored("abcdef1234");
        stopped_site.unread_sites_by_reason =
            Some([(Stop::CompilerStopped, 2)].into_iter().collect());
        let mut stopped_also = stored("abcdef1234");
        stopped_also.unread_sites_by_reason = Some([(Stop::Unanswered, 1)].into_iter().collect());
        stopped_also.unread_sites = Some(vec![site(Stop::Unanswered, &[Stop::CompilerStopped])]);
        let mut stopped_type = stored("abcdef1234");
        stopped_type.type_manifest = Some(vec![row("A", "src/a.ts", 3, Some("compiler_stopped"))]);
        for owed in [&walk_lost, &stopped_site, &stopped_also, &stopped_type] {
            assert_eq!(scope(owed, THIS), Some(Reason::StoredIncomplete));
            // A machine's check cannot repair the stored copy: it carries it.
            assert_eq!(scope(owed, no_model), None);
        }
        let Err(Scope::Analysed { detail, .. }) =
            stored_gate(Some(&stopped_type), THIS, Some("{\"serviceName\":\"api\"}"))
        else {
            panic!("a stored compiler stop is owed");
        };
        assert_eq!(
            detail,
            "the stored index has 0 site(s) and 1 type(s) the compiler stopped on, or a lost walk"
        );
        let mut lasting = stored("abcdef1234");
        lasting.unread_sites_by_reason = Some(
            [(Stop::Unanswered, 2), (Stop::RowsMissing, 1)]
                .into_iter()
                .collect(),
        );
        lasting.unread_sites = Some(vec![site(Stop::Unanswered, &[Stop::RowsMissing])]);
        lasting.type_manifest = Some(vec![
            row("A", "src/a.ts", 3, Some("declared")),
            row("B", "src/b.ts", 5, Some("budget_exhausted")),
        ]);
        assert_eq!(scope(&lasting, THIS), None);
        assert_eq!(scope(&lasting, no_model), None);
    }

    /// carrick#5784: two pushes in a row on a service whose walk is always
    /// lost. The first analyses it again for its stored loss and stores the
    /// loss with a mark; the second carries it. A new build, or an edit to
    /// the service, tries once more; a pull request run reads what it read.
    #[test]
    fn a_passing_loss_lost_again_on_its_retry_is_carried_until_the_build_or_the_service_changes() {
        use crate::request_summary::Stop;
        let unchanged: Vec<ChangedPath> = Vec::new();
        let edited = changed(&[('M', "apps/api/src/app.ts")]);
        let scope_of = |blob: &CloudRepoData, run: ThisRun<'_>, changes: &[ChangedPath]| {
            decide(
                Some(blob),
                run,
                Some("{\"serviceName\":\"api\"}"),
                Ok(changes),
                |_| false,
                |_, _| false,
                |_| false,
                |_| DependencyReach::Unread,
                api_inputs,
            )
        };
        // What a scan of the service writes: its walk lost again.
        let lost = || {
            let mut blob = stored("abcdef1234");
            blob.unread_sites_by_reason = Some([(Stop::WalkLost, 1)].into_iter().collect());
            blob
        };
        // Push 1: the stored copy holds the loss, unmarked: analysed again.
        let first = lost();
        let push_1 = scope_of(&first, THIS, &unchanged);
        assert_eq!(reason(&push_1), Some(Reason::StoredIncomplete));
        assert!(analysed_for_passing_loss(&push_1, Some(&first)));
        let mut written = lost();
        mark_passing_retry(
            &mut written,
            analysed_for_passing_loss(&push_1, Some(&first)),
            THIS,
        );
        assert_eq!(
            written.tried,
            vec![crate::cloud_storage::TriedMark {
                outcome: crate::cloud_storage::TriedOutcome::PassingLoss,
                at: "carrick 1.0.0 cache 7".to_string(),
            }]
        );
        // Push 2: the same build on the same inputs carries it.
        assert_eq!(reason(&scope_of(&written, THIS, &unchanged)), None);
        // A pull request run still reads it again.
        let pr = ThisRun {
            pr_run: true,
            ..THIS
        };
        assert_eq!(
            reason(&scope_of(&written, pr, &unchanged)),
            Some(Reason::StoredIncomplete)
        );
        // A new build tries once more: its gate compares the mark's build.
        let mut other_build = written.clone();
        other_build.tried[0].at = "carrick 0.9.0 cache 7".to_string();
        assert_eq!(
            reason(&scope_of(&other_build, THIS, &unchanged)),
            Some(Reason::StoredIncomplete)
        );
        // An edit analyses it for the edit; the fresh copy is not marked, so
        // its loss is tried once more on the next push.
        let push_edit = scope_of(&written, THIS, &edited);
        assert_eq!(reason(&push_edit), Some(Reason::InputsChanged));
        let mut after_edit = lost();
        after_edit.tried = written.tried.clone();
        mark_passing_retry(
            &mut after_edit,
            analysed_for_passing_loss(&push_edit, Some(&written)),
            THIS,
        );
        assert!(after_edit.tried.is_empty());
        assert_eq!(
            reason(&scope_of(&after_edit, THIS, &unchanged)),
            Some(Reason::StoredIncomplete)
        );
        // A retry that reads the site is stored clean and unmarked.
        let mut read = stored("abcdef1234");
        mark_passing_retry(&mut read, true, THIS);
        assert!(read.tried.is_empty());
    }

    /// A stored mark this build cannot read is no mark; a blob written
    /// before the field has none, and writes none.
    #[test]
    fn a_tried_mark_is_read_leniently_and_absent_on_old_blobs() {
        let old = stored("abcdef1234");
        assert!(old.tried.is_empty());
        assert!(
            !serde_json::to_value(&old)
                .unwrap()
                .as_object()
                .unwrap()
                .contains_key("tried")
        );
        let mut value = serde_json::to_value(&old).unwrap();
        value["tried"] = serde_json::json!([
            {"outcome": "passing_loss", "at": "carrick 1.0.0 cache 7"},
            {"outcome": "a_later_word", "at": "x"},
            "not a mark"
        ]);
        let read: CloudRepoData = serde_json::from_value(value.clone()).unwrap();
        assert_eq!(read.tried.len(), 1);
        value["tried"] = serde_json::json!({"outcome": "passing_loss"});
        let read: CloudRepoData = serde_json::from_value(value).unwrap();
        assert!(read.tried.is_empty());
    }

    #[test]
    fn the_stored_blob_decides_before_any_path_is_read() {
        let changes: Vec<ChangedPath> = Vec::new();
        assert_eq!(
            reason(&decide_with(None, Ok(&changes), api_inputs())),
            Some(Reason::NoStored)
        );
        let mut other = stored("abcdef1234");
        other.scanner_version = Some("0.9.0".to_string());
        assert_eq!(
            reason(&decide_with(Some(&other), Ok(&changes), api_inputs())),
            Some(Reason::OtherScanner)
        );
        let mut other_cache = stored("abcdef1234");
        other_cache.cache_version = Some(6);
        assert_eq!(
            reason(&decide_with(Some(&other_cache), Ok(&changes), api_inputs())),
            Some(Reason::OtherScanner)
        );
        let mut dirty = stored("abcdef1234");
        dirty.dirty = Some(true);
        assert_eq!(
            reason(&decide_with(Some(&dirty), Ok(&changes), api_inputs())),
            Some(Reason::StoredDirty)
        );
        let mut degraded = stored("abcdef1234");
        degraded.types_degraded = Some(crate::cloud_storage::TypeDegradation {
            stage: "capture".to_string(),
            detail: "died".to_string(),
        });
        assert_eq!(
            reason(&decide_with(Some(&degraded), Ok(&changes), api_inputs())),
            Some(Reason::StoredIncomplete)
        );
        let mut wrapped = stored("abcdef1234");
        wrapped.type_extraction_status = Some("machinery unwrapping disabled this run".to_string());
        assert_eq!(
            reason(&decide_with(Some(&wrapped), Ok(&changes), api_inputs())),
            Some(Reason::StoredIncomplete)
        );
        // A run that asks no model cannot ask for the config.
        let no_model = ThisRun {
            asks_model: false,
            ..THIS
        };
        let carried = decide(
            Some(&wrapped),
            no_model,
            Some("{\"serviceName\":\"api\"}"),
            Ok(&changes),
            |_| false,
            |_, _| false,
            |_| false,
            |_| DependencyReach::Unread,
            api_inputs,
        );
        assert_eq!(reason(&carried), None);
        // Candidates no model answered are owed to a run that asks one; a
        // run that asks none would owe them too (carrick#2826).
        let mut awaiting = stored("abcdef1234");
        awaiting.boundary = Some(crate::boundary::ServiceBoundary {
            candidates_awaiting_model: Some(2),
            ..Default::default()
        });
        assert_eq!(
            reason(&decide_with(Some(&awaiting), Ok(&changes), api_inputs())),
            Some(Reason::StoredIncomplete)
        );
        let carried = decide(
            Some(&awaiting),
            no_model,
            Some("{\"serviceName\":\"api\"}"),
            Ok(&changes),
            |_| false,
            |_, _| false,
            |_| false,
            |_| DependencyReach::Unread,
            api_inputs,
        );
        assert_eq!(reason(&carried), None);
        // A status beside a config is not this rule's: the config arrived,
        // and analysing again would ask for nothing new.
        let mut no_stub = stored("abcdef1234");
        no_stub.type_extraction_status =
            Some("v2 type capture degraded: no stub package was produced".to_string());
        no_stub.cached_extraction_config = Some(Default::default());
        assert_eq!(
            reason(&decide_with(Some(&no_stub), Ok(&changes), api_inputs())),
            None
        );
        let mut lost = stored("abcdef1234");
        lost.boundary = Some(crate::boundary::ServiceBoundary {
            files_lost: crate::boundary::Counted::new(2, Vec::new()),
            ..Default::default()
        });
        assert_eq!(
            reason(&decide_with(Some(&lost), Ok(&changes), api_inputs())),
            Some(Reason::StoredIncomplete)
        );
        // carrick#2488: a file lost for good is not owed, so a blob whose
        // only losses are final is complete; one owed file beside them is not.
        let mut lost_for_good = stored("abcdef1234");
        lost_for_good.boundary = Some(crate::boundary::ServiceBoundary {
            files_lost: crate::boundary::Counted::new(2, Vec::new()),
            final_losses: Some(crate::boundary::Counted::new(2, Vec::new())),
            ..Default::default()
        });
        assert_eq!(
            reason(&decide_with(
                Some(&lost_for_good),
                Ok(&changes),
                api_inputs()
            )),
            None
        );
        let mut one_owed = stored("abcdef1234");
        one_owed.boundary = Some(crate::boundary::ServiceBoundary {
            files_lost: crate::boundary::Counted::new(2, Vec::new()),
            final_losses: Some(crate::boundary::Counted::new(1, Vec::new())),
            ..Default::default()
        });
        assert_eq!(
            reason(&decide_with(Some(&one_owed), Ok(&changes), api_inputs())),
            Some(Reason::StoredIncomplete)
        );
        let mut reconfigured = stored("abcdef1234");
        reconfigured.config_json = Some("{\"serviceName\":\"api\",\"include\":[\"x\"]}".into());
        assert_eq!(
            reason(&decide_with(
                Some(&reconfigured),
                Ok(&changes),
                api_inputs()
            )),
            Some(Reason::ConfigChanged)
        );
        let blob = stored("abcdef1234");
        assert_eq!(
            reason(&decide_with(Some(&blob), Err("bad object"), api_inputs())),
            Some(Reason::CommitMissing)
        );
    }

    /// A laptop CLI is almost never the release CI scanned with. A run that
    /// asks no model and uploads nothing carries a blob another release wrote
    /// in this cache format, as `current_hosted_blobs` reads one in
    /// (carrick#2840); a run that asks the model still refuses it.
    #[test]
    fn a_run_without_the_model_carries_a_blob_another_release_wrote() {
        let changes: Vec<ChangedPath> = Vec::new();
        let no_model = ThisRun {
            asks_model: false,
            ..THIS
        };
        let decide_no_model = |blob: &CloudRepoData| {
            decide(
                Some(blob),
                no_model,
                Some("{\"serviceName\":\"api\"}"),
                Ok(&changes),
                |_| false,
                |_, _| false,
                |_| false,
                |_| DependencyReach::Unread,
                api_inputs,
            )
        };
        let mut other_release = stored("abcdef1234");
        other_release.scanner_version = Some("0.9.0".to_string());
        assert_eq!(
            decide_no_model(&other_release),
            Scope::Carried {
                commit: "abcdef1234".to_string(),
                main_changed: false,
            }
        );
        assert_eq!(
            reason(&decide_with(
                Some(&other_release),
                Ok(&changes),
                api_inputs()
            )),
            Some(Reason::OtherScanner)
        );
        let mut other_cache = stored("abcdef1234");
        other_cache.scanner_version = Some("0.9.0".to_string());
        other_cache.cache_version = Some(6);
        assert_eq!(
            reason(&decide_no_model(&other_cache)),
            Some(Reason::OtherScanner)
        );
    }

    #[test]
    fn inputs_that_cannot_be_read_whole_analyse_the_service() {
        let blob = stored("abcdef1234");
        let changes = changed(&[('M', "tools/other/x.ts")]);
        let unresolved = ServiceInputs {
            unresolved: vec![UnresolvedImport {
                at: "apps/api/src/a.ts imports nowhere".to_string(),
                could_be: CouldBe::Anything,
            }],
            ..api_inputs()
        };
        assert_eq!(
            reason(&decide_with(Some(&blob), Ok(&changes), unresolved)),
            Some(Reason::UnresolvedImport)
        );
        let unfollowed = || ServiceInputs {
            unfollowed_extends: vec![
                "@tsconfig/missing".to_string(),
                "../../tsconfig.base.json".to_string(),
            ],
            ..api_inputs()
        };
        // carrick#2826: only when a changed file is one it could name.
        for path in ["tools/missing.json", "tsconfig.base.json"] {
            assert_eq!(
                reason(&decide_with(
                    Some(&blob),
                    Ok(&changed(&[('A', path)])),
                    unfollowed()
                )),
                Some(Reason::ExtendsUnfollowed),
                "{path}"
            );
        }
        assert_eq!(
            reason(&decide_with(
                Some(&blob),
                Ok(&changed(&[('M', "tools/other/x.ts")])),
                unfollowed()
            )),
            None
        );
    }

    /// carrick#2826: an import nothing resolves keeps a service from being
    /// carried only when a changed path is one it could name.
    #[test]
    fn an_unresolved_import_analyses_only_when_it_could_name_a_change() {
        let blob = stored("abcdef1234");
        let inputs = |could_be: CouldBe| ServiceInputs {
            unresolved: vec![UnresolvedImport {
                at: "apps/api/src/a.ts imports ./shared/log".to_string(),
                could_be,
            }],
            ..api_inputs()
        };
        let elsewhere = changed(&[('M', "tools/other/log.ts")]);
        // Outside the roots, so only this rule can analyse the service.
        let copy = || CouldBe::Path("build/shared/log".to_string());
        assert_eq!(
            reason(&decide_with(Some(&blob), Ok(&elsewhere), inputs(copy()))),
            None,
            "a build-time copy that is not on disk names no changed file"
        );
        for path in ["build/shared/log.ts", "build/shared/log/index.ts"] {
            assert_eq!(
                reason(&decide_with(
                    Some(&blob),
                    Ok(&changed(&[('A', path)])),
                    inputs(copy())
                )),
                Some(Reason::UnresolvedImport),
                "{path} is what the import would name"
            );
        }
        assert!(!copy().names("build/shared/logger.ts"));
        assert_eq!(
            reason(&decide_with(
                Some(&blob),
                Ok(&elsewhere),
                inputs(CouldBe::Named("vite".to_string()))
            )),
            None,
            "a package that is not installed changes through its manifest"
        );
        assert_eq!(
            reason(&decide_with(
                Some(&blob),
                Ok(&changed(&[('M', "tools/other/components/Button.tsx")])),
                inputs(CouldBe::Named("components/Button".to_string()))
            )),
            Some(Reason::UnresolvedImport),
            "a bare specifier a baseUrl could map onto a changed file"
        );
        assert_eq!(
            reason(&decide_with(
                Some(&blob),
                Ok(&changed(&[('A', "tools/gen/client/index.ts")])),
                inputs(CouldBe::Under("tools/gen/client/".to_string()))
            )),
            Some(Reason::UnresolvedImport),
            "a missing alias target that has appeared"
        );
    }

    /// carrick#5345: an alias whose target is missing on the checkout names
    /// only the paths its mapping probed, not the whole source folder it maps
    /// onto. A README or a test under that folder moves nothing the import
    /// could resolve to; the file the mapping probes does.
    #[test]
    fn a_missing_alias_target_names_only_the_paths_its_mapping_probes() {
        let (repo, _) = committed_repo(&[
            ("package.json", r#"{ "name": "mono", "private": true }"#),
            (
                "tsconfig.json",
                r#"{ "compilerOptions": { "paths": { "@/*": ["./src/*"] } } }"#,
            ),
            (
                "src/app.ts",
                "import { client } from \"@/gen/client\";\nexport const app = client;\n",
            ),
            (
                "src/app.test.ts",
                "import { app } from \"./app\";\nexport const t = app;\n",
            ),
            ("src/notes.md", "notes\n"),
        ]);
        let repo_path = repo.path().to_string_lossy().to_string();
        let top = crate::git_state::toplevel(&repo_path).unwrap();
        let service: Config = serde_json::from_value(serde_json::json!({
            "name": "api",
            "directory": ".",
        }))
        .unwrap();
        let inputs = || service_inputs(&repo_path, &top, &service, &ClosureReads::default());
        let blob = stored("abcdef1234");
        let decide =
            |change: &[ChangedPath]| reason(&decide_with(Some(&blob), Ok(change), inputs()));

        assert_eq!(
            decide(&changed(&[('M', "src/notes.md")])),
            None,
            "a README under the mapped folder cannot make the import resolve"
        );
        assert_ne!(
            decide(&changed(&[('M', "src/app.test.ts")])),
            Some(Reason::UnresolvedImport),
            "a test under the mapped folder is not the import's target"
        );
        assert_ne!(
            decide(&changed(&[('M', "src/other.ts")])),
            Some(Reason::UnresolvedImport),
            "a file under the folder that the mapping did not probe"
        );
        for path in ["src/gen/client.ts", "src/gen/client/index.ts"] {
            assert_eq!(
                decide(&changed(&[('A', path)])),
                Some(Reason::UnresolvedImport),
                "{path} is what the mapping probes"
            );
        }
    }

    /// carrick#4569: the repository root, spelt as a relative `.` (the run's
    /// path on the Action) or as a path that walks back to it, is the empty
    /// relative path, not "outside the tree"; both answerers agree.
    #[test]
    fn the_repository_root_is_the_empty_relative_path() {
        let top = std::env::current_dir().unwrap().canonicalize().unwrap();
        for root in [".", "./", "src/..", "./src/../."] {
            assert_eq!(
                top_relative(&top, Path::new(root)),
                Some(String::new()),
                "{root}"
            );
            assert_eq!(
                ClosureReads::default().top_relative(&top, Path::new(root)),
                Some(String::new()),
                "{root} through the shared reads"
            );
        }
        assert_eq!(
            top_relative(&top, Path::new("./src")),
            Some("src".to_string()),
            "a named path is unchanged"
        );
    }

    /// carrick#4569: a root service reads the whole tree, a nested service
    /// beside it keeps its own directory out of the root's roots.
    #[test]
    fn a_root_service_reads_the_tree_beside_a_nested_service() {
        let (repo, _) = committed_repo(&[
            ("package.json", r#"{ "name": "mono", "private": true }"#),
            ("src/main.ts", "export const main = 1;\n"),
            ("apps/web/package.json", r#"{ "name": "web" }"#),
            ("apps/web/src/page.ts", "export const page = 1;\n"),
        ]);
        let repo_path = repo.path().to_string_lossy().to_string();
        let top = crate::git_state::toplevel(&repo_path).unwrap();
        let mut root: Config = serde_json::from_value(serde_json::json!({
            "name": "root",
            "directory": ".",
        }))
        .unwrap();
        root.nested_directories = vec!["apps/web".to_string()];
        let inputs = service_inputs(&repo_path, &top, &root, &ClosureReads::default());
        assert_eq!(inputs.roots.len(), 1, "{:?}", inputs.roots);
        assert_eq!(inputs.roots[0].dir, "");
        assert_eq!(inputs.roots[0].left_out, ["apps/web"]);
    }

    #[test]
    fn an_include_entry_is_read_up_to_its_first_wildcard() {
        assert_eq!(static_prefix("./types/**/*.d.ts"), PathBuf::from("types"));
        assert_eq!(static_prefix("../../types"), PathBuf::from("../../types"));
        assert_eq!(static_prefix("src/*"), PathBuf::from("src"));
        assert_eq!(static_prefix("**/*"), PathBuf::new());
    }

    #[test]
    fn join_fields_compare_as_sets_and_absent_is_empty() {
        let stored = stored("abcdef1234");
        let mut payload = stored.clone();
        payload.compat_verdicts = Some(Vec::new());
        payload.sdk_edges = Some(Vec::new());
        assert!(!join_fields_changed(&payload, &stored));
        payload.boundary = Some(crate::boundary::ServiceBoundary::default());
        assert!(join_fields_changed(&payload, &stored));
    }

    /// carrick#3104: a carried consumer is rewritten when its stored pair
    /// outcomes' rows differ, and not when only their stamps do.
    #[test]
    fn stored_pair_outcomes_compare_by_their_rows() {
        use crate::cloud_storage::{StoredPairOutcome, StoredPairOutcomes};
        let row = |hash: &str| StoredPairOutcome {
            pair_key: "api/P~web/C".to_string(),
            spec_hash: hash.to_string(),
            judged: true,
            bucket: crate::services::type_sidecar::VerdictBucket::Compatible,
            gate: None,
            diagnostic: None,
            resolved: true,
            unresolved_reason: None,
            notes: Vec::new(),
            consumer_reads: Vec::new(),
            producer_surface_hash: None,
            consumer_surface_hash: None,
            left_to_consumer: false,
        };
        let record = |commit: &str, hash: &str| StoredPairOutcomes {
            version: crate::cloud_storage::PAIR_OUTCOMES_VERSION,
            commit: commit.to_string(),
            scanner_build: None,
            outcomes: vec![row(hash)],
        };
        let mut stored = stored("abcdef1234");
        stored.pair_outcomes = Some(record("abcdef1234", "aa"));
        let mut payload = stored.clone();
        payload.pair_outcomes = Some(record("fedcba4321", "aa"));
        assert!(!join_fields_changed(&payload, &stored), "stamps only");
        payload.pair_outcomes = Some(record("fedcba4321", "bb"));
        assert!(join_fields_changed(&payload, &stored), "a moved spec_hash");
        payload.pair_outcomes = None;
        assert!(join_fields_changed(&payload, &stored), "no record any more");
    }

    #[test]
    fn a_stamped_carried_payload_names_this_run() {
        let mut payload = stored("abcdef1234");
        payload.boundary = Some(crate::boundary::ServiceBoundary {
            commit_hash: "abcdef1234".to_string(),
            files_attempted: 3,
            ..Default::default()
        });
        stamp_carried(&mut payload, "1234567fff", false);
        assert_eq!(payload.commit_hash, "1234567fff");
        assert_eq!(payload.dirty, None);
        let boundary = payload.boundary.unwrap();
        assert_eq!(boundary.commit_hash, "1234567fff");
        assert_eq!(boundary.files_attempted, 0);
    }

    // --- carrick#2228: main's copy judged by each service's inputs ---

    use crate::git_state::tests::{committed_repo, git_in, partial_clone_without_remote};
    use crate::pr_baseline::{MainCopy, main_copy};

    /// Three services: `web` imports a file of `api` by a relative path, and
    /// `worker` imports a workspace package by name.
    fn workspace() -> (tempfile::TempDir, String, Vec<Config>) {
        let (repo, a) = committed_repo(&[
            (
                "package.json",
                r#"{ "name": "mono", "private": true, "workspaces": ["apps/*", "packages/*"] }"#,
            ),
            (
                "packages/shared/package.json",
                r#"{ "name": "@fixture/shared", "main": "src/x.ts" }"#,
            ),
            ("packages/shared/src/x.ts", "export const x = 1;\n"),
            ("apps/api/package.json", r#"{ "name": "api" }"#),
            ("apps/api/src/server.ts", "export const server = 1;\n"),
            (
                "apps/api/src/types.ts",
                "export interface Order { id: string }\n",
            ),
            ("apps/web/package.json", r#"{ "name": "web" }"#),
            (
                "apps/web/src/checkout.ts",
                "import type { Order } from \"../../api/src/types\";\nexport const o: Order | null = null;\n",
            ),
            (
                "apps/worker/package.json",
                r#"{ "name": "worker", "dependencies": { "@fixture/shared": "*" } }"#,
            ),
            (
                "apps/worker/src/job.ts",
                "import { x } from \"@fixture/shared\";\nexport const job = x;\n",
            ),
            ("README.md", "readme\n"),
        ]);
        let services = ["api", "web", "worker"]
            .iter()
            .map(|name| {
                serde_json::from_value(serde_json::json!({
                    "name": name,
                    "directory": format!("apps/{name}"),
                }))
                .unwrap()
            })
            .collect();
        (repo, a, services)
    }

    /// A type named only through `import('./x').T` or a triple-slash
    /// reference is still read by the service, so a change to that file
    /// reaches it.
    #[test]
    fn a_type_position_import_is_an_edge_of_the_closure() {
        let (repo, _) = committed_repo(&[
            ("package.json", r#"{ "name": "mono", "private": true }"#),
            ("apps/api/package.json", r#"{ "name": "api" }"#),
            ("apps/api/src/server.ts", "export const server = 1;\n"),
            (
                "apps/api/src/types.ts",
                "export interface Order { id: string }\n",
            ),
            (
                "apps/api/src/globals.d.ts",
                "interface Extra { n: number }\n",
            ),
            ("apps/web/package.json", r#"{ "name": "web" }"#),
            (
                "apps/web/src/checkout.ts",
                "/// <reference path=\"../../api/src/globals.d.ts\" />\nexport type T = import('../../api/src/types').Order;\n",
            ),
        ]);
        let repo_path = repo.path().to_string_lossy().to_string();
        let top = crate::git_state::toplevel(&repo_path).unwrap();
        let web: Config = serde_json::from_value(serde_json::json!({
            "name": "web",
            "directory": "apps/web",
        }))
        .unwrap();
        let inputs = service_inputs(&repo_path, &top, &web, &ClosureReads::default());
        for file in ["apps/api/src/types.ts", "apps/api/src/globals.d.ts"] {
            assert!(inputs.files.contains(file), "{file} in {:?}", inputs.files);
        }
    }

    /// Walk P4: a change to a hub reaches every file that imports it through
    /// any number of imports (a direct importer, an indirect one, one behind
    /// a barrel's `export *`, and one that imports only its types), and no
    /// file that does not.
    #[test]
    fn the_reverse_closure_of_a_hub_is_every_file_that_imports_it_through_any_depth() {
        let (repo, _) = committed_repo(&[
            ("package.json", r#"{ "name": "api" }"#),
            (
                "hub.ts",
                "export type Hub = { id: string };\nexport function hub(): Hub { return { id: 'a' }; }\n",
            ),
            (
                "a.ts",
                "import { hub } from './hub';\nexport const a = hub();\n",
            ),
            ("b.ts", "import { a } from './a';\nexport const b = a;\n"),
            ("barrel.ts", "export * from './hub';\n"),
            (
                "c.ts",
                "import { hub } from './barrel';\nexport const c = hub();\n",
            ),
            ("d.ts", "export const d = 1;\n"),
            (
                "e.ts",
                "import type { Hub } from './hub';\nexport type E = Hub;\n",
            ),
        ]);
        let repo_path = std::fs::canonicalize(repo.path())
            .unwrap()
            .to_string_lossy()
            .to_string();
        let service: Config = serde_json::from_value(serde_json::json!({ "name": "api" })).unwrap();
        let seeds: BTreeSet<PathBuf> = [Path::new(&repo_path).join("hub.ts")].into();
        let closure = reverse_closure(&repo_path, &service, &ClosureReads::default(), &seeds);
        let names: BTreeSet<String> = closure
            .files
            .iter()
            .map(|file| {
                file.strip_prefix(&repo_path)
                    .unwrap()
                    .to_string_lossy()
                    .to_string()
            })
            .collect();
        let expected: BTreeSet<String> = ["hub.ts", "a.ts", "b.ts", "barrel.ts", "c.ts", "e.ts"]
            .into_iter()
            .map(str::to_string)
            .collect();
        assert_eq!(names, expected);
        assert!(closure.unresolved.is_empty(), "{:?}", closure.unresolved);
        // With nothing changed, nothing is reached.
        let none = reverse_closure(
            &repo_path,
            &service,
            &ClosureReads::default(),
            &BTreeSet::new(),
        );
        assert!(none.files.is_empty());
    }

    /// Walk P4: a change anywhere in a workspace package reaches the files
    /// that import the package by name, even when the entry the resolver picks
    /// does not import the changed file (the compiler may pick another).
    #[test]
    fn a_change_in_a_workspace_package_reaches_its_importers_whatever_the_entry_imports() {
        let (repo, _) = committed_repo(&[
            (
                "package.json",
                r#"{ "name": "mono", "private": true, "workspaces": ["apps/*", "packages/*"] }"#,
            ),
            (
                "packages/shared/package.json",
                r#"{ "name": "@fixture/shared", "main": "src/index.ts" }"#,
            ),
            ("packages/shared/src/index.ts", "export const x = 1;\n"),
            ("packages/shared/src/extra.ts", "export const y = 2;\n"),
            ("apps/api/package.json", r#"{ "name": "api" }"#),
            (
                "apps/api/src/job.ts",
                "import { x } from \"@fixture/shared\";\nexport const job = x;\n",
            ),
            ("apps/api/src/alone.ts", "export const alone = 1;\n"),
        ]);
        let repo_path = std::fs::canonicalize(repo.path())
            .unwrap()
            .to_string_lossy()
            .to_string();
        let service: Config = serde_json::from_value(serde_json::json!({
            "name": "api",
            "directory": "apps/api",
        }))
        .unwrap();
        let seeds: BTreeSet<PathBuf> =
            [Path::new(&repo_path).join("packages/shared/src/extra.ts")].into();
        let closure = reverse_closure(&repo_path, &service, &ClosureReads::default(), &seeds);
        let names: BTreeSet<String> = closure
            .files
            .iter()
            .map(|file| {
                file.strip_prefix(&repo_path)
                    .unwrap()
                    .to_string_lossy()
                    .to_string()
            })
            .collect();
        assert!(names.contains("apps/api/src/job.ts"), "{names:?}");
        assert!(!names.contains("apps/api/src/alone.ts"), "{names:?}");
    }

    /// Walk P4: a file with an import the resolver cannot place may read any
    /// changed file, so it and its importers join the closure of any change.
    #[test]
    fn a_file_with_an_unplaced_import_and_its_importers_join_any_change() {
        let (repo, _) = committed_repo(&[
            ("package.json", r#"{ "name": "api" }"#),
            ("changed.ts", "export const changed = 1;\n"),
            (
                "odd.ts",
                "import { x } from './not-here';\nexport const odd = x;\n",
            ),
            (
                "user.ts",
                "import { odd } from './odd';\nexport const user = odd;\n",
            ),
            ("alone.ts", "export const alone = 1;\n"),
        ]);
        let repo_path = std::fs::canonicalize(repo.path())
            .unwrap()
            .to_string_lossy()
            .to_string();
        let service: Config = serde_json::from_value(serde_json::json!({ "name": "api" })).unwrap();
        let seeds: BTreeSet<PathBuf> = [Path::new(&repo_path).join("changed.ts")].into();
        let closure = reverse_closure(&repo_path, &service, &ClosureReads::default(), &seeds);
        let names: BTreeSet<String> = closure
            .files
            .iter()
            .map(|file| {
                file.strip_prefix(&repo_path)
                    .unwrap()
                    .to_string_lossy()
                    .to_string()
            })
            .collect();
        let expected: BTreeSet<String> = ["changed.ts", "odd.ts", "user.ts"]
            .into_iter()
            .map(str::to_string)
            .collect();
        assert_eq!(names, expected);
    }

    /// Services that reach the same file share one read of it: the closure
    /// walk of one tree parses each file once, whichever services reach it,
    /// and each service's inputs are what a walk of its own would give.
    #[test]
    fn services_that_reach_one_file_parse_it_once() {
        let (repo, _, services) = workspace();
        let repo_path = repo.path().to_string_lossy().to_string();
        let top = crate::git_state::toplevel(&repo_path).unwrap();
        let shared = ClosureReads::default();
        let mut parsed_alone = 0;
        for service in &services {
            let alone = ClosureReads::default();
            assert_eq!(
                service_inputs(&repo_path, &top, service, &shared),
                service_inputs(&repo_path, &top, service, &alone),
                "{:?}",
                service.service_name
            );
            parsed_alone += alone.parsed.get();
        }
        // `web` reaches `api`'s types file, which `api` parsed already.
        assert!(
            shared.parsed.get() < parsed_alone,
            "{} parsed shared, {parsed_alone} alone",
            shared.parsed.get()
        );
        let before = shared.parsed.get();
        for service in &services {
            service_inputs(&repo_path, &top, service, &shared);
        }
        assert_eq!(shared.parsed.get(), before, "a second walk parses nothing");
    }

    fn commit_edit(repo: &Path, path: &str, contents: &str) -> String {
        std::fs::write(repo.join(path), contents).unwrap();
        git_in(repo, &["add", "-A"]);
        git_in(repo, &["commit", "-qm", path]);
        git_in(repo, &["rev-parse", "HEAD"])
    }

    fn copy_at(service: &str, commit: &str) -> CloudRepoData {
        let mut copy = stored(commit);
        copy.service_name = Some(service.to_string());
        copy.scanner_version = Some(env!("CARGO_PKG_VERSION").to_string());
        copy
    }

    fn judged(
        repo: &Path,
        services: &[Config],
        main_self: &[CloudRepoData],
        base: &str,
    ) -> MainCopy {
        stale_services(repo, services, main_self, base).for_all()
    }

    /// Main's copy judged service by service against `base`, as a pull
    /// request run judges it (F1).
    fn stale_services(
        repo: &Path,
        services: &[Config],
        main_self: &[CloudRepoData],
        base: &str,
    ) -> crate::pr_baseline::CopyJudgement {
        let repo_path = repo.to_string_lossy();
        let changes = ChangedSince::new(&repo_path, &[], &[]);
        let judge = CopyAgainstBase::new(&repo_path, services, &changes);
        main_copy(
            main_self,
            Some(base),
            |copy, base| judge.differs(copy, base),
            |_| panic!("this scanner wrote every copy"),
        )
    }

    /// Main moved past services it does not touch: `api` was re-stored at B,
    /// `web` and `worker` stay at A, and nothing they read changed between A
    /// and B. A PR from B that edits `worker` compares with main's copy.
    /// The whole-tree comparison called it stale.
    #[test]
    fn a_copy_stored_before_a_change_it_does_not_read_is_current() {
        let (repo, a, services) = workspace();
        let b = commit_edit(
            repo.path(),
            "apps/api/src/server.ts",
            "export const server = 2;\n",
        );
        let main_self = [
            copy_at("api", &b),
            copy_at("web", &a),
            copy_at("worker", &a),
        ];
        std::fs::write(
            repo.path().join("apps/worker/src/job.ts"),
            "import { x } from \"@fixture/shared\";\nexport const job = x + 1;\n",
        )
        .unwrap();
        assert_eq!(
            judged(repo.path(), &services, &main_self, &b),
            MainCopy::Current
        );
        // What the whole trees say, for the same copy.
        let whole = main_copy(
            &main_self,
            Some(&b),
            |copy, base| {
                crate::git_state::differs_under(
                    &repo.path().to_string_lossy(),
                    &copy.commit_hash,
                    base,
                )
                .ok()
            },
            |_| false,
        );
        assert_eq!(whole.for_all(), MainCopy::Stale);
    }

    /// A change on main to a file `web` imports from `api`'s root leaves
    /// `web`'s copy at A stale.
    #[test]
    fn a_copy_stored_before_a_change_it_reads_is_stale() {
        let (repo, a, services) = workspace();
        let b = commit_edit(
            repo.path(),
            "apps/api/src/types.ts",
            "export interface Order { id: string; total: number }\n",
        );
        let main_self = [
            copy_at("api", &b),
            copy_at("web", &a),
            copy_at("worker", &a),
        ];
        assert_eq!(
            judged(repo.path(), &services, &main_self, &b),
            MainCopy::Stale
        );
    }

    /// A PR that edits a file outside `worker`'s roots that `worker` reads:
    /// its inputs on this tree may not be the base's, so the whole trees are
    /// compared, as before.
    #[test]
    fn a_pr_editing_an_outside_input_falls_back_to_the_whole_tree() {
        let (repo, a, services) = workspace();
        let b = commit_edit(
            repo.path(),
            "apps/api/src/server.ts",
            "export const server = 2;\n",
        );
        let main_self = [
            copy_at("api", &b),
            copy_at("web", &a),
            copy_at("worker", &a),
        ];
        std::fs::write(
            repo.path().join("packages/shared/src/x.ts"),
            "export const x = 2;\n",
        )
        .unwrap();
        assert_eq!(
            judged(repo.path(), &services, &main_self, &b),
            MainCopy::Stale
        );
    }

    /// carrick#3697: on a checkout of the PR's own head, what main changed
    /// after the PR branched is no edit of the PR's. Main edited `worker`'s
    /// outside input after the fork and re-stored `worker` there; a later
    /// main commit touches only `api`. The PR edits `worker`'s own file, so
    /// `worker`'s copy is main's at the base. Read from the raw base, main's
    /// edit read as the PR's and sent the judge to the whole tree.
    #[test]
    fn copy_judge_reads_the_fork_point_on_a_head_checkout() {
        let (repo, fork, services) = workspace();
        let dir = repo.path();
        let stored = commit_edit(dir, "packages/shared/src/x.ts", "export const x = 2;\n");
        let base = commit_edit(dir, "apps/api/src/server.ts", "export const server = 2;\n");
        git_in(dir, &["checkout", "-q", "-b", "pr", &fork]);
        commit_edit(
            dir,
            "apps/worker/src/job.ts",
            "import { x } from \"@fixture/shared\";\nexport const job = x + 1;\n",
        );
        let main_self = [
            copy_at("api", &base),
            copy_at("web", &base),
            copy_at("worker", &stored),
        ];
        assert_eq!(judged(dir, &services, &main_self, &base), MainCopy::Current);
    }

    /// F1: a copy whose services all sit at one commit, as every uploading
    /// run leaves it, is judged service by service too. Main edited only
    /// `api`'s own file since: `api` is stale, and `web`, which imports
    /// another file of `api`, and `worker` are main's at the base. The
    /// whole-tree judge called every service stale.
    #[test]
    fn a_one_commit_copy_is_judged_per_service() {
        let (repo, a, services) = workspace();
        let b = commit_edit(
            repo.path(),
            "apps/api/src/server.ts",
            "export const server = 2;\n",
        );
        let one_commit = [
            copy_at("api", &a),
            copy_at("web", &a),
            copy_at("worker", &a),
        ];
        let judgement = stale_services(repo.path(), &services, &one_commit, &b);
        assert_eq!(judgement.stale, BTreeSet::from(["api".to_string()]));
        assert!(!judgement.whole);
        assert_eq!(
            judgement.for_sides(&[Some("web"), Some("worker")]),
            MainCopy::Current
        );
        assert_eq!(
            judgement.for_sides(&[Some("api"), Some("web")]),
            MainCopy::Stale
        );
        // A side the row does not name could be `api`.
        assert_eq!(judgement.for_sides(&[None]), MainCopy::Stale);
    }

    /// F1: an import the closure walk cannot place keeps a copy stale only
    /// for a changed path it could name, the rule that carries a service on
    /// a push scan (`CouldBe::names`), not the whole tree.
    #[test]
    fn an_unresolved_import_judges_the_copy_by_what_it_could_name() {
        let (repo, _, services) = workspace();
        // `worker` imports a relative file that is not there yet: the import
        // could be that file under any extension the resolver tries.
        let job = "import { x } from \"@fixture/shared\";\nimport { g } from \"./gen/client\";\nexport const job = x + g;\n";
        let a2 = commit_edit(repo.path(), "apps/worker/src/job.ts", job);
        let worker = |at: &str| [copy_at("worker", at)];
        // Main edits `api`, which the alias could not name.
        let b = commit_edit(
            repo.path(),
            "apps/api/src/server.ts",
            "export const server = 2;\n",
        );
        assert_eq!(
            stale_services(repo.path(), &services, &worker(&a2), &b).stale,
            BTreeSet::new(),
            "a change the unplaced import could not name"
        );
        // Main adds the file the import could name.
        std::fs::create_dir_all(repo.path().join("apps/worker/src/gen")).unwrap();
        let c = commit_edit(
            repo.path(),
            "apps/worker/src/gen/client.ts",
            "export const g = 1;\n",
        );
        assert_eq!(
            stale_services(repo.path(), &services, &worker(&b), &c).stale,
            BTreeSet::from(["worker".to_string()]),
            "a change the unplaced import could name"
        );
    }

    /// A base this clone does not hold gets the answer it always got. A copy
    /// whose services all sit at one commit is judged by what each service
    /// reads (F1): a README edit moves nothing any of them reads.
    #[test]
    fn an_unknown_base_and_a_one_commit_copy_are_judged_as_before() {
        let (repo, a, services) = workspace();
        let b = commit_edit(repo.path(), "README.md", "changed\n");
        let mixed = [
            copy_at("api", &b),
            copy_at("web", &a),
            copy_at("worker", &a),
        ];
        assert_eq!(
            judged(repo.path(), &services, &mixed, &"f".repeat(40)),
            MainCopy::Current
        );
        let one_commit = [
            copy_at("api", &a),
            copy_at("web", &a),
            copy_at("worker", &a),
        ];
        assert_eq!(
            judged(repo.path(), &services, &one_commit, &b),
            MainCopy::Current,
            "a README change moves nothing a service reads"
        );
    }

    /// A blobless clone holds both commits' trees but not the stored commit's
    /// copy of a file that changed since, and no remote answers. Whether the
    /// trees differ is a question about trees: it is answered offline, and a
    /// copy stored before that change is stale (carrick#2365). Some git
    /// versions read file contents for `git diff --quiet`, fail to fetch them
    /// and leave the copy counted as current. A full clone answers the same.
    #[test]
    fn a_blobless_clone_compares_trees_without_fetching_contents() {
        for filter in [true, false] {
            let (_root, clone, base) = partial_clone_without_remote(filter);
            let head = git_in(&clone, &["rev-parse", "HEAD"]);
            assert_eq!(
                crate::git_state::differs_under(&clone.to_string_lossy(), &base, &head),
                Ok(true),
                "blobless: {filter}"
            );
            assert_eq!(
                judged(&clone, &[], &[copy_at("api", &base)], &head),
                MainCopy::Stale,
                "blobless: {filter}"
            );
        }
    }

    // --- carrick#2565 / carrick#2566: what a carried service ignores ---

    /// The scan's own `ThisRun` for blobs `copy_at` writes at the crate's
    /// version.
    fn this_scanner() -> ThisRun<'static> {
        ThisRun {
            scanner_version: env!("CARGO_PKG_VERSION"),
            cache_version: 7,
            asks_model: true,
            pr_run: false,
        }
    }

    /// Each service stored at `commit` with the config this run reads for it.
    fn stored_at(services: &[Config], commit: &str) -> Vec<CloudRepoData> {
        services
            .iter()
            .map(|service| {
                let mut copy = copy_at(service.service_name.as_deref().unwrap(), commit);
                copy.config_json = serde_json::to_string(service).ok();
                copy
            })
            .collect()
    }

    fn scopes_of(
        repo: &Path,
        services: &[Config],
        blobs: &[CloudRepoData],
        stored_names: &[Option<String>],
    ) -> Vec<Scope> {
        let repo = repo.to_string_lossy();
        plan(
            &repo,
            services,
            &ChangedSince::new(&repo, services, stored_names),
            |service| {
                blobs
                    .iter()
                    .find(|blob| blob.service_name == service.service_name)
            },
            this_scanner(),
            None,
        )
        .scopes
    }

    fn names_of(services: &[Config]) -> Vec<Option<String>> {
        services.iter().map(|s| s.service_name.clone()).collect()
    }

    fn carried(scopes: &[Scope]) -> Vec<bool> {
        scopes.iter().map(Scope::is_carried).collect()
    }

    fn reasons(scopes: &[Scope]) -> Vec<Option<Reason>> {
        scopes.iter().map(reason).collect()
    }

    fn write_config(repo: &Path) {
        std::fs::write(repo.join("carrick.json"), "{ \"services\": [] }").unwrap();
    }

    /// F1-D6: on a pull request, a service the PR's own change leaves alone
    /// is carried at its stored copy, marked `main_changed` when main changed
    /// what it reads after that copy; a service the PR touches keeps the
    /// push scan's answer exactly; and a copy whose commit git cannot list
    /// keeps the push scan's answer too.
    #[test]
    fn a_pull_request_carries_what_only_main_changed() {
        let (repo, a, services) = workspace();
        let blobs = stored_at(&services, &a);
        // Main changes `api` after its index: that commit is the PR's base.
        let base = commit_edit(
            repo.path(),
            "apps/api/src/server.ts",
            "export const server = 2;\n",
        );
        // The PR edits `web` alone.
        commit_edit(
            repo.path(),
            "apps/web/src/checkout.ts",
            "import type { Order } from \"../../api/src/types\";\nexport const o: Order | null = null;\nexport const n = 1;\n",
        );
        let repo_path = repo.path().to_string_lossy().into_owned();
        let plan_with = |blobs: &[CloudRepoData], pr_base: Option<&str>| {
            plan_in(
                &repo_path,
                &services,
                &ChangedSince::new(&repo_path, &services, &names_of(&services)),
                |service| {
                    blobs
                        .iter()
                        .find(|blob| blob.service_name == service.service_name)
                },
                this_scanner(),
                None,
                pr_base,
            )
        };
        let on_push = plan_with(&blobs, None);
        assert_eq!(on_push.pr, None);
        let on_pr = plan_with(&blobs, Some(&base));
        assert_eq!(
            on_pr.scopes[0],
            Scope::Carried {
                commit: a.clone(),
                main_changed: true,
            },
            "api: only main changed it"
        );
        assert_eq!(
            on_pr.scopes[1], on_push.scopes[1],
            "web: the PR changed it, so the push answer stands"
        );
        assert_eq!(reason(&on_pr.scopes[1]), Some(Reason::InputsChanged));
        assert_eq!(
            on_pr.scopes[2],
            Scope::Carried {
                commit: a.clone(),
                main_changed: false,
            },
            "worker: nobody changed it"
        );
        let pr = on_pr.pr.expect("a fork point");
        assert_eq!(pr.fork, base);
        assert_eq!(
            pr.reads.iter().map(Option::is_some).collect::<Vec<_>>(),
            [false, true, false]
        );

        // A copy stored at a commit this clone lacks: git cannot list the gap,
        // so each service keeps the push scan's answer.
        let missing = stored_at(&services, "0123456789abcdef0123456789abcdef01234567");
        assert_eq!(
            plan_with(&missing, Some(&base)).scopes,
            plan_with(&missing, None).scopes
        );
    }

    /// F1-D6: main changed `web` after its index (it would be carried at its
    /// stored copy), and the PR edits a file `web` imports from `api`. `web`
    /// reads the PR's edit, so it is read again with `api`, not carried.
    #[test]
    fn a_pull_request_reads_again_a_service_that_imports_what_it_edited() {
        let (repo, a, services) = workspace();
        let blobs = stored_at(&services, &a);
        // Main changes `web`'s own file after its index: the PR's base.
        let base = commit_edit(
            repo.path(),
            "apps/web/src/checkout.ts",
            "import type { Order } from \"../../api/src/types\";\nexport const o: Order | null = null;\nexport const m = 1;\n",
        );
        // The PR edits the file `web` imports, in `api`.
        commit_edit(
            repo.path(),
            "apps/api/src/types.ts",
            "export interface Order { id: number; total: number }\n",
        );
        let repo_path = repo.path().to_string_lossy().into_owned();
        let on_pr = plan_in(
            &repo_path,
            &services,
            &ChangedSince::new(&repo_path, &services, &names_of(&services)),
            |service| {
                blobs
                    .iter()
                    .find(|blob| blob.service_name == service.service_name)
            },
            this_scanner(),
            None,
            Some(&base),
        );
        assert_eq!(
            carried(&on_pr.scopes),
            [false, false, true],
            "api (edited) and web (imports the edit) are read; worker is carried"
        );
    }

    /// A per-edit re-check analyses the services it names and carries every
    /// other one, even one that imports the edited file; unset, the rule is the
    /// change-scope rule (carrick#3198).
    #[test]
    fn a_re_check_carries_every_service_it_did_not_name() {
        let (repo, a, services) = workspace();
        let blobs = stored_at(&services, &a);
        std::fs::write(
            repo.path().join("apps/api/src/types.ts"),
            "export interface Order { id: number }\n",
        )
        .unwrap();
        let repo_path = repo.path().to_string_lossy().into_owned();
        let scopes_with = |listed: Option<&BTreeSet<String>>| {
            plan_in(
                &repo_path,
                &services,
                &ChangedSince::new(&repo_path, &services, &names_of(&services)),
                |service| {
                    blobs
                        .iter()
                        .find(|blob| blob.service_name == service.service_name)
                },
                this_scanner(),
                listed,
                None,
            )
            .scopes
        };

        // Unset: `web` imports the edited file, so it is analysed with `api`.
        assert_eq!(
            carried(&scopes_with(None)),
            [false, false, true],
            "the change-scope rule is unchanged"
        );

        let only_api: BTreeSet<String> = ["api".to_string()].into();
        let scopes = scopes_with(Some(&only_api));
        assert_eq!(
            carried(&scopes),
            [false, true, true],
            "web imports the edited file and is still carried: {scopes:?}"
        );
        assert_eq!(reason(&scopes[0]), Some(Reason::RecheckScope));

        // A listed service with no stored generation is analysed, as ever.
        let none_stored = recheck_scope(false, None);
        assert_eq!(reason(&none_stored), Some(Reason::NoStored));
    }

    #[test]
    fn an_untracked_config_naming_the_stored_services_is_no_changed_input() {
        let (repo, a, services) = workspace();
        let blobs = stored_at(&services, &a);
        write_config(repo.path());
        let scopes = scopes_of(repo.path(), &services, &blobs, &names_of(&services));
        assert_eq!(carried(&scopes), [true, true, true], "{scopes:?}");
    }

    #[test]
    fn an_untracked_config_with_another_service_list_stays_an_input() {
        let (repo, a, services) = workspace();
        let blobs = stored_at(&services, &a);
        write_config(repo.path());
        // A service the stored index lacks.
        let mut longer = services.clone();
        longer.push(
            serde_json::from_value(serde_json::json!({
                "name": "extra", "directory": "apps/extra",
            }))
            .unwrap(),
        );
        let scopes = scopes_of(repo.path(), &longer, &blobs, &names_of(&services));
        assert_eq!(
            reasons(&scopes),
            [
                Some(Reason::RepoInputChanged),
                Some(Reason::RepoInputChanged),
                Some(Reason::RepoInputChanged),
                Some(Reason::NoStored)
            ]
        );
        // A stored service the config no longer names.
        let mut stored_names = names_of(&services);
        stored_names.push(Some("gone".to_string()));
        let scopes = scopes_of(repo.path(), &services, &blobs, &stored_names);
        assert_eq!(carried(&scopes), [false, false, false]);
    }

    #[test]
    fn an_untracked_config_changing_one_entry_analyses_that_service_alone() {
        let (repo, a, services) = workspace();
        let mut blobs = stored_at(&services, &a);
        write_config(repo.path());
        blobs[0].config_json = Some("{\"serviceName\":\"api\",\"include\":[\"x\"]}".into());
        let scopes = scopes_of(repo.path(), &services, &blobs, &names_of(&services));
        assert_eq!(
            reasons(&scopes),
            [Some(Reason::ConfigChanged), None, None],
            "{scopes:?}"
        );
    }

    #[test]
    fn a_tracked_config_edit_still_analyses_every_service() {
        let (repo, _, services) = workspace();
        let a = commit_edit(repo.path(), "carrick.json", "{ \"services\": [] }");
        let blobs = stored_at(&services, &a);
        // Committed at the stored commit, then edited in the tree.
        std::fs::write(repo.path().join("carrick.json"), "{ \"services\": [1] }").unwrap();
        let scopes = scopes_of(repo.path(), &services, &blobs, &names_of(&services));
        assert_eq!(
            reasons(&scopes),
            [Some(Reason::RepoInputChanged); 3],
            "{scopes:?}"
        );
        // And one a commit added since the stored commit.
        let (repo, a, services) = workspace();
        let blobs = stored_at(&services, &a);
        commit_edit(repo.path(), "carrick.json", "{ \"services\": [] }");
        let scopes = scopes_of(repo.path(), &services, &blobs, &names_of(&services));
        assert_eq!(reasons(&scopes), [Some(Reason::RepoInputChanged); 3]);
    }

    fn set_version(repo: &Path, manifest: &str, version: &str) {
        let path = repo.join(manifest);
        let text = std::fs::read_to_string(&path).unwrap();
        let mut json: serde_json::Value = serde_json::from_str(&text).unwrap();
        json["version"] = serde_json::json!(version);
        std::fs::write(path, serde_json::to_string_pretty(&json).unwrap()).unwrap();
    }

    fn commit_all(repo: &Path, message: &str) -> String {
        git_in(repo, &["add", "-A"]);
        git_in(repo, &["commit", "-qm", message]);
        git_in(repo, &["rev-parse", "HEAD"])
    }

    /// The stored index sits at A, where every manifest states a version.
    fn versioned_workspace() -> (tempfile::TempDir, String, Vec<Config>) {
        let (repo, _, services) = workspace();
        for manifest in [
            "package.json",
            "apps/api/package.json",
            "apps/web/package.json",
            "apps/worker/package.json",
            "packages/shared/package.json",
        ] {
            set_version(repo.path(), manifest, "1.0.0");
        }
        let a = commit_all(repo.path(), "versions");
        (repo, a, services)
    }

    #[test]
    fn a_version_only_manifest_change_carries_every_service() {
        let (repo, a, services) = versioned_workspace();
        let blobs = stored_at(&services, &a);
        set_version(repo.path(), "package.json", "1.0.1");
        set_version(repo.path(), "apps/api/package.json", "1.0.1");
        commit_all(repo.path(), "bump");
        let scopes = scopes_of(repo.path(), &services, &blobs, &names_of(&services));
        assert_eq!(carried(&scopes), [true, true, true], "{scopes:?}");
    }

    #[test]
    fn a_manifest_change_beyond_the_version_analyses_every_service() {
        let (repo, a, services) = versioned_workspace();
        let blobs = stored_at(&services, &a);
        set_version(repo.path(), "package.json", "1.0.1");
        let path = repo.path().join("package.json");
        let mut json: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        json["dependencies"] = serde_json::json!({ "left-pad": "1.0.0" });
        std::fs::write(&path, json.to_string()).unwrap();
        commit_all(repo.path(), "dependency");
        let scopes = scopes_of(repo.path(), &services, &blobs, &names_of(&services));
        assert_eq!(reasons(&scopes), [Some(Reason::RepoInputChanged); 3]);
    }

    #[test]
    fn a_version_bump_of_an_imported_package_analyses_its_importers_only() {
        let (repo, a, services) = versioned_workspace();
        let blobs = stored_at(&services, &a);
        set_version(repo.path(), "packages/shared/package.json", "1.0.1");
        commit_all(repo.path(), "bump shared");
        let scopes = scopes_of(repo.path(), &services, &blobs, &names_of(&services));
        // api, web, worker: only worker imports `@fixture/shared`.
        assert_eq!(
            reasons(&scopes),
            [None, None, Some(Reason::InputsChanged)],
            "{scopes:?}"
        );
    }

    #[test]
    fn a_manifest_added_or_unreadable_stays_a_repo_input() {
        let (repo, a, services) = versioned_workspace();
        let blobs = stored_at(&services, &a);
        // A stored commit the clone does not hold.
        let missing = stored_at(&services, &"f".repeat(40));
        let scopes = scopes_of(repo.path(), &services, &missing, &names_of(&services));
        assert_eq!(reasons(&scopes), [Some(Reason::CommitMissing); 3]);
        // A manifest added since the stored commit.
        std::fs::create_dir_all(repo.path().join("libs/x")).unwrap();
        std::fs::write(
            repo.path().join("libs/x/package.json"),
            "{\"version\":\"1\"}",
        )
        .unwrap();
        commit_all(repo.path(), "added");
        let scopes = scopes_of(repo.path(), &services, &blobs, &names_of(&services));
        assert_eq!(reasons(&scopes), [Some(Reason::RepoInputChanged); 3]);
    }

    #[test]
    fn a_manifest_the_head_copy_cannot_parse_stays_a_repo_input() {
        let (repo, a, services) = versioned_workspace();
        let blobs = stored_at(&services, &a);
        std::fs::write(repo.path().join("package.json"), "{ not json").unwrap();
        commit_all(repo.path(), "broken");
        let scopes = scopes_of(repo.path(), &services, &blobs, &names_of(&services));
        assert_eq!(reasons(&scopes), [Some(Reason::RepoInputChanged); 3]);
    }

    #[test]
    fn only_a_top_level_version_value_is_ignored() {
        let base = r#"{"name":"a","version":"1.0.0","dependencies":{"x":"1"}}"#;
        assert!(only_version_differs(
            base,
            r#"{"version":"1.0.1","dependencies":{"x":"1"},"name":"a"}"#
        ));
        for head in [
            base,
            r#"{"name":"a","version":"1.0.1","dependencies":{"x":"2"}}"#,
            r#"{"name":"a","dependencies":{"x":"1"}}"#,
            r#"{"name":"b","version":"1.0.1","dependencies":{"x":"1"}}"#,
            "{ broken",
            "[]",
        ] {
            assert!(!only_version_differs(base, head), "{head}");
        }
        assert!(!only_version_differs("{ broken", base));
    }

    /// A stored blob with a manifest projection, and HEAD's projection after
    /// a version-only bump of the service's manifest.
    fn projections() -> (CloudRepoData, ManifestProjection) {
        let mut stored = stored("abcdef1234");
        let mut packages = crate::packages::Packages::default();
        packages.source_paths.push("apps/api/package.json".into());
        stored.package_json = serde_json::to_string(&packages).ok();
        stored.packages = Some(packages.clone());
        stored.package_json_hash = Some("hash-at-stored-commit".to_string());
        packages
            .internal_names
            .insert("@fixture/shared".to_string());
        let head = ManifestProjection {
            package_json: serde_json::to_string(&packages).ok(),
            packages,
            component_files_unread: Default::default(),
        };
        (stored, head)
    }

    /// A service carried under the version-only or the dependency-only rule
    /// keeps its rows, but a full scan would write HEAD's manifest projection
    /// (carrick#2566). A carried write takes HEAD's.
    #[test]
    fn a_carried_write_takes_the_head_manifest_projection() {
        let (stored, head) = projections();
        let mut payload = stored.clone();
        payload.compat_verdicts = Some(vec![
            serde_json::from_value(serde_json::json!({
                "producer_repo": "p", "producer_key": "http|GET|/x",
                "consumer_repo": "c", "consumer_key": "http|GET|/x", "scanner_version": "1.0.0",
            }))
            .unwrap(),
        ]);
        let written = refreshed_carried(
            payload,
            &stored,
            &[],
            "1234567fff",
            false,
            false,
            Some(&head),
        )
        .unwrap();
        assert_eq!(written.package_json, head.package_json);
        // The setup gate's hash stays the stored one, so the next analysis
        // asks its setup again from HEAD's manifests.
        assert_eq!(written.package_json_hash, stored.package_json_hash);
        assert_eq!(
            serde_json::to_string(&written.packages).unwrap(),
            serde_json::to_string(&Some(&head.packages)).unwrap()
        );
    }

    /// An uploading push rescan carries a service whose manifest moved only
    /// its version: the projection alone is reason to write it, at HEAD, so
    /// the index holds what a full scan would.
    #[test]
    fn a_projection_change_alone_writes_the_carried_service() {
        let (stored, head) = projections();
        let written = refreshed_carried(
            stored.clone(),
            &stored,
            &[],
            "1234567fff",
            false,
            false,
            Some(&head),
        )
        .expect("HEAD's projection differs, so the carried service is written");
        assert_eq!(written.commit_hash, "1234567fff");
        assert_eq!(written.package_json, head.package_json);
    }

    /// carrick#5824. A component file is no input of a service, so a push that
    /// adds one carries it: the written blob states HEAD's count, also over a
    /// stored blob from before the field.
    #[test]
    fn a_carried_write_takes_heads_component_file_count() {
        use crate::boundary::{Counted, ServiceBoundary, component_files_unread};
        let count = |files: &[&str]| {
            component_files_unread(files.iter().map(|file| file.to_string()), "/repo")
        };
        let head_count = count(&["/repo/src/Cart.vue"]);
        for stored_count in [Some(Counted::default()), None] {
            let (mut stored, mut head) = projections();
            head.package_json = stored.package_json.clone();
            head.component_files_unread = head_count.clone();
            stored.boundary = Some(ServiceBoundary {
                component_files_unread: stored_count,
                ..Default::default()
            });
            let commit = stored.commit_hash.clone();
            let write = |head: &ManifestProjection| {
                refreshed_carried(
                    stored.clone(),
                    &stored,
                    &[],
                    &commit,
                    false,
                    true,
                    Some(head),
                )
            };
            let written = write(&head).expect("the count moved, so the service is written");
            assert_eq!(
                written.boundary.unwrap().component_files_unread,
                Some(head_count.clone())
            );
        }
    }

    /// The same projection at HEAD, or none read, writes nothing on a run
    /// that writes a local folder, and nothing on an uploading run whose
    /// stored blob is already at HEAD.
    #[test]
    fn an_unchanged_projection_writes_nothing() {
        let (stored, _) = projections();
        let same = ManifestProjection {
            packages: stored.packages.clone().unwrap(),
            package_json: stored.package_json.clone(),
            component_files_unread: Default::default(),
        };
        for head in [Some(&same), None] {
            assert!(
                refreshed_carried(
                    stored.clone(),
                    &stored,
                    &[],
                    "1234567fff",
                    false,
                    true,
                    head
                )
                .is_none(),
                "{head:?}"
            );
            assert!(
                refreshed_carried(
                    stored.clone(),
                    &stored,
                    &[],
                    &stored.commit_hash,
                    false,
                    false,
                    head
                )
                .is_none(),
                "{head:?}"
            );
        }
    }

    /// carrick-cloud#4182: a run that writes the hosted index writes every
    /// carried service whose stored blob is at another commit, stamped at
    /// HEAD, so all of a repo's rows name one commit. Seven readers take a
    /// repo whose services name several commits as unindexed or stale.
    #[test]
    fn an_uploading_run_restamps_a_carried_service_at_another_commit() {
        let stored = stored("abcdef1234");
        let written = refreshed_carried(
            stored.clone(),
            &stored,
            &[],
            "1234567fff",
            false,
            false,
            None,
        )
        .expect("an uploading run writes a carried service stored at another commit");
        assert_eq!(written.commit_hash, "1234567fff");
        assert_eq!(
            written.scanner_build,
            crate::cloud_storage::ScannerBuild::current()
        );
        // Everything else is the stored blob's.
        let mut unstamped = written.clone();
        unstamped.commit_hash = stored.commit_hash.clone();
        unstamped.last_updated = stored.last_updated;
        unstamped.scanner_build = stored.scanner_build.clone();
        unstamped.dirty = stored.dirty;
        assert_eq!(
            serde_json::to_value(&unstamped).unwrap(),
            serde_json::to_value(&stored).unwrap()
        );
    }

    /// The restamp is the uploading run's alone: a run that writes a local
    /// folder (the PR-accuracy harness, a laptop copy) still leaves an
    /// unmoved carried service unwritten.
    #[test]
    fn a_local_run_does_not_restamp_an_unmoved_carried_service() {
        let stored = stored("abcdef1234");
        assert!(
            refreshed_carried(
                stored.clone(),
                &stored,
                &[],
                "1234567fff",
                false,
                true,
                None
            )
            .is_none()
        );
    }

    /// carrick#3884 R11: a carried consumer whose stored outcomes another
    /// build wrote is written, stamped as this run's, when the run writes a
    /// local folder, even though its join fields did not move. A run that
    /// writes the hosted index leaves it as stored.
    #[test]
    fn a_local_run_rewrites_a_carried_record_of_another_build() {
        let mut stored = stored("abcdef1234");
        let record = |build: Option<crate::cloud_storage::ScannerBuild>| {
            crate::cloud_storage::StoredPairOutcomes {
                version: crate::cloud_storage::PAIR_OUTCOMES_VERSION,
                commit: "abcdef1234".to_string(),
                scanner_build: build,
                outcomes: Vec::new(),
            }
        };
        stored.pair_outcomes = Some(record(Some(crate::cloud_storage::ScannerBuild {
            commit: "another".to_string(),
            dirty: false,
        })));
        let payload = stored.clone();

        let written = refreshed_carried(
            payload.clone(),
            &stored,
            &[],
            "1234567fff",
            true,
            true,
            None,
        )
        .expect("a local run writes it");
        assert_eq!(written.commit_hash, "1234567fff");
        assert_eq!(written.dirty, Some(true));
        assert!(
            refreshed_carried(
                payload.clone(),
                &stored,
                &[],
                "abcdef1234",
                true,
                false,
                None
            )
            .is_none(),
            "a run that writes the hosted index does not, at the stored commit"
        );

        stored.pair_outcomes = Some(record(crate::cloud_storage::ScannerBuild::current()));
        assert!(
            refreshed_carried(stored.clone(), &stored, &[], "1234567fff", true, true, None)
                .is_none(),
            "a record of this build is left as stored"
        );
        stored.pair_outcomes = None;
        assert!(
            refreshed_carried(stored.clone(), &stored, &[], "1234567fff", true, true, None)
                .is_none(),
            "no record, nothing to refresh"
        );
    }

    /// The stored index sits at A, where a root `.gitignore` exists.
    fn ignoring_workspace() -> (tempfile::TempDir, String, Vec<Config>) {
        let (repo, _, services) = workspace();
        for dir in ["apps/web", "packages/shared"] {
            std::fs::write(repo.path().join(dir).join(".gitignore"), "out/\n").unwrap();
        }
        std::fs::write(
            repo.path().join(".gitignore"),
            "coverage/\ngen/\nnode_modules/\ndist/\n.cache/\n",
        )
        .unwrap();
        let a = commit_all(repo.path(), "ignores");
        (repo, a, services)
    }

    fn write_untracked(repo: &Path, path: &str) {
        let full = repo.join(path);
        std::fs::create_dir_all(full.parent().unwrap()).unwrap();
        std::fs::write(full, "export const out = 1;\n").unwrap();
    }

    /// Scopes of `api`, `web`, `worker` after `edit` is committed at B.
    fn after_ignore_edit(edit: impl FnOnce(&Path), untracked: &[&str]) -> Vec<Option<Reason>> {
        let (repo, a, services) = ignoring_workspace();
        let blobs = stored_at(&services, &a);
        edit(repo.path());
        commit_all(repo.path(), "edit");
        for path in untracked {
            write_untracked(repo.path(), path);
        }
        reasons(&scopes_of(
            repo.path(),
            &services,
            &blobs,
            &names_of(&services),
        ))
    }

    fn edit_file(path: &'static str, text: &'static str) -> impl FnOnce(&Path) {
        move |repo| std::fs::write(repo.join(path), text).unwrap()
    }

    #[test]
    fn a_gitignore_edit_with_no_untracked_file_carries_every_service() {
        assert_eq!(
            after_ignore_edit(
                edit_file(
                    ".gitignore",
                    "coverage/\ngen/\nnode_modules/\ndist/\n.cache/\n# edited\n"
                ),
                &[]
            ),
            [None, None, None]
        );
    }

    #[test]
    fn a_gitignore_edit_analyses_the_service_that_reads_an_untracked_file() {
        let reasons = after_ignore_edit(
            edit_file(
                ".gitignore",
                "coverage/\ngen/\nnode_modules/\ndist/\n.cache/\n# edited\n",
            ),
            &["apps/api/gen/out.ts"],
        );
        assert_eq!(reasons, [Some(Reason::InputsChanged), None, None]);
    }

    #[test]
    fn untracked_files_the_walk_cannot_enter_move_nothing() {
        let reasons = after_ignore_edit(
            edit_file(
                ".gitignore",
                "coverage/\ngen/\nnode_modules/\ndist/\n.cache/\n# edited\n",
            ),
            &[
                "apps/web/node_modules/pkg/index.ts",
                "apps/api/dist/out.ts",
                "apps/api/.cache/out.ts",
            ],
        );
        assert_eq!(reasons, [None, None, None]);
    }

    #[test]
    fn a_gitignore_edit_reaches_only_the_folder_it_governs() {
        // web's own `.gitignore` is edited; the untracked file sits in api.
        let reasons = after_ignore_edit(
            edit_file("apps/web/.gitignore", "out/\n# edited\n"),
            &["apps/api/gen/out.ts"],
        );
        assert_eq!(reasons, [None, None, None]);
    }

    #[test]
    fn a_workspace_package_gitignore_reaches_the_services_that_enter_it() {
        let reasons = after_ignore_edit(
            edit_file("packages/shared/.gitignore", "out/\n# edited\n"),
            &[],
        );
        assert_eq!(reasons, [None, None, Some(Reason::InputsChanged)]);
    }

    #[test]
    fn a_gitignore_edit_and_a_source_edit_each_count_for_their_own_service() {
        let reasons = after_ignore_edit(
            |repo| {
                edit_file(
                    ".gitignore",
                    "coverage/\ngen/\nnode_modules/\ndist/\n.cache/\n# edited\n",
                )(repo);
                edit_file(
                    "apps/worker/src/job.ts",
                    "import { x } from \"@fixture/shared\";\nexport const job = x + 1;\n",
                )(repo);
            },
            &[],
        );
        assert_eq!(reasons, [None, None, Some(Reason::InputsChanged)]);
    }

    #[test]
    fn a_gitignore_edit_counts_for_every_service_when_git_cannot_list_untracked_files() {
        assert!(gitignore_moves(
            ".gitignore",
            &api_inputs(),
            None,
            |_, _, _| false
        ));
        let none: [String; 0] = [];
        assert!(!gitignore_moves(
            ".gitignore",
            &api_inputs(),
            Some(&none),
            |_, _, _| true
        ));
    }

    /// Both sides of the main-copy verdict are commits, so only a workspace
    /// package's own `.gitignore` can move what a service reads.
    #[test]
    fn a_copy_stored_before_a_gitignore_edit_is_current() {
        let (repo, a, services) = ignoring_workspace();
        let b = commit_edit(repo.path(), ".gitignore", "coverage/\n# edited\n");
        let main_self = [
            copy_at("api", &b),
            copy_at("web", &a),
            copy_at("worker", &a),
        ];
        assert_eq!(
            judged(repo.path(), &services, &main_self, &b),
            MainCopy::Current
        );
        let c = commit_edit(
            repo.path(),
            "packages/shared/.gitignore",
            "out/\n# edited\n",
        );
        let main_self = [
            copy_at("api", &c),
            copy_at("web", &b),
            copy_at("worker", &b),
        ];
        assert_eq!(
            judged(repo.path(), &services, &main_self, &c),
            MainCopy::Stale
        );
    }
    // --- carrick#3114: files no pass reads, and test edits that keep their imports ---

    const DOC_FILES: [(&str, &str); 10] = [
        ("apps/api/README.md", "api\n"),
        ("apps/api/docs/flow.svg", "<svg/>\n"),
        ("packages/shared/CHANGELOG.md", "# changes\n"),
        (
            "apps/api/src/__tests__/server.test.ts",
            "import { server } from \"../server\";\ntest(\"a\", () => server);\n",
        ),
        (
            "apps/api/test/setup.ts",
            "declare global { var flag: boolean }\nexport {};\n",
        ),
        ("apps/api/test/globals.ts", "var shared = 1;\n"),
        ("apps/api/Dockerfile", "FROM node\n"),
        ("apps/api/src/data.json", "{ \"a\": 1 }\n"),
        ("apps/api/src/fixtures/seed.ts", "export const seed = 1;\n"),
        // A source file nothing imports.
        ("apps/api/src/orphan.ts", "export const orphan = 1;\n"),
    ];

    /// The stored index sits at A, which holds the files above; `server.ts`
    /// imports the seed fixture when `seeded`.
    fn documented_workspace(seeded: bool) -> (tempfile::TempDir, String, Vec<Config>) {
        let (repo, _, services) = workspace();
        for (path, text) in DOC_FILES {
            write_file(repo.path(), path, text);
        }
        if seeded {
            write_file(
                repo.path(),
                "apps/api/src/server.ts",
                "import { seed } from \"./fixtures/seed\";\nexport const server = seed;\n",
            );
        }
        let a = commit_all(repo.path(), "documented");
        (repo, a, services)
    }

    fn write_file(repo: &Path, path: &str, text: &str) {
        let full = repo.join(path);
        std::fs::create_dir_all(full.parent().unwrap()).unwrap();
        std::fs::write(full, text).unwrap();
    }

    /// Scopes of `api`, `web`, `worker` after `edit` is committed at B.
    fn after_edit(seeded: bool, edit: impl FnOnce(&Path)) -> Vec<Option<Reason>> {
        let (repo, a, services) = documented_workspace(seeded);
        let blobs = stored_at(&services, &a);
        edit(repo.path());
        commit_all(repo.path(), "edit");
        reasons(&scopes_of(
            repo.path(),
            &services,
            &blobs,
            &names_of(&services),
        ))
    }

    const API_ONLY: [Option<Reason>; 3] = [Some(Reason::InputsChanged), None, None];

    #[test]
    fn docs_and_images_under_a_root_or_a_package_move_nothing() {
        assert_eq!(
            after_edit(false, |repo| {
                write_file(repo, "apps/api/README.md", "api, edited\n");
                write_file(repo, "apps/api/docs/flow.svg", "<svg id=\"b\"/>\n");
            }),
            [None, None, None]
        );
        assert_eq!(
            after_edit(false, |repo| write_file(
                repo,
                "packages/shared/CHANGELOG.md",
                "# changes\n- more\n"
            )),
            [None, None, None]
        );
    }

    #[test]
    fn a_test_edit_that_keeps_its_imports_moves_nothing() {
        assert_eq!(
            after_edit(false, |repo| write_file(
                repo,
                "apps/api/src/__tests__/server.test.ts",
                "import { server } from \"../server\";\ntest(\"b\", () => expect(server).toBe(1));\n",
            )),
            [None, None, None]
        );
    }

    #[test]
    fn a_test_edit_that_changes_its_imports_or_its_globals_analyses_the_service() {
        for (path, text) in [
            (
                "apps/api/src/__tests__/server.test.ts",
                "import { server } from \"../server\";\nimport \"../types\";\ntest(\"a\", () => server);\n",
            ),
            // An added module that loads nothing is no change now
            // (`an_added_test_that_changes_no_test_only_file_is_no_change`);
            // an added script still is.
            ("apps/api/src/__tests__/b.test.ts", "var b = 1;\n"),
            (
                "apps/api/test/setup.ts",
                "declare global { var flag: boolean; var other: number }\nexport {};\n",
            ),
            ("apps/api/test/globals.ts", "var shared = 2;\n"),
        ] {
            assert_eq!(
                after_edit(false, |repo| write_file(repo, path, text)),
                API_ONLY,
                "{path}"
            );
        }
    }

    /// An added test that declares nothing program-wide and gives no source
    /// file its first importer is no change to any service (carrick#3114): it
    /// imports a file production code already imports, or a package.
    #[test]
    fn an_added_test_that_changes_no_test_only_file_is_no_change() {
        for (path, text) in [
            (
                "apps/api/src/__tests__/types.test.ts",
                "import type { Order } from \"../types\";\nexport const o: Order | null = null;\n",
            ),
            (
                "apps/api/src/__tests__/runner.test.ts",
                "import { it } from \"vitest\";\nimport { server } from \"../server\";\nit(\"x\", () => server);\n",
            ),
        ] {
            assert_eq!(
                after_edit(false, |repo| write_file(repo, path, text)),
                [None, None, None],
                "{path}"
            );
        }
    }

    /// The same new test analyses the service when it is the first importer of
    /// a source file (that file would turn test-only and lose its rows), when
    /// it declares something program-wide, when it is a script, or when an
    /// import names a file that is not there.
    #[test]
    fn an_added_test_that_moves_what_a_scan_reads_analyses_the_service() {
        for (path, text) in [
            (
                "apps/api/src/__tests__/orphan.test.ts",
                "import { orphan } from \"../orphan\";\nexport const o = orphan;\n",
            ),
            (
                "apps/api/src/__tests__/globals.test.ts",
                "declare global { var flag2: boolean }\nexport {};\n",
            ),
            (
                "apps/api/src/__tests__/script.test.ts",
                "var shared2 = 1;\n",
            ),
            (
                "apps/api/src/__tests__/missing.test.ts",
                "import { gone } from \"../gone\";\nexport const g = gone;\n",
            ),
        ] {
            assert_eq!(
                after_edit(false, |repo| write_file(repo, path, text)),
                API_ONLY,
                "{path}"
            );
        }
    }

    #[test]
    fn a_deleted_test_file_analyses_the_service() {
        assert_eq!(
            after_edit(false, |repo| std::fs::remove_file(
                repo.join("apps/api/src/__tests__/server.test.ts")
            )
            .unwrap()),
            API_ONLY
        );
    }

    #[test]
    fn config_and_extensionless_files_under_a_root_still_count() {
        for (path, text) in [
            ("apps/api/Dockerfile", "FROM node:22\n"),
            ("apps/api/src/data.json", "{ \"a\": 2 }\n"),
        ] {
            assert_eq!(
                after_edit(false, |repo| write_file(repo, path, text)),
                API_ONLY,
                "{path}"
            );
        }
    }

    #[test]
    fn a_test_path_file_that_production_code_imports_is_analysed_like_any_source() {
        assert_eq!(
            after_edit(true, |repo| write_file(
                repo,
                "apps/api/src/fixtures/seed.ts",
                "export const seed = 2;\n"
            )),
            API_ONLY
        );
        // Unimported, the same edit is a test edit that keeps its imports.
        assert_eq!(
            after_edit(false, |repo| write_file(
                repo,
                "apps/api/src/fixtures/seed.ts",
                "export const seed = 2;\n"
            )),
            [None, None, None]
        );
    }

    #[test]
    fn a_test_edit_whose_main_copy_cannot_be_read_counts() {
        let reads = ClosureReads::default();
        let text = Some("import { a } from \"./a\";\nexport {};\n".to_string());
        let path = "apps/api/src/__tests__/x.test.ts";
        assert!(test_edit_keeps_imports(
            &reads,
            path,
            text.clone(),
            text.clone()
        ));
        assert!(!test_edit_keeps_imports(&reads, path, None, text.clone()));
        assert!(!test_edit_keeps_imports(&reads, path, text.clone(), None));
        // A CommonJS test is a module only in JavaScript.
        let cjs = Some("const a = require(\"./a\");\n".to_string());
        assert!(test_edit_keeps_imports(
            &reads,
            "t/x.test.js",
            cjs.clone(),
            cjs.clone()
        ));
        assert!(!test_edit_keeps_imports(
            &reads,
            "t/x.test.ts",
            cjs.clone(),
            cjs
        ));
    }

    #[test]
    fn a_copy_stored_before_a_doc_edit_is_current() {
        let (repo, a, services) = documented_workspace(false);
        let b = commit_edit(repo.path(), "apps/api/README.md", "api, edited\n");
        // `api`'s own copy sits at A, before the README edit.
        let main_self = [
            copy_at("api", &a),
            copy_at("web", &b),
            copy_at("worker", &b),
        ];
        assert_eq!(
            judged(repo.path(), &services, &main_self, &b),
            MainCopy::Current
        );
        let c = commit_edit(repo.path(), "apps/api/src/data.json", "{ \"a\": 3 }\n");
        let main_self = [
            copy_at("api", &c),
            copy_at("web", &b),
            copy_at("worker", &b),
        ];
        // `web` imports a file of `api`, not its data file: current. A copy
        // of `api` itself stored before the data edit is stale.
        let stale = [
            copy_at("api", &b),
            copy_at("web", &c),
            copy_at("worker", &c),
        ];
        assert_eq!(
            judged(repo.path(), &services, &main_self, &c),
            MainCopy::Current
        );
        assert_eq!(judged(repo.path(), &services, &stale, &c), MainCopy::Stale);
    }

    // --- carrick#3115: a dependency-only change reaches the services that
    // load a moved package ---

    use std::collections::BTreeMap;

    #[derive(Clone, Copy)]
    enum Manager {
        Npm,
        Pnpm,
    }

    /// Each manifest: its directory, its name, the map it declares in and
    /// what it declares. `api` loads `lib-a` (which depends on `lib-c`),
    /// `@fixture/shared` loads `lib-b`, `worker` loads `@fixture/shared`.
    /// The root declares `lib-d`, which nothing loads, `lib-e`, which a test
    /// of `web` loads, `lib-f`, which `web`'s tsconfig names, and
    /// `@types/node`.
    const LAYOUT: [(&str, &str, &str, &[&str]); 5] = [
        (
            "",
            "mono",
            "devDependencies",
            &["@types/node", "lib-d", "lib-e", "lib-f"],
        ),
        ("apps/api", "api", "dependencies", &["lib-a"]),
        ("apps/web", "web", "dependencies", &[]),
        (
            "apps/worker",
            "worker",
            "dependencies",
            &["@fixture/shared"],
        ),
        (
            "packages/shared",
            "@fixture/shared",
            "dependencies",
            &["lib-b"],
        ),
    ];

    /// Every external package at its first version.
    fn first_versions() -> BTreeMap<String, String> {
        [
            "@types/node",
            "lib-a",
            "lib-b",
            "lib-c",
            "lib-d",
            "lib-e",
            "lib-f",
        ]
        .iter()
        .map(|name| (name.to_string(), "1.0.0".to_string()))
        .collect()
    }

    fn workspace_spec(manager: Manager) -> &'static str {
        match manager {
            Manager::Npm => "*",
            Manager::Pnpm => "workspace:*",
        }
    }

    /// Every manifest, declaring each external at `declared`'s spec, and the
    /// lockfile, installing each at `installed`'s version.
    fn write_dependencies(
        repo: &Path,
        manager: Manager,
        declared: &BTreeMap<String, String>,
        installed: &BTreeMap<String, String>,
    ) {
        let spec = |name: &str| match name {
            "@fixture/shared" => workspace_spec(manager).to_string(),
            name => declared[name].clone(),
        };
        let declarations = |deps: &[&str]| -> serde_json::Value {
            deps.iter()
                .map(|dep| (dep.to_string(), serde_json::Value::from(spec(dep))))
                .collect::<serde_json::Map<_, _>>()
                .into()
        };
        for (dir, name, section, deps) in LAYOUT {
            let mut manifest = serde_json::json!({ "name": name });
            if dir.is_empty() {
                manifest["private"] = serde_json::json!(true);
                if let Manager::Npm = manager {
                    manifest["workspaces"] = serde_json::json!(["apps/*", "packages/*"]);
                }
            }
            if name == "@fixture/shared" {
                manifest["main"] = serde_json::json!("src/x.ts");
            }
            if !deps.is_empty() {
                manifest[section] = declarations(deps);
            }
            let path = Path::new(dir).join("package.json");
            std::fs::write(
                repo.join(path),
                serde_json::to_string_pretty(&manifest).unwrap(),
            )
            .unwrap();
        }
        let depends_on = |package: &str| -> Vec<&str> {
            if package == "lib-a" {
                vec!["lib-c"]
            } else {
                vec![]
            }
        };
        match manager {
            Manager::Npm => {
                let mut packages = serde_json::Map::new();
                for (dir, name, section, deps) in LAYOUT {
                    let mut entry = serde_json::json!({ "name": name });
                    if !deps.is_empty() {
                        entry[section] = declarations(deps);
                    }
                    if !dir.is_empty() {
                        packages.insert(
                            format!("node_modules/{name}"),
                            serde_json::json!({ "resolved": dir, "link": true }),
                        );
                    }
                    packages.insert(dir.to_string(), entry);
                }
                for (package, version) in installed {
                    let mut entry = serde_json::json!({
                        "version": version,
                        "resolved": format!("https://registry.npmjs.org/{package}/-/{package}-{version}.tgz"),
                        "integrity": format!("sha512-{package}-{version}"),
                    });
                    for dep in depends_on(package) {
                        entry["dependencies"][dep] = serde_json::json!("^1.0.0");
                    }
                    packages.insert(format!("node_modules/{package}"), entry);
                }
                let lock = serde_json::json!({
                    "name": "mono",
                    "lockfileVersion": 3,
                    "requires": true,
                    "packages": packages,
                });
                std::fs::write(
                    repo.join("package-lock.json"),
                    serde_json::to_string_pretty(&lock).unwrap(),
                )
                .unwrap();
            }
            Manager::Pnpm => {
                std::fs::write(
                    repo.join("pnpm-workspace.yaml"),
                    "packages:\n  - 'apps/*'\n  - 'packages/*'\n",
                )
                .unwrap();
                let mut importers = serde_json::Map::new();
                for (dir, _, section, deps) in LAYOUT {
                    let mut entry = serde_json::json!({});
                    for dep in deps {
                        let version = match *dep {
                            "@fixture/shared" => "link:../../packages/shared".to_string(),
                            dep => installed[dep].clone(),
                        };
                        entry[section][dep] =
                            serde_json::json!({ "specifier": spec(dep), "version": version });
                    }
                    let key = if dir.is_empty() { "." } else { dir };
                    importers.insert(key.to_string(), entry);
                }
                let mut packages = serde_json::Map::new();
                let mut snapshots = serde_json::Map::new();
                for (package, version) in installed {
                    let key = format!("{package}@{version}");
                    packages.insert(
                        key.clone(),
                        serde_json::json!({ "resolution": { "integrity": format!("sha512-{key}") } }),
                    );
                    let mut snapshot = serde_json::json!({});
                    for dep in depends_on(package) {
                        snapshot["dependencies"][dep] = serde_json::json!(installed[dep]);
                    }
                    snapshots.insert(key, snapshot);
                }
                let lock = serde_json::json!({
                    "lockfileVersion": "9.0",
                    "settings": { "autoInstallPeers": true, "excludeLinksFromLockfile": false },
                    "importers": importers,
                    "packages": packages,
                    "snapshots": snapshots,
                });
                std::fs::write(
                    repo.join("pnpm-lock.yaml"),
                    serde_yaml_ng::to_string(&lock).unwrap(),
                )
                .unwrap();
            }
        }
    }

    /// [`workspace`] with the dependencies of [`LAYOUT`], each source file
    /// importing what its manifest declares, a test of `web` importing
    /// `lib-e` and `web`'s tsconfig naming `lib-f`. Every service is stored
    /// at the returned commit.
    fn dependency_workspace(manager: Manager) -> (tempfile::TempDir, String, Vec<Config>) {
        let (repo, _, services) = workspace();
        let versions = first_versions();
        write_dependencies(repo.path(), manager, &versions, &versions);
        for (path, contents) in [
            (
                "apps/api/src/server.ts",
                "import { a } from \"lib-a\";\nexport const server = a;\n",
            ),
            (
                "packages/shared/src/x.ts",
                "import { b } from \"lib-b\";\nexport const x = b;\n",
            ),
            (
                "apps/web/src/checkout.test.ts",
                "import { e } from \"lib-e\";\nexport const t = e;\n",
            ),
            (
                "apps/web/tsconfig.json",
                r#"{ "compilerOptions": { "types": ["lib-f"] } }"#,
            ),
        ] {
            std::fs::write(repo.path().join(path), contents).unwrap();
        }
        let a = commit_all(repo.path(), "dependencies");
        (repo, a, services)
    }

    /// `versions` with `package` at `version`.
    fn moved(
        versions: &BTreeMap<String, String>,
        package: &str,
        version: &str,
    ) -> BTreeMap<String, String> {
        let mut moved = versions.clone();
        moved.insert(package.to_string(), version.to_string());
        moved
    }

    /// The scopes of every service after the commit `declared` and
    /// `installed` write, the services stored at the fixture's commit.
    fn scopes_after(
        manager: Manager,
        declared: &BTreeMap<String, String>,
        installed: &BTreeMap<String, String>,
    ) -> Vec<Scope> {
        let (repo, a, services) = dependency_workspace(manager);
        let blobs = stored_at(&services, &a);
        write_dependencies(repo.path(), manager, declared, installed);
        commit_all(repo.path(), "move");
        scopes_of(repo.path(), &services, &blobs, &names_of(&services))
    }

    /// The fixture's services, in order: api, web, worker.
    #[test]
    fn a_bump_of_a_package_one_service_loads_analyses_that_service_alone() {
        let bumped = moved(&first_versions(), "lib-b", "1.1.0");
        for manager in [Manager::Npm, Manager::Pnpm] {
            let scopes = scopes_after(manager, &bumped, &bumped);
            assert_eq!(
                reasons(&scopes),
                [None, None, Some(Reason::InputsChanged)],
                "{scopes:?}"
            );
        }
    }

    /// carrick#3170: a pull request's base is read by the same rule, with no
    /// stored blob to gate on. A bump of a package only `worker` loads leaves
    /// `api` and `web` untouched; a source edit touches the service that
    /// reads it.
    #[test]
    fn untouched_since_a_base_reads_the_carry_rule_without_a_blob() {
        let (repo, base, services) = dependency_workspace(Manager::Npm);
        let path = repo.path().to_string_lossy().to_string();
        let bumped = moved(&first_versions(), "lib-b", "1.1.0");
        write_dependencies(repo.path(), Manager::Npm, &bumped, &bumped);
        commit_all(repo.path(), "move");
        let changes = ChangedSince::new(&path, &services, &[]);
        assert_eq!(
            untouched_since(&path, &services, &changes, &base)
                .iter()
                .map(Option::is_none)
                .collect::<Vec<_>>(),
            [true, true, false]
        );

        std::fs::write(
            repo.path().join("apps/api/src/server.ts"),
            "import { a } from \"lib-a\";\nexport const server = [a];\n",
        )
        .unwrap();
        let changes = ChangedSince::new(&path, &services, &[]);
        let reads = untouched_since(&path, &services, &changes, &base);
        assert_eq!(
            reads.iter().map(Option::is_none).collect::<Vec<_>>(),
            [false, true, false]
        );
        assert_eq!(
            reads[0].as_deref(),
            Some("apps/api/src/server.ts"),
            "the service names the changed path it reads"
        );
        let changes = ChangedSince::new(&path, &services, &[]);
        assert!(
            untouched_since(&path, &services, &changes, "0000000")
                .iter()
                .all(Option::is_some),
            "git cannot compare with a commit it does not hold"
        );
    }

    /// carrick#1712: which services a pull request leaves a reading of that
    /// could have moved, by the inputs other than source files.
    #[test]
    fn reading_moved_since_reads_the_inputs_other_than_source() {
        let (repo, base, services) = dependency_workspace(Manager::Npm);
        let path = repo.path().to_string_lossy().to_string();
        let moved = |base: &str| {
            let changes = ChangedSince::new(&path, &services, &[]);
            reading_moved_since(&path, &services, &changes, base)
        };
        // A dependency only `worker` loads moves: `worker` alone.
        let bumped = moved_versions("lib-b", "1.1.0");
        write_dependencies(repo.path(), Manager::Npm, &bumped, &bumped);
        let bump = commit_all(repo.path(), "move");
        assert_eq!(moved(&base), [false, false, true]);
        // A source edit in `api` moves no input.
        std::fs::write(
            repo.path().join("apps/api/src/server.ts"),
            "import { a } from \"lib-a\";\nexport const server = [a];\n",
        )
        .unwrap();
        commit_all(repo.path(), "source");
        assert_eq!(moved(&bump), [false, false, false]);
        // `web`'s tsconfig chain.
        std::fs::write(
            repo.path().join("apps/web/tsconfig.json"),
            r#"{ "compilerOptions": { "types": ["lib-f"], "strict": true } }"#,
        )
        .unwrap();
        let before_tsconfig = commit_all(repo.path(), "tsconfig");
        assert_eq!(moved(&bump), [false, true, false]);
        // A manifest edit that moves only its version.
        set_version(repo.path(), "package.json", "1.0.1");
        set_version(repo.path(), "apps/api/package.json", "1.0.1");
        commit_all(repo.path(), "version");
        assert_eq!(moved(&before_tsconfig), [false, false, false]);
        assert_eq!(
            moved("0000000"),
            [true, true, true],
            "git cannot compare with a commit it does not hold"
        );
    }

    /// carrick#3279 follow-up: the per-edit re-check asks about every service
    /// of one repository; git lists the change once for all of them, and each
    /// service's view still drops its own paths.
    #[test]
    fn views_of_one_change_listing_share_one_git_listing() {
        let (repo, base, services) = dependency_workspace(Manager::Npm);
        assert_eq!(services.len(), 3);
        let path = repo.path().to_string_lossy().to_string();
        std::fs::write(
            repo.path().join("apps/api/src/server.ts"),
            "export const server = 1;\n",
        )
        .unwrap();
        std::fs::write(
            repo.path().join("apps/web/src/checkout.test.ts"),
            "export const t = 1;\n",
        )
        .unwrap();
        let listing = ChangedSince::new(&path, &[], &[]);
        let names = |view: &ChangedSince| -> Vec<String> {
            let mut names: Vec<String> = view
                .since(&base)
                .unwrap()
                .into_iter()
                .map(|change| change.path)
                .collect();
            names.sort();
            names
        };
        let without_api =
            listing.view(|path| path.is_some_and(|path| path.starts_with("apps/api/")));
        let without_web =
            listing.view(|path| path.is_some_and(|path| path.starts_with("apps/web/")));
        let without_worker =
            listing.view(|path| path.is_some_and(|path| path.starts_with("apps/worker/")));
        assert_eq!(names(&without_api), ["apps/web/src/checkout.test.ts"]);
        assert_eq!(names(&without_web), ["apps/api/src/server.ts"]);
        assert_eq!(
            names(&without_worker),
            ["apps/api/src/server.ts", "apps/web/src/checkout.test.ts"]
        );
        assert_eq!(
            listing.listings_run(),
            1,
            "one git listing for three services"
        );
    }

    /// carrick#4390: a view of a folder below the git top asks its predicate by
    /// the folder's own paths, `None` for a path outside the folder, and lists
    /// what it keeps relative to the top level.
    #[test]
    fn a_view_below_the_git_top_asks_by_the_folders_paths() {
        let (dir, commit) = crate::git_state::tests::committed_repo(&[
            ("svc/src/a.ts", "export const value = 1;"),
            ("shared/b.ts", "export const value = 1;"),
        ]);
        std::fs::write(dir.path().join("svc/src/a.ts"), "export const value = 2;").unwrap();
        std::fs::write(dir.path().join("shared/b.ts"), "export const value = 2;").unwrap();
        let folder = dir.path().join("svc").to_string_lossy().to_string();
        let listing = ChangedSince::new(&folder, &[], &[]);
        let commit = commit.trim().to_string();
        let names = |view: &ChangedSince| -> Vec<String> {
            let mut names: Vec<String> = view
                .since(&commit)
                .unwrap()
                .into_iter()
                .map(|change| change.path)
                .collect();
            names.sort();
            names
        };
        let asked = std::sync::Arc::new(std::sync::Mutex::new(Vec::<Option<String>>::new()));
        let seen = asked.clone();
        let all = listing.view(move |path| {
            seen.lock().unwrap().push(path.map(str::to_string));
            false
        });
        assert_eq!(names(&all), ["shared/b.ts", "svc/src/a.ts"]);
        let mut asked = asked.lock().unwrap().clone();
        asked.sort();
        assert_eq!(asked, [None, Some("src/a.ts".to_string())]);
        let own = listing.view(|path| path == Some("src/a.ts"));
        assert_eq!(names(&own), ["shared/b.ts"]);
    }

    /// carrick#3230: which services load a package a pull request moved. A
    /// JSON file, a tsconfig chain or a schema the scan reads moves none.
    #[test]
    fn packages_moved_since_reads_only_what_installs_packages() {
        let (repo, base, services) = dependency_workspace(Manager::Npm);
        let path = repo.path().to_string_lossy().to_string();
        let moved = |base: &str| {
            let changes = ChangedSince::new(&path, &services, &[]);
            packages_moved_since(&path, &services, &changes, base)
        };
        // A dependency only `worker` loads moves: `worker` alone.
        let bumped = moved_versions("lib-b", "1.1.0");
        write_dependencies(repo.path(), Manager::Npm, &bumped, &bumped);
        let bump = commit_all(repo.path(), "move");
        assert_eq!(moved(&base), [false, false, true]);
        // A JSON file, `web`'s tsconfig chain and a schema, with a source
        // edit: no package moves.
        std::fs::write(repo.path().join("apps/api/src/labels.json"), "{}\n").unwrap();
        std::fs::write(
            repo.path().join("apps/web/tsconfig.json"),
            r#"{ "compilerOptions": { "types": ["lib-f"], "strict": true } }"#,
        )
        .unwrap();
        std::fs::write(
            repo.path().join("apps/api/schema.graphql"),
            "type Q { a: Int }\n",
        )
        .unwrap();
        std::fs::write(
            repo.path().join("apps/api/src/server.ts"),
            "import { a } from \"lib-a\";\nexport const server = [a];\n",
        )
        .unwrap();
        let edits = commit_all(repo.path(), "json, tsconfig, schema, source");
        assert_eq!(moved(&bump), [false, false, false]);
        // The same files beside the dependency move still name `worker`.
        assert_eq!(moved(&base), [false, false, true]);
        // A manifest edit that moves only its version.
        set_version(repo.path(), "package.json", "1.0.1");
        commit_all(repo.path(), "version");
        assert_eq!(moved(&edits), [false, false, false]);
        assert_eq!(
            moved("0000000"),
            [true, true, true],
            "git cannot compare with a commit it does not hold"
        );
    }

    /// `versions` of [`first_versions`] with `package` at `version`.
    fn moved_versions(package: &str, version: &str) -> BTreeMap<String, String> {
        moved(&first_versions(), package, version)
    }

    #[test]
    fn reading_moved_services_names_every_service_without_a_listing() {
        let (repo, base, services) = dependency_workspace(Manager::Npm);
        let path = repo.path().to_string_lossy().to_string();
        let names: BTreeSet<Option<String>> = services
            .iter()
            .map(|service| service.service_name.clone())
            .collect();
        assert_eq!(reading_moved_services(&path, &services, None, &base), names);
    }

    /// `lib-c` moved in the lockfile alone: no manifest names it, and `api`
    /// loads it through `lib-a`.
    #[test]
    fn a_lockfile_only_move_reaches_the_services_that_load_it_through_another_package() {
        let versions = first_versions();
        let scopes = scopes_after(Manager::Npm, &versions, &moved(&versions, "lib-c", "1.0.1"));
        assert_eq!(
            reasons(&scopes),
            [Some(Reason::InputsChanged), None, None],
            "{scopes:?}"
        );
        let Scope::Analysed { detail, .. } = &scopes[0] else {
            unreachable!()
        };
        assert_eq!(detail, "package-lock.json: lib-c");
    }

    /// [`scopes_after`] with `edit` also written before the commit.
    fn scopes_after_editing(
        manager: Manager,
        declared: &BTreeMap<String, String>,
        installed: &BTreeMap<String, String>,
        edit: impl FnOnce(&Path),
    ) -> Vec<Scope> {
        let (repo, a, services) = dependency_workspace(manager);
        let blobs = stored_at(&services, &a);
        write_dependencies(repo.path(), manager, declared, installed);
        edit(repo.path());
        commit_all(repo.path(), "move");
        scopes_of(repo.path(), &services, &blobs, &names_of(&services))
    }

    fn edit_api_source(repo: &Path) {
        std::fs::write(
            repo.join("apps/api/src/server.ts"),
            "import { a } from \"lib-a\";\nexport const server = a + 1;\n",
        )
        .unwrap();
    }

    fn ruled_out_dependencies(scope: &Scope) -> bool {
        match scope {
            Scope::Analysed { ruled_out, .. } => ruled_out.dependencies,
            Scope::Carried { .. } => panic!("carried: {scope:?}"),
        }
    }

    /// carrick#3126: the plan records that a dependency-only move touched
    /// nothing the service loads, so type reach need not judge it again.
    #[test]
    fn a_bump_a_service_does_not_load_is_ruled_out_for_that_service_alone() {
        let bumped = moved(&first_versions(), "lib-b", "1.1.0");
        for manager in [Manager::Npm, Manager::Pnpm] {
            let scopes = scopes_after_editing(manager, &bumped, &bumped, edit_api_source);
            assert_eq!(
                reasons(&scopes),
                [
                    Some(Reason::InputsChanged),
                    None,
                    Some(Reason::InputsChanged)
                ],
                "{scopes:?}"
            );
            assert!(ruled_out_dependencies(&scopes[0]), "api: {scopes:?}");
            assert!(!ruled_out_dependencies(&scopes[2]), "worker: {scopes:?}");
        }
    }

    fn add_schema(repo: &Path) {
        std::fs::write(repo.join("schema.graphql"), "type Query { a: Int }\n").unwrap();
    }

    /// carrick#3115: a schema file in the same change as a dependency-only
    /// bump moves no package, so each service is still judged by what it
    /// loads: the one that loads nothing the bump moved is ruled out.
    #[test]
    fn a_schema_file_beside_a_bump_a_service_does_not_load_keeps_the_ruling() {
        let bumped = moved(&first_versions(), "lib-b", "1.1.0");
        for manager in [Manager::Npm, Manager::Pnpm] {
            let scopes = scopes_after_editing(manager, &bumped, &bumped, |repo| {
                edit_api_source(repo);
                add_schema(repo);
            });
            assert_eq!(
                carried(&scopes),
                [false; 3],
                "a schema file is analysed, never carried: {scopes:?}"
            );
            assert!(ruled_out_dependencies(&scopes[0]), "api: {scopes:?}");
            assert!(!ruled_out_dependencies(&scopes[2]), "worker: {scopes:?}");
        }
    }

    /// Fail closed: the same schema file beside a bump of a package the api
    /// loads leaves the api unruled.
    #[test]
    fn a_schema_file_beside_a_bump_a_service_loads_rules_nothing_out() {
        let bumped = moved(&first_versions(), "lib-a", "1.1.0");
        let scopes = scopes_after_editing(Manager::Npm, &bumped, &bumped, add_schema);
        assert!(!ruled_out_dependencies(&scopes[0]), "api: {scopes:?}");
    }

    /// A schema file with no manifest or lockfile beside it is not a
    /// dependency move this rule reads.
    #[test]
    fn a_schema_file_alone_is_still_a_repo_input_change() {
        let versions = first_versions();
        let scopes = scopes_after_editing(Manager::Npm, &versions, &versions, add_schema);
        assert_eq!(
            reasons(&scopes),
            [Some(Reason::RepoInputChanged); 3],
            "{scopes:?}"
        );
    }

    fn quiet(paths: &[&str]) -> ServiceInputs {
        ServiceInputs {
            schemas_catalogue_quiet: paths.iter().map(|path| path.to_string()).collect(),
            ..api_inputs()
        }
    }

    /// A schema file under the service's own root is read by its SDL walk,
    /// whatever the catalogue gives others from it.
    #[test]
    fn a_schema_file_a_service_reads_by_path_is_a_repo_input_change() {
        let blob = stored("abcdef1234");
        let changes = changed(&[('M', "apps/api/src/orders.gql")]);
        let scope = decide_with(
            Some(&blob),
            Ok(&changes),
            quiet(&["apps/api/src/orders.gql"]),
        );
        assert_eq!(reason(&scope), Some(Reason::RepoInputChanged), "{scope:?}");
    }

    /// A schema file outside every input of the service, that the catalogue
    /// gives it nothing from, leaves it carried.
    #[test]
    fn a_schema_file_a_service_does_not_read_is_carried() {
        let blob = stored("abcdef1234");
        let changes = changed(&[('M', "apps/web/src/orders.gql")]);
        assert!(
            decide_with(
                Some(&blob),
                Ok(&changes),
                quiet(&["apps/web/src/orders.gql"])
            )
            .is_carried()
        );
    }

    /// Fail closed: a schema file whose readers were not named reads for
    /// every service, as before.
    #[test]
    fn a_schema_file_whose_readers_are_unknown_is_a_repo_input_change() {
        let blob = stored("abcdef1234");
        let changes = changed(&[('M', "apps/web/src/orders.gql")]);
        let scope = decide_with(Some(&blob), Ok(&changes), api_inputs());
        assert_eq!(reason(&scope), Some(Reason::RepoInputChanged), "{scope:?}");
    }

    const DOCUMENT: &str = "query Orders { orders { id } }\n";
    const SCHEMA: &str = "type Query { orders: [Order] }\ntype Order { id: ID }\n";

    fn text(text: &str) -> Option<Option<String>> {
        Some(Some(text.to_string()))
    }

    #[test]
    fn what_the_catalogue_gives_from_a_changed_schema_file() {
        let gives = |before, after| catalogue_gives("x.graphql", before, after);
        let edited_document = "query Orders { orders { id total } }\n";
        assert_eq!(
            gives(text(DOCUMENT), text(edited_document)),
            CatalogueGives::Nothing,
            "an executable document states no schema"
        );
        assert_eq!(gives(None, text(DOCUMENT)), CatalogueGives::Nothing);
        assert_eq!(gives(text(DOCUMENT), None), CatalogueGives::Nothing);
        assert_eq!(
            gives(text(""), text("not graphql {")),
            CatalogueGives::Nothing
        );
        let typed = "type Query { orders: [Order] }\ntype Order { id: ID total: Int }\n";
        assert_eq!(
            gives(text(SCHEMA), text(typed)),
            CatalogueGives::Types,
            "same root fields, other types"
        );
        assert_eq!(
            gives(None, text("type Order { id: ID }\n")),
            CatalogueGives::Types,
            "a types-only file adds no root field"
        );
        let more = "type Query { orders: [Order] order: Order }\ntype Order { id: ID }\n";
        assert_eq!(
            gives(text(SCHEMA), text(more)),
            CatalogueGives::Everything,
            "a root field added"
        );
        assert_eq!(gives(text(SCHEMA), None), CatalogueGives::Everything);
        assert_eq!(
            gives(text(DOCUMENT), Some(None)),
            CatalogueGives::Everything,
            "a side that could not be read"
        );
    }

    #[test]
    fn a_type_change_is_quiet_only_for_a_stored_index_with_no_graphql_call() {
        use crate::operation::{GraphqlOperationKind, OperationKey};
        let mut blob = stored("abcdef1234");
        assert!(CatalogueGives::Types.quiet_for(Some(&blob)));
        assert!(!CatalogueGives::Types.quiet_for(None), "no evidence");
        blob.calls.push(crate::analyzer::ApiEndpointDetails {
            key: OperationKey::graphql(GraphqlOperationKind::Query, "orders"),
            ..Default::default()
        });
        assert!(!CatalogueGives::Types.quiet_for(Some(&blob)));
        let mut server = stored("abcdef1234");
        server.endpoints.push(crate::analyzer::ApiEndpointDetails {
            key: OperationKey::graphql(GraphqlOperationKind::Query, "orders"),
            ..Default::default()
        });
        assert!(
            !CatalogueGives::Types.quiet_for(Some(&server)),
            "a service serving GraphQL is never quiet on a type change"
        );
        assert!(CatalogueGives::Nothing.quiet_for(None));
        assert!(!CatalogueGives::Everything.quiet_for(Some(&stored("abcdef1234"))));
    }

    /// The plan names a schema file's readers on a real tree: a document
    /// under `web` re-analyses `web` alone; a schema whose types change
    /// carries the services with no GraphQL call; a root field added
    /// re-analyses every service.
    #[test]
    fn a_changed_schema_file_reanalyses_only_its_readers() {
        let (repo, _, services) = workspace();
        std::fs::write(repo.path().join("schema.graphql"), SCHEMA).unwrap();
        let a = commit_edit(repo.path(), "apps/web/src/orders.gql", DOCUMENT);
        let blobs = stored_at(&services, &a);
        let names = names_of(&services);

        commit_edit(
            repo.path(),
            "apps/web/src/orders.gql",
            "query Orders { orders { id total } }\n",
        );
        let scopes = scopes_of(repo.path(), &services, &blobs, &names);
        assert_eq!(carried(&scopes), [true, false, true], "{scopes:?}");
        assert_eq!(reason(&scopes[1]), Some(Reason::RepoInputChanged));
        // A pull request's base reads the same rule with no stored index.
        let path = repo.path().to_string_lossy().to_string();
        let changes = ChangedSince::new(&path, &services, &[]);
        assert_eq!(
            untouched_since(&path, &services, &changes, &a)
                .iter()
                .map(Option::is_none)
                .collect::<Vec<_>>(),
            [true, false, true]
        );

        commit_edit(
            repo.path(),
            "schema.graphql",
            "type Query { orders: [Order] }\ntype Order { id: ID total: Int }\n",
        );
        let scopes = scopes_of(repo.path(), &services, &blobs, &names);
        assert_eq!(carried(&scopes), [true, false, true], "{scopes:?}");

        commit_edit(
            repo.path(),
            "schema.graphql",
            "type Query { orders: [Order] order: Order }\ntype Order { id: ID }\n",
        );
        let scopes = scopes_of(repo.path(), &services, &blobs, &names);
        assert_eq!(
            reasons(&scopes),
            [Some(Reason::RepoInputChanged); 3],
            "{scopes:?}"
        );
    }

    /// A service that imports a schema file reads it through its closure
    /// (a relative import), or, when the import cannot be placed on a path
    /// (a bare specifier), reads every changed schema file.
    #[test]
    fn a_service_that_imports_a_schema_file_reads_it() {
        let (repo, _, services) = workspace();
        std::fs::write(repo.path().join("apps/api/src/orders.gql"), DOCUMENT).unwrap();
        std::fs::create_dir_all(repo.path().join("docs")).unwrap();
        std::fs::write(repo.path().join("docs/other.gql"), DOCUMENT).unwrap();
        std::fs::write(
            repo.path().join("apps/web/src/orders.ts"),
            "import orders from \"../../api/src/orders.gql\";\nexport const o = orders;\n",
        )
        .unwrap();
        let a = commit_edit(
            repo.path(),
            "apps/worker/src/orders.ts",
            "import orders from \"graphql/orders.gql\";\nexport const o = orders;\n",
        );
        let blobs = stored_at(&services, &a);
        let names = names_of(&services);
        let edited = "query Orders { orders { id total } }\n";

        commit_edit(repo.path(), "apps/api/src/orders.gql", edited);
        let scopes = scopes_of(repo.path(), &services, &blobs, &names);
        assert_eq!(carried(&scopes), [false, false, false], "{scopes:?}");

        let b = commit_edit(repo.path(), "apps/api/src/orders.gql", DOCUMENT);
        let blobs = stored_at(&services, &b);
        commit_edit(repo.path(), "docs/other.gql", edited);
        let scopes = scopes_of(repo.path(), &services, &blobs, &names);
        assert_eq!(
            carried(&scopes),
            [true, true, false],
            "only the bare import reads a document it cannot place: {scopes:?}"
        );
    }

    fn set_manifest_field(repo: &Path, field: &str, value: serde_json::Value) {
        let path = repo.join("apps/api/package.json");
        let mut json: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        json[field] = value;
        std::fs::write(path, serde_json::to_string_pretty(&json).unwrap()).unwrap();
    }

    /// carrick#3115: a manifest edit to its run scripts moves no package and
    /// no type input, so it no longer makes every service `repo_input_changed`.
    #[test]
    fn a_scripts_edit_in_a_manifest_is_not_a_repo_input_change() {
        let versions = first_versions();
        let scopes = scopes_after_editing(Manager::Npm, &versions, &versions, |repo| {
            set_manifest_field(repo, "scripts", serde_json::json!({ "test": "vitest" }));
        });
        assert!(
            !reasons(&scopes).contains(&Some(Reason::RepoInputChanged)),
            "{scopes:?}"
        );
    }

    /// Fail closed: a field that says what a package exports stays unread.
    #[test]
    fn an_exports_edit_in_a_manifest_stays_a_repo_input_change() {
        let versions = first_versions();
        for (field, value) in [
            ("main", serde_json::json!("src/other.ts")),
            ("types", serde_json::json!("src/other.d.ts")),
            ("exports", serde_json::json!({ ".": "./src/other.ts" })),
        ] {
            let scopes = scopes_after_editing(Manager::Npm, &versions, &versions, |repo| {
                set_manifest_field(repo, field, value.clone());
            });
            assert_eq!(
                reasons(&scopes),
                [Some(Reason::RepoInputChanged); 3],
                "{field}: {scopes:?}"
            );
        }
    }

    #[test]
    fn a_bump_of_the_compilers_own_types_is_ruled_out_for_no_service() {
        let bumped = moved(&first_versions(), "@types/node", "20.1.0");
        let scopes = scopes_after_editing(Manager::Npm, &bumped, &bumped, edit_api_source);
        assert!(!ruled_out_dependencies(&scopes[0]), "{scopes:?}");
    }

    fn ignored_by(scopes: &[Scope], index: usize) -> BTreeSet<String> {
        match &scopes[index] {
            Scope::Analysed { ruled_out, .. } => ruled_out.gitignores.clone(),
            Scope::Carried { .. } => panic!("carried: {scopes:?}"),
        }
    }

    fn edit_ignore_and_api(repo: &Path) {
        edit_file(
            ".gitignore",
            "coverage/\ngen/\nnode_modules/\ndist/\n.cache/\n# edited\n",
        )(repo);
        edit_api_source(repo);
    }

    #[test]
    fn a_gitignore_edit_that_moves_no_file_a_service_reads_is_ruled_out() {
        let (repo, a, services) = ignoring_workspace();
        let blobs = stored_at(&services, &a);
        edit_ignore_and_api(repo.path());
        commit_all(repo.path(), "edit");
        let scopes = scopes_of(repo.path(), &services, &blobs, &names_of(&services));
        assert_eq!(
            ignored_by(&scopes, 0),
            BTreeSet::from([".gitignore".to_string()]),
            "{scopes:?}"
        );
    }

    #[test]
    fn a_gitignore_edit_that_moves_an_untracked_file_the_service_reads_is_not_ruled_out() {
        let (repo, a, services) = ignoring_workspace();
        let blobs = stored_at(&services, &a);
        edit_ignore_and_api(repo.path());
        commit_all(repo.path(), "edit");
        write_untracked(repo.path(), "apps/api/gen/out.ts");
        let scopes = scopes_of(repo.path(), &services, &blobs, &names_of(&services));
        assert!(ignored_by(&scopes, 0).is_empty(), "{scopes:?}");
    }

    #[test]
    fn a_bump_of_a_package_nothing_loads_carries_every_service() {
        let bumped = moved(&first_versions(), "lib-d", "1.1.0");
        let scopes = scopes_after(Manager::Npm, &bumped, &bumped);
        assert_eq!(carried(&scopes), [true, true, true], "{scopes:?}");
    }

    #[test]
    fn a_move_of_the_compilers_own_types_analyses_every_service() {
        let bumped = moved(&first_versions(), "@types/node", "20.1.0");
        let scopes = scopes_after(Manager::Npm, &bumped, &bumped);
        assert_eq!(
            reasons(&scopes),
            [Some(Reason::InputsChanged); 3],
            "{scopes:?}"
        );
    }

    /// The root manifest alone declares `lib-e`; a test of `web` loads it.
    #[test]
    fn a_package_a_test_loads_is_loaded_by_its_service() {
        let bumped = moved(&first_versions(), "lib-e", "1.1.0");
        let scopes = scopes_after(Manager::Npm, &bumped, &bumped);
        assert_eq!(
            reasons(&scopes),
            [None, Some(Reason::InputsChanged), None],
            "{scopes:?}"
        );
    }

    #[test]
    fn a_package_the_tsconfig_names_is_loaded_by_its_service() {
        let bumped = moved(&first_versions(), "lib-f", "1.1.0");
        let scopes = scopes_after(Manager::Npm, &bumped, &bumped);
        assert_eq!(
            reasons(&scopes),
            [None, Some(Reason::InputsChanged), None],
            "{scopes:?}"
        );
    }

    /// The install is not frozen to a lockfile that did not move with its
    /// manifest.
    #[test]
    fn a_manifest_move_without_its_lockfile_analyses_every_service() {
        let (repo, a, services) = dependency_workspace(Manager::Npm);
        let blobs = stored_at(&services, &a);
        let bumped = moved(&first_versions(), "lib-b", "1.1.0");
        write_dependencies(repo.path(), Manager::Npm, &bumped, &bumped);
        git_in(
            repo.path(),
            &["checkout", "HEAD", "--", "package-lock.json"],
        );
        commit_all(repo.path(), "move");
        let scopes = scopes_of(repo.path(), &services, &blobs, &names_of(&services));
        assert_eq!(
            reasons(&scopes),
            [Some(Reason::RepoInputChanged); 3],
            "{scopes:?}"
        );
    }

    #[test]
    fn a_moved_workspace_package_analyses_every_service() {
        let (repo, a, services) = dependency_workspace(Manager::Npm);
        let blobs = stored_at(&services, &a);
        for path in ["apps/worker/package.json", "package-lock.json"] {
            let path = repo.path().join(path);
            let text = std::fs::read_to_string(&path).unwrap();
            std::fs::write(
                &path,
                text.replace(
                    "\"@fixture/shared\": \"*\"",
                    "\"@fixture/shared\": \"^1.0.0\"",
                ),
            )
            .unwrap();
        }
        commit_all(repo.path(), "move");
        let scopes = scopes_of(repo.path(), &services, &blobs, &names_of(&services));
        assert_eq!(
            reasons(&scopes),
            [Some(Reason::RepoInputChanged); 3],
            "{scopes:?}"
        );
    }

    #[test]
    fn a_lockfile_this_rule_does_not_read_analyses_every_service() {
        let (repo, _, services) = dependency_workspace(Manager::Npm);
        std::fs::create_dir_all(repo.path().join("tools")).unwrap();
        std::fs::write(repo.path().join("tools/yarn.lock"), "# yarn lockfile v1\n").unwrap();
        let a = commit_all(repo.path(), "yarn");
        let blobs = stored_at(&services, &a);
        std::fs::write(
            repo.path().join("tools/yarn.lock"),
            "# yarn lockfile v1\n\nlib-x@1.0.0:\n  version \"1.0.0\"\n",
        )
        .unwrap();
        commit_all(repo.path(), "move");
        let scopes = scopes_of(repo.path(), &services, &blobs, &names_of(&services));
        assert_eq!(
            reasons(&scopes),
            [Some(Reason::RepoInputChanged); 3],
            "{scopes:?}"
        );
    }

    // --- carrick#3622: an added workspace package moves only the services
    // that load it ---

    /// Rewrites the fixture's lockfile as JSON, whichever manager wrote it.
    fn edit_lock(repo: &Path, manager: Manager, edit: impl FnOnce(&mut serde_json::Value)) {
        let (name, yaml) = match manager {
            Manager::Npm => ("package-lock.json", false),
            Manager::Pnpm => ("pnpm-lock.yaml", true),
        };
        let path = repo.join(name);
        let text = std::fs::read_to_string(&path).unwrap();
        let mut lock: serde_json::Value = if yaml {
            serde_yaml_ng::from_str(&text).unwrap()
        } else {
            serde_json::from_str(&text).unwrap()
        };
        edit(&mut lock);
        let text = if yaml {
            serde_yaml_ng::to_string(&lock).unwrap()
        } else {
            serde_json::to_string_pretty(&lock).unwrap()
        };
        std::fs::write(path, text).unwrap();
    }

    fn edit_manifest(repo: &Path, manifest: &str, edit: impl FnOnce(&mut serde_json::Value)) {
        let path = repo.join(manifest);
        let mut json: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        edit(&mut json);
        std::fs::write(path, serde_json::to_string_pretty(&json).unwrap()).unwrap();
    }

    /// Adds the workspace package `@fixture/added` at `packages/added`, which
    /// depends on `@fixture/shared`, and installs it in the lockfile as the
    /// manager would. With `consumer`, that service's package declares it
    /// and a file of it imports `specifier`.
    fn add_workspace_package(repo: &Path, manager: Manager, consumer: Option<(&str, &str)>) {
        std::fs::create_dir_all(repo.join("packages/added/src")).unwrap();
        let spec = workspace_spec(manager);
        std::fs::write(
            repo.join("packages/added/package.json"),
            serde_json::to_string_pretty(&serde_json::json!({
                "name": "@fixture/added",
                "version": "1.0.0",
                "main": "src/a.ts",
                "dependencies": { "@fixture/shared": spec },
            }))
            .unwrap(),
        )
        .unwrap();
        std::fs::write(
            repo.join("packages/added/src/a.ts"),
            "import { x } from \"@fixture/shared\";\nexport const a = x;\n",
        )
        .unwrap();
        edit_lock(repo, manager, |lock| match manager {
            Manager::Npm => {
                lock["packages"]["packages/added"] = serde_json::json!({
                    "name": "@fixture/added",
                    "version": "1.0.0",
                    "dependencies": { "@fixture/shared": "*" },
                });
                lock["packages"]["node_modules/@fixture/added"] =
                    serde_json::json!({ "resolved": "packages/added", "link": true });
            }
            Manager::Pnpm => {
                lock["importers"]["packages/added"] = serde_json::json!({
                    "dependencies": {
                        "@fixture/shared": { "specifier": "workspace:*", "version": "link:../shared" },
                    },
                });
            }
        });
        let Some((consumer, specifier)) = consumer else {
            return;
        };
        edit_manifest(repo, &format!("{consumer}/package.json"), |manifest| {
            manifest["dependencies"]["@fixture/added"] = serde_json::json!(spec);
        });
        edit_lock(repo, manager, |lock| match manager {
            Manager::Npm => {
                lock["packages"][consumer]["dependencies"]["@fixture/added"] =
                    serde_json::json!("*");
            }
            Manager::Pnpm => {
                lock["importers"][consumer]["dependencies"]["@fixture/added"] = serde_json::json!({
                    "specifier": "workspace:*",
                    "version": "link:../../packages/added",
                });
            }
        });
        std::fs::write(
            repo.join(format!("{consumer}/src/added.ts")),
            format!("import {{ a }} from \"{specifier}\";\nexport const added = a;\n"),
        )
        .unwrap();
    }

    /// Each service's plan reason and whether its reading moved, after a
    /// commit that `change` makes on the dependency fixture.
    fn after_change(
        manager: Manager,
        change: impl FnOnce(&Path),
    ) -> (Vec<Option<Reason>>, Vec<bool>) {
        let (repo, base, services) = dependency_workspace(manager);
        after_change_from(&repo, &base, &services, change)
    }

    fn after_change_from(
        repo: &tempfile::TempDir,
        base: &str,
        services: &[Config],
        change: impl FnOnce(&Path),
    ) -> (Vec<Option<Reason>>, Vec<bool>) {
        let blobs = stored_at(services, base);
        change(repo.path());
        commit_all(repo.path(), "change");
        let scopes = scopes_of(repo.path(), services, &blobs, &names_of(services));
        let path = repo.path().to_string_lossy().to_string();
        let changes = ChangedSince::new(&path, services, &[]);
        let moved = reading_moved_since(&path, services, &changes, base);
        (reasons(&scopes), moved)
    }

    /// The fixture's services, in order: api, web, worker. `worker` imports
    /// the added package; its own dependency on `@fixture/shared`, which
    /// `worker` also loads, moves nothing.
    #[test]
    fn an_added_workspace_package_reaches_only_the_services_that_load_it() {
        for manager in [Manager::Npm, Manager::Pnpm] {
            let (reasons, moved) = after_change(manager, |repo| {
                add_workspace_package(repo, manager, Some(("apps/worker", "@fixture/added")))
            });
            assert_eq!(
                reasons,
                [None, None, Some(Reason::InputsChanged)],
                "{moved:?}"
            );
            assert_eq!(moved, [false, false, true]);
        }
    }

    #[test]
    fn an_added_workspace_package_nothing_loads_moves_no_service() {
        for manager in [Manager::Npm, Manager::Pnpm] {
            let (reasons, moved) =
                after_change(manager, |repo| add_workspace_package(repo, manager, None));
            assert_eq!(reasons, [None, None, None]);
            assert_eq!(moved, [false, false, false]);
        }
    }

    /// What a service loads keeps the name of a workspace package the change
    /// added, so the lockfile walk reaches it as it reaches a registry
    /// package; the workspace packages already there stay out.
    #[test]
    fn an_added_workspace_name_reaches_through_the_loaded_walk() {
        for manager in [Manager::Npm, Manager::Pnpm] {
            let (repo, base, services) = dependency_workspace(manager);
            add_workspace_package(
                repo.path(),
                manager,
                Some(("apps/worker", "@fixture/added")),
            );
            commit_all(repo.path(), "added");
            let path = repo.path().to_string_lossy().to_string();
            let top = crate::git_state::toplevel(&path).unwrap();
            let changes = ChangedSince::new(&path, &services, &[]);
            let moved = changes
                .dependency_move(&base, &top)
                .expect("an added workspace package is read");
            let reads = ClosureReads::default();
            let worker = &services[2];
            let inputs = service_inputs(&path, &top, worker, &reads);
            let loaded = loaded_packages(&path, &top, worker, &inputs, &reads, &moved);
            assert!(loaded.contains("@fixture/added"), "{loaded:?}");
            assert!(!loaded.contains("@fixture/shared"), "{loaded:?}");
        }
    }

    /// A package added under a directory no workspace glob covers changes an
    /// install this rule does not read.
    #[test]
    fn an_added_manifest_outside_the_workspace_analyses_every_service() {
        for manager in [Manager::Npm, Manager::Pnpm] {
            let (reasons, moved) = after_change(manager, |repo| {
                std::fs::create_dir_all(repo.join("tools/gen")).unwrap();
                std::fs::write(
                    repo.join("tools/gen/package.json"),
                    r#"{ "name": "@fixture/gen", "version": "1.0.0" }"#,
                )
                .unwrap();
                edit_lock(repo, manager, |lock| match manager {
                    Manager::Npm => {
                        lock["packages"]["tools/gen"] =
                            serde_json::json!({ "name": "@fixture/gen", "version": "1.0.0" });
                    }
                    Manager::Pnpm => lock["importers"]["tools/gen"] = serde_json::json!({}),
                });
            });
            assert_eq!(reasons, [Some(Reason::RepoInputChanged); 3]);
            assert_eq!(moved, [true, true, true]);
        }
    }

    #[test]
    fn an_added_lockfile_importer_without_its_manifest_analyses_every_service() {
        for manager in [Manager::Npm, Manager::Pnpm] {
            let (reasons, moved) = after_change(manager, |repo| {
                add_workspace_package(repo, manager, None);
                std::fs::remove_file(repo.join("packages/added/package.json")).unwrap();
            });
            assert_eq!(reasons, [Some(Reason::RepoInputChanged); 3]);
            assert_eq!(moved, [true, true, true]);
        }
    }

    #[test]
    fn an_added_workspace_package_beside_a_workspace_list_edit_analyses_every_service() {
        for manager in [Manager::Npm, Manager::Pnpm] {
            let (reasons, moved) = after_change(manager, |repo| {
                add_workspace_package(repo, manager, None);
                match manager {
                    Manager::Npm => edit_manifest(repo, "package.json", |manifest| {
                        manifest["workspaces"] =
                            serde_json::json!(["apps/*", "packages/*", "tools/*"]);
                    }),
                    Manager::Pnpm => std::fs::write(
                        repo.join("pnpm-workspace.yaml"),
                        "packages:\n  - 'apps/*'\n  - 'packages/*'\n  - 'tools/*'\n",
                    )
                    .unwrap(),
                }
            });
            assert_eq!(reasons, [Some(Reason::RepoInputChanged); 3]);
            assert_eq!(moved, [true, true, true]);
        }
    }

    #[test]
    fn a_deleted_workspace_package_analyses_every_service() {
        for manager in [Manager::Npm, Manager::Pnpm] {
            let (repo, _, services) = dependency_workspace(manager);
            add_workspace_package(repo.path(), manager, None);
            let base = commit_all(repo.path(), "added");
            let (reasons, moved) = after_change_from(&repo, &base, &services, |repo| {
                std::fs::remove_dir_all(repo.join("packages/added")).unwrap();
                let versions = first_versions();
                write_dependencies(repo, manager, &versions, &versions);
            });
            assert_eq!(reasons, [Some(Reason::RepoInputChanged); 3]);
            assert_eq!(moved, [true, true, true]);
        }
    }

    // --- carrick#3622 T2: a name declared again in another map, which the
    // lockfile installs unchanged ---

    /// Each service's plan reason and whether its reading moved, after a
    /// commit that bumps `lib-b` (which only `worker` loads) and makes
    /// `change`, from a stored commit that `prep` made on the dependency
    /// fixture. `prep` is applied again after the bump rewrites every
    /// manifest and the lockfile.
    fn after_prep_and_change(
        manager: Manager,
        prep: impl Fn(&Path),
        change: impl FnOnce(&Path),
    ) -> (Vec<Option<Reason>>, Vec<bool>) {
        let (repo, _, services) = dependency_workspace(manager);
        prep(repo.path());
        let base = commit_all(repo.path(), "prep");
        after_change_from(&repo, &base, &services, |repo| {
            let bumped = moved(&first_versions(), "lib-b", "1.1.0");
            write_dependencies(repo, manager, &bumped, &bumped);
            prep(repo);
            change(repo);
        })
    }

    /// The root's `@types/node` leaves `devDependencies` for `dependencies`.
    fn root_types_at_runtime(repo: &Path, manager: Manager) {
        edit_manifest(repo, "package.json", |manifest| {
            let spec = manifest["devDependencies"]
                .as_object_mut()
                .unwrap()
                .remove("@types/node")
                .unwrap();
            manifest["dependencies"]["@types/node"] = spec;
        });
        edit_lock(repo, manager, |lock| {
            let root = match manager {
                Manager::Npm => &mut lock["packages"][""],
                Manager::Pnpm => &mut lock["importers"]["."],
            };
            let value = root["devDependencies"]
                .as_object_mut()
                .unwrap()
                .remove("@types/node")
                .unwrap();
            root["dependencies"]["@types/node"] = value;
        });
    }

    /// The manifest in `dir` (`""` for the root) also declares `@types/node`
    /// in `map` at `spec`, as npm records it; pnpm lists a name once per
    /// importer, so its lockfile is unchanged.
    fn declare_types_also(repo: &Path, manager: Manager, dir: &str, map: &str, spec: &str) {
        let manifest = Path::new(dir).join("package.json");
        edit_manifest(repo, &manifest.to_string_lossy(), |manifest| {
            manifest[map]["@types/node"] = serde_json::json!(spec);
        });
        if let Manager::Npm = manager {
            edit_lock(repo, manager, |lock| {
                lock["packages"][dir][map]["@types/node"] = serde_json::json!(spec);
            });
        }
    }

    /// `web` declares `@types/node` at `1.0.0` in `dependencies`.
    fn web_declares_types(repo: &Path, manager: Manager) {
        edit_manifest(repo, "apps/web/package.json", |manifest| {
            manifest["dependencies"]["@types/node"] = serde_json::json!("1.0.0");
        });
        edit_lock(repo, manager, |lock| match manager {
            Manager::Npm => {
                lock["packages"]["apps/web"]["dependencies"]["@types/node"] =
                    serde_json::json!("1.0.0");
            }
            Manager::Pnpm => {
                lock["importers"]["apps/web"]["dependencies"]["@types/node"] =
                    serde_json::json!({ "specifier": "1.0.0", "version": "1.0.0" });
            }
        });
    }

    /// The root manifest declares `@types/node` again in `dependencies` at
    /// `spec`, beside a bump of `lib-b` that only `worker` loads; with
    /// `leave_dev`, it leaves `devDependencies`. The lockfile records it as
    /// the manager would.
    fn declare_types_again(repo: &Path, manager: Manager, spec: &str, leave_dev: bool) {
        let bumped = moved(&first_versions(), "lib-b", "1.1.0");
        write_dependencies(repo, manager, &bumped, &bumped);
        edit_manifest(repo, "package.json", |manifest| {
            manifest["dependencies"]["@types/node"] = serde_json::json!(spec);
            if leave_dev {
                manifest["devDependencies"]
                    .as_object_mut()
                    .unwrap()
                    .remove("@types/node");
            }
        });
        edit_lock(repo, manager, |lock| match manager {
            Manager::Npm => {
                let root = &mut lock["packages"][""];
                root["dependencies"]["@types/node"] = serde_json::json!(spec);
                if leave_dev {
                    root["devDependencies"]
                        .as_object_mut()
                        .unwrap()
                        .remove("@types/node");
                }
            }
            Manager::Pnpm => {
                // pnpm lists a name once per importer, under `dependencies`.
                let root = &mut lock["importers"]["."];
                let mut entry = root["devDependencies"]
                    .as_object_mut()
                    .unwrap()
                    .remove("@types/node")
                    .unwrap();
                entry["specifier"] = serde_json::json!(spec);
                root["dependencies"]["@types/node"] = entry;
            }
        });
    }

    /// The root's runtime `@types/node` declared again in `devDependencies`
    /// at the spec the lockfile installs moves nothing: the compiler's
    /// types, the runtime set and the install are as they were, and no
    /// service is rooted at the root. Only `worker` loads the bumped `lib-b`.
    #[test]
    fn a_runtime_dependency_declared_again_as_dev_moves_nothing() {
        for manager in [Manager::Npm, Manager::Pnpm] {
            let (reasons, moved) = after_prep_and_change(
                manager,
                |repo| root_types_at_runtime(repo, manager),
                |repo| declare_types_also(repo, manager, "", "devDependencies", "1.0.0"),
            );
            assert_eq!(
                reasons,
                [None, None, Some(Reason::InputsChanged)],
                "{moved:?}"
            );
            assert_eq!(moved, [false, false, true]);
        }
    }

    /// Framework detection sends a service root manifest's `dependencies`
    /// and `devDependencies` by name, so a name declared again into one of
    /// them moves the service rooted there; `peerDependencies` is not sent.
    #[test]
    fn a_service_manifest_declaring_again_keeps_its_own_detection_moved() {
        for manager in [Manager::Npm, Manager::Pnpm] {
            for (map, expected) in [
                ("devDependencies", [false, true, true]),
                ("peerDependencies", [false, false, true]),
            ] {
                let (_, moved) = after_prep_and_change(
                    manager,
                    |repo| web_declares_types(repo, manager),
                    |repo| declare_types_also(repo, manager, "apps/web", map, "1.0.0"),
                );
                assert_eq!(moved, expected, "{map}");
            }
        }
    }

    /// The same declaration with nothing else moving still moves `web`'s
    /// detection, so the change does not read as moving nothing.
    #[test]
    fn a_service_manifest_declaring_again_alone_moves_something() {
        let (repo, _, services) = dependency_workspace(Manager::Npm);
        web_declares_types(repo.path(), Manager::Npm);
        let base = commit_all(repo.path(), "prep");
        declare_types_also(
            repo.path(),
            Manager::Npm,
            "apps/web",
            "devDependencies",
            "1.0.0",
        );
        commit_all(repo.path(), "again");
        let path = repo.path().to_string_lossy().to_string();
        let top = crate::git_state::toplevel(&path).unwrap();
        let changes = ChangedSince::new(&path, &services, &[]);
        let moved = changes
            .dependency_move(&base, &top)
            .expect("a same-spec declaration is read");
        assert!(!moved.moves_nothing());
    }

    /// A different spec, a name that was not at runtime before, or a name
    /// that left a map is a re-specification: the compiler's own types reach
    /// every service.
    #[test]
    fn a_dependency_declared_again_at_another_spec_or_status_stays_moved() {
        for manager in [Manager::Npm, Manager::Pnpm] {
            let (reasons, moved) = after_prep_and_change(
                manager,
                |repo| root_types_at_runtime(repo, manager),
                |repo| declare_types_also(repo, manager, "", "devDependencies", "^1.0.0"),
            );
            assert_eq!(reasons, [Some(Reason::InputsChanged); 3], "spec");
            assert_eq!(moved, [true, true, true], "spec");
            for leave_dev in [false, true] {
                let (reasons, moved) = after_change(manager, |repo| {
                    declare_types_again(repo, manager, "1.0.0", leave_dev)
                });
                assert_eq!(reasons, [Some(Reason::InputsChanged); 3], "{leave_dev}");
                assert_eq!(moved, [true, true, true], "{leave_dev}");
            }
        }
    }

    /// A blobless clone with no remote holds the commit's tree but not its
    /// copy of the lockfile, so nothing says what moved.
    #[test]
    fn a_stored_lockfile_the_clone_cannot_read_analyses_every_service() {
        let (server, a, services) = dependency_workspace(Manager::Npm);
        let bumped = moved(&first_versions(), "lib-d", "1.1.0");
        write_dependencies(server.path(), Manager::Npm, &bumped, &bumped);
        commit_all(server.path(), "move");
        let clone = crate::git_state::tests::clone_without_remote(server.path(), &a, true);
        let blobs = stored_at(&services, &a);
        let scopes = scopes_of(
            &clone.path().join("clone"),
            &services,
            &blobs,
            &names_of(&services),
        );
        assert_eq!(
            reasons(&scopes),
            [Some(Reason::RepoInputChanged); 3],
            "{scopes:?}"
        );
    }

    /// Main's copy of `api` sits at A, before a bump of `lib-b` that `api`
    /// does not load: it is still main's at the base. `worker` loads it.
    #[test]
    fn a_copy_stored_before_a_dependency_move_it_does_not_load_is_current() {
        let (repo, a, services) = dependency_workspace(Manager::Npm);
        let bumped = moved(&first_versions(), "lib-b", "1.1.0");
        write_dependencies(repo.path(), Manager::Npm, &bumped, &bumped);
        let b = commit_all(repo.path(), "move");
        let main_self = [
            copy_at("api", &a),
            copy_at("web", &b),
            copy_at("worker", &b),
        ];
        let repo_path = repo.path().to_string_lossy();
        let changes = ChangedSince::new(&repo_path, &[], &[]);
        let judge = CopyAgainstBase::new(&repo_path, &services, &changes);
        assert_eq!(judge.differs(&main_self[0], &b), Some(false));
        assert_eq!(judge.differs(&copy_at("worker", &a), &b), Some(true));
    }

    /// carrick#3176. Main's copy of `api` was carried at A across a root
    /// `version` bump to B, which moves no package. A pull request that bumps
    /// the version again edits a repository input, which leaves what `api`
    /// loads unread on this tree, but a move of nothing reaches no service
    /// whatever it loads: the copy is main's at B, as the carry said.
    #[test]
    fn a_copy_carried_across_a_version_bump_is_current_for_a_pr_that_bumps_it_again() {
        let (repo, a, services) = versioned_workspace();
        set_version(repo.path(), "package.json", "1.0.1");
        let b = commit_all(repo.path(), "bump");
        set_version(repo.path(), "package.json", "1.0.2");
        let main_self = [
            copy_at("api", &a),
            copy_at("web", &b),
            copy_at("worker", &b),
        ];
        let repo_path = repo.path().to_string_lossy();
        let changes = ChangedSince::new(&repo_path, &[], &[]);
        let judge = CopyAgainstBase::new(&repo_path, &services, &changes);
        assert_eq!(judge.differs(&main_self[0], &b), Some(false));
    }

    /// A move of a package, read under a pull request that edits a
    /// repository input, stays unread: the copy is stale.
    #[test]
    fn a_copy_stored_before_a_dependency_move_is_stale_for_a_pr_that_edits_a_manifest() {
        let (repo, a, services) = dependency_workspace(Manager::Npm);
        let bumped = moved(&first_versions(), "lib-b", "1.1.0");
        write_dependencies(repo.path(), Manager::Npm, &bumped, &bumped);
        let b = commit_all(repo.path(), "move");
        set_version(repo.path(), "package.json", "9.9.9");
        let main_self = [
            copy_at("api", &a),
            copy_at("web", &b),
            copy_at("worker", &b),
        ];
        let repo_path = repo.path().to_string_lossy();
        let changes = ChangedSince::new(&repo_path, &[], &[]);
        let judge = CopyAgainstBase::new(&repo_path, &services, &changes);
        assert_eq!(judge.differs(&main_self[0], &b), Some(true));
    }
}
