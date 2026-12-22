//! The build stamp of the compiler engine (carrick#4133).
//!
//! `npm run build` in `src/sidecar` writes `dist/src/engine-stamp.json`
//! (`scripts/write-engine-stamp.mjs`): a sha256 over the inputs that shape
//! `dist/src`, which are `package.json`, `package-lock.json`, `tsconfig*.json`
//! and `src/**`. Tests are not inputs, so editing one never makes a good build
//! look stale. [`hash_inputs`] computes the same hash and must stay
//! byte-identical with the writer; `tests/engine_stamp_test.rs` pins that.
//! The engine bundle (`dist/engine`, [`SOURCE_CHECKOUT_ENGINE`]) copies that
//! stamp, and a checkout runs the bundle.
//!
//! The scanner logs the stamp on every spawn. Only an engine found in a source
//! checkout is re-hashed and refused when stale, because only there can the
//! sources sit beside a build older than they are. An engine an install put
//! there (the npm package, the Action tarball) has no sources to compare and
//! is never refused; a missing stamp is a warning at most. Reference:
//! `src/sidecar/README.md, "Build stamp"`.

use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};

/// Where the stamp sits, relative to the engine's `dist/src/index.js` folder.
pub const STAMP_FILE: &str = "engine-stamp.json";

/// The engine a source checkout runs, below the repository root: the bundle
/// `npm run build` makes from `src/sidecar` (`lister/ts7-bundle.mjs`).
pub const SOURCE_CHECKOUT_ENGINE: &str = "src/sidecar/dist/engine";

/// Where `discover_sidecar_path` found the engine.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EngineOrigin {
    /// `CARRICK_SIDECAR_DIR`, which the npm package sets. Never refused.
    EnvVar,
    /// Next to the binary (the Action tarball). Never refused.
    NextToBinary,
    /// The compile-time `src/sidecar` folder or the relative `src/sidecar`
    /// fallback: a checkout with sources beside the build.
    SourceCheckout,
}

/// Discover the sidecar path by checking known locations
pub fn discover_sidecar_path() -> Option<(PathBuf, EngineOrigin)> {
    // The sidecar entry point after building (TypeScript compiles to dist/src/)
    let sidecar_entry = "dist/src/index.js";

    // List of locations to check, in order of priority
    let mut candidates: Vec<(PathBuf, EngineOrigin)> = vec![];

    // 0. Told where it is. The npm package (carrick#710) is the case that
    //    needs this: the binary ships in a per-platform package and the
    //    sidecar ships in the main one, beside the `node_modules/` its
    //    dependencies resolve through, so nothing relative to the executable
    //    can reach it.
    if let Ok(configured) = std::env::var("CARRICK_SIDECAR_DIR")
        && !configured.trim().is_empty()
    {
        candidates.push((PathBuf::from(configured), EngineOrigin::EnvVar));
    }

    candidates.extend(
        [
            // 1. Relative to executable (for packaged distribution)
            get_executable_relative_path("sidecar"),
            get_executable_relative_path("../sidecar"),
            get_executable_relative_path("../lib/sidecar"),
        ]
        .map(|path| (path, EngineOrigin::NextToBinary)),
    );

    // 2. For development builds, use CARGO_MANIFEST_DIR (set at compile time)
    //    This ensures we find the sidecar regardless of the current working
    //    directory. A checkout runs the engine bundle (`npm run build` makes
    //    it), the engine the packages carry, not the build it is made from.
    if let Some(manifest_dir) = option_env!("CARGO_MANIFEST_DIR") {
        candidates.push((
            PathBuf::from(manifest_dir).join(SOURCE_CHECKOUT_ENGINE),
            EngineOrigin::SourceCheckout,
        ));
    }

    // 3. Fallback to relative paths (in case running from project root)
    candidates.extend(
        [
            PathBuf::from(SOURCE_CHECKOUT_ENGINE),
            PathBuf::from("sidecar"),
        ]
        .map(|path| (path, EngineOrigin::SourceCheckout)),
    );

    for (candidate, origin) in candidates {
        let full_path = candidate.join(sidecar_entry);
        if full_path.exists() {
            tracing::debug!("Checking sidecar candidate: {:?}", full_path);
            return Some((full_path, origin));
        }
    }

    None
}

/// Get a path relative to the executable location
fn get_executable_relative_path(relative: &str) -> PathBuf {
    if let Ok(exe_path) = std::env::current_exe()
        && let Some(exe_dir) = exe_path.parent()
    {
        return exe_dir.join(relative);
    }
    PathBuf::from(relative)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StampVerdict {
    /// Log the stamp; nothing to say.
    Ok { stamp: String },
    /// Spawn, and warn.
    Warn(String),
    /// Do not spawn; the message says how to rebuild.
    Refuse(String),
}

/// The files that shape the build, as `/`-separated paths below `root`, sorted
/// by bytes.
fn input_files(root: &Path) -> std::io::Result<Vec<String>> {
    let mut files = Vec::new();
    for entry in std::fs::read_dir(root)? {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().into_owned();
        let wanted = name == "package.json"
            || name == "package-lock.json"
            || (name.starts_with("tsconfig") && name.ends_with(".json"));
        if wanted && entry.path().is_file() {
            files.push(name);
        }
    }
    let src = root.join("src");
    if src.is_dir() {
        walk(&src, "src", &mut files)?;
    }
    files.sort();
    Ok(files)
}

fn walk(dir: &Path, rel: &str, out: &mut Vec<String>) -> std::io::Result<()> {
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().into_owned();
        let path = entry.path();
        if path.is_dir() {
            walk(&path, &format!("{rel}/{name}"), out)?;
        } else if path.is_file() {
            out.push(format!("{rel}/{name}"));
        }
    }
    Ok(())
}

/// The hex sha256 of the engine's build inputs below `root` (the
/// `src/sidecar` folder). Each file contributes `<path>\0<byte length>\0`
/// then its bytes.
pub fn hash_inputs(root: &Path) -> std::io::Result<String> {
    let mut hasher = Sha256::new();
    for rel in input_files(root)? {
        let bytes = std::fs::read(root.join(&rel))?;
        hasher.update(format!("{rel}\0{}\0", bytes.len()).as_bytes());
        hasher.update(&bytes);
    }
    Ok(hasher
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect())
}

/// The engine folder (the one holding `package.json`) for an entry point at
/// `<root>/dist/src/index.js`.
fn engine_root(entry: &Path) -> Option<PathBuf> {
    Some(entry.parent()?.parent()?.parent()?.to_path_buf())
}

/// The sources a checkout's engine is built from: the bundle sits at
/// `<sources>/dist/engine`, and copies the stamp `npm run build` wrote for
/// them.
fn sources_root(entry: &Path) -> Option<PathBuf> {
    Some(engine_root(entry)?.parent()?.parent()?.to_path_buf())
}

/// The stamp the build wrote beside `entry`, if it wrote one.
pub fn read_stamp(entry: &Path) -> Option<String> {
    let text = std::fs::read_to_string(entry.parent()?.join(STAMP_FILE)).ok()?;
    let value: serde_json::Value = serde_json::from_str(&text).ok()?;
    value.get("inputs_sha256")?.as_str().map(str::to_owned)
}

/// Judge the engine at `entry` (`<root>/dist/src/index.js`).
pub fn check(entry: &Path, origin: EngineOrigin) -> StampVerdict {
    let shown = entry.display();
    let stamp = read_stamp(entry);
    if origin != EngineOrigin::SourceCheckout {
        return match stamp {
            Some(stamp) => StampVerdict::Ok { stamp },
            None => StampVerdict::Warn(format!(
                "The compiler engine at {shown} has no build stamp, so Carrick cannot check which build it is."
            )),
        };
    }
    let Some(stamp) = stamp else {
        return StampVerdict::Refuse(format!(
            "The compiler engine at {shown} has no build stamp, so Carrick cannot tell whether it matches the sources beside it. {REBUILD}"
        ));
    };
    // No sources beside the build (a packaged layout reached by a relative
    // path) or sources that cannot be read: nothing to compare, so do not
    // refuse an engine over a folder this process cannot see.
    let Some(now) = sources_root(entry)
        .filter(|root| root.join("src").is_dir())
        .and_then(|root| hash_inputs(&root).ok())
    else {
        return StampVerdict::Ok { stamp };
    };
    if now == stamp {
        StampVerdict::Ok { stamp }
    } else {
        StampVerdict::Refuse(format!(
            "The compiler engine at {shown} does not match the sources beside it (built {}, sources now {}). {REBUILD}",
            &stamp[..stamp.len().min(12)],
            &now[..12]
        ))
    }
}

/// [`check`], computed at most once per process: the engine and its sources do
/// not change under a running scan, and a scan may spawn several times.
pub fn check_once(entry: &Path, origin: EngineOrigin) -> &'static StampVerdict {
    static VERDICT: std::sync::OnceLock<StampVerdict> = std::sync::OnceLock::new();
    VERDICT.get_or_init(|| check(entry, origin))
}

const REBUILD: &str = "Rebuild it with `cd src/sidecar && npm ci && npm run build`, or set CARRICK_SIDECAR_DIR to a current build.";
