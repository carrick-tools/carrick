//! What a scan does when part of it cannot be finished (2026-09-15).
//!
//! A laptop first index of a seven-service monorepo ran for seventeen minutes,
//! finished four services, and then one framework-detection call for the fifth
//! came back `model_error` seven times. The call's `?` ended the run, and
//! nothing uploaded, because the upload runs once, after every service.
//!
//! The rules this module holds, in the order a run meets them:
//!
//! 1. A service whose detection or guidance cannot be had is DEFERRED
//!    ([`ModelSetup::deferred`]): analysed facts-only, nothing cached that the
//!    model did not answer, the run carries on. A detection that answered is
//!    kept when only its guidance failed ([`ModelSetup::guidance_deferred`]).
//! 2. Once every service has been through, the work still owed — a deferred
//!    service, files the analyzer never answered for, intents that failed —
//!    gets ONE more try in the same run. The try comes after a wait of
//!    minutes when the model refused any of it for capacity, and at once when
//!    it refused none ([`retry_delay`], carrick#1896): a wait mends a refusal
//!    and nothing else. What a limit refused is not retried: it would be
//!    refused again.
//!
//!    A file that was not sent, because its route had spent its refusal
//!    budget and had just refused another file's request (carrick#1909,
//!    `agent_service/refusals.rs`), is owed for capacity like a file the
//!    model refused, and is asked again here. The first of them to be asked
//!    is the route's probe: on a route that is still silent the retry costs
//!    that one request, and on one that has come back every file is sent.
//!
//!    Both kinds of waiting, the patient retries inside detection and guidance
//!    and this wait, draw on one run-wide budget ([`crate::retry_budget`],
//!    `CARRICK_RETRY_BUDGET_SECS`, 20 minutes by default). Once it is spent a
//!    service defers after one attempt and the retry is skipped, so a model
//!    that refuses the whole run cannot hold it for hours (carrick#1126).
//! 3. What is still owed after that is PENDING. A pending service that already
//!    has an index is held back, so a thinner index cannot replace it (#461);
//!    every other service lands. On CI a pending service fails the run, unless
//!    all it owes is what a limit refused: hitting a limit never fails a scan
//!    (carrick-cloud#401).
//! 4. A laptop run with pending work still closes its scan with the last write
//!    (`scan_final`), and that write names the pending services
//!    (`pending_services`), so the cloud releases the slot, writes the receipt
//!    and the last-scan row, and leaves the repo's first index open for the
//!    re-run (carrick-cloud#892). A cloud that did not answer
//!    `accepts_pending_services` at `start-scan` would stamp the first index
//!    complete on that write whatever it said, so against such a cloud, or when
//!    no write is left to carry the list, no write is marked final and the run
//!    closes with `scan-failed`, which releases the slot and stamps nothing.
//!
//! Why the uploads are not moved to "as soon as each service is done": the
//! payloads carry the compat verdicts, SDK edges and boundary the cross-repo
//! join computes from every service, and the cloud answers a second write of a
//! service at the same commit and scanner version `already_current` without
//! storing it. An early write and a later one with verdicts would keep the
//! early one. Rule 1 removes the failure that made the late upload lose work;
//! the design note in the PR that added this module has the rest.

use std::time::Duration;

use crate::agents::framework_guidance_agent::ProtocolGuidance;
use crate::cloud_storage::{CloudRepoData, TypeDegradation};
use crate::framework_detector::DetectionResult;
use crate::scan_health::{ServiceLosses, TypeMemoryDeath};

/// What a service's model stages settled on before its files are analysed.
pub struct ModelSetup {
    pub detection: DetectionResult,
    pub guidance: ProtocolGuidance,
    pub extraction_config: Option<crate::services::type_sidecar::ExtractionConfig>,
    /// Why this service's model analysis is deferred, when it is: the stage
    /// and the cloud's error code, e.g. `framework detection: model_error`.
    pub deferred: Option<String>,
    /// What a deferred service keeps in its cache because the model did
    /// answer it: the detection and extraction config when only the guidance
    /// failed. Never analysed with (see [`Self::deferred`]).
    kept: Option<KeptAnswers>,
}

/// The answers a guidance-deferred service caches.
struct KeptAnswers {
    detection: DetectionResult,
    extraction_config: Option<crate::services::type_sidecar::ExtractionConfig>,
}

impl ModelSetup {
    pub fn ready(
        detection: DetectionResult,
        guidance: ProtocolGuidance,
        extraction_config: Option<crate::services::type_sidecar::ExtractionConfig>,
    ) -> Self {
        Self {
            detection,
            guidance,
            extraction_config,
            deferred: None,
            kept: None,
        }
    }

    /// The setup of a service whose `stage` failed with `error`.
    ///
    /// The detection and guidance it carries are the empty ones local mode
    /// analyses with, and they are never sent anywhere: a deferred service's
    /// file orchestrator dispatches nothing, and [`Self::stamp_cache`] caches
    /// none of it. They exist because the deterministic layer reads the
    /// guidance map's shape and the detection's framework list.
    pub fn deferred(stage: &str, error: &(dyn std::error::Error + 'static)) -> Self {
        let code = error
            .downcast_ref::<crate::agent_service::AgentCallError>()
            .map(|e| e.code.clone())
            .unwrap_or_else(|| "unparseable_response".to_string());
        let again = if crate::retry_budget::remaining().is_zero() {
            "the next scan asks again, because this run has spent its retry budget"
        } else {
            "the scan asks again before it ends"
        };
        tracing::warn!(
            "Deferring this service's model analysis: {stage} failed ({error}). Its files are \
             analysed facts-only for now, and {again}."
        );
        Self {
            detection: DetectionResult::default(),
            guidance: crate::local_mode::offline_guidance(),
            extraction_config: None,
            deferred: Some(format!("{stage}: {code}")),
            kept: None,
        }
    }

    /// The setup of a service whose detection answered and whose guidance
    /// failed with `error`: deferred like [`Self::deferred`], analysed with the
    /// same stand-ins, but the detection (and the extraction config asked with
    /// it) is cached, so the next ask is guidance only (carrick#1126).
    pub fn guidance_deferred(
        detection: DetectionResult,
        extraction_config: Option<crate::services::type_sidecar::ExtractionConfig>,
        error: &(dyn std::error::Error + 'static),
    ) -> Self {
        Self {
            kept: Some(KeptAnswers {
                detection,
                extraction_config,
            }),
            ..Self::deferred("framework guidance", error)
        }
    }

    /// Write the cache fields this setup is allowed to write.
    ///
    /// A deferred service never writes `cached_guidance`: its absence is what
    /// makes the next scan ask for the model stages again (the incremental
    /// branch reuses them only when both are there), so it doubles as the
    /// blob's "pending model analysis" mark without a field of its own. A
    /// detection that answered is kept beside it, and the next scan asks for
    /// the guidance alone.
    pub fn stamp_cache(&self, data: &mut CloudRepoData) {
        if self.deferred.is_some() {
            data.cached_guidance = None;
            data.cached_detection = self.kept.as_ref().map(|kept| kept.detection.clone());
            data.cached_extraction_config = self
                .kept
                .as_ref()
                .and_then(|kept| kept.extraction_config.clone());
            return;
        }
        data.cached_detection = Some(self.detection.clone());
        data.cached_guidance = Some(self.guidance.clone());
        data.cached_extraction_config = self.extraction_config.clone();
    }
}

/// One service's analysis, and whether its model stages were deferred.
pub struct ServiceAnalysis {
    pub data: CloudRepoData,
    pub deferred: Option<String>,
    /// The definitions each model call row's call goes through, read while
    /// the service's files are in hand and settled once every service is
    /// (carrick#1146). Never serialised.
    pub call_through: crate::call_through::CallThroughSites,
    /// Where its route chains leave it, settled across services once every
    /// service is read (carrick#2474 R5b). Never serialised.
    pub route_boundaries: crate::request_summary::decided_sites::RouteBoundaries,
    /// Its fallbacks, stated once the routes across services are written:
    /// `None` where they were stated already.
    pub fallbacks: Option<crate::fallback_tally::Pending>,
    /// Its type-reach record, for the store to keep beside its blob
    /// (carrick#3101). Never serialised into the blob.
    pub type_reach: Option<crate::cloud_storage::TypeReachObject>,
    /// Its registrations whose name the scan could not read
    /// ([`crate::site_rows::UnreadRegistration`]), for a PR's endpoint delta
    /// and removal marking (carrick#3222, #3224). Never serialised.
    pub unread_registrations: Vec<crate::site_rows::UnreadRegistration>,
    /// The call edges discovery's walk entered, paths repo-relative,
    /// written into its definitions once every service's call-through is
    /// settled ([`crate::call_graph::plan_edges`]). Never serialised.
    pub discovered_edges: crate::call_graph::PlannedEdges,
}

/// The model work one service still owes once its analysis has run.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OwedWork {
    /// Its detection or guidance was deferred (the reason).
    pub deferred: Option<String>,
    /// Files and intents the model did not answer for.
    pub losses: ServiceLosses,
    /// The retry of this service ended in an error of its own (the error).
    pub retry_error: Option<String>,
}

impl OwedWork {
    pub fn is_empty(&self) -> bool {
        self.deferred.is_none() && self.losses.is_empty() && self.retry_error.is_none()
    }

    /// Whether what is owed is work a re-run can mend, so the service is not
    /// yet complete. Intents are the exception: a function with no intent was
    /// never a reason to hold an index back, and still is not. Neither is a
    /// file whose answer is final (`final_files`): it is missing from the
    /// index on every scan of those bytes, so it does not make the run
    /// incomplete or the scan failed (carrick#2488).
    pub fn thins_the_index(&self) -> bool {
        self.deferred.is_some()
            || self.losses.files > self.losses.final_files
            || self.retry_error.is_some()
    }

    /// Whether its model stages were deferred because a limit of the cloud's
    /// refused them (`llm_disabled`), rather than because the model did not
    /// answer.
    fn deferred_by_refusal(&self) -> bool {
        self.deferred
            .as_deref()
            .is_some_and(|reason| reason.ends_with(crate::agent_service::LLM_DISABLED_CODE))
    }

    /// Whether everything that thins this service's index is what a limit
    /// refused. Such a service is still pending, and still held back when it
    /// has an index, but it does not fail a CI run: hitting a limit never
    /// fails a scan (carrick-cloud#401).
    pub fn only_refused(&self) -> bool {
        self.deferred_by_refusal() && self.losses.files == 0 && self.retry_error.is_none()
    }

    /// Whether another try in this run could change anything. A budget that
    /// refused the model will refuse it again a few minutes later, and a file
    /// whose answer the cloud called final gets that answer again
    /// (carrick#1897). So does an intent a limit refused (carrick#2558): a
    /// service that owes only those is not analysed a second time.
    pub fn worth_retrying(&self) -> bool {
        if self.is_empty() || self.deferred_by_refusal() {
            return false;
        }
        self.deferred.is_some()
            || self.retry_error.is_some()
            || self.losses.files > self.losses.final_files
            || self.losses.intents > self.losses.refused_intents
    }

    /// The line the run logs for a service it does not ask again because a
    /// limit refused what it owes, or `None` when that is not why. Read
    /// beside [`Self::worth_retrying`] being false.
    pub fn not_retried_for_refusal_line(&self, label: &str) -> Option<String> {
        if self.worth_retrying() || self.losses.refused_intents == 0 {
            return None;
        }
        Some(format!(
            "Not retrying {label}: a usage limit refused its {} function description(s) and \
             would refuse them again in this run.",
            self.losses.refused_intents
        ))
    }

    /// Whether all this service owes is files whose answer the cloud called
    /// final ([`ServiceLosses::final_files`]). They are still missing from its
    /// index, but no re-run can mend them, so the service is complete
    /// ([`Self::thins_the_index`]) and nothing asks for them again.
    pub fn owes_only_final_files(&self) -> bool {
        self.deferred.is_none()
            && self.retry_error.is_none()
            && self.losses.intents == 0
            && self.losses.files > 0
            && self.losses.files == self.losses.final_files
    }

    /// What of this the model refused for capacity
    /// ([`crate::agent_service::CAPACITY_REFUSAL_CODE`]), which is what a wait
    /// before the retry is for: a deferral that ended on one, a file, or an
    /// intent. `None` when it refused nothing here, whatever else is owed. A
    /// request the gateway cut is owed too, and its answer is either in the
    /// cloud already or still being computed there; neither is nearer for
    /// three idle minutes.
    ///
    /// Not the refusal [`Self::only_refused`] reads: that one is a limit of
    /// the cloud's saying no (`llm_disabled`), which no wait in this run
    /// changes and which is never retried.
    pub fn refused_for_capacity(&self) -> Option<RefusedForCapacity> {
        let deferred = self
            .deferred
            .as_deref()
            .is_some_and(|reason| reason.ends_with(crate::agent_service::CAPACITY_REFUSAL_CODE));
        if deferred || self.losses.capacity_files > 0 {
            Some(RefusedForCapacity::Thinning)
        } else if self.losses.capacity_intents > 0 {
            Some(RefusedForCapacity::Intents)
        } else {
            None
        }
    }

    /// The parenthesis the summary puts after the service's name.
    pub fn describe(&self) -> String {
        let mut parts = Vec::new();
        if let Some(reason) = &self.deferred {
            parts.push(reason.clone());
        }
        let owed_files = self.losses.files.saturating_sub(self.losses.final_files);
        if owed_files > 0 {
            parts.push(format!("{owed_files} file(s) not analysed"));
        }
        if self.losses.final_files > 0 {
            parts.push(format!(
                "{} file(s) Carrick cannot analyse",
                self.losses.final_files
            ));
        }
        if self.losses.intents > 0 {
            parts.push(format!(
                "{} function description(s) missing",
                self.losses.intents
            ));
        }
        if let Some(error) = &self.retry_error {
            parts.push(format!("retry failed: {error}"));
        }
        parts.join("; ")
    }
}

/// Whether a service that still owes `owed` is kept out of this run's upload.
///
/// - Nothing owed that thins the index: it lands.
/// - Its retry failed for a reason of its own: held back, because what the
///   run holds for it is from before a failure nobody classified.
/// - Deferred: its files were never sent, so no unanalysed-file list describes
///   the gap. It lands only when there is no index to thin (`has_index`
///   false).
/// - Files the analyzer did not answer for: only files a re-run can mend
///   count (`files - final_files`); a file whose answer is final is missing
///   from the index either way, so holding the service back gains nothing.
///   It lands when the cloud decides
///   with the service's own list (a laptop first index of the service,
///   `laptop && !has_index`). CI never sends the list, so CI holds it back.
///
/// `allow_partial` (`CARRICK_ALLOW_PARTIAL_ANALYSIS`) lands everything but a
/// failed retry.
///
/// A service whose types the run lost, rather than model work, is decided by
/// [`holds_back_for_types`].
pub fn holds_back(owed: &OwedWork, has_index: bool, laptop: bool, allow_partial: bool) -> bool {
    if owed.retry_error.is_some() {
        return true;
    }
    if allow_partial {
        return false;
    }
    if owed.deferred.is_some() {
        return has_index;
    }
    let mendable = owed.losses.files.saturating_sub(owed.losses.final_files);
    mendable > 0 && (has_index || !laptop)
}

/// The stages of `types_degraded` at which a typed stored index is kept.
const HELD_STAGES: [&str; 2] = ["resolve", "capture"];

/// Whether a service whose types this run lost is kept out of its upload, so
/// its stored index keeps them (carrick#3992). The model-loss rule above,
/// for the compiler engine: an index stale but typed, and true for its
/// commit, stands rather than one current but typeless.
///
/// Held when every one of these holds:
/// - `lost` is a loss at type resolution (`resolve`) or at the capture
///   (`capture`, carrick#4145): both are the engine dying (or timing out)
///   in a service it had started on, and both leave a typeless blob. The
///   stages left are `spawn` and `init`: a machine with no engine loses
///   every service there, and holding them all would freeze it (carrick#4145).
/// - `memory_death` (the service's first, if it died of memory) is one that
///   would stop a runner run ([`TypeMemoryDeath::stops_the_run`]). A death
///   under a cap below the run's is not held: the cap came from the stored
///   peak, so keeping that generation would start the next scan at the same
///   cap (carrick#3084). A death of no recorded memory (a crash) is held.
/// - `stored`, the generation the index serves, has types to keep:
///   `types_degraded` none and a non-empty `type_manifest`. A first index,
///   or one that already lost its types, lands.
/// - `allow_missing_types` (`CARRICK_ALLOW_MISSING_TYPES`) is off.
///
/// The service owes no model work, so this never goes through [`OwedWork`]:
/// a retry in the same run would die again, and the pending text would be
/// false.
pub fn holds_back_for_types(
    lost: Option<&TypeDegradation>,
    memory_death: Option<&TypeMemoryDeath>,
    run_cap_mb: Option<u64>,
    stored: Option<&CloudRepoData>,
    allow_missing_types: bool,
) -> bool {
    if allow_missing_types || lost.is_none_or(|lost| !HELD_STAGES.contains(&lost.stage.as_str())) {
        return false;
    }
    if memory_death.is_some_and(|death| !death.stops_the_run(run_cap_mb)) {
        return false;
    }
    stored.is_some_and(|stored| {
        stored.types_degraded.is_none()
            && stored
                .type_manifest
                .as_ref()
                .is_some_and(|manifest| !manifest.is_empty())
    })
}

/// Set to a number of seconds to change how long a run waits before it
/// retries owed work the model refused for capacity. It sets the length of
/// that wait and never adds one: a run that owes nothing of the kind does not
/// wait. Read for tests, which cannot wait minutes; capped at
/// [`MAX_RETRY_DELAY`] so a typo cannot park a scan for a day.
pub const RETRY_DELAY_ENV: &str = "CARRICK_PENDING_RETRY_DELAY_SECS";

/// How long a run waits before its one retry of work the model refused for
/// capacity. Minutes, because that is a shared model quota that refills on
/// that scale, and the calls themselves already waited up to ten.
const DEFAULT_RETRY_DELAY: Duration = Duration::from_secs(180);
/// The wait when the only work the model refused is function descriptions:
/// they thin no index, and a CI job should not idle three minutes for a
/// sentence.
const INTENTS_ONLY_RETRY_DELAY: Duration = Duration::from_secs(30);
const MAX_RETRY_DELAY: Duration = Duration::from_secs(900);

/// The owed work a model refused for capacity, by what its absence costs.
/// Ordered, so the most a set of services was refused is its `max`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum RefusedForCapacity {
    /// Function descriptions only.
    Intents,
    /// A file, or a service's model stages: the index is thinner without it.
    Thinning,
}

/// The wait before the retry, given the most the model refused any service
/// being retried ([`OwedWork::refused_for_capacity`]). Nothing refused is no
/// wait at all, whatever [`RETRY_DELAY_ENV`] says (carrick#1896): on one large
/// first index the run idled three minutes before asking again for eight
/// files, six of which a gateway cut had ended and four of which the cloud
/// already held the answer to.
pub fn retry_delay(refused: Option<RefusedForCapacity>) -> Duration {
    retry_delay_from(std::env::var(RETRY_DELAY_ENV).ok().as_deref(), refused)
}

fn retry_delay_from(value: Option<&str>, refused: Option<RefusedForCapacity>) -> Duration {
    let default = match refused {
        None => return Duration::ZERO,
        Some(RefusedForCapacity::Thinning) => DEFAULT_RETRY_DELAY,
        Some(RefusedForCapacity::Intents) => INTENTS_ONLY_RETRY_DELAY,
    };
    value
        .and_then(|v| v.trim().parse::<u64>().ok())
        .map(Duration::from_secs)
        .unwrap_or(default)
        .min(MAX_RETRY_DELAY)
}

/// The line the run's log gets as the retry starts: how many services, how
/// long it waits first, and why. Written because the wait was once a constant
/// and is now a decision, and a log that does not state a decision leaves the
/// next reader to infer it.
pub fn retry_wait_line(
    services: usize,
    delay: Duration,
    refused: Option<RefusedForCapacity>,
) -> String {
    let what = match refused {
        None => {
            return format!(
                "Retrying {services} service(s) now: nothing they owe was refused for capacity, \
                 so there is nothing to wait for"
            );
        }
        Some(RefusedForCapacity::Thinning) => "a file or a service's setup",
        Some(RefusedForCapacity::Intents) => "function descriptions and nothing else",
    };
    format!(
        "Retrying {services} service(s) in {}s: the model refused {what} for capacity",
        delay.as_secs()
    )
}

/// Sleep `delay` as the run's in-run retry wait: charged to the run's retry
/// budget, and saying how long is left at the start and about once a minute,
/// so a run parked here never reads as a dead one.
pub async fn wait_with_progress(delay: Duration, mut progress: impl FnMut(Duration)) {
    const TICK: Duration = Duration::from_secs(60);
    let mut left = delay;
    progress(left);
    while !left.is_zero() {
        let step = left.min(TICK);
        crate::retry_budget::wait(step).await;
        left -= step;
        if !left.is_zero() {
            progress(left);
        }
    }
}

/// The closing lines of a run that still owes work: which services are
/// complete, which are pending and why, and what re-running does.
///
/// `laptop` picks the sentence about what to run: `carrick index` is the
/// command on a laptop, and the next push is what re-scans in CI.
///
/// A file whose answer the cloud called final is not something a re-run
/// finishes, so the advice to re-run covers the rest of what is pending and
/// is left out when there is no rest; such files get the sentence that says
/// what a re-run does for them (carrick#1897).
pub fn pending_summary(
    complete: &[String],
    pending: &[(String, OwedWork)],
    laptop: bool,
) -> String {
    // A service whose only owed work is final files is complete: a re-run
    // cannot mend it (carrick#2488). It is listed with what it lost.
    let (final_only, pending): (Vec<_>, Vec<_>) = pending
        .iter()
        .partition(|(_, owed)| owed.owes_only_final_files());
    let complete_items: Vec<String> = complete
        .iter()
        .cloned()
        .chain(
            final_only
                .iter()
                .map(|(service, owed)| format!("{service} ({})", owed.describe())),
        )
        .collect();
    let complete_line = if complete_items.is_empty() {
        "Complete: none.".to_string()
    } else {
        format!("Complete: {}.", complete_items.join(", "))
    };
    let pending_line = pending
        .iter()
        .map(|(service, owed)| format!("{service} ({})", owed.describe()))
        .collect::<Vec<_>>()
        .join(", ");
    let final_files: usize = final_only
        .iter()
        .chain(pending.iter())
        .map(|(_, owed)| owed.losses.final_files)
        .sum();
    let a_rerun_finishes_some = !pending.is_empty();
    let what = if final_files > 0 { "the rest" } else { "them" };
    let rerun = a_rerun_finishes_some.then(|| {
        if laptop {
            format!(
                "Re-run `carrick index` to finish {what}: it asks the model only for the pending \
                 work and replays everything else from cache."
            )
        } else {
            "The next scan asks the model only for the pending work and replays everything else \
             from cache."
                .to_string()
        }
    });
    let closing: Vec<String> = [
        rerun,
        crate::scan_health::final_answer_sentence(final_files),
    ]
    .into_iter()
    .flatten()
    .collect();
    let pending_part = if pending.is_empty() {
        String::new()
    } else {
        format!(" Pending model analysis: {pending_line}.")
    };
    format!("{complete_line}{pending_part} {}", closing.join(" "))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What the model refused for capacity waits minutes, or half a minute
    /// when it is only function descriptions, unless told otherwise and never
    /// unbounded.
    #[test]
    fn the_retry_waits_minutes_unless_told_otherwise_and_never_unbounded() {
        let thinning = Some(RefusedForCapacity::Thinning);
        let intents = Some(RefusedForCapacity::Intents);
        assert_eq!(retry_delay_from(None, thinning), Duration::from_secs(180));
        assert_eq!(retry_delay_from(None, intents), Duration::from_secs(30));
        assert_eq!(retry_delay_from(Some("0"), thinning), Duration::ZERO);
        assert_eq!(
            retry_delay_from(Some("nonsense"), thinning),
            Duration::from_secs(180)
        );
        assert_eq!(retry_delay_from(Some("86400"), thinning), MAX_RETRY_DELAY);
    }

    /// carrick#1896: with nothing refused for capacity there is nothing a wait
    /// mends, so the retry starts at once, and no setting makes it wait.
    #[test]
    fn the_retry_does_not_wait_when_nothing_owed_was_refused_for_capacity() {
        assert_eq!(retry_delay_from(None, None), Duration::ZERO);
        assert_eq!(retry_delay_from(Some("600"), None), Duration::ZERO);
    }

    fn lost(files: usize, capacity_files: usize) -> OwedWork {
        OwedWork {
            losses: ServiceLosses {
                files,
                capacity_files,
                ..ServiceLosses::default()
            },
            ..OwedWork::default()
        }
    }

    fn deferred_on(code: &str) -> OwedWork {
        OwedWork {
            deferred: Some(format!("framework detection: {code}")),
            ..OwedWork::default()
        }
    }

    /// What decides the wait is why each thing is owed, not how much is. The
    /// shape is the one large first index the rule was written from: eight
    /// files owed by four services, six ended by a gateway cut and two by the
    /// model refusing. Those two make the run wait; once a refusal no longer
    /// ends a file, the same eight owe no wait at all.
    #[test]
    fn only_a_capacity_refusal_among_the_owed_work_makes_the_retry_wait() {
        let cut = [lost(1, 0), lost(5, 0), lost(1, 0), lost(1, 0)];
        let most = |owed: &[OwedWork]| owed.iter().filter_map(OwedWork::refused_for_capacity).max();
        assert_eq!(most(&cut), None);
        assert_eq!(retry_delay_from(None, most(&cut)), Duration::ZERO);

        let as_logged = [lost(1, 0), lost(5, 1), lost(1, 1), lost(1, 0)];
        assert_eq!(most(&as_logged), Some(RefusedForCapacity::Thinning));
        assert_eq!(
            retry_delay_from(None, most(&as_logged)),
            Duration::from_secs(180)
        );

        // A deferral is read by the code it ended on: the model refusing
        // waits, and anything else that deferred a service does not.
        assert_eq!(
            deferred_on(crate::agent_service::CAPACITY_REFUSAL_CODE).refused_for_capacity(),
            Some(RefusedForCapacity::Thinning)
        );
        assert_eq!(deferred_on("gateway_error").refused_for_capacity(), None);
        assert_eq!(
            deferred_on("unparseable_response").refused_for_capacity(),
            None
        );

        // Intents the model refused wait the short wait, and only when nothing
        // that thins an index was refused beside them.
        let intents = OwedWork {
            losses: ServiceLosses {
                intents: 4,
                capacity_intents: 1,
                ..ServiceLosses::default()
            },
            ..OwedWork::default()
        };
        assert_eq!(
            intents.refused_for_capacity(),
            Some(RefusedForCapacity::Intents)
        );
        assert_eq!(
            most(&[intents.clone(), lost(2, 0)]),
            Some(RefusedForCapacity::Intents),
            "a cut file beside refused intents does not lengthen the wait"
        );
        assert_eq!(
            most(&[intents, lost(2, 1)]),
            Some(RefusedForCapacity::Thinning)
        );
        // An intent that came back empty is owed and was not refused.
        let discarded = OwedWork {
            losses: ServiceLosses {
                intents: 3,
                ..ServiceLosses::default()
            },
            ..OwedWork::default()
        };
        assert!(discarded.worth_retrying());
        assert_eq!(discarded.refused_for_capacity(), None);
    }

    /// carrick#1909: a route that has stopped answering refuses one of a
    /// service's files and the rest are not sent. Every one of them is owed
    /// for capacity (`scan_health` counts both kinds as such) and none is a
    /// final answer, so the service is retried in the run after the wait a
    /// refusal gets, and when that changes nothing it is pending, with the
    /// advice to re-run, which can finish it.
    #[test]
    fn files_left_by_a_silent_route_are_retried_and_then_pending_with_a_rerun() {
        for left in [
            crate::agent_service::AgentCallError::from_cloud(
                crate::agent_service::CAPACITY_REFUSAL_CODE,
                "model busy",
                true,
            ),
            crate::agent_service::not_asked("/analyze-file"),
        ] {
            let reason = crate::scan_health::analysis_failure_reason(&left);
            assert!(!reason.is_final, "{left}");
            assert!(crate::agent_service::is_capacity_code(&reason.code));
        }

        let owed = lost(60, 60);
        assert!(owed.worth_retrying());
        assert!(owed.thins_the_index());
        assert!(!owed.owes_only_final_files(), "a refusal was read as final");
        assert_eq!(
            owed.refused_for_capacity(),
            Some(RefusedForCapacity::Thinning)
        );
        assert_eq!(
            retry_delay_from(None, owed.refused_for_capacity()),
            DEFAULT_RETRY_DELAY
        );

        let pending = [("api".to_string(), owed)];
        assert_eq!(
            pending_summary(&[], &pending, true),
            "Complete: none. Pending model analysis: api (60 file(s) not analysed). Re-run \
             `carrick index` to finish them: it asks the model only for the pending work and \
             replays everything else from cache."
        );
        assert_eq!(
            pending_summary(&[], &pending, false),
            "Complete: none. Pending model analysis: api (60 file(s) not analysed). The next \
             scan asks the model only for the pending work and replays everything else from \
             cache."
        );
    }

    /// The log says what was decided and why, in a line short enough to read.
    #[test]
    fn the_retry_line_says_how_long_it_waits_and_why() {
        let now = retry_wait_line(4, Duration::ZERO, None);
        assert_eq!(
            now,
            "Retrying 4 service(s) now: nothing they owe was refused for capacity, so there is \
             nothing to wait for"
        );
        let waiting = retry_wait_line(
            2,
            Duration::from_secs(180),
            Some(RefusedForCapacity::Thinning),
        );
        assert_eq!(
            waiting,
            "Retrying 2 service(s) in 180s: the model refused a file or a service's setup for \
             capacity"
        );
        let intents = retry_wait_line(
            1,
            Duration::from_secs(30),
            Some(RefusedForCapacity::Intents),
        );
        assert_eq!(
            intents,
            "Retrying 1 service(s) in 30s: the model refused function descriptions and nothing \
             else for capacity"
        );
        for line in [now, waiting, intents] {
            assert!(line.split_whitespace().count() <= 20, "{line}");
        }
    }

    #[test]
    fn a_service_is_held_back_only_when_it_would_thin_an_index_that_exists() {
        let deferred = OwedWork {
            deferred: Some("framework detection: model_error".to_string()),
            ..OwedWork::default()
        };
        let lost = lost(2, 0);
        let intents_only = OwedWork {
            losses: ServiceLosses {
                intents: 4,
                ..ServiceLosses::default()
            },
            ..OwedWork::default()
        };
        // First index: facts-only beats nothing, on either path.
        assert!(!holds_back(&deferred, false, true, false));
        assert!(!holds_back(&deferred, false, false, false));
        // An index exists: stale, not thinner.
        assert!(holds_back(&deferred, true, true, false));
        // Lost files: the laptop's first index lets the cloud decide with the
        // list; CI never sends one.
        assert!(!holds_back(&lost, false, true, false));
        assert!(holds_back(&lost, false, false, false));
        assert!(holds_back(&lost, true, true, false));
        // The operator's opt-out, and the one case it does not cover.
        assert!(!holds_back(&lost, true, false, true));
        let failed_retry = OwedWork {
            retry_error: Some("io".to_string()),
            ..OwedWork::default()
        };
        assert!(holds_back(&failed_retry, false, true, true));
        // A missing intent never held an index back.
        assert!(!holds_back(&intents_only, true, false, false));
        assert!(!holds_back(&OwedWork::default(), true, false, false));
    }

    /// A stored generation, with a type manifest of `entries` rows and, when
    /// `degraded`, types already lost at resolution.
    fn stored(entries: usize, degraded: bool) -> CloudRepoData {
        let row = serde_json::json!({
            "protocol": "http", "method": "GET", "path": "/status",
            "role": "producer", "type_kind": "response", "type_alias": "Status",
            "file_path": "src/server.ts", "line_number": 5,
            "is_explicit": false, "type_state": "implicit",
            "evidence": {
                "file_path": "src/server.ts", "line_number": 5, "infer_kind": "response_body",
                "is_explicit": false, "type_state": "implicit"
            }
        });
        let manifest = vec![row; entries];
        let mut data: CloudRepoData = serde_json::from_value(serde_json::json!({
            "repo_name": "monorepo",
            "service_name": "beta",
            "endpoints": [], "calls": [], "mounts": [], "apps": {}, "imported_handlers": [],
            "function_definitions": {},
            "last_updated": "2026-11-13T00:00:00Z",
            "commit_hash": "1d263e2",
            "type_manifest": manifest,
        }))
        .expect("a stored service deserializes");
        if degraded {
            data.types_degraded = Some(lost_at("resolve"));
        }
        data
    }

    fn lost_at(stage: &str) -> TypeDegradation {
        TypeDegradation {
            stage: stage.to_string(),
            detail: "the compiler engine could not read types".to_string(),
        }
    }

    /// A memory death in beta's analysis, alone unless `beside`, under
    /// `heap_cap_mb`.
    fn memory_death(heap_cap_mb: Option<u64>, beside: bool) -> TypeMemoryDeath {
        TypeMemoryDeath {
            service: Some("beta".to_string()),
            stage: crate::scan_stage::Stage::TypeCapture,
            kind: crate::services::type_sidecar::MemoryDeath::HeapLimit,
            heap_cap_mb,
            in_analysis: true,
            beside,
        }
    }

    #[test]
    fn a_service_is_held_for_its_types_only_when_a_stored_index_has_them() {
        let typed = stored(1, false);
        let resolve = lost_at("resolve");
        fn held(
            lost: Option<&TypeDegradation>,
            death: Option<&TypeMemoryDeath>,
            stored: Option<&CloudRepoData>,
            allow: bool,
        ) -> bool {
            holds_back_for_types(lost, death, Some(4096), stored, allow)
        }
        // The case: types lost at resolution, a typed index stored.
        assert!(held(Some(&resolve), None, Some(&typed), false));
        // Lost at the capture is held too (carrick#4145).
        assert!(held(Some(&lost_at("capture")), None, Some(&typed), false));
        // Nothing lost, or lost at a stage with no engine to blame: it lands.
        assert!(!held(None, None, Some(&typed), false));
        for stage in ["spawn", "init"] {
            assert!(
                !held(Some(&lost_at(stage)), None, Some(&typed), false),
                "{stage}"
            );
        }
        // Nothing to protect: a first index, an empty manifest, no manifest,
        // a stored index that already lost its types.
        assert!(!held(Some(&resolve), None, None, false));
        assert!(!held(Some(&resolve), None, Some(&stored(0, false)), false));
        let mut no_manifest = stored(1, false);
        no_manifest.type_manifest = None;
        assert!(!held(Some(&resolve), None, Some(&no_manifest), false));
        assert!(!held(Some(&resolve), None, Some(&stored(1, true)), false));
        // The opt-out.
        assert!(!held(Some(&resolve), None, Some(&typed), true));
        // A memory death that would stop a runner run: alone at the run's cap.
        let at_run_cap = memory_death(Some(4096), false);
        assert!(held(Some(&resolve), Some(&at_run_cap), Some(&typed), false));
        // One that would not (carrick#3084): under a stored-peak cap below the
        // run's, or beside another service.
        let below = memory_death(Some(1024), false);
        assert!(!held(Some(&resolve), Some(&below), Some(&typed), false));
        let beside = memory_death(Some(4096), true);
        assert!(!held(Some(&resolve), Some(&beside), Some(&typed), false));
    }

    #[test]
    fn a_missing_intent_is_owed_work_but_does_not_thin_the_index() {
        let owed = OwedWork {
            losses: ServiceLosses {
                intents: 3,
                ..ServiceLosses::default()
            },
            ..OwedWork::default()
        };
        assert!(!owed.is_empty());
        assert!(!owed.thins_the_index());
        assert!(owed.worth_retrying());
    }

    #[test]
    fn a_budget_refusal_is_pending_but_not_retried_in_the_same_run() {
        let owed = OwedWork {
            deferred: Some(format!(
                "framework detection: {}",
                crate::agent_service::LLM_DISABLED_CODE
            )),
            ..OwedWork::default()
        };
        assert!(owed.thins_the_index());
        assert!(!owed.worth_retrying());
        // Pending, and it fails no run.
        assert!(owed.only_refused());
        // A deferral the model did not answer is not a refusal, and a refused
        // service that also lost a file owes a loss as well.
        let unanswered = OwedWork {
            deferred: Some("framework detection: model_error".to_string()),
            ..OwedWork::default()
        };
        assert!(!unanswered.only_refused());
        let refused_and_lost = OwedWork {
            losses: ServiceLosses {
                files: 1,
                ..ServiceLosses::default()
            },
            ..owed.clone()
        };
        assert!(!refused_and_lost.only_refused());
        assert!(!OwedWork::default().only_refused());
    }

    #[test]
    fn a_guidance_failure_keeps_the_detection_and_analyses_with_the_stand_ins() {
        let error =
            crate::agent_service::AgentCallError::from_cloud("model_error", "overloaded", true);
        let detection = DetectionResult {
            frameworks: vec!["express".to_string()],
            ..DetectionResult::default()
        };
        let setup = ModelSetup::guidance_deferred(detection.clone(), None, &error);
        assert_eq!(
            setup.deferred.as_deref(),
            Some("framework guidance: model_error")
        );
        // Analysed with the stand-ins, like any deferred service.
        assert!(setup.detection.frameworks.is_empty());

        // What it caches is asserted end to end in
        // `tests/scan_durability_test.rs`, which reads the uploaded payload.
        assert_eq!(
            setup
                .kept
                .as_ref()
                .map(|kept| kept.detection.frameworks.clone()),
            Some(detection.frameworks)
        );
        assert!(
            ModelSetup::deferred("framework detection", &error)
                .kept
                .is_none()
        );
    }

    #[tokio::test(start_paused = true)]
    async fn the_retry_wait_says_what_is_left_about_once_a_minute_and_charges_the_budget() {
        let _serial = crate::retry_budget::tests::SERIAL.lock().await;
        crate::retry_budget::reset();
        let mut said = Vec::new();
        wait_with_progress(Duration::from_secs(150), |left| said.push(left.as_secs())).await;
        assert_eq!(said, [150, 90, 30]);
        assert_eq!(crate::retry_budget::spent(), Duration::from_secs(150));

        said.clear();
        wait_with_progress(Duration::ZERO, |left| said.push(left.as_secs())).await;
        assert_eq!(said, [0]);
        crate::retry_budget::reset();
    }

    /// What the blob then caches is asserted end to end in
    /// `tests/scan_durability_test.rs`, which reads the uploaded payload.
    #[test]
    fn a_deferred_setup_names_the_stage_and_the_cloud_code() {
        let error =
            crate::agent_service::AgentCallError::from_cloud("model_error", "overloaded", true);
        let setup = ModelSetup::deferred("framework detection", &error);
        assert_eq!(
            setup.deferred.as_deref(),
            Some("framework detection: model_error")
        );
        assert!(setup.extraction_config.is_none());
    }

    #[test]
    fn the_summary_names_both_halves_and_what_rerunning_does() {
        let owed = OwedWork {
            deferred: Some("framework detection: model_error".to_string()),
            ..OwedWork::default()
        };
        let line = pending_summary(
            &["api".to_string(), "worker".to_string()],
            &[("billing".to_string(), owed)],
            true,
        );
        assert!(line.contains("Complete: api, worker."), "{line}");
        assert!(
            line.contains("Pending model analysis: billing (framework detection: model_error)"),
            "{line}"
        );
        assert!(line.contains("carrick index"), "{line}");
        assert!(line.contains("only for the pending work"), "{line}");
    }

    /// `files` lost files, `final_files` of them on an answer the cloud
    /// called final.
    fn lost_with_final(files: usize, final_files: usize) -> OwedWork {
        OwedWork {
            losses: ServiceLosses {
                files,
                final_files,
                ..ServiceLosses::default()
            },
            ..OwedWork::default()
        }
    }

    /// carrick#1897: a service that owes only files whose answer is final is
    /// not retried, because asking again gets that answer again, and it does
    /// not thin the index in the sense a re-run could mend (carrick#2488):
    /// it is complete, its files still named in the summary. One thing
    /// another ask may mend beside them, and the service is pending and
    /// retried as it always was.
    #[test]
    fn a_service_that_owes_only_final_files_is_complete_and_not_retried() {
        let only_final = lost_with_final(2, 2);
        assert!(!only_final.is_empty());
        assert!(!only_final.worth_retrying());
        // Complete: a re-run cannot mend it (carrick#2488).
        assert!(!only_final.thins_the_index());
        assert!(!only_final.only_refused());
        assert_eq!(only_final.refused_for_capacity(), None);
        assert!(!holds_back(&only_final, true, true, false));
        assert!(!holds_back(&only_final, false, false, false));
        assert!(!holds_back(&only_final, false, true, false));

        assert!(lost_with_final(2, 1).thins_the_index());
        assert!(lost_with_final(2, 1).worth_retrying());
        assert!(lost_with_final(2, 0).worth_retrying());
        let with_intents = OwedWork {
            losses: ServiceLosses {
                files: 1,
                final_files: 1,
                intents: 3,
                ..ServiceLosses::default()
            },
            ..OwedWork::default()
        };
        assert!(with_intents.worth_retrying());
        let deferred = OwedWork {
            deferred: Some("framework guidance: model_error".to_string()),
            ..lost_with_final(1, 1)
        };
        assert!(deferred.worth_retrying());
    }

    /// carrick#2558: a service whose missing intents a limit refused
    /// (`llm_disabled`, `retriable: false`) is not analysed again in the run,
    /// and says so in one line. Anything else owed beside them is retried as
    /// it always was.
    #[test]
    fn a_service_that_owes_only_refused_intents_is_not_retried() {
        let refused = |intents: usize, refused_intents: usize| OwedWork {
            losses: ServiceLosses {
                intents,
                refused_intents,
                ..ServiceLosses::default()
            },
            ..OwedWork::default()
        };
        let only_refused = refused(50, 50);
        assert!(!only_refused.worth_retrying());
        assert!(!only_refused.thins_the_index());
        assert_eq!(
            only_refused.not_retried_for_refusal_line("api").as_deref(),
            Some(
                "Not retrying api: a usage limit refused its 50 function description(s) and \
                 would refuse them again in this run."
            )
        );

        // An intent the model did not answer for is still asked again.
        assert!(refused(50, 49).worth_retrying());
        assert_eq!(refused(50, 49).not_retried_for_refusal_line("api"), None);
        // So is a file a re-run can mend.
        let with_a_file = OwedWork {
            losses: ServiceLosses {
                files: 1,
                ..refused(3, 3).losses
            },
            ..OwedWork::default()
        };
        assert!(with_a_file.worth_retrying());
        // Nothing refused, nothing to say.
        assert_eq!(
            lost_with_final(2, 2).not_retried_for_refusal_line("api"),
            None
        );
    }

    /// A service whose only losses are final lands in CI with an index; one
    /// final loss beside a loss a re-run can mend is still held back.
    #[test]
    fn only_losses_a_rerun_can_mend_hold_a_service_back() {
        assert!(!holds_back(&lost_with_final(1, 1), true, false, false));
        assert!(holds_back(&lost_with_final(2, 1), true, false, false));
    }

    const FINAL_ANSWER_FOR_ONE: &str = "The answer for 1 file(s) is final: a re-run gives the \
                                        same result until the file changes or Carrick is updated.";

    /// carrick#1897: the run's closing lines never advise a re-run for a file
    /// whose answer is final. A service that owes nothing else gets no such
    /// advice at all, on a laptop or in CI, and the sentence that stands in
    /// its place says what a re-run does.
    #[test]
    fn the_summary_advises_no_rerun_for_a_file_whose_answer_is_final() {
        let pending = [("billing".to_string(), lost_with_final(1, 1))];
        for laptop in [true, false] {
            assert_eq!(
                pending_summary(&["api".to_string()], &pending, laptop),
                format!(
                    "Complete: api, billing (1 file(s) Carrick cannot analyse). \
                     {FINAL_ANSWER_FOR_ONE}"
                )
            );
        }
    }

    /// carrick#2488: a service whose only owed work is final files is listed
    /// under Complete with its parenthesis, and no pending part is written
    /// when nothing else is pending.
    #[test]
    fn a_final_only_service_is_listed_as_complete_with_its_parenthesis() {
        let owed = [("billing".to_string(), lost_with_final(2, 2))];
        assert_eq!(
            pending_summary(&["api".to_string()], &owed, true),
            "Complete: api, billing (2 file(s) Carrick cannot analyse). The answer for 2 \
             file(s) is final: a re-run gives the same result until the file changes or \
             Carrick is updated."
        );
        let only = pending_summary(&[], &owed, false);
        assert!(only.starts_with("Complete: billing (2 file(s)"), "{only}");
        assert!(!only.contains("Pending model analysis"), "{only}");
    }

    /// A final-only service moves to Complete; a service beside it with work
    /// a re-run can mend stays pending with today's wording.
    #[test]
    fn a_final_only_service_beside_a_mendable_one_moves_and_the_other_stays() {
        let owed = [
            ("billing".to_string(), lost_with_final(1, 1)),
            ("worker".to_string(), lost_with_final(1, 0)),
        ];
        assert_eq!(
            pending_summary(&["api".to_string()], &owed, false),
            format!(
                "Complete: api, billing (1 file(s) Carrick cannot analyse). Pending model \
                 analysis: worker (1 file(s) not analysed). The next scan asks the model only \
                 for the pending work and replays everything else from cache. \
                 {FINAL_ANSWER_FOR_ONE}"
            )
        );
    }

    /// Beside work a re-run does finish, the advice covers that work and the
    /// final file keeps its own sentence. With no final file the lines are
    /// the ones they always were.
    #[test]
    fn the_summary_advises_a_rerun_for_the_rest_beside_a_final_file() {
        let mixed = [
            ("billing".to_string(), lost_with_final(3, 1)),
            ("worker".to_string(), lost_with_final(1, 0)),
        ];
        assert_eq!(
            pending_summary(&[], &mixed, true),
            format!(
                "Complete: none. Pending model analysis: billing (2 file(s) not analysed; 1 \
                 file(s) Carrick cannot analyse), worker (1 file(s) not analysed). Re-run \
                 `carrick index` to finish the rest: it asks the model only for the pending work \
                 and replays everything else from cache. {FINAL_ANSWER_FOR_ONE}"
            )
        );
        assert_eq!(
            pending_summary(&[], &mixed, false),
            format!(
                "Complete: none. Pending model analysis: billing (2 file(s) not analysed; 1 \
                 file(s) Carrick cannot analyse), worker (1 file(s) not analysed). The next \
                 scan asks the model only for the pending work and replays everything else from \
                 cache. {FINAL_ANSWER_FOR_ONE}"
            )
        );

        let owed = [("worker".to_string(), lost_with_final(2, 0))];
        assert_eq!(
            pending_summary(&[], &owed, true),
            "Complete: none. Pending model analysis: worker (2 file(s) not analysed). Re-run \
             `carrick index` to finish them: it asks the model only for the pending work and \
             replays everything else from cache."
        );
        assert_eq!(
            pending_summary(&[], &owed, false),
            "Complete: none. Pending model analysis: worker (2 file(s) not analysed). The next \
             scan asks the model only for the pending work and replays everything else from \
             cache."
        );
    }
}
