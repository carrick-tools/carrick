//! carrick#5815: a call on an element access by an untyped key
//! (`channels[kind].send(…)`, `kind` an untyped parameter, in JavaScript)
//! is read as an untyped receiver on both compilers. TypeScript 6 types the
//! access `any`; the compiler layer (TypeScript 7.1, `src/sidecar/src/ts7`)
//! gives the error type, which on its own reads as an unresolved name. The
//! receiver is untyped and nothing is unresolved, so the unread site's
//! reason must be the same on both. The fixture is
//! `tests/fixtures/untyped-key-receiver/`.
//!
//! Scanned as the Action scans it, once on today's engine and once on the
//! engine bundle that runs on the layer (`node lister/ts7-bundle.mjs` in
//! `src/sidecar` builds it; CI's `ts7-layer` lane does).

use std::path::{Path, PathBuf};
use std::process::Command;

fn repo_file(rel: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(rel)
}

/// The sidecar dir, or `None` where it is not built (an assert in CI).
fn sidecar(dir: &Path, what: &str) -> Option<PathBuf> {
    let node = Command::new("node").arg("--version").output().is_ok();
    let built = dir.join("dist/src/index.js").exists();
    assert!(
        (node && built) || std::env::var_os("CI").is_none(),
        "CI did not build {what}, so this test would silently not run"
    );
    if !(node && built) {
        eprintln!("Skipping: {what} is not built");
        return None;
    }
    Some(dir.to_path_buf())
}

/// The `unread_sites` of the blob the fixture scan stores, with the given
/// sidecar.
fn unread_sites(sidecar_dir: &Path) -> Vec<serde_json::Value> {
    let storage = tempfile::tempdir().expect("temp storage dir");
    let cache = tempfile::tempdir().expect("temp cache dir");
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_carrick"));
    cmd.arg(repo_file("tests/fixtures/untyped-key-receiver"))
        .env("CARRICK_SIDECAR_DIR", sidecar_dir)
        .env("CARRICK_LOCAL_STORAGE_DIR", storage.path())
        .env("CARRICK_LOCAL_STORAGE_ISOLATE", "1")
        .env("CARRICK_CACHE_DIR", cache.path())
        .env("CARRICK_MOCK_ALL", "1")
        .env("CARRICK_SKIP_INTENTS", "1");
    for var in [
        "GITHUB_REPOSITORY",
        "GITHUB_REF",
        "GITHUB_EVENT_NAME",
        "GITHUB_SHA",
        "GITHUB_RUN_ID",
        "GITHUB_ACTIONS",
        "GITHUB_WORKSPACE",
        "CI",
        "ACTIONS_ID_TOKEN_REQUEST_URL",
        "ACTIONS_ID_TOKEN_REQUEST_TOKEN",
        "CARRICK_NO_MODEL",
        "CARRICK_ALLOW_MISSING_TYPES",
    ] {
        cmd.env_remove(var);
    }
    let output = cmd.output().expect("failed to spawn carrick");
    assert!(
        output.status.success(),
        "fixture scan exited non-zero:\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let blob = std::fs::read_dir(storage.path())
        .expect("storage dir")
        .map(|entry| entry.expect("dir entry").path())
        .find(|path| path.extension().is_some_and(|ext| ext == "json"))
        .expect("the scan stored a blob");
    let blob: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&blob).expect("read blob")).expect("parse blob");
    blob["unread_sites"].as_array().cloned().unwrap_or_default()
}

fn reason_of(sites: &[serde_json::Value], callee: &str) -> String {
    let at: Vec<_> = sites
        .iter()
        .filter(|site| site["callee"] == callee)
        .collect();
    assert_eq!(at.len(), 1, "one unread site for {callee}: {sites:#?}");
    at[0]["reason"].as_str().unwrap_or_default().to_string()
}

#[test]
fn an_untyped_key_receiver_reads_the_same_on_both_compilers() {
    let Some(today) = sidecar(&repo_file("src/sidecar"), "the sidecar") else {
        return;
    };
    let Some(layer) = sidecar(
        &repo_file("src/sidecar/dist/ts7-bundle"),
        "the engine bundle on the compiler layer",
    ) else {
        return;
    };
    let on_today = unread_sites(&today);
    let on_layer = unread_sites(&layer);
    assert_eq!(
        reason_of(&on_today, "channels[kind].send"),
        "untyped_receiver",
        "{on_today:#?}"
    );
    assert_eq!(
        reason_of(&on_layer, "channels[kind].send"),
        "untyped_receiver",
        "{on_layer:#?}"
    );
    // A key that is itself no name the compiler resolves is not untyped: the
    // layer keeps `unresolved_name` for it.
    assert_eq!(
        reason_of(&on_layer, "channels[missing].send"),
        "unresolved_name",
        "{on_layer:#?}"
    );
}
