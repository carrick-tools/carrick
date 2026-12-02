//! A request whose URL opens with a literal origin and holds a path parameter
//! is stated where the parameter is filled, as a relative or env-based URL
//! is (carrick#5312).
//!
//! `ledger-api.ts` builds `${LEDGER_BASE_URL}${path}` from an origin imported
//! from another module and sends it from a closure handed to a retry helper,
//! through a second wrapper. Its callers pass a path with a whole-segment
//! parameter, and `journal.service.ts` calls them from a runner callback. The
//! row is the wrapper call that writes the path, with the origin kept in
//! front. No possible call is left at the callback lines. `inline-origin.ts`
//! writes the origin at the call itself. A parameter right after the origin
//! (`https://h/${id}`) still states no route. `env-base.ts` is the control: an
//! env base renders as before.
//!
//! A literal origin's row fills only a site nothing else states (carrick#5318
//! review). `user-client.ts` (a service-name host) and `prod-client.ts` (a
//! dotted host only its own network resolves) hold the model's bare path in
//! the cassette: that row stays, and pairs as it did. `collection-client.ts`
//! reads a loopback origin through two helpers, and its caller passes a
//! literal for a path parameter: the caller's row keeps that literal, and
//! pairs with one route, not with every route under `/api/:shop`.
//! `records-client.ts` is the same chain from a dotted internal host: the
//! same-file wrapper's rows stand.
//!
//! Drives the real scanner binary on `.`, as the Action runs it, over a
//! committed copy of `tests/fixtures/literal-origin-requests/repo` (one root
//! service), offline, with the fixture's store answer replayed.
//!
//! Protocol: HTTP. The render is shared by every request a summary states,
//! but message names never take a placeholder (`is_message_template`).

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::Command;

fn fixture_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/literal-origin-requests")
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

/// What one scan wrote: every row, the model's included, as
/// `file -> {(line, method, path)}`, the source of each as
/// `(file, line) -> source`, and possible calls as
/// `file -> {(line, slot, reason)}`.
#[derive(Clone)]
struct Scan {
    rows: BTreeMap<String, BTreeSet<(u64, String, String)>>,
    sources: BTreeMap<(String, u64), BTreeSet<String>>,
    leads: BTreeMap<String, BTreeSet<(u64, String, String)>>,
}

/// The fixture is scanned once per run.
fn scan() -> Scan {
    static SCAN: std::sync::OnceLock<Scan> = std::sync::OnceLock::new();
    SCAN.get_or_init(scan_once).clone()
}

fn scan_once() -> Scan {
    let tmp = tempfile::tempdir().expect("temp dir");
    let repo = tmp.path().join("workspace");
    copy_dir(&fixture_dir().join("repo"), &repo);
    run_git(&repo, &["init", "-q"]);
    run_git(&repo, &["add", "-A", "-f"]);
    run_git(&repo, &["commit", "-q", "-m", "init"]);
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
            format!("{}/", repo.join("__llm__").display()),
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
    let mut rows: BTreeMap<String, BTreeSet<(u64, String, String)>> = BTreeMap::new();
    let mut sources: BTreeMap<(String, u64), BTreeSet<String>> = BTreeMap::new();
    let mut leads: BTreeMap<String, BTreeSet<(u64, String, String)>> = BTreeMap::new();
    let mut blobs = 0;
    for entry in std::fs::read_dir(&storage).expect("the store reads") {
        let path = entry.expect("dir entry").path();
        if path.extension().is_none_or(|ext| ext != "json") {
            continue;
        }
        blobs += 1;
        let blob: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        for row in blob["calls"].as_array().into_iter().flatten() {
            let file = row["file_path"].as_str().unwrap_or_default();
            let (file, line) = file.rsplit_once(':').expect("a row names file:line");
            let line: u64 = line.parse().expect("a line");
            sources.entry((file.to_string(), line)).or_default().insert(
                row["resolution_source"]
                    .as_str()
                    .unwrap_or_default()
                    .to_string(),
            );
            rows.entry(file.to_string()).or_default().insert((
                line,
                row["key"]["method"]
                    .as_str()
                    .unwrap_or_default()
                    .to_string(),
                row["key"]["path"].as_str().unwrap_or_default().to_string(),
            ));
        }
        for lead in blob["possible_calls"].as_array().into_iter().flatten() {
            leads
                .entry(lead["file_path"].as_str().unwrap().to_string())
                .or_default()
                .insert((
                    lead["line_number"].as_u64().unwrap(),
                    lead["unread"]["slot"].as_str().unwrap().to_string(),
                    lead["unread"]["reason"].as_str().unwrap().to_string(),
                ));
        }
    }
    assert_eq!(blobs, 1, "the scan stored one blob");
    Scan {
        rows,
        sources,
        leads,
    }
}

fn set<const N: usize>(items: [(u64, &str, &str); N]) -> BTreeSet<(u64, String, String)> {
    items
        .into_iter()
        .map(|(line, a, b)| (line, a.to_string(), b.to_string()))
        .collect()
}

#[test]
fn a_literal_origin_with_a_path_parameter_is_stated_where_the_parameter_is_filled() {
    let scan = scan();
    let rows_in = |file: &str| scan.rows.get(file).cloned().unwrap_or_default();
    let leads_in = |file: &str| scan.leads.get(file).cloned().unwrap_or_default();

    assert_eq!(
        rows_in("src/ledger-api.ts"),
        set([
            (
                16,
                "POST",
                "https://ledger.example.com/api/v1/${book}/journals"
            ),
            (
                19,
                "POST",
                "https://ledger.example.com/api/v1/${book}/accounts"
            ),
        ]),
        "the wrapper calls that write the path state the request"
    );
    assert_eq!(
        leads_in("src/journal.service.ts"),
        BTreeSet::new(),
        "the runner callbacks are no longer where the walk stops"
    );
    assert_eq!(
        rows_in("src/inline-origin.ts"),
        set([(
            2,
            "POST",
            "https://books.example.com/api/v1/${book}/entries"
        )]),
    );
    assert_eq!(
        leads_in("src/inline-origin.ts"),
        set([(3, "path", "name_never_bound")]),
        "a parameter right after the origin states no route"
    );
    assert_eq!(
        rows_in("src/env-base.ts"),
        set([(
            8,
            "POST",
            "${process.env.REPORTS_URL}/api/v1/${report}/summary"
        )]),
        "an env base renders as it did"
    );
}

/// The routes a sibling service serves, for the pairing checks below.
const ROUTES: [&str; 4] = [
    "/users/:id",
    "/api/:shop/orders/:id",
    "/api/:shop/order-lines",
    "/api/:shop/invoices",
];

/// What each row of `file` pairs with in [`ROUTES`], by line, as the
/// matcher reports a pair (`carrick_match::reportable_agreement`) on the key
/// the scan stored.
fn pairs_in(scan: &Scan, file: &str) -> BTreeMap<u64, BTreeSet<String>> {
    let mut pairs: BTreeMap<u64, BTreeSet<String>> = BTreeMap::new();
    for (line, _, path) in scan.rows.get(file).into_iter().flatten() {
        let paired = pairs.entry(*line).or_default();
        for route in ROUTES {
            if carrick_match::reportable_agreement(route, path).is_some() {
                paired.insert(route.to_string());
            }
        }
    }
    pairs
}

fn paired<const N: usize>(items: [(u64, &[&str]); N]) -> BTreeMap<u64, BTreeSet<String>> {
    items
        .into_iter()
        .map(|(line, routes)| (line, routes.iter().map(|r| r.to_string()).collect()))
        .collect()
}

#[test]
fn the_models_row_at_a_literal_origin_stands_and_keeps_its_pair() {
    let scan = scan();
    // A service-name host, and a dotted host only its own network resolves:
    // the second reads as a third party by its form, so it is the model's
    // row standing, not the host, that keeps the pair.
    for file in ["src/user-client.ts", "src/prod-client.ts"] {
        assert_eq!(
            scan.rows.get(file).cloned().unwrap_or_default(),
            set([(2, "POST", "/users/:id")]),
            "{file}: the model's bare path is the row, not the literal origin"
        );
        assert_eq!(
            scan.sources
                .get(&(file.to_string(), 2))
                .cloned()
                .unwrap_or_default(),
            BTreeSet::from(["model".to_string()]),
            "{file}"
        );
        assert_eq!(
            pairs_in(&scan, file),
            paired([(2, &["/users/:id"])]),
            "{file}"
        );
    }
}

#[test]
fn a_literal_origin_row_never_replaces_another_passs_row() {
    let scan = scan();
    // The collection chain again, from a dotted host only its own network
    // resolves: the same-file wrapper's rows stand, and the caller keeps
    // its literal segment rather than the callee's parameter.
    let rows = scan
        .rows
        .get("src/records-client.ts")
        .cloned()
        .unwrap_or_default();
    let at = |line: u64| -> Vec<String> {
        rows.iter()
            .filter(|(at, _, _)| *at == line)
            .map(|(_, _, path)| path.clone())
            .collect()
    };
    assert_eq!(at(26).len(), 1, "{rows:?}");
    assert!(at(26)[0].contains("/order-lines"), "{rows:?}");
    for line in [19, 24, 26] {
        assert_eq!(
            scan.sources
                .get(&("src/records-client.ts".to_string(), line))
                .cloned()
                .unwrap_or_default(),
            BTreeSet::from(["same_file_wrapper".to_string()]),
            "line {line}"
        );
    }
}

#[test]
fn a_loopback_origin_keeps_the_callers_literal_and_pairs_no_wider() {
    let scan = scan();
    assert_eq!(
        scan.rows
            .get("src/collection-client.ts")
            .cloned()
            .unwrap_or_default(),
        set([
            (19, "GET", "/api/:shop/:collection"),
            (24, "GET", "/api/:shop/orders/:id"),
            (26, "GET", "/api/:shop/order-lines"),
        ]),
    );
    assert_eq!(
        pairs_in(&scan, "src/collection-client.ts"),
        paired([
            (19, &["/api/:shop/order-lines", "/api/:shop/invoices"]),
            (24, &["/api/:shop/orders/:id"]),
            (26, &["/api/:shop/order-lines"]),
        ]),
        "the caller's row pairs with the route its literal names, and no other"
    );
}
