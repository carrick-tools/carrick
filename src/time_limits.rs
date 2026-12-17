//! The time limits that ran out during a scan, and what each one cost
//! (carrick#2021).
//!
//! A time limit that runs out does not fail the scan. The work it did not
//! reach comes back with a reason, the scan carries on, and the index is
//! thinner than it looks: a retype that ran out leaves response checks
//! `unverifiable`, a library check that ran out drops a claim. Until this
//! module nothing added those reasons up, so a cut-off was invisible unless
//! somebody read the log. Each limit is counted by kind, in the unit of what
//! it cost, and written to the index with the boundary and to the run log.
//! The retype and library-check counts are also stated in the scan summary
//! and in each service's boundary.
//!
//! The sidecar deadline is counted and never stated (the 2026-10-07 ruling): a
//! reader can do nothing about a type checker that stopped answering, and the
//! line reads as Carrick being flaky. Its count goes to the index field and
//! the run log only, for the health record.
//!
//! Each count reads the reason the limit already leaves on what it cut off:
//!
//! | Limit | Where it is set | The reason it leaves | Counted where |
//! |---|---|---|---|
//! | Retype | the scan's one retype ceiling, `RETYPE_SCAN_CEILING` in `engine/type_compat_v2.rs`, and a request's `RETYPE_BUDGET_MS` in the sidecar's `index.ts` | an abstain saying "the retype check ran out of its N ms budget" (the ceiling's adds "for the whole scan"), on the pair's unresolved reason | [`from_check_outcomes`] |
//! | Library checks | `SEMANTICS_BUDGET_MS` in the sidecar's `index.ts` | a verdict `unchecked` with reason `budget` | the two places a service's library checks are answered |
//! | Sidecar deadline | `OPERATION_TIMEOUT` in `services/type_sidecar.rs` | the operation fails with a timeout and the process is replaced | the sidecar client while a service is analysed; [`from_check_outcomes`] in the cross-service check |
//! | Unwidened reading | a work cap, `UNWIDENED_MAX_READINGS` and `UNWIDENED_MAX_FILES`, with the wall-clock backstop `UNWIDENED_BACKSTOP_MS`, in the sidecar's `type-inferrer.ts` (carrick#2629) | the inference is marked `unwidened_out_of_budget`, and a pair judged incompatible on its widened type is `unverifiable` (carrick#2100) | the definitions pass, per producer response marked |

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::analyzer::PairCheckOutcome;
use crate::services::type_sidecar::SidecarError;

/// A time limit that ran out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TimeLimit {
    /// The retype check's time limit: consumer calls it did not reach.
    Retype,
    /// The library checks' time limit: checks the sidecar answered
    /// `unchecked` with reason `budget`.
    LibraryChecks,
    /// The sidecar went silent for the whole operation deadline: the items
    /// the requests it never answered carried.
    SidecarDeadline,
    /// The unwidened reading's time limit: producer responses it was owed
    /// and did not make (carrick#2100).
    UnwidenedReading,
}

/// What the time limits that ran out cost one service, by kind (carrick#2021).
///
/// On the index as the boundary's `time_limits_run_out`. A kind that did not
/// run out is left off the wire, so a scan where nothing ran out writes `{}`,
/// and a blob without the block at all is from a scanner that did not count.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TimeLimitsRunOut {
    /// Response checks (a consumer call retyped with the producer's response
    /// type) the retype time limit did not reach. Each is `unverifiable`.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub retype: usize,
    /// Client-library and library-claim checks the sidecar did not reach in
    /// its time limit. Each claim is dropped for this scan.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub library_checks: usize,
    /// Items carried by sidecar requests that went the whole operation
    /// deadline without an answer or a sign of life: type readings, captured
    /// types, response checks, library checks. A timed-out request is not
    /// asked again, so none of them was answered. On the index and in the run
    /// log only: [`TimeLimitsRunOut::lines`] states no line for it.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub sidecar_deadline: usize,
    /// Producer responses whose unwidened reading (the handler's literals
    /// kept, carrick#1516) the sidecar ran out of time to make. A pair the
    /// check finds incompatible on such a response's widened type is
    /// `unverifiable` (carrick#2100). On the index and in the run log only,
    /// like `sidecar_deadline`.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub unwidened_reading: usize,
}

fn is_zero(count: &usize) -> bool {
    *count == 0
}

impl TimeLimitsRunOut {
    /// Count `cost` more against `limit`.
    pub fn add(&mut self, limit: TimeLimit, cost: usize) {
        let count = match limit {
            TimeLimit::Retype => &mut self.retype,
            TimeLimit::LibraryChecks => &mut self.library_checks,
            TimeLimit::SidecarDeadline => &mut self.sidecar_deadline,
            TimeLimit::UnwidenedReading => &mut self.unwidened_reading,
        };
        *count += cost;
    }

    /// Add every count of `other` to this one.
    pub fn merge(&mut self, other: &TimeLimitsRunOut) {
        self.add(TimeLimit::Retype, other.retype);
        self.add(TimeLimit::LibraryChecks, other.library_checks);
        self.add(TimeLimit::SidecarDeadline, other.sidecar_deadline);
        self.add(TimeLimit::UnwidenedReading, other.unwidened_reading);
    }

    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    /// One line per stated limit that ran out, naming what it skipped and
    /// why, and nothing for a limit that did not. The scan summary prints the
    /// run's total; each service's boundary prints its own. The sidecar
    /// deadline and the unwidened reading have no line (see the module
    /// header).
    pub fn lines(&self) -> Vec<String> {
        [
            (
                self.retype,
                "response check",
                "not reached: retype time limit",
            ),
            (
                self.library_checks,
                "library check",
                "not reached: library check time limit",
            ),
        ]
        .into_iter()
        .filter(|(count, _, _)| *count > 0)
        .map(|(count, noun, why)| format!("{} {why}", crate::scan_timing::plural(count, noun)))
        .collect()
    }
}

/// Record the run's total: every kind on the run log, in the index's
/// spelling, and the stated ones as warnings, CI annotations and the
/// indexer's pending line. Nothing when no limit ran out.
pub fn report(total: &TimeLimitsRunOut) {
    if total.is_empty() {
        return;
    }
    // Debug, so the run log keeps it and the terminal does not show it.
    tracing::debug!(
        "time limits run out: {}",
        serde_json::to_string(total).unwrap_or_default()
    );
    // Crossed to the indexer as well, which shows a scan's own output only
    // when it fails, so a laptop index states the cut-off in its summary.
    for line in total.lines() {
        tracing::warn!("{line}");
        crate::logging::annotate(crate::logging::Annotation::Warning, &line);
        crate::progress::report_pending(&line);
    }
}

/// The words both retype limits use for an item they did not reach: the
/// scan's ceiling for a request it did not send (`retype_service`), and the
/// sidecar's for an item inside a request it did not get to (`retype.ts`).
/// Each continues with the limit in milliseconds and `ms budget`.
const RETYPE_RAN_OUT: &str = "the retype check ran out of its ";

/// What the time limits cost each consumer service in the cross-service type
/// check, read off the check's outcomes. Keyed by the consumer's service id
/// (`service_name ?? repo_name`), the service whose blob stores the verdict.
///
/// Read off the outcomes rather than counted where the check runs, because
/// the outcome is where every cut-off ends up: a retype item a limit did not
/// reach, and a pair whose request the sidecar never answered, both leave the
/// pair unresolved with the reason appended. A pair is counted once per kind
/// whose reason it carries.
pub fn from_check_outcomes(outcomes: &[PairCheckOutcome]) -> BTreeMap<String, TimeLimitsRunOut> {
    let silent = SidecarError::Timeout.to_string();
    let mut by_consumer: BTreeMap<String, TimeLimitsRunOut> = BTreeMap::new();
    for outcome in outcomes {
        let Some(reason) = outcome.unresolved_reason.as_deref() else {
            continue;
        };
        let mut cost = TimeLimitsRunOut::default();
        if reason.contains(RETYPE_RAN_OUT) {
            cost.add(TimeLimit::Retype, 1);
        }
        if reason.contains(&silent) {
            cost.add(TimeLimit::SidecarDeadline, 1);
        }
        if !cost.is_empty() {
            by_consumer
                .entry(outcome.consumer_service.clone())
                .or_default()
                .merge(&cost);
        }
    }
    by_consumer
}

/// Fold what the cross-service check's time limits cost into each local
/// service's boundary (keyed by service id), and return the run's total:
/// what the scan summary states. Every boundary comes out counted, `{}` when
/// no limit cost it anything.
pub fn fold_check_outcomes(
    boundaries: &mut [(String, crate::boundary::ServiceBoundary)],
    outcomes: &[PairCheckOutcome],
) -> TimeLimitsRunOut {
    let checked = from_check_outcomes(outcomes);
    let mut total = TimeLimitsRunOut::default();
    for (id, boundary) in boundaries.iter_mut() {
        boundary.fold_time_limits(checked.get(id).unwrap_or(&TimeLimitsRunOut::default()));
        total.merge(&boundary.time_limits_run_out.unwrap_or_default());
    }
    total
}

#[cfg(test)]
mod tests {
    use super::*;

    /// carrick#2100: a reading the unwidened budget did not make is counted
    /// under `unwidened_reading`, merged like every kind, and states no line
    /// for a person to read.
    #[test]
    fn the_unwidened_reading_is_counted_on_the_wire_and_states_no_line() {
        let mut cost = TimeLimitsRunOut::default();
        cost.add(TimeLimit::UnwidenedReading, 2);
        let mut total = TimeLimitsRunOut::default();
        total.merge(&cost);
        total.merge(&cost);
        assert_eq!(
            serde_json::to_string(&total).unwrap(),
            r#"{"unwidened_reading":4}"#
        );
        assert!(total.lines().is_empty());
    }
    use crate::cloud_storage::ManifestTypeKind;
    use crate::services::type_sidecar::VerdictBucket;

    fn outcome(consumer: &str, reason: Option<&str>) -> PairCheckOutcome {
        PairCheckOutcome {
            pair_key: format!("api/Res~{consumer}/Call"),
            pseudo_method: "GET".to_string(),
            identity: "/orders".to_string(),
            consumer_file: "src/client.ts".to_string(),
            consumer_line: 1,
            type_kind: ManifestTypeKind::Response,
            bucket: VerdictBucket::Unverifiable,
            gate: None,
            diagnostic: reason.map(str::to_string),
            producer_alias: "Res".to_string(),
            consumer_alias: "Call".to_string(),
            producer_service: "api".to_string(),
            consumer_service: consumer.to_string(),
            resolved: reason.is_none(),
            unresolved_reason: reason.map(str::to_string),
            notes: Vec::new(),
            consumer_reads: Vec::new(),
            spec_hash: String::new(),
            judged: true,
            producer_surface_hash: None,
            consumer_surface_hash: None,
            left_to_consumer: false,
            decided_by_pr_diff: false,
            judgement: None,
        }
    }

    /// carrick#2021: both retype limits leave the same sentence, the
    /// scanner's for a batch it did not send and the sidecar's for an item it
    /// did not reach, and the retype appends it to the pair's reason. Each
    /// such pair is one response check its consumer did not get. A pair the
    /// sidecar never answered counts against the deadline; a pair left
    /// unresolved for any other reason, or resolved, counts against nothing.
    #[test]
    fn the_check_outcomes_count_each_cut_off_against_its_consumer() {
        let outcomes = vec![
            // What the scanner writes for a batch it did not send.
            outcome(
                "web",
                Some(
                    "retyping the consumer's call did not decide it: the retype check ran out \
                     of its 600000ms budget",
                ),
            ),
            // What the sidecar writes for an item it did not reach, behind
            // the check's own reason.
            outcome(
                "web",
                Some(
                    "the producer's type has `any`; retyping the consumer's call did not decide \
                     it: the retype check ran out of its 412000ms budget",
                ),
            ),
            outcome(
                "admin",
                Some(
                    "retyping the consumer's call did not decide it: the retype check did not \
                     run: Sidecar operation timed out",
                ),
            ),
            outcome(
                "admin",
                Some("type check did not run: Sidecar operation timed out"),
            ),
            outcome(
                "admin",
                Some("retyping the consumer's call did not decide it: no call at the locator"),
            ),
            outcome("web", None),
        ];

        let by_consumer = from_check_outcomes(&outcomes);
        assert_eq!(
            by_consumer,
            BTreeMap::from([
                (
                    "web".to_string(),
                    TimeLimitsRunOut {
                        retype: 2,
                        ..Default::default()
                    }
                ),
                (
                    "admin".to_string(),
                    TimeLimitsRunOut {
                        sidecar_deadline: 2,
                        ..Default::default()
                    }
                ),
            ])
        );
        assert!(from_check_outcomes(&[outcome("web", None)]).is_empty());
    }

    /// The sentence counted above is the one the sidecar writes. A change to
    /// either side's wording that the other does not follow stops the count,
    /// so the sidecar's source is read here.
    #[test]
    fn the_retype_sentence_is_the_sidecars_own() {
        let retype_ts = include_str!("sidecar/src/retype.ts");
        assert!(
            retype_ts.contains(&format!("`{RETYPE_RAN_OUT}${{budgetMs}}ms budget`")),
            "the sidecar's retype no longer says \"{RETYPE_RAN_OUT}<N>ms budget\""
        );
    }

    /// One line per stated limit that ran out, in the scan summary and in
    /// the boundary alike, and nothing when none did. The sidecar deadline is
    /// never a line, alone or beside the others.
    #[test]
    fn each_stated_limit_that_ran_out_is_one_line_naming_what_it_skipped() {
        assert!(TimeLimitsRunOut::default().lines().is_empty());

        let mut deadline_only = TimeLimitsRunOut::default();
        deadline_only.add(TimeLimit::SidecarDeadline, 50);
        assert_eq!(deadline_only.lines(), Vec::<String>::new());

        let mut cost = TimeLimitsRunOut::default();
        cost.add(TimeLimit::Retype, 312);
        cost.add(TimeLimit::LibraryChecks, 1);
        cost.add(TimeLimit::SidecarDeadline, 50);
        assert_eq!(
            cost.lines(),
            vec![
                "312 response checks not reached: retype time limit",
                "1 library check not reached: library check time limit",
            ]
        );
    }

    /// The wire spelling the index carries, and a kind that did not run out
    /// left off it.
    #[test]
    fn a_count_is_written_by_kind_and_a_kind_that_did_not_run_out_is_left_off() {
        let cost = TimeLimitsRunOut {
            retype: 312,
            sidecar_deadline: 50,
            ..Default::default()
        };
        assert_eq!(
            serde_json::to_string(&cost).unwrap(),
            r#"{"retype":312,"sidecar_deadline":50}"#
        );
        assert_eq!(
            serde_json::to_string(&TimeLimitsRunOut::default()).unwrap(),
            "{}"
        );
        let read: TimeLimitsRunOut = serde_json::from_str(r#"{"library_checks":4}"#).unwrap();
        assert_eq!(
            read,
            TimeLimitsRunOut {
                library_checks: 4,
                ..Default::default()
            }
        );
    }
}
