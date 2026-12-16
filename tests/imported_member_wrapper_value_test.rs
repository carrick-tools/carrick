//! carrick#4371 (ruled 16 Dec 2026): a call of a wrapper that hands back a
//! value of its own states no response type from that value. Its response
//! side is left unplaced with the reason `inside_wrapper`, and the type
//! queue lists it. A wrapper that hands back the request's own result keeps
//! the type read at the call.
//!
//! The rows come from the member join (`imported_member`), the path that read
//! the wrapper's own value as the response before the fix. See
//! `tests/fixtures/imported-member-wrapper-value/README.md`. It needs the
//! built sidecar.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;

const REASON: &str = "inside_wrapper";

fn fixture_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/imported-member-wrapper-value")
}

fn run_git(dir: &Path, args: &[&str]) {
    let status = Command::new("git")
        .args(args)
        .current_dir(dir)
        .env("GIT_AUTHOR_NAME", "carrick-test")
        .env("GIT_AUTHOR_EMAIL", "test@example.com")
        .env("GIT_COMMITTER_NAME", "carrick-test")
        .env("GIT_COMMITTER_EMAIL", "test@example.com")
        .status()
        .expect("git runs");
    assert!(status.success(), "git {args:?} failed");
}

fn copy_dir(src: &Path, dst: &Path) {
    std::fs::create_dir_all(dst).unwrap();
    for entry in std::fs::read_dir(src).unwrap() {
        let entry = entry.unwrap();
        let to = dst.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_dir(&entry.path(), &to);
        } else {
            std::fs::copy(entry.path(), &to).unwrap();
        }
    }
}

/// The blobs the scan stored, by service name.
fn blobs() -> &'static Vec<serde_json::Value> {
    static BLOBS: OnceLock<Vec<serde_json::Value>> = OnceLock::new();
    BLOBS.get_or_init(run_scan)
}

fn run_scan() -> Vec<serde_json::Value> {
    let tmp = tempfile::tempdir().expect("temp dir");
    let repo = tmp.path().join("workspace");
    copy_dir(&fixture_dir().join("repo"), &repo);
    run_git(&repo, &["init", "-q"]);
    run_git(&repo, &["add", "-A", "-f"]);
    run_git(&repo, &["commit", "-q", "-m", "init"]);
    let cassettes = tmp.path().join("cassettes");
    std::fs::create_dir_all(cassettes.join("library-claims")).unwrap();
    std::fs::copy(
        fixture_dir().join("library-claims.json"),
        cassettes.join("library-claims/default.json"),
    )
    .unwrap();
    copy_dir(&fixture_dir().join("model-cassette"), &cassettes);
    let storage = tmp.path().join("storage");
    std::fs::create_dir_all(&storage).unwrap();
    let home = tmp.path().join("home");
    std::fs::create_dir_all(&home).unwrap();
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_carrick"));
    cmd.arg(".")
        .current_dir(&repo)
        .env("CARRICK_LOCAL_STORAGE_DIR", &storage)
        .env("CARRICK_LOCAL_STORAGE_ISOLATE", "1")
        .env("CARRICK_CACHE_DIR", tmp.path().join("cache"))
        .env("HOME", &home)
        .env("CARRICK_MOCK_ALL", "1")
        .env(
            "CARRICK_MOCK_FIXTURE_DIR",
            format!("{}/", cassettes.display()),
        )
        .env("CARRICK_SKIP_INTENTS", "1");
    for var in [
        "GITHUB_REPOSITORY",
        "GITHUB_REF",
        "GITHUB_EVENT_NAME",
        "GITHUB_EVENT_PATH",
        "GITHUB_SHA",
        "GITHUB_RUN_ID",
        "GITHUB_ACTIONS",
        "GITHUB_WORKSPACE",
        "CI",
        "CARRICK_OUTPUT_JSON",
        "ACTIONS_ID_TOKEN_REQUEST_URL",
        "ACTIONS_ID_TOKEN_REQUEST_TOKEN",
    ] {
        cmd.env_remove(var);
    }
    let output = cmd.output().expect("spawn carrick");
    assert!(
        output.status.success(),
        "scan exited non-zero:\n{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let mut blobs = Vec::new();
    for entry in std::fs::read_dir(&storage).expect("the store reads") {
        let path = entry.expect("dir entry").path();
        if path.extension().is_some_and(|ext| ext == "json") {
            blobs.push(serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap());
        }
    }
    blobs
}

fn web() -> &'static serde_json::Value {
    blobs()
        .iter()
        .find(|blob| blob["service_name"] == "web")
        .unwrap_or_else(|| panic!("no blob for web: {} blobs", blobs().len()))
}

/// The call row at `file:line`, as `(method path, resolution source)`.
fn row(file: &str, line: u32) -> (String, String) {
    let at = format!("web/src/{file}:{line}");
    let rows: Vec<(String, String)> = web()["calls"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|call| call["file_path"].as_str() == Some(at.as_str()))
        .map(|call| {
            (
                format!(
                    "{} {}",
                    call["key"]["method"].as_str().unwrap_or_default(),
                    call["key"]["path"].as_str().unwrap_or_default()
                ),
                call["resolution_source"]
                    .as_str()
                    .unwrap_or_default()
                    .to_string(),
            )
        })
        .collect();
    assert_eq!(rows.len(), 1, "one row at {at}: {:#?}", web()["calls"]);
    rows[0].clone()
}

/// The consumer response entry of the row at `file:line`.
fn response_entry(file: &str, line: u32) -> &'static serde_json::Value {
    let entries: Vec<&serde_json::Value> = web()["type_manifest"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|entry| {
            entry["role"] == "consumer"
                && entry["type_kind"] == "response"
                && entry["file_path"]
                    .as_str()
                    .is_some_and(|path| path.ends_with(&format!("src/{file}")))
                && entry["line_number"].as_u64() == Some(u64::from(line))
        })
        .collect();
    assert_eq!(
        entries.len(),
        1,
        "one consumer response entry at {file}:{line}: {:#?}",
        web()["type_manifest"]
    );
    entries[0]
}

fn root_reason(entry: &serde_json::Value) -> Option<&str> {
    entry["any_provenance"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|finding| finding["path"] == "")
        .and_then(|finding| finding["reason"].as_str())
}

/// The queued sides of the web service, as `(operation, anchor, reason)`.
fn queued() -> Vec<(String, String, String)> {
    web()["type_queue"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|entry| entry["side"]["role"] == "consumer" && entry["side"]["part"] == "response")
        .map(|entry| {
            (
                entry["side"]["operation"]
                    .as_str()
                    .unwrap_or_default()
                    .to_string(),
                format!(
                    "{}:{}",
                    entry["side"]["anchor"]["file"].as_str().unwrap_or_default(),
                    entry["side"]["anchor"]["line"]
                ),
                entry["reason"].as_str().unwrap_or_default().to_string(),
            )
        })
        .collect()
}

/// `listItems` hands back an envelope it builds: the call's value is no
/// response, so nothing is read there and the side waits in the queue.
#[test]
fn a_call_of_a_wrapper_that_hands_back_its_own_envelope_states_no_response() {
    assert_eq!(
        row("page.ts", 5),
        ("GET /v1/items".to_string(), "imported_member".to_string())
    );
    let entry = response_entry("page.ts", 5);
    assert_eq!(root_reason(entry), Some(REASON), "{entry:#}");
    assert_eq!(entry["type_state"], "unknown", "{entry:#}");
    assert!(
        queued().contains(&(
            "http|GET|/v1/items".to_string(),
            "web/src/page.ts:5".to_string(),
            REASON.to_string()
        )),
        "the side is queued: {:#?}",
        queued()
    );
}

/// `placeOrder` hands back what `send` resolves to, unchanged: the call
/// keeps the type read at it, and nothing about it is queued.
#[test]
fn a_call_of_a_wrapper_that_hands_back_the_request_result_keeps_its_type() {
    assert_eq!(
        row("page.ts", 9),
        ("POST /v1/orders".to_string(), "imported_member".to_string())
    );
    let entry = response_entry("page.ts", 9);
    assert_eq!(root_reason(entry), None, "{entry:#}");
    assert_ne!(entry["type_state"], "unknown", "{entry:#}");
    assert!(
        queued()
            .iter()
            .all(|(operation, _, _)| operation != "http|POST|/v1/orders"),
        "nothing about the control is queued: {:#?}",
        queued()
    );
}

/// `fetchItems` hands back the parse of the platform `fetch`, and
/// `readItems` the parse of a package call no label describes: each hands
/// back the request's result, parsed, so neither is withdrawn.
#[test]
fn a_call_of_a_wrapper_that_hands_back_the_parsed_result_is_not_withdrawn() {
    for line in [14, 18] {
        assert_eq!(
            row("page.ts", line),
            ("GET /v1/items".to_string(), "imported_member".to_string()),
            "page.ts:{line}"
        );
        let entry = response_entry("page.ts", line);
        assert_ne!(
            root_reason(entry),
            Some(REASON),
            "page.ts:{line}: {entry:#}"
        );
        let anchor = format!("web/src/page.ts:{line}");
        assert!(
            queued()
                .iter()
                .all(|(_, at, reason)| !(at == &anchor && reason == REASON)),
            "page.ts:{line} is not queued as a wrapper's own value: {:#?}",
            queued()
        );
    }
}
