//! carrick#2618 slice 3: the scan reads the services a service calls into.
//!
//! The fixture (`tests/fixtures/discovery-siblings/repo/`) has an `app`
//! service that never calls `fetch` itself and a `client` service whose
//! functions do. Scanned as the Action scans it (`carrick .` from the repo
//! root) with the compiler rows and site questions on, models mocked, and
//! the store's label for the default library's `fetch` from the cassette,
//! the app states the requests the client's code makes, at the app's own
//! calls. Its `README.md` is the answer key.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn copy_dir(src: &Path, dst: &Path) {
    fs::create_dir_all(dst).unwrap();
    for entry in fs::read_dir(src).unwrap() {
        let entry = entry.unwrap();
        let path = entry.path();
        let target = dst.join(entry.file_name());
        if path.is_dir() {
            copy_dir(&path, &target);
        } else {
            fs::copy(&path, &target).unwrap();
        }
    }
}

fn run_git(dir: &Path, args: &[&str]) {
    let status = Command::new("git")
        .args(args)
        .current_dir(dir)
        .env("GIT_AUTHOR_NAME", "t")
        .env("GIT_AUTHOR_EMAIL", "t@t")
        .env("GIT_COMMITTER_NAME", "t")
        .env("GIT_COMMITTER_EMAIL", "t@t")
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .env_remove("GIT_INDEX_FILE")
        .status()
        .expect("git failed to spawn");
    assert!(status.success(), "git {args:?} failed");
}

fn sidecar_built() -> bool {
    let script = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src/sidecar/dist/src/index.js");
    if !script.exists() {
        assert!(
            std::env::var("CI").is_err(),
            "the built sidecar is missing in CI"
        );
        eprintln!("Skipping: the built sidecar is missing");
        return false;
    }
    true
}

/// A committed copy of the fixture's repo under `tmp`.
fn committed_copy(tmp: &Path) -> PathBuf {
    committed_copy_of(tmp, "discovery-siblings", |_| {})
}

/// A committed copy of `fixture`'s repo under `tmp`, `edit`ed before the
/// commit.
fn committed_copy_of(tmp: &Path, fixture: &str, edit: impl FnOnce(&Path)) -> PathBuf {
    let repo = tmp.join("sibling-sites");
    copy_dir(
        &PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(format!("tests/fixtures/{fixture}/repo")),
        &repo,
    );
    edit(&repo);
    run_git(&repo, &["init", "-q"]);
    run_git(&repo, &["add", "-A", "-f"]);
    run_git(&repo, &["commit", "-q", "-m", "init"]);
    repo
}

/// One scan of `repo` as the Action runs it, into `store`, with `flags`; the
/// stored blob of each service by name. A store shared by two scans lets the
/// second read the first's generation, so `isolated` is off for those.
fn scan(
    repo: &Path,
    store: &Path,
    flags: &[&str],
    isolated: bool,
) -> Vec<(String, serde_json::Value)> {
    scan_with(repo, store, flags, isolated, &[]).0
}

/// [`scan`] with `env` set too; the blobs and what the scan printed.
fn scan_with(
    repo: &Path,
    store: &Path,
    flags: &[&str],
    isolated: bool,
    env: &[(&str, &str)],
) -> (Vec<(String, serde_json::Value)>, String) {
    let cache = tempfile::tempdir().unwrap();
    let home = tempfile::tempdir().unwrap();
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_carrick"));
    cmd.arg(".")
        .args(["--repo", "fixture/siblings"])
        .args(flags)
        .current_dir(repo)
        .env("HOME", home.path())
        .env("CARRICK_LOCAL_STORAGE_DIR", store)
        .env("CARRICK_CACHE_DIR", cache.path())
        .env("CARRICK_MOCK_ALL", "1")
        .env(
            "CARRICK_MOCK_FIXTURE_DIR",
            format!("{}/", repo.join("__llm__").display()),
        )
        .env("CARRICK_SKIP_INTENTS", "1")
        .env("CARRICK_ALLOW_UNPREPARED", "1")
        .env("CARRICK_NO_UPDATE_CHECK", "1")
        .env(
            "CARRICK_SIDECAR_DIR",
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src/sidecar"),
        );
    if isolated {
        cmd.env("CARRICK_LOCAL_STORAGE_ISOLATE", "1");
    } else {
        cmd.env_remove("CARRICK_LOCAL_STORAGE_ISOLATE");
    }
    for var in [
        "GITHUB_REPOSITORY",
        "GITHUB_REF",
        "GITHUB_EVENT_NAME",
        "GITHUB_SHA",
        "GITHUB_RUN_ID",
        "GITHUB_ACTIONS",
        "GITHUB_WORKSPACE",
        "CI",
        "CARRICK_NO_MODEL",
        "CARRICK_ALLOW_MISSING_TYPES",
        "CARRICK_OUTPUT_JSON",
        "CARRICK_SERVICE_CONCURRENCY",
        "RUST_LOG",
    ] {
        cmd.env_remove(var);
    }
    cmd.envs(env.iter().copied());
    let output = cmd.output().expect("spawn carrick");
    let printed = format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(output.status.success(), "scan exited non-zero:\n{printed}");
    (blobs(store), printed)
}

/// No width asked for, and two services at once: the gate holds whichever
/// order the walks end in (carrick#3085).
const WIDTHS: [&[(&str, &str)]; 2] = [&[], &[("CARRICK_SERVICE_CONCURRENCY", "2")]];

fn blobs(store: &Path) -> Vec<(String, serde_json::Value)> {
    let mut blobs: Vec<(String, serde_json::Value)> = fs::read_dir(store)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "json"))
        .filter_map(|path| {
            let blob: serde_json::Value =
                serde_json::from_str(&fs::read_to_string(path).unwrap()).ok()?;
            let service = blob["service_name"].as_str()?.to_string();
            Some((service, blob))
        })
        .collect();
    blobs.sort_by(|a, b| a.0.cmp(&b.0));
    blobs
}

fn blob_of<'a>(blobs: &'a [(String, serde_json::Value)], service: &str) -> &'a serde_json::Value {
    &blobs
        .iter()
        .find(|(name, _)| name == service)
        .unwrap_or_else(|| panic!("no blob for {service}"))
        .1
}

/// Each call row of a blob as `file:line METHOD path`.
fn call_rows(blob: &serde_json::Value) -> Vec<String> {
    let mut rows: Vec<String> = blob["calls"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|call| {
            format!(
                "{} {} {}",
                call["file_path"].as_str().unwrap_or_default(),
                call["key"]["method"].as_str().unwrap_or_default(),
                call["key"]["path"].as_str().unwrap_or_default(),
            )
        })
        .collect();
    rows.sort();
    rows
}

/// What the app states at its own calls into the client (the answer key's
/// lines 5, 9 and 14 of `main.ts`).
const APP_ROWS: [&str; 3] = [
    "services/app/src/main.ts:14 DELETE /v1/api/items/:id",
    "services/app/src/main.ts:5 GET /v1/api/items/:id",
    "services/app/src/main.ts:9 POST /v1/api/events",
];

fn assert_app_rows(blobs: &[(String, serde_json::Value)]) {
    let app = call_rows(blob_of(blobs, "app"));
    assert_eq!(app, APP_ROWS, "the app states the client's requests");
    // The graph the cross-service pass reads holds the same rows, with no
    // old-path row the facts replaced left beside them (carrick#3283).
    let mut graph: Vec<String> = blob_of(blobs, "app")["mount_graph"]["data_calls"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|call| {
            format!(
                "{} {} {}",
                call["file_location"].as_str().unwrap_or_default(),
                call["method"].as_str().unwrap_or_default(),
                call["canonical_path"].as_str().unwrap_or_default(),
            )
        })
        .collect();
    graph.sort();
    assert_eq!(graph, APP_ROWS, "the graph holds the facts only");
    // A run states a request only at a call of its own service's files.
    let client = call_rows(blob_of(blobs, "client"));
    assert!(
        client.iter().all(|row| row.starts_with("packages/client/")),
        "{client:#?}"
    );
}

#[test]
fn a_service_states_the_requests_a_sibling_s_code_makes_at_its_own_calls() {
    if !sidecar_built() {
        return;
    }
    for env in WIDTHS {
        let tmp = tempfile::tempdir().unwrap();
        let repo = committed_copy(tmp.path());
        let store = tempfile::tempdir().unwrap();
        let (blobs, _) = scan_with(&repo, store.path(), &[], true, env);
        assert_app_rows(&blobs);
    }
}

/// carrick#3085, the closure: the app's rows reach the client, so the app's
/// analysis waits for the client's walk, at any width. A scan of a change
/// to the app alone, with no rows kept for the client, walks the carried
/// client on demand, once, for the app.
#[test]
fn an_analysis_waits_for_the_walk_of_the_sibling_its_rows_reach() {
    if !sidecar_built() {
        return;
    }
    let said =
        |printed: &str, needle: &str| printed.lines().filter(|line| line.contains(needle)).count();
    for env in WIDTHS {
        let tmp = tempfile::tempdir().unwrap();
        let repo = committed_copy(tmp.path());
        let store = tempfile::tempdir().unwrap();
        let env: Vec<(&str, &str)> = env.iter().copied().chain([("RUST_LOG", "info")]).collect();
        let (full, printed) = scan_with(&repo, store.path(), &[], false, &env);
        assert_app_rows(&full);
        assert_eq!(
            said(&printed, "Analysis of app reads the walks of: client"),
            1,
            "{env:?}:\n{printed}"
        );
        assert_eq!(said(&printed, "Analysis of client reads"), 0, "{printed}");
        let client_walked = printed
            .lines()
            .position(|line| line.contains("Walk client ended: "))
            .expect("the client was walked");
        let app_analysed = printed
            .lines()
            .position(|line| line.contains("Analyzing service app "))
            .expect("the app was analysed");
        assert!(client_walked < app_analysed, "{printed}");

        fs::remove_file(kept_client_rows(store.path())).unwrap();
        change_the_app(&repo);
        let (scoped, printed) = scan_with(&repo, store.path(), &["--changed-only"], false, &env);
        assert_app_rows(&scoped);
        assert_eq!(
            said(&printed, "Walked carried service client for app in "),
            1,
            "{env:?}:\n{printed}"
        );
        assert_eq!(said(&printed, "Walk client started: "), 1, "{printed}");
    }
}

/// carrick#3083: a walked service states what its compiler walk held.
#[test]
fn a_walked_service_stores_its_walk_s_memory_peak() {
    if !sidecar_built() {
        return;
    }
    let tmp = tempfile::tempdir().unwrap();
    let repo = committed_copy(tmp.path());
    let store = tempfile::tempdir().unwrap();
    let blobs = scan(&repo, store.path(), &[], false);
    for service in ["app", "client"] {
        let peaks = &blob_of(&blobs, service)["memory_peaks"];
        assert!(
            peaks["walk_mb"].as_u64().unwrap_or(0) > 0,
            "{service}: no walk peak: {peaks}"
        );
    }
}

/// A scan of a change to the consumer alone carries the client, walks it for
/// the app's calls, and states the same rows as a full scan.
#[test]
fn a_changed_only_scan_reads_a_carried_sibling_for_the_same_rows() {
    if !sidecar_built() {
        return;
    }
    for env in WIDTHS {
        let tmp = tempfile::tempdir().unwrap();
        let repo = committed_copy(tmp.path());
        let store = tempfile::tempdir().unwrap();
        let (full, _) = scan_with(&repo, store.path(), &[], false, env);
        assert_app_rows(&full);
        let before = blob_of(&full, "client")["commit_hash"].clone();
        // A change to the app alone, after every line the rows sit on.
        let main = repo.join("services/app/src/main.ts");
        let mut text = fs::read_to_string(&main).unwrap();
        text.push_str("\nexport function more(): number {\n  return 1;\n}\n");
        fs::write(&main, text).unwrap();
        run_git(&repo, &["add", "-A"]);
        run_git(&repo, &["commit", "-q", "-m", "app only"]);
        let (scoped, _) = scan_with(&repo, store.path(), &["--changed-only"], false, env);
        assert_eq!(
            blob_of(&scoped, "client")["commit_hash"],
            before,
            "the client is carried"
        );
        assert_ne!(
            blob_of(&scoped, "app")["commit_hash"],
            blob_of(&full, "app")["commit_hash"],
            "the app is analysed"
        );
        assert_app_rows(&scoped);
    }
}

/// The client's kept rows file in `store`, and its record of what it was
/// walked from.
fn kept_client_rows(store: &Path) -> PathBuf {
    fs::read_dir(store.join("positions"))
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .find(|path| path.to_string_lossy().ends_with("__client.jsonl.gz"))
        .expect("the full scan kept the client's rows")
}

/// A file's identity and write time: changed by every walk, which removes the
/// rows file and renames a new one in.
fn identity(path: &Path) -> (u64, std::time::SystemTime) {
    use std::os::unix::fs::MetadataExt;
    let meta = fs::metadata(path).unwrap();
    (meta.ino(), meta.modified().unwrap())
}

fn unzipped(path: &Path) -> String {
    use std::io::Read;
    let mut text = String::new();
    flate2::read::GzDecoder::new(fs::File::open(path).unwrap())
        .read_to_string(&mut text)
        .unwrap();
    text
}

fn zip_to(path: &Path, text: &str) {
    use std::io::Write;
    let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
    gz.write_all(text.as_bytes()).unwrap();
    fs::write(path, gz.finish().unwrap()).unwrap();
}

/// A change to the app alone, committed after every line the rows sit on.
fn change_the_app(repo: &Path) {
    let main = repo.join("services/app/src/main.ts");
    let mut text = fs::read_to_string(&main).unwrap();
    text.push_str("\nexport function more(): number {\n  return 1;\n}\n");
    fs::write(&main, text).unwrap();
    run_git(repo, &["add", "-A"]);
    run_git(repo, &["commit", "-q", "-m", "app only"]);
}

/// carrick#3027: a pass that carries the client uses the rows the last pass
/// kept for it, instead of walking it again, and states the same rows.
#[test]
fn a_carried_service_s_kept_rows_are_used_not_walked() {
    if !sidecar_built() {
        return;
    }
    let tmp = tempfile::tempdir().unwrap();
    let repo = committed_copy(tmp.path());
    let store = tempfile::tempdir().unwrap();
    scan(&repo, store.path(), &[], false);
    let kept = kept_client_rows(store.path());
    let before = identity(&kept);
    change_the_app(&repo);
    let scoped = scan(&repo, store.path(), &["--changed-only"], false);
    assert_eq!(
        identity(&kept),
        before,
        "the client's rows file was not walked again"
    );
    assert_app_rows(&scoped);
}

/// carrick#3027: kept rows whose file no longer hashes as they say are
/// walked again, though change_scope still carries the service.
#[test]
fn a_kept_rows_file_that_does_not_bind_is_walked_again() {
    if !sidecar_built() {
        return;
    }
    let tmp = tempfile::tempdir().unwrap();
    let repo = committed_copy(tmp.path());
    let store = tempfile::tempdir().unwrap();
    scan(&repo, store.path(), &[], false);
    let kept = kept_client_rows(store.path());
    let honest = unzipped(&kept);
    zip_to(&kept, &honest.replace("\"h\":\"", "\"h\":\"0"));
    let before = identity(&kept);
    change_the_app(&repo);
    let scoped = scan(&repo, store.path(), &["--changed-only"], false);
    assert_ne!(identity(&kept), before, "the client was walked again");
    assert_eq!(unzipped(&kept), honest, "and its rows are the honest ones");
    assert_app_rows(&scoped);
}

/// carrick#3027: rows used again are the rows a walk writes, and the scan
/// states the same call rows either way.
#[test]
fn kept_rows_are_byte_identical_to_a_walk_of_the_same_service() {
    if !sidecar_built() {
        return;
    }
    let arm = |forget: bool| {
        let tmp = tempfile::tempdir().unwrap();
        let repo = committed_copy(tmp.path());
        let store = tempfile::tempdir().unwrap();
        scan(&repo, store.path(), &[], false);
        let kept = kept_client_rows(store.path());
        if forget {
            fs::remove_file(&kept).unwrap();
        }
        let before = (!forget).then(|| identity(&kept));
        change_the_app(&repo);
        let scoped = scan(&repo, store.path(), &["--changed-only"], false);
        if let Some(before) = before {
            assert_eq!(identity(&kept), before, "used, not walked");
        }
        (
            unzipped(&kept),
            sourced_call_rows(blob_of(&scoped, "app")),
            sourced_call_rows(blob_of(&scoped, "client")),
        )
    };
    assert_eq!(arm(false), arm(true));
}

/// The client's stored blob file in `store`.
fn client_blob_path(store: &Path) -> PathBuf {
    fs::read_dir(store)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .find(|path| path.to_string_lossy().ends_with("__client.json"))
        .expect("the full scan stored the client's blob")
}

/// The client's position-rows record beside its blob, where the local store
/// keeps it (carrick#3086).
fn client_record_path(store: &Path) -> PathBuf {
    let blob = client_blob_path(store);
    let name = blob.file_name().unwrap().to_string_lossy().to_string();
    blob.with_file_name(name.replace(".json", ".position-rows.jsonl.gz"))
}

/// Store the client's rows as a stamped build's upload stores them: the
/// walk's file byte for byte beside its blob, and the blob naming its digest,
/// length and the two lines of its walk record, `walked_by` replaced when
/// given. A debug build is unstamped and stores no record itself. Then the
/// rows the scan kept between passes go: a runner keeps none.
fn store_client_record(store: &Path, walked_by: Option<&str>) {
    use sha2::Digest;
    let kept = kept_client_rows(store);
    let gz = fs::read(&kept).unwrap();
    let mut record = kept.as_os_str().to_owned();
    record.push(".at");
    let record = fs::read_to_string(PathBuf::from(record)).unwrap();
    let mut lines = record.lines();
    let (stamp, at) = (lines.next().unwrap(), lines.next().unwrap());
    fs::write(client_record_path(store), &gz).unwrap();
    let blob_path = client_blob_path(store);
    let mut blob: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&blob_path).unwrap()).unwrap();
    blob["position_rows"] = serde_json::json!({
        "sha256": format!("{:x}", sha2::Sha256::digest(&gz)),
        "bytes": gz.len(),
        "walked_by": walked_by.unwrap_or(stamp),
        "walked_at": at,
    });
    fs::write(&blob_path, serde_json::to_string(&blob).unwrap()).unwrap();
    fs::remove_dir_all(store.join("positions")).unwrap();
}

/// A full scan with the client's record stored as `walked_by` says
/// (`store_client_record`), then a change to the app alone, scanned
/// `--changed-only` at debug; what it stored and printed. `tamper` runs on
/// the store before the second scan.
fn carried_with_record(
    walked_by: Option<&str>,
    tamper: impl FnOnce(&Path),
    env: &[(&str, &str)],
) -> (Vec<(String, serde_json::Value)>, String, tempfile::TempDir) {
    let tmp = tempfile::tempdir().unwrap();
    let repo = committed_copy(tmp.path());
    let store = tempfile::tempdir().unwrap();
    scan(&repo, store.path(), &[], false);
    store_client_record(store.path(), walked_by);
    tamper(store.path());
    change_the_app(&repo);
    let (scoped, printed) = scan_with(
        &repo,
        store.path(),
        &["--changed-only", "--verbose"],
        false,
        env,
    );
    (scoped, printed, store)
}

/// carrick#3086: a carried service whose rows the runner keeps nowhere is
/// filled from its stored record, fetched, and not walked; it states the
/// same rows as the scan that walks it.
#[test]
fn a_carried_service_s_fetched_rows_are_used_not_walked() {
    if !sidecar_built() {
        return;
    }
    let (fetched, printed, _store) = carried_with_record(None, |_| {}, &[]);
    assert!(
        line_of(&printed, "Walk client started: ").is_none(),
        "{printed}"
    );
    assert!(
        line_of(
            &printed,
            "Position rows for service client reused from its stored record"
        )
        .is_some(),
        "{printed}"
    );
    assert!(
        line_of(&printed, "position rows: fetched 1 of 1 stored services").is_some(),
        "{printed}"
    );
    // The arm that walks it: no record stored, nothing kept.
    let tmp = tempfile::tempdir().unwrap();
    let repo = committed_copy(tmp.path());
    let store = tempfile::tempdir().unwrap();
    scan(&repo, store.path(), &[], false);
    fs::remove_dir_all(store.path().join("positions")).unwrap();
    change_the_app(&repo);
    let (walked, printed) = scan_with(
        &repo,
        store.path(),
        &["--changed-only"],
        false,
        &[("RUST_LOG", "info")],
    );
    assert!(
        line_of(&printed, "Walk client started: ").is_some(),
        "{printed}"
    );
    for service in ["app", "client"] {
        assert_eq!(
            sourced_call_rows(blob_of(&fetched, service)),
            sourced_call_rows(blob_of(&walked, service)),
            "{service}"
        );
    }
    assert_app_rows(&fetched);
}

/// carrick#3086: a stored record another build walked is fetched and walked
/// again, as kept rows from another build are.
#[test]
fn fetched_rows_with_another_build_are_walked() {
    if !sidecar_built() {
        return;
    }
    let (scoped, printed, _store) = carried_with_record(Some("0.0.1 another-build"), |_| {}, &[]);
    assert!(
        line_of(&printed, "Walk client started: ").is_some(),
        "{printed}"
    );
    assert!(
        line_of(
            &printed,
            "Position rows for service client not reused: OtherBuild"
        )
        .is_some(),
        "{printed}"
    );
    assert_app_rows(&scoped);
}

/// carrick#3086: stored bytes that are not what the blob names are never
/// written for the walk to read: the service is walked.
#[test]
fn fetched_rows_whose_bytes_do_not_match_the_ref_are_walked() {
    if !sidecar_built() {
        return;
    }
    let (scoped, printed, _store) = carried_with_record(
        None,
        |store| {
            let path = client_record_path(store);
            let mut gz = fs::read(&path).unwrap();
            gz.push(0);
            fs::write(&path, gz).unwrap();
        },
        &[],
    );
    assert!(
        line_of(&printed, "position rows: fetched 0 of 1 stored services").is_some(),
        "{printed}"
    );
    assert!(
        line_of(&printed, "Walk client started: ").is_some(),
        "{printed}"
    );
    assert_app_rows(&scoped);
}

/// carrick#3086: a stored record whose file hashes no longer match the
/// file's content (the service's own file changed since the stored walk),
/// with its digest and length otherwise matching the blob, is not reused:
/// the service is walked.
#[test]
fn fetched_rows_of_a_file_changed_since_the_stored_walk_are_walked() {
    if !sidecar_built() {
        return;
    }
    use sha2::Digest;
    let (scoped, printed, _store) = carried_with_record(
        None,
        |store| {
            let path = client_record_path(store);
            let honest = unzipped(&path);
            let stale = honest.replace("\"h\":\"", "\"h\":\"0");
            assert_ne!(stale, honest, "the record names file hashes");
            zip_to(&path, &stale);
            // The blob names the tampered bytes, so only the file check can
            // refuse them.
            let gz = fs::read(&path).unwrap();
            let blob_path = client_blob_path(store);
            let mut blob: serde_json::Value =
                serde_json::from_str(&fs::read_to_string(&blob_path).unwrap()).unwrap();
            blob["position_rows"]["sha256"] =
                serde_json::json!(format!("{:x}", sha2::Sha256::digest(&gz)));
            blob["position_rows"]["bytes"] = serde_json::json!(gz.len());
            fs::write(&blob_path, serde_json::to_string(&blob).unwrap()).unwrap();
        },
        &[],
    );
    assert!(
        line_of(&printed, "position rows: fetched 1 of 1 stored services").is_some(),
        "{printed}"
    );
    assert!(
        line_of(
            &printed,
            "Position rows for service client not reused: FileChanged"
        )
        .is_some(),
        "{printed}"
    );
    assert!(
        line_of(&printed, "Walk client started: ").is_some(),
        "{printed}"
    );
    assert_app_rows(&scoped);
}

/// carrick#3086: the rows a fetch fills the client with are the rows a walk
/// of it writes, byte for byte, and the scan states the same call rows.
#[test]
fn fetched_rows_are_byte_identical_to_a_walk() {
    if !sidecar_built() {
        return;
    }
    let (fetched, printed, store) = carried_with_record(None, |_| {}, &[]);
    assert!(
        line_of(&printed, "Walk client started: ").is_none(),
        "{printed}"
    );
    let fetched_rows = unzipped(&client_record_path(store.path()));
    let tmp = tempfile::tempdir().unwrap();
    let repo = committed_copy(tmp.path());
    let walk_store = tempfile::tempdir().unwrap();
    scan(&repo, walk_store.path(), &[], false);
    fs::remove_dir_all(walk_store.path().join("positions")).unwrap();
    change_the_app(&repo);
    let walked = scan(&repo, walk_store.path(), &["--changed-only"], false);
    assert_eq!(
        (
            fetched_rows,
            sourced_call_rows(blob_of(&fetched, "app")),
            sourced_call_rows(blob_of(&fetched, "client")),
        ),
        (
            unzipped(&kept_client_rows(walk_store.path())),
            sourced_call_rows(blob_of(&walked, "app")),
            sourced_call_rows(blob_of(&walked, "client")),
        )
    );
}

/// carrick#3086 (READY-K K-D11): on a laptop the fetched rows go beside its
/// kept rows, so a later re-check of the same stored copy reads them without
/// fetching again.
#[test]
fn a_laptop_keeps_fetched_rows_and_fetches_them_once() {
    if !sidecar_built() {
        return;
    }
    let kept_dir = tempfile::tempdir().unwrap();
    let kept = kept_dir.path().to_string_lossy().to_string();
    let env = [("CARRICK_KEPT_POSITIONS_DIR", kept.as_str())];
    let tmp = tempfile::tempdir().unwrap();
    let repo = committed_copy(tmp.path());
    let store = tempfile::tempdir().unwrap();
    scan(&repo, store.path(), &[], false);
    store_client_record(store.path(), None);
    for (pass, fetches) in [(1, true), (2, false)] {
        let main = repo.join("services/app/src/main.ts");
        let mut text = fs::read_to_string(&main).unwrap();
        text.push_str(&format!(
            "\nexport function more{pass}(): number {{\n  return 1;\n}}\n"
        ));
        fs::write(&main, text).unwrap();
        run_git(&repo, &["add", "-A"]);
        run_git(&repo, &["commit", "-q", "-m", "app only"]);
        let (scoped, printed) = scan_with(
            &repo,
            store.path(),
            &["--changed-only", "--verbose"],
            false,
            &env,
        );
        assert_eq!(
            line_of(&printed, "position rows: fetched 1 of 1 stored services").is_some(),
            fetches,
            "pass {pass}:\n{printed}"
        );
        assert!(
            line_of(&printed, "Walk client started: ").is_none(),
            "pass {pass}:\n{printed}"
        );
        assert!(
            fs::read_dir(kept_dir.path()).unwrap().any(|entry| entry
                .unwrap()
                .path()
                .to_string_lossy()
                .ends_with("__client.jsonl.gz")),
            "pass {pass}: the fetched rows are kept"
        );
        assert_app_rows(&scoped);
    }
}

/// Each call row of a blob as `file:line METHOD path source`.
fn sourced_call_rows(blob: &serde_json::Value) -> Vec<String> {
    let mut rows: Vec<String> = blob["calls"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|call| {
            format!(
                "{} {} {} {}",
                call["file_path"].as_str().unwrap_or_default(),
                call["key"]["method"].as_str().unwrap_or_default(),
                call["key"]["path"].as_str().unwrap_or_default(),
                call["resolution_source"].as_str().unwrap_or_default(),
            )
        })
        .collect();
    rows.sort();
    rows
}

/// carrick#2618, `tests/fixtures/sibling-wrapper/README.md`: every
/// operation the app reaches through the client ends with exactly one fact
/// row. Scanned once with no reader answer for `api.ts` (the reader states
/// nothing there) and once with the reader stating the wrappers' lines
/// (`reader/analyze-file/api.json`): a site row replaces the reader's, and
/// no model row is left. In the form a cloud scan runs, call-through states
/// the leaf row at each call into a wrapper that reaches one request, and
/// the wrapper's own row goes (ruled on carrick#2448).
#[test]
fn each_operation_through_a_client_wrapper_keeps_one_fact_row() {
    if !sidecar_built() {
        return;
    }
    const WRAPPER_ROWS: [&str; 5] = [
        // `ItemsApi.both` sends `getVersion()` aside and returns
        // `getItem("1")`: its caller states the request it returns, and the
        // aside request keeps the wrapper's row.
        "services/app/src/api.ts:14 GET /api/version request_summary",
        "services/app/src/commands.ts:11 GET /api/status request_summary",
        "services/app/src/commands.ts:16 GET /api/items/1 request_summary",
        "services/app/src/commands.ts:21 GET /api/health request_summary",
        "services/app/src/commands.ts:6 GET /api/items/:id request_summary",
    ];
    let reader = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/sibling-wrapper/reader/analyze-file/api.json");
    for answered in [false, true] {
        let tmp = tempfile::tempdir().unwrap();
        let repo = committed_copy_of(tmp.path(), "sibling-wrapper", |repo| {
            if answered {
                let dir = repo.join("__llm__/analyze-file");
                fs::create_dir_all(&dir).unwrap();
                fs::copy(&reader, dir.join("api.json")).unwrap();
            }
        });
        let store = tempfile::tempdir().unwrap();
        let (blobs, _) = scan_with(&repo, store.path(), &[], true, &[]);
        assert_eq!(
            sourced_call_rows(blob_of(&blobs, "app")),
            WRAPPER_ROWS,
            "reader answer for api.ts: {answered}"
        );
    }
}

/// A sidecar directory whose `dist/src/index.js` runs the built sidecar and
/// passes it every request as it comes, except a `position_rows` walk of a
/// service named in `delays` (milliseconds), which it holds that long
/// first: that service's walk ends late, whatever the machine. A service
/// named in `fails` (a JS array) never has its `position_rows` walk
/// forwarded: it is answered with an error, as a failed walk is. `fails` may
/// instead be a JS object from service to the `code` its error frame carries
/// (`compiler_stopped`, as the engine marks a walk the compiler stopped
/// twice on). A service named in `unreadable` (a JS array) has its walk answered as a success
/// whose rows file is a version-3 one the scan cannot read: the real walk
/// runs, into a file under `dir`, so the answer's counts are real
/// (carrick#4344).
fn late_walks(dir: &Path, delays: &str, fails: &str, unreadable: &str) -> PathBuf {
    let real = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src/sidecar/dist/src/index.js");
    let entry = dir.join("dist/src/index.js");
    let real_rows = dir.join("real-rows");
    fs::create_dir_all(entry.parent().unwrap()).unwrap();
    fs::write(
        &entry,
        format!(
            r#"
const {{ spawn }} = require('child_process');
const readline = require('readline');
const delays = {delays};
const fails = {fails};
const unreadable = {unreadable};
const child = spawn(process.execPath, [...process.execArgv, {real:?}], {{
  stdio: ['pipe', 'inherit', 'inherit'],
}});
child.on('exit', (code) => process.exit(code ?? 1));
readline.createInterface({{ input: process.stdin, terminal: false }}).on('line', (line) => {{
  let delay = 0;
  try {{
    const request = JSON.parse(line);
    const failing = Array.isArray(fails) ? fails : Object.keys(fails);
    if (request.action === 'position_rows' && failing.includes(request.service)) {{
      const code = Array.isArray(fails) ? {{}} : {{ code: fails[request.service] }};
      require('fs').writeSync(1, JSON.stringify({{ request_id: request.request_id, status: 'error', errors: ['the walk failed'], ...code }}) + '\n');
      return;
    }}
    if (request.action === 'position_rows' && unreadable.includes(request.service)) {{
      const fs = require('fs');
      const header = JSON.stringify({{ v: 3, typescript: 'stand-in', service: request.service, files: 0 }});
      fs.mkdirSync(require('path').dirname(request.out_path), {{ recursive: true }});
      fs.writeFileSync(request.out_path, require('zlib').gzipSync(header + '\\n'));
      request.out_path = {real_rows:?} + '.' + request.service + '.real';
      line = JSON.stringify(request);
    }}
    if (request.action === 'position_rows') delay = delays[request.service] ?? 0;
  }} catch {{}}
  setTimeout(() => child.stdin.write(line + '\n'), delay);
}});
process.stdin.on('end', () => child.stdin.end());
"#
        ),
    )
    .unwrap();
    dir.to_path_buf()
}

/// The fixture whose app calls the client through an import its compiler
/// does not resolve (`tests/fixtures/discovery-siblings-unresolved/`).
fn unresolved_copy(tmp: &Path) -> PathBuf {
    committed_copy_of(tmp, "discovery-siblings-unresolved", |_| {})
}

/// What the app states at its own calls into the client, read through the
/// call graph (the fixture's answer key).
const UNRESOLVED_APP_ROWS: [&str; 2] = [
    "services/app/src/main.ts:4 GET /v1/api/items/:id",
    "services/app/src/main.ts:8 POST /v1/api/events",
];

/// The lines of `printed` that contain `needle`, by position.
fn line_of(printed: &str, needle: &str) -> Option<usize> {
    printed.lines().position(|line| line.contains(needle))
}

/// carrick#3085: the app's call into the client goes through an import the
/// compiler does not resolve, so the call graph follows it (carrick#2557)
/// and no row of the app names the client. The app's analysis still waits
/// for every analysed service's walk, the client's among them, though the
/// client's walk ends long after the app's, and states what the old order
/// (every walk before any analysis) states.
#[test]
fn an_analysis_whose_rows_hold_an_unresolved_import_waits_for_every_walk() {
    if !sidecar_built() {
        return;
    }
    let tmp = tempfile::tempdir().unwrap();
    // The old order: one at a time, so every walk ends before any analysis.
    let repo = unresolved_copy(&tmp.path().join("old"));
    let store = tempfile::tempdir().unwrap();
    let (old, _) = scan_with(
        &repo,
        store.path(),
        &[],
        true,
        &[("CARRICK_SERVICE_CONCURRENCY", "1")],
    );
    assert_eq!(call_rows(blob_of(&old, "app")), UNRESOLVED_APP_ROWS);

    let repo = unresolved_copy(&tmp.path().join("late"));
    let store = tempfile::tempdir().unwrap();
    let sidecar = late_walks(
        &tmp.path().join("sidecar"),
        r#"{ client: 15000 }"#,
        "[]",
        "[]",
    );
    let sidecar = sidecar.to_string_lossy();
    let (late, printed) = scan_with(
        &repo,
        store.path(),
        &[],
        true,
        &[
            ("CARRICK_SERVICE_CONCURRENCY", "2"),
            ("CARRICK_SIDECAR_DIR", &sidecar),
            ("RUST_LOG", "info"),
        ],
    );
    assert!(
        line_of(
            &printed,
            "The rows of app may call through an unresolved import"
        )
        .is_some(),
        "{printed}"
    );
    let client_walked = line_of(&printed, "Walk client ended: ").expect("the client was walked");
    let app_analysed = line_of(&printed, "Analyzing service app ").expect("the app was analysed");
    assert!(client_walked < app_analysed, "{printed}");
    assert!(
        line_of(&printed, "before its walk ended").is_none(),
        "{printed}"
    );
    assert_eq!(
        sourced_call_rows(blob_of(&late, "app")),
        sourced_call_rows(blob_of(&old, "app")),
        "{printed}"
    );
}

/// carrick#3085, carried: a scan of a change to the app and the worker
/// carries the client, and the worker's rows name it, so it is filled with
/// the rows the last pass kept once the worker's walk ends. The app reaches
/// the client only through the call graph. Its analysis waits for the
/// worker's walk, though that ends long after the app's, and reads the
/// client's kept rows, as the full scan read its walk; the client is never
/// walked.
#[test]
fn a_carried_service_reached_through_an_unresolved_import_reads_its_kept_rows() {
    if !sidecar_built() {
        return;
    }
    let tmp = tempfile::tempdir().unwrap();
    let repo = unresolved_copy(tmp.path());
    let store = tempfile::tempdir().unwrap();
    let (full, _) = scan_with(&repo, store.path(), &[], false, &[]);
    assert_eq!(call_rows(blob_of(&full, "app")), UNRESOLVED_APP_ROWS);
    let before = blob_of(&full, "client")["commit_hash"].clone();
    for main in ["services/app/src/main.ts", "services/worker/src/main.ts"] {
        let main = repo.join(main);
        let mut text = fs::read_to_string(&main).unwrap();
        text.push_str("\nexport function more(): number {\n  return 1;\n}\n");
        fs::write(&main, text).unwrap();
    }
    run_git(&repo, &["add", "-A"]);
    run_git(&repo, &["commit", "-q", "-m", "app and worker"]);

    let sidecar = late_walks(
        &tmp.path().join("sidecar"),
        r#"{ worker: 15000 }"#,
        "[]",
        "[]",
    );
    let sidecar = sidecar.to_string_lossy();
    let (scoped, printed) = scan_with(
        &repo,
        store.path(),
        &["--changed-only"],
        false,
        &[
            ("CARRICK_SERVICE_CONCURRENCY", "2"),
            ("CARRICK_SIDECAR_DIR", &sidecar),
            ("RUST_LOG", "info"),
        ],
    );
    assert_eq!(
        blob_of(&scoped, "client")["commit_hash"],
        before,
        "the client is carried"
    );
    assert!(
        line_of(&printed, "Walk client started: ").is_none(),
        "{printed}"
    );
    assert_eq!(
        sourced_call_rows(blob_of(&scoped, "app")),
        sourced_call_rows(blob_of(&full, "app")),
        "{printed}"
    );
    assert!(
        line_of(
            &printed,
            "The rows of app may call through an unresolved import"
        )
        .is_some(),
        "{printed}"
    );
    let worker_walked = line_of(&printed, "Walk worker ended: ").expect("the worker was walked");
    let app_analysed = line_of(&printed, "Analyzing service app ").expect("the app was analysed");
    assert!(worker_walked < app_analysed, "{printed}");
}

/// The phrase the reasons table gives `word`, as the CLI and the cloud show it.
fn phrase_of(word: &str) -> String {
    let table: serde_json::Value =
        serde_json::from_str(include_str!("../npm/carrick/src/unread-reasons.json")).unwrap();
    table[word].as_str().unwrap().to_string()
}

/// A service's unread sites as `line reason`, for one file prefix.
fn unread_in(blob: &serde_json::Value, prefix: &str) -> Vec<String> {
    let mut sites: Vec<String> = blob["unread_sites"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|site| site["file"].as_str().is_some_and(|f| f.starts_with(prefix)))
        .map(|site| {
            format!(
                "{} {}",
                site["line"].as_u64().unwrap(),
                site["reason"].as_str().unwrap()
            )
        })
        .collect();
    sites.sort();
    sites
}

/// What the app's own unread sites say when the client's walk wrote no rows:
/// the four calls into the client's code read `walk_lost` (they read
/// `rows_missing` before carrick#4256), at the client's file, and the
/// boundary's lines end with the word's phrase.
fn assert_the_app_names_the_lost_walk(app: &serde_json::Value) {
    assert_the_app_names_the_walk_as(app, "walk_lost");
}

/// [`assert_the_app_names_the_lost_walk`], for the word `word`.
fn assert_the_app_names_the_walk_as(app: &serde_json::Value, word: &str) {
    assert_eq!(
        app["unread_sites_by_reason"],
        serde_json::json!({"outside_service": 1, word: 4}),
        "{}",
        app["unread_sites"]
    );
    let lost: Vec<&serde_json::Value> = app["unread_sites"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|site| site["reason"] == word)
        .collect();
    let mut lines: Vec<u64> = lost.iter().map(|s| s["line"].as_u64().unwrap()).collect();
    lines.sort();
    assert_eq!(lines, vec![5, 9, 14, 18]);
    for site in lost {
        assert!(
            site["stop_at"]
                .as_str()
                .is_some_and(|at| at.starts_with("packages/client/src/http.ts")),
            "{site}"
        );
    }
    let phrase = phrase_of(word);
    let said: Vec<&str> = app["boundary"]["unread_sites"]["reasons"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|line| line.as_str())
        .filter(|line| line.contains("services/app/src/main.ts"))
        .filter(|line| line.ends_with(&phrase))
        .collect();
    assert_eq!(said.len(), 4, "{said:?}");
}

/// carrick#4256: the client is carried and its walk fails on demand for the
/// app. The app's rows are today's (a lost walk's), and its four sites into
/// the client say `walk_lost`.
#[test]
fn a_carried_sibling_whose_walk_fails_is_named_at_the_sites_that_needed_it() {
    if !sidecar_built() {
        return;
    }
    let tmp = tempfile::tempdir().unwrap();
    let repo = committed_copy(tmp.path());
    let store = tempfile::tempdir().unwrap();
    let (full, _) = scan_with(&repo, store.path(), &[], false, &[]);
    assert_app_rows(&full);
    let before = blob_of(&full, "client")["commit_hash"].clone();
    fs::remove_file(kept_client_rows(store.path())).unwrap();
    change_the_app(&repo);
    let sidecar = late_walks(&tmp.path().join("sidecar"), "{}", r#"["client"]"#, "[]");
    let sidecar = sidecar.to_string_lossy();
    let (scoped, printed) = scan_with(
        &repo,
        store.path(),
        &["--changed-only"],
        false,
        &[("CARRICK_SIDECAR_DIR", &sidecar)],
    );
    assert_eq!(blob_of(&scoped, "client")["commit_hash"], before, "carried");
    assert_eq!(
        call_rows(blob_of(&scoped, "app")),
        [
            "services/app/src/main.ts:14 DELETE /v1/api/items/:id",
            "services/app/src/main.ts:5 GET /v1/api/items/:id",
        ],
        "{printed}"
    );
    assert_the_app_names_the_lost_walk(blob_of(&scoped, "app"));
}

/// carrick#4256: the client is analysed and its own walk fails. The app's
/// sites into it, and the client's own, say `walk_lost`, and #4267's
/// `walk_rows_lost` is unchanged.
#[test]
fn an_analysed_sibling_whose_walk_fails_is_named_at_every_site_that_needed_it() {
    if !sidecar_built() {
        return;
    }
    let tmp = tempfile::tempdir().unwrap();
    let repo = committed_copy(tmp.path());
    let store = tempfile::tempdir().unwrap();
    let sidecar = late_walks(&tmp.path().join("sidecar"), "{}", r#"["client"]"#, "[]");
    let sidecar = sidecar.to_string_lossy();
    let (blobs, printed) = scan_with(
        &repo,
        store.path(),
        &[],
        true,
        &[("CARRICK_SIDECAR_DIR", &sidecar)],
    );
    assert_the_app_names_the_lost_walk(blob_of(&blobs, "app"));
    let client = blob_of(&blobs, "client");
    assert_eq!(
        client["unread_sites_by_reason"],
        serde_json::json!({"walk_lost": 5}),
        "{}",
        client["unread_sites"]
    );
    assert_eq!(unread_in(client, "packages/client/").len(), 5, "{printed}");
    assert_eq!(call_rows(client).len(), 3, "{:?}", call_rows(client));
    assert_eq!(
        client["boundary"]["walk_rows_lost"],
        serde_json::json!({"total": 1, "reasons": ["the compiler walk failed"]})
    );
}

/// The client's walk is answered as one the compiler stopped twice on (an
/// error frame marked `code: "compiler_stopped"`). The app's sites into the
/// client, and the client's own, say `compiler_stopped` with its phrase, and
/// the boundary names the stop.
#[test]
fn an_analysed_sibling_whose_walk_the_compiler_stopped_on_is_named_at_every_site() {
    if !sidecar_built() {
        return;
    }
    let tmp = tempfile::tempdir().unwrap();
    let repo = committed_copy(tmp.path());
    let store = tempfile::tempdir().unwrap();
    let sidecar = late_walks(
        &tmp.path().join("sidecar"),
        "{}",
        r#"{"client": "compiler_stopped"}"#,
        "[]",
    );
    let sidecar = sidecar.to_string_lossy();
    let (blobs, printed) = scan_with(
        &repo,
        store.path(),
        &[],
        true,
        &[("CARRICK_SIDECAR_DIR", &sidecar)],
    );
    assert_the_app_names_the_walk_as(blob_of(&blobs, "app"), "compiler_stopped");
    let client = blob_of(&blobs, "client");
    assert_eq!(
        client["unread_sites_by_reason"],
        serde_json::json!({"compiler_stopped": 5}),
        "{}",
        client["unread_sites"]
    );
    assert_eq!(unread_in(client, "packages/client/").len(), 5, "{printed}");
    assert_eq!(
        client["boundary"]["walk_rows_lost"],
        serde_json::json!({"total": 1, "reasons": ["the compiler stopped twice during the walk"]})
    );
}

/// The head of the run-log line for a walk whose rows were written but
/// cannot be read, up to the error (carrick#4344).
const UNREADABLE_ROWS_LINE: &str = "Position rows for service client could not be read:";

/// The client's kept rows in `store`, when there are any.
fn client_rows_in(store: &Path) -> Option<PathBuf> {
    fs::read_dir(store.join("positions"))
        .ok()?
        .map(|entry| entry.unwrap().path())
        .find(|path| path.to_string_lossy().ends_with("__client.jsonl.gz"))
}

/// carrick#4344: the client is carried and its walk writes a rows file the
/// scan cannot read, on demand for the app. It reads as a failed walk does:
/// the app's sites into the client say `walk_lost`, and the unreadable file
/// does not land in the store.
#[test]
fn a_carried_sibling_whose_rows_cannot_be_read_is_named_at_the_sites_that_needed_it() {
    if !sidecar_built() {
        return;
    }
    let tmp = tempfile::tempdir().unwrap();
    let repo = committed_copy(tmp.path());
    let store = tempfile::tempdir().unwrap();
    let (full, _) = scan_with(&repo, store.path(), &[], false, &[]);
    assert_app_rows(&full);
    let before = blob_of(&full, "client")["commit_hash"].clone();
    fs::remove_file(kept_client_rows(store.path())).unwrap();
    change_the_app(&repo);
    let sidecar = late_walks(&tmp.path().join("sidecar"), "{}", "[]", r#"["client"]"#);
    let sidecar = sidecar.to_string_lossy();
    let (scoped, printed) = scan_with(
        &repo,
        store.path(),
        &["--changed-only"],
        false,
        &[("CARRICK_SIDECAR_DIR", &sidecar)],
    );
    assert_eq!(blob_of(&scoped, "client")["commit_hash"], before, "carried");
    assert_eq!(
        call_rows(blob_of(&scoped, "app")),
        [
            "services/app/src/main.ts:14 DELETE /v1/api/items/:id",
            "services/app/src/main.ts:5 GET /v1/api/items/:id",
        ],
        "{printed}"
    );
    assert_the_app_names_the_lost_walk(blob_of(&scoped, "app"));
    assert!(printed.contains(UNREADABLE_ROWS_LINE), "{printed}");
    assert_eq!(client_rows_in(store.path()), None, "the bad file landed");
}

/// carrick#4344: the client is analysed and its walk writes a rows file the
/// scan cannot read. The app's sites into it, and the client's own, say
/// `walk_lost`, and the boundary names the lost walk, as for a failed walk.
#[test]
fn an_analysed_sibling_whose_rows_cannot_be_read_is_named_at_every_site_that_needed_it() {
    if !sidecar_built() {
        return;
    }
    let tmp = tempfile::tempdir().unwrap();
    let repo = committed_copy(tmp.path());
    let store = tempfile::tempdir().unwrap();
    let sidecar = late_walks(&tmp.path().join("sidecar"), "{}", "[]", r#"["client"]"#);
    let sidecar = sidecar.to_string_lossy();
    let (blobs, printed) = scan_with(
        &repo,
        store.path(),
        &[],
        true,
        &[("CARRICK_SIDECAR_DIR", &sidecar)],
    );
    assert_the_app_names_the_lost_walk(blob_of(&blobs, "app"));
    let client = blob_of(&blobs, "client");
    assert_eq!(
        client["unread_sites_by_reason"],
        serde_json::json!({"walk_lost": 5}),
        "{}",
        client["unread_sites"]
    );
    assert_eq!(call_rows(client).len(), 3, "{:?}", call_rows(client));
    assert_eq!(
        client["boundary"]["walk_rows_lost"],
        serde_json::json!({"total": 1, "reasons": ["the compiler walk failed"]})
    );
    assert!(printed.contains(UNREADABLE_ROWS_LINE), "{printed}");
    assert_eq!(client_rows_in(store.path()), None, "the bad file landed");
}

/// An unread site of `blob` at `file:line` as `reason slot`, when it has one.
fn unread_at(blob: &serde_json::Value, file: &str, line: u64) -> Option<String> {
    blob["unread_sites"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|site| site["file"] == file && site["line"] == line)
        .map(|site| {
            format!(
                "{} {}",
                site["reason"].as_str().unwrap(),
                site["slot"].as_str().unwrap_or_default()
            )
        })
}

/// carrick#4445: the kit sends through values another call made, and the app
/// never calls those members itself. The bus send (line 9) is read by nothing,
/// so it is saved as `missed_inside`; the controls that construct a maker and
/// call `addEventListener` hold nothing. Lines 2 and 7 hold a `missed_inside`
/// row too until the declaration ask reads them (carrick#4445 T1); they are
/// not asserted here. The answer key is
/// `tests/fixtures/sibling-chained-sends/README.md`.
#[test]
fn a_send_a_sibling_makes_on_a_value_nothing_reads_is_saved_as_missed_inside() {
    if !sidecar_built() {
        return;
    }
    let tmp = tempfile::tempdir().unwrap();
    let repo = committed_copy_of(tmp.path(), "sibling-chained-sends", |_| {});
    let store = tempfile::tempdir().unwrap();
    let scanned = scan(&repo, store.path(), &[], true);
    let app = blob_of(&scanned, "app");
    let relay = "services/app/src/relay.ts";
    assert_eq!(
        unread_at(app, relay, 9).as_deref(),
        Some("missed_inside callee"),
        "{}",
        app["unread_sites"]
    );
    for line in [3, 4] {
        assert_eq!(
            unread_at(app, relay, line).as_deref(),
            Some("unanswered kind"),
            "{line}: {}",
            app["unread_sites"]
        );
    }
    for line in [5, 6] {
        assert_eq!(unread_at(app, relay, line), None, "{line}");
    }
    for line in [2, 3] {
        assert_eq!(
            unread_at(app, "services/app/src/controls-relay.ts", line),
            None,
            "controls {line}: {}",
            app["unread_sites"]
        );
    }
}

/// The `stop_at` an unread site of `blob` at `file:line` names, when it has one.
fn stop_at(blob: &serde_json::Value, file: &str, line: u64) -> Option<String> {
    blob["unread_sites"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|site| site["file"] == file && site["line"] == line)
        .and_then(|site| site["stop_at"].as_str().map(str::to_string))
}

/// The unread site of `blob` at `file:line`, when it has one.
fn unread_site_of<'a>(
    blob: &'a serde_json::Value,
    file: &str,
    line: u64,
) -> Option<&'a serde_json::Value> {
    blob["unread_sites"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|site| site["file"] == file && site["line"] == line)
}

/// carrick#4474: a sibling's function sends a request and also runs a value
/// nothing binds (a parameter the app hands in, a callback, a `let` never
/// assigned). The request is the app's row; the stop is saved at the same
/// call, as a call whose sibling function sends nothing saves it, with the
/// function it stopped in. The recursion and the written callback beside an
/// end hold nothing, and the app's misses (keyed and field values, a `let`
/// handed in) are not this ticket's. The answer key is
/// `tests/fixtures/stop-beside-end/README.md`.
#[test]
fn a_stop_in_a_sibling_beside_an_end_is_saved_at_the_call() {
    if !sidecar_built() {
        return;
    }
    let tmp = tempfile::tempdir().unwrap();
    let repo = committed_copy_of(tmp.path(), "stop-beside-end", |_| {});
    let store = tempfile::tempdir().unwrap();
    let scanned = scan(&repo, store.path(), &[], true);
    let app = blob_of(&scanned, "app");
    let relay = "services/app/src/relay.ts";
    let mixed = "packages/client/src/mixed.ts";
    // The call, the sibling function line the stop was read in.
    for (line, at) in [(4, 5), (22, 5), (44, 19), (56, 30)] {
        assert_eq!(
            unread_at(app, relay, line).as_deref(),
            Some("value_never_bound callee"),
            "{line}: {}",
            app["unread_sites"]
        );
        assert_eq!(
            stop_at(app, relay, line),
            Some(format!("{mixed}:{at}")),
            "{line}: {}",
            app["unread_sites"]
        );
    }
    // The twins that send nothing beside the stop already saved it.
    for line in [8, 26, 48, 60] {
        assert_eq!(
            unread_at(app, relay, line).as_deref(),
            Some("value_never_bound callee"),
            "twin {line}: {}",
            app["unread_sites"]
        );
    }
    // Controls: recursion beside the end, a callback written at the call, and
    // the misses (keyed value, field, `let` handed in) are no stop.
    for line in [14, 32, 40, 52, 66] {
        assert_eq!(
            unread_at(app, relay, line),
            None,
            "{line}: {}",
            app["unread_sites"]
        );
    }
    assert_eq!(
        unread_at(app, relay, 70).as_deref(),
        Some("missed_inside callee")
    );
    // The nine calls with an end keep their rows.
    let rows = call_rows(app);
    for line in [4, 14, 22, 32, 40, 44, 52, 56, 66] {
        assert!(
            rows.iter()
                .any(|row| row.contains(&format!("relay.ts:{line} "))),
            "row at {line}: {rows:?}"
        );
    }
    // The client's own stops are saved at its own calls, as before.
    let client = blob_of(&scanned, "client");
    for line in [7, 11, 21, 25, 32, 36] {
        assert_eq!(
            unread_at(client, mixed, line).as_deref(),
            Some("value_never_bound callee"),
            "client {line}: {}",
            client["unread_sites"]
        );
    }
}

/// carrick#4445 T1: the kit sends through a value another call made, and the
/// app never calls those members itself. The declaration ask lists the
/// members the kit's rows call, so the queue send the app relays at line 2
/// (`new Queue('kit-literal').add`) is read through its declaration: a
/// possible call with its reason, and an unread site naming the labelled end.
/// The controls and the HTTP rows do not move. The answer key is
/// `tests/fixtures/sibling-chained-sends/README.md`.
#[test]
fn a_service_reads_a_send_a_sibling_makes_on_a_call_s_value() {
    if !sidecar_built() {
        return;
    }
    let tmp = tempfile::tempdir().unwrap();
    let repo = committed_copy_of(tmp.path(), "sibling-chained-sends", |_| {});
    let store = tempfile::tempdir().unwrap();
    let scanned = scan(&repo, store.path(), &[], true);
    let app = blob_of(&scanned, "app");
    let relay = "services/app/src/relay.ts";
    let lead_at = |line: u64| {
        app["possible_calls"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|lead| lead["file_path"] == relay && lead["line_number"] == line)
    };
    let lead = lead_at(2).unwrap_or_else(|| panic!("no lead at line 2: {}", app["possible_calls"]));
    assert_eq!(lead["kind"], "pubsub", "{lead}");
    assert_eq!(lead["role"], "producer", "{lead}");
    assert_eq!(lead["unread"]["reason"], "unanswered", "{lead}");
    let site = unread_site_of(app, relay, 2)
        .unwrap_or_else(|| panic!("no unread site at line 2: {}", app["unread_sites"]));
    assert_eq!(site["reason"], "unanswered", "{site}");
    assert_eq!(site["slot"], "kind", "{site}");
    assert_eq!(site["labelled_end"]["export"], "Queue", "{site}");
    assert_eq!(site["labelled_end"]["member"], "add", "{site}");
    for line in [3, 4] {
        let site = unread_site_of(app, relay, line)
            .unwrap_or_else(|| panic!("{line}: {}", app["unread_sites"]));
        assert_eq!(site["reason"], "unanswered", "{line}: {site}");
        assert_eq!(site["slot"], "kind", "{line}: {site}");
    }
    for line in [5, 6] {
        assert!(unread_site_of(app, relay, line).is_none(), "{line}");
        assert!(lead_at(line).is_none(), "{line}");
    }
    for path in ["/kit/chained", "/kit/held"] {
        assert!(
            app["calls"]
                .as_array()
                .into_iter()
                .flatten()
                .any(|row| row["key"]["path"] == path && row["key"]["method"] == "GET"),
            "{path}: {}",
            app["calls"]
        );
    }
}

/// carrick#3245: where a machine keeps the cloud's rows once `refresh` has
/// downloaded them: `.carrick/positions/` of the workspace, named by the
/// blob's repo and service as the re-scan reads them
/// ([`carrick::position_rows::kept_path_from`]).
///
/// The full scan's rows move out of its store into `kept`, each with its
/// `.at` record (`walked_by\n<the blob's commit>`), so the next scan finds
/// them there and nowhere else.
fn keep_rows_as_a_machine_does(
    full: &[(String, serde_json::Value)],
    store: &Path,
    kept: &Path,
) -> Vec<PathBuf> {
    fs::create_dir_all(kept).unwrap();
    let mut placed = Vec::new();
    for (service, blob) in full {
        let to = carrick::position_rows::kept_path_from(
            Some(kept),
            None,
            blob["repo_name"].as_str().expect("a repo name"),
            Some(service),
        )
        .expect("a kept path");
        let from = store
            .join("positions")
            .join(to.file_name().expect("a file name"));
        if !from.is_file() {
            continue;
        }
        let at = |rows: &Path| carrick::position_rows::walked_at_path(rows);
        fs::copy(&from, &to).unwrap();
        fs::copy(at(&from), at(&to)).unwrap();
        let record = fs::read_to_string(at(&to)).unwrap();
        assert_eq!(
            record.lines().nth(1),
            blob["commit_hash"].as_str(),
            "the record names the blob's commit"
        );
        fs::remove_file(&from).unwrap();
        fs::remove_file(at(&from)).unwrap();
        placed.push(to);
    }
    assert!(
        placed.len() >= 3,
        "the app, client and worker rows were placed: {placed:?}"
    );
    placed
}

/// An edit to the app alone, committed: #3245's measured case.
fn edit_the_app_only(repo: &Path) {
    let main = repo.join("services/app/src/main.ts");
    let mut text = fs::read_to_string(&main).unwrap();
    text.push_str("\nexport function more(): number {\n  return 1;\n}\n");
    fs::write(&main, text).unwrap();
    run_git(repo, &["add", "-A"]);
    run_git(repo, &["commit", "-q", "-m", "app"]);
}

/// `--changed-only` scan of the app's edit with the machine's kept rows. The
/// returned text is what the scan printed and what its run log holds, where
/// the debug lines are.
fn rescan_with_kept_rows(
    repo: &Path,
    store: &Path,
    kept: &Path,
    home: &Path,
) -> (Vec<(String, serde_json::Value)>, String) {
    let (scoped, mut printed) = scan_with(
        repo,
        store,
        &["--changed-only"],
        false,
        &[
            ("HOME", &home.to_string_lossy()),
            ("CARRICK_KEPT_POSITIONS_DIR", &kept.to_string_lossy()),
            ("CARRICK_SERVICE_CONCURRENCY", "2"),
            ("RUST_LOG", "debug"),
        ],
    );
    if let Ok(runs) = fs::read_dir(home.join(".carrick/logs/runs")) {
        for run in runs.flatten() {
            printed.push_str(&fs::read_to_string(run.path()).unwrap_or_default());
        }
    }
    (scoped, printed)
}

/// carrick#3245, S1's guard of the answer key: an edit to the app alone reads
/// the carried client's and worker's rows as the machine keeps them, and
/// states what the full scan stated, with neither walked. (A debug build is
/// unstamped, so its rows carry the build stamp and the same build reads them:
/// this holds on the base too. It guards the key; the stamp's own failing-first
/// proofs are the `position_rows` unit tests.)
#[test]
fn a_hosted_check_reads_the_carried_client_s_rows_and_states_the_answer_key() {
    if !sidecar_built() {
        return;
    }
    let tmp = tempfile::tempdir().unwrap();
    let repo = unresolved_copy(tmp.path());
    let store = tempfile::tempdir().unwrap();
    let kept = tmp.path().join("workspace/.carrick/positions");
    let (full, _) = scan_with(&repo, store.path(), &[], false, &[]);
    assert_eq!(call_rows(blob_of(&full, "app")), UNRESOLVED_APP_ROWS);
    keep_rows_as_a_machine_does(&full, store.path(), &kept);
    edit_the_app_only(&repo);

    let (scoped, printed) =
        rescan_with_kept_rows(&repo, store.path(), &kept, &tmp.path().join("home"));
    assert_ne!(
        blob_of(&scoped, "app")["commit_hash"],
        blob_of(&full, "app")["commit_hash"],
        "the app was scanned again"
    );
    assert_eq!(
        blob_of(&scoped, "client")["commit_hash"],
        blob_of(&full, "client")["commit_hash"],
        "the client is carried"
    );
    assert_eq!(
        call_rows(blob_of(&scoped, "app")),
        UNRESOLVED_APP_ROWS,
        "{printed}"
    );
    for service in ["client", "worker"] {
        assert!(
            line_of(&printed, &format!("Walk {service} started")).is_none(),
            "{service} was walked:\n{printed}"
        );
        assert!(
            line_of(
                &printed,
                &format!("Position rows for service {service} reused from")
            )
            .is_some(),
            "{service}'s rows were not read:\n{printed}"
        );
    }
}

/// carrick#3245: rows another walk wrote (a stamp in the grammar before the
/// walk stamp) are walked again, and the answer key does not move.
#[test]
fn a_foreign_stamp_walks_and_keeps_the_answer_key() {
    if !sidecar_built() {
        return;
    }
    let tmp = tempfile::tempdir().unwrap();
    let repo = unresolved_copy(tmp.path());
    let store = tempfile::tempdir().unwrap();
    let kept = tmp.path().join("workspace/.carrick/positions");
    let (full, _) = scan_with(&repo, store.path(), &[], false, &[]);
    for rows in keep_rows_as_a_machine_does(&full, store.path(), &kept) {
        let record = carrick::position_rows::walked_at_path(&rows);
        let text = fs::read_to_string(&record).unwrap();
        let commit = text.lines().nth(1).unwrap();
        fs::write(
            &record,
            format!("0.3.230 c4c3de87c1f2a2ee28ad78e60e6b684aeae0bd3b\n{commit}\n"),
        )
        .unwrap();
    }
    edit_the_app_only(&repo);

    let (scoped, printed) =
        rescan_with_kept_rows(&repo, store.path(), &kept, &tmp.path().join("home"));
    assert!(
        line_of(&printed, "Walk client started").is_some(),
        "the client was walked:\n{printed}"
    );
    assert_eq!(
        call_rows(blob_of(&scoped, "app")),
        UNRESOLVED_APP_ROWS,
        "{printed}"
    );
}

/// The `.at` records in `store`'s positions folder.
fn records_in(store: &Path) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(store.join("positions")) else {
        return Vec::new();
    };
    entries
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "at"))
        .collect()
}

/// A scan on an engine whose root holds `walk-compiler.json` saying `file`
/// (the real engine behind it walks on TypeScript 6): the log and the
/// records the walks left.
fn scan_on_an_engine_that_says(file: &str) -> (String, Vec<PathBuf>) {
    let tmp = tempfile::tempdir().unwrap();
    let repo = unresolved_copy(tmp.path());
    let store = tempfile::tempdir().unwrap();
    let root = late_walks(&tmp.path().join("sidecar"), "{}", "[]", "[]");
    fs::write(root.join("walk-compiler.json"), file).unwrap();
    let root = root.to_string_lossy();
    let (_, printed) = scan_with(
        &repo,
        store.path(),
        &[],
        false,
        &[("CARRICK_SIDECAR_DIR", &root), ("RUST_LOG", "debug")],
    );
    (printed, records_in(store.path()))
}

/// carrick#3245: the walk states the compiler it ran on, and the scanner
/// compares it with the identity file its package wrote. Where they agree the
/// walk leaves its record, as before.
#[test]
fn a_walk_the_identity_file_describes_leaves_its_record() {
    if !sidecar_built() {
        return;
    }
    let six = fs::read_to_string(
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("src/sidecar/node_modules/typescript/package.json"),
    )
    .unwrap();
    let six: serde_json::Value = serde_json::from_str(&six).unwrap();
    let lib = six["version"].as_str().unwrap();
    let lang = lib.split('.').take(2).collect::<Vec<_>>().join(".");
    let (printed, records) = scan_on_an_engine_that_says(
        &serde_json::json!({"engine": "typescript-6", "lang": lang, "lib": lib}).to_string(),
    );
    assert!(
        line_of(&printed, "no record of this walk is kept").is_none(),
        "{printed}"
    );
    assert!(records.len() >= 3, "{records:?}\n{printed}");
}

/// carrick#3245: a package whose file names another compiler than the one the
/// walk ran on loses reuse and gives no wrong row: the walk leaves no record,
/// and the log says so.
#[test]
fn a_walk_the_identity_file_does_not_describe_leaves_no_record() {
    if !sidecar_built() {
        return;
    }
    let (printed, records) =
        scan_on_an_engine_that_says(r#"{"engine":"layer","lang":"7.1","lib":"6.0.2"}"#);
    assert!(
        line_of(&printed, "no record of this walk is kept").is_some(),
        "{printed}"
    );
    assert_eq!(records, Vec::<PathBuf>::new(), "{printed}");
}
