//! A call through a parameter or a local is a proven caller of a function
//! only when the walk proves the value is that one function
//! (carrick-cloud#4322): every value the callee may hold, read at every
//! caller, is that function, and no value on the way reads as nothing, a
//! stop or a callback. Otherwise the call stays as a possible caller of each
//! function the walk entered, named by the callee as written
//! (`possible_through`), so nothing goes quiet. A local written
//! `opts.x ?? fallback`, whose option no caller sets, is a possible caller of
//! `fallback`; a parameter two callers fill with two functions is a possible
//! caller of both. A parameter every caller fills with one function stays a
//! proven caller.
//!
//! Scanned as the Action scans it (path ".", the root service), with
//! `CARRICK_POSITION_ROWS=1`; the real sidecar walks the rows. See
//! `tests/fixtures/value-callee-proof/`.

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::process::Command;

fn fixture_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/value-callee-proof")
}

/// Whether the live sidecar can run. CI builds it before the Rust tests, so
/// a skip there would make a green tick mean nothing.
fn sidecar_available() -> bool {
    let node = Command::new("node").arg("--version").output().is_ok();
    let built = std::env::var_os("CARRICK_SIDECAR_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src/sidecar/dist/engine")
        })
        .join("dist/src/index.js")
        .exists();
    assert!(
        (node && built) || std::env::var("CI").is_err(),
        "node or the built sidecar is missing in CI, so this test would silently not run"
    );
    node && built
}

/// The blob the fixture's scan stores.
fn scan_blob() -> serde_json::Value {
    let storage = tempfile::tempdir().expect("temp storage dir");
    let cache = tempfile::tempdir().expect("temp cache dir");
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_carrick"));
    cmd.arg(".")
        .current_dir(fixture_dir())
        .env("CARRICK_LOCAL_STORAGE_DIR", storage.path())
        .env("CARRICK_LOCAL_STORAGE_ISOLATE", "1")
        .env("CARRICK_CACHE_DIR", cache.path())
        .env("CARRICK_MOCK_ALL", "1")
        .env("CARRICK_POSITION_ROWS", "1")
        .env("CARRICK_SKIP_INTENTS", "1")
        .env_remove("CARRICK_RECEIVER_TRACE");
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
    serde_json::from_slice(&std::fs::read(&blob).expect("read blob")).expect("parse blob")
}

/// (caller, callee, callee file, call line, `possible_through`).
type Edge = (String, String, String, u64, Option<String>);

fn edges_of(blob: &serde_json::Value) -> BTreeSet<Edge> {
    let mut edges = BTreeSet::new();
    for (caller, definition) in blob["function_definitions"]
        .as_object()
        .expect("blob has function_definitions")
    {
        for call in definition["calls"].as_array().into_iter().flatten() {
            edges.insert((
                caller.clone(),
                call["name"].as_str().unwrap_or_default().to_string(),
                call["file_path"].as_str().unwrap_or_default().to_string(),
                call["call_site_line"].as_u64().unwrap_or_default(),
                call["possible_through"].as_str().map(str::to_string),
            ));
        }
    }
    edges
}

fn edges_to(edges: &BTreeSet<Edge>, callee: &str) -> Vec<Edge> {
    edges
        .iter()
        .filter(|(_, to, ..)| to == callee)
        .cloned()
        .collect()
}

fn edges_from(edges: &BTreeSet<Edge>, caller: &str) -> Vec<Edge> {
    edges
        .iter()
        .filter(|(from, ..)| from == caller)
        .cloned()
        .collect()
}

fn proven(caller: &str, callee: &str, file: &str, line: u64) -> Edge {
    (caller.into(), callee.into(), file.into(), line, None)
}

fn possible(caller: &str, callee: &str, file: &str, line: u64, through: &str) -> Edge {
    (
        caller.into(),
        callee.into(),
        file.into(),
        line,
        Some(through.into()),
    )
}

/// `const clean = opts.clean ?? defaultClean`, with no caller setting
/// `clean`: each call through the local or a parameter it fills is a
/// possible caller of `defaultClean`, never a proven one, in the same file,
/// in a callback, in another file, and in a function no caller of the
/// service calls.
#[test]
fn a_local_holding_a_function_as_one_of_two_values_is_a_possible_caller_of_it() {
    if !sidecar_available() {
        eprintln!("Skipping: node or the built sidecar is missing");
        return;
    }
    let edges = edges_of(&scan_blob());
    assert_eq!(
        edges_to(&edges, "defaultClean"),
        vec![
            possible("cleanFirst", "defaultClean", "src/clean.ts", 41, "clean"),
            possible(
                "filter_handler",
                "defaultClean",
                "src/clean.ts",
                19,
                "clean"
            ),
            possible("map_handler", "defaultClean", "src/clean.ts", 25, "clean"),
            possible("ownerOf", "defaultClean", "src/clean.ts", 5, "clean"),
            possible("splitAt", "defaultClean", "src/clean.ts", 14, "clean"),
        ]
    );
    // The calls written by name stay proven.
    for (callee, file, line) in [
        ("splitAt", "src/clean.ts", 26),
        ("keepNamed", "src/clean.ts", 27),
        ("ownerOf", "src/owner.ts", 29),
    ] {
        assert!(
            edges.contains(&proven("cleanAll", callee, file, line)),
            "cleanAll -> {callee}: {edges:#?}"
        );
    }
}

/// A parameter two callers fill with two different functions may hold
/// either: the call through it is a possible caller of both.
#[test]
fn a_parameter_two_callers_fill_with_two_functions_is_a_possible_caller_of_both() {
    if !sidecar_available() {
        eprintln!("Skipping: node or the built sidecar is missing");
        return;
    }
    let edges = edges_of(&scan_blob());
    assert_eq!(
        edges_from(&edges, "runEither"),
        vec![
            possible("runEither", "shout", "src/proven.ts", 20, "fn"),
            possible("runEither", "whisper", "src/proven.ts", 20, "fn"),
        ]
    );
}

/// A local whose other value the walk reads as no function of the
/// repository (a library call's result, the language's own function, a
/// function a caller writes in place) is not proven to be the function it
/// may also hold: each call through it is a possible caller.
#[test]
fn a_local_whose_other_value_is_no_repository_function_is_a_possible_caller() {
    if !sidecar_available() {
        eprintln!("Skipping: node or the built sidecar is missing");
        return;
    }
    let edges = edges_of(&scan_blob());
    // `formatEither` (`raw ? String : plainText`) takes no edge on main
    // either; it must not gain a proven one.
    assert_eq!(
        edges_to(&edges, "plainText"),
        vec![
            possible("applyOr", "plainText", "src/other.ts", 24, "format"),
            possible("formatLooked", "plainText", "src/other.ts", 12, "format"),
        ]
    );
}

/// A call an inner function makes through a parameter of the outer
/// function is proven when every caller of the outer function fills that
/// parameter with the one function: the edge stays proven, written to the
/// outer function.
#[test]
fn an_outer_parameter_every_caller_fills_with_one_function_is_a_proven_caller() {
    if !sidecar_available() {
        eprintln!("Skipping: node or the built sidecar is missing");
        return;
    }
    let edges = edges_of(&scan_blob());
    assert_eq!(
        edges_to(&edges, "quietText"),
        vec![proven("makeFormatter", "quietText", "src/other.ts", 38)]
    );
}

/// A parameter every caller fills with the one function is proven to be
/// it: the call through it stays a proven caller.
#[test]
fn a_parameter_every_caller_fills_with_one_function_is_a_proven_caller() {
    if !sidecar_available() {
        eprintln!("Skipping: node or the built sidecar is missing");
        return;
    }
    let edges = edges_of(&scan_blob());
    assert_eq!(
        edges_from(&edges, "runOne"),
        vec![proven("runOne", "shout", "src/proven.ts", 7)]
    );
}
