//! Real scan -> incremental replay -> local read projection, with synthetic
//! authenticated cache data and a refused loopback proxy. No remote network,
//! model, upload or developer credential is used.
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::process::Command;

#[path = "support/real_packages.rs"]
mod real_packages;

/// The binary, with the variable the hidden facts-only build needs: these
/// tests build their read model with `__local-index`, which nothing a
/// customer runs can start (carrick#5321).
fn carrick_command() -> std::process::Command {
    let mut command = std::process::Command::new(env!("CARGO_BIN_EXE_carrick"));
    command.env("CARRICK_TEST_LOCAL_INDEX", "1");
    command
}

const TOKEN: &str = "synthetic-hosted-reader";

fn git(path: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .arg("-C")
        .arg(path)
        .args(args)
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .env_remove("GIT_INDEX_FILE")
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).unwrap().trim().into()
}

fn spawn(root: &Path, args: &[&str], token: Option<&str>) -> std::process::Output {
    let mut command = carrick_command();
    command
        .args(args)
        .current_dir(root)
        .env_remove("CARRICK_TOKEN")
        .env("XDG_CONFIG_HOME", root.join("empty-config"))
        .env("HTTPS_PROXY", "http://127.0.0.1:1")
        .env("https_proxy", "http://127.0.0.1:1")
        .env("ALL_PROXY", "http://127.0.0.1:1")
        .env("NO_PROXY", "")
        .env("no_proxy", "")
        .env_remove("CARRICK_LOCAL_STORAGE_DIR")
        .env_remove("CARRICK_LOCAL_HOSTED_PREVIOUS")
        .env_remove("CARRICK_MOCK_ALL");
    // A refresh scans the tree and asks the library store about the packages
    // installed in it. The store is out of reach here, so a test that installs
    // a package writes the store's answer for it to `<root>/cassettes`, and
    // only the refresh reads it from there.
    let cassettes = root.join("cassettes");
    if args.first() == Some(&"__local-index")
        && cassettes.join("library-claims/default.json").is_file()
    {
        command.env("CARRICK_MOCK_ALL", "1").env(
            "CARRICK_MOCK_FIXTURE_DIR",
            format!("{}/", cassettes.display()),
        );
    }
    if let Some(token) = token {
        command.env("CARRICK_TOKEN", token);
    }
    command.output().unwrap()
}

fn body(args: &[&str], output: &std::process::Output) -> Value {
    if args.contains(&"--json") {
        serde_json::from_slice(&output.stdout).unwrap()
    } else {
        Value::String(String::from_utf8(output.stdout.clone()).unwrap())
    }
}

fn run(root: &Path, args: &[&str], token: Option<&str>) -> Value {
    let output = spawn(root, args, token);
    assert!(
        output.status.success(),
        "{args:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    body(args, &output)
}

/// A read the CLI refuses, and the body it prints anyway.
///
/// `check` exits 1 when it cannot answer at all, so that a script can tell
/// "no contract problems" from "no answer" (carrick#1023 item 2). The refusal
/// body is still on stdout, which is what every reader of it depends on.
fn refused(root: &Path, args: &[&str], token: Option<&str>) -> Value {
    let output = spawn(root, args, token);
    assert_eq!(
        output.status.code(),
        Some(1),
        "{args:?} was expected to refuse: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    body(args, &output)
}

fn init_repo(path: &Path) -> String {
    git(path, &["init", "-q"]);
    git(path, &["config", "user.email", "fixture@carrick.test"]);
    git(path, &["config", "user.name", "fixture"]);
    git(path, &["add", "."]);
    git(path, &["commit", "-qm", "fixture"]);
    git(path, &["rev-parse", "HEAD"])
}

fn blobs(root: &Path) -> Vec<Value> {
    std::fs::read_dir(root.join(".carrick/repos"))
        .unwrap()
        .map(|e| e.unwrap().path())
        // Blobs only: a type-reach record sits beside each (carrick#3101).
        .filter(|path| path.extension().is_some_and(|ext| ext == "json"))
        .map(|path| serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap())
        .collect()
}

fn snapshot(root: &Path, local: &str, data: &[Value]) -> Value {
    let mut hash = Sha256::new();
    hash.update(b"https://api.carrick.tools\0");
    hash.update(TOKEN.as_bytes());
    let value = json!({
        "identity":format!("{:x}",hash.finalize()), "checked_at":"2026-09-10T10:00:00Z",
        "resolution": {
            "schema":"carrick.resolve-repos/0", "workspace":{"slug":"fixture","billing_tier":"free","installed":true},
            "allowance_sentence":"Candidates not refreshed since 2026-09-09.",
            "repos":[{"full_name":format!("example/{local}"),"connected":true,"project_id":"project-1","project_slug":"fixture",
                "services":data.iter().filter(|b| b["repo_name"] == local).map(|b| json!({"service":b["service_name"].as_str().unwrap_or(local),"hash":b["commit_hash"],"updated_at":"2026-09-09T10:00:00Z","scanner_version":"0.3.58"})).collect::<Vec<_>>() }],
            "project_repos":[{"project_slug":"fixture","repos":data.iter().map(|b| format!("example/{}", b["repo_name"].as_str().unwrap())).collect::<Vec<_>>() }]
        },
        "projects":{"project-1":data}
    });
    save_snapshot(root, &value);
    value
}
fn save_snapshot(root: &Path, value: &Value) {
    std::fs::create_dir_all(root.join(".carrick/hosted")).unwrap();
    std::fs::write(
        root.join(".carrick/hosted/snapshot.json"),
        serde_json::to_vec(value).unwrap(),
    )
    .unwrap();
}
fn check(root: &Path, file: &str) -> Value {
    run(
        root,
        &["check", file, "--workspace", ".", "--json"],
        Some(TOKEN),
    )
}

#[test]
fn hosted_replay_tracks_working_tree_and_authentication_through_real_scan() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let repo = root.join("orders");
    std::fs::create_dir(&repo).unwrap();
    let source = "declare const app: { get(path: string, handler: () => unknown): void };\nfunction handler() { return { id: 1 }; }\napp.get(\"/hosted\", handler);\nfetch(\"https://example.test/local\", { method: \"GET\" });\n";
    std::fs::write(repo.join("app.ts"), source).unwrap();
    std::fs::write(
        repo.join("package.json"),
        r#"{"name":"orders","version":"1.0.0","dependencies":{"@remix-run/node":"^2.0.0"}}"#,
    )
    .unwrap();
    std::fs::write(
        repo.join("carrick.json"),
        r#"{"service_name":"orders","include":["."]}"#,
    )
    .unwrap();
    std::fs::create_dir_all(repo.join("app/routes")).unwrap();
    std::fs::write(
        repo.join("app/routes/local.ts"),
        "export async function loader() { return { local: true }; }\n",
    )
    .unwrap();
    let commit = init_repo(&repo);
    git(
        &repo,
        &[
            "remote",
            "add",
            "origin",
            "https://github.com/example/orders.git",
        ],
    );
    std::fs::write(
        root.join("carrick-workspace.json"),
        r#"{"repos":["orders"]}"#,
    )
    .unwrap();
    run(root, &["__local-index", "--workspace", "."], None);
    let baseline = check(root, "orders/app.ts");
    assert_eq!(baseline["hosted_state"], "not_signed_in");
    let mut hosted = blobs(root).remove(0);
    let start = source.find("app.get(").unwrap() + 1;
    let end = start + "app.get(\"/hosted\", handler)".len();
    hosted["file_results"] = json!({"app.ts":{"mounts":[],"data_calls":[],"endpoints":[{
        "candidate_id":format!("span:{start}-{end}"),"line_number":3,"owner_node":"app","method":"GET","path":"/hosted",
        "handler_name":"handler","pattern_matched":"fixture","call_expression_span_start":start,"call_expression_span_end":end,
        "resolution_source":"model"
    }]}});
    hosted["cached_detection"]["notes"] = json!("hosted detection marker");
    hosted["cached_guidance"]["http"]["triage_hints"] = json!("hosted guidance marker");
    hosted["cached_extraction_config"] = json!({"rules":[]});
    let original = snapshot(root, "orders", &[hosted]);
    // One file ahead of the hosted commit, so the refresh scans and replays
    // the hosted answers: a tree still at that commit is read in from the
    // hosted blob as it is, and this blob's answers were never turned into
    // rows (carrick#985).
    std::fs::write(repo.join("ahead.ts"), "export const ahead = 1;\n").unwrap();
    run(root, &["__local-index", "--workspace", "."], Some(TOKEN));
    let enriched = check(root, "orders/app.ts");
    assert_eq!(enriched["hosted_state"], "enriched", "{enriched:#}");
    assert!(
        enriched["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["path"] == "/hosted" && r["source"] == "candidate"),
        "{enriched:#}"
    );
    let local = check(root, "orders/app/routes/local.ts");
    assert!(
        local["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["path"] == "/local" && r["source"] == "fact"),
        "{local:#}"
    );
    assert_eq!(enriched["hosted"]["commit"], commit);
    assert_eq!(enriched["boundary"]["candidates_withheld_changed_files"], 0);
    assert!(
        enriched["boundary_note"]
            .as_str()
            .unwrap()
            .contains("could not refresh")
    );
    assert!(
        enriched["boundary_note"]
            .as_str()
            .unwrap()
            .ends_with("Candidates not refreshed since 2026-09-09.")
    );
    let wrong_account = refused(
        root,
        &["check", "orders/app.ts", "--workspace", ".", "--json"],
        Some("another-workspace-token"),
    );
    assert_eq!(wrong_account["error"], "index_unreadable");
    // The free re-read is the fix, and the switch below proves it: `carrick
    // index` is the model scan that uploads (carrick#1574).
    assert!(
        wrong_account["message"]
            .as_str()
            .unwrap()
            .ends_with("Run carrick login, then carrick refresh."),
        "{wrong_account:#}"
    );
    let signed_out = run(root, &["status", "--workspace", ".", "--json"], None);
    assert_eq!(signed_out["error"], "index_unreadable");
    let replayed = blobs(root).remove(0);
    assert_eq!(
        replayed["cached_detection"]["notes"],
        "hosted detection marker"
    );
    assert_eq!(
        replayed["cached_guidance"]["http"]["triage_hints"],
        "hosted guidance marker"
    );
    assert_eq!(replayed["cached_extraction_config"], json!({"rules":[]}));
    // A manifest change other than its own `version` (carrick#2568)
    // invalidates all three cached model configurations even though the
    // source file itself still matches the hosted commit.
    std::fs::write(
        repo.join("package.json"),
        r#"{"name":"orders","version":"1.0.0","dependencies":{"@remix-run/node":"^2.0.0","express":"^4.18.0"}}"#,
    )
    .unwrap();
    run(root, &["__local-index", "--workspace", "."], Some(TOKEN));
    let changed_manifest = blobs(root).remove(0);
    assert_ne!(
        changed_manifest["cached_detection"]["notes"],
        "hosted detection marker"
    );
    assert_ne!(
        changed_manifest["cached_guidance"]["http"]["triage_hints"],
        "hosted guidance marker"
    );
    assert!(changed_manifest["cached_extraction_config"].is_null());
    git(&repo, &["checkout", "--", "package.json"]);
    // Dirty, staged, and committed changes all withhold the same hosted row.
    std::fs::write(repo.join("app.ts"), source.replace("/hosted", "/edited")).unwrap();
    for phase in 0..3 {
        if phase == 1 {
            git(&repo, &["add", "app.ts"]);
        }
        if phase == 2 {
            git(&repo, &["commit", "-qm", "edit"]);
        }
        run(root, &["__local-index", "--workspace", "."], Some(TOKEN));
        let answer = check(root, "orders/app.ts");
        assert!(
            !answer["items"]
                .as_array()
                .unwrap()
                .iter()
                .any(|r| r["source"] == "candidate"),
            "phase {phase}: {answer:#}"
        );
        assert_eq!(answer["boundary"]["candidates_withheld_changed_files"], 1);
    }
    git(&repo, &["reset", "--hard", &commit]);
    std::fs::remove_file(repo.join("app.ts")).unwrap();
    std::fs::write(
        repo.join("new.ts"),
        "declare const app: any; app.get(\"/new\", () => 1);\n",
    )
    .unwrap();
    run(root, &["__local-index", "--workspace", "."], Some(TOKEN));
    let deleted = check(root, "orders/app.ts");
    assert!(deleted["items"].as_array().unwrap().is_empty());
    assert_eq!(deleted["boundary"]["candidates_withheld_changed_files"], 1);
    assert!(
        !check(root, "orders/new.ts")["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["source"] == "candidate")
    );
    git(&repo, &["checkout", "--", "app.ts"]);
    std::fs::remove_file(repo.join("new.ts")).unwrap();
    for (field, value, state) in [
        (
            "commit_hash",
            json!("0000000000000000000000000000000000000000"),
            "commit_missing",
        ),
        ("cache_version", json!(0), "version_mismatch"),
    ] {
        let mut bad = original.clone();
        bad["projects"]["project-1"][0][field] = value;
        save_snapshot(root, &bad);
        run(root, &["__local-index", "--workspace", "."], Some(TOKEN));
        let answer = check(root, "orders/app.ts");
        assert_eq!(answer["hosted_state"], state);
        assert!(
            !answer["items"]
                .as_array()
                .unwrap()
                .iter()
                .any(|r| r["source"] == "candidate")
        );
    }
    let mut day_one = original.clone();
    day_one["resolution"]["repos"][0]["services"] = json!([]);
    day_one["projects"]["project-1"] = json!([]);
    save_snapshot(root, &day_one);
    run(root, &["__local-index", "--workspace", "."], Some(TOKEN));
    assert_eq!(check(root, "orders/app.ts")["hosted_state"], "no_index_yet");
    day_one["resolution"]["repos"][0] = json!({"full_name":"example/orders","connected":false});
    day_one["resolution"]["project_repos"] = json!([]);
    day_one["projects"] = json!({});
    save_snapshot(root, &day_one);
    run(root, &["__local-index", "--workspace", "."], Some(TOKEN));
    assert_eq!(
        check(root, "orders/app.ts")["hosted_state"],
        "not_connected"
    );
    save_snapshot(root, &original);
    run(
        root,
        &["__local-index", "--workspace", "."],
        Some("another-workspace-token"),
    );
    let switched = check(root, "orders/app.ts");
    assert!(switched["hosted"].is_null());
    assert!(
        !switched["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["source"] == "candidate")
    );
    // Read-only commands ignore even valid-looking credentials and never
    // open a connection to the configured proxy.
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let proxy = format!("http://{}", listener.local_addr().unwrap());
    for args in [
        vec!["check", "orders/app.ts", "--json"],
        vec!["touch", "orders/app.ts", "--json"],
        vec!["status", "--json"],
    ] {
        let output = carrick_command()
            .args(args)
            .args(["--workspace", "."])
            .current_dir(root)
            .env("CARRICK_TOKEN", TOKEN)
            .env("XDG_CONFIG_HOME", root.join("empty-config"))
            .env("HTTPS_PROXY", &proxy)
            .env("https_proxy", &proxy)
            .env("ALL_PROXY", &proxy)
            .env("NO_PROXY", "")
            .env("no_proxy", "")
            .output()
            .unwrap();
        assert!(output.status.success());
        assert!(
            listener.accept().is_err(),
            "read-only command attempted a network request"
        );
    }
    // Losing credentials cannot seed the prior signed-in model rows either.
    run(root, &["__local-index", "--workspace", "."], None);
    assert_eq!(
        check(root, "orders/app.ts")["hosted_state"],
        "not_signed_in"
    );
}

/// A clone that does not hold the commit the hosted index was built at gets
/// none of its rows, and the sentence that says so names the two commands that
/// bring them: `git fetch` in the repo, then `carrick refresh` (carrick#1574).
///
/// `carrick init` again is not one of them. Init reads the recorded hosted
/// state and skips the re-read when the tree has not moved (`localIndexState`
/// in `npm/carrick/src/init/hosted.ts`), and a fetch moves no file of the
/// tree, so a second init answers from the same record. Init's own line is
/// pinned by `npm/carrick/test/init.test.ts` from the status fields asserted
/// here.
#[test]
fn a_fetched_hosted_commit_is_replayed_by_the_refresh_the_sentence_names() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    // What origin holds, outside the workspace: the clone below starts one
    // commit behind it, and the hosted index is built at the newer commit.
    let remote = tempfile::tempdir().unwrap();
    let upstream = remote.path().join("orders");
    std::fs::create_dir(&upstream).unwrap();
    let source = "declare const app: { get(path: string, handler: () => unknown): void };\nfunction handler() { return { id: 1 }; }\napp.get(\"/hosted\", handler);\n";
    std::fs::write(upstream.join("app.ts"), source).unwrap();
    std::fs::write(
        upstream.join("package.json"),
        r#"{"name":"orders","version":"1.0.0"}"#,
    )
    .unwrap();
    std::fs::write(
        upstream.join("carrick.json"),
        r#"{"service_name":"orders","include":["."]}"#,
    )
    .unwrap();
    git(&upstream, &["init", "-q", "-b", "main"]);
    git(&upstream, &["config", "user.email", "fixture@carrick.test"]);
    git(&upstream, &["config", "user.name", "fixture"]);
    git(&upstream, &["add", "."]);
    git(&upstream, &["commit", "-qm", "first"]);
    let repo = root.join("orders");
    git(
        root,
        &[
            "clone",
            "-q",
            upstream.to_str().unwrap(),
            repo.to_str().unwrap(),
        ],
    );
    let url = "https://github.com/example/orders.git";
    git(&repo, &["remote", "set-url", "origin", url]);
    // The commit the hosted index is built at touches no file `app.ts` reads,
    // so every row it holds for `app.ts` applies to this clone once the commit
    // is here. It adds a source file, so the clone is not at the hosted tree
    // and the refresh replays the answers rather than reading the hosted blob
    // in as it is (carrick#985), which this blob's answers would not survive.
    std::fs::write(upstream.join("notes.ts"), "export const notes = 1;\n").unwrap();
    git(&upstream, &["add", "notes.ts"]);
    git(&upstream, &["commit", "-qm", "second"]);
    let hosted_commit = git(&upstream, &["rev-parse", "HEAD"]);
    std::fs::write(
        root.join("carrick-workspace.json"),
        r#"{"repos":["orders"]}"#,
    )
    .unwrap();
    run(root, &["__local-index", "--workspace", "."], None);
    let mut hosted = blobs(root).remove(0);
    hosted["commit_hash"] = json!(hosted_commit);
    let start = source.find("app.get(").unwrap() + 1;
    let end = start + "app.get(\"/hosted\", handler)".len();
    hosted["file_results"] = json!({"app.ts":{"mounts":[],"data_calls":[],"endpoints":[{
        "candidate_id":format!("span:{start}-{end}"),"line_number":3,"owner_node":"app","method":"GET","path":"/hosted",
        "handler_name":"handler","pattern_matched":"fixture","call_expression_span_start":start,"call_expression_span_end":end,
        "resolution_source":"model"
    }]}});
    snapshot(root, "orders", &[hosted]);
    let replayed = |answer: &Value| {
        answer["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["path"] == "/hosted" && r["source"] == "candidate")
    };

    run(root, &["__local-index", "--workspace", "."], Some(TOKEN));
    let missing = check(root, "orders/app.ts");
    assert_eq!(missing["hosted_state"], "commit_missing", "{missing:#}");
    assert!(!replayed(&missing), "{missing:#}");
    let status = run(root, &["status", "--workspace", ".", "--json"], Some(TOKEN));
    let note = status["services"][0]["boundary_note"].as_str().unwrap();
    let short = &hosted_commit[..7];
    assert!(
        note.contains(&format!(
            "hosted index at {short}, which this clone does not have; candidates not replayed. \
             Run `git fetch` in orders, then `carrick refresh`."
        )),
        "{note}"
    );
    // What `carrick init` builds its line from (`missingCommits` in the npm
    // CLI): the full commit on the service's `hosted` row, the repo path, and
    // no `source`, because the row stands for one written before the field.
    let service = &status["services"][0];
    assert_eq!(service["hosted"]["commit"], hosted_commit.as_str());
    assert!(service["hosted"].get("source").is_none(), "{service:#}");
    assert!(
        service["repo"].as_str().unwrap().ends_with("orders"),
        "{service:#}"
    );

    // The fetch the sentence names, from the remote `origin` names. Only the
    // transport is redirected to the directory above; the remote itself stays
    // the owner/repo URL the hosted index is asked about.
    git(
        &repo,
        &[
            "-c",
            &format!("url.{}.insteadOf={url}", upstream.display()),
            "fetch",
            "-q",
        ],
    );
    assert_eq!(git(&repo, &["remote", "get-url", "origin"]), url);
    // A fetch moves no file of the tree: the working copy is still the older
    // commit, which is what makes this the next command and not a re-scan of
    // changed files.
    assert_ne!(git(&repo, &["rev-parse", "HEAD"]), hosted_commit);
    // Fetched, and not read yet: the state is the one the last refresh
    // recorded and the tree has not moved, so `carrick init` again finds the
    // index current and prints the same line, which still names the read that
    // is owed.
    let fetched_only = run(root, &["status", "--workspace", ".", "--json"], Some(TOKEN));
    assert_eq!(
        fetched_only["services"][0]["hosted_state"],
        "commit_missing"
    );
    assert_eq!(fetched_only["services"][0]["changed_since_index"], 0);
    assert_eq!(fetched_only["services"][0]["boundary_note"], note);

    run(root, &["__local-index", "--workspace", "."], Some(TOKEN));
    let fetched = check(root, "orders/app.ts");
    assert_eq!(fetched["hosted_state"], "enriched", "{fetched:#}");
    assert_eq!(fetched["hosted"]["commit"], hosted_commit.as_str());
    assert!(replayed(&fetched), "{fetched:#}");
}

fn copy_tree(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        if entry.file_type().unwrap().is_dir() {
            copy_tree(&entry.path(), &to.join(entry.file_name()));
        } else {
            std::fs::copy(entry.path(), to.join(entry.file_name())).unwrap();
        }
    }
}

#[test]
fn hosted_only_counterpart_keeps_real_type_verdict_and_has_no_local_navigation() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let fixtures =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/local-mode-workspace");
    for name in ["catalog-web", "inventory-svc"] {
        let repo = root.join(name);
        copy_tree(&fixtures.join(name), &repo);
        std::fs::write(
            repo.join("carrick.json"),
            format!("{{\"name\":\"{name}\"}}"),
        )
        .unwrap();
        init_repo(&repo);
        git(
            &repo,
            &[
                "remote",
                "add",
                "origin",
                &format!("https://github.com/example/{name}.git"),
            ],
        );
    }
    std::fs::write(
        root.join("carrick-workspace.json"),
        r#"{"repos":["catalog-web","inventory-svc"]}"#,
    )
    .unwrap();
    run(root, &["__local-index", "--workspace", "."], None);
    let before = check(root, "inventory-svc/src/inventory.ts");
    let data = blobs(root);
    std::fs::remove_dir_all(root.join("catalog-web")).unwrap();
    std::fs::write(
        root.join("carrick-workspace.json"),
        r#"{"repos":["inventory-svc"]}"#,
    )
    .unwrap();
    snapshot(root, "inventory-svc", &data);
    run(root, &["__local-index", "--workspace", "."], Some(TOKEN));
    let after = check(root, "inventory-svc/src/inventory.ts");
    assert!(!after["items"].as_array().unwrap().is_empty());
    assert_eq!(
        before["items"].as_array().unwrap().len(),
        after["items"].as_array().unwrap().len()
    );
    for (prior, current) in before["items"]
        .as_array()
        .unwrap()
        .iter()
        .zip(after["items"].as_array().unwrap())
    {
        assert_eq!(prior["verdict"]["state"], "resolved", "{prior:#}");
        assert_eq!(prior["verdict"]["result"], "compatible", "{prior:#}");
        assert_eq!(prior["verdict"], current["verdict"]);
        let counterparts = current["counterparts"].as_array().unwrap();
        assert!(!counterparts.is_empty(), "{current:#}");
        assert!(
            counterparts
                .iter()
                .all(|c| c["repo"].is_null() && c["remote"] == "example/catalog-web"),
            "{counterparts:#?}"
        );
    }
    // The exact native payload enters the npm decoder, both real hooks,
    // and the LSP server over stdio.
    use std::io::Write;
    let status = run(root, &["status", "--workspace", ".", "--json"], Some(TOKEN));
    // Per-service boundary detail is `carrick status`'s to print; the session
    // start no longer carries it (carrick#3871).
    let status_text = run(root, &["status", "--workspace", "."], Some(TOKEN));
    assert!(
        status_text
            .as_str()
            .unwrap()
            .contains(status["services"][0]["boundary_lines"][0].as_str().unwrap()),
        "carrick status lost the boundary line: {status_text}"
    );
    let mut node = Command::new("node")
        .arg(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/hosted-consumer.mjs"))
        .env(
            "CARRICK_CONSUMER_SOURCE",
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("npm/carrick"),
        )
        .env("XDG_CONFIG_HOME", root.join("empty-config"))
        .env_remove("CARRICK_TOKEN")
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    node.stdin
        .take()
        .unwrap()
        .write_all(
            &serde_json::to_vec(&json!({"check":after,"status":status,"root":root})).unwrap(),
        )
        .unwrap();
    let output = node.wait_with_output().unwrap();
    assert!(
        output.status.success(),
        "npm consumer seam: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let read_model: Value =
        serde_json::from_slice(&std::fs::read(root.join(".carrick/index.json")).unwrap()).unwrap();
    assert_eq!(read_model["repos"].as_array().unwrap().len(), 1);
    assert_eq!(read_model["repos"][0]["name"], "inventory-svc");
    // A local directory can share the hosted-only repo's basename while its
    // origin and service identify a different repository.
    std::fs::rename(root.join("inventory-svc"), root.join("catalog-web")).unwrap();
    std::fs::write(
        root.join("carrick-workspace.json"),
        r#"{"repos":["catalog-web"]}"#,
    )
    .unwrap();
    run(root, &["__local-index", "--workspace", "."], Some(TOKEN));
    let collision = check(root, "catalog-web/src/inventory.ts");
    assert_eq!(collision["service"], "inventory-svc");
    assert_eq!(
        collision["items"][0]["counterparts"][0]["remote"],
        "example/catalog-web"
    );
    assert!(collision["items"][0]["counterparts"][0]["repo"].is_null());
    let model: Value =
        serde_json::from_slice(&std::fs::read(root.join(".carrick/index.json")).unwrap()).unwrap();
    assert_eq!(model["repos"][0]["services"].as_array().unwrap().len(), 1);
    assert_eq!(model["repos"][0]["services"][0]["name"], "inventory-svc");
    assert!(
        model["repos"][0]["files"]
            .get("app/routes/api.v1.widgets.$widgetId.ts")
            .is_none()
    );
    assert!(
        blobs(root)
            .iter()
            .all(|b| b["service_name"] == "inventory-svc")
    );
}

/// A repo whose hosted index was written with a `carrick.json` its tree does
/// not hold is re-read with that config, not a derived one (carrick#2221).
///
/// The tree is an npm workspace whose manifests derive `@scope/a` and
/// `@scope/b`; the hosted index names the services `a` and `b`, declares the
/// env var the call is built on, and leaves a generated folder out. Read with
/// the derived split, no local service has a hosted match and both read
/// `read_failed`; read with the hosted configs, both are enriched, the call
/// pairs with the route, and the excluded file states nothing.
#[test]
fn a_refresh_without_carrick_json_reads_with_the_hosted_config() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let repo = root.join("shop");
    std::fs::create_dir_all(repo.join("packages/a/generated")).unwrap();
    std::fs::create_dir_all(repo.join("packages/b")).unwrap();
    std::fs::write(
        repo.join("package.json"),
        r#"{"name":"shop","private":true,"workspaces":["packages/*"]}"#,
    )
    .unwrap();
    std::fs::write(
        repo.join("packages/a/package.json"),
        r#"{"name":"@scope/a","version":"1.0.0"}"#,
    )
    .unwrap();
    std::fs::write(
        repo.join("packages/b/package.json"),
        r#"{"name":"@scope/b","version":"1.0.0","dependencies":{"express":"^4.18.0"}}"#,
    )
    .unwrap();
    std::fs::write(
        repo.join("packages/a/orders.ts"),
        "export async function listOrders(): Promise<unknown> {\n  const res = await fetch(process.env.API_URL + \"/orders\");\n  return res.json();\n}\n",
    )
    .unwrap();
    std::fs::write(
        repo.join("packages/a/generated/client.ts"),
        "export async function generated(): Promise<unknown> {\n  const res = await fetch(process.env.API_URL + \"/generated\");\n  return res.json();\n}\n",
    )
    .unwrap();
    let server = "import express from \"express\";\nconst app = express();\napp.get(\"/orders\", (_req, res) => {\n  res.json([{ id: 1 }]);\n});\nexport default app;\n";
    std::fs::write(repo.join("packages/b/server.ts"), server).unwrap();
    real_packages::install(&repo, &["express"]);
    real_packages::write_claims(&root.join("cassettes"), &["express"]);
    init_repo(&repo);
    git(
        &repo,
        &[
            "remote",
            "add",
            "origin",
            "https://github.com/example/shop.git",
        ],
    );
    std::fs::write(root.join("carrick-workspace.json"), r#"{"repos":["shop"]}"#).unwrap();

    // The config the hosted index is written with, held by the cloud and never
    // committed: one scan with it in the tree writes blobs whose `config_json`
    // is that config, at this HEAD and this release's cache version.
    let config = repo.join("carrick.json");
    std::fs::write(
        &config,
        r#"{"services":[
            {"name":"a","directory":"packages/a","internalEnvVars":["API_URL"],"exclude":["generated/**"]},
            {"name":"b","directory":"packages/b","internalEnvVars":["API_URL"]}
        ]}"#,
    )
    .unwrap();
    run(root, &["__local-index", "--workspace", "."], None);
    let call = |line: u32, path: &str| {
        json!({"candidate_id":format!("@line:{line}"),"line_number":line,
            "target":format!("${{process.env.API_URL}}{path}"),"method":"GET","pattern_matched":"fetch(",
            "call_expression_text":null,"call_expression_line":line,
            "payload_expression_text":null,"payload_expression_line":null})
    };
    // Spans are 1-based and end after the call's closing parenthesis.
    let at = server.find("app.get(").unwrap();
    let start = at + 1;
    let end = start + server[at..].find("});").unwrap() + 2;
    let mut hosted = blobs(root);
    for blob in &mut hosted {
        blob["file_results"] = if blob["service_name"] == "a" {
            json!({
                "packages/a/orders.ts":{"mounts":[],"endpoints":[],"data_calls":[call(2, "/orders")]},
                "packages/a/generated/client.ts":{"mounts":[],"endpoints":[],"data_calls":[call(2, "/generated")]}
            })
        } else {
            json!({"packages/b/server.ts":{"mounts":[],"data_calls":[],"endpoints":[{
                "candidate_id":format!("span:{start}-{end}"),"line_number":3,"owner_node":"app","method":"GET",
                "path":"/orders","handler_name":"handler","pattern_matched":"fixture",
                "call_expression_span_start":start,"call_expression_span_end":end,"resolution_source":"model"
            }]}})
        };
    }
    // `snapshot` lists a repo once per blob; the project holds `shop` once.
    let mut stored = snapshot(root, "shop", &hosted);
    stored["resolution"]["project_repos"][0]["repos"] = json!(["example/shop"]);
    save_snapshot(root, &stored);
    std::fs::remove_file(&config).unwrap();
    // One file ahead of the hosted commit in each service, so the refresh
    // scans both with the hosted configs and replays the answers rather than
    // carrying the hosted blobs in as they are (carrick#985, carrick#2840).
    for service in ["a", "b"] {
        std::fs::write(
            repo.join(format!("packages/{service}/ahead.ts")),
            "export const ahead = 1;\n",
        )
        .unwrap();
    }

    run(root, &["__local-index", "--workspace", "."], Some(TOKEN));
    let status = run(root, &["status", "--workspace", ".", "--json"], Some(TOKEN));
    let states: Vec<(String, String)> = status["services"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| {
            (
                s["service"].as_str().unwrap().to_string(),
                s["hosted_state"].as_str().unwrap().to_string(),
            )
        })
        .collect();
    assert_eq!(
        states,
        [
            ("a".to_string(), "enriched".to_string()),
            ("b".to_string(), "enriched".to_string())
        ],
        "{status:#}"
    );
    let orders = check(root, "shop/packages/a/orders.ts");
    assert!(
        orders["items"].as_array().unwrap().iter().any(|item| {
            item["kind"] == "call"
                && item["path"] == "/orders"
                && item["counterparts"].as_array().unwrap().iter().any(|c| {
                    c["role"] == "producer"
                        && c["service"] == "b"
                        && c["file"] == "packages/b/server.ts"
                })
        }),
        "{orders:#}"
    );
    let excluded = check(root, "shop/packages/a/generated/client.ts");
    assert!(
        excluded["items"].as_array().unwrap().is_empty(),
        "{excluded:#}"
    );
    let local = blobs(root);
    let a = local.iter().find(|b| b["service_name"] == "a").unwrap();
    assert!(
        a["calls"]
            .as_array()
            .unwrap()
            .iter()
            .all(|c| !c["file_path"].as_str().unwrap().contains("generated")),
        "{a:#}"
    );
    assert!(a["function_definitions"].get("generated").is_none());
}

/// One edited file one commit ahead of the hosted index re-reads only the
/// service that owns it: every other service is its hosted blob as it was,
/// even one written by another scanner release (carrick#2840).
#[test]
fn an_edit_in_one_service_re_reads_that_service_and_carries_the_rest() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let repo = root.join("shop");
    std::fs::create_dir_all(repo.join("packages/a")).unwrap();
    std::fs::create_dir_all(repo.join("packages/b")).unwrap();
    std::fs::write(
        repo.join("package.json"),
        r#"{"name":"shop","private":true,"workspaces":["packages/*"]}"#,
    )
    .unwrap();
    std::fs::write(
        repo.join("packages/a/package.json"),
        r#"{"name":"@scope/a","version":"1.0.0"}"#,
    )
    .unwrap();
    std::fs::write(
        repo.join("packages/b/package.json"),
        r#"{"name":"@scope/b","version":"1.0.0","dependencies":{"express":"^4.18.0"}}"#,
    )
    .unwrap();
    std::fs::write(
        repo.join("packages/a/orders.ts"),
        "export async function listOrders(): Promise<unknown> {\n  const res = await fetch(process.env.API_URL + \"/orders\");\n  return res.json();\n}\n",
    )
    .unwrap();
    let server = "import express from \"express\";\nconst app = express();\napp.get(\"/orders\", (_req, res) => {\n  res.json([{ id: 1 }]);\n});\nexport default app;\n";
    std::fs::write(repo.join("packages/b/server.ts"), server).unwrap();
    std::fs::write(
        repo.join("carrick.json"),
        r#"{"services":[
            {"name":"a","directory":"packages/a","internalEnvVars":["API_URL"]},
            {"name":"b","directory":"packages/b","internalEnvVars":["API_URL"]}
        ]}"#,
    )
    .unwrap();
    init_repo(&repo);
    git(
        &repo,
        &[
            "remote",
            "add",
            "origin",
            "https://github.com/example/shop.git",
        ],
    );
    std::fs::write(root.join("carrick-workspace.json"), r#"{"repos":["shop"]}"#).unwrap();

    // The hosted index: what a scan of this commit writes, stamped by another
    // release at a time no run of this test writes.
    run(root, &["__local-index", "--workspace", "."], None);
    const HOSTED_AT: &str = "2020-01-01T00:00:00Z";
    let mut hosted = blobs(root);
    assert_eq!(hosted.len(), 2);
    for blob in &mut hosted {
        blob["scanner_version"] = json!("0.0.1-ci");
        blob["last_updated"] = json!(HOSTED_AT);
    }
    let mut stored = snapshot(root, "shop", &hosted);
    stored["resolution"]["project_repos"][0]["repos"] = json!(["example/shop"]);
    save_snapshot(root, &stored);

    // One uncommitted edit in `b`.
    std::fs::write(
        repo.join("packages/b/server.ts"),
        server.replace(
            "export default app;",
            "export function listRefunds(): number[] {\n  return [];\n}\nexport default app;",
        ),
    )
    .unwrap();
    run(root, &["__local-index", "--workspace", "."], Some(TOKEN));

    let local = blobs(root);
    let of = |name: &str| local.iter().find(|b| b["service_name"] == name).unwrap();
    let a = of("a");
    assert_eq!(a["last_updated"], HOSTED_AT, "`a` was re-read: {a:#}");
    assert_eq!(a["scanner_version"], "0.0.1-ci", "{a:#}");
    let b = of("b");
    assert_ne!(b["last_updated"], HOSTED_AT, "`b` was not re-read: {b:#}");
    assert!(
        b["function_definitions"].get("listRefunds").is_some(),
        "{b:#}"
    );
    let status = run(root, &["status", "--workspace", ".", "--json"], Some(TOKEN));
    let states: Vec<(String, String)> = status["services"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| {
            (
                s["service"].as_str().unwrap().to_string(),
                s["hosted_state"].as_str().unwrap().to_string(),
            )
        })
        .collect();
    assert_eq!(
        states,
        [
            ("a".to_string(), "enriched".to_string()),
            ("b".to_string(), "enriched".to_string())
        ],
        "{status:#}"
    );
}

/// One repo, `orders`, committed once (A) with its hosted index at A held in
/// the snapshot and the local index built from it. Returns the repo and A.
fn indexed_at_hosted(root: &Path) -> (PathBuf, String) {
    let repo = root.join("orders");
    std::fs::create_dir(&repo).unwrap();
    std::fs::write(
        repo.join("app.ts"),
        "declare const app: { get(path: string, handler: () => unknown): void };\nfunction handler() { return { id: 1 }; }\napp.get(\"/orders\", handler);\n",
    )
    .unwrap();
    std::fs::write(
        repo.join("package.json"),
        r#"{"name":"orders","version":"1.0.0"}"#,
    )
    .unwrap();
    std::fs::write(
        repo.join("carrick.json"),
        r#"{"service_name":"orders","include":["."]}"#,
    )
    .unwrap();
    let a = init_repo(&repo);
    git(
        &repo,
        &[
            "remote",
            "add",
            "origin",
            "https://github.com/example/orders.git",
        ],
    );
    std::fs::write(
        root.join("carrick-workspace.json"),
        r#"{"repos":["orders"]}"#,
    )
    .unwrap();
    run(root, &["__local-index", "--workspace", "."], None);
    snapshot(root, "orders", &blobs(root));
    // Signed in, with the cloud out of reach: the index is built from the
    // snapshot at A and bound to this account.
    run(root, &["__local-index", "--workspace", "."], Some(TOKEN));
    (repo, a)
}

/// A repo whose only blob is the hosted copy, held under the hosted
/// repository's name while the checkout's folder is named differently, and not
/// re-scanned: its operations are listed once (carrick#4687). The read model
/// takes the hosted copy under the folder's name, so the copy is the owner's
/// and its rows stand.
#[test]
fn a_hosted_only_repo_under_another_folder_name_lists_its_operations_once() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let repo = root.join("orders-checkout");
    std::fs::create_dir(&repo).unwrap();
    std::fs::write(
        repo.join("app.ts"),
        "declare const app: { get(path: string, handler: () => unknown): void };\nfunction handler() { return { id: 1 }; }\napp.get(\"/orders\", handler);\n",
    )
    .unwrap();
    std::fs::write(
        repo.join("package.json"),
        r#"{"name":"orders","version":"1.0.0"}"#,
    )
    .unwrap();
    std::fs::write(
        repo.join("carrick.json"),
        r#"{"service_name":"orders","include":["."]}"#,
    )
    .unwrap();
    init_repo(&repo);
    git(
        &repo,
        &[
            "remote",
            "add",
            "origin",
            "https://github.com/example/orders.git",
        ],
    );
    std::fs::write(
        root.join("carrick-workspace.json"),
        r#"{"repos":["orders-checkout"]}"#,
    )
    .unwrap();
    run(root, &["__local-index", "--workspace", "."], None);
    // The hosted copy is named for the repository, not the folder.
    let hosted: Vec<Value> = blobs(root)
        .into_iter()
        .map(|mut blob| {
            blob["repo_name"] = json!("orders");
            blob["endpoints"] = json!([{
                "owner": {"App": "app"},
                "key": {"protocol": "http", "method": "GET", "path": "/orders"},
                "params": [], "request_body": null, "response_body": null,
                "handler_name": "handler", "request_type": null, "response_type": null,
                "file_path": "app.ts:3", "provenance": "route",
                "resolution_source": "library_claim",
                "handler_span": {"start_line": 3, "end_line": 3}
            }]);
            blob
        })
        .collect();
    snapshot(root, "orders", &hosted);
    run(root, &["__local-index", "--workspace", "."], Some(TOKEN));

    let answer = run(
        root,
        &[
            "check",
            "orders-checkout/app.ts",
            "--workspace",
            ".",
            "--json",
        ],
        Some(TOKEN),
    );

    let routes: Vec<String> = answer["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| format!("{} {}", item["method"], item["path"]))
        .collect();
    assert_eq!(routes, vec![r#""GET" "/orders""#.to_string()], "{answer:#}");
}

/// `check --changed --json`, whatever it exits with.
fn changed(root: &Path) -> Value {
    let output = spawn(
        root,
        &["check", "--changed", "--workspace", ".", "--json"],
        Some(TOKEN),
    );
    serde_json::from_slice(&output.stdout)
        .unwrap_or_else(|e| panic!("{e}: {}", String::from_utf8_lossy(&output.stderr)))
}

/// Whether a `check --changed` answer refused a read model being rebuilt.
fn met_a_rebuild(answer: &Value) -> bool {
    answer["not_checked"]
        .as_str()
        .is_some_and(|reason| reason.contains("the local index changed while this check read it"))
}

fn index_commits(root: &Path) -> Vec<String> {
    let index: Value =
        serde_json::from_slice(&std::fs::read(root.join(".carrick/index.json")).unwrap()).unwrap();
    index["repos"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|repo| repo["services"].as_array().unwrap().clone())
        .map(|service| service["commit"].as_str().unwrap().to_string())
        .collect()
}

/// Main moved to B and the snapshot moved with it, while the local index
/// stayed at A: the split a move left behind before it rebuilt the read model
/// (READY-A2 P12). Returns B.
fn split_at_a_new_commit(
    root: &Path,
    repo: &Path,
    blobs_at_b: impl Fn(Value) -> Vec<Value>,
) -> String {
    std::fs::write(repo.join("notes.ts"), "export const notes = 1;\n").unwrap();
    git(repo, &["add", "notes.ts"]);
    git(repo, &["commit", "-qm", "main moves on"]);
    let b = git(repo, &["rev-parse", "HEAD"]);
    let mut moved = blobs(root).remove(0);
    moved["commit_hash"] = json!(b);
    snapshot(root, "orders", &blobs_at_b(moved));
    b
}

/// `refresh --hosted-only` over an index left behind its snapshot rebuilds the
/// read model from the snapshot, with no network, so every reader takes one
/// generation: `index.json`, `.carrick/repos` and the Read line's commit.
#[test]
fn a_move_rewrites_the_local_index_the_hooks_read() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let (repo, a) = indexed_at_hosted(root);
    assert_eq!(index_commits(root), vec![a.clone()]);
    let b = split_at_a_new_commit(root, &repo, |moved| vec![moved]);
    // The branch's own work after B touches a manifest. The move takes B as
    // the move rule approved it, and never re-scans the branch.
    std::fs::write(
        repo.join("package.json"),
        r#"{"name":"orders","version":"1.0.1"}"#,
    )
    .unwrap();
    git(&repo, &["commit", "-qam", "the branch's own work"]);
    // What a run killed between the two renames of the swap leaves: the old
    // blobs moved aside into its build folder. The next rebuild sweeps it.
    let interrupted = root.join(".carrick/build-interrupted");
    std::fs::create_dir_all(interrupted.join("replaced")).unwrap();
    std::fs::write(interrupted.join("replaced/0.json"), "{}").unwrap();

    run(root, &["refresh", "--workspace", "."], Some(TOKEN));
    assert!(
        !interrupted.exists(),
        "an interrupted swap's folder is swept"
    );

    assert_eq!(index_commits(root), vec![b.clone()]);
    let local: Vec<Value> = blobs(root)
        .into_iter()
        .map(|blob| blob["commit_hash"].clone())
        .collect();
    assert_eq!(local, vec![json!(b)]);
    assert_eq!(check(root, "orders/app.ts")["index_commit"], json!(b));
    // And the rebuilt model is whole: a reader of `.carrick/repos` takes it.
    std::fs::write(repo.join("notes.ts"), "export const notes = 2;\n").unwrap();
    let after = changed(root);
    assert!(!met_a_rebuild(&after), "{after:#}");
}

/// A rebuild that fails changes neither file: the snapshot and the read model
/// stay one generation, the older one.
#[test]
fn a_rebuild_that_fails_keeps_both_files() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let (repo, a) = indexed_at_hosted(root);
    // Two blobs for one service: the join refuses an ambiguous identity.
    split_at_a_new_commit(root, &repo, |moved| vec![moved.clone(), moved]);
    let index = std::fs::read(root.join(".carrick/index.json")).unwrap();
    let held = std::fs::read(root.join(".carrick/hosted/snapshot.json")).unwrap();

    run(root, &["refresh", "--workspace", "."], Some(TOKEN));

    assert_eq!(
        std::fs::read(root.join(".carrick/index.json")).unwrap(),
        index
    );
    assert_eq!(
        std::fs::read(root.join(".carrick/hosted/snapshot.json")).unwrap(),
        held
    );
    assert_eq!(index_commits(root), vec![a]);
}

/// A snapshot HEAD does not hold is not healed into the read model: the move
/// rule refuses it, as it refuses the network move.
#[test]
fn a_snapshot_head_does_not_hold_is_not_read_in() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let (repo, a) = indexed_at_hosted(root);
    split_at_a_new_commit(root, &repo, |moved| vec![moved]);
    git(&repo, &["checkout", "-q", "--detach", &a]);

    run(root, &["refresh", "--workspace", "."], Some(TOKEN));

    assert_eq!(index_commits(root), vec![a]);
}

/// The probe meets `.carrick/repos` mid-swap (gone, or ahead of `index.json`):
/// it judges nothing in hand and defers, so the edit stays queued for the full
/// re-check. Read against no blobs, every function in the file would read as
/// one the edit added.
#[test]
fn a_probe_that_meets_a_rebuilding_read_model_defers() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let (repo, _) = indexed_at_hosted(root);
    std::fs::write(
        repo.join("app.ts"),
        "declare const app: { get(path: string, handler: () => unknown): void };\nfunction handler() { return { id: 2 }; }\nfunction added() { return 1; }\napp.get(\"/orders\", handler);\n",
    )
    .unwrap();
    std::fs::rename(root.join(".carrick/repos"), root.join("repos-away")).unwrap();

    let answer = run(
        root,
        &[
            "check",
            "orders/app.ts",
            "--workspace",
            ".",
            "--recheck",
            "--no-rescan",
            "--json",
        ],
        Some(TOKEN),
    );

    assert_eq!(answer["recheck"]["deferred"], json!(true), "{answer:#}");
    assert!(
        answer["recheck"].get("new_functions").is_none(),
        "{answer:#}"
    );
}

/// `check --changed` that meets the read model mid-swap states no problem: it
/// says the check did not finish.
#[test]
fn check_changed_that_meets_a_rebuilding_read_model_states_no_problem() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let (repo, _) = indexed_at_hosted(root);
    std::fs::write(
        repo.join("app.ts"),
        "declare const app: { get(path: string, handler: () => unknown): void };\nfunction handler() { return { id: 2 }; }\napp.get(\"/orders/:id\", handler);\n",
    )
    .unwrap();
    // The whole model is read: the edit is checked.
    let whole = changed(root);
    assert!(!met_a_rebuild(&whole), "{whole:#}");
    std::fs::rename(root.join(".carrick/repos"), root.join("repos-away")).unwrap();

    let answer = changed(root);

    assert_eq!(answer["problems"], json!([]), "{answer:#}");
    assert!(met_a_rebuild(&answer), "{answer:#}");
}

/// A snapshot holding several local repos, each its own connected repo.
fn snapshot_of(root: &Path, repos: &[(&str, &[Value])]) {
    let mut hash = Sha256::new();
    hash.update(b"https://api.carrick.tools\0");
    hash.update(TOKEN.as_bytes());
    let data: Vec<Value> = repos
        .iter()
        .flat_map(|(_, blobs)| blobs.iter().cloned())
        .collect();
    let value = json!({
        "identity":format!("{:x}",hash.finalize()), "checked_at":"2026-09-10T10:00:00Z",
        "resolution": {
            "schema":"carrick.resolve-repos/0", "workspace":{"slug":"fixture","billing_tier":"free","installed":true},
            "allowance_sentence":"Candidates not refreshed since 2026-09-09.",
            "repos":repos.iter().map(|(local, blobs)| json!({"full_name":format!("example/{local}"),"connected":true,"project_id":"project-1","project_slug":"fixture",
                "services":blobs.iter().map(|b| json!({"service":b["service_name"].as_str().unwrap_or(local),"hash":b["commit_hash"],"updated_at":"2026-09-09T10:00:00Z","scanner_version":"0.3.58"})).collect::<Vec<_>>() })).collect::<Vec<_>>(),
            "project_repos":[{"project_slug":"fixture","repos":repos.iter().map(|(local, _)| format!("example/{local}")).collect::<Vec<_>>() }]
        },
        "projects":{"project-1":data}
    });
    save_snapshot(root, &value);
}

/// One small service repo at `root/<name>`, committed once, with its origin.
fn service_repo(root: &Path, name: &str) -> PathBuf {
    let repo = root.join(name);
    std::fs::create_dir(&repo).unwrap();
    std::fs::write(
        repo.join("app.ts"),
        format!("declare const app: {{ get(path: string, handler: () => unknown): void }};\nfunction handler() {{ return {{ id: 1 }}; }}\napp.get(\"/{name}\", handler);\n"),
    )
    .unwrap();
    std::fs::write(
        repo.join("package.json"),
        format!(r#"{{"name":"{name}","version":"1.0.0"}}"#),
    )
    .unwrap();
    std::fs::write(
        repo.join("carrick.json"),
        format!(r#"{{"service_name":"{name}","include":["."]}}"#),
    )
    .unwrap();
    init_repo(&repo);
    git(
        &repo,
        &[
            "remote",
            "add",
            "origin",
            &format!("https://github.com/example/{name}.git"),
        ],
    );
    repo
}

/// A move of one repo while `.carrick/repos` is missing (a run killed
/// mid-swap) does not write an index that holds the other repo with no
/// services: the rebuild refuses, and both files stay as they were.
#[test]
fn a_move_with_the_local_blobs_missing_keeps_the_unmoved_repo() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let orders = service_repo(root, "orders");
    service_repo(root, "billing");
    std::fs::write(
        root.join("carrick-workspace.json"),
        r#"{"repos":["orders","billing"]}"#,
    )
    .unwrap();
    run(root, &["__local-index", "--workspace", "."], None);
    let of = |name: &str| -> Vec<Value> {
        blobs(root)
            .into_iter()
            .filter(|blob| blob["repo_name"] == name)
            .collect()
    };
    snapshot_of(
        root,
        &[("orders", &of("orders")), ("billing", &of("billing"))],
    );
    run(root, &["__local-index", "--workspace", "."], Some(TOKEN));
    let services = |index: &Value, name: &str| -> usize {
        index["repos"]
            .as_array()
            .unwrap()
            .iter()
            .find(|repo| repo["name"] == name)
            .map_or(0, |repo| repo["services"].as_array().unwrap().len())
    };
    let read_index = || -> Value {
        serde_json::from_slice(&std::fs::read(root.join(".carrick/index.json")).unwrap()).unwrap()
    };
    assert_eq!(services(&read_index(), "billing"), 1);

    // orders moves on to B; billing does not.
    std::fs::write(orders.join("notes.ts"), "export const notes = 1;\n").unwrap();
    git(&orders, &["add", "notes.ts"]);
    git(&orders, &["commit", "-qm", "main moves on"]);
    let b = git(&orders, &["rev-parse", "HEAD"]);
    let mut moved = of("orders").remove(0);
    moved["commit_hash"] = json!(b);
    snapshot_of(root, &[("orders", &[moved]), ("billing", &of("billing"))]);
    // A run killed between the two renames left no `.carrick/repos`.
    std::fs::rename(root.join(".carrick/repos"), root.join("repos-away")).unwrap();
    let before = std::fs::read(root.join(".carrick/index.json")).unwrap();

    run(root, &["refresh", "--workspace", "."], Some(TOKEN));

    assert_eq!(
        std::fs::read(root.join(".carrick/index.json")).unwrap(),
        before
    );
    assert_eq!(services(&read_index(), "billing"), 1);
}

/// A checkout behind main ran `carrick refresh`, which wrote main's hosted
/// index into the snapshot and scanned the tree at its own commit; then it
/// pulled. The no-network repair applies the move's own test of what it may
/// read in: a snapshot in another cache format is not read in.
#[test]
fn a_snapshot_the_move_would_refuse_is_not_healed_in() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let (repo, a) = indexed_at_hosted(root);
    let branch = git(&repo, &["rev-parse", "--abbrev-ref", "HEAD"]);
    split_at_a_new_commit(root, &repo, |mut moved| {
        moved["cache_version"] = json!(1);
        vec![moved]
    });
    git(&repo, &["checkout", "-q", "--detach", &a]);
    run(root, &["__local-index", "--workspace", "."], Some(TOKEN));
    assert_eq!(index_commits(root), vec![a.clone()]);
    git(&repo, &["checkout", "-q", &branch]);

    run(root, &["refresh", "--workspace", "."], Some(TOKEN));

    assert_eq!(index_commits(root), vec![a]);
}

/// The full re-check meets the read model mid-swap: it judges nothing and
/// says `rebuilding`, which the runner reads as "keep the edit queued", and
/// it is not a clean result (exit 2).
#[test]
fn a_full_recheck_that_meets_a_rebuilding_read_model_keeps_the_edit_queued() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let (repo, _) = indexed_at_hosted(root);
    std::fs::write(
        repo.join("app.ts"),
        "declare const app: { get(path: string, handler: () => unknown): void };\nfunction handler() { return { id: 2 }; }\napp.get(\"/orders\", handler);\n",
    )
    .unwrap();
    std::fs::rename(root.join(".carrick/repos"), root.join("repos-away")).unwrap();

    let output = spawn(
        root,
        &[
            "check",
            "orders/app.ts",
            "--workspace",
            ".",
            "--recheck",
            "--json",
        ],
        Some(TOKEN),
    );
    let answer: Value = serde_json::from_slice(&output.stdout)
        .unwrap_or_else(|e| panic!("{e}: {}", String::from_utf8_lossy(&output.stderr)));

    assert_eq!(answer["recheck"]["ran"], json!("none"), "{answer:#}");
    assert_eq!(answer["recheck"]["rebuilding"], json!(true), "{answer:#}");
    assert_eq!(output.status.code(), Some(2), "{answer:#}");
}
