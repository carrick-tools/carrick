//! The receiver trace (carrick#2474 R1).
//!
//! Drives the real scanner binary on `.`, as the Action runs it, over a
//! committed copy of `tests/fixtures/receiver-trace/repo` (one root service),
//! offline, with the fixture's store answer replayed as the library store's.
//! The routes only the trace finds reach the blob as the site pass writes
//! route sites.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;

fn fixture_dir(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(name)
}

fn run_git(dir: &Path, args: &[&str]) {
    let status = Command::new("git")
        .args(args)
        .current_dir(dir)
        .env("GIT_AUTHOR_NAME", "carrick-test")
        .env("GIT_AUTHOR_EMAIL", "test@example.com")
        .env("GIT_COMMITTER_NAME", "carrick-test")
        .env("GIT_COMMITTER_EMAIL", "test@example.com")
        // One commit hash for every copy, so two scans' blobs compare.
        .env("GIT_AUTHOR_DATE", "2026-01-01T00:00:00Z")
        .env("GIT_COMMITTER_DATE", "2026-01-01T00:00:00Z")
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

/// Every blob the scan stored, by file name, with the run's own stamps
/// removed.
type Blobs = BTreeMap<String, String>;

/// One offline scan of a committed copy of the fixture.
fn scan() -> Blobs {
    scan_fixture("receiver-trace")
}

/// [`scan`] of the fixture `name`.
fn scan_fixture(name: &str) -> Blobs {
    scan_runs(name, &[], 1).remove(0)
}

/// Each service's fallbacks line, by service name (`(root)` for the
/// unnamed one): every count it states.
type Fallbacks = BTreeMap<String, BTreeMap<String, serde_json::Value>>;

/// [`scan_fixture`], with the fallbacks lines the scan states to a parent
/// that reads them (`CARRICK_PROGRESS=1`).
fn scan_fixture_reading(name: &str) -> (Blobs, Fallbacks) {
    scan_runs_reading(name, &[], 1, true).remove(0)
}

/// [`scan_fixture`], and the run log the scan left (its `home` is the
/// scan's own): the counts the scan states about itself.
fn scan_fixture_logged(name: &str) -> (Blobs, String) {
    let tmp = tempfile::tempdir().expect("temp dir");
    let repo = tmp.path().join("workspace");
    copy_dir(&fixture_dir(name).join("repo"), &repo);
    run_git(&repo, &["init", "-q"]);
    run_git(&repo, &["add", "-A"]);
    run_git(&repo, &["commit", "-q", "-m", "init"]);
    let storage = tmp.path().join("storage");
    std::fs::create_dir_all(&storage).unwrap();
    let home = tmp.path().join("home");
    let mut cmd = scan_cmd(name, tmp.path(), &repo, &storage, &home);
    cmd.env("CARRICK_LOCAL_STORAGE_ISOLATE", "1")
        .env_remove("CARRICK_PROGRESS");
    let (blobs, _) = run_scan(&mut cmd, &storage);
    let log = std::fs::read_dir(home.join(".carrick/logs/runs"))
        .map(|logs| {
            logs.map(|log| std::fs::read_to_string(log.unwrap().path()).unwrap_or_default())
                .collect::<String>()
        })
        .unwrap_or_default();
    (blobs, log)
}

/// `runs` scans of one committed copy of the fixture `name`, with `extra`
/// files written into it before the commit, sharing one store and cache:
/// every scan after the first takes the incremental path. The blobs after
/// each scan.
fn scan_runs(name: &str, extra: &[(&str, &str)], runs: usize) -> Vec<Blobs> {
    scan_runs_reading(name, extra, runs, false)
        .into_iter()
        .map(|(blobs, _)| blobs)
        .collect()
}

/// [`scan_runs`], and, with `reading`, each scan's fallbacks lines.
fn scan_runs_reading(
    name: &str,
    extra: &[(&str, &str)],
    runs: usize,
    reading: bool,
) -> Vec<(Blobs, Fallbacks)> {
    let tmp = tempfile::tempdir().expect("temp dir");
    let repo = tmp.path().join("workspace");
    copy_dir(&fixture_dir(name).join("repo"), &repo);
    for (relative, contents) in extra {
        std::fs::write(repo.join(relative), contents).unwrap();
    }
    run_git(&repo, &["init", "-q"]);
    run_git(&repo, &["add", "-A"]);
    run_git(&repo, &["commit", "-q", "-m", "init"]);
    let storage = tmp.path().join("storage");
    std::fs::create_dir_all(&storage).unwrap();
    let home = tmp.path().join("home");
    let mut cmd = scan_cmd(name, tmp.path(), &repo, &storage, &home);
    cmd.env("CARRICK_LOCAL_STORAGE_ISOLATE", "1");
    if reading {
        cmd.env("CARRICK_PROGRESS", "1");
    } else {
        cmd.env_remove("CARRICK_PROGRESS");
    }
    let mut scans = vec![run_scan(&mut cmd, &storage)];
    // A later scan reads the store back, so it finds the first scan's blob.
    cmd.env_remove("CARRICK_LOCAL_STORAGE_ISOLATE");
    scans.extend((1..runs).map(|_| run_scan(&mut cmd, &storage)));
    // Each later scan took the incremental path: its run log says so.
    let incremental = std::fs::read_dir(home.join(".carrick/logs/runs"))
        .map(|logs| {
            logs.filter(|log| {
                std::fs::read_to_string(log.as_ref().unwrap().path())
                    .unwrap_or_default()
                    .contains("Incremental analysis complete")
            })
            .count()
        })
        .unwrap_or_default();
    assert_eq!(incremental, runs - 1, "a re-scan took the cold path");
    scans
}

/// The scanner on `.` in `repo`, offline, with the fixture `name`'s store
/// answer replayed, a store at `storage`, and a home and cache under `tmp`.
fn scan_cmd(name: &str, tmp: &Path, repo: &Path, storage: &Path, home: &Path) -> Command {
    let cassettes = tmp.join("cassettes");
    std::fs::create_dir_all(cassettes.join("library-claims")).unwrap();
    std::fs::copy(
        fixture_dir(name).join("library-claims.json"),
        cassettes.join("library-claims/default.json"),
    )
    .unwrap();
    // A fixture's own reader answers, for files whose routes the mock reader
    // writes no row for (a template path).
    let reader = fixture_dir(name).join("__llm__/analyze-file");
    if reader.is_dir() {
        let to = cassettes.join("analyze-file");
        std::fs::create_dir_all(&to).unwrap();
        for answer in std::fs::read_dir(&reader).unwrap() {
            let answer = answer.unwrap().path();
            std::fs::copy(&answer, to.join(answer.file_name().unwrap())).unwrap();
        }
    }
    std::fs::create_dir_all(home).unwrap();
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_carrick"));
    cmd.arg(".")
        .current_dir(repo)
        .env("CARRICK_LOCAL_STORAGE_DIR", storage)
        .env("CARRICK_CACHE_DIR", tmp.join("cache"))
        .env("HOME", home)
        .env("CARRICK_MOCK_ALL", "1")
        .env(
            "CARRICK_MOCK_FIXTURE_DIR",
            format!("{}/", cassettes.display()),
        )
        .env("CARRICK_SKIP_INTENTS", "1");
    for var in [
        // The retired fact-layer switches (carrick#3283): removed, so the
        // environment cannot mask a scanner that still reads one.
        "CARRICK_SITE_QUESTIONS",
        "CARRICK_POSITION_ROWS",
        "CARRICK_RECEIVER_TRACE",
        "CARRICK_FACT_FILES",
        "CARRICK_SITE_PAYLOADS",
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
    cmd
}

/// One scan by `cmd`, the blobs it left in `storage`, and the fallbacks
/// lines it stated.
fn run_scan(cmd: &mut Command, storage: &Path) -> (Blobs, Fallbacks) {
    let (blobs, fallbacks, _) = run_scan_printing(cmd, storage);
    (blobs, fallbacks)
}

/// [`run_scan`], and what the scan printed.
fn run_scan_printing(cmd: &mut Command, storage: &Path) -> (Blobs, Fallbacks, String) {
    let output = cmd.output().expect("spawn carrick");
    assert!(
        output.status.success(),
        "scan exited non-zero:\n{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let mut blobs = Blobs::new();
    for entry in std::fs::read_dir(storage).expect("the store reads") {
        let path = entry.expect("dir entry").path();
        if path.extension().is_none_or(|ext| ext != "json") {
            continue;
        }
        let mut blob: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        if let Some(object) = blob.as_object_mut() {
            for stamp in [
                "scanner_version",
                "scanner_build",
                "last_updated",
                // Measured, so it differs run to run (carrick#3083).
                "memory_peaks",
            ] {
                object.remove(stamp);
            }
        }
        blobs.insert(
            path.file_name().unwrap().to_string_lossy().into_owned(),
            serde_json::to_string(&blob).unwrap(),
        );
    }
    assert!(!blobs.is_empty(), "the scan stored a blob");
    // The runner keeps the last line each service states.
    let mut fallbacks = Fallbacks::new();
    for line in String::from_utf8_lossy(&output.stderr).lines() {
        let Some(payload) = line.trim_start().strip_prefix("@carrick-fallbacks ") else {
            continue;
        };
        let mut line: BTreeMap<String, serde_json::Value> =
            serde_json::from_str(payload).expect("a fallbacks line is JSON");
        let service = line
            .remove("service")
            .and_then(|service| service.as_str().map(str::to_string))
            .unwrap_or_else(|| "(root)".to_string());
        fallbacks.insert(service, line);
    }
    let printed = format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    (blobs, fallbacks, printed)
}

/// Every possible call the blobs hold, as `file:line member`.
fn possible_calls(blobs: &Blobs) -> Vec<String> {
    let mut out: Vec<String> = blobs
        .values()
        .flat_map(|text| {
            let blob: serde_json::Value = serde_json::from_str(text).unwrap();
            blob["possible_calls"]
                .as_array()
                .cloned()
                .unwrap_or_default()
        })
        .map(|call| {
            format!(
                "{}:{} {}",
                call["file_path"].as_str().unwrap_or_default(),
                call["line_number"],
                call["labelled_end"]["member"].as_str().unwrap_or_default()
            )
        })
        .collect();
    out.sort();
    out
}

/// carrick#2474 R1: the routes only the trace finds (a parameter, a
/// callback's parameter, a field set from a constructor parameter) reach
/// the blob: as rows where the trace serves them from the top (R3 S1),
/// otherwise as route sites with no owner.
#[test]
fn the_receiver_trace_moves_only_what_it_finds() {
    let on = scan();
    assert_eq!(
        possible_calls(&on),
        vec![
            "src/app.ts:19 post".to_string(),
            // The file's other routes have endpoint rows at their lines.
            "src/helpers.ts:47 get".to_string(),
            "src/helpers.ts:61 get".to_string(),
            // `src/app.ts:25`, `src/users.ts:8` and `src/routes.ts:11` are
            // served from the top: the trace writes their rows (carrick#2474
            // R3 S1). The last is a field set from a constructor parameter,
            // read through the `new` that hands it the app (carrick#1670 T3).
        ]
    );
}

/// Every HTTP endpoint row of the blobs' mount graphs, as `file:line METHOD
/// full_path source owner`, and the same of the payload's flat `endpoints`.
fn endpoint_rows(blobs: &Blobs) -> (Vec<String>, Vec<String>) {
    let source = |row: &serde_json::Value| {
        row["resolution_source"]
            .as_str()
            .unwrap_or_default()
            .to_string()
    };
    let mut graph = Vec::new();
    let mut flat = Vec::new();
    for text in blobs.values() {
        let blob: serde_json::Value = serde_json::from_str(text).unwrap();
        for row in blob["mount_graph"]["endpoints"]
            .as_array()
            .cloned()
            .unwrap_or_default()
        {
            graph.push(format!(
                "{} {} {} {} {}",
                row["file_location"].as_str().unwrap_or_default(),
                row["method"].as_str().unwrap_or_default(),
                row["full_path"].as_str().unwrap_or_default(),
                source(&row),
                row["owner"].as_str().unwrap_or_default(),
            ));
        }
        for row in blob["endpoints"].as_array().cloned().unwrap_or_default() {
            if row["key"]["protocol"] != "http" {
                continue;
            }
            flat.push(format!(
                "{} {} {} {}",
                row["file_path"].as_str().unwrap_or_default(),
                row["key"]["method"].as_str().unwrap_or_default(),
                row["key"]["path"].as_str().unwrap_or_default(),
                source(&row),
            ));
        }
    }
    graph.sort();
    flat.sort();
    (graph, flat)
}

/// carrick#2474 R3 S1: every route the trace serves at a full path from the
/// top (the answer key `each_route_is_composed_under_its_scopes_and_mounts`)
/// is a mount-graph row at its line, `library_claim`, and so is the
/// payload's flat row. The mock answer's rows that agree are kept and
/// relabelled; the two read without their plugin prefixes (`items.ts`, the
/// route's own path) take the traced path, keeping their owner (carrick#2474
/// row 4, R5b). No row of the mock answer is removed. A route the trace
/// cannot place (a callback option, a plugin nothing calls, a mount it
/// cannot verify) keeps today's reading, a possible call.
#[test]
fn traced_routes_take_their_composed_paths() {
    // The rows the mock reader states, at their lines and methods.
    let mock = vec![
        "src/index.ts:14 GET /bare model app",
        "src/index.ts:19 GET /health model app",
        "src/items.ts:12 GET /items model app",
        "src/items.ts:8 GET /leaf model app",
    ];
    let on = scan_fixture("receiver-scopes");
    let (graph, flat) = endpoint_rows(&on);
    assert_eq!(
        graph,
        vec![
            "src/admin.ts:8 GET /admin/stats library_claim admin",
            // Built as `web`, exported as `aliased`, mounted at `/api/v1`: the
            // instance is read through the export and both ends are verified.
            "src/aliased.ts:8 GET /api/v1/w library_claim web",
            "src/extra.ts:9 POST /a/pong library_claim shared",
            "src/extra.ts:9 POST /b/pong library_claim shared",
            "src/index.ts:14 GET /bare library_claim app",
            "src/index.ts:19 GET /health library_claim app",
            "src/index.ts:26 GET /in/inline library_claim scoped",
            "src/index.ts:37 GET /v2/x library_claim v2",
            "src/index.ts:38 GET /v3/y library_claim basePath",
            // The trace serves these at `/api/items` and `/api/deep/leaf`;
            // the mock rows state the route's own path with no prefix, so
            // they take the traced path (carrick#2474 row 4, R5b).
            "src/items.ts:12 GET /api/items library_claim app",
            "src/items.ts:8 GET /api/deep/leaf library_claim app",
            "src/reports.ts:9 GET /r/daily library_claim made",
            "src/shared.ts:8 GET /a/ping library_claim shared",
            "src/shared.ts:8 GET /b/ping library_claim shared",
            "src/users.ts:8 GET /v1/users library_claim users",
            "src/users.ts:9 POST /v1/users/:id library_claim users",
        ]
    );
    let flat_of_graph: Vec<String> = {
        let mut rows: Vec<String> = graph
            .iter()
            .map(|row| row.rsplit_once(' ').unwrap().0.to_string())
            .collect();
        rows.sort();
        rows
    };
    assert_eq!(flat, flat_of_graph);
    // Every row the mock reader states is still there, at its line and
    // method.
    for row in &mock {
        let (site, _) = row.rsplit_once(" /").unwrap();
        assert!(
            graph.iter().any(|kept| kept.starts_with(site)),
            "{site} was removed: {graph:#?}"
        );
    }
    assert_eq!(
        possible_calls(&on),
        vec![
            "src/index.ts:46 get",
            "src/options.ts:16 get",
            "src/versioned.ts:10 get",
            "src/versioned.ts:22 get",
            "src/versioned.ts:28 get",
        ]
    );
}

/// carrick#1678 slice A: a verb called on the object a scope member returns
/// (`items.at("/items").get(list)`, the made-up package's `at`) is a route
/// whose path is the scope call's argument, served under the router's
/// mount. The mount graph and the flat endpoints hold each at its line,
/// `library_claim`, owned by the scope call's receiver (`items`, `r` inside
/// the helper), never the scope member (`at`). The chain's later verb, a
/// function-local constant, a `let` written twice and a result handed to a
/// helper add no row.
#[test]
fn routes_on_a_returned_scope_take_their_paths() {
    let on = scan_fixture("receiver-scopes-chain");
    let (graph, flat) = endpoint_rows(&on);
    assert_eq!(
        graph,
        vec![
            "src/items.ts:25 GET /api/items library_claim items",
            "src/items.ts:27 POST /api/multi library_claim items",
            "src/items.ts:32 GET /api/one library_claim items",
            "src/items.ts:37 GET /api/p1 library_claim r",
            "src/items.ts:38 GET /api/p2 library_claim r",
            "src/items.ts:40 GET /api/items/:id library_claim items",
        ]
    );
    let flat_of_graph: Vec<String> = {
        let mut rows: Vec<String> = graph
            .iter()
            .map(|row| row.rsplit_once(' ').unwrap().0.to_string())
            .collect();
        rows.sort();
        rows
    };
    assert_eq!(flat, flat_of_graph);
}

/// carrick#3489 W1: a route registered on a class field that every write in
/// its class sets to one maker's instance is a mount-graph row at its full
/// path, `library_claim`, with no model row and no unread lead at its line;
/// a sub-router held in such a field and mounted under a prefix takes it.
/// A field written twice, or by a class that lets `this` escape, stays read
/// for no instance, as it was.
#[test]
fn routes_on_a_maker_field_take_their_full_paths() {
    let on = scan_fixture("receiver-forms-routes");
    let (graph, flat) = endpoint_rows(&on);
    let at = |site: &str| -> Vec<&String> {
        graph
            .iter()
            .filter(|row| row.starts_with(&format!("{site} ")))
            .collect()
    };
    for (site, want) in [
        (
            "src/ri-class-field.ts:2",
            "src/ri-class-field.ts:2 GET /p/ri-class-field library_claim",
        ),
        (
            "src/s-ctor-assign.ts:2",
            "src/s-ctor-assign.ts:2 GET /p/s-ctor-assign library_claim",
        ),
        (
            "src/s-mount.ts:6",
            "src/s-mount.ts:6 GET /api/p/s-mount library_claim",
        ),
    ] {
        let rows = at(site);
        assert_eq!(rows.len(), 1, "{site}: {graph:#?}");
        assert!(rows[0].starts_with(want), "{site}: {graph:#?}");
        assert!(
            flat.iter().any(|row| row.starts_with(want)),
            "{site}: {flat:#?}"
        );
    }
    let unread = unread_reasons(&on);
    for site in [
        "src/ri-class-field.ts:2",
        "src/s-ctor-assign.ts:2",
        "src/s-mount.ts:6",
    ] {
        assert!(!unread.contains_key(site), "{site}: {unread:#?}");
    }
    // Nothing a field several makers write, or a class that lets `this`
    // leave, is placed at a path.
    for site in ["src/s-twice.ts:2", "src/s-escape.ts:3"] {
        assert!(
            at(site).iter().all(|row| !row.contains("library_claim")),
            "{site}: {graph:#?}"
        );
    }
}

/// carrick#3489 W2: a route registered on a module-scope alias of an
/// instance, or on a key of a module object literal destructured into a
/// `const`, is a mount-graph row at its full path, `library_claim`, with no
/// unread lead at its line. So is one on an alias a function declares once:
/// the receiver is the value resolver's lowering (carrick#3504 S3a).
#[test]
fn routes_on_module_aliases_take_their_full_paths() {
    let on = scan_fixture("receiver-forms-routes");
    let (graph, flat) = endpoint_rows(&on);
    for (site, want) in [
        (
            "src/ri-const-alias.ts:4",
            "src/ri-const-alias.ts:4 GET /p/ri-const-alias library_claim",
        ),
        (
            "src/s-destructured.ts:4",
            "src/s-destructured.ts:4 GET /p/s-destructured library_claim",
        ),
        (
            "src/s-local-alias.ts:3",
            "src/s-local-alias.ts:3 GET /p/s-local-alias library_claim",
        ),
    ] {
        let rows: Vec<&String> = graph
            .iter()
            .filter(|row| row.starts_with(&format!("{site} ")))
            .collect();
        assert_eq!(rows.len(), 1, "{site}: {graph:#?}");
        assert!(rows[0].starts_with(want), "{site}: {graph:#?}");
        assert!(
            flat.iter().any(|row| row.starts_with(want)),
            "{site}: {flat:#?}"
        );
    }
    let unread = unread_reasons(&on);
    for site in [
        "src/ri-const-alias.ts:4",
        "src/s-destructured.ts:4",
        "src/s-local-alias.ts:3",
    ] {
        assert!(!unread.contains_key(site), "{site}: {unread:#?}");
    }
}

/// carrick#3489 W4: a route registered on `this.app` where `app` is a class
/// getter is a mount-graph row at its full path, `library_claim`, with no
/// unread lead at its line: the getter returns a module-scope instance, or
/// builds one.
#[test]
fn a_getter_receiver_route_takes_its_full_path() {
    let on = scan_fixture("receiver-forms-routes");
    let (graph, flat) = endpoint_rows(&on);
    for (site, want) in [
        (
            "src/ri-getter.ts:3",
            "src/ri-getter.ts:3 GET /p/ri-getter library_claim",
        ),
        (
            "src/s-getter-builds.ts:2",
            "src/s-getter-builds.ts:2 GET /p/s-getter-builds library_claim",
        ),
    ] {
        let rows: Vec<&String> = graph
            .iter()
            .filter(|row| row.starts_with(&format!("{site} ")))
            .collect();
        assert_eq!(rows.len(), 1, "{site}: {graph:#?}");
        assert!(rows[0].starts_with(want), "{site}: {graph:#?}");
        assert!(
            flat.iter().any(|row| row.starts_with(want)),
            "{site}: {flat:#?}"
        );
    }
    let unread = unread_reasons(&on);
    for site in ["src/ri-getter.ts:3", "src/s-getter-builds.ts:2"] {
        assert!(!unread.contains_key(site), "{site}: {unread:#?}");
    }
}

/// carrick#3504 S3c: a route registered on the call of an own function that
/// returns a module-scope instance is a mount-graph row at its full path,
/// `library_claim`, with no unread lead at its line.
#[test]
fn a_function_result_receiver_route_takes_its_full_path() {
    let on = scan_fixture("receiver-forms-routes");
    let (graph, flat) = endpoint_rows(&on);
    let site = "src/s-call-result.ts:4";
    let want = "src/s-call-result.ts:4 GET /p/s-call-result library_claim";
    let rows: Vec<&String> = graph
        .iter()
        .filter(|row| row.starts_with(&format!("{site} ")))
        .collect();
    assert_eq!(rows.len(), 1, "{site}: {graph:#?}");
    assert!(rows[0].starts_with(want), "{site}: {graph:#?}");
    assert!(
        flat.iter().any(|row| row.starts_with(want)),
        "{site}: {flat:#?}"
    );
    let unread = unread_reasons(&on);
    assert!(!unread.contains_key(site), "{site}: {unread:#?}");
}

/// Why each possible call's path is unread, as `file:line` to reason. A call
/// whose path is read and whose owner is not is `owner_unknown`.
fn unread_reasons(blobs: &Blobs) -> BTreeMap<String, String> {
    blobs
        .values()
        .flat_map(|text| {
            let blob: serde_json::Value = serde_json::from_str(text).unwrap();
            blob["possible_calls"]
                .as_array()
                .cloned()
                .unwrap_or_default()
        })
        .map(|call| {
            (
                format!(
                    "{}:{}",
                    call["file_path"].as_str().unwrap_or_default(),
                    call["line_number"]
                ),
                call["unread"]["reason"]
                    .as_str()
                    .unwrap_or_default()
                    .to_string(),
            )
        })
        .collect()
}

/// carrick#2662: a registration with a spread argument is a route site like
/// any other once the receiver trace is on. The arguments before the spread
/// read as written (the path is read, so only the owner is unknown, as for a
/// registration with none), and a slot at or after it reads as unread. The
/// registrations are on a local instance, on a parameter, and on a router
/// whose members no declaration verifies for, so only the instance the
/// maker builds names the op.
///
/// Every spread here is at or after the handler slot, so the path slot is
/// read, and each instance is served from the top: the trace writes each
/// one's row at its path (carrick#2474 R3 S1) and no possible call is left.
#[test]
fn a_spread_argument_leaves_the_slots_before_it_read() {
    let on_blobs = scan_fixture("receiver-spread");
    let on = unread_reasons(&on_blobs);
    assert_eq!(on, BTreeMap::new());
    assert_eq!(
        endpoint_rows(&on_blobs).0,
        vec![
            "src/app.ts:20 GET /plain library_claim app",
            "src/app.ts:21 GET /spread library_claim app",
            "src/app.ts:22 POST /const library_claim app",
            "src/app.ts:29 GET /plain library_claim api",
            "src/app.ts:30 GET /spread library_claim api",
            "src/app.ts:31 POST /const library_claim api",
            "src/spread.ts:15 GET /by-id library_claim app",
            "src/spread.ts:16 POST /by-name library_claim app",
        ]
    );
}

/// The `receiver-scopes` service with a `carrick.json` that declares two
/// operations on `GET /health`, a route the trace serves from the top.
const DECLARED_HEALTH: &str = r#"{
  "services": [{ "name": "web", "directory": ".", "tsconfig": "tsconfig.json" }],
  "operations": [{
    "service": "web",
    "route": "GET /health",
    "dispatch": { "location": "body", "field": "op" },
    "operations": [{ "value": "status" }, { "value": "ready" }]
  }]
}
"#;

/// PR #2687 review: a re-scan applies `carrick.json`'s declared operations
/// before the trace writes its routes, a cold scan after. The declared rows
/// keep `declared_operation` either way, so the re-scan's rows are the cold
/// scan's.
#[test]
fn a_rescan_keeps_the_declared_rows_at_a_traced_route() {
    let scans = scan_runs("receiver-scopes", &[("carrick.json", DECLARED_HEALTH)], 2);
    let (cold, _) = endpoint_rows(&scans[0]);
    let (warm, _) = endpoint_rows(&scans[1]);
    let health: Vec<&String> = cold
        .iter()
        .filter(|row| row.starts_with("src/index.ts:19 "))
        .collect();
    assert_eq!(
        health,
        vec![
            "src/index.ts:19 GET /health declared_operation app",
            "src/index.ts:19 GET /health declared_operation app",
        ],
        "{cold:#?}"
    );
    assert_eq!(warm, cold);
}

/// A router whose routes a loop registers from a table: one call, one
/// span, a key per entry.
const LOOP_TABLE: &str = r#"import router, { Reply, Request } from "fixture-router";

function list(_request: Request, reply: Reply): void {
  reply.send("list");
}

function show(_request: Request, reply: Reply): void {
  reply.send("show");
}

const table = {
  "/t/list": list,
  "/t/show": show,
};

const api = router();
for (const [path, handler] of Object.entries(table)) {
  api.get(path, handler);
}
export default api;
"#;

/// carrick#2730: a table's keys share their loop's call span, and each key's
/// record finds its own site by the key. Each key is its own route, written
/// at its handler's line, and no key's path sits at another key's line.
#[test]
fn each_key_of_a_loop_registered_table_is_its_own_route() {
    let blobs = scan_runs("receiver-scopes", &[("src/table.ts", LOOP_TABLE)], 1).remove(0);
    let on: Vec<String> = endpoint_rows(&blobs)
        .0
        .into_iter()
        .filter(|row| row.starts_with("src/table.ts:"))
        .collect();
    let line_of = |name: &str| {
        LOOP_TABLE
            .lines()
            .position(|line| line.starts_with(&format!("function {name}(")))
            .unwrap()
            + 1
    };
    let at = |name: &str, path: &str| {
        on.iter()
            .filter(|row| {
                row.starts_with(&format!(
                    "src/table.ts:{} GET {path} library_claim",
                    line_of(name)
                ))
            })
            .count()
    };
    assert_eq!(at("list", "/t/list"), 1, "{on:#?}");
    assert_eq!(at("show", "/t/show"), 1, "{on:#?}");
    assert_eq!(at("list", "/t/show"), 0, "{on:#?}");
    assert_eq!(at("show", "/t/list"), 0, "{on:#?}");
}

/// carrick#5309: a helper that mounts the router it is handed under the
/// path it is handed serves each caller's router under that caller's path
/// only, never under every caller's path: directly, and behind a router the
/// helper makes per call. A caller whose path is not read leaves its own
/// router with no path and no row. A router the helper names itself is
/// served under every path it is called with. Where one caller reaches the
/// helper through a function of its own, no router is narrowed, as on
/// main (carrick#5322), and each path is written once.
#[test]
fn a_mount_helper_serves_each_callers_router_under_that_callers_path() {
    let blobs = scan_fixture("receiver-mount-pairs");
    let (graph, flat) = endpoint_rows(&blobs);
    assert_eq!(
        graph,
        vec![
            "src/audit.ts:4 GET /v1/audit/entries library_claim auditRouter",
            "src/audit.ts:4 GET /v2/audit/entries library_claim auditRouter",
            "src/invoices.ts:4 GET /invoices/list-invoices library_claim invoiceRouter",
            "src/invoices.ts:7 GET /credits/list-credits library_claim creditRouter",
            "src/orders.ts:4 GET /orders/list-orders library_claim orderRouter",
            "src/payments.ts:4 POST /payments/pay library_claim paymentRouter",
            "src/refunds.ts:4 GET /refunds/list-refunds library_claim refundRouter",
            // Not narrowed, as on main (carrick#5322): each path once.
            "src/shared.ts:6 GET /a/items library_claim sharedRouter",
            "src/shared.ts:6 GET /b/items library_claim sharedRouter",
            "src/shared.ts:6 GET /c/items library_claim sharedRouter",
            "src/shared.ts:9 GET /a/others library_claim otherRouter",
            "src/shared.ts:9 GET /b/others library_claim otherRouter",
            "src/shared.ts:9 GET /c/others library_claim otherRouter",
        ]
    );
    assert_eq!(
        flat,
        graph
            .iter()
            .map(|row| row.rsplit_once(' ').unwrap().0.to_string())
            .collect::<Vec<_>>()
    );
    // The router whose path no reader states is a site with a reason, not a
    // row under the other callers' paths.
    assert_eq!(
        unread_reasons(&blobs),
        BTreeMap::from([(
            "src/invoices.ts:10".to_string(),
            "owner_unknown".to_string()
        )])
    );
}

/// Every HTTP producer manifest entry of the blobs, as `file:line METHOD
/// path kind alias`.
fn producer_manifest(blobs: &Blobs) -> Vec<String> {
    let mut out = Vec::new();
    for text in blobs.values() {
        let blob: serde_json::Value = serde_json::from_str(text).unwrap();
        for entry in blob["type_manifest"]
            .as_array()
            .cloned()
            .unwrap_or_default()
        {
            if entry["role"] != "producer" || entry["protocol"] != "http" {
                continue;
            }
            out.push(format!(
                "{}:{} {} {} {} {}",
                entry["file_path"].as_str().unwrap_or_default(),
                entry["line_number"],
                entry["method"].as_str().unwrap_or_default(),
                entry["path"].as_str().unwrap_or_default(),
                entry["type_kind"].as_str().unwrap_or_default(),
                entry["type_alias"].as_str().unwrap_or_default(),
            ));
        }
    }
    out.sort();
    out
}

/// carrick#2474 R5b: routes whose chains leave their service are served
/// under the scope another service hands them. `receiver-scopes-across` has a
/// routes package whose plugin opens one scope under its own default prefix
/// (`opts.basePrefix ?? '/api/v1'`, read in that package: nothing there calls
/// the plugin) and hands it to `opts.extra`; the main host writes `extra` as
/// a callback that registers the package's admin helper and its own audit
/// routes; two more hosts register the plugin, one with a closed literal and
/// one with a spread no reader states. The routes package also registers its
/// order routes on an app of its own (`standalone.ts`), at the root. The
/// mock answer states each route at its literal path.
///
/// With the trace on, at the join point: the audit rows (in the host's
/// service) and the admin rows (in the routes package) take the scope's
/// prefix, corrected in place (row 4). The orders route is served by three
/// hosts, one of which states no prefix that can be read: under Q5 (ii)
/// (David, 2026-10-23) it takes the path the other two state, and the unread
/// host is counted; the package's own app serves it at `/orders` as well.
/// No host's `basePrefix` value is ever read (2026-10-14
/// ruling 1). Each corrected row's producer manifest entries take its new
/// key and keep their alias. The routes package's documentation rows then
/// fold onto the rows written in its own service. The two documenting the
/// host's audit routes are the host's rows, composed through the scope call
/// the routes package wrote (R5d): the one whose row holds types folds onto
/// it, and the one whose row was added untyped stays, counted, so the
/// documentation's types are not lost.
#[test]
fn routes_across_services_take_the_receiving_scope() {
    let (on, fallbacks) = scan_fixture_reading("receiver-scopes-across");
    let (graph, flat) = endpoint_rows(&on);
    assert_eq!(
        graph,
        vec![
            // Corrected to the scope's path; the documentation of it folds
            // onto it in its own service.
            "packages/routes/src/admin.ts:5 GET /api/v1/admin/users descriptor_route app",
            // Added: no row stood there. With no type anchor this scan, the
            // documentation of the same operation folds onto it (carrick#2742)
            // and its manifest entries stay at the documentation's site: one
            // row, typed by the documentation.
            "packages/routes/src/admin.ts:6 POST /api/v1/admin/users descriptor_route app",
            // The host's audit routes are documented here, in another
            // service (carrick#2474 R5d): `audit.ts:6` holds types and takes
            // the documentation's place, `audit.ts:7` was added untyped and
            // the documentation of it stays.
            "packages/routes/src/docs.ts:28 GET /api/v1/audit/events/{id} descriptor_route __route_descriptor__",
            // Q5 (ii): the path two hosts state; the third is counted. Its
            // documentation (`docs.ts:4`) folds onto the added row.
            "packages/routes/src/orders.ts:4 GET /api/v1/orders descriptor_route app",
            // The package's own app serves the same routes at its root
            // (PR #2734 review): that chain stays in the service, and its
            // path stands beside the hosts'.
            "packages/routes/src/orders.ts:4 GET /orders library_claim app",
            "packages/server/src/audit.ts:6 GET /api/v1/audit/events descriptor_route app",
            "packages/server/src/audit.ts:7 GET /api/v1/audit/events/:id library_claim app",
        ]
    );
    let flat_of_graph: Vec<String> = {
        let mut rows: Vec<String> = graph
            .iter()
            .map(|row| row.rsplit_once(' ').unwrap().0.to_string())
            .collect();
        rows.sort();
        rows
    };
    assert_eq!(flat, flat_of_graph);
    // Ruling 1: no host's own prefix option is ever read.
    for row in graph.iter().chain(&flat) {
        assert!(
            !row.contains("${base}") && !row.contains("api/v1api"),
            "{row}"
        );
    }
    // A corrected row's producer entries take its new key, byte for byte,
    // and keep their alias (the mock answer's: `admin.ts:5` was
    // `GET /admin/users`, `audit.ts:6` `GET /audit/events`); the folded
    // documentation's entries go with it.
    assert_eq!(
        producer_manifest(&on),
        vec![
            "packages/routes/src/admin.ts:5 GET /api/v1/admin/users response Endpoint_decf5c62b6c61845_Response_At436386aec40a3379",
            "packages/routes/src/docs.ts:16 POST /api/v1/admin/users request Endpoint_e6205bbde80997f6_Request_At0138837ffadb39d2",
            "packages/routes/src/docs.ts:16 POST /api/v1/admin/users response Endpoint_f23468c0fbf2a02a_Response_At0138837ffadb39d2",
            "packages/routes/src/docs.ts:28 GET /api/v1/audit/events/{id} response Endpoint_096ab5a590512c13_Response_At811f38cb9a8a62a6",
            "packages/routes/src/docs.ts:4 GET /api/v1/orders response Endpoint_8cc6f21213a20a01_Response_Atc7ccf7294327f4bc",
            "packages/server/src/audit.ts:6 GET /api/v1/audit/events response Endpoint_cf8ea45ffddd4018_Response_Atde8b764d1203983c",
        ]
    );
    // Every manifest entry has a row with its method and path in its own
    // service. A documentation row folded onto an added row keeps its entries
    // at the documentation's own site (carrick#2742), so the join is by
    // key, as the cloud reads it, not by site.
    for entry in producer_manifest(&on) {
        let (_site, rest) = entry.split_once(' ').unwrap();
        let (method, rest) = rest.split_once(' ').unwrap();
        let path = rest.split(' ').next().unwrap();
        assert!(
            graph
                .iter()
                .any(|row| row.split(' ').skip(1).take(2).eq([method, path])),
            "{entry} has no row at its key: {graph:#?}"
        );
    }
    // One operation, one row per service: no method and path twice in the
    // routes service.
    let routes_rows: Vec<String> = graph
        .iter()
        .filter(|row| row.starts_with("packages/routes/"))
        .map(|row| row.split(' ').skip(1).take(2).collect::<Vec<_>>().join(" "))
        .collect();
    let mut seen = routes_rows.clone();
    seen.sort();
    seen.dedup();
    assert_eq!(seen.len(), routes_rows.len(), "{routes_rows:?}");
    let counts = |service: &str| -> Vec<String> {
        fallbacks[service]
            .iter()
            .filter(|(key, _)| key.starts_with("routes_"))
            .map(|(key, count)| format!("{key}={count}"))
            .collect()
    };
    assert_eq!(
        counts("routes"),
        vec![
            "routes_across_added_untyped=3",
            "routes_across_corrected=1",
            "routes_across_unread_host=1",
            // `docs.ts:28`: its handler row was written untyped.
            "routes_documented_across_unfolded=1",
            // The package's own sites end at the plugin's parameter: the
            // reader keeps them inside the service, and the join point
            // writes them.
            "routes_untraced_hole_entry_point=3",
        ]
    );
    assert_eq!(
        counts("server"),
        vec![
            "routes_across_added_untyped=1",
            "routes_across_corrected=1",
            "routes_untraced_hole_callback_option=2",
        ]
    );
    assert_eq!(counts("app"), Vec::<String>::new());
    assert_eq!(counts("demo"), Vec::<String>::new());
}

/// carrick#2588: a routes package that uses its server package only through
/// its types (`import type`, every route registered on an app it is handed,
/// no app built anywhere in the package) is asked the store about that
/// package, as a package imported as a value is. So its route calls reach the
/// labels, end at its plugin's parameter, and take the scope prefix the
/// plugin states (`opts.routePrefix ?? '/api/v1'`) at the join point, where
/// the host registers the plugin on an app the labelled export made. The
/// mock answer states the routes package's row at its bare path
/// (`/widgets`), and the join corrects it in place.
#[test]
fn a_package_used_only_through_its_types_is_asked_and_its_routes_join() {
    let (on, fallbacks) = scan_fixture_reading("receiver-scopes-types-only");
    let (graph, flat) = endpoint_rows(&on);
    assert_eq!(
        graph,
        vec![
            // The mock answer's row, corrected in place: it keeps its owner.
            "packages/routes/src/widgets.ts:4 GET /api/v1/widgets library_claim widgetRoutes",
            // Added: the mock answer states no row there.
            "packages/routes/src/widgets.ts:5 POST /api/v1/widgets/:widgetId/parts library_claim app",
            "packages/server/src/main.ts:7 GET /health library_claim app",
        ]
    );
    let flat_of_graph: Vec<String> = graph
        .iter()
        .map(|row| row.rsplit_once(' ').unwrap().0.to_string())
        .collect();
    assert_eq!(flat, flat_of_graph);
    assert_eq!(
        route_counts(&fallbacks),
        vec![
            "routes routes_across_added_untyped=1",
            "routes routes_across_corrected=1",
            // The package's own sites end at the plugin's parameter: the
            // join point writes them.
            "routes routes_untraced_hole_entry_point=2",
        ]
    );
}

/// carrick#3237: in a package that uses its framework only through types,
/// a route path that writes its first segment before a value the code does
/// not read (`/docs/spec${tail}`, a loop over a parameter's key) keeps the
/// reader's row, counted `unread_own_part`; the path that starts with its
/// value (`${head}health`) is a guessed site and its row is withdrawn. The
/// loop's reader row gives way to the literal registration of the same route
/// (carrick#3236), which the trace corrects instead of copying untyped.
///
/// carrick#2093: the loop over the stated list `KINDS` is read, so the
/// trace serves one route per element at `:14`, under the scope's prefix,
/// and the model's `/widgets/kinds/:kind` row there gives way.
#[test]
fn a_route_path_that_writes_its_first_segment_keeps_the_readers_row() {
    let (on, fallbacks) = scan_fixture_reading("receiver-route-stated-head");
    let (graph, _) = endpoint_rows(&on);
    let family: Vec<&String> = graph
        .iter()
        .filter(|row| row.contains("families.ts"))
        .collect();
    let at_14: Vec<&String> = family
        .iter()
        .copied()
        .filter(|row| row.contains("families.ts:14 "))
        .collect();
    assert_eq!(
        at_14,
        vec![
            "packages/routes/src/families.ts:14 POST /api/v1/widgets/kinds/large library_claim familyRoutes",
            "packages/routes/src/families.ts:14 POST /api/v1/widgets/kinds/small library_claim familyRoutes",
        ],
        "{family:#?}"
    );
    assert!(
        family
            .iter()
            .any(|row| row.contains("families.ts:19 GET /api/v1/docs/spec library_claim")),
        "{family:#?}"
    );
    assert!(
        family.iter().all(|row| !row.contains("families.ts:17 ")),
        "{family:#?}"
    );
    assert!(
        family.iter().all(|row| !row.contains("health")),
        "{family:#?}"
    );
    let counts = route_counts(&fallbacks);
    assert_eq!(
        counts
            .iter()
            .filter(|count| count.starts_with("routes "))
            .cloned()
            .collect::<Vec<String>>(),
        vec![
            // One element row is added beside the other route the trace
            // adds; the other element row replaces the model's `:kind` row.
            "routes routes_across_added_untyped=2",
            "routes routes_across_corrected=2",
            "routes routes_across_replaced=1",
            "routes routes_guessed_withdrawn=1",
            // `:14`'s chains now end at the plugin's parameter, as the
            // package's other routes do.
            "routes routes_untraced_hole_entry_point=4",
            "routes routes_untraced_unread_own_part=1",
        ],
        "{counts:#?}"
    );
    // An incremental re-scan gives the same rows.
    let again = scan_runs("receiver-route-stated-head", &[], 2);
    assert_eq!(endpoint_rows(&again[1]).0, graph);
}

/// carrick#3213: a route path written as a template over a constant another
/// package exports, where that constant is itself a template over exported
/// constants (`${LOGIN_PATH}/:id`, `LOGIN_PATH = `${AUTH_BASE}/login``),
/// keeps its row: the trace reads the whole path as the compiler types it
/// and serves the route there. The bare use of the same constant keeps its
/// row too, as do both uses of a constant this service builds on another
/// package's (`RESET_PATH`). A constant whose template holds a value read
/// at runtime (`STATUS_PATH`) folds to nothing: that site stays guessed and
/// the reader's row there is withdrawn.
#[test]
fn a_route_path_over_a_nested_template_constant_keeps_its_row() {
    let (on, fallbacks) = scan_fixture_reading("receiver-route-nested-template");
    let (graph, _) = endpoint_rows(&on);
    let main: Vec<&String> = graph.iter().filter(|row| row.contains("main.ts")).collect();
    for want in [
        "main.ts:8 GET /auth/login ",
        "main.ts:9 GET /auth/login/:id ",
        "main.ts:10 POST /account/profile/:section ",
        "main.ts:12 GET /auth/reset ",
        "main.ts:13 GET /auth/reset/:token ",
    ] {
        assert!(
            main.iter().any(|row| row.contains(want)),
            "{want}: {main:#?}"
        );
    }
    assert!(
        main.iter().all(|row| !row.contains("main.ts:11 ")),
        "{main:#?}"
    );
    let counts = route_counts(&fallbacks);
    assert!(
        counts
            .iter()
            .any(|count| count.ends_with(" routes_guessed_withdrawn=1")),
        "{counts:#?}"
    );
}

/// carrick#3207: the same tree as the types-only package's, with the host
/// making its app through the server package's `default` export while the
/// store labels `register` on the named export alone. The host's `register`
/// call still records the call-in the routes package's segments join at, so
/// the plugin's routes take the `/api/v1` scope prefix as `library_claim`
/// rows, as they do for a host that imports the named export.
///
/// The reader's answer for `main.ts` is replayed from the fixture's `__llm__/analyze-file/`: the
/// route at the line that writes it, folded onto the library row there. With
/// the mock's own answer instead, the row would land one line low (the mock
/// numbers the line after the source fence as line 1) on the `register`
/// candidate the fact files keep at line 8, beside the library row.
#[test]
fn a_host_made_through_the_other_export_still_joins_the_plugins_routes() {
    let (on, _) = scan_fixture_reading("receiver-scopes-default-export");
    let (graph, _) = endpoint_rows(&on);
    assert_eq!(
        graph,
        vec![
            "packages/routes/src/widgets.ts:4 GET /api/v1/widgets library_claim widgetRoutes",
            "packages/routes/src/widgets.ts:5 POST /api/v1/widgets/:widgetId/parts library_claim app",
            "packages/server/src/main.ts:7 GET /health library_claim app",
        ]
    );
}

/// carrick#3207, the mount-edge gate: a child app and its parent are both
/// made through the server package's `default` export while the store labels
/// the mounting member (`mount`) on the named export alone. The mount edge is
/// still read, so the child's route takes the parent's prefix as a
/// `library_claim` row.
#[test]
fn a_mount_on_an_app_made_through_the_other_export_still_prefixes_the_child() {
    let (on, _) = scan_fixture_reading("receiver-scopes-default-export-mount");
    let (graph, _) = endpoint_rows(&on);
    assert_eq!(
        graph,
        vec![
            "src/index.ts:10 GET /health library_claim app",
            // Without the mount edge the child's route is not read at all.
            "src/index.ts:8 GET /v1/users/list library_claim users",
        ]
    );
}

/// carrick#3207, the adapter-mount gate: the app a procedure router's
/// middleware adapter is mounted on is made through the web package's
/// `default` export while the store labels `use` on the named export alone.
/// The adapter mount is still read, so the router's procedures are served
/// under its prefix.
#[test]
fn an_adapter_mounted_on_an_app_made_through_the_other_export_serves_the_router() {
    let (on, _) = scan_fixture_reading("procedure-router-default-export");
    let (graph, _) = endpoint_rows(&on);
    assert_eq!(
        graph,
        vec!["src/router.ts:4 GET /rpc/ping library_claim appRouter"]
    );
}

/// Each service's `routes_*` counts, as `service key=count`.
fn route_counts(fallbacks: &Fallbacks) -> Vec<String> {
    let mut out = Vec::new();
    for (service, counts) in fallbacks {
        for (key, count) in counts.iter().filter(|(key, _)| key.starts_with("routes_")) {
            out.push(format!("{service} {key}={count}"));
        }
    }
    out.sort();
    out
}

/// carrick#2741: a callback option written as a method (`async extra(scope)
/// {...}`) is the same function an arrow property is, so the scope it is
/// handed is read the same way. The host's graph and counts are those of
/// `routes_across_services_take_the_receiving_scope`'s arrow form.
#[test]
fn a_callback_option_written_as_a_method_is_read_like_an_arrow() {
    let arrow = std::fs::read_to_string(
        fixture_dir("receiver-scopes-across").join("repo/packages/server/src/server.ts"),
    )
    .unwrap();
    let method = arrow.replace(
        "extra: async (scope: App) => {",
        "async extra(scope: App) {",
    );
    assert_ne!(arrow, method, "the fixture no longer states the arrow form");
    let (arrow_blobs, arrow_counts) =
        scan_runs_reading("receiver-scopes-across", &[], 1, true).remove(0);
    let (method_blobs, method_counts) = scan_runs_reading(
        "receiver-scopes-across",
        &[("packages/server/src/server.ts", &method)],
        1,
        true,
    )
    .remove(0);
    assert_eq!(endpoint_rows(&method_blobs), endpoint_rows(&arrow_blobs));
    assert_eq!(route_counts(&method_counts), route_counts(&arrow_counts));
    assert!(
        route_counts(&method_counts)
            .iter()
            .any(|count| count.contains("routes_across_corrected=1")),
        "{:#?}",
        route_counts(&method_counts)
    );
}

/// A host's options holding a method: one states no prefix, one a literal.
const HOOKS: &str = r#"import router, { Reply, Request } from "fixture-router";

function ok(_request: Request, reply: Reply): void {
  reply.send("ok");
}

const app = router();
app.register((scoped) => {
  scoped.get("/hooked", ok);
}, { onReady() {} });
app.register((scoped) => {
  scoped.get("/other", ok);
}, { prefix: "/hk", onReady() {} });
export default app;
"#;

/// carrick#2741: a method in a host's options sets its own key only. With no
/// `prefix` written the scope has none (it used to read as unreadable, so the
/// route stayed untraced), and a literal `prefix` beside it is still read.
#[test]
fn a_method_beside_a_prefix_slot_leaves_the_slot_read() {
    let (blobs, counts) =
        scan_runs_reading("receiver-scopes", &[("src/hooks.ts", HOOKS)], 1, true).remove(0);
    let rows: Vec<String> = endpoint_rows(&blobs)
        .0
        .into_iter()
        .filter(|row| row.starts_with("src/hooks.ts:"))
        .collect();
    assert_eq!(
        rows,
        vec![
            "src/hooks.ts:12 GET /hk/other library_claim scoped",
            "src/hooks.ts:9 GET /hooked library_claim scoped",
        ],
        "{:#?}",
        route_counts(&counts)
    );
    assert!(
        !route_counts(&counts)
            .iter()
            .any(|count| count.contains("unread_prefix")),
        "{:#?}",
        route_counts(&counts)
    );
}

/// A scan flag set for the changed-only tests: the repository's name, and
/// the unprepared tree allowed.
fn named(cmd: &mut Command) -> &mut Command {
    cmd.args(["--repo", "fixture/across"])
        .env("CARRICK_ALLOW_UNPREPARED", "1")
}

/// `receiver-scopes-across` scanned in full at commit A into
/// `<tmp>/storage`, then commit B, which edits only `server`: no other
/// service reads it, so `--changed-only` analyses `server` and carries the
/// rest. The repository and the store.
fn scanned_then_server_edited(tmp: &Path) -> (PathBuf, PathBuf, Blobs) {
    let name = "receiver-scopes-across";
    let repo = tmp.join("workspace");
    copy_dir(&fixture_dir(name).join("repo"), &repo);
    run_git(&repo, &["init", "-q"]);
    run_git(&repo, &["add", "-A"]);
    run_git(&repo, &["commit", "-q", "-m", "init"]);
    let storage = tmp.join("storage");
    std::fs::create_dir_all(&storage).unwrap();
    let mut first = scan_cmd(name, tmp, &repo, &storage, &tmp.join("home-a"));
    named(&mut first).env("CARRICK_LOCAL_STORAGE_ISOLATE", "1");
    let (stored, _) = run_scan(&mut first, &storage);
    let audit = repo.join("packages/server/src/audit.ts");
    let mut source = std::fs::read_to_string(&audit).unwrap();
    source.push_str("\n// A comment: the service changes, its routes do not.\n");
    std::fs::write(&audit, source).unwrap();
    run_git(&repo, &["commit", "-qam", "B: edit server"]);
    (repo, storage, stored)
}

/// A `--changed-only` scan of `repo` into `storage`: the blobs, the
/// fallbacks lines, and the services it printed as carried.
fn scan_changed_only(tmp: &Path, repo: &Path, storage: &Path) -> (Blobs, Fallbacks, Vec<String>) {
    let mut scoped = scan_cmd(
        "receiver-scopes-across",
        tmp,
        repo,
        storage,
        &tmp.join("home-b"),
    );
    named(&mut scoped)
        .arg("--changed-only")
        .env("CARRICK_PROGRESS", "1");
    let (blobs, fallbacks, printed) = run_scan_printing(&mut scoped, storage);
    let mut carried: Vec<String> = printed
        .lines()
        .filter_map(|line| {
            let rest = line.split("scope: ").nth(1)?;
            let (service, verdict) = rest.split_once(' ')?;
            verdict.starts_with("carried").then(|| service.to_string())
        })
        .collect();
    carried.sort();
    (blobs, fallbacks, carried)
}

/// One service's stored blob, by name.
fn blob_of(blobs: &Blobs, service: &str) -> serde_json::Value {
    blobs
        .values()
        .map(|text| serde_json::from_str::<serde_json::Value>(text).unwrap())
        .find(|blob| blob["service_name"] == service)
        .unwrap_or_else(|| panic!("no blob for {service}"))
}

const AUDIT_ROWS: [&str; 2] = [
    "packages/server/src/audit.ts:6 GET /api/v1/audit/events library_claim app",
    "packages/server/src/audit.ts:7 GET /api/v1/audit/events/:id library_claim app",
];

/// carrick#2474 R5c: a service `--changed-only` carries brings the
/// boundaries its stored blob holds, so the service analysed beside it
/// resolves its routes across services as a full scan does. In
/// `receiver-scopes-across` the audit routes (`server`) are served under the
/// scope the routes package's plugin opens and hands to `opts.extra`: the
/// hand-out is recorded in `routes`. A scan that edits only `server` carries
/// `routes`, `app` and `demo`, and must still write `/api/v1/audit/...`,
/// with every row and manifest entry what a full scan of the same commit
/// writes, but one label: the documentation fold across services stands
/// only when both services are written (R5d, #2761).
#[test]
fn a_changed_only_scan_resolves_routes_across_a_carried_service() {
    let tmp = tempfile::tempdir().expect("temp dir");
    let (repo, storage, stored) = scanned_then_server_edited(tmp.path());
    // The routes package stores the callback it hands out.
    let routes_field = blob_of(&stored, "routes")["route_boundaries"].clone();
    assert!(
        routes_field["hand_outs"]
            .as_array()
            .is_some_and(|list| !list.is_empty()),
        "{routes_field:#}"
    );
    let full_storage = tmp.path().join("full-storage");
    copy_dir(&storage, &full_storage);

    let (scoped_blobs, scoped_fallbacks, carried) = scan_changed_only(tmp.path(), &repo, &storage);
    // Only `server` was analysed: a carried service states no fallbacks.
    assert_eq!(carried, ["app", "demo", "routes"]);
    assert_eq!(
        scoped_fallbacks.keys().cloned().collect::<Vec<_>>(),
        ["server"]
    );
    let mut full = scan_cmd(
        "receiver-scopes-across",
        tmp.path(),
        &repo,
        &full_storage,
        &tmp.path().join("home-c"),
    );
    named(&mut full).env_remove("CARRICK_PROGRESS");
    let (full_blobs, _) = run_scan(&mut full, &full_storage);

    let (graph, flat) = endpoint_rows(&scoped_blobs);
    for row in AUDIT_ROWS {
        assert!(graph.iter().any(|have| have == row), "{row}: {graph:#?}");
    }
    // One label differs, and only it (carrick#2474 R5d, #2761): the full
    // scan folds `routes`' documentation of `audit.ts:6` onto it, a fold
    // that stands only when both services are written. Carried, `routes`
    // comes back as stored, without the documentation row, so the
    // re-derived `audit.ts:6` keeps the label its own analysis gives it.
    let (mut full_graph, full_flat) = endpoint_rows(&full_blobs);
    let (scoped_label, full_label) = (
        "packages/server/src/audit.ts:6 GET /api/v1/audit/events library_claim app",
        "packages/server/src/audit.ts:6 GET /api/v1/audit/events descriptor_route app",
    );
    let folded = full_graph
        .iter()
        .position(|row| row == full_label)
        .unwrap_or_else(|| panic!("{full_label}: {full_graph:#?}"));
    full_graph[folded] = scoped_label.to_string();
    let full_flat: Vec<String> = full_flat
        .into_iter()
        .map(|row| {
            if row == "packages/server/src/audit.ts:6 GET /api/v1/audit/events descriptor_route" {
                "packages/server/src/audit.ts:6 GET /api/v1/audit/events library_claim".to_string()
            } else {
                row
            }
        })
        .collect();
    assert_eq!((graph, flat), (full_graph, full_flat));
    assert_eq!(
        producer_manifest(&scoped_blobs),
        producer_manifest(&full_blobs)
    );
    // The carried blob is handed back as it was stored.
    assert_eq!(
        blob_of(&scoped_blobs, "routes")["route_boundaries"],
        routes_field
    );
}

/// A stored blob written before the field existed reads as a service with
/// none, as every carried service was read before: the scan completes, the
/// audit rows keep the path the model stated, and the carried blob is not
/// given a field it was not stored with.
#[test]
fn a_carried_blob_without_boundaries_reads_as_one_with_none() {
    let tmp = tempfile::tempdir().expect("temp dir");
    let (repo, storage, _) = scanned_then_server_edited(tmp.path());
    // The store holds more than one file per service: the blob
    // (`<repo>__routes.json`) and its type-reach object
    // (`<repo>__routes.type-reach.json.gz`, local_dir_storage.rs
    // `type_reach_path`). Directory order is arbitrary, so a name that merely
    // contains "routes" took the gzip file on some runs (carrick#3232). Name
    // the blob exactly and require one.
    let matches: Vec<PathBuf> = std::fs::read_dir(&storage)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| {
            path.file_name()
                .unwrap()
                .to_string_lossy()
                .ends_with("__routes.json")
        })
        .collect();
    assert_eq!(matches.len(), 1, "the routes blob: {matches:#?}");
    let path = matches[0].clone();
    let mut routes: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    assert!(
        routes
            .as_object_mut()
            .unwrap()
            .remove("route_boundaries")
            .is_some()
    );
    std::fs::write(&path, serde_json::to_string(&routes).unwrap()).unwrap();

    let (blobs, _, carried) = scan_changed_only(tmp.path(), &repo, &storage);
    assert_eq!(carried, ["app", "demo", "routes"]);
    let (graph, _) = endpoint_rows(&blobs);
    assert!(
        graph
            .iter()
            .any(|row| row == "packages/server/src/audit.ts:6 GET /audit/events model app"),
        "{graph:#?}"
    );
    assert!(blob_of(&blobs, "routes").get("route_boundaries").is_none());
}

/// carrick#2474 R6c: a procedure router's operations are named by the keys
/// they sit under, and served under each adapter's mount. Every procedure
/// the four adapters serve is a row at its op call's
/// line, at the endpoint the fetch adapter is handed (`/rpc`), under the
/// root the middleware is mounted at (`/`), under the catch-all route the
/// other middleware handles (`/api/rpc/*`), and under the catch-all mount
/// (`/x/(.*)`) without its catch-all: an inline procedure, one a local
/// function returns, a nested router's (imported by name, under an alias
/// and as a default, keys joined with the label's `.`, owned by the name
/// the router is declared under) and the key written after a spread or a
/// computed key. None is written for a key a later spread or computed key
/// may set again, the computed key, the spread's own procedure, the router
/// no adapter serves, or a router the walk stops at (a `let` binding, a
/// destructured one): each is counted, the stops apart from the unserved,
/// and stays a possible call. The member the label states no method for is
/// no site (the verifier refuses a key-named op with no method). The mock
/// answer states no row for a call that writes no path.
#[test]
fn procedure_routes_take_their_key_paths() {
    let (on, fallbacks) = scan_fixture_reading("procedure-router");
    let (graph, flat) = endpoint_rows(&on);
    let served = |file_line: &str, method: &str, key_path: &str, owner: &str| -> Vec<String> {
        ["/api/rpc", "", "/rpc", "/x"]
            .iter()
            .map(|mount| format!("{file_line} {method} {mount}/{key_path} library_claim {owner}"))
            .collect()
    };
    let mut expected: Vec<String> = [
        // A nested router imported under an alias: owned by its own name.
        served(
            "src/accounts.ts:5",
            "GET",
            "accounts.show",
            "accountsRouter",
        ),
        // Written after a computed key, with no spread.
        served(
            "src/computed.ts:10",
            "GET",
            "computed.last",
            "computedRouter",
        ),
        // Returned by a local function, under the key its call sits at.
        served("src/health.ts:5", "GET", "health", "appRouter"),
        // Written after the spread and the computed key.
        served("src/loose.ts:14", "GET", "loose.after", "looseRouter"),
        // A nested router imported by name, its keys joined with `.`.
        served("src/orders.ts:7", "GET", "orders.list", "ordersRouter"),
        // The outermost call of a builder chain.
        served("src/orders.ts:8", "POST", "orders.create", "ordersRouter"),
        // Inline.
        served("src/router.ts:11", "GET", "ping", "appRouter"),
        // A nested router imported as the module's default.
        served("src/users.ts:5", "GET", "users.me", "usersRouter"),
    ]
    .concat();
    expected.sort();
    assert_eq!(graph, expected);
    let flat_of_graph: Vec<String> = {
        let mut rows: Vec<String> = graph
            .iter()
            .map(|row| row.rsplit_once(' ').unwrap().0.to_string())
            .collect();
        rows.sort();
        rows
    };
    assert_eq!(flat, flat_of_graph);
    let counts: Vec<String> = fallbacks["api"]
        .iter()
        .filter(|(key, _)| key.starts_with("routes_"))
        .map(|(key, count)| format!("{key}={count}"))
        .collect();
    assert_eq!(
        counts,
        vec![
            // The two catch-all routes: their label states no method.
            "routes_untraced_method_unstated=2",
            // `kept`, the two computed keys, the spread's `hidden` and
            // `before`, once per adapter.
            "routes_untraced_procedure_unread_key=20",
            // `idle`, and `picked`, below the destructured binding.
            "routes_untraced_procedure_unserved=2",
            // `old`, below the `let` binding, and the destructured binding
            // the walk stops at, once per adapter.
            "routes_untraced_procedure_walk_stopped=8",
        ]
    );
    assert_eq!(
        possible_calls(&on),
        vec![
            "src/computed.ts:8 query",
            "src/computed.ts:9 query",
            "src/legacy.ts:11 query",
            "src/legacy.ts:5 query",
            "src/loose.ts:11 query",
            "src/loose.ts:13 query",
            "src/loose.ts:19 query",
            "src/loose.ts:4 query",
            "src/server.ts:19 all",
            "src/server.ts:9 all",
        ]
    );
}

/// cloud#2743 item 5 (contract amendment 11, S2b-1): a make the store
/// labels `protocol: "graphql"` is a GraphQL server, read by the procedure
/// pass's own mount reader and written to `Decided::graphql_mounts`, which
/// the run log states. In a service with no procedure router (`gql`): a
/// server mounted under `/graphql` is mounted there, and one handed to
/// nothing that mounts it is a mount whose path is unread
/// (`graphql_mount_path_unread`). Beside a procedure router (`mixed`): the
/// server's schema, bound by destructuring, is never walked as a procedure
/// collection, so the walk stops nowhere, and the router's own procedure is
/// served as before. No GraphQL row is written: nothing reads the mounts
/// yet.
#[test]
fn a_graphql_make_is_a_mount_and_never_a_procedure_adapter() {
    let (on, log) = scan_fixture_logged("graphql-mount");
    let mut mounts: Vec<&str> = log
        .lines()
        .filter_map(|line| line.split("graphql_mounts=").nth(1))
        .map(|rest| rest.split(" receiver trace").next().unwrap_or(rest).trim())
        .collect();
    mounts.sort();
    assert_eq!(
        mounts,
        vec![
            "services/gql/src/pathless.ts:9 graphql_mount_path_unread;\
             services/gql/src/server.ts:8 /graphql;\
             services/gql/src/standalone.ts:6 graphql_mount_path_unread",
            "services/mixed/src/server.ts:19 /graphql",
        ],
        "graphql mounts in the run log"
    );
    assert!(
        log.contains("routes served at a full path"),
        "the receiver trace ran"
    );
    assert!(
        !log.contains("procedure_walk_stopped"),
        "a graphql make was walked as a procedure adapter"
    );
    let (graph, _) = endpoint_rows(&on);
    assert_eq!(
        graph,
        vec!["services/mixed/src/kit.ts:6 GET /rpc/ping library_claim appRouter".to_string()]
    );
}

/// cloud#2743 item 5 (S2b-1): a GraphQL server taken by a verified mount
/// member that states no path serves at an endpoint of its own, which the
/// code never writes. The mount stays, with the saved stop
/// `graphql_mount_path_unread`, and its path is never `/`.
#[test]
fn graphql_mount_path_unread() {
    let (_, log) = scan_fixture_logged("graphql-mount");
    let pathless: Vec<&str> = log
        .lines()
        .filter_map(|line| line.split("graphql_mounts=").nth(1))
        .flat_map(|rest| {
            rest.split(" receiver trace")
                .next()
                .unwrap_or(rest)
                .split(';')
        })
        .map(str::trim)
        .filter(|mount| mount.starts_with("services/gql/src/pathless.ts:"))
        .collect();
    assert_eq!(
        pathless,
        vec!["services/gql/src/pathless.ts:9 graphql_mount_path_unread"],
        "a verified graphql mount with no path"
    );
}

/// carrick#3688 (A7): a procedure route no adapter serves is saved with the
/// walk's own reason, not `owner_unknown`: an adapter handed to a call no
/// verified mount reads, one with no prefix and no host call, a router no
/// adapter reaches, a computed key, and a router held in a `let`. Word only:
/// every site stays the possible call it was.
#[test]
fn an_unserved_procedure_is_saved_with_the_walks_reason() {
    let (on, _) = scan_fixture_reading("procedure-router-unserved");
    let reasons = unread_reasons(&on);
    let reasons: Vec<(&str, &str)> = reasons
        .iter()
        .map(|(site, reason)| (site.as_str(), reason.as_str()))
        .collect();
    assert_eq!(
        reasons,
        vec![
            ("src/bare.ts:5", "procedure_unmounted"),
            ("src/computed.ts:10", "procedure_path_unread"),
            ("src/computed.ts:9", "procedure_path_unread"),
            ("src/legacy.ts:7", "reassigned"),
            ("src/mounted.ts:5", "mount_unverified"),
            ("src/orphan.ts:5", "procedure_no_adapter"),
        ]
    );
}

/// carrick#2775: a router mounted by a helper only tests import is served
/// at its production mount alone (`/v1`), not unverified; a router whose
/// only mount is made in an entry only a test imports keeps that mount
/// (`/v2`); a router mounted path-less from a helper a production file also
/// imports stays a possible call.
#[test]
fn a_helper_only_tests_import_does_not_unverify_its_router() {
    let on = scan_fixture("receiver-mount-test-helper");
    let (graph, _) = endpoint_rows(&on);
    assert_eq!(
        graph,
        vec![
            "src/api.ts:8 GET /v1/items library_claim api",
            "src/api.ts:9 POST /v1/items library_claim api",
            "src/edge.ts:8 GET /v2/ping library_claim edge",
        ]
    );
    assert_eq!(possible_calls(&on), vec!["src/jobs.ts:8 get"]);
}

/// Every HTTP call row of the blobs, as `file:line path source`.
fn call_rows(blobs: &Blobs) -> Vec<String> {
    let mut out = Vec::new();
    for text in blobs.values() {
        let blob: serde_json::Value = serde_json::from_str(text).unwrap();
        for row in blob["calls"].as_array().cloned().unwrap_or_default() {
            if row["key"]["protocol"] != "http" {
                continue;
            }
            out.push(format!(
                "{} {} {}",
                row["file_path"].as_str().unwrap_or_default(),
                row["key"]["path"].as_str().unwrap_or_default(),
                row["resolution_source"].as_str().unwrap_or_default(),
            ));
        }
    }
    out.sort();
    out
}

/// carrick#3488: a client made with a base URL and handed to the call
/// through a parameter or a constructor parameter property goes to that
/// base, as one the library-site reader holds does: the instance walk ends
/// at the maker call, and the base is read there. A class nothing in the
/// service constructs keeps its host-free path (no root). A helper handed
/// two clients with different bases states neither: no row.
#[test]
fn client_bases_follow_the_instance_walk() {
    let on = scan_fixture("receiver-forms-client-base");
    let rows = call_rows(&on);
    let at = |file: &str| -> Vec<&str> {
        rows.iter()
            .filter(|row| row.starts_with(&format!("src/{file}:")))
            .map(String::as_str)
            .collect()
    };
    assert_eq!(
        at("m-param.ts"),
        vec!["src/m-param.ts:2 https://m.test/p/m-param request_summary"],
        "{rows:#?}"
    );
    assert_eq!(
        at("m-param-property.ts"),
        vec!["src/m-param-property.ts:2 https://m.test/p/m-param-property request_summary"],
        "{rows:#?}"
    );
    assert_eq!(
        at("m-param-property-di.ts"),
        vec!["src/m-param-property-di.ts:2 /p/m-param-property-di request_summary"],
        "{rows:#?}"
    );
    assert_eq!(at("m-two-bases.ts"), Vec::<&str>::new(), "{rows:#?}");
    // A module `let` the binding table reads (carrick#3489 W5): its
    // initialiser's maker is the one root; the exported setter's parameter
    // is an entry point, which states no base.
    assert_eq!(
        at("m-let.ts"),
        vec!["src/m-let.ts:4 https://m.test/p/m-let request_summary"],
        "{rows:#?}"
    );
    // Sites the reader holds keep their rows.
    for (file, path) in [
        (
            "m-binding.ts",
            "src/m-binding.ts:3 https://m.test/p/m-binding",
        ),
        (
            "m-call-result.ts",
            "src/m-call-result.ts:3 https://m.test/p/m-call-result",
        ),
        (
            "m-field-init.ts",
            "src/m-field-init.ts:2 https://m.test/p/m-field-init",
        ),
        (
            "m-ctor-assign.ts",
            "src/m-ctor-assign.ts:2 https://m.test/p/m-ctor-assign",
        ),
    ] {
        assert_eq!(
            at(file),
            vec![format!("{path} request_summary").as_str()],
            "{rows:#?}"
        );
    }
}

/// carrick#3504 S5a: a client's base is read through the value resolver
/// where no caller fills it. Every form the text reader reads (an enum
/// member, a `let` never written again, a `join`, a choice whose arms agree,
/// an imported `const` at a walk root, an options object held in a `const`)
/// gives the client its base; a base written by a spread after the key, or
/// by anything else in the code the reader cannot read, leaves the site
/// out; an options object with no base key states none (host-free path).
/// Forms that already read keep their rows.
#[test]
fn a_client_base_reads_through_the_resolver() {
    let (on, log) = scan_fixture_logged("client-base-values");
    let rows = call_rows(&on);
    let paths = |file: &str| -> Vec<String> {
        rows.iter()
            .filter(|row| row.starts_with(&format!("src/{file}.ts:")))
            .map(|row| row.split(' ').nth(1).unwrap_or_default().to_string())
            .collect()
    };
    let based = |file: &str| vec![format!("https://m.test/p/{file}")];
    // Already read before S5a (pins).
    for file in [
        "b-lit",
        "b-const",
        "b-const-import",
        "b-template",
        "b-shorthand",
        "b-obj-entry",
        "b-obj-entry-import",
        "b-opts-spread",
        "b-factory-param",
        "b-factory-param-const",
        "b-factory-opts",
        "w-lit",
        "w-const",
    ] {
        assert_eq!(paths(file), based(file), "{file}: {rows:#?}");
    }
    // Gained: the resolver reads the base.
    for file in ["b-enum", "b-let-once", "b-cond-same", "w-const-import"] {
        assert_eq!(paths(file), based(file), "{file}: {rows:#?}");
    }
    // `['https://m.test', 'v1'].join('/')` is the base the code writes.
    assert_eq!(
        paths("b-join"),
        vec!["https://m.test/v1/p/b-join".to_string()],
        "{rows:#?}"
    );
    // Corrected from a host-free path to the base the options object holds.
    for file in ["b-opts-const", "w-opts-const"] {
        assert_eq!(paths(file), based(file), "{file}: {rows:#?}");
    }
    // Corrected from a host-free path to no row: a spread after the key may
    // overwrite it.
    assert_eq!(
        paths("b-opts-spread-after"),
        Vec::<String>::new(),
        "{rows:#?}"
    );
    // An options object the resolver cannot read keeps the path the call
    // writes and is counted (R3): only a spread, an exported object, one
    // handed to more than one maker call. Its row states an unread base
    // (carrick#5825).
    for file in ["b-opts-spread-only", "b-opts-exported", "b-opts-written"] {
        assert_eq!(paths(file), vec![format!("/p/{file}")], "{file}: {rows:#?}");
    }
    assert_eq!(
        paths("b-opts-twice"),
        vec![
            "/p/b-opts-twice".to_string(),
            "/p/b-opts-twice-other".to_string()
        ],
        "{rows:#?}"
    );
    let bases = graph_bases(&on);
    for at in [
        "src/b-opts-spread-only.ts:4 /p/b-opts-spread-only",
        "src/b-opts-exported.ts:4 /p/b-opts-exported",
        "src/b-opts-written.ts:5 /p/b-opts-written",
        "src/b-opts-twice.ts:5 /p/b-opts-twice",
    ] {
        assert_eq!(
            bases.get(at).map(String::as_str),
            Some("injected - -"),
            "{at}: {bases:#?}"
        );
    }
    let unread = log.split("bases_options_unread=").nth(1).map(|rest| {
        rest.chars()
            .take_while(char::is_ascii_digit)
            .collect::<String>()
    });
    assert_eq!(unread.as_deref(), Some("5"), "{log}");
    // A base the code does not state as one text stays out.
    for file in [
        "b-env",
        "b-env-fallback",
        "b-cond-diff",
        "b-let-written",
        "w-env",
        "b-contested",
    ] {
        assert_eq!(paths(file), Vec::<String>::new(), "{file}: {rows:#?}");
    }
    // An options object that states no base key hands the maker none.
    assert_eq!(
        paths("b-opts-const-nobase"),
        vec!["/p/b-opts-const-nobase".to_string()],
        "{rows:#?}"
    );
}

/// Every HTTP call row of the blobs' mount graphs, as `file:line path` to the
/// base it states: `kind written env_var`, `-` for a part it states none of,
/// and `none` for a row with no base.
fn graph_bases(blobs: &Blobs) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    for text in blobs.values() {
        let blob: serde_json::Value = serde_json::from_str(text).unwrap();
        for row in blob["mount_graph"]["data_calls"]
            .as_array()
            .cloned()
            .unwrap_or_default()
        {
            let word = |value: &serde_json::Value| match value.as_str() {
                Some(text) if !text.is_empty() => text.to_string(),
                _ => "-".to_string(),
            };
            let base = match &row["base"] {
                serde_json::Value::Null => "none".to_string(),
                base => format!(
                    "{} {} {}",
                    word(&base["kind"]),
                    word(&base["written"]),
                    word(&base["env_var"])
                ),
            };
            out.insert(
                format!(
                    "{} {}",
                    word(&row["file_location"]),
                    word(&row["canonical_path"])
                ),
                base,
            );
        }
    }
    out
}

/// carrick#5825: a request through a client whose base the code does not
/// state as one text says so, on whichever row states it, and names the
/// environment variable the base reads; it never states a relative base. A
/// client made with no base, or with a literal relative one, stays relative,
/// and so does its request beside an unread one on the same line. Protocols:
/// HTTP clients (the one operation a base is joined to today).
#[test]
fn a_client_whose_base_is_unread_states_no_relative_base() {
    let on = scan_fixture("client-base-unread");
    let bases = graph_bases(&on);
    let vite = "injected ${import.meta.env.VITE_API_URL} VITE_API_URL";
    let process = "injected ${process.env.API_URL} API_URL";
    let relative = "relative - -";
    for (at, want) in [
        ("src/use.ts:3 /p/spread", vite),
        ("src/use.ts:4 /p/spread-imported", vite),
        // The options are an object the resolver does not read.
        ("src/use.ts:5 /p/spread-only", "injected - -"),
        ("src/use.ts:6 /p/imported", "injected - -"),
        ("src/use.ts:7 /p/plain", process),
        ("src/use.ts:8 /p/imported-value", "injected - -"),
        ("src/use.ts:9 /p/fallback", process),
        // Two literals: no one base.
        ("src/use.ts:10 /p/conditional", "injected - -"),
        ("src/use.ts:11 /p/none", relative),
        ("src/use.ts:12 /p/no-key", relative),
        ("src/use.ts:17 /p/no-key-imported", relative),
        ("src/use.ts:18 /p/no-key-options", relative),
        ("src/use.ts:13 /p/relative", relative),
        ("src/use.ts:16 /p/spread", vite),
        ("src/use.ts:16 /p/none", relative),
        // Rows the site pass states itself.
        ("src/direct.ts:4 /p/direct", "injected - -"),
        ("src/direct.ts:7 /p/direct-none", "none"),
        ("src/handed.ts:7 /p/handed", "injected - -"),
    ] {
        assert_eq!(
            bases.get(at).map(String::as_str),
            Some(want),
            "{at}: {bases:#?}"
        );
    }
}

/// carrick#3504 S5b: a walk root's base follows the agreement the reader's
/// makers take. A root whose receiver is written through
/// (`api.defaults.baseURL = u`), or that sits beside an instance the walk
/// could not read inside the code, no longer keeps its base; a root beside an
/// entry point (a caller outside the code) does. Protocols: HTTP clients; a
/// socket or broker URL is not a base joined to a name today (a gap).
#[test]
fn a_walk_roots_base_follows_the_readers_agreement() {
    let on = scan_fixture("client-base-values");
    let rows = call_rows(&on);
    let paths = |file: &str| -> Vec<String> {
        rows.iter()
            .filter(|row| row.starts_with(&format!("src/{file}.ts:")))
            .map(|row| row.split(' ').nth(1).unwrap_or_default().to_string())
            .collect()
    };
    // Corrected from the root's base to no row.
    for file in ["w-contested", "w-root-unread"] {
        assert_eq!(paths(file), Vec::<String>::new(), "{file}: {rows:#?}");
    }
    // An entry point adds nothing: the root's base stands.
    assert_eq!(
        paths("w-entry-hole"),
        vec!["https://m.test/p/w-entry-hole".to_string()],
        "{rows:#?}"
    );
    // Pins: a root nothing writes through keeps its base.
    assert_eq!(
        paths("w-lit"),
        vec!["https://m.test/p/w-lit".to_string()],
        "{rows:#?}"
    );
}

/// carrick#3527 S5: a client made in a field of a class a sibling service
/// declares is read where it is made, so the call that runs it in this
/// service states the client's base. The site stands at this service's call.
#[test]
fn a_client_made_in_a_sibling_wrapper_field_states_its_base() {
    let on = scan_fixture("receiver-forms-client-sibling");
    let rows = call_rows(&on);
    assert!(
        rows.contains(
            &"services/app/src/use.ts:2 https://m.test/p/sib-field request_summary".to_string()
        ),
        "{rows:#?}"
    );
}

/// carrick#4445: where the site pass states the call into a sibling's class
/// as a fact through it, that row is the call's own: it names the client the
/// call is made through and the request it reaches in the sibling, as the
/// row the cross-service pass writes at such a call does. A fact never reads
/// less than the row it stands in for.
#[test]
fn a_fact_through_a_sibling_class_names_its_client_and_request() {
    let on = scan_fixture("receiver-forms-client-sibling");
    let app: serde_json::Value = on
        .iter()
        .find(|(name, _)| name.ends_with("__app.json"))
        .map(|(_, text)| serde_json::from_str(text).unwrap())
        .expect("the app's blob");
    let at = "services/app/src/use.ts:2";
    let graph_rows: Vec<&serde_json::Value> = app["mount_graph"]["data_calls"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|row| row["file_location"] == at)
        .collect();
    let [row] = graph_rows.as_slice() else {
        panic!("one graph row at {at}: {graph_rows:#?}");
    };
    assert_eq!(row["canonical_path"], "https://m.test/p/sib-field", "{row}");
    assert_eq!(row["client"], "f", "{row}");
    assert_eq!(
        row["reaches_request"], "packages/api/src/index.ts:2",
        "{row}"
    );
    let calls: Vec<&serde_json::Value> = app["calls"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|row| row["file_path"] == at)
        .collect();
    let [call] = calls.as_slice() else {
        panic!("one call row at {at}: {calls:#?}");
    };
    assert_eq!(call["handler_name"], "f", "{call}");
}

/// carrick#3044 S1: an HTTP client whose labels carry no `protocol` is
/// judged under the #1564 rules, and a verified op there names the
/// declaration of the member it judged, so every call of that member is a
/// site whatever holds its receiver (a field, a getter, a call result, an
/// alias, a `let`, a parameter, a coalesce). The labels of this fixture state
/// no protocol, as the real store's http clients did before amendment 7.
#[test]
fn client_receivers_in_every_held_form_are_sites() {
    let on = scan_fixture("receiver-forms-client");
    let mut stated: Vec<String> = Vec::new();
    for text in on.values() {
        let blob: serde_json::Value = serde_json::from_str(text).unwrap();
        for row in blob["calls"].as_array().cloned().unwrap_or_default() {
            if row["resolution_source"] == "request_summary" {
                stated.push(
                    row["file_path"]
                        .as_str()
                        .unwrap_or_default()
                        .rsplit_once(':')
                        .map_or_else(
                            || row["file_path"].as_str().unwrap_or_default().to_string(),
                            |(file, _)| file.to_string(),
                        ),
                );
            }
        }
    }
    stated.sort();
    let want: Vec<String> = [
        "m-binding",
        "m-call-result",
        "m-coalesce",
        "m-const-alias",
        "m-ctor-assign",
        "m-destructured",
        "m-entry-alias",
        "m-entry-returned",
        "m-field-init",
        "m-getter",
        "m-let",
        "m-param-property-di",
        "m-param-property",
        "m-param",
        "n-literal",
        "t-call-result-receiver",
        "t-class-field-client",
    ]
    .iter()
    .map(|name| format!("src/{name}.ts"))
    .collect();
    assert_eq!(stated, want);
    // An alias of an object entry, and an entry a function returns, are
    // named by the same row as a member read: no unread lead at their calls.
    let unread = unread_reasons(&on);
    for site in ["src/m-entry-alias.ts:5", "src/m-entry-returned.ts:3"] {
        assert!(!unread.contains_key(site), "{site}: {unread:#?}");
    }
}

/// Each mount-graph row's stored address (`docs/reference/address-chain.md`), by
/// `file:line METHOD full_path`; `null` where the row carries none.
fn endpoint_addresses(blobs: &Blobs) -> BTreeMap<String, serde_json::Value> {
    let mut out = BTreeMap::new();
    for text in blobs.values() {
        let blob: serde_json::Value = serde_json::from_str(text).unwrap();
        for row in blob["mount_graph"]["endpoints"]
            .as_array()
            .cloned()
            .unwrap_or_default()
        {
            out.insert(
                format!(
                    "{} {} {}",
                    row["file_location"].as_str().unwrap_or_default(),
                    row["method"].as_str().unwrap_or_default(),
                    row["full_path"].as_str().unwrap_or_default(),
                ),
                row.get("address")
                    .cloned()
                    .unwrap_or(serde_json::Value::Null),
            );
        }
    }
    out
}

/// Address chain S1 (carrick-cloud#3083): a route the trace serves from the
/// top stores the parts its address is composed of, outermost first, each
/// with the `file:line` that states it. The mount's prefix is a constant
/// another file declares, so it is stored folded, with that file; the route's
/// own path is the last part. A route under a mount whose prefix is set at
/// run time is not served from the top (S1 writes no headless row), so no
/// row there carries an address.
#[test]
fn a_traced_route_stores_the_parts_of_its_address() {
    let on = scan_fixture("address-chain-express");
    let addresses = endpoint_addresses(&on);
    let part = |kind: &str, at: &str, member: &str, piece: serde_json::Value| {
        serde_json::json!({
            "kind": kind,
            "dimension": "path",
            "at": at,
            "member": member,
            "value": { "value": "text", "values": [[piece]] },
            "via": "label",
        })
    };
    assert_eq!(
        addresses.get("src/server.ts:8 GET /api/orders/:id"),
        Some(&serde_json::json!({
            "parts": [
                part(
                    "mount",
                    "src/server.ts:13",
                    "mount",
                    serde_json::json!({ "piece": "folded", "text": "/api", "from": "src/config.ts" }),
                ),
                part(
                    "own",
                    "src/server.ts:8",
                    "get",
                    serde_json::json!({ "piece": "lit", "text": "/orders/:id" }),
                ),
            ],
            "reading": "whole",
        })),
        "{addresses:#?}"
    );
    assert_eq!(
        addresses.get("src/server.ts:10 GET /health"),
        Some(&serde_json::json!({
            "parts": [part(
                "own",
                "src/server.ts:10",
                "get",
                serde_json::json!({ "piece": "lit", "text": "/health" }),
            )],
            "reading": "whole",
        })),
        "{addresses:#?}"
    );
    for (row, address) in &addresses {
        if row.starts_with("src/server.ts:9 ") {
            assert!(address.is_null(), "{row}: {address}");
        }
    }
}

/// Address chain S1 over carrick#3213's fold: a route path written as a
/// template over a constant another package exports
/// (`${LOGIN_PATH}/:id`) stores its own part as the compiler folded it: the
/// constant's text, `folded` from the file in the other package that
/// declares it, then the text the call writes.
#[test]
fn a_route_path_over_another_packages_constant_stores_where_it_is_declared() {
    let on = scan_fixture("receiver-route-nested-template");
    let addresses = endpoint_addresses(&on);
    let (row, address) = addresses
        .iter()
        .find(|(row, _)| row.ends_with("main.ts:9 GET /auth/login/:id"))
        .unwrap_or_else(|| panic!("{addresses:#?}"));
    let own = address["parts"]
        .as_array()
        .and_then(|parts| parts.last())
        .unwrap_or_else(|| panic!("{row}: {address}"));
    assert_eq!(own["kind"], "own", "{row}: {address}");
    assert_eq!(
        own["value"]["values"],
        serde_json::json!([[
            { "piece": "folded", "text": "/auth/login", "from": "packages/paths/src/index.ts" },
            { "piece": "lit", "text": "/:id" },
        ]]),
        "{row}: {address}"
    );
    assert_eq!(address["reading"], "whole", "{row}: {address}");
}

/// Address chain S1 over carrick#3484's fold: a route path folded only by
/// the name fold (a `let` assigned once, an enum member, a constant
/// object's entry) still states its
/// pieces. Each value read off a declaration is `folded` from the file
/// declaring it; only the text written at the registration is `lit`. Each row's path reads the same text as before the address existed.
#[test]
fn a_route_path_folded_by_the_name_fold_states_its_pieces() {
    let on = scan_fixture("address-chain-folded");
    let addresses = endpoint_addresses(&on);
    let own_values = |row: &str| {
        let address = addresses
            .get(row)
            .unwrap_or_else(|| panic!("{row}: {addresses:#?}"));
        let own = address["parts"]
            .as_array()
            .and_then(|parts| parts.last())
            .unwrap_or_else(|| panic!("{row}: {address}"));
        assert_eq!(own["kind"], "own", "{row}: {address}");
        own["value"]["values"].clone()
    };
    assert_eq!(
        own_values("src/server.ts:17 GET /api/items"),
        serde_json::json!([[
            { "piece": "folded", "text": "/api", "from": "src/server.ts" },
            { "piece": "lit", "text": "/items" },
        ]]),
        "{addresses:#?}"
    );
    assert_eq!(
        own_values("src/server.ts:18 GET /items"),
        serde_json::json!([[
            { "piece": "folded", "text": "/items", "from": "src/server.ts" },
        ]]),
        "{addresses:#?}"
    );
    // An entry of a constant object, by a computed key.
    assert_eq!(
        own_values("src/server.ts:21 GET /other"),
        serde_json::json!([[
            { "piece": "folded", "text": "/other", "from": "src/server.ts" },
        ]]),
        "{addresses:#?}"
    );
}

/// carrick#3504 S2: a route path read off a constant object's entry
/// (`ROUTES.things`) is `folded` from the file that declares the object,
/// not `lit`: the resolver reads it through the declaration. The text and
/// the row stay as they were.
#[test]
fn a_route_path_read_off_a_constant_objects_entry_is_folded_from_its_file() {
    let on = scan_fixture("address-chain-folded");
    let addresses = endpoint_addresses(&on);
    let row = "src/server.ts:20 GET /things";
    let address = addresses
        .get(row)
        .unwrap_or_else(|| panic!("{row}: {addresses:#?}"));
    let own = address["parts"]
        .as_array()
        .and_then(|parts| parts.last())
        .unwrap_or_else(|| panic!("{row}: {address}"));
    assert_eq!(own["kind"], "own", "{row}: {address}");
    assert_eq!(
        own["value"]["values"],
        serde_json::json!([[
            { "piece": "folded", "text": "/things", "from": "src/server.ts" },
        ]]),
        "{addresses:#?}"
    );
}

/// carrick#3496 slice 3: the type check pairs a call over the merged mount
/// graph's routes and takes the producer's type from the manifest entry at
/// the winning route's site. That join holds only if every producer entry's
/// key path is the route's `full_path` at that site, mounted prefix
/// included: a router mounted under a prefix is where the two could part
/// (one of them written before the trace rewrites a route's `full_path`).
#[test]
fn a_mounted_routes_manifest_entry_names_its_full_path() {
    let on = scan_fixture("address-chain-express");
    let mut checked = Vec::new();
    for text in on.values() {
        let blob: serde_json::Value = serde_json::from_str(text).unwrap();
        let manifest = blob["type_manifest"]
            .as_array()
            .unwrap_or_else(|| panic!("no type manifest: {blob:#}"));
        for row in blob["mount_graph"]["endpoints"]
            .as_array()
            .cloned()
            .unwrap_or_default()
        {
            let location = row["file_location"].as_str().unwrap();
            let (file, line) = location.rsplit_once(':').unwrap();
            let line: u64 = line.parse().unwrap();
            let method = row["method"].as_str().unwrap().to_uppercase();
            let full_path = row["full_path"].as_str().unwrap();
            let paths: Vec<&str> = manifest
                .iter()
                .filter(|entry| {
                    entry["role"] == "producer"
                        && entry["file_path"] == file
                        && entry["line_number"] == line
                        && entry["method"] == method.as_str()
                })
                .filter_map(|entry| entry["path"].as_str())
                .collect();
            assert!(
                !paths.is_empty() && paths.iter().all(|path| *path == full_path),
                "{location} {method} {full_path}: producer entries name {paths:?}; producer entries: {:?}",
                manifest
                    .iter()
                    .filter(|entry| entry["role"] == "producer")
                    .map(|entry| format!(
                        "{}:{} {}",
                        entry["file_path"], entry["line_number"], entry["path"]
                    ))
                    .collect::<Vec<_>>()
            );
            checked.push(format!("{location} {method} {full_path}"));
        }
    }
    assert!(
        checked
            .iter()
            .any(|row| row == "src/server.ts:8 GET /api/orders/:id"),
        "the mounted route is checked: {checked:#?}"
    );
}

/// carrick#3489 W5 (carrick#3504 S1): a route registered on a module `let`
/// whose values include a maker's instance is a mount-graph row at its full
/// path, `library_claim`, with no unread lead at its line. A `let` a
/// destructuring writes is not read: it places no row at a path.
#[test]
fn a_let_receiver_route_takes_its_full_path() {
    let on = scan_fixture("receiver-let-routes");
    let (graph, flat) = endpoint_rows(&on);
    let at = |site: &str| -> Vec<&String> {
        graph
            .iter()
            .filter(|row| row.starts_with(&format!("{site} ")))
            .collect()
    };
    // A `let` nothing writes again, and one an exported setter writes its
    // parameter to: the root end places the route (the walk's per-end
    // rule), the setter's entry point beside it.
    for (site, want) in [
        (
            "src/s-let-never.ts:3",
            "src/s-let-never.ts:3 GET /p/s-let-never library_claim",
        ),
        (
            "src/s-let.ts:4",
            "src/s-let.ts:4 GET /p/s-let library_claim",
        ),
    ] {
        let rows = at(site);
        assert_eq!(rows.len(), 1, "{site}: {graph:#?}");
        assert!(rows[0].starts_with(want), "{site}: {graph:#?}");
        assert!(
            flat.iter().any(|row| row.starts_with(want)),
            "{site}: {flat:#?}"
        );
        assert!(!unread_reasons(&on).contains_key(site));
    }
    // A write the census cannot place: no row at a path.
    assert!(
        at("src/s-let-unplaced.ts:4")
            .iter()
            .all(|row| !row.contains("library_claim")),
        "{graph:#?}"
    );
}

/// Each HTTP endpoint row's procedure, mount-graph and flat rows both:
/// `<file:line> <method> <full path> => <key path> @ <router file>#<binding>`
/// (`-` where the row states none). The repo is checked apart.
fn procedure_rows(blobs: &Blobs) -> (Vec<String>, Vec<String>) {
    let show = |row: &serde_json::Value| match row.get("procedure") {
        Some(procedure) => format!(
            "{} @ {}#{}",
            procedure["path"].as_str().unwrap_or_default(),
            procedure["router"]["file"].as_str().unwrap_or_default(),
            procedure["router"]["binding"].as_str().unwrap_or_default(),
        ),
        None => "-".to_string(),
    };
    let mut graph = Vec::new();
    let mut flat = Vec::new();
    for text in blobs.values() {
        let blob: serde_json::Value = serde_json::from_str(text).unwrap();
        for row in blob["mount_graph"]["endpoints"]
            .as_array()
            .cloned()
            .unwrap_or_default()
        {
            if let Some(procedure) = row.get("procedure") {
                assert!(
                    !procedure["router"]["repo"]
                        .as_str()
                        .unwrap_or_default()
                        .is_empty(),
                    "a procedure names the repo of its router: {row}"
                );
            }
            graph.push(format!(
                "{} {} {} => {}",
                row["file_location"].as_str().unwrap_or_default(),
                row["method"].as_str().unwrap_or_default(),
                row["full_path"].as_str().unwrap_or_default(),
                show(&row),
            ));
        }
        for row in blob["endpoints"].as_array().cloned().unwrap_or_default() {
            if row["key"]["protocol"] != "http" {
                continue;
            }
            flat.push(format!(
                "{} {} {} => {}",
                row["file_path"].as_str().unwrap_or_default(),
                row["key"]["method"].as_str().unwrap_or_default(),
                row["key"]["path"].as_str().unwrap_or_default(),
                show(&row),
            ));
        }
    }
    graph.sort();
    flat.sort();
    (graph, flat)
}

/// A procedure route states its key path and the router that declares it,
/// at every full path it is served at, on the mount graph and on the
/// index's flat rows alike: the key a call to it pairs by.
#[test]
fn procedure_rows_state_their_router_and_key_path() {
    let (on, _) = scan_fixture_reading("procedure-router");
    let (graph, flat) = procedure_rows(&on);
    let at = |site: &str, method: &str, key_path: &str| -> Vec<String> {
        ["/api/rpc", "", "/rpc", "/x"]
            .iter()
            .map(|mount| {
                format!(
                    "{site} {method} {mount}/{key_path} => {key_path} @ src/router.ts#appRouter"
                )
            })
            .collect()
    };
    // Every procedure is under a key of `appRouter`'s own object: the router
    // is the declaration holding the property of the first key, wherever
    // the nested router is declared.
    let mut expected: Vec<String> = [
        at("src/accounts.ts:5", "GET", "accounts.show"),
        at("src/computed.ts:10", "GET", "computed.last"),
        at("src/health.ts:5", "GET", "health"),
        at("src/loose.ts:14", "GET", "loose.after"),
        at("src/orders.ts:7", "GET", "orders.list"),
        at("src/orders.ts:8", "POST", "orders.create"),
        at("src/router.ts:11", "GET", "ping"),
        at("src/users.ts:5", "GET", "users.me"),
    ]
    .concat();
    expected.sort();
    assert_eq!(graph, expected);
    // The index's flat rows carry the same procedures.
    assert_eq!(flat.len(), expected.len());
    assert!(flat.iter().all(|row| !row.ends_with("=> -")), "{flat:?}");
}

/// A server label that states its method as the kind word (`QUERY`,
/// `MUTATION`, on `protocol: "rpc"`) writes the same rows the HTTP words do:
/// the server's procedure sites state their wire method through
/// `procedure_wire_label`, as the client's do (cloud#2743 item 5, S1).
/// Subscriptions are left out (carrick#4048): `stream` keeps no method.
#[test]
fn a_server_procedure_label_stating_the_kind_word_writes_its_wire_method() {
    let name = "procedure-router";
    let tmp = tempfile::tempdir().expect("temp dir");
    let repo = tmp.path().join("workspace");
    copy_dir(&fixture_dir(name).join("repo"), &repo);
    run_git(&repo, &["init", "-q"]);
    run_git(&repo, &["add", "-A"]);
    run_git(&repo, &["commit", "-q", "-m", "init"]);
    let storage = tmp.path().join("storage");
    std::fs::create_dir_all(&storage).unwrap();
    let home = tmp.path().join("home");
    let mut cmd = scan_cmd(name, tmp.path(), &repo, &storage, &home);
    // The same claims, the two key-named ops stating the kind word.
    let claims = tmp.path().join("cassettes/library-claims/default.json");
    let mut doc: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&claims).unwrap()).unwrap();
    let mut rewritten = 0;
    for package in doc["library_claims"].as_array_mut().unwrap() {
        for export in package["exports"].as_array_mut().unwrap() {
            for op in export["ops"].as_array_mut().unwrap() {
                let word = match op["member"].as_str() {
                    Some("query") => "QUERY",
                    Some("mutation") => "MUTATION",
                    _ => continue,
                };
                if op["name"]["bound"] == "key" {
                    op["method"] = word.into();
                    op["protocol"] = "rpc".into();
                    rewritten += 1;
                }
            }
        }
    }
    assert_eq!(rewritten, 2, "the fixture's key-named query and mutation");
    std::fs::write(&claims, serde_json::to_string(&doc).unwrap()).unwrap();
    cmd.env("CARRICK_LOCAL_STORAGE_ISOLATE", "1")
        .env_remove("CARRICK_PROGRESS");
    let (on, _) = run_scan(&mut cmd, &storage);
    let (graph, flat) = procedure_rows(&on);
    let (stated, _) = {
        let (base, _) = scan_fixture_reading(name);
        procedure_rows(&base)
    };
    // Byte-identical to the rows the HTTP words write.
    assert_eq!(graph, stated);
    assert!(
        graph.iter().any(|row| row.contains(" POST ")),
        "the mutation writes POST: {graph:?}"
    );
    assert!(flat.iter().all(|row| !row.ends_with("=> -")), "{flat:?}");
}

/// The router a procedure row names is the innermost declaration holding the
/// property of the first key: the binding the router call is assigned to, a
/// table another binding hands it, and two routers in one file that share a
/// first key stay two (the function and `default` shapes are the unit tests of
/// `router_holder`). Answer key: the fixture's README.
#[test]
fn router_holders_follow_the_declaration_rule() {
    let (on, _) = scan_fixture_reading("procedure-router-holder");
    let (graph, _) = procedure_rows(&on);
    assert_eq!(
        graph,
        vec![
            "src/direct.ts:5 GET /direct/alpha => alpha @ src/direct.ts#directRouter",
            "src/pair.ts:5 GET /first/shared => shared @ src/pair.ts#firstRouter",
            "src/pair.ts:9 GET /second/shared => shared @ src/pair.ts#secondRouter",
            "src/table.ts:5 GET /table/beta => beta @ src/table.ts#routes",
        ]
    );
}

/// A router member called through a `const` alias (`const mk = t.router`,
/// or one exported from another module) collects its procedures like the
/// member called directly: the call's row names the in-repo alias, and one
/// hop at its declaration reaches the verified member. A `let` alias may be
/// set again, so the procedures under it read nothing.
#[test]
fn a_router_member_called_through_a_const_alias_collects_its_procedures() {
    let (on, _) = scan_fixture_reading("procedure-router-alias");
    let (graph, _) = endpoint_rows(&on);
    assert_eq!(
        graph,
        vec![
            "src/aliased-import.ts:5 GET /rpc-alias-import/list library_claim importedRouter",
            "src/aliased-import.ts:7 GET /rpc-alias-import/nested.get library_claim importedRouter",
            "src/aliased.ts:7 GET /rpc-alias/ping library_claim aliasedRouter",
            "src/direct.ts:5 GET /rpc-direct/ping library_claim directRouter",
        ]
    );
}

/// A merging member (a verified `merges` scope) serves each argument's
/// procedures at the level it is called at, under the same keys: called
/// directly, through `const` aliases with one argument a `const` in another
/// module, and under a key. A spread argument names no router. Answer key:
/// the fixture's README.
#[test]
fn merged_routers_serve_each_routers_procedures_at_one_level() {
    let (on, _) = scan_fixture_reading("procedure-router-merged");
    let (graph, _) = endpoint_rows(&on);
    assert_eq!(
        graph,
        vec![
            "src/merged-alias-use.ts:7 GET /rpc-merged-alias/list library_claim aliasedMerge",
            "src/merged-nested.ts:6 GET /rpc-merged-nested/admin.x library_claim nestedMerge",
            "src/merged-nested.ts:7 GET /rpc-merged-nested/admin.y library_claim nestedMerge",
            "src/merged.ts:5 GET /rpc-merged/a library_claim mergedRouter",
            "src/merged.ts:6 POST /rpc-merged/b library_claim mergedRouter",
            "src/orders.ts:5 GET /rpc-merged-alias/get library_claim ordersRouter",
        ]
    );
}

/// The procedure forms the walk reads through the binding table
/// (carrick#3538), each in a file of its own written into the holder
/// fixture, each served by an adapter that states its endpoint.
const PROCEDURE_FORMS: &[(&str, &str)] = &[
    (
        "src/local.ts",
        r#"import { serveRpc } from "fixture-procs";
import { t } from "./kit";

// Routers held in a function's own names, handed to the adapter there.
export function serveLocal(request: unknown) {
  const localRouter = t.router({
    gamma: t.procedure.query(() => "g"),
  });
  let looseRouter = t.router({
    delta: t.procedure.query(() => "d"),
  });
  void serveRpc({ router: localRouter, endpoint: "/local", request });
  void serveRpc({ router: looseRouter, endpoint: "/loose", request });
}
"#,
    ),
    (
        "src/deep.ts",
        r#"import { serveRpc } from "fixture-procs";
import { t } from "./kit";

// A procedure five plain objects below the router's own.
export const deepRouter = t.router({
  a: {
    b: {
      c: {
        d: {
          e: t.procedure.query(() => "e"),
        },
      },
    },
  },
});

export function serveDeep(request: unknown) {
  void serveRpc({ router: deepRouter, endpoint: "/deep", request });
}
"#,
    ),
    (
        "src/returns.ts",
        r#"import { serveRpc } from "fixture-procs";
import { t } from "./kit";

// A router a function returns after a statement that declares nothing.
function buildSub() {
  console.info("building");
  return t.router({
    eta: t.procedure.query(() => "h"),
  });
}

export const builtRouter = t.router({
  built: buildSub(),
});

export function serveBuilt(request: unknown) {
  void serveRpc({ router: builtRouter, endpoint: "/built", request });
}
"#,
    ),
    (
        "src/either.ts",
        r#"import { serveRpc } from "fixture-procs";
import { t } from "./kit";

// A procedure written as the fallback for one that may be missing.
const spare = undefined;

export const eitherRouter = t.router({
  theta: spare ?? t.procedure.query(() => "t"),
});

export function serveEither(request: unknown) {
  void serveRpc({ router: eitherRouter, endpoint: "/either", request });
}
"#,
    ),
    (
        "src/block.ts",
        r#"import { serveRpc } from "fixture-procs";
import { t } from "./kit";

// A router declared inside a block.
export function serveBlock(request: unknown, ready: boolean) {
  if (ready) {
    const blockRouter = t.router({
      iota: t.procedure.query(() => "i"),
    });
    void serveRpc({ router: blockRouter, endpoint: "/block", request });
  }
}
"#,
    ),
];

/// The mount-graph rows of the holder fixture with [`PROCEDURE_FORMS`]
/// written in, scanned once for every test that reads them.
fn procedure_form_rows() -> &'static (Vec<String>, String) {
    static ROWS: std::sync::OnceLock<(Vec<String>, String)> = std::sync::OnceLock::new();
    ROWS.get_or_init(|| {
        let (blobs, fallbacks) =
            scan_runs_reading("procedure-router-holder", PROCEDURE_FORMS, 1, true).remove(0);
        // The routes the trace left untraced, by reason: what a failure
        // reads to say where a procedure went.
        let counts = fallbacks
            .get("api")
            .map(|counts| {
                counts
                    .iter()
                    .filter(|(key, _)| key.starts_with("routes_"))
                    .map(|(key, count)| format!("{key}={count}"))
                    .collect::<Vec<_>>()
                    .join(" ")
            })
            .unwrap_or_default();
        let rows = endpoint_rows(&blobs).0;
        let counts = format!("{counts}\nevery row: {rows:#?}");
        (rows, counts)
    })
}

/// The rows [`procedure_form_rows`] states in `file`, and the scan's
/// untraced-route counts.
fn procedure_form_rows_in(file: &str) -> (Vec<String>, &'static str) {
    let (rows, counts) = procedure_form_rows();
    let rows = rows
        .iter()
        .filter(|row| row.starts_with(&format!("{file}:")))
        .cloned()
        .collect();
    (rows, counts.as_str())
}

/// carrick#3538 M1: a router held in a function's own `const` is owned by
/// that name, as when the walk read the declaration itself; one held in a
/// `let` may be set again, so its procedure is counted and never named.
#[test]
fn a_router_in_a_function_s_own_name_keeps_its_owner() {
    let (rows, counts) = procedure_form_rows_in("src/local.ts");
    assert_eq!(
        rows,
        vec!["src/local.ts:7 GET /local/gamma library_claim localRouter"],
        "{counts}"
    );
}

/// carrick#3538 M3: a procedure five plain objects below its router keeps
/// its row; the walk's own depth holds past every other reader's.
#[test]
fn a_procedure_five_plain_objects_deep_keeps_its_row() {
    let (rows, counts) = procedure_form_rows_in("src/deep.ts");
    assert_eq!(
        rows,
        vec!["src/deep.ts:10 GET /deep/a.b.c.d.e library_claim deepRouter"],
        "{counts}"
    );
}

/// carrick#3538 M2: a router a function returns after a statement that
/// declares nothing is served under the key its call sits at (each `return`
/// is read).
#[test]
fn a_router_a_function_returns_after_any_statement_is_served() {
    let (rows, counts) = procedure_form_rows_in("src/returns.ts");
    assert_eq!(
        rows,
        vec!["src/returns.ts:8 GET /built/built.eta library_claim builtRouter"],
        "{counts}"
    );
}

/// carrick#3538 M4: a procedure written as the fallback of `??` is served;
/// the name on the other side holds nothing.
#[test]
fn a_procedure_written_as_a_fallback_is_served() {
    let (rows, counts) = procedure_form_rows_in("src/either.ts");
    assert_eq!(
        rows,
        vec!["src/either.ts:8 GET /either/theta library_claim eitherRouter"],
        "{counts}"
    );
}

/// carrick#3794: a router declared inside a block keeps its named rows and
/// its owner while the binding table holds no block's names.
#[test]
fn a_router_declared_in_a_block_keeps_its_rows() {
    let (rows, counts) = procedure_form_rows_in("src/block.ts");
    assert_eq!(
        rows,
        vec!["src/block.ts:8 GET /block/iota library_claim blockRouter"],
        "{counts}"
    );
}

/// The procedure a row names, as `<repo>:<file>#<binding> <path>`; empty
/// for a row that names none.
fn procedure_of(row: &serde_json::Value) -> String {
    let procedure = &row["procedure"];
    if procedure.is_null() {
        return String::new();
    }
    format!(
        "{}:{}#{} {}",
        procedure["router"]["repo"].as_str().unwrap_or_default(),
        procedure["router"]["file"].as_str().unwrap_or_default(),
        procedure["router"]["binding"].as_str().unwrap_or_default(),
        procedure["path"].as_str().unwrap_or_default(),
    )
}

/// Every HTTP call row in the blobs' `calls` and in their mount graph's
/// data calls under `src/web/`, as `<where> <method> "<path>" <procedure>
/// <source>`, sorted, each list on its own.
fn client_rows(blobs: &Blobs) -> (Vec<String>, Vec<String>) {
    let mut flat = Vec::new();
    let mut graph = Vec::new();
    for text in blobs.values() {
        let blob: serde_json::Value = serde_json::from_str(text).unwrap();
        for row in blob["calls"].as_array().cloned().unwrap_or_default() {
            let at = row["file_path"].as_str().unwrap_or_default().to_string();
            if row["key"]["protocol"] != "http" || !at.starts_with("src/web/") {
                continue;
            }
            flat.push(format!(
                "{at} {} {:?} {} {}",
                row["key"]["method"].as_str().unwrap_or_default(),
                row["key"]["path"].as_str().unwrap_or_default(),
                procedure_of(&row),
                row["resolution_source"].as_str().unwrap_or_default(),
            ));
        }
        for row in blob["mount_graph"]["data_calls"]
            .as_array()
            .cloned()
            .unwrap_or_default()
        {
            let at = row["file_location"]
                .as_str()
                .unwrap_or_default()
                .to_string();
            if !at.starts_with("src/web/") {
                continue;
            }
            graph.push(format!(
                "{at} {} {:?} {} {}",
                row["method"].as_str().unwrap_or_default(),
                row["target_url"].as_str().unwrap_or_default(),
                procedure_of(&row),
                row["resolution_source"].as_str().unwrap_or_default(),
            ));
        }
    }
    flat.sort();
    graph.sort();
    (flat, graph)
}

/// The producer key of every producer->consumer edge the scan states, one
/// per edge, sorted.
fn matched_producers(name: &str) -> Vec<String> {
    let tmp = tempfile::tempdir().expect("temp dir");
    let repo = tmp.path().join("workspace");
    copy_dir(&fixture_dir(name).join("repo"), &repo);
    run_git(&repo, &["init", "-q"]);
    run_git(&repo, &["add", "-A"]);
    run_git(&repo, &["commit", "-q", "-m", "init"]);
    let storage = tmp.path().join("storage");
    std::fs::create_dir_all(&storage).unwrap();
    let home = tmp.path().join("home");
    let mut cmd = scan_cmd(name, tmp.path(), &repo, &storage, &home);
    cmd.env("CARRICK_LOCAL_STORAGE_ISOLATE", "1")
        .env("CARRICK_OUTPUT_JSON", "1")
        .env_remove("CARRICK_PROGRESS");
    let output = cmd.output().expect("spawn carrick");
    assert!(
        output.status.success(),
        "scan exited non-zero:\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let projection: serde_json::Value =
        serde_json::from_slice(&output.stdout).expect("the scan prints its projection");
    let mut out: Vec<String> = projection["cross_repo_matches"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|edge| {
            format!(
                "{} <- {}",
                edge["producer_key"].as_str().unwrap_or_default(),
                edge["consumer_key"].as_str().unwrap_or_default()
            )
        })
        .collect();
    out.sort();
    out
}

/// One offline scan of a committed copy of the Deno workspace fixture
/// `name`, twice over one `DENO_DIR`: the blobs of the first, and the
/// projection (`cross_repo_matches`) of the second. The packages are the
/// real ones the fixture's `deno.lock` pins, fetched by a real
/// `deno install --frozen` (network, as `deno_npm_specifier_test.rs` does;
/// CI installs the pinned Deno): Deno owns module resolution in the
/// sidecar, so a stand-in package cannot stand for them. The library
/// store's answer is the fixture's `library-claims.json`.
fn deno_workspace_scan(name: &str, entrypoints: &[&str]) -> (Blobs, serde_json::Value) {
    let tmp = tempfile::tempdir().expect("temp dir");
    let repo = tmp.path().join("workspace");
    copy_dir(&fixture_dir(name).join("repo"), &repo);
    let deno_dir = tmp.path().join("deno");
    let install = Command::new("deno")
        .args([
            "install",
            "--frozen",
            "--node-modules-dir=none",
            "--entrypoint",
        ])
        .args(entrypoints)
        .current_dir(&repo)
        .env("DENO_DIR", &deno_dir)
        .env("DENO_NO_UPDATE_CHECK", "1")
        .output()
        .expect("a real `deno` must be on PATH for this test");
    assert!(
        install.status.success(),
        "deno install failed:\n{}",
        String::from_utf8_lossy(&install.stderr)
    );
    run_git(&repo, &["init", "-q"]);
    run_git(&repo, &["add", "-A"]);
    run_git(&repo, &["commit", "-q", "-m", "init"]);
    let scan = |storage: &Path, projection: bool| {
        std::fs::create_dir_all(storage).unwrap();
        let mut cmd = scan_cmd(name, tmp.path(), &repo, storage, &tmp.path().join("home"));
        cmd.env("CARRICK_LOCAL_STORAGE_ISOLATE", "1")
            .env("DENO_DIR", &deno_dir)
            .env_remove("CARRICK_PROGRESS");
        if projection {
            cmd.env("CARRICK_OUTPUT_JSON", "1");
        }
        cmd
    };
    let storage = tmp.path().join("storage");
    let (blobs, _) = run_scan(&mut scan(&storage, false), &storage);
    let output = scan(&tmp.path().join("projection-storage"), true)
        .output()
        .expect("spawn carrick");
    assert!(
        output.status.success(),
        "scan exited non-zero:\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let projection =
        serde_json::from_slice(&output.stdout).expect("the scan prints its projection");
    (blobs, projection)
}

/// carrick#4070 shape on a tRPC router, as one Deno workspace reads it: the
/// packages are declared only in `deno.jsonc` (`npm:` specifiers, an `@/`
/// alias) and `deno.lock`; the router builder is an alias (`proc =
/// t.procedure`); the adapter is mounted by a web app's `use` inside a
/// function; the client service imports the router's type by a relative
/// path across services. The store's labels are the three kinds that read
/// it (the router's `collects` and procedure ops, the web app's `use` mount
/// that takes a handler, the client proxy's ops); each is load-bearing, and
/// dropping any one leaves the row or the call unread. This passes on main
/// (carrick N1, 0.3.160): a guard, not a fix.
#[test]
fn a_deno_workspace_router_alias_pairs_its_cross_service_client() {
    let (blobs, projection) = deno_workspace_scan(
        "deno-workspace-procs",
        &["svc-api/src/index.ts", "svc-web/src/hooks.ts"],
    );
    let mut rows = Vec::new();
    let mut calls = Vec::new();
    for text in blobs.values() {
        let blob: serde_json::Value = serde_json::from_str(text).unwrap();
        for row in blob["endpoints"].as_array().cloned().unwrap_or_default() {
            if row["procedure"].is_null() {
                continue;
            }
            rows.push(format!(
                "{} {} {} {}",
                row["key"]["method"].as_str().unwrap_or_default(),
                row["key"]["path"].as_str().unwrap_or_default(),
                procedure_of(&row),
                row["resolution_source"].as_str().unwrap_or_default(),
            ));
        }
        for row in blob["calls"].as_array().cloned().unwrap_or_default() {
            if row["procedure"].is_null() {
                continue;
            }
            calls.push(format!(
                "{} {} {:?} {} {}",
                row["file_path"].as_str().unwrap_or_default(),
                row["key"]["method"].as_str().unwrap_or_default(),
                row["key"]["path"].as_str().unwrap_or_default(),
                procedure_of(&row),
                row["resolution_source"].as_str().unwrap_or_default(),
            ));
        }
    }
    rows.sort();
    let router = "workspace:svc-api/src/rpc.ts#shopRouter";
    assert_eq!(
        rows,
        vec![
            format!("GET /rpc/ping {router} ping library_claim"),
            format!("POST /rpc/place {router} place library_claim"),
        ]
    );
    assert_eq!(
        calls,
        vec![format!(
            "svc-web/src/hooks.ts:7 POST \"\" {router} place request_summary"
        )]
    );
    let edges: Vec<String> = projection["cross_repo_matches"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|edge| {
            format!(
                "{} <- {}",
                edge["producer_key"].as_str().unwrap_or_default(),
                edge["consumer_key"].as_str().unwrap_or_default()
            )
        })
        .collect();
    assert_eq!(
        edges,
        vec!["http|POST|/rpc/place <- http|POST|".to_string()]
    );
}

/// The rows `procedure-client` states at its client calls (carrick#3186).
/// Each client form is a proxy whose members are the router's keys: a
/// vanilla client (`query`/`mutate`), hooks (`useQuery`/`useMutation`), and
/// an options proxy a hook returns (`queryOptions`). Each call through one is
/// an HTTP call row with the wire method the server row states (query GET, mutation POST), an empty path,
/// and the procedure it names: the key path read on the proxy and the router
/// its first key is declared in, wherever the proxy is held. Two calls on
/// one line are two rows.
fn procedure_client_rows() -> Vec<String> {
    let router = "workspace:src/router.ts#appRouter";
    let mut rows = vec![
        "src/web/ghost.ts:11 POST \"/api/rpc/ghosts.reopen\"  model".to_string(),
        format!("src/web/hooks.ts:7 GET \"\" {router} shelf.list request_summary"),
        format!("src/web/hooks.ts:8 POST \"\" {router} shelf.add request_summary"),
        format!("src/web/hooks.ts:16 GET \"\" {router} count request_summary"),
        format!("src/web/subscribe.ts:13 GET \"\" {router} shelf.list request_summary"),
        format!("src/web/vanilla.ts:11 POST \"\" {router} shelf.add request_summary"),
        format!("src/web/vanilla.ts:15 GET \"\" {router} shelf.inner.get request_summary"),
        format!("src/web/vanilla.ts:16 GET \"\" {router} count request_summary"),
        format!("src/web/vanilla.ts:16 GET \"\" {router} shelf.list request_summary"),
        format!("src/web/vanilla.ts:7 GET \"\" {router} shelf.list request_summary"),
    ];
    rows.sort();
    rows
}

#[test]
fn a_client_procedure_call_states_its_router_and_key_path() {
    let (flat, graph) = client_rows(&scan_fixture("procedure-client"));
    assert_eq!(flat, procedure_client_rows());
    assert_eq!(graph, procedure_client_rows());
}

/// A procedure call pairs by its procedure, never by its path: the
/// `shelf.list` calls reach the app router's row only, never the admin
/// router's `shelf.list` that another adapter serves, and every call of the
/// app router's procedures is an edge of its own.
#[test]
fn a_client_procedure_call_pairs_only_its_own_router() {
    let edges = matched_producers("procedure-client");
    let call = "http|GET|";
    assert_eq!(
        edges,
        vec![
            format!("http|GET|/api/rpc/count <- {call}"),
            format!("http|GET|/api/rpc/count <- {call}"),
            format!("http|GET|/api/rpc/shelf.inner.get <- {call}"),
            format!("http|GET|/api/rpc/shelf.list <- {call}"),
            format!("http|GET|/api/rpc/shelf.list <- {call}"),
            format!("http|GET|/api/rpc/shelf.list <- {call}"),
            format!("http|GET|/api/rpc/shelf.list <- {call}"),
            "http|POST|/api/rpc/shelf.add <- http|POST|".to_string(),
            "http|POST|/api/rpc/shelf.add <- http|POST|".to_string(),
        ]
    );
}

/// A hook `useMutation` call states POST, the wire method tRPC's HTTP adapter
/// serves a mutation on, and pairs with the POST server procedure row. The
/// fixture labels state HTTP method words, as the label writer does.
#[test]
fn a_hook_use_mutation_call_states_post_and_pairs_a_post_server_row() {
    let (flat, _) = client_rows(&scan_fixture("procedure-client"));
    let router = "workspace:src/router.ts#appRouter";
    assert!(
        flat.contains(&format!(
            "src/web/hooks.ts:8 POST \"\" {router} shelf.add request_summary"
        )),
        "{flat:?}"
    );
    let edges = matched_producers("procedure-client");
    assert!(
        edges.contains(&"http|POST|/api/rpc/shelf.add <- http|POST|".to_string()),
        "{edges:?}"
    );
}

/// A client typed by a router another package ships built names a router
/// outside the repository: no row, and the call is saved unread with its
/// reason.
#[test]
fn a_client_typed_by_a_router_outside_the_repo_is_saved_unread() {
    let blobs = scan_fixture("procedure-client");
    let (flat, _) = client_rows(&blobs);
    assert!(
        !flat.iter().any(|row| row.starts_with("src/web/remote.ts")),
        "{flat:?}"
    );
    assert_eq!(
        unread_reasons(&blobs)
            .get("src/web/remote.ts:7")
            .map(String::as_str),
        Some("procedure_router_outside_repo")
    );
}

/// carrick#4048: a subscription call whose label states no HTTP method
/// (`SUBSCRIBE`) states no wire method: no row, and the call is saved unread
/// with its reason. The same call whose label states `GET` (an SSE adapter)
/// keeps its GET row (`procedure_client_rows`).
#[test]
fn a_subscription_call_with_no_method_word_is_saved_unread() {
    let blobs = scan_fixture("procedure-client");
    let (flat, graph) = client_rows(&blobs);
    for rows in [&flat, &graph] {
        assert!(
            !rows
                .iter()
                .any(|row| row.starts_with("src/web/subscribe.ts:9")),
            "{rows:?}"
        );
    }
    assert_eq!(
        unread_reasons(&blobs)
            .get("src/web/subscribe.ts:9")
            .map(String::as_str),
        Some("procedure_subscription_not_http")
    );
}

/// A client whose router type does not resolve (the import names no module)
/// has no first key the compiler can place: its calls get no fact row, and a
/// call the reader states no row for is saved unread with its reason
/// (carrick#3847). The reader's mocked answer states the call at line 11,
/// so that call keeps its row (one request, one row) and is not also listed
/// unread; the call at line 7 has no row and is listed.
#[test]
fn a_client_whose_router_type_does_not_resolve_is_saved_unread() {
    let blobs = scan_fixture("procedure-client");
    let (flat, graph) = client_rows(&blobs);
    for rows in [&flat, &graph] {
        let ghost: Vec<&String> = rows
            .iter()
            .filter(|row| row.starts_with("src/web/ghost.ts"))
            .collect();
        assert_eq!(ghost.len(), 1, "{rows:?}");
        assert_eq!(
            ghost[0],
            "src/web/ghost.ts:11 POST \"/api/rpc/ghosts.reopen\"  model"
        );
    }
    let reasons = unread_reasons(&blobs);
    assert_eq!(
        reasons.get("src/web/ghost.ts:7").map(String::as_str),
        Some("untyped_receiver"),
        "{reasons:?}"
    );
    assert!(!reasons.contains_key("src/web/ghost.ts:11"), "{reasons:?}");
}

/// A procedure call's types are not compared yet (carrick#3186): it
/// writes no consumer type-manifest entry, which would key every query
/// call of a service alike.
#[test]
fn a_procedure_call_writes_no_consumer_manifest_entry() {
    let blobs = scan_fixture("procedure-client");
    let consumers: Vec<String> = blobs
        .values()
        .flat_map(|text| {
            let blob: serde_json::Value = serde_json::from_str(text).unwrap();
            blob["type_manifest"]
                .as_array()
                .cloned()
                .unwrap_or_default()
        })
        .filter(|entry| entry["role"] == "consumer")
        .map(|entry| entry["file_path"].as_str().unwrap_or_default().to_string())
        // `ghost.ts` holds a plain model row, not a procedure call.
        .filter(|file| !file.ends_with("src/web/ghost.ts"))
        .collect();
    assert_eq!(consumers, Vec::<String>::new());
}

/// Two procedure queries in one file, and two on one line, share their key
/// (`GET` and an empty path): each is a row of its own on the blob, and
/// each pairs its own server row.
#[test]
fn two_procedure_queries_in_one_file_and_on_one_line_are_two_rows() {
    let (flat, graph) = client_rows(&scan_fixture("procedure-client"));
    let vanilla = |rows: &[String]| -> Vec<String> {
        rows.iter()
            .filter(|row| row.starts_with("src/web/vanilla.ts") && row.contains(" GET "))
            .cloned()
            .collect()
    };
    assert_eq!(vanilla(&flat).len(), 4, "{flat:?}");
    assert_eq!(vanilla(&graph).len(), 4, "{graph:?}");
    // One edge per call: `count` is called at `vanilla.ts:16` and
    // `hooks.ts:16`, `shelf.list` at `vanilla.ts:7`, `vanilla.ts:16` and
    // `hooks.ts:7`, and `subscribe.ts:13` (a `GET` subscription label).
    let edges = matched_producers("procedure-client");
    let calls_of = |producer: &str| {
        edges
            .iter()
            .filter(|edge| edge.starts_with(&format!("http|GET|/api/rpc/{producer} ")))
            .count()
    };
    assert_eq!(
        [
            calls_of("count"),
            calls_of("shelf.inner.get"),
            calls_of("shelf.list")
        ],
        [2, 1, 4],
        "{edges:?}"
    );
}

/// A client call of a key its router's type lacks (carrick#3778 S0, a
/// procedure the router no longer has) is a call row that names its
/// procedure: the keys the code writes, and the router the first key is
/// declared in. A call on a client typed `any` and another op on a present
/// procedure are no rows.
#[test]
fn a_client_call_of_a_key_its_router_lacks_names_its_procedure() {
    let (flat, graph) = client_rows(&scan_fixture("procedure-absent"));
    let router = "workspace:src/router.ts#appRouter";
    let want = vec![
        format!("src/web/absent.ts:10 GET \"\" {router} shelf.gone request_summary"),
        format!("src/web/absent.ts:12 GET \"\" {router} shelf.gone.deeper request_summary"),
        format!("src/web/absent.ts:8 GET \"\" {router} shelf.list request_summary"),
    ];
    assert_eq!(flat, want);
    assert_eq!(graph, want);
}

/// A call whose first key its router's type lacks names no router, and a
/// call on a client typed `any` reads no key: each is saved unread with its
/// reason. Another op on a present procedure is no procedure call at all.
#[test]
fn a_call_whose_router_cannot_be_named_or_whose_type_is_unread_is_saved_unread() {
    let blobs = scan_fixture("procedure-absent");
    let unread = unread_reasons(&blobs);
    assert_eq!(
        unread.get("src/web/absent.ts:14").map(String::as_str),
        Some("procedure_first_key_absent"),
        "{unread:#?}"
    );
    assert_eq!(
        unread.get("src/web/absent.ts:17").map(String::as_str),
        Some("procedure_path_unread"),
        "{unread:#?}"
    );
    assert!(!unread.contains_key("src/web/absent.ts:16"), "{unread:#?}");
    let (flat, _) = client_rows(&blobs);
    assert!(
        !flat
            .iter()
            .any(|row| row.starts_with("src/web/absent.ts:16")
                || row.starts_with("src/web/absent.ts:14")
                || row.starts_with("src/web/absent.ts:17")),
        "{flat:#?}"
    );
}

/// The split between a typed client and an untyped one: a typed client's
/// call of a key its router lacks is a call row (S0), and its call of an op
/// its type lacks on a present procedure is not read as an untyped client;
/// a client whose router type does not resolve is saved `untyped_receiver`
/// (carrick#3847).
#[test]
fn a_typed_client_missing_a_key_is_a_call_row_and_an_unresolved_router_is_untyped() {
    let typed = scan_fixture("procedure-absent");
    let (flat, _) = client_rows(&typed);
    assert!(
        flat.iter()
            .any(|row| row.starts_with("src/web/absent.ts:10 ") && row.contains("shelf.gone")),
        "{flat:#?}"
    );
    let typed_unread = unread_reasons(&typed);
    assert_ne!(
        typed_unread.get("src/web/absent.ts:16").map(String::as_str),
        Some("untyped_receiver"),
        "{typed_unread:#?}"
    );
    let untyped_unread = unread_reasons(&scan_fixture("procedure-client"));
    assert_eq!(
        untyped_unread.get("src/web/ghost.ts:7").map(String::as_str),
        Some("untyped_receiver"),
        "{untyped_unread:#?}"
    );
}

/// The file reader's mocked answer states `GET /api/rpc/shelf.list` at the
/// vanilla client's first call: the procedure row replaces it, and the call
/// is one row.
#[test]
fn a_model_row_at_a_procedure_call_folds_into_it() {
    let (flat, graph) = client_rows(&scan_fixture("procedure-client"));
    for rows in [&flat, &graph] {
        let at: Vec<&String> = rows
            .iter()
            .filter(|row| row.starts_with("src/web/vanilla.ts:7 "))
            .collect();
        assert_eq!(
            at,
            vec![
                "src/web/vanilla.ts:7 GET \"\" workspace:src/router.ts#appRouter shelf.list request_summary"
            ],
        );
    }
}

/// The client forms of `procedure-client-declared` hold a proxy whose printed
/// type is not the alias the store labels it by: an alias of an alias
/// (`createProxy`, held in a field typed by an in-repo alias of it), an alias
/// of an intersection (`createExpandedHooks`), and one whose value keeps the
/// alias (`createHandle`). The compiler engine writes the alias a receiver
/// was declared as, so each call states its procedure and pairs.
fn declared_client_rows() -> Vec<String> {
    let router = "workspace:src/router.ts#appRouter";
    let mut rows = vec![
        format!("src/web/declared.ts:11 GET \"\" {router} shelf.list request_summary"),
        format!("src/web/declared.ts:15 POST \"\" {router} shelf.add request_summary"),
        format!("src/web/declared.ts:23 GET \"\" {router} shelf.list request_summary"),
        format!("src/web/declared.ts:30 GET \"\" {router} shelf.list request_summary"),
    ];
    rows.sort();
    rows
}

#[test]
fn a_client_call_through_an_expanded_alias_states_its_procedure() {
    let (flat, graph) = client_rows(&scan_fixture("procedure-client-declared"));
    assert_eq!(flat, declared_client_rows());
    assert_eq!(graph, declared_client_rows());
}

/// Each of those calls pairs with the server's procedure row.
#[test]
fn a_client_call_through_an_expanded_alias_pairs_its_procedure() {
    let edges = matched_producers("procedure-client-declared");
    let call = "http|GET|";
    assert_eq!(
        edges,
        vec![
            format!("http|GET|/api/rpc/shelf.list <- {call}"),
            format!("http|GET|/api/rpc/shelf.list <- {call}"),
            format!("http|GET|/api/rpc/shelf.list <- {call}"),
            "http|POST|/api/rpc/shelf.add <- http|POST|".to_string(),
        ]
    );
}

/// The rows `procedure-client-hooks-module` states: a hooks proxy made in
/// its own module (`client.ts`) and imported into a `.tsx` file, three calls
/// through a sub-router (`shelf.drawer.items` is two routers deep) and calls
/// that span several lines. Pins the shape of carrick#3847 / carrick#3931
/// beyond their one-module `.ts` fixture.
fn hooks_module_client_rows() -> Vec<String> {
    let router = "workspace:src/router.ts#appRouter";
    vec![
        format!("src/web/poll.tsx:4 POST \"\" {router} shelf.add request_summary"),
        format!("src/web/poll.tsx:5 GET \"\" {router} shelf.drawer.items request_summary"),
        format!("src/web/poll.tsx:9 POST \"\" {router} shelf.add request_summary"),
    ]
}

/// Leads in `poll.tsx` saved unread: none, each call is a row.
fn unread_in_hooks_module(blobs: &Blobs) -> Vec<String> {
    unread_reasons(blobs)
        .into_iter()
        .filter(|(at, _)| at.starts_with("src/web/poll.tsx:"))
        .map(|(at, reason)| format!("{at} {reason}"))
        .collect()
}

#[test]
fn a_hooks_proxy_imported_into_tsx_states_each_procedure() {
    let blobs = scan_fixture("procedure-client-hooks-module");
    let (flat, graph) = client_rows(&blobs);
    assert_eq!(flat, hooks_module_client_rows());
    assert_eq!(graph, hooks_module_client_rows());
    assert_eq!(unread_in_hooks_module(&blobs), Vec::<String>::new());
}

/// Each of those calls pairs with the server's procedure row.
#[test]
fn a_hooks_proxy_imported_into_tsx_pairs_each_procedure() {
    let blobs = scan_fixture("procedure-client-hooks-module");
    assert_eq!(unread_in_hooks_module(&blobs), Vec::<String>::new());
    assert_eq!(
        matched_producers("procedure-client-hooks-module"),
        vec![
            "http|GET|/api/rpc/shelf.drawer.items <- http|GET|".to_string(),
            "http|POST|/api/rpc/shelf.add <- http|POST|".to_string(),
            "http|POST|/api/rpc/shelf.add <- http|POST|".to_string(),
        ]
    );
}

/// carrick#4244: a handler handed in by name that the route's file imports is
/// placed at its declaring file's definition, and the row names that file.
/// `ping` is declared at `src/handlers.ts` lines 3-5 and handed in by four
/// routes of two files (one inside a plugin written in place); a handler declared in the route's own file carries no
/// `handler_file`.
#[test]
fn an_imported_handler_is_placed_in_its_declaring_file() {
    let blobs = scan_fixture("receiver-scopes-aliased");
    let placed = |rows: &serde_json::Value, at: &dyn Fn(&serde_json::Value) -> String| {
        let mut found: Vec<String> = rows
            .as_array()
            .cloned()
            .unwrap_or_default()
            .iter()
            .filter(|row| !row["handler_span"].is_null())
            .map(|row| {
                format!(
                    "{} {}-{} in {}",
                    at(row),
                    row["handler_span"]["start_line"],
                    row["handler_span"]["end_line"],
                    row["handler_file"].as_str().unwrap_or("(own file)"),
                )
            })
            .collect();
        found.sort();
        found
    };
    let mut graph = Vec::new();
    let mut flat = Vec::new();
    for text in blobs.values() {
        let blob: serde_json::Value = serde_json::from_str(text).unwrap();
        graph.extend(placed(&blob["mount_graph"]["endpoints"], &|row| {
            row["file_location"]
                .as_str()
                .unwrap_or_default()
                .to_string()
        }));
        flat.extend(placed(&blob["endpoints"], &|row| {
            format!(
                "{}:{}",
                row["file_path"].as_str().unwrap_or_default(),
                row["key"]["path"].as_str().unwrap_or_default()
            )
        }));
    }
    let imported: Vec<&String> = graph
        .iter()
        .filter(|row| row.ends_with("handlers.ts"))
        .collect();
    assert_eq!(
        imported,
        vec![
            "src/catalog.ts:11 3-5 in src/handlers.ts",
            "src/catalog.ts:14 3-5 in src/handlers.ts",
            "src/index.ts:12 3-5 in src/handlers.ts",
            "src/index.ts:7 3-5 in src/handlers.ts",
        ],
        "{graph:#?}"
    );
    assert_eq!(
        flat.iter()
            .filter(|row| row.ends_with("handlers.ts"))
            .count(),
        4,
        "{flat:#?}"
    );
}

/// What `receiver-route-loop` states at `src/server.ts`: every mount-graph
/// row there, every possible call there with why its path is unread, and the
/// producer manifest entries there (`file:line METHOD path kind alias`).
struct LoopScan {
    rows: Vec<String>,
    unread: Vec<String>,
    manifest: Vec<String>,
}

fn loop_scan(blobs: &Blobs) -> LoopScan {
    let at = "src/server.ts:";
    LoopScan {
        rows: endpoint_rows(blobs)
            .0
            .into_iter()
            .filter(|row| row.starts_with(at))
            .collect(),
        unread: unread_reasons(blobs)
            .into_iter()
            .filter(|(site, _)| site.starts_with(at))
            .map(|(site, reason)| format!("{site} {reason}"))
            .collect(),
        manifest: producer_manifest(blobs)
            .into_iter()
            .filter(|entry| entry.starts_with(at))
            .collect(),
    }
}

/// The rows of `scan` at `line`.
fn rows_at(scan: &LoopScan, line: u32) -> Vec<String> {
    let at = format!("src/server.ts:{line} ");
    scan.rows
        .iter()
        .filter(|row| row.starts_with(&at))
        .cloned()
        .collect()
}

/// carrick#2093: a route registered in a `for…of` over a list the code
/// states (a module constant, an imported `as const` list, a nested pair of
/// literal lists) is one route per element, served by the trace: the cassette
/// states no endpoint in `src/server.ts`, so each row is the trace's. No row
/// keeps the template's `${…}`.
///
/// Ship condition (the 2093 ruling): the producer manifest at the element
/// rows says whether each gets its own element's response type or the union
/// of all of them; the assertion pins what the scan states.
#[test]
fn a_route_in_a_loop_over_a_stated_list_is_one_row_per_element() {
    let (blobs, fallbacks) = scan_fixture_reading("receiver-route-loop");
    let scan = loop_scan(&blobs);
    let picture = format!(
        "rows {:#?}\nunread {:#?}\nmanifest {:#?}\ncounts {:#?}",
        scan.rows,
        scan.unread,
        scan.manifest,
        route_counts(&fallbacks)
    );
    assert_eq!(
        rows_at(&scan, 20),
        vec![
            "src/server.ts:20 POST /widgets/sizes/large library_claim app",
            "src/server.ts:20 POST /widgets/sizes/small library_claim app",
        ],
        "{picture}"
    );
    assert_eq!(
        rows_at(&scan, 25),
        vec![
            "src/server.ts:25 POST /teams/:id/plan/apply library_claim app",
            "src/server.ts:25 POST /teams/:id/plan/create library_claim app",
            "src/server.ts:25 POST /teams/:id/plan/preview library_claim app",
        ],
        "{picture}"
    );
    assert_eq!(
        rows_at(&scan, 34),
        vec![
            "src/server.ts:34 GET /v1/teams library_claim app",
            "src/server.ts:34 GET /v1/users library_claim app",
            "src/server.ts:34 GET /v2/teams library_claim app",
            "src/server.ts:34 GET /v2/users library_claim app",
        ],
        "{picture}"
    );
    assert!(scan.rows.iter().all(|row| !row.contains("${")), "{picture}");
    // The response type each element row of (a) and (c) states, as the
    // bundled declarations write it.
    let bundled: String = blobs
        .values()
        .map(|text| {
            let blob: serde_json::Value = serde_json::from_str(text).unwrap();
            blob["bundled_types"]
                .as_str()
                .unwrap_or_default()
                .to_string()
        })
        .collect();
    let typed: Vec<String> = scan
        .manifest
        .iter()
        .filter(|entry| {
            (entry.starts_with("src/server.ts:20 ") || entry.starts_with("src/server.ts:29 "))
                && entry.contains(" response ")
        })
        .map(|entry| {
            let alias = entry.rsplit(' ').next().unwrap_or_default();
            let declared = bundled
                .lines()
                .find(|line| line.contains(&format!("type {alias} ")))
                .and_then(|line| line.split_once(" = "))
                .map_or("<no declaration>", |(_, body)| body.trim());
            let (row, _) = entry.split_once(" response ").unwrap();
            format!("{row} {declared}")
        })
        .collect();
    // Each element row's response is its own element's, never the union.
    assert_eq!(
        typed,
        vec![
            "src/server.ts:20 POST /widgets/sizes/large { size: \"large\"; };",
            "src/server.ts:20 POST /widgets/sizes/small { size: \"small\"; };",
            "src/server.ts:29 GET /favicon.svg { type: \"image/svg+xml\"; };",
            "src/server.ts:29 GET /logo.png { type: \"image/png\"; };",
        ],
        "{picture}\nbundled {bundled}"
    );
}

/// carrick#2093: a loop over a list of tuples reads both names of one
/// element together: `[file, type]` over two pairs gives two routes, never
/// the four that mixing elements would, and no `/:file` row.
#[test]
fn a_tuple_loop_reads_each_element_whole_and_together() {
    let blobs = scan_fixture("receiver-route-loop");
    let scan = loop_scan(&blobs);
    let picture = format!("rows {:#?}\nunread {:#?}", scan.rows, scan.unread);
    assert_eq!(
        rows_at(&scan, 29),
        vec![
            "src/server.ts:29 GET /favicon.svg library_claim app",
            "src/server.ts:29 GET /logo.png library_claim app",
        ],
        "{picture}"
    );
    assert_eq!(
        rows_at(&scan, 32),
        vec![
            "src/server.ts:32 GET /pair/x/1 library_claim app",
            "src/server.ts:32 GET /pair/y/2 library_claim app",
        ],
        "{picture}"
    );
}

/// carrick#2093: a loop over a list the code does not state, or one the code
/// may change (a call's result, a parameter's key, a spread, a `let`, a list
/// a module pushes to, an imported list another module pushes to), states no
/// row, and neither does a loop whose routes would number more than the cap
/// or a `forEach` callback (carrick#4246). Each such site is saved unread
/// with a true reason: the loop variable is declared in the file, so never
/// `outside_service`.
#[test]
fn a_loop_over_a_list_the_code_does_not_state_keeps_todays_outcome() {
    let blobs = scan_fixture("receiver-route-loop");
    let scan = loop_scan(&blobs);
    let picture = format!("rows {:#?}\nunread {:#?}", scan.rows, scan.unread);
    for line in [37, 40, 43, 45, 47, 49, 51, 53] {
        assert_eq!(
            rows_at(&scan, line),
            Vec::<String>::new(),
            "{line}: {picture}"
        );
    }
    let unread: Vec<&String> = scan
        .unread
        .iter()
        .filter(|site| {
            [37, 40, 43, 45, 47, 49, 51, 53]
                .iter()
                .any(|line| site.starts_with(&format!("src/server.ts:{line} ")))
        })
        .collect();
    assert_eq!(
        unread,
        vec![
            "src/server.ts:37 unread_expression",
            "src/server.ts:40 unread_expression",
            "src/server.ts:43 unread_expression",
            "src/server.ts:45 unread_expression",
            "src/server.ts:47 unread_expression",
            "src/server.ts:49 unread_expression",
            // Each name alone is several texts: the saved reason is the
            // first part's, read as parts (more than 16 routes would be
            // `fan_out_cap` read whole).
            "src/server.ts:51 unread_expression",
            "src/server.ts:53 callback_parameter",
        ],
        "{picture}"
    );
}

/// carrick#2093: a route at a literal parameter path, a route at a choice,
/// and a request (not a route) in a loop over a stated list are as they
/// were before loops were read.
#[test]
fn kept_sites_beside_a_loop_are_unchanged() {
    let blobs = scan_fixture("receiver-route-loop");
    let scan = loop_scan(&blobs);
    let picture = format!(
        "rows {:#?}\nunread {:#?}\ncalls {:#?}",
        scan.rows,
        scan.unread,
        possible_calls(&blobs)
    );
    assert_eq!(
        rows_at(&scan, 56),
        vec!["src/server.ts:56 GET /:id library_claim app"],
        "{picture}"
    );
    assert_eq!(
        rows_at(&scan, 58),
        vec![
            "src/server.ts:58 GET /p library_claim app",
            "src/server.ts:58 GET /q library_claim app",
        ],
        "{picture}"
    );
    assert_eq!(rows_at(&scan, 60), Vec::<String>::new(), "{picture}");
    assert!(
        scan.unread
            .iter()
            .all(|site| !site.starts_with("src/server.ts:60 ")),
        "{picture}"
    );
}

/// carrick#4265: a guard in a loop body decides per element. `if (k ===
/// 'x') continue;` before the route, and `if (k !== 'x') { … }` around it,
/// leave no route for `x`; a test of another name of the same loop's tuple
/// (`'png' === kind`) leaves none for that tuple. A test no element decides
/// (`ok(k)`, a call) keeps every element, as before guards were read. No
/// list here is `as const`: over one that is, the compiler narrows the
/// name at the read to one literal itself, and that answer comes first.
#[test]
fn a_guard_in_a_loop_body_drops_the_element_it_skips() {
    let blobs = scan_fixture("receiver-route-loop");
    let scan = loop_scan(&blobs);
    let picture = format!("rows {:#?}\nunread {:#?}", scan.rows, scan.unread);
    assert_eq!(
        rows_at(&scan, 66),
        vec![
            "src/server.ts:66 GET /skip/a library_claim app",
            "src/server.ts:66 GET /skip/b library_claim app",
        ],
        "{picture}"
    );
    assert_eq!(
        rows_at(&scan, 71),
        vec![
            "src/server.ts:71 GET /only/a library_claim app",
            "src/server.ts:71 GET /only/b library_claim app",
        ],
        "{picture}"
    );
    assert_eq!(
        rows_at(&scan, 77),
        vec![
            "src/server.ts:77 GET /unsure/a library_claim app",
            "src/server.ts:77 GET /unsure/b library_claim app",
            "src/server.ts:77 GET /unsure/x library_claim app",
        ],
        "{picture}"
    );
    assert_eq!(
        rows_at(&scan, 82),
        vec!["src/server.ts:82 GET /asset/a.svg library_claim app"],
        "{picture}"
    );
}

/// carrick#2093: where the model states the loop's route as a parameter
/// path (`POST /widgets/sizes/:size`), the trace replaces that row with one
/// per element, and no `:size` row stands.
#[test]
fn a_model_row_over_a_loop_gives_way_to_one_row_per_element() {
    let blobs = scan_fixture("receiver-route-loop-model");
    let rows = endpoint_rows(&blobs).0;
    assert_eq!(
        rows,
        vec![
            "src/server.ts:8 POST /widgets/sizes/large library_claim app",
            "src/server.ts:8 POST /widgets/sizes/small library_claim app",
        ],
    );
}

/// carrick#4266: a route registered in a `for…of` over a stated list of
/// objects, its path read off the head (`r.path`, `${r.base}/${r.leaf}`), is
/// one route per element, two keys of one head joined element by element
/// (two rows, never four). A list one of whose paths is a call's value
/// states no row and saves `unread_expression`. A method read off the head
/// names the member (`app[r.verb]`): a computed callee, which no claim
/// reads, states no row; it is saved as an unread callee with its key's
/// reason (carrick#4327 T0), which this test does not read.
#[test]
fn a_route_in_a_loop_over_stated_objects_is_one_row_per_element() {
    let blobs = scan_fixture("receiver-route-loop");
    let at = "src/objects.ts:";
    let rows: Vec<String> = endpoint_rows(&blobs)
        .0
        .into_iter()
        .filter(|row| row.starts_with(at))
        .collect();
    let unread: Vec<String> = unread_reasons(&blobs)
        .into_iter()
        .filter(|(site, _)| site.starts_with(at))
        .map(|(site, reason)| format!("{site} {reason}"))
        .collect();
    assert_eq!(
        (rows, unread),
        (
            vec![
                "src/objects.ts:13 GET /reports/daily library_claim app".to_string(),
                "src/objects.ts:13 GET /reports/weekly library_claim app".to_string(),
                "src/objects.ts:15 GET /v1/jobs library_claim app".to_string(),
                "src/objects.ts:15 GET /v2/tasks library_claim app".to_string(),
            ],
            vec!["src/objects.ts:18 unread_expression".to_string()],
        ),
    );
}

/// Every callee-slot unread site the blobs list (`unread_sites`, the list a
/// person reads) in `file`, as `file:line reason`.
fn callee_unread_sites(blobs: &Blobs, file: &str) -> Vec<String> {
    let mut sites: Vec<String> = blobs
        .values()
        .flat_map(|text| {
            let blob: serde_json::Value = serde_json::from_str(text).unwrap();
            blob["unread_sites"].as_array().cloned().unwrap_or_default()
        })
        .filter(|site| site["file"] == file && site["slot"] == "callee")
        .map(|site| {
            format!(
                "{}:{} {}",
                site["file"].as_str().unwrap_or_default(),
                site["line"],
                site["reason"].as_str().unwrap_or_default()
            )
        })
        .collect();
    sites.sort_by_key(|site| {
        let (at, _) = site.split_once(' ').unwrap_or_default();
        let line = at.rsplit(':').next().unwrap_or_default();
        line.parse::<u32>().unwrap_or_default()
    });
    sites
}

/// carrick#4327 T0: a call through a computed key on a library receiver
/// the store claims ops on (`app[k](…)`) is saved with the key's own
/// reason, as the text reader answers it: `unread_expression` for a key
/// that is several texts or one naming a claimed op (no row is stated for
/// it yet), the hole's reason for a key the code does not state, and
/// `package_unmatched` for one text naming no op, as the same call written
/// with that member gets. A receiver the store claims no op on keeps the
/// walk's reason. HTTP, socket and queue receivers alike.
#[test]
fn a_call_through_a_computed_key_on_a_library_receiver_is_saved_with_its_key_s_reason() {
    let route = scan_fixture("receiver-route-loop");
    let socket = scan_fixture("socket-inherited-listener");
    let queue = scan_fixture("queue-maker-fan-out");
    let got = (
        callee_unread_sites(&route, "src/objects.ts")
            .into_iter()
            .filter(|site| site.starts_with("src/objects.ts:21 "))
            .collect::<Vec<_>>(),
        callee_unread_sites(&route, "src/keyed.ts"),
        callee_unread_sites(&socket, "services/server/src/server.ts"),
        callee_unread_sites(&queue, "src/keyed.ts"),
    );
    assert_eq!(
        got,
        (
            vec!["src/objects.ts:21 unread_expression".to_string()],
            vec![
                "src/keyed.ts:9 unread_expression".to_string(),
                "src/keyed.ts:12 unread_expression".to_string(),
                "src/keyed.ts:16 unread_expression".to_string(),
                "src/keyed.ts:19 parameter_unread".to_string(),
                "src/keyed.ts:20 parameter_unread".to_string(),
                "src/keyed.ts:23 unread_expression".to_string(),
                "src/keyed.ts:27 package_unmatched".to_string(),
                "src/keyed.ts:31 package_unmatched".to_string(),
                "src/keyed.ts:33 value_callee".to_string(),
            ],
            vec!["services/server/src/server.ts:16 unread_expression".to_string()],
            vec![
                "src/keyed.ts:5 unread_expression".to_string(),
                "src/keyed.ts:6 unread_expression".to_string(),
            ],
        ),
    );
}

/// carrick#4562: one service imports `child_process` and `node:child_process`.
/// Both `.on` calls on a spawned process reach `ChildProcess.on` through the
/// member's declaration: each is a possible call and an unread site whose
/// slot is `kind`, never one whose callee went unread. The answer key is
/// `tests/fixtures/runtime-module-spellings/README.md`.
#[test]
fn a_package_imported_by_two_spellings_reaches_its_label_at_each() {
    let blobs = scan_fixture("runtime-module-spellings");
    assert_eq!(blobs.len(), 1, "one service, one blob: {:?}", blobs.keys());
    let blob: serde_json::Value =
        serde_json::from_str(blobs.values().next().expect("the runner's blob")).unwrap();
    for file in ["src/run.ts", "src/watch.ts"] {
        let lead = blob["possible_calls"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|lead| lead["file_path"] == file && lead["line_number"] == 5)
            .unwrap_or_else(|| panic!("{file}:5 no lead: {}", blob["possible_calls"]));
        assert_eq!(lead["kind"], "pubsub", "{lead}");
        assert_eq!(lead["role"], "consumer", "{lead}");
        let sites: Vec<&serde_json::Value> = blob["unread_sites"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|site| site["file"] == file && site["line"] == 5)
            .collect();
        assert!(
            sites.iter().any(|site| site["slot"] == "kind"
                && site["labelled_end"]["export"] == "ChildProcess"
                && site["labelled_end"]["member"] == "on"),
            "{file}:5 {sites:?}"
        );
        assert!(
            sites.iter().all(|site| site["slot"] != "callee"),
            "{file}:5 {sites:?}"
        );
    }
}

/// Every blob's helper queue as `(file, name, waiting)`, in queue order.
fn claim_queue(blobs: &Blobs) -> Vec<(String, String, u64)> {
    blobs
        .values()
        .flat_map(|text| {
            let blob: serde_json::Value = serde_json::from_str(text).unwrap();
            blob["claim_queue"].as_array().cloned().unwrap_or_default()
        })
        .map(|entry| {
            (
                entry["definition"]["file"].as_str().unwrap().to_string(),
                entry["definition"]["name"].as_str().unwrap().to_string(),
                entry["waiting"].as_u64().unwrap(),
            )
        })
        .collect()
}

/// The helper queue. A house helper three files call sends through an
/// interface whose two bodies disagree (one sends, one keeps the request in
/// memory): it waits with its three callers and with its own call through
/// the interface, whose member has no body to ask about. A method whose
/// `fetch` reads its URL from an injected field waits on itself, and so does
/// the sending body, whose path parameter no caller binds through the
/// interface. Ties order by file.
#[test]
fn the_helper_queue_lists_each_definition_waiting_sites_stop_on() {
    let blobs = scan_fixture("claim-queue");
    assert_eq!(
        claim_queue(&blobs),
        vec![
            (
                "src/net/audit.ts".to_string(),
                "AuditClient.post".to_string(),
                4
            ),
            (
                "src/health/ping.ts".to_string(),
                "StatusProbe.pingStatus".to_string(),
                1
            ),
            (
                "src/net/transport.ts".to_string(),
                "DirectTransport.send".to_string(),
                1
            ),
        ],
        "{blobs:?}"
    );
}

/// A procedure (RPC) call's name comes from its router, never from a helper:
/// every saved call whose label is a procedure client's, whatever its stop
/// word (a router outside the repo, an untyped client, a subscription), is
/// in no queue and is not counted as waiting. What is left counted is the
/// two server routes written at module level, which no helper holds.
#[test]
fn a_procedure_call_is_never_queued() {
    let blobs = scan_fixture("procedure-client");
    let mut procedure_sites: Vec<String> = Vec::new();
    for text in blobs.values() {
        let blob: serde_json::Value = serde_json::from_str(text).unwrap();
        for site in blob["unread_sites"].as_array().into_iter().flatten() {
            let package = site["labelled_end"]["package"].as_str().unwrap_or_default();
            if package == "fixture-procs" || package.starts_with("fixture-sub-") {
                procedure_sites.push(format!(
                    "{}:{}",
                    site["file"].as_str().unwrap(),
                    site["line"]
                ));
            }
        }
        assert_eq!(
            blob["claim_queue_unresolved"], 2,
            "{}",
            blob["unread_sites"]
        );
    }
    assert!(
        procedure_sites.len() >= 3,
        "the fixture saves procedure calls: {procedure_sites:?}"
    );
    for text in blobs.values() {
        let blob: serde_json::Value = serde_json::from_str(text).unwrap();
        for entry in blob["claim_queue"].as_array().into_iter().flatten() {
            for sample in entry["sample"].as_array().into_iter().flatten() {
                let sample = sample.as_str().unwrap();
                assert!(
                    !procedure_sites.iter().any(|at| at == sample),
                    "{sample} is queued: {entry}"
                );
            }
        }
    }
}

/// `CARRICK_QUESTION_QUEUE_OUT` is written on a run that uploads nothing,
/// as one object holding each service's entries under its id.
#[test]
fn the_queue_file_is_written_on_a_run_that_does_not_upload() {
    let tmp = tempfile::tempdir().expect("temp dir");
    let repo = tmp.path().join("workspace");
    copy_dir(&fixture_dir("claim-queue").join("repo"), &repo);
    run_git(&repo, &["init", "-q"]);
    run_git(&repo, &["add", "-A"]);
    run_git(&repo, &["commit", "-q", "-m", "init"]);
    let storage = tmp.path().join("storage");
    std::fs::create_dir_all(&storage).unwrap();
    let out = tmp.path().join("questions/queue.json");
    let mut cmd = scan_cmd(
        "claim-queue",
        tmp.path(),
        &repo,
        &storage,
        &tmp.path().join("home"),
    );
    cmd.arg("--no-upload")
        .env("CARRICK_LOCAL_STORAGE_ISOLATE", "1")
        .env("CARRICK_QUESTION_QUEUE_OUT", &out);
    let output = cmd.output().expect("spawn carrick");
    assert!(
        output.status.success(),
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let written: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&out).expect("the queue file is written")).unwrap();
    assert_eq!(written["version"], "carrick.question-queue/1");
    let names: Vec<(&str, &str, u64)> = written["claim_queue"]
        .as_array()
        .unwrap()
        .iter()
        .map(|entry| {
            (
                entry["service"].as_str().unwrap(),
                entry["definition"]["name"].as_str().unwrap(),
                entry["waiting"].as_u64().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        names
            .iter()
            .map(|(_, name, waiting)| (*name, *waiting))
            .collect::<Vec<_>>(),
        vec![
            ("AuditClient.post", 4),
            ("StatusProbe.pingStatus", 1),
            ("DirectTransport.send", 1)
        ],
        "{written}"
    );
    assert!(names.iter().all(|(service, _, _)| !service.is_empty()));
}

/// One offline scan of the fixture `name`, reading the kept house claims in
/// `claims` (`CARRICK_HOUSE_CLAIMS`) when given.
fn scan_with_claims(name: &str, claims: Option<&Path>) -> Blobs {
    let tmp = tempfile::tempdir().expect("temp dir");
    let repo = tmp.path().join("workspace");
    copy_dir(&fixture_dir(name).join("repo"), &repo);
    run_git(&repo, &["init", "-q"]);
    run_git(&repo, &["add", "-A"]);
    run_git(&repo, &["commit", "-q", "-m", "init"]);
    let storage = tmp.path().join("storage");
    std::fs::create_dir_all(&storage).unwrap();
    let mut cmd = scan_cmd(name, tmp.path(), &repo, &storage, &tmp.path().join("home"));
    cmd.env("CARRICK_LOCAL_STORAGE_ISOLATE", "1")
        .env_remove("CARRICK_PROGRESS");
    match claims {
        Some(path) => cmd.env("CARRICK_HOUSE_CLAIMS", path),
        None => cmd.env_remove("CARRICK_HOUSE_CLAIMS"),
    };
    run_scan(&mut cmd, &storage).0
}

/// The one blob of `blobs`.
fn one_blob(blobs: Blobs) -> serde_json::Value {
    assert_eq!(blobs.len(), 1, "{blobs:?}");
    serde_json::from_str(blobs.values().next().unwrap()).unwrap()
}

/// The fixture `house-claims`, scanned once with its kept claims and once
/// without, shared by every test that reads it.
fn house_claims_scans() -> &'static (serde_json::Value, serde_json::Value) {
    static SCANS: std::sync::OnceLock<(serde_json::Value, serde_json::Value)> =
        std::sync::OnceLock::new();
    SCANS.get_or_init(|| {
        let claims = fixture_dir("house-claims").join("house-claims.json");
        (
            one_blob(scan_with_claims("house-claims", Some(&claims))),
            one_blob(scan_with_claims("house-claims", None)),
        )
    })
}

/// One scan of the fixture `house-claims` with its claims file edited by
/// `edit` (handed the `claims` array).
fn scan_with_edited_claims(edit: impl FnOnce(&mut serde_json::Value)) -> serde_json::Value {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("claims.json");
    let mut file: serde_json::Value = serde_json::from_slice(
        &std::fs::read(fixture_dir("house-claims").join("house-claims.json")).unwrap(),
    )
    .unwrap();
    edit(&mut file["claims"]);
    std::fs::write(&path, serde_json::to_vec(&file).unwrap()).unwrap();
    one_blob(scan_with_claims("house-claims", Some(&path)))
}

/// The claim rows of `blob` at `file` (a `file:line` prefix), as
/// [`house_call_rows`] writes them.
fn claim_rows_at(blob: &serde_json::Value, file: &str) -> Vec<String> {
    house_call_rows(blob)
        .into_iter()
        .filter(|row| row.starts_with(file) && !row.ends_with(" -"))
        .collect()
}

/// Every unread site of `blob` as `file:line`.
fn unread_at(blob: &serde_json::Value) -> Vec<String> {
    blob["unread_sites"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|site| format!("{}:{}", site["file"].as_str().unwrap(), site["line"]))
        .collect()
}

/// The stop word of the unread site at `at` (`file:line`), if one is there.
fn unread_reason(blob: &serde_json::Value, at: &str) -> Option<String> {
    blob["unread_sites"]
        .as_array()?
        .iter()
        .find(|site| format!("{}:{}", site["file"].as_str().unwrap(), site["line"]) == at)
        .and_then(|site| site["reason"].as_str())
        .map(str::to_string)
}

/// A claim on a pub/sub wrapper and one on a socket wrapper state their
/// rows at the callers, as an HTTP claim does.
#[test]
fn message_and_socket_claims_state_rows_at_their_callers() {
    let (with, without) = house_claims_scans();
    assert_eq!(
        claim_rows_at(with, "src/events"),
        vec![
            "src/events/use.ts:4 - orders.created model literal",
            "src/events/use.ts:8 - presence:online model literal",
        ],
        "{:#?}",
        house_call_rows(with)
    );
    assert!(claim_rows_at(without, "src/events").is_empty());
    assert!(!unread_at(with).contains(&"src/events/use.ts:4".to_string()));
    assert!(!unread_at(with).contains(&"src/events/use.ts:8".to_string()));
}

/// A waiting site whose wrapper's question has a status and no applied
/// answer says so in its stop word: `pending` for an unasked question,
/// `stale` for an answer about the wrapper's old text. Without claims each
/// keeps the walk's word.
#[test]
fn a_question_status_is_the_stop_word_at_its_waiting_sites() {
    let (with, without) = house_claims_scans();
    assert_eq!(
        unread_reason(with, "src/events/publisher.ts:10").as_deref(),
        Some("question_pending")
    );
    assert_eq!(
        unread_reason(with, "src/net/transport.ts:7").as_deref(),
        Some("question_stale")
    );
    assert_eq!(
        unread_reason(without, "src/events/publisher.ts:10").as_deref(),
        Some("name_never_bound")
    );
    assert_eq!(
        unread_reason(without, "src/net/transport.ts:7").as_deref(),
        Some("name_never_bound")
    );
}

/// Every call row of `blob` as `file:line METHOD path source claim-base`,
/// sorted; `claim-base` is `-` on a row no claim stated.
fn house_call_rows(blob: &serde_json::Value) -> Vec<String> {
    let mut out: Vec<String> = blob["calls"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|row| {
            format!(
                "{} {} {} {} {}",
                row["file_path"].as_str().unwrap_or_default(),
                row["key"]["method"].as_str().unwrap_or("-"),
                row["key"]["path"]
                    .as_str()
                    .or(row["key"]["name"].as_str())
                    .or(row["key"]["topic"].as_str())
                    .or(row["key"]["event"].as_str())
                    .unwrap_or_default(),
                row["resolution_source"].as_str().unwrap_or("-"),
                row["claim"]["base"].as_str().unwrap_or("-"),
            )
        })
        .collect();
    out.sort();
    out
}

/// W2 (the model-built index plan), rule (a): a name in pieces, made of a
/// constant the wrapper imports, text inside its template and the caller's
/// argument, is the constant's origin and the caller's path at each of the
/// three callers. Each row is `model` with a `claim` mark naming the wrapper,
/// on the call row and on its graph row, and its site is read.
#[test]
fn a_claim_states_the_constant_origin_at_each_caller() {
    let (with, _) = house_claims_scans();
    let rows: Vec<String> = ["src/billing", "src/orders", "src/users"]
        .iter()
        .flat_map(|file| claim_rows_at(with, file))
        .collect();
    assert_eq!(
        rows,
        vec![
            "src/billing/charge.ts:4 POST https://audit.example.test/v1/audit/billing model literal",
            "src/orders/cancel.ts:4 POST https://audit.example.test/v1/audit/orders/${id}/cancel model literal",
            "src/orders/place.ts:4 POST https://audit.example.test/v1/audit/orders model literal",
            "src/users/signup.ts:4 POST https://audit.example.test/v1/audit/users model literal",
        ],
        "{:#?}",
        house_call_rows(with)
    );
    let mark = serde_json::json!({
        "definition": {
            "file": "src/net/audit.ts",
            "name": "AuditClient.post",
            "occurrence": 1,
            "line": 7,
            "sha256": "3cb76baeb418b70df54f29a11807f2479b27dc51a2a31f323654ce749451a84a"
        },
        "base": "literal"
    });
    let call = with["calls"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["file_path"] == "src/orders/place.ts:4")
        .unwrap();
    assert_eq!(call["claim"], mark);
    let graph = with["mount_graph"]["data_calls"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["file_location"] == "src/orders/place.ts:4")
        .unwrap();
    assert_eq!(graph["claim"], mark);
    assert_eq!(graph["resolution_source"], "model");
    assert!(!unread_at(with).contains(&"src/orders/place.ts:4".to_string()));
    // The wrapper's own call through the interface needs its parameter,
    // which no caller fills there: it states nothing and still waits.
    assert!(claim_rows_at(with, "src/net/audit.ts").is_empty());
    assert!(unread_at(with).contains(&"src/net/audit.ts:8".to_string()));
}

/// W2 rule (a): a name or base the resolver reads as an expression and not
/// as a value (a field set from a parsed file, a caller's argument read from
/// one) is one opaque value with an `injected` base (R11a), never the
/// quote's text. A base slot the caller leaves out (and the wrapper gives no
/// default) is `unresolved`, never "no base": the row is not read as a path
/// on this service and pairs with nothing.
#[test]
fn a_claim_name_nothing_reads_is_an_unresolved_value() {
    let (with, _) = house_claims_scans();
    assert_eq!(
        claim_rows_at(with, "src/health/ping.ts"),
        vec!["src/health/ping.ts:5 GET ${this.statusUrl} model injected"]
    );
    assert_eq!(
        claim_rows_at(with, "src/reports/custom.ts"),
        vec!["src/reports/custom.ts:6 GET ${target.url} model injected"]
    );
    // Keyed as every call row is (a leading value no env var names is not
    // part of the key); the mark says the base is unresolved, which W3's
    // guard reads to pair it with nothing.
    assert_eq!(
        claim_rows_at(with, "src/reports/hosted.ts"),
        vec!["src/reports/hosted.ts:4 GET /reports/hosted model unresolved"]
    );
}

/// R11a: a base the code injects at run time (a class field the constructor
/// sets from its parameter) is read as an expression and not as a value:
/// the row's mark is `injected`, as `row.base` says, and not `unresolved`.
#[test]
fn a_claim_whose_base_is_a_constructor_field_reads_injected() {
    let (with, _) = house_claims_scans();
    assert_eq!(
        claim_rows_at(with, "src/reports/field.ts"),
        vec!["src/reports/field.ts:12 POST /field/status model injected"]
    );
    // The mark reads what the graph row's own base reads.
    let graph = with["mount_graph"]["data_calls"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["file_location"] == "src/reports/field.ts:12")
        .unwrap();
    assert_eq!(graph["claim"]["base"], "injected", "{graph}");
    assert_eq!(graph["base"]["kind"], "injected", "{graph}");
}

/// W2 rule (b): every HTTP claim row states a method the code proves, or
/// there is no row. One wrapper over `fetch(url, init)` and four callers: no
/// `init` is GET, `{ method: "POST" }` is POST; a variable and a spread
/// state nothing. Over an in-house wire (not a labelled call with a
/// default) nothing is stated. A method the wrapper takes as a parameter
/// is read at each caller (`PUT`), never inside the wrapper.
#[test]
fn a_claim_states_only_a_method_the_code_proves() {
    let (with, _) = house_claims_scans();
    assert_eq!(
        claim_rows_at(with, "src/reports/many.ts"),
        vec![
            "src/reports/many.ts:7 GET ${targets.plain} model injected",
            "src/reports/many.ts:8 POST ${targets.posted} model injected",
        ]
    );
    assert!(claim_rows_at(with, "src/tunnel/client.ts").is_empty());
    assert_eq!(
        claim_rows_at(with, "src/tunnel/use.ts"),
        vec!["src/tunnel/use.ts:12 PUT /tunnel/send model relative"]
    );
    assert!(
        house_call_rows(with)
            .iter()
            .filter(|row| !row.ends_with(" -"))
            .all(|row| !row.contains(" UNKNOWN ")),
        "{:#?}",
        house_call_rows(with)
    );
}

/// W2 rules (c) and (d): an op named by a member (no wire text) and one
/// with a typed piece state nothing, and their sites still wait.
#[test]
fn a_claim_op_with_no_wire_name_or_a_typed_piece_states_nothing() {
    let (with, _) = house_claims_scans();
    // FetchWire.request's only op types a path piece.
    assert!(claim_rows_at(with, "src/tunnel/client.ts:7").is_empty());
    assert!(unread_at(with).contains(&"src/tunnel/client.ts:7".to_string()));
}

/// A caller's own enclosing parameter in one path segment is an ordinary
/// path parameter, rendered as the walk renders it (this corrects the fix
/// round of #5533, which withheld every such row). A caller that hands its
/// parameter on as the whole path states nothing (`parameter_unfilled`), and
/// so does a read inside the wrapper itself.
#[test]
fn a_claim_caller_parameter_in_a_segment_is_a_path_parameter() {
    let (with, _) = house_claims_scans();
    assert_eq!(
        claim_rows_at(with, "src/orders/cancel.ts"),
        vec![
            "src/orders/cancel.ts:4 POST https://audit.example.test/v1/audit/orders/${id}/cancel model literal"
        ],
        "{:#?}",
        house_call_rows(with)
    );
    assert!(claim_rows_at(with, "src/orders/forward.ts").is_empty());
    assert!(claim_rows_at(with, "src/net/audit.ts").is_empty());
}

/// R11b: a claim's quote reads any run of whitespace as one, as the
/// runner's check does: a sink quote over two lines with other indentation
/// is found, inside the function and by its occurrence.
#[test]
fn a_claim_quote_matches_across_whitespace_runs() {
    let (with, _) = house_claims_scans();
    assert_eq!(
        claim_rows_at(with, "src/reports/wrapped.ts"),
        vec![
            "src/reports/wrapped.ts:10 POST https://wrapped.example.test/wrapped/b model literal",
            "src/reports/wrapped.ts:9 POST https://wrapped.example.test/wrapped/a model literal",
        ],
        "{:#?}",
        house_call_rows(with)
    );
}

/// W2: one request, one row, down a chain of claimed wrappers. `auditOrders`
/// calls `AuditClient.post` with a literal path: the call inside it states
/// the request, and `auditOrders`'s caller, read all the same, does not
/// state it again.
#[test]
fn a_claim_states_a_request_once_where_the_wrapper_decides_it() {
    let (with, _) = house_claims_scans();
    assert_eq!(
        claim_rows_at(with, "src/net/chain.ts"),
        vec!["src/net/chain.ts:4 POST https://audit.example.test/v1/audit/orders model literal"]
    );
    assert!(claim_rows_at(with, "src/orders/bulk.ts").is_empty());
    assert!(!unread_at(with).contains(&"src/orders/bulk.ts:4".to_string()));
}

/// W2: a quote is read inside the function the answer names. A name quote
/// and a sink quote whose named function does not hold them state nothing,
/// at the wrapper's own call and at its callers alike.
#[test]
fn a_quote_outside_its_named_function_states_nothing() {
    let edited = scan_with_edited_claims(|claims| {
        for claim in claims.as_array_mut().unwrap() {
            let name = claim["definition"]["name"].as_str().unwrap().to_string();
            if claim["answer"].is_null() {
                continue;
            }
            let op = &mut claim["answer"]["ops"][0];
            if name == "StatusProbe.pingStatus" {
                op["name"]["in_function"] = serde_json::json!("probeElsewhere");
            }
            if name == "AuditClient.post" {
                op["sink"]["in_function"] = serde_json::json!("missing");
            }
        }
    });
    assert!(claim_rows_at(&edited, "src/health/ping.ts").is_empty());
    assert!(claim_rows_at(&edited, "src/orders/place.ts").is_empty());
    // An untouched claim still states its row.
    assert_eq!(claim_rows_at(&edited, "src/reports/custom.ts").len(), 1);
}

/// W2: a claim whose definition changed since it was kept states nothing,
/// and its site still waits; the same claim with the definition's own hash
/// states its row.
#[test]
fn a_stale_claim_states_nothing() {
    let (with, _) = house_claims_scans();
    assert!(claim_rows_at(with, "src/health/beat.ts:13").is_empty());
    assert!(unread_at(with).contains(&"src/health/beat.ts:13".to_string()));
    let tmp = tempfile::tempdir().unwrap();
    let fresh = tmp.path().join("claims.json");
    let mut file: serde_json::Value = serde_json::from_slice(
        &std::fs::read(fixture_dir("house-claims").join("house-claims.json")).unwrap(),
    )
    .unwrap();
    let queue = one_blob(scan_with_claims("house-claims", None));
    let current = queue["claim_queue"]
        .as_array()
        .unwrap()
        .iter()
        .find(|entry| entry["definition"]["name"] == "Pulse.pulse")
        .map(|entry| entry["definition"]["sha256"].clone())
        .unwrap();
    for claim in file["claims"].as_array_mut().unwrap() {
        if claim["definition"]["name"] == "Pulse.pulse" {
            claim["definition"]["sha256"] = current.clone();
        }
    }
    std::fs::write(&fresh, serde_json::to_vec(&file).unwrap()).unwrap();
    let applied = one_blob(scan_with_claims("house-claims", Some(&fresh)));
    assert_eq!(
        claim_rows_at(&applied, "src/health/beat.ts:13"),
        vec!["src/health/beat.ts:13 GET ${this.url} model injected"]
    );
}

/// W2: a claim row whose operation a row at its place already states is
/// dropped and counted on the boundary record; the site is read.
#[test]
fn a_claim_row_a_row_already_states_is_shadowed() {
    let (with, _) = house_claims_scans();
    assert!(claim_rows_at(with, "src/health/beat.ts:6").is_empty());
    assert_eq!(with["boundary"]["claim_rows_shadowed"], 1);
    assert!(!unread_at(with).contains(&"src/health/beat.ts:6".to_string()));
}

/// W2: the blob keeps every valid claim the scan read, of every status,
/// without its service; a stale claim (its definition changed) is not kept.
/// A claim names its service as the queue file does; another service's
/// claims state nothing here.
#[test]
fn the_blob_keeps_the_claims_it_read_for_its_own_service() {
    let (with, _) = house_claims_scans();
    assert_eq!(with["house_claims"]["version"], "carrick.house-claims/1");
    let kept = with["house_claims"]["claims"].as_array().unwrap();
    let names: Vec<&str> = kept
        .iter()
        .map(|claim| claim["definition"]["name"].as_str().unwrap())
        .collect();
    // Sixteen valid claims: the pending one is kept with the answered.
    assert_eq!(kept.len(), 16, "{names:?}");
    assert!(names.contains(&"BusPublisher.publish"));
    assert!(!names.contains(&"Pulse.pulse") && !names.contains(&"DirectTransport.send"));
    assert!(kept.iter().all(|claim| claim.get("service").is_none()));
    // An answer of none is kept, with no answer to apply.
    let none = scan_with_edited_claims(|claims| {
        for claim in claims.as_array_mut().unwrap() {
            if claim["definition"]["name"] == "FetchWire.request" {
                claim["status"] = serde_json::json!("none");
                claim["reason"] = serde_json::json!("in_process");
                claim.as_object_mut().unwrap().remove("answer");
            }
        }
    });
    assert!(
        none["house_claims"]["claims"]
            .as_array()
            .unwrap()
            .iter()
            .any(|claim| claim["definition"]["name"] == "FetchWire.request"
                && claim["status"] == "none")
    );
    let tmp = tempfile::tempdir().unwrap();
    let elsewhere = tmp.path().join("claims.json");
    let text = std::fs::read_to_string(fixture_dir("house-claims").join("house-claims.json"))
        .unwrap()
        .replace("\"service\": \"workspace\"", "\"service\": \"elsewhere\"");
    std::fs::write(&elsewhere, text).unwrap();
    let other = one_blob(scan_with_claims("house-claims", Some(&elsewhere)));
    assert!(
        house_call_rows(&other)
            .iter()
            .all(|row| row.ends_with(" -"))
    );
    assert!(other.get("house_claims").is_none());
}

/// Two scans of the fixture `house-claims` on one store and cache, as the
/// runner's scan 1 and scan 2 run (or a push after an index): the first reads
/// `first` (`CARRICK_HOUSE_CLAIMS`), then `edit` changes the tree and commits,
/// then the second reads `second`.
fn scan_twice_with_claims(
    first: Option<&Path>,
    edit: impl FnOnce(&Path),
    second: Option<&Path>,
) -> (serde_json::Value, serde_json::Value) {
    let tmp = tempfile::tempdir().expect("temp dir");
    let repo = tmp.path().join("workspace");
    copy_dir(&fixture_dir("house-claims").join("repo"), &repo);
    run_git(&repo, &["init", "-q"]);
    run_git(&repo, &["add", "-A"]);
    run_git(&repo, &["commit", "-q", "-m", "init"]);
    let storage = tmp.path().join("storage");
    std::fs::create_dir_all(&storage).unwrap();
    let mut cmd = scan_cmd(
        "house-claims",
        tmp.path(),
        &repo,
        &storage,
        &tmp.path().join("home"),
    );
    cmd.env("CARRICK_LOCAL_STORAGE_ISOLATE", "1")
        .env_remove("CARRICK_PROGRESS");
    let set = |cmd: &mut Command, claims: Option<&Path>| match claims {
        Some(path) => {
            cmd.env("CARRICK_HOUSE_CLAIMS", path);
        }
        None => {
            cmd.env_remove("CARRICK_HOUSE_CLAIMS");
        }
    };
    set(&mut cmd, first);
    let one = one_blob(run_scan(&mut cmd, &storage).0);
    edit(&repo);
    run_git(&repo, &["add", "-A"]);
    run_git(&repo, &["commit", "-q", "--allow-empty", "-m", "edit"]);
    cmd.env_remove("CARRICK_LOCAL_STORAGE_ISOLATE");
    set(&mut cmd, second);
    let two = one_blob(run_scan(&mut cmd, &storage).0);
    (one, two)
}

/// How many call rows of `blob` a claim stated.
fn claim_row_count(blob: &serde_json::Value) -> usize {
    house_call_rows(blob)
        .into_iter()
        .filter(|row| !row.ends_with(" -"))
        .count()
}

/// W2: the runner applies claims on a second scan over the first one's store
/// and cache. A later scan given no answers file (a push, a pull request, a
/// local check) reads the claims the stored index kept, and states the same
/// rows (plan test 7).
#[test]
fn kept_claims_apply_on_a_later_scan_without_the_answers_file() {
    let claims = fixture_dir("house-claims").join("house-claims.json");
    let (cold, warm) = scan_twice_with_claims(None, |_| {}, Some(&claims));
    assert_eq!(claim_row_count(&cold), 0);
    assert_eq!(
        claim_row_count(&warm),
        claim_row_count(&house_claims_scans().0)
    );
    let (cold, warm) = scan_twice_with_claims(Some(&claims), |_| {}, None);
    assert!(claim_row_count(&cold) > 0);
    assert_eq!(house_call_rows(&warm), house_call_rows(&cold));
    assert_eq!(warm["house_claims"], cold["house_claims"]);
}

/// W2: a change that edits a claimed wrapper makes its kept claim stale: the
/// scan states none of its rows (they are read again once the wrapper is
/// asked about again), keeps no claim for it, and every other claim's rows
/// stand (plan test 10, the head's side).
#[test]
fn an_edited_wrapper_states_no_row_from_its_kept_claim() {
    let claims = fixture_dir("house-claims").join("house-claims.json");
    let (before, after) = scan_twice_with_claims(
        Some(&claims),
        |repo| {
            let file = repo.join("src/net/audit.ts");
            let text = std::fs::read_to_string(&file)
                .unwrap()
                .replace("/v1/audit/", "/v2/audit/");
            std::fs::write(file, text).unwrap();
        },
        None,
    );
    assert_eq!(claim_rows_at(&before, "src/orders/place.ts").len(), 1);
    assert!(claim_rows_at(&after, "src/orders/place.ts").is_empty());
    assert_eq!(
        unread_reason(&after, "src/orders/place.ts:4").as_deref(),
        Some("question_stale")
    );
    assert!(
        after["house_claims"]["claims"]
            .as_array()
            .unwrap()
            .iter()
            .all(|claim| claim["definition"]["name"] != "AuditClient.post")
    );
    assert_eq!(claim_rows_at(&after, "src/health/ping.ts").len(), 1);
}

/// `CARRICK_READER_OFF=1`: no per-file reader answer reaches the index (the
/// mock reader's rows are gone), and every other row stands.
#[test]
fn the_reader_off_switch_states_no_reader_row() {
    let reader_rows = |blob: &serde_json::Value| {
        blob["calls"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|row| row["resolution_source"] == "model" && row.get("claim").is_none())
            .count()
    };
    let on = &house_claims_scans().1;
    assert!(reader_rows(on) > 0, "{:#?}", house_call_rows(on));
    let tmp = tempfile::tempdir().expect("temp dir");
    let repo = tmp.path().join("workspace");
    copy_dir(&fixture_dir("house-claims").join("repo"), &repo);
    run_git(&repo, &["init", "-q"]);
    run_git(&repo, &["add", "-A"]);
    run_git(&repo, &["commit", "-q", "-m", "init"]);
    let storage = tmp.path().join("storage");
    std::fs::create_dir_all(&storage).unwrap();
    let mut cmd = scan_cmd(
        "house-claims",
        tmp.path(),
        &repo,
        &storage,
        &tmp.path().join("home"),
    );
    cmd.env("CARRICK_LOCAL_STORAGE_ISOLATE", "1")
        .env("CARRICK_READER_OFF", "1")
        .env_remove("CARRICK_PROGRESS")
        .env_remove("CARRICK_HOUSE_CLAIMS");
    let off = one_blob(run_scan(&mut cmd, &storage).0);
    assert_eq!(reader_rows(&off), 0, "{:#?}", house_call_rows(&off));
    // The rows the code decided stand.
    let decided = |blob: &serde_json::Value| -> Vec<String> {
        house_call_rows(blob)
            .into_iter()
            .filter(|row| row.contains(" request_summary "))
            .collect()
    };
    assert_eq!(decided(&off), decided(on));
}

/// W2 fallback: a call the walk reads keeps its row byte for byte with the
/// claims loaded; only the caller it stopped at gains a stated row. A scan
/// without claims writes no claim row, no `house_claims` and no shadowed
/// count.
#[test]
fn a_claim_never_touches_a_site_the_walk_read() {
    let (with, without) = house_claims_scans();
    let at = |blob: &serde_json::Value, file: &str| -> Vec<serde_json::Value> {
        blob["calls"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|row| {
                row["file_path"]
                    .as_str()
                    .is_some_and(|path| path.starts_with(file))
            })
            .cloned()
            .collect()
    };
    let read = at(without, "src/reports/daily.ts");
    assert!(!read.is_empty(), "{:#?}", house_call_rows(without));
    assert_eq!(at(with, "src/reports/daily.ts"), read);
    assert!(at(without, "src/reports/custom.ts").is_empty());
    assert!(
        house_call_rows(without)
            .iter()
            .all(|row| row.ends_with(" -"))
    );
    assert!(without.get("house_claims").is_none());
    assert!(without["boundary"].get("claim_rows_shadowed").is_none());
    assert!(
        without["mount_graph"]["data_calls"]
            .as_array()
            .unwrap()
            .iter()
            .all(|row| row.get("claim").is_none())
    );
    // Every row the scan without claims holds, the scan with them holds too.
    let rows_with = house_call_rows(with);
    for row in house_call_rows(without) {
        assert!(rows_with.contains(&row), "{row} lost: {rows_with:#?}");
    }
}

/// One offline scan of the fixture `house-claims-shared` (a shared client
/// package holding a wrapper, and an app whose files call it), reading the
/// kept house claims in `claims` when given. `edit` is handed the committed
/// copy's root before it is committed. The stored blobs and the queue file
/// the run wrote.
fn scan_shared(claims: Option<&Path>, edit: impl FnOnce(&Path)) -> (Blobs, serde_json::Value) {
    let tmp = tempfile::tempdir().expect("temp dir");
    let repo = tmp.path().join("workspace");
    copy_dir(&fixture_dir("house-claims-shared").join("repo"), &repo);
    edit(&repo);
    run_git(&repo, &["init", "-q"]);
    run_git(&repo, &["add", "-A"]);
    run_git(&repo, &["commit", "-q", "-m", "init"]);
    let storage = tmp.path().join("storage");
    std::fs::create_dir_all(&storage).unwrap();
    let out = tmp.path().join("questions/queue.json");
    let mut cmd = scan_cmd(
        "house-claims-shared",
        tmp.path(),
        &repo,
        &storage,
        &tmp.path().join("home"),
    );
    cmd.env("CARRICK_LOCAL_STORAGE_ISOLATE", "1")
        .env("CARRICK_QUESTION_QUEUE_OUT", &out)
        .env_remove("CARRICK_PROGRESS");
    match claims {
        Some(path) => cmd.env("CARRICK_HOUSE_CLAIMS", path),
        None => cmd.env_remove("CARRICK_HOUSE_CLAIMS"),
    };
    let blobs = run_scan(&mut cmd, &storage).0;
    let queue = serde_json::from_slice(&std::fs::read(&out).expect("the queue file is written"))
        .expect("the queue file is JSON");
    (blobs, queue)
}

/// The queue entries of `service` in a queue file.
fn queued_for<'q>(queue: &'q serde_json::Value, service: &str) -> Vec<&'q serde_json::Value> {
    queue["claim_queue"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|entry| entry["service"] == service)
        .collect()
}

/// The fixture's own kept answer, `house-claims-shared/house-claims.json`.
fn shared_claims() -> PathBuf {
    fixture_dir("house-claims-shared").join("house-claims.json")
}

/// The app's `claim_queue[]` entry for the wrapper `sendTo`, if it lists one.
fn app_entry(queue: &serde_json::Value) -> Option<&serde_json::Value> {
    queued_for(queue, "app")
        .into_iter()
        .find(|entry| entry["definition"]["name"] == "sendTo")
}

/// The count `blob` states for `cause` among its waiting sites with no
/// definition to ask about, and whether the causes sum to the total.
fn unresolved_for(blob: &serde_json::Value, cause: &str) -> (u64, bool) {
    let causes = blob["claim_queue_unresolved_by_cause"].as_object();
    let sum: u64 = causes
        .map(|causes| causes.values().map(|n| n.as_u64().unwrap()).sum())
        .unwrap_or(0);
    let of = causes
        .and_then(|causes| causes.get(cause))
        .and_then(|n| n.as_u64())
        .unwrap_or(0);
    (
        of,
        sum == blob["claim_queue_unresolved"].as_u64().unwrap_or(0),
    )
}

/// A wrapper in another package of the repository, read where it stands
/// (carrick#5538): the app whose files call it queues it with the identity
/// the package's own scan gives it (file, line, sha256), and none of its
/// sites is left under `other_service`.
#[test]
fn a_wrapper_in_another_package_is_queued_for_the_app_that_calls_it() {
    let (blobs, queue) = scan_shared(None, |_| {});
    let own = queued_for(&queue, "client");
    let own = own
        .iter()
        .find(|entry| entry["definition"]["name"] == "sendTo")
        .unwrap_or_else(|| panic!("the package queues its wrapper: {queue}"));
    let entry = app_entry(&queue).unwrap_or_else(|| panic!("the app queues the wrapper: {queue}"));
    assert_eq!(entry["definition"], own["definition"]);
    assert_eq!(entry["waiting"], 2, "{entry}");
    assert_eq!(
        entry["sample"],
        serde_json::json!(["apps/web/src/custom.ts:6", "apps/web/src/hook.ts:6"])
    );
    assert_eq!(
        unresolved_for(&blob_of(&blobs, "app"), "other_service"),
        (0, true)
    );
}

/// A kept answer for that wrapper (named for the app, as the queue file
/// names it) states a row at each of the app's call sites, marked `model`
/// and `claim`, and the sites are read; the package, which the answer does
/// not name, states none.
#[test]
fn a_kept_answer_about_a_wrapper_in_another_package_states_rows_at_the_apps_sites() {
    let (blobs, _) = scan_shared(Some(&shared_claims()), |_| {});
    let app = blob_of(&blobs, "app");
    assert_eq!(
        claim_rows_at(&app, "apps/web/src/custom.ts"),
        vec!["apps/web/src/custom.ts:6 GET ${target.url} model injected"]
    );
    assert_eq!(
        claim_rows_at(&app, "apps/web/src/hook.ts"),
        vec!["apps/web/src/hook.ts:6 GET ${settings.hook} model injected"]
    );
    let marked: Vec<&serde_json::Value> = app["calls"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|row| row.get("claim").is_some())
        .collect();
    assert_eq!(marked.len(), 2);
    for row in marked {
        assert_eq!(row["claim"]["definition"]["name"], "sendTo");
        assert_eq!(
            row["claim"]["definition"]["file"],
            "packages/client/src/send.ts"
        );
    }
    assert!(!unread_at(&app).contains(&"apps/web/src/custom.ts:6".to_string()));
    assert!(!unread_at(&app).contains(&"apps/web/src/hook.ts:6".to_string()));
    assert_eq!(app["house_claims"]["claims"].as_array().unwrap().len(), 1);
    let client = blob_of(&blobs, "client");
    assert!(
        house_call_rows(&client)
            .iter()
            .all(|row| row.ends_with(" -")),
        "{:#?}",
        house_call_rows(&client)
    );
    assert!(client.get("house_claims").is_none());
}

/// Editing the wrapper's body in its own package makes the app's kept answer
/// stale: the app states no row, keeps no claim, and its sites wait again
/// under the wrapper's new hash.
#[test]
fn editing_the_wrapper_in_another_package_makes_the_apps_answer_stale() {
    let (blobs, queue) = scan_shared(Some(&shared_claims()), |repo| {
        let send = repo.join("packages/client/src/send.ts");
        let text = std::fs::read_to_string(&send).unwrap();
        std::fs::write(
            &send,
            text.replace(
                "  await fetch(url);",
                "  // a later edit\n  await fetch(url);",
            ),
        )
        .unwrap();
    });
    let app = blob_of(&blobs, "app");
    assert!(
        claim_rows_at(&app, "apps/web/src").is_empty(),
        "{:#?}",
        house_call_rows(&app)
    );
    assert!(app.get("house_claims").is_none());
    assert!(unread_at(&app).contains(&"apps/web/src/custom.ts:6".to_string()));
    let entry = app_entry(&queue).expect("the app queues the edited wrapper");
    assert_ne!(
        entry["definition"]["sha256"],
        "940ad6ed08965275ab565bef35c82823f11e767f41513e2fad4b753101d2694a"
    );
}

/// A wrapper in a file outside the repository root is never read: the
/// app's sites stay unresolved, no entry is queued, no kept answer states a
/// row, and the causes still sum to the total.
#[test]
fn a_wrapper_outside_the_repository_root_stays_unresolved() {
    let (blobs, queue) = scan_shared(Some(&shared_claims()), |repo| {
        let outside = repo.parent().unwrap().join("outside");
        copy_dir(&repo.join("packages/client"), &outside.join("client"));
        std::fs::remove_dir_all(repo.join("packages")).unwrap();
        std::fs::write(
            repo.join("carrick.json"),
            r#"{ "services": [ { "name": "app", "directory": "apps/web", "tsconfig": "tsconfig.json" } ] }"#,
        )
        .unwrap();
        let tsconfig = repo.join("apps/web/tsconfig.json");
        let text = std::fs::read_to_string(&tsconfig).unwrap();
        std::fs::write(
            &tsconfig,
            text.replace(
                "../../packages/client/src/index.ts",
                "../../../outside/client/src/index.ts",
            ),
        )
        .unwrap();
    });
    assert!(app_entry(&queue).is_none(), "{queue}");
    let app = blob_of(&blobs, "app");
    assert!(
        claim_rows_at(&app, "apps/web/src").is_empty(),
        "{:#?}",
        house_call_rows(&app)
    );
    assert!(unresolved_for(&app, "other_service").1);
}

/// The fixture `house-claims-tails`, scanned once with its kept answer for
/// `send(schema, url, init)` (carrick#5563).
fn tails_scan() -> &'static serde_json::Value {
    static SCAN: std::sync::OnceLock<serde_json::Value> = std::sync::OnceLock::new();
    SCAN.get_or_init(|| {
        let claims = fixture_dir("house-claims-tails").join("house-claims.json");
        one_blob(scan_with_claims("house-claims-tails", Some(&claims)))
    })
}

/// Every call row of `blob` at `file` (a `file:line` prefix), as
/// [`house_call_rows`] writes them, claim rows or not.
fn call_rows_at(blob: &serde_json::Value, file: &str) -> Vec<String> {
    house_call_rows(blob)
        .into_iter()
        .filter(|row| row.starts_with(file))
        .collect()
}

/// carrick#5563: a URL written whole at the call, whose tail is a query that
/// a conditional adds or leaves out, is its path with the query dropped, read
/// by the one per-file reader every caller's argument goes through. A direct
/// `fetch` and a caller of a wrapper the walk reads through state it from the
/// walk; a caller of a wrapper the walk cannot read through (`Hub.get`, over
/// an interface with two bodies) states it from the wrapper's kept answer.
#[test]
fn a_conditional_query_tail_is_the_path_at_a_wrapper_caller_and_a_direct_fetch() {
    let blob = tails_scan();
    for (file, want) in [
        (
            "src/direct/zones-relative.ts",
            "src/direct/zones-relative.ts:2 GET /api/v2/timezones request_summary -",
        ),
        (
            "src/api/zones-relative.ts",
            "src/api/zones-relative.ts:4 GET /api/v2/timezones request_summary -",
        ),
        (
            "src/api/zones.ts",
            "src/api/zones.ts:6 GET ${process.env.ZONES_API_URL}/api/v1/timezones request_summary -",
        ),
        (
            "src/api/hub-use.ts:4",
            "src/api/hub-use.ts:4 GET /api/v7/timezones model relative",
        ),
    ] {
        assert_eq!(
            call_rows_at(blob, file),
            vec![want],
            "{:#?}",
            house_call_rows(blob)
        );
        let at = want.split(' ').next().unwrap();
        assert!(!unread_at(blob).contains(&at.to_string()), "{at}");
    }
}

/// carrick#5563: a `const` holding a template whose tail is a conditional
/// query, passed to a wrapper, reads as the direct `fetch` of the same local
/// reads it: the query dropped, the caller's own parameters that fill whole
/// segments kept as path parameters. Through `Hub.get` the kept answer
/// states it.
#[test]
fn a_local_with_a_conditional_query_tail_is_read_at_a_wrapper_caller() {
    let blob = tails_scan();
    for (file, want) in [
        (
            "src/direct/records-const.ts",
            "src/direct/records-const.ts:7 GET ${process.env.RECORDS_API_URL}/v1/archive/${encodeURIComponent(id)}/${io}/records request_summary -",
        ),
        (
            "src/api/records-const.ts",
            "src/api/records-const.ts:9 GET ${process.env.RECORDS_API_URL}/v1/archive/${encodeURIComponent(id)}/${io}/records request_summary -",
        ),
        (
            "src/api/hub-use.ts:9",
            "src/api/hub-use.ts:9 GET /api/v7/archive/:id/records model relative",
        ),
    ] {
        assert_eq!(
            call_rows_at(blob, file),
            vec![want],
            "{:#?}",
            house_call_rows(blob)
        );
    }
}

/// carrick#5563: what is right to stop keeps stopping. A conditional tail
/// that changes the path states nothing, through the walk or a kept answer;
/// a caller handing on its own parameter leaves the row to its own callers.
/// A URL read from a response stays one value nothing reads, as a kept
/// answer writes any such value (W2): a row that pairs with nothing.
#[test]
fn a_conditional_path_tail_and_a_handed_on_parameter_still_stop() {
    let blob = tails_scan();
    for at in [
        "src/api/stops.ts:4",
        "src/api/stops.ts:14",
        "src/api/hub-use.ts:13",
    ] {
        assert!(unread_at(blob).contains(&at.to_string()), "{at}");
        assert!(
            call_rows_at(blob, &format!("{at} ")).is_empty(),
            "{:#?}",
            house_call_rows(blob)
        );
    }
    assert_eq!(
        unread_reason(blob, "src/api/stops.ts:14").as_deref(),
        Some("name_never_bound")
    );
    assert_eq!(
        call_rows_at(blob, "src/api/stops.ts:10 "),
        vec!["src/api/stops.ts:10 GET ${page.next} model injected"]
    );
}
