//! The rows download (carrick#3245, `rows_download.rs`) against a loopback
//! cloud: what it asks, what lands, and what it leaves alone.

use super::*;
use crate::cloud_storage::PositionRowsRef;
use crate::position_rows::{kept_path_from, walked_at_path};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

const STAMP: &str = "9.9.9 stamped";
const COMMIT: &str = "c0ffee";

enum Reply {
    Ok(Vec<u8>),
    Status(&'static str),
    /// Accepts and never answers.
    Hang,
}

/// A loopback cloud: `POST /` answers `get-position-rows` with one URL per
/// asked service, `GET /rows/<service>/<hash>` answers by the `gets` table.
struct Cloud {
    url: String,
    requests: Arc<Mutex<Vec<String>>>,
    stop: Arc<AtomicBool>,
}

impl Cloud {
    fn serve(gets: Vec<(&'static str, Reply)>) -> Cloud {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let requests = Arc::new(Mutex::new(Vec::new()));
        let stop = Arc::new(AtomicBool::new(false));
        let gets = Arc::new(gets);
        let (log, halt, base) = (requests.clone(), stop.clone(), url.clone());
        std::thread::spawn(move || {
            while !halt.load(Ordering::Relaxed) {
                let Ok((mut socket, _)) = listener.accept() else {
                    std::thread::sleep(Duration::from_millis(5));
                    continue;
                };
                let (log, gets, base) = (log.clone(), gets.clone(), base.clone());
                std::thread::spawn(move || {
                    socket.set_nonblocking(false).unwrap();
                    socket
                        .set_read_timeout(Some(Duration::from_secs(5)))
                        .unwrap();
                    let mut request = Vec::new();
                    let mut buf = [0; 4096];
                    loop {
                        let n = socket.read(&mut buf).unwrap_or(0);
                        if n == 0 {
                            break;
                        }
                        request.extend_from_slice(&buf[..n]);
                        if let Some(end) = request.windows(4).position(|w| w == b"\r\n\r\n") {
                            let head =
                                String::from_utf8_lossy(&request[..end]).to_ascii_lowercase();
                            let length: usize = head
                                .lines()
                                .find_map(|l| {
                                    l.strip_prefix("content-length:")?.trim().parse().ok()
                                })
                                .unwrap_or(0);
                            if request.len() >= end + 4 + length {
                                break;
                            }
                        }
                    }
                    let request = String::from_utf8_lossy(&request).into_owned();
                    log.lock().unwrap().push(request.clone());
                    let line = request.lines().next().unwrap_or_default().to_string();
                    let reply = if line.starts_with("POST") {
                        let ask: serde_json::Value =
                            serde_json::from_str(request.split("\r\n\r\n").nth(1).unwrap_or("{}"))
                                .unwrap_or_default();
                        let records: Vec<serde_json::Value> = ask["services"]
                            .as_array()
                            .into_iter()
                            .flatten()
                            .map(|s| {
                                json!({"service": s["service"], "hash": s["hash"],
                                       "url": format!("{base}/rows/{}/{}", s["service"].as_str().unwrap(), s["hash"].as_str().unwrap())})
                            })
                            .collect();
                        Reply::Ok(serde_json::to_vec(&json!({"records": records})).unwrap())
                    } else {
                        let service = line.split('/').nth(2).unwrap_or_default().to_string();
                        match gets.iter().find(|(name, _)| *name == service) {
                            Some((_, Reply::Ok(bytes))) => Reply::Ok(bytes.clone()),
                            Some((_, Reply::Status(status))) => Reply::Status(status),
                            Some((_, Reply::Hang)) => Reply::Hang,
                            None => Reply::Status("404 Not Found"),
                        }
                    };
                    match reply {
                        Reply::Hang => std::thread::sleep(Duration::from_secs(3)),
                        Reply::Status(status) => {
                            let _ = socket.write_all(
                                format!("HTTP/1.1 {status}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
                                    .as_bytes(),
                            );
                        }
                        Reply::Ok(body) => {
                            let _ = socket.write_all(
                                format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len())
                                    .as_bytes(),
                            );
                            let _ = socket.write_all(&body);
                        }
                    }
                });
            }
        });
        Cloud {
            url,
            requests,
            stop,
        }
    }

    fn requests(&self) -> Vec<String> {
        self.requests.lock().unwrap().clone()
    }

    fn posts(&self) -> Vec<serde_json::Value> {
        self.requests()
            .iter()
            .filter(|r| r.starts_with("POST"))
            .map(|r| serde_json::from_str(r.split("\r\n\r\n").nth(1).unwrap()).unwrap())
            .collect()
    }
}

impl Drop for Cloud {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

/// `service`'s blob at `commit`, naming `bytes` as its rows walked by `stamp`.
fn with_rows(service: &str, commit: &str, bytes: &[u8], stamp: &str) -> CloudRepoData {
    let mut stored = named_blob("api", service, commit);
    let (sha256, len) = crate::analysis_job::digest(bytes);
    stored.position_rows = Some(PositionRowsRef {
        sha256,
        bytes: len as u64,
        walked_by: stamp.to_string(),
        walked_at: commit.to_string(),
    });
    stored
}

/// A snapshot of `example/api` (project `p`) holding `blobs`, checked out at
/// `/w/api`.
fn input_of(blobs: Vec<CloudRepoData>) -> HostedInput {
    let mut metadata = resolution();
    metadata["repos"][0]["services"] = json!(
        blobs
            .iter()
            .map(|b| json!({"service": service_of(b), "hash": b.commit_hash,
                            "updated_at": null, "scanner_version": null}))
            .collect::<Vec<_>>()
    );
    HostedInput {
        snapshot: Some(Snapshot {
            identity: "test".into(),
            checked_at: "now".into(),
            resolution: Resolution::parse(metadata).unwrap(),
            projects: BTreeMap::from([("p".into(), blobs)]),
            stored_rows: BTreeMap::new(),
        }),
        failure: None,
        remotes: BTreeMap::from([(PathBuf::from("/w/api"), "example/api".into())]),
        unnamed: BTreeMap::new(),
        downloads: None,
    }
}

fn checkout() -> Vec<PathBuf> {
    vec![PathBuf::from("/w/api")]
}

/// Where the re-check's re-scan reads `service`'s rows, under `positions`.
fn stem(positions: &Path, service: &str) -> PathBuf {
    kept_path_from(Some(positions), None, "api", Some(service)).unwrap()
}

async fn run_against(
    cloud: &Cloud,
    input: &HostedInput,
    repos: &[PathBuf],
    positions: &Path,
    deadline: Duration,
) -> Option<rows_download::Report> {
    rows_download::run(
        &reader(cloud.url.clone()),
        &credential("secret"),
        input,
        repos,
        positions,
        STAMP,
        deadline,
    )
    .await
}

const LONG: Duration = Duration::from_secs(10);

#[tokio::test]
async fn the_ask_names_the_repo_and_services_and_the_bytes_land_with_their_record() {
    let cloud = Cloud::serve(vec![("api", Reply::Ok(b"rows-api".to_vec()))]);
    let dir = tempfile::tempdir().unwrap();
    let input = input_of(vec![with_rows("api", COMMIT, b"rows-api", STAMP)]);
    let report = run_against(&cloud, &input, &checkout(), dir.path(), LONG)
        .await
        .unwrap();
    assert_eq!((report.fetched, report.asked), (1, 1));
    let post = &cloud.requests()[0];
    assert!(
        post.to_ascii_lowercase()
            .contains("authorization: bearer secret")
    );
    assert_eq!(
        cloud.posts(),
        vec![
            json!({"action": "get-position-rows", "project_id": "p", "repo": "api",
                    "services": [{"service": "api", "hash": COMMIT}]})
        ]
    );
    let rows = stem(dir.path(), "api");
    assert_eq!(std::fs::read(&rows).unwrap(), b"rows-api");
    assert_eq!(
        std::fs::read_to_string(walked_at_path(&rows)).unwrap(),
        format!("{STAMP}\n{COMMIT}\n")
    );
    assert!(!dir.path().join(rows_download::LOCK_FILE).exists());
}

#[tokio::test]
async fn rows_another_stamp_walked_are_not_asked_for() {
    let cloud = Cloud::serve(vec![]);
    let dir = tempfile::tempdir().unwrap();
    let input = input_of(vec![with_rows("api", COMMIT, b"x", "0.3.230 c4c3de87")]);
    let report = run_against(&cloud, &input, &checkout(), dir.path(), LONG)
        .await
        .unwrap();
    assert_eq!((report.other_stamp, report.asked), (1, 0));
    assert!(cloud.requests().is_empty(), "no network call");
    assert!(!stem(dir.path(), "api").exists());
}

#[tokio::test]
async fn a_file_holding_the_stored_bytes_is_not_fetched_again_and_its_record_moves() {
    let cloud = Cloud::serve(vec![]);
    let dir = tempfile::tempdir().unwrap();
    let rows = stem(dir.path(), "api");
    assert!(crate::position_rows::write_fetched(
        &rows,
        b"rows-api",
        STAMP,
        "older"
    ));
    // A changed-only hosted scan restamped the blob at a newer commit, same bytes.
    let input = input_of(vec![with_rows("api", COMMIT, b"rows-api", STAMP)]);
    let report = run_against(&cloud, &input, &checkout(), dir.path(), LONG)
        .await
        .unwrap();
    assert_eq!((report.held, report.asked, report.fetched), (1, 0, 0));
    assert!(
        cloud.requests().is_empty(),
        "nothing asked when everything is held"
    );
    assert_eq!(
        std::fs::read_to_string(walked_at_path(&rows)).unwrap(),
        format!("{STAMP}\n{COMMIT}\n")
    );
}

#[tokio::test]
async fn only_what_is_not_held_is_asked_for() {
    let cloud = Cloud::serve(vec![("worker", Reply::Ok(b"rows-worker".to_vec()))]);
    let dir = tempfile::tempdir().unwrap();
    assert!(crate::position_rows::write_fetched(
        &stem(dir.path(), "api"),
        b"rows-api",
        STAMP,
        COMMIT
    ));
    let input = input_of(vec![
        with_rows("api", COMMIT, b"rows-api", STAMP),
        with_rows("worker", COMMIT, b"rows-worker", STAMP),
    ]);
    run_against(&cloud, &input, &checkout(), dir.path(), LONG)
        .await
        .unwrap();
    assert_eq!(
        cloud.posts()[0]["services"],
        json!([{"service": "worker", "hash": COMMIT}])
    );
    assert!(stem(dir.path(), "worker").is_file());
}

#[tokio::test]
async fn a_refusal_a_missing_record_and_a_wrong_digest_each_leave_no_file() {
    let cloud = Cloud::serve(vec![
        ("api", Reply::Status("403 Forbidden")),
        ("worker", Reply::Status("404 Not Found")),
        ("web", Reply::Ok(b"not what the blob names".to_vec())),
        ("jobs", Reply::Ok(b"rows-jobs".to_vec())),
    ]);
    let dir = tempfile::tempdir().unwrap();
    let input = input_of(vec![
        with_rows("api", COMMIT, b"rows-api", STAMP),
        with_rows("worker", COMMIT, b"rows-worker", STAMP),
        with_rows("web", COMMIT, b"rows-web", STAMP),
        with_rows("jobs", COMMIT, b"rows-jobs", STAMP),
    ]);
    let report = run_against(&cloud, &input, &checkout(), dir.path(), LONG)
        .await
        .unwrap();
    assert_eq!((report.asked, report.fetched), (4, 1));
    for service in ["api", "worker", "web"] {
        let rows = stem(dir.path(), service);
        assert!(
            !rows.exists() && !walked_at_path(&rows).exists(),
            "{service}"
        );
    }
    assert!(stem(dir.path(), "jobs").is_file());
}

#[tokio::test]
async fn a_cloud_that_refuses_the_ask_costs_nothing_but_the_rows() {
    let cloud = Cloud::serve(vec![]);
    let dir = tempfile::tempdir().unwrap();
    // An unreachable endpoint: the reader cannot connect.
    let unreachable = reader("http://127.0.0.1:1".into());
    let input = input_of(vec![with_rows("api", COMMIT, b"rows-api", STAMP)]);
    let report = rows_download::run(
        &unreachable,
        &credential("secret"),
        &input,
        &checkout(),
        dir.path(),
        STAMP,
        LONG,
    )
    .await
    .unwrap();
    assert_eq!((report.asked, report.fetched), (1, 0));
    drop(cloud);
}

#[tokio::test]
async fn services_of_a_repo_not_checked_out_are_not_asked_for() {
    let cloud = Cloud::serve(vec![]);
    let dir = tempfile::tempdir().unwrap();
    let input = input_of(vec![with_rows("api", COMMIT, b"rows-api", STAMP)]);
    let report = run_against(
        &cloud,
        &input,
        &[PathBuf::from("/w/elsewhere")],
        dir.path(),
        LONG,
    )
    .await
    .unwrap();
    assert_eq!((report.asked, report.pruned), (0, 0));
    assert!(cloud.requests().is_empty());
}

#[test]
fn pruning_removes_a_stale_stem_and_a_wrong_commit_and_keeps_a_matching_file() {
    let dir = tempfile::tempdir().unwrap();
    let positions = dir.path();
    let input = input_of(vec![
        with_rows("api", COMMIT, b"a", STAMP),
        with_rows("worker", COMMIT, b"w", STAMP),
    ]);
    // Matches its blob.
    assert!(crate::position_rows::write_fetched(
        &stem(positions, "api"),
        b"a",
        STAMP,
        COMMIT
    ));
    // This machine's own walk at an older commit: never matches again.
    assert!(crate::position_rows::write_fetched(
        &stem(positions, "worker"),
        b"w",
        STAMP,
        "older"
    ));
    // A service the snapshot no longer has.
    assert!(crate::position_rows::write_fetched(
        &stem(positions, "gone"),
        b"g",
        STAMP,
        COMMIT
    ));
    // A record whose rows are gone, a lock, and a file that is none of ours.
    std::fs::write(positions.join("orphan.jsonl.gz.at"), "x\ny\n").unwrap();
    std::fs::write(positions.join(rows_download::LOCK_FILE), "").unwrap();
    std::fs::write(positions.join("notes.txt"), "keep").unwrap();
    let plan = rows_download::plan(&input, &checkout(), positions, "other stamp");
    assert_eq!(rows_download::prune(positions, &plan), 2);
    assert!(stem(positions, "api").is_file());
    assert!(!stem(positions, "worker").exists());
    assert!(!walked_at_path(&stem(positions, "worker")).exists());
    assert!(!stem(positions, "gone").exists());
    assert!(!positions.join("orphan.jsonl.gz.at").exists());
    assert!(positions.join(rows_download::LOCK_FILE).exists());
    assert!(positions.join("notes.txt").exists());
}

#[tokio::test]
async fn a_cloud_that_never_answers_stops_the_step_at_its_deadline() {
    let cloud = Cloud::serve(vec![("api", Reply::Hang)]);
    let dir = tempfile::tempdir().unwrap();
    let input = input_of(vec![with_rows("api", COMMIT, b"rows-api", STAMP)]);
    let started = std::time::Instant::now();
    let report = run_against(
        &cloud,
        &input,
        &checkout(),
        dir.path(),
        Duration::from_millis(300),
    )
    .await
    .unwrap();
    assert!(report.timed_out && report.fetched == 0);
    assert!(started.elapsed() < Duration::from_secs(2));
    assert!(!stem(dir.path(), "api").exists());
    assert!(
        !dir.path().join(rows_download::LOCK_FILE).exists(),
        "the lock goes with the run"
    );
}

#[tokio::test]
async fn two_fetches_at_once_leave_one_result() {
    let cloud = Cloud::serve(vec![("api", Reply::Hang)]);
    let dir = tempfile::tempdir().unwrap();
    let input = input_of(vec![with_rows("api", COMMIT, b"rows-api", STAMP)]);
    let positions = dir.path().to_path_buf();
    let repos = checkout();
    let first = run_against(
        &cloud,
        &input,
        &repos,
        &positions,
        Duration::from_millis(1500),
    );
    let second = async {
        tokio::time::sleep(Duration::from_millis(300)).await;
        run_against(&cloud, &input, &repos, &positions, LONG).await
    };
    let (first, second) = tokio::join!(first, second);
    assert!(first.is_some(), "the first run held the lock");
    assert!(second.is_none(), "the second was skipped, not waited on");
    assert_eq!(cloud.posts().len(), 1, "one ask in all");
}

#[test]
fn a_lock_older_than_a_minute_is_ignored_and_a_fresh_one_is_not() {
    let dir = tempfile::tempdir().unwrap();
    let lock = rows_download::Lock::take(dir.path()).unwrap();
    assert!(rows_download::Lock::take(dir.path()).is_none());
    drop(lock);
    assert!(!dir.path().join(rows_download::LOCK_FILE).exists());
    let path = dir.path().join(rows_download::LOCK_FILE);
    let file = std::fs::File::create(&path).unwrap();
    file.set_modified(std::time::SystemTime::now() - Duration::from_secs(120))
        .unwrap();
    assert!(
        rows_download::Lock::take(dir.path()).is_some(),
        "a dead holder's lock is replaced"
    );
}

/// Where the rows go is where the re-check's re-scan looks: the same stem, under
/// the name `get_repository_name` gives a checkout (`LOCAL_REPO_NAME_ENV`, the
/// directory's label), and the service name the scan carries.
#[test]
fn the_rows_land_where_the_rescan_reads_them() {
    let dir = tempfile::tempdir().unwrap();
    let input = input_of(vec![with_rows("api", COMMIT, b"rows-api", STAMP)]);
    let plan = rows_download::plan(&input, &checkout(), dir.path(), STAMP);
    let label = super::super::super::index::repo_label(Path::new("/w/api"));
    // What the re-scan's name for the repo is, given the label the re-check passes it.
    let scanned_as =
        crate::utils::repository_name_from("/some/linked/worktree", None, None, Some(&label));
    assert_eq!(scanned_as, "api");
    let scan_reads = crate::position_rows::fetched_path_from(
        Some(dir.path()),
        Path::new("/unused"),
        &scanned_as,
        Some("api"),
    );
    assert_eq!(plan.asks_paths(), vec![scan_reads]);
}
