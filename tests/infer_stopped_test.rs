//! An infer request the compiler stopped twice on (carrick#5770).
//!
//! The engine answers such a request with an error frame marked
//! `code: "compiler_stopped"`. The type stage reads the mark, never the
//! words: the infer rows lose their types and are noted as stopped, so their
//! final reason says so, and the bundle's explicit types stay. An error frame
//! with no mark is read as it was before the mark: the rows go untyped with
//! the frame's errors and nothing is noted.
//!
//! These drive a stand-in engine (a few lines of Node speaking the stdout
//! protocol), as `sidecar_operation_timeout_test.rs` does. They need `node`
//! on PATH and nothing else.

use carrick::services::type_sidecar::{
    InferKind, InferRequestItem, SidecarError, SymbolRequest, TypeResolutionResult, TypeSidecar,
};
use std::time::Duration;

/// Whether these tests can run at all: a skip in CI would read as a pass.
fn node_available() -> bool {
    let available = std::process::Command::new("node")
        .arg("--version")
        .output()
        .is_ok();
    assert!(
        available || std::env::var("CI").is_err(),
        "node is not on PATH in CI, so these tests would silently not run"
    );
    available
}

/// The stand-in engine: `init` is ready, `bundle` defines the explicit alias,
/// and `infer` answers with an error frame whose extra members are `infer_frame`.
fn stand_in(infer_frame: &str) -> String {
    format!(
        r#"
const readline = require('readline');
const write = (frame) => process.stdout.write(JSON.stringify(frame) + '\n');
readline.createInterface({{ input: process.stdin, terminal: false }}).on('line', (line) => {{
  const request = JSON.parse(line);
  const request_id = request.request_id;
  if (request.action === 'shutdown') process.exit(0);
  if (request.action === 'init') return write({{ request_id, status: 'ready' }});
  if (request.action === 'bundle') {{
    return write({{
      request_id,
      status: 'success',
      dts_content: 'export interface Explicit_Response {{\n  id: string;\n}}\n',
      manifest: [],
      symbol_failures: [],
    }});
  }}
  if (request.action === 'infer') {{
    return write({{ request_id, status: 'error', errors: ['the compiler stopped twice on this request: it exited'], {infer_frame} }});
  }}
  write({{ request_id, status: 'error', errors: ['not asked of this stand-in: ' + request.action] }});
}});
"#
    )
}

fn infer_item(alias: &str) -> InferRequestItem {
    InferRequestItem {
        member: None,
        result: None,
        file_path: "src/a.ts".to_string(),
        line_number: 1,
        span_start: None,
        span_end: None,
        expression_text: None,
        expression_line: None,
        infer_kind: InferKind::ResponseBody,
        alias: Some(alias.to_string()),
        param_name: None,
        route_path: None,
        at_registration: false,
        result_unanswered: false,
        through_call: None,
        handler_lines: None,
        place: None,
    }
}

/// Resolve one explicit and two inferred aliases against a stand-in whose
/// infer frame carries `infer_frame`.
fn resolve(infer_frame: &str) -> Result<TypeResolutionResult, SidecarError> {
    let dir = tempfile::tempdir().expect("temp dir");
    let script = dir.path().join("stand-in-engine.cjs");
    std::fs::write(&script, stand_in(infer_frame)).expect("write the stand-in");
    let sidecar = TypeSidecar::spawn(&script)
        .expect("spawn the stand-in")
        .with_operation_timeout(Duration::from_secs(20));
    sidecar.set_scan_root(dir.path());
    sidecar.start_init(dir.path(), None);
    sidecar
        .wait_ready(Duration::from_secs(20))
        .expect("the stand-in answers init");
    let explicit = [SymbolRequest {
        symbol_name: "Order".to_string(),
        source_file: "src/types.ts".to_string(),
        alias: Some("Explicit_Response".to_string()),
        array_depth: None,
        payload_borrow_witness: false,
        consumer_response: false,
    }];
    let infer = [
        infer_item("Inferred_Response"),
        infer_item("Other_Response"),
    ];
    sidecar.resolve_all_types(&explicit, &infer, None, None)
}

#[test]
fn a_stopped_infer_request_notes_its_aliases_and_keeps_the_bundle() {
    if !node_available() {
        return;
    }
    let result = resolve("code: 'compiler_stopped'").expect("the stage goes on past a stop");
    assert_eq!(
        result
            .infer_stopped
            .iter()
            .map(String::as_str)
            .collect::<Vec<_>>(),
        ["Inferred_Response", "Other_Response"]
    );
    assert!(result.inferred_types.is_empty());
    let dts = result.dts_content.expect("the bundle's declarations");
    assert!(
        dts.contains("export interface Explicit_Response"),
        "the explicit type stays:\n{dts}"
    );
    assert!(
        result
            .errors
            .iter()
            .any(|e| e.starts_with("Compiler stopped:")),
        "{:?}",
        result.errors
    );
}

/// Pinned: an error frame with no mark is read as before it, by the mark and
/// never by its words, though they say the compiler stopped.
#[test]
fn an_unmarked_infer_error_frame_is_read_as_before() {
    if !node_available() {
        return;
    }
    let result = resolve("note: 'no mark'").expect("an unmarked frame is no error");
    assert!(result.infer_stopped.is_empty());
    assert!(result.inferred_types.is_empty());
    assert_eq!(
        result.errors,
        ["the compiler stopped twice on this request: it exited"]
    );
    let dts = result.dts_content.expect("the bundle's declarations");
    assert!(dts.contains("export interface Explicit_Response"), "{dts}");
}

/// carrick#5782: the body asks of caller rows go through the same engine. A
/// stopped ask keeps every row (kept and noted as stopped); an unmarked frame
/// keeps none, as before.
fn read_body_asks(infer_frame: &str) -> carrick::services::type_sidecar::BodyAskReads {
    let dir = tempfile::tempdir().expect("temp dir");
    let script = dir.path().join("stand-in-engine.cjs");
    std::fs::write(&script, stand_in(infer_frame)).expect("write the stand-in");
    let sidecar = TypeSidecar::spawn(&script)
        .expect("spawn the stand-in")
        .with_operation_timeout(Duration::from_secs(20));
    sidecar.set_scan_root(dir.path());
    sidecar.start_init(dir.path(), None);
    sidecar
        .wait_ready(Duration::from_secs(20))
        .expect("the stand-in answers init");
    let asks = [infer_item("Caller_Response"), infer_item("Other_Response")];
    carrick::services::type_sidecar::read_body_asks(&sidecar, &asks, None)
}

#[test]
fn a_stopped_body_ask_keeps_its_rows_noted_as_stopped() {
    if !node_available() {
        return;
    }
    let reads = read_body_asks("code: 'compiler_stopped'");
    let both: std::collections::BTreeSet<String> = ["Caller_Response", "Other_Response"]
        .into_iter()
        .map(String::from)
        .collect();
    assert_eq!(reads.kept, both);
    assert_eq!(reads.stopped, both);
}

#[test]
fn an_unmarked_body_ask_error_frame_keeps_no_row() {
    if !node_available() {
        return;
    }
    let reads = read_body_asks("note: 'no mark'");
    assert!(
        reads.kept.is_empty() && reads.stopped.is_empty(),
        "{reads:?}"
    );
}
