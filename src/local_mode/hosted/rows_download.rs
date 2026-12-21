//! This machine's copy of the cloud's position rows (carrick#3245).
//!
//! The cloud scan stores each service's walk rows beside its index blob, and
//! the blob names them (`position_rows`). A machine that holds them reads a
//! carried service's rows instead of walking it again on `check --changed`
//! (`walk_lane::reuse`). `carrick refresh` therefore puts the rows this build
//! can use into `.carrick/positions/`, under the stem the re-check's re-scan
//! reads them by, beside the `.at` record that vouches for them.
//!
//! The step is best effort under [`DEADLINE`]: rows are not needed to answer a
//! read, and a refusal, a timeout or a bad digest leaves that service to be
//! walked, as before. It never fails the refresh. The cloud side is the
//! existing `get-position-rows` action (carrick-cloud `lambdas/check-or-upload/
//! index.ts`, `handleGetRecords`).
//!
//! Which process runs it: a typed `carrick refresh` runs it inline. The hook's
//! background refresh runs under the re-check runner's lock, which a waiting
//! check must never wait on rows for, so the runner starts the hidden rows-only
//! mode after it has released the lock (`rechecks.ts`, `askJob`'s runner).

use super::{Credential, HostedInput, Reader, Workspace, stored_service};
use crate::cloud_storage::{CloudRepoData, POSITION_ROWS_CAP_BYTES, PositionRowsRef};
use crate::position_rows::{POSITIONS_DIR, kept_path_from, walked_at_path, write_fetched};
use futures::StreamExt;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::Duration;
use tracing::debug;

/// The whole step's deadline, as the scan's own fetch has
/// (`engine::POSITION_ROWS_FETCH_DEADLINE`).
pub(super) const DEADLINE: Duration = Duration::from_secs(20);

/// A rows fetch lock older than this is ignored: its holder died.
const LOCK_STALE: Duration = Duration::from_secs(60);

/// The lock file's name, in the positions directory. It is neither a rows
/// file nor a record, so no reader and no pruning looks at it.
pub(super) const LOCK_FILE: &str = ".rows.lock";

/// `get-position-rows` takes 1 to 200 entries of one repo per call.
const ENTRIES_PER_CALL: usize = 200;

/// GETs in flight at once.
const PARALLEL: usize = 4;

/// One service whose rows this machine asks for.
pub(super) struct Wanted {
    project_id: String,
    /// The hosted repo's basename, which the cloud keys the object by.
    repo: String,
    /// `indexed_service_slug`, the cloud's own key for the service.
    service: String,
    blob: CloudRepoData,
    reference: PositionRowsRef,
    path: PathBuf,
}

/// What a refresh settles to do about the rows of the snapshot's services.
#[derive(Default)]
pub(super) struct Plan {
    pub(super) asks: Vec<Wanted>,
    /// Services of the snapshot, whatever their rows.
    pub(super) total: usize,
    /// Services whose file already holds the stored bytes.
    pub(super) held: usize,
    /// Services whose rows another build's walk wrote: never downloaded.
    pub(super) other_stamp: usize,
    /// Every local service's rows file with the commit its blob stands at.
    keep: BTreeMap<PathBuf, String>,
}

#[cfg(test)]
impl Plan {
    pub(super) fn asks_paths(&self) -> Vec<PathBuf> {
        self.asks.iter().map(|wanted| wanted.path.clone()).collect()
    }
}

/// What one run did, for the debug line.
#[derive(Default, Debug, PartialEq, Eq)]
pub(super) struct Report {
    pub(super) fetched: usize,
    pub(super) asked: usize,
    pub(super) held: usize,
    pub(super) other_stamp: usize,
    pub(super) pruned: usize,
    pub(super) bytes: usize,
    pub(super) timed_out: bool,
}

impl Report {
    pub(super) fn line(&self, millis: u128) -> String {
        format!(
            "position rows: fetched {} of {} ({} KB, {} ms), {} already held, {} other stamp, \
             {} pruned{}",
            self.fetched,
            self.asked,
            self.bytes / 1024,
            millis,
            self.held,
            self.other_stamp,
            self.pruned,
            if self.timed_out {
                ", stopped at the deadline"
            } else {
                ""
            }
        )
    }
}

/// The two lines of a `.at` record a fetched file carries.
fn record_text(reference: &PositionRowsRef, commit: &str) -> String {
    format!("{}\n{commit}\n", reference.walked_by)
}

/// Whether the file at `path` holds exactly the bytes `reference` names.
fn holds_bytes(path: &Path, reference: &PositionRowsRef) -> bool {
    std::fs::metadata(path).is_ok_and(|meta| meta.len() == reference.bytes)
        && std::fs::read(path).is_ok_and(|bytes| {
            let (sha256, len) = crate::analysis_job::digest(&bytes);
            len as u64 == reference.bytes && sha256 == reference.sha256
        })
}

/// What to fetch for the services of the snapshot whose repos are checked out
/// in `repos`, writing under `positions`, for rows walked by `stamp`.
///
/// A file that already holds the stored bytes is not fetched again; only its
/// `.at` moves to the blob's commit, because a changed-only hosted scan
/// restamps a carried blob at a newer commit with the same bytes. Skipping by
/// the record instead would download every restamped service on every push.
pub(super) fn plan(input: &HostedInput, repos: &[PathBuf], positions: &Path, stamp: &str) -> Plan {
    let mut plan = Plan::default();
    for path in repos {
        let Some(repo) = input.repo(path).filter(|repo| repo.connected) else {
            continue;
        };
        let Some(project_id) = repo.project_id.clone() else {
            continue;
        };
        let basename = repo
            .full_name
            .rsplit('/')
            .next()
            .unwrap_or_default()
            .to_string();
        for blob in input.local_blobs(path) {
            plan.total += 1;
            // The stem the re-check's re-scan reads, under the indexed repo's
            // name (`blob.repo_name` is the local label here).
            let Some(rows) = kept_path_from(
                Some(positions),
                None,
                &blob.repo_name,
                blob.service_name.as_deref(),
            ) else {
                continue;
            };
            plan.keep.insert(rows.clone(), blob.commit_hash.clone());
            let Some(reference) = blob.position_rows.clone() else {
                continue;
            };
            if reference.walked_by != stamp {
                plan.other_stamp += 1;
                continue;
            }
            if holds_bytes(&rows, &reference) {
                plan.held += 1;
                let record = walked_at_path(&rows);
                let wanted = record_text(&reference, &blob.commit_hash);
                if std::fs::read_to_string(&record).ok().as_deref() != Some(wanted.as_str()) {
                    let _ = std::fs::write(&record, wanted);
                }
                continue;
            }
            plan.asks.push(Wanted {
                project_id: project_id.clone(),
                repo: basename.clone(),
                service: stored_service(blob.service_name.as_deref(), &basename),
                blob,
                reference,
                path: rows,
            });
        }
    }
    plan
}

/// Delete what can never match again: a rows file whose stem is no local
/// service of the snapshot, or whose record names a commit other than its
/// blob's (a machine's own walk at an older commit included), and a record
/// with no rows file. Returns how many rows files went.
pub(super) fn prune(positions: &Path, plan: &Plan) -> usize {
    if plan.total == 0 {
        return 0;
    }
    let Ok(entries) = std::fs::read_dir(positions) else {
        return 0;
    };
    let mut pruned = 0;
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.ends_with(".jsonl.gz.at") {
            let rows = path.with_file_name(name.trim_end_matches(".at"));
            if !rows.exists() {
                let _ = std::fs::remove_file(&path);
            }
            continue;
        }
        if !name.ends_with(".jsonl.gz") {
            continue;
        }
        let commit = std::fs::read_to_string(walked_at_path(&path))
            .ok()
            .and_then(|record| record.lines().nth(1).map(str::to_string));
        let current = plan
            .keep
            .get(&path)
            .is_some_and(|wanted| commit.as_deref() == Some(wanted.as_str()));
        if !current {
            let _ = std::fs::remove_file(walked_at_path(&path));
            let _ = std::fs::remove_file(&path);
            pruned += 1;
        }
    }
    pruned
}

/// One rows fetch at a time per workspace: a file taken create-exclusive,
/// skipped (never waited on) while another run holds it, ignored when older
/// than [`LOCK_STALE`], and removed when its run ends.
pub(super) struct Lock(PathBuf);

impl Lock {
    pub(super) fn take(positions: &Path) -> Option<Lock> {
        std::fs::create_dir_all(positions).ok()?;
        let path = positions.join(LOCK_FILE);
        for _ in 0..2 {
            match std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&path)
            {
                Ok(_) => return Some(Lock(path)),
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
                    let stale = std::fs::metadata(&path)
                        .and_then(|meta| meta.modified())
                        .ok()
                        .and_then(|at| at.elapsed().ok())
                        .is_some_and(|age| age > LOCK_STALE);
                    if !stale {
                        return None;
                    }
                    let _ = std::fs::remove_file(&path);
                }
                Err(_) => return None,
            }
        }
        None
    }
}

impl Drop for Lock {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

#[derive(serde::Deserialize)]
struct Presigned {
    #[serde(default)]
    records: Vec<PresignedRecord>,
}

#[derive(serde::Deserialize)]
struct PresignedRecord {
    service: String,
    hash: String,
    url: String,
}

impl Reader {
    /// The presigned GET of each record `get-position-rows` answers, for the
    /// services of one repo. Any failure answers none.
    async fn position_rows(
        &self,
        credential: &Credential,
        project_id: &str,
        repo: &str,
        entries: &[&Wanted],
    ) -> Vec<PresignedRecord> {
        let services: Vec<serde_json::Value> = entries
            .iter()
            .map(|wanted| {
                serde_json::json!({"service": wanted.service, "hash": wanted.blob.commit_hash})
            })
            .collect();
        let body = serde_json::json!({
            "action": "get-position-rows",
            "project_id": project_id,
            "repo": repo,
            "services": services,
        });
        let Ok(value) = self.post(credential, body).await else {
            return Vec::new();
        };
        serde_json::from_value::<Presigned>(value)
            .map(|answer| answer.records)
            .unwrap_or_default()
    }

    /// The raw bytes behind one presigned URL, up to the record cap. A 403 and
    /// a 404 both mean there is no record (`handleGetRecords`).
    async fn rows_bytes(&self, url: &str) -> Option<Vec<u8>> {
        let url = self.secure_url(url).ok()?;
        let mut response = self.client.get(url).send().await.ok()?;
        if !response.status().is_success() {
            return None;
        }
        let mut bytes = Vec::new();
        while let Some(chunk) = response.chunk().await.ok()? {
            if bytes.len().saturating_add(chunk.len()) > POSITION_ROWS_CAP_BYTES {
                return None;
            }
            bytes.extend_from_slice(&chunk);
        }
        Some(bytes)
    }

    /// Fetch what `plan` asks for and land each record that matches its
    /// blob's digest and length. Returns how many landed and their bytes.
    async fn download_rows(&self, credential: &Credential, plan: &Plan) -> (usize, usize) {
        let mut by_repo: BTreeMap<(&str, &str), Vec<&Wanted>> = BTreeMap::new();
        for wanted in &plan.asks {
            by_repo
                .entry((wanted.project_id.as_str(), wanted.repo.as_str()))
                .or_default()
                .push(wanted);
        }
        let mut fetches = Vec::new();
        for ((project_id, repo), entries) in by_repo {
            for chunk in entries.chunks(ENTRIES_PER_CALL) {
                for record in self
                    .position_rows(credential, project_id, repo, chunk)
                    .await
                {
                    if let Some(wanted) = chunk.iter().find(|wanted| {
                        wanted.service == record.service && wanted.blob.commit_hash == record.hash
                    }) {
                        fetches.push((*wanted, record.url));
                    }
                }
            }
        }
        let mut landed = (0, 0);
        let mut stream = futures::stream::iter(
            fetches
                .into_iter()
                .map(|(wanted, url)| async move { (wanted, self.rows_bytes(&url).await) }),
        )
        .buffer_unordered(PARALLEL);
        while let Some((wanted, bytes)) = stream.next().await {
            let Some(bytes) = bytes else { continue };
            if !crate::cloud_storage::position_rows_match(&bytes, &wanted.reference) {
                continue;
            }
            if write_fetched(
                &wanted.path,
                &bytes,
                &wanted.reference.walked_by,
                &wanted.blob.commit_hash,
            ) {
                landed.0 += 1;
                landed.1 += bytes.len();
            }
        }
        landed
    }
}

/// The whole step over `input`: lock, plan, prune, fetch under `deadline`.
/// `None` when another run holds the lock.
pub(super) async fn run(
    reader: &Reader,
    credential: &Credential,
    input: &HostedInput,
    repos: &[PathBuf],
    positions: &Path,
    stamp: &str,
    deadline: Duration,
) -> Option<Report> {
    let _lock = Lock::take(positions)?;
    let plan = plan(input, repos, positions, stamp);
    let mut report = Report {
        asked: plan.asks.len(),
        held: plan.held,
        other_stamp: plan.other_stamp,
        pruned: prune(positions, &plan),
        ..Report::default()
    };
    if plan.asks.is_empty() {
        return Some(report);
    }
    match tokio::time::timeout(deadline, reader.download_rows(credential, &plan)).await {
        Ok((landed, bytes)) => {
            report.fetched = landed;
            report.bytes = bytes;
        }
        Err(_) => report.timed_out = true,
    }
    Some(report)
}

/// The step as a refresh runs it: best effort, silent but for one debug line,
/// and never a failure. Reads the snapshot this machine holds (the credential
/// gate included), so a refresh that moved nothing still fetches what is
/// missing, and one with no snapshot does nothing.
pub(in crate::local_mode) fn fetch(workspace: &Workspace) {
    let input = super::cached(workspace);
    if input.snapshot.is_none() {
        return;
    }
    let Ok(Some(credential)) = Credential::load() else {
        return;
    };
    let repos = workspace.repos.clone();
    let positions = workspace.index_dir().join(POSITIONS_DIR);
    let stamp = crate::position_rows::current_walk_stamp();
    let started = std::time::Instant::now();
    let report = std::thread::spawn(move || {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .ok()?;
        let reader = Reader::new().ok()?;
        runtime.block_on(run(
            &reader,
            &credential,
            &input,
            &repos,
            &positions,
            &stamp,
            DEADLINE,
        ))
    })
    .join()
    .ok()
    .flatten();
    if let Some(report) = report {
        debug!("{}", report.line(started.elapsed().as_millis()));
    }
}
