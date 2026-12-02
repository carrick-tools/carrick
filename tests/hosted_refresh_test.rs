//! `carrick refresh` puts the hosted index on this machine and scans nothing
//! (carrick#5321). A machine with no copy reads the hosted index in whole; a
//! repo whose hosted index is not there yet, or that this checkout cannot read
//! as it is, is left out with its reason, and a later `refresh` brings it in.
//!
//! Offline: the hosted index is a synthetic snapshot under the synthetic
//! credential, the network is a refused loopback proxy, and the blobs in it
//! come from the hidden facts-only build the offline tests use.
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::path::Path;
use std::process::{Command, Output};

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

fn spawn(root: &Path, args: &[&str], token: Option<&str>, local_index: bool) -> Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_carrick"));
    command
        .args(args)
        .current_dir(root)
        .env_remove("CARRICK_TOKEN")
        .env_remove("CARRICK_INTERNAL_SCAN")
        .env("XDG_CONFIG_HOME", root.join("empty-config"))
        .env("HTTPS_PROXY", "http://127.0.0.1:1")
        .env("https_proxy", "http://127.0.0.1:1")
        .env("ALL_PROXY", "http://127.0.0.1:1")
        .env("NO_PROXY", "")
        .env("no_proxy", "")
        .env_remove("CARRICK_LOCAL_STORAGE_DIR")
        .env_remove("CARRICK_LOCAL_HOSTED_PREVIOUS")
        .env_remove("CARRICK_MOCK_ALL");
    if let Some(token) = token {
        command.env("CARRICK_TOKEN", token);
    }
    if local_index {
        command.env("CARRICK_INTERNAL_SCAN", "1");
    }
    command.output().unwrap()
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

fn refresh(root: &Path, token: Option<&str>) -> String {
    let output = spawn(root, &["refresh", "--workspace", "."], token, false);
    assert!(output.status.success(), "refresh: {}", stderr(&output));
    stderr(&output)
}

/// One repo with one route, committed, with an `owner/repo` remote.
fn repo(root: &Path, name: &str) {
    let repo = root.join(name);
    std::fs::create_dir(&repo).unwrap();
    std::fs::write(
        repo.join("app.ts"),
        format!(
            "declare const app: {{ get(path: string, handler: () => unknown): void }};\n\
             app.get(\"/{name}\", () => ({{ id: 1 }}));\n"
        ),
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
    git(&repo, &["init", "-q"]);
    git(&repo, &["config", "user.email", "fixture@carrick.test"]);
    git(&repo, &["config", "user.name", "fixture"]);
    git(&repo, &["add", "."]);
    git(&repo, &["commit", "-qm", "fixture"]);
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

fn workspace(names: &[&str]) -> tempfile::TempDir {
    let temp = tempfile::tempdir().unwrap();
    for name in names {
        repo(temp.path(), name);
    }
    std::fs::write(
        temp.path().join("carrick-workspace.json"),
        json!({ "repos": names }).to_string(),
    )
    .unwrap();
    temp
}

fn local_blobs(root: &Path) -> Vec<Value> {
    let Ok(entries) = std::fs::read_dir(root.join(".carrick/repos")) else {
        return Vec::new();
    };
    entries
        .map(|e| e.unwrap().path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "json"))
        .map(|path| serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap())
        .collect()
}

/// What the cloud would serve for these repos: each one's blob as a scan of
/// this checkout writes it. Built with the hidden facts-only build, then every
/// trace of that build is removed, so the machine starts with no copy.
fn hosted_blobs(root: &Path) -> Vec<Value> {
    let output = spawn(root, &["__local-index", "--workspace", "."], None, true);
    assert!(output.status.success(), "{}", stderr(&output));
    let blobs = local_blobs(root);
    std::fs::remove_dir_all(root.join(".carrick")).unwrap();
    blobs
}

/// The synthetic snapshot of the hosted index holding `blobs`, under the
/// synthetic credential, for the repos `connected`.
fn save_snapshot(root: &Path, connected: &[&str], blobs: &[Value]) {
    let mut hash = Sha256::new();
    hash.update(b"https://api.carrick.tools\0");
    hash.update(TOKEN.as_bytes());
    let repos: Vec<Value> = connected
        .iter()
        .map(|name| {
            json!({
                "full_name": format!("example/{name}"), "connected": true,
                "project_id": "project-1", "project_slug": "fixture",
                "services": blobs.iter().filter(|b| b["repo_name"] == *name).map(|b| json!({
                    "service": b["service_name"].as_str().unwrap_or(name),
                    "hash": b["commit_hash"], "updated_at": "2026-12-01T10:00:00Z",
                    "scanner_version": env!("CARGO_PKG_VERSION"),
                })).collect::<Vec<_>>(),
            })
        })
        .collect();
    let value = json!({
        "identity": format!("{:x}", hash.finalize()), "checked_at": "2026-12-01T10:00:00Z",
        "resolution": {
            "schema": "carrick.resolve-repos/0",
            "workspace": {"slug": "fixture", "billing_tier": "free", "installed": true},
            "repos": repos,
            "project_repos": [{"project_slug": "fixture", "repos": connected.iter().map(|n| format!("example/{n}")).collect::<Vec<_>>()}],
        },
        "projects": {"project-1": blobs},
    });
    std::fs::create_dir_all(root.join(".carrick/hosted")).unwrap();
    std::fs::write(
        root.join(".carrick/hosted/snapshot.json"),
        serde_json::to_vec(&value).unwrap(),
    )
    .unwrap();
}

fn services_of(root: &Path, repo: &str) -> usize {
    let index: Value =
        serde_json::from_slice(&std::fs::read(root.join(".carrick/index.json")).unwrap()).unwrap();
    index["repos"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["name"] == repo)
        .unwrap_or_else(|| panic!("{repo} is not in the index: {index:#}"))["services"]
        .as_array()
        .unwrap()
        .len()
}

/// The failing-first case of carrick#5321: `refresh` used to scan the working
/// tree and write an index from it. On a machine with no hosted index it now
/// writes nothing, and says why.
#[test]
fn refresh_scans_nothing_on_a_machine_with_no_hosted_index() {
    let temp = workspace(&["orders"]);
    let root = temp.path();
    let said = refresh(root, None);
    assert!(
        !root.join(".carrick/index.json").exists(),
        "no index is built from this checkout:\n{said}"
    );
    assert!(local_blobs(root).is_empty(), "no repo was scanned:\n{said}");
    assert!(said.contains("not signed in"), "{said}");
    assert!(said.contains("nothing was written"), "{said}");
}

/// No copy on this machine: the hosted index is read in whole, its blobs as
/// the cloud wrote them, with no scan of the tree.
#[test]
fn refresh_reads_the_hosted_index_in_when_there_is_no_copy() {
    let temp = workspace(&["orders"]);
    let root = temp.path();
    let mut hosted = hosted_blobs(root);
    // A marker no scan of this tree writes: read in, it survives as it is.
    hosted[0]["cached_detection"]["notes"] = json!("hosted detection marker");
    save_snapshot(root, &["orders"], &hosted);
    let said = refresh(root, Some(TOKEN));
    assert!(said.contains("reading the hosted index"), "{said}");
    assert_eq!(services_of(root, "orders"), 1);
    let blobs = local_blobs(root);
    assert_eq!(blobs.len(), 1);
    assert_eq!(
        blobs[0]["cached_detection"]["notes"], "hosted detection marker",
        "the blob is the hosted one, not a scan of this checkout"
    );
    assert_eq!(blobs[0]["last_updated"], hosted[0]["last_updated"]);
}

/// A repo whose hosted index has not landed is listed with no services and
/// its reason; once the hosted index holds it, the next `refresh` reads it in
/// (the move alone cannot add a repo). A `refresh` with nothing new rebuilds
/// nothing.
#[test]
fn a_repo_waiting_for_its_hosted_index_is_read_in_once_it_lands() {
    let temp = workspace(&["orders", "billing"]);
    let root = temp.path();
    let hosted = hosted_blobs(root);
    let orders: Vec<Value> = hosted
        .iter()
        .filter(|b| b["repo_name"] == "orders")
        .cloned()
        .collect();
    save_snapshot(root, &["orders", "billing"], &orders);
    let said = refresh(root, Some(TOKEN));
    assert_eq!(services_of(root, "orders"), 1);
    assert_eq!(services_of(root, "billing"), 0);
    assert!(
        said.contains("not read: billing has no hosted index yet"),
        "{said}"
    );

    // Nothing new: the read model is current and is not rewritten.
    let written = std::fs::metadata(root.join(".carrick/index.json"))
        .unwrap()
        .modified()
        .unwrap();
    // The copy is moved, not read again in whole: one repo waiting is no
    // reason to rebuild the rest (carrick#5321).
    let again = refresh(root, Some(TOKEN));
    assert!(!again.contains("reading the hosted index"), "{again}");
    assert_eq!(
        std::fs::metadata(root.join(".carrick/index.json"))
            .unwrap()
            .modified()
            .unwrap(),
        written
    );

    // Billing's first hosted index lands.
    save_snapshot(root, &["orders", "billing"], &hosted);
    let landed = refresh(root, Some(TOKEN));
    assert_eq!(services_of(root, "orders"), 1);
    assert_eq!(services_of(root, "billing"), 1, "{landed}");
    assert!(
        landed.contains("billing now compares against the hosted index"),
        "read in by the move, not by a whole read: {landed}"
    );
    assert!(!landed.contains("reading the hosted index"), "{landed}");
}

/// carrick#5321 review finding 2: a workspace with one repo still waiting
/// for its hosted index used to be read in whole on every `refresh`, so the
/// move never ran for the others. Main moves for `orders`: the copy moves
/// (one repo, at its new commit), and nothing is read in whole.
#[test]
fn a_waiting_repo_does_not_keep_the_workspace_off_the_move() {
    let temp = workspace(&["orders", "billing"]);
    let root = temp.path();
    let hosted = hosted_blobs(root);
    let mut orders: Vec<Value> = hosted
        .iter()
        .filter(|b| b["repo_name"] == "orders")
        .cloned()
        .collect();
    save_snapshot(root, &["orders", "billing"], &orders);
    refresh(root, Some(TOKEN));
    assert_eq!(services_of(root, "billing"), 0);

    // Main moves on for orders, and this checkout pulls it.
    let repo = root.join("orders");
    std::fs::write(repo.join("README.md"), "moved\n").unwrap();
    git(&repo, &["add", "."]);
    git(&repo, &["commit", "-qm", "moved"]);
    let moved_to = git(&repo, &["rev-parse", "HEAD"]);
    orders[0]["commit_hash"] = json!(moved_to);
    save_snapshot(root, &["orders", "billing"], &orders);

    let said = refresh(root, Some(TOKEN));
    assert!(!said.contains("reading the hosted index"), "{said}");
    assert!(
        said.contains(&format!(
            "orders now compares against the hosted index at {}",
            &moved_to[..7]
        )),
        "{said}"
    );
    assert_eq!(services_of(root, "orders"), 1);
    assert_eq!(services_of(root, "billing"), 0);
}

/// carrick#5321 review finding 3: a whole read (here, a repo joined the
/// workspace) that cannot read one repo this time, because main moved past
/// this checkout, keeps that repo's last copy rather than dropping it.
/// (Offline the old snapshot and the cloud are one file, so the hold-back of
/// the snapshot itself is not observable here.)
#[test]
fn a_whole_read_keeps_the_last_copy_of_a_repo_it_cannot_read() {
    let temp = workspace(&["orders", "billing"]);
    let root = temp.path();
    let hosted = hosted_blobs(root);
    save_snapshot(root, &["orders", "billing"], &hosted);
    refresh(root, Some(TOKEN));
    assert_eq!(services_of(root, "billing"), 1);

    // Main moved billing past this checkout, and a repo joins the workspace.
    let mut moved = hosted.clone();
    for blob in moved.iter_mut().filter(|b| b["repo_name"] == "billing") {
        blob["commit_hash"] = json!("0123456789abcdef0123456789abcdef01234567");
    }
    save_snapshot(root, &["orders", "billing"], &moved);
    repo(root, "audit");
    std::fs::write(
        root.join("carrick-workspace.json"),
        json!({ "repos": ["orders", "billing", "audit"] }).to_string(),
    )
    .unwrap();

    let said = refresh(root, Some(TOKEN));
    assert!(said.contains("reading the hosted index"), "{said}");
    assert!(said.contains("HEAD does not hold"), "{said}");
    assert_eq!(services_of(root, "orders"), 1);
    assert_eq!(
        services_of(root, "billing"),
        1,
        "the last copy is kept: {said}"
    );
    assert_eq!(services_of(root, "audit"), 0);
}

/// A copy this machine holds that was not read from the hosted index (one an
/// older Carrick built here) cannot be moved: `refresh` falls back to reading
/// the hosted index in whole, and the scanned copy is replaced, never kept.
#[test]
fn a_copy_the_move_cannot_carry_falls_back_to_a_whole_read() {
    let temp = workspace(&["orders"]);
    let root = temp.path();
    let mut hosted = hosted_blobs(root);
    let built = spawn(root, &["__local-index", "--workspace", "."], None, true);
    assert!(built.status.success(), "{}", stderr(&built));
    hosted[0]["cached_detection"]["notes"] = json!("hosted detection marker");
    save_snapshot(root, &["orders"], &hosted);

    let said = refresh(root, Some(TOKEN));
    assert!(said.contains("reading the hosted index"), "{said}");
    assert_eq!(
        local_blobs(root)[0]["cached_detection"]["notes"],
        "hosted detection marker"
    );
}

/// carrick#5321 audit (a): after a sign-in to another account (or a snapshot
/// this build cannot parse) the snapshot on disk is not one the move can
/// start from. `refresh` used to answer "holds no hosted index to move" on
/// every run; it now reads the hosted index in whole.
#[test]
fn a_snapshot_of_another_sign_in_falls_back_to_a_whole_read() {
    let temp = workspace(&["orders"]);
    let root = temp.path();
    let hosted = hosted_blobs(root);
    save_snapshot(root, &["orders"], &hosted);
    refresh(root, Some(TOKEN));
    assert!(root.join(".carrick/index.json").exists());

    let output = spawn(
        root,
        &["refresh", "--workspace", "."],
        Some("another-account-token"),
        false,
    );
    let said = stderr(&output);
    assert!(!said.contains("no hosted index to move"), "{said}");
    assert!(said.contains("reading the hosted index"), "{said}");
}

/// A hosted index at a commit this checkout's HEAD does not hold is not read
/// in: an edit-time check would diff the tree against a commit it does not
/// descend from. The repo is left out with the reason, never scanned.
#[test]
fn a_hosted_index_head_does_not_hold_is_left_out_with_its_reason() {
    let temp = workspace(&["orders"]);
    let root = temp.path();
    let mut hosted = hosted_blobs(root);
    hosted[0]["commit_hash"] = json!("0123456789abcdef0123456789abcdef01234567");
    save_snapshot(root, &["orders"], &hosted);
    let said = refresh(root, Some(TOKEN));
    assert!(said.contains("nothing was written"), "{said}");
    assert!(said.contains("HEAD does not hold"), "{said}");
    assert!(!root.join(".carrick/index.json").exists());
    assert!(local_blobs(root).is_empty());
}

/// carrick#5321 review finding 4: a refresh that could read nothing in used
/// to leave `carrick status` (and the session start, which renders its JSON)
/// saying "run `carrick refresh`", which does the same again. Status now
/// carries each repo's reason and what to do instead.
#[test]
fn status_says_why_nothing_was_read_in_and_what_to_do() {
    let temp = workspace(&["orders"]);
    let root = temp.path();
    let mut hosted = hosted_blobs(root);
    hosted[0]["commit_hash"] = json!("0123456789abcdef0123456789abcdef01234567");
    save_snapshot(root, &["orders"], &hosted);
    refresh(root, Some(TOKEN));

    let output = spawn(
        root,
        &["status", "--workspace", ".", "--json"],
        Some(TOKEN),
        false,
    );
    let body: Value = serde_json::from_slice(&output.stdout)
        .unwrap_or_else(|e| panic!("{e}: {}", String::from_utf8_lossy(&output.stdout)));
    assert_eq!(body["error"], "not_indexed", "{body:#}");
    let kept = body["kept_back"]
        .as_array()
        .unwrap_or_else(|| panic!("{body:#}"));
    assert_eq!(kept.len(), 1, "{body:#}");
    let line = kept[0]["line"].as_str().unwrap();
    // Offline the old snapshot and the cloud are one file, so the line is the
    // kept-copy sentence (main's commit not fetched here); on a first read
    // with no old snapshot it is `may_read_in`'s HEAD sentence. Both say why
    // and name `git pull`, never `carrick refresh` alone.
    assert!(line.contains("`git pull`"), "{line}");
    let message = body["message"].as_str().unwrap();
    assert!(message.contains("`git pull`"), "{message}");
    assert!(!message.contains("carrick init"), "{message}");
}

/// The facts-only build is for the machines that build the index: without
/// the internal variable it refuses with the gate's own line (not the
/// unknown-command line a binary without it would give) and leaves no
/// `.carrick` at all. With it, the same command builds: `hosted_blobs` above
/// is the control, run in every other test here.
#[test]
fn the_local_index_build_is_refused_outside_the_tests() {
    let temp = workspace(&["orders"]);
    let root = temp.path();
    let output = spawn(root, &["__local-index", "--workspace", "."], None, false);
    assert_eq!(output.status.code(), Some(2), "{}", stderr(&output));
    assert_eq!(
        stderr(&output).trim_end(),
        "carrick __local-index: Carrick builds your index in the cloud and does not scan this \
         machine. Run `carrick refresh` to download it."
    );
    assert!(!root.join(".carrick").exists(), "nothing written");
    assert!(!hosted_blobs(root).is_empty(), "the control builds");
}
