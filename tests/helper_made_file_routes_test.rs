//! A file route whose exported handler is a helper call's result
//! (carrick#5494).
//!
//! Runs the real scanner binary over `tests/fixtures/helper-made-file-routes/`
//! as the action does (path `.`, two services), offline, with the model
//! answers in its `__llm__` and the compiler engine live. Every name in the
//! fixture is invented. The `api` service's route modules export what the
//! project's own helper returns:
//!
//! - `const { action } = makeRoute(opts, cb); export { action };` on one line
//!   (`api.v1.orders.ts`) and over several (`api.v1.tasks.ts`, whose options
//!   carry a function of their own);
//! - `export const loader = makeLoader(opts, cb)` on one line
//!   (`api.v1.items.ts`) and over several (`api.v1.shelves.ts`).
//!
//! Each row's handler is the callback the helper is handed last: the row
//! places its handler there, its response is what the callback returns, and
//! its request is the body the callback is handed, typed by the options' body
//! schema. The controls keep today's reading: a handler declared as a
//! function (`api.v1.plain.ts`), a handler read off the helper's result as a
//! member (`api.v1.member.ts`), a helper handed a name (`api.v1.named.ts`),
//! and one callback behind two exports (`api.v1.both.ts`). The `web` service
//! calls the multi-line route with typed request and response values, and
//! the pair reads compatible.
//!
//! HTTP file routes only. GraphQL, socket, pub/sub and RPC rows are not read
//! by this.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::process::Command;
use std::sync::OnceLock;

fn fixture_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/helper-made-file-routes")
}

/// The fixture scanned once for the whole binary: one blob per service.
fn blobs() -> &'static BTreeMap<String, serde_json::Value> {
    static BLOBS: OnceLock<BTreeMap<String, serde_json::Value>> = OnceLock::new();
    BLOBS.get_or_init(|| {
        let storage = tempfile::tempdir().expect("temp storage dir");
        let cache = tempfile::tempdir().expect("temp cache dir");
        let mut cmd = Command::new(PathBuf::from(env!("CARGO_BIN_EXE_carrick")));
        cmd.arg(".")
            .current_dir(fixture_dir())
            .env("CARRICK_LOCAL_STORAGE_DIR", storage.path())
            .env("CARRICK_LOCAL_STORAGE_ISOLATE", "1")
            .env("CARRICK_CACHE_DIR", cache.path())
            .env("CARRICK_MOCK_ALL", "1")
            .env(
                "CARRICK_MOCK_FIXTURE_DIR",
                format!("{}/__llm__/", fixture_dir().display()),
            )
            .env("CARRICK_SKIP_INTENTS", "1")
            .env("CARRICK_NO_UPDATE_CHECK", "1")
            .env(
                "CARRICK_SIDECAR_DIR",
                PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src/sidecar/dist/engine"),
            );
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
            "CARRICK_NO_MODEL",
            "ACTIONS_ID_TOKEN_REQUEST_URL",
            "ACTIONS_ID_TOKEN_REQUEST_TOKEN",
            // The type layer is under test: a compiler engine that cannot
            // start must fail the scan, not pass as "types unavailable".
            "CARRICK_ALLOW_MISSING_TYPES",
        ] {
            cmd.env_remove(var);
        }
        let output = cmd.output().expect("failed to spawn carrick");
        assert!(
            output.status.success(),
            "scan exited non-zero:\n{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let blobs: BTreeMap<String, serde_json::Value> = std::fs::read_dir(storage.path())
            .expect("storage dir")
            .flatten()
            .map(|entry| entry.path())
            .filter(|path| path.extension().is_some_and(|ext| ext == "json"))
            .filter_map(|path| {
                let blob: serde_json::Value =
                    serde_json::from_slice(&std::fs::read(path).ok()?).ok()?;
                Some((blob["service_name"].as_str()?.to_string(), blob))
            })
            .collect();
        assert_eq!(
            blobs.keys().map(String::as_str).collect::<Vec<_>>(),
            ["api", "web"],
            "every service uploads one blob"
        );
        blobs
    })
}

/// The producer service's blob.
fn blob() -> &'static serde_json::Value {
    &blobs()["api"]
}

/// The mount-graph row for `method path`.
fn route(method: &str, path: &str) -> &'static serde_json::Value {
    blob()["mount_graph"]["endpoints"]
        .as_array()
        .expect("mount_graph.endpoints")
        .iter()
        .find(|row| row["method"] == method && row["full_path"] == path)
        .unwrap_or_else(|| panic!("no row {method} {path}; rows: {}", rows_dump()))
}

fn rows_dump() -> String {
    blob()["mount_graph"]["endpoints"]
        .as_array()
        .map(|rows| {
            rows.iter()
                .map(|row| {
                    format!(
                        "\n  {} {} at {} span {}",
                        row["method"], row["full_path"], row["file_location"], row["handler_span"]
                    )
                })
                .collect()
        })
        .unwrap_or_default()
}

fn handler_lines(method: &str, path: &str) -> Option<(u64, u64)> {
    let span = &route(method, path)["handler_span"];
    Some((span["start_line"].as_u64()?, span["end_line"].as_u64()?))
}

/// The producer entry of `kind` for `method path`: its state and printed type.
fn producer_type(method: &str, path: &str, kind: &str) -> (String, String) {
    let entry = blob()["type_manifest"]
        .as_array()
        .expect("type_manifest")
        .iter()
        .find(|entry| {
            entry["role"] == "producer"
                && entry["type_kind"] == kind
                && entry["method"] == method
                && entry["path"] == path
        })
        .unwrap_or_else(|| panic!("no producer {kind} entry for {method} {path}"));
    (
        entry["type_state"].as_str().unwrap_or_default().to_string(),
        collapse(entry["expanded_definition"].as_str().unwrap_or_default()),
    )
}

fn collapse(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[test]
fn a_typed_consumer_of_a_helper_made_route_reads_compatible() {
    let rows: Vec<&serde_json::Value> = blobs()["web"]["compat_verdicts"]
        .as_array()
        .expect("the call is type-checked, so a verdict row is stored")
        .iter()
        .filter(|row| row["producer_key"] == "http|POST|/api/v1/tasks")
        .collect();
    assert_eq!(rows.len(), 1, "one verdict row for the call: {rows:#?}");
    for side in ["request", "response"] {
        assert_eq!(
            rows[0][side]["verdict"], "compatible",
            "{side}: {:#}",
            rows[0]
        );
    }
}

#[test]
fn other_route_forms_keep_their_types() {
    // A handler declared as a function.
    assert_eq!(
        producer_type("POST", "/api/v1/plain", "response"),
        ("implicit".into(), "{ done: true; note: string; }".into())
    );
    assert_eq!(
        producer_type("POST", "/api/v1/plain", "request"),
        ("explicit".into(), "{ note: string; }".into())
    );
    // A member of the helper's result and a helper handed a name state no
    // type at the export line.
    for path in ["/api/v1/member", "/api/v1/named"] {
        for kind in ["request", "response"] {
            assert_eq!(
                producer_type("POST", path, kind).0,
                "unknown",
                "POST {path} {kind}"
            );
        }
    }
    // One callback behind two exports keeps its reading at the export line.
    for method in ["GET", "POST"] {
        assert_eq!(
            producer_type(method, "/api/v1/both", "response"),
            ("implicit".into(), "{ pong: true; }".into()),
            "{method} /api/v1/both"
        );
    }
}

#[test]
fn a_helper_made_route_places_its_handler_at_the_callback() {
    for (method, path, lines) in [
        ("POST", "/api/v1/orders", (6, 6)),
        ("POST", "/api/v1/tasks", (13, 16)),
        ("GET", "/api/v1/items", (6, 6)),
        ("GET", "/api/v1/shelves", (10, 13)),
    ] {
        assert_eq!(
            handler_lines(method, path),
            Some(lines),
            "{method} {path}; rows: {}",
            rows_dump()
        );
    }
}

#[test]
fn other_route_forms_keep_their_handler_placement() {
    // A handler declared as a function is placed at the function.
    assert_eq!(handler_lines("POST", "/api/v1/plain"), Some((6, 9)));
    // A member of the helper's result, a helper handed a name, and one
    // callback behind two exports name no callback for the export.
    for (method, path) in [
        ("POST", "/api/v1/member"),
        ("POST", "/api/v1/named"),
        ("POST", "/api/v1/both"),
        ("GET", "/api/v1/both"),
    ] {
        assert_eq!(handler_lines(method, path), None, "{method} {path}");
    }
}

#[test]
fn a_helper_made_route_reads_its_response_from_the_callback() {
    for (method, path, members) in [
        // A literal the callback sends prints as that literal, as it does
        // for a handler declared as a function.
        ("POST", "/api/v1/orders", &["ok: true", "id: string"][..]),
        (
            "POST",
            "/api/v1/tasks",
            &["taskId: string", "queued: boolean"][..],
        ),
        (
            "GET",
            "/api/v1/items",
            &["sku: string", "price: number"][..],
        ),
        (
            "GET",
            "/api/v1/shelves",
            &["shelfId: string", "capacity: number"][..],
        ),
    ] {
        let (state, text) = producer_type(method, path, "response");
        assert!(
            members.iter().all(|member| text.contains(member)),
            "{method} {path} response: {state} {text}"
        );
    }
}

#[test]
fn a_helper_made_route_reads_its_request_from_the_body_schema() {
    for (path, members) in [
        ("/api/v1/orders", &["id: string", "qty: number"][..]),
        ("/api/v1/tasks", &["title: string", "due?: string"][..]),
    ] {
        let (state, text) = producer_type("POST", path, "request");
        assert!(
            members.iter().all(|member| text.contains(member)),
            "POST {path} request: {state} {text}"
        );
    }
}

/// A callback that returns nothing sends no body: its response states no
/// type, never `void`.
#[test]
fn a_callback_that_sends_nothing_states_no_response() {
    let (state, text) = producer_type("GET", "/api/v1/quiet", "response");
    assert_eq!(
        state, "unknown",
        "GET /api/v1/quiet response: {state} {text}"
    );
}

/// A callback handed the platform request states its body where it reads it,
/// whether the helper call opens on the export's line or on the line of a
/// binding exported by name.
#[test]
fn a_helper_made_route_reads_the_body_its_callback_reads() {
    for (path, members) in [
        ("/api/v1/notes", &["note: string", "pinned: boolean"][..]),
        ("/api/v1/pins", &["pinId: string", "order: number"][..]),
    ] {
        let (state, text) = producer_type("POST", path, "request");
        assert!(
            members.iter().all(|member| text.contains(member)),
            "POST {path} request: {state} {text}"
        );
    }
}

/// The `web` consumer entry of `kind` for `POST path`: its state and printed
/// type, or `None` when no entry was written.
fn consumer_type(path: &str, kind: &str) -> Option<(String, String)> {
    let entry = blobs()["web"]["type_manifest"]
        .as_array()
        .expect("type_manifest")
        .iter()
        .find(|entry| {
            entry["role"] == "consumer"
                && entry["type_kind"] == kind
                && entry["method"] == "POST"
                && entry["path"] == path
        })?;
    Some((
        entry["type_state"].as_str().unwrap_or_default().to_string(),
        collapse(entry["expanded_definition"].as_str().unwrap_or_default()),
    ))
}

/// carrick#5495: a call that hands a helper its request options, with no
/// payload the model located, reads its request body from the options'
/// `body`, a serialised body as the value serialised.
#[test]
fn a_body_written_in_a_helpers_options_is_the_request() {
    let (state, text) =
        consumer_type("/api/v1/starts", "request").expect("the call's request entry");
    assert!(
        text.contains("jobKey: string"),
        "POST /api/v1/starts request: {state} {text}"
    );
}

/// Options that write no body, and a body a later spread may overwrite,
/// state no request.
#[test]
fn options_with_no_settled_body_state_no_request() {
    for path in ["/api/v1/pings", "/api/v1/resends"] {
        let read = consumer_type(path, "request");
        assert!(
            read.as_ref().is_none_or(|(state, _)| state == "unknown"),
            "POST {path} request: {read:?}"
        );
    }
}
