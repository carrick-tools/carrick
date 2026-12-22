//! `carrick __tsq <repo root>`: the compiler tools, one JSON line in and one
//! out, on an invented two-file project (`tests/fixtures/tsq`) with an
//! imported constant, an import through a declared alias, and an import
//! through an alias no configuration declares.

use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};

use serde_json::{Value, json};

fn manifest_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

/// Whether the built sidecar is there. A local run without the build skips;
/// in CI a missing build fails, so a green tick means the test ran.
fn sidecar_built() -> bool {
    let built = manifest_dir()
        .join("src/sidecar/dist/engine/dist/src/tsq-main.js")
        .exists();
    assert!(
        built || std::env::var("CI").is_err(),
        "the built sidecar is missing in CI (cd src/sidecar && npm run build)"
    );
    if !built {
        eprintln!("Skipping: sidecar not built (cd src/sidecar && npm run build)");
    }
    built
}

/// Send each request as a line and read one answer line per request.
fn ask(requests: &[Value]) -> Vec<Value> {
    let mut child = Command::new(env!("CARGO_BIN_EXE_carrick"))
        .arg("__tsq")
        .arg(manifest_dir().join("tests/fixtures/tsq"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .expect("carrick starts");
    let mut stdin = child.stdin.take().unwrap();
    for request in requests {
        writeln!(stdin, "{request}").unwrap();
    }
    drop(stdin);
    let out = child.wait_with_output().unwrap();
    assert!(out.status.success(), "exit {:?}", out.status);
    String::from_utf8(out.stdout)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}

#[test]
fn tsq_answers_definition_type_and_not_resolved() {
    if !sidecar_built() {
        return;
    }
    let answers = ask(&[
        json!({"op": "def", "file": "src/client.ts", "quote": "API_BASE", "occurrence": 2}),
        json!({"op": "type", "file": "src/client.ts", "quote": "API_BASE", "occurrence": 2}),
        json!({"op": "def", "file": "src/client.ts", "quote": "ghostBase", "occurrence": 2}),
    ]);
    assert_eq!(answers.len(), 3);
    assert_eq!(answers[0]["ok"], true);
    assert!(
        answers[0]["text"]
            .as_str()
            .unwrap()
            .contains("src/config.ts:1")
    );
    assert!(
        answers[1]["text"]
            .as_str()
            .unwrap()
            .contains("\"https://api.example.test/v1\"")
    );
    assert_eq!(answers[2]["ok"], false);
    assert_eq!(answers[2]["status"], "not_resolved");
    assert_eq!(
        answers[2]["reason"],
        "import not resolved by the project's compiler configuration"
    );
}
