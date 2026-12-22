//! A scan on a machine that has no native compiler stops before analysis and
//! says why, once (L9 P4).
//!
//! The compiler engine runs on TypeScript 7 (customers) or its Rust port (the
//! cloud), installed as the `typescript-native` package. An install that left
//! out optional dependencies has the package but not the platform package that
//! holds the executable. The engine prints one line and stops; nothing falls
//! back to another compiler, so the scanner must not carry on without types.
//!
//! The engine here is the real bundle, copied somewhere no `node_modules`
//! sits above it, so the compiler cannot be found. Needs `node` on PATH.

use std::path::{Path, PathBuf};
use std::process::Command;

const LINE: &str = "compiler layer: The TypeScript compiler for this platform is not installed. Reinstall carrick without omitting optional dependencies (no --omit=optional).";

fn copy_dir(src: &Path, dst: &Path) {
    std::fs::create_dir_all(dst).unwrap();
    for entry in std::fs::read_dir(src).unwrap() {
        let entry = entry.unwrap();
        let target = dst.join(entry.file_name());
        if entry.path().is_dir() {
            copy_dir(&entry.path(), &target);
        } else {
            std::fs::copy(entry.path(), &target).unwrap();
        }
    }
}

/// The engine bundle the checkout built, or the one the test job names.
fn built_engine() -> Option<PathBuf> {
    let engine = std::env::var_os("CARRICK_SIDECAR_DIR")
        .filter(|dir| !dir.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("src/sidecar/dist/engine"));
    if engine.join("dist/src/index.js").exists() {
        return Some(engine);
    }
    assert!(
        std::env::var_os("CI").is_none(),
        "CI did not build the engine bundle"
    );
    eprintln!("Skipping: run `npm run build` in src/sidecar first");
    None
}

/// The fixture's service, in a repo of its own.
fn repo(tmp: &Path) -> PathBuf {
    let repo = tmp.join("api");
    copy_dir(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/env-var-whole-url/src"),
        &repo.join("src"),
    );
    for args in [
        vec!["init", "-q"],
        vec!["add", "-A"],
        vec!["commit", "-q", "-m", "init"],
    ] {
        let status = Command::new("git")
            .args(&args)
            .current_dir(&repo)
            .env("GIT_AUTHOR_NAME", "t")
            .env("GIT_AUTHOR_EMAIL", "t@t")
            .env("GIT_COMMITTER_NAME", "t")
            .env("GIT_COMMITTER_EMAIL", "t@t")
            .env_remove("GIT_DIR")
            .env_remove("GIT_WORK_TREE")
            .env_remove("GIT_INDEX_FILE")
            .status()
            .expect("git failed to spawn");
        assert!(status.success(), "git {args:?} failed");
    }
    repo
}

#[test]
fn a_scan_without_a_native_compiler_says_so_once_and_fails() {
    let Some(engine) = built_engine() else {
        return;
    };
    let tmp = tempfile::tempdir().unwrap();
    // Nothing above the temp folder holds a `node_modules`, so the engine's
    // walk up from its own place finds no compiler package.
    let lonely = tmp.path().join("engine");
    copy_dir(&engine, &lonely);
    let repo = repo(tmp.path());
    let store = tmp.path().join("store");
    std::fs::create_dir_all(&store).unwrap();

    let mut cmd = Command::new(env!("CARGO_BIN_EXE_carrick"));
    cmd.arg(&repo)
        .env("CARRICK_SIDECAR_DIR", &lonely)
        .env("CARRICK_MOCK_ALL", "1")
        .env(
            "CARRICK_MOCK_FIXTURE_DIR",
            format!(
                "{}/",
                Path::new(env!("CARGO_MANIFEST_DIR"))
                    .join("tests/fixtures/env-var-whole-url/__llm__")
                    .display()
            ),
        )
        .env("CARRICK_SKIP_INTENTS", "1")
        .env("CARRICK_LOCAL_STORAGE_DIR", &store)
        .env_remove("CARRICK_ALLOW_MISSING_TYPES");
    for var in [
        "GITHUB_REPOSITORY",
        "GITHUB_EVENT_NAME",
        "GITHUB_REF",
        "GITHUB_RUN_ID",
        "GITHUB_EVENT_PATH",
        "GITHUB_ACTIONS",
        "CI",
        "CARRICK_OUTPUT_JSON",
        "CARRICK_LOCAL_STORAGE_ISOLATE",
    ] {
        cmd.env_remove(var);
    }
    let result = cmd.output().expect("failed to spawn carrick");
    let output = format!(
        "{}{}",
        String::from_utf8_lossy(&result.stdout),
        String::from_utf8_lossy(&result.stderr)
    );

    assert!(!result.status.success(), "the scan went on:\n{output}");
    assert_eq!(
        output.matches(LINE).count(),
        1,
        "the line must reach the user once:\n{output}"
    );
    assert!(
        std::fs::read_dir(&store).unwrap().next().is_none(),
        "a scan with no compiler stored an index:\n{output}"
    );
}
