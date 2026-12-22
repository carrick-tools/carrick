//! carrick-cloud#1369: a PR run marks each finding with whether main already
//! had it, so the PR check fails only on what the PR introduced.
//!
//! Two repos from `tests/fixtures/local-mode-workspace`: a flat-route
//! producer (`GET /api/v1/widgets/:widgetId`) and a client consumer whose
//! verb or response type is edited to make a finding. Every row is
//! deterministic, `CARRICK_MOCK_ALL` keeps the run offline, and the storage is
//! in memory, handing each copy back from its bytes. The type cases run the
//! real sidecar.

use async_trait::async_trait;
use carrick::cloud_storage::{
    CloudRepoData, CloudStorage, StorageError, TypeReachObject, TypeReachRecord, UploadOutcome,
    decode_type_reach,
};
use carrick::engine::run_analysis_engine_with_sidecar;
use carrick::findings::PrResultPayload;
use carrick::pr_baseline::{
    MainSideFault, inject_mock_main_side_fault, main_side_checks, main_side_runs,
};
use carrick::services::type_sidecar::TypeSidecar;
use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// The scanner stages of a seed and the shape of `seeds.json`
/// (carrick-cloud#2880); the rule is described in the module.
#[path = "support/seed_stages.rs"]
mod seed_stages;

/// Copies a fixture's library store answer into its cassettes (carrick#3711).
#[path = "support/library_claims.rs"]
mod library_claims;

/// The tests in this binary share the process environment and the injected
/// fault, so they run one at a time.
static SERIAL: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// Each service's stored type-reach record (carrick#3101), gzipped, by repo
/// and service.
type ReachObjects = HashMap<(String, Option<String>), Vec<u8>>;

/// In-memory index plus every PR result the run posted.
#[derive(Default, Clone)]
struct Store {
    repos: Arc<Mutex<Vec<CloudRepoData>>>,
    pr_results: Arc<Mutex<Vec<PrResultPayload>>>,
    type_reach: Arc<Mutex<ReachObjects>>,
}

#[async_trait]
impl CloudStorage for Store {
    async fn upload_repo_data(
        &self,
        data: &CloudRepoData,
        _final_in_run: bool,
    ) -> Result<UploadOutcome, StorageError> {
        let mut repos = self.repos.lock().unwrap();
        repos.retain(|stored| {
            !(stored.repo_name == data.repo_name && stored.service_name == data.service_name)
        });
        repos.push(data.clone());
        Ok(UploadOutcome::default())
    }
    // The record is kept beside the blob and the blob names it, as the
    // cloud stamps it (carrick#3101), so a PR run reads main's.
    async fn upload_repo_data_with_records(
        &self,
        data: &CloudRepoData,
        type_reach: Option<&TypeReachObject>,
        _position_rows: Option<&carrick::cloud_storage::PositionRowsObject>,
        final_in_run: bool,
    ) -> Result<UploadOutcome, StorageError> {
        let Some(object) = type_reach else {
            return self.upload_repo_data(data, final_in_run).await;
        };
        self.type_reach.lock().unwrap().insert(
            (data.repo_name.clone(), data.service_name.clone()),
            object.gz().to_vec(),
        );
        let mut stamped = data.clone();
        stamped.type_reach = Some(object.reference().clone());
        self.upload_repo_data(&stamped, final_in_run).await
    }
    async fn type_reach_records(
        &self,
        stored: &[CloudRepoData],
    ) -> HashMap<String, TypeReachRecord> {
        let objects = self.type_reach.lock().unwrap();
        stored
            .iter()
            .filter_map(|data| {
                let object = objects.get(&(data.repo_name.clone(), data.service_name.clone()))?;
                let record = decode_type_reach(object, data.type_reach.as_ref()?)?;
                let id = data.service_name.clone().unwrap_or(data.repo_name.clone());
                Some((id, record))
            })
            .collect()
    }
    async fn index_landed(
        &self,
        data: &CloudRepoData,
        _written_after: chrono::DateTime<chrono::Utc>,
    ) -> Result<bool, StorageError> {
        Ok(self.repos.lock().unwrap().iter().any(|stored| {
            stored.repo_name == data.repo_name
                && stored.service_name == data.service_name
                && stored.commit_hash == data.commit_hash
        }))
    }
    // Every copy is read back from its bytes, as a CI run reads the cloud's
    // download: a field the blob reader does not keep reaches the PR run as
    // it would on a runner (carrick#2037).
    async fn download_all_repo_data(
        &self,
    ) -> Result<(Vec<CloudRepoData>, HashMap<String, String>), StorageError> {
        let repos = self
            .repos
            .lock()
            .unwrap()
            .iter()
            .map(|stored| {
                let bytes = serde_json::to_string(stored).expect("a stored copy serializes");
                serde_json::from_str(&bytes).expect("a stored copy reads back")
            })
            .collect();
        Ok((repos, HashMap::new()))
    }
    async fn upload_type_file(
        &self,
        _repo_name: &str,
        _file_name: &str,
        _content: &str,
    ) -> Result<(), StorageError> {
        Ok(())
    }
    async fn health_check(&self) -> Result<(), StorageError> {
        Ok(())
    }
    // The index keys each service of a repo apart, as the cloud does, so the
    // two-service fixture uploads both.
    fn supports_multi_service(&self) -> bool {
        true
    }
    async fn upload_logs(&self, _repo: &str, _log_content: &str) -> Result<(), StorageError> {
        Ok(())
    }
    async fn post_pr_result(&self, payload: &PrResultPayload) -> Result<(), StorageError> {
        self.pr_results.lock().unwrap().push(payload.clone());
        Ok(())
    }
}

fn git(dir: &Path, args: &[&str]) {
    let status = Command::new("git")
        .args(args)
        .current_dir(dir)
        .env("GIT_AUTHOR_NAME", "t")
        .env("GIT_AUTHOR_EMAIL", "t@t")
        .env("GIT_COMMITTER_NAME", "t")
        .env("GIT_COMMITTER_EMAIL", "t@t")
        .status()
        .expect("git failed to spawn");
    assert!(status.success(), "git {:?} failed", args);
}

fn copy_dir(src: &Path, dst: &Path) {
    std::fs::create_dir_all(dst).unwrap();
    for entry in std::fs::read_dir(src).unwrap() {
        let entry = entry.unwrap();
        let path = entry.path();
        let target = dst.join(entry.file_name());
        if path.is_dir() {
            copy_dir(&path, &target);
        } else {
            std::fs::copy(&path, &target).unwrap();
        }
    }
}

/// `root` with no link in it. macOS reaches its temp dir through one (`/var`
/// is `/private/var`), and a scan run through a link uploads its package
/// paths with the root still on them for the upload boundary to rewrite
/// (carrick#2060), which a runner's checkout does not. The skip tests need
/// the payload a runner uploads.
fn unlinked(root: &Path) -> PathBuf {
    std::fs::canonicalize(root).unwrap()
}

fn fixture_repo(root: &Path, name: &str) -> PathBuf {
    let src = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/local-mode-workspace")
        .join(name);
    let repo = unlinked(root).join(name);
    copy_dir(&src, &repo);
    git(&repo, &["init", "-q"]);
    commit(&repo, "init");
    repo
}

fn commit(repo: &Path, message: &str) {
    git(repo, &["add", "-A"]);
    git(repo, &["commit", "-q", "--allow-empty", "-m", message]);
}

/// How the working tree of `repo` differs from its HEAD, as git lists it.
fn porcelain(repo: &Path) -> Vec<u8> {
    let out = Command::new("git")
        .args(["status", "--porcelain"])
        .current_dir(repo)
        .output()
        .expect("git failed to spawn");
    assert!(out.status.success(), "git status failed");
    out.stdout
}

/// Rewrite the consumer's verb, with `padding` comment lines above the call
/// to move its line the way an unrelated edit would.
fn set_consumer_verb(repo: &Path, verb: &str, padding: usize) {
    let client = repo.join("src/client.ts");
    let source = std::fs::read_to_string(&client).unwrap();
    let body = source
        .lines()
        .filter(|line| !line.starts_with("// pad"))
        .collect::<Vec<_>>()
        .join("\n");
    let body = body
        .replace("method: \"GET\"", &format!("method: \"{verb}\""))
        .replace("method: \"PUT\"", &format!("method: \"{verb}\""));
    let pad: String = (0..padding).map(|i| format!("// pad {i}\n")).collect();
    std::fs::write(&client, format!("{pad}{body}\n")).unwrap();
}

/// Rewrite the consumer's response type for `activeCount`, which the
/// producer returns as a number.
fn set_consumer_count_type(repo: &Path, ty: &str) {
    let client = repo.join("src/client.ts");
    let source = std::fs::read_to_string(&client).unwrap();
    let source = source
        .replace("activeCount: number;", &format!("activeCount: {ty};"))
        .replace("activeCount: string;", &format!("activeCount: {ty};"));
    std::fs::write(&client, source).unwrap();
}

fn sidecar_for(repo: &Path) -> Option<TypeSidecar> {
    let path =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src/sidecar/dist/engine/dist/src/index.js");
    if !path.exists() {
        return None;
    }
    let sidecar = TypeSidecar::spawn(&path).ok()?;
    // A seed repo of several services names its root to the compiler engine,
    // as `main` does (`spawn_sidecar`): a service below the root finds the
    // modules and the tsconfig above it through that root. Without it the
    // `rpc-shelf` services read fewer rows than the shipped binary does.
    if (repo.join("__llm__").is_dir() || seed_cassettes(repo).is_dir())
        && repo.join("carrick.json").is_file()
    {
        sidecar.set_scan_root(repo);
    }
    sidecar.start_init(repo, None);
    sidecar.wait_ready(Duration::from_secs(120)).ok()?;
    Some(sidecar)
}

/// Production local mode runs the compiler engine, so every scan here does
/// (carrick#3711 L3).
async fn scan(store: &Store, repo: &Path) {
    let sidecar = sidecar_for(repo);
    assert!(
        sidecar.is_some(),
        "the scans need the built compiler engine"
    );
    run_analysis_engine_with_sidecar(
        store.clone(),
        repo.to_str().unwrap(),
        sidecar.as_ref(),
        false,
    )
    .await
    .expect("scan failed");
}

/// Scan `repo` as PR #7 and return the whole result it posted, which is what
/// the cloud renders the PR comment and check from.
async fn pr_payload(store: &Store, repo: &Path) -> serde_json::Value {
    // SAFETY: the tests in this binary run one at a time (SERIAL).
    unsafe {
        std::env::set_var("GITHUB_REF", "refs/pull/7/merge");
        std::env::set_var("GITHUB_EVENT_NAME", "pull_request");
    }
    scan(store, repo).await;
    unsafe {
        std::env::remove_var("GITHUB_REF");
        std::env::remove_var("GITHUB_EVENT_NAME");
    }
    let payload = store
        .pr_results
        .lock()
        .unwrap()
        .pop()
        .expect("a PR run posts its result");
    serde_json::to_value(&payload).unwrap()
}

/// The findings of a posted PR result.
fn findings_of(payload: &serde_json::Value) -> Vec<serde_json::Value> {
    payload["findings"].as_array().unwrap().clone()
}

/// Scan `repo` as PR #7 and return every finding it posted.
async fn pr_scan(store: &Store, repo: &Path) -> Vec<serde_json::Value> {
    findings_of(&pr_payload(store, repo).await)
}

fn wrong_verb(findings: &[serde_json::Value]) -> serde_json::Value {
    findings
        .iter()
        .find(|f| f["kind"] == "method_mismatch" && f["method"] == "PUT")
        .cloned()
        .unwrap_or_else(|| panic!("no PUT method_mismatch in {findings:#?}"))
}

fn type_mismatch(findings: &[serde_json::Value]) -> serde_json::Value {
    findings
        .iter()
        .find(|f| f["kind"] == "type_mismatch")
        .cloned()
        .unwrap_or_else(|| panic!("no type_mismatch in {findings:#?}"))
}

/// The findings with every `on_main_unknown` (and the `break_reason` that
/// repeats it) checked to be `reason` and then removed, so two runs that could not compare for different reasons can be
/// compared byte for byte.
fn reasons_as(findings: &[serde_json::Value], reason: &str) -> Vec<serde_json::Value> {
    findings
        .iter()
        .map(|finding| {
            let mut finding = finding.clone();
            if let Some(object) = finding.as_object_mut()
                && let Some(said) = object.remove("on_main_unknown")
            {
                assert_eq!(said, serde_json::json!(reason), "{finding:#}");
                // The break answer repeats why main could not be compared.
                assert_eq!(
                    object.remove("break_reason"),
                    Some(serde_json::json!(reason)),
                    "{finding:#}"
                );
            }
            finding
        })
        .collect()
}

/// Point the run at a `pull_request` event whose base is `base`, as a runner
/// does.
fn event_with_base(dir: &Path, base: &str) -> PathBuf {
    let path = dir.join("event.json");
    let event = serde_json::json!({ "pull_request": { "base": { "sha": base } } });
    std::fs::write(&path, event.to_string()).unwrap();
    // SAFETY: the tests in this binary run one at a time (SERIAL).
    unsafe { std::env::set_var("GITHUB_EVENT_PATH", &path) };
    path
}

fn head(repo: &Path) -> String {
    let out = Command::new("git")
        .args(["rev-parse", "HEAD"])
        .current_dir(repo)
        .output()
        .expect("git failed to spawn");
    String::from_utf8(out.stdout).unwrap().trim().to_string()
}

fn setup() -> (Workspace, PathBuf, PathBuf) {
    // SAFETY: the tests in this binary run one at a time (SERIAL).
    unsafe {
        std::env::set_var("CARRICK_MOCK_ALL", "1");
        std::env::remove_var("GITHUB_REF");
        std::env::remove_var("GITHUB_EVENT_NAME");
        // The repo name comes from GITHUB_REPOSITORY before the directory, so
        // on a runner both fixtures would be one repo named for this one.
        std::env::remove_var("GITHUB_REPOSITORY");
        // A runner's own event would name a base commit these fixtures do
        // not have.
        std::env::remove_var("GITHUB_EVENT_PATH");
    }
    let tmp = tempfile::tempdir().unwrap();
    // The fixture's library store answer: the consumer's `fetch` is a call
    // because the store labels it (carrick#3711).
    let cassettes = tmp.path().join("cassettes");
    library_claims::install(
        &PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/local-mode-workspace"),
        &cassettes,
    );
    let guard = Cassettes::from(&cassettes);
    let producer = fixture_repo(tmp.path(), "catalog-web");
    let consumer = fixture_repo(tmp.path(), "inventory-svc");
    (
        Workspace {
            tmp,
            _cassettes: guard,
        },
        producer,
        consumer,
    )
}

/// The temp dir of a `setup`, holding the store answer in place until it drops.
struct Workspace {
    tmp: tempfile::TempDir,
    _cassettes: Cassettes,
}

impl std::ops::Deref for Workspace {
    type Target = tempfile::TempDir;
    fn deref(&self) -> &Self::Target {
        &self.tmp
    }
}

#[tokio::test]
async fn a_pr_run_marks_each_finding_with_whether_main_had_it() {
    let _serial = SERIAL.lock().await;
    let (_tmp, producer, consumer) = setup();

    // No prior index of the consumer: the run cannot tell, and says why
    // (carrick-cloud#1408).
    let store = Store::default();
    scan(&store, &producer).await;
    set_consumer_verb(&consumer, "PUT", 0);
    commit(&consumer, "put");
    let finding = wrong_verb(&pr_scan(&store, &consumer).await);
    assert!(
        finding.get("on_main").is_none(),
        "no baseline, no verdict: {finding:#}"
    );
    assert_eq!(
        finding["on_main_unknown"],
        serde_json::json!("no_main_index"),
        "{finding:#}"
    );

    // Main calls with the right verb; the PR introduces the wrong one.
    set_consumer_verb(&consumer, "GET", 0);
    commit(&consumer, "main: get");
    scan(&store, &consumer).await;
    set_consumer_verb(&consumer, "PUT", 0);
    commit(&consumer, "pr: put");
    let finding = wrong_verb(&pr_scan(&store, &consumer).await);
    assert_eq!(finding["on_main"], serde_json::json!(false), "{finding:#}");

    // Main already calls with the wrong verb. The PR only edits the file
    // above the call, so the line moves and the pairing does not.
    scan(&store, &consumer).await;
    set_consumer_verb(&consumer, "PUT", 3);
    commit(&consumer, "pr: unrelated edit above the call");
    let finding = wrong_verb(&pr_scan(&store, &consumer).await);
    assert_eq!(finding["on_main"], serde_json::json!(true), "{finding:#}");
}

/// carrick#3230. A JSON file the scan reads moves no package: the PR that
/// also edits one still introduced the wrong verb it wrote.
#[tokio::test]
async fn a_pr_that_also_edits_a_json_file_still_introduces_its_risk() {
    let _serial = SERIAL.lock().await;
    let (tmp, producer, consumer) = setup();
    let store = Store::default();
    scan(&store, &producer).await;
    set_consumer_verb(&consumer, "GET", 0);
    commit(&consumer, "main: get");
    let base = head(&consumer);
    scan(&store, &consumer).await;
    set_consumer_verb(&consumer, "PUT", 0);
    std::fs::write(
        consumer.join("src/labels.json"),
        "{ \"title\": \"Stock\" }\n",
    )
    .unwrap();
    commit(&consumer, "pr: put, and a JSON file");
    event_with_base(tmp.path(), &base);
    let finding = wrong_verb(&pr_scan(&store, &consumer).await);
    unsafe { std::env::remove_var("GITHUB_EVENT_PATH") };
    assert_eq!(finding["on_main"], serde_json::json!(false), "{finding:#}");
}

/// Declare `name` at `spec` in the repo's manifest.
fn set_dependency(repo: &Path, name: &str, spec: &str) {
    let manifest = repo.join("package.json");
    let mut json: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&manifest).unwrap()).unwrap();
    json["dependencies"][name] = serde_json::json!(spec);
    std::fs::write(&manifest, serde_json::to_string_pretty(&json).unwrap()).unwrap();
}

fn conflict_on(findings: &[serde_json::Value], package: &str) -> serde_json::Value {
    findings
        .iter()
        .find(|f| f["kind"] == "dependency_conflict" && f["package_name"] == package)
        .cloned()
        .unwrap_or_else(|| panic!("no dependency_conflict on {package} in {findings:#?}"))
}

/// The written specifier each service's entry of a conflict carries.
fn specs_of(finding: &serde_json::Value) -> Vec<(String, String)> {
    let mut specs: Vec<(String, String)> = finding["versions"]
        .as_array()
        .unwrap()
        .iter()
        .map(|entry| {
            (
                entry["repo"].as_str().unwrap().to_string(),
                entry["spec"].as_str().unwrap_or_default().to_string(),
            )
        })
        .collect();
    specs.sort();
    specs
}

/// carrick#2283: a PR run says of each dependency conflict whether main has
/// it and which service's specifier the PR changed. No call here is wrong,
/// so the run has no mismatch and main's analysis never runs: the conflict is
/// marked from the manifests alone.
#[tokio::test]
async fn a_pr_run_marks_a_dependency_conflict_without_a_mismatch_to_compare() {
    let _serial = SERIAL.lock().await;
    let (_tmp, producer, consumer) = setup();
    let store = Store::default();
    set_dependency(&producer, "zod", "^3.22.0");
    commit(&producer, "zod 3");
    scan(&store, &producer).await;

    // No index of the consumer on main: the run cannot tell, and says why.
    set_dependency(&consumer, "zod", "^4.0.0");
    commit(&consumer, "zod 4");
    let findings = pr_scan(&store, &consumer).await;
    assert!(
        findings
            .iter()
            .all(|f| f["kind"] != "method_mismatch" && f["kind"] != "type_mismatch"),
        "this run is meant to have no mismatch: {findings:#?}"
    );
    let finding = conflict_on(&findings, "zod");
    assert_eq!(finding["tier"], serde_json::json!("major"), "{finding:#}");
    assert_eq!(
        finding["on_main_unknown"],
        serde_json::json!("no_main_index"),
        "{finding:#}"
    );
    assert!(finding.get("on_main").is_none(), "{finding:#}");
    assert!(finding.get("changed_by_pr").is_none(), "{finding:#}");

    // Main agrees with the producer; the PR moves the consumer a major on.
    set_dependency(&consumer, "zod", "^3.22.0");
    commit(&consumer, "main: zod 3");
    scan(&store, &consumer).await;
    set_dependency(&consumer, "zod", "^4.0.0");
    commit(&consumer, "pr: zod 4");
    let runs = main_side_runs();
    let findings = pr_scan(&store, &consumer).await;
    assert_eq!(main_side_runs(), runs, "nothing here needs main's analysis");
    let finding = conflict_on(&findings, "zod");
    assert_eq!(finding["on_main"], serde_json::json!(false), "{finding:#}");
    assert!(finding.get("on_main_unknown").is_none(), "{finding:#}");
    assert_eq!(
        finding["changed_by_pr"],
        serde_json::json!([{ "service": "inventory-svc", "from": "^3.22.0", "to": "^4.0.0" }]),
        "{finding:#}"
    );
    assert_eq!(
        specs_of(&finding),
        vec![
            ("catalog-web".to_string(), "^3.22.0".to_string()),
            ("inventory-svc".to_string(), "^4.0.0".to_string()),
        ],
        "{finding:#}"
    );

    // Main has the conflict already; the PR edits a source file and leaves
    // the manifest alone.
    scan(&store, &consumer).await;
    set_consumer_verb(&consumer, "GET", 3);
    commit(&consumer, "pr: unrelated edit");
    let finding = conflict_on(&pr_scan(&store, &consumer).await, "zod");
    assert_eq!(finding["on_main"], serde_json::json!(true), "{finding:#}");
    assert!(finding.get("changed_by_pr").is_none(), "{finding:#}");
}

/// The value a run states for its peer indexes: sha256 over one
/// `repo|service|commit` line per peer, sorted.
fn peer_value(lines: &[String]) -> String {
    use sha2::{Digest, Sha256};
    let mut lines = lines.to_vec();
    lines.sort();
    format!("{:x}", Sha256::digest(lines.concat().as_bytes()))
}

/// carrick#2284: a PR result names the index commits the run compared with
/// and counts what it checked.
#[tokio::test]
async fn a_pr_result_names_the_index_it_compared_with_and_counts_what_it_checked() {
    let _serial = SERIAL.lock().await;
    let (tmp, producer, consumer) = setup();
    let store = Store::default();
    set_dependency(&producer, "zod", "^3.22.0");
    commit(&producer, "zod 3");
    scan(&store, &producer).await;
    let peers = serde_json::json!({
        "count": 1,
        "sha256": peer_value(&[format!("catalog-web||{}\n", head(&producer))]),
    });

    // No index of the consumer on main.
    set_dependency(&consumer, "zod", "^3.22.0");
    commit(&consumer, "zod 3");
    let payload = pr_payload(&store, &consumer).await;
    assert_eq!(
        payload["baseline"],
        serde_json::json!({
            "base_sha": null,
            "copy": "none",
            "main_index": [],
            "peers": peers,
        }),
        "{payload:#}"
    );
    assert_eq!(
        payload["checked"]["dependencies"],
        serde_json::json!({ "shared": 1 }),
        "{payload:#}"
    );

    // Main's copy, and a PR based on it that moves the shared package.
    scan(&store, &consumer).await;
    let main_at = head(&consumer);
    set_dependency(&consumer, "zod", "^4.0.0");
    commit(&consumer, "pr: zod 4");
    event_with_base(tmp.path(), &main_at);
    let payload = pr_payload(&store, &consumer).await;
    assert_eq!(
        payload["baseline"],
        serde_json::json!({
            "base_sha": main_at,
            "copy": "current",
            "main_index": [{
                "service": null,
                "commit": main_at,
                "scanner_version": env!("CARGO_PKG_VERSION"),
            }],
            "peers": peers,
        }),
        "{payload:#}"
    );
    // Three pairs, all compared: the compiler engine runs (as in production
    // local mode), so the walk writes its rows and `src/client.ts:14` is a
    // third pair beside the imported-member pass's rows at
    // `src/inventory.ts:9` and `:17` (carrick#3711 L3: was two not_compared
    // when this ran without it).
    assert_eq!(
        payload["checked"],
        serde_json::json!({
            "pairs": { "compatible": 3, "unverifiable": 0, "incompatible": 0, "not_compared": 0 },
            "pairs_left_uncompared": 0,
            "dependencies": { "shared": 1, "changed": 1 },
            // Counted, and none (carrick#5824).
            "component_files_unread": 0,
        }),
        "{payload:#}"
    );
}

/// A repository of its own, written file by file.
fn written_repo(root: &Path, name: &str, files: &[(&str, &str)]) -> PathBuf {
    let repo = unlinked(root).join(name);
    for (file, source) in files {
        let path = repo.join(file);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, source).unwrap();
    }
    git(&repo, &["init", "-q"]);
    commit(&repo, "init");
    repo
}

/// The `(file_path, name)` of every function row the store holds for `repo`:
/// the key the cloud joins a PR's function to main's row by.
fn stored_function_keys(store: &Store, repo: &str) -> Vec<(String, String)> {
    let mut keys: Vec<(String, String)> = store
        .repos
        .lock()
        .unwrap()
        .iter()
        .filter(|stored| stored.repo_name == repo)
        .flat_map(|stored| stored.function_definitions.values())
        .map(|row| {
            (
                row.file_path.to_string_lossy().into_owned(),
                row.name.clone(),
            )
        })
        .collect();
    keys.sort();
    keys
}

fn function_named<'a>(block: &'a serde_json::Value, name: &str) -> &'a serde_json::Value {
    block["changed"]
        .as_array()
        .unwrap()
        .iter()
        .find(|entry| entry["name"] == name)
        .unwrap_or_else(|| panic!("no {name} in {block:#}"))
}

/// carrick#2285: a PR result names the functions the PR added, edited or
/// removed, from the base commit's tree. `m` calls `f` and is not edited:
/// its description depends on `f`'s, so its intent hash moves in this run,
/// and it is not listed. A function is named by the file path and the name
/// main's uploaded row carries, which is what the cloud joins the two by.
#[tokio::test]
async fn a_pr_result_names_the_functions_the_pr_changed() {
    let _serial = SERIAL.lock().await;
    let (tmp, _, _) = setup();
    let repo = written_repo(
        tmp.path(),
        "toolkit",
        &[
            ("package.json", r#"{ "name": "toolkit", "private": true }"#),
            (
                "src/a.ts",
                "export function f(x: number): number {\n  return x + 1;\n}\n\n\
                 export function g(): string {\n  return \"g\";\n}\n\n\
                 function h(): void {}\n",
            ),
            (
                "src/b.ts",
                "export function p(): number {\n  return 1;\n}\n\n\
                 export const q = (): number => 2;\n",
            ),
            (
                "src/d.ts",
                "import { f } from \"./a\";\n\nexport function m(): number {\n  return f(1);\n}\n",
            ),
            (
                "src/shelf.ts",
                "export class Shelf {\n  count(): number {\n    return 1;\n  }\n}\n",
            ),
        ],
    );
    let store = Store::default();
    scan(&store, &repo).await;
    let main_at = head(&repo);
    let main_keys = stored_function_keys(&store, "toolkit");
    assert!(
        main_keys.contains(&("src/a.ts".to_string(), "f".to_string())),
        "{main_keys:?}"
    );

    // The PR: `f` edited, a comment above `g`, `h` deleted, `k` new; `b.ts`
    // renamed untouched; a method edited; `e.ts` new, calling `k`.
    std::fs::write(
        repo.join("src/a.ts"),
        "export function f(x: number): number {\n  return x + 2;\n}\n\n\
         // A note about g,\n// two lines long.\n\
         export function g(): string {\n  return \"g\";\n}\n\n\
         export function k(): number {\n  return 3;\n}\n",
    )
    .unwrap();
    git(&repo, &["mv", "src/b.ts", "src/c.ts"]);
    std::fs::write(
        repo.join("src/shelf.ts"),
        "export class Shelf {\n  count(): number {\n    return 2;\n  }\n}\n",
    )
    .unwrap();
    std::fs::write(
        repo.join("src/e.ts"),
        "import { k } from \"./a\";\n\nexport function n(): number {\n  return k();\n}\n",
    )
    .unwrap();
    commit(&repo, "pr");
    event_with_base(tmp.path(), &main_at);
    let payload = pr_payload(&store, &repo).await;
    let block = &payload["functions"];

    let mut listed: Vec<(String, String, String)> = block["changed"]
        .as_array()
        .unwrap_or_else(|| panic!("no functions.changed in {payload:#}"))
        .iter()
        .map(|entry| {
            (
                entry["file"].as_str().unwrap().to_string(),
                entry["name"].as_str().unwrap().to_string(),
                entry["change"].as_str().unwrap().to_string(),
            )
        })
        .collect();
    listed.sort();
    let entry = |file: &str, name: &str, change: &str| {
        (file.to_string(), name.to_string(), change.to_string())
    };
    assert_eq!(
        listed,
        vec![
            entry("src/a.ts", "f", "edited"),
            entry("src/a.ts", "k", "added"),
            entry("src/e.ts", "n", "added"),
            entry("src/shelf.ts", "Shelf.count", "edited"),
        ],
        "g only moved, m was not touched, c.ts is b.ts renamed: {block:#}"
    );
    assert_eq!(
        block["removed"],
        serde_json::json!([{ "file": "src/a.ts", "name": "h" }]),
        "{block:#}"
    );
    assert_eq!(block["counts"]["added"], serde_json::json!(2), "{block:#}");
    assert_eq!(block["counts"]["edited"], serde_json::json!(2), "{block:#}");
    assert_eq!(
        block["counts"]["removed"],
        serde_json::json!(1),
        "{block:#}"
    );

    // The call edges, by the same file and name.
    let reference = |file: &str, name: &str| serde_json::json!([{ "file": file, "name": name }]);
    assert_eq!(
        function_named(block, "f")["called_by"],
        reference("src/d.ts", "m"),
        "{block:#}"
    );
    assert_eq!(
        function_named(block, "n")["calls"],
        reference("src/a.ts", "k"),
        "{block:#}"
    );
    assert_eq!(
        function_named(block, "k")["called_by"],
        reference("src/e.ts", "n"),
        "{block:#}"
    );

    // Every edited function is named as main's row names it, a method
    // included: the cloud finds main's copy by this key and no other.
    for edited in ["f", "Shelf.count"] {
        let named = function_named(block, edited);
        let key = (
            named["file"].as_str().unwrap().to_string(),
            named["name"].as_str().unwrap().to_string(),
        );
        assert!(
            main_keys.contains(&key),
            "{key:?} is not a key main's index holds: {main_keys:?}"
        );
    }

    // With no base commit the run says so and names nothing.
    // SAFETY: the tests in this binary run one at a time (SERIAL).
    unsafe { std::env::remove_var("GITHUB_EVENT_PATH") };
    let payload = pr_payload(&store, &repo).await;
    assert_eq!(
        payload["functions"],
        serde_json::json!({ "unknown": "no_base_commit" }),
        "{payload:#}"
    );
}

/// Run the built binary over `repo` as the GitHub Action does on a
/// `pull_request` event: from inside the checkout, with the path it is given,
/// offline. Returns the result the run posted.
fn action_pr_result(repo: &Path, path: &str, scratch: &Path) -> serde_json::Value {
    let store = scratch.join("store");
    let out = scratch.join("pr-result.json");
    let _ = std::fs::remove_dir_all(&store);
    let _ = std::fs::remove_file(&out);
    std::fs::create_dir_all(&store).unwrap();
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_carrick"));
    cmd.arg(path)
        .current_dir(repo)
        .env("CARRICK_MOCK_ALL", "1")
        .env("CARRICK_SKIP_INTENTS", "1")
        .env("CARRICK_LOCAL_STORAGE_DIR", &store)
        .env("CARRICK_PR_RESULT_OUT", &out)
        .env("GITHUB_EVENT_NAME", "pull_request")
        .env("GITHUB_REF", "refs/pull/7/merge");
    // A runner's own values would name this repo and a base commit the
    // fixture does not have.
    for var in [
        "GITHUB_REPOSITORY",
        "GITHUB_EVENT_PATH",
        "GITHUB_RUN_ID",
        "GITHUB_ACTIONS",
        "CI",
        "CARRICK_OUTPUT_JSON",
        "CARRICK_LOCAL_STORAGE_ISOLATE",
        "ACTIONS_ID_TOKEN_REQUEST_URL",
        "ACTIONS_ID_TOKEN_REQUEST_TOKEN",
    ] {
        cmd.env_remove(var);
    }
    let run = cmd.output().expect("failed to spawn carrick");
    let output = format!(
        "{}{}",
        String::from_utf8_lossy(&run.stdout),
        String::from_utf8_lossy(&run.stderr)
    );
    assert!(run.status.success(), "{output}");
    let posted = std::fs::read_to_string(&out)
        .unwrap_or_else(|error| panic!("the PR run posted no result ({error}):\n{output}"));
    serde_json::from_str(&posted).unwrap()
}

/// A PR scan names the functions the PR changed when it runs as the GitHub
/// Action runs it: the path is `.`, the checkout is the PR's merge commit,
/// and the config has a service whose directory is `.` beside one in a
/// subdirectory. The walk of that first service lists `././src/label.ts`,
/// which is the file git names `src/label.ts`. The block is the same when the
/// same checkout is scanned by its absolute path.
#[tokio::test]
async fn an_action_run_names_the_functions_of_a_service_at_the_repo_root() {
    let _serial = SERIAL.lock().await;
    let (tmp, _, _) = setup();
    let repo = written_repo(
        tmp.path(),
        "portal",
        &[
            (
                "carrick.json",
                r#"{ "services": [
                    { "name": "web", "directory": "." },
                    { "name": "edge", "directory": "workers/edge" }
                ] }"#,
            ),
            ("package.json", r#"{ "name": "portal", "private": true }"#),
            (
                "src/label.ts",
                "export function title(name: string): string {\n  return name.trim();\n}\n",
            ),
            (
                "src/old.ts",
                "export function retired(): number {\n  return 0;\n}\n",
            ),
            (
                "workers/edge/package.json",
                r#"{ "name": "edge", "private": true }"#,
            ),
            (
                "workers/edge/src/index.ts",
                "export function route(path: string): string {\n  return path;\n}\n",
            ),
        ],
    );
    git(&repo, &["branch", "-M", "main"]);

    // The PR: one function appended to a file of the root service, one file
    // of it deleted, one function of the nested service edited.
    git(&repo, &["checkout", "-q", "-b", "feature"]);
    std::fs::write(
        repo.join("src/label.ts"),
        "export function title(name: string): string {\n  return name.trim();\n}\n\n\
         export function minutes(words: number): number {\n  return Math.ceil(words / 200);\n}\n",
    )
    .unwrap();
    std::fs::remove_file(repo.join("src/old.ts")).unwrap();
    std::fs::write(
        repo.join("workers/edge/src/index.ts"),
        "export function route(path: string): string {\n  return path.toLowerCase();\n}\n",
    )
    .unwrap();
    commit(&repo, "pr");

    // Main moves on, and the checkout is the merge of the two, as
    // `refs/pull/<n>/merge` is.
    git(&repo, &["checkout", "-q", "main"]);
    std::fs::write(repo.join("NOTES.md"), "main moved\n").unwrap();
    commit(&repo, "main moves");
    let main_at = head(&repo);
    git(&repo, &["merge", "-q", "--no-ff", "-m", "merge", "feature"]);

    let scratch = tmp.path().join("action");
    let relative = action_pr_result(&repo, ".", &scratch);
    assert_eq!(relative["baseline"]["base_sha"], main_at.as_str());
    let block = &relative["functions"];
    let mut listed: Vec<(String, String, String)> = block["changed"]
        .as_array()
        .unwrap_or_else(|| panic!("no functions.changed in {relative:#}"))
        .iter()
        .map(|entry| {
            (
                entry["file"].as_str().unwrap().to_string(),
                entry["name"].as_str().unwrap().to_string(),
                entry["change"].as_str().unwrap().to_string(),
            )
        })
        .collect();
    listed.sort();
    let entry = |file: &str, name: &str, change: &str| {
        (file.to_string(), name.to_string(), change.to_string())
    };
    assert_eq!(
        listed,
        vec![
            entry("src/label.ts", "minutes", "added"),
            entry("workers/edge/src/index.ts", "route", "edited"),
        ],
        "{block:#}"
    );
    assert_eq!(
        block["removed"],
        serde_json::json!([{ "file": "src/old.ts", "name": "retired" }]),
        "{block:#}"
    );

    let absolute = action_pr_result(&repo, repo.to_str().unwrap(), &scratch);
    assert_eq!(
        absolute["functions"], relative["functions"],
        "the path the scan is given does not change what the PR changed"
    );
}

/// A file this scan could not read states none of its functions as changed,
/// whichever way it was unread: a head that does not parse, a file that is
/// not UTF-8 text (git's lossy copy of it parses), and a file whose committed
/// copy parses while the working tree's does not. Run as the Action runs it,
/// so the file the scan names and the file git names are joined for a service
/// at the root (`.`) and for a nested one.
#[tokio::test]
async fn an_action_run_states_no_function_change_in_a_file_it_could_not_read() {
    let _serial = SERIAL.lock().await;
    let (tmp, _, _) = setup();
    let repo = written_repo(
        tmp.path(),
        "portal",
        &[
            (
                "carrick.json",
                r#"{ "services": [
                    { "name": "web", "directory": "." },
                    { "name": "edge", "directory": "workers/edge" }
                ] }"#,
            ),
            ("package.json", r#"{ "name": "portal", "private": true }"#),
            (
                "src/label.ts",
                "export function title(name: string): string {\n  return name.trim();\n}\n",
            ),
            (
                "src/latin.ts",
                "export function greet(): string {\n  return \"hi\";\n}\n",
            ),
            (
                "workers/edge/package.json",
                r#"{ "name": "edge", "private": true }"#,
            ),
            (
                "workers/edge/src/index.ts",
                "export function route(path: string): string {\n  return path;\n}\n",
            ),
            (
                "workers/edge/src/legacy.ts",
                "export function shim(): number {\n  return 1;\n}\n",
            ),
        ],
    );
    git(&repo, &["branch", "-M", "main"]);

    git(&repo, &["checkout", "-q", "-b", "feature"]);
    // Does not parse: a conflict block left in the file.
    std::fs::write(
        repo.join("src/label.ts"),
        "export function title(name: string): string {\n  return name.trim();\n}\n\
         <<<<<<< ours\nexport function minutes(words: number): number {\n  return words;\n}\n\
         =======\nexport function minutes(words: number): number {\n  return words +;\n}\n>>>>>>> theirs\n",
    )
    .unwrap();
    // Not UTF-8 text: git's lossy copy still parses.
    let mut latin = b"// caf\xe9\n".to_vec();
    latin.extend_from_slice(b"export function greet(): string {\n  return \"hello\";\n}\n");
    std::fs::write(repo.join("src/latin.ts"), latin).unwrap();
    std::fs::write(
        repo.join("workers/edge/src/index.ts"),
        "export function route(path: string): string {\n  return path.toLowerCase();\n}\n",
    )
    .unwrap();
    std::fs::write(
        repo.join("workers/edge/src/legacy.ts"),
        "export function shim(): number {\n  return 2;\n}\n",
    )
    .unwrap();
    commit(&repo, "pr");

    git(&repo, &["checkout", "-q", "main"]);
    std::fs::write(repo.join("NOTES.md"), "main moved\n").unwrap();
    commit(&repo, "main moves");
    git(&repo, &["merge", "-q", "--no-ff", "-m", "merge", "feature"]);
    // Uncommitted: the scan reads the tree, the block reads the commit.
    std::fs::write(
        repo.join("workers/edge/src/legacy.ts"),
        "<<<<<<< ours\nexport function shim(): number {\n  return 2;\n}\n=======\nexport function shim( {\n>>>>>>> theirs\n",
    )
    .unwrap();

    let scratch = tmp.path().join("action");
    let relative = action_pr_result(&repo, ".", &scratch);
    let block = &relative["functions"];
    assert_eq!(
        changed_functions(&relative),
        vec!["workers/edge/src/index.ts:route:edited".to_string()],
        "{block:#}"
    );
    assert_eq!(block["removed"], serde_json::json!([]), "{block:#}");
    assert_eq!(
        block["counts"]["removed"],
        serde_json::json!(0),
        "{block:#}"
    );

    let absolute = action_pr_result(&repo, repo.to_str().unwrap(), &scratch);
    assert_eq!(
        absolute["functions"], relative["functions"],
        "the path the scan is given does not change what the PR changed"
    );
}

/// Main's side failing in any way costs the run nothing but the comparison:
/// the findings it posts are byte for byte the ones a run with no prior index
/// posts, apart from why neither could compare. (The payload's `delta`
/// differs, as it must: a prior index is what gives the run one.)
#[tokio::test]
async fn a_failing_main_side_posts_the_findings_of_a_run_without_a_baseline() {
    let _serial = SERIAL.lock().await;
    let (_tmp, producer, consumer) = setup();

    let fresh = Store::default();
    scan(&fresh, &producer).await;
    set_consumer_verb(&consumer, "PUT", 0);
    commit(&consumer, "put");
    let without_baseline = serde_json::to_string(&reasons_as(
        &pr_scan(&fresh, &consumer).await,
        "no_main_index",
    ))
    .unwrap();

    // Main calls with the right verb, so the comparison has work to do.
    let store = Store::default();
    scan(&store, &producer).await;
    set_consumer_verb(&consumer, "GET", 0);
    commit(&consumer, "main: get");
    scan(&store, &consumer).await;
    set_consumer_verb(&consumer, "PUT", 0);
    commit(&consumer, "pr: put");

    // SAFETY: the tests in this binary run one at a time (SERIAL).
    unsafe { std::env::set_var("CARRICK_MAIN_SIDE_TIMEOUT_SECS", "1") };
    for fault in [
        MainSideFault::Error,
        MainSideFault::Panic,
        MainSideFault::Hang,
    ] {
        let runs = main_side_runs();
        inject_mock_main_side_fault(fault);
        let posted = serde_json::to_string(&reasons_as(
            &pr_scan(&store, &consumer).await,
            "main_side_failed",
        ))
        .unwrap();
        assert_eq!(main_side_runs(), runs + 1, "{fault:?}: main's side ran");
        assert_eq!(posted, without_baseline, "{fault:?}");
    }
    unsafe { std::env::remove_var("CARRICK_MAIN_SIDE_TIMEOUT_SECS") };
}

/// A PR with no mismatch to mark: main's side never needs to run. (A PR that
/// leaves every scanned service as main has it is the next two tests'.)
#[tokio::test]
async fn main_side_is_skipped_when_it_has_nothing_to_add() {
    let _serial = SERIAL.lock().await;
    let (_tmp, producer, consumer) = setup();
    let store = Store::default();
    scan(&store, &producer).await;

    // Main and the PR both call with the right verb, and the PR changes the
    // call's line so the surfaces differ.
    scan(&store, &consumer).await;
    set_consumer_verb(&consumer, "GET", 2);
    commit(&consumer, "pr: pad");
    let runs = main_side_runs();
    let findings = pr_scan(&store, &consumer).await;
    assert_eq!(main_side_runs(), runs, "no mismatch, nothing run");
    assert!(
        findings.iter().all(|f| f.get("on_main").is_none()),
        "{findings:#?}"
    );
}

/// Give one function in main's stored copy of `repo` (of `service`, in a
/// multi-service repo) the kind `kind`, and return its name. The function is
/// one whose stored kind is a real one other than `kind`. `Placeholder` is
/// what a release before carrick#2036 stored for every function of a service
/// whose payload the upload boundary rewrote.
fn set_one_function_kind(store: &Store, repo: &str, service: Option<&str>, kind: &str) -> String {
    let mut changed = None;
    rewrite_main_copy(store, repo, |stored| {
        if stored.service_name.as_deref() != service {
            return;
        }
        let mut value = serde_json::to_value(&*stored).unwrap();
        let definitions = value["function_definitions"].as_object_mut().unwrap();
        let name = definitions
            .iter()
            .filter(|(_, definition)| {
                definition["node_type"] != kind && definition["node_type"] != "Placeholder"
            })
            .map(|(name, _)| name.clone())
            .min()
            .unwrap_or_else(|| panic!("main's copy has a function that is not {kind}"));
        definitions[&name]["node_type"] = serde_json::json!(kind);
        *stored = serde_json::from_value(value).unwrap();
        changed = Some(name);
    });
    changed.unwrap_or_else(|| panic!("main has a copy of {service:?}"))
}

/// Main's stored copies went up as scanned: the upload boundary found no
/// machine path to rewrite. Its rewrite reads the payload back through the
/// same reader as the download, so a copy it rewrote would match this run's
/// rewritten one even with a reader that loses fields, and the skip would
/// fire without proving the read.
fn assert_not_rewritten(store: &Store) {
    let stored = serde_json::to_string(&*store.repos.lock().unwrap()).unwrap();
    for placeholder in ["<checkout>", "<home>"] {
        assert!(
            !stored.contains(placeholder),
            "main's copy went through the upload boundary's rewrite ({placeholder})"
        );
    }
}

/// The two PR results, compared as the bytes the cloud receives, so a
/// failure prints the line where they part.
fn assert_same_result(compared: &serde_json::Value, skipped: &serde_json::Value, why: &str) {
    assert_eq!(
        serde_json::to_string_pretty(compared).unwrap(),
        serde_json::to_string_pretty(skipped).unwrap(),
        "{why}: the full comparison posted another result than the skip"
    );
}

/// carrick#2037. A PR that leaves every scanned service as main has it skips
/// main's side of the comparison, and posts what the full comparison posts.
///
/// Main's copy reaches the run through its bytes, as a CI run downloads it.
/// Before carrick#2036 that read turned every function's kind into
/// `Placeholder`, so the copy never matched the run's own scan and the skip
/// never ran. The full comparison is the same PR against the same copy with
/// one function's kind changed: the surface compares kinds and no finding
/// reads them, so main's side runs and must reach the skip's result.
#[tokio::test]
async fn a_pr_that_leaves_main_as_it_is_posts_what_the_full_comparison_posts() {
    let _serial = SERIAL.lock().await;
    let (_tmp, producer, consumer) = setup();
    let store = Store::default();
    scan(&store, &producer).await;

    // Main already calls with the wrong verb, and the PR touches only a file
    // nothing scans.
    set_consumer_verb(&consumer, "PUT", 0);
    commit(&consumer, "main: put");
    scan(&store, &consumer).await;
    std::fs::write(consumer.join("NOTES.txt"), "unscanned\n").unwrap();
    commit(&consumer, "pr: notes");
    let main_copy = store.repos.lock().unwrap().clone();
    assert_not_rewritten(&store);

    let runs = main_side_runs();
    let skipped = pr_payload(&store, &consumer).await;
    assert_eq!(main_side_runs(), runs, "same surface, main's side skipped");
    // A finding with a pairing, so it is the skip, and not a comparison with
    // nothing to mark, that kept main's side from running.
    let finding = wrong_verb(&findings_of(&skipped));
    assert_eq!(finding["on_main"], serde_json::json!(true), "{finding:#}");

    for kind in ["ArrowFunction", "Placeholder"] {
        *store.repos.lock().unwrap() = main_copy.clone();
        let changed = set_one_function_kind(&store, "inventory-svc", None, kind);
        let why = format!("{changed} is {kind} in main's copy");
        let runs = main_side_runs();
        let compared = pr_payload(&store, &consumer).await;
        assert_eq!(main_side_runs(), runs + 1, "{why}: main's side ran");
        assert_same_result(&compared, &skipped, &why);
    }
}

/// carrick#2037 on the two-service repo whose breaks only the retype check
/// finds (carrick#1491). Main's side cannot retype, so the full comparison
/// reads those breaks from main's stored verdicts; the skip must reach the
/// same answer without them.
#[tokio::test]
async fn a_two_service_pr_that_leaves_main_as_it_is_posts_what_the_full_comparison_posts() {
    let _serial = SERIAL.lock().await;
    let (tmp, _, _) = setup();
    let (repo, cassettes) = retype_repo(tmp.path());
    let _cassettes = Cassettes::from(&cassettes);

    let store = Store::default();
    scan(&store, &repo).await;
    assert_not_rewritten(&store);
    std::fs::write(repo.join("NOTES.txt"), "unscanned\n").unwrap();
    commit(&repo, "pr: notes");

    let runs = main_side_runs();
    let skipped = pr_payload(&store, &repo).await;
    assert_eq!(main_side_runs(), runs, "same surface, main's side skipped");
    for line in [6, 11] {
        let finding = call_at(&findings_of(&skipped), line);
        assert_eq!(finding["on_main"], serde_json::json!(true), "{finding:#}");
    }

    let changed = set_one_function_kind(&store, "retype-http-client", Some("web"), "ArrowFunction");
    let why = format!("{changed} is ArrowFunction in main's copy of web");
    let runs = main_side_runs();
    let compared = pr_payload(&store, &repo).await;
    assert_eq!(main_side_runs(), runs + 1, "{why}: main's side ran");
    assert_same_result(&compared, &skipped, &why);
}

/// A type mismatch is judged on main's side from main's stored type surface,
/// with the real sidecar: an existing one reads as on main after an edit that
/// moves its line, and one the PR introduces does not.
#[tokio::test]
async fn a_type_mismatch_is_checked_against_mains_stored_surface() {
    let _serial = SERIAL.lock().await;
    let (_tmp, producer, consumer) = setup();
    let store = Store::default();
    scan(&store, &producer).await;

    // Main reads the count as a string; the producer returns a number. The
    // PR only edits the file above the call.
    set_consumer_count_type(&consumer, "string");
    commit(&consumer, "main: string count");
    scan(&store, &consumer).await;
    set_consumer_verb(&consumer, "GET", 3);
    commit(&consumer, "pr: unrelated edit above the call");
    let runs = main_side_runs();
    let finding = type_mismatch(&pr_scan(&store, &consumer).await);
    assert_eq!(main_side_runs(), runs + 1, "main's side ran its type check");
    assert_eq!(finding["on_main"], serde_json::json!(true), "{finding:#}");

    // Main agrees with the producer; the PR breaks the type.
    set_consumer_count_type(&consumer, "number");
    set_consumer_verb(&consumer, "GET", 0);
    commit(&consumer, "main: number count");
    scan(&store, &consumer).await;
    set_consumer_count_type(&consumer, "string");
    commit(&consumer, "pr: string count");
    let finding = type_mismatch(&pr_scan(&store, &consumer).await);
    assert_eq!(finding["on_main"], serde_json::json!(false), "{finding:#}");
}

/// carrick#2284, with the real sidecar: the pairs the type check reached are
/// counted under what it answered, and a type the PR breaks moves its pairs
/// from compatible to incompatible.
#[tokio::test]
async fn a_typed_pr_result_counts_each_compared_pair_under_its_verdict() {
    let _serial = SERIAL.lock().await;
    let (_tmp, producer, consumer) = setup();
    let store = Store::default();
    scan(&store, &producer).await;
    scan(&store, &consumer).await;

    set_consumer_verb(&consumer, "GET", 3);
    commit(&consumer, "pr: unrelated edit above the call");
    let agreeing = pr_payload(&store, &consumer).await["checked"]["pairs"].clone();

    set_consumer_count_type(&consumer, "string");
    commit(&consumer, "pr: string count");
    let broken = pr_payload(&store, &consumer).await["checked"]["pairs"].clone();

    // The consumer's three calls share the response type the PR breaks.
    assert_eq!(
        agreeing,
        serde_json::json!({ "compatible": 3, "unverifiable": 0, "incompatible": 0, "not_compared": 0 })
    );
    assert_eq!(
        broken,
        serde_json::json!({ "compatible": 0, "unverifiable": 0, "incompatible": 3, "not_compared": 0 })
    );
}

/// The two-service repo whose consumer reads a response field off calls that
/// publish no comparable type, so only the retype check (carrick#1491) can
/// judge them: `web/src/checkout.ts` reads `response.data.x` after the calls
/// on lines 6 and 11, and `api` answers with `{ y }`. Returned with its mocked
/// model answers.
fn retype_repo(root: &Path) -> (PathBuf, PathBuf) {
    let fixture =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/retype-http-client");
    let repo = unlinked(root).join("retype-http-client");
    copy_dir(&fixture, &repo);
    git(&repo, &["init", "-q"]);
    commit(&repo, "init");
    (repo, fixture.join("__llm__"))
}

/// Answer the model from `cassettes` until the returned guard drops.
struct Cassettes;

impl Cassettes {
    fn from(cassettes: &Path) -> Self {
        // SAFETY: the tests in this binary run one at a time (SERIAL).
        unsafe {
            std::env::set_var(
                "CARRICK_MOCK_FIXTURE_DIR",
                format!("{}/", cassettes.display()),
            )
        };
        Cassettes
    }
}

impl Drop for Cassettes {
    fn drop(&mut self) {
        // SAFETY: the tests in this binary run one at a time (SERIAL).
        unsafe { std::env::remove_var("CARRICK_MOCK_FIXTURE_DIR") };
    }
}

/// The finding at the call on `line` of the consumer file, from a PR run's
/// findings.
fn call_at(findings: &[serde_json::Value], line: u32) -> serde_json::Value {
    let site = format!("web/src/checkout.ts:{line}");
    findings
        .iter()
        .find(|f| f["kind"] == "type_mismatch" && f["call_sites"][0] == site.as_str())
        .cloned()
        .unwrap_or_else(|| panic!("no type_mismatch at {site} in {findings:#?}"))
}

/// carrick-cloud#1408, the smoke test's shape. The PR run finds the broken
/// reads by retyping the consumer's calls, which needs the consumer's source
/// on disk. Main's side is recomputed from main's stored copy, which has none,
/// so the recomputation cannot judge them. Main's own scan did judge them,
/// with main's sources, and stored the answer: that answer is main's.
///
/// The PR adds an exported function after the calls, so every call keeps its
/// line and the scanned surface gains a function definition. That difference,
/// not the unordered sets the surface also holds (carrick#786), is what makes
/// main's side run, and the test checks it is there.
#[tokio::test]
async fn a_break_main_stored_from_its_own_retype_is_on_main() {
    let _serial = SERIAL.lock().await;
    let (tmp, _, _) = setup();
    let (repo, cassettes) = retype_repo(tmp.path());
    let _cassettes = Cassettes::from(&cassettes);

    let store = Store::default();
    scan(&store, &repo).await;
    {
        let repos = store.repos.lock().unwrap();
        let stored: Vec<String> = repos
            .iter()
            .flat_map(|repo| repo.compat_verdicts.iter().flatten())
            .flat_map(|row| row.sites.iter())
            .filter(|site| {
                site.response.as_ref().is_some_and(|answer| {
                    answer.verdict == carrick::operation::TypeVerdict::Incompatible
                })
            })
            .map(|site| site.consumer_location.clone())
            .collect();
        for line in [6, 11] {
            let site = format!("web/src/checkout.ts:{line}");
            assert!(
                stored.contains(&site),
                "main's scan stored its own retype of the call at {site}: {stored:?}"
            );
        }
    }

    let checkout = repo.join("web/src/checkout.ts");
    let mut source = std::fs::read_to_string(&checkout).unwrap();
    source.push_str(
        "\nexport function checkoutPath(orderId: string): string {\n  return `/checkout/${orderId}`;\n}\n",
    );
    std::fs::write(&checkout, source).unwrap();
    commit(&repo, "pr: a function after the calls");

    // The edit is in the surface the PR run compares with main's copy: a
    // main-branch scan of the PR's tree defines a function main's copy does
    // not. Checked here so the run count below never rests on chance.
    let web_functions = |store: &Store| -> std::collections::BTreeSet<String> {
        store
            .repos
            .lock()
            .unwrap()
            .iter()
            .filter(|repo| repo.service_name.as_deref() == Some("web"))
            .flat_map(|repo| repo.function_definitions.keys().cloned())
            .collect()
    };
    let pr_tree = Store::default();
    scan(&pr_tree, &repo).await;
    let added: Vec<String> = web_functions(&pr_tree)
        .difference(&web_functions(&store))
        .cloned()
        .collect();
    assert!(
        added.iter().any(|name| name.contains("checkoutPath")),
        "the PR's function is in the scanned surface: added {added:?}"
    );

    let runs = main_side_runs();
    let findings = pr_scan(&store, &repo).await;
    assert_eq!(main_side_runs(), runs + 1, "main's side ran");
    for line in [6, 11] {
        let finding = call_at(&findings, line);
        assert_eq!(finding["on_main"], serde_json::json!(true), "{finding:#}");
    }
}

/// carrick#3127. Main's side takes main's stored outcome for each pair of
/// main's own copy and sends no check for it, and the PR's result is the one
/// it posts when main's side judges every pair again (the off arm).
#[tokio::test]
async fn main_side_takes_mains_stored_outcomes_and_sends_no_check() {
    let _serial = SERIAL.lock().await;
    let (tmp, _, _) = setup();
    let (repo, cassettes) = retype_repo(tmp.path());
    let _cassettes = Cassettes::from(&cassettes);

    let store = Store::default();
    scan(&store, &repo).await;
    {
        let repos = store.repos.lock().unwrap();
        let web = repos
            .iter()
            .find(|repo| repo.service_name.as_deref() == Some("web"))
            .expect("main stored web");
        let record = web
            .pair_outcomes
            .as_ref()
            .expect("main stored web's pair outcomes");
        assert!(record.outcomes.len() >= 2, "{:?}", record.outcomes);
        assert!(
            record.outcomes.iter().all(|outcome| outcome.judged),
            "{:?}",
            record.outcomes
        );
    }

    let checkout = repo.join("web/src/checkout.ts");
    let mut source = std::fs::read_to_string(&checkout).unwrap();
    source.push_str(
        "\nexport function checkoutPath(orderId: string): string {\n  return `/checkout/${orderId}`;\n}\n",
    );
    std::fs::write(&checkout, source).unwrap();
    commit(&repo, "pr: a function after the calls");

    let (runs, checks) = (main_side_runs(), main_side_checks());
    let on = pr_payload(&store, &repo).await;
    assert_eq!(main_side_runs(), runs + 1, "main's side ran");
    assert_eq!(
        main_side_checks(),
        checks,
        "main's side sent no check: every pair took main's outcome"
    );

    let (runs, checks) = (main_side_runs(), main_side_checks());
    let off = {
        let _off = EnvVar::set("CARRICK_TYPE_REACH", "off");
        pr_payload(&store, &repo).await
    };
    assert_eq!(main_side_runs(), runs + 1, "main's side ran");
    assert_eq!(
        main_side_checks(),
        checks + 1,
        "with the decision off, main's side judges its pairs"
    );

    for field in ["findings", "delta", "verified", "checked", "baseline"] {
        assert_eq!(on[field], off[field], "{field}");
    }
    assert!(!findings_of(&on).is_empty());
    for line in [6, 11] {
        let finding = call_at(&findings_of(&on), line);
        assert_eq!(finding["on_main"], serde_json::json!(true), "{finding:#}");
    }
}

/// Review of carrick#1525 (F1). Main's stored mismatch was judged against the
/// producer as it was when main's consumer last scanned. The producer has
/// fixed the contract since, and main's recomputation, judged against the
/// producer as it is now, resolves the call as compatible. A PR that breaks
/// the call again introduces the break, whatever main's stored row says.
#[tokio::test]
async fn a_pr_that_breaks_a_call_the_producer_fixed_introduces_it() {
    let _serial = SERIAL.lock().await;
    let (_tmp, producer, consumer) = setup();
    let store = Store::default();
    scan(&store, &producer).await;

    // Main reads the count as a string; the producer returns a number, and
    // main's scan stores the mismatch.
    set_consumer_count_type(&consumer, "string");
    commit(&consumer, "main: string count");
    scan(&store, &consumer).await;

    // The producer now returns a string, and re-indexes. Main's consumer is
    // not rescanned, so its stored row still says incompatible.
    let route = producer.join("app/routes/api.v1.widgets.$widgetId.ts");
    let source = std::fs::read_to_string(&route).unwrap();
    let fixed = source
        .replace("activeCount: number;", "activeCount: string;")
        .replace("activeCount: 3", "activeCount: \"3\"");
    assert_ne!(source, fixed, "the producer's count type moved");
    std::fs::write(&route, fixed).unwrap();
    commit(&producer, "producer: string count");
    scan(&store, &producer).await;

    // The PR reads the count as a number again.
    set_consumer_count_type(&consumer, "number");
    commit(&consumer, "pr: number count");
    let finding = type_mismatch(&pr_scan(&store, &consumer).await);
    assert_eq!(finding["on_main"], serde_json::json!(false), "{finding:#}");
}

/// carrick-cloud#1408. When this clone shows main's copy to be at a commit
/// that differs from the PR's base, main moved after its last index, and a
/// finding the copy lacks may be main's: the run cannot call it introduced.
#[tokio::test]
async fn a_copy_behind_the_prs_base_never_calls_a_finding_introduced() {
    let _serial = SERIAL.lock().await;
    let (tmp, producer, consumer) = setup();
    let store = Store::default();
    scan(&store, &producer).await;

    // Main's last index calls with the right verb. Main then moves on without
    // a new index, and the PR, based on the moved main, sends the wrong verb.
    scan(&store, &consumer).await;
    set_consumer_verb(&consumer, "GET", 1);
    commit(&consumer, "main: moved after its last index");
    let base = head(&consumer);
    set_consumer_verb(&consumer, "PUT", 1);
    commit(&consumer, "pr: put");

    event_with_base(tmp.path(), &base);
    let finding = wrong_verb(&pr_scan(&store, &consumer).await);
    unsafe { std::env::remove_var("GITHUB_EVENT_PATH") };
    assert!(finding.get("on_main").is_none(), "{finding:#}");
    assert_eq!(
        finding["on_main_unknown"],
        serde_json::json!("main_index_stale"),
        "{finding:#}"
    );

    // The same PR against a copy at its base is compared.
    let fresh = Store::default();
    scan(&fresh, &producer).await;
    set_consumer_verb(&consumer, "GET", 1);
    commit(&consumer, "main: indexed");
    let base = head(&consumer);
    scan(&fresh, &consumer).await;
    set_consumer_verb(&consumer, "PUT", 1);
    commit(&consumer, "pr: put again");
    event_with_base(tmp.path(), &base);
    let finding = wrong_verb(&pr_scan(&fresh, &consumer).await);
    unsafe { std::env::remove_var("GITHUB_EVENT_PATH") };
    assert_eq!(finding["on_main"], serde_json::json!(false), "{finding:#}");
}

/// A second client in the consumer, beside the one the tests edit: a member
/// that calls the producer's health route, and a caller that imports it. The
/// PR runs below never touch these files, so their rows are what an earlier
/// scanner's copy of main is judged on (carrick#1530).
fn add_health_client(repo: &Path) {
    std::fs::write(
        repo.join("src/health-client.ts"),
        r#"import { send } from "./send.js";

export type Health = {
  status: string;
};

export class HealthClient {
  constructor(private readonly baseUrl: string) {}

  readHealth(): Promise<Health> {
    return send<Health>(`${this.baseUrl}/api/v1/health`, {
      method: "GET",
    });
  }
}
"#,
    )
    .unwrap();
    std::fs::write(
        repo.join("src/status.ts"),
        r#"import type { HealthClient } from "./health-client.js";

export async function isUp(client: HealthClient): Promise<boolean> {
  const health = await client.readHealth();
  return health.status === "ok";
}
"#,
    )
    .unwrap();
}

/// Change main's stored copy of `repo` in place, as another scanner would
/// have written it.
fn rewrite_main_copy(store: &Store, repo: &str, mut rewrite: impl FnMut(&mut CloudRepoData)) {
    let mut repos = store.repos.lock().unwrap();
    let mut rewritten = 0;
    for stored in repos.iter_mut().filter(|stored| stored.repo_name == repo) {
        rewrite(stored);
        rewritten += 1;
    }
    assert!(rewritten > 0, "main has a copy of {repo}");
}

/// The health client's row sits at its caller.
fn in_status(location: &str) -> bool {
    location.starts_with("src/status.ts")
}

/// carrick#1530. Main's copy was written by another scanner version, as it is
/// on every repo from a release until main is scanned again. The other
/// scanner read every file the PR left alone as this run does, so its copy
/// counts, and a break the PR introduces reads as introduced. Where it read
/// one of those files differently, the run cannot tell, as before.
#[tokio::test]
async fn another_scanners_copy_counts_when_it_reads_the_untouched_files_alike() {
    let _serial = SERIAL.lock().await;
    let (tmp, producer, consumer) = setup();
    let store = Store::default();
    scan(&store, &producer).await;

    // Main calls with the right verb, and has a second client the PRs leave
    // alone. Its row is in main's copy, so there is something to compare.
    add_health_client(&consumer);
    commit(&consumer, "main: get, and a health client");
    let base = head(&consumer);
    scan(&store, &consumer).await;
    {
        let repos = store.repos.lock().unwrap();
        let copy = repos
            .iter()
            .find(|stored| stored.repo_name == "inventory-svc")
            .expect("main's copy of the consumer");
        assert!(
            copy.calls
                .iter()
                .any(|call| in_status(&call.file_path.to_string_lossy())),
            "main's copy has a row for a file the PRs leave alone: {:#?}",
            copy.calls
        );
        assert_eq!(
            copy.scanner_version.as_deref(),
            Some(env!("CARGO_PKG_VERSION"))
        );
    }
    rewrite_main_copy(&store, "inventory-svc", |copy| {
        copy.scanner_version = Some("0.0.1".to_string());
    });
    event_with_base(tmp.path(), &base);

    // The PR changes the client's verb and nothing else. The rows sit at the
    // callers, which the PR did not touch, and they moved with the client:
    // the run cannot tell that from a scanner that reads the callers
    // differently, so it does not compare.
    set_consumer_verb(&consumer, "PUT", 0);
    commit(&consumer, "pr: put");
    let finding = wrong_verb(&pr_scan(&store, &consumer).await);
    assert_eq!(
        finding["on_main_unknown"],
        serde_json::json!("main_index_other_scanner"),
        "{finding:#}"
    );

    // The PR also edits the callers. Every file it left alone reads as main's
    // copy reads it, so the copy counts and the wrong verb is introduced.
    let callers = consumer.join("src/inventory.ts");
    let mut source = std::fs::read_to_string(&callers).unwrap();
    source.push_str("\n// Counts come from the catalog.\n");
    std::fs::write(&callers, source).unwrap();
    commit(&consumer, "pr: and a note in the callers");
    let finding = wrong_verb(&pr_scan(&store, &consumer).await);
    assert_eq!(finding["on_main"], serde_json::json!(false), "{finding:#}");

    // The other scanner never saw the health client's call.
    rewrite_main_copy(&store, "inventory-svc", |copy| {
        copy.calls
            .retain(|call| !in_status(&call.file_path.to_string_lossy()));
        if let Some(graph) = copy.mount_graph.as_mut() {
            graph
                .data_calls
                .retain(|call| !in_status(&call.file_location));
        }
        if let Some(manifest) = copy.type_manifest.as_mut() {
            manifest.retain(|entry| !in_status(&entry.file_path));
        }
    });
    let finding = wrong_verb(&pr_scan(&store, &consumer).await);
    unsafe { std::env::remove_var("GITHUB_EVENT_PATH") };
    assert!(finding.get("on_main").is_none(), "{finding:#}");
    assert_eq!(
        finding["on_main_unknown"],
        serde_json::json!("main_index_other_scanner"),
        "{finding:#}"
    );
}

/// Scan `repo` as PR #7 and return the endpoint delta it posted.
async fn pr_delta(store: &Store, repo: &Path) -> serde_json::Value {
    // SAFETY: the tests in this binary run one at a time (SERIAL).
    unsafe {
        std::env::set_var("GITHUB_REF", "refs/pull/7/merge");
        std::env::set_var("GITHUB_EVENT_NAME", "pull_request");
    }
    scan(store, repo).await;
    unsafe {
        std::env::remove_var("GITHUB_REF");
        std::env::remove_var("GITHUB_EVENT_NAME");
    }
    let payload = store
        .pr_results
        .lock()
        .unwrap()
        .pop()
        .expect("a PR run posts its result");
    serde_json::to_value(&payload).unwrap()["delta"].clone()
}

/// Main's stored copies of `repo_name` as another scanner release would have
/// written them: by `version`, and without the endpoint that release did not
/// state.
fn as_written_by(store: &Store, repo_name: &str, version: Option<&str>) {
    for stored in store
        .repos
        .lock()
        .unwrap()
        .iter_mut()
        .filter(|stored| stored.repo_name == repo_name)
    {
        stored.scanner_version = version.map(str::to_string);
        stored.endpoints.clear();
    }
}

/// Main's stored copies of `repo_name` without their HTTP endpoint `path`,
/// everything else as this release wrote it: an earlier reading of the same
/// tree that did not state the route.
fn forget_stored_route(store: &Store, repo_name: &str, path: &str) {
    for stored in store
        .repos
        .lock()
        .unwrap()
        .iter_mut()
        .filter(|stored| stored.repo_name == repo_name)
    {
        stored.endpoints.retain(|endpoint| {
            !matches!(
                &endpoint.key,
                carrick::operation::OperationKey::Http { path: stored, .. } if stored == path
            )
        });
    }
}

/// The `method path` of every row on one side of a posted delta.
fn delta_rows(delta: &serde_json::Value, side: &str) -> Vec<String> {
    delta[side]
        .as_array()
        .map(|refs| {
            refs.iter()
                .map(|r| {
                    format!(
                        "{} {}",
                        r["method"].as_str().unwrap_or_default(),
                        r["path"].as_str().unwrap_or_default()
                    )
                })
                .collect()
        })
        .unwrap_or_default()
}

const WIDGET_ROUTE: &str = "/api/v1/widgets/:widgetId";
const WIDGETS_FILE: &str = "app/routes/api.v1.widgets.$widgetId.ts";
const HEALTH_FILE: &str = "app/routes/api.v1.health.ts";

/// Append `text` to `file` under `repo`.
fn append_to(repo: &Path, file: &str, text: &str) {
    let path = repo.join(file);
    let mut source = std::fs::read_to_string(&path).unwrap();
    source.push_str(text);
    std::fs::write(path, source).unwrap();
}

/// Replace the first line of `file` under `repo` with `line`.
fn replace_line_two(repo: &Path, file: &str, line: &str) {
    let path = repo.join(file);
    let source = std::fs::read_to_string(&path).unwrap();
    let mut lines: Vec<&str> = source.lines().collect();
    lines[1] = line;
    std::fs::write(path, format!("{}\n", lines.join("\n"))).unwrap();
}

/// Main's stored HTTP endpoint paths of `repo_name` with `from` replaced by
/// `to`, the scanner version kept: the same index as an earlier reading of
/// this release spelled them.
fn respell_stored_paths(store: &Store, repo_name: &str, from: &str, to: &str) {
    for stored in store
        .repos
        .lock()
        .unwrap()
        .iter_mut()
        .filter(|stored| stored.repo_name == repo_name)
    {
        for endpoint in stored.endpoints.iter_mut() {
            if let carrick::operation::OperationKey::Http { path, .. } = &mut endpoint.key {
                *path = path.replace(from, to);
            }
        }
    }
}

/// carrick#3079: a route spelled differently in main's index and in the PR's
/// scan is not new and not removed; a different route still is both.
#[tokio::test]
async fn a_pr_delta_ignores_how_a_route_parameter_is_spelled() {
    let _serial = SERIAL.lock().await;
    let (_tmp, producer, _consumer) = setup();
    let repo_name = producer.file_name().unwrap().to_str().unwrap().to_string();
    let paths = |delta: &serde_json::Value, side: &str| -> Vec<String> {
        delta[side]
            .as_array()
            .map(|refs| {
                refs.iter()
                    .map(|r| r["path"].as_str().unwrap_or_default().to_string())
                    .collect()
            })
            .unwrap_or_default()
    };

    for respelled in [
        "/api/v1/widgets/{widgetId}",
        "/api/v1/widgets/${widgetId}",
        "/api/v1/widgets/:id",
    ] {
        let store = Store::default();
        scan(&store, &producer).await;
        respell_stored_paths(&store, &repo_name, "/api/v1/widgets/:widgetId", respelled);
        event_with_base(_tmp.path(), &head(&producer));
        let delta = pr_delta(&store, &producer).await;
        assert!(!delta.is_null(), "{respelled}: a delta is posted");
        assert!(
            paths(&delta, "new_endpoints").is_empty(),
            "{respelled}: {delta:#}"
        );
        assert!(
            paths(&delta, "removed_endpoints").is_empty(),
            "{respelled}: {delta:#}"
        );
    }

    let store = Store::default();
    scan(&store, &producer).await;
    respell_stored_paths(&store, &repo_name, "/widgets/", "/gadgets/");
    event_with_base(_tmp.path(), &head(&producer));
    let delta = pr_delta(&store, &producer).await;
    assert_eq!(
        paths(&delta, "new_endpoints"),
        vec!["/api/v1/widgets/:widgetId"]
    );
    assert_eq!(
        paths(&delta, "removed_endpoints"),
        vec!["/api/v1/gadgets/:widgetId"]
    );
}

/// carrick#1712: a row the PR did not add never shows as new. Main's index
/// written by this release lacking an endpoint the PR's scan states is a real
/// difference, and the delta lists it; the same index written by another
/// release, or by one that did not say which, is no baseline for the delta,
/// so the PR posts none.
#[tokio::test]
async fn a_pr_shows_no_endpoint_delta_against_an_index_another_release_wrote() {
    let _serial = SERIAL.lock().await;
    let (_tmp, producer, _consumer) = setup();
    let repo_name = producer.file_name().unwrap().to_str().unwrap().to_string();
    let new_paths = |delta: &serde_json::Value| -> Vec<String> {
        delta["new_endpoints"]
            .as_array()
            .map(|refs| {
                refs.iter()
                    .map(|r| r["path"].as_str().unwrap_or_default().to_string())
                    .collect()
            })
            .unwrap_or_default()
    };

    let store = Store::default();
    scan(&store, &producer).await;
    as_written_by(&store, &repo_name, Some(env!("CARGO_PKG_VERSION")));
    // The PR adds a route file, so the rows its scan states there are the
    // PR's own, and this release's index lacks them (carrick#3080).
    let base = head(&producer);
    std::fs::write(
        producer.join("app/routes/api.v1.gizmos.ts"),
        "export async function loader(): Promise<{ ok: boolean }> {\n  return { ok: true };\n}\n",
    )
    .unwrap();
    commit(&producer, "pr: a gizmos route");
    event_with_base(_tmp.path(), &base);
    let delta = pr_delta(&store, &producer).await;
    assert_eq!(
        new_paths(&delta),
        vec!["/api/v1/gizmos"],
        "this release's index lacks the endpoint, so the PR lists it: {delta:#}"
    );

    for other in [Some("0.0.1"), None] {
        let store = Store::default();
        scan(&store, &producer).await;
        as_written_by(&store, &repo_name, other);
        event_with_base(_tmp.path(), &head(&producer));
        let delta = pr_delta(&store, &producer).await;
        assert!(delta.is_null(), "{other:?}: {delta:#}");
    }
}

/// carrick#3080: the delta lists a row only when the PR's own diff places it.
/// A route main's reading lacked, in a file the PR edits on other lines or
/// does not touch, is a reading that moved, not the PR's.
#[tokio::test]
async fn a_pr_delta_lists_only_rows_the_prs_diff_places() {
    let _serial = SERIAL.lock().await;
    let (tmp, producer, _consumer) = setup();
    let repo_name = producer.file_name().unwrap().to_str().unwrap().to_string();

    // Edited file: the PR changes a comment on line 2 of the widgets file.
    // Main's reading lacked the route that file has always held.
    let store = Store::default();
    scan(&store, &producer).await;
    forget_stored_route(&store, &repo_name, WIDGET_ROUTE);
    let base = head(&producer);
    replace_line_two(
        &producer,
        WIDGETS_FILE,
        "// GET /api/v1/widgets/:widgetId, edited.",
    );
    commit(&producer, "pr: a comment");
    event_with_base(tmp.path(), &base);
    let delta = pr_delta(&store, &producer).await;
    assert!(!delta.is_null(), "a delta is posted: {delta:#}");
    assert_eq!(
        delta_rows(&delta, "new_endpoints"),
        Vec::<String>::new(),
        "{delta:#}"
    );
    assert_eq!(
        delta_rows(&delta, "removed_endpoints"),
        Vec::<String>::new(),
        "{delta:#}"
    );

    // Edited file with a new route: the same PR adds an `action` export, and
    // only the route it adds is listed.
    append_to(
        &producer,
        WIDGETS_FILE,
        "\nexport async function action(): Promise<{ ok: boolean }> {\n  return { ok: true };\n}\n",
    );
    commit(&producer, "pr: an action");
    event_with_base(tmp.path(), &base);
    let delta = pr_delta(&store, &producer).await;
    assert_eq!(
        delta_rows(&delta, "new_endpoints"),
        vec![format!("POST {WIDGET_ROUTE}")],
        "{delta:#}"
    );
}

#[tokio::test]
async fn a_pr_delta_leaves_out_a_row_in_a_file_the_pr_did_not_touch() {
    let _serial = SERIAL.lock().await;
    let (tmp, producer, _consumer) = setup();
    let repo_name = producer.file_name().unwrap().to_str().unwrap().to_string();
    let store = Store::default();
    scan(&store, &producer).await;
    forget_stored_route(&store, &repo_name, WIDGET_ROUTE);
    let base = head(&producer);
    append_to(&producer, HEALTH_FILE, "\n// A note.\n");
    commit(&producer, "pr: health note");
    event_with_base(tmp.path(), &base);
    let delta = pr_delta(&store, &producer).await;
    assert!(!delta.is_null(), "a delta is posted: {delta:#}");
    assert_eq!(
        delta_rows(&delta, "new_endpoints"),
        Vec::<String>::new(),
        "{delta:#}"
    );
    assert_eq!(
        delta_rows(&delta, "removed_endpoints"),
        Vec::<String>::new(),
        "{delta:#}"
    );
}

/// Main gained a route file after the PR branched, and its index was scanned
/// there: the route is main's, not one the PR removed.
#[tokio::test]
async fn a_pr_delta_does_not_list_a_route_main_gained_after_the_pr_branched() {
    let _serial = SERIAL.lock().await;
    let (tmp, producer, _consumer) = setup();
    let base = head(&producer);

    git(&producer, &["checkout", "-q", "-b", "main-moves"]);
    std::fs::write(
        producer.join("app/routes/api.v1.gadgets.ts"),
        "export async function loader(): Promise<{ ok: boolean }> {\n  return { ok: true };\n}\n",
    )
    .unwrap();
    commit(&producer, "main: a gadgets route");
    let moved = head(&producer);
    let store = Store::default();
    scan(&store, &producer).await;

    git(&producer, &["checkout", "-q", "-b", "pr", &base]);
    append_to(&producer, HEALTH_FILE, "\n// A note.\n");
    commit(&producer, "pr: health note");
    event_with_base(tmp.path(), &moved);
    let delta = pr_delta(&store, &producer).await;
    assert!(!delta.is_null(), "a delta is posted: {delta:#}");
    assert_eq!(
        delta_rows(&delta, "removed_endpoints"),
        Vec::<String>::new(),
        "{delta:#}"
    );
    assert_eq!(
        delta_rows(&delta, "new_endpoints"),
        Vec::<String>::new(),
        "{delta:#}"
    );
}

/// Controls: a route file the PR adds is new, and one it deletes is removed.
#[tokio::test]
async fn a_pr_delta_lists_a_route_file_the_pr_adds_or_deletes() {
    let _serial = SERIAL.lock().await;
    let (tmp, producer, _consumer) = setup();
    let repo_name = producer.file_name().unwrap().to_str().unwrap().to_string();
    let store = Store::default();
    scan(&store, &producer).await;
    let base = head(&producer);

    std::fs::write(
        producer.join("app/routes/api.v1.gizmos.ts"),
        "export async function loader(): Promise<{ ok: boolean }> {\n  return { ok: true };\n}\n",
    )
    .unwrap();
    commit(&producer, "pr: a gizmos route");
    event_with_base(tmp.path(), &base);
    let delta = pr_delta(&store, &producer).await;
    assert_eq!(
        delta_rows(&delta, "new_endpoints"),
        vec!["GET /api/v1/gizmos"],
        "{delta:#}"
    );
    assert_eq!(
        delta_rows(&delta, "removed_endpoints"),
        Vec::<String>::new(),
        "{delta:#}"
    );

    git(&producer, &["rm", "-q", HEALTH_FILE]);
    commit(&producer, "pr: drop the health route");
    let delta = pr_delta(&store, &producer).await;
    assert_eq!(
        delta_rows(&delta, "removed_endpoints"),
        vec!["GET /api/v1/health"],
        "{repo_name}: {delta:#}"
    );
}

/// Without a base commit the run cannot tell what the PR changed, so it
/// shows no delta.
#[tokio::test]
async fn a_pr_with_no_base_commit_shows_no_endpoint_delta() {
    let _serial = SERIAL.lock().await;
    let (_tmp, producer, _consumer) = setup();
    let repo_name = producer.file_name().unwrap().to_str().unwrap().to_string();
    let store = Store::default();
    scan(&store, &producer).await;
    forget_stored_route(&store, &repo_name, WIDGET_ROUTE);
    let delta = pr_delta(&store, &producer).await;
    assert!(delta.is_null(), "{delta:#}");
}

// carrick#3095: one seeded change per finding kind and per protocol, run as a
// real PR scan against main's stored index. The fixture and its answer key are
// `tests/fixtures/pr-seeds/README.md`. Every seed edits `orders-api` (or
// `admin-api`) and leaves `storefront` as main has it, so each break is a
// consumer the PR did not update. A seed whose payload is dark today holds its
// full assertion under `#[ignore]`, naming the issue that fixes it; that issue
// removes the ignore as its failing-first test.

/// The process environment a seed scan starts from: the model replayed from
/// cassettes, and no runner event.
fn seed_env() {
    // SAFETY: the tests in this binary run one at a time (SERIAL).
    unsafe {
        std::env::set_var("CARRICK_MOCK_ALL", "1");
        std::env::remove_var("GITHUB_REF");
        std::env::remove_var("GITHUB_EVENT_NAME");
        std::env::remove_var("GITHUB_REPOSITORY");
        std::env::remove_var("GITHUB_EVENT_PATH");
    }
}

/// Where a seed repo keeps the model's answers: beside the scanned tree, never
/// in it or its git history, so a seed's edit of an answer is not part of the
/// PR's diff, as on a real PR. A repo `<root>/<name>` keeps them at
/// `<root>/__llm__/<name>`.
fn seed_cassettes(repo: &Path) -> PathBuf {
    repo.parent()
        .unwrap()
        .join("__llm__")
        .join(repo.file_name().unwrap())
}

/// A fresh git repo holding a copy of `tests/fixtures/pr-seeds/<name>`, its
/// `__llm__/` moved beside the tree (`seed_cassettes`) before the first commit.
fn seed_repo(root: &Path, name: &str) -> PathBuf {
    let src = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/pr-seeds")
        .join(name);
    let repo = unlinked(root).join(name);
    copy_dir(&src, &repo);
    let cassettes = seed_cassettes(&repo);
    std::fs::create_dir_all(cassettes.parent().unwrap()).unwrap();
    std::fs::rename(repo.join("__llm__"), &cassettes).unwrap();
    git(&repo, &["init", "-q"]);
    commit(&repo, "init");
    repo
}

/// Replace each `from` in `file` of `repo` with its `to`. A `from` the file
/// lacks panics, so a seed that stops applying fails loudly.
fn edit(repo: &Path, file: &str, replacements: &[(&str, &str)]) {
    edit_at(&repo.join(file), file, replacements);
}

/// `edit` of the file at `path`, named `file` in a failure.
fn edit_at(path: &Path, file: &str, replacements: &[(&str, &str)]) {
    let mut source = std::fs::read_to_string(path).unwrap();
    for (from, to) in replacements {
        assert!(
            source.contains(from),
            "seed edit: {from:?} is not in {file}"
        );
        source = source.replace(from, to);
    }
    std::fs::write(path, source).unwrap();
}

/// The seeds' manifest (`tests/fixtures/pr-seeds/seeds.json`): each seed's
/// edits, and the check a correct Carrick posts for it, which the private
/// PR-accuracy instrument scores the cloud's rendering against.
fn seed_manifest() -> serde_json::Value {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/pr-seeds/seeds.json");
    serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap()
}

/// The manifest entry of seed `name`.
fn seed_entry(name: &str) -> serde_json::Value {
    seed_manifest()["seeds"]
        .as_array()
        .unwrap()
        .iter()
        .find(|seed| seed["name"] == name)
        .cloned()
        .unwrap_or_else(|| panic!("no seed {name} in seeds.json"))
}

/// Apply the edits of seed `name` from the manifest to `repo`: the one
/// definition of each seed, which the PR-accuracy instrument replays too.
fn apply_seed(repo: &Path, name: &str) {
    apply_edits(repo, name, &seed_entry(name)["edits"]);
}

/// Apply the commits main made after its index and before the PR's base
/// (`main_moves`, `at: before_base`, F1) of seed `name` to `repo`; nothing
/// for a seed with none.
fn apply_main_moves(repo: &Path, name: &str) {
    let entry = seed_entry(name);
    let moves = &entry["main_moves"];
    if moves.is_null() {
        return;
    }
    assert_eq!(
        moves["at"], "before_base",
        "{name}: main_moves.at is before_base (after_base is not read yet)"
    );
    apply_edits(repo, name, &moves["edits"]);
}

/// Apply the edit ops `edits` of seed `name` to `repo`.
fn apply_edits(repo: &Path, name: &str, edits: &serde_json::Value) {
    for op in edits.as_array().unwrap() {
        let field = |key: &str| {
            op[key]
                .as_str()
                .unwrap_or_else(|| panic!("{name}: {key} in {op}"))
        };
        let model_answer = ["file", "from", "to"].iter().any(|key| {
            op[key]
                .as_str()
                .is_some_and(|path| path.starts_with("__llm__/"))
        });
        if model_answer {
            assert_eq!(
                field("op"),
                "replace",
                "{name}: a seed edits model answers by replace only"
            );
        }
        match field("op") {
            "replace" => {
                let pairs: Vec<(String, String)> = op["pairs"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|pair| {
                        (
                            pair[0].as_str().unwrap().to_string(),
                            pair[1].as_str().unwrap().to_string(),
                        )
                    })
                    .collect();
                let pairs: Vec<(&str, &str)> = pairs
                    .iter()
                    .map(|(from, to)| (from.as_str(), to.as_str()))
                    .collect();
                match field("file").strip_prefix("__llm__/") {
                    Some(answer) => {
                        edit_at(&seed_cassettes(repo).join(answer), field("file"), &pairs)
                    }
                    None => edit(repo, field("file"), &pairs),
                }
            }
            "move" => git(repo, &["mv", field("from"), field("to")]),
            "copy" => {
                std::fs::copy(repo.join(field("from")), repo.join(field("to"))).unwrap();
            }
            "write" => {
                let path = repo.join(field("file"));
                std::fs::create_dir_all(path.parent().unwrap()).unwrap();
                std::fs::write(path, field("text")).unwrap();
            }
            "delete" => git(repo, &["rm", "-q", field("file")]),
            other => panic!("{name}: unknown edit op {other}"),
        }
    }
}

/// The PR result of seed `name`, its edits applied to its repo. A seed whose
/// correct check succeeds (a quiet seed) must mark no lost pairing
/// (carrick#3092), so every test of one asserts that here. Every seed is also
/// held to its declared stage (`known_miss.stage`), in both directions
/// (carrick-cloud#2880): the scanner stages the payload reaches must be the
/// declared ones, so a fix that closes a miss fails until the declaration
/// moves, and a declaration never outlives its miss.
async fn manifest_seed_payload(name: &str) -> serde_json::Value {
    let entry = seed_entry(name);
    assert!(
        !seed_stages::is_retired(&entry),
        "{name} is retired: drop its tests"
    );
    let repo = entry["repo"].as_str().unwrap().to_string();
    // A seed whose main moved after its index is scanned as the runner scans
    // a pull request, `--changed-only`, so the services its PR leaves alone
    // are carried at main's copy (F1).
    let _changed_only = (!entry["main_moves"].is_null()).then(ChangedOnly::on);
    let payload = seed_payload_moved(
        &repo,
        &|dir| apply_main_moves(dir, name),
        |dir| apply_seed(dir, name),
        reach_pair_wanted(name),
    )
    .await;
    seed_stages::assert_declared_stage(name, &entry, &payload);
    // A seed that declares a known miss is held to its declared stage instead
    // of the quiet check, because the miss is the row the quiet check would
    // reject.
    if entry["expect"]["conclusion"] == "success" && seed_stages::declared_stage(&entry).is_none() {
        if entry["main_moves"].is_null() {
            assert_no_lost_pairing_but_unread(&payload);
        } else {
            // A quiet PR on a copy main moved may still lose a pairing the
            // stale copy held; the row is then never compared (F1-T2).
            assert_no_certain_lost_pairing(&payload);
        }
    }
    payload
}

/// A lost pairing of the payload is never judged certain: each is unjudged
/// (`on_main_unknown`), not the PR's own.
fn assert_no_certain_lost_pairing(payload: &serde_json::Value) {
    for finding in findings_of(payload) {
        if finding.get("removed").is_some() {
            assert!(
                finding.get("on_main") != Some(&serde_json::json!(false))
                    && finding["on_main_unknown"].is_string(),
                "a lost pairing judged certain: {finding:#}"
            );
        }
    }
}

/// The delta rows the manifest says seed `name`'s correct check carries.
fn manifest_delta(name: &str, kind: &str) -> Vec<String> {
    seed_entry(name)["expect"]["rows"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|row| row["kind"] == kind)
        .map(|row| row["label"].as_str().unwrap().to_string())
        .collect()
}

/// Every seed in the manifest applies to its fixture repo, and names a repo
/// one of its stores scans.
#[test]
fn every_manifest_seed_applies_to_its_repo() {
    let manifest = seed_manifest();
    let stores = manifest["stores"].as_object().unwrap();
    let tmp = tempfile::tempdir().unwrap();
    for seed in manifest["seeds"].as_array().unwrap() {
        if seed_stages::is_retired(seed) {
            continue;
        }
        let name = seed["name"].as_str().unwrap();
        let repo_name = seed["repo"].as_str().unwrap();
        assert!(
            stores
                .values()
                .any(|repos| repos.as_array().unwrap().iter().any(|r| r == repo_name)),
            "{name}: no store scans {repo_name}"
        );
        let root = tmp.path().join(name);
        std::fs::create_dir_all(&root).unwrap();
        let repo = seed_repo(&root, repo_name);
        apply_main_moves(&repo, name);
        commit(&repo, "main: after its index");
        apply_seed(&repo, name);
    }
}

/// `seeds.json` is well formed: `change` from the closed list, `known_miss` a
/// `{stage, issues}` object and never a status or a string, `retired` a
/// `{date, reason}` object (carrick-cloud#2880).
#[test]
fn every_known_miss_is_structured() {
    for seed in seed_manifest()["seeds"].as_array().unwrap() {
        if let Some(problem) = seed_stages::seed_shape_problem(seed) {
            panic!("{problem}");
        }
    }
}

/// The checks behind `every_known_miss_is_structured` refuse the shapes the
/// table must never hold.
#[test]
fn a_malformed_seed_entry_is_refused() {
    let seed = |extra: serde_json::Value| {
        let mut seed = serde_json::json!({"name": "s", "change": "quiet"});
        seed.as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        seed
    };
    let refused = |extra: serde_json::Value| seed_stages::seed_shape_problem(&seed(extra));
    assert!(refused(serde_json::json!({})).is_none());
    assert!(refused(serde_json::json!({"known_miss": "waits on carrick#1"})).is_some());
    assert!(refused(serde_json::json!({"status": "open"})).is_some());
    assert!(refused(serde_json::json!({"known_miss": {"stage": "shown", "issues": []}})).is_some());
    assert!(
        refused(serde_json::json!({"known_miss": {"stage": "later", "issues": ["carrick#1"]}}))
            .is_some()
    );
    assert!(
        refused(serde_json::json!({"known_miss": {"stage": "shown", "issues": ["carrick#1"], "note": "x"}}))
            .is_some()
    );
    assert!(
        refused(
            serde_json::json!({"known_miss": {"stage": "shown", "issues": ["carrick-cloud#2"]}})
        )
        .is_none()
    );
    assert!(refused(serde_json::json!({"retired": {"date": "2026-11-03"}})).is_some());
    assert!(
        refused(serde_json::json!({"retired": {"date": "2026-11-03", "reason": "moved"}}))
            .is_none()
    );
    let mut unlisted = seed(serde_json::json!({}));
    unlisted["change"] = serde_json::json!("other");
    assert!(seed_stages::seed_shape_problem(&unlisted).is_some());
}

/// A `files_not_read` entry with reason `operations_missing` is not a raiser,
/// so a clean title stays right; any other reason still raises.
#[test]
fn an_operations_missing_file_does_not_raise_a_clean_title() {
    let entry = serde_json::json!({"expect": {
        "title": "no_contract_changes", "conclusion": "success", "rows": []}});
    let payload = |reason: &str| {
        serde_json::json!({"delta": {"files_not_read": [
            {"file": "a.ts", "reason": reason, "operations": []}]}})
    };
    assert!(seed_stages::wrong_scanner_stages(&entry, &payload("operations_missing")).is_empty());
    let wrong = seed_stages::wrong_scanner_stages(&entry, &payload("does_not_parse"));
    assert_eq!(wrong.len(), 1);
    assert_eq!(wrong[0].0, 3);
}

/// The PR check posts a removed row only when it is a fact (the renderer's
/// `isFactRow`), so a candidate removed row, or one that states no
/// `edge_source`, is no false row of a closed-world seed, nor is the call
/// still made of it (carrick#3778 S0).
#[test]
fn a_removed_row_the_renderer_does_not_post_is_no_false_row() {
    let entry = serde_json::json!({"expect": {
        "title": "no_contract_changes", "conclusion": "success", "rows": []}});
    let payload = |row: serde_json::Value| {
        serde_json::json!({
            "delta": {"removed_endpoints": [row]},
            "findings": [{"kind": "missing_endpoint", "method": "GET", "path": "/api/rpc/shelf.get"}],
        })
    };
    let removed = |source: Option<&str>| {
        let mut row = serde_json::json!({"method": "GET", "path": "/api/rpc/shelf.get"});
        if let Some(source) = source {
            row["edge_source"] = serde_json::json!(source);
        }
        seed_stages::wrong_scanner_stages(&entry, &payload(row))
    };
    assert_eq!(removed(Some("candidate")), Vec::new());
    assert_eq!(removed(None), Vec::new());
    let wrong = removed(Some("fact"));
    assert_eq!(wrong.len(), 2, "{wrong:?}");
    assert!(wrong.iter().all(|(stage, _)| *stage == 3), "{wrong:?}");
}

/// Every seed that takes part in runs has its stage asserted by a test that
/// runs: a seed whose only test is `#[ignore]`d would carry a declaration
/// nothing holds it to (carrick-cloud#2880).
#[test]
fn every_seed_has_a_stage_test() {
    let names: Vec<String> = seed_manifest()["seeds"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|seed| !seed_stages::is_retired(seed))
        .map(|seed| seed["name"].as_str().unwrap().to_string())
        .collect();
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/pr_on_main_test.rs");
    let source = std::fs::read_to_string(path).unwrap();
    let covered = seed_stages::seeds_with_a_running_test(&source, &names);
    let missing: Vec<&String> = names.iter().filter(|n| !covered.contains(n)).collect();
    assert!(
        missing.is_empty(),
        "no running test calls manifest_seed_payload for {missing:?}"
    );
}

/// Main's index of the seed fixture, built once per run of this binary: the
/// stored rows of the `orders-api` and `storefront` store, of the `admin-api`
/// store (its router stub pins a package no registry has, which would fail
/// every cross-repo type check it joined, trap 1), of the `rpc-api` store
/// (the same trap: its procedure and web stubs), and the trees they came
/// from. Each seed copies what it edits.
struct MainSnapshot {
    trees: PathBuf,
    shared_rows: Vec<CloudRepoData>,
    shared_reach: ReachObjects,
    admin_rows: Vec<CloudRepoData>,
    admin_reach: ReachObjects,
    rpc_rows: Vec<CloudRepoData>,
    rpc_reach: ReachObjects,
    shelf_rows: Vec<CloudRepoData>,
    shelf_reach: ReachObjects,
    jobs_rows: Vec<CloudRepoData>,
    jobs_reach: ReachObjects,
    parcel_rows: Vec<CloudRepoData>,
    parcel_reach: ReachObjects,
    desk_rows: Vec<CloudRepoData>,
    desk_reach: ReachObjects,
    fleet_rows: Vec<CloudRepoData>,
    fleet_reach: ReachObjects,
    till_rows: Vec<CloudRepoData>,
    till_reach: ReachObjects,
}

static MAIN: tokio::sync::OnceCell<MainSnapshot> = tokio::sync::OnceCell::const_new();

/// The file in a snapshot directory that holds its rows and reach records.
/// It is renamed into place last, so its presence means the directory is
/// complete.
const SNAPSHOT_FILE: &str = "snapshot.json";

impl MainSnapshot {
    /// The snapshot as `SNAPSHOT_FILE` holds it, beside its trees.
    fn to_json(&self) -> serde_json::Value {
        let reach = |objects: &ReachObjects| {
            use base64::Engine as _;
            let mut entries: Vec<serde_json::Value> = objects
                .iter()
                .map(|((repo, service), gz)| {
                    serde_json::json!([
                        repo,
                        service,
                        base64::engine::general_purpose::STANDARD.encode(gz)
                    ])
                })
                .collect();
            entries.sort_by_key(|entry| entry.to_string());
            entries
        };
        serde_json::json!({
            "shared_rows": self.shared_rows,
            "shared_reach": reach(&self.shared_reach),
            "admin_rows": self.admin_rows,
            "admin_reach": reach(&self.admin_reach),
            "rpc_rows": self.rpc_rows,
            "rpc_reach": reach(&self.rpc_reach),
            "shelf_rows": self.shelf_rows,
            "shelf_reach": reach(&self.shelf_reach),
            "jobs_rows": self.jobs_rows,
            "jobs_reach": reach(&self.jobs_reach),
            "parcel_rows": self.parcel_rows,
            "parcel_reach": reach(&self.parcel_reach),
            "desk_rows": self.desk_rows,
            "desk_reach": reach(&self.desk_reach),
            "fleet_rows": self.fleet_rows,
            "till_rows": self.till_rows,
            "fleet_reach": reach(&self.fleet_reach),
            "till_reach": reach(&self.till_reach),
        })
    }
}

/// Scan `repo` typed, with the model answering from its own `__llm__`.
async fn scan_seed_repo(store: &Store, repo: &Path) {
    let _cassettes = Cassettes::from(&seed_cassettes(repo));
    scan(store, repo).await;
}

/// The pair answers seed `name`'s base index holds (`base_pair_answers`,
/// carrick#5630), or none.
fn base_pair_answers(name: &str) -> Vec<serde_json::Value> {
    seed_entry(name)["base_pair_answers"]
        .as_array()
        .cloned()
        .unwrap_or_default()
}

/// The pair answers main's index of `repo` holds: the one list every live
/// seed of that repo names, since main is scanned once per store here (the
/// PR-accuracy instrument answers each seed's base on its own).
fn store_pair_answers(repo: &str) -> Vec<serde_json::Value> {
    let lists: Vec<Vec<serde_json::Value>> = seed_manifest()["seeds"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|seed| seed["repo"] == repo && !seed_stages::is_retired(seed))
        .map(|seed| base_pair_answers(seed["name"].as_str().unwrap()))
        .collect();
    let first = lists.first().cloned().unwrap_or_default();
    assert!(
        lists.iter().all(|list| *list == first),
        "every seed of {repo} names the same base_pair_answers"
    );
    first
}

/// The runner's answers file for `answers`, each bound to the one entry of
/// the pair queue `queue` with its call (`<file>:<line>`) and part, which
/// gives its service, pair id and both hashes, as a questions run's runner
/// binds a model's answer to the part it asked about.
fn pair_answers_file(
    queue: &serde_json::Value,
    answers: &[serde_json::Value],
) -> serde_json::Value {
    let entries = queue["pair_queue"].as_array().cloned().unwrap_or_default();
    let records: Vec<serde_json::Value> = answers
        .iter()
        .map(|answer| {
            let hits: Vec<&serde_json::Value> = entries
                .iter()
                .filter(|e| {
                    format!(
                        "{}:{}",
                        e["call"]["file"].as_str().unwrap(),
                        e["call"]["line"]
                    ) == answer["call"].as_str().unwrap()
                        && e["pair"]["part"] == answer["part"]
                })
                .collect();
            assert_eq!(
                hits.len(),
                1,
                "{answer} binds to one pair queue entry: {queue:#}"
            );
            let e = hits[0];
            serde_json::json!({
                "service": e["service"], "pair_id": e["pair_id"], "call": e["call"],
                "packet_sha256": e["packet_sha256"], "stale_key": e["stale_key"],
                "answer": answer["answer"], "reason": answer["reason"],
            })
        })
        .collect();
    serde_json::json!({"version": "carrick.type-places/1", "places": [], "pair_judgements": records})
}

/// Scan `repo` into `store` as a questions run does when `answers` is not
/// empty: scan 1 writes the pair queue (into a store of its own), the
/// answers are bound to its entries, and scan 2 reads them from the answers
/// file. Every answer must be kept fresh on its consumer's row.
async fn scan_answered_seed_repo(store: &Store, repo: &Path, answers: &[serde_json::Value]) {
    if answers.is_empty() {
        scan_seed_repo(store, repo).await;
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let queue_path = dir.path().join("question-queue.json");
    {
        let _out = EnvVar::set("CARRICK_QUESTION_QUEUE_OUT", &queue_path.to_string_lossy());
        scan_seed_repo(&Store::default(), repo).await;
    }
    let queue: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&queue_path).unwrap()).unwrap();
    let file = pair_answers_file(&queue, answers);
    let answers_path = dir.path().join("answers.json");
    std::fs::write(&answers_path, file.to_string()).unwrap();
    {
        let _answers = EnvVar::set("CARRICK_TYPE_PLACES", &answers_path.to_string_lossy());
        scan_seed_repo(store, repo).await;
    }
    let rows = serde_json::to_value(store.repos.lock().unwrap().clone()).unwrap();
    for record in file["pair_judgements"].as_array().unwrap() {
        assert!(
            rows.as_array().unwrap().iter().any(|row| {
                row["service_name"] == record["service"]
                    && row["pair_judgements"].as_array().is_some_and(|kept| {
                        kept.iter()
                            .any(|k| k["pair_id"] == record["pair_id"] && k["fresh"] == true)
                    })
            }),
            "the base kept no fresh answer for {record}"
        );
    }
}

/// Seed main's trees under `trees` and scan them into the three stores.
async fn build_snapshot(trees: &Path) -> MainSnapshot {
    seed_env();
    std::fs::create_dir_all(trees).unwrap();
    let orders = seed_repo(trees, "orders-api");
    let storefront = seed_repo(trees, "storefront");
    let admin = seed_repo(trees, "admin-api");
    let shared = Store::default();
    scan_seed_repo(&shared, &orders).await;
    scan_seed_repo(&shared, &storefront).await;
    scan_seed_repo(&shared, &orders).await;
    let admin_store = Store::default();
    scan_seed_repo(&admin_store, &admin).await;
    let rpc = seed_repo(trees, "rpc-api");
    let rpc_store = Store::default();
    scan_seed_repo(&rpc_store, &rpc).await;
    let shelf = seed_repo(trees, "rpc-shelf");
    let shelf_store = Store::default();
    scan_seed_repo(&shelf_store, &shelf).await;
    let jobs_sender = seed_repo(trees, "jobs-sender");
    let jobs_worker = seed_repo(trees, "jobs-worker");
    let jobs_store = Store::default();
    scan_seed_repo(&jobs_store, &jobs_sender).await;
    scan_seed_repo(&jobs_store, &jobs_worker).await;
    scan_seed_repo(&jobs_store, &jobs_sender).await;
    let parcel = seed_repo(trees, "parcel-desk");
    let parcel_store = Store::default();
    scan_seed_repo(&parcel_store, &parcel).await;
    let desk_api = seed_repo(trees, "desk-api");
    let desk_web = seed_repo(trees, "desk-web");
    let desk_store = Store::default();
    scan_seed_repo(&desk_store, &desk_api).await;
    scan_seed_repo(&desk_store, &desk_web).await;
    scan_seed_repo(&desk_store, &desk_api).await;
    let fleet = seed_repo(trees, "fleet-desk");
    let fleet_store = Store::default();
    scan_seed_repo(&fleet_store, &fleet).await;
    let till = seed_repo(trees, "till-desk");
    let till_store = Store::default();
    scan_answered_seed_repo(&till_store, &till, &store_pair_answers("till-desk")).await;
    MainSnapshot {
        trees: unlinked(trees),
        shared_rows: shared.repos.lock().unwrap().clone(),
        shared_reach: shared.type_reach.lock().unwrap().clone(),
        admin_rows: admin_store.repos.lock().unwrap().clone(),
        admin_reach: admin_store.type_reach.lock().unwrap().clone(),
        rpc_rows: rpc_store.repos.lock().unwrap().clone(),
        rpc_reach: rpc_store.type_reach.lock().unwrap().clone(),
        shelf_rows: shelf_store.repos.lock().unwrap().clone(),
        shelf_reach: shelf_store.type_reach.lock().unwrap().clone(),
        jobs_rows: jobs_store.repos.lock().unwrap().clone(),
        jobs_reach: jobs_store.type_reach.lock().unwrap().clone(),
        parcel_rows: parcel_store.repos.lock().unwrap().clone(),
        parcel_reach: parcel_store.type_reach.lock().unwrap().clone(),
        desk_rows: desk_store.repos.lock().unwrap().clone(),
        desk_reach: desk_store.type_reach.lock().unwrap().clone(),
        fleet_rows: fleet_store.repos.lock().unwrap().clone(),
        fleet_reach: fleet_store.type_reach.lock().unwrap().clone(),
        till_rows: till_store.repos.lock().unwrap().clone(),
        till_reach: till_store.type_reach.lock().unwrap().clone(),
    }
}

/// Write `snapshot`'s rows and reach records into `dir`, which already holds
/// its trees at `dir/trees`.
fn write_snapshot(snapshot: &MainSnapshot, dir: &Path) {
    assert_eq!(snapshot.trees, unlinked(&dir.join("trees")));
    let partial = dir.join(format!("{SNAPSHOT_FILE}.partial"));
    std::fs::write(&partial, snapshot.to_json().to_string()).unwrap();
    std::fs::rename(&partial, dir.join(SNAPSHOT_FILE)).unwrap();
}

/// The snapshot `write_snapshot` wrote into `dir`.
fn read_snapshot(dir: &Path) -> MainSnapshot {
    let file = std::fs::read_to_string(dir.join(SNAPSHOT_FILE)).unwrap();
    let json: serde_json::Value = serde_json::from_str(&file).unwrap();
    let rows = |key: &str| -> Vec<CloudRepoData> {
        serde_json::from_value(json[key].clone()).expect("cached rows read back")
    };
    let reach = |key: &str| -> ReachObjects {
        use base64::Engine as _;
        json[key]
            .as_array()
            .unwrap()
            .iter()
            .map(|entry| {
                let repo = entry[0].as_str().unwrap().to_string();
                let service = entry[1].as_str().map(str::to_string);
                let gz = base64::engine::general_purpose::STANDARD
                    .decode(entry[2].as_str().unwrap())
                    .unwrap();
                ((repo, service), gz)
            })
            .collect()
    };
    MainSnapshot {
        trees: unlinked(&dir.join("trees")),
        shared_rows: rows("shared_rows"),
        shared_reach: reach("shared_reach"),
        admin_rows: rows("admin_rows"),
        admin_reach: reach("admin_reach"),
        rpc_rows: rows("rpc_rows"),
        rpc_reach: reach("rpc_reach"),
        shelf_rows: rows("shelf_rows"),
        shelf_reach: reach("shelf_reach"),
        jobs_rows: rows("jobs_rows"),
        jobs_reach: reach("jobs_reach"),
        parcel_rows: rows("parcel_rows"),
        parcel_reach: reach("parcel_reach"),
        desk_rows: rows("desk_rows"),
        desk_reach: reach("desk_reach"),
        fleet_rows: rows("fleet_rows"),
        fleet_reach: reach("fleet_reach"),
        till_rows: rows("till_rows"),
        till_reach: reach("till_reach"),
    }
}

/// Every file under `dir`, sorted.
fn files_under(dir: &Path) -> Vec<PathBuf> {
    let mut files = Vec::new();
    let mut pending = vec![dir.to_path_buf()];
    while let Some(next) = pending.pop() {
        for entry in std::fs::read_dir(&next).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                pending.push(path);
            } else {
                files.push(path);
            }
        }
    }
    files.sort();
    files
}

/// What main's snapshot is made from: the seed fixtures' bytes, and the size
/// and modification time of this test binary and of the built sidecar it
/// types with. Any change to one names a new snapshot directory.
fn snapshot_key() -> String {
    use sha2::{Digest, Sha256};
    let mut hash = Sha256::new();
    let mut add = |bytes: &[u8]| {
        hash.update((bytes.len() as u64).to_le_bytes());
        hash.update(bytes);
    };
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let seeds = manifest.join("tests/fixtures/pr-seeds");
    for file in files_under(&seeds) {
        add(file
            .strip_prefix(&seeds)
            .unwrap()
            .to_string_lossy()
            .as_bytes());
        add(&std::fs::read(&file).unwrap());
    }
    let stamp = |path: &Path| {
        let meta = std::fs::metadata(path).unwrap();
        let modified = meta
            .modified()
            .unwrap()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        format!("{}:{}:{modified}", path.display(), meta.len())
    };
    add(stamp(&std::env::current_exe().unwrap()).as_bytes());
    let sidecar = manifest.join("src/sidecar/dist/engine/dist/src");
    if sidecar.is_dir() {
        for file in files_under(&sidecar) {
            add(stamp(&file).as_bytes());
        }
    }
    format!("{:x}", hash.finalize())[..16].to_string()
}

/// Main's snapshot, scanned once for every process that runs this binary's
/// tests: nextest runs each test in its own process, so an in-process cell
/// alone would re-scan main for every seed. The first process to take the
/// lock scans main into `$CARGO_TARGET_TMPDIR/pr-on-main-snapshot-<key>/`
/// (trees and rows together, so the rows name the trees' commits); every
/// later one reads it back.
async fn cached_snapshot() -> MainSnapshot {
    let root = PathBuf::from(env!("CARGO_TARGET_TMPDIR"));
    std::fs::create_dir_all(&root).unwrap();
    let lock = std::fs::File::create(root.join("pr-on-main-snapshot.lock")).unwrap();
    lock.lock().unwrap();
    let dir = root.join(format!("pr-on-main-snapshot-{}", snapshot_key()));
    if !dir.join(SNAPSHOT_FILE).exists() {
        // A directory with no snapshot file is what a killed build left.
        if dir.exists() {
            std::fs::remove_dir_all(&dir).unwrap();
        }
        let built = build_snapshot(&dir.join("trees")).await;
        write_snapshot(&built, &dir);
    }
    let snapshot = read_snapshot(&dir);
    lock.unlock().unwrap();
    snapshot
}

async fn main_snapshot() -> &'static MainSnapshot {
    MAIN.get_or_init(cached_snapshot).await
}

/// The cache keeps everything a seed reads from main: the snapshot read
/// back from its directory is the one that was scanned, its rows name the
/// commits of its trees, and a seed run on each posts the same result.
#[tokio::test]
async fn snapshot_from_cache_equals_fresh_scan() {
    let _serial = SERIAL.lock().await;
    let tmp = tempfile::tempdir().unwrap();
    let dir = unlinked(tmp.path());
    let fresh = build_snapshot(&dir.join("trees")).await;
    write_snapshot(&fresh, &dir);
    let cached = read_snapshot(&dir);
    assert_eq!(cached.trees, fresh.trees);
    assert_eq!(cached.to_json(), fresh.to_json());
    for row in cached
        .shared_rows
        .iter()
        .chain(&cached.admin_rows)
        .chain(&cached.rpc_rows)
        .chain(&cached.shelf_rows)
        .chain(&cached.jobs_rows)
        .chain(&cached.parcel_rows)
        .chain(&cached.desk_rows)
        .chain(&cached.fleet_rows)
        .chain(&cached.till_rows)
    {
        assert_eq!(
            head(&cached.trees.join(&row.repo_name)),
            row.commit_hash,
            "{} names a commit its cached tree does not hold",
            row.repo_name
        );
    }
    let change = |repo: &Path| apply_seed(repo, "http-field-rename");
    let from_cache = seed_payload_from(&cached, "orders-api", &main_unmoved, &change).await;
    let from_scan = seed_payload_from(&fresh, "orders-api", &main_unmoved, &change).await;
    assert_eq!(from_cache, from_scan);
}

/// One seed per protocol that runs the type-reach off/on pair in a PR run
/// (manifest protocol, seed name). Every other seed runs its own assertions
/// on the one (on) pass; the nightly workflow sets `CARRICK_PR_SEED_REACH_ALL=1`
/// and pairs every seed (.github/workflows/nightly-seed-reach.yml).
const REACH_SAMPLE: [(&str, &str); 6] = [
    ("http", "http-field-rename"),
    ("graphql", "graphql-field-rename"),
    ("pubsub", "pubsub-field-rename"),
    ("queue", "queue-payload-field-removed"),
    ("socket", "socket-field-rename"),
    ("trpc", "trpc-procedure-renamed"),
];

/// Whether seed `name` runs the type-reach pair on this run.
fn reach_pair_wanted(name: &str) -> bool {
    std::env::var("CARRICK_PR_SEED_REACH_ALL").is_ok_and(|v| v.trim() == "1")
        || REACH_SAMPLE.iter().any(|(_, seed)| *seed == name)
}

/// A PR run keeps one reach-pair seed for every protocol the manifest holds,
/// each a live seed with a running test: losing one would leave a protocol
/// whose type-reach decision no PR run compares.
#[test]
fn every_protocol_keeps_a_reach_pair_seed() {
    let seeds: Vec<serde_json::Value> = seed_manifest()["seeds"].as_array().unwrap().clone();
    let live: Vec<&serde_json::Value> = seeds
        .iter()
        .filter(|s| !seed_stages::is_retired(s))
        .collect();
    // `dependency` and `reuse` seeds score a section of the comment that is
    // not an operation, so there is no type-reach decision to compare.
    let protocols: std::collections::BTreeSet<&str> = live
        .iter()
        .map(|s| s["protocol"].as_str().unwrap())
        .filter(|p| !matches!(*p, "dependency" | "reuse"))
        .collect();
    let sampled: std::collections::BTreeSet<&str> = REACH_SAMPLE.iter().map(|(p, _)| *p).collect();
    assert_eq!(protocols, sampled, "a protocol has no reach-pair seed");
    let source = std::fs::read_to_string(
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/pr_on_main_test.rs"),
    )
    .unwrap();
    let names = REACH_SAMPLE
        .iter()
        .map(|(_, n)| n.to_string())
        .collect::<Vec<_>>();
    let covered = seed_stages::seeds_with_a_running_test(&source, &names);
    for (protocol, name) in REACH_SAMPLE {
        let seed = live
            .iter()
            .find(|s| s["name"] == name)
            .unwrap_or_else(|| panic!("reach-pair seed {name} is not a live seed"));
        assert_eq!(seed["protocol"], protocol, "{name}");
        assert!(reach_pair_wanted(name));
        assert!(
            covered.contains(&name.to_string()),
            "{name} has no running test"
        );
    }
}

/// The result of scanning `repo_name` of the fixture as a PR that applies
/// `change` on top of main. One pass, type-reach decision on.
async fn seed_payload(repo_name: &str, change: impl Fn(&Path)) -> serde_json::Value {
    seed_payload_with(repo_name, change, reach_pair_wanted("")).await
}

/// Main moves nothing after its index.
fn main_unmoved(_: &Path) {}

/// Whether the next seed PR scans run `--changed-only`, as the runner scans
/// every pull request. Set only by [`ChangedOnly`]; main's scans never take it.
static PR_CHANGED_ONLY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// The seed PR scans made while it is held run `--changed-only` (F1).
struct ChangedOnly;

impl ChangedOnly {
    fn on() -> Self {
        PR_CHANGED_ONLY.store(true, std::sync::atomic::Ordering::SeqCst);
        ChangedOnly
    }
}

impl Drop for ChangedOnly {
    fn drop(&mut self) {
        PR_CHANGED_ONLY.store(false, std::sync::atomic::Ordering::SeqCst);
    }
}

/// `--changed-only` for one scan, cleared after it whatever happens.
struct Requested;

impl Requested {
    fn on() -> Self {
        carrick::change_scope::set_requested(true);
        Requested
    }
}

impl Drop for Requested {
    fn drop(&mut self) {
        carrick::change_scope::set_requested(false);
    }
}

/// As `seed_payload`; with `pair`, the A/B of carrick#3103 too: the PR is
/// scanned with the type-reach decision off (every service re-typed whole)
/// and then on, and the two posted results must be the same. The on run is
/// last, so a dump (`CARRICK_TYPE_REACH_DUMP`) reads its decision. A run that
/// turned the decision off itself is scanned once.
async fn seed_payload_with(
    repo_name: &str,
    change: impl Fn(&Path),
    pair: bool,
) -> serde_json::Value {
    seed_payload_moved(repo_name, &main_unmoved, change, pair).await
}

/// As `seed_payload_with`, with main moved by `main_moves` after its index
/// and before the PR's base (F1).
async fn seed_payload_moved(
    repo_name: &str,
    main_moves: &dyn Fn(&Path),
    change: impl Fn(&Path),
    pair: bool,
) -> serde_json::Value {
    if !pair || std::env::var("CARRICK_TYPE_REACH").is_ok_and(|value| value.trim() == "off") {
        return seed_payload_once(repo_name, main_moves, &change).await;
    }
    let off = {
        let _off = EnvVar::set("CARRICK_TYPE_REACH", "off");
        seed_payload_once(repo_name, main_moves, &change).await
    };
    let on = seed_payload_once(repo_name, main_moves, &change).await;
    assert_eq!(
        on, off,
        "the PR result of {repo_name} moved with the type-reach decision on"
    );
    on
}

async fn seed_payload_once(
    repo_name: &str,
    main_moves: &dyn Fn(&Path),
    change: &dyn Fn(&Path),
) -> serde_json::Value {
    seed_payload_from(main_snapshot().await, repo_name, main_moves, change).await
}

/// The PR result of `repo_name` with `change` applied, against `main`. Main's
/// tree first takes `main_moves` and commits them after its index was
/// stored: that commit is the PR's base, so main's copy sits behind it.
async fn seed_payload_from(
    main: &MainSnapshot,
    repo_name: &str,
    main_moves: &dyn Fn(&Path),
    change: &dyn Fn(&Path),
) -> serde_json::Value {
    seed_env();
    let tmp = tempfile::tempdir().unwrap();
    let repo = unlinked(tmp.path()).join(repo_name);
    copy_dir(&main.trees.join(repo_name), &repo);
    copy_dir(
        &seed_cassettes(&main.trees.join(repo_name)),
        &seed_cassettes(&repo),
    );
    let before = porcelain(&repo);
    main_moves(&repo);
    if porcelain(&repo) != before {
        commit(&repo, "main: after its index");
    }
    let base = head(&repo);
    git(&repo, &["checkout", "-q", "-b", "pr"]);
    change(&repo);
    commit(&repo, "pr: seed");
    event_with_base(tmp.path(), &base);
    let (rows, reach) = match repo_name {
        "admin-api" => (&main.admin_rows, &main.admin_reach),
        "rpc-api" => (&main.rpc_rows, &main.rpc_reach),
        "rpc-shelf" => (&main.shelf_rows, &main.shelf_reach),
        "jobs-sender" | "jobs-worker" => (&main.jobs_rows, &main.jobs_reach),
        "parcel-desk" => (&main.parcel_rows, &main.parcel_reach),
        "desk-api" | "desk-web" => (&main.desk_rows, &main.desk_reach),
        "fleet-desk" => (&main.fleet_rows, &main.fleet_reach),
        "till-desk" => (&main.till_rows, &main.till_reach),
        _ => (&main.shared_rows, &main.shared_reach),
    };
    let store = Store {
        repos: Arc::new(Mutex::new(rows.clone())),
        pr_results: Arc::default(),
        type_reach: Arc::new(Mutex::new(reach.clone())),
    };
    let _cassettes = Cassettes::from(&seed_cassettes(&repo));
    let _changed_only = PR_CHANGED_ONLY
        .load(std::sync::atomic::Ordering::SeqCst)
        .then(Requested::on);
    pr_payload(&store, &repo).await
}

/// The finding of `kind` for `method path` that names `site` among its call
/// sites (any, when `site` is `None`).
fn seed_finding(
    payload: &serde_json::Value,
    kind: &str,
    method: &str,
    path: &str,
    site: Option<&str>,
) -> serde_json::Value {
    let findings = findings_of(payload);
    findings
        .iter()
        .find(|f| {
            f["kind"] == kind
                && f["method"] == method
                && f["path"] == path
                && site.is_none_or(|site| {
                    f["call_sites"]
                        .as_array()
                        .is_some_and(|sites| sites.iter().any(|s| s == site))
                })
        })
        .cloned()
        .unwrap_or_else(|| panic!("no {kind} {method} {path} at {site:?} in {findings:#?}"))
}

/// The finding of `kind` at call site `site`, whatever labels it carries.
fn seed_finding_at(payload: &serde_json::Value, kind: &str, site: &str) -> serde_json::Value {
    let findings = findings_of(payload);
    findings
        .iter()
        .find(|f| {
            f["kind"] == kind
                && f["call_sites"]
                    .as_array()
                    .is_some_and(|sites| sites.iter().any(|s| s == site))
        })
        .cloned()
        .unwrap_or_else(|| panic!("no {kind} at {site} in {findings:#?}"))
}

/// What a finding says about main and about how its pair was made. `None`
/// means the field is absent.
fn assert_marks(
    finding: &serde_json::Value,
    on_main: Option<bool>,
    edge_source: Option<&str>,
    verdict_state: Option<&str>,
) {
    assert_eq!(
        finding.get("on_main").and_then(|v| v.as_bool()),
        on_main,
        "on_main: {finding:#}"
    );
    assert_eq!(
        finding.get("edge_source").and_then(|v| v.as_str()),
        edge_source,
        "edge_source: {finding:#}"
    );
    assert_eq!(
        finding.get("verdict_state").and_then(|v| v.as_str()),
        verdict_state,
        "verdict_state: {finding:#}"
    );
}

/// The `kind` rows the payload holds for `name`, which is a path or a package.
fn rows_named(payload: &serde_json::Value, kind: &str, name: &str) -> usize {
    findings_of(payload)
        .iter()
        .filter(|f| f["kind"] == kind && (f["path"] == name || f["package_name"] == name))
        .count()
}

fn assert_delta(payload: &serde_json::Value, new: &[&str], removed: &[&str]) {
    assert_eq!(
        delta_rows(&payload["delta"], "new_endpoints"),
        new,
        "new: {payload:#}"
    );
    assert_eq!(
        delta_rows(&payload["delta"], "removed_endpoints"),
        removed,
        "removed: {payload:#}"
    );
}

/// `file:name:change` of every function the PR changed.
fn changed_functions(payload: &serde_json::Value) -> Vec<String> {
    payload["functions"]["changed"]
        .as_array()
        .map(|rows| {
            rows.iter()
                .map(|r| {
                    format!(
                        "{}:{}:{}",
                        r["file"].as_str().unwrap_or_default(),
                        r["name"].as_str().unwrap_or_default(),
                        r["change"].as_str().unwrap_or_default()
                    )
                })
                .collect()
        })
        .unwrap_or_default()
}

const ORDER_PATH: &str = "/api/v1/orders/:orderId";
/// The two call sites of the consumer's request helper (trap 3): the helper
/// call inside the client member, and the caller that reads the response.
const ORDER_SITES: [&str; 2] = ["src/checkout.ts:4", "src/orders-client.ts:14"];

fn assert_order_type_mismatch(payload: &serde_json::Value) {
    for site in ORDER_SITES {
        let finding = seed_finding(payload, "type_mismatch", "GET", ORDER_PATH, Some(site));
        assert_marks(&finding, Some(false), Some("fact"), Some("resolved"));
    }
    assert_delta(payload, &[], &[]);
}

// ---- HTTP --------------------------------------------------------------

#[tokio::test]
async fn seed_http_field_rename() {
    let _serial = SERIAL.lock().await;
    let payload = manifest_seed_payload("http-field-rename").await;
    assert_order_type_mismatch(&payload);
}

#[tokio::test]
async fn seed_http_field_removal() {
    let _serial = SERIAL.lock().await;
    let payload = manifest_seed_payload("http-field-removal").await;
    assert_order_type_mismatch(&payload);
}

/// A field's type changes under the same name: the consumer reads a number.
#[tokio::test]
async fn seed_http_field_type_change() {
    let _serial = SERIAL.lock().await;
    let payload = manifest_seed_payload("http-field-type-change").await;
    assert_order_type_mismatch(&payload);
}

#[tokio::test]
async fn seed_http_verb_change() {
    let _serial = SERIAL.lock().await;
    let payload = manifest_seed_payload("http-verb-change").await;
    let finding = seed_finding(&payload, "method_mismatch", "GET", ORDER_PATH, None);
    assert_eq!(finding["expected_method"], "POST", "{finding:#}");
    assert_eq!(
        finding["call_sites"],
        serde_json::json!(ORDER_SITES),
        "{finding:#}"
    );
    assert_marks(&finding, Some(false), Some("fact"), Some("not_checked"));
    assert_delta(
        &payload,
        &["POST /api/v1/orders/:orderId"],
        &["GET /api/v1/orders/:orderId"],
    );
    assert_removed_rows_are_facts(&payload);
}

async fn http_route_rename() -> serde_json::Value {
    manifest_seed_payload("http-route-rename").await
}

#[tokio::test]
async fn seed_http_route_rename() {
    let _serial = SERIAL.lock().await;
    let payload = http_route_rename().await;
    let finding = seed_finding(
        &payload,
        "missing_endpoint",
        "GET",
        "/api/v1/orders/:encoded",
        None,
    );
    assert_eq!(
        finding["call_sites"],
        serde_json::json!(ORDER_SITES),
        "{finding:#}"
    );
    assert_delta(
        &payload,
        &["GET /api/v1/purchases/:orderId"],
        &["GET /api/v1/orders/:orderId"],
    );
    assert_removed_rows_are_facts(&payload);
}

/// The row of `kind` for `method path` that records a pairing main had and
/// this PR lost (carrick#3092): the one carrying `removed`.
fn lost_pairing_row(
    payload: &serde_json::Value,
    kind: &str,
    method: &str,
    path: &str,
) -> serde_json::Value {
    let findings = findings_of(payload);
    let rows: Vec<&serde_json::Value> = findings
        .iter()
        .filter(|f| {
            f["kind"] == kind
                && f["method"] == method
                && f["path"] == path
                && f.get("removed").is_some()
        })
        .collect();
    assert_eq!(
        rows.len(),
        1,
        "one {kind} {method} {path} with removed: {findings:#?}"
    );
    rows[0].clone()
}

/// What a lost pairing's row says: the surviving service and its places, the
/// operation the PR removed as main had it, and that the PR introduced it,
/// read from fact rows on both sides as a routing fact.
fn assert_lost_pairing(
    row: &serde_json::Value,
    service: &str,
    places: (&str, &[&str]),
    removed: [&str; 3],
) {
    let [method, path, place] = removed;
    assert_eq!(row["severity"], "risk", "{row:#}");
    assert_eq!(row["service"], service, "{row:#}");
    assert_eq!(row[places.0], serde_json::json!(places.1), "{row:#}");
    assert_eq!(
        row["removed"],
        serde_json::json!({ "method": method, "path": path, "service": null, "place": place }),
        "{row:#}"
    );
    assert_marks(row, Some(false), Some("fact"), Some("not_checked"));
}

/// No call site of a lost pairing is also left on an unmarked row.
fn assert_no_unmarked_row_holds(payload: &serde_json::Value, kind: &str, path: &str) {
    for finding in findings_of(payload) {
        assert!(
            !(finding["kind"] == kind
                && finding["path"] == path
                && finding.get("removed").is_none()),
            "an unmarked row beside the marked one: {finding:#}"
        );
    }
}

const ORDER_ROUTE_PLACE: &str = "app/routes/api.v1.orders.$orderId.ts:9";

/// The route module is renamed: the consumer's two sites lost the route main
/// paired them with, and the PR's own diff removed it.
#[tokio::test]
async fn seed_http_route_rename_marking() {
    let _serial = SERIAL.lock().await;
    let payload = http_route_rename().await;
    let row = lost_pairing_row(
        &payload,
        "missing_endpoint",
        "GET",
        "/api/v1/orders/:encoded",
    );
    assert_lost_pairing(
        &row,
        "storefront",
        ("call_sites", &ORDER_SITES),
        ["GET", ORDER_PATH, ORDER_ROUTE_PLACE],
    );
    assert_no_unmarked_row_holds(&payload, "missing_endpoint", "/api/v1/orders/:encoded");
}

/// The parameter route moves onto a literal one: the storefront's calls still
/// pair at head, but only with `/summary`, which they leave open
/// (carrick#4277). Main paired them with the parameter route, so they lost it.
#[tokio::test]
async fn seed_http_param_route_moved_onto_literal() {
    let _serial = SERIAL.lock().await;
    let payload = manifest_seed_payload("http-param-route-moved-onto-literal").await;
    let finding = seed_finding(
        &payload,
        "missing_endpoint",
        "GET",
        "/api/v1/orders/:encoded",
        None,
    );
    assert_eq!(
        finding["call_sites"],
        serde_json::json!(ORDER_SITES),
        "{finding:#}"
    );
    assert_delta(
        &payload,
        &["GET /api/v1/orders/summary"],
        &["GET /api/v1/orders/:orderId"],
    );
    assert_removed_rows_are_facts(&payload);
}

#[tokio::test]
async fn seed_http_param_route_moved_onto_literal_marking() {
    let _serial = SERIAL.lock().await;
    let payload = manifest_seed_payload("http-param-route-moved-onto-literal").await;
    let row = lost_pairing_row(
        &payload,
        "missing_endpoint",
        "GET",
        "/api/v1/orders/:encoded",
    );
    assert_lost_pairing(
        &row,
        "storefront",
        ("call_sites", &ORDER_SITES),
        ["GET", ORDER_PATH, ORDER_ROUTE_PLACE],
    );
    assert_no_unmarked_row_holds(&payload, "missing_endpoint", "/api/v1/orders/:encoded");
}

/// Must not fail (carrick#4277, ruled condition): the parameter route is split
/// into two fixed-name routes and the callers stay right, because the call may
/// name either. No row says the PR broke a caller.
#[tokio::test]
async fn seed_http_param_route_split_into_literals() {
    let _serial = SERIAL.lock().await;
    let payload = manifest_seed_payload("http-param-route-split-into-literals").await;
    assert_no_lost_pairing(&payload);
    assert_delta(
        &payload,
        &["GET /api/v1/orders/a", "GET /api/v1/orders/b"],
        &["GET /api/v1/orders/:orderId"],
    );
}

/// The route module is deleted: the same break as a rename.
#[tokio::test]
async fn seed_http_route_removed_marking() {
    let _serial = SERIAL.lock().await;
    let payload = manifest_seed_payload("http-route-removed").await;
    let row = lost_pairing_row(
        &payload,
        "missing_endpoint",
        "GET",
        "/api/v1/orders/:encoded",
    );
    assert_lost_pairing(
        &row,
        "storefront",
        ("call_sites", &ORDER_SITES),
        ["GET", ORDER_PATH, ORDER_ROUTE_PLACE],
    );
    assert_no_unmarked_row_holds(&payload, "missing_endpoint", "/api/v1/orders/:encoded");
}

/// Main's side fails (an error, a panic, a hang) on a PR that only removes a
/// route: no row can say the PR broke a caller, so the payload says how many
/// placed removals it could not check (carrick#4292). A run that checked them
/// writes no such field.
#[tokio::test]
async fn a_failed_main_side_counts_the_removals_it_could_not_check() {
    let _serial = SERIAL.lock().await;
    let name = "http-route-removed";
    let repo = seed_entry(name)["repo"].as_str().unwrap().to_string();
    let _main = main_snapshot().await;

    let checked = seed_payload_with(&repo, |dir| apply_seed(dir, name), false).await;
    assert!(
        checked["checked"].get("removals_not_checked").is_none(),
        "a run that checked its removals states no count: {:#}",
        checked["checked"]
    );

    // SAFETY: the tests in this binary run one at a time (SERIAL).
    unsafe { std::env::set_var("CARRICK_MAIN_SIDE_TIMEOUT_SECS", "1") };
    for fault in [
        MainSideFault::Error,
        MainSideFault::Panic,
        MainSideFault::Hang,
    ] {
        inject_mock_main_side_fault(fault);
        let payload = seed_payload_with(&repo, |dir| apply_seed(dir, name), false).await;
        assert_eq!(
            payload["checked"]["removals_not_checked"],
            serde_json::json!(1),
            "{fault:?}: {:#}",
            payload["checked"]
        );
        assert!(
            findings_of(&payload)
                .iter()
                .all(|finding| finding.get("removed").is_none()),
            "{fault:?}: no row is marked when main's side failed"
        );
    }
    unsafe { std::env::remove_var("CARRICK_MAIN_SIDE_TIMEOUT_SECS") };
}

/// No row says the PR removed something another service still uses
/// (carrick#3092): what every seed whose correct check succeeds must give.
fn assert_no_lost_pairing(payload: &serde_json::Value) {
    for finding in findings_of(payload) {
        assert!(
            finding.get("removed").is_none(),
            "a lost pairing: {finding:#}"
        );
    }
}

/// No row says the PR removed something another service still uses, save a
/// removal an unread registration the PR wrote may still serve (carrick#3224):
/// that row is a candidate the run could not judge against main
/// (`on_main_unknown`), never the PR's own break.
fn assert_no_lost_pairing_but_unread(payload: &serde_json::Value) {
    for finding in findings_of(payload) {
        if finding.get("removed").is_some() {
            assert!(
                finding["edge_source"] == "candidate"
                    && finding.get("on_main").is_none()
                    && finding["on_main_unknown"] == "removal_unplaced",
                "a lost pairing: {finding:#}"
            );
        }
    }
}

/// The delta the manifest's correct check names for seed `name`, in any order.
fn assert_manifest_delta(payload: &serde_json::Value, name: &str) {
    for (side, kind) in [
        ("new_endpoints", "delta_new"),
        ("removed_endpoints", "delta_removed"),
    ] {
        let mut got = delta_rows(&payload["delta"], side);
        let mut want = manifest_delta(name, kind);
        got.sort();
        want.sort();
        assert_eq!(got, want, "{name} {side}: {payload:#}");
    }
}

/// No risk the PR introduces, and no call left without its producer, among
/// the operations `touched` names: what an ordinary change must give.
fn assert_quiet(payload: &serde_json::Value, touched: &[&str]) {
    for finding in findings_of(payload) {
        let introduced = finding["on_main"] == false
            && (finding["kind"] == "type_mismatch" || finding["kind"] == "method_mismatch");
        assert!(!introduced, "an introduced risk: {finding:#}");
        if finding["kind"] == "missing_endpoint" {
            let path = finding["path"].as_str().unwrap_or_default();
            assert!(
                !touched.iter().any(|op| path.contains(op)),
                "a call left without its producer: {finding:#}"
            );
        }
    }
}

/// The route module is deleted while the consumer still calls it.
#[tokio::test]
async fn seed_http_route_removed() {
    let _serial = SERIAL.lock().await;
    let payload = manifest_seed_payload("http-route-removed").await;
    let finding = seed_finding(
        &payload,
        "missing_endpoint",
        "GET",
        "/api/v1/orders/:encoded",
        None,
    );
    assert_eq!(
        finding["call_sites"],
        serde_json::json!(ORDER_SITES),
        "{finding:#}"
    );
    assert_manifest_delta(&payload, "http-route-removed");
    assert_removed_rows_are_facts(&payload);
}

/// A handler's body changes and its response type does not.
#[tokio::test]
async fn seed_http_handler_body() {
    let _serial = SERIAL.lock().await;
    let payload = manifest_seed_payload("http-handler-body").await;
    assert_manifest_delta(&payload, "http-handler-body");
    assert_quiet(&payload, &["/api/v1/orders"]);
}

// ---- Indirect callers (storefront) -------------------------------------
//
// Four ways a call reaches its route without a plain `fetch` at the call
// site: a client wrapper that returns an envelope, a generated client
// declaration, `fetchQuery` with generated options, and a query hook. Each
// has a quiet seed (the PR edits the caller's file, no contract changes) and
// a positive (the PR renames a field the caller reads through the shape).
// The model answers are in `storefront/__llm__/analyze-file/` and name the
// type the way a model does (the envelope, the generated body, the hook's
// result type). A positive that posts nothing, or posts at a lower class, is
// held to its stage by `known_miss`: it is the proof that quiet is not silence.

/// The quiet seeds' shared check: nothing the PR introduces.
fn assert_indirect_caller_quiet(payload: &serde_json::Value) {
    assert_quiet(payload, &["/api/v1/parcels", "/api/v1/refunds"]);
    assert_quiet(payload, &["/api/v1/returns", "/api/v1/carriers"]);
    assert!(
        findings_of(payload)
            .iter()
            .all(|f| f["kind"] != "type_mismatch"),
        "a type_mismatch on a quiet PR: {payload:#}"
    );
}

#[tokio::test]
async fn seed_wrapper_envelope_quiet() {
    let _serial = SERIAL.lock().await;
    let payload = manifest_seed_payload("wrapper-envelope-quiet").await;
    assert_indirect_caller_quiet(&payload);
}

#[tokio::test]
async fn seed_generated_client_decl_quiet() {
    let _serial = SERIAL.lock().await;
    let payload = manifest_seed_payload("generated-client-decl-quiet").await;
    assert_indirect_caller_quiet(&payload);
}

#[tokio::test]
async fn seed_fetchquery_options_quiet() {
    let _serial = SERIAL.lock().await;
    let payload = manifest_seed_payload("fetchquery-options-quiet").await;
    assert_indirect_caller_quiet(&payload);
}

#[tokio::test]
async fn seed_query_hook_quiet() {
    let _serial = SERIAL.lock().await;
    let payload = manifest_seed_payload("query-hook-quiet").await;
    assert_indirect_caller_quiet(&payload);
}

/// A hook is passed a generated document module the clean tree does not
/// hold (carrick#4642), so its call is placed at the operation its name
/// states. The root it queries is renamed: the missing producer is stated at
/// the call, not at the `.gql` file that holds the document.
#[tokio::test]
async fn seed_graphql_document_import_absent_root_rename() {
    let _serial = SERIAL.lock().await;
    let payload = manifest_seed_payload("graphql-document-import-absent-root-rename").await;
    seed_finding(
        &payload,
        "missing_endpoint",
        "QUERY",
        "orderSummary",
        Some("src/order-summary.ts:5"),
    );
    assert_delta(&payload, &["QUERY orderSummaries"], &["QUERY orderSummary"]);
}

/// The PR removes `Consignment.total` from the one printed schema file the
/// service names (and from the code that serves it); the client's `.gql`
/// operation still selects it, and its call passes `ConsignmentDocument` from
/// a generated module that is not in the tree, so the consumer is untyped
/// (carrick#4642). Only the selection reading can decide the pair, and the
/// PR's own diff of the printed file lifts its doubt. The row is placed at the
/// call, not at the `.gql` file. The PR's base copy declared the field, so the
/// break is the PR's although main's side cannot type the caller
/// (carrick#4670, see the `_marking` test).
#[tokio::test]
async fn seed_graphql_printed_schema_field_removed_untyped_call() {
    let _serial = SERIAL.lock().await;
    let payload = manifest_seed_payload("graphql-printed-schema-field-removed-untyped-call").await;
    let finding = seed_finding(
        &payload,
        "type_mismatch",
        "QUERY",
        "consignment",
        Some("web/src/pages/ConsignmentPage.tsx:5"),
    );
    assert_eq!(finding["verdict_state"], "resolved", "{finding:#}");
    assert_eq!(finding["edge_source"], "fact", "{finding:#}");
    assert!(
        finding["detail"]
            .as_str()
            .is_some_and(|d| d.contains("Consignment.total")),
        "{finding:#}"
    );
    assert_eq!(finding["on_main"], false, "{finding:#}");
    assert_eq!(finding["break"], "certain", "{finding:#}");
    assert_eq!(
        findings_of(&payload)
            .iter()
            .filter(|f| f["kind"] == "type_mismatch")
            .count(),
        1,
        "{payload:#}"
    );
    assert!(
        findings_of(&payload)
            .iter()
            .all(|f| f["call_sites"].as_array().is_none_or(|sites| sites
                .iter()
                .all(|s| s != "web/src/graphql/consignment.gql:1"))),
        "a row at the .gql file: {payload:#}"
    );
}

/// The correct marking: main had the field, so the PR introduced the break
/// (carrick#4670).
#[tokio::test]
async fn seed_graphql_printed_schema_field_removed_untyped_call_marking() {
    let _serial = SERIAL.lock().await;
    let payload = manifest_seed_payload("graphql-printed-schema-field-removed-untyped-call").await;
    let finding = seed_finding(
        &payload,
        "type_mismatch",
        "QUERY",
        "consignment",
        Some("web/src/pages/ConsignmentPage.tsx:5"),
    );
    assert_eq!(finding["on_main"], false, "{finding:#}");
    assert!(finding.get("on_main_unknown").is_none(), "{finding:#}");
    assert_eq!(finding["break"], "certain", "{finding:#}");
    assert!(finding.get("break_reason").is_none(), "{finding:#}");
}

/// No mismatch is raised at `site`: the positive posts nothing today.
fn assert_no_mismatch_at(payload: &serde_json::Value, site: &str) {
    let at_site = findings_of(payload).into_iter().any(|f| {
        f["kind"] == "type_mismatch"
            && f["call_sites"]
                .as_array()
                .is_some_and(|sites| sites.iter().any(|s| s == site))
    });
    assert!(!at_site, "a mismatch at {site}: {payload:#}");
}

/// The envelope's `data` is read; the route's `weight` becomes `mass`.
#[tokio::test]
async fn seed_wrapper_envelope_field_rename() {
    let _serial = SERIAL.lock().await;
    let payload = manifest_seed_payload("wrapper-envelope-field-rename").await;
    assert_no_mismatch_at(&payload, "src/parcel-view.ts:6");
}

/// The generated declaration's call is the one the model states, and the
/// route's `amount` becomes `sum`.
#[tokio::test]
async fn seed_generated_client_decl_field_rename() {
    let _serial = SERIAL.lock().await;
    let payload = manifest_seed_payload("generated-client-decl-field-rename").await;
    assert_no_mismatch_at(&payload, "src/refund-view.ts:4");
}

/// The route's `items` becomes `count`. The pair rests on a model-stated row,
/// so it is a candidate. It holds two places (carrick#5641): the generated
/// options' own `fetch`, whose declared type is now stale for every user of
/// the helper (the same row the query-hook seed expects inside its
/// `queryFn`), and the reader that gets that type through `fetchQuery`. The
/// seed's answer lists both, and no other.
#[tokio::test]
async fn seed_fetchquery_options_field_rename() {
    let _serial = SERIAL.lock().await;
    let payload = manifest_seed_payload("fetchquery-options-field-rename").await;
    for site in ["src/return-view.ts:5", "src/gen/returns.options.ts:9"] {
        let finding = seed_finding_at(&payload, "type_mismatch", site);
        assert_marks(&finding, Some(false), Some("candidate"), Some("resolved"));
    }
    assert_risk_rows_are_the_answer("fetchquery-options-field-rename", &payload);
}

/// Every introduced `type_mismatch` site of the payload, candidates too, is a
/// risk row of the seed's answer, and every answer risk row is one: the cloud
/// lists candidate rows the PR introduced, so a candidate the answer lacks is
/// a row no answer matches.
fn assert_risk_rows_are_the_answer(name: &str, payload: &serde_json::Value) {
    let mut found: Vec<String> = findings_of(payload)
        .iter()
        .filter(|f| f["kind"] == "type_mismatch" && f["on_main"] == false)
        .flat_map(|f| f["call_sites"].as_array().cloned().unwrap_or_default())
        .filter_map(|site| site.as_str().map(str::to_string))
        .collect();
    let mut answer: Vec<String> = seed_entry(name)["expect"]["rows"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|row| row["kind"] == "risk_introduced")
        .filter_map(|row| row["site"].as_str().map(str::to_string))
        .collect();
    found.sort();
    answer.sort();
    assert_eq!(found, answer, "{name}: risk sites against the answer");
}

/// The route's `rating` becomes `score`; the hook's fetch is the call row.
#[tokio::test]
async fn seed_query_hook_field_rename() {
    let _serial = SERIAL.lock().await;
    let payload = manifest_seed_payload("query-hook-field-rename").await;
    let finding = seed_finding_at(&payload, "type_mismatch", "src/carrier-hook.ts:9");
    assert_marks(&finding, Some(false), Some("candidate"), Some("resolved"));
}

/// A PR that touches no code.
#[tokio::test]
async fn seed_non_code_edit() {
    let _serial = SERIAL.lock().await;
    let payload = manifest_seed_payload("non-code-edit").await;
    assert_manifest_delta(&payload, "non-code-edit");
    assert!(findings_of(&payload).is_empty(), "{payload:#}");
}

// ---- Pair answers on main (till-desk, carrick#5630) -------------------
//
// Main's index of `till-desk` holds three pair answers (`base_pair_answers`):
// a compatible on the compiler's one mismatch (`tills`, held back), a
// compatible on a part the compiler could not compare (`shifts`, decided
// compatible) and an incompatible on another (`drawers`, decided
// incompatible, the unsure grade). Each head edits one call's function, so
// that answer goes stale on the head.

/// The `type_mismatch` findings of a PR result: path, `on_main`, `edge_source`.
fn till_mismatches(
    payload: &serde_json::Value,
) -> Vec<(String, serde_json::Value, serde_json::Value)> {
    findings_of(payload)
        .iter()
        .filter(|f| f["kind"] == "type_mismatch")
        .map(|f| {
            (
                f["path"].as_str().unwrap_or_default().to_string(),
                f["on_main"].clone(),
                f["edge_source"].clone(),
            )
        })
        .collect()
}

/// The model's unsure mismatch main already holds: on main, never a fact.
fn drawers_on_main() -> (String, serde_json::Value, serde_json::Value) {
    (
        "/api/v1/drawers/:drawerId".to_string(),
        serde_json::json!(true),
        serde_json::json!("candidate"),
    )
}

/// Main's index holds each answer fresh, `held_back` only on the one that
/// held the compiler's mismatch back, and the published verdict of each.
#[tokio::test]
async fn the_till_base_holds_its_pair_answers() {
    let _serial = SERIAL.lock().await;
    let main = main_snapshot().await;
    let rows = serde_json::to_value(&main.till_rows).unwrap();
    let web = rows
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["service_name"] == "web")
        .expect("a web row");
    let mut kept: Vec<(String, bool, bool, String)> = web["pair_judgements"]
        .as_array()
        .expect("kept answers")
        .iter()
        .map(|r| {
            (
                r["call"]["file"].as_str().unwrap().to_string(),
                r["fresh"] == true,
                r["held_back"] == true,
                r["answer"].as_str().unwrap().to_string(),
            )
        })
        .collect();
    kept.sort();
    assert_eq!(
        kept,
        vec![
            (
                "web/src/drawers-client.ts".into(),
                true,
                false,
                "incompatible".into()
            ),
            (
                "web/src/shifts-client.ts".into(),
                true,
                false,
                "compatible".into()
            ),
            (
                "web/src/tills-client.ts".into(),
                true,
                true,
                "compatible".into()
            ),
        ]
    );
    let mut published: Vec<(String, String, String)> = web["compat_verdicts"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| {
            (
                v["producer_key"].as_str().unwrap().to_string(),
                v["response"]["verdict"].as_str().unwrap().to_string(),
                v["response"]["model"]["effect"]
                    .as_str()
                    .unwrap_or("none")
                    .to_string(),
            )
        })
        .collect();
    published.sort();
    assert_eq!(
        published,
        vec![
            (
                "http|GET|/api/v1/drawers/:drawerId".into(),
                "incompatible".into(),
                "decided".into()
            ),
            (
                "http|GET|/api/v1/shifts/:shiftId".into(),
                "compatible".into(),
                "decided".into()
            ),
            (
                "http|GET|/api/v1/tills/:tillId".into(),
                "unverifiable".into(),
                "held_back".into()
            ),
        ]
    );
}

/// Head 1: a line added in the function of the held-back call. The stale
/// answer keeps the mismatch held back (`model_read_stale`), so the compiler's
/// mismatch is no finding, and nothing new is stated against main.
#[tokio::test]
async fn seed_pair_answer_held_back_call_edited() {
    let _serial = SERIAL.lock().await;
    let payload = manifest_seed_payload("pair-answer-held-back-call-edited").await;
    assert_eq!(
        till_mismatches(&payload),
        vec![drawers_on_main()],
        "{payload:#}"
    );
}

/// The type verdict the PR result states for each operation (`verified`).
fn till_verified(payload: &serde_json::Value) -> Vec<(String, String)> {
    let mut rows: Vec<(String, String)> = payload["verified"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| {
            (
                v["path"].as_str().unwrap().to_string(),
                v["type_verdict"].as_str().unwrap_or("none").to_string(),
            )
        })
        .collect();
    rows.sort();
    rows
}

/// Head 2: a line added in the function of the call the model decided
/// compatible. The stale answer decides nothing: the part is open again, and
/// no break is stated. (`verified` reads an unresolved compatible as
/// `unverifiable` too, so the row alone cannot tell open from decided; the
/// head's `pair judge:` log line, "1 stale unused", does.)
#[tokio::test]
async fn seed_pair_answer_compatible_call_edited() {
    let _serial = SERIAL.lock().await;
    let payload = manifest_seed_payload("pair-answer-compatible-call-edited").await;
    assert_eq!(
        till_mismatches(&payload),
        vec![drawers_on_main()],
        "{payload:#}"
    );
    assert_eq!(
        payload["checked"]["pairs"]["unverifiable"], 2,
        "{payload:#}"
    );
}

/// Head 3: a line added in the function of the call the model decided
/// incompatible. The part is open again on the head. What the run states about
/// the mismatch main held is pinned as first observed on the replay box
/// (carrick#5630, for the orchestrator's read): no finding names it (the head
/// has no mismatch, so main's side is never read), and main's unsure verdict
/// counts as one comparison main made that this run did not
/// (`pairs_left_uncompared`).
#[tokio::test]
async fn seed_pair_answer_incompatible_call_edited() {
    let _serial = SERIAL.lock().await;
    let payload = manifest_seed_payload("pair-answer-incompatible-call-edited").await;
    assert_eq!(till_mismatches(&payload), Vec::new(), "{payload:#}");
    assert_eq!(
        till_verified(&payload),
        vec![
            ("/api/v1/drawers/:drawerId".into(), "unverifiable".into()),
            ("/api/v1/shifts/:shiftId".into(), "unverifiable".into()),
            ("/api/v1/tills/:tillId".into(), "unverifiable".into()),
        ],
        "{payload:#}"
    );
    assert_eq!(
        payload["checked"]["pairs_left_uncompared"], 1,
        "{payload:#}"
    );
}

/// Head 4: a PR that touches no code. No row differs from main.
#[tokio::test]
async fn seed_pair_answer_untouched() {
    let _serial = SERIAL.lock().await;
    let payload = manifest_seed_payload("pair-answer-untouched").await;
    assert_eq!(
        till_mismatches(&payload),
        vec![drawers_on_main()],
        "{payload:#}"
    );
    assert_eq!(
        payload["checked"]["pairs"]["incompatible"], 1,
        "{payload:#}"
    );
}

// ---- Prefixes and procedure routers (rpc-api) -------------------------

/// The prefix a sub-app is mounted under moves: every route under it moves.
#[tokio::test]
async fn seed_http_prefix_moved() {
    let _serial = SERIAL.lock().await;
    let payload = manifest_seed_payload("http-prefix-moved").await;
    assert_manifest_delta(&payload, "http-prefix-moved");
    assert_removed_rows_are_facts(&payload);
}

/// An edit inside a mounted sub-app's handler keeps every route, prefixed.
#[tokio::test]
async fn seed_http_edit_under_prefix() {
    let _serial = SERIAL.lock().await;
    let payload = manifest_seed_payload("http-edit-under-prefix").await;
    assert_manifest_delta(&payload, "http-edit-under-prefix");
}

/// A route's path moves into an option whose default is the same path. The
/// route is still served there, and the scan reads it at the default
/// (carrick#3191): the delta is empty.
#[tokio::test]
async fn seed_http_path_into_option_default() {
    let _serial = SERIAL.lock().await;
    let payload = manifest_seed_payload("http-path-into-option-default").await;
    assert_manifest_delta(&payload, "http-path-into-option-default");
}

/// A removed HTTP route, procedure, socket or pub/sub row the PR rewrote into
/// a registration whose name the scan cannot read is a candidate in the delta,
/// and so is the break row its lost pairing marks (carrick#3224, carrick#3225):
/// the registration may still be there, so neither is stated as fact, and the
/// break row is not marked as the PR's (`on_main_unknown`, never
/// `on_main: false`).
fn assert_unread_registration_removal_is_candidate(
    payload: &serde_json::Value,
    break_row: (&str, &str, &str),
) {
    let removed = payload["delta"]["removed_endpoints"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    assert!(!removed.is_empty(), "no removed row: {payload:#}");
    for row in removed {
        assert_eq!(row["edge_source"], "candidate", "{row:#}");
    }
    let (kind, method, path) = break_row;
    let row = lost_pairing_row(payload, kind, method, path);
    assert_eq!(row["edge_source"], "candidate", "{row:#}");
    assert!(row.get("on_main").is_none(), "{row:#}");
    assert_eq!(row["on_main_unknown"], "removal_unplaced", "{row:#}");
}

/// A socket listener's event moves into an option whose default is the same
/// event, read through a value the scan does not hold.
#[tokio::test]
async fn seed_socket_listener_name_in_option_default() {
    let _serial = SERIAL.lock().await;
    let payload = manifest_seed_payload("socket-listener-name-in-option-default").await;
    assert_unread_registration_removal_is_candidate(
        &payload,
        ("missing_endpoint", "CLIENT->SERVER", "order:update"),
    );
}

/// A pub/sub subscriber's topic moves into an option whose default is the
/// same topic.
#[tokio::test]
async fn seed_pubsub_subscriber_topic_in_option_default() {
    let _serial = SERIAL.lock().await;
    let payload = manifest_seed_payload("pubsub-subscriber-topic-in-option-default").await;
    assert_unread_registration_removal_is_candidate(
        &payload,
        ("missing_endpoint", "PUBSUB", "payments.settled"),
    );
}

/// An HTTP route's path moves into a value of a parameter the scan does not
/// hold, while a client still calls it.
#[tokio::test]
async fn seed_http_route_path_into_runtime_head() {
    let _serial = SERIAL.lock().await;
    let payload = manifest_seed_payload("http-route-path-into-runtime-head").await;
    assert_unread_registration_removal_is_candidate(
        &payload,
        ("missing_endpoint", "GET", "/api/v1/desk/tickets"),
    );
}

/// Every removed row of the payload's delta is a fact: a removal whose
/// registration the PR deleted or rewrote to another key stays one
/// (carrick#3222).
fn assert_removed_rows_are_facts(payload: &serde_json::Value) {
    let removed = payload["delta"]["removed_endpoints"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    assert!(!removed.is_empty(), "no removed row: {payload:#}");
    for row in removed {
        assert_eq!(row["edge_source"], "fact", "{row:#}");
    }
}

#[tokio::test]
async fn seed_trpc_procedure_added() {
    let _serial = SERIAL.lock().await;
    let payload = manifest_seed_payload("trpc-procedure-added").await;
    assert_manifest_delta(&payload, "trpc-procedure-added");
}

#[tokio::test]
async fn seed_trpc_procedure_removed() {
    let _serial = SERIAL.lock().await;
    let payload = manifest_seed_payload("trpc-procedure-removed").await;
    assert_manifest_delta(&payload, "trpc-procedure-removed");
    assert_removed_rows_are_facts(&payload);
}

#[tokio::test]
async fn seed_trpc_procedure_renamed() {
    let _serial = SERIAL.lock().await;
    let payload = manifest_seed_payload("trpc-procedure-renamed").await;
    assert_manifest_delta(&payload, "trpc-procedure-renamed");
    assert_removed_rows_are_facts(&payload);
}

#[tokio::test]
async fn seed_trpc_resolver_body() {
    let _serial = SERIAL.lock().await;
    let payload = manifest_seed_payload("trpc-resolver-body").await;
    assert_manifest_delta(&payload, "trpc-resolver-body");
    assert_quiet(&payload, &["orders."]);
}

/// The adapter's endpoint moves: every procedure moves with it.
#[tokio::test]
async fn seed_trpc_adapter_prefix_moved() {
    let _serial = SERIAL.lock().await;
    let payload = manifest_seed_payload("trpc-adapter-prefix-moved").await;
    assert_manifest_delta(&payload, "trpc-adapter-prefix-moved");
    assert_removed_rows_are_facts(&payload);
}

/// The procedure's output loses a field the client reads.
#[tokio::test]
async fn seed_trpc_output_field_removed() {
    let _serial = SERIAL.lock().await;
    let payload = manifest_seed_payload("trpc-output-field-removed").await;
    seed_finding_at(&payload, "type_mismatch", "src/web/orders-view.ts:7");
}

// ---- A procedure router with a client of its own (rpc-shelf, carrick#3778) --
//
// Two services in one repo: `api` serves the `shelf` router, `web` calls it
// through a typed client. One call (`shelf.gone`) is to a procedure nothing
// serves; main has a call row for it and no server row, and no seed's
// correct check carries one.

/// What the base tree reads: the three `shelf` procedures as `api` rows, and
/// each of `web`'s calls as a row that names its procedure. The call of the
/// unserved `shelf.gone` is a row too, though the client's type lacks the
/// key (carrick#3778 S0), naming the router its first key is declared in.
/// Without this the seeds below would test nothing.
#[tokio::test]
async fn rpc_shelf_main_reads_the_clients_calls_as_procedure_rows() {
    let _serial = SERIAL.lock().await;
    let main = main_snapshot().await;
    let procedures = |service: &str, side: &str| -> Vec<String> {
        let row = main
            .shelf_rows
            .iter()
            .find(|row| row.service_name.as_deref() == Some(service))
            .unwrap_or_else(|| panic!("no stored row for {service}"));
        let rows = if side == "calls" {
            serde_json::to_value(&row.calls).unwrap()
        } else {
            serde_json::to_value(&row.endpoints).unwrap()
        };
        let mut names: Vec<String> = rows
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|r| r["procedure"]["path"].as_str().map(str::to_string))
            .collect();
        names.sort();
        names
    };
    assert_eq!(
        procedures("api", "endpoints"),
        ["shelf.add", "shelf.get", "shelf.list"]
    );
    assert_eq!(
        procedures("web", "calls"),
        ["shelf.get", "shelf.gone", "shelf.list"]
    );
    let web = main
        .shelf_rows
        .iter()
        .find(|row| row.service_name.as_deref() == Some("web"))
        .unwrap();
    let gone = serde_json::to_value(&web.calls)
        .unwrap()
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["procedure"]["path"] == "shelf.gone")
        .cloned()
        .unwrap();
    assert_eq!(
        (
            &gone["file_path"],
            &gone["procedure"]["router"]["file"],
            &gone["procedure"]["router"]["binding"],
        ),
        (
            &serde_json::json!("web/src/shelf.ts:10"),
            &serde_json::json!("api/src/router.ts"),
            &serde_json::json!("appRouter"),
        ),
        "{gone:#}"
    );
}

/// The stored `web` row of the `rpc-shelf` tree with seed `name` applied.
async fn shelf_seed_web_row(name: &str) -> serde_json::Value {
    seed_env();
    let tmp = tempfile::tempdir().unwrap();
    let repo = seed_repo(tmp.path(), "rpc-shelf");
    apply_seed(&repo, name);
    commit(&repo, name);
    let store = Store::default();
    scan_seed_repo(&store, &repo).await;
    let rows = store.repos.lock().unwrap().clone();
    let web = rows
        .iter()
        .find(|row| row.service_name.as_deref() == Some("web"))
        .unwrap_or_else(|| panic!("{name}: no stored row for web"));
    serde_json::to_value(web).unwrap()
}

/// The procedure calls of a stored row, as `<file:line> <path> <router file>#<binding>`.
fn procedure_calls(row: &serde_json::Value) -> Vec<String> {
    let mut calls: Vec<String> = row["calls"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter(|call| call["procedure"].is_object())
        .map(|call| {
            format!(
                "{} {} {}#{}",
                call["file_path"].as_str().unwrap_or_default(),
                call["procedure"]["path"].as_str().unwrap_or_default(),
                call["procedure"]["router"]["file"]
                    .as_str()
                    .unwrap_or_default(),
                call["procedure"]["router"]["binding"]
                    .as_str()
                    .unwrap_or_default(),
            )
        })
        .collect();
    calls.sort();
    calls
}

/// A call of a procedure the PR removed from the router, or renamed there
/// only, stays a call row naming it (carrick#3778 S0): the client's type
/// no longer has the key, so the compiler types the call an error, and the
/// reader keeps the key the code writes. Its break row is S1b's.
#[tokio::test]
async fn a_call_of_a_procedure_the_pr_removed_stays_a_call_row() {
    let _serial = SERIAL.lock().await;
    for seed in [
        "trpc-called-procedure-removed",
        "trpc-called-procedure-renamed",
    ] {
        let web = shelf_seed_web_row(seed).await;
        let calls = procedure_calls(&web);
        assert!(
            calls.contains(&"web/src/shelf.ts:8 shelf.get api/src/router.ts#appRouter".to_string()),
            "{seed}: {calls:#?}"
        );
    }
}

/// A router the PR rewrote with keys the client's type reads as an index
/// signature leaves each call unread with its reason, never a row: the keys
/// are not absent, only unread (carrick#3778 S0).
#[tokio::test]
async fn a_router_the_pr_rewrote_unread_leaves_its_calls_unread() {
    let _serial = SERIAL.lock().await;
    let web = shelf_seed_web_row("trpc-router-rewritten-unread").await;
    assert_eq!(procedure_calls(&web), Vec::<String>::new());
    let mut reasons: Vec<String> = web["possible_calls"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|call| {
            format!(
                "{}:{} {}",
                call["file_path"].as_str().unwrap_or_default(),
                call["line_number"],
                call["unread"]["reason"].as_str().unwrap_or_default(),
            )
        })
        .collect();
    reasons.sort();
    assert_eq!(
        reasons,
        [
            "web/src/shelf.ts:10 procedure_path_unread",
            "web/src/shelf.ts:7 procedure_path_unread",
            "web/src/shelf.ts:8 procedure_path_unread",
        ]
    );
}

/// The break row a PR posts for a removed procedure a client still calls: a
/// lost pairing, carrying `removed` (carrick#3092), marked as the PR's.
fn assert_called_procedure_break(payload: &serde_json::Value, removed: (&str, &str)) {
    let (method, path) = removed;
    let findings = findings_of(payload);
    let row = findings
        .iter()
        .find(|f| f["removed"]["method"] == method && f["removed"]["path"] == path)
        .unwrap_or_else(|| panic!("no break row for {method} {path}: {findings:#?}"));
    assert_eq!(row["service"], "web", "{row:#}");
    assert_marks(row, Some(false), Some("fact"), Some("not_checked"));
    // The row names the removed route's full path and the call site that
    // reads it (`shelf.get`, line 8), and no other call.
    assert_eq!(row["path"], path, "{row:#}");
    let sites = row["call_sites"].to_string();
    assert!(sites.contains("web/src/shelf.ts:8"), "{row:#}");
    // `shelf.list`, `shelf.get` and `shelf.gone` share one call key. The
    // call of `shelf.gone` (line 10) was never served on main, so no
    // finding may name it.
    for finding in &findings {
        assert!(
            !finding["call_sites"]
                .to_string()
                .contains("web/src/shelf.ts:10"),
            "shelf.gone got a finding: {finding:#}"
        );
    }
}

/// A procedure a client calls is deleted from the router.
#[tokio::test]
async fn seed_trpc_called_procedure_removed() {
    let _serial = SERIAL.lock().await;
    let payload = manifest_seed_payload("trpc-called-procedure-removed").await;
    assert_manifest_delta(&payload, "trpc-called-procedure-removed");
    assert_removed_rows_are_facts(&payload);
}

#[tokio::test]
async fn seed_trpc_called_procedure_removed_marking() {
    let _serial = SERIAL.lock().await;
    let payload = manifest_seed_payload("trpc-called-procedure-removed").await;
    assert_called_procedure_break(&payload, ("GET", "/api/rpc/shelf.get"));
}

/// A procedure a client calls is renamed in the router only.
#[tokio::test]
async fn seed_trpc_called_procedure_renamed() {
    let _serial = SERIAL.lock().await;
    let payload = manifest_seed_payload("trpc-called-procedure-renamed").await;
    assert_manifest_delta(&payload, "trpc-called-procedure-renamed");
    assert_removed_rows_are_facts(&payload);
}

#[tokio::test]
async fn seed_trpc_called_procedure_renamed_marking() {
    let _serial = SERIAL.lock().await;
    let payload = manifest_seed_payload("trpc-called-procedure-renamed").await;
    assert_called_procedure_break(&payload, ("GET", "/api/rpc/shelf.get"));
}

/// A procedure is added beside the called ones.
#[tokio::test]
async fn seed_trpc_procedure_added_beside_calls() {
    let _serial = SERIAL.lock().await;
    let payload = manifest_seed_payload("trpc-procedure-added-beside-calls").await;
    assert_manifest_delta(&payload, "trpc-procedure-added-beside-calls");
    assert_quiet(&payload, &["shelf."]);
}

/// The adapter and the client's `url` move together: every procedure moves.
#[tokio::test]
async fn seed_trpc_adapter_mount_moved_with_client() {
    let _serial = SERIAL.lock().await;
    let payload = manifest_seed_payload("trpc-adapter-mount-moved-with-client").await;
    assert_manifest_delta(&payload, "trpc-adapter-mount-moved-with-client");
    assert_removed_rows_are_facts(&payload);
    assert_quiet(&payload, &["shelf."]);
}

/// The adapter moves and the client's `url` stays: a runtime break. The
/// procedure key pairs the client with the moved row (carrick#3778).
#[tokio::test]
async fn seed_trpc_adapter_mount_moved_client_stale() {
    let _serial = SERIAL.lock().await;
    let payload = manifest_seed_payload("trpc-adapter-mount-moved-client-stale").await;
    assert_manifest_delta(&payload, "trpc-adapter-mount-moved-client-stale");
}

#[tokio::test]
#[ignore = "carrick#3778: the client's stated base is not compared with the mount, so no break row is marked"]
async fn seed_trpc_adapter_mount_moved_client_stale_marking() {
    let _serial = SERIAL.lock().await;
    let payload = manifest_seed_payload("trpc-adapter-mount-moved-client-stale").await;
    assert_called_procedure_break(&payload, ("GET", "/api/rpc/shelf.list"));
    assert_called_procedure_break(&payload, ("GET", "/api/rpc/shelf.get"));
}

/// The router binding and its type alias are renamed, and the client's
/// import with them: no contract moved.
#[tokio::test]
async fn seed_trpc_router_binding_renamed() {
    let _serial = SERIAL.lock().await;
    let payload = manifest_seed_payload("trpc-router-binding-renamed").await;
    assert_manifest_delta(&payload, "trpc-router-binding-renamed");
    assert_quiet(&payload, &["shelf."]);
}

/// The router's keys are written so the reader cannot read them: no contract
/// change, and the scan saves the three sites as unread, so main's rows are
/// candidates and none is posted as a fact.
#[tokio::test]
async fn seed_trpc_router_rewritten_unread() {
    let _serial = SERIAL.lock().await;
    let payload = manifest_seed_payload("trpc-router-rewritten-unread").await;
    assert!(
        !findings_of(&payload)
            .iter()
            .any(|f| f["removed"].is_object())
    );
    for side in ["new_endpoints", "removed_endpoints"] {
        for row in payload["delta"][side]
            .as_array()
            .cloned()
            .unwrap_or_default()
        {
            assert_ne!(row["edge_source"], "fact", "{side}: {payload:#}");
        }
    }
}

// ---- GraphQL -----------------------------------------------------------

const ORDER_QUERY_SITE: &str = "src/order-query.ts:9";

/// What holds today: the break is found at the consumer, as a PR's, resolved.
fn assert_graphql_found(payload: &serde_json::Value) {
    let finding = seed_finding_at(payload, "type_mismatch", ORDER_QUERY_SITE);
    assert_eq!(finding["on_main"], false, "{finding:#}");
    assert_eq!(finding["verdict_state"], "resolved", "{finding:#}");
    assert_delta(payload, &[], &[]);
}

fn assert_graphql_marked(payload: &serde_json::Value) {
    let finding = seed_finding(
        payload,
        "type_mismatch",
        "QUERY",
        "order",
        Some(ORDER_QUERY_SITE),
    );
    assert_marks(&finding, Some(false), Some("fact"), Some("resolved"));
}

#[tokio::test]
async fn seed_graphql_field_rename() {
    let _serial = SERIAL.lock().await;
    assert_graphql_found(&manifest_seed_payload("graphql-field-rename").await);
}

#[tokio::test]
async fn seed_graphql_field_rename_marking() {
    let _serial = SERIAL.lock().await;
    assert_graphql_marked(&manifest_seed_payload("graphql-field-rename").await);
}

#[tokio::test]
async fn seed_graphql_field_removal() {
    let _serial = SERIAL.lock().await;
    assert_graphql_found(&manifest_seed_payload("graphql-field-removal").await);
}

#[tokio::test]
async fn seed_graphql_field_removal_marking() {
    let _serial = SERIAL.lock().await;
    assert_graphql_marked(&manifest_seed_payload("graphql-field-removal").await);
}

#[tokio::test]
async fn seed_graphql_root_rename() {
    let _serial = SERIAL.lock().await;
    let payload = manifest_seed_payload("graphql-root-rename").await;
    seed_finding(
        &payload,
        "missing_endpoint",
        "QUERY",
        "order",
        Some(ORDER_QUERY_SITE),
    );
    seed_finding(&payload, "orphaned_endpoint", "QUERY", "orderById", None);
    assert_delta(&payload, &["QUERY orderById"], &["QUERY order"]);
    assert_removed_rows_are_facts(&payload);
}

#[tokio::test]
async fn seed_graphql_root_rename_marking() {
    let _serial = SERIAL.lock().await;
    let payload = manifest_seed_payload("graphql-root-rename").await;
    let row = lost_pairing_row(&payload, "missing_endpoint", "QUERY", "order");
    assert_lost_pairing(
        &row,
        "storefront",
        ("call_sites", &[ORDER_QUERY_SITE]),
        ["QUERY", "order", "src/resolvers.ts:11"],
    );
    assert_no_unmarked_row_holds(&payload, "missing_endpoint", "order");
}

// ---- Socket events -----------------------------------------------------

async fn socket_field_rename() -> serde_json::Value {
    manifest_seed_payload("socket-field-rename").await
}

#[tokio::test]
async fn seed_socket_field_rename() {
    let _serial = SERIAL.lock().await;
    let payload = socket_field_rename().await;
    let finding = seed_finding_at(&payload, "type_mismatch", "src/live.ts:12");
    assert_eq!(finding["on_main"], false, "{finding:#}");
    assert_eq!(finding["verdict_state"], "resolved", "{finding:#}");
    assert_delta(&payload, &[], &[]);
}

#[tokio::test]
async fn seed_socket_field_rename_marking() {
    let _serial = SERIAL.lock().await;
    let payload = socket_field_rename().await;
    let finding = seed_finding(
        &payload,
        "type_mismatch",
        "CLIENT->SERVER",
        "order:update",
        Some("src/live.ts:12"),
    );
    assert_marks(&finding, Some(false), Some("fact"), Some("resolved"));
}

/// The emit's payload is an inline object literal the emitter's own file
/// states; dropping `carrier` from it breaks the listener in `storefront`.
#[tokio::test]
async fn seed_socket_field_removal() {
    let _serial = SERIAL.lock().await;
    let payload = manifest_seed_payload("socket-field-removal").await;
    let finding = seed_finding(
        &payload,
        "type_mismatch",
        "SERVER->CLIENT",
        "order:shipped",
        Some("src/realtime.ts:12"),
    );
    assert_marks(&finding, Some(false), Some("fact"), Some("resolved"));
}

#[tokio::test]
async fn seed_socket_listener_rename() {
    let _serial = SERIAL.lock().await;
    let payload = manifest_seed_payload("socket-listener-rename").await;
    seed_finding(
        &payload,
        "missing_endpoint",
        "CLIENT->SERVER",
        "order:update",
        Some("src/live.ts:12"),
    );
    assert_delta(
        &payload,
        &["CLIENT->SERVER order:changed"],
        &["CLIENT->SERVER order:update"],
    );
    assert_removed_rows_are_facts(&payload);
}

#[tokio::test]
async fn seed_socket_listener_rename_marking() {
    let _serial = SERIAL.lock().await;
    let payload = manifest_seed_payload("socket-listener-rename").await;
    let row = lost_pairing_row(
        &payload,
        "missing_endpoint",
        "CLIENT->SERVER",
        "order:update",
    );
    assert_lost_pairing(
        &row,
        "storefront",
        ("call_sites", &["src/live.ts:12"]),
        ["CLIENT->SERVER", "order:update", "src/realtime.ts:11"],
    );
    assert_no_unmarked_row_holds(&payload, "missing_endpoint", "order:update");
}

/// The emit is a call, so the delta, which reads endpoints, shows nothing.
#[tokio::test]
async fn seed_socket_emit_rename() {
    let _serial = SERIAL.lock().await;
    let payload = manifest_seed_payload("socket-emit-rename").await;
    seed_finding(
        &payload,
        "missing_endpoint",
        "SERVER->CLIENT",
        "order:dispatched",
        Some("src/realtime.ts:12"),
    );
    seed_finding(
        &payload,
        "orphaned_endpoint",
        "SERVER->CLIENT",
        "order:shipped",
        None,
    );
    assert_delta(&payload, &[], &[]);
}

/// The emit is renamed: the listener in `storefront` lost the sender main
/// paired it with. The renamed emit itself pairs with nothing and stays an
/// unmarked `missing_endpoint`: it lost no pairing.
#[tokio::test]
async fn seed_socket_emit_rename_marking() {
    let _serial = SERIAL.lock().await;
    let payload = manifest_seed_payload("socket-emit-rename").await;
    let row = lost_pairing_row(
        &payload,
        "orphaned_endpoint",
        "SERVER->CLIENT",
        "order:shipped",
    );
    assert_lost_pairing(
        &row,
        "storefront",
        ("sites", &["src/live.ts:15"]),
        ["SERVER->CLIENT", "order:shipped", "src/realtime.ts:12"],
    );
    assert_no_unmarked_row_holds(&payload, "orphaned_endpoint", "order:shipped");
    let renamed = seed_finding(
        &payload,
        "missing_endpoint",
        "SERVER->CLIENT",
        "order:dispatched",
        Some("src/realtime.ts:12"),
    );
    assert!(renamed.get("removed").is_none(), "{renamed:#}");
}

// ---- Pub/sub -----------------------------------------------------------

#[tokio::test]
async fn seed_pubsub_field_rename() {
    let _serial = SERIAL.lock().await;
    let payload = manifest_seed_payload("pubsub-field-rename").await;
    let finding = seed_finding(
        &payload,
        "type_mismatch",
        "PUBSUB",
        "payments.settled",
        Some("src/payments.ts:10"),
    );
    assert_marks(&finding, Some(false), Some("fact"), Some("resolved"));
}

#[tokio::test]
async fn seed_pubsub_field_removal() {
    let _serial = SERIAL.lock().await;
    let payload = manifest_seed_payload("pubsub-field-removal").await;
    let finding = seed_finding(
        &payload,
        "type_mismatch",
        "PUBSUB",
        "orders.shipped",
        Some("src/events.ts:15"),
    );
    assert_marks(&finding, Some(false), Some("fact"), Some("resolved"));
}

#[tokio::test]
async fn seed_pubsub_subscriber_rename() {
    let _serial = SERIAL.lock().await;
    let payload = manifest_seed_payload("pubsub-subscriber-rename").await;
    seed_finding(
        &payload,
        "missing_endpoint",
        "PUBSUB",
        "payments.settled",
        Some("src/payments.ts:10"),
    );
    assert_delta(
        &payload,
        &["PUBSUB payments.cleared"],
        &["PUBSUB payments.settled"],
    );
    assert_removed_rows_are_facts(&payload);
}

#[tokio::test]
async fn seed_pubsub_subscriber_rename_marking() {
    let _serial = SERIAL.lock().await;
    let payload = manifest_seed_payload("pubsub-subscriber-rename").await;
    let row = lost_pairing_row(&payload, "missing_endpoint", "PUBSUB", "payments.settled");
    assert_lost_pairing(
        &row,
        "storefront",
        ("call_sites", &["src/payments.ts:10"]),
        ["PUBSUB", "payments.settled", "src/events.ts:9"],
    );
    assert_no_unmarked_row_holds(&payload, "missing_endpoint", "payments.settled");
}

#[tokio::test]
async fn seed_pubsub_publish_rename() {
    let _serial = SERIAL.lock().await;
    let payload = manifest_seed_payload("pubsub-publish-rename").await;
    seed_finding(
        &payload,
        "missing_endpoint",
        "PUBSUB",
        "orders.dispatched",
        Some("src/events.ts:15"),
    );
    seed_finding(
        &payload,
        "orphaned_endpoint",
        "PUBSUB",
        "orders.shipped",
        None,
    );
    assert_delta(&payload, &[], &[]);
}

#[tokio::test]
async fn seed_pubsub_publish_rename_marking() {
    let _serial = SERIAL.lock().await;
    let payload = manifest_seed_payload("pubsub-publish-rename").await;
    let row = lost_pairing_row(&payload, "orphaned_endpoint", "PUBSUB", "orders.shipped");
    assert_lost_pairing(
        &row,
        "storefront",
        ("sites", &["src/payments.ts:14"]),
        ["PUBSUB", "orders.shipped", "src/events.ts:15"],
    );
    assert_no_unmarked_row_holds(&payload, "orphaned_endpoint", "orders.shipped");
    let renamed = seed_finding(
        &payload,
        "missing_endpoint",
        "PUBSUB",
        "orders.dispatched",
        Some("src/events.ts:15"),
    );
    assert!(renamed.get("removed").is_none(), "{renamed:#}");
}

// ---- Functions and dependencies ----------------------------------------

/// The copy of `storefront`'s `formatMinor` is a function the PR added. The
/// similarity row is the cloud's (carrick-cloud#2433).
#[tokio::test]
async fn seed_copied_helper() {
    let _serial = SERIAL.lock().await;
    let payload = manifest_seed_payload("copied-helper").await;
    assert!(
        changed_functions(&payload).contains(&"src/money.ts:formatMinor:added".to_string()),
        "{payload:#}"
    );
    assert!(findings_of(&payload).is_empty(), "{payload:#}");
}

// ---- Queues (jobs-sender, jobs-worker) ----------------------------------
//
// BullMQ-shaped: `new Queue(name).add(job, data)` and `new Worker(name, fn)`.
// Both seeds are `open`: they record today's miss (the stage the payload
// reaches) and hold it in both directions, so closing the miss moves the
// declaration in the same PR.

#[tokio::test]
async fn seed_queue_job_renamed() {
    let _serial = SERIAL.lock().await;
    let payload = manifest_seed_payload("queue-job-renamed").await;
    // The model's answers live beside the scanned tree, so the PR's diff holds
    // the source edit only and the removed send is placed (R2).
    let row = lost_pairing_row(&payload, "orphaned_endpoint", "PUBSUB", "welcome-mail");
    assert_eq!(row["service"], "jobs-worker", "{row:#}");
    assert_eq!(
        row["sites"],
        serde_json::json!(["src/mail-worker.ts:9"]),
        "{row:#}"
    );
    assert_eq!(
        row["removed"],
        serde_json::json!({"method": "PUBSUB", "path": "welcome-mail", "service": null, "place": "src/mail.ts:10"}),
        "{row:#}"
    );
    assert!(row.get("on_main_unknown").is_none(), "{row:#}");
    assert_marks(&row, Some(false), Some("candidate"), Some("not_checked"));
}

#[tokio::test]
async fn seed_queue_payload_field_removed() {
    let _serial = SERIAL.lock().await;
    manifest_seed_payload("queue-payload-field-removed").await;
}

/// A reworded copy of another service's helper: the payload carries exactly
/// one added function (the comparison's input) and no finding. The reuse row
/// itself is the cloud renderer's.
#[tokio::test]
async fn seed_reuse_duplicate_added() {
    let _serial = SERIAL.lock().await;
    let payload = manifest_seed_payload("reuse-duplicate-added").await;
    assert_eq!(
        changed_functions(&payload),
        vec!["src/format.ts:renderAmount:added".to_string()],
        "{payload:#}"
    );
    assert!(findings_of(&payload).is_empty(), "{payload:#}");
}

/// A similar name with the opposite behaviour: also exactly one added
/// function, so `compared.added == 1` proves the comparison ran.
#[tokio::test]
async fn seed_reuse_similar_not_duplicate() {
    let _serial = SERIAL.lock().await;
    let payload = manifest_seed_payload("reuse-similar-not-duplicate").await;
    assert_eq!(
        changed_functions(&payload),
        vec!["src/money-parse.ts:parseMinor:added".to_string()],
        "{payload:#}"
    );
    assert!(findings_of(&payload).is_empty(), "{payload:#}");
}

/// A package added at a major another service is not on is a conflict the
/// PR introduces, with no `from`.
#[tokio::test]
async fn seed_dependency_added() {
    let _serial = SERIAL.lock().await;
    let payload = manifest_seed_payload("dependency-added").await;
    let findings = findings_of(&payload);
    assert_eq!(
        findings.len(),
        1,
        "the conflict and nothing else: {payload:#}"
    );
    let finding = findings
        .into_iter()
        .find(|f| f["kind"] == "dependency_conflict" && f["package_name"] == "@example/gql-client")
        .unwrap_or_else(|| panic!("no dependency_conflict on @example/gql-client in {payload:#}"));
    assert_eq!(finding["tier"], "major", "{finding:#}");
    assert_eq!(
        finding["changed_by_pr"],
        serde_json::json!([{ "service": "orders-api", "from": null, "to": "^2.0.0" }]),
        "{finding:#}"
    );
    assert_marks(&finding, Some(false), None, None);
}

#[tokio::test]
async fn seed_dependency_major_bump() {
    let _serial = SERIAL.lock().await;
    let payload = manifest_seed_payload("dependency-major-bump").await;
    let findings = findings_of(&payload);
    assert_eq!(
        findings.len(),
        1,
        "the conflict and nothing else: {payload:#}"
    );
    let finding = findings
        .into_iter()
        .find(|f| f["kind"] == "dependency_conflict" && f["package_name"] == "zod")
        .unwrap_or_else(|| panic!("no dependency_conflict on zod in {payload:#}"));
    assert_eq!(finding["tier"], "major", "{finding:#}");
    assert_eq!(
        finding["changed_by_pr"],
        serde_json::json!([{ "service": "orders-api", "from": "^3.22.0", "to": "^4.0.0" }]),
        "{finding:#}"
    );
    assert_marks(&finding, Some(false), None, None);
    assert_eq!(
        payload["checked"]["dependencies"]["changed"], 1,
        "{payload:#}"
    );
}

/// A `package.json` edit that leaves every dependency alone: no conflict is
/// the PR's, and none changed.
#[tokio::test]
async fn seed_dependency_unchanged() {
    let _serial = SERIAL.lock().await;
    let payload = manifest_seed_payload("dependency-unchanged").await;
    assert!(findings_of(&payload).is_empty(), "{payload:#}");
    assert_eq!(
        payload["checked"]["dependencies"]["changed"], 0,
        "{payload:#}"
    );
}

// ---- Negatives ---------------------------------------------------------

/// `typescript` moves a major in a `devDependencies` block and `storefront`
/// keeps its own, also a dev dependency: no runtime code shares the package.
#[tokio::test]
#[ignore = "carrick#3093: a dev-only major split is reported as a dependency conflict"]
async fn seed_dev_only_split() {
    let _serial = SERIAL.lock().await;
    let payload = seed_payload("orders-api", |repo| {
        edit(
            repo,
            "package.json",
            &[("\"typescript\": \"^5.4.0\"", "\"typescript\": \"^6.0.0\"")],
        )
    })
    .await;
    assert_eq!(
        rows_named(&payload, "dependency_conflict", "typescript"),
        0,
        "{payload:#}"
    );
}

/// A respelled route parameter is the same route.
#[tokio::test]
async fn seed_respell_param() {
    let _serial = SERIAL.lock().await;
    let payload = manifest_seed_payload("respell-param").await;
    assert_delta(&payload, &[], &[]);
    assert!(findings_of(&payload).is_empty(), "{payload:#}");
}

/// A route module copied under a new name is a real new route and a new
/// function. The reuse row it would earn is the cloud's (carrick-cloud#2433).
#[tokio::test]
async fn seed_convention_copy() {
    let _serial = SERIAL.lock().await;
    let payload = manifest_seed_payload("convention-copy").await;
    assert!(
        changed_functions(&payload)
            .contains(&"app/routes/api.v1.invoices.$invoiceId.ts:loader:added".to_string()),
        "{payload:#}"
    );
    assert_delta(&payload, &["GET /api/v1/invoices/:invoiceId"], &[]);
    assert!(
        findings_of(&payload)
            .iter()
            .all(|f| f["kind"] == "orphaned_endpoint"),
        "{payload:#}"
    );
}

/// Registrations that swap places keep their keys, so the delta lists none.
#[tokio::test]
async fn seed_route_moved_within_its_file() {
    let _serial = SERIAL.lock().await;
    // The seed moves the model's answer's lines with the registrations.
    let payload = manifest_seed_payload("route-moved-within-its-file").await;
    assert_delta(&payload, &[], &[]);
}

/// A loop's registration is one model row with template text; editing inside
/// the loop keeps its key (carrick#2093).
#[tokio::test]
async fn seed_loop_route_edit() {
    let _serial = SERIAL.lock().await;
    let payload = manifest_seed_payload("loop-route-edit").await;
    assert_delta(&payload, &[], &[]);
}

/// carrick#3233: the PR adds a route to a file it leaves with a rebase
/// conflict, so the head does not parse. The delta lists no new and no
/// removed route (main's rows sit on lines the PR did not change), and names
/// the file with `does_not_parse` and main's operations in it, so the check
/// cannot read as "no endpoints added or removed".
#[tokio::test]
async fn seed_route_added_in_unparseable_file() {
    let _serial = SERIAL.lock().await;
    let payload = manifest_seed_payload("route-added-in-unparseable-file").await;
    assert_delta(&payload, &[], &[]);
    assert_eq!(
        payload["functions"]["removed"],
        serde_json::json!([]),
        "{payload:#}"
    );
    assert_eq!(
        payload["functions"]["counts"]["removed"],
        serde_json::json!(0),
        "{payload:#}"
    );
    assert!(
        !changed_functions(&payload)
            .iter()
            .any(|entry| entry.starts_with("src/admin.ts:")),
        "a file the scan could not read lists no function: {payload:#}"
    );
    let files = payload["delta"]["files_not_read"]
        .as_array()
        .unwrap_or_else(|| panic!("no files_not_read: {payload:#}"));
    assert_eq!(files.len(), 1, "one file: {payload:#}");
    assert_eq!(files[0]["file"], "src/admin.ts", "{payload:#}");
    assert_eq!(files[0]["reason"], "does_not_parse", "{payload:#}");
    let operations: Vec<String> = files[0]["operations"]
        .as_array()
        .unwrap()
        .iter()
        .map(|op| {
            format!(
                "{} {}",
                op["method"].as_str().unwrap(),
                op["path"].as_str().unwrap()
            )
        })
        .collect();
    for held in [
        "GET /api/v1/admin/orders",
        "POST /api/v1/admin/orders/:orderId/cancel",
    ] {
        assert!(
            operations.iter().any(|op| op == held),
            "main's {held} is named: {operations:?}"
        );
    }
    assert!(
        operations
            .iter()
            .any(|op| op.starts_with("GET /api/v1/admin/reports/")),
        "main's report route is named: {operations:?}"
    );
}

/// The conflict sits on a registration's own line, so main's row on the
/// replaced line is not listed as removed: the file is named `does_not_parse`
/// with that operation in it.
#[tokio::test]
async fn seed_route_line_replaced_by_conflict() {
    let _serial = SERIAL.lock().await;
    let payload = manifest_seed_payload("route-line-replaced-by-conflict").await;
    assert_delta(&payload, &[], &[]);
    assert_eq!(
        payload["functions"]["removed"],
        serde_json::json!([]),
        "{payload:#}"
    );
    assert_eq!(
        payload["functions"]["counts"]["removed"],
        serde_json::json!(0),
        "{payload:#}"
    );
    assert!(
        !changed_functions(&payload)
            .iter()
            .any(|entry| entry.starts_with("src/admin.ts:")),
        "a file the scan could not read lists no function: {payload:#}"
    );
    let files = payload["delta"]["files_not_read"]
        .as_array()
        .unwrap_or_else(|| panic!("no files_not_read: {payload:#}"));
    assert_eq!(files.len(), 1, "one file: {payload:#}");
    assert_eq!(files[0]["file"], "src/admin.ts", "{payload:#}");
    assert_eq!(files[0]["reason"], "does_not_parse", "{payload:#}");
    assert!(
        files[0]["operations"]
            .as_array()
            .unwrap()
            .iter()
            .any(|op| op["path"] == "/api/v1/admin/orders"),
        "the replaced registration is named: {payload:#}"
    );
}

// ---- Non-HTTP negatives (carrick#3172) ---------------------------------
//
// An ordinary change to a GraphQL, socket or pub/sub operation: no risk the
// PR introduces, and no call left without its producer among the operations
// it touched. Each guards a protocol before its risks post on a PR.

/// The `OrderView` type gains a nullable field the storefront query does not
/// read, with its resolver type.
#[tokio::test]
async fn seed_graphql_field_added() {
    let _serial = SERIAL.lock().await;
    let payload = manifest_seed_payload("graphql-field-added").await;
    assert_quiet(&payload, &["order"]);
    assert_manifest_delta(&payload, "graphql-field-added");
}

/// A new root query no client calls.
#[tokio::test]
async fn seed_graphql_root_added() {
    let _serial = SERIAL.lock().await;
    let payload = manifest_seed_payload("graphql-root-added").await;
    assert_quiet(&payload, &["order", "orders"]);
    assert_manifest_delta(&payload, "graphql-root-added");
}

/// A resolver's body changes and its return type does not.
#[tokio::test]
async fn seed_graphql_resolver_body() {
    let _serial = SERIAL.lock().await;
    let payload = manifest_seed_payload("graphql-resolver-body").await;
    assert_quiet(&payload, &["order"]);
    assert_manifest_delta(&payload, "graphql-resolver-body");
}

/// The listener's payload type gains an optional field.
#[tokio::test]
async fn seed_socket_listener_field_added() {
    let _serial = SERIAL.lock().await;
    let payload = manifest_seed_payload("socket-listener-field-added").await;
    assert_quiet(&payload, &["order:update", "order:shipped"]);
    assert_manifest_delta(&payload, "socket-listener-field-added");
}

/// A new listener that relays what it hears to every client. No client sends
/// or hears `order:note` yet: the relay's emit is a call no listener takes,
/// reported as a gap as `socket-emit-rename`'s is, never as a risk. The
/// events that were there stay whole.
#[tokio::test]
async fn seed_socket_event_added() {
    let _serial = SERIAL.lock().await;
    let payload = manifest_seed_payload("socket-event-added").await;
    assert_quiet(&payload, &["order:update", "order:shipped"]);
    let gaps: Vec<_> = findings_of(&payload)
        .into_iter()
        .filter(|f| f["path"] == "order:note" && f["kind"] != "orphaned_endpoint")
        .collect();
    assert_eq!(gaps.len(), 1, "{payload:#}");
    assert_eq!(gaps[0]["kind"], "missing_endpoint", "{payload:#}");
    assert_eq!(gaps[0]["method"], "SERVER->CLIENT", "{payload:#}");
    assert_manifest_delta(&payload, "socket-event-added");
}

/// The subscriber's payload type gains an optional field: the pair is
/// compared (carrick#3089) and stays compatible.
#[tokio::test]
async fn seed_pubsub_subscriber_field_added() {
    let _serial = SERIAL.lock().await;
    let payload = manifest_seed_payload("pubsub-subscriber-field-added").await;
    assert_quiet(&payload, &["payments.settled", "orders.shipped"]);
    assert_manifest_delta(&payload, "pubsub-subscriber-field-added");
}

/// carrick#3082: a PR that adds a table of `{ method, path }` bookkeeping
/// records adds no endpoint, so the delta lists none of its paths.
// The seed whose assertion test above is `#[ignore]`d for an open issue
// still holds its scanner stage: it runs here, and fails when the run stops
// at another stage than `known_miss` declares (carrick-cloud#2880).

#[tokio::test]
async fn stage_socket_field_removal() {
    let _serial = SERIAL.lock().await;
    manifest_seed_payload("socket-field-removal").await;
}

#[tokio::test]
async fn a_pr_adding_a_table_of_route_records_lists_no_new_endpoint() {
    let _serial = SERIAL.lock().await;
    let (_tmp, producer, _consumer) = setup();

    let store = Store::default();
    scan(&store, &producer).await;
    std::fs::write(
        producer.join("app/fixture-data.js"),
        r#"const RECORDS = [
  { method: "GET", path: "/shipments/:id", line: 12, source: "fixture" },
  { method: "POST", path: "/shipments", line: 20, source: "fixture" },
];

export function describeRecords() {
  return RECORDS.map((record) => `${record.method} ${record.path}`);
}
"#,
    )
    .unwrap();
    commit(&producer, "pr: add a table of route records");

    let delta = pr_delta(&store, &producer).await;
    let new_paths: Vec<String> = delta["new_endpoints"]
        .as_array()
        .map(|refs| {
            refs.iter()
                .map(|r| r["path"].as_str().unwrap_or_default().to_string())
                .collect()
        })
        .unwrap_or_default();
    assert!(
        !new_paths.iter().any(|path| path.contains("/shipments")),
        "a table of records is not a route: {delta:#}"
    );
}

/// Run the built binary over `repo` as a main scan does, or as a
/// `pull_request` run when `pr` is set, offline, writing to the local store
/// `store`. Returns the run's output.
fn binary_scan(repo: &Path, store: &Path, pr: bool) -> String {
    std::fs::create_dir_all(store).unwrap();
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_carrick"));
    cmd.arg(".")
        .current_dir(repo)
        .env("CARRICK_MOCK_ALL", "1")
        .env("CARRICK_SKIP_INTENTS", "1")
        .env("CARRICK_LOCAL_STORAGE_DIR", store);
    if pr {
        cmd.env("GITHUB_EVENT_NAME", "pull_request")
            .env("GITHUB_REF", "refs/pull/7/merge")
            .env("CARRICK_PR_RESULT_OUT", store.join("pr-result.json"));
    } else {
        cmd.env_remove("GITHUB_EVENT_NAME").env_remove("GITHUB_REF");
    }
    for var in [
        "GITHUB_REPOSITORY",
        "GITHUB_EVENT_PATH",
        "GITHUB_RUN_ID",
        "GITHUB_ACTIONS",
        "CI",
        "CARRICK_OUTPUT_JSON",
        "CARRICK_LOCAL_STORAGE_ISOLATE",
        "ACTIONS_ID_TOKEN_REQUEST_URL",
        "ACTIONS_ID_TOKEN_REQUEST_TOKEN",
    ] {
        cmd.env_remove(var);
    }
    let run = cmd.output().expect("failed to spawn carrick");
    let output = format!(
        "{}{}",
        String::from_utf8_lossy(&run.stdout),
        String::from_utf8_lossy(&run.stderr)
    );
    assert!(run.status.success(), "{output}");
    output
}

/// The stored blob of a single-service repo named `name`, as JSON.
fn stored_blob(store: &Path, name: &str) -> serde_json::Value {
    let text = std::fs::read_to_string(store.join(format!("{name}.json")))
        .unwrap_or_else(|error| panic!("no blob for {name} ({error})"));
    serde_json::from_str(&text).unwrap()
}

/// carrick#3101: a main scan stores the service's type-reach record beside
/// its blob, and the blob names it. The record holds the import graph of the
/// program that typed the service, with paths relative to the repo root, and
/// each alias the type stage asked about with the file of its request.
#[tokio::test]
async fn a_main_scan_stores_the_type_reach_record_of_a_typed_service() {
    use sha2::Digest;
    use std::io::Read;

    let _serial = SERIAL.lock().await;
    let (tmp, _producer, consumer) = setup();
    let store = tmp.path().join("main-store");
    let output = binary_scan(&consumer, &store, false);

    let blob = stored_blob(&store, "inventory-svc");
    let reference = blob
        .get("type_reach")
        .unwrap_or_else(|| panic!("the blob names no type-reach record:\n{output}"));
    let object = std::fs::read(store.join("inventory-svc.type-reach.json.gz"))
        .unwrap_or_else(|error| panic!("no type-reach object ({error}):\n{output}"));
    // The blob names exactly the bytes stored.
    assert_eq!(reference["bytes"], serde_json::json!(object.len()));
    assert_eq!(
        reference["sha256"],
        serde_json::json!(format!("{:x}", sha2::Sha256::digest(&object)))
    );
    eprintln!("type-reach record: {} bytes gzipped", object.len());

    let mut json = String::new();
    flate2::read::GzDecoder::new(&object[..])
        .read_to_string(&mut json)
        .unwrap();
    let record: serde_json::Value = serde_json::from_str(&json).unwrap();
    assert_eq!(record["version"], 1);
    assert!(record.get("scanner_build").is_some(), "{record:#}");

    // The graph names the fixture's source files, relative to the repo.
    let strings: Vec<&str> = record["graph"]["strings"]
        .as_array()
        .unwrap_or_else(|| panic!("a graph with no string table: {record:#}"))
        .iter()
        .filter_map(serde_json::Value::as_str)
        .collect();
    for file in ["src/client.ts", "src/inventory.ts", "src/send.ts"] {
        assert!(strings.contains(&file), "{file} missing from {strings:?}");
    }
    assert!(
        !strings.iter().any(|s| s.starts_with('/')),
        "a machine path in the graph: {strings:?}"
    );

    // Each alias maps to the file of the request that carried it, and every
    // alias the manifest typed is there.
    let aliases = record["aliases"].as_object().unwrap();
    let manifest = blob["type_manifest"].as_array().unwrap();
    let typed: Vec<&serde_json::Value> = manifest
        .iter()
        .filter(|entry| entry["type_state"] != "unknown")
        .collect();
    assert!(!typed.is_empty(), "the fixture types nothing: {blob:#}");
    for entry in typed {
        let alias = entry["type_alias"].as_str().unwrap();
        assert_eq!(
            aliases.get(alias),
            Some(&serde_json::json!([entry["file_path"]])),
            "{alias} in {aliases:#?}"
        );
    }
    for alias in aliases.keys() {
        assert!(
            manifest.iter().any(|entry| entry["type_alias"] == **alias),
            "{alias} is not a manifest alias"
        );
    }
}

/// carrick#3101: a pull request run reads main's record and stores none,
/// even where its store keeps what it uploads.
#[tokio::test]
async fn a_pull_request_scan_stores_no_type_reach_record() {
    let _serial = SERIAL.lock().await;
    let (tmp, _producer, consumer) = setup();
    let store = tmp.path().join("pr-store");
    let output = binary_scan(&consumer, &store, true);

    assert!(
        !store.join("inventory-svc.type-reach.json.gz").exists(),
        "a PR run stored a type-reach record:\n{output}"
    );
    let blob = stored_blob(&store, "inventory-svc");
    assert!(blob.get("type_reach").is_none(), "{blob:#}");
}

// ---- Pairs across two repositories (carrick#5640) -------------------------

/// Scan `consumer` into `store` as a questions run with the project's other
/// repository checked out beside it: `producer`'s checkout, at the commit its
/// blob in `store` names, in the siblings file. Returns the pair queue the
/// run wrote.
async fn questions_run_with_sibling(
    store: &Store,
    consumer: &Path,
    producer: &Path,
    scratch: &Path,
) -> serde_json::Value {
    let siblings = scratch.join("siblings.json");
    let name = producer.file_name().unwrap().to_str().unwrap();
    let file = serde_json::json!({
        "version": "carrick.sibling-checkouts/1",
        "checkouts": [{ "repo_name": name, "commit": head(producer), "path": producer }],
    });
    std::fs::write(&siblings, file.to_string()).unwrap();
    let queue = scratch.join("question-queue.json");
    {
        let _siblings = EnvVar::set("CARRICK_SIBLING_CHECKOUTS", &siblings.to_string_lossy());
        let _out = EnvVar::set("CARRICK_QUESTION_QUEUE_OUT", &queue.to_string_lossy());
        scan_seed_repo(store, consumer).await;
    }
    serde_json::from_str(&std::fs::read_to_string(&queue).unwrap()).unwrap()
}

/// The listed parts of `queue` as (operation, call, the repository its
/// route was read in).
fn cross_repo_parts(queue: &serde_json::Value) -> Vec<(String, String, Option<String>)> {
    queue["pair_queue"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| {
            let route = e["spans"]
                .as_array()
                .unwrap()
                .iter()
                .find(|s| s["role"] == "route")
                .unwrap_or_else(|| panic!("a part with no route span: {e:#}"));
            (
                e["pair"]["operation"].as_str().unwrap().to_string(),
                format!(
                    "{}:{}",
                    e["call"]["file"].as_str().unwrap(),
                    e["call"]["line"]
                ),
                route["repo"].as_str().map(str::to_string),
            )
        })
        .collect()
}

/// carrick#5640: on a questions run of the calling repository, with the
/// serving repository checked out beside it at its blob's commit, every
/// protocol lists a part whose two ends are in the two repositories, with the
/// route read in the sibling and named by it. The producers carry the seed
/// shape breaks, so each pair is one the compiler finds incompatible: HTTP,
/// GraphQL, a socket event and a pub/sub topic (storefront against
/// orders-api), and a queue job, which rides pub/sub (jobs-sender against
/// jobs-worker). RPC procedures across two repositories are not here: the
/// procedure fixture's client names its router by a file of the same
/// repository (carrick#5659).
#[tokio::test]
async fn a_questions_run_lists_a_part_whose_route_is_in_the_other_repository_for_every_protocol() {
    let _serial = SERIAL.lock().await;
    seed_env();
    let tmp = tempfile::tempdir().unwrap();

    let web = tmp.path().join("web");
    std::fs::create_dir_all(&web).unwrap();
    let orders = seed_repo(&web, "orders-api");
    let storefront = seed_repo(&web, "storefront");
    for seed in [
        "http-field-rename",
        "graphql-field-rename",
        "socket-field-rename",
        "pubsub-field-rename",
    ] {
        apply_seed(&orders, seed);
    }
    commit(&orders, "shape breaks");
    let store = Store::default();
    scan_seed_repo(&store, &orders).await;
    let queue = questions_run_with_sibling(&store, &storefront, &orders, &web).await;
    let parts = cross_repo_parts(&queue);
    let here = |op: &str, call: &str| {
        (
            op.to_string(),
            call.to_string(),
            Some("orders-api".to_string()),
        )
    };
    for want in [
        here("http|GET|/api/v1/orders/:encoded", "src/checkout.ts:4"),
        here("graphql|query|order", "src/order-query.ts:9"),
        here("socket|CLIENT->SERVER|order:update", "src/live.ts:12"),
        here("pubsub|payments.settled", "src/payments.ts:10"),
    ] {
        assert!(parts.contains(&want), "{want:?} is not listed: {parts:#?}");
    }
    assert!(
        parts
            .iter()
            .all(|(_, _, repo)| repo.as_deref() == Some("orders-api")),
        "every route is in the other repository: {parts:#?}"
    );

    let jobs = tmp.path().join("jobs");
    std::fs::create_dir_all(&jobs).unwrap();
    let worker = seed_repo(&jobs, "jobs-worker");
    let sender = seed_repo(&jobs, "jobs-sender");
    apply_seed(&sender, "queue-payload-field-removed");
    commit(&sender, "payload field removed");
    let store = Store::default();
    scan_seed_repo(&store, &worker).await;
    let queue = questions_run_with_sibling(&store, &sender, &worker, &jobs).await;
    assert_eq!(
        cross_repo_parts(&queue),
        vec![(
            "pubsub|welcome-mail".to_string(),
            "src/mail.ts:10".to_string(),
            Some("jobs-worker".to_string())
        )],
        "{queue:#}"
    );
}

// ---- Type reach (carrick#3102) -------------------------------------------
//
// A PR run decides, per service, which manifest aliases its change can reach
// and dumps the decision (`CARRICK_TYPE_REACH_DUMP`). A service no alias of
// which is reached takes main's types and sends the sidecar no type request
// (carrick#3103); the payload is the same with the decision off, which
// `seed_payload` asserts for every seed.

/// Sets one environment variable for its lifetime.
struct EnvVar(&'static str, Option<String>);

impl EnvVar {
    fn set(name: &'static str, value: &str) -> Self {
        let before = std::env::var(name).ok();
        // SAFETY: the tests in this binary run one at a time (SERIAL).
        unsafe { std::env::set_var(name, value) };
        EnvVar(name, before)
    }
}

impl Drop for EnvVar {
    fn drop(&mut self) {
        // SAFETY: the tests in this binary run one at a time (SERIAL).
        unsafe {
            match &self.1 {
                Some(value) => std::env::set_var(self.0, value),
                None => std::env::remove_var(self.0),
            }
        }
    }
}

/// The PR run's payload and `orders-api`'s dumped decision, for `change`.
async fn reach_of(change: impl Fn(&Path)) -> (serde_json::Value, serde_json::Value) {
    let dump = tempfile::tempdir().unwrap();
    let _dump = EnvVar::set("CARRICK_TYPE_REACH_DUMP", &dump.path().to_string_lossy());
    let payload = seed_payload("orders-api", change).await;
    let file = dump.path().join("orders-api.json");
    let decided = serde_json::from_str(
        &std::fs::read_to_string(&file)
            .unwrap_or_else(|e| panic!("no dump at {}: {e}", file.display())),
    )
    .unwrap();
    (payload, decided)
}

/// The reason of a whole decision.
fn whole_reason(dump: &serde_json::Value) -> &str {
    let decided = &dump["decided"];
    assert_eq!(decided["decision"], "whole", "{dump:#}");
    decided["reason"].as_str().unwrap()
}

/// The protocol of each alias of a partial decision, split by whether the
/// change reached it.
fn reached_protocols(dump: &serde_json::Value) -> (BTreeSet<String>, BTreeSet<String>) {
    let decided = &dump["decided"];
    assert_eq!(decided["decision"], "partial", "{dump:#}");
    let (mut reached, mut unreached) = (BTreeSet::new(), BTreeSet::new());
    for alias in decided["aliases"].as_array().unwrap() {
        let protocol = alias["protocol"].as_str().unwrap().to_string();
        if alias["reached"] == true {
            reached.insert(protocol);
        } else {
            unreached.insert(protocol);
        }
    }
    (reached, unreached)
}

/// A partial decision reached `protocol`'s aliases, no other's, and left
/// some alias unreached.
fn assert_reached_only(dump: &serde_json::Value, protocol: &str) {
    let (reached, unreached) = reached_protocols(dump);
    assert_eq!(
        reached,
        BTreeSet::from([protocol.to_string()]),
        "reached: {dump:#}"
    );
    assert!(!unreached.is_empty(), "nothing left unreached: {dump:#}");
}

fn edit_contract(repo: &Path) {
    edit(
        repo,
        "src/contracts/order-ref.ts",
        &[("  id: string;", "  id: string;\n  region?: string;")],
    );
}

#[tokio::test]
async fn reach_a_contract_edit_reaches_only_its_routes_aliases() {
    let _serial = SERIAL.lock().await;
    let (_, dump) = reach_of(edit_contract).await;
    assert_reached_only(&dump, "http");
}

#[tokio::test]
async fn reach_a_resolver_edit_reaches_only_graphql_aliases() {
    let _serial = SERIAL.lock().await;
    let (_, dump) = reach_of(|repo| {
        edit(
            repo,
            "src/resolvers.ts",
            &[(
                "new Map<string, OrderView>();",
                "new Map<string, OrderView>([]);",
            )],
        )
    })
    .await;
    assert_reached_only(&dump, "graphql");
}

#[tokio::test]
async fn reach_an_edit_to_the_socket_file_reaches_only_socket_aliases() {
    let _serial = SERIAL.lock().await;
    let (_, dump) = reach_of(|repo| {
        edit(
            repo,
            "src/realtime.ts",
            &[("new Server(4000)", "new Server(4001)")],
        )
    })
    .await;
    assert_reached_only(&dump, "websocket");
}

#[tokio::test]
async fn reach_an_edit_to_the_publisher_reaches_only_pubsub_aliases() {
    let _serial = SERIAL.lock().await;
    let (_, dump) = reach_of(|repo| {
        edit(
            repo,
            "src/events.ts",
            &[("void event.amount;", "void event.orderId;")],
        )
    })
    .await;
    // Library-stated pub/sub rows carry manifest entries (carrick#3089), so
    // the publisher's file reaches its pub/sub aliases and no other
    // protocol's.
    assert_reached_only(&dump, "pubsub");
    assert!(
        dump["decided"]["reached_files"]
            .as_array()
            .unwrap()
            .iter()
            .any(|file| file == "src/events.ts"),
        "{dump:#}"
    );
}

#[tokio::test]
async fn reach_an_augmentation_edit_is_whole() {
    let _serial = SERIAL.lock().await;
    let (_, dump) = reach_of(|repo| {
        edit(
            repo,
            "src/augment.ts",
            &[("channel?: string;", "channel?: number;")],
        )
    })
    .await;
    assert_eq!(whole_reason(&dump), "augmentation");
}

#[tokio::test]
async fn reach_a_schema_edit_reaches_the_aliases_that_read_it() {
    let _serial = SERIAL.lock().await;
    let (_, dump) = reach_of(|repo| {
        edit(
            repo,
            "src/schema.graphql",
            &[("currency: String!", "currency: String")],
        )
    })
    .await;
    // A schema file is no package input (carrick#5399): the service is not
    // whole, and exactly the aliases whose key files hold the schema are
    // reached.
    assert_eq!(dump["decided"]["decision"], "partial", "{dump:#}");
    let aliases = dump["decided"]["aliases"].as_array().expect("aliases");
    assert!(
        aliases.iter().any(|alias| alias["reached"] == true),
        "{dump:#}"
    );
    for alias in aliases {
        let reads_schema = alias["key_files"]
            .as_array()
            .is_some_and(|files| files.iter().any(|file| file == "src/schema.graphql"));
        assert_eq!(alias["reached"] == true, reads_schema, "{alias:#}");
    }
}

#[tokio::test]
async fn reach_a_tsconfig_edit_is_whole() {
    let _serial = SERIAL.lock().await;
    let (_, dump) = reach_of(|repo| {
        edit(
            repo,
            "tsconfig.json",
            &[("\"target\": \"es2020\"", "\"target\": \"es2021\"")],
        )
    })
    .await;
    assert_eq!(whole_reason(&dump), "config_file");
}

#[tokio::test]
async fn reach_off_is_whole_and_changes_no_payload() {
    let _serial = SERIAL.lock().await;
    let (on, dump) = reach_of(edit_contract).await;
    assert_eq!(dump["decided"]["decision"], "partial", "{dump:#}");
    let _off = EnvVar::set("CARRICK_TYPE_REACH", "off");
    let (off, dump) = reach_of(edit_contract).await;
    assert_eq!(whole_reason(&dump), "off");
    assert_eq!(on, off);
}

/// An edit no alias's types read: `src/legacy.js` is outside the program.
fn edit_legacy(repo: &Path) {
    edit(
        repo,
        "src/legacy.js",
        &[("\"order \" + id", "\"order #\" + id")],
    );
}

/// carrick#3103: a service no alias of which is reached takes main's types.
/// The dump's `kept_main_types` is written by the engine where it skips the
/// type stage, so it reads what the run did; `seed_payload` has already
/// asserted the posted result equals the one with the decision off.
#[tokio::test]
async fn reach_a_service_no_change_reaches_takes_mains_types() {
    let _serial = SERIAL.lock().await;
    let (_, dump) = reach_of(edit_legacy).await;
    let (reached, unreached) = reached_protocols(&dump);
    assert!(reached.is_empty(), "{dump:#}");
    assert!(!unreached.is_empty(), "{dump:#}");
    let aliases = dump["decided"]["aliases"].as_array().unwrap().len();
    assert_eq!(dump["kept_main_types"], aliases, "{dump:#}");
}

#[tokio::test]
async fn reach_a_service_with_a_reached_alias_is_retyped() {
    let _serial = SERIAL.lock().await;
    let (_, dump) = reach_of(edit_contract).await;
    assert!(dump.get("kept_main_types").is_none(), "{dump:#}");
}

#[tokio::test]
async fn reach_off_takes_no_types_from_main() {
    let _serial = SERIAL.lock().await;
    let _off = EnvVar::set("CARRICK_TYPE_REACH", "off");
    let (_, dump) = reach_of(edit_legacy).await;
    assert!(dump.get("kept_main_types").is_none(), "{dump:#}");
}

/// What `npm version` rewrites: the manifest's and the lockfile's own
/// `version` (the lockfile names it at the top and under `packages[""]`).
fn bump_own_version(repo: &Path) {
    edit(
        repo,
        "package.json",
        &[("\"version\": \"1.0.0\"", "\"version\": \"1.0.1\"")],
    );
    edit(
        repo,
        "package-lock.json",
        &[("\"version\": \"1.0.0\"", "\"version\": \"1.0.1\"")],
    );
}

/// carrick#3126: a release bump moves no package, so it re-types nothing a
/// source edit outside the program does not reach, and asks no setup again
/// (carrick#2568).
#[tokio::test]
async fn reach_a_version_bump_keeps_reach() {
    let _serial = SERIAL.lock().await;
    let (_, dump) = reach_of(|repo| {
        bump_own_version(repo);
        edit_legacy(repo);
    })
    .await;
    let (reached, unreached) = reached_protocols(&dump);
    assert!(reached.is_empty(), "{dump:#}");
    assert!(!unreached.is_empty(), "{dump:#}");
    let aliases = dump["decided"]["aliases"].as_array().unwrap().len();
    assert_eq!(dump["kept_main_types"], aliases, "{dump:#}");
}

/// A bump that also adds a dependency moves a package: whole. The reason is
/// not pinned: the manifest hash moves, so the setup is asked again, and
/// `setup_differs` is read before `repo_input`.
#[tokio::test]
async fn reach_a_version_bump_with_a_new_dependency_stays_whole() {
    let _serial = SERIAL.lock().await;
    let (_, dump) = reach_of(|repo| {
        bump_own_version(repo);
        edit(
            repo,
            "package.json",
            &[(
                "\"zod\": \"^3.22.0\"",
                "\"zod\": \"^3.22.0\",\n    \"left-pad\": \"^1.3.0\"",
            )],
        );
        edit_legacy(repo);
    })
    .await;
    assert_eq!(dump["decided"]["decision"], "whole", "{dump:#}");
    assert!(dump.get("kept_main_types").is_none(), "{dump:#}");
}

/// A bump of a package the service loads stays whole: this harness runs no
/// scope plan, so only the move itself is read.
#[tokio::test]
async fn reach_a_lockfile_move_of_a_loaded_package_stays_whole() {
    let _serial = SERIAL.lock().await;
    let (_, dump) = reach_of(|repo| {
        edit(
            repo,
            "package-lock.json",
            &[("\"version\": \"2.4.1\"", "\"version\": \"2.4.2\"")],
        );
        edit_legacy(repo);
    })
    .await;
    assert_eq!(whole_reason(&dump), "repo_input");
    assert_eq!(dump["decided"]["whole_by"], "package-lock.json", "{dump:#}");
}

/// carrick#3170. A risk whose sides read nothing the PR changed is on main,
/// whatever main's recomputation says. Main's copy is rewritten so its
/// recomputation does not reach the wrong verb the base commit sends (the way
/// a type that main's stored text resolves differently from the PR's read
/// would), which is what read the risk as introduced. `on_main_branch`
/// edits the consumer before main's commit.
async fn main_copy_hiding_the_wrong_verb(
    on_main_branch: impl Fn(&Path),
) -> (Workspace, PathBuf, Store) {
    let (tmp, producer, consumer) = setup();
    let store = Store::default();
    scan(&store, &producer).await;
    set_consumer_verb(&consumer, "PUT", 1);
    on_main_branch(&consumer);
    commit(&consumer, "main: sends the wrong verb");
    let base = head(&consumer);
    scan(&store, &consumer).await;
    rewrite_main_copy(&store, "inventory-svc", |copy| {
        for call in &mut copy.calls {
            if let carrick::operation::OperationKey::Http { method, .. } = &mut call.key {
                *method = "GET".to_string();
            }
        }
        if let Some(graph) = copy.mount_graph.as_mut() {
            for call in &mut graph.data_calls {
                call.method = "GET".to_string();
            }
        }
    });
    event_with_base(tmp.path(), &base);
    (tmp, consumer, store)
}

/// Set the manifest's own `version`.
fn set_own_version(repo: &Path, version: &str) {
    let manifest = repo.join("package.json");
    let mut json: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&manifest).unwrap()).unwrap();
    json["version"] = serde_json::json!(version);
    std::fs::write(&manifest, serde_json::to_string_pretty(&json).unwrap()).unwrap();
}

/// A source file of the consumer that loads `left-pad`, declared in its
/// manifest and installed at `version` in its lockfile.
fn load_left_pad(repo: &Path, version: &str) {
    std::fs::write(
        repo.join("src/pad.ts"),
        "import leftPad from \"left-pad\";\nexport const pad = leftPad;\n",
    )
    .unwrap();
    set_dependency(repo, "left-pad", "^1.3.0");
    lock_left_pad(repo, version);
}

/// The consumer's npm lockfile, with `left-pad` installed at `version`.
fn lock_left_pad(repo: &Path, version: &str) {
    let manifest: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(repo.join("package.json")).unwrap()).unwrap();
    let installed = |name: &str, version: &str| {
        serde_json::json!({
            "version": version,
            "resolved": format!("https://registry.npmjs.org/{name}/-/{name}-{version}.tgz"),
            "integrity": format!("sha512-{name}-{version}"),
        })
    };
    let lock = serde_json::json!({
        "name": "inventory-svc",
        "lockfileVersion": 3,
        "requires": true,
        "packages": {
            "": { "name": "inventory-svc", "dependencies": manifest["dependencies"] },
            "node_modules/left-pad": installed("left-pad", version),
            "node_modules/undici": installed("undici", "6.0.0"),
        },
    });
    std::fs::write(
        repo.join("package-lock.json"),
        serde_json::to_string_pretty(&lock).unwrap(),
    )
    .unwrap();
}

/// #3170's own case: a manifest-only PR that moves no package
/// (`DependencyMove::moves_nothing`).
#[tokio::test]
async fn a_risk_in_a_file_the_pr_did_not_change_is_on_main() {
    let _serial = SERIAL.lock().await;
    let (_tmp, consumer, store) =
        main_copy_hiding_the_wrong_verb(|repo| set_own_version(repo, "1.0.0")).await;
    set_own_version(&consumer, "1.0.1");
    commit(&consumer, "pr: a manifest bump and nothing else");
    let finding = wrong_verb(&pr_scan(&store, &consumer).await);
    unsafe { std::env::remove_var("GITHUB_EVENT_PATH") };
    assert_eq!(finding["on_main"], serde_json::json!(true), "{finding:#}");
}

/// A manifest-only PR that moves a package the consumer loads changed what
/// the consumer's side rests on: the comparison with main decides, though no
/// file holding the risk changed.
#[tokio::test]
async fn a_dependency_move_the_consumer_loads_is_not_compared_with_main() {
    let _serial = SERIAL.lock().await;
    let (_tmp, consumer, store) =
        main_copy_hiding_the_wrong_verb(|repo| load_left_pad(repo, "1.3.0")).await;
    lock_left_pad(&consumer, "1.3.1");
    commit(
        &consumer,
        "pr: a lockfile bump of a package the consumer loads",
    );
    let runs = main_side_runs();
    let finding = wrong_verb(&pr_scan(&store, &consumer).await);
    unsafe { std::env::remove_var("GITHUB_EVENT_PATH") };
    assert_eq!(main_side_runs(), runs + 1, "main's side ran");
    // Main's recomputation does not reach the wrong verb, but the consumer
    // loads a package the PR moved, so the PR is not credited with it
    // (carrick#3230).
    assert!(finding.get("on_main").is_none(), "{finding:#}");
    assert_eq!(
        finding["on_main_unknown"],
        serde_json::json!("reading_moved"),
        "{finding:#}"
    );
}

/// One repo holding both fixture services, `catalog-web` (the producer) and
/// `inventory-svc` (the consumer), each in its own directory.
fn two_service_repo(root: &Path) -> PathBuf {
    let fixtures =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/local-mode-workspace");
    let repo = unlinked(root).join("widgets-mono");
    for service in ["catalog-web", "inventory-svc"] {
        copy_dir(&fixtures.join(service), &repo.join(service));
    }
    let config = serde_json::json!({
        "services": [
            { "name": "catalog-web", "directory": "catalog-web" },
            { "name": "inventory-svc", "directory": "inventory-svc" },
        ]
    });
    std::fs::write(repo.join("carrick.json"), config.to_string()).unwrap();
    git(&repo, &["init", "-q"]);
    commit(&repo, "init");
    repo
}

/// The one repo holds both sides, which agree on main. The PR edits only the
/// producer's response type, so the consumer's file is untouched and the
/// break is the PR's.
#[tokio::test]
async fn a_pr_that_edits_the_producers_response_type_introduces_the_break() {
    let _serial = SERIAL.lock().await;
    let (tmp, _, _) = setup();
    let repo = two_service_repo(tmp.path());
    let base = head(&repo);
    let store = Store::default();
    scan(&store, &repo).await;

    edit(
        &repo,
        "catalog-web/app/routes/api.v1.widgets.$widgetId.ts",
        &[
            ("activeCount: number;", "activeCount: string;"),
            ("activeCount: 3", "activeCount: \"3\""),
        ],
    );
    commit(&repo, "pr: the producer answers the count as a string");
    event_with_base(tmp.path(), &base);
    let findings = pr_scan(&store, &repo).await;
    unsafe { std::env::remove_var("GITHUB_EVENT_PATH") };
    let finding = type_mismatch(&findings);
    assert_eq!(finding["on_main"], serde_json::json!(false), "{finding:#}");
}

const WIDGET_ROUTE_FILE: &str = "catalog-web/app/routes/api.v1.widgets.$widgetId.ts";
const GADGET_ROUTE_FILE: &str = "catalog-web/app/routes/api.v1.gadgets.$widgetId.ts";

/// The PR result of `two_service_repo` after `change`, against main's index of
/// it as it was.
async fn two_service_pr(change: impl Fn(&Path)) -> serde_json::Value {
    let (tmp, _, _) = setup();
    let repo = two_service_repo(tmp.path());
    let base = head(&repo);
    let store = Store::default();
    scan(&store, &repo).await;
    change(&repo);
    commit(&repo, "pr: seed");
    event_with_base(tmp.path(), &base);
    let payload = pr_payload(&store, &repo).await;
    unsafe { std::env::remove_var("GITHUB_EVENT_PATH") };
    payload
}

/// The PR renames the producer's route and leaves the other service of the
/// same repo calling the old one: the call lost the pairing main had, and the
/// PR's diff removed its route (carrick#3092).
#[tokio::test]
async fn a_route_the_pr_renames_under_a_caller_in_the_same_repo_is_a_break() {
    let _serial = SERIAL.lock().await;
    let payload = two_service_pr(|repo| {
        git(repo, &["mv", WIDGET_ROUTE_FILE, GADGET_ROUTE_FILE]);
    })
    .await;
    let row = lost_pairing_row(
        &payload,
        "missing_endpoint",
        "GET",
        "/api/v1/widgets/:encoded",
    );
    assert_eq!(row["service"], "inventory-svc", "{row:#}");
    assert_eq!(
        row["removed"]["path"], "/api/v1/widgets/:widgetId",
        "{row:#}"
    );
    assert_marks(&row, Some(false), Some("fact"), Some("not_checked"));
}

/// The PR renames the route and the caller with it: no pairing is lost.
#[tokio::test]
async fn a_rename_the_caller_follows_in_the_same_pr_is_no_break() {
    let _serial = SERIAL.lock().await;
    let payload = two_service_pr(|repo| {
        git(repo, &["mv", WIDGET_ROUTE_FILE, GADGET_ROUTE_FILE]);
        edit(
            repo,
            "inventory-svc/src/client.ts",
            &[("/api/v1/widgets/", "/api/v1/gadgets/")],
        );
    })
    .await;
    assert_no_lost_pairing(&payload);
    assert_delta(
        &payload,
        &["GET /api/v1/gadgets/:widgetId"],
        &["GET /api/v1/widgets/:widgetId"],
    );
}

#[tokio::test]
async fn a_risk_in_a_file_the_pr_changed_is_still_introduced() {
    let _serial = SERIAL.lock().await;
    let (_tmp, consumer, store) = main_copy_hiding_the_wrong_verb(|_| {}).await;
    set_consumer_verb(&consumer, "PUT", 2);
    commit(&consumer, "pr: edits the file that holds the risk");
    let finding = wrong_verb(&pr_scan(&store, &consumer).await);
    unsafe { std::env::remove_var("GITHUB_EVENT_PATH") };
    assert_eq!(finding["on_main"], serde_json::json!(false), "{finding:#}");
}

/// Set the root manifest's own `version` in the two-service repo.
fn set_root_version(repo: &Path, version: &str) {
    let manifest = serde_json::json!({
        "name": "widgets-mono",
        "private": true,
        "version": version,
    });
    std::fs::write(
        repo.join("package.json"),
        serde_json::to_string_pretty(&manifest).unwrap(),
    )
    .unwrap();
}

/// Main's index of the two-service repo with `inventory-svc` carried across
/// a root `version` bump: main at A (the consumer sending `main_verb`) is
/// scanned, main moves to B by the bump alone and is scanned again, and the
/// consumer's copy is put back at A, as a scoped push that carries it leaves
/// it. `catalog-web` sits at B. The run's base is B.
async fn carried_across_a_version_bump(main_verb: &str) -> (Workspace, PathBuf, Store, String) {
    let (tmp, _, _) = setup();
    let repo = two_service_repo(tmp.path());
    let consumer = repo.join("inventory-svc");
    set_root_version(&repo, "1.0.0");
    set_consumer_verb(&consumer, main_verb, 1);
    commit(&repo, "main: versioned");
    let a = head(&repo);
    let store = Store::default();
    scan(&store, &repo).await;

    set_root_version(&repo, "1.0.1");
    commit(&repo, "main: release bump");
    let b = head(&repo);
    scan(&store, &repo).await;
    {
        let mut repos = store.repos.lock().unwrap();
        let carried = repos
            .iter_mut()
            .find(|stored| stored.service_name.as_deref() == Some("inventory-svc"))
            .expect("main has a copy of the consumer");
        assert_eq!(carried.commit_hash, b);
        carried.commit_hash = a;
    }
    event_with_base(tmp.path(), &b);
    (tmp, repo, store, b)
}

/// carrick#3176. A PR that bumps the version again and breaks the consumer's
/// call is compared with main's copy, which the carry left current: the break
/// is the PR's.
#[tokio::test]
async fn a_break_a_version_bump_pr_introduces_past_a_carried_copy_is_introduced() {
    let _serial = SERIAL.lock().await;
    let (_tmp, repo, store, _) = carried_across_a_version_bump("GET").await;
    set_root_version(&repo, "1.0.2");
    set_consumer_verb(&repo.join("inventory-svc"), "PUT", 1);
    commit(&repo, "pr: a release bump and the wrong verb");
    let payload = pr_payload(&store, &repo).await;
    unsafe { std::env::remove_var("GITHUB_EVENT_PATH") };
    assert_eq!(
        payload["baseline"]["copy"],
        serde_json::json!("current"),
        "{payload:#}"
    );
    let finding = wrong_verb(&findings_of(&payload));
    assert_eq!(finding["on_main"], serde_json::json!(false), "{finding:#}");
}

/// The same carried copy holds a break main already has: a PR that only
/// bumps the version finds it on main.
#[tokio::test]
async fn a_break_on_main_past_a_carried_copy_is_on_main_for_a_version_bump_pr() {
    let _serial = SERIAL.lock().await;
    let (_tmp, repo, store, _) = carried_across_a_version_bump("PUT").await;
    set_root_version(&repo, "1.0.2");
    commit(&repo, "pr: a release bump and nothing else");
    let payload = pr_payload(&store, &repo).await;
    unsafe { std::env::remove_var("GITHUB_EVENT_PATH") };
    assert_eq!(
        payload["baseline"]["copy"],
        serde_json::json!("current"),
        "{payload:#}"
    );
    let finding = wrong_verb(&findings_of(&payload));
    assert_eq!(finding["on_main"], serde_json::json!(true), "{finding:#}");
}

// ---- GraphQL: a field the PR deletes from a printed schema --------------

/// A fresh git repo holding a copy of `tests/fixtures/<name>`.
fn plain_fixture_repo(root: &Path, name: &str) -> PathBuf {
    let src = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(name);
    let repo = unlinked(root).join(name);
    copy_dir(&src, &repo);
    git(&repo, &["init", "-q"]);
    commit(&repo, "init");
    repo
}

/// The PR result of `graphql-printed-removal` after `change`, against the
/// index of its base commit. A code-first server prints its schema to a file
/// named in `graphqlSchemas`; the client selects `Parcel.etaDays`.
async fn printed_schema_pr_payload(
    base_change: impl Fn(&Path),
    change: impl Fn(&Path),
) -> serde_json::Value {
    seed_env();
    let tmp = tempfile::tempdir().unwrap();
    let repo = plain_fixture_repo(tmp.path(), "graphql-printed-removal");
    base_change(&repo);
    commit(&repo, "main: edit");
    let _cassettes = Cassettes::from(&repo.join("__llm__"));
    let store = Store::default();
    scan(&store, &repo).await;
    let base = head(&repo);
    git(&repo, &["checkout", "-q", "-b", "pr"]);
    change(&repo);
    commit(&repo, "pr: edit");
    event_with_base(tmp.path(), &base);
    pr_payload(&store, &repo).await
}

/// The PR deletes `Parcel.etaDays` from the code and from its printed copy.
fn delete_eta_days(repo: &Path) {
    edit(
        repo,
        "apps/api/src/server.ts",
        &[("    etaDays: { type: GraphQLInt },\n", "")],
    );
    edit(
        repo,
        "apps/api/dist/schema.graphql",
        &[("  etaDays: Int\n", "")],
    );
    edit(
        repo,
        "__llm__/analyze-file/server.json",
        &[
            ("\"resolver_line\": 44", "\"resolver_line\": 43"),
            ("\"resolver_line\": 49", "\"resolver_line\": 48"),
        ],
    );
}

/// The PR retypes `Parcel.etaDays` from an integer to a string scalar in the
/// code and in its printed copy.
fn retype_eta_days(repo: &Path) {
    edit(
        repo,
        "apps/api/src/server.ts",
        &[(
            "    etaDays: { type: GraphQLInt },\n",
            "    etaDays: { type: GraphQLString },\n",
        )],
    );
    edit(
        repo,
        "apps/api/dist/schema.graphql",
        &[("  etaDays: Int\n", "  etaDays: String\n")],
    );
}

/// The generated module the client imports its document from is not in the
/// tree, so the call is untyped on main and on the PR (carrick#4642).
fn drop_generated_documents(repo: &Path) {
    std::fs::remove_file(repo.join("apps/web/src/generated/graphql.ts")).unwrap();
}

/// The break at an untyped client that the selection read decided from the
/// PR's own diff of the printed schema: main declared the field, so the PR
/// introduced it, whatever main's type check could judge (carrick#4670).
fn assert_introduced_by_the_pr(payload: &serde_json::Value) {
    let finding = parcel_page_finding(payload).unwrap_or_else(|| {
        panic!(
            "no type_mismatch at the client: {:#?}",
            findings_of(payload)
        )
    });
    assert_eq!(finding["verdict_state"], "resolved", "{finding:#}");
    assert_eq!(finding["edge_source"], "fact", "{finding:#}");
    assert!(finding.get("on_main_unknown").is_none(), "{finding:#}");
    assert_eq!(finding["on_main"], false, "{finding:#}");
    assert_eq!(finding["break"], "certain", "{finding:#}");
    assert!(finding.get("break_reason").is_none(), "{finding:#}");
}

/// The client's document comes from a generated module the tree does not
/// hold, so main's side cannot type the call; the base copy of the printed
/// schema declared the field the PR deletes, so the break is the PR's.
#[tokio::test]
async fn a_field_the_pr_deletes_from_a_printed_schema_is_introduced_at_an_untyped_client() {
    let _serial = SERIAL.lock().await;
    let payload = printed_schema_pr_payload(drop_generated_documents, delete_eta_days).await;
    assert_introduced_by_the_pr(&payload);
}

/// The retype twin: the base copy typed the selected field as the client
/// reads it, so the retype is the PR's.
#[tokio::test]
async fn a_selected_field_the_pr_retypes_in_a_printed_schema_is_introduced_at_an_untyped_client() {
    let _serial = SERIAL.lock().await;
    let payload = printed_schema_pr_payload(drop_generated_documents, retype_eta_days).await;
    assert_introduced_by_the_pr(&payload);
}

fn parcel_page_finding(payload: &serde_json::Value) -> Option<serde_json::Value> {
    findings_of(payload).into_iter().find(|f| {
        f["kind"] == "type_mismatch"
            && f["call_sites"][0]
                .as_str()
                .is_some_and(|site| site.starts_with("apps/web/src/pages/ParcelPage.tsx"))
    })
}

/// The code and its printed copy both drop `Parcel.etaDays`; the client, which
/// the PR leaves alone, still selects it. The printed copy may be stale, but
/// the PR's own diff of it removes the field, so the run states the break.
#[tokio::test]
async fn a_field_the_pr_deletes_from_a_printed_schema_breaks_the_client_that_selects_it() {
    let _serial = SERIAL.lock().await;
    let payload = printed_schema_pr_payload(|_| {}, delete_eta_days).await;
    let finding = parcel_page_finding(&payload).unwrap_or_else(|| {
        panic!(
            "no type_mismatch at the client: {:#?}",
            findings_of(&payload)
        )
    });
    assert_eq!(finding["on_main"], false, "{finding:#}");
    assert_eq!(finding["verdict_state"], "resolved", "{finding:#}");
}

/// A printed copy that already lacked the field on the base stays a doubt
/// when the PR edits the file for another reason (carrick#3201).
#[tokio::test]
async fn a_printed_schema_that_already_lacked_the_field_stays_unverifiable() {
    let _serial = SERIAL.lock().await;
    let payload = printed_schema_pr_payload(
        |repo| {
            edit(
                repo,
                "apps/api/dist/schema.graphql",
                &[("  etaDays: Int\n", "")],
            )
        },
        |repo| {
            edit(
                repo,
                "apps/api/dist/schema.graphql",
                &[(
                    "type Depot {",
                    "type Aside {\n  note: String\n}\n\ntype Depot {",
                )],
            )
        },
    )
    .await;
    assert!(
        parcel_page_finding(&payload).is_none(),
        "{:#?}",
        findings_of(&payload)
    );
}

/// Two schemas could serve the client: the PR removes the field from one, and
/// the doubt stays, since the other may still serve it.
#[tokio::test]
async fn a_field_deleted_from_one_of_two_served_schemas_stays_unverifiable() {
    let _serial = SERIAL.lock().await;
    let payload = printed_schema_pr_payload(
        |repo| {
            std::fs::write(
                repo.join("apps/api/dist/schema-ops.graphql"),
                "type Query {\n  ping: String\n}\n",
            )
            .unwrap();
            edit(
                repo,
                "carrick.json",
                &[(
                    "\"graphqlSchemas\": [\"apps/api/dist/schema.graphql\"]",
                    "\"graphqlSchemas\": [\"apps/api/dist/schema.graphql\", \"apps/api/dist/schema-ops.graphql\"]",
                )],
            );
        },
        delete_eta_days,
    )
    .await;
    assert!(
        parcel_page_finding(&payload).is_none(),
        "{:#?}",
        findings_of(&payload)
    );
}

// ---- GraphQL: a selected field whose type the PR changes in a printed schema

/// The code and its printed copy both retype `Parcel.etaDays` from an integer
/// to a string scalar; the record the resolver returns is untouched, so the
/// type check still reads the pair compatible. The client, which the PR leaves
/// alone, selects the field and reads a number.
#[tokio::test]
async fn a_selected_field_the_pr_retypes_in_a_printed_schema_breaks_the_client() {
    let _serial = SERIAL.lock().await;
    let payload = printed_schema_pr_payload(|_| {}, retype_eta_days).await;
    let finding = parcel_page_finding(&payload).unwrap_or_else(|| {
        panic!(
            "no type_mismatch at the client: {:#?}",
            findings_of(&payload)
        )
    });
    assert_eq!(finding["on_main"], false, "{finding:#}");
    assert_eq!(finding["verdict_state"], "resolved", "{finding:#}");
}

/// Adding `!` to a selected field never breaks a client.
#[tokio::test]
async fn a_selected_field_the_pr_makes_non_null_in_a_printed_schema_is_no_finding() {
    let _serial = SERIAL.lock().await;
    let payload = printed_schema_pr_payload(
        |_| {},
        |repo| {
            edit(
                repo,
                "apps/api/dist/schema.graphql",
                &[("  etaDays: Int\n", "  etaDays: Int!\n")],
            )
        },
    )
    .await;
    assert!(
        parcel_page_finding(&payload).is_none(),
        "{:#?}",
        findings_of(&payload)
    );
}

/// A PR that edits the printed file without retyping a field the client
/// selects (it adds an unselected field) is no finding.
#[tokio::test]
async fn a_printed_schema_the_pr_edits_without_retyping_a_selected_field_is_no_finding() {
    let _serial = SERIAL.lock().await;
    let payload = printed_schema_pr_payload(
        |_| {},
        |repo| {
            edit(
                repo,
                "apps/api/dist/schema.graphql",
                &[("  etaDays: Int\n", "  etaDays: Int\n  note: String\n")],
            )
        },
    )
    .await;
    assert!(
        parcel_page_finding(&payload).is_none(),
        "{:#?}",
        findings_of(&payload)
    );
}

/// Two schemas could serve the client: the PR retypes the field in one, and
/// the other may still serve it as before, so there is no finding.
#[tokio::test]
async fn a_field_retyped_in_one_of_two_served_schemas_is_no_finding() {
    let _serial = SERIAL.lock().await;
    let payload = printed_schema_pr_payload(
        |repo| {
            std::fs::write(
                repo.join("apps/api/dist/schema-ops.graphql"),
                "type Query {\n  ping: String\n}\n",
            )
            .unwrap();
            edit(
                repo,
                "carrick.json",
                &[(
                    "\"graphqlSchemas\": [\"apps/api/dist/schema.graphql\"]",
                    "\"graphqlSchemas\": [\"apps/api/dist/schema.graphql\", \"apps/api/dist/schema-ops.graphql\"]",
                )],
            );
        },
        retype_eta_days,
    )
    .await;
    assert!(
        parcel_page_finding(&payload).is_none(),
        "{:#?}",
        findings_of(&payload)
    );
}

/// A broker send whose claim states no scope (the name crosses services)
/// types its payload at its request slot: main's blob for the sender holds
/// the consumer entry, so the judge has a side to compare with the worker's.
#[tokio::test]
async fn jobs_sender_main_types_the_send_payload_at_its_request_slot() {
    let _serial = SERIAL.lock().await;
    let main = main_snapshot().await;
    let sender = main
        .jobs_rows
        .iter()
        .find(|row| {
            row.calls
                .iter()
                .any(|call| call.file_path.to_string_lossy().ends_with("src/mail.ts:10"))
        })
        .unwrap_or_else(|| panic!("no stored row for the sender"));
    let manifest = serde_json::to_value(&sender.type_manifest).unwrap();
    let entry = manifest
        .as_array()
        .unwrap_or_else(|| panic!("the sender's blob has no type manifest: {manifest:#}"))
        .iter()
        .find(|entry| entry["topic"] == "welcome-mail" && entry["role"] == "consumer")
        .unwrap_or_else(|| panic!("no consumer entry for the send: {manifest:#}"));
    assert_eq!(entry["file_path"], "src/mail.ts", "{entry:#}");
    assert_eq!(entry["line_number"], 10, "{entry:#}");
    assert_ne!(entry["type_state"], "unknown", "{entry:#}");
    assert!(
        entry["expanded_definition"]
            .as_str()
            .is_some_and(|text| text.contains("userId") && text.contains("locale")),
        "{entry:#}"
    );
}

// ---- Main's index behind the PR's base (F1) -----------------------------

/// Main changed `ops` after its index, and the PR breaks `web`'s read of
/// `api`'s response. Neither side of the break reads anything main changed,
/// so main's copy of both is main at the base and the break is the PR's.
/// A whole-tree judge called the copy stale and posted it as not compared.
#[tokio::test]
async fn seed_http_break_main_moved_elsewhere() {
    let _serial = SERIAL.lock().await;
    let payload = manifest_seed_payload("http-break-main-moved-elsewhere").await;
    let finding = seed_finding(
        &payload,
        "type_mismatch",
        "GET",
        "/api/v1/vehicles/:vehicleId",
        Some("web/src/mileage.ts:4"),
    );
    assert_eq!(finding["on_main"], false, "{finding:#}");
    assert_eq!(
        payload["baseline"]["copy"], "stale",
        "{:#}",
        payload["baseline"]
    );
}

/// A PR that types only what its change reaches, in a partly reached
/// service (carrick#3105). The edit adds a field to the client's `Vehicle`;
/// `mileage.ts`, unchanged, reads the client's return and so expects the
/// field too: its alias is reached through the import and retyped, and the
/// break posts at that call. `live.ts` and `trips.ts` are unreached: their
/// requests are not sent, main's types stand in for them, and the PR result
/// equals the one with the decision off (every alias typed).
#[tokio::test]
async fn seed_http_caller_type_moved_through_its_client() {
    let _serial = SERIAL.lock().await;
    let dump = tempfile::tempdir().unwrap();
    let _dump = EnvVar::set("CARRICK_TYPE_REACH_DUMP", &dump.path().to_string_lossy());
    // The decision-off arm runs too, and the two results must be equal.
    let _pair = EnvVar::set("CARRICK_PR_SEED_REACH_ALL", "1");
    let payload = manifest_seed_payload("http-caller-type-moved-through-its-client").await;
    let finding = seed_finding(
        &payload,
        "type_mismatch",
        "GET",
        "/api/v1/vehicles/:vehicleId",
        Some("web/src/mileage.ts:4"),
    );
    assert_eq!(finding["on_main"], false, "{finding:#}");

    let file = dump.path().join("web.json");
    let web: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(&file)
            .unwrap_or_else(|e| panic!("no dump at {}: {e}", file.display())),
    )
    .unwrap();
    let decided = &web["decided"];
    assert_eq!(decided["decision"], "partial", "{web:#}");
    let set = |field: &str| -> BTreeSet<String> {
        decided[field]
            .as_array()
            .unwrap()
            .iter()
            .map(|alias| alias.as_str().unwrap().to_string())
            .collect()
    };
    let (reached, unreached) = (set("reached"), set("unreached"));
    // The caller in the unchanged file is reached, through its import.
    let at_mileage: Vec<&serde_json::Value> = decided["aliases"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|alias| {
            alias["key_files"]
                .as_array()
                .unwrap()
                .iter()
                .any(|file| file == "src/mileage.ts" || file == "web/src/mileage.ts")
        })
        .collect();
    assert!(!at_mileage.is_empty(), "{web:#}");
    assert!(
        at_mileage.iter().all(|alias| alias["reached"] == true),
        "{web:#}"
    );
    assert!(!unreached.is_empty(), "{web:#}");
    // Only reached aliases were asked; main's types stand in for the rest.
    let typed = &web["typed_reached_only"];
    assert_eq!(typed["carried"], unreached.len(), "{web:#}");
    let sent: BTreeSet<String> = typed["sent"]
        .as_array()
        .unwrap_or_else(|| panic!("the stage typed the whole service: {web:#}"))
        .iter()
        .map(|alias| alias.as_str().unwrap().to_string())
        .collect();
    assert!(!sent.is_empty(), "{web:#}");
    for alias in &sent {
        let base = alias
            .strip_suffix("_Unwidened")
            .or_else(|| alias.strip_suffix("_ModeOther"))
            .or_else(|| {
                alias
                    .rsplit_once("_Mode")
                    .filter(|(_, hash)| hash.len() == 16)
                    .map(|(base, _)| base)
            })
            .unwrap_or(alias);
        assert!(!unreached.contains(base), "{alias} was sent: {web:#}");
    }
    assert!(reached.iter().any(|alias| sent.contains(alias)), "{web:#}");
}

/// The same PR when main's stub cannot stand in (the merge refuses): the
/// service is typed whole in the same run, and the result is the same.
#[tokio::test]
async fn a_refused_stub_merge_types_the_service_whole() {
    let _serial = SERIAL.lock().await;
    let name = "http-caller-type-moved-through-its-client";
    let dump = tempfile::tempdir().unwrap();
    let _dump = EnvVar::set("CARRICK_TYPE_REACH_DUMP", &dump.path().to_string_lossy());
    let off = {
        let _off = EnvVar::set("CARRICK_TYPE_REACH", "off");
        seed_payload_with("fleet-desk", |dir| apply_seed(dir, name), false).await
    };
    carrick::engine::inject_stub_merge_refusal();
    let on = seed_payload_with("fleet-desk", |dir| apply_seed(dir, name), false).await;
    assert_eq!(on, off, "the fallback to whole moved the PR result");
    let web: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(dump.path().join("web.json")).unwrap())
            .unwrap();
    assert_eq!(web["decided"]["decision"], "partial", "{web:#}");
    assert!(web.get("typed_reached_only").is_none(), "{web:#}");
    seed_finding(
        &on,
        "type_mismatch",
        "GET",
        "/api/v1/vehicles/:vehicleId",
        Some("web/src/mileage.ts:4"),
    );
}

/// The same for a sender `web` renamed: `api`'s listener lost the sender
/// main paired it with, and main's move in `ops` leaves both comparable.
#[tokio::test]
async fn seed_socket_sender_renamed_main_moved_elsewhere() {
    let _serial = SERIAL.lock().await;
    let payload = manifest_seed_payload("socket-sender-renamed-main-moved-elsewhere").await;
    let row = lost_pairing_row(
        &payload,
        "orphaned_endpoint",
        "CLIENT->SERVER",
        "vehicle:update",
    );
    assert_eq!(row["on_main"], false, "{row:#}");
    assert_eq!(row["removed"]["service"], "web", "{row:#}");
}

/// F1-T2: main moved `ops` after its index and the PR edits only `web`. The
/// PR run, `--changed-only` as the runner scans it, reads `web` again and
/// carries `api` and `ops` at main's copy: re-reading `ops` would show main's
/// commit, not the PR's. `web`'s new break with `api` names no service main
/// moved, so it is compared with main and is the PR's.
#[tokio::test]
async fn a_pr_re_reads_only_what_it_changed_when_main_moved_another_service() {
    let _serial = SERIAL.lock().await;
    main_snapshot().await;
    let _changed_only = ChangedOnly::on();
    let (analysed, carried) = carrick::change_scope::planned_services();
    let payload = seed_payload_moved(
        "fleet-desk",
        &|dir| apply_main_moves(dir, "http-break-main-moved-elsewhere"),
        |dir| {
            edit(
                dir,
                "web/src/vehicles-client.ts",
                &[("mileage: number;", "odometer: number;")],
            );
            edit(
                dir,
                "web/src/mileage.ts",
                &[("return vehicle.mileage;", "return vehicle.odometer;")],
            );
        },
        false,
    )
    .await;
    assert_eq!(
        carrick::change_scope::planned_services(),
        (analysed + 1, carried + 2),
        "one service analysed (web), two carried (api, ops)"
    );
    let finding = seed_finding(
        &payload,
        "type_mismatch",
        "GET",
        "/api/v1/vehicles/:vehicleId",
        Some("web/src/mileage.ts:4"),
    );
    assert_eq!(finding["on_main"], false, "{finding:#}");
}

/// F1-T2: main changed `api`'s response after its index and the PR updates
/// `web` to it. `api` is carried at main's copy, which is not main at the
/// PR's base, so the finding the stale copy makes is not compared with main:
/// comparing it would charge the PR with main's own change.
#[tokio::test]
async fn a_service_main_moved_is_carried_and_never_compared() {
    let _serial = SERIAL.lock().await;
    main_snapshot().await;
    let _changed_only = ChangedOnly::on();
    let name = "http-follows-main-contract-change";
    let (analysed, carried) = carrick::change_scope::planned_services();
    let payload = seed_payload_moved(
        "fleet-desk",
        &|dir| apply_main_moves(dir, name),
        |dir| apply_seed(dir, name),
        false,
    )
    .await;
    assert_eq!(
        carrick::change_scope::planned_services(),
        (analysed + 1, carried + 2),
        "one service analysed (web), two carried (api, ops)"
    );
    let findings = findings_of(&payload);
    assert!(
        findings
            .iter()
            .all(|f| f.get("on_main") != Some(&serde_json::json!(false))),
        "no finding is the PR's: {findings:#?}"
    );
    // The carried copy of `api` still returns `mileage`, so `web`'s call
    // makes a finding; it names `api`, which main moved.
    let finding = seed_finding(
        &payload,
        "type_mismatch",
        "GET",
        "/api/v1/vehicles/:vehicleId",
        Some("web/src/mileage.ts:4"),
    );
    assert_eq!(
        finding["on_main_unknown"], "main_index_stale",
        "{finding:#}"
    );
}

/// F1-T2 guard: main renamed a field of `api`'s response after its index,
/// and the PR updates `web` to the new name. Correct: nothing to flag.
#[tokio::test]
async fn seed_http_follows_main_contract_change() {
    let _serial = SERIAL.lock().await;
    let payload = manifest_seed_payload("http-follows-main-contract-change").await;
    assert_no_pr_finding(&payload);
}

/// F1-T2 guard: main added a field to `api`'s printed schema after its index,
/// and `web`'s document selects it. Correct: nothing to flag.
#[tokio::test]
async fn seed_graphql_selects_field_main_added() {
    let _serial = SERIAL.lock().await;
    let payload = manifest_seed_payload("graphql-selects-field-main-added").await;
    assert_no_pr_finding(&payload);
}

/// F1-T2 guard: main added a procedure to `api`'s router after its index,
/// and `web` calls it. Correct: nothing to flag.
#[tokio::test]
async fn seed_rpc_calls_procedure_main_added() {
    let _serial = SERIAL.lock().await;
    let payload = manifest_seed_payload("rpc-calls-procedure-main-added").await;
    assert_no_pr_finding(&payload);
}

/// F1-T2 review, socket: main renamed `api`'s listener after its index and
/// the PR renames `web`'s emit to match. `api` is carried at main's copy and
/// still listens at the old name; the orphan that makes is the stale copy's,
/// and the removed sender names `web`, which the PR did read.
#[tokio::test]
async fn seed_socket_follows_main_listener_rename() {
    let _serial = SERIAL.lock().await;
    let payload = manifest_seed_payload("socket-follows-main-listener-rename").await;
    assert_no_pr_finding(&payload);
}

/// F1-T2 review, HTTP: main moved `web`'s call to a new version after its
/// index and the PR deletes the old route. `web` is carried at main's copy
/// and still calls the old path; the missing endpoint that makes is the
/// stale copy's, though the removed route names `api`, which the PR read.
#[tokio::test]
async fn seed_http_route_removed_after_main_moved_its_caller() {
    let _serial = SERIAL.lock().await;
    let payload = manifest_seed_payload("http-route-removed-after-main-moved-its-caller").await;
    assert_no_pr_finding(&payload);
}

/// No finding of the payload is marked as the PR's own (`on_main: false`).
fn assert_no_pr_finding(payload: &serde_json::Value) {
    let findings = findings_of(payload);
    assert!(
        findings
            .iter()
            .all(|f| f.get("on_main") != Some(&serde_json::json!(false))),
        "no finding is the PR's: {findings:#?}"
    );
}

/// F1-D15: main added a route to `ops` after its index whose path also
/// matches `web`'s call to `api`. This run reads `ops` again and states an
/// operation its copy lacks, so `web`'s call may pair with another producer
/// than main's: no finding is compared, though neither side of the break is
/// stale.
#[tokio::test]
async fn a_stale_service_whose_operations_moved_leaves_every_finding_uncompared() {
    let _serial = SERIAL.lock().await;
    let name = "http-break-main-moved-elsewhere";
    let main_moves = |dir: &Path| {
        let route = dir.join("ops/app/routes/api.v1.vehicles.$vehicleId.ts");
        std::fs::create_dir_all(route.parent().unwrap()).unwrap();
        std::fs::write(
            route,
            "export async function loader({\n  params,\n}: {\n  params: { vehicleId: string };\n}): Promise<{ id: string }> {\n  return { id: String(params.vehicleId) };\n}\n",
        )
        .unwrap();
    };
    let payload = seed_payload_moved(
        "fleet-desk",
        &main_moves,
        |dir| apply_seed(dir, name),
        false,
    )
    .await;
    let findings = findings_of(&payload);
    assert!(
        findings
            .iter()
            .all(|f| f.get("on_main") != Some(&serde_json::json!(false))),
        "no finding is the PR's: {findings:#?}"
    );
    let finding = seed_finding(
        &payload,
        "type_mismatch",
        "GET",
        "/api/v1/vehicles/:vehicleId",
        Some("web/src/mileage.ts:4"),
    );
    assert_eq!(
        finding["on_main_unknown"], "main_index_stale",
        "{finding:#}"
    );
}
