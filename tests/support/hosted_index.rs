//! A read model as a developer's machine gets one (carrick#5324): each repo of
//! the workspace scanned offline the way the cloud runner scans it
//! (`carrick <repo>`, no model, into a local store), served back as the hosted
//! index, and read in by `carrick refresh`. The machine the commands run on
//! scans nothing itself.
//!
//! The hosted index is a synthetic snapshot under a synthetic credential, and
//! the network is a refused loopback proxy, so nothing leaves the machine.

#![allow(dead_code)]

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

/// The credential the snapshot is read under: the one `signed_in.rs` writes,
/// so a test that signs in again keeps the same account.
pub const TOKEN: &str = "synthetic-local-reader";

/// Write [`TOKEN`] where the test's commands look (`<root>/.test-credentials`,
/// their `XDG_CONFIG_HOME`), so every later command reads the hosted copy as
/// the account it was read for.
pub fn write_credential(root: &Path) {
    use std::os::unix::fs::PermissionsExt;
    let config = root.join(".test-credentials/carrick");
    std::fs::create_dir_all(&config).expect("create the credential folder");
    let credential = config.join("credentials.json");
    std::fs::write(
        &credential,
        serde_json::json!({
            "api_base": "https://api.carrick.tools",
            "token": TOKEN,
            "workspace_slug": null,
            "obtained_at": "",
        })
        .to_string(),
    )
    .expect("write the credential");
    std::fs::set_permissions(&credential, std::fs::Permissions::from_mode(0o600))
        .expect("make the credential private");
}

/// The owner every fixture repo's `origin` names.
const OWNER: &str = "example";

/// The repos the workspace at `root` lists, as paths.
pub fn workspace_repos(root: &Path) -> Vec<PathBuf> {
    let listed = root.join("carrick-workspace.json");
    let Ok(text) = std::fs::read_to_string(&listed) else {
        return vec![root.to_path_buf()];
    };
    let value: serde_json::Value = serde_json::from_str(&text).expect("parse the workspace file");
    value["repos"]
        .as_array()
        .expect("the workspace file lists repos")
        .iter()
        .map(|repo| root.join(repo.as_str().expect("a repo path")))
        .collect()
}

fn folder_name(repo: &Path) -> String {
    let repo = repo.canonicalize().unwrap_or_else(|_| repo.to_path_buf());
    repo.file_name()
        .expect("a repo folder")
        .to_string_lossy()
        .into_owned()
}

fn git(repo: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .arg("-C")
        .arg(repo)
        .args(args)
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .env_remove("GIT_INDEX_FILE")
        .output()
        .expect("run git");
    assert!(
        out.status.success(),
        "git {args:?} in {}: {}",
        repo.display(),
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

/// Give `repo` an `origin` the snapshot names it by, unless it has one.
fn ensure_origin(repo: &Path) {
    let remotes = git(repo, &["remote"]);
    if !remotes.lines().any(|remote| remote == "origin") {
        git(
            repo,
            &[
                "remote",
                "add",
                "origin",
                &format!("https://github.com/{OWNER}/{}.git", folder_name(repo)),
            ],
        );
    }
}

/// Commit whatever the test edited: the cloud indexes a commit, never a
/// working tree, and a hosted index built from uncommitted changes is never
/// read in.
fn commit_edits(repo: &Path) {
    // The test's own folders (credentials, a fake home) are not source.
    let source = ["--", ".", ":!.test-credentials", ":!home", ":!.carrick"];
    let status: Vec<&str> = ["status", "--porcelain"]
        .into_iter()
        .chain(source)
        .collect();
    if git(repo, &status).is_empty() {
        return;
    }
    let add: Vec<&str> = ["add", "-A"].into_iter().chain(source).collect();
    git(repo, &add);
    git(
        repo,
        &[
            "-c",
            "user.email=fixture@carrick.test",
            "-c",
            "user.name=fixture",
            "commit",
            "-qm",
            "edit",
        ],
    );
}

/// The `owner/repo` the cloud would know `repo` by: its origin's.
fn full_name(repo: &Path) -> String {
    let url = git(repo, &["remote", "get-url", "origin"]);
    let trimmed = url.trim_end_matches(".git");
    let mut parts = trimmed.rsplit(['/', ':']);
    let name = parts.next().expect("a repo name");
    let owner = parts.next().expect("an owner");
    format!("{owner}/{name}")
}

/// Scan `repo` as the cloud runner does, offline, into a store of its own.
/// `base` is the test's own command (its environment, mocks and fixture dirs),
/// which the scan inherits. With `model`, the model is asked (a test mocks
/// it); without, the scan states facts only. Returns each blob.
pub fn runner_blobs(
    repo: &Path,
    base: &dyn Fn() -> Command,
    model: bool,
) -> Vec<serde_json::Value> {
    let store = tempfile::tempdir().expect("a store");
    let mut scan = base();
    scan.arg(repo)
        .env("CARRICK_INTERNAL_SCAN", "1")
        .env("CARRICK_LOCAL_STORAGE_DIR", store.path())
        .env("CARRICK_LOCAL_STORAGE_ISOLATE", "1");
    if model {
        scan.env_remove("CARRICK_NO_MODEL")
            .env_remove("CARRICK_SKIP_INTENTS");
    } else {
        scan.env("CARRICK_NO_MODEL", "1")
            .env("CARRICK_SKIP_INTENTS", "1");
    }
    let output = scan
        .env_remove("CARRICK_TOKEN")
        .env_remove("CARRICK_LOCAL_STORAGE_PEERS")
        .env_remove("CARRICK_LOCAL_HOSTED_PREVIOUS")
        .env_remove("GITHUB_ACTIONS")
        .env_remove("GITHUB_REPOSITORY")
        .env_remove("GITHUB_EVENT_NAME")
        .env_remove("GITHUB_EVENT_PATH")
        .output()
        .expect("spawn the runner's scan");
    assert!(
        output.status.success(),
        "the runner's scan of {}: {}",
        repo.display(),
        String::from_utf8_lossy(&output.stderr)
    );
    let mut paths: Vec<PathBuf> = std::fs::read_dir(store.path())
        .expect("read the store")
        .map(|entry| entry.expect("a store entry").path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "json"))
        .collect();
    paths.sort();
    paths
        .into_iter()
        .filter_map(|path| {
            let value: serde_json::Value =
                serde_json::from_slice(&std::fs::read(&path).expect("read a blob")).ok()?;
            value.get("repo_name").is_some().then_some(value)
        })
        .collect()
}

/// The synthetic hosted snapshot holding `blobs`, under [`TOKEN`], for the
/// repos `connected` (paths).
pub fn save_snapshot(root: &Path, connected: &[PathBuf], blobs: &[serde_json::Value]) {
    use sha2::{Digest, Sha256};
    let mut hash = Sha256::new();
    hash.update(b"https://api.carrick.tools\0");
    hash.update(TOKEN.as_bytes());
    let repos: Vec<serde_json::Value> = connected
        .iter()
        .map(|repo| {
            let name = folder_name(repo);
            serde_json::json!({
                "full_name": full_name(repo), "connected": true,
                "project_id": "project-1", "project_slug": "fixture",
                "services": blobs.iter().filter(|b| b["repo_name"] == name.as_str()).map(|b| serde_json::json!({
                    "service": b["service_name"].as_str().unwrap_or(&name),
                    "hash": b["commit_hash"], "updated_at": "2026-12-01T10:00:00Z",
                    "scanner_version": env!("CARGO_PKG_VERSION"),
                })).collect::<Vec<_>>(),
            })
        })
        .collect();
    let value = serde_json::json!({
        "identity": format!("{:x}", hash.finalize()), "checked_at": "2026-12-01T10:00:00Z",
        "resolution": {
            "schema": "carrick.resolve-repos/0",
            "workspace": {"slug": "fixture", "billing_tier": "free", "installed": true},
            "repos": repos,
            "project_repos": [{"project_slug": "fixture", "repos": connected.iter().map(|repo| full_name(repo)).collect::<Vec<_>>()}],
        },
        "projects": {"project-1": blobs},
    });
    std::fs::create_dir_all(root.join(".carrick/hosted")).expect("create the hosted folder");
    std::fs::write(
        root.join(".carrick/hosted/snapshot.json"),
        serde_json::to_vec(&value).expect("serialise the snapshot"),
    )
    .expect("write the snapshot");
}

/// Offline, under [`TOKEN`]: the cloud is a refused proxy, so `refresh` reads
/// the snapshot on disk.
pub fn offline_signed_in(command: &mut Command) {
    command
        .env("CARRICK_TOKEN", TOKEN)
        .env("HTTPS_PROXY", "http://127.0.0.1:1")
        .env("https_proxy", "http://127.0.0.1:1")
        .env("ALL_PROXY", "http://127.0.0.1:1")
        .env("NO_PROXY", "")
        .env("no_proxy", "")
        .env_remove("CARRICK_LOCAL_STORAGE_DIR")
        .env_remove("CARRICK_LOCAL_HOSTED_PREVIOUS")
        .env_remove("CARRICK_MOCK_ALL");
}

/// Build the read model of the workspace at `root` the way a developer's
/// machine gets it: the runner's scan of every repo it lists, served as the
/// hosted index, read in by `carrick refresh`. `base` is the test's own
/// command. Returns `refresh`'s output.
pub fn hosted_index(root: &Path, base: &dyn Fn() -> Command) -> Output {
    hosted_index_of(root, base, false)
}

/// [`hosted_index`], with the model asked in each repo's scan (the test mocks
/// it), as the cloud's index holds the model's answers.
pub fn hosted_index_inferred(root: &Path, base: &dyn Fn() -> Command) -> Output {
    hosted_index_of(root, base, true)
}

fn hosted_index_of(root: &Path, base: &dyn Fn() -> Command, model: bool) -> Output {
    let repos = workspace_repos(root);
    let mut blobs = Vec::new();
    for repo in &repos {
        ensure_origin(repo);
        commit_edits(repo);
        blobs.extend(runner_blobs(repo, base, model));
    }
    save_snapshot(root, &repos, &blobs);
    write_credential(root);
    let mut refresh = base();
    refresh
        .args(["refresh", "--workspace"])
        .arg(root)
        .current_dir(root);
    offline_signed_in(&mut refresh);
    refresh.output().expect("spawn refresh")
}
