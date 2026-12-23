//! Per-position compiler rows (carrick#2405, move 2 of the fact layer).
//!
//! Before a service's analysis starts its sidecar, a fresh record-only
//! sidecar walks the service's source files and writes, for every call,
//! member access, comparison and expression identifier, what the compiler
//! knows there: the symbol, the declaration's file and line, the declaring
//! package and the type text. The walk is the sidecar's
//! (`src/sidecar/src/position-rows.ts`); the walks are admitted beside the
//! analyses, on the run's one memory budget (`crate::engine::walk_lane`,
//! carrick#3085), and a service's walk process exits before its own analysis
//! starts.
//!
//! Every scan walks (carrick#3283). With a local
//! store directory ([`CACHE_DIR_ENV`]) it writes
//! `<store>/positions/<repo>__<service>.jsonl.gz` beside the blobs. Both blob
//! listings read top-level `*.json` only, so the subdirectory is never read
//! as a blob. Without one (the Action, the cloud runner) it writes under a
//! per-run directory in the OS temp dir, never inside the scanned tree, and
//! the file is removed when the run ends ([`Destination`]). A walk that dies or
//! misses its deadline loses that service's rows and says so in the run log,
//! and nothing else: it is never a scan-health entry, a finding or a stop.
//!
//! The rows are read before each analysis pass's discovery (the loop, and
//! the owed-work retry), into a [`PositionIndex`] the
//! request summaries carry. Nothing reads a row yet (move 3 of the fact
//! layer reads them slice by slice); a lookup that finds none is a hole with
//! a reason ([`HoleReason`]), never a fallback.
//!
//! The file format is pinned here by serde types both sides read
//! (`tests/fixtures/position-rows/api.expected.jsonl`). seams-engineer owns it
//! from move 3; a change to it is a seam change.
//!
//! The file is gzip JSON lines. Line 1 is the [`Header`]. Then one
//! [`FileRows`] line per source file, in request order. A row's key is
//! `(start, end, kind)`: TypeScript `getStart()`/`getEnd()` of the node, in
//! UTF-16 code units from the start of the file, which is what
//! [`crate::utils::sidecar_position`] gives for an SWC span. [`Kind::Decl`]
//! rows are one kind several rows share a key of
//! ([`PositionIndex::union_declarations`]); [`Kind::ReceiverType`] rows are
//! the other ([`PositionIndex::receiver_declarations`]).
//!
//! Version 2 (carrick#2430) added `impl` rows and [`Kind::Jsx`]; version 3
//! (carrick#2448) added [`Kind::Decl`]; version 4 (carrick#2561) dropped
//! `impl` rows, whose go-to-implementation search was most of the walk and
//! which nothing read (carrick#2432 asks for implementations where discovery
//! stops); version 5 (carrick#2448) added [`Kind::TypedDecl`]; version 6
//! added [`Kind::ReceiverType`]; version 7 widened the flags to sixteen bits
//! and added [`FLAG_DECLARED_TYPE`]. A file of any other version is not
//! read: its service reads as [`HoleReason::RowsMissing`]. A walk removes any
//! earlier rows file before it writes. The rows of a service a later laptop
//! pass carries are used again instead of walked, only when [`kept_rows`]
//! finds them exactly what a walk would write (carrick#3027).
//!
//! [`FLAG_PUBLISHED`] and [`FLAG_MODULE_DEFAULT`] (carrick#2508) are flag
//! bits, not a new version: a row written without them
//! still reads, and reads as a declaration nothing says is published, which
//! discovery's name match abstains on. [`FLAG_RUNS_HANDED`] (carrick#2634)
//! is one too: a call row without it reads as "not stated", which abstains.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::time::Instant;

use crate::utils::Utf16Offsets;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tracing::{debug, warn};

use crate::cloud_storage::{CACHE_DIR_ENV, blob_stem};
use crate::request_summary::HoleReason;
use crate::services::type_sidecar::{PositionRowsCounts, SidecarRecipe};

/// The store subdirectory the rows files go in.
pub const POSITIONS_DIR: &str = "positions";

/// The format version the header carries.
pub const FORMAT_VERSION: u32 = 7;

/// The type is `any`, declared or inferred. Never set with [`FLAG_ERROR_TYPE`].
pub const FLAG_ANY: u16 = 1;
/// The type is the compiler's error type: something did not resolve.
pub const FLAG_ERROR_TYPE: u16 = 2;
/// The checker threw at this node; the row holds nothing else.
pub const FLAG_CHECKER_THREW: u16 = 4;
/// The declaration is outside the checkout, not the default library and in
/// no installed package, so `decl_file` is `null`.
pub const FLAG_DECLARATION_UNNAMED: u16 = 8;
/// A [`Kind::Decl`] row standing for more rows than the walk lists (16); it
/// names none.
pub const FLAG_TOO_MANY: u16 = 16;
/// The declaration is published under the row's symbol name: its module
/// exports it by that name, or it is a global (a script's top-level
/// declaration, or one in `declare global`). A member of a class,
/// interface, type literal or object literal never is.
pub const FLAG_PUBLISHED: u16 = 32;
/// The declaration is what its module exports as `export =` or `default`.
pub const FLAG_MODULE_DEFAULT: u16 = 64;
/// A [`Kind::Call`] row only: the call's declared return is the result of
/// the function it is handed (`ReturnType<F>`, a type parameter the handed
/// function returns, or an awaitable of one), so the library runs it and
/// hands its result back (carrick#2634). The last bit of the first byte; the
/// flags are sixteen bits since format 7. Pinned to the sidecar's
/// `FLAG_RUNS_HANDED` by `position-rows-runs-handed.test.ts`.
pub const FLAG_RUNS_HANDED: u16 = 128;
/// A [`Kind::ReceiverType`] row only: the type alias a package declares that
/// the receiver was *declared* as (a make's declared return, or an
/// annotation walked through the checkout's own aliases), not a type the
/// value holds. The compiler prints a proxy by what its alias expands to, so
/// the alias is read from the declaration. At most one per receiver span;
/// [`Self::receiver_declarations`] lists it beside the class rows. Pinned to
/// the sidecar's `FLAG_DECLARED_TYPE` by `position-rows-declared-type.test.ts`.
pub const FLAG_DECLARED_TYPE: u16 = 256;

/// Line 1 of a rows file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Header {
    pub v: u32,
    /// The compiler version the rows were read with.
    pub typescript: String,
    pub service: String,
    /// How many [`FileRows`] lines follow.
    pub files: usize,
}

/// One source file's rows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FileRows {
    /// Relative to the scanned repo's root, with `/` separators.
    pub f: String,
    /// sha256 hex of the file's bytes on disk, BOM included. Absent only for
    /// a file that could not be read. A reader whose bytes hash otherwise
    /// holds stale rows, and that is a hole, never a guess.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub h: Option<String>,
    /// Why the file has no rows.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skip: Option<Skip>,
    pub r: Vec<Row>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Skip {
    Unreadable,
    NotInProgram,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    /// A call, `new` or tagged template: the callee's symbol, the result's type.
    Call,
    /// A property or element access: the name's or argument's symbol.
    Member,
    /// `=== !== == != < > <= >= instanceof in`: the left operand.
    Compare,
    /// An identifier in expression position.
    Ident,
    /// One declaration of a `call` or `member` row's member read on a union
    /// whose constituents declare it at more than one place (two classes
    /// behind `a ? x : y`), at that row's span, which names only the first:
    /// the constituent member's declaration, or for a member with none (a
    /// mapped type's) the constituent type's own; no type. Ordered by
    /// declaring file, then position; past the cap, one row with
    /// [`FLAG_TOO_MANY`] and nothing else.
    Decl,
    /// A JSX opening or self-closing element, at its tag: the declaration
    /// the tag names (for an intrinsic, the `JSX.IntrinsicElements` member)
    /// and the tag's type (an intrinsic's attributes).
    Jsx,
    /// A `call` row's callee TYPE (carrick#2448): written beside a `call`
    /// row, at its span, when the callee symbol is a value (a parameter, a
    /// property, a local) and its type is a named function's own
    /// (`send: typeof fetch`). The row names that function's declaration as
    /// the compiler records it: symbol, file, line, package, and the
    /// [`FLAG_PUBLISHED`] / [`FLAG_MODULE_DEFAULT`] bits; no type. None where
    /// the callee symbol is that declaration, or the type is anonymous.
    TypedDecl,
    /// A `member` row's RECEIVER type: written at the span of
    /// the object the member is read on, only where the member is declared
    /// in another package than the class that object's type holds (an `on`
    /// a socket class inherits from a base package). One row per named class (an interface gets none)
    /// of the receiver's type after the alias is resolved, so an
    /// intersection gives several, ordered by declaring file, then position:
    /// symbol, file, line, package and the [`FLAG_PUBLISHED`] /
    /// [`FLAG_MODULE_DEFAULT`] bits of the class's declaration; no type.
    /// Past the cap, one row with [`FLAG_TOO_MANY`] and nothing else.
    ReceiverType,
}

/// `[kind, start, end, symbol, decl_file, decl_line, decl_package, type_text, flags]`.
///
/// `decl_file` is a repo-relative path (`node_modules/...` included),
/// `lib:<file>` for the compiler's default library, `pkg:<name>/<path>` for
/// an installed package outside the repo root, or `null` with
/// [`FLAG_DECLARATION_UNNAMED`]. `decl_line` is 1-based.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Row(
    pub Kind,
    pub u32,
    pub u32,
    pub Option<String>,
    pub Option<String>,
    pub Option<u32>,
    pub Option<String>,
    pub Option<String>,
    pub u16,
);

impl Row {
    pub fn kind(&self) -> Kind {
        self.0
    }
    pub fn start(&self) -> u32 {
        self.1
    }
    pub fn end(&self) -> u32 {
        self.2
    }
    pub fn symbol(&self) -> Option<&str> {
        self.3.as_deref()
    }
    pub fn decl_file(&self) -> Option<&str> {
        self.4.as_deref()
    }
    pub fn decl_line(&self) -> Option<u32> {
        self.5
    }
    pub fn decl_package(&self) -> Option<&str> {
        self.6.as_deref()
    }
    pub fn type_text(&self) -> Option<&str> {
        self.7.as_deref()
    }
    pub fn flags(&self) -> u16 {
        self.8
    }
}

/// A rows file, read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RowsFile {
    pub header: Header,
    pub files: Vec<FileRows>,
}

/// Read a rows file from gzip JSON lines.
pub fn read_rows_file(path: &Path) -> Result<RowsFile, String> {
    let file = std::fs::File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
    read_rows(BufReader::new(flate2::read::GzDecoder::new(file)))
}

/// [`read_rows_file`] over decompressed lines.
pub fn read_rows(reader: impl BufRead) -> Result<RowsFile, String> {
    let mut lines = reader.lines();
    let header: Header = match lines.next() {
        Some(line) => serde_json::from_str(&line.map_err(|e| e.to_string())?)
            .map_err(|e| format!("header: {e}"))?,
        None => return Err("an empty rows file".to_string()),
    };
    if header.v != FORMAT_VERSION {
        return Err(format!(
            "format version {} is not {FORMAT_VERSION}",
            header.v
        ));
    }
    let mut files = Vec::with_capacity(header.files);
    for (index, line) in lines.enumerate() {
        let line = line.map_err(|e| e.to_string())?;
        if line.is_empty() {
            continue;
        }
        files.push(serde_json::from_str(&line).map_err(|e| format!("line {}: {e}", index + 2))?);
    }
    if files.len() != header.files {
        return Err(format!(
            "the header says {} file(s) and {} follow",
            header.files,
            files.len()
        ));
    }
    Ok(RowsFile { header, files })
}

/// The digest a rows file's `h` holds for `bytes`: sha256, lowercase hex.
pub fn content_hash(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

/// Where one service's rows file goes this run.
///
/// Under a directory of this run's own in the OS temp dir: the file, its
/// walk record and, once empty, the directory are removed when this is
/// dropped, which is when the run ends (carrick#2413). With a local store the
/// rows land beside the blobs too, but only once the run has decided it keeps
/// the service's blob ([`Destination::lands_at`]): a service held on its
/// stored generation keeps that generation's rows (carrick#4183).
#[derive(Debug)]
pub struct Destination {
    path: PathBuf,
    /// The per-run temp directory the file sits in; `None` for kept rows.
    temporary: Option<PathBuf>,
    /// Where the rows go in the local store if the run keeps them.
    lands_at: Option<PathBuf>,
}

impl Destination {
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Rows an earlier pass kept at `path`: never removed by this run, and
    /// already where they are kept.
    pub fn kept(path: PathBuf) -> Self {
        Self {
            path,
            temporary: None,
            lands_at: None,
        }
    }

    /// Where the rows go in the local store once the run keeps the
    /// service's blob ([`land`]); `None` with no store, or for kept rows.
    pub fn lands_at(&self) -> Option<&Path> {
        self.lands_at.as_deref()
    }

    /// Whether the file is removed when this is dropped.
    pub fn is_temporary(&self) -> bool {
        self.temporary.is_some()
    }
}

impl Drop for Destination {
    fn drop(&mut self) {
        if let Some(dir) = &self.temporary {
            let _ = std::fs::remove_file(&self.path);
            let _ = std::fs::remove_file(partial_path(&self.path));
            let _ = std::fs::remove_file(walked_at_path(&self.path));
            // Another service of this run may still be writing beside it.
            let _ = std::fs::remove_dir(dir);
        }
    }
}

/// Where a service's rows go this run.
///
/// `uploads` is whether the run writes an index (`--upload`, a main push, the
/// laptop indexer into its store). A run that writes nothing (`--no-upload`,
/// a PR scan) leaves the local store untouched too, so its rows never land
/// there (carrick#3283).
pub fn destination(uploads: bool, repo_name: &str, service_name: Option<&str>) -> Destination {
    let store = std::env::var_os(CACHE_DIR_ENV)
        .map(PathBuf::from)
        .filter(|_| uploads);
    let runner = if store.is_none() && uploads {
        runner_rows_dir()
    } else {
        None
    };
    destination_from(
        store.or(runner).as_deref(),
        &std::env::temp_dir(),
        repo_name,
        service_name,
    )
}

/// Internal: the cloud runner's directory for position rows. An uploading run
/// with no local store lands each service's rows at
/// `<dir>/positions/<stem>.jsonl.gz`, through the same [`land`] a local store
/// uses, so `__matched-pass --store <dir>` reads them. Unset, nothing changes.
pub const RUNNER_ROWS_DIR_ENV: &str = "CARRICK_RUNNER_ROWS_DIR";

/// [`RUNNER_ROWS_DIR_ENV`]'s directory when it is set and exists; a set one
/// that does not is one logged warning and no rows landed there.
fn runner_rows_dir() -> Option<PathBuf> {
    let dir = PathBuf::from(std::env::var_os(RUNNER_ROWS_DIR_ENV).filter(|d| !d.is_empty())?);
    if dir.is_dir() {
        return Some(dir);
    }
    static WARNED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    if !WARNED.swap(true, std::sync::atomic::Ordering::SeqCst) {
        tracing::warn!(
            "{RUNNER_ROWS_DIR_ENV} names {}, which is not a directory: position rows are not kept",
            dir.display()
        );
    }
    None
}

/// Whether `to` sits under [`RUNNER_ROWS_DIR_ENV`]'s directory.
pub fn is_runner_rows_path(to: &Path) -> bool {
    std::env::var_os(RUNNER_ROWS_DIR_ENV)
        .filter(|d| !d.is_empty())
        .is_some_and(|d| to.starts_with(d))
}

/// [`destination`] over the settings it reads: the local store and the OS
/// temp dir.
pub fn destination_from(
    store: Option<&Path>,
    temp: &Path,
    repo_name: &str,
    service_name: Option<&str>,
) -> Destination {
    let name = format!("{}.jsonl.gz", blob_stem(repo_name, service_name));
    let dir = temp.join(format!("carrick-positions-{}", std::process::id()));
    Destination {
        path: dir.join(&name),
        temporary: Some(dir),
        lands_at: store
            .filter(|dir| !dir.as_os_str().is_empty())
            .map(|store| store.join(POSITIONS_DIR).join(name)),
    }
}

/// Put the rows file at `rows` and its walk record at `to`, or, with `rows`
/// `None` (a walk that wrote none), remove what `to` holds. The record goes
/// first and lands last, and the rows land whole (copied under a temporary
/// name, then renamed), so a reader never pairs new rows with an old record.
/// Best effort: rows that did not land are walked next time. Whether the rows
/// landed.
pub fn land(rows: Option<&Path>, to: &Path) -> bool {
    let record = walked_at_path(to);
    let _ = std::fs::remove_file(&record);
    let Some(rows) = rows else {
        let _ = std::fs::remove_file(to);
        return false;
    };
    let partial = partial_path(to);
    let copied = to
        .parent()
        .map_or(Ok(()), std::fs::create_dir_all)
        .and_then(|()| std::fs::copy(rows, &partial))
        .and_then(|_| std::fs::rename(&partial, to));
    if copied.is_err() {
        let _ = std::fs::remove_file(&partial);
        let _ = std::fs::remove_file(to);
        return false;
    }
    let _ = std::fs::copy(walked_at_path(rows), &record);
    true
}

/// The directory a laptop pass keeps its rows in between passes
/// (carrick#3027). Set by the indexer (`refresh`, `index`, `init`) on its
/// scans and, read-only, on `check --changed`'s; without it the rows sit in
/// the store's `positions/` directory, which outlives a run only when the
/// store does.
pub const KEPT_DIR_ENV: &str = "CARRICK_KEPT_POSITIONS_DIR";

/// Where an earlier pass may have left `service`'s rows: [`KEPT_DIR_ENV`],
/// else the local store's `positions/` directory. `None` with neither (the
/// Action, the cloud runner): their rows are per run and nothing is kept.
pub fn kept_path(repo_name: &str, service_name: Option<&str>) -> Option<PathBuf> {
    kept_path_from(
        std::env::var_os(KEPT_DIR_ENV).map(PathBuf::from).as_deref(),
        std::env::var_os(CACHE_DIR_ENV)
            .map(PathBuf::from)
            .as_deref(),
        repo_name,
        service_name,
    )
}

/// [`kept_path`] over the settings it reads.
pub fn kept_path_from(
    kept: Option<&Path>,
    store: Option<&Path>,
    repo_name: &str,
    service_name: Option<&str>,
) -> Option<PathBuf> {
    let present = |dir: &&Path| !dir.as_os_str().is_empty();
    let dir = kept
        .filter(present)
        .map(Path::to_path_buf)
        .or_else(|| store.filter(present).map(|s| s.join(POSITIONS_DIR)))?;
    Some(dir.join(format!("{}.jsonl.gz", blob_stem(repo_name, service_name))))
}

/// Where the rows fetched from `service`'s stored record go (carrick#3086):
/// beside the laptop's kept rows when [`KEPT_DIR_ENV`] is set, so a later
/// re-check of the same hosted copy reads them without fetching again
/// (READY-K K-D11); otherwise in `temp`, the run's own directory for them.
pub fn fetched_path_from(
    kept: Option<&Path>,
    temp: &Path,
    repo_name: &str,
    service_name: Option<&str>,
) -> PathBuf {
    let name = format!("{}.jsonl.gz", blob_stem(repo_name, service_name));
    match kept.filter(|dir| !dir.as_os_str().is_empty()) {
        Some(dir) => dir.join(name),
        None => temp.join(name),
    }
}

/// The run's directory for fetched rows under `temp`: the scan process's
/// own temp dir, never the scanned tree, removed when the run ends.
pub fn fetched_dir(temp: &Path) -> PathBuf {
    temp.join(format!("carrick-fetched-positions-{}", std::process::id()))
}

/// Whether `rows` already holds a record of a walk by `walked_by` stated at
/// `commit`: a fetch of the same stored record again would write the same
/// two lines.
pub fn holds_record(rows: &Path, walked_by: &str, commit: &str) -> bool {
    rows.is_file()
        && std::fs::read_to_string(walked_at_path(rows))
            .is_ok_and(|record| record == format!("{walked_by}\n{commit}\n"))
}

/// The stamp a rows file this build walks carries, for the readers that must
/// match it (`carrick refresh`'s rows download, carrick#3245).
pub(crate) fn current_walk_stamp() -> String {
    walk_stamp()
}

/// Write a stored record's rows at `to` with the record beside them that
/// [`kept_rows`] reads: walked by `walked_by` (the build that walked them),
/// stated at `commit` (the stored blob's, which the service is carried at).
/// The rows land whole and the record last, as [`land`] does. The bytes are
/// data: [`kept_rows`] re-reads and re-hashes every file before any use.
/// Whether both landed.
pub fn write_fetched(to: &Path, gz: &[u8], walked_by: &str, commit: &str) -> bool {
    let record = walked_at_path(to);
    let _ = std::fs::remove_file(&record);
    let partial = partial_path(to);
    let written = to
        .parent()
        .map_or(Ok(()), create_private_dir)
        .and_then(|()| std::fs::write(&partial, gz))
        .and_then(|()| std::fs::rename(&partial, to))
        .and_then(|()| std::fs::write(&record, format!("{walked_by}\n{commit}\n")));
    if written.is_err() {
        let _ = std::fs::remove_file(&partial);
        let _ = std::fs::remove_file(to);
        let _ = std::fs::remove_file(&record);
        return false;
    }
    true
}

/// `dir` and its parents, the last one readable by this user alone.
fn create_private_dir(dir: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if dir
            .file_name()
            .is_some_and(|name| name.to_string_lossy().starts_with("carrick-fetched-"))
        {
            std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))?;
        }
    }
    Ok(())
}

/// The version of the walk: bumped by any change to what a walk writes for
/// the same input, in `src/sidecar/walk-version.json` (carrick#3245). That
/// file's `digests` and the sidecar test `walk-version.test.ts` hold it to the
/// rows the walk writes.
fn walk_version() -> u32 {
    static VERSION: std::sync::OnceLock<u32> = std::sync::OnceLock::new();
    *VERSION.get_or_init(|| {
        walk_version_in(include_str!("sidecar/walk-version.json"))
            .expect("walk-version.json names its walk")
    })
}

/// The `walk` of a `walk-version.json`'s text.
fn walk_version_in(text: &str) -> Option<u32> {
    let value: serde_json::Value = serde_json::from_str(text).ok()?;
    u32::try_from(value.get("walk")?.as_u64()?).ok()
}

/// The file at a sidecar's root that names the compiler its rows walk with,
/// written by every package build (`src/sidecar/scripts/lay-library.mjs`).
pub const WALK_COMPILER_FILE: &str = "walk-compiler.json";

/// The compiler a rows walk runs on, as far as it decides the walk's answer:
/// the engine (`layer`; an index written before L9 names `typescript-6`), the answering compiler's
/// major.minor, and the version of the library files it reads. Read from
/// [`WALK_COMPILER_FILE`] before any walk, and stated again by the walk's own
/// reply ([`PositionRowsCounts::walked_with`]).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct WalkCompiler {
    pub engine: String,
    pub lang: String,
    pub lib: String,
}

impl WalkCompiler {
    /// Whether each value is one word of printable ASCII, so that the stamp
    /// stays one line the cloud's `WALKED_BY` (128 characters) accepts.
    fn is_one_word_each(&self) -> bool {
        [&self.engine, &self.lang, &self.lib]
            .into_iter()
            .all(|value| {
                !value.is_empty()
                    && value.len() <= 32
                    && value.bytes().all(|b| b.is_ascii_graphic())
            })
    }

    /// The identity file's text read as one, or `None` when it names no usable compiler.
    pub fn from_json(text: &str) -> Option<Self> {
        serde_json::from_str::<Self>(text)
            .ok()
            .filter(Self::is_one_word_each)
    }
}

/// The compiler this run's rows walk with: the identity file beside the
/// sidecar the run resolves, read once. `None` for a package that wrote none
/// (an older one), a source checkout, or a file that names no usable compiler:
/// the stamp then keeps its build form. A checkout's bundle holds the file its
/// build wrote, but a checkout's own walks are held to their build alone, as
/// any engine a test puts in place of it is.
fn walk_compiler() -> Option<&'static WalkCompiler> {
    static COMPILER: std::sync::OnceLock<Option<WalkCompiler>> = std::sync::OnceLock::new();
    COMPILER
        .get_or_init(|| {
            let (entry, origin) = crate::engine_stamp::discover_sidecar_path()?;
            if origin == crate::engine_stamp::EngineOrigin::SourceCheckout {
                return None;
            }
            // `<root>/dist/src/index.js`
            let root = entry.parent()?.parent()?.parent()?;
            let text = std::fs::read_to_string(root.join(WALK_COMPILER_FILE)).ok()?;
            WalkCompiler::from_json(&text)
        })
        .as_ref()
}

/// The stamp of a rows file: which walk wrote it.
///
/// A clean, stamped build with a named compiler stamps the walk:
/// `walk <W> rows <F> engine <E> lang <M.m> lib <L>`. Any release that walks
/// the same way with the same compiler writes the same stamp, so rows another
/// release walked are read (carrick#3245). A dirty or unstamped build (every
/// debug build), or one with no identity file, stamps the build
/// (`<version> <commit>`): a half-changed walk never reads rows another build
/// wrote.
fn walk_stamp_from(
    build: Option<&crate::cloud_storage::ScannerBuild>,
    compiler: Option<&WalkCompiler>,
) -> String {
    match (build, compiler) {
        (Some(build), Some(compiler)) if !build.dirty => format!(
            "walk {} rows {FORMAT_VERSION} engine {} lang {} lib {}",
            walk_version(),
            compiler.engine,
            compiler.lang,
            compiler.lib
        ),
        _ => build_stamp_from(build),
    }
}

/// `<version> <commit>`, with `+dirty` on a build that is, and `unstamped`
/// on a build that names no commit.
fn build_stamp_from(build: Option<&crate::cloud_storage::ScannerBuild>) -> String {
    let commit = match build {
        Some(build) => format!(
            "{}{}",
            build.commit,
            if build.dirty { "+dirty" } else { "" }
        ),
        None => "unstamped".to_string(),
    };
    format!("{} {commit}", env!("CARGO_PKG_VERSION"))
}

pub(crate) fn walk_stamp() -> String {
    walk_stamp_from(
        crate::cloud_storage::ScannerBuild::current().as_ref(),
        walk_compiler(),
    )
}

/// The build's stamp (`<version> <commit>`) of a build that is stamped and
/// clean, or `None`: what the saved implementations answers and the saved
/// library verdicts are made by and read against
/// ([`crate::request_summary::saved_implementations`]). Those answers come
/// from other code than the walk, which changes every release, so they stay
/// with the build and not with the walk. A dirty or unstamped build neither
/// saves nor reads them.
pub(crate) fn clean_build_stamp() -> Option<String> {
    let build = crate::cloud_storage::ScannerBuild::current().filter(|build| !build.dirty)?;
    Some(build_stamp_from(Some(&build)))
}

/// Whether a walk's reply disagrees with the identity file this run read: the
/// file names a compiler and the walk says it ran on another (or says
/// nothing). The stamp was made from the file, so such a walk's rows are not
/// vouched for.
pub fn walked_with_disagrees(file: Option<&WalkCompiler>, reply: Option<&WalkCompiler>) -> bool {
    file.is_some_and(|file| reply != Some(file))
}

/// The record beside a rows file of what its walk was a walk of.
pub fn walked_at_path(rows: &Path) -> PathBuf {
    let mut name = rows.as_os_str().to_owned();
    name.push(".at");
    PathBuf::from(name)
}

/// Record that the rows file at `rows` were walked from the inputs a service
/// has at `commit` (this build's stamp beside it), or, with `None` (a tree
/// that is not a clean checkout of a commit), that nothing vouches for them.
/// Any earlier record is removed first.
pub fn record_walked_at(rows: &Path, commit: Option<&str>) {
    record_walked_by(rows, commit, &walk_stamp());
}

/// [`record_walked_at`] for a walk whose reply may not agree with the
/// identity file ([`PositionRowsCounts::stamp_disagrees`]): such a walk's
/// rows serve this run and leave no record, so they cost reuse, never a wrong
/// row (carrick#3245).
pub fn record_walked_at_unless(rows: &Path, commit: Option<&str>, stamp_disagrees: bool) {
    record_walked_at(rows, commit.filter(|_| !stamp_disagrees));
}

fn record_walked_by(rows: &Path, commit: Option<&str>, stamp: &str) {
    let record = walked_at_path(rows);
    let _ = std::fs::remove_file(&record);
    if let Some(commit) = commit
        && let Err(error) = std::fs::write(&record, format!("{stamp}\n{commit}\n"))
    {
        debug!(
            "The walk record {} was not written: {error}",
            record.display()
        );
    }
}

/// Why kept rows are not used, and the service is walked.
#[derive(Debug, PartialEq, Eq)]
pub enum Miss {
    /// No rows file, or no record of what it was walked from.
    NotKept,
    /// Walked by another build of the scanner.
    OtherBuild,
    /// Walked from the inputs of another commit than the one this run carries.
    OtherCommit,
    /// The rows file could not be read.
    Unreadable(String),
    /// The rows name other files than the service has now.
    FilesDiffer,
    /// A file's bytes hash otherwise than its rows, or cannot be read.
    FileChanged(String),
}

/// Whether the rows file at `rows` is exactly what a walk of `files` (the
/// service's source files, under `scan_root`) would write now, given that
/// the service is carried at `commit`: it was walked by this build from the
/// inputs of that commit, names the same files, and every file's bytes hash
/// as its rows say (BOM included, as [`PositionIndex::bind`] hashes them).
/// Any other answer walks, as before (carrick#3027).
pub fn kept_rows(
    rows: &Path,
    commit: &str,
    scan_root: &Path,
    files: &[PathBuf],
) -> Result<(), Miss> {
    check_record(rows, commit)?;
    let kept = read_rows_file(rows).map_err(Miss::Unreadable)?;
    kept_rows_match(&kept, scan_root, files)
}

/// Whether the record beside `rows` says this build walked them from the
/// inputs of `commit`.
fn check_record(rows: &Path, commit: &str) -> Result<(), Miss> {
    check_record_by(rows, commit, &walk_stamp())
}

/// [`check_record`] against `stamp`, which equals the record's first line or
/// the rows are another walk's: no range, no translation of an old stamp.
fn check_record_by(rows: &Path, commit: &str, stamp: &str) -> Result<(), Miss> {
    let record = std::fs::read_to_string(walked_at_path(rows)).map_err(|_| Miss::NotKept)?;
    let mut lines = record.lines();
    if lines.next() != Some(stamp) {
        return Err(Miss::OtherBuild);
    }
    if lines.next() != Some(commit) {
        return Err(Miss::OtherCommit);
    }
    Ok(())
}

/// A rows file's lines, each file's line kept as written.
struct RawRows {
    header: Header,
    files: Vec<(FileRows, String)>,
}

fn read_raw_rows(path: &Path) -> Result<RawRows, String> {
    use std::io::Read;
    let file = std::fs::File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut text = String::new();
    flate2::read::GzDecoder::new(file)
        .read_to_string(&mut text)
        .map_err(|e| format!("{}: {e}", path.display()))?;
    let mut lines = text.lines();
    let header: Header = serde_json::from_str(lines.next().ok_or("an empty rows file")?)
        .map_err(|e| format!("header: {e}"))?;
    if header.v != FORMAT_VERSION {
        return Err(format!(
            "format version {} is not {FORMAT_VERSION}",
            header.v
        ));
    }
    let mut files = Vec::with_capacity(header.files);
    for line in lines.filter(|line| !line.is_empty()) {
        let rows: FileRows = serde_json::from_str(line).map_err(|e| format!("a file line: {e}"))?;
        files.push((rows, line.to_string()));
    }
    if files.len() != header.files {
        return Err(format!(
            "the header says {} file(s) and {} follow",
            header.files,
            files.len()
        ));
    }
    Ok(RawRows { header, files })
}

/// `file` under `scan_root` as the rows name it: `/`-separated.
fn rows_name(scan_root: &Path, file: &Path) -> Option<String> {
    let relative = file.strip_prefix(scan_root).ok()?;
    Some(
        relative
            .components()
            .map(|part| part.as_os_str().to_string_lossy())
            .collect::<Vec<_>>()
            .join("/"),
    )
}

/// The files of `files` (the service's source files now, under `scan_root`)
/// a walk must read when main's stored rows at `rows`, walked by this build
/// from the inputs of `commit`, stand in for the rest: every file in
/// `closure`, every file the stored rows do not hold, and every file whose
/// bytes hash otherwise than its stored rows say. A stored file that is no
/// file of the service now (a deletion) is a miss: the whole service is
/// walked. A file proven unchanged by its hash and outside `closure` keeps
/// its stored rows (walk P4).
pub fn files_to_rewalk(
    rows: &Path,
    commit: &str,
    scan_root: &Path,
    files: &[PathBuf],
    closure: &BTreeSet<PathBuf>,
) -> Result<Vec<PathBuf>, Miss> {
    check_record(rows, commit)?;
    let stored = read_raw_rows(rows).map_err(Miss::Unreadable)?;
    let held: HashMap<&str, &FileRows> = stored
        .files
        .iter()
        .map(|(file, _)| (file.f.as_str(), file))
        .collect();
    let now: BTreeSet<String> = files
        .iter()
        .filter_map(|file| rows_name(scan_root, file))
        .collect();
    if now.len() != files.len() {
        return Err(Miss::FilesDiffer);
    }
    if held.len() != stored.files.len() || held.keys().any(|name| !now.contains(*name)) {
        return Err(Miss::FilesDiffer);
    }
    Ok(files
        .iter()
        .filter(|file| {
            let Some(name) = rows_name(scan_root, file) else {
                return true;
            };
            let Some(kept) = held.get(name.as_str()) else {
                return true;
            };
            closure.contains(*file)
                || kept.skip == Some(Skip::Unreadable)
                || kept.h.is_none()
                || kept.h != std::fs::read(file).map(|bytes| content_hash(&bytes)).ok()
        })
        .cloned()
        .collect())
}

/// Write `out` as a walk of every file of `files` would: for each file in
/// order, the line of `fresh` (a walk of `rewalked` alone; `None` when none
/// was walked) when it was rewalked, main's stored line from `stored` otherwise, each line as it was
/// written. The two files must be of one compiler version and service, else
/// an error and nothing is written (walk P4).
pub fn splice_rows(
    stored: &Path,
    fresh: Option<&Path>,
    scan_root: &Path,
    files: &[PathBuf],
    rewalked: &[PathBuf],
    out: &Path,
) -> Result<(), String> {
    use std::io::Write;
    let stored = read_raw_rows(stored)?;
    let fresh = match fresh {
        Some(fresh) => read_raw_rows(fresh)?,
        None => RawRows {
            header: stored.header.clone(),
            files: Vec::new(),
        },
    };
    if stored.header.typescript != fresh.header.typescript
        || stored.header.service != fresh.header.service
    {
        return Err("the stored rows were read by another compiler or service".to_string());
    }
    let line_of = |rows: &RawRows| -> HashMap<String, String> {
        rows.files
            .iter()
            .map(|(file, line)| (file.f.clone(), line.clone()))
            .collect()
    };
    let (stored_lines, fresh_lines) = (line_of(&stored), line_of(&fresh));
    let rewalked: BTreeSet<&PathBuf> = rewalked.iter().collect();
    let header = Header {
        files: files.len(),
        ..fresh.header.clone()
    };
    let mut text = serde_json::to_string(&header).map_err(|e| e.to_string())?;
    text.push('\n');
    for file in files {
        let name = rows_name(scan_root, file).ok_or("a file outside the scan root")?;
        let lines = if rewalked.contains(file) {
            &fresh_lines
        } else {
            &stored_lines
        };
        let line = lines
            .get(&name)
            .ok_or_else(|| format!("no rows for {name}"))?;
        text.push_str(line);
        text.push('\n');
    }
    let partial = partial_path(out);
    let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
    gz.write_all(text.as_bytes()).map_err(|e| e.to_string())?;
    let bytes = gz.finish().map_err(|e| e.to_string())?;
    std::fs::write(&partial, bytes)
        .and_then(|()| std::fs::rename(&partial, out))
        .map_err(|e| {
            let _ = std::fs::remove_file(&partial);
            e.to_string()
        })
}

/// [`kept_rows`]' check of the rows against the files on disk.
pub fn kept_rows_match(rows: &RowsFile, scan_root: &Path, files: &[PathBuf]) -> Result<(), Miss> {
    let named: BTreeSet<&str> = rows.files.iter().map(|file| file.f.as_str()).collect();
    let wanted: BTreeSet<String> = files
        .iter()
        .filter_map(|file| {
            let relative = file.strip_prefix(scan_root).ok()?;
            Some(
                relative
                    .components()
                    .map(|part| part.as_os_str().to_string_lossy())
                    .collect::<Vec<_>>()
                    .join("/"),
            )
        })
        .collect();
    if wanted.len() != files.len()
        || named.len() != rows.files.len()
        || named != wanted.iter().map(String::as_str).collect()
    {
        return Err(Miss::FilesDiffer);
    }
    for file in &rows.files {
        let current = std::fs::read(scan_root.join(&file.f))
            .map(|bytes| content_hash(&bytes))
            .ok();
        if file.skip == Some(Skip::Unreadable) || file.h.is_none() || file.h != current {
            return Err(Miss::FileChanged(file.f.clone()));
        }
    }
    Ok(())
}

/// A service's rows, read once before discovery for the request summaries
/// to look up by span (carrick#2413).
///
/// Every file is bound to the bytes discovery read ([`Self::bind`]) before a
/// lookup in it can succeed: a file whose bytes hash otherwise than its rows'
/// `h` holds stale rows. A lookup that finds no usable row says why, with a
/// [`HoleReason`]; it never guesses.
#[derive(Debug, Default)]
pub struct PositionIndex {
    /// The scanned repo's canonical root: every row path is relative to it.
    scan_root: PathBuf,
    /// By repo-relative path with `/` separators, as [`FileRows::f`].
    files: HashMap<String, IndexedFile>,
    /// The compiler version the rows were read with ([`Header::typescript`]);
    /// `None` for an index with no rows.
    typescript: Option<String>,
    /// The globals the code uses that the compiler's default library
    /// declares, by the library file (`lib.dom.d.ts`): the symbol of each
    /// identifier row whose declaration is a `lib:` file.
    library_globals: BTreeMap<String, BTreeSet<String>>,
    /// Why a walk that was asked wrote no rows: a file the index does not
    /// hold is then this hole, [`HoleReason::WalkLost`] (carrick#4256) or
    /// [`HoleReason::CompilerStopped`]. `None` reads [`HoleReason::RowsMissing`].
    lost: Option<HoleReason>,
    /// How many lookups converted a span, for the tests that a reader asks
    /// once per position.
    #[cfg(test)]
    lookups: std::sync::atomic::AtomicUsize,
}

#[derive(Debug)]
struct IndexedFile {
    hash: Option<String>,
    skip: Option<Skip>,
    rows: HashMap<(u32, u32, Kind), Row>,
    /// The [`Kind::Decl`] rows by span, in the order written.
    decls: HashMap<(u32, u32), Vec<Row>>,
    /// The [`Kind::ReceiverType`] rows by span, in the order written.
    receivers: HashMap<(u32, u32), Vec<Row>>,
    bound: Bound,
}

/// What discovery's read of a file said about its rows.
#[derive(Debug)]
enum Bound {
    /// Discovery has not read the file.
    Unread,
    /// The bytes discovery read hash to `h`. The text's offset table is kept
    /// only when its SWC byte offsets and the rows' UTF-16 offsets differ:
    /// anything but plain ASCII.
    Fresh(Option<Utf16Offsets>),
    /// The bytes discovery read hash otherwise.
    Stale,
}

impl PositionIndex {
    /// An index with no rows, for a service whose walk wrote none: every
    /// lookup is [`HoleReason::RowsMissing`].
    pub fn missing(scan_root: &Path) -> Self {
        Self {
            scan_root: scan_root.to_path_buf(),
            ..Self::default()
        }
    }

    /// An index with no rows, for a service whose walk was asked and wrote
    /// none: every lookup is [`HoleReason::WalkLost`] (carrick#4256).
    pub fn walk_lost(scan_root: &Path) -> Self {
        Self::lost(scan_root, HoleReason::WalkLost)
    }

    /// An index with no rows, for a service whose walk the compiler stopped
    /// twice on: every lookup is [`HoleReason::CompilerStopped`].
    pub fn compiler_stopped(scan_root: &Path) -> Self {
        Self::lost(scan_root, HoleReason::CompilerStopped)
    }

    fn lost(scan_root: &Path, why: HoleReason) -> Self {
        Self {
            lost: Some(why),
            ..Self::missing(scan_root)
        }
    }

    /// The index over a rows file read for the repo rooted at `scan_root`.
    pub fn of(scan_root: &Path, rows: RowsFile) -> Self {
        let mut library_globals: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
        let files = rows
            .files
            .into_iter()
            .map(|file| {
                let mut rows = HashMap::new();
                let mut decls: HashMap<(u32, u32), Vec<Row>> = HashMap::new();
                let mut receivers: HashMap<(u32, u32), Vec<Row>> = HashMap::new();
                for row in file.r {
                    if row.kind() == Kind::Ident
                        && let (Some(symbol), Some(library)) = (
                            row.symbol(),
                            row.decl_file().and_then(|file| file.strip_prefix("lib:")),
                        )
                    {
                        library_globals
                            .entry(library.to_string())
                            .or_default()
                            .insert(symbol.to_string());
                    }
                    match row.kind() {
                        Kind::Decl => decls.entry((row.start(), row.end())).or_default().push(row),
                        Kind::ReceiverType => receivers
                            .entry((row.start(), row.end()))
                            .or_default()
                            .push(row),
                        kind => {
                            rows.insert((row.start(), row.end(), kind), row);
                        }
                    }
                }
                (
                    file.f,
                    IndexedFile {
                        hash: file.h,
                        skip: file.skip,
                        rows,
                        decls,
                        receivers,
                        bound: Bound::Unread,
                    },
                )
            })
            .collect();
        Self {
            files,
            typescript: Some(rows.header.typescript),
            library_globals,
            ..Self::missing(scan_root)
        }
    }

    /// The compiler version the rows were read with, and the globals the
    /// code uses from each default-library file the program loads
    /// (`lib.dom.d.ts` and its names): what the library store is asked
    /// about the language's own library (carrick#2504). `None` for an index
    /// with no rows.
    pub fn default_library_globals(&self) -> Option<(&str, &BTreeMap<String, BTreeSet<String>>)> {
        Some((self.typescript.as_deref()?, &self.library_globals))
    }

    /// How many lookups converted a span so far.
    #[cfg(test)]
    pub(crate) fn lookups(&self) -> usize {
        self.lookups.load(std::sync::atomic::Ordering::Relaxed)
    }

    /// Every `call` row of every file, in no fixed order: the members the
    /// code calls, for the receiver trace's declaration ask (carrick#2474).
    pub fn call_rows(&self) -> impl Iterator<Item = &Row> {
        self.files
            .values()
            .flat_map(|file| file.rows.values())
            .filter(|row| row.kind() == Kind::Call)
    }

    /// Every `member` row of every file, in no fixed order: the members the
    /// code reads, called or held as a value (carrick#3504 S4a).
    pub fn member_rows(&self) -> impl Iterator<Item = &Row> {
        self.files
            .values()
            .flat_map(|file| file.rows.values())
            .filter(|row| row.kind() == Kind::Member)
    }

    /// Whether any call the rows hold may go through an import that did not
    /// resolve: a `call` row of the error type that names a symbol declared
    /// in the call's own file. That is the row an unresolved import's call
    /// reads as (`RequestSummaryInputs::row_names`), whose callee the scan
    /// then reads from the call graph instead (carrick#2557), into any
    /// service.
    ///
    /// The file's IR is not read here (the walk's rows are asked before
    /// discovery), so the symbol's own `ident` rows tell the two apart: an
    /// import that did not resolve has the error type wherever its name is
    /// read, while a definition of the file keeps its own type and only the
    /// call's result is the error type (a JavaScript untyped-key access the
    /// native compiler types so, L10-E5). A definition is told from a local
    /// that shadows an import by the `published` flag: a module's export or a
    /// global is no local, and an import of the same name cannot sit beside
    /// it in the file, so the call graph (which names by name and ignores
    /// shadowing) never reads it as that import. A call whose symbol has no
    /// `ident` row in the file, or one of the error type, where the checker
    /// threw or that is no published declaration, still answers yes.
    pub fn may_call_through_an_unresolved_import(&self) -> bool {
        self.files.iter().any(|(file, indexed)| {
            let mut calls = indexed
                .rows
                .values()
                .filter(|row| {
                    row.kind() == Kind::Call
                        && row.flags() & FLAG_ERROR_TYPE != 0
                        && row.symbol().is_some()
                        && row.decl_file() == Some(file.as_str())
                })
                .peekable();
            if calls.peek().is_none() {
                return false;
            }
            // Per symbol of the file (name, declaring line): whether every
            // `ident` row naming it resolved and names a published
            // declaration.
            let mut typed: HashMap<(&str, Option<u32>), bool> = HashMap::new();
            for row in indexed.rows.values() {
                let Some(symbol) = row.symbol() else {
                    continue;
                };
                if row.kind() != Kind::Ident || row.decl_file() != Some(file.as_str()) {
                    continue;
                }
                let resolved = row.flags() & (FLAG_ERROR_TYPE | FLAG_CHECKER_THREW) == 0
                    && row.flags() & FLAG_PUBLISHED != 0;
                *typed.entry((symbol, row.decl_line())).or_insert(true) &= resolved;
            }
            calls.any(|row| {
                let symbol = row.symbol().unwrap_or_default();
                !typed
                    .get(&(symbol, row.decl_line()))
                    .copied()
                    .unwrap_or(false)
            })
        })
    }

    /// How many files the rows name.
    pub fn file_count(&self) -> usize {
        self.files.len()
    }

    /// How many of the files the rows name are in each state: `fresh`,
    /// `stale`, `unread` (discovery did not read it), `not_in_program` and
    /// `unreadable` (the walk's skips). For the run log and the census.
    pub fn file_states(&self) -> std::collections::BTreeMap<&'static str, usize> {
        let mut states = std::collections::BTreeMap::new();
        for file in self.files.values() {
            let state = match (&file.skip, &file.bound) {
                (Some(Skip::NotInProgram), _) => "not_in_program",
                (Some(Skip::Unreadable), _) => "unreadable",
                (None, Bound::Fresh(_)) => "fresh",
                (None, Bound::Stale) => "stale",
                (None, Bound::Unread) => "unread",
            };
            *states.entry(state).or_default() += 1;
        }
        states
    }

    /// `file` (a path under the scan root) as the rows name it.
    fn relative(&self, file: &Path) -> Option<String> {
        let relative = file.strip_prefix(&self.scan_root).ok()?;
        let parts: Vec<_> = relative
            .components()
            .map(|part| part.as_os_str().to_string_lossy())
            .collect();
        Some(parts.join("/"))
    }

    /// Record the text discovery parsed `file` from, as read from disk (BOM
    /// included): the rows' `h` is checked against it, and lookups in the
    /// file convert spans over it.
    pub fn bind(&mut self, file: &Path, text: &str) {
        let Some(relative) = self.relative(file) else {
            return;
        };
        let Some(indexed) = self.files.get_mut(&relative) else {
            return;
        };
        indexed.bound = if indexed.hash.as_deref() == Some(content_hash(text.as_bytes()).as_str()) {
            Bound::Fresh((!text.is_ascii()).then(|| Utf16Offsets::new(text)))
        } else {
            Bound::Stale
        };
    }

    /// Whether the walk wrote rows for `file` at all, usable or not: false
    /// for a walk that produced none and for a file outside it.
    pub fn holds_rows_for(&self, file: &Path) -> bool {
        self.relative(file)
            .is_some_and(|relative| self.files.contains_key(&relative))
    }

    /// Why `file` holds no usable rows, or its rows.
    fn file(&self, file: &Path) -> Result<(&IndexedFile, Option<&Utf16Offsets>), HoleReason> {
        let indexed = self
            .relative(file)
            .and_then(|relative| self.files.get(&relative))
            .ok_or(self.lost.unwrap_or(HoleReason::RowsMissing))?;
        if indexed.skip.is_some() {
            return Err(HoleReason::NotInProgram);
        }
        match &indexed.bound {
            Bound::Fresh(text) => Ok((indexed, text.as_ref())),
            Bound::Stale => Err(HoleReason::RowsStale),
            Bound::Unread => Err(HoleReason::RowsMissing),
        }
    }

    /// The row of `kind` at the SWC span `lo..hi` of `file`, counted from
    /// [`crate::swc_scanner::SWC_SPAN_BASE`] as in a file parsed on its own
    /// (what [`crate::request_summary::FileIr`] spans convert to).
    pub fn lookup(&self, file: &Path, lo: u32, hi: u32, kind: Kind) -> Result<&Row, HoleReason> {
        let (indexed, text) = self.file(file)?;
        #[cfg(test)]
        self.lookups
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let (start, end) = rows_span(text, lo, hi);
        let row = indexed
            .rows
            .get(&(start, end, kind))
            .ok_or(HoleReason::RowsMissing)?;
        if row.flags() & FLAG_CHECKER_THREW != 0 {
            return Err(HoleReason::CheckerThrew);
        }
        Ok(row)
    }

    /// The [`Kind::Decl`] rows at [`Self::lookup`]'s position, in the order
    /// written (by declaring file, then position). None unless the member is
    /// read on a union whose constituents declare it at more than one place;
    /// one with [`FLAG_TOO_MANY`] or [`FLAG_CHECKER_THREW`] where it names
    /// none.
    pub fn union_declarations(&self, file: &Path, lo: u32, hi: u32) -> Result<&[Row], HoleReason> {
        let (indexed, text) = self.file(file)?;
        let (start, end) = rows_span(text, lo, hi);
        Ok(indexed
            .decls
            .get(&(start, end))
            .map(Vec::as_slice)
            .unwrap_or_default())
    }

    /// The [`Kind::ReceiverType`] rows at the receiver span `lo..hi`, in the
    /// order written (by declaring file, then position). None unless the
    /// member read on that receiver is declared in another package than the
    /// class the receiver holds; one with [`FLAG_TOO_MANY`] where it names
    /// none.
    pub fn receiver_declarations(
        &self,
        file: &Path,
        lo: u32,
        hi: u32,
    ) -> Result<&[Row], HoleReason> {
        let (indexed, text) = self.file(file)?;
        let (start, end) = rows_span(text, lo, hi);
        Ok(indexed
            .receivers
            .get(&(start, end))
            .map(Vec::as_slice)
            .unwrap_or_default())
    }

    /// The row at [`Self::lookup`]'s position whose symbol names a
    /// declaration: one with no symbol, or with the error type, is a hole
    /// that says whether the name was an import (`import_local`); a member
    /// or call row typed `any` with no symbol is an untyped receiver.
    ///
    /// A row whose symbol is declared in another file than `file` names that
    /// declaration whatever its type (carrick#2413 slice B): the error type
    /// then says only that the value's type did not resolve, as when a
    /// workspace package's own imports do not. One whose declaration is in
    /// `file` with the error type is the import itself, which reached
    /// nothing. That holds because the spans are the import's own uses, never
    /// a local that shares its name (carrick#4590).
    pub fn declaration(
        &self,
        file: &Path,
        lo: u32,
        hi: u32,
        kind: Kind,
        import_local: bool,
    ) -> Result<&Row, HoleReason> {
        let row = self.lookup(file, lo, hi, kind)?;
        let unresolved = if import_local {
            HoleReason::UnresolvedImport
        } else {
            HoleReason::UnresolvedName
        };
        if row.flags() & FLAG_ERROR_TYPE != 0 && !self.declared_elsewhere(file, row) {
            return Err(unresolved);
        }
        if row.symbol().is_none() {
            if matches!(kind, Kind::Member | Kind::Call) && row.flags() & FLAG_ANY != 0 {
                return Err(HoleReason::UntypedReceiver);
            }
            return Err(unresolved);
        }
        Ok(row)
    }

    /// Whether `row`, looked up in `file`, names a symbol declared in another
    /// file.
    fn declared_elsewhere(&self, file: &Path, row: &Row) -> bool {
        row.symbol().is_some()
            && row
                .decl_file()
                .is_some_and(|declared| self.relative(file).as_deref() != Some(declared))
    }

    /// The file a row's repo-relative `decl_file` names, under the scan root,
    /// as discovery walks it.
    pub fn path_of(&self, decl_file: &str) -> PathBuf {
        decl_file
            .split('/')
            .fold(self.scan_root.clone(), |path, part| path.join(part))
    }

    /// Why `file` holds no usable rows, if it holds none: absent from the
    /// rows, not read by discovery, stale, or skipped by the walk.
    pub fn file_hole(&self, file: &Path) -> Option<HoleReason> {
        self.file(file).err()
    }
}

/// An SWC span of a file as the rows key it: converted by the bound text's
/// offset table when it is not plain ASCII, else less the SWC span base.
fn rows_span(text: Option<&Utf16Offsets>, lo: u32, hi: u32) -> (u32, u32) {
    match text {
        Some(text) => (text.position(lo), text.position(hi)),
        None => (
            lo.saturating_sub(crate::swc_scanner::SWC_SPAN_BASE),
            hi.saturating_sub(crate::swc_scanner::SWC_SPAN_BASE),
        ),
    }
}

/// Read the rows `destination` holds into an index for the repo rooted at
/// `scan_root`, or the error that says why the file cannot be read. The
/// caller decides what an unreadable file means: a walk that wrote one is
/// lost (carrick#4344). The file is read once: a temporary one is removed
/// when `destination` is dropped.
pub fn load_index(
    destination: &Destination,
    scan_root: &Path,
    service: &str,
) -> Result<PositionIndex, String> {
    let rows = read_rows_file(destination.path())?;
    let index = PositionIndex::of(scan_root, rows);
    debug!(
        "Position rows for service {service} read: {} file(s)",
        index.file_count()
    );
    Ok(index)
}

/// Where a subset walk of the rows file `out` writes its own rows, before
/// they are spliced into `out` ([`splice_rows`]).
pub fn subset_path(out: &Path) -> PathBuf {
    let mut name = out.as_os_str().to_owned();
    name.push(".subset");
    PathBuf::from(name)
}

/// The temporary name the sidecar writes a rows file under before it renames
/// it into place.
pub fn partial_path(out: &Path) -> PathBuf {
    let mut name = out.as_os_str().to_owned();
    name.push(".partial");
    PathBuf::from(name)
}

/// One service's walk: where it ran and what it cost.
#[derive(Debug, Clone)]
pub struct ServiceWalk<'a> {
    /// The service's root and tsconfig, as its analysis sidecar was scoped.
    pub service_root: &'a Path,
    pub tsconfig: Option<&'a str>,
    /// The scanned repo's root: every path in the rows is relative to it.
    pub scan_root: &'a Path,
    /// The service's source files, as discovery walks them.
    pub files: &'a [PathBuf],
    /// With a subset in `files`, every file of the service: the program is
    /// built from these, so a global an unsent file declares is still read.
    /// `None` builds the program from `files`, as a whole walk does.
    pub program_files: Option<&'a [PathBuf]>,
    pub out: &'a Path,
    pub service: &'a str,
}

/// Why a service's walk wrote no rows: the words are for the run log, and
/// `compiler_stopped` says the compiler stopped twice on the walk, which its
/// sites then read as ([`HoleReason::CompilerStopped`]).
#[derive(Debug)]
pub struct WalkFailed {
    pub detail: String,
    pub compiler_stopped: bool,
}

impl std::fmt::Display for WalkFailed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.detail)
    }
}

/// Walk one service in a fresh record-only sidecar from `recipe` and write
/// its rows to `walk.out`. The process is started here and gone when this
/// returns, so it never overlaps the service's analysis sidecar.
///
/// Any rows file from an earlier run is removed first, so a walk that fails
/// leaves none: lost rows are lost, never stale. (A pass that carries a
/// service may instead use rows an earlier pass kept, when
/// [`kept_rows`] vouches for them: carrick#3027.) Every failure is the
/// caller's to log; nothing is recorded for the run.
pub fn record_service_rows(
    recipe: &SidecarRecipe,
    walk: &ServiceWalk<'_>,
) -> Result<(PositionRowsCounts, Option<u64>), WalkFailed> {
    let partial = partial_path(walk.out);
    let record = walked_at_path(walk.out);
    for stale in [walk.out, partial.as_path(), record.as_path()] {
        match std::fs::remove_file(stale) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => {
                return Err(WalkFailed {
                    detail: format!("{} could not be removed: {e}", stale.display()),
                    compiler_stopped: false,
                });
            }
        }
    }
    let started = Instant::now();
    let answer = recipe
        .spawn_position_rows(walk.service_root, walk.tsconfig)
        .and_then(|sidecar| {
            let counts = sidecar.position_rows(
                walk.files,
                walk.program_files,
                walk.scan_root,
                walk.out,
                walk.service,
            );
            let peak = sidecar.peak_resident_bytes();
            drop(sidecar);
            counts.map(|counts| (counts, peak))
        });
    match answer {
        Ok((mut counts, peak)) => {
            if walked_with_disagrees(walk_compiler(), counts.walked_with.as_ref()) {
                warn!(
                    "Position rows for service {}: the walk ran on {:?}, not the compiler this \
                     package names ({:?}); no record of this walk is kept",
                    walk.service,
                    counts.walked_with,
                    walk_compiler(),
                );
                counts.stamp_disagrees = true;
            }
            debug!(
                "Position rows for service {}: {} row(s) over {} file(s), {} byte(s) \
                 ({} resolved, {} any, {} error type, {} jsx); load {} ms, walk {} ms, \
                 wall {:.1}s, peak {}",
                walk.service,
                counts.rows,
                counts.files,
                counts.bytes,
                counts.resolved,
                counts.any,
                counts.error_type,
                counts.jsx,
                counts.load_ms,
                counts.walk_ms,
                started.elapsed().as_secs_f64(),
                peak.map(|bytes| format!("{} MB", bytes / (1024 * 1024)))
                    .unwrap_or_else(|| "unknown".to_string()),
            );
            Ok((counts, peak.map(|bytes| bytes / (1024 * 1024))))
        }
        Err(error) => {
            // The sidecar renames into place only once the file is whole; a
            // walk that died may have left its temporary file.
            let _ = std::fs::remove_file(&partial);
            let _ = std::fs::remove_file(walk.out);
            Err(WalkFailed {
                detail: error.to_string(),
                compiler_stopped: matches!(
                    error,
                    crate::services::type_sidecar::SidecarError::CompilerStopped(_)
                ),
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lands_at(destination: Destination) -> (Option<PathBuf>, bool) {
        (
            destination.lands_at().map(Path::to_path_buf),
            destination.is_temporary(),
        )
    }

    /// carrick#4183: with a store the rows are walked under the run's temp
    /// directory and land beside the blobs under the blob stem.
    #[test]
    fn the_rows_file_lands_beside_the_blobs_under_the_blob_stem() {
        let temp = Path::new("/tmp");
        assert_eq!(
            lands_at(destination_from(
                Some(Path::new("/store")),
                temp,
                "repo",
                Some("apps/api")
            )),
            (
                Some(PathBuf::from("/store/positions/repo__apps_api.jsonl.gz")),
                true
            )
        );
        assert_eq!(
            lands_at(destination_from(
                Some(Path::new("/store")),
                temp,
                "repo",
                None
            )),
            (Some(PathBuf::from("/store/positions/repo.jsonl.gz")), true)
        );
    }

    /// carrick#4183: landed rows carry their walk record; a walk with no
    /// rows clears what the store held.
    #[test]
    fn landing_copies_rows_and_record_and_no_rows_clears_them() {
        let dir = tempfile::tempdir().unwrap();
        let rows = dir.path().join("walked.jsonl.gz");
        std::fs::write(&rows, b"rows").unwrap();
        std::fs::write(walked_at_path(&rows), b"stamp\nabc\n").unwrap();
        let to = dir.path().join("store/positions/repo.jsonl.gz");
        assert!(land(Some(&rows), &to));
        assert_eq!(std::fs::read(&to).unwrap(), b"rows");
        assert_eq!(std::fs::read(walked_at_path(&to)).unwrap(), b"stamp\nabc\n");
        assert!(!partial_path(&to).exists());
        assert!(!land(None, &to));
        assert!(!to.exists() && !walked_at_path(&to).exists());
    }

    /// carrick#2413: with no store the scan still walks, into a directory
    /// of this run's own under the temp dir, which goes when the service
    /// ends.
    #[test]
    fn without_a_store_the_rows_go_to_a_run_directory_that_is_removed() {
        let temp = tempfile::tempdir().unwrap();
        for store in [None, Some(Path::new(""))] {
            let destination = destination_from(store, temp.path(), "repo", Some("apps/api"));
            assert!(destination.is_temporary());
            let dir = destination.path().parent().unwrap().to_path_buf();
            assert_eq!(dir.parent(), Some(temp.path()));
            assert_eq!(
                destination.path().file_name().unwrap(),
                "repo__apps_api.jsonl.gz"
            );
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(destination.path(), b"rows").unwrap();
            drop(destination);
            assert!(!dir.exists(), "the run directory outlived the service");
        }
    }

    fn row(kind: Kind, start: u32, end: u32, symbol: Option<&str>, flags: u16) -> Row {
        Row(
            kind,
            start,
            end,
            symbol.map(str::to_string),
            symbol.map(|_| "src/a.ts".to_string()),
            symbol.map(|_| 1),
            None,
            Some("string".to_string()),
            flags,
        )
    }

    fn file_rows(f: &str, text: Option<&str>, skip: Option<Skip>, r: Vec<Row>) -> FileRows {
        FileRows {
            f: f.to_string(),
            h: text.map(|text| content_hash(text.as_bytes())),
            skip,
            r,
        }
    }

    /// carrick#3085: an error-typed call row declared in its own file is a
    /// call that may go through an unresolved import; one declared in
    /// another file, or one that resolved, is not.
    #[test]
    fn an_error_typed_call_declared_in_its_own_file_may_be_an_unresolved_import() {
        let rows_of = |file: &str, row: Row| {
            PositionIndex::of(
                Path::new("/repo"),
                RowsFile {
                    header: Header {
                        v: FORMAT_VERSION,
                        typescript: "6.0.2".to_string(),
                        service: "api".to_string(),
                        files: 1,
                    },
                    files: vec![file_rows(file, Some("f();\n"), None, vec![row])],
                },
            )
        };
        let call = |flags: u16| row(Kind::Call, 0, 3, Some("f"), flags);
        assert!(rows_of("src/a.ts", call(FLAG_ERROR_TYPE)).may_call_through_an_unresolved_import());
        assert!(!rows_of("src/a.ts", call(0)).may_call_through_an_unresolved_import());
        assert!(
            !rows_of("src/b.ts", call(FLAG_ERROR_TYPE)).may_call_through_an_unresolved_import()
        );
        assert!(
            !rows_of(
                "src/a.ts",
                row(Kind::Ident, 0, 1, Some("f"), FLAG_ERROR_TYPE)
            )
            .may_call_through_an_unresolved_import()
        );
        assert!(
            !PositionIndex::missing(Path::new("/repo")).may_call_through_an_unresolved_import()
        );
    }

    /// L10-E5: an error-typed call to a definition of its own file, whose
    /// name keeps its own type, is no import; one whose name has the error
    /// type is, and so is one whose name has no `ident` row or one where the
    /// checker threw.
    #[test]
    fn an_error_typed_call_to_a_typed_definition_of_its_own_file_is_no_unresolved_import() {
        let rows_of = |rows: Vec<Row>| {
            PositionIndex::of(
                Path::new("/repo"),
                RowsFile {
                    header: Header {
                        v: FORMAT_VERSION,
                        typescript: "7.1.2".to_string(),
                        service: "api".to_string(),
                        files: 1,
                    },
                    files: vec![file_rows("src/a.ts", Some("f(); f();\n"), None, rows)],
                },
            )
        };
        let call = row(Kind::Call, 0, 3, Some("f"), FLAG_ERROR_TYPE);
        let name = |flags: u16| row(Kind::Ident, 0, 1, Some("f"), flags | FLAG_PUBLISHED);
        let other_name = |flags: u16| row(Kind::Ident, 5, 6, Some("f"), flags | FLAG_PUBLISHED);
        assert!(!rows_of(vec![call.clone(), name(0)]).may_call_through_an_unresolved_import());
        assert!(
            !rows_of(vec![call.clone(), name(FLAG_ANY), other_name(0)])
                .may_call_through_an_unresolved_import()
        );
        assert!(
            rows_of(vec![call.clone(), name(FLAG_ERROR_TYPE)])
                .may_call_through_an_unresolved_import()
        );
        assert!(
            rows_of(vec![call.clone(), name(0), other_name(FLAG_ERROR_TYPE)])
                .may_call_through_an_unresolved_import()
        );
        assert!(rows_of(vec![call.clone()]).may_call_through_an_unresolved_import());
        // A typed name that is no published declaration may be a local that
        // shadows an import of another service's function.
        let local = row(Kind::Ident, 0, 1, Some("f"), 0);
        assert!(rows_of(vec![call.clone(), local]).may_call_through_an_unresolved_import());
        let threw = row(Kind::Ident, 0, 1, None, FLAG_CHECKER_THREW);
        assert!(rows_of(vec![call.clone(), threw]).may_call_through_an_unresolved_import());
        // A name of another declaration of the same name says nothing.
        let mut elsewhere = name(0);
        elsewhere.5 = Some(9);
        assert!(rows_of(vec![call, elsewhere]).may_call_through_an_unresolved_import());
    }

    /// Every case of carrick#2413 §3 reads its reason, and a usable row
    /// reads as itself.
    #[test]
    fn every_missing_stale_or_skipped_row_is_a_hole_with_its_reason() {
        let root = Path::new("/repo");
        let text = "const a = b;\n";
        let rows = RowsFile {
            header: Header {
                v: FORMAT_VERSION,
                typescript: "6.0.2".to_string(),
                service: "api".to_string(),
                files: 4,
            },
            files: vec![
                file_rows(
                    "src/a.ts",
                    Some(text),
                    None,
                    vec![
                        row(Kind::Ident, 10, 11, Some("b"), 0),
                        row(Kind::Ident, 6, 7, None, FLAG_ERROR_TYPE),
                        row(Kind::Ident, 0, 1, None, FLAG_CHECKER_THREW),
                        row(Kind::Member, 0, 3, None, FLAG_ANY),
                        row(Kind::Call, 0, 4, Some("f"), FLAG_ERROR_TYPE),
                    ],
                ),
                file_rows("src/stale.ts", Some("old text"), None, vec![]),
                file_rows(
                    "src/legacy.mjs",
                    Some(text),
                    Some(Skip::NotInProgram),
                    vec![],
                ),
                file_rows("src/unread.ts", Some(text), None, vec![]),
            ],
        };
        let mut index = PositionIndex::of(root, rows);
        let a = root.join("src/a.ts");
        index.bind(&a, text);
        index.bind(&root.join("src/stale.ts"), "new text");
        index.bind(&root.join("src/legacy.mjs"), text);
        let base = crate::swc_scanner::SWC_SPAN_BASE;
        let at = |lo: u32, hi: u32| (lo + base, hi + base);

        let (lo, hi) = at(10, 11);
        assert_eq!(
            index
                .declaration(&a, lo, hi, Kind::Ident, false)
                .map(Row::symbol),
            Ok(Some("b"))
        );
        // No row of the kind at the position.
        assert_eq!(
            index.lookup(&a, lo, hi, Kind::Member).err(),
            Some(HoleReason::RowsMissing)
        );
        // A file the rows do not name, and one discovery never read.
        assert_eq!(
            index
                .lookup(&root.join("src/b.ts"), lo, hi, Kind::Ident)
                .err(),
            Some(HoleReason::RowsMissing)
        );
        assert_eq!(
            index
                .lookup(&root.join("src/unread.ts"), lo, hi, Kind::Ident)
                .err(),
            Some(HoleReason::RowsMissing)
        );
        assert_eq!(
            index
                .lookup(&root.join("src/stale.ts"), lo, hi, Kind::Ident)
                .err(),
            Some(HoleReason::RowsStale)
        );
        assert_eq!(
            index
                .lookup(&root.join("src/legacy.mjs"), lo, hi, Kind::Ident)
                .err(),
            Some(HoleReason::NotInProgram)
        );
        let (lo, hi) = at(0, 1);
        assert_eq!(
            index.lookup(&a, lo, hi, Kind::Ident).err(),
            Some(HoleReason::CheckerThrew)
        );
        let (lo, hi) = at(6, 7);
        assert_eq!(
            index.declaration(&a, lo, hi, Kind::Ident, false).err(),
            Some(HoleReason::UnresolvedName)
        );
        assert_eq!(
            index.declaration(&a, lo, hi, Kind::Ident, true).err(),
            Some(HoleReason::UnresolvedImport)
        );
        let (lo, hi) = at(0, 3);
        assert_eq!(
            index.declaration(&a, lo, hi, Kind::Member, false).err(),
            Some(HoleReason::UntypedReceiver)
        );
        // The error type wins over a symbol.
        let (lo, hi) = at(0, 4);
        assert_eq!(
            index.declaration(&a, lo, hi, Kind::Call, false).err(),
            Some(HoleReason::UnresolvedName)
        );
        // No rows file at all.
        assert_eq!(
            PositionIndex::missing(root)
                .lookup(&a, lo, hi, Kind::Call)
                .err(),
            Some(HoleReason::RowsMissing)
        );
    }

    /// carrick#4256: a service whose walk was asked and wrote no rows reads
    /// `walk_lost` at every position and file; one with no walk still reads
    /// `rows_missing`.
    #[test]
    fn a_lost_walk_s_index_says_walk_lost_and_a_missing_one_rows_missing() {
        let root = Path::new("/repo");
        let a = root.join("src/a.ts");
        let base = crate::swc_scanner::SWC_SPAN_BASE;
        let lost = PositionIndex::walk_lost(root);
        assert_eq!(
            lost.lookup(&a, base, base + 3, Kind::Call).err(),
            Some(HoleReason::WalkLost)
        );
        assert_eq!(lost.file_hole(&a), Some(HoleReason::WalkLost));
        let missing = PositionIndex::missing(root);
        assert_eq!(
            missing.lookup(&a, base, base + 3, Kind::Call).err(),
            Some(HoleReason::RowsMissing)
        );
        assert_eq!(missing.file_hole(&a), Some(HoleReason::RowsMissing));
    }

    /// A span in a file with multi-byte text, CRLF line ends or a BOM joins
    /// its row: the conversion is `sidecar_position` over the bound text.
    #[test]
    fn spans_join_in_multi_byte_crlf_and_bom_files() {
        let root = Path::new("/repo");
        let base = crate::swc_scanner::SWC_SPAN_BASE;
        for text in [
            "const s = \"é€😀\";\r\nconst t = s;\r\n",
            "\u{feff}const s = \"é\";\nconst t = s;\n",
            "const s = 1;\r\nconst t = s;\r\n",
        ] {
            // The SWC span of the last `s`: bytes after any BOM.
            let body = text.strip_prefix('\u{feff}').unwrap_or(text);
            let byte = body.rfind(" s;").unwrap() as u32 + 1;
            let unit = body[..byte as usize].encode_utf16().count() as u32;
            let rows = RowsFile {
                header: Header {
                    v: FORMAT_VERSION,
                    typescript: "6.0.2".to_string(),
                    service: "api".to_string(),
                    files: 1,
                },
                files: vec![file_rows(
                    "a.ts",
                    Some(text),
                    None,
                    vec![row(Kind::Ident, unit, unit + 1, Some("s"), 0)],
                )],
            };
            let mut index = PositionIndex::of(root, rows);
            let file = root.join("a.ts");
            index.bind(&file, text);
            assert_eq!(
                index
                    .lookup(&file, byte + base, byte + 1 + base, Kind::Ident)
                    .map(Row::symbol),
                Ok(Some("s")),
                "{text:?}"
            );
        }
    }

    /// carrick#2448, #2561: the reader reads the current version only (a version-6
    /// file, written before the flags widened, is one of the others); a file of any
    /// other version is an error, so `load_index` over a version-3 file (with
    /// its `impl` rows) left by an earlier build gives an error, and the walk
    /// that wrote it is lost (carrick#4344).
    #[test]
    fn a_rows_file_of_another_version_is_not_read() {
        for v in [3, 4, 6] {
            let text = format!(
                "{{\"v\":{v},\"typescript\":\"6.0.2\",\"service\":\"api\",\"files\":1}}\n\
                 {{\"f\":\"a.ts\",\"h\":\"00\",\"r\":[]}}\n"
            );
            let error = read_rows(text.as_bytes()).expect_err("another version is refused");
            assert!(error.contains("version"), "{error}");
        }
        let dir = tempfile::tempdir().unwrap();
        let destination = destination_from(Some(dir.path()), dir.path(), "repo", None);
        std::fs::create_dir_all(destination.path().parent().unwrap()).unwrap();
        let text = "{\"v\":3,\"typescript\":\"6.0.2\",\"service\":\"api\",\"files\":1}\n\
                    {\"f\":\"a.ts\",\"h\":\"00\",\"r\":[[\"ident\",0,1,\"a\",\"a.ts\",1,null,\"1\",0],\
                    [\"call\",0,1,\"a\",\"a.ts\",1,null,\"1\",0],\
                    [\"impl\",0,1,\"b\",\"b.ts\",1,null,null,0]]}\n";
        let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
        std::io::Write::write_all(&mut gz, text.as_bytes()).unwrap();
        std::fs::write(destination.path(), gz.finish().unwrap()).unwrap();
        let error = load_index(&destination, Path::new("/repo"), "api")
            .expect_err("a version-3 file is not read");
        assert!(error.contains("version"), "{error}");
    }

    /// A version-7 row carries the sixteen-bit flags: the declared-type bit
    /// (256) reads, and the other bits beside it keep their meaning.
    #[test]
    fn a_row_with_the_declared_type_bit_reads() {
        let text = format!(
            "{{\"v\":{FORMAT_VERSION},\"typescript\":\"6.0.2\",\"service\":\"api\",\"files\":1}}\n\
             {{\"f\":\"a.ts\",\"h\":\"00\",\"r\":[[\"receiver_type\",0,6,\"ProxyOf\",\"node_modules/p/index.d.ts\",3,\"p\",null,288]]}}\n"
        );
        let rows = read_rows(text.as_bytes()).expect("a version-7 row reads");
        let row = &rows.files[0].r[0];
        assert_eq!(row.flags(), FLAG_DECLARED_TYPE | FLAG_PUBLISHED);
        assert_eq!(row.symbol(), Some("ProxyOf"));
    }

    /// carrick#2448: the `decl` rows of a member read on a union share its
    /// span and are all kept, in the order written; the `member` row keeps
    /// its own key.
    #[test]
    fn every_decl_row_at_a_span_is_kept_beside_its_member_row() {
        let root = Path::new("/repo");
        let text = "(a ? x : y).get();\n";
        let declaration = |file: &str, line: u32| {
            Row(
                Kind::Decl,
                0,
                15,
                Some("get".to_string()),
                Some(file.to_string()),
                Some(line),
                Some("svc".to_string()),
                None,
                0,
            )
        };
        let rows = RowsFile {
            header: Header {
                v: FORMAT_VERSION,
                typescript: "6.0.2".to_string(),
                service: "api".to_string(),
                files: 1,
            },
            files: vec![file_rows(
                "src/a.ts",
                Some(text),
                None,
                vec![
                    row(Kind::Member, 0, 15, Some("get"), 0),
                    declaration("src/x.ts", 2),
                    declaration("src/y.ts", 4),
                ],
            )],
        };
        let mut index = PositionIndex::of(root, rows);
        let file = root.join("src/a.ts");
        index.bind(&file, text);
        let base = crate::swc_scanner::SWC_SPAN_BASE;
        let lines: Vec<_> = index
            .union_declarations(&file, base, base + 15)
            .expect("fresh rows")
            .iter()
            .map(|r| (r.decl_file(), r.decl_line()))
            .collect();
        assert_eq!(
            lines,
            vec![(Some("src/x.ts"), Some(2)), (Some("src/y.ts"), Some(4))]
        );
        assert_eq!(
            index
                .lookup(&file, base, base + 15, Kind::Member)
                .map(Row::symbol),
            Ok(Some("get"))
        );
        assert_eq!(index.union_declarations(&file, base, base + 3), Ok(&[][..]));
    }

    /// The `receiver_type` rows of a receiver share its span
    /// and are all kept, in the order written, beside an `ident` row there.
    #[test]
    fn every_receiver_type_row_at_a_span_is_kept() {
        let root = Path::new("/repo");
        let text = "peer.on('a');\n";
        let class = |symbol: &str, line: u32| {
            Row(
                Kind::ReceiverType,
                0,
                4,
                Some(symbol.to_string()),
                Some("node_modules/wire/index.d.ts".to_string()),
                Some(line),
                Some("wire".to_string()),
                None,
                FLAG_PUBLISHED,
            )
        };
        assert!(
            serde_json::to_string(&class("Socket", 2))
                .unwrap()
                .starts_with("[\"receiver_type\",")
        );
        let rows = RowsFile {
            header: Header {
                v: FORMAT_VERSION,
                typescript: "6.0.2".to_string(),
                service: "api".to_string(),
                files: 1,
            },
            files: vec![file_rows(
                "src/a.ts",
                Some(text),
                None,
                vec![
                    row(Kind::Ident, 0, 4, Some("peer"), 0),
                    class("Socket", 2),
                    class("Other", 7),
                ],
            )],
        };
        let mut index = PositionIndex::of(root, rows);
        let file = root.join("src/a.ts");
        index.bind(&file, text);
        let base = crate::swc_scanner::SWC_SPAN_BASE;
        let held: Vec<_> = index
            .receiver_declarations(&file, base, base + 4)
            .expect("fresh rows")
            .iter()
            .map(|r| (r.symbol(), r.decl_package(), r.decl_line()))
            .collect();
        assert_eq!(
            held,
            vec![
                (Some("Socket"), Some("wire"), Some(2)),
                (Some("Other"), Some("wire"), Some(7))
            ]
        );
        assert_eq!(
            index
                .lookup(&file, base, base + 4, Kind::Ident)
                .map(Row::symbol),
            Ok(Some("peer"))
        );
        assert_eq!(
            index.receiver_declarations(&file, base, base + 2),
            Ok(&[][..])
        );
    }

    /// carrick#2448: a `typed_decl` row shares its call row's span and is
    /// looked up by its own kind; it reads as `typed_decl` in the file.
    #[test]
    fn a_typed_decl_row_is_looked_up_beside_its_call_row() {
        let root = Path::new("/repo");
        let text = "send('/a');\n";
        let typed = Row(
            Kind::TypedDecl,
            0,
            10,
            Some("fetch".to_string()),
            Some("lib:lib.dom.d.ts".to_string()),
            Some(39142),
            None,
            None,
            FLAG_PUBLISHED,
        );
        assert!(
            serde_json::to_string(&typed)
                .unwrap()
                .starts_with("[\"typed_decl\",")
        );
        let rows = RowsFile {
            header: Header {
                v: FORMAT_VERSION,
                typescript: "6.0.2".to_string(),
                service: "api".to_string(),
                files: 1,
            },
            files: vec![file_rows(
                "src/a.ts",
                Some(text),
                None,
                vec![row(Kind::Call, 0, 10, Some("send"), 0), typed],
            )],
        };
        let mut index = PositionIndex::of(root, rows);
        let file = root.join("src/a.ts");
        index.bind(&file, text);
        let base = crate::swc_scanner::SWC_SPAN_BASE;
        let found = index
            .lookup(&file, base, base + 10, Kind::TypedDecl)
            .expect("typed row");
        assert_eq!(
            (found.symbol(), found.decl_file(), found.decl_line()),
            (Some("fetch"), Some("lib:lib.dom.d.ts"), Some(39142))
        );
        assert_eq!(
            index
                .lookup(&file, base, base + 10, Kind::Call)
                .map(Row::symbol),
            Ok(Some("send"))
        );
    }

    #[test]
    fn a_line_with_a_key_the_format_does_not_name_is_refused() {
        let text = "{\"v\":7,\"typescript\":\"6.0.2\",\"service\":\"api\",\"files\":1}\n\
                    {\"f\":\"a.ts\",\"h\":\"00\",\"r\":[],\"extra\":1}\n";
        assert!(read_rows(text.as_bytes()).is_err());
    }

    #[test]
    fn a_row_is_a_nine_element_array() {
        let text = "{\"v\":7,\"typescript\":\"6.0.2\",\"service\":\"api\",\"files\":1}\n\
                    {\"f\":\"a.ts\",\"h\":\"00\",\"r\":[[\"call\",0,3,\"f\",\"a.ts\",1,null,\"void\",0]]}\n";
        let file = read_rows(text.as_bytes()).expect("a valid file");
        let row = &file.files[0].r[0];
        assert_eq!(row.kind(), Kind::Call);
        assert_eq!((row.start(), row.end()), (0, 3));
        assert_eq!(row.symbol(), Some("f"));
        let short = "{\"v\":7,\"typescript\":\"6.0.2\",\"service\":\"api\",\"files\":1}\n\
                     {\"f\":\"a.ts\",\"r\":[[\"call\",0,3]]}\n";
        assert!(read_rows(short.as_bytes()).is_err());
    }

    /// carrick#2504: the identifier rows whose declaration is a default-library
    /// file give the globals the code uses from each file, and the header the
    /// compiler version; a member row, and a declaration in a package, give none.
    #[test]
    fn the_index_names_the_default_library_globals_the_code_uses() {
        let text = "{\"v\":7,\"typescript\":\"6.0.2\",\"service\":\"api\",\"files\":1}\n\
                    {\"f\":\"a.ts\",\"h\":\"00\",\"r\":[\
                    [\"ident\",0,5,\"fetch\",\"lib:lib.dom.d.ts\",1,null,\"x\",0],\
                    [\"ident\",6,9,\"fetch\",\"lib:lib.dom.d.ts\",1,null,\"x\",0],\
                    [\"ident\",10,12,\"Promise\",\"lib:lib.es5.d.ts\",1,null,\"x\",0],\
                    [\"member\",13,15,\"push\",\"lib:lib.es5.d.ts\",1,null,\"x\",0],\
                    [\"ident\",16,18,\"lib\",\"node_modules/p/index.d.ts\",1,\"p\",\"x\",0]]}\n";
        let index = PositionIndex::of(Path::new("/repo"), read_rows(text.as_bytes()).unwrap());
        let (typescript, globals) = index.default_library_globals().unwrap();
        assert_eq!(typescript, "6.0.2");
        let got: Vec<(&str, Vec<&str>)> = globals
            .iter()
            .map(|(file, names)| (file.as_str(), names.iter().map(String::as_str).collect()))
            .collect();
        assert_eq!(
            got,
            vec![
                ("lib.dom.d.ts", vec!["fetch"]),
                ("lib.es5.d.ts", vec!["Promise"])
            ]
        );
        assert!(
            PositionIndex::missing(Path::new("/repo"))
                .default_library_globals()
                .is_none()
        );
    }

    /// A repo of the given `(name, text)` files with rows that hash them, and
    /// the rows file written at `rows` with the record of `commit`.
    fn kept_repo(
        files: &[(&str, &str)],
        commit: Option<&str>,
    ) -> (tempfile::TempDir, PathBuf, Vec<PathBuf>) {
        let dir = tempfile::tempdir().unwrap();
        let mut lines = vec![format!(
            "{{\"v\":7,\"typescript\":\"6.0.2\",\"service\":\"api\",\"files\":{}}}",
            files.len()
        )];
        let mut paths = Vec::new();
        for (name, text) in files {
            std::fs::write(dir.path().join(name), text).unwrap();
            paths.push(dir.path().join(name));
            lines.push(format!(
                "{{\"f\":\"{name}\",\"h\":\"{}\",\"r\":[]}}",
                content_hash(text.as_bytes())
            ));
        }
        let rows = dir.path().join("kept.jsonl.gz");
        let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
        std::io::Write::write_all(&mut gz, (lines.join("\n") + "\n").as_bytes()).unwrap();
        std::fs::write(&rows, gz.finish().unwrap()).unwrap();
        record_walked_at(&rows, commit);
        (dir, rows, paths)
    }

    /// carrick#3027: kept rows stand in for a walk only when nothing a walk
    /// reads has moved, and each way they can not says which.
    #[test]
    fn kept_rows_are_used_only_when_a_walk_would_write_them() {
        let (dir, rows, files) = kept_repo(&[("a.ts", "export {}\n")], Some("c1"));
        let root = dir.path();
        assert_eq!(kept_rows(&rows, "c1", root, &files), Ok(()));
        // Carried at another commit than the rows were walked from.
        assert_eq!(kept_rows(&rows, "c2", root, &files), Err(Miss::OtherCommit));
        // A file edited since.
        std::fs::write(&files[0], "export const a = 1;\n").unwrap();
        assert_eq!(
            kept_rows(&rows, "c1", root, &files),
            Err(Miss::FileChanged("a.ts".to_string()))
        );
        // A file the rows do not name.
        let (dir, rows, mut files) = kept_repo(&[("a.ts", "export {}\n")], Some("c1"));
        std::fs::write(dir.path().join("b.ts"), "export {}\n").unwrap();
        files.push(dir.path().join("b.ts"));
        assert_eq!(
            kept_rows(&rows, "c1", dir.path(), &files),
            Err(Miss::FilesDiffer)
        );
        // A file the service no longer has.
        let (dir, rows, _) = kept_repo(&[("a.ts", "export {}\n")], Some("c1"));
        assert_eq!(
            kept_rows(&rows, "c1", dir.path(), &[]),
            Err(Miss::FilesDiffer)
        );
    }

    #[test]
    fn rows_nothing_vouches_for_are_not_used() {
        // Walked from a tree that was not a clean commit: no record.
        let (dir, rows, files) = kept_repo(&[("a.ts", "export {}\n")], None);
        assert_eq!(
            kept_rows(&rows, "c1", dir.path(), &files),
            Err(Miss::NotKept)
        );
        // Another build of the scanner wrote them.
        record_walked_at(&rows, Some("c1"));
        let record = walked_at_path(&rows);
        let text = std::fs::read_to_string(&record).unwrap();
        std::fs::write(
            &record,
            text.replacen(env!("CARGO_PKG_VERSION"), "0.0.0", 1),
        )
        .unwrap();
        assert_eq!(
            kept_rows(&rows, "c1", dir.path(), &files),
            Err(Miss::OtherBuild)
        );
        // No rows file at all.
        std::fs::remove_file(&rows).unwrap();
        record_walked_at(&rows, Some("c1"));
        assert!(matches!(
            kept_rows(&rows, "c1", dir.path(), &files),
            Err(Miss::Unreadable(_))
        ));
    }

    #[test]
    fn a_file_the_walk_could_not_read_or_hash_is_a_miss() {
        let (dir, rows, files) = kept_repo(&[("a.ts", "export {}\n")], Some("c1"));
        let mut kept = read_rows_file(&rows).unwrap();
        kept.files[0].h = None;
        assert_eq!(
            kept_rows_match(&kept, dir.path(), &files),
            Err(Miss::FileChanged("a.ts".to_string()))
        );
    }

    #[test]
    fn rows_are_kept_in_the_named_directory_else_beside_the_store() {
        let (kept, store) = (Path::new("/kept"), Path::new("/store"));
        let path = |kept, store| kept_path_from(kept, store, "repo", Some("api"));
        assert_eq!(
            path(Some(kept), Some(store)),
            Some(PathBuf::from("/kept/repo__api.jsonl.gz"))
        );
        assert_eq!(
            path(None, Some(store)),
            Some(PathBuf::from("/store/positions/repo__api.jsonl.gz"))
        );
        // The Action and the cloud runner keep nothing.
        assert_eq!(path(None, None), None);
        assert_eq!(path(Some(Path::new("")), Some(Path::new(""))), None);
    }

    // carrick#3245: the stamp names the walk, not the build.

    fn clean(version_commit: &str) -> crate::cloud_storage::ScannerBuild {
        crate::cloud_storage::ScannerBuild {
            commit: version_commit.repeat(40)[..40].to_string(),
            dirty: false,
        }
    }

    fn six() -> WalkCompiler {
        WalkCompiler {
            engine: "typescript-6".to_string(),
            lang: "6.0".to_string(),
            lib: "6.0.2".to_string(),
        }
    }

    #[test]
    fn the_walk_stamp_names_the_walk_not_the_build() {
        let (one, other) = (clean("a"), clean("b"));
        let stamp = walk_stamp_from(Some(&one), Some(&six()));
        assert_eq!(
            stamp,
            format!(
                "walk {} rows {FORMAT_VERSION} engine typescript-6 lang 6.0 lib 6.0.2",
                walk_version()
            )
        );
        assert!(stamp.len() < 128 && stamp.is_ascii(), "{stamp}");
        // Another release, another commit, one identity: one stamp.
        assert_eq!(walk_stamp_from(Some(&other), Some(&six())), stamp);
        // Another engine, language or library: another stamp.
        for changed in [
            WalkCompiler {
                engine: "layer".into(),
                ..six()
            },
            WalkCompiler {
                lang: "7.1".into(),
                ..six()
            },
            WalkCompiler {
                lib: "6.0.3".into(),
                ..six()
            },
        ] {
            assert_ne!(walk_stamp_from(Some(&one), Some(&changed)), stamp);
        }
        // Dirty, unstamped, or no identity file: the build form, as before.
        let dirty = crate::cloud_storage::ScannerBuild {
            dirty: true,
            ..clean("a")
        };
        let version = env!("CARGO_PKG_VERSION");
        assert_eq!(
            walk_stamp_from(Some(&dirty), Some(&six())),
            format!("{version} {}+dirty", "a".repeat(40))
        );
        assert_eq!(
            walk_stamp_from(None, Some(&six())),
            format!("{version} unstamped")
        );
        assert_eq!(
            walk_stamp_from(Some(&one), None),
            format!("{version} {}", "a".repeat(40))
        );
    }

    #[test]
    fn rows_another_clean_build_walked_are_kept() {
        let (dir, rows, files) = kept_repo(&[("a.ts", "export {}\n")], None);
        // Walked by one release; this run is another release, same identity.
        let walked = walk_stamp_from(Some(&clean("a")), Some(&six()));
        let reading = walk_stamp_from(Some(&clean("b")), Some(&six()));
        record_walked_by(&rows, Some("c1"), &walked);
        assert_eq!(check_record_by(&rows, "c1", &reading), Ok(()));
        // Rows the build form stamped (the last release's) are another walk's.
        record_walked_by(
            &rows,
            Some("c1"),
            "0.3.230 c4c3de87c1f2a2ee28ad78e60e6b684aeae0bd3b",
        );
        assert_eq!(
            check_record_by(&rows, "c1", &reading),
            Err(Miss::OtherBuild)
        );
        // The commit is still compared.
        record_walked_by(&rows, Some("c1"), &walked);
        assert_eq!(
            check_record_by(&rows, "c2", &reading),
            Err(Miss::OtherCommit)
        );
        let _ = (dir, files);
    }

    #[test]
    fn saved_answers_keep_the_build_stamp() {
        let build = clean("a");
        assert_eq!(
            build_stamp_from(Some(&build)),
            format!("{} {}", env!("CARGO_PKG_VERSION"), "a".repeat(40))
        );
        // The walk's stamp is not what they are read against.
        assert_ne!(
            build_stamp_from(Some(&build)),
            walk_stamp_from(Some(&build), Some(&six()))
        );
        // A debug build is unstamped, and neither saves nor reads them.
        if cfg!(debug_assertions) {
            assert_eq!(clean_build_stamp(), None);
        }
    }

    #[test]
    fn a_walk_whose_compiler_is_not_the_file_s_records_nothing() {
        let named = six();
        let layer = WalkCompiler {
            engine: "layer".into(),
            lang: "7.1".into(),
            lib: "6.0.2".into(),
        };
        assert!(!walked_with_disagrees(Some(&named), Some(&named)));
        assert!(walked_with_disagrees(Some(&named), Some(&layer)));
        // The file names a compiler and the walk says nothing: not vouched for.
        assert!(walked_with_disagrees(Some(&named), None));
        // No file, no stamp of the walk to be wrong about.
        assert!(!walked_with_disagrees(None, Some(&layer)));
        assert!(!walked_with_disagrees(None, None));

        let (_dir, rows, _) = kept_repo(&[("a.ts", "export {}\n")], Some("c1"));
        assert!(walked_at_path(&rows).is_file());
        record_walked_at_unless(&rows, Some("c1"), true);
        assert!(
            !walked_at_path(&rows).exists(),
            "the old record is gone and none is written"
        );
        record_walked_at_unless(&rows, Some("c1"), false);
        assert!(walked_at_path(&rows).is_file());
    }

    #[test]
    fn the_identity_file_names_one_word_each() {
        let ok = r#"{"engine":"typescript-6","lang":"6.0","lib":"6.0.2"}"#;
        assert_eq!(WalkCompiler::from_json(ok), Some(six()));
        for bad in [
            r#"{"engine":"type script","lang":"6.0","lib":"6.0.2"}"#,
            r#"{"engine":"","lang":"6.0","lib":"6.0.2"}"#,
            r#"{"engine":"typescript-6","lang":"6.0"}"#,
            r#"{"engine":"typescript-6","lang":"6.0","lib":"6.0.2","extra":1}"#,
            r#"{"engine":"typescript-é","lang":"6.0","lib":"6.0.2"}"#,
            "not json",
        ] {
            assert_eq!(WalkCompiler::from_json(bad), None, "{bad}");
        }
    }

    /// The compilers the engine pins are listed in `walk-version.json`, so a
    /// compiler bump cannot pass without that file being looked at.
    #[test]
    fn the_pinned_compilers_are_listed_in_the_walk_version() {
        let package: serde_json::Value =
            serde_json::from_str(include_str!("sidecar/package.json")).unwrap();
        let listed: serde_json::Value =
            serde_json::from_str(include_str!("sidecar/walk-version.json")).unwrap();
        let native = package["dependencies"]["typescript-native"]
            .as_str()
            .unwrap();
        assert_eq!(
            listed["pins"]["typescript-native"].as_str(),
            native.rsplit('@').next(),
            "src/sidecar/package.json pins typescript-native {native}: list it in walk-version.json and re-bless the digests"
        );
        assert_eq!(
            listed["pins"]["tsrs"], package["devDependencies"]["tsrs"],
            "src/sidecar/package.json pins tsrs: list it in walk-version.json and re-bless the digests"
        );
        assert_eq!(
            walk_version_in(include_str!("sidecar/walk-version.json")),
            Some(walk_version())
        );
    }
}
