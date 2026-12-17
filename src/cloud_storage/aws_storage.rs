use crate::agent_service::is_oidc_rejection;
use crate::cloud_storage::{
    CloudRepoData, CloudStorage, JobSubmission, PositionRowsObject, PositionRowsRef, RunContext,
    RunStart, StorageError, TypeReachObject, TypeReachRecord, TypeReachRef, UnanalysedFile,
    UploadOutcome, decode_type_reach, position_rows_match,
};
use crate::credentials::CloudAuth;
use crate::oidc::OidcProvider;
use async_trait::async_trait;
use reqwest::Client;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::time::Duration;
use tracing::{debug, info, warn};

/// Total per-request deadline. Generous because uploads can carry multi-MB
/// payloads over slow CI links, but bounded so a hung connection can't stall
/// the scan until the CI job timeout.
const REQUEST_TIMEOUT: Duration = Duration::from_secs(120);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);

/// Retries after the first attempt for transient failures (network errors,
/// 408/429/5xx). A scan's cloud calls bookend a long, expensive analysis, so
/// one Lambda cold start or load-balancer blip must not discard the run.
const MAX_TRANSIENT_RETRIES: u32 = 3;

/// Retries after the first attempt for the actions that write the cloud index.
/// A 5xx on a write is ambiguous: the gateway cuts the connection at its
/// integration timeout while the handler keeps running, so the write may
/// already have landed (carrick#536 — a `store-metadata` answered 200 after
/// 118s, long past the 30s gateway cut, and each blind retry re-ran the whole
/// embed). The cloud recognises a duplicate arriving after the row is durable
/// and answers it cheaply, so one retry is worth making. A storm of them is
/// not: on the measured incident four attempts did the same expensive work
/// four times and the scan was still reported as failed.
const MAX_WRITE_RETRIES: u32 = 1;

/// The actions that write the cloud index. Everything else is a read (or a
/// mint) and is safely repeatable, so it keeps the full retry budget.
const WRITE_ACTIONS: [&str; 2] = ["complete-upload", "store-metadata"];

fn is_write_action(action: &str) -> bool {
    WRITE_ACTIONS.contains(&action)
}

/// Retry budget for an action. Unknown actions are treated as reads.
fn max_retries_for_action(action: &str) -> u32 {
    if is_write_action(action) {
        MAX_WRITE_RETRIES
    } else {
        MAX_TRANSIENT_RETRIES
    }
}

/// Whether the request behind a failure could still be running on the cloud.
///
/// A transport error (the gateway cut the connection, or the client's own
/// deadline passed) and a 5xx both leave a handler that may be mid-write: the
/// HTTP API integration ceiling is 30 s and the lambda's own is longer, so the
/// response is lost while the write goes on (carrick#1067; on 2026-09-14 it
/// landed 25 s after the cut). A 408 or a 429 is the edge refusing, and
/// nothing is running behind it.
///
/// The prompt calls draw the same line for a file analysis whose last attempt
/// got no answer from its lambda ([`crate::agent_service`], carrick#1897).
pub(crate) fn handler_may_still_run(status: Option<reqwest::StatusCode>) -> bool {
    match status {
        Some(status) => status.is_server_error(),
        // No status at all: the request failed in transport, having already
        // been sent.
        None => true,
    }
}

/// The error a write action's caller sees when an attempt's outcome was never
/// observed — either the budget ran out on a transient failure, or a later
/// attempt was refused after an earlier one went unanswered.
///
/// Not a message: the engine answers this by asking the cloud what it holds
/// (`CloudStorage::index_landed`) rather than by ending the run, so the two
/// facts it needs to decide — which action, and whether anything may still be
/// running behind it — are carried in the value (carrick#1067).
fn uncertain_write(action: &str, message: String, handler_may_still_run: bool) -> StorageError {
    StorageError::UncertainWrite(crate::cloud_storage::UncertainWrite {
        action: action.to_string(),
        handler_may_still_run,
        message,
    })
}

/// The error a caller sees once the retry budget is spent. On a write action
/// the failure is ambiguous rather than final, and saying so is what stops the
/// next reader from assuming the index is stale and forcing a re-scan.
fn retry_exhausted_message(action: &str, transient_error: &str, attempts: u32) -> String {
    if is_write_action(action) {
        format!(
            "{} (after {} attempts on '{}'). This action writes the index, and a response \
             lost to a gateway timeout does not mean the write was lost — the index may \
             already be current at this commit. Check it before re-running the scan.",
            transient_error, attempts, action
        )
    } else {
        format!("{} (after {} attempts)", transient_error, attempts)
    }
}

/// Above this serialized size, CloudRepoData is PUT to a presigned S3
/// staging URL instead of being inlined in the request body (carrick#486).
/// The inline path dies at two walls: API Gateway rejects bodies over 10 MB
/// with a 413, and the Lambda event cap (6,291,556 bytes minus ~7.6% JSON
/// envelope escaping, so ~5.8 MB effective) surfaces as an unattributable
/// 500. 4 MB leaves margin under the lower wall; one class-heavy service in
/// a large monorepo measured past 10 MB after #483.
pub(crate) const INLINE_PAYLOAD_LIMIT_BYTES: usize = 4 * 1024 * 1024;

/// The most files one write names in `unanalysed_files` (carrick#1955).
///
/// The cloud refuses a longer list as malformed, `400 validation_failed`,
/// which is not sent again, so a service that lost more files than this
/// reached no index at all where it should have landed pending. The rule is
/// the cloud's: `MAX_UNANALYSED_FILES` in carrick-cloud
/// `lambdas/check-or-upload/laptop_upload.js`, which calls the list a
/// diagnostic and not a payload. What the cloud reads of it is whether it is
/// empty (the first-scan partial rule), how long it is (a log line and the
/// record of a refused write), and the entries it echoes back. Nothing there
/// needs every entry, so a list cut to the bound decides the write exactly as
/// the whole one would.
///
/// The count goes beside the list as `unanalysed_total`, and the cloud
/// answers the same key on its 200 partial and its 409 (carrick-cloud
/// `docs/internal/reference/laptop-scan-seam.md` §4). The list is cut for
/// every cloud: one that reads the count still takes no more entries.
pub(crate) const MAX_UNANALYSED_FILES_SENT: usize = 500;

/// What a write says about the files its service lost.
#[derive(Debug, Default, PartialEq, Eq)]
struct LostFilesSent {
    /// The files it names, `unanalysed_files` on the body. `None` when the
    /// service lost none.
    named: Option<Vec<UnanalysedFile>>,
    /// How many the service lost, `unanalysed_total` on the body, and only
    /// when the write names fewer than that. The cloud's write actions read
    /// the body field by field and refuse no key they do not know, so a
    /// cloud that has never heard of this one ignores it.
    total: Option<usize>,
}

/// A count as an answer may carry it: a whole number, or nothing. A cloud
/// that does not send the key, and anything that is not a whole number, read
/// as nothing, so an answer is never refused over its count.
fn whole_number_or_nothing<'de, D>(deserializer: D) -> Result<Option<usize>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let value = Option::<serde_json::Value>::deserialize(deserializer)?;
    Ok(value
        .as_ref()
        .and_then(serde_json::Value::as_u64)
        .and_then(|count| usize::try_from(count).ok()))
}

/// What a write sends of `lost`, the files its service lost
/// ([`MAX_UNANALYSED_FILES_SENT`]).
///
/// A list within the bound goes exactly as it is, so such a write's body is
/// byte for byte what it was. A longer one is put in path order, so that
/// every write of a run names the same files, cut to the bound, and sent with
/// the true total beside it.
fn lost_files_to_send(mut lost: Vec<UnanalysedFile>) -> LostFilesSent {
    if lost.is_empty() {
        return LostFilesSent::default();
    }
    if lost.len() <= MAX_UNANALYSED_FILES_SENT {
        return LostFilesSent {
            named: Some(lost),
            total: None,
        };
    }
    let total = lost.len();
    lost.sort_by(|a, b| a.path.cmp(&b.path));
    lost.truncate(MAX_UNANALYSED_FILES_SENT);
    LostFilesSent {
        named: Some(lost),
        total: Some(total),
    }
}

/// The line a run prints when a write names fewer files than its service
/// lost: how many there are, how many it names and why, and where the rest
/// are named.
fn lost_files_cut_line(service: &str, total: usize) -> String {
    format!(
        "{service} has {total} files with no analysis. Its upload names the first \
         {MAX_UNANALYSED_FILES_SENT} by path, the most Carrick Cloud takes, and states the total. \
         This run's log names each one."
    )
}

fn retry_backoff(retries_so_far: u32) -> Duration {
    // 2s, 4s, 8s
    Duration::from_secs(2u64 << retries_so_far)
}

fn is_transient_status(status: reqwest::StatusCode) -> bool {
    status == reqwest::StatusCode::REQUEST_TIMEOUT
        || status == reqwest::StatusCode::TOO_MANY_REQUESTS
        || status.is_server_error()
}

/// The error body both laptop gates and the upload actions use:
/// `{ "error": "<sentence>", "code": "<machine code>" }`. Every field is
/// optional, because a gateway can answer a non-envelope body on the same
/// route.
#[derive(Deserialize, Default)]
struct RefusalBody {
    #[serde(default)]
    error: Option<String>,
    #[serde(default)]
    code: Option<String>,
    /// Echoed by the first-scan partial rule's refusal, so the user is told
    /// exactly which files the cloud would not accept.
    #[serde(default)]
    unanalysed_files: Option<Vec<UnanalysedFile>>,
    /// How many files the refused write stood for, when the cloud says so
    /// (carrick#1955). The echoed list holds at most the first
    /// [`MAX_UNANALYSED_FILES_SENT`] of them.
    #[serde(default, deserialize_with = "whole_number_or_nothing")]
    unanalysed_total: Option<usize>,
}

impl RefusalBody {
    fn of(body: &str) -> Self {
        serde_json::from_str(body).unwrap_or_default()
    }
}

/// What a non-2xx says, in the user's words rather than the transport's.
///
/// The gates answer 409 with a code the user can act on
/// (`laptop_scan_in_flight`, `laptop_scan_daily_limit`, `partial_refused`),
/// and "Lambda returned 409" says none of it. A body that is not the envelope
/// falls back to the raw text, which is what it did before.
fn refusal_message(status: reqwest::StatusCode, body: &str) -> String {
    let refusal = RefusalBody::of(body);
    let mut message = match (refusal.error, refusal.code) {
        (Some(error), Some(code)) => format!("{} ({}, HTTP {})", error, code, status.as_u16()),
        (Some(error), None) => format!("{} (HTTP {})", error, status.as_u16()),
        (None, Some(code)) => format!("{} (HTTP {})", code, status.as_u16()),
        (None, None) => format!("Lambda returned {}: {}", status, body),
    };
    // `partial_refused` echoes the list it would not accept. Naming the files
    // is the difference between "re-run the scan" and "re-run the scan and
    // watch these", so the refusal carries them rather than only its code.
    //
    // The echo is the list the write sent, and a write names no more than
    // [`MAX_UNANALYSED_FILES_SENT`] files (carrick#1955). The count is the
    // one the cloud answers beside it. A cloud that answers none leaves the
    // echo to count: one of exactly that many may stand for more, so its
    // count is a floor and is worded as one.
    if let Some(files) = refusal.unanalysed_files.filter(|f| !f.is_empty()) {
        let named: Vec<&str> = files.iter().take(5).map(|f| f.path.as_str()).collect();
        let stated = refusal
            .unanalysed_total
            .filter(|total| *total >= files.len());
        let total = stated.unwrap_or(files.len());
        let at_least = if stated.is_none() && files.len() >= MAX_UNANALYSED_FILES_SENT {
            "At least "
        } else {
            ""
        };
        message.push_str(&format!(
            ". {}{} file(s) had no analysis: {}{}",
            at_least,
            total,
            named.join(", "),
            if total > named.len() {
                format!(" and {} more", total - named.len())
            } else {
                String::new()
            }
        ));
    }
    message
}

/// `message` as the error a run reports, reading `body` for which kind of
/// failure this was (carrick#1471).
///
/// A body that parses as the refusal envelope and names a code is the cloud
/// deciding something about this request, and it says so in a sentence the
/// reader can act on. Anything else (an HTML gateway page, an empty body, a
/// text the client could not read) is the transport as far as anyone here can
/// tell, and keeps the wording that says so.
fn stated_refusal_or_connection(body: &str, message: String) -> StorageError {
    match RefusalBody::of(body).code {
        Some(_) => StorageError::Refused(message),
        None => StorageError::ConnectionError(message),
    }
}

/// The machine code a refusal names, for a log line rather than a message.
///
/// The end-of-run markers read this because their status alone is ambiguous:
/// a 403 is either an action this deploy has never heard of (no envelope, so
/// no code) or a scan another workspace opened (`scan_not_authorized`), and
/// the two want opposite things done about them.
fn refusal_code(body: Option<&str>) -> Option<String> {
    RefusalBody::of(body?).code
}

/// Say what the cloud accepted when it took an index that is missing files.
///
/// Only reachable on a first index of this service: once there are rows to
/// protect the same list is refused with `409 partial_refused`, which arrives
/// as an error rather than here. The echoed list is the server's, not the
/// scanner's, so the user is told what was actually stored.
fn report_partial_acceptance(response: &WriteActionResponse, data: &CloudRepoData) {
    if response.partial != Some(true) {
        return;
    }
    let losses = crate::scan_health::service_losses(data.service_name.as_deref());
    warn!(
        "{}",
        partial_acceptance_line(
            data.service_name.as_deref().unwrap_or(&data.repo_name),
            response.unanalysed_files.as_deref().unwrap_or_default(),
            // The cloud's own count of what it accepted, when it answers
            // one; the service's own for a cloud that does not.
            response.unanalysed_total.unwrap_or(losses.files),
            &partial_acceptance_advice(losses),
        )
    );
}

/// The sentence for an index the cloud accepted without some of its files.
///
/// `echoed` is the list the cloud took, and `lost` is how many files the
/// index is missing. The two differ when the write named fewer than its
/// service lost ([`MAX_UNANALYSED_FILES_SENT`]), and then the count is
/// `lost`: the index is missing every one of them, not only the ones the
/// write named (carrick#1955).
fn partial_acceptance_line(
    service: &str,
    echoed: &[UnanalysedFile],
    lost: usize,
    advice: &str,
) -> String {
    let total = lost.max(echoed.len());
    let named: Vec<&str> = echoed.iter().take(3).map(|f| f.path.as_str()).collect();
    let and_more = if total > named.len() {
        format!(" and {} more", total - named.len())
    } else {
        String::new()
    };
    format!(
        "Carrick indexed {service} without {total} file(s) the model did not answer for \
         ({}{and_more}). This was accepted because {service} had no index yet. {advice}",
        named.join(", "),
    )
}

/// What to do about the files a partial index landed without: run the scan
/// again for those another ask may answer, and for those whose answer the
/// cloud called final, the sentence that says a re-run changes nothing
/// (carrick#1897). Read off the service's own losses, which are the list the
/// cloud echoed.
fn partial_acceptance_advice(losses: crate::scan_health::ServiceLosses) -> String {
    let final_answer = crate::scan_health::final_answer_sentence(losses.final_files);
    let rerun = match (&final_answer, losses.files > losses.final_files) {
        (None, _) => Some("Run the scan again to fill them in."),
        (Some(_), true) => Some("Run the scan again to fill in the rest."),
        (Some(_), false) => None,
    };
    rerun
        .map(str::to_string)
        .into_iter()
        .chain(final_answer)
        .collect::<Vec<_>>()
        .join(" ")
}

/// Whether a refusal is about the credential rather than about the request.
///
/// A 401 always is. A 403 only when the kind gate raised it: the same status
/// carries `repo_not_authorized` and `repo_not_connected`, which a fresh
/// consent does not fix and which name their own remedy.
fn is_credential_rejection(status: reqwest::StatusCode, body: &str) -> bool {
    status == reqwest::StatusCode::UNAUTHORIZED
        || (status == reqwest::StatusCode::FORBIDDEN
            && RefusalBody::of(body).code.as_deref() == Some("wrong_key_kind"))
}

/// What a laptop is told when the cloud refuses its credential.
///
/// A Bearer credential cannot be re-minted, so the OIDC path's "mint a fresh
/// one and retry" has no equivalent: the only thing that fixes it is a new
/// consent (§8.2). Also the shape a `403 wrong_key_kind` takes, which is what
/// an `mcp`-scoped credential gets until the user logs in again.
fn relogin_message(status: reqwest::StatusCode, body: &str) -> String {
    let mut message = format!(
        "Carrick rejected this credential: {}. Run carrick login and try again.",
        refusal_message(status, body)
    );
    if let Some(hint) = crate::credentials::relogin_hint() {
        message.push(' ');
        message.push_str(&hint);
    }
    message
}

/// The run key, on every cloud request this client makes.
///
/// The prompt-lambda calls have sent it since it existed, and the storage and
/// action calls sent nothing but their credential — so the cloud could see
/// that a run made 4,000 model calls and could not join that run to the
/// `check-or-upload` and `store-metadata` rows that say what it did with them
/// (carrick#1063). Same value on both, from [`crate::logging::run_id`], which
/// a child process inherits from the parent that drives it.
const RUN_ID_HEADER: &str = "X-Carrick-Run-Id";

/// How many repos this run will report, beside the run key (cloud#1363).
///
/// `carrick index` over several repos is one run, and the cloud sends one
/// email for it when every repo has finished. The run id says which uploads
/// belong together; this says how many to wait for. Sent only when the
/// process driving the scans declared it through [`RUN_REPO_COUNT_ENV`], so a
/// single `carrick` scan and every CI run send nothing, and a cloud that has
/// never heard of the header mails each repo as it always has. Laptop
/// requests only: the OIDC path is CI, which never runs under `carrick index`,
/// so it does not send the header at all.
const RUN_REPO_COUNT_HEADER: &str = "X-Carrick-Run-Repo-Count";

/// Set by `carrick index` on each repo's scan subprocess: the number of repos
/// the run covers. Internal, like [`crate::logging::RUN_ID_ENV`].
pub const RUN_REPO_COUNT_ENV: &str = "CARRICK_RUN_REPO_COUNT";

/// The declared repo count as a header, or no header at all. A value that is
/// not a positive integer is dropped rather than sent: the cloud would read it
/// as absent anyway, and absent is the safe reading.
fn run_repo_count_headers() -> reqwest::header::HeaderMap {
    let mut headers = reqwest::header::HeaderMap::new();
    let declared = std::env::var(RUN_REPO_COUNT_ENV)
        .ok()
        .and_then(|value| value.trim().parse::<u32>().ok())
        .filter(|count| *count >= 1)
        .map(reqwest::header::HeaderValue::from);
    if let Some(value) = declared {
        headers.insert(RUN_REPO_COUNT_HEADER, value);
    }
    headers
}

/// The release that made the request. Sent beside the run id for the same
/// reason the prompt lambdas get it: a behaviour that appeared in one release
/// is otherwise attributed by guessing at timestamps.
const SCANNER_VERSION_HEADER: &str = "X-Carrick-Scanner-Version";

/// How long one attempt at an end-of-run marker waits.
///
/// The whole of what an interrupted run has for its report
/// ([`crate::shutdown::INTERRUPTION_REPORT_BUDGET`]), because that budget is
/// the bound on the signal path and it is applied from outside: `main` races
/// the report against it and abandons whatever is still in flight. So the
/// attempts do not have to be divided up to fit. On that path the first
/// attempt gets the budget, and the second is reached only when the first
/// failed fast, which is what a dropped connection or a prompt 5xx does.
///
/// On every other path this is the bound a run that is already over holds its
/// terminal for, and it is deliberately not shorter: a cold Lambda start is
/// seconds, and a shorter attempt would lose markers that land today.
const MARKER_ATTEMPT_TIMEOUT: std::time::Duration = crate::shutdown::INTERRUPTION_REPORT_BUDGET;

/// How many attempts an end-of-run marker gets.
///
/// Two, because this is the scanner's single chance to say it died and the
/// first attempt of it used to be the only one. Not more: a run that is
/// already over must not spend a backoff ladder telling anyone so, and the
/// cloud's own slot expiry is what covers a marker that never lands.
const MARKER_ATTEMPTS: u32 = 2;

pub struct AwsStorage {
    lambda_url: String,
    http_client: Client,
    auth: CloudAuth,
    /// The slot the cloud minted for this run, from `start-scan`. Present only
    /// on the laptop path; every prompt-lambda call and every write action of
    /// the run carries it, and it is what the money gates key on (C4).
    scan_id: std::sync::OnceLock<String>,
    /// The project `start-scan` resolved this run into. Present only on a run
    /// `start-scan` opened (a laptop's or a cloud runner's), and named on
    /// `get-cross-repo-data`: a laptop's `cli` credential is workspace-scoped,
    /// so a read that names no project is refused `400 project_required`
    /// (carrick#2279). The CI path's OIDC identity carries its project itself
    /// and never sets this.
    project_id: std::sync::OnceLock<String>,
    /// The tree this run scanned did not match its commit. Sent to
    /// `start-scan`, stamped on every payload, and folded into
    /// `force_reindex` so a second scan at the same HEAD is not told the
    /// index is already current (C10).
    dirty: std::sync::atomic::AtomicBool,
    /// Whether the cloud advertises a service-aware index key (set from the
    /// health-check response, or from `start-scan` on the laptop path). Until the cloud key includes a service
    /// discriminator this stays false, which gates multi-service uploads so
    /// they can't clobber each other.
    multi_service: std::sync::atomic::AtomicBool,
    /// This run re-analyzed every file (`--no-cache`, which the Action sets
    /// from `full-scan`), so its answers supersede whatever the index holds
    /// for this commit. Set once from the CLI flag and sent on every write
    /// action; see `force_reindex` on [`LambdaRequest`].
    force_reindex: bool,
    /// This run sent at least one file to the analyzer, so its answers are not
    /// the ones the stored generation was built from. Set once by the engine
    /// before the first write action and folded into `force_reindex`, so a
    /// scan of a prepared checkout is not deduped at an unchanged commit
    /// (carrick#1306). See [`CloudStorage::note_analyzed_files`].
    analyzed: std::sync::atomic::AtomicBool,
    /// The repository this run was authorised to write, as the cloud names it:
    /// the basename of the `owner/repo` `start-scan` opened the scan with.
    /// Present only on the laptop path, where it is the name every action of
    /// the run reports (see [`AwsStorage::authorized_copy`]).
    authorized_repo: std::sync::OnceLock<String>,
    /// The full `owner/repo` this run is scanning, from the clone's remote.
    /// Recorded on BOTH paths when the run opens, because `resolve-repos` —
    /// the landed-check's read — names repositories that way and nothing else
    /// in a scan does (carrick#1067). Absent on a clone with no GitHub remote,
    /// which is the one case the check cannot be made in.
    repo_full_name: std::sync::OnceLock<String>,
    /// `start-scan` answered `accepts_pending_services`: the cloud reads
    /// `pending_services` on the final write and leaves a first index open when
    /// it is non-empty (carrick-cloud#892). False on the CI path and on a cloud
    /// that predates the flag, where the engine closes a partial run with
    /// `scan-failed` instead.
    accepts_pending_services: std::sync::atomic::AtomicBool,
    /// `start-scan` answered `accepts_analysis_job`: this cloud takes a whole
    /// scan's prompts as one job and answers them on its own time
    /// (carrick#1229). False on every cloud deployed before it, which is what
    /// keeps a scanner that can dispatch working against one that cannot.
    accepts_analysis_job: std::sync::atomic::AtomicBool,
    /// The services this run leaves pending, set by the engine before the
    /// uploads through [`CloudStorage::name_pending_on_final_write`] and sent
    /// only on the write marked final.
    pending_services: std::sync::Mutex<Vec<String>>,
    /// The repo's full declared service set (carrick-cloud#909), noted once by
    /// the engine through [`CloudStorage::note_declared_services`]. `None`
    /// until a run that resolved its set from a clean tree notes it.
    declared_services: std::sync::Mutex<Option<Vec<Option<String>>>>,
}

#[derive(Serialize)]
struct LambdaRequest {
    action: String,
    repo: String,
    /// Service discriminator for the cloud index key. Repos can declare
    /// multiple services in carrick.json; the cloud keys each upload by
    /// (repo, service) so they don't clobber each other. Must be sent on
    /// every keyed action (including the bare existence check, which carries
    /// no `cloudRepoData`), or the cloud falls back to the repo name and all
    /// services collapse onto one row.
    #[serde(rename = "service_name", skip_serializing_if = "Option::is_none")]
    service_name: Option<String>,
    hash: String,
    filename: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[serde(rename = "cloudRepoData")]
    cloud_repo_data: Option<CloudRepoData>,
    #[serde(rename = "s3Url")]
    #[serde(skip_serializing_if = "Option::is_none")]
    s3_url: Option<String>,
    /// Payload staging (carrick#486): on check-or-upload, ask the cloud to
    /// mint a presigned PUT URL for the raw CloudRepoData because it exceeds
    /// [`INLINE_PAYLOAD_LIMIT_BYTES`].
    #[serde(rename = "wantsPayloadUrl")]
    #[serde(skip_serializing_if = "Option::is_none")]
    wants_payload_url: Option<bool>,
    /// Payload staging: on complete-upload / store-metadata, signal that the
    /// CloudRepoData was PUT to the staging object instead of sent inline.
    #[serde(rename = "payloadInS3")]
    #[serde(skip_serializing_if = "Option::is_none")]
    payload_in_s3: Option<bool>,
    /// Payload staging integrity (carrick#536): lowercase-hex SHA-256 of the
    /// exact bytes PUT to the staging object. The cloud verifies the object it
    /// fetches against this before parsing it, so a truncated or swapped blob
    /// is rejected instead of indexed. Only meaningful alongside
    /// `payloadInS3`; when `cloudRepoData` rides inline the request body is
    /// itself the authenticated payload and there is no second hop to verify.
    #[serde(rename = "payloadSha256")]
    #[serde(skip_serializing_if = "Option::is_none")]
    payload_sha256: Option<String>,
    /// Byte length of those same bytes. Checked off the cloud's HeadObject
    /// before the download, so a truncated PUT costs one head request.
    #[serde(rename = "payloadSize")]
    #[serde(skip_serializing_if = "Option::is_none")]
    payload_size: Option<u64>,
    /// This run re-analyzed the tree from scratch and supersedes the stored
    /// generation for this (repo, service), even at the same commit and the
    /// same scanner version (carrick#885).
    ///
    /// The cloud's freshness guard reasons about the SOURCE: same hash, same
    /// release, therefore nothing to do. `--no-cache` is a statement about
    /// the ANSWERS, and on an unchanged tree the two agree that nothing needs
    /// doing — which is exactly the case the flag exists for, so the whole
    /// re-analysis was computed at model cost and discarded. Only this side
    /// knows it superseded its own generation, so only this side can say so.
    ///
    /// Sent on the two write actions only, never on the bare existence check
    /// (which indexes nothing). Omitted entirely when the run reused its
    /// cache, so an ordinary upload's body is byte-for-byte what it was, and
    /// a cloud deployed before the field existed ignores it.
    #[serde(skip_serializing_if = "Option::is_none")]
    force_reindex: Option<bool>,
    /// The slot `start-scan` minted for this run. Ties the write to the
    /// in-flight slot and to the money meters; required when the credential
    /// kind is `cli`, omitted entirely on the CI path so an Action upload's
    /// body is byte-for-byte what it was.
    #[serde(skip_serializing_if = "Option::is_none")]
    scan_id: Option<String>,
    /// Files the model was asked about and did not answer for, on the two
    /// write actions. The cloud's first-scan partial rule reads it: a service
    /// with no hosted rows accepts the partial index and echoes the list back,
    /// one that already has rows refuses with `409 partial_refused`. Omitted
    /// when empty, and never sent on the CI path where the scanner's own gate
    /// already stopped the run (§4). It names at most
    /// [`MAX_UNANALYSED_FILES_SENT`] files, which is the most the cloud takes.
    #[serde(skip_serializing_if = "Option::is_none")]
    unanalysed_files: Option<Vec<UnanalysedFile>>,
    /// How many files the service lost, when `unanalysed_files` names fewer
    /// than that (carrick#1955). Omitted on every other write, so a body
    /// whose list is whole is byte for byte what it was. A cloud that does
    /// not read it ignores it: the write actions read the body field by
    /// field and refuse no unknown key.
    #[serde(skip_serializing_if = "Option::is_none")]
    unanalysed_total: Option<usize>,
    /// Files the service lost for good, on the two write actions
    /// (carrick#2488): their answer is final ([`crate::scan_health::LossReason`]
    /// `is_final`), so every scan of the same bytes loses them the same way.
    /// Never in `unanalysed_files`, which is what the first-scan partial rule
    /// counts as owed: a final loss there made the cloud refuse every write of
    /// a service that already had an index. The cloud records them; a cloud
    /// that does not read the field ignores it, and the write lands either
    /// way. Same entry shape, same bound and the same laptop-only rule as
    /// `unanalysed_files`; omitted when there are none. The spelling is pinned
    /// in `tests/fixtures/final-losses/write.json`, which the cloud pins too.
    #[serde(skip_serializing_if = "Option::is_none")]
    final_losses: Option<Vec<UnanalysedFile>>,
    /// How many files the service lost for good, when `final_losses` names
    /// fewer than that. Omitted otherwise.
    #[serde(skip_serializing_if = "Option::is_none")]
    final_losses_total: Option<usize>,
    /// The last write action of the run, which is what releases the cloud's
    /// in-flight scan slot. A multi-service repo sends N write actions and
    /// only this one carries it; absent, the slot falls to its TTL.
    #[serde(skip_serializing_if = "Option::is_none")]
    scan_final: Option<bool>,
    /// The services this run left without their model analysis after its
    /// in-run retry, on the write carrying `scan_final` and nowhere else
    /// (carrick-cloud#892). A non-empty list closes the run but leaves the
    /// repo's first index open, so the re-run stays on the first-index
    /// ceiling. Sent only when `start-scan` answered
    /// `accepts_pending_services`: a cloud without it would ignore the list and
    /// stamp the first index done on this very write. Omitted when empty.
    #[serde(skip_serializing_if = "Option::is_none")]
    pending_services: Option<Vec<String>>,
    /// The repo's full declared service set, on the two write actions
    /// (carrick-cloud#909): every service the run's config resolution
    /// produced, each as the `service_name` its own write sends, `null` where
    /// it sends none. The cloud retires the repo's rows whose service is not
    /// in it. Omitted when the run noted none, and on every other action, so
    /// an older scanner's body is what it was and a cloud that does not read
    /// it ignores it.
    #[serde(skip_serializing_if = "Option::is_none")]
    declared_services: Option<Vec<Option<String>>>,
    /// On check-or-upload only, and only for a service with a type-reach
    /// record (carrick#3101): ask for a presigned PUT for it. A cloud before
    /// carrick-cloud#2785 ignores it and answers no URL.
    #[serde(rename = "wantsTypeReachUrl")]
    #[serde(skip_serializing_if = "Option::is_none")]
    wants_type_reach_url: Option<bool>,
    /// On the two write actions, and only after the record's PUT answered
    /// 2xx: the lowercase-hex SHA-256 of the gzipped bytes PUT. The cloud
    /// heads the object and stamps the blob's `type_reach` when it matches.
    #[serde(rename = "typeReachSha256")]
    #[serde(skip_serializing_if = "Option::is_none")]
    type_reach_sha256: Option<String>,
    /// The length of those same bytes, beside `typeReachSha256`.
    #[serde(rename = "typeReachSize")]
    #[serde(skip_serializing_if = "Option::is_none")]
    type_reach_size: Option<u64>,
    /// On check-or-upload only, and only for a service with a position-rows
    /// record (carrick#3086): ask for a presigned PUT for it. A cloud before
    /// carrick-cloud#4336 ignores it and answers no URL.
    #[serde(rename = "wantsPositionRowsUrl")]
    #[serde(skip_serializing_if = "Option::is_none")]
    wants_position_rows_url: Option<bool>,
    /// On the two write actions, and only after the record's PUT answered
    /// 2xx: the digest and length of the bytes PUT, and the two lines of the
    /// walk's record. The cloud heads the object and stamps the blob's
    /// `position_rows` when they match.
    #[serde(rename = "positionRowsSha256")]
    #[serde(skip_serializing_if = "Option::is_none")]
    position_rows_sha256: Option<String>,
    #[serde(rename = "positionRowsSize")]
    #[serde(skip_serializing_if = "Option::is_none")]
    position_rows_size: Option<u64>,
    #[serde(rename = "positionRowsWalkedBy")]
    #[serde(skip_serializing_if = "Option::is_none")]
    position_rows_walked_by: Option<String>,
    #[serde(rename = "positionRowsWalkedAt")]
    #[serde(skip_serializing_if = "Option::is_none")]
    position_rows_walked_at: Option<String>,
}

/// `get-type-reach` (carrick#3101): presigned GETs for the type-reach records
/// of the services named, under the project `get-cross-repo-data` reads.
#[derive(Serialize)]
struct GetTypeReachRequest<'a> {
    action: &'a str,
    repo: &'a str,
    services: Vec<TypeReachKey>,
    #[serde(skip_serializing_if = "Option::is_none")]
    project_id: Option<String>,
}

/// One record, by the key its blob is stored under.
#[derive(Serialize, Deserialize, Clone, PartialEq, Eq, Hash, Debug)]
struct TypeReachKey {
    service: String,
    hash: String,
}

#[derive(Deserialize)]
struct GetTypeReachResponse {
    #[serde(default)]
    records: Vec<TypeReachUrl>,
}

#[derive(Deserialize)]
struct TypeReachUrl {
    service: String,
    hash: String,
    url: String,
}

/// `start-scan`: the first thing a laptop run does, before a single model
/// call is paid for.
///
/// It decides three things the scanner cannot: may this holder write this
/// repo, is a slot free, and is this the first index. It also replaces the
/// health-check probe on this path, which a workspace-scoped credential
/// cannot reach at all (C9).
#[derive(Serialize)]
struct StartScanRequest<'a> {
    action: &'a str,
    /// The full `owner/repo`, not the basename every other action on this
    /// endpoint sends. The cloud canonicalises it for the index key itself.
    repo: &'a str,
    commit: &'a str,
    dirty: bool,
}

/// The 200 body of `start-scan`. Additive-tolerant: every field the scanner
/// does not need is ignored, and the schema tag is the handshake.
#[derive(Deserialize)]
struct StartScanResponse {
    schema: String,
    scan_id: String,
    /// Named on `get-cross-repo-data`, which a workspace-scoped credential
    /// cannot otherwise resolve to a project (carrick#2279).
    project_id: String,
    project_slug: String,
    #[serde(default)]
    indexed_services: Vec<String>,
    /// The cloud key carries a service discriminator. Sets the flag the
    /// health check sets on the CI path and cannot set here.
    #[serde(default)]
    multi_service: bool,
    #[serde(default)]
    allowance_sentence: Option<String>,
    /// The final write may name pending services (carrick-cloud#892). Additive
    /// on the `/0` tag; absent on every cloud deployed before it, which is
    /// what the default reads as.
    #[serde(default)]
    accepts_pending_services: bool,
    /// Additive on the `/0` tag, like the field above: absent means a cloud
    /// that does not run analysis jobs, and the scan stays synchronous.
    #[serde(default)]
    accepts_analysis_job: bool,
}

/// The tag `start-scan` must answer under. Anything else is a cloud that has
/// not deployed this action, and the scanner says so rather than reading a
/// body it does not understand.
const START_SCAN_SCHEMA: &str = "carrick.start-scan/0";

/// `resolve-repos`: the landed-check's read (carrick#1067).
///
/// It is the one action that answers what the index HOLDS for a service —
/// `{ service, hash }` per stored row — and it answers in scalars, so asking
/// it after a lost write costs a DynamoDB query rather than the project's
/// blobs. `check-or-upload` cannot answer the same question: its `exists` is
/// cleared by a HeadObject on the `types.d.ts` the scanner itself just PUT, so
/// on the `complete-upload` path it reads true whether or not the row moved.
#[derive(Serialize)]
struct ResolveReposRequest<'a> {
    action: &'a str,
    repos: [&'a str; 1],
}

/// The slice of the `resolve-repos` 200 body the landed-check reads. Every
/// other field the response carries — the workspace, the allowance sentence,
/// the project map — belongs to `carrick init`, not here.
#[derive(Deserialize)]
struct ResolveReposResponse {
    schema: String,
    #[serde(default)]
    repos: Vec<ResolvedRepo>,
}

#[derive(Deserialize)]
struct ResolvedRepo {
    full_name: String,
    /// Absent on a repo the workspace has not connected, which is not an
    /// error here: it means the cloud holds nothing for it.
    #[serde(default)]
    services: Vec<ResolvedService>,
}

#[derive(Deserialize)]
struct ResolvedService {
    /// The cloud's service segment for the row — the sanitized slug, not the
    /// name the scanner sent. See [`indexed_service_slug`].
    service: String,
    /// The commit the stored row is at. Null on a row that has never been
    /// written, which reads as "not this commit".
    #[serde(default)]
    hash: Option<String>,
    /// When the cloud last wrote the row, by the cloud's clock. What separates
    /// this run's write from the generation it replaced at the same commit.
    #[serde(default)]
    updated_at: Option<String>,
}

/// The tag `resolve-repos` answers under.
const RESOLVE_REPOS_SCHEMA: &str = "carrick.resolve-repos/0";

/// How much clock disagreement between this machine and the cloud the
/// landed-check tolerates.
///
/// `written_after` is read from the local clock and `updated_at` from the
/// cloud's, so the comparison is only as good as the two agree. A minute is
/// generous for an NTP-synced machine and still far shorter than a scan, which
/// is what bounds the cost of being wrong: a clock running fast makes a landed
/// write read as unconfirmed (a re-run, safe), and a clock running slow can
/// only confirm a PREVIOUS write to the same row made inside this window.
const LANDED_CLOCK_TOLERANCE_SECONDS: i64 = 60;

/// Did the stored row move while this run was writing it?
///
/// `updated_at` is RFC 3339 (`new Date().toISOString()` on the cloud side).
/// Anything else is unreadable and answers no, like every other gap in the
/// check.
fn row_moved_since(updated_at: &str, written_after: chrono::DateTime<chrono::Utc>) -> bool {
    let Ok(updated) = chrono::DateTime::parse_from_rfc3339(updated_at) else {
        return false;
    };
    updated.with_timezone(&chrono::Utc)
        >= written_after - chrono::Duration::seconds(LANDED_CLOCK_TOLERANCE_SECONDS)
}

/// The service segment the cloud keys a stored row on.
///
/// Mirrors `sanitizeService` in carrick-cloud
/// `lambdas/check-or-upload/keys.js`: lowercased, every run of
/// non-alphanumerics becomes one `-`, leading and trailing `-` are dropped,
/// and a name that leaves nothing falls back to the repository — which is what
/// a single-service repo, sending no `service_name` at all, is stored under.
/// Duplicated here because the landed-check has to name the row it is asking
/// about, and `resolve-repos` reports rows under the cloud's slug rather than
/// the scanner's name (carrick#1067).
pub(crate) fn indexed_service_slug(service_name: Option<&str>, repo_basename: &str) -> String {
    let mut slug = String::new();
    for ch in service_name.unwrap_or_default().chars() {
        if ch.is_ascii_alphanumeric() {
            slug.push(ch.to_ascii_lowercase());
        } else if !slug.ends_with('-') {
            slug.push('-');
        }
    }
    let trimmed = slug.trim_matches('-');
    if trimmed.is_empty() {
        repo_basename.to_string()
    } else {
        trimmed.to_string()
    }
}

/// Integrity fields for a payload that was staged to S3 rather than inlined.
/// Computed once, from the same serialized bytes that are PUT.
#[derive(Clone)]
struct StagedPayload {
    sha256: String,
    size: u64,
}

impl StagedPayload {
    fn of(serialized: &str) -> Self {
        Self {
            sha256: format!("{:x}", Sha256::digest(serialized.as_bytes())),
            size: serialized.len() as u64,
        }
    }
}

#[derive(Deserialize)]
struct LambdaResponse {
    #[allow(dead_code)]
    exists: bool,
    #[serde(rename = "s3Url")]
    s3_url: String,
    #[serde(rename = "uploadUrl")]
    #[allow(dead_code)]
    upload_url: Option<String>,
    /// Presigned PUT URL for the payload-staging object (carrick#486). Only
    /// present when the request set `wantsPayloadUrl` AND the deployed cloud
    /// supports staging; `default` so older clouds simply omit it.
    #[serde(rename = "payloadUploadUrl")]
    #[serde(default)]
    payload_upload_url: Option<String>,
    /// Presigned PUT URL for the service's type-reach record (carrick#3101).
    /// Only present when the request set `wantsTypeReachUrl` and the cloud
    /// deployed carrick-cloud#2785.
    #[serde(rename = "typeReachUploadUrl")]
    #[serde(default)]
    type_reach_upload_url: Option<String>,
    /// Presigned PUT URL for the service's position-rows record
    /// (carrick#3086). Only present when the request set
    /// `wantsPositionRowsUrl` and the cloud deployed carrick-cloud#4336.
    #[serde(rename = "positionRowsUploadUrl")]
    #[serde(default)]
    position_rows_upload_url: Option<String>,
    #[allow(dead_code)]
    hash: String,
    #[serde(default)]
    #[allow(dead_code)]
    adjacent: Vec<AdjacentRepo>,
    /// Cloud capability: true once the index key includes a service
    /// discriminator, so multiple services per repo can coexist. Absent on
    /// older clouds, defaulting to false (gated).
    #[serde(default, rename = "multiService")]
    multi_service: bool,
}

/// Envelope for the `post-pr-result` action: the transport adds the action
/// tag and schema version; every other wire field comes verbatim from the
/// flattened [`crate::findings::PrResultPayload`].
#[derive(Serialize)]
struct PostPrResultRequest<'a> {
    action: &'a str,
    schema_version: u32,
    #[serde(flatten)]
    payload: &'a crate::findings::PrResultPayload,
}

/// The 200 body of either write action (`store-metadata` / `complete-upload`).
/// Both also return `success` / `message` (and complete-upload an `s3Url` +
/// `metadata`), none of which the scanner reads — only whether the cloud
/// short-circuited. Every field is defaulted so a body that omits any of them
/// still parses.
#[derive(Deserialize, Default)]
struct WriteActionResponse {
    /// True when the cloud found a stored row already carrying this commit
    /// hash AND this scanner version, so it skipped re-indexing. Absent on
    /// clouds deployed before the check existed, which reads as "it indexed".
    #[serde(default)]
    already_current: Option<bool>,
    /// The cloud accepted an index that is missing files, because this
    /// service had no hosted rows to protect. Present only in that case.
    #[serde(default)]
    partial: Option<bool>,
    /// The list it accepted, echoed back, so the surface names exactly what
    /// the server took rather than what the scanner sent.
    #[serde(default)]
    unanalysed_files: Option<Vec<UnanalysedFile>>,
    /// How many files the accepted index is missing, when the cloud says so
    /// (carrick#1955): the count the write sent, where the echoed list holds
    /// at most the first [`MAX_UNANALYSED_FILES_SENT`] of them. Absent from
    /// a cloud that does not read the count.
    #[serde(default, deserialize_with = "whole_number_or_nothing")]
    unanalysed_total: Option<usize>,
    /// What this scan cost, on the write action that carried `scan_final` and
    /// on a `cli` credential only (carrick-cloud#806/#813). Absent on every
    /// other response, including every CI upload, and on a cloud deployed
    /// before the field existed — all of which read as "no figure to state"
    /// rather than as a zero (carrick#995).
    #[serde(default)]
    scan_spend: Option<crate::scan_spend::ScanSpend>,
}

impl WriteActionResponse {
    /// What this write action did, for the run that made it.
    ///
    /// A spend under a tag this scanner does not read is dropped here rather
    /// than carried: one place decides, so no surface downstream has to.
    fn outcome(self) -> UploadOutcome {
        UploadOutcome {
            already_current: self.already_current.unwrap_or(false),
            scan_spend: self
                .scan_spend
                .filter(crate::scan_spend::ScanSpend::understood),
        }
    }
}

#[derive(Deserialize)]
struct AdjacentRepo {
    repo: String,
    hash: String,
    #[serde(rename = "s3Url")]
    s3_url: String,
    #[allow(dead_code)]
    filename: String,
    /// The sibling's index blob, kept as its own text and read one blob at a
    /// time by [`crate::cloud_storage::read_peer_blob`], so a blob this build
    /// cannot read is named rather than failing the whole response
    /// anonymously (carrick#1740). Raw rather than a parsed value, so holding
    /// it costs its bytes once.
    metadata: Option<Box<serde_json::value::RawValue>>,
    #[serde(rename = "lastUpdated")]
    #[allow(dead_code)]
    last_updated: Option<String>,
}

#[derive(Deserialize)]
struct CrossRepoResponse {
    /// Absent (and defaulted empty) on a staged response — the cloud omits it
    /// deliberately so an older scanner fails loudly instead of proceeding
    /// with an empty sibling set; this scanner checks `staged_url` FIRST and
    /// only reads `repos` off the followed body.
    #[serde(default)]
    repos: Vec<AdjacentRepo>,
    /// Staged read (carrick-cloud#456): when the project aggregate outgrows
    /// the Lambda response cap, the cloud parks the real CrossRepoResponse
    /// JSON in S3 and returns `staged: true` plus this short-lived presigned
    /// GET URL instead of the body.
    #[serde(default)]
    staged: bool,
    #[serde(default)]
    staged_url: Option<String>,
}

#[derive(Serialize)]
struct GetCrossRepoRequest {
    action: String,
    /// The project `start-scan` opened this run in. A `cli` credential has no
    /// project of its own, so without it the cloud answers
    /// `400 project_required` (carrick#2279); a scan-bound runner credential
    /// is refused any project but its scan's, which is the one named here.
    /// Omitted on the CI path, which opens no scan and whose OIDC identity
    /// names the project, so that body is unchanged.
    #[serde(skip_serializing_if = "Option::is_none")]
    project_id: Option<String>,
}

/// The shared configuration of every cloud-call client.
///
/// Transparent gzip is not configured here — it comes from reqwest's `gzip`
/// crate feature (see Cargo.toml), which makes every client this builder
/// produces send `Accept-Encoding: gzip` and inflate a `Content-Encoding:
/// gzip` response before the body is read. That matters for
/// `get-cross-repo-data`, whose response inlines every repo's index blob and
/// breaches AWS Lambda's 6,291,556-byte synchronous-response cap on large
/// projects; the cloud gzips it, but only for callers that advertise gzip.
///
/// Exists as a builder rather than a finished `Client` so tests can add
/// `.no_proxy()` and still exercise the production configuration.
fn http_client_builder() -> reqwest::ClientBuilder {
    Client::builder()
        .timeout(REQUEST_TIMEOUT)
        .connect_timeout(CONNECT_TIMEOUT)
}

impl AwsStorage {
    /// `force_reindex` is the run's `--no-cache`: this scan re-analyzed every
    /// file, so its write actions tell the cloud to replace the stored
    /// generation instead of short-circuiting on the commit hash
    /// (carrick#885). A property of the RUN, not of any one blob, which is
    /// why it lives here and not on `CloudRepoData` — a flag inside the blob
    /// would be stored in the index and read back as next scan's cache.
    pub fn new(force_reindex: bool) -> Result<Self, StorageError> {
        let api_endpoint = env!("CARRICK_API_ENDPOINT");
        let lambda_url = format!("{}/types/check-or-upload", api_endpoint);

        // Two ways to authenticate now, and which one this process uses is
        // decided here rather than per request. A laptop has no OIDC to mint
        // and a runner has no credential file to read, so the choice never
        // changes inside a run. Wire contract: carrick-cloud
        // `docs/internal/reference/laptop-scan-seam.md` §1.3 and §8.2.
        let auth = CloudAuth::detect().map_err(StorageError::ConnectionError)?;

        let http_client = http_client_builder().build().map_err(|e| {
            StorageError::ConnectionError(format!("Failed to build HTTP client: {}", e))
        })?;

        Ok(Self::with_parts(
            lambda_url,
            http_client,
            auth,
            force_reindex,
        ))
    }

    fn with_parts(
        lambda_url: String,
        http_client: Client,
        auth: CloudAuth,
        force_reindex: bool,
    ) -> Self {
        Self {
            lambda_url,
            http_client,
            auth,
            scan_id: std::sync::OnceLock::new(),
            project_id: std::sync::OnceLock::new(),
            dirty: std::sync::atomic::AtomicBool::new(false),
            analyzed: std::sync::atomic::AtomicBool::new(false),
            multi_service: std::sync::atomic::AtomicBool::new(false),
            accepts_pending_services: std::sync::atomic::AtomicBool::new(false),
            accepts_analysis_job: std::sync::atomic::AtomicBool::new(false),
            pending_services: std::sync::Mutex::new(Vec::new()),
            declared_services: std::sync::Mutex::new(None),
            force_reindex,
            authorized_repo: std::sync::OnceLock::new(),
            repo_full_name: std::sync::OnceLock::new(),
        }
    }

    /// A client pointed at a local test server, with a chosen auth mode. The
    /// production configuration otherwise, plus `no_proxy` so an ambient
    /// proxy variable cannot intercept the loopback call.
    #[cfg(test)]
    pub(crate) fn for_test(lambda_url: &str, auth: CloudAuth, force_reindex: bool) -> Self {
        Self::with_parts(
            lambda_url.to_string(),
            http_client_builder().no_proxy().build().unwrap(),
            auth,
            force_reindex,
        )
    }

    /// Whether this run's write actions must replace the stored generation
    /// instead of being short-circuited on the commit hash.
    ///
    /// Three ways a run can know the stored generation is not what it just
    /// computed, and none of them is visible to the cloud's freshness guard,
    /// which reasons about (commit, scanner version) alone:
    ///
    /// - `--no-cache`: the run re-analyzed every file on purpose.
    /// - A dirty tree: the run's hash is a claim the tree does not support, so
    ///   without this a second scan at the same HEAD is told the index is
    ///   current and the dirty rows survive (C10).
    /// - A file went to the analyzer: the commit has not moved, but this run's
    ///   answers are not the stored generation's (carrick#1306).
    fn forces_reindex(&self) -> bool {
        self.force_reindex
            || self.dirty.load(std::sync::atomic::Ordering::Relaxed)
            || self.analyzed.load(std::sync::atomic::Ordering::Relaxed)
    }

    /// The slot this run holds, for the write actions. `None` on the CI path,
    /// where the field is omitted entirely.
    fn scan_id(&self) -> Option<String> {
        self.scan_id.get().cloned()
    }

    /// Take the slot this process holds, for a storage that did not open it.
    ///
    /// An interrupted run has no storage left to ask: the signal dropped the
    /// engine and everything it owned, so `main` builds a fresh one to report
    /// with. Without the slot, that storage marks nothing
    /// ([`CloudStorage::report_scan_failed`] reads it) and ships no log
    /// ([`CloudStorage::uploads_run_logs`] is false for a Bearer credential
    /// with no scan to store one against, carrick#1370). The id comes from
    /// [`crate::credentials::scan_id`], which `start-scan` set.
    ///
    /// First write wins, as it does for the storage that opened the scan: one
    /// process is one scan.
    pub fn adopt_scan_id(&self, scan_id: &str) {
        let _ = self.scan_id.set(scan_id.to_string());
    }

    /// The pending list for a write action: the engine's list on the final
    /// write when it is non-empty, `None` everywhere else. The engine only
    /// sets one after [`CloudStorage::name_pending_on_final_write`] said this
    /// cloud reads it.
    fn pending_services_on(&self, final_in_run: bool) -> Option<Vec<String>> {
        if !final_in_run {
            return None;
        }
        let pending = self
            .pending_services
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        (!pending.is_empty()).then(|| pending.clone())
    }

    /// The declared service set to ride on a write action, if the run noted
    /// one. Every write of the run carries the whole set, not the one
    /// service it writes (carrick-cloud#909).
    fn declared_services(&self) -> Option<Vec<Option<String>>> {
        self.declared_services
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
    }

    /// The set a `close-scan` may carry. Only the close of a run that wrote
    /// nothing because no service changed states it: that run read the whole
    /// config and the cloud's old row would otherwise wait for the next write.
    /// A pull request run, a `--no-upload` run and a superseded resume do not
    /// speak for what the repo's main declares, so they send none.
    fn declared_services_on_close(&self, reason: &str) -> Option<Vec<Option<String>>> {
        (reason == crate::change_scope::NO_CHANGE_REASON)
            .then(|| self.declared_services())
            .flatten()
    }

    /// A copy of `data` under the repository name this run was authorised to
    /// write, or `None` when the blob already carries it.
    ///
    /// A laptop scan derives the blob's `repo_name` from the checkout, because
    /// the indexer strips `GITHUB_REPOSITORY` from the child scan and
    /// `get_repository_name` then falls back to the directory — which is
    /// whatever the user cloned into and need not be the repository's name. The
    /// cloud compares the reported name with the basename of the repo the scan
    /// was opened for and refuses the write when they differ
    /// (`repo_not_authorized`), after the analysis has already been paid for
    /// (carrick#1022).
    ///
    /// So the name that leaves the machine is the one `start-scan` was
    /// authorised with, and the directory label stays on the blob — the local
    /// join keys every cached blob on it, and `TeeStorage` writes that copy
    /// from the caller's `data`, which this never touches.
    ///
    /// `None` on the CI path, where no scan is opened: those bodies are
    /// byte-for-byte what they were, and the repo identity there comes from the
    /// signed OIDC claims anyway.
    fn authorized_copy(&self, data: &CloudRepoData) -> Option<CloudRepoData> {
        let authorized = self.authorized_repo.get()?;
        if *authorized == data.repo_name {
            return None;
        }
        debug!(
            "Uploading the index of {} as {}, the repository this scan was authorised for",
            data.repo_name, authorized
        );
        Some(CloudRepoData {
            repo_name: authorized.clone(),
            ..data.clone()
        })
    }

    /// The files this run lost, for the write actions, or `None` when it lost
    /// none or is not on the laptop path.
    ///
    /// CI never sends the list: its own gate already aborted the run before
    /// the upload, so a CI body is byte-for-byte what it was, and a CI caller
    /// that set `CARRICK_ALLOW_PARTIAL_ANALYSIS` must not be answered with
    /// the laptop rule's `409 partial_refused`.
    ///
    /// Only the files of the service this payload is: the cloud's partial rule
    /// is decided per row (see [`crate::scan_health::unanalysed_files_for`]).
    ///
    /// Never more of them than the cloud takes ([`lost_files_to_send`]). A
    /// write that names fewer than its service lost says so on the terminal
    /// and in the run's log.
    fn unanalysed_files(&self, data: &CloudRepoData) -> LostFilesSent {
        if !self.auth.is_bearer() {
            return LostFilesSent::default();
        }
        let sent = lost_files_to_send(crate::scan_health::unanalysed_files_for(
            data.service_name.as_deref(),
        ));
        if let Some(total) = sent.total {
            warn!(
                "{}",
                lost_files_cut_line(
                    data.service_name.as_deref().unwrap_or(&data.repo_name),
                    total
                )
            );
        }
        sent
    }

    /// The files this service lost for good, for the write actions
    /// (`final_losses`, carrick#2488): their answer is final, so no re-run
    /// mends them and the cloud does not count them as owed. Sent on the
    /// same terms as [`Self::unanalysed_files`]: the laptop path only, this
    /// service's files only, cut to the bound with the total beside them.
    fn final_losses(&self, data: &CloudRepoData) -> LostFilesSent {
        if !self.auth.is_bearer() {
            return LostFilesSent::default();
        }
        lost_files_to_send(crate::scan_health::final_losses_for(
            data.service_name.as_deref(),
        ))
    }

    /// POSTs a JSON body to the upload endpoint with the OIDC bearer header,
    /// returning the raw response body on success. OIDC tokens are short-lived
    /// and a large scan outlives one, so the token is read per attempt (the
    /// provider re-mints as it nears expiry) and a 401 still gets one reactive
    /// re-mint and retry.
    /// Transient failures (network errors, 408/429/5xx) are retried with
    /// exponential backoff, up to [`max_retries_for_action`] times for the
    /// named action — the full budget for reads, one retry for the actions
    /// that write the index, where a lost response does not mean a lost write.
    async fn send_lambda<B>(&self, action: &str, body: &B) -> Result<String, StorageError>
    where
        B: serde::Serialize + ?Sized,
    {
        match &self.auth {
            CloudAuth::Oidc => self.send_lambda_oidc(action, body).await,
            CloudAuth::Bearer(token) => self.send_lambda_bearer(action, body, token).await,
        }
    }

    /// The laptop path: one long-lived credential, sent as `Authorization`.
    ///
    /// Wire contract: carrick-cloud
    /// `docs/internal/reference/laptop-scan-seam.md`, §1.3 for the headers,
    /// §2.1 for the gate's refusals and §8.2 for why this branch exists.
    ///
    /// Shorter than the OIDC loop by exactly the part that cannot apply — a
    /// Bearer credential cannot be re-minted, so a rejection is "run carrick
    /// login", not a retry (§8.2). Transient statuses keep the same budget,
    /// and every gate refusal is a 409, which `is_transient_status` already
    /// excludes: a 429 would be retried with backoff, which is why the gates
    /// are not allowed to use one (C6).
    async fn send_lambda_bearer<B>(
        &self,
        action: &str,
        body: &B,
        token: &str,
    ) -> Result<String, StorageError>
    where
        B: serde::Serialize + ?Sized,
    {
        let max_retries = max_retries_for_action(action);
        let mut retries = 0u32;
        // What earlier attempts of THIS call left behind: whether one of them
        // went unanswered, and whether a handler may still be running behind
        // it. Together they turn a later refusal of a write action from a
        // verdict into a question (carrick#1067).
        let mut lost_an_attempt = false;
        let mut may_still_run = false;
        loop {
            let (transient_error, status) = match self
                .http_client
                .post(&self.lambda_url)
                .header("Authorization", format!("Bearer {}", token))
                .header(RUN_ID_HEADER, crate::logging::run_id())
                .headers(run_repo_count_headers())
                .header(SCANNER_VERSION_HEADER, env!("CARGO_PKG_VERSION"))
                .json(body)
                .send()
                .await
            {
                Ok(response) => {
                    let status = response.status();
                    match response.text().await {
                        Ok(response_text) => {
                            if status.is_success() {
                                return Ok(response_text);
                            }
                            // Not every 403 is a credential problem. The gate
                            // answers `repo_not_authorized` and
                            // `repo_not_connected` with one too, and telling a
                            // user to log in again when the repo is simply not
                            // connected sends them to fix the one thing that
                            // is already right (§2.1). Only a 401, or the
                            // kind gate itself, is a re-login.
                            if is_credential_rejection(status, &response_text) {
                                return Err(stated_refusal_or_connection(
                                    &response_text,
                                    relogin_message(status, &response_text),
                                ));
                            }
                            if !is_transient_status(status) {
                                let refusal = refusal_message(status, &response_text);
                                // The incident's shape: the first attempt's
                                // response was lost and the retry was answered
                                // 400 in 169 ms. That 400 is about the retry,
                                // not about the write — a duplicate arriving
                                // while the first one is still committing is
                                // exactly what it looks like — so it must not
                                // read as "the upload failed" (carrick#1067).
                                return Err(if lost_an_attempt && is_write_action(action) {
                                    uncertain_write(action, refusal, may_still_run)
                                } else {
                                    stated_refusal_or_connection(&response_text, refusal)
                                });
                            }
                            (refusal_message(status, &response_text), Some(status))
                        }
                        Err(e) => (format!("Failed to read response: {}", e), Some(status)),
                    }
                }
                Err(e) => (format!("Lambda request failed: {}", e), None),
            };

            lost_an_attempt = true;
            may_still_run = may_still_run || handler_may_still_run(status);

            if retries >= max_retries {
                let message = retry_exhausted_message(action, &transient_error, retries + 1);
                return Err(if is_write_action(action) {
                    uncertain_write(action, message, may_still_run)
                } else {
                    StorageError::ConnectionError(message)
                });
            }

            let backoff = retry_backoff(retries);
            warn!(
                "{}; retrying in {}s ({}/{})",
                transient_error,
                backoff.as_secs(),
                retries + 1,
                max_retries
            );
            tokio::time::sleep(backoff).await;
            retries += 1;
        }
    }

    async fn send_lambda_oidc<B>(&self, action: &str, body: &B) -> Result<String, StorageError>
    where
        B: serde::Serialize + ?Sized,
    {
        let max_retries = max_retries_for_action(action);
        let provider =
            OidcProvider::global().map_err(|e| StorageError::ConnectionError(e.to_string()))?;

        let mut reminted = false;
        let mut retries = 0u32;
        // As in the Bearer loop: what earlier attempts of this call left
        // unanswered, and whether anything may still be running behind them
        // (carrick#1067).
        let mut lost_an_attempt = false;
        let mut may_still_run = false;
        loop {
            // Per attempt, not once per call: the upload is the last thing a
            // scan does, and on a long scan the token minted at the start has
            // expired by the time an upload retry goes out (#461). The provider
            // serves the cached token until it nears its own expiry, so this
            // costs a lock, not a request.
            let token = provider
                .token()
                .await
                .map_err(|e| StorageError::ConnectionError(e.to_string()))?;

            let (transient_error, status) = match self
                .http_client
                .post(&self.lambda_url)
                .header("X-Carrick-OIDC", &token)
                .header(RUN_ID_HEADER, crate::logging::run_id())
                .header(SCANNER_VERSION_HEADER, env!("CARGO_PKG_VERSION"))
                .json(body)
                .send()
                .await
            {
                Ok(response) => {
                    let status = response.status();
                    match response.text().await {
                        Ok(response_text) => {
                            if is_oidc_rejection(status.as_u16(), &response_text) {
                                if reminted {
                                    return Err(StorageError::ConnectionError(format!(
                                        "Carrick Cloud rejected a freshly minted OIDC token \
                                         (status {}): {}",
                                        status, response_text
                                    )));
                                }
                                warn!(
                                    "Upload returned {}; the OIDC token was rejected, re-minting and retrying",
                                    status
                                );
                                provider
                                    .remint(&token)
                                    .await
                                    .map_err(|e| StorageError::ConnectionError(e.to_string()))?;
                                reminted = true;
                                continue;
                            }

                            if status.is_success() {
                                return Ok(response_text);
                            }

                            if !is_transient_status(status) {
                                let refusal =
                                    format!("Lambda returned error {}: {}", status, response_text);
                                return Err(if lost_an_attempt && is_write_action(action) {
                                    uncertain_write(action, refusal, may_still_run)
                                } else {
                                    StorageError::ConnectionError(refusal)
                                });
                            }

                            (
                                format!("Lambda returned {}: {}", status, response_text),
                                Some(status),
                            )
                        }
                        Err(e) => (format!("Failed to read response: {}", e), Some(status)),
                    }
                }
                Err(e) => (format!("Lambda request failed: {}", e), None),
            };

            lost_an_attempt = true;
            may_still_run = may_still_run || handler_may_still_run(status);

            if retries >= max_retries {
                let message = retry_exhausted_message(action, &transient_error, retries + 1);
                return Err(if is_write_action(action) {
                    uncertain_write(action, message, may_still_run)
                } else {
                    StorageError::ConnectionError(message)
                });
            }

            let backoff = retry_backoff(retries);
            warn!(
                "{}; retrying in {}s ({}/{})",
                transient_error,
                backoff.as_secs(),
                retries + 1,
                max_retries
            );
            tokio::time::sleep(backoff).await;
            retries += 1;
        }
    }

    async fn call_lambda<T>(&self, request: &LambdaRequest) -> Result<T, StorageError>
    where
        T: for<'de> serde::Deserialize<'de>,
    {
        let response_text = self.send_lambda(&request.action, request).await?;
        serde_json::from_str(&response_text).map_err(|e| {
            StorageError::SerializationError(format!(
                "Failed to parse lambda response for action '{}': {}. Raw response: {}",
                request.action, e, response_text
            ))
        })
    }

    async fn call_lambda_generic<Req, Resp>(
        &self,
        action: &str,
        request: &Req,
    ) -> Result<Resp, StorageError>
    where
        Req: serde::Serialize,
        Resp: for<'de> serde::Deserialize<'de>,
    {
        let response_text = self.send_lambda(action, request).await?;
        serde_json::from_str(&response_text).map_err(|e| {
            StorageError::SerializationError(format!("Failed to parse lambda response: {}", e))
        })
    }

    /// PUTs content to a pre-signed S3 URL. The PUT is idempotent, so
    /// transient failures (network errors, 5xx) are retried with backoff.
    async fn upload_to_s3(&self, upload_url: &str, content: &str) -> Result<(), StorageError> {
        self.upload_to_s3_with_content_type(upload_url, content.as_bytes(), "text/plain")
            .await
    }

    /// Bytes rather than text: the analysis-job bundle is gzipped, and a
    /// lossless round trip through `String` is not available to it.
    async fn upload_to_s3_with_content_type(
        &self,
        upload_url: &str,
        content: &[u8],
        content_type: &str,
    ) -> Result<(), StorageError> {
        let mut retries = 0u32;
        loop {
            let transient_error = match self
                .http_client
                .put(upload_url)
                .header("Content-Type", content_type)
                // S3 refuses a PUT that names no length with a 411. reqwest
                // sends none for an empty body, so say it out loud: the
                // length is known here and is always sent, zero included.
                .header(reqwest::header::CONTENT_LENGTH, content.len())
                .body(content.to_vec())
                .send()
                .await
            {
                Ok(response) if response.status().is_success() => return Ok(()),
                Ok(response) => {
                    // Always include the response body — S3 returns the actual
                    // cause (AccessDenied, signature mismatch, missing header,
                    // etc.) in the XML error document. A bare status code is
                    // rarely actionable.
                    let status = response.status();
                    let body = response.text().await.unwrap_or_default();
                    if !is_transient_status(status) {
                        return Err(StorageError::ConnectionError(format!(
                            "S3 upload returned {}: {}",
                            status, body
                        )));
                    }
                    format!("S3 upload returned {}: {}", status, body)
                }
                Err(e) => format!("S3 upload failed: {}", e),
            };

            if retries >= MAX_TRANSIENT_RETRIES {
                return Err(StorageError::ConnectionError(format!(
                    "{} (after {} attempts)",
                    transient_error,
                    retries + 1
                )));
            }

            let backoff = retry_backoff(retries);
            warn!(
                "{}; retrying in {}s ({}/{})",
                transient_error,
                backoff.as_secs(),
                retries + 1,
                MAX_TRANSIENT_RETRIES
            );
            tokio::time::sleep(backoff).await;
            retries += 1;
        }
    }

    async fn store_repo_metadata(
        &self,
        data: &CloudRepoData,
        s3_url: &str,
        staged: Option<&StagedPayload>,
        type_reach: Option<&TypeReachRef>,
        position_rows: Option<&PositionRowsRef>,
        final_in_run: bool,
    ) -> Result<UploadOutcome, StorageError> {
        let lost = self.unanalysed_files(data);
        let final_losses = self.final_losses(data);
        let request = LambdaRequest {
            action: "store-metadata".to_string(),
            repo: data.repo_name.clone(),
            service_name: data.service_name.clone(),
            hash: data.commit_hash.clone(),
            filename: "types.d.ts".to_string(),
            cloud_repo_data: staged.is_none().then(|| data.clone()),
            s3_url: Some(s3_url.to_string()),
            wants_payload_url: None,
            payload_in_s3: staged.is_some().then_some(true),
            payload_sha256: staged.map(|s| s.sha256.clone()),
            payload_size: staged.map(|s| s.size),
            force_reindex: self.forces_reindex().then_some(true),
            scan_id: self.scan_id(),
            unanalysed_files: lost.named,
            unanalysed_total: lost.total,
            final_losses: final_losses.named,
            final_losses_total: final_losses.total,
            scan_final: final_in_run.then_some(true),
            pending_services: self.pending_services_on(final_in_run),
            declared_services: self.declared_services(),
            wants_type_reach_url: None,
            type_reach_sha256: type_reach.map(|r| r.sha256.clone()),
            type_reach_size: type_reach.map(|r| r.bytes),
            wants_position_rows_url: None,
            position_rows_sha256: position_rows.map(|r| r.sha256.clone()),
            position_rows_size: position_rows.map(|r| r.bytes),
            position_rows_walked_by: position_rows.map(|r| r.walked_by.clone()),
            position_rows_walked_at: position_rows.map(|r| r.walked_at.clone()),
        };

        let response: WriteActionResponse = self.call_lambda(&request).await?;
        debug!("Successfully stored metadata for {}", data.repo_name);
        report_partial_acceptance(&response, data);

        Ok(response.outcome())
    }

    /// Claim a scan slot and resolve the project, before any spend.
    ///
    /// The laptop path's replacement for the health-check probe (C9). It
    /// proves connectivity, that this holder may write this repo, that a slot
    /// is free, and whether this is a first index — and it answers
    /// `multi_service`, which the probe is the only other source of and which
    /// gates a multi-service upload. Every refusal is final: the gates answer
    /// 409, which is not a transient status, so nothing here is retried (C6).
    async fn start_scan(&self, run: &RunContext) -> Result<RunStart, StorageError> {
        let repo = run.repo_full_name.as_deref().ok_or_else(|| {
            StorageError::ConnectionError(
                "Carrick could not read owner/repo from this directory's git origin remote, so \
                 it cannot tell the cloud which repository it is scanning. Give origin a URL \
                 whose path is owner/repo, or run the scan in CI."
                    .to_string(),
            )
        })?;
        let request = StartScanRequest {
            action: "start-scan",
            repo,
            commit: &run.commit,
            dirty: run.dirty,
        };
        let response: StartScanResponse =
            self.call_lambda_generic(request.action, &request).await?;
        if response.schema != START_SCAN_SCHEMA {
            return Err(StorageError::ConnectionError(format!(
                "Carrick Cloud answered start-scan with schema '{}'; this scanner reads {}. \
                 Upgrade with npm i -g carrick@latest.",
                response.schema, START_SCAN_SCHEMA
            )));
        }
        self.multi_service
            .store(response.multi_service, std::sync::atomic::Ordering::Relaxed);
        self.accepts_pending_services.store(
            response.accepts_pending_services,
            std::sync::atomic::Ordering::Relaxed,
        );
        self.accepts_analysis_job.store(
            response.accepts_analysis_job,
            std::sync::atomic::Ordering::Relaxed,
        );
        self.dirty
            .store(run.dirty, std::sync::atomic::Ordering::Relaxed);
        // `set` rather than an assignment: one run opens one scan, and a
        // second start-scan would mean two slots for one upload. Published to
        // the process-global as well, because the four prompt-lambda clients
        // are built far from here and each of their calls must carry it.
        crate::credentials::set_scan_id(&response.scan_id);
        let _ = self.scan_id.set(response.scan_id);
        let _ = self.project_id.set(response.project_id);
        // The name every later action of this run must report for the repo,
        // taken from the string the scan was authorised with rather than from
        // anything the checkout happens to be called (carrick#1022).
        let _ = self
            .authorized_repo
            .set(repo.rsplit('/').next().unwrap_or(repo).to_string());
        info!(
            "Scanning {} into project {} ({} service(s) already indexed)",
            repo,
            response.project_slug,
            response.indexed_services.len()
        );
        Ok(RunStart {
            allowance_sentence: response.allowance_sentence,
            indexed_services: Some(response.indexed_services),
        })
    }

    /// `scan-failed` for the scan `scan_id` names, whether or not this
    /// instance opened it.
    ///
    /// The trait method reads the id this storage's own `start-scan` set, or
    /// the one [`Self::adopt_scan_id`] gave it.
    pub async fn report_scan_failed_for(&self, scan_id: &str, stage: &str, reason: &str) {
        let CloudAuth::Bearer(token) = &self.auth else {
            return;
        };

        #[derive(Serialize)]
        struct ScanFailedRequest<'a> {
            action: &'a str,
            scan_id: &'a str,
            stage: &'a str,
            reason: &'a str,
        }

        let request = ScanFailedRequest {
            action: "scan-failed",
            scan_id,
            stage,
            reason,
        };

        self.post_run_marker(token, request.action, &request).await;
    }

    /// Send one end-of-run marker, with one retry, and say at warn when both
    /// attempts failed (carrick#1472).
    ///
    /// Shared by `scan-failed`, `preflight-failed` and `close-scan`: all three
    /// describe a run that is already over, and all three are the scanner's
    /// single chance to say it died. One attempt with a debug-only failure
    /// line made that chance best effort in both directions, and nobody could
    /// tell from either side when it was missed.
    ///
    /// So: a second attempt, but only for the failures a second attempt can
    /// answer. A transport error or a 5xx is the cloud not having heard; a 4xx
    /// is the cloud having heard and decided, and sending it again would get
    /// the same decision. That line carries the refusal's `code` when the body
    /// has one, because the status alone cannot tell an action this deploy does
    /// not know (403, no code) from a scan belonging to another workspace (403
    /// `scan_not_authorized`), and after a deploy those two want opposite
    /// things done about them.
    ///
    /// Nothing here divides a budget up. The signal path is cut from outside:
    /// `main` races the whole report against
    /// [`crate::shutdown::INTERRUPTION_REPORT_BUDGET`] and abandons what is
    /// still in flight, so the second attempt is reached there only when the
    /// first failed fast, which is what a dropped connection or a prompt 5xx
    /// does. Shortening the attempt to make two of them fit would have cost
    /// markers on every other path, where a cold Lambda start is seconds and
    /// nothing is cutting the wait.
    async fn post_run_marker<B: Serialize + ?Sized>(&self, token: &str, action: &str, body: &B) {
        let mut last: Option<String> = None;
        for attempt in 0..MARKER_ATTEMPTS {
            let sent = self
                .http_client
                .post(&self.lambda_url)
                .header("Authorization", format!("Bearer {}", token))
                .header(RUN_ID_HEADER, crate::logging::run_id())
                .headers(run_repo_count_headers())
                .header(SCANNER_VERSION_HEADER, env!("CARGO_PKG_VERSION"))
                .timeout(MARKER_ATTEMPT_TIMEOUT)
                .json(body)
                .send()
                .await;

            match sent {
                Ok(response) if response.status().is_success() => {
                    debug!(action = %action, "Told Carrick Cloud how this run ended");
                    return;
                }
                Ok(response) => {
                    let status = response.status();
                    let code = refusal_code(response.text().await.ok().as_deref());
                    let said = format!(
                        "{status} ({})",
                        code.as_deref().unwrap_or("no code in the body")
                    );
                    if !is_transient_status(status) {
                        // A decision, stated once. Retrying it would ask the
                        // same question and be told the same thing.
                        debug!(
                            action = %action,
                            status = %status,
                            code = %code.as_deref().unwrap_or("none"),
                            "Carrick Cloud did not record how this run ended"
                        );
                        return;
                    }
                    last = Some(said);
                }
                Err(e) => last = Some(e.to_string()),
            }
            debug!(
                action = %action,
                attempt = attempt + 1,
                "Carrick Cloud has not recorded how this run ended: {}",
                last.as_deref().unwrap_or("no answer")
            );
        }

        warn!(
            "Carrick Cloud was not told how this run ended ({action}, {}). Its record of this \
             scan clears on its own; nothing here needs doing.",
            last.as_deref().unwrap_or("no answer")
        );
    }

    /// Stage an oversized serialized CloudRepoData to the presigned URL from
    /// check-or-upload (carrick#486). Errors clearly when the deployed cloud
    /// doesn't mint staging URLs yet, since the inline fallback is guaranteed
    /// to die at the request-size walls.
    async fn stage_payload(
        &self,
        payload_upload_url: Option<&str>,
        serialized: &str,
        repo: &str,
    ) -> Result<(), StorageError> {
        let url = payload_upload_url.ok_or_else(|| {
            StorageError::ConnectionError(format!(
                "serialized payload for {} is {} bytes (over the {} byte inline limit) \
                 but the cloud did not return payloadUploadUrl — deploy carrick-cloud \
                 with payload staging (carrick#486) first",
                repo,
                serialized.len(),
                INLINE_PAYLOAD_LIMIT_BYTES
            ))
        })?;
        debug!(
            "Staging {} byte payload for {} via presigned S3 URL",
            serialized.len(),
            repo
        );
        self.upload_to_s3_with_content_type(url, serialized.as_bytes(), "application/json")
            .await
    }

    /// PUT a service's record to the URL check-or-upload minted for it, and
    /// say whether the bytes are stored (carrick#3101, carrick#3086).
    ///
    /// Best-effort: the index is stored either way. No URL means a cloud
    /// before the record kind, which is an ordinary state, so it is said at
    /// info. A PUT that fails is said at warn, and the write then names no
    /// record, so the cloud stamps none. `what` is the record's name in
    /// those lines.
    async fn put_record(
        &self,
        what: &str,
        gz: &[u8],
        upload_url: Option<&str>,
        data: &CloudRepoData,
    ) -> bool {
        let service = super::type_reach::service_id(data);
        let Some(url) = upload_url else {
            info!(
                "The cloud offered no place for the {what} of {service}; storing the index \
                 without it"
            );
            return false;
        };
        match self
            .upload_to_s3_with_content_type(url, gz, "application/gzip")
            .await
        {
            Ok(()) => true,
            Err(e) => {
                warn!(
                    "Could not store the {what} of {service} ({e}); storing the index without it"
                );
                false
            }
        }
    }

    async fn store_type_reach<'a>(
        &self,
        object: &'a TypeReachObject,
        upload_url: Option<&str>,
        data: &CloudRepoData,
    ) -> Option<&'a TypeReachRef> {
        if !self
            .put_record("type-reach record", object.gz(), upload_url, data)
            .await
        {
            return None;
        }
        debug!(
            "Stored the type-reach record of {} ({} bytes gzipped)",
            super::type_reach::service_id(data),
            object.reference().bytes
        );
        Some(object.reference())
    }

    /// [`Self::store_type_reach`] for the position rows. Names the stored
    /// object in one info line with its size and file count.
    async fn store_position_rows<'a>(
        &self,
        object: &'a PositionRowsObject,
        upload_url: Option<&str>,
        data: &CloudRepoData,
    ) -> Option<&'a PositionRowsRef> {
        if !self
            .put_record("position rows", object.gz(), upload_url, data)
            .await
        {
            return None;
        }
        info!(
            "Stored the position rows of {} ({} B gz, {} files)",
            super::type_reach::service_id(data),
            object.reference().bytes,
            object.files()
        );
        Some(object.reference())
    }

    /// One `get-*` call for the records of `stored`'s services that `names`
    /// says have one, then each presigned URL paired with the blob it
    /// answers. Any failure, including `404 unknown_action` from a cloud
    /// before the action and `403 wrong_key_kind`, gives none; none is
    /// retried past what the transport already does for a 5xx. `what` names
    /// the record in the log line.
    async fn record_urls<'a, T: 'a>(
        &self,
        action: &str,
        what: &str,
        stored: &'a [CloudRepoData],
        names: impl Fn(&'a CloudRepoData) -> Option<&'a T>,
    ) -> Vec<(&'a CloudRepoData, &'a T, String)> {
        // One repo per call, as the trait states: the first blob's.
        let repo = stored.first().map(|data| data.repo_name.as_str());
        let named: HashMap<TypeReachKey, (&CloudRepoData, &T)> = stored
            .iter()
            .filter(|data| Some(data.repo_name.as_str()) == repo)
            .filter_map(|data| {
                let reference = names(data)?;
                // The slug the cloud keys the object by and echoes back, so
                // the answer matches the ask whatever the service's spelling.
                let key = TypeReachKey {
                    service: indexed_service_slug(data.service_name.as_deref(), &data.repo_name),
                    hash: data.commit_hash.clone(),
                };
                Some((key, (data, reference)))
            })
            .collect();
        let Some((first, _)) = named.values().next() else {
            return Vec::new();
        };
        let mut services: Vec<TypeReachKey> = named.keys().cloned().collect();
        services.sort_by(|a, b| (&a.service, &a.hash).cmp(&(&b.service, &b.hash)));
        let request = GetTypeReachRequest {
            action,
            repo: &first.repo_name,
            services,
            project_id: self.project_id.get().cloned(),
        };
        let response: GetTypeReachResponse =
            match self.call_lambda_generic(request.action, &request).await {
                Ok(response) => response,
                Err(e) => {
                    info!("No {what} read ({e})");
                    return Vec::new();
                }
            };
        response
            .records
            .into_iter()
            .filter_map(|entry| {
                let key = TypeReachKey {
                    service: entry.service,
                    hash: entry.hash,
                };
                let (data, reference) = named.get(&key)?;
                Some((*data, *reference, entry.url))
            })
            .collect()
    }

    /// Main's type-reach records for the services of `stored` whose blob
    /// names one (carrick#3101). One `get-type-reach` for all of them, then
    /// a GET per record, each checked against its blob's digest and length.
    async fn read_type_reach(&self, stored: &[CloudRepoData]) -> HashMap<String, TypeReachRecord> {
        let mut records = HashMap::new();
        for (data, reference, url) in self
            .record_urls(
                "get-type-reach",
                "type-reach records; each service is typed whole",
                stored,
                |data| data.type_reach.as_ref(),
            )
            .await
        {
            match self.fetch_type_reach(&url, reference).await {
                Some(record) => {
                    records.insert(super::type_reach::service_id(data).to_string(), record);
                }
                None => info!(
                    "The type-reach record of {} could not be read; it is typed whole",
                    super::type_reach::service_id(data)
                ),
            }
        }
        records
    }

    /// The position-rows bytes of the services of `stored` whose blob names
    /// a record (carrick#3086), the same call and GET as the type-reach
    /// read, each checked against its blob's digest and length.
    async fn read_position_rows(&self, stored: &[CloudRepoData]) -> HashMap<String, Vec<u8>> {
        let urls = self
            .record_urls(
                "get-position-rows",
                "position rows; each service is walked",
                stored,
                |data| data.position_rows.as_ref(),
            )
            .await;
        // At most four reads at once (READY-K section 6).
        let mut fetched = Vec::with_capacity(urls.len());
        for batch in urls.chunks(4) {
            let bodies = futures::future::join_all(
                batch.iter().map(|(_, _, url)| self.fetch_record_bytes(url)),
            )
            .await;
            fetched.extend(batch.iter().zip(bodies));
        }
        let mut records = HashMap::new();
        for ((data, reference, _), bytes) in fetched {
            match bytes {
                Some(bytes) if position_rows_match(&bytes, reference) => {
                    records.insert(super::type_reach::service_id(data).to_string(), bytes);
                }
                _ => info!(
                    "The position rows of {} could not be read; it is walked",
                    super::type_reach::service_id(data)
                ),
            }
        }
        records
    }

    /// One record's bytes from its presigned GET: plain request, no
    /// Authorization header (the URL carries its own auth).
    async fn fetch_record_bytes(&self, url: &str) -> Option<Vec<u8>> {
        let response = self.http_client.get(url).send().await.ok()?;
        if !response.status().is_success() {
            return None;
        }
        Some(response.bytes().await.ok()?.to_vec())
    }

    /// One type-reach record from its presigned GET, checked and parsed.
    async fn fetch_type_reach(
        &self,
        url: &str,
        reference: &TypeReachRef,
    ) -> Option<TypeReachRecord> {
        decode_type_reach(&self.fetch_record_bytes(url).await?, reference)
    }

    /// Hand over a dispatched scan's prompts: mint the URL, PUT the object,
    /// say it is there (carrick#1229).
    ///
    /// Three steps rather than one because the object is too large to inline
    /// and a presigned PUT carries no integrity condition — the same shape
    /// payload staging already uses (carrick#486). The cloud MINTS the job id
    /// on the first call, heads the object it derived the key for on the
    /// second, and compares what it finds against the digest and the length
    /// this names. Both describe the COMPRESSED object, which is what S3 holds
    /// and what `HeadObject` measures.
    ///
    /// Field names are the deployed ones (`carrick-cloud`
    /// `lambdas/check-or-upload/analysis_job_actions.js`), not the design
    /// document's: `wants_upload_url`, `payload_sha256`, `payload_size`.
    async fn submit_job(
        &self,
        bundle: &crate::analysis_job::JobBundle,
    ) -> Result<JobSubmission, StorageError> {
        let bytes = bundle.encode().map_err(StorageError::SerializationError)?;
        let (payload_sha256, payload_size) = crate::analysis_job::digest(&bytes);
        // Both calls below carry it, and the cloud validates it first on each.
        // Answering here rather than letting the cloud 400 keeps the reason in
        // the user's own terms: a dispatch is part of a scan, and without one
        // there is nothing for the job to belong to.
        let scan_id = self.scan_id().ok_or_else(|| {
            StorageError::ConnectionError(
                "This dispatch is not part of an open scan, so Carrick Cloud has nothing to \
                 attach the job to. Run the scan again so it can open with start-scan."
                    .to_string(),
            )
        })?;

        let opened: AnalysisJobResponse = self
            .call_lambda_generic(
                "submit-analysis-job",
                &SubmitAnalysisJobRequest {
                    action: "submit-analysis-job",
                    scan_id: &scan_id,
                    repo: &bundle.header.repo,
                    commit: &bundle.header.commit,
                    scanner_version: &bundle.header.scanner_version,
                    cache_version: Some(bundle.header.cache_version),
                    counts: &bundle.header.counts,
                    wants_upload_url: Some(true),
                    job_id: None,
                    payload_sha256: None,
                    payload_size: None,
                },
            )
            .await
            .map_err(already_running)?;
        if opened.schema != ANALYSIS_JOB_SCHEMA {
            return Err(StorageError::ConnectionError(format!(
                "Carrick Cloud answered submit-analysis-job with schema '{}'; this scanner \
                 reads {ANALYSIS_JOB_SCHEMA}.",
                opened.schema
            )));
        }
        let (job_id, url) = match (opened.job_id.as_deref(), opened.upload_url.as_deref()) {
            (Some(job_id), Some(url)) if !job_id.is_empty() && !url.is_empty() => (job_id, url),
            _ => {
                return Err(StorageError::ConnectionError(
                    "Carrick Cloud took the job but named no place to put it.".to_string(),
                ));
            }
        };
        // Read the cap rather than discover it by rejection: the cloud heads
        // the object and refuses one over its ceiling AFTER the whole thing
        // has been uploaded, which on this object is the expensive way to
        // learn a number it already told us (carrick#1244 is the fix, which is
        // to stop holding the rows in memory in the first place).
        if let Some(max) = opened.max_bytes
            && payload_size > max
        {
            return Err(StorageError::ConnectionError(format!(
                "This scan built {payload_size} bytes of prompts and Carrick Cloud accepts \
                 {max}. Run `carrick index` to analyse {} here instead.",
                bundle.header.repo
            )));
        }
        debug!(
            "Staging a {payload_size} byte analysis job for {}",
            bundle.header.repo
        );
        self.upload_to_s3_with_content_type(url, &bytes, "application/gzip")
            .await?;

        let confirmed: AnalysisJobResponse = self
            .call_lambda_generic(
                "submit-analysis-job",
                &SubmitAnalysisJobRequest {
                    action: "submit-analysis-job",
                    scan_id: &scan_id,
                    repo: &bundle.header.repo,
                    commit: &bundle.header.commit,
                    scanner_version: &bundle.header.scanner_version,
                    cache_version: Some(bundle.header.cache_version),
                    counts: &bundle.header.counts,
                    wants_upload_url: None,
                    job_id: Some(job_id),
                    payload_sha256: Some(&payload_sha256),
                    payload_size: Some(payload_size),
                },
            )
            .await
            .map_err(already_running)?;
        // A 200 that says the driver could not be started. The bundle is
        // stored and the job row exists, but nothing is coming for it, so this
        // is a failure however it is spelled.
        if confirmed.state.as_deref() == Some("failed") {
            return Err(StorageError::ConnectionError(
                confirmed
                    .error
                    .unwrap_or_else(|| "Carrick Cloud could not start this analysis.".to_string()),
            ));
        }
        Ok(JobSubmission {
            job_id: confirmed.job_id.unwrap_or_else(|| job_id.to_string()),
            analyze_rows: bundle.analyze.len(),
        })
    }
}

/// Re-state the one refusal that is not a fault: this repo already has an
/// analysis running (carrick#1229).
///
/// Matched on the CODE the cloud sends, which `refusal_message` puts in the
/// sentence beside its own words. The user's move is to look at the job that
/// exists, not to send a second one, and "the scan failed" reads as an
/// instruction to try again.
///
/// The sentence grows; the kind of failure does not. A refusal the cloud
/// stated stays one, so the line the user reads still starts with the cloud's
/// own words (carrick#1471).
fn already_running(error: StorageError) -> StorageError {
    let message = match &error {
        StorageError::Refused(message) | StorageError::ConnectionError(message) => message,
        _ => return error,
    };
    if !message.contains("analysis_job_in_flight") {
        return error;
    }
    let restated = format!(
        "{message}. Nothing new was sent; `carrick status` says how far the one that is \
         running has got."
    );
    match error {
        StorageError::Refused(_) => StorageError::Refused(restated),
        _ => StorageError::ConnectionError(restated),
    }
}

/// `submit-analysis-job`, sent twice: once to open the job and take the URL
/// the cloud mints with it, once to say the object is there and what it should
/// hash and measure.
#[derive(Serialize)]
struct SubmitAnalysisJobRequest<'a> {
    action: &'a str,
    /// The scan this job belongs to. The cloud reads the row it names and
    /// refuses a submission that is not part of a scan this workspace opened
    /// with `start-scan`, so this is the live scan id, never a fresh one.
    /// Required: `analysis_job_actions.js` rejects a body without it before
    /// it looks at anything else (carrick#1257).
    scan_id: &'a str,
    repo: &'a str,
    commit: &'a str,
    scanner_version: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    cache_version: Option<u32>,
    counts: &'a crate::analysis_job::JobCounts,
    #[serde(skip_serializing_if = "Option::is_none")]
    wants_upload_url: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    job_id: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    payload_sha256: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    payload_size: Option<usize>,
}

/// The 200 body of either call. Additive-tolerant, like every other response
/// on this endpoint: a field this scanner does not read is ignored.
#[derive(Deserialize)]
struct AnalysisJobResponse {
    #[serde(default)]
    schema: String,
    #[serde(default)]
    job_id: Option<String>,
    /// Minted with the job id on the first call, and the exact URL the object
    /// must land at: the cloud heads the key it derived, not one it is told.
    #[serde(default)]
    upload_url: Option<String>,
    /// What this endpoint accepts, stated rather than discovered.
    #[serde(default)]
    max_bytes: Option<usize>,
    /// `queued` on the second call, or `failed` when the driver could not be
    /// started.
    #[serde(default)]
    state: Option<String>,
    #[serde(default)]
    error: Option<String>,
}

/// The tag `submit-analysis-job` answers under, which is the bundle's own tag:
/// the action takes a `carrick.analysis-job/0` and says so back.
const ANALYSIS_JOB_SCHEMA: &str = "carrick.analysis-job/0";

#[async_trait]
impl CloudStorage for AwsStorage {
    /// Folded into every later write action's `force_reindex` — see
    /// [`AwsStorage::forces_reindex`]. Idempotent: the engine says it once per
    /// run, and saying it twice is the same statement.
    fn note_analyzed_files(&self) {
        self.analyzed
            .store(true, std::sync::atomic::Ordering::Relaxed);
    }

    fn accepts_analysis_job(&self) -> bool {
        self.accepts_analysis_job
            .load(std::sync::atomic::Ordering::Relaxed)
    }

    async fn submit_analysis_job(
        &self,
        bundle: &crate::analysis_job::JobBundle,
    ) -> Result<Option<JobSubmission>, StorageError> {
        // Asked for by the run, offered by the cloud, and only then done. A
        // cloud that has not deployed analysis jobs says nothing about them,
        // and this run scans the way it always has.
        if !CloudStorage::accepts_analysis_job(self) {
            return Ok(None);
        }
        self.submit_job(bundle).await.map(Some)
    }

    async fn upload_repo_data(
        &self,
        data: &CloudRepoData,
        final_in_run: bool,
    ) -> Result<UploadOutcome, StorageError> {
        self.upload_repo_data_with_records(data, None, None, final_in_run)
            .await
    }

    /// Each record rides the same three steps as the blob (carrick#3101,
    /// carrick#3086): check-or-upload asks for its URL, the bytes are PUT,
    /// and the write action names them. The cloud stamps the blob's
    /// `type_reach` and `position_rows` itself, after heading the object, so
    /// this side never sets them.
    async fn upload_repo_data_with_records(
        &self,
        data: &CloudRepoData,
        type_reach: Option<&TypeReachObject>,
        position_rows: Option<&PositionRowsObject>,
        final_in_run: bool,
    ) -> Result<UploadOutcome, StorageError> {
        // Everything below — the action bodies' `repo`, the inline
        // `cloudRepoData`, the staged payload's bytes — names the repository
        // from this one blob, so the substitution happens once, here.
        let authorized = self.authorized_copy(data);
        let data = authorized.as_ref().unwrap_or(data);
        let repo = &data.repo_name;

        // Payload staging decision (carrick#486): measure the serialized
        // CloudRepoData once. Over the inline limit, ask check-or-upload for
        // a presigned staging URL and keep the write-action bodies small.
        let serialized = serde_json::to_string(data).map_err(|e| {
            StorageError::SerializationError(format!("Failed to serialize repo data: {}", e))
        })?;
        let stage_payload = serialized.len() > INLINE_PAYLOAD_LIMIT_BYTES;

        // Integrity fields for the staged object, digested once over exactly
        // the bytes that get PUT (carrick#536). Not computed on the inline
        // path, where the request body is itself the authenticated payload.
        let staged = stage_payload.then(|| StagedPayload::of(&serialized));

        // Step 1: Check if we need to upload type file
        let check_request = LambdaRequest {
            action: "check-or-upload".to_string(),
            repo: repo.clone(),
            service_name: data.service_name.clone(),
            hash: data.commit_hash.clone(),
            filename: "types.d.ts".to_string(),
            cloud_repo_data: None,
            s3_url: None,
            wants_payload_url: stage_payload.then_some(true),
            payload_in_s3: None,
            payload_sha256: None,
            payload_size: None,
            // The existence check indexes nothing, so there is nothing for it
            // to supersede; the flag rides the write actions below.
            force_reindex: None,
            // The slot rides every action of the run, including this one: the
            // cloud ties the whole scan to it, not only the writes (§2.2).
            scan_id: self.scan_id(),
            // Nothing is indexed here, so there is no partial index for the
            // cloud to accept or refuse, and the slot is not released by a
            // check.
            unanalysed_files: None,
            unanalysed_total: None,
            final_losses: None,
            final_losses_total: None,
            scan_final: None,
            pending_services: None,
            declared_services: None,
            wants_type_reach_url: type_reach.is_some().then_some(true),
            type_reach_sha256: None,
            type_reach_size: None,
            wants_position_rows_url: position_rows.is_some().then_some(true),
            position_rows_sha256: None,
            position_rows_size: None,
            position_rows_walked_by: None,
            position_rows_walked_at: None,
        };

        let lambda_response: LambdaResponse = self.call_lambda(&check_request).await?;

        if stage_payload {
            self.stage_payload(
                lambda_response.payload_upload_url.as_deref(),
                &serialized,
                repo,
            )
            .await?;
        }

        // Named on the write only once its bytes are stored.
        let stored_reach = match type_reach {
            Some(object) => {
                self.store_type_reach(
                    object,
                    lambda_response.type_reach_upload_url.as_deref(),
                    data,
                )
                .await
            }
            None => None,
        };

        let stored_rows = match position_rows {
            Some(object) => {
                self.store_position_rows(
                    object,
                    lambda_response.position_rows_upload_url.as_deref(),
                    data,
                )
                .await
            }
            None => None,
        };

        // Step 2: Upload type file if needed
        if let Some(upload_url) = lambda_response.upload_url {
            if let Some(bundled_types) = data.bundled_types.as_ref() {
                debug!("Uploading bundled types to S3...");
                self.upload_to_s3(&upload_url, bundled_types).await?;

                // Step 3: Complete the upload by storing metadata
                let lost = self.unanalysed_files(data);
                let final_losses = self.final_losses(data);
                let complete_request = LambdaRequest {
                    action: "complete-upload".to_string(),
                    repo: repo.clone(),
                    service_name: data.service_name.clone(),
                    hash: data.commit_hash.clone(),
                    filename: "types.d.ts".to_string(),
                    cloud_repo_data: (!stage_payload).then(|| data.clone()),
                    s3_url: Some(lambda_response.s3_url),
                    wants_payload_url: None,
                    payload_in_s3: stage_payload.then_some(true),
                    payload_sha256: staged.as_ref().map(|s| s.sha256.clone()),
                    payload_size: staged.as_ref().map(|s| s.size),
                    force_reindex: self.forces_reindex().then_some(true),
                    scan_id: self.scan_id(),
                    unanalysed_files: lost.named,
                    unanalysed_total: lost.total,
                    final_losses: final_losses.named,
                    final_losses_total: final_losses.total,
                    scan_final: final_in_run.then_some(true),
                    pending_services: self.pending_services_on(final_in_run),
                    declared_services: self.declared_services(),
                    wants_type_reach_url: None,
                    type_reach_sha256: stored_reach.map(|r| r.sha256.clone()),
                    type_reach_size: stored_reach.map(|r| r.bytes),
                    wants_position_rows_url: None,
                    position_rows_sha256: stored_rows.map(|r| r.sha256.clone()),
                    position_rows_size: stored_rows.map(|r| r.bytes),
                    position_rows_walked_by: stored_rows.map(|r| r.walked_by.clone()),
                    position_rows_walked_at: stored_rows.map(|r| r.walked_at.clone()),
                };

                let complete_response: WriteActionResponse =
                    self.call_lambda(&complete_request).await?;
                debug!("Successfully completed upload and stored metadata");
                report_partial_acceptance(&complete_response, data);
                Ok(complete_response.outcome())
            } else {
                debug!(
                    "No bundled types available for {}; storing metadata only",
                    repo
                );
                self.store_repo_metadata(
                    data,
                    &lambda_response.s3_url,
                    staged.as_ref(),
                    stored_reach,
                    stored_rows,
                    final_in_run,
                )
                .await
            }
        } else {
            debug!("Type file already exists, just updating metadata");
            self.store_repo_metadata(
                data,
                &lambda_response.s3_url,
                staged.as_ref(),
                stored_reach,
                stored_rows,
                final_in_run,
            )
            .await
        }
    }

    async fn type_reach_records(
        &self,
        stored: &[CloudRepoData],
    ) -> HashMap<String, TypeReachRecord> {
        self.read_type_reach(stored).await
    }

    async fn position_rows_records(&self, stored: &[CloudRepoData]) -> HashMap<String, Vec<u8>> {
        self.read_position_rows(stored).await
    }

    async fn upload_type_file(
        &self,
        repo_name: &str,
        file_name: &str,
        content: &str,
    ) -> Result<(), StorageError> {
        let commit_hash = crate::cloud_storage::get_current_commit_hash(".");

        let request = LambdaRequest {
            action: "check-or-upload".to_string(),
            repo: repo_name.to_string(),
            // upload_type_file is not service-scoped (no CloudRepoData in scope);
            // the cloud falls back to the repo name, matching legacy behaviour.
            service_name: None,
            hash: commit_hash,
            filename: file_name.to_string(),
            cloud_repo_data: None,
            s3_url: None,
            wants_payload_url: None,
            payload_in_s3: None,
            payload_sha256: None,
            payload_size: None,
            force_reindex: None,
            scan_id: None,
            unanalysed_files: None,
            unanalysed_total: None,
            final_losses: None,
            final_losses_total: None,
            scan_final: None,
            pending_services: None,
            declared_services: None,
            wants_type_reach_url: None,
            type_reach_sha256: None,
            type_reach_size: None,
            wants_position_rows_url: None,
            position_rows_sha256: None,
            position_rows_size: None,
            position_rows_walked_by: None,
            position_rows_walked_at: None,
        };

        let lambda_response: LambdaResponse = self.call_lambda(&request).await?;

        if let Some(upload_url) = lambda_response.upload_url {
            self.upload_to_s3(&upload_url, content).await?;
        }

        Ok(())
    }

    async fn download_all_repo_data(
        &self,
    ) -> Result<(Vec<CloudRepoData>, HashMap<String, String>), StorageError> {
        let request = GetCrossRepoRequest {
            action: "get-cross-repo-data".to_string(),
            project_id: self.project_id.get().cloned(),
        };

        let mut response: CrossRepoResponse =
            self.call_lambda_generic(&request.action, &request).await?;

        // Staged read (carrick-cloud#456): the aggregate outgrew the Lambda
        // response cap, so the body is behind a presigned GET. Plain request,
        // no Authorization header — the URL carries its own auth and S3
        // rejects a request presenting both.
        if response.staged {
            let url = response.staged_url.as_deref().ok_or_else(|| {
                StorageError::ConnectionError(
                    "staged cross-repo response carried no staged_url".to_string(),
                )
            })?;
            info!("Cross-repo data staged to S3 by the cloud; following presigned URL");
            let staged = self.http_client.get(url).send().await.map_err(|e| {
                StorageError::ConnectionError(format!("staged cross-repo fetch failed: {e}"))
            })?;
            if !staged.status().is_success() {
                return Err(StorageError::ConnectionError(format!(
                    "staged cross-repo fetch returned {}",
                    staged.status()
                )));
            }
            response = staged.json::<CrossRepoResponse>().await.map_err(|e| {
                StorageError::SerializationError(format!(
                    "staged cross-repo body failed to parse: {e}"
                ))
            })?;
        }

        let mut all_repo_data = Vec::new();
        let mut repo_s3_urls = HashMap::new();

        for adjacent in response.repos {
            if let Some(metadata) = adjacent.metadata {
                debug!("Processing repo: {} with full metadata", adjacent.repo);
                let metadata = crate::cloud_storage::read_peer_blob(metadata.get())
                    .map_err(|e| StorageError::SerializationError(e.to_string()))?;
                repo_s3_urls.insert(metadata.repo_name.clone(), adjacent.s3_url);
                all_repo_data.push(metadata);
            } else {
                warn!("No metadata found for repo: {}", adjacent.repo);
                let repo_data = CloudRepoData {
                    implementation_answers: None,
                    library_verdicts: None,
                    repo_name: adjacent.repo.clone(),
                    service_name: None,
                    endpoints: Vec::new(),
                    calls: Vec::new(),
                    mounts: Vec::new(),
                    apps: HashMap::new(),
                    imported_handlers: Vec::new(),
                    function_definitions: HashMap::new(),
                    config_json: None,
                    package_json: None,
                    packages: None,
                    last_updated: chrono::Utc::now(),
                    commit_hash: adjacent.hash,
                    dirty: None,
                    mount_graph: None,
                    bundled_types: None,
                    type_manifest: None,
                    file_results: None,
                    cached_detection: None,
                    cached_guidance: None,
                    cached_extraction_config: None,
                    package_json_hash: None,
                    cache_version: None,
                    type_extraction_status: None,
                    types_degraded: None,
                    compat_verdicts: None,
                    type_queue: None,
                    type_queue_not_listed: None,
                    type_places: None,
                    type_places_not_listed: None,
                    pair_judgements: None,
                    pair_judgements_not_listed: None,
                    capture_stub: None,
                    external_call_candidates: None,
                    sdk_surface: None,
                    sdk_edges: None,
                    sdk_unresolved: None,
                    scanner_version: None,
                    scanner_build: None,
                    boundary: None,
                    dispatch_tables: None,
                    graphql_types: None,
                    possible_calls: None,
                    possible_calls_omitted: None,
                    unread_sites: None,
                    unread_sites_total: None,
                    unread_sites_not_listed: None,
                    claim_queue: None,
                    claim_queue_not_listed: None,
                    claim_queue_unresolved: None,
                    house_claims: None,
                    claim_queue_unresolved_by_cause: None,
                    unread_sites_by_reason: None,
                    call_through: None,
                    route_boundaries: None,
                    memory_peaks: None,
                    unfollowed_member_calls: Vec::new(),
                    unfollowed_member_calls_total: 0,
                    type_reach: None,
                    position_rows: None,
                    pair_outcomes: None,
                };
                repo_s3_urls.insert(adjacent.repo.clone(), adjacent.s3_url);
                all_repo_data.push(repo_data);
            }
        }

        Ok((all_repo_data, repo_s3_urls))
    }

    async fn upload_logs(&self, repo: &str, log_content: &str) -> Result<(), StorageError> {
        let timestamp = chrono::Utc::now().format("%Y-%m-%dT%H-%M-%S").to_string();

        #[derive(Serialize)]
        struct UploadLogsRequest {
            action: String,
            repo: String,
            timestamp: String,
            /// The laptop scan this log belongs to, so the cloud stores it
            /// against the run rather than against the repository alone: a
            /// machine that scans the same repo six times a day produces six
            /// of these, and only the slot tells them apart. Omitted on the
            /// CI path, where no scan is opened and the body is what it was.
            #[serde(skip_serializing_if = "Option::is_none")]
            scan_id: Option<String>,
        }

        #[derive(Deserialize)]
        struct UploadLogsResponse {
            #[serde(rename = "uploadUrl")]
            upload_url: String,
        }

        let request = UploadLogsRequest {
            action: "upload-logs".to_string(),
            repo: repo.to_string(),
            timestamp,
            scan_id: self.scan_id(),
        };

        let resp: UploadLogsResponse = self.call_lambda_generic(&request.action, &request).await?;
        self.upload_to_s3(&resp.upload_url, log_content).await?;

        Ok(())
    }

    /// Every run ships its log, laptop runs included (carrick#1063).
    ///
    /// It used to be CI only. The log was a 0644 file naming the developer's
    /// own machine and logging every dependency at debug, so shipping it was
    /// a privacy question rather than an observability one — and the answer
    /// was that a first index which died at minute 66 left the cloud with
    /// nothing to read. What changed is the file: it now carries this crate's
    /// debug lines and nobody else's, and the upload path redacts the home
    /// directory and drops any line naming a credential before a byte leaves
    /// (`crate::logging::Redaction`). The CI behaviour is exactly what it
    /// was.
    ///
    /// A laptop run's log is stored against its scan, so a run whose
    /// `start-scan` was refused has nowhere to put one: the cloud can only
    /// answer `404 scan_not_started`, and it is a warn line there and a wasted
    /// request here (carrick#1370). The CI path opens no scan and never had
    /// one to name, so it is unaffected.
    fn uploads_run_logs(&self) -> bool {
        match &self.auth {
            CloudAuth::Oidc => true,
            CloudAuth::Bearer(_) => self.scan_id().is_some(),
        }
    }

    /// Mark this run as dead in the cloud, naming the stage it died in.
    ///
    /// Wire contract: the usual check-or-upload envelope,
    /// `{ action: "scan-failed", scan_id, stage, reason }`, Bearer auth, 200
    /// `{ ok: true }`. Sent before the log upload, so the marker exists even
    /// if the log does not.
    ///
    /// Two bounded attempts and no backoff ladder: a run that is already
    /// failing must not spend one on telling anyone so, and a marker the cloud
    /// never receives costs the same as the nothing that was sent before this
    /// existed — the slot falls to its TTL. Nothing here can change the run's
    /// exit code.
    ///
    /// Only the laptop path: the CI path opens no scan, so there is no slot to
    /// mark and no `scan_id` to name it with. And nothing can be sent at all
    /// when the OS kills the process — a SIGKILL, an OOM, a closed lid — which
    /// is exactly the case the cloud's own slot TTL still has to cover.
    async fn report_scan_failed(&self, stage: &str, reason: &str) {
        let Some(scan_id) = self.scan_id() else {
            return;
        };
        self.report_scan_failed_for(&scan_id, stage, reason).await;
    }

    /// Tell the cloud this run died before `start-scan` opened a scan
    /// (carrick#1096).
    ///
    /// Wire contract: the check-or-upload envelope,
    /// `{ action: "preflight-failed", run_id, repo, stage, reason,
    /// scanner_version }`, Bearer auth, 202 on accept. `repo` is sent as
    /// `null` when the origin names none, never omitted.
    ///
    /// Exactly the fail marker's delivery: the same two bounded attempts, and
    /// every refusal read at debug. A cloud deployed before this action existed
    /// answers 404, and a run that stopped at a missing runtime must not add a
    /// second error about its own bookkeeping.
    ///
    /// Laptop credential only: a CI run is visible in its own Actions log and
    /// its OIDC identity is not a user the cloud could alert about. And never
    /// from a storage that opened a scan, which says `scan-failed` instead.
    ///
    /// That last gate is a guard on this instance, not the one production
    /// relies on: `main` reports through a freshly built storage whose slot is
    /// always empty, so the exclusivity with `scan-failed` is decided there,
    /// from the process-global slot `start-scan` sets
    /// ([`crate::credentials::scan_id`]).
    async fn report_preflight_failed(&self, repo: Option<&str>, stage: &str, reason: &str) {
        let CloudAuth::Bearer(token) = &self.auth else {
            return;
        };
        if self.scan_id().is_some() {
            return;
        }

        #[derive(Serialize)]
        struct PreflightFailedRequest<'a> {
            action: &'a str,
            run_id: &'a str,
            repo: Option<&'a str>,
            stage: &'a str,
            reason: &'a str,
            scanner_version: &'a str,
        }

        let request = PreflightFailedRequest {
            action: "preflight-failed",
            run_id: crate::logging::run_id(),
            repo,
            stage,
            reason,
            scanner_version: env!("CARGO_PKG_VERSION"),
        };
        self.post_run_marker(token, request.action, &request).await;
    }

    /// `close-scan`: the run ended, and it replaced no index (carrick#1262).
    ///
    /// The counterpart to `scan_final` for a run that writes nothing to the
    /// cloud: a resume the cloud answered `superseded: true`, or a run told
    /// `--no-upload` (carrick#2207). Neither sends a write action, so the
    /// write that carries `scan_final` never happens and the scan
    /// `start-scan` opened stays open: the repo's in-flight slot keeps
    /// refusing the next run for the quiet window, and the cloud's
    /// silent-scan sweep alerts about a run that did exactly what it was
    /// asked to.
    ///
    /// Wire contract: the check-or-upload envelope,
    /// `{ action: "close-scan", scan_id, reason }`, Bearer auth, 200
    /// `{ ok: true }`. `reason` is a `[a-z_]{1,64}` token that the cloud
    /// records as `unspecified` rather than refusing, because a 400 here
    /// would confirm the very scan row the call names.
    ///
    /// Exactly the fail marker's delivery, and for the same reason: one
    /// attempt, the same short timeout, every refusal at debug and none of
    /// them able to change the run's exit code. The cloud deployed today
    /// answers 403 from its action gate, which reads here as the nothing that
    /// was sent before this existed — the slot falls to its TTL.
    ///
    /// Laptop credential and an open scan only: a CI run opens no scan, so
    /// there is no slot to hand back and no `scan_id` to name it with.
    async fn report_scan_closed(&self, reason: &str) {
        let CloudAuth::Bearer(token) = &self.auth else {
            return;
        };
        let Some(scan_id) = self.scan_id() else {
            return;
        };

        #[derive(Serialize)]
        struct CloseScanRequest<'a> {
            action: &'a str,
            scan_id: &'a str,
            reason: &'a str,
            #[serde(skip_serializing_if = "Option::is_none")]
            declared_services: Option<Vec<Option<String>>>,
        }

        let request = CloseScanRequest {
            action: "close-scan",
            scan_id: &scan_id,
            reason,
            declared_services: self.declared_services_on_close(reason),
        };

        self.post_run_marker(token, request.action, &request).await;
    }

    async fn post_pr_result(
        &self,
        payload: &crate::findings::PrResultPayload,
    ) -> Result<(), StorageError> {
        // Dedicated action: unlike store-metadata/complete-upload it writes no
        // index data — the cloud gates on the project's pr_comments_enabled
        // toggle and renders/upserts the marked comment + check run itself
        // from these structured findings (OIDC identity, not the payload's
        // self-reported repo, decides where they land).
        let request = PostPrResultRequest {
            action: "post-pr-result",
            schema_version: 1,
            payload,
        };

        // Best-effort by contract (caller logs and swallows), but surface the
        // transport error so the caller can log a useful message.
        self.send_lambda(request.action, &request).await?;
        debug!(
            "Posted PR result for {} (PR #{})",
            payload.repo, payload.pr_number
        );
        Ok(())
    }

    async fn begin_run(&self, run: &RunContext) -> Result<RunStart, StorageError> {
        // The repository this run is scanning, recorded on both paths before
        // anything is written: it is what `resolve-repos` needs to answer the
        // landed-check, and the CI path never sends it anywhere else
        // (carrick#1067). No request shape changes — this reads the context
        // the run already carries.
        if let Some(full_name) = run.repo_full_name.as_deref() {
            let _ = self.repo_full_name.set(full_name.to_string());
        }
        match &self.auth {
            // The CI path, unchanged: the probe's body, its response and its
            // error handling are exactly what they were.
            CloudAuth::Oidc => self.health_check().await.map(|()| RunStart::default()),
            CloudAuth::Bearer(_) => self.start_scan(run).await,
        }
    }

    /// Ask `resolve-repos` what the index holds for this service: this run's
    /// commit, on a row that moved while this run was writing it.
    ///
    /// Both halves are load-bearing. The commit alone confirms a row a
    /// PREVIOUS generation left at the same hash, which is the ordinary state
    /// of a `--no-cache` run or a second scan of a dirty tree — exactly the
    /// write this check is asked about. `updated_at` is the server's own
    /// stamp on the row ([`crate::cloud_storage`] laptop-scan seam; the write
    /// handlers set it to `new Date().toISOString()`).
    ///
    /// Fail-closed in every direction: no remote to name the repository, a
    /// schema this scanner does not read, a row under no matching service
    /// slug, a null or unreadable hash or timestamp, and a row that has not
    /// moved all answer "not this run's", because the caller turns `true` into
    /// "the write landed, carry on".
    async fn index_landed(
        &self,
        data: &CloudRepoData,
        written_after: chrono::DateTime<chrono::Utc>,
    ) -> Result<bool, StorageError> {
        let full_name = self.repo_full_name.get().ok_or_else(|| {
            StorageError::ConnectionError(
                "This clone has no github.com origin remote, so Carrick cannot ask the cloud \
                 what it holds for this repository."
                    .to_string(),
            )
        })?;
        let basename = full_name.rsplit('/').next().unwrap_or(full_name);
        let wanted = indexed_service_slug(data.service_name.as_deref(), basename);

        let request = ResolveReposRequest {
            action: "resolve-repos",
            repos: [full_name],
        };
        let response: ResolveReposResponse =
            self.call_lambda_generic(request.action, &request).await?;
        if response.schema != RESOLVE_REPOS_SCHEMA {
            return Err(StorageError::ConnectionError(format!(
                "Carrick Cloud answered resolve-repos with schema '{}'; this scanner reads {}.",
                response.schema, RESOLVE_REPOS_SCHEMA
            )));
        }

        let stored = response
            .repos
            .iter()
            .find(|repo| repo.full_name.eq_ignore_ascii_case(full_name))
            .and_then(|repo| {
                repo.services
                    .iter()
                    .find(|service| service.service == wanted)
            });
        let at_this_commit = stored
            .and_then(|service| service.hash.as_deref())
            .is_some_and(|hash| hash == data.commit_hash);
        let moved = stored
            .and_then(|service| service.updated_at.as_deref())
            .is_some_and(|updated_at| row_moved_since(updated_at, written_after));
        debug!(
            "Landed check for {}/{}: index holds {:?} updated {:?}, this run wrote {} from {}",
            full_name,
            wanted,
            stored.and_then(|service| service.hash.as_deref()),
            stored.and_then(|service| service.updated_at.as_deref()),
            data.commit_hash,
            written_after.to_rfc3339()
        );
        Ok(at_this_commit && moved)
    }

    async fn health_check(&self) -> Result<(), StorageError> {
        let request = LambdaRequest {
            action: "check-or-upload".to_string(),
            repo: "health".to_string(),
            service_name: None,
            hash: "health-check".to_string(),
            filename: "health.ts".to_string(),
            cloud_repo_data: None,
            s3_url: None,
            wants_payload_url: None,
            payload_in_s3: None,
            payload_sha256: None,
            payload_size: None,
            force_reindex: None,
            scan_id: None,
            unanalysed_files: None,
            unanalysed_total: None,
            final_losses: None,
            final_losses_total: None,
            scan_final: None,
            pending_services: None,
            declared_services: None,
            wants_type_reach_url: None,
            type_reach_sha256: None,
            type_reach_size: None,
            wants_position_rows_url: None,
            position_rows_sha256: None,
            position_rows_size: None,
            position_rows_walked_by: None,
            position_rows_walked_at: None,
        };

        match self.call_lambda::<LambdaResponse>(&request).await {
            Ok(resp) => {
                // Record whether the cloud advertises a service-aware key, so
                // the multi-service upload gate can open without a scanner
                // release once the cloud deploys the key change.
                self.multi_service
                    .store(resp.multi_service, std::sync::atomic::Ordering::Relaxed);
                Ok(())
            }
            Err(StorageError::ConnectionError(msg))
                if msg.contains("401") || msg.contains("403") =>
            {
                Ok(()) // Lambda is responding, just rejecting our health check
            }
            Err(e) => Err(e),
        }
    }

    fn name_pending_on_final_write(&self, pending_services: &[String]) -> bool {
        // Read the flag, never guess it: a cloud that did not answer it stamps
        // a first index done on the final write, and nothing unstamps it. A
        // run with no scan (CI) has no first index to keep open.
        if self.scan_id.get().is_none()
            || !self
                .accepts_pending_services
                .load(std::sync::atomic::Ordering::Relaxed)
        {
            return false;
        }
        *self
            .pending_services
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = pending_services.to_vec();
        true
    }

    fn note_declared_services(&self, declared: &[Option<String>]) {
        *self
            .declared_services
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(declared.to_vec());
    }

    fn supports_multi_service(&self) -> bool {
        self.multi_service
            .load(std::sync::atomic::Ordering::Relaxed)
    }

    // Oversized payloads go to the presigned staging object rather than the
    // request body. Unconditionally true, and honest because it is: this is a
    // property of the upload path, not a cloud capability to be discovered. A
    // cloud that has not shipped staging returns no `payloadUploadUrl`, and
    // `stage_payload` fails the upload with that named as the cause instead of
    // silently truncating the payload.
    fn stages_oversized_payloads(&self) -> bool {
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use reqwest::StatusCode;

    /// The field names the deployed `submit-analysis-job` reads, pinned here
    /// because getting one wrong is a 400 nothing local can reproduce
    /// (carrick#1229; `carrick-cloud/lambdas/check-or-upload/analysis_job_actions.js`).
    ///
    /// The cloud gates the first call on `wants_upload_url === true && !job_id`
    /// and the second on `job_id` + `payload_sha256` + `payload_size`, each
    /// with its own 400. It mints the job id itself, so the first call names
    /// none.
    #[test]
    fn the_submit_request_uses_the_names_the_cloud_reads() {
        let counts = crate::analysis_job::JobCounts {
            analyze_file: 3,
            ..Default::default()
        };
        let asking = SubmitAnalysisJobRequest {
            action: "submit-analysis-job",
            scan_id: "scan_1",
            repo: "owner/api",
            commit: "abc",
            scanner_version: "0.0.0",
            cache_version: Some(21),
            counts: &counts,
            wants_upload_url: Some(true),
            job_id: None,
            payload_sha256: None,
            payload_size: None,
        };
        let body: serde_json::Value =
            serde_json::from_str(&serde_json::to_string(&asking).unwrap()).unwrap();
        // Every field the cloud refuses the body for not having, on EITHER
        // call. Asserting the names we send are spelled right is not the same
        // check: carrick#1257 shipped a request that spelled all of them
        // correctly and simply never sent `scan_id`, which this list would
        // have caught and the assertions below would not.
        for required in ["action", "scan_id", "repo", "commit", "scanner_version"] {
            assert!(
                body.get(required).is_some(),
                "submit-analysis-job refuses a body with no `{required}`; \
                 see carrick-cloud lambdas/check-or-upload/analysis_job_actions.js"
            );
        }
        assert_eq!(body["scan_id"], "scan_1");
        assert_eq!(body["wants_upload_url"], true);
        assert!(body.get("job_id").is_none(), "the cloud mints it");
        assert!(body.get("payload_sha256").is_none());
        assert_eq!(body["counts"]["analyze_file"], 3);
        assert_eq!(body["cache_version"], 21);

        let confirming = SubmitAnalysisJobRequest {
            job_id: Some("job_1"),
            payload_sha256: Some(&"a".repeat(64)),
            payload_size: Some(2048),
            wants_upload_url: None,
            ..asking
        };
        let body: serde_json::Value =
            serde_json::from_str(&serde_json::to_string(&confirming).unwrap()).unwrap();
        assert_eq!(body["job_id"], "job_1");
        assert_eq!(body["payload_sha256"], "a".repeat(64));
        assert_eq!(body["payload_size"], 2048);
        assert!(
            body.get("wants_upload_url").is_none(),
            "asking again would mint a second job"
        );
        // The second call is validated by the same guard as the first, so it
        // carries the scan too.
        assert_eq!(body["scan_id"], "scan_1");
    }

    /// And the names it answers with. `upload_url` is the exact place the
    /// object must land: the cloud heads the key it derived, not one it is
    /// told about.
    #[test]
    fn the_submit_response_is_read_by_the_names_the_cloud_sends() {
        let opened: AnalysisJobResponse = serde_json::from_value(serde_json::json!({
            "schema": "carrick.analysis-job/0",
            "job_id": "job_1",
            "upload_url": "https://example.invalid/put",
            "max_bytes": 104_857_600u64,
        }))
        .unwrap();
        assert_eq!(opened.schema, ANALYSIS_JOB_SCHEMA);
        assert_eq!(opened.job_id.as_deref(), Some("job_1"));
        assert_eq!(
            opened.upload_url.as_deref(),
            Some("https://example.invalid/put")
        );
        assert_eq!(opened.max_bytes, Some(100 * 1024 * 1024));

        // A 200 that says the driver never started. The bundle is stored and
        // the row exists, and nothing is coming for it.
        let dead: AnalysisJobResponse = serde_json::from_value(serde_json::json!({
            "schema": "carrick.analysis-job/0",
            "job_id": "job_1",
            "state": "failed",
            "failure_reason": "dispatch_failed",
            "error": "The analysis could not be started. Run the scan again.",
        }))
        .unwrap();
        assert_eq!(dead.state.as_deref(), Some("failed"));
        assert!(dead.error.is_some());
    }

    /// A repo that already has an analysis running is not a fault, and the
    /// move is to look at the job that exists rather than send another.
    #[test]
    fn the_in_flight_refusal_is_restated_rather_than_read_as_a_failure() {
        let body = serde_json::json!({
            "error": "owner/api already has an analysis running. Run carrick status to see how far along it is.",
            "code": "analysis_job_in_flight",
            "job_id": "job_1",
        })
        .to_string();
        let refused =
            stated_refusal_or_connection(&body, refusal_message(StatusCode::CONFLICT, &body));
        let StorageError::Refused(said) = already_running(refused) else {
            panic!("the error keeps its kind");
        };
        assert!(said.contains("already has an analysis running"), "{said}");
        assert!(said.contains("Nothing new was sent"), "{said}");

        // Anything else is passed through untouched.
        let other = already_running(StorageError::ConnectionError("no".to_string()));
        assert!(matches!(other, StorageError::ConnectionError(said) if said == "no"));
    }

    #[test]
    fn transient_statuses_are_retryable() {
        assert!(is_transient_status(StatusCode::REQUEST_TIMEOUT));
        assert!(is_transient_status(StatusCode::TOO_MANY_REQUESTS));
        assert!(is_transient_status(StatusCode::INTERNAL_SERVER_ERROR));
        assert!(is_transient_status(StatusCode::BAD_GATEWAY));
        assert!(is_transient_status(StatusCode::SERVICE_UNAVAILABLE));
        assert!(is_transient_status(StatusCode::GATEWAY_TIMEOUT));
    }

    #[test]
    fn permanent_statuses_are_not_retryable() {
        assert!(!is_transient_status(StatusCode::BAD_REQUEST));
        assert!(!is_transient_status(StatusCode::UNAUTHORIZED));
        assert!(!is_transient_status(StatusCode::FORBIDDEN));
        assert!(!is_transient_status(StatusCode::NOT_FOUND));
        assert!(!is_transient_status(StatusCode::PAYLOAD_TOO_LARGE));
    }

    #[test]
    fn backoff_grows_exponentially() {
        assert_eq!(retry_backoff(0), Duration::from_secs(2));
        assert_eq!(retry_backoff(1), Duration::from_secs(4));
        assert_eq!(retry_backoff(2), Duration::from_secs(8));
    }

    /// Payload-staging wire contract (carrick#486): the flags serialize under
    /// the camelCase names the cloud reads, and are omitted entirely when
    /// unset so requests to older clouds are byte-identical to pre-staging
    /// scanners.
    #[test]
    fn payload_staging_flags_serialize_by_name_and_omit_when_none() {
        let bare = LambdaRequest {
            action: "check-or-upload".to_string(),
            repo: "r".to_string(),
            service_name: None,
            hash: "h".to_string(),
            filename: "types.d.ts".to_string(),
            cloud_repo_data: None,
            s3_url: None,
            wants_payload_url: None,
            payload_in_s3: None,
            payload_sha256: None,
            payload_size: None,
            force_reindex: None,
            scan_id: None,
            unanalysed_files: None,
            unanalysed_total: None,
            final_losses: None,
            final_losses_total: None,
            scan_final: None,
            pending_services: None,
            declared_services: None,
            wants_type_reach_url: None,
            type_reach_sha256: None,
            type_reach_size: None,
            wants_position_rows_url: None,
            position_rows_sha256: None,
            position_rows_size: None,
            position_rows_walked_by: None,
            position_rows_walked_at: None,
        };
        let json = serde_json::to_string(&bare).unwrap();
        assert!(!json.contains("wantsPayloadUrl"));
        assert!(!json.contains("payloadInS3"));

        let staged = LambdaRequest {
            wants_payload_url: Some(true),
            payload_in_s3: Some(true),
            ..bare
        };
        let json = serde_json::to_string(&staged).unwrap();
        assert!(json.contains("\"wantsPayloadUrl\":true"));
        assert!(json.contains("\"payloadInS3\":true"));
    }

    /// Staged-payload integrity (carrick#536): the digest is lowercase hex of
    /// the raw serialized bytes, and the size is their byte length — not the
    /// character count of some re-encoding of the same data.
    #[test]
    fn staged_payload_digest_is_lowercase_hex_of_the_raw_bytes() {
        // Known SHA-256 vector.
        let staged = StagedPayload::of("abc");
        assert_eq!(
            staged.sha256,
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(staged.size, 3);
        assert_eq!(staged.sha256.len(), 64);
        assert!(
            staged
                .sha256
                .chars()
                .all(|c| c.is_ascii_digit() || ('a'..='f').contains(&c))
        );

        // Multi-byte characters count as bytes, matching what S3 stores.
        let multibyte = StagedPayload::of("{\"note\":\"café\"}");
        assert_eq!(multibyte.size, 16);
    }

    /// The integrity fields ride the write actions under the camelCase names
    /// the cloud reads, and are omitted on every request that does not stage —
    /// the inline body is itself the authenticated payload, so there is no
    /// second hop to verify.
    /// Both write actions answer 200 either way, so `already_current` is the
    /// only thing separating "the cloud re-indexed" from "the cloud skipped".
    /// It is snake_case on the wire (matching `scanner_version` on the payload,
    /// not the camelCase request fields), and its absence — an older cloud, or
    /// a body that carries only `success`/`message` — must read as "indexed".
    #[test]
    fn write_action_response_reads_already_current_and_defaults_to_indexed() {
        let skipped: WriteActionResponse = serde_json::from_str(
            r#"{"success":true,"message":"Metadata stored successfully","already_current":true}"#,
        )
        .expect("a short-circuit body parses");
        assert_eq!(skipped.already_current, Some(true));

        let indexed: WriteActionResponse = serde_json::from_str(
            r#"{"success":true,"message":"Metadata stored successfully","already_current":false}"#,
        )
        .expect("an explicit false parses");
        assert_eq!(indexed.already_current, Some(false));

        // Absent (older cloud, or the complete-upload body with its extra
        // fields): parses, and `unwrap_or(false)` reads it as "indexed".
        let legacy: WriteActionResponse = serde_json::from_str(
            r#"{"success":true,"message":"done","s3Url":"s3://b/k","metadata":{"pk":"w","sk":"p"}}"#,
        )
        .expect("a body without the field still parses");
        assert!(legacy.already_current.is_none());
        assert!(!legacy.already_current.unwrap_or(false));

        // And a body with neither field — the write actions have carried
        // different shapes over time and none of them may be dropped.
        let bare: WriteActionResponse =
            serde_json::from_str("{}").expect("an empty body still parses");
        assert!(bare.already_current.is_none());
    }

    #[test]
    fn integrity_fields_serialize_by_name_and_omit_when_none() {
        let inline = LambdaRequest {
            action: "store-metadata".to_string(),
            repo: "r".to_string(),
            service_name: None,
            hash: "h".to_string(),
            filename: "types.d.ts".to_string(),
            cloud_repo_data: None,
            s3_url: None,
            wants_payload_url: None,
            payload_in_s3: None,
            payload_sha256: None,
            payload_size: None,
            force_reindex: None,
            scan_id: None,
            unanalysed_files: None,
            unanalysed_total: None,
            final_losses: None,
            final_losses_total: None,
            scan_final: None,
            pending_services: None,
            declared_services: None,
            wants_type_reach_url: None,
            type_reach_sha256: None,
            type_reach_size: None,
            wants_position_rows_url: None,
            position_rows_sha256: None,
            position_rows_size: None,
            position_rows_walked_by: None,
            position_rows_walked_at: None,
        };
        let json = serde_json::to_string(&inline).unwrap();
        assert!(!json.contains("payloadSha256"));
        assert!(!json.contains("payloadSize"));

        let digest = StagedPayload::of("{}");
        let staged = LambdaRequest {
            payload_in_s3: Some(true),
            payload_sha256: Some(digest.sha256.clone()),
            payload_size: Some(digest.size),
            ..inline
        };
        let v = serde_json::to_value(&staged).unwrap();
        assert_eq!(v["payloadSha256"], digest.sha256);
        assert_eq!(v["payloadSize"], 2);
    }

    /// carrick#885: `force_reindex` is the run's statement that it superseded
    /// its own generation, and the cloud's freshness guard reads it by that
    /// exact snake_case key (matching `service_name` / `scanner_version`, not
    /// the camelCase staging fields). Absent on an ordinary scan, so a cached
    /// run's body is byte-for-byte what it was before the field existed and a
    /// cloud deployed without the reader ignores it.
    #[test]
    fn force_reindex_rides_the_write_action_and_is_omitted_when_unset() {
        let cached = LambdaRequest {
            action: "store-metadata".to_string(),
            repo: "r".to_string(),
            service_name: None,
            hash: "h".to_string(),
            filename: "types.d.ts".to_string(),
            cloud_repo_data: None,
            s3_url: None,
            wants_payload_url: None,
            payload_in_s3: None,
            payload_sha256: None,
            payload_size: None,
            force_reindex: None,
            scan_id: None,
            unanalysed_files: None,
            unanalysed_total: None,
            final_losses: None,
            final_losses_total: None,
            scan_final: None,
            pending_services: None,
            declared_services: None,
            wants_type_reach_url: None,
            type_reach_sha256: None,
            type_reach_size: None,
            wants_position_rows_url: None,
            position_rows_sha256: None,
            position_rows_size: None,
            position_rows_walked_by: None,
            position_rows_walked_at: None,
        };
        let json = serde_json::to_string(&cached).unwrap();
        assert!(
            !json.contains("force_reindex"),
            "an unforced run must omit the field, not send false: {json}"
        );

        let forced = LambdaRequest {
            force_reindex: Some(true),
            ..cached
        };
        let v = serde_json::to_value(&forced).unwrap();
        assert_eq!(v["force_reindex"], true);
    }

    /// carrick#536: `complete-upload` and `store-metadata` write the index, so
    /// a 5xx on them is ambiguous rather than final — the gateway can cut the
    /// connection while the handler runs on and commits. One retry is enough
    /// to catch the duplicate-recognition path; more just repeats the work.
    /// Reads keep the full budget.
    #[test]
    fn write_actions_get_one_retry_and_reads_keep_the_full_budget() {
        assert_eq!(max_retries_for_action("complete-upload"), 1);
        assert_eq!(max_retries_for_action("store-metadata"), 1);

        assert_eq!(
            max_retries_for_action("check-or-upload"),
            MAX_TRANSIENT_RETRIES
        );
        assert_eq!(
            max_retries_for_action("get-cross-repo-data"),
            MAX_TRANSIENT_RETRIES
        );
        assert_eq!(max_retries_for_action("upload-logs"), MAX_TRANSIENT_RETRIES);
        assert_eq!(
            max_retries_for_action("post-pr-result"),
            MAX_TRANSIENT_RETRIES
        );
        // An action this file does not know is treated as a read.
        assert_eq!(max_retries_for_action("some-new-action"), 3);
    }

    /// 5xx stays retryable as a status — the write cap is what bounds it, not
    /// a status reclassification. Reclassifying would give writes zero retries
    /// and lose the one attempt that recovers a cold start.
    #[test]
    fn write_cap_bounds_retries_without_reclassifying_5xx() {
        assert!(is_transient_status(StatusCode::GATEWAY_TIMEOUT));
        assert!(is_transient_status(StatusCode::INTERNAL_SERVER_ERROR));
        let write = max_retries_for_action("store-metadata");
        let read = max_retries_for_action("check-or-upload");
        assert_eq!(write, MAX_WRITE_RETRIES);
        assert!(write >= 1, "one retry is still made");
        assert!(write < read, "writes are capped below the read budget");
    }

    /// Exhausting the budget on a write must not read as "the scan is lost".
    /// The write may have landed before the gateway cut the response, which is
    /// exactly what happened on the incident behind carrick#536.
    #[test]
    fn write_exhaustion_message_says_the_index_may_already_be_current() {
        let msg = retry_exhausted_message("store-metadata", "Lambda returned 504: timeout", 2);
        assert!(msg.contains("Lambda returned 504: timeout"));
        assert!(msg.contains("after 2 attempts"));
        assert!(msg.contains("store-metadata"));
        assert!(msg.contains("may already be current"));

        // Reads are unambiguous — no such caveat.
        let read = retry_exhausted_message("get-cross-repo-data", "boom", 4);
        assert_eq!(read, "boom (after 4 attempts)");
    }

    /// A pre-staging cloud omits `payloadUploadUrl` entirely; a staging cloud
    /// sends it as a string or null. All three must deserialize.
    #[test]
    fn payload_upload_url_tolerates_all_cloud_generations() {
        let old_cloud = r#"{"exists":false,"s3Url":"s","uploadUrl":null,"hash":"h"}"#;
        let parsed: LambdaResponse = serde_json::from_str(old_cloud).unwrap();
        assert_eq!(parsed.payload_upload_url, None);

        let null_url =
            r#"{"exists":false,"s3Url":"s","uploadUrl":null,"hash":"h","payloadUploadUrl":null}"#;
        let parsed: LambdaResponse = serde_json::from_str(null_url).unwrap();
        assert_eq!(parsed.payload_upload_url, None);

        let minted = r#"{"exists":false,"s3Url":"s","uploadUrl":null,"hash":"h","payloadUploadUrl":"https://bucket/staging"}"#;
        let parsed: LambdaResponse = serde_json::from_str(minted).unwrap();
        assert_eq!(
            parsed.payload_upload_url.as_deref(),
            Some("https://bucket/staging")
        );
    }

    /// The transport envelope flattens the payload next to the action tag —
    /// the cloud reads `action`/`schema_version` and the payload fields from
    /// one top-level object (pr-result-pipeline.md wire shape).
    #[test]
    fn post_pr_result_request_flattens_payload_with_envelope() {
        let payload = crate::findings::PrResultPayload {
            repo: "api-server".to_string(),
            pr_number: 7,
            head_sha: None,
            run_id: None,
            topology: crate::findings::Topology {
                repo_name: "api-server".to_string(),
                local_service_count: 1,
                peer_repo_count: 0,
            },
            stats: crate::findings::ScanStats {
                endpoints: 1,
                calls: 2,
            },
            findings: vec![],
            delta: None,
            verified: vec![],
            graphql: crate::findings::GraphqlStatus {
                libraries: vec![],
                operations_indexed: false,
            },
            has_types: true,
            baseline: None,
            checked: None,
            functions: None,
        };
        let request = PostPrResultRequest {
            action: "post-pr-result",
            schema_version: 1,
            payload: &payload,
        };
        let v = serde_json::to_value(&request).unwrap();
        assert_eq!(v["action"], "post-pr-result");
        assert_eq!(v["schema_version"], 1);
        // Payload fields sit at the top level, not nested under "payload".
        assert_eq!(v["repo"], "api-server");
        assert_eq!(v["pr_number"], 7);
        assert_eq!(v["stats"]["calls"], 2);
        assert!(v.get("payload").is_none());
    }

    /// The cloud gzips `get-cross-repo-data` only for callers that advertise
    /// gzip, so a scanner that stays silent is served — and size-checked
    /// against — the uncompressed aggregate, and past ~5.8 MB the response
    /// breaches Lambda's synchronous cap and comes back as a 413 that
    /// `is_transient_status` correctly refuses to retry. Both halves of the
    /// fix are properties of the client, not of any call site, so pin them
    /// both here: the request must advertise gzip, and a gzipped response
    /// must deserialize as if it had never been compressed.
    ///
    /// Guards the reqwest `gzip` crate feature specifically: drop it from
    /// Cargo.toml and this test fails on the `accept-encoding` assertion.
    #[tokio::test]
    async fn cloud_client_advertises_gzip_and_inflates_the_response() {
        use flate2::Compression;
        use flate2::write::GzEncoder;
        use std::io::{Read, Write};
        use std::net::TcpListener;

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();

        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut buf = [0u8; 8192];
            let n = stream.read(&mut buf).unwrap();
            let request = String::from_utf8_lossy(&buf[..n]).to_string();

            let body = r#"{"repos":[{"repo":"api-server","hash":"deadbeef",
                "s3Url":"https://example.invalid/api-server.json",
                "filename":"api-server.json","metadata":null,
                "lastUpdated":"2026-07-27T00:00:00Z"}]}"#;
            let mut encoder = GzEncoder::new(Vec::new(), Compression::default());
            encoder.write_all(body.as_bytes()).unwrap();
            let gzipped = encoder.finish().unwrap();

            let head = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\n\
                 Content-Encoding: gzip\r\nContent-Length: {}\r\n\
                 Connection: close\r\n\r\n",
                gzipped.len()
            );
            stream.write_all(head.as_bytes()).unwrap();
            stream.write_all(&gzipped).unwrap();
            stream.flush().unwrap();
            request
        });

        // The production builder, plus no_proxy so CI proxy env vars can't
        // intercept the localhost call (same guard as the OIDC tests).
        let client = http_client_builder().no_proxy().build().unwrap();
        let response = client
            .post(format!("http://{}/types/check-or-upload", addr))
            .json(&GetCrossRepoRequest {
                action: "get-cross-repo-data".to_string(),
                project_id: None,
            })
            .send()
            .await
            .unwrap();

        // Inflated transparently: no manual decode, no `Content-Encoding`
        // left on the response for a caller to have to notice.
        assert!(response.headers().get("content-encoding").is_none());
        let parsed: CrossRepoResponse = response.json().await.unwrap();
        assert_eq!(parsed.repos.len(), 1);
        assert_eq!(parsed.repos[0].repo, "api-server");
        assert_eq!(parsed.repos[0].hash, "deadbeef");
        assert!(parsed.repos[0].s3_url.ends_with("api-server.json"));

        let request = server.join().unwrap();
        assert!(
            request
                .to_lowercase()
                .lines()
                .any(|l| l.starts_with("accept-encoding:") && l.contains("gzip")),
            "client did not advertise gzip; the reqwest `gzip` feature is off: {request}"
        );
    }

    /// Staged read (carrick-cloud#456): a response with `staged: true` and a
    /// `staged_url` deserializes with an empty `repos` (the cloud omits the
    /// key on purpose), and a plain response without the fields stays exactly
    /// as before. Pins the serde defaults the follow logic keys on.
    #[test]
    fn cross_repo_response_staged_shape_deserializes() {
        let staged: CrossRepoResponse = serde_json::from_str(
            r#"{"staged":true,"staged_url":"https://bucket.s3/k?sig=x","raw_bytes":25638735,"repo_count":43}"#,
        )
        .unwrap();
        assert!(staged.staged);
        assert_eq!(
            staged.staged_url.as_deref(),
            Some("https://bucket.s3/k?sig=x")
        );
        assert!(staged.repos.is_empty());

        let plain: CrossRepoResponse = serde_json::from_str(r#"{"repos":[]}"#).unwrap();
        assert!(!plain.staged);
        assert!(plain.staged_url.is_none());

        // A staged flag with no URL is the malformed case the follow logic
        // must refuse rather than treat as an empty project.
        let malformed: CrossRepoResponse = serde_json::from_str(r#"{"staged":true}"#).unwrap();
        assert!(malformed.staged);
        assert!(malformed.staged_url.is_none());
    }

    /// A peer row whose `name_scope` holds a scope this build has no word for
    /// (a newer scanner wrote it) never fails the cross-repo fetch: a peer
    /// blob that does not read stops the fetch (carrick#1740), so one such row
    /// would otherwise stop the scan. The value is kept, and the matcher
    /// restricts it like `service` (carrick#1663).
    #[test]
    fn a_peer_row_with_an_unknown_scope_never_fails_the_cross_repo_fetch() {
        let row = serde_json::json!({
            "owner": null,
            "key": { "protocol": "pubsub", "topic": "sync" },
            "params": [],
            "request_body": null,
            "response_body": null,
            "handler_name": null,
            "request_type": null,
            "response_type": null,
            "file_path": "src/sync.ts:1",
            "name_scope": { "scope": "region", "namespace": null },
        });
        let body = serde_json::json!({
            "repos": [{
                "repo": "org/svc-a",
                "hash": "deadbeef",
                "s3Url": "https://example.invalid/svc-a.json",
                "filename": "svc-a.json",
                "lastUpdated": "2026-10-02T00:00:00Z",
                "metadata": {
                    "repo_name": "org/svc-a",
                    "service_name": "svc-a",
                    "endpoints": [row.clone()],
                    "calls": [row],
                    "mounts": [], "apps": {},
                    "imported_handlers": [], "function_definitions": {},
                    "last_updated": "2026-10-02T00:00:00Z",
                    "commit_hash": "deadbeef"
                }
            }]
        });
        let parsed: CrossRepoResponse =
            serde_json::from_str(&body.to_string()).expect("the response reads");
        // Each peer's blob is read on its own (carrick#1740), so that is the
        // read the unknown scope must not fail.
        let metadata = crate::cloud_storage::read_peer_blob(
            parsed.repos[0]
                .metadata
                .as_ref()
                .expect("the peer's metadata")
                .get(),
        )
        .expect("an unknown scope never fails the fetch");
        for row in metadata.endpoints.iter().chain(&metadata.calls) {
            let scope = row
                .name_scope
                .as_ref()
                .expect("the row keeps its name_scope");
            assert_eq!(scope.scope, "region");
            assert!(!scope.crosses_services());
        }
    }
    /// One request against a local server, with the laptop credential. Returns
    /// the raw request the server saw, so the headers and the body are both
    /// assertable.
    fn bearer_storage(
        responses: Vec<(u16, String)>,
    ) -> (AwsStorage, std::thread::JoinHandle<Vec<String>>) {
        let (base, server) = crate::agent_service::tests::stub_server(responses);
        let storage = AwsStorage::for_test(
            &format!("{base}/types/check-or-upload"),
            CloudAuth::Bearer("carrick_sk_live_test".to_string()),
            false,
        );
        (storage, server)
    }

    fn run_context(dirty: bool) -> RunContext {
        RunContext {
            repo_full_name: Some("example/api".to_string()),
            commit: "4f2a1c9000000000000000000000000000000000".to_string(),
            dirty,
        }
    }

    fn body_of(request: &str) -> serde_json::Value {
        let (_, body) = request
            .split_once("\r\n\r\n")
            .expect("a request with a body");
        serde_json::from_str(body).expect("a JSON body")
    }

    fn has_header(request: &str, name: &str, value: &str) -> bool {
        request.lines().any(|line| {
            line.to_ascii_lowercase()
                .starts_with(&format!("{}:", name.to_ascii_lowercase()))
                && line.contains(value)
        })
    }

    /// The laptop branch of `begin_run`: `start-scan` instead of the health
    /// probe, the credential as `Authorization`, and the three answers the
    /// rest of the run needs — the slot, `multi_service`, and whether any
    /// service already has rows (§2.1, C9).
    #[tokio::test]
    async fn start_scan_opens_a_laptop_run_and_carries_its_answers() {
        let (storage, server) = bearer_storage(vec![(
            200,
            serde_json::json!({
                "schema": "carrick.start-scan/0",
                "scan_id": "scan_01J",
                "project_id": "proj_1",
                "project_slug": "payments",
                "indexed_services": ["api", "web"],
                "multi_service": true,
                "allowance_sentence": "candidates not refreshed since 2026-09-01."
            })
            .to_string(),
        )]);

        let start = storage.begin_run(&run_context(true)).await.unwrap();
        assert_eq!(
            start.allowance_sentence.as_deref(),
            Some("candidates not refreshed since 2026-09-01.")
        );
        assert_eq!(
            start.indexed_services.as_deref(),
            Some(["api".to_string(), "web".to_string()].as_slice())
        );
        // The probe is the only other source of this flag, and it is not on
        // this path; without it a multi-service repo would scan, pay, and
        // upload nothing but a warning.
        assert!(storage.supports_multi_service());
        // A dirty run supersedes its own generation, or the next scan at the
        // same HEAD is told the index is current (C10).
        assert!(storage.forces_reindex());
        assert_eq!(storage.scan_id().as_deref(), Some("scan_01J"));

        let request = &server.join().unwrap()[0];
        assert!(
            has_header(request, "authorization", "Bearer carrick_sk_live_test"),
            "{request}"
        );
        assert!(
            !request.to_ascii_lowercase().contains("x-carrick-oidc"),
            "the laptop branch must not send the OIDC header: {request}"
        );
        let body = body_of(request);
        assert_eq!(body["action"], "start-scan");
        // The full owner/repo, not the basename every other action sends.
        assert_eq!(body["repo"], "example/api");
        assert_eq!(body["commit"], "4f2a1c9000000000000000000000000000000000");
        assert_eq!(body["dirty"], true);
    }

    /// A count gate answers 409, and 409 is not a transient status — so the
    /// refusal is made once and reported with the code the user can act on.
    /// A 429 here would be retried with backoff, which is why the gates are
    /// not allowed to use one (C6).
    #[tokio::test]
    async fn a_gate_refusal_is_final_and_names_its_code() {
        let (storage, server) = bearer_storage(vec![(
            409,
            serde_json::json!({
                "error": "A scan of example/api is already running.",
                "code": "laptop_scan_in_flight"
            })
            .to_string(),
        )]);

        let error = storage.begin_run(&run_context(false)).await.unwrap_err();
        let message = error.to_string();
        assert!(message.contains("already running"), "{message}");
        assert!(message.contains("laptop_scan_in_flight"), "{message}");

        assert_eq!(
            server.join().unwrap().len(),
            1,
            "a gate refusal must not be retried"
        );
    }

    /// A refusal the cloud stated reaches the user as the cloud wrote it, with
    /// nothing in front of it about a connection (carrick#1471).
    ///
    /// The line the caller prints is `Carrick Cloud did not open this scan:
    /// {error}`, so whatever this renders is the whole of what a held repo
    /// tells its user. "Connection error" in front of it said the network had
    /// failed and left the reader distrusting the one sentence that names the
    /// time to try again.
    #[tokio::test]
    async fn a_refusal_the_cloud_stated_reads_as_the_cloud_wrote_it() {
        let (storage, server) = bearer_storage(vec![(
            409,
            serde_json::json!({
                "error": "A scan of example/api you started is still running, so the repo \
                          is held. If it has stopped, try again after 14:42 UTC.",
                "code": "laptop_scan_in_flight"
            })
            .to_string(),
        )]);

        let message = storage
            .begin_run(&run_context(false))
            .await
            .unwrap_err()
            .to_string();
        assert!(
            !message.to_lowercase().contains("connection"),
            "a refusal the cloud stated names no connection: {message}"
        );
        assert!(
            message.starts_with("A scan of example/api you started is still running"),
            "{message}"
        );
        assert!(
            message.contains("try again after 14:42 UTC. (laptop_scan_in_flight, HTTP 409)"),
            "{message}"
        );
        assert_eq!(server.join().unwrap().len(), 1);
    }

    /// And the wording that says a connection failed is kept for the failures
    /// that are one: a body this client could not read is a transport as far
    /// as anyone here can tell, whatever status came with it.
    #[tokio::test]
    async fn a_body_that_is_not_the_envelope_still_reads_as_a_connection_failure() {
        let (storage, server) =
            bearer_storage(vec![(409, "<html>409 Conflict</html>".to_string())]);

        let message = storage
            .begin_run(&run_context(false))
            .await
            .unwrap_err()
            .to_string();
        assert!(message.starts_with("Connection error:"), "{message}");
        assert_eq!(server.join().unwrap().len(), 1);
    }

    /// 409 is the status every laptop gate must use, precisely because this
    /// classifier does not retry it. Pinned here so a later widening of the
    /// transient set cannot silently turn a refusal into a retry storm.
    #[test]
    fn a_gate_refusal_status_is_not_transient() {
        assert!(!is_transient_status(StatusCode::CONFLICT));
    }

    /// A credential the cloud will not accept cannot be re-minted, so the
    /// answer is a sentence, not a retry (§8.2).
    #[tokio::test]
    async fn a_rejected_credential_says_run_carrick_login_and_stops() {
        let (storage, server) = bearer_storage(vec![(
            403,
            serde_json::json!({ "error": "wrong key kind", "code": "wrong_key_kind" }).to_string(),
        )]);

        let message = storage
            .begin_run(&run_context(false))
            .await
            .unwrap_err()
            .to_string();
        assert!(message.contains("carrick login"), "{message}");
        assert!(message.contains("wrong_key_kind"), "{message}");
        assert_eq!(server.join().unwrap().len(), 1, "a 403 is not retried");
    }

    /// A cloud that has not deployed the action answers something else, and
    /// the scanner says so rather than reading a body it does not understand.
    #[tokio::test]
    async fn an_unknown_start_scan_schema_is_refused() {
        let (storage, server) = bearer_storage(vec![(
            200,
            serde_json::json!({
                "schema": "carrick.start-scan/1",
                "scan_id": "s", "project_id": "p", "project_slug": "q"
            })
            .to_string(),
        )]);
        let message = storage
            .begin_run(&run_context(false))
            .await
            .unwrap_err()
            .to_string();
        assert!(message.contains("carrick.start-scan/0"), "{message}");
        server.join().unwrap();
    }

    /// The first-scan partial rule's two answers, as the scanner reads them.
    /// A 200 carrying `partial` is an acceptance and the run continues; a 409
    /// `partial_refused` is final and names the files, because "re-run the
    /// scan" without them is not actionable (§4).
    #[test]
    fn the_partial_upload_envelopes_parse_as_acceptance_and_refusal() {
        let accepted: WriteActionResponse = serde_json::from_str(
            r#"{"success":true,"partial":true,
                "unanalysed_files":[{"path":"src/routes/orders.ts","reason":"model_error"}]}"#,
        )
        .expect("the 200 acceptance parses");
        assert_eq!(accepted.partial, Some(true));
        assert_eq!(
            accepted.unanalysed_files.as_deref(),
            Some(
                [UnanalysedFile {
                    path: "src/routes/orders.ts".to_string(),
                    reason: "model_error".to_string(),
                }]
                .as_slice()
            )
        );

        // An ordinary 200 carries neither key, and must still parse.
        let ordinary: WriteActionResponse =
            serde_json::from_str(r#"{"success":true,"message":"done"}"#).unwrap();
        assert_eq!(ordinary.partial, None);
        assert!(ordinary.unanalysed_files.is_none());

        let refusal = refusal_message(
            StatusCode::CONFLICT,
            r#"{"error":"This service already has an index.","code":"partial_refused",
                "unanalysed_files":[{"path":"src/routes/orders.ts","reason":"model_error"},
                                    {"path":"src/routes/refunds.ts","reason":"internal_error"}]}"#,
        );
        assert!(refusal.contains("already has an index"), "{refusal}");
        assert!(refusal.contains("partial_refused"), "{refusal}");
        assert!(refusal.contains("2 file(s) had no analysis"), "{refusal}");
        assert!(refusal.contains("src/routes/refunds.ts"), "{refusal}");
    }

    /// The run-scoped envelope fields ride the write actions under the exact
    /// snake_case keys the cloud reads, and every one of them is omitted when
    /// unset — so a CI upload's body is byte-for-byte what it was before this
    /// release and a cloud deployed without the readers ignores them (§8.6).
    #[test]
    fn the_run_scoped_envelope_fields_serialize_by_name_and_omit_when_none() {
        let ci = LambdaRequest {
            action: "store-metadata".to_string(),
            repo: "r".to_string(),
            service_name: None,
            hash: "h".to_string(),
            filename: "types.d.ts".to_string(),
            cloud_repo_data: None,
            s3_url: None,
            wants_payload_url: None,
            payload_in_s3: None,
            payload_sha256: None,
            payload_size: None,
            force_reindex: None,
            scan_id: None,
            unanalysed_files: None,
            unanalysed_total: None,
            final_losses: None,
            final_losses_total: None,
            scan_final: None,
            pending_services: None,
            declared_services: None,
            wants_type_reach_url: None,
            type_reach_sha256: None,
            type_reach_size: None,
            wants_position_rows_url: None,
            position_rows_sha256: None,
            position_rows_size: None,
            position_rows_walked_by: None,
            position_rows_walked_at: None,
        };
        let json = serde_json::to_string(&ci).unwrap();
        for field in [
            "scan_id",
            "unanalysed_files",
            "scan_final",
            "pending_services",
        ] {
            assert!(!json.contains(field), "{field} must be omitted: {json}");
        }

        let laptop = LambdaRequest {
            scan_id: Some("scan_01J".to_string()),
            unanalysed_files: Some(vec![UnanalysedFile {
                path: "src/a.ts".to_string(),
                reason: "model_error".to_string(),
            }]),
            scan_final: Some(true),
            pending_services: Some(vec!["billing".to_string()]),
            ..ci
        };
        let v = serde_json::to_value(&laptop).unwrap();
        assert_eq!(v["scan_id"], "scan_01J");
        assert_eq!(v["scan_final"], true);
        assert_eq!(v["pending_services"], serde_json::json!(["billing"]));
        assert_eq!(v["unanalysed_files"][0]["path"], "src/a.ts");
        assert_eq!(v["unanalysed_files"][0]["reason"], "model_error");
        assert!(
            v.get("unanalysed_total").is_none(),
            "a list that names every file states no total: {v}"
        );
    }

    /// The cloud's bound on `unanalysed_files`, copied from carrick-cloud
    /// `lambdas/check-or-upload/laptop_upload.js` (`MAX_UNANALYSED_FILES`).
    /// Kept apart from [`MAX_UNANALYSED_FILES_SENT`] on purpose: this is the
    /// rule the deployed cloud applies, and that is what the scanner sends.
    /// If the cloud's number moves, this one is the copy to move with it.
    const CLOUD_MAX_UNANALYSED_FILES: usize = 500;

    /// The cloud's validation of a write body's `unanalysed_files`, as
    /// `normalizeUnanalysedFiles` in that file states it: absent or null is
    /// no list; anything else must be an array of at most
    /// [`CLOUD_MAX_UNANALYSED_FILES`] entries, each an object with a
    /// non-empty `path` string. `reason` is taken as it comes. A body that
    /// fails it is answered `400 validation_failed`. `Ok` is how many files
    /// the cloud reads.
    fn the_clouds_rule_for_unanalysed_files(body: &serde_json::Value) -> Result<usize, String> {
        let raw = match body.get("unanalysed_files") {
            None | Some(serde_json::Value::Null) => return Ok(0),
            Some(raw) => raw,
        };
        let entries = raw
            .as_array()
            .ok_or("unanalysed_files must be an array of { path, reason }")?;
        if entries.len() > CLOUD_MAX_UNANALYSED_FILES {
            return Err(format!(
                "unanalysed_files may not exceed {CLOUD_MAX_UNANALYSED_FILES} entries"
            ));
        }
        for entry in entries {
            let object = entry
                .as_object()
                .ok_or("unanalysed_files must be an array of { path, reason }")?;
            let path = object.get("path").and_then(|path| path.as_str());
            if path.is_none_or(|path| path.trim().is_empty()) {
                return Err("every unanalysed_files entry needs a non-empty path".to_string());
            }
        }
        Ok(entries.len())
    }

    /// `count` lost files of one service, in the order a run records them,
    /// which is the order their calls ended in and not the order of their
    /// paths.
    fn lost_files(count: usize) -> Vec<UnanalysedFile> {
        (0..count)
            .rev()
            .map(|i| UnanalysedFile {
                path: format!("src/routes/r{i:04}.ts"),
                reason: "model_error".to_string(),
            })
            .collect()
    }

    /// The body of a write for a service that lost `lost`, as it goes on the
    /// wire.
    fn write_body_for(lost: Vec<UnanalysedFile>) -> serde_json::Value {
        let sent = lost_files_to_send(lost);
        serde_json::to_value(LambdaRequest {
            action: "store-metadata".to_string(),
            repo: "r".to_string(),
            service_name: Some("api".to_string()),
            hash: "h".to_string(),
            filename: "types.d.ts".to_string(),
            cloud_repo_data: None,
            s3_url: None,
            wants_payload_url: None,
            payload_in_s3: None,
            payload_sha256: None,
            payload_size: None,
            force_reindex: None,
            scan_id: Some("scan_01J".to_string()),
            unanalysed_files: sent.named,
            unanalysed_total: sent.total,
            final_losses: None,
            final_losses_total: None,
            scan_final: Some(true),
            pending_services: Some(vec!["api".to_string()]),
            declared_services: None,
            wants_type_reach_url: None,
            type_reach_sha256: None,
            type_reach_size: None,
            wants_position_rows_url: None,
            position_rows_sha256: None,
            position_rows_size: None,
            position_rows_walked_by: None,
            position_rows_walked_at: None,
        })
        .unwrap()
    }

    /// carrick#1955: a service that owes more files than the cloud takes in
    /// one list still sends a write the cloud accepts. At 501 and at 1,000
    /// owed files the body passes the cloud's rule, names the first 500 by
    /// path and states the true total beside them. The whole list would have
    /// been answered `400 validation_failed`, and the service would have
    /// reached no index.
    #[test]
    fn a_write_for_more_lost_files_than_the_cloud_takes_passes_the_clouds_rule() {
        for owed in [501, 1000] {
            let whole = serde_json::json!({ "unanalysed_files": lost_files(owed) });
            assert_eq!(
                the_clouds_rule_for_unanalysed_files(&whole),
                Err("unanalysed_files may not exceed 500 entries".to_string()),
                "the rule this test copies no longer refuses {owed} entries"
            );

            let body = write_body_for(lost_files(owed));
            assert_eq!(
                the_clouds_rule_for_unanalysed_files(&body),
                Ok(CLOUD_MAX_UNANALYSED_FILES),
                "{owed} owed files"
            );
            assert_eq!(body["unanalysed_total"], owed);
            let named: Vec<&str> = body["unanalysed_files"]
                .as_array()
                .unwrap()
                .iter()
                .map(|file| file["path"].as_str().unwrap())
                .collect();
            let mut first_by_path: Vec<String> =
                lost_files(owed).into_iter().map(|file| file.path).collect();
            first_by_path.sort();
            first_by_path.truncate(MAX_UNANALYSED_FILES_SENT);
            assert_eq!(named, first_by_path, "{owed} owed files");
            assert_eq!(body["unanalysed_files"][0]["reason"], "model_error");
        }
    }

    /// A list the cloud takes whole goes exactly as it was: every file, in
    /// the order the run recorded them, and no total. So a write for 500
    /// lost files or fewer is byte for byte what it was, and a service that
    /// lost none sends neither key.
    #[test]
    fn a_write_within_the_clouds_bound_sends_its_list_as_it_was() {
        for owed in [1, 499, 500] {
            let body = write_body_for(lost_files(owed));
            assert_eq!(the_clouds_rule_for_unanalysed_files(&body), Ok(owed));
            assert_eq!(
                body["unanalysed_files"],
                serde_json::to_value(lost_files(owed)).unwrap(),
                "{owed} owed files were reordered or cut"
            );
            assert!(body.get("unanalysed_total").is_none(), "{body}");
        }
        let none = write_body_for(Vec::new());
        assert!(none.get("unanalysed_files").is_none(), "{none}");
        assert!(none.get("unanalysed_total").is_none(), "{none}");
        assert_eq!(the_clouds_rule_for_unanalysed_files(&none), Ok(0));
    }

    /// The scanner's bound is the cloud's. A scanner that sent more would be
    /// refused, and one that sent fewer would name fewer files than it could.
    #[test]
    fn the_scanner_sends_as_many_lost_files_as_the_cloud_takes_and_no_more() {
        assert_eq!(MAX_UNANALYSED_FILES_SENT, CLOUD_MAX_UNANALYSED_FILES);
    }

    /// What is cut is said: the line names the service, the true total, how
    /// many the upload names and where the rest are named.
    #[test]
    fn the_cut_line_says_how_many_files_there_are_and_how_many_the_upload_names() {
        assert_eq!(
            lost_files_cut_line("api", 1000),
            "api has 1000 files with no analysis. Its upload names the first 500 by path, the \
             most Carrick Cloud takes, and states the total. This run's log names each one."
        );
    }

    /// The sentence for an accepted partial index counts the files the
    /// service lost, not the ones its write named: with 1,000 lost and 500
    /// echoed, the index is missing 1,000. With nothing cut it reads as it
    /// always did.
    #[test]
    fn an_accepted_partial_index_counts_every_file_the_service_lost() {
        let echoed = lost_files_to_send(lost_files(1000)).named.unwrap();
        assert_eq!(
            partial_acceptance_line("api", &echoed, 1000, "Run the scan again to fill them in."),
            "Carrick indexed api without 1000 file(s) the model did not answer for \
             (src/routes/r0000.ts, src/routes/r0001.ts, src/routes/r0002.ts and 997 more). This \
             was accepted because api had no index yet. Run the scan again to fill them in."
        );

        let two = lost_files(2);
        assert_eq!(
            partial_acceptance_line("api", &two, 2, "Run the scan again to fill them in."),
            "Carrick indexed api without 2 file(s) the model did not answer for \
             (src/routes/r0001.ts, src/routes/r0000.ts). This was accepted because api had no \
             index yet. Run the scan again to fill them in."
        );
    }

    /// A `409 partial_refused` for a write of `files`, with whatever the
    /// cloud answers under `unanalysed_total`.
    fn refused_partial(files: Vec<UnanalysedFile>, total: Option<serde_json::Value>) -> String {
        let mut body = serde_json::json!({
            "error": "This service already has an index.",
            "code": "partial_refused",
            "unanalysed_files": files,
        });
        if let Some(total) = total {
            body["unanalysed_total"] = total;
        }
        refusal_message(StatusCode::CONFLICT, &body.to_string())
    }

    /// A refused partial upload echoes the list the write sent, and a cloud
    /// that reads the count answers it beside the list: the refusal then
    /// says how many files the write stood for, not how many it named.
    #[test]
    fn a_refusal_counts_the_files_the_cloud_says_the_write_stood_for() {
        let named = || lost_files_to_send(lost_files(1000)).named.unwrap();
        let stated = refused_partial(named(), Some(serde_json::json!(1000)));
        assert!(
            stated.contains(". 1000 file(s) had no analysis: src/routes/r0000.ts"),
            "{stated}"
        );
        assert!(stated.ends_with("and 995 more"), "{stated}");
        assert!(stated.contains("already has an index"), "{stated}");
    }

    /// The cloud deployed before the count answers none. An echo as long as
    /// a write's list can be may then stand for more, so its count is worded
    /// as the floor it is. A count that is no whole number, or is lower than
    /// the list beside it, is read as none, and the refusal still says its
    /// sentence and its code.
    #[test]
    fn a_refusal_with_no_count_words_a_full_list_as_a_floor() {
        let named = || lost_files_to_send(lost_files(1000)).named.unwrap();
        for unusable in [
            None,
            Some(serde_json::json!("many")),
            Some(serde_json::json!(999.5)),
            Some(serde_json::json!(-1)),
            Some(serde_json::json!(499)),
            Some(serde_json::Value::Null),
        ] {
            let full = refused_partial(named(), unusable.clone());
            assert!(
                full.contains(". At least 500 file(s) had no analysis: src/routes/r0000.ts"),
                "{unusable:?}: {full}"
            );
            assert!(full.ends_with("and 495 more"), "{unusable:?}: {full}");
            assert!(
                full.contains("already has an index") && full.contains("partial_refused"),
                "{unusable:?}: {full}"
            );
        }

        let short = refused_partial(lost_files(499), None);
        assert!(short.contains(". 499 file(s) had no analysis: "), "{short}");
    }

    /// The 200 that accepts a partial index answers the count too. It is
    /// read when it is a whole number and as nothing otherwise, and never
    /// costs the answer its other fields.
    #[test]
    fn an_accepted_partial_index_reads_the_count_the_cloud_answers() {
        let accepted = |total: &str| -> WriteActionResponse {
            serde_json::from_str(&format!(
                r#"{{"success":true,"partial":true,"unanalysed_total":{total},
                    "unanalysed_files":[{{"path":"src/a.ts","reason":"model_error"}}]}}"#
            ))
            .expect("the 200 acceptance parses whatever its count")
        };
        assert_eq!(accepted("1000").unanalysed_total, Some(1000));
        for unusable in [r#""many""#, "999.5", "-1", "null"] {
            let answer = accepted(unusable);
            assert_eq!(answer.unanalysed_total, None, "{unusable}");
            assert_eq!(answer.partial, Some(true), "{unusable}");
            assert_eq!(answer.unanalysed_files.map(|files| files.len()), Some(1));
        }
        let before_the_count: WriteActionResponse = serde_json::from_str(
            r#"{"success":true,"partial":true,
                "unanalysed_files":[{"path":"src/a.ts","reason":"model_error"}]}"#,
        )
        .unwrap();
        assert_eq!(before_the_count.unanalysed_total, None);

        // The sentence counts what the cloud says it accepted.
        let echoed = lost_files_to_send(lost_files(1000)).named.unwrap();
        let line = partial_acceptance_line("api", &echoed, 1000, "Run the scan again.");
        assert!(line.contains("without 1000 file(s)"), "{line}");
    }

    /// carrick#1955 with carrick#1909, end to end and offline. A service's
    /// file route has stopped answering, so the file stage leaves more files
    /// owed than the cloud takes in one list, every one of them never sent
    /// (`model_busy_not_asked`). The write the storage client then puts on
    /// the wire passes the cloud's rule: 500 entries, the first by path, and
    /// the true total beside them, where the whole list would have been
    /// answered `400 validation_failed`. Nothing the run holds is cut: it
    /// still names every owed file, which is what its summary and its retry
    /// of owed work read.
    ///
    /// The file stage is the real one, offline: each file raises a candidate,
    /// is dispatched, and ends on the injected error, which is the one the
    /// retry loop returns for a call it never sent.
    #[tokio::test]
    #[serial_test::serial]
    async fn a_service_owing_more_files_than_the_cloud_takes_sends_a_write_the_cloud_accepts() {
        use crate::agents::file_orchestrator::FileOrchestrator;
        use crate::agents::framework_guidance_agent::{
            FrameworkGuidance, PatternExample, ProtocolGuidance,
        };

        const OWED: usize = CLOUD_MAX_UNANALYSED_FILES + 1;
        const SERVICE: &str = "owes-more-than-one-list-holds";
        const FILE_ROUTE: &str = "/analyze-file";
        // Only this test's files hold it, so only their calls are ended.
        const MARKER: &str = "/owed-by-carrick-1955/";

        // SAFETY: `#[serial]`, so no other test that reads these runs beside
        // this one.
        unsafe {
            std::env::set_var("CARRICK_MOCK_ALL", "1");
            std::env::set_var("CARRICK_SKIP_INTENTS", "1");
        }
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().canonicalize().unwrap();
        std::fs::create_dir_all(root.join("src/routes")).unwrap();
        let files: Vec<std::path::PathBuf> = (0..OWED)
            .map(|i| {
                let path = root.join(format!("src/routes/r{i:04}.ts"));
                std::fs::write(
                    &path,
                    format!(
                        "import express from \"express\";\n\nconst app = express();\n\n\
                         app.get(\"{MARKER}{i}\", (_req, res) => {{\n  res.json({{ ok: true }});\n}});\n"
                    ),
                )
                .unwrap();
                path
            })
            .collect();
        let guidance = ProtocolGuidance::from([(
            crate::operation::Protocol::Http,
            FrameworkGuidance {
                mount_patterns: vec![],
                endpoint_patterns: vec![PatternExample {
                    pattern: ".get(".to_string(),
                    description: "a route registration".to_string(),
                    framework: "generic".to_string(),
                }],
                middleware_patterns: vec![],
                data_fetching_patterns: vec![],
                triage_hints: String::new(),
                parsing_notes: String::new(),
                guidance_key: None,
            },
        )]);

        crate::scan_health::forget_service_losses(Some(SERVICE));
        crate::agent_service::inject_mock_not_asked(FILE_ROUTE, MARKER, OWED);
        let requested = || {
            crate::agent_service::request_counts()
                .get(FILE_ROUTE)
                .copied()
                .unwrap_or(0)
        };
        let before = requested();
        crate::current_service::scope(Some(SERVICE.to_string()), async {
            FileOrchestrator::new(crate::agent_service::AgentService::new())
                .analyze_files(
                    &files,
                    &std::collections::HashMap::new(),
                    &guidance,
                    &crate::framework_detector::DetectionResult {
                        data_fetchers: vec!["express".to_string()],
                        ..Default::default()
                    },
                    &root,
                    &root,
                    &crate::workspace_resolver::WorkspaceIndex::build_with_aliases(&root, None),
                    &[],
                    &Default::default(),
                    &Default::default(),
                    &crate::url_normalizer::UrlNormalizer::default_permissive(),
                )
                .await
                .expect("the analysis runs")
        })
        .await;
        let requests_made = requested() - before;
        let losses = crate::scan_health::service_losses(Some(SERVICE));

        // The write, as the storage client sends it for this service.
        let (storage, server) = bearer_storage_in_scan(
            vec![
                check_ok(),
                (
                    200,
                    serde_json::json!({ "success": true, "partial": true }).to_string(),
                ),
            ],
            "scan_01J",
        );
        let data = CloudRepoData {
            service_name: Some(SERVICE.to_string()),
            ..blob()
        };
        let uploaded = storage.upload_repo_data(&data, true).await;
        let held = crate::scan_health::unanalysed_files_for(Some(SERVICE));
        // The run's losses are the process's: leave none for a later test.
        crate::scan_health::forget_service_losses(Some(SERVICE));
        // SAFETY: as above.
        unsafe {
            std::env::remove_var("CARRICK_MOCK_ALL");
            std::env::remove_var("CARRICK_SKIP_INTENTS");
        }

        assert_eq!(
            (losses.files, losses.capacity_files, losses.final_files),
            (OWED, OWED, 0),
            "{losses:?}"
        );
        assert_eq!(requests_made, 0, "a file that was never sent is no request");
        uploaded.expect("a first index that owes files lands");

        let requests = server.join().unwrap();
        assert_eq!(requests.len(), 2, "the existence check and one write");
        let write = body_of(&requests[1]);
        assert_eq!(
            the_clouds_rule_for_unanalysed_files(&write),
            Ok(CLOUD_MAX_UNANALYSED_FILES)
        );
        assert_eq!(write["unanalysed_total"], OWED);
        let sent = write["unanalysed_files"].as_array().unwrap();
        assert!(
            sent.iter()
                .all(|file| file["reason"] == crate::agent_service::NOT_ASKED_CODE),
            "every owed file names the scanner's code for a call that was never sent"
        );
        let named: Vec<&str> = sent
            .iter()
            .map(|file| file["path"].as_str().unwrap())
            .collect();
        let mut first_by_path: Vec<String> = held.iter().map(|file| file.path.clone()).collect();
        first_by_path.sort();
        first_by_path.truncate(MAX_UNANALYSED_FILES_SENT);
        assert_eq!(named, first_by_path);
        assert_eq!(
            held.len(),
            OWED,
            "the run still holds every owed file after the write named 500 of them"
        );
    }

    /// Every cloud request this client makes names its run and its release.
    ///
    /// The prompt-lambda calls have carried both since they existed; the
    /// storage and action calls carried only their credential, so nothing on
    /// the cloud side could join a `check-or-upload` row to the run that made
    /// the model calls beside it (carrick#1063). Asserted on the wire, with
    /// the credential still in place, because the header set is the contract
    /// and not the builder call that produces it.
    #[tokio::test]
    async fn a_laptop_request_names_its_run_and_its_release() {
        let (storage, server) = bearer_storage(vec![check_ok()]);

        storage.health_check().await.unwrap();

        let request = &server.join().unwrap()[0];
        assert!(
            has_header(request, "authorization", "Bearer carrick_sk_live_test"),
            "{request}"
        );
        assert_eq!(
            header_of(request, RUN_ID_HEADER).as_deref(),
            Some(crate::logging::run_id()),
            "{request}"
        );
        assert_eq!(
            header_of(request, SCANNER_VERSION_HEADER).as_deref(),
            Some(env!("CARGO_PKG_VERSION")),
            "{request}"
        );
    }

    /// A run that declared its repo count sends it beside the run key
    /// (cloud#1363), on the wire, so the cloud can hold each repo's email for
    /// the run's one mail.
    #[tokio::test]
    #[serial_test::serial]
    async fn a_request_in_a_counted_run_says_how_many_repos_the_run_covers() {
        // SAFETY: a `#[serial]` test; the variable is read per request.
        unsafe { std::env::set_var(RUN_REPO_COUNT_ENV, "3") };
        let (storage, server) = bearer_storage(vec![check_ok()]);
        storage.health_check().await.unwrap();
        unsafe { std::env::remove_var(RUN_REPO_COUNT_ENV) };

        let request = &server.join().unwrap()[0];
        assert_eq!(
            header_of(request, RUN_REPO_COUNT_HEADER).as_deref(),
            Some("3"),
            "{request}"
        );
        assert_eq!(
            header_of(request, RUN_ID_HEADER).as_deref(),
            Some(crate::logging::run_id()),
            "{request}"
        );
    }

    /// The old request: no declared count, no header, which is exactly what
    /// every release before this one sent. A value that is not a positive
    /// count is dropped rather than sent.
    #[tokio::test]
    #[serial_test::serial]
    async fn a_request_with_no_declared_count_sends_no_count_header() {
        for declared in [None, Some("0"), Some("two"), Some("")] {
            // SAFETY: a `#[serial]` test; the variable is read per request.
            unsafe {
                match declared {
                    Some(value) => std::env::set_var(RUN_REPO_COUNT_ENV, value),
                    None => std::env::remove_var(RUN_REPO_COUNT_ENV),
                }
            }
            let (storage, server) = bearer_storage(vec![check_ok()]);
            storage.health_check().await.unwrap();
            unsafe { std::env::remove_var(RUN_REPO_COUNT_ENV) };

            let request = &server.join().unwrap()[0];
            assert_eq!(
                header_of(request, RUN_REPO_COUNT_HEADER),
                None,
                "{declared:?}: {request}"
            );
            assert_eq!(
                header_of(request, RUN_ID_HEADER).as_deref(),
                Some(crate::logging::run_id()),
                "{request}"
            );
        }
    }

    /// The same two headers on the CI branch, where the credential is the
    /// minted OIDC token rather than a bearer secret. Serialised because the
    /// provider reads the runner's variables out of the process environment
    /// and is a process-global once it has.
    #[tokio::test]
    #[serial_test::serial]
    async fn a_ci_request_names_its_run_and_its_release() {
        let issued = crate::oidc::tests::jwt_with_exp(
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_secs()
                + 3600,
        );
        let (token_url, token_server) =
            crate::agent_service::tests::stub_token_endpoint(vec![issued.clone()]);
        // SAFETY: a `#[serial]` test, and the provider is read once per
        // process — nothing else in this binary asks for it. The run count is
        // set too, to show the CI path does not send it (cloud#1363).
        unsafe {
            std::env::set_var("ACTIONS_ID_TOKEN_REQUEST_URL", &token_url);
            std::env::set_var("ACTIONS_ID_TOKEN_REQUEST_TOKEN", "runner-secret");
            std::env::set_var(RUN_REPO_COUNT_ENV, "3");
        }

        let (base, server) = crate::agent_service::tests::stub_server(vec![check_ok()]);
        let storage = AwsStorage::for_test(
            &format!("{base}/types/check-or-upload"),
            CloudAuth::Oidc,
            false,
        );
        storage.health_check().await.unwrap();
        unsafe { std::env::remove_var(RUN_REPO_COUNT_ENV) };

        let request = &server.join().unwrap()[0];
        token_server.join().unwrap();
        assert!(has_header(request, "x-carrick-oidc", &issued), "{request}");
        assert_eq!(header_of(request, RUN_REPO_COUNT_HEADER), None, "{request}");
        assert_eq!(
            header_of(request, RUN_ID_HEADER).as_deref(),
            Some(crate::logging::run_id()),
            "{request}"
        );
        assert_eq!(
            header_of(request, SCANNER_VERSION_HEADER).as_deref(),
            Some(env!("CARGO_PKG_VERSION")),
            "{request}"
        );
    }

    /// One header value off a raw request, as the prompt-lambda tests read
    /// theirs.
    fn header_of(request: &str, name: &str) -> Option<String> {
        request.lines().find_map(|line| {
            let (key, value) = line.split_once(':')?;
            key.eq_ignore_ascii_case(name)
                .then(|| value.trim().to_string())
        })
    }

    /// The fail marker's wire shape (carrick#1063): the check-or-upload
    /// envelope with `scan-failed`, the slot, the stage and the reason, under
    /// the laptop credential.
    #[tokio::test]
    async fn a_dead_laptop_scan_marks_its_slot_with_the_stage_it_died_in() {
        let (storage, server) = bearer_storage_in_scan(
            vec![(200, serde_json::json!({ "ok": true }).to_string())],
            "scan_01J",
        );

        storage
            .report_scan_failed("file_analysis", "the sidecar stopped answering")
            .await;

        let requests = server.join().unwrap();
        assert_eq!(requests.len(), 1);
        let body = body_of(&requests[0]);
        assert_eq!(body["action"], "scan-failed");
        assert_eq!(body["scan_id"], "scan_01J");
        assert_eq!(body["stage"], "file_analysis");
        assert_eq!(body["reason"], "the sidecar stopped answering");
        assert!(
            has_header(&requests[0], "authorization", "Bearer carrick_sk_live_test"),
            "{}",
            requests[0]
        );
    }

    /// A repo that dies inside a counted run reports its death with the count
    /// too (cloud#1363): the fail marker is one of the finishes the run's one
    /// email waits for, and it goes out through its own request builder.
    #[tokio::test]
    #[serial_test::serial]
    async fn a_fail_marker_in_a_counted_run_carries_the_count() {
        // SAFETY: a `#[serial]` test; the variable is read per request.
        unsafe { std::env::set_var(RUN_REPO_COUNT_ENV, "2") };
        let (storage, server) = bearer_storage_in_scan(
            vec![(200, serde_json::json!({ "ok": true }).to_string())],
            "scan_01J",
        );
        storage
            .report_scan_failed("upload", "connection reset")
            .await;
        unsafe { std::env::remove_var(RUN_REPO_COUNT_ENV) };

        let requests = server.join().unwrap();
        assert_eq!(body_of(&requests[0])["action"], "scan-failed");
        assert_eq!(
            header_of(&requests[0], RUN_REPO_COUNT_HEADER).as_deref(),
            Some("2"),
            "{}",
            requests[0]
        );
    }

    /// The interrupt path's marker (carrick#1126): `main` posts it through a
    /// fresh storage that never opened the scan, naming the id the process
    /// kept. Same envelope, the id it was given, the laptop credential; and a
    /// CI storage sends nothing, since no slot was ever claimed.
    #[tokio::test]
    async fn an_interrupted_scan_is_marked_by_the_id_it_was_handed() {
        let (storage, server) =
            bearer_storage(vec![(200, serde_json::json!({ "ok": true }).to_string())]);

        storage
            .report_scan_failed_for("scan_kept", "definitions", "interrupted")
            .await;

        let requests = server.join().unwrap();
        assert_eq!(requests.len(), 1);
        let body = body_of(&requests[0]);
        assert_eq!(body["action"], "scan-failed");
        assert_eq!(body["scan_id"], "scan_kept");
        assert_eq!(body["stage"], "definitions");
        assert_eq!(body["reason"], "interrupted");
        assert!(
            has_header(&requests[0], "authorization", "Bearer carrick_sk_live_test"),
            "{}",
            requests[0]
        );

        let ci = AwsStorage::for_test("http://127.0.0.1:1", CloudAuth::Oidc, false);
        ci.report_scan_failed_for("scan_kept", "definitions", "interrupted")
            .await;
    }

    /// A cloud deployed before `scan-failed` existed answers 4xx, and the run
    /// carries on: the marker is bookkeeping about a failure, never a second
    /// failure of its own. One attempt, so the refusal is not retried either.
    #[tokio::test]
    async fn a_refused_fail_marker_is_swallowed_and_never_retried() {
        let (storage, server) = bearer_storage_in_scan(
            vec![(404, r#"{"message":"Not Found"}"#.to_string())],
            "scan_01J",
        );

        storage.report_scan_failed("upload", "nothing landed").await;

        assert_eq!(server.join().unwrap().len(), 1, "the marker was retried");
    }

    /// The CI path opens no scan, so there is no slot to mark and nothing to
    /// name it with. Asserted as silence on the wire, because a request with
    /// no `scan_id` is one the cloud would have to reject.
    #[tokio::test]
    async fn a_ci_run_sends_no_fail_marker() {
        let ci = AwsStorage::for_test("http://127.0.0.1:1", CloudAuth::Oidc, false);
        // Nothing is listening on that port: reaching the network at all would
        // hang or error, and this returns instead.
        ci.report_scan_failed("upload", "whatever").await;

        // The same for a laptop credential that never opened a scan — the
        // failure came before `start-scan` answered.
        let unopened =
            AwsStorage::for_test("http://127.0.0.1:1", CloudAuth::Bearer("t".into()), false);
        unopened.report_scan_failed("discovery", "no remote").await;
    }

    /// The close marker's wire shape (carrick#1262): the check-or-upload
    /// envelope with `close-scan`, the slot and the reason — no stage, since
    /// this is a run that ended rather than one that died — under the laptop
    /// credential and the run headers.
    #[tokio::test]
    async fn a_run_that_replaced_no_index_closes_its_own_scan() {
        let (storage, server) = bearer_storage_in_scan(
            vec![(200, serde_json::json!({ "ok": true }).to_string())],
            "scan_01J",
        );

        storage.report_scan_closed("superseded").await;

        let requests = server.join().unwrap();
        assert_eq!(requests.len(), 1);
        let body = body_of(&requests[0]);
        assert_eq!(body["action"], "close-scan");
        assert_eq!(body["scan_id"], "scan_01J");
        assert_eq!(body["reason"], "superseded");
        assert!(body.get("stage").is_none(), "{body}");
        assert!(
            has_header(&requests[0], "authorization", "Bearer carrick_sk_live_test"),
            "{}",
            requests[0]
        );
    }

    /// The cloud deployed today has no `close-scan` and answers 403 from its
    /// action gate. That is a decision rather than a cloud that did not hear,
    /// so it is stated once and never sent again, with no error of its own,
    /// and the scan the cloud is still holding falls to its TTL as it does now.
    #[tokio::test]
    async fn a_refused_close_marker_is_swallowed_and_never_retried() {
        let (storage, server) = bearer_storage_in_scan(
            vec![(
                403,
                serde_json::json!({ "error": "wrong key kind", "code": "wrong_key_kind" })
                    .to_string(),
            )],
            "scan_01J",
        );

        storage.report_scan_closed("superseded").await;

        assert_eq!(server.join().unwrap().len(), 1, "the marker was retried");
    }

    /// Nothing to close: a CI run opens no scan, and neither does a laptop run
    /// whose `start-scan` never answered. Asserted as silence on the wire,
    /// because a `close-scan` with no `scan_id` is one the cloud answers 404.
    #[tokio::test]
    async fn a_run_with_no_scan_sends_no_close_marker() {
        // Nothing is listening on that port: reaching the network at all would
        // hang or error, and both of these return instead.
        let ci = AwsStorage::for_test("http://127.0.0.1:1", CloudAuth::Oidc, false);
        ci.report_scan_closed("superseded").await;

        let unopened =
            AwsStorage::for_test("http://127.0.0.1:1", CloudAuth::Bearer("t".into()), false);
        unopened.report_scan_closed("superseded").await;
    }

    /// The pre-scan failure event's wire shape (carrick#1096): the
    /// check-or-upload envelope with `preflight-failed`, this run's id, the
    /// repo as `null` when the origin named none, the stage, the reason and
    /// the scanner version, under the laptop credential and the run headers.
    #[tokio::test]
    async fn a_laptop_run_that_never_opened_a_scan_reports_its_failure_once() {
        let (storage, server) = bearer_storage(vec![(202, r#"{"ok":true}"#.to_string())]);

        storage
            .report_preflight_failed(
                None,
                "preflight",
                "Deno is required to scan ~/api/deno.json.",
            )
            .await;

        let requests = server.join().unwrap();
        assert_eq!(requests.len(), 1);
        let body = body_of(&requests[0]);
        assert_eq!(body["action"], "preflight-failed");
        assert_eq!(body["run_id"], crate::logging::run_id());
        assert!(body["repo"].is_null(), "{body}");
        assert!(body.as_object().unwrap().contains_key("repo"), "{body}");
        assert_eq!(body["stage"], "preflight");
        assert_eq!(body["reason"], "Deno is required to scan ~/api/deno.json.");
        assert_eq!(body["scanner_version"], env!("CARGO_PKG_VERSION"));
        assert!(body.get("scan_id").is_none(), "{body}");
        assert!(
            has_header(&requests[0], "authorization", "Bearer carrick_sk_live_test"),
            "{}",
            requests[0]
        );
        assert_eq!(
            header_of(&requests[0], RUN_ID_HEADER).as_deref(),
            Some(crate::logging::run_id())
        );
        assert_eq!(
            header_of(&requests[0], SCANNER_VERSION_HEADER).as_deref(),
            Some(env!("CARGO_PKG_VERSION"))
        );
    }

    /// A cloud without the action answers 404 and another refusal answers
    /// 403: each is a decision, made once and swallowed. The call returns
    /// `()`, so there is no path by which it could change the run's exit code;
    /// what this pins is that a decision is never asked for twice
    /// (carrick#1472).
    #[tokio::test]
    async fn a_refused_pre_scan_report_is_swallowed_and_never_retried() {
        for status in [404u16, 403] {
            let (storage, server) =
                bearer_storage(vec![(status, r#"{"message":"no"}"#.to_string())]);
            storage
                .report_preflight_failed(Some("example/api"), "preflight", "no runtime")
                .await;
            let requests = server.join().unwrap();
            assert_eq!(requests.len(), 1, "{status} was retried");
            assert_eq!(body_of(&requests[0])["repo"], "example/api");
        }
    }

    /// The marker is the scanner's one chance to say it died, so a cloud that
    /// did not hear is asked a second time and the second attempt lands
    /// (carrick#1472).
    ///
    /// The stub holds one answer past the two the marker needs, and the test
    /// claims it with a request of its own. Without that, a retry that had
    /// been deleted would leave the server waiting on a connection that never
    /// comes and the case would hang instead of failing; with it, the second
    /// recorded request is the probe and the assertion names it.
    #[tokio::test]
    async fn a_marker_the_cloud_did_not_hear_is_sent_again() {
        let (base, server) = crate::agent_service::tests::stub_server(vec![
            (500, r#"{"message":"no"}"#.to_string()),
            (200, serde_json::json!({ "ok": true }).to_string()),
            (200, String::new()),
        ]);
        let storage = AwsStorage::for_test(
            &format!("{base}/types/check-or-upload"),
            CloudAuth::Bearer("carrick_sk_live_test".to_string()),
            false,
        );
        storage.scan_id.set("scan_01J".to_string()).unwrap();

        storage.report_scan_failed("upload", "interrupted").await;

        // Whatever the marker left, this claims, so the stub's thread ends and
        // this case fails on an assertion rather than on a join that waits for
        // a connection nobody is going to make.
        let client = http_client_builder().no_proxy().build().unwrap();
        let deadline = std::time::Instant::now() + Duration::from_secs(10);
        while !server.is_finished() && std::time::Instant::now() < deadline {
            let _ = client
                .get(format!("{base}/probe"))
                .timeout(Duration::from_secs(1))
                .send()
                .await;
        }
        let requests = server.join().unwrap();
        assert_eq!(requests.len(), 3, "{requests:?}");
        for sent in &requests[..2] {
            assert!(
                !sent.starts_with("GET /probe"),
                "the marker was sent once and a probe took the answer the retry should have: \
                 {requests:?}"
            );
            let body = body_of(sent);
            assert_eq!(body["action"], "scan-failed");
            assert_eq!(body["scan_id"], "scan_01J");
            assert_eq!(body["reason"], "interrupted");
        }
    }

    /// One attempt never outlives what an interrupted run has for its whole
    /// report (carrick#1235): the budget is applied from outside, so an
    /// attempt longer than it could only ever be abandoned mid-request, and
    /// the retry behind it would never be reached on that path at all.
    #[test]
    fn one_marker_attempt_fits_the_interruption_budget() {
        assert!(
            MARKER_ATTEMPT_TIMEOUT <= crate::shutdown::INTERRUPTION_REPORT_BUDGET,
            "an attempt of {MARKER_ATTEMPT_TIMEOUT:?} outlives the {:?} a report gets",
            crate::shutdown::INTERRUPTION_REPORT_BUDGET
        );
    }

    /// Never from CI, and never from a storage that opened a scan: that run
    /// says `scan-failed`, and a second event for one death would alert twice.
    /// Asserted as silence on a listening server: after both calls the test
    /// sends one request of its own, and that probe must be the only request
    /// the server saw.
    #[tokio::test]
    async fn a_ci_run_or_an_opened_scan_sends_no_pre_scan_report() {
        let (base, server) = crate::agent_service::tests::stub_server(vec![(200, String::new())]);
        let url = format!("{base}/types/check-or-upload");

        let ci = AwsStorage::for_test(&url, CloudAuth::Oidc, false);
        ci.report_preflight_failed(Some("example/api"), "preflight", "whatever")
            .await;

        let opened = AwsStorage::for_test(&url, CloudAuth::Bearer("t".into()), false);
        opened.scan_id.set("scan_01J".to_string()).unwrap();
        opened
            .report_preflight_failed(Some("example/api"), "upload", "whatever")
            .await;

        http_client_builder()
            .no_proxy()
            .build()
            .unwrap()
            .get(format!("{base}/probe"))
            .send()
            .await
            .unwrap();
        let requests = server.join().unwrap();
        assert_eq!(requests.len(), 1, "{requests:?}");
        assert!(requests[0].starts_with("GET /probe"), "{}", requests[0]);
    }

    /// A laptop run's log now ships, and it carries the scan it belongs to —
    /// without which a machine that scans the same repo six times a day
    /// produces six logs nothing can tell apart (carrick#1063).
    #[tokio::test]
    async fn a_laptop_log_upload_names_its_scan() {
        // The S3 stand-in first, so the action's response can name it: the
        // PUT that follows must land somewhere that answers, or the upload
        // spends its whole backoff ladder inside this test.
        let (s3_base, s3) = crate::agent_service::tests::stub_server(vec![(200, String::new())]);
        let (storage, server) = bearer_storage_in_scan(
            vec![(
                200,
                serde_json::json!({ "uploadUrl": format!("{s3_base}/logs/k"), "s3Key": "k" })
                    .to_string(),
            )],
            "scan_01J",
        );
        assert!(storage.uploads_run_logs());

        storage.upload_logs("api", "a line").await.unwrap();

        let requests = server.join().unwrap();
        let put = &s3.join().unwrap()[0];
        assert!(put.starts_with("PUT /logs/k"), "{put}");
        let body = body_of(&requests[0]);
        assert_eq!(body["action"], "upload-logs");
        assert_eq!(body["repo"], "api");
        assert_eq!(body["scan_id"], "scan_01J");
        assert!(body.get("timestamp").is_some(), "{body}");
    }

    /// `unanalysed_files` is a laptop field. CI's own gate already aborts the
    /// run before the upload, so sending the list there would offer the cloud
    /// a decision it must not be asked to make — and would answer a CI caller
    /// that set `CARRICK_ALLOW_PARTIAL_ANALYSIS` with `409 partial_refused`.
    #[test]
    fn the_unanalysed_list_is_never_sent_on_the_ci_path() {
        let ci = AwsStorage::for_test("http://127.0.0.1:1", CloudAuth::Oidc, false);
        assert_eq!(ci.unanalysed_files(&blob()), LostFilesSent::default());
        assert_eq!(ci.final_losses(&blob()), LostFilesSent::default());
        assert!(ci.scan_id().is_none());
        assert!(ci.uploads_run_logs());
    }

    /// The one example of a final loss both repos read (carrick#2488). The
    /// cloud pins the same bytes by the same hash in
    /// `lambdas/check-or-upload/final_losses_contract.fixture.json`, so a
    /// change of spelling on either side fails a test on that side.
    const FINAL_LOSS_CONTRACT: &str =
        include_str!("../../tests/fixtures/final-losses/contract.json");
    const FINAL_LOSS_CONTRACT_SHA256: &str =
        "9b72a0481077aec2fc53b474837f75f83b7631c45bd12749489c5ad83f427c72";

    /// The one example of the unfollowed member calls both repos read
    /// (carrick#813). The cloud pins the same bytes by the same hash in
    /// `lambdas/mcp-server/src/tools/unfollowed_calls_contract.fixture.json`.
    const UNFOLLOWED_CONTRACT: &str =
        include_str!("../../tests/fixtures/unfollowed-calls/contract.json");
    const UNFOLLOWED_CONTRACT_SHA256: &str =
        "667563e31bb5cb8135a206a5bbd4f397a23c01dfe40a06840a1bccfb3d4b0af8";

    #[test]
    fn the_unfollowed_calls_contract_is_the_one_the_cloud_pins() {
        use sha2::{Digest, Sha256};
        assert_eq!(
            format!("{:x}", Sha256::digest(UNFOLLOWED_CONTRACT.as_bytes())),
            UNFOLLOWED_CONTRACT_SHA256
        );
    }

    /// The blob writes the contract's spelling: the contract's service reads
    /// into the blob's own types and writes back as the same keys, and a blob
    /// without the fields reads (an older scan) and writes neither.
    #[test]
    fn the_blob_spells_unfollowed_calls_as_the_contract_does() {
        let contract: serde_json::Value = serde_json::from_str(UNFOLLOWED_CONTRACT).unwrap();
        let service = &contract["service"];
        let mut data = blob();
        let bare = serde_json::to_value(&data).unwrap();
        assert!(bare.get("unfollowed_member_calls").is_none());
        assert!(bare.get("unfollowed_member_calls_total").is_none());
        let older: CloudRepoData = serde_json::from_value(bare).unwrap();
        assert!(older.unfollowed_member_calls.is_empty());
        assert_eq!(older.unfollowed_member_calls_total, 0);

        data.unfollowed_member_calls =
            serde_json::from_value(service["unfollowed_member_calls"].clone()).unwrap();
        data.unfollowed_member_calls_total =
            service["unfollowed_member_calls_total"].as_u64().unwrap() as u32;
        let written = serde_json::to_value(&data).unwrap();
        assert_eq!(
            written["unfollowed_member_calls"],
            service["unfollowed_member_calls"]
        );
        assert_eq!(
            written["unfollowed_member_calls_total"],
            service["unfollowed_member_calls_total"]
        );
        let back: CloudRepoData = serde_json::from_value(written).unwrap();
        assert_eq!(back.unfollowed_member_calls, data.unfollowed_member_calls);
        assert_eq!(
            back.unfollowed_member_calls[0].reason,
            crate::request_summary::Stop::InterfaceMember
        );
        assert_eq!(
            back.unfollowed_member_calls[0].declared_at.as_deref(),
            Some("src/store.ts:2")
        );
        assert_eq!(back.unfollowed_member_calls[1].declared_at, None);
    }

    #[test]
    fn the_final_loss_contract_is_the_one_the_cloud_pins() {
        use sha2::{Digest, Sha256};
        assert_eq!(
            format!("{:x}", Sha256::digest(FINAL_LOSS_CONTRACT.as_bytes())),
            FINAL_LOSS_CONTRACT_SHA256
        );
        let contract: serde_json::Value = serde_json::from_str(FINAL_LOSS_CONTRACT).unwrap();
        assert_eq!(
            contract["write"]["final_losses"][0]["reason"],
            crate::agents::file_orchestrator::FILE_TOO_LARGE_CODE,
            "the contract's loss is the scanner's own code for a file too large to analyse"
        );
    }

    /// carrick#2488: a service whose only loss is final names no owed file on
    /// its write, so the cloud's first-scan partial rule has nothing to refuse
    /// when the service already has an index. The loss goes as
    /// `final_losses`, spelled as the shared contract spells it.
    #[tokio::test]
    async fn a_final_loss_is_named_apart_and_owes_the_cloud_nothing() {
        const SERVICE: &str = "final-loss-wire";
        let contract: serde_json::Value = serde_json::from_str(FINAL_LOSS_CONTRACT).unwrap();
        let path = contract["write"]["final_losses"][0]["path"]
            .as_str()
            .unwrap()
            .to_string();
        crate::scan_health::forget_service_losses(Some(SERVICE));
        crate::current_service::sync_scope(Some(SERVICE.to_string()), || {
            crate::scan_health::record_unanalysed_file(
                &path,
                &crate::scan_health::LossReason {
                    code: crate::agents::file_orchestrator::FILE_TOO_LARGE_CODE.to_string(),
                    is_final: true,
                },
            )
        });
        let (storage, server) = bearer_storage_in_scan(
            vec![
                check_ok(),
                (200, serde_json::json!({ "success": true }).to_string()),
            ],
            "scan_01J",
        );
        let data = CloudRepoData {
            service_name: Some(SERVICE.to_string()),
            ..blob()
        };
        let uploaded = storage.upload_repo_data(&data, true).await;
        crate::scan_health::forget_service_losses(Some(SERVICE));
        uploaded.expect("the write lands");

        let requests = server.join().unwrap();
        assert_eq!(requests.len(), 2, "the existence check and one write");
        let write = body_of(&requests[1]);
        assert_eq!(
            the_clouds_rule_for_unanalysed_files(&write),
            Ok(0),
            "the cloud counts no owed file, so a hosted index is replaced: {write}"
        );
        assert!(write.get("unanalysed_total").is_none(), "{write}");
        assert_eq!(
            write["final_losses"], contract["write"]["final_losses"],
            "{write}"
        );
        assert!(write.get("final_losses_total").is_none(), "{write}");
    }

    /// One final loss beside one owed file: the owed one is named as before,
    /// so the cloud's partial rule decides on it exactly as it did, and the
    /// final one is named apart (carrick#2488).
    #[tokio::test]
    async fn an_owed_file_beside_a_final_loss_is_still_owed() {
        const SERVICE: &str = "final-loss-beside-owed";
        crate::scan_health::forget_service_losses(Some(SERVICE));
        crate::current_service::sync_scope(Some(SERVICE.to_string()), || {
            crate::scan_health::record_unanalysed_file(
                "src/huge.ts",
                &crate::scan_health::LossReason {
                    code: crate::agents::file_orchestrator::FILE_TOO_LARGE_CODE.to_string(),
                    is_final: true,
                },
            );
            crate::scan_health::record_unanalysed_file(
                "src/orders.ts",
                &crate::scan_health::LossReason::owed("gateway_error"),
            );
        });
        let (storage, server) = bearer_storage_in_scan(
            vec![
                check_ok(),
                (200, serde_json::json!({ "success": true }).to_string()),
            ],
            "scan_01J",
        );
        let data = CloudRepoData {
            service_name: Some(SERVICE.to_string()),
            ..blob()
        };
        let uploaded = storage.upload_repo_data(&data, true).await;
        crate::scan_health::forget_service_losses(Some(SERVICE));
        uploaded.expect("the write lands");

        let write = body_of(&server.join().unwrap()[1]);
        assert_eq!(the_clouds_rule_for_unanalysed_files(&write), Ok(1));
        assert_eq!(
            write["unanalysed_files"],
            serde_json::json!([{ "path": "src/orders.ts", "reason": "gateway_error" }])
        );
        assert_eq!(
            write["final_losses"],
            serde_json::json!([{ "path": "src/huge.ts", "reason": "file_too_large" }])
        );
    }

    /// carrick#1897: a partial index that landed is followed by advice to run
    /// again only for the files another ask may answer. A file whose answer
    /// the cloud called final gets the sentence that says a re-run changes
    /// nothing, and when every missing file is one, no advice to run again.
    #[test]
    fn a_partial_index_advises_a_rerun_only_for_files_another_ask_may_answer() {
        let losses = |files, final_files| crate::scan_health::ServiceLosses {
            files,
            final_files,
            ..Default::default()
        };
        assert_eq!(
            partial_acceptance_advice(losses(2, 0)),
            "Run the scan again to fill them in."
        );
        assert_eq!(
            partial_acceptance_advice(losses(3, 1)),
            "Run the scan again to fill in the rest. The answer for 1 file(s) is final: \
             a re-run gives the same result until the file changes or Carrick is updated."
        );
        assert_eq!(
            partial_acceptance_advice(losses(2, 2)),
            "The answer for 2 file(s) is final: a re-run gives the same result until the file \
             changes or Carrick is updated."
        );
    }

    /// Both credentials ship their run log now (carrick#1063). The laptop's
    /// is the one that was missing, and it is the one anyone needed.
    ///
    /// With one thing it needs: the scan it is stored against. A laptop run
    /// refused at `start-scan` has no id to name, and the log it would send
    /// can only be answered `404 scan_not_started` (carrick#1370). The CI path
    /// opens no scan and never named one.
    #[test]
    fn every_run_ships_its_debug_log_to_the_scan_it_opened() {
        let refused =
            AwsStorage::for_test("http://127.0.0.1:1", CloudAuth::Bearer("t".into()), false);
        assert!(!refused.uploads_run_logs());

        let laptop =
            AwsStorage::for_test("http://127.0.0.1:1", CloudAuth::Bearer("t".into()), false);
        laptop.scan_id.set("scan_01J".to_string()).unwrap();
        assert!(laptop.uploads_run_logs());

        let ci = AwsStorage::for_test("http://127.0.0.1:1", CloudAuth::Oidc, false);
        assert!(ci.uploads_run_logs());
    }

    /// The storage an interrupted run reports with opened no scan of its own,
    /// and without the slot it would mark nothing and ship nothing
    /// (carrick#1473).
    #[test]
    fn a_storage_that_adopted_this_run_s_slot_reports_for_it() {
        let fresh =
            AwsStorage::for_test("http://127.0.0.1:1", CloudAuth::Bearer("t".into()), false);
        assert!(fresh.scan_id().is_none());
        assert!(!fresh.uploads_run_logs());

        fresh.adopt_scan_id("scan_01J");
        assert_eq!(fresh.scan_id().as_deref(), Some("scan_01J"));
        assert!(fresh.uploads_run_logs());

        // One process is one scan: the first slot written is the one it keeps.
        fresh.adopt_scan_id("scan_02K");
        assert_eq!(fresh.scan_id().as_deref(), Some("scan_01J"));
    }

    /// `start-scan` keys on the full `owner/repo`, and a clone with no GitHub
    /// remote cannot supply one. Saying that beats sending a name the cloud
    /// would resolve to the wrong repository.
    #[tokio::test]
    async fn a_clone_with_no_github_remote_is_told_why_it_cannot_scan() {
        let storage =
            AwsStorage::for_test("http://127.0.0.1:1", CloudAuth::Bearer("t".into()), false);
        let message = storage
            .begin_run(&RunContext {
                repo_full_name: None,
                commit: "abc".to_string(),
                dirty: false,
            })
            .await
            .unwrap_err()
            .to_string();
        assert!(message.contains("origin remote"), "{message}");
    }

    /// A storage holding a scan slot, as `start-scan` would have left it.
    /// Set here rather than through the process-global, so two of these
    /// running at once cannot see each other's slot.
    fn bearer_storage_in_scan(
        responses: Vec<(u16, String)>,
        scan_id: &str,
    ) -> (AwsStorage, std::thread::JoinHandle<Vec<String>>) {
        let (storage, server) = bearer_storage(responses);
        storage.scan_id.set(scan_id.to_string()).unwrap();
        (storage, server)
    }

    fn blob() -> CloudRepoData {
        serde_json::from_value(serde_json::json!({
            "repo_name": "api",
            "endpoints": [], "calls": [], "mounts": [], "apps": {},
            "imported_handlers": [], "function_definitions": {},
            "last_updated": "2026-09-11T00:00:00Z",
            "commit_hash": "4f2a1c9"
        }))
        .unwrap()
    }

    fn check_ok() -> (u16, String) {
        (
            200,
            serde_json::json!({
                "exists": true, "s3Url": "s3://bucket/api.json",
                "uploadUrl": null, "hash": "4f2a1c9", "multiService": true
            })
            .to_string(),
        )
    }

    /// The run-scoped fields on a real write action, not just on a struct:
    /// the slot ties the write to the meters, and `scan_final` on the last one
    /// is what releases the cloud's in-flight slot. The existence check
    /// carries the slot too but never `scan_final` — it indexes nothing
    /// (§2.2).
    #[tokio::test]
    async fn the_last_write_action_of_a_run_carries_the_slot_and_releases_it() {
        let (storage, server) = bearer_storage_in_scan(
            vec![
                check_ok(),
                (200, serde_json::json!({ "success": true }).to_string()),
            ],
            "scan_01J",
        );

        storage.upload_repo_data(&blob(), true).await.unwrap();

        let requests = server.join().unwrap();
        assert_eq!(requests.len(), 2);

        let check = body_of(&requests[0]);
        assert_eq!(check["action"], "check-or-upload");
        assert_eq!(check["scan_id"], "scan_01J");
        assert!(
            check.get("scan_final").is_none(),
            "the existence check indexes nothing, so it releases nothing: {check}"
        );

        let write = body_of(&requests[1]);
        assert_eq!(write["action"], "store-metadata");
        assert_eq!(write["scan_id"], "scan_01J");
        assert_eq!(write["scan_final"], true);
    }

    /// Which `cli` credential [`cli_cloud`] authorises a run under.
    #[derive(Clone, Copy, Debug)]
    enum CliHolder {
        /// The key `carrick login` writes: workspace-scoped, so it carries no
        /// project of its own.
        Laptop,
        /// A cloud runner's scan-bound key (carrick-cloud#1957): it carries
        /// its scan's project and may read no other.
        Runner,
    }

    /// The scan `cli_cloud`'s `start-scan` opens, and the project it opens it
    /// in, which is the only project the workspace holds.
    const CLI_CLOUD_SCAN: &str = "scan_01J";
    const CLI_CLOUD_PROJECT: &str = "proj_1";

    /// A cloud that answers each action of a `cli` scan by the rule the
    /// deployed `check-or-upload` lambda applies, so a request that leaves out
    /// what the cloud reads is refused here as it is there (carrick#2279).
    /// From carrick-cloud `lambdas/check-or-upload/`:
    ///
    /// - `get-cross-repo-data` (`effective_project.ts`): a named project must
    ///   be the workspace's, and a bound credential's own. Naming none is
    ///   `400 project_required` unless the credential carries a project,
    ///   which only the runner's does.
    /// - the write actions (`resolveWriteContext`): this run's `scan_id`, or
    ///   `403 scan_not_started`.
    /// - the run reports (`resolveScanForCli`): this run's `scan_id`, or 404.
    /// - `resolve-repos`: a workspace read, which names no project.
    ///
    /// A PUT is the presigned object a run log goes to. Serves until it is
    /// sent `GET /done`, and returns each action with the status it answered.
    fn cli_cloud(holder: CliHolder) -> (String, std::thread::JoinHandle<Vec<(String, u16)>>) {
        use crate::agent_service::tests::{read_stub_request, write_stub_response};

        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let log_url = format!("{base}/log-object");
        let handle = std::thread::spawn(move || {
            let mut answered = Vec::new();
            loop {
                let (mut stream, _) = listener.accept().unwrap();
                let request = read_stub_request(&mut stream);
                let line = request.lines().next().unwrap_or_default().to_string();
                if line.starts_with("GET /done") {
                    write_stub_response(&mut stream, 200, "{}", &[]);
                    return answered;
                }
                let (label, status, body) = if line.starts_with("PUT ") {
                    ("log-object PUT".to_string(), 200, serde_json::json!({}))
                } else {
                    cli_cloud_answer(holder, &request, &log_url)
                };
                write_stub_response(&mut stream, status, &body.to_string(), &[]);
                answered.push((label, status));
            }
        });
        (base, handle)
    }

    fn cli_cloud_answer(
        holder: CliHolder,
        request: &str,
        log_url: &str,
    ) -> (String, u16, serde_json::Value) {
        let refuse =
            |status: u16, code: &str| (status, serde_json::json!({ "error": code, "code": code }));
        if !has_header(request, "authorization", "Bearer ") {
            return ("no credential".to_string(), 401, serde_json::json!({}));
        }
        let body = body_of(request);
        let action = body["action"].as_str().unwrap_or_default().to_string();
        let this_scan = body["scan_id"] == CLI_CLOUD_SCAN;
        let (status, answer) = match action.as_str() {
            "start-scan" => (
                200,
                serde_json::json!({
                    "schema": "carrick.start-scan/0",
                    "scan_id": CLI_CLOUD_SCAN,
                    "project_id": CLI_CLOUD_PROJECT,
                    "project_slug": "payments",
                    "indexed_services": ["api"],
                    "multi_service": true
                }),
            ),
            "get-cross-repo-data" => match (holder, body["project_id"].as_str()) {
                (_, Some(CLI_CLOUD_PROJECT)) | (CliHolder::Runner, None) => {
                    (200, serde_json::json!({ "repos": [] }))
                }
                (_, Some(_)) => refuse(403, "project_not_found"),
                (CliHolder::Laptop, None) => refuse(400, "project_required"),
            },
            "check-or-upload" | "store-metadata" | "complete-upload" if !this_scan => {
                refuse(403, "scan_not_started")
            }
            "check-or-upload" => {
                let (status, body) = check_ok();
                (status, serde_json::from_str(&body).unwrap())
            }
            "store-metadata" | "complete-upload" => (200, serde_json::json!({ "success": true })),
            "resolve-repos" => (
                200,
                serde_json::json!({
                    "schema": "carrick.resolve-repos/0",
                    "repos": [{
                        "full_name": "example/api",
                        "services": [{ "service": "api", "hash": "4f2a1c9" }]
                    }]
                }),
            ),
            "upload-logs" | "close-scan" | "scan-failed" if !this_scan => {
                refuse(404, "scan_not_found")
            }
            "upload-logs" => (200, serde_json::json!({ "uploadUrl": log_url })),
            "close-scan" | "scan-failed" => (200, serde_json::json!({ "success": true })),
            _ => refuse(404, "unknown_action"),
        };
        (action, status, answer)
    }

    /// carrick#2279: every action a Bearer scan sends after `start-scan` is
    /// one the cloud answers, under both `cli` credentials.
    ///
    /// A laptop key is workspace-scoped, so the cloud reads the project of a
    /// read action off the request. The run used to drop the project
    /// `start-scan` resolved and ask `get-cross-repo-data` for nothing, and
    /// the cloud refused it `400 project_required` before a file was read.
    /// The runner's key carries its scan's project and is refused any other,
    /// so naming the one `start-scan` answered is safe for it too. The order
    /// is the engine's: open, read the siblings, write the index, check it
    /// landed, ship the log, close.
    #[tokio::test]
    async fn every_action_of_a_cli_scan_after_start_scan_is_answered() {
        for holder in [CliHolder::Laptop, CliHolder::Runner] {
            let (base, server) = cli_cloud(holder);
            let storage = AwsStorage::for_test(
                &format!("{base}/types/check-or-upload"),
                CloudAuth::Bearer("carrick_sk_live_test".to_string()),
                false,
            );

            storage.begin_run(&run_context(false)).await.unwrap();
            let read = storage.download_all_repo_data().await;
            assert!(
                read.is_ok(),
                "{holder:?}: the cross-repo read was refused: {}",
                read.err().map(|e| e.to_string()).unwrap_or_default()
            );
            storage.upload_repo_data(&blob(), true).await.unwrap();
            storage
                .index_landed(&blob(), chrono::Utc::now())
                .await
                .unwrap();
            storage.upload_logs("api", "a run log").await.unwrap();
            storage.report_scan_failed("upload", "a test failure").await;
            storage.report_scan_closed("no_upload").await;

            http_client_builder()
                .no_proxy()
                .build()
                .unwrap()
                .get(format!("{base}/done"))
                .send()
                .await
                .unwrap();
            let answered = server.join().unwrap();

            let actions: Vec<&str> = answered.iter().map(|(a, _)| a.as_str()).collect();
            assert_eq!(
                actions,
                [
                    "start-scan",
                    "get-cross-repo-data",
                    "check-or-upload",
                    "store-metadata",
                    "resolve-repos",
                    "upload-logs",
                    "log-object PUT",
                    "scan-failed",
                    "close-scan",
                ],
                "{holder:?}"
            );
            let refused: Vec<_> = answered
                .iter()
                .filter(|(_, status)| !(200..300).contains(status))
                .collect();
            assert!(refused.is_empty(), "{holder:?}: refused {refused:?}");
        }
    }

    /// The project rides only on a run `start-scan` opened. A run that opened
    /// none — the CI path, whose OIDC identity names its project — sends the
    /// cross-repo read as it always has, with no `project_id` key at all.
    #[tokio::test]
    async fn a_run_that_opened_no_scan_names_no_project_on_the_cross_repo_read() {
        let (storage, server) =
            bearer_storage(vec![(200, serde_json::json!({ "repos": [] }).to_string())]);

        storage.download_all_repo_data().await.unwrap();

        let body = body_of(&server.join().unwrap()[0]);
        assert_eq!(body, serde_json::json!({ "action": "get-cross-repo-data" }));
    }

    /// carrick#1022: the name a laptop upload reports is the repository the
    /// scan was authorised for, never the folder the blob was built in.
    ///
    /// A laptop scan's blob is named after the checkout directory — the
    /// indexer strips `GITHUB_REPOSITORY` from the child scan, so
    /// `get_repository_name` falls back to it — and the cloud compares the
    /// reported name against the basename of the repo `start-scan` opened,
    /// refusing the write with `repo_not_authorized` when they differ. The
    /// refusal lands after the analysis has been paid for, so the scan is a
    /// total loss.
    #[tokio::test]
    async fn a_laptop_upload_reports_the_repo_it_was_authorised_for() {
        let (storage, server) = bearer_storage(vec![
            (
                200,
                serde_json::json!({
                    "schema": "carrick.start-scan/0",
                    "scan_id": "scan_01J",
                    "project_id": "proj_1",
                    "project_slug": "payments",
                    "indexed_services": [],
                    "multi_service": true
                })
                .to_string(),
            ),
            check_ok(),
            (200, serde_json::json!({ "success": true }).to_string()),
        ]);

        // `run_context` opens the scan for example/api; this clone sits in a
        // folder called `ws`.
        storage.begin_run(&run_context(false)).await.unwrap();
        let mut cloned_into_ws = blob();
        cloned_into_ws.repo_name = "ws".to_string();
        storage
            .upload_repo_data(&cloned_into_ws, true)
            .await
            .unwrap();

        let requests = server.join().unwrap();
        let check = body_of(&requests[1]);
        let write = body_of(&requests[2]);
        assert_eq!(check["repo"], "api", "{check}");
        assert_eq!(write["repo"], "api", "{write}");
        // And the blob as the cloud stores it, which is what every later read
        // of the index — the hosted replay included — matches by name.
        assert_eq!(write["cloudRepoData"]["repo_name"], "api", "{write}");
    }

    /// The other side of #1022: nothing renames a blob on a run that opened no
    /// scan. That is the CI path, where the repo identity comes from the signed
    /// OIDC claims and the request body is byte-for-byte what it always was.
    #[tokio::test]
    async fn an_upload_outside_a_laptop_scan_keeps_the_name_it_was_given() {
        let (storage, server) = bearer_storage(vec![
            check_ok(),
            (200, serde_json::json!({ "success": true }).to_string()),
        ]);

        let mut named = blob();
        named.repo_name = "ws".to_string();
        storage.upload_repo_data(&named, true).await.unwrap();

        let requests = server.join().unwrap();
        assert_eq!(body_of(&requests[0])["repo"], "ws");
        assert_eq!(body_of(&requests[1])["repo"], "ws");
    }

    /// C10's scanner half, on the wire. A dirty run's `hash` is HEAD's SHA
    /// even though the tree was not HEAD, so without `force_reindex` the
    /// cloud's freshness guard tells the next scan at the same commit that the
    /// index is current — and the dirty rows survive at a commit they never
    /// described. Both write actions carry it; the existence check does not,
    /// because it indexes nothing to supersede.
    #[tokio::test]
    async fn a_dirty_run_forces_the_reindex_on_its_write_action() {
        let (storage, server) = bearer_storage_in_scan(
            vec![
                check_ok(),
                (200, serde_json::json!({ "success": true }).to_string()),
            ],
            "scan_01J",
        );
        // What `start-scan` leaves behind on a dirty run.
        storage
            .dirty
            .store(true, std::sync::atomic::Ordering::Relaxed);

        storage.upload_repo_data(&blob(), true).await.unwrap();

        let requests = server.join().unwrap();
        assert!(
            body_of(&requests[0]).get("force_reindex").is_none(),
            "the existence check supersedes nothing: {}",
            body_of(&requests[0])
        );
        assert_eq!(body_of(&requests[1])["force_reindex"], true);
    }

    /// carrick#1306's scanner half, on the wire. A user told by the pre-flight
    /// to prepare the checkout does so, the generated output is gitignored, and
    /// the rescan runs at the same commit with a clean tree and no
    /// `--no-cache` — so nothing the cloud's freshness guard can see has moved
    /// and it keeps the stored generation. The run DID send files to the
    /// analyzer, which is the fact that says its answers are not the stored
    /// ones, and that is what rides here.
    #[tokio::test]
    async fn a_run_that_analyzed_files_forces_the_reindex_on_its_write_action() {
        let (storage, server) = bearer_storage_in_scan(
            vec![
                check_ok(),
                (200, serde_json::json!({ "success": true }).to_string()),
            ],
            "scan_01J",
        );
        // Neither of the two signals that used to be the only ones.
        assert!(!storage.force_reindex);
        assert!(!storage.dirty.load(std::sync::atomic::Ordering::Relaxed));
        storage.note_analyzed_files();

        storage.upload_repo_data(&blob(), true).await.unwrap();

        let requests = server.join().unwrap();
        assert!(
            body_of(&requests[0]).get("force_reindex").is_none(),
            "the existence check supersedes nothing: {}",
            body_of(&requests[0])
        );
        assert_eq!(body_of(&requests[1])["force_reindex"], true);
    }

    /// And a clean run does not: the field is omitted, so an ordinary upload's
    /// body is byte-for-byte what it was.
    #[tokio::test]
    async fn a_clean_run_omits_force_reindex() {
        let (storage, server) = bearer_storage_in_scan(
            vec![
                check_ok(),
                (200, serde_json::json!({ "success": true }).to_string()),
            ],
            "scan_01J",
        );

        storage.upload_repo_data(&blob(), true).await.unwrap();

        let write = body_of(&server.join().unwrap()[1]);
        assert!(write.get("force_reindex").is_none(), "{write}");
    }

    /// A service that is not the last one in the run must not release the
    /// slot: the rest of the run would then be unprotected, and a second
    /// laptop could start scanning the same repo halfway through this one.
    fn start_scan_ok(accepts_pending_services: Option<bool>) -> (u16, String) {
        let mut body = serde_json::json!({
            "schema": "carrick.start-scan/0",
            "scan_id": "scan_01J",
            "project_id": "proj_1",
            "project_slug": "payments",
            "indexed_services": [],
            "multi_service": true,
            "allowance_sentence": null
        });
        if let Some(flag) = accepts_pending_services {
            body["accepts_pending_services"] = serde_json::json!(flag);
        }
        (200, body.to_string())
    }

    /// carrick-cloud#892: a cloud that said at `start-scan` it reads the list
    /// gets the run's pending services on the final write, and only there.
    #[tokio::test]
    async fn a_cloud_that_reads_pending_services_gets_them_on_the_final_write_only() {
        let (storage, server) = bearer_storage(vec![
            start_scan_ok(Some(true)),
            check_ok(),
            (200, serde_json::json!({ "success": true }).to_string()),
            check_ok(),
            (200, serde_json::json!({ "success": true }).to_string()),
        ]);
        storage.begin_run(&run_context(false)).await.unwrap();
        assert!(storage.name_pending_on_final_write(&["billing".to_string()]));

        storage.upload_repo_data(&blob(), false).await.unwrap();
        storage.upload_repo_data(&blob(), true).await.unwrap();

        let requests = server.join().unwrap();
        assert_eq!(requests.len(), 5);
        let first = body_of(&requests[2]);
        assert!(
            first.get("pending_services").is_none(),
            "a write that does not close the run names nothing: {first}"
        );
        let last = body_of(&requests[4]);
        assert_eq!(last["scan_final"], true);
        assert_eq!(last["pending_services"], serde_json::json!(["billing"]));
    }

    /// The near miss that keeps a partial first index open on a cloud deployed
    /// before the flag: that cloud stamps the first index done on the final
    /// write whatever the write says, so the storage refuses to carry the list
    /// and the engine closes the run with `scan-failed` instead. An explicit
    /// `false` reads the same as absent.
    #[tokio::test]
    async fn a_cloud_that_does_not_answer_the_flag_is_never_sent_pending_services() {
        for flag in [None, Some(false)] {
            let (storage, server) = bearer_storage(vec![
                start_scan_ok(flag),
                check_ok(),
                (200, serde_json::json!({ "success": true }).to_string()),
            ]);
            storage.begin_run(&run_context(false)).await.unwrap();
            assert!(!storage.name_pending_on_final_write(&["billing".to_string()]));

            storage.upload_repo_data(&blob(), true).await.unwrap();

            let last = body_of(&server.join().unwrap()[2]);
            assert_eq!(last["scan_final"], true);
            assert!(last.get("pending_services").is_none(), "{flag:?}: {last}");
        }
    }

    /// carrick-cloud#909: a noted set rides whole on every write of the run,
    /// `null` for a service whose write sends no name, and on no write of a
    /// run that noted none.
    #[tokio::test]
    async fn the_declared_set_rides_every_write_whole() {
        let ok = || (200, serde_json::json!({ "success": true }).to_string());
        let (storage, server) = bearer_storage(vec![
            start_scan_ok(None),
            check_ok(),
            ok(),
            check_ok(),
            ok(),
        ]);
        storage.begin_run(&run_context(false)).await.unwrap();
        storage.note_declared_services(&[
            Some("api".to_string()),
            Some("worker".to_string()),
            None,
        ]);

        storage.upload_repo_data(&blob(), false).await.unwrap();
        storage.upload_repo_data(&blob(), true).await.unwrap();

        let requests = server.join().unwrap();
        let expected = serde_json::json!(["api", "worker", null]);
        assert_eq!(body_of(&requests[2])["declared_services"], expected);
        assert_eq!(body_of(&requests[4])["declared_services"], expected);
        assert!(
            body_of(&requests[1]).get("declared_services").is_none(),
            "the existence check indexes nothing: {}",
            requests[1]
        );
    }

    #[tokio::test]
    async fn a_run_that_noted_no_set_sends_none() {
        let (storage, server) = bearer_storage(vec![
            start_scan_ok(None),
            check_ok(),
            (200, serde_json::json!({ "success": true }).to_string()),
        ]);
        storage.begin_run(&run_context(false)).await.unwrap();
        storage.upload_repo_data(&blob(), true).await.unwrap();
        let write = body_of(&server.join().unwrap()[2]);
        assert!(write.get("declared_services").is_none(), "{write}");
    }

    /// The close of a run that wrote nothing because no service changed
    /// states the set; the closes that do not speak for main's config do not.
    #[tokio::test]
    async fn only_the_no_change_close_states_the_declared_set() {
        for (reason, sent) in [
            ("no_change", true),
            ("pull_request", false),
            ("no_upload", false),
            ("superseded", false),
        ] {
            let (storage, server) = bearer_storage_in_scan(
                vec![(200, serde_json::json!({ "ok": true }).to_string())],
                "scan_01J",
            );
            storage.note_declared_services(&[Some("api".to_string()), None]);
            storage.report_scan_closed(reason).await;
            let body = body_of(&server.join().unwrap()[0]);
            assert_eq!(body["action"], "close-scan", "{reason}");
            if sent {
                assert_eq!(body["declared_services"], serde_json::json!(["api", null]));
            } else {
                assert!(body.get("declared_services").is_none(), "{reason}: {body}");
            }
        }

        let (storage, server) = bearer_storage_in_scan(
            vec![(200, serde_json::json!({ "ok": true }).to_string())],
            "scan_01J",
        );
        storage.report_scan_closed("no_change").await;
        let body = body_of(&server.join().unwrap()[0]);
        assert!(
            body.get("declared_services").is_none(),
            "no set noted: {body}"
        );
    }

    /// An empty list is a complete run: no field is sent, and the cloud stamps.
    #[tokio::test]
    async fn an_empty_pending_list_sends_no_field() {
        let (storage, server) = bearer_storage(vec![
            start_scan_ok(Some(true)),
            check_ok(),
            (200, serde_json::json!({ "success": true }).to_string()),
        ]);
        storage.begin_run(&run_context(false)).await.unwrap();
        assert!(storage.name_pending_on_final_write(&[]));
        storage.upload_repo_data(&blob(), true).await.unwrap();
        let last = body_of(&server.join().unwrap()[2]);
        assert!(last.get("pending_services").is_none(), "{last}");
    }

    #[tokio::test]
    async fn a_write_that_is_not_the_last_leaves_the_slot_held() {
        let (storage, server) = bearer_storage_in_scan(
            vec![
                check_ok(),
                (200, serde_json::json!({ "success": true }).to_string()),
            ],
            "scan_01J",
        );

        storage.upload_repo_data(&blob(), false).await.unwrap();

        let write = body_of(&server.join().unwrap()[1]);
        assert_eq!(write["scan_id"], "scan_01J");
        assert!(
            write.get("scan_final").is_none(),
            "only the last write action of the run releases the slot: {write}"
        );
    }

    /// The wire shape of `carrick.scan-spend/0`, as the cloud sends it on the
    /// write action that carried `scan_final` (carrick-cloud#813). Every field
    /// reaches the outcome, because the surface that prints it cannot ask
    /// again.
    #[tokio::test]
    async fn the_last_write_action_carries_what_the_scan_cost() {
        let (storage, server) = bearer_storage_in_scan(
            vec![
                check_ok(),
                (
                    200,
                    serde_json::json!({
                        "success": true,
                        "scan_spend": {
                            "schema": "carrick.scan-spend/0",
                            "scan_id": "scan_01J",
                            "first_index": true,
                            "priced": true,
                            "unpriced_models": [],
                            "usd": 4.32,
                            "input_tokens": 1170432,
                            "output_tokens": 288114,
                            "cached_tokens": 0,
                            "calls": 412,
                            "first_index_ceiling_usd": 15,
                            "first_index_remaining_usd": 10.68,
                            "monthly_allowance_usd": 10,
                            "monthly_remaining_usd": 10,
                            "period": "2026-09"
                        }
                    })
                    .to_string(),
                ),
            ],
            "scan_01J",
        );

        let outcome = storage.upload_repo_data(&blob(), true).await.unwrap();
        let spend = outcome.scan_spend.expect("the figure the cloud sent");

        assert_eq!(spend.scan_id, "scan_01J");
        assert!(spend.first_index && spend.priced);
        assert_eq!(spend.usd, Some(4.32));
        assert_eq!(spend.input_tokens, 1_170_432);
        assert_eq!(spend.output_tokens, 288_114);
        assert_eq!(spend.calls, 412);
        assert_eq!(spend.first_index_ceiling_usd, Some(15.0));
        assert_eq!(spend.first_index_remaining_usd, Some(10.68));
        assert_eq!(spend.monthly_allowance_usd, Some(10.0));
        assert_eq!(spend.monthly_remaining_usd, Some(10.0));
        assert_eq!(spend.period, "2026-09");
        server.join().unwrap();
    }

    /// An unpriced run is the shipped state on day one: the price map is empty
    /// in production, so the meters are real and the dollars are null. It must
    /// parse, and it must not read as a scan that cost nothing.
    #[tokio::test]
    async fn an_unpriced_scan_still_parses_and_states_no_figure() {
        let (storage, server) = bearer_storage_in_scan(
            vec![
                check_ok(),
                (
                    200,
                    serde_json::json!({
                        "success": true,
                        "scan_spend": {
                            "schema": "carrick.scan-spend/0",
                            "scan_id": "scan_01J",
                            "first_index": true,
                            "priced": false,
                            "unpriced_models": ["a-preview-model"],
                            "usd": null,
                            "input_tokens": 1170432,
                            "output_tokens": 288114,
                            "cached_tokens": 0,
                            "calls": 412,
                            "first_index_ceiling_usd": null,
                            "first_index_remaining_usd": null,
                            "monthly_allowance_usd": null,
                            "monthly_remaining_usd": null,
                            "period": "2026-09"
                        }
                    })
                    .to_string(),
                ),
            ],
            "scan_01J",
        );

        let spend = storage
            .upload_repo_data(&blob(), true)
            .await
            .unwrap()
            .scan_spend
            .expect("a body that carries the block carries it unpriced too");
        assert!(!spend.priced);
        assert_eq!(spend.usd, None);
        assert_eq!(spend.unpriced_models, vec!["a-preview-model".to_string()]);
        // The tokens are facts whatever the price map says.
        assert_eq!(spend.calls, 412);
        server.join().unwrap();
    }

    /// Every other answer carries no figure, and the absence is the statement:
    /// a CI upload is not metered this way, a write before the last one has
    /// nothing to report yet, and a cloud deployed before the field simply
    /// omits it. None of them is a scan that cost nothing.
    #[tokio::test]
    async fn a_body_without_the_block_reports_no_spend() {
        let (storage, server) = bearer_storage_in_scan(
            vec![
                check_ok(),
                (200, serde_json::json!({ "success": true }).to_string()),
            ],
            "scan_01J",
        );

        let outcome = storage.upload_repo_data(&blob(), true).await.unwrap();
        assert!(outcome.scan_spend.is_none());
        server.join().unwrap();
    }

    /// A tag this scanner does not read is a cloud that has moved on. Printing
    /// dollars off a shape whose meaning may have changed is worse than
    /// printing nothing, so the block is dropped here, once, rather than
    /// guarded at every surface.
    #[tokio::test]
    async fn a_spend_under_an_unknown_tag_is_dropped() {
        let (storage, server) = bearer_storage_in_scan(
            vec![
                check_ok(),
                (
                    200,
                    serde_json::json!({
                        "success": true,
                        "scan_spend": {
                            "schema": "carrick.scan-spend/1",
                            "scan_id": "scan_01J",
                            "priced": true,
                            "usd": 4.32
                        }
                    })
                    .to_string(),
                ),
            ],
            "scan_01J",
        );

        let outcome = storage.upload_repo_data(&blob(), true).await.unwrap();
        assert!(outcome.scan_spend.is_none());
        server.join().unwrap();
    }

    /// The fail-closed half of the first-scan partial rule. The cloud refuses
    /// with a 409, the scanner does not retry it — the existence check plus
    /// one write action and no more — and the error names the files, because
    /// "re-run the scan" without them is not actionable (§4, C6).
    #[tokio::test]
    async fn a_refused_partial_upload_is_final_and_names_the_files() {
        let (storage, server) = bearer_storage_in_scan(
            vec![
                check_ok(),
                (
                    409,
                    serde_json::json!({
                        "error": "This service already has an index.",
                        "code": "partial_refused",
                        "unanalysed_files": [
                            { "path": "src/routes/orders.ts", "reason": "model_error" }
                        ]
                    })
                    .to_string(),
                ),
            ],
            "scan_01J",
        );

        let message = storage
            .upload_repo_data(&blob(), true)
            .await
            .unwrap_err()
            .to_string();
        assert!(message.contains("already has an index"), "{message}");
        assert!(message.contains("partial_refused"), "{message}");
        assert!(message.contains("src/routes/orders.ts"), "{message}");

        assert_eq!(
            server.join().unwrap().len(),
            2,
            "a refusal is not retried, on a write action least of all"
        );
    }

    /// A refusal that is about the repo, not the credential, must not tell the
    /// user to log in again: a fresh consent does not connect a repo, and the
    /// sentence that does is the cloud's own (§2.1).
    #[tokio::test]
    async fn a_repo_refusal_is_not_reported_as_a_credential_problem() {
        let (storage, server) = bearer_storage(vec![(
            403,
            serde_json::json!({
                "error": "example/api is not connected to this workspace.",
                "code": "repo_not_connected"
            })
            .to_string(),
        )]);

        let message = storage
            .begin_run(&run_context(false))
            .await
            .unwrap_err()
            .to_string();
        assert!(
            message.contains("not connected to this workspace"),
            "{message}"
        );
        assert!(message.contains("repo_not_connected"), "{message}");
        assert!(
            !message.contains("carrick login"),
            "a repo that is not connected is not a credential to replace: {message}"
        );
        server.join().unwrap();
    }

    /// carrick#1067. The incident's exact shape: `store-metadata`'s first
    /// attempt dies on the gateway's 30 s cut while the handler keeps
    /// committing, and the one retry is answered 400 in milliseconds. That 400
    /// is about the retry, not about the write, so it must reach the engine as
    /// a question — with the fact that something may still be running behind
    /// it, which is what makes the landed-check wait rather than ask once.
    #[tokio::test]
    async fn a_write_refused_after_a_lost_attempt_is_uncertain_rather_than_failed() {
        let (storage, server) = bearer_storage_in_scan(
            vec![
                check_ok(),
                (504, "upstream request timeout".to_string()),
                (
                    400,
                    serde_json::json!({ "error": "no staged payload", "code": "payload_missing" })
                        .to_string(),
                ),
            ],
            "scan_01J",
        );

        let error = storage.upload_repo_data(&blob(), true).await.unwrap_err();
        let uncertain = error
            .uncertain_write()
            .unwrap_or_else(|| panic!("a lost write, got: {error}"));
        assert_eq!(uncertain.action, "store-metadata");
        assert!(
            uncertain.handler_may_still_run,
            "a 504 leaves a handler that may still be committing"
        );
        assert!(uncertain.message.contains("400"), "{}", uncertain.message);
        server.join().unwrap();
    }

    /// A refusal the cloud answered on the first attempt is a decision, not a
    /// lost response: nothing ran, there is nothing to check, and the run
    /// reports it as the failure it is.
    #[tokio::test]
    async fn a_first_attempt_refusal_stays_final() {
        let (storage, server) = bearer_storage_in_scan(
            vec![
                check_ok(),
                (
                    409,
                    serde_json::json!({ "error": "index would lose files", "code": "partial_refused" })
                        .to_string(),
                ),
            ],
            "scan_01J",
        );

        let error = storage.upload_repo_data(&blob(), true).await.unwrap_err();
        assert!(
            error.uncertain_write().is_none(),
            "a 409 answered straight away is final: {error}"
        );
        server.join().unwrap();
    }

    /// One `resolve-repos` body, with whatever service rows the case needs.
    fn resolved_repos(services: serde_json::Value) -> String {
        serde_json::json!({
            "schema": "carrick.resolve-repos/0",
            "workspace": { "slug": "acme", "billing_tier": "paid", "installed": true },
            "allowance_sentence": null,
            "repos": [{
                "full_name": "example/api",
                "connected": true,
                "project_id": "proj_1",
                "project_slug": "payments",
                "services": services
            }],
            "project_repos": []
        })
        .to_string()
    }

    /// When a write this check is asked about began.
    fn written_now() -> chrono::DateTime<chrono::Utc> {
        chrono::Utc::now()
    }

    /// The landed-check reads the STORED ROW's commit off `resolve-repos`, for
    /// the one service that was being uploaded. `check-or-upload` cannot
    /// answer this: its `exists` is cleared by a HeadObject on the
    /// `types.d.ts` this scanner itself PUT moments earlier, so on the
    /// `complete-upload` path it reads true whether or not the row moved.
    #[tokio::test]
    async fn the_landed_check_compares_the_stored_row_to_this_run() {
        let landed = resolved_repos(serde_json::json!([
            { "service": "api", "hash": "4f2a1c9", "updated_at": chrono::Utc::now().to_rfc3339() },
            { "service": "web", "hash": "0000000", "updated_at": chrono::Utc::now().to_rfc3339() }
        ]));
        let (storage, server) = bearer_storage(vec![(200, landed)]);
        storage
            .repo_full_name
            .set("example/api".to_string())
            .unwrap();

        assert!(storage.index_landed(&blob(), written_now()).await.unwrap());

        let request = body_of(&server.join().unwrap()[0]);
        assert_eq!(request["action"], "resolve-repos");
        assert_eq!(request["repos"][0], "example/api");
    }

    /// A row already at this commit is not evidence on its own. A `--no-cache`
    /// run, and every second scan of a dirty tree, rewrites a row that already
    /// carries this hash — so a write whose response was lost would be
    /// confirmed by the generation it was replacing. The row has to have moved
    /// while this run was writing it.
    #[tokio::test]
    async fn a_row_that_did_not_move_is_the_previous_generation() {
        let stale = chrono::Utc::now() - chrono::Duration::hours(3);
        let (storage, server) = bearer_storage(vec![
            (
                200,
                resolved_repos(serde_json::json!([
                    { "service": "api", "hash": "4f2a1c9", "updated_at": stale.to_rfc3339() }
                ])),
            ),
            // A row the cloud answered with no timestamp settles nothing
            // either, and unreadable is the same as absent.
            (
                200,
                resolved_repos(serde_json::json!([
                    { "service": "api", "hash": "4f2a1c9", "updated_at": null }
                ])),
            ),
            (
                200,
                resolved_repos(serde_json::json!([
                    { "service": "api", "hash": "4f2a1c9", "updated_at": "last Tuesday" }
                ])),
            ),
        ]);
        storage
            .repo_full_name
            .set("example/api".to_string())
            .unwrap();

        for case in ["a stale row", "no timestamp", "an unreadable timestamp"] {
            assert!(
                !storage.index_landed(&blob(), written_now()).await.unwrap(),
                "{case} does not confirm this run's write"
            );
        }
        server.join().unwrap();
    }

    /// Every way the check can come up short answers "not at this commit",
    /// because the caller turns `true` into "the write landed, carry on": a
    /// row at the previous commit, a row for another service of the same repo,
    /// and a row that has never been written.
    #[tokio::test]
    async fn an_unmatched_row_reads_as_not_landed() {
        let now = chrono::Utc::now().to_rfc3339();
        let (storage, server) = bearer_storage(vec![
            (
                200,
                resolved_repos(
                    serde_json::json!([{ "service": "api", "hash": "0000000", "updated_at": now }]),
                ),
            ),
            (
                200,
                resolved_repos(
                    serde_json::json!([{ "service": "web", "hash": "4f2a1c9", "updated_at": now }]),
                ),
            ),
            (
                200,
                resolved_repos(
                    serde_json::json!([{ "service": "api", "hash": null, "updated_at": now }]),
                ),
            ),
        ]);
        storage
            .repo_full_name
            .set("example/api".to_string())
            .unwrap();

        for expectation in ["an older commit", "another service", "never written"] {
            assert!(
                !storage.index_landed(&blob(), written_now()).await.unwrap(),
                "{expectation} is not this run's index"
            );
        }
        server.join().unwrap();
    }

    /// The row is keyed on the cloud's service slug, not on the name the
    /// scanner sends, so the check has to build the same string
    /// `sanitizeService` does (carrick-cloud `lambdas/check-or-upload/keys.js`)
    /// or it asks about a row that does not exist.
    #[test]
    fn the_indexed_service_slug_is_the_cloud_key() {
        assert_eq!(
            indexed_service_slug(Some("Orders API"), "api"),
            "orders-api"
        );
        assert_eq!(
            indexed_service_slug(Some("services/checkout_v2"), "api"),
            "services-checkout-v2"
        );
        assert_eq!(indexed_service_slug(Some("--web--"), "api"), "web");
        // A single-service repo sends no service name and is stored under the
        // repository, and so is one whose name sanitizes to nothing.
        assert_eq!(indexed_service_slug(None, "api"), "api");
        assert_eq!(indexed_service_slug(Some("***"), "api"), "api");
    }

    /// The kind gate IS a credential problem, and it is the one an `mcp`
    /// credential hits until its holder logs in again.
    #[test]
    fn only_a_401_or_the_kind_gate_reads_as_a_credential_rejection() {
        let kind = r#"{"error":"wrong key kind","code":"wrong_key_kind"}"#;
        assert!(is_credential_rejection(StatusCode::FORBIDDEN, kind));
        assert!(is_credential_rejection(StatusCode::UNAUTHORIZED, "{}"));
        assert!(!is_credential_rejection(
            StatusCode::FORBIDDEN,
            r#"{"code":"repo_not_authorized"}"#
        ));
        assert!(!is_credential_rejection(StatusCode::CONFLICT, kind));
    }

    /// carrick#1740: the cloud answers every sibling's blob in one response,
    /// and each is read on its own. One from a later release carrying a value
    /// this build does not know stops the read with the sibling named and the
    /// upgrade said, where the whole response used to fail as one anonymous
    /// parse error; blobs this build can read come through as before.
    #[tokio::test]
    async fn a_sibling_blob_from_a_later_release_names_the_sibling_and_the_upgrade() {
        use crate::cloud_storage::{CloudStorage, sibling_blob_with_source};

        let row = |repo: &str, metadata: serde_json::Value| {
            serde_json::json!({"repo": repo, "hash": "4f2a1c9",
                "s3Url": format!("https://example.invalid/{repo}.json"),
                "filename": format!("{repo}.json"), "metadata": metadata,
                "lastUpdated": "2026-10-01T00:00:00Z"})
        };
        let known = sibling_blob_with_source(Some("99.0.0"), "whole_url_env");
        let later = sibling_blob_with_source(Some("99.0.0"), "a_source_from_a_later_release");
        let (base, server) = crate::agent_service::tests::stub_server(vec![
            (
                200,
                serde_json::json!({"repos": [row("org/ledger", known.clone()),
                    row("org/web", serde_json::Value::Null)]})
                .to_string(),
            ),
            (
                200,
                serde_json::json!({"repos": [row("org/web", known), row("org/ledger", later)]})
                    .to_string(),
            ),
        ]);
        let storage = AwsStorage::for_test(
            &format!("{base}/types/check-or-upload"),
            CloudAuth::Bearer("carrick_sk_live_test".to_string()),
            false,
        );

        let (repos, urls) = storage.download_all_repo_data().await.unwrap();
        assert_eq!(repos.len(), 2);
        assert_eq!(repos[0].repo_name, "org/ledger");
        assert_eq!(
            repos[0].mount_graph.as_ref().unwrap().data_calls[0].resolution_source,
            Some(crate::agents::file_analyzer_agent::ResolutionSource::WholeUrlEnv)
        );
        assert_eq!(
            urls["org/ledger"],
            "https://example.invalid/org/ledger.json"
        );

        let error = storage
            .download_all_repo_data()
            .await
            .unwrap_err()
            .to_string();
        server.join().unwrap();
        assert!(
            error.contains(
                "The index of service `ledger` of `org/ledger` was written by carrick 99.0.0"
            ),
            "{error}"
        );
        assert!(
            error.contains("Upgrade carrick to 99.0.0 or later"),
            "{error}"
        );
        assert!(error.contains("a_source_from_a_later_release"), "{error}");
    }

    // carrick#3101: the type-reach record rides check-or-upload, a presigned
    // PUT and the write action, and is read back through `get-type-reach`.

    fn reach_object() -> TypeReachObject {
        TypeReachObject::encode(&serde_json::json!({
            "version": 1,
            "scanner_build": null,
            "graph": { "version": 1, "strings": ["src/a.ts"], "files": [] },
            "aliases": { "Endpoint_Response": ["src/a.ts"] }
        }))
        .unwrap()
    }

    fn storage_at(base: &str) -> AwsStorage {
        AwsStorage::for_test(
            &format!("{base}/types/check-or-upload"),
            CloudAuth::Bearer("carrick_sk_live_test".to_string()),
            false,
        )
    }

    /// check-or-upload's answer, offering `reach_url` for the record.
    fn check_offering(reach_url: Option<&str>) -> (u16, String) {
        (
            200,
            serde_json::json!({
                "exists": true, "s3Url": "s3://bucket/api.json",
                "uploadUrl": null, "hash": "4f2a1c9", "multiService": true,
                "typeReachUploadUrl": reach_url
            })
            .to_string(),
        )
    }

    fn write_ok() -> (u16, String) {
        (200, serde_json::json!({ "success": true }).to_string())
    }

    /// A one-shot server answering one request with `status` and raw `body`
    /// bytes, as S3 answers a presigned GET.
    fn byte_server(status: u16, body: Vec<u8>) -> (String, std::thread::JoinHandle<String>) {
        use std::io::Write;
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let handle = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let request = crate::agent_service::tests::read_stub_request(&mut stream);
            let head = format!(
                "HTTP/1.1 {status} X\r\nContent-Type: application/gzip\r\nContent-Length: {}\r\n\
                 Connection: close\r\n\r\n",
                body.len()
            );
            stream.write_all(head.as_bytes()).unwrap();
            stream.write_all(&body).unwrap();
            stream.flush().unwrap();
            request
        });
        (base, handle)
    }

    #[tokio::test]
    async fn a_record_is_asked_for_put_and_named_on_the_write() {
        let object = reach_object();
        let (s3, s3_server) = crate::agent_service::tests::stub_server(vec![(200, String::new())]);
        let put_url = format!("{s3}/reach-object");
        let (base, server) = crate::agent_service::tests::stub_server(vec![
            check_offering(Some(&put_url)),
            write_ok(),
        ]);
        storage_at(&base)
            .upload_repo_data_with_records(&blob(), Some(&object), None, true)
            .await
            .unwrap();

        let requests = server.join().unwrap();
        let check = body_of(&requests[0]);
        assert_eq!(check["action"], "check-or-upload");
        assert_eq!(check["wantsTypeReachUrl"], true);
        let put = &s3_server.join().unwrap()[0];
        assert!(put.starts_with("PUT /reach-object"), "{put}");
        assert!(has_header(put, "content-type", "application/gzip"), "{put}");
        assert!(!has_header(put, "authorization", ""), "{put}");
        let write = body_of(&requests[1]);
        assert_eq!(write["action"], "store-metadata");
        assert_eq!(write["typeReachSha256"], object.reference().sha256);
        assert_eq!(write["typeReachSize"], object.reference().bytes);
        // The cloud stamps the blob; this side never does.
        assert!(
            write["cloudRepoData"].get("type_reach").is_none(),
            "{write}"
        );
    }

    #[tokio::test]
    async fn a_service_without_a_record_asks_for_no_url_and_names_none() {
        let (base, server) =
            crate::agent_service::tests::stub_server(vec![check_offering(None), write_ok()]);
        storage_at(&base)
            .upload_repo_data_with_records(&blob(), None, None, true)
            .await
            .unwrap();
        let requests = server.join().unwrap();
        let check = body_of(&requests[0]);
        assert!(check.get("wantsTypeReachUrl").is_none(), "{check}");
        let write = body_of(&requests[1]);
        assert!(write.get("typeReachSha256").is_none(), "{write}");
        assert!(write.get("typeReachSize").is_none(), "{write}");
    }

    /// A cloud before carrick-cloud#2785 offers no URL: the index is stored
    /// and the record is not.
    #[tokio::test]
    async fn a_cloud_that_offers_no_url_stores_the_index_without_the_record() {
        let object = reach_object();
        let (base, server) =
            crate::agent_service::tests::stub_server(vec![check_offering(None), write_ok()]);
        storage_at(&base)
            .upload_repo_data_with_records(&blob(), Some(&object), None, true)
            .await
            .unwrap();
        let requests = server.join().unwrap();
        assert_eq!(requests.len(), 2);
        let write = body_of(&requests[1]);
        assert!(write.get("typeReachSha256").is_none(), "{write}");
        assert!(write.get("typeReachSize").is_none(), "{write}");
    }

    /// The digest rides the write only after a 2xx PUT.
    #[tokio::test]
    async fn a_refused_put_names_no_record_on_the_write() {
        let object = reach_object();
        let (s3, s3_server) =
            crate::agent_service::tests::stub_server(vec![(403, "AccessDenied".to_string())]);
        let put_url = format!("{s3}/reach-object");
        let (base, server) = crate::agent_service::tests::stub_server(vec![
            check_offering(Some(&put_url)),
            write_ok(),
        ]);
        storage_at(&base)
            .upload_repo_data_with_records(&blob(), Some(&object), None, true)
            .await
            .unwrap();
        assert_eq!(s3_server.join().unwrap().len(), 1);
        let write = body_of(&server.join().unwrap()[1]);
        assert!(write.get("typeReachSha256").is_none(), "{write}");
        assert!(write.get("typeReachSize").is_none(), "{write}");
    }

    fn blob_naming(object: &TypeReachObject) -> CloudRepoData {
        let mut data = blob();
        data.type_reach = Some(object.reference().clone());
        data
    }

    #[tokio::test]
    async fn no_blob_naming_a_record_reads_nothing() {
        let (base, server) = crate::agent_service::tests::stub_server(vec![]);
        let records = storage_at(&base).type_reach_records(&[blob()]).await;
        assert!(records.is_empty());
        assert!(server.join().unwrap().is_empty(), "nothing is asked");
    }

    #[tokio::test]
    async fn a_named_record_is_read_and_checked() {
        let object = reach_object();
        let (s3, s3_server) = byte_server(200, object.gz().to_vec());
        let (base, server) = crate::agent_service::tests::stub_server(vec![(
            200,
            serde_json::json!({ "records": [
                { "service": "api", "hash": "4f2a1c9", "url": format!("{s3}/reach-get") }
            ] })
            .to_string(),
        )]);
        let records = storage_at(&base)
            .type_reach_records(&[blob_naming(&object)])
            .await;
        let ask = body_of(&server.join().unwrap()[0]);
        assert_eq!(ask["action"], "get-type-reach");
        assert_eq!(ask["repo"], "api");
        assert_eq!(
            ask["services"],
            serde_json::json!([{ "service": "api", "hash": "4f2a1c9" }])
        );
        let get = s3_server.join().unwrap();
        assert!(get.starts_with("GET /reach-get"), "{get}");
        assert!(!has_header(&get, "authorization", ""), "{get}");
        assert_eq!(
            records.get("api").map(|record| &record.aliases),
            Some(&std::collections::BTreeMap::from([(
                "Endpoint_Response".to_string(),
                vec!["src/a.ts".to_string()]
            )]))
        );
    }

    /// The cloud keys and echoes a service by its slug; the answer is keyed
    /// by the blob's own service name.
    #[tokio::test]
    async fn a_service_is_asked_for_by_its_slug_and_answered_by_its_name() {
        let object = reach_object();
        let (s3, s3_server) = byte_server(200, object.gz().to_vec());
        let (base, server) = crate::agent_service::tests::stub_server(vec![(
            200,
            serde_json::json!({ "records": [
                { "service": "orders-api", "hash": "4f2a1c9", "url": format!("{s3}/reach-get") }
            ] })
            .to_string(),
        )]);
        let mut data = blob_naming(&object);
        data.service_name = Some("Orders_API".to_string());
        let records = storage_at(&base).type_reach_records(&[data]).await;
        let ask = body_of(&server.join().unwrap()[0]);
        assert_eq!(ask["services"][0]["service"], "orders-api");
        s3_server.join().unwrap();
        assert!(records.contains_key("Orders_API"), "{:?}", records.keys());
    }

    #[tokio::test]
    async fn a_record_whose_bytes_do_not_match_its_blob_reads_as_none() {
        let object = reach_object();
        let other = TypeReachObject::encode(&serde_json::json!({
            "version": 1, "scanner_build": null, "graph": {}, "aliases": {}
        }))
        .unwrap();
        let (s3, s3_server) = byte_server(200, other.gz().to_vec());
        let (base, server) = crate::agent_service::tests::stub_server(vec![(
            200,
            serde_json::json!({ "records": [
                { "service": "api", "hash": "4f2a1c9", "url": format!("{s3}/reach-get") }
            ] })
            .to_string(),
        )]);
        let records = storage_at(&base)
            .type_reach_records(&[blob_naming(&object)])
            .await;
        server.join().unwrap();
        s3_server.join().unwrap();
        assert!(records.is_empty());
    }

    /// A cloud before the action answers `404 unknown_action`; one with a key
    /// that may not read it, `403 wrong_key_kind`. Both read as no record,
    /// asked once.
    #[tokio::test]
    async fn a_cloud_that_refuses_the_read_has_no_records_and_is_asked_once() {
        let object = reach_object();
        for (status, code) in [(404, "unknown_action"), (403, "wrong_key_kind")] {
            let (base, server) = crate::agent_service::tests::stub_server(vec![(
                status,
                serde_json::json!({ "error": code, "code": code }).to_string(),
            )]);
            let records = storage_at(&base)
                .type_reach_records(&[blob_naming(&object)])
                .await;
            assert!(records.is_empty(), "{code}");
            assert_eq!(server.join().unwrap().len(), 1, "{code} was retried");
        }
    }

    // carrick#3086: the position-rows record takes the same three steps and
    // is read back through `get-position-rows`.

    fn rows_object() -> PositionRowsObject {
        PositionRowsObject::from_stored(
            b"rows file bytes".to_vec(),
            &PositionRowsRef {
                sha256: String::new(),
                bytes: 0,
                walked_by: "0.3.198 abc".to_string(),
                walked_at: "b".repeat(40),
            },
        )
    }

    fn check_offering_rows(rows_url: Option<&str>) -> (u16, String) {
        (
            200,
            serde_json::json!({
                "exists": true, "s3Url": "s3://bucket/api.json",
                "uploadUrl": null, "hash": "4f2a1c9", "multiService": true,
                "positionRowsUploadUrl": rows_url
            })
            .to_string(),
        )
    }

    #[tokio::test]
    async fn position_rows_are_asked_for_put_and_named_on_the_write() {
        let object = rows_object();
        let (s3, s3_server) = crate::agent_service::tests::stub_server(vec![(200, String::new())]);
        let put_url = format!("{s3}/rows-object");
        let (base, server) = crate::agent_service::tests::stub_server(vec![
            check_offering_rows(Some(&put_url)),
            write_ok(),
        ]);
        storage_at(&base)
            .upload_repo_data_with_records(&blob(), None, Some(&object), true)
            .await
            .unwrap();

        let requests = server.join().unwrap();
        let check = body_of(&requests[0]);
        assert_eq!(check["wantsPositionRowsUrl"], true);
        assert!(check.get("wantsTypeReachUrl").is_none(), "{check}");
        let put = &s3_server.join().unwrap()[0];
        assert!(put.starts_with("PUT /rows-object"), "{put}");
        assert!(has_header(put, "content-type", "application/gzip"), "{put}");
        assert!(!has_header(put, "authorization", ""), "{put}");
        let write = body_of(&requests[1]);
        let reference = object.reference();
        assert_eq!(write["positionRowsSha256"], reference.sha256);
        assert_eq!(write["positionRowsSize"], reference.bytes);
        assert_eq!(write["positionRowsWalkedBy"], "0.3.198 abc");
        assert_eq!(write["positionRowsWalkedAt"], "b".repeat(40));
        // The cloud stamps the blob; this side never does.
        assert!(
            write["cloudRepoData"].get("position_rows").is_none(),
            "{write}"
        );
    }

    #[tokio::test]
    async fn a_service_without_rows_asks_for_no_url_and_names_none() {
        let (base, server) =
            crate::agent_service::tests::stub_server(vec![check_offering(None), write_ok()]);
        storage_at(&base)
            .upload_repo_data_with_records(&blob(), None, None, true)
            .await
            .unwrap();
        let requests = server.join().unwrap();
        assert!(body_of(&requests[0]).get("wantsPositionRowsUrl").is_none());
        let write = body_of(&requests[1]);
        for key in [
            "positionRowsSha256",
            "positionRowsSize",
            "positionRowsWalkedBy",
            "positionRowsWalkedAt",
        ] {
            assert!(write.get(key).is_none(), "{key}: {write}");
        }
    }

    #[tokio::test]
    async fn a_cloud_that_offers_no_url_stores_the_index_without_the_rows() {
        let object = rows_object();
        let (base, server) =
            crate::agent_service::tests::stub_server(vec![check_offering_rows(None), write_ok()]);
        storage_at(&base)
            .upload_repo_data_with_records(&blob(), None, Some(&object), true)
            .await
            .unwrap();
        let requests = server.join().unwrap();
        assert_eq!(requests.len(), 2);
        assert!(body_of(&requests[1]).get("positionRowsSha256").is_none());
    }

    #[tokio::test]
    async fn a_refused_rows_put_names_nothing_on_the_write() {
        let object = rows_object();
        let (s3, s3_server) =
            crate::agent_service::tests::stub_server(vec![(403, "AccessDenied".to_string())]);
        let put_url = format!("{s3}/rows-object");
        let (base, server) = crate::agent_service::tests::stub_server(vec![
            check_offering_rows(Some(&put_url)),
            write_ok(),
        ]);
        storage_at(&base)
            .upload_repo_data_with_records(&blob(), None, Some(&object), true)
            .await
            .unwrap();
        assert_eq!(s3_server.join().unwrap().len(), 1);
        let write = body_of(&server.join().unwrap()[1]);
        assert!(write.get("positionRowsSha256").is_none(), "{write}");
        assert!(write.get("positionRowsSize").is_none(), "{write}");
    }

    fn blob_naming_rows(object: &PositionRowsObject) -> CloudRepoData {
        let mut data = blob();
        data.position_rows = Some(object.reference().clone());
        data
    }

    fn rows_answer(url: &str, service: &str) -> (u16, String) {
        (
            200,
            serde_json::json!({ "records": [
                { "service": service, "hash": "4f2a1c9", "url": url }
            ] })
            .to_string(),
        )
    }

    #[tokio::test]
    async fn no_blob_naming_rows_reads_nothing() {
        let (base, server) = crate::agent_service::tests::stub_server(vec![]);
        let records = storage_at(&base).position_rows_records(&[blob()]).await;
        assert!(records.is_empty());
        assert!(server.join().unwrap().is_empty(), "nothing is asked");
    }

    #[tokio::test]
    async fn named_rows_are_read_and_checked() {
        let object = rows_object();
        let (s3, s3_server) = byte_server(200, object.gz().to_vec());
        let (base, server) = crate::agent_service::tests::stub_server(vec![rows_answer(
            &format!("{s3}/rows-get"),
            "api",
        )]);
        let records = storage_at(&base)
            .position_rows_records(&[blob_naming_rows(&object)])
            .await;
        let ask = body_of(&server.join().unwrap()[0]);
        assert_eq!(ask["action"], "get-position-rows");
        assert_eq!(
            ask["services"],
            serde_json::json!([{ "service": "api", "hash": "4f2a1c9" }])
        );
        let get = s3_server.join().unwrap();
        assert!(get.starts_with("GET /rows-get"), "{get}");
        assert!(!has_header(&get, "authorization", ""), "{get}");
        assert_eq!(records.get("api").map(Vec::as_slice), Some(object.gz()));
    }

    #[tokio::test]
    async fn rows_are_asked_for_by_slug_and_answered_by_name() {
        let object = rows_object();
        let (s3, s3_server) = byte_server(200, object.gz().to_vec());
        let (base, server) = crate::agent_service::tests::stub_server(vec![rows_answer(
            &format!("{s3}/rows-get"),
            "orders-api",
        )]);
        let mut data = blob_naming_rows(&object);
        data.service_name = Some("Orders_API".to_string());
        let records = storage_at(&base).position_rows_records(&[data]).await;
        let ask = body_of(&server.join().unwrap()[0]);
        assert_eq!(ask["services"][0]["service"], "orders-api");
        s3_server.join().unwrap();
        assert!(records.contains_key("Orders_API"), "{:?}", records.keys());
    }

    #[tokio::test]
    async fn rows_whose_bytes_do_not_match_their_blob_read_as_none() {
        let object = rows_object();
        let (s3, s3_server) = byte_server(200, b"some other bytes".to_vec());
        let (base, server) = crate::agent_service::tests::stub_server(vec![rows_answer(
            &format!("{s3}/rows-get"),
            "api",
        )]);
        let records = storage_at(&base)
            .position_rows_records(&[blob_naming_rows(&object)])
            .await;
        server.join().unwrap();
        s3_server.join().unwrap();
        assert!(records.is_empty());
    }

    #[tokio::test]
    async fn a_cloud_that_refuses_the_rows_read_is_asked_once() {
        let object = rows_object();
        for (status, code) in [(404, "unknown_action"), (403, "wrong_key_kind")] {
            let (base, server) = crate::agent_service::tests::stub_server(vec![(
                status,
                serde_json::json!({ "error": code, "code": code }).to_string(),
            )]);
            let records = storage_at(&base)
                .position_rows_records(&[blob_naming_rows(&object)])
                .await;
            assert!(records.is_empty(), "{code}");
            assert_eq!(server.join().unwrap().len(), 1, "{code} was retried");
        }
    }

    /// A stand-in for S3's presigned PUT: answers 411 `MissingContentLength`
    /// to any request that names no `Content-Length` (a chunked body counts
    /// as none, as it does for S3), and 200 to one that does. Answers one
    /// request and hands back its head.
    fn length_required_server() -> (String, std::thread::JoinHandle<String>) {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let handle = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut raw = Vec::new();
            let mut buf = [0u8; 4096];
            while !String::from_utf8_lossy(&raw).contains("\r\n\r\n") {
                let n = stream.read(&mut buf).unwrap();
                if n == 0 {
                    break;
                }
                raw.extend_from_slice(&buf[..n]);
            }
            let text = String::from_utf8_lossy(&raw).to_string();
            let head = text.split("\r\n\r\n").next().unwrap().to_string();
            let has_length = head
                .lines()
                .any(|l| l.to_ascii_lowercase().starts_with("content-length:"));
            let (status, body) = if has_length {
                ("200 OK", "")
            } else {
                (
                    "411 Length Required",
                    "<Error><Code>MissingContentLength</Code></Error>",
                )
            };
            let reply = format!(
                "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            stream.write_all(reply.as_bytes()).unwrap();
            stream.flush().unwrap();
            head
        });
        (base, handle)
    }

    /// carrick#4781-adjacent: one service of a scanned repo failed every
    /// scan with `411 Length Required ... MissingContentLength`. The PUT to a
    /// presigned URL must name its length whatever the body holds, a
    /// zero-length one included.
    #[tokio::test]
    async fn an_empty_body_is_put_with_an_explicit_content_length() {
        let (s3, server) = length_required_server();
        let storage = storage_at("http://127.0.0.1:1");
        let result = storage.upload_to_s3(&format!("{s3}/object"), "").await;
        let head = server.join().unwrap();
        assert!(result.is_ok(), "{result:?}; request head was: {head}");
        assert!(
            head.to_ascii_lowercase().contains("content-length: 0"),
            "{head}"
        );
    }
}
