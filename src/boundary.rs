//! What one service's scan could not classify (carrick#705).
//!
//! Every answer the index gives should end with what it is silent about. The
//! scanner already counts most of that while it works — candidates it declined
//! to emit, members a join could not follow, files the analyzer never answered
//! for — and until now it threw the counts away at upload, so a reader of the
//! index could see the rows and never the gap beside them.
//!
//! This module collects those numbers into one struct per service and puts it
//! on the blob. Nothing here re-derives a fact: each field is either a counter
//! the scan already kept ([`ProcessingStats`]) or a read of the rows this blob
//! already carries. A count that would need a new judgement is not here.
//!
//! Two rules the shape enforces:
//!
//! * A number is never mistaken for the whole list. Every count carries its
//!   reasons capped at [`MAX_REASONS`] entries, with the exact total beside
//!   them, so a reader can tell "here are all 12" from "here are 200 of 4,610".
//! * Absence is not zero. The whole block is optional: a blob written by a
//!   scanner that predates it carries no boundary at all, which reads as "this
//!   scan did not state its boundary", not as "this scan had none".

use serde::{Deserialize, Serialize};

use std::collections::{HashMap, HashSet};

use crate::agents::file_analyzer_agent::{EmissionStyle, FileAnalysisResult};
use crate::agents::file_orchestrator::ProcessingStats;
use crate::cloud_storage::{CloudRepoData, ManifestRole, ManifestTypeKind, TypeDegradation};

/// How many reasons a count carries before the list is truncated. The total is
/// kept exactly either way.
pub const MAX_REASONS: usize = 200;

/// A count and, up to [`MAX_REASONS`] of them, what it is a count OF.
///
/// `total` is always the real number. `reasons` is a sample whenever
/// `total > MAX_REASONS`, and `truncated` says which of the two the reader is
/// looking at without having to compare lengths against a constant.
#[derive(Serialize, Deserialize, Debug, Clone, Default, PartialEq, Eq)]
pub struct Counted {
    pub total: usize,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub reasons: Vec<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub truncated: bool,
}

impl Counted {
    /// Build a count from the reasons themselves: the total is how many there
    /// were, the list is the first [`MAX_REASONS`] of them.
    pub fn from_reasons(reasons: Vec<String>) -> Self {
        let total = reasons.len();
        Self::new(total, reasons)
    }

    /// Build a count whose total is known independently of the reasons — a
    /// counter the scan kept, with whatever it can name beside it.
    pub fn new(total: usize, mut reasons: Vec<String>) -> Self {
        let truncated = reasons.len() > MAX_REASONS;
        reasons.truncate(MAX_REASONS);
        Self {
            total,
            reasons,
            truncated,
        }
    }

    pub fn is_zero(&self) -> bool {
        self.total == 0
    }
}

/// The previous generation's model answers a no-model scan could not replay
/// (carrick#3000), and how many rows they held.
#[derive(Serialize, Deserialize, Debug, Clone, Default, PartialEq, Eq)]
pub struct ModelAnswersUnavailable {
    /// The commit the previous generation was written at.
    pub commit: String,
    /// Git's reason the commit could not be compared, on one line.
    pub reason: String,
    /// Endpoints, mounts and data calls in the answers that were not replayed.
    pub rows: usize,
}

/// What this service's scan could not classify, stated beside what it did.
///
/// One per service, emitted into the index blob and printed as the last lines
/// of the CLI output. Every field is a counter the scan already kept or a read
/// of this blob's own rows.
#[derive(Serialize, Deserialize, Debug, Clone, Default, PartialEq, Eq)]
pub struct ServiceBoundary {
    /// Files whose hosted model answers were withheld because their working-tree bytes changed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub candidates_withheld_changed_files: Option<usize>,
    /// Rows a kept house claim stated where a row of the same operation
    /// already stood, and that were dropped ([`crate::house_claims`]).
    /// Absent when none was.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub claim_rows_shadowed: Option<usize>,
    /// Rows of edited files that a no-model scan carried onto the lines the
    /// edit left alone (carrick#2894). Set only when such a file had rows to
    /// carry; absent otherwise.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_rows_carried: Option<usize>,
    /// Rows of edited files a no-model scan did not carry, or carried without
    /// a response type, each as `file:line reason`. These rows are not
    /// checked. Absent when every row was carried and typed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_rows_not_carried: Option<Counted>,
    /// The same rows by reason: `reason code -> how many` (carrick#4749).
    /// `model_rows_not_carried` keeps only the first [`MAX_REASONS`] sites;
    /// this keeps every row's reason. Present exactly when that one is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_rows_not_carried_by_reason: Option<std::collections::BTreeMap<String, usize>>,
    /// A no-model scan could not replay the previous generation's model
    /// answers, because the commit that generation was written at is not in
    /// this clone and could not be fetched (carrick#3000). Every row that only
    /// the model stated is missing from this blob, so a check run on it covers
    /// less than it appears to. Absent when the answers were replayed or the
    /// previous generation held none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_answers_unavailable: Option<ModelAnswersUnavailable>,
    /// The scan asked Carrick's library store and got no answer (carrick#3249):
    /// nothing was sent because this machine is not signed in, or the store
    /// could not be reached. Every row a library package states is then
    /// missing from this blob, which is not the store's answer that a package
    /// labels nothing. Set on every scan whose ask failed, whatever its mode
    /// (carrick#3792); absent when the ask was answered or not made.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub library_ask_failed: Option<crate::library_store::AskFailure>,
    /// The commit this service's rows were read at. Already on the blob;
    /// repeated here so the whole boundary is one struct: a count means
    /// nothing without the tree it was counted on.
    pub commit_hash: String,
    /// Files this scan sent to the analyzer. The rest of the service's files
    /// either replayed a cached answer or raised no candidate at all.
    pub files_attempted: usize,
    /// Files the analyzer was asked about and never answered for. Their rows
    /// are whatever the deterministic layer stated and nothing more.
    pub files_lost: Counted,
    /// The files in `files_lost` whose answer is final (carrick#2488): no
    /// re-run mends them, so every scan of the same bytes loses them the same
    /// way, and they are not owed. A subset of `files_lost`, never added to
    /// it. Reasons are `path: code`, the code the loss ended on
    /// (`file_too_large` is a file too large to analyse even split into
    /// parts). `None` on a blob from a scanner that did not count them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub final_losses: Option<Counted>,
    /// Files the parser refused. The scan never read them and
    /// never asked the analyzer about them, so they state no rows. Kept out of
    /// `files_lost` and `final_losses`: those mean "asked and never answered",
    /// and the owed and answered-file sums subtract them. Reasons are
    /// `path: does_not_parse`, the code a PR scan's `files_not_read` uses.
    /// `None` on a blob from a scanner that did not count them; readers treat
    /// absent as 0.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub files_not_parsed: Option<Counted>,
    /// Single-file components (`.vue`, `.svelte`, `.astro`) the walk found and
    /// did not open (carrick#5824). Every call, import and function in one is
    /// missing from this blob, so a caller count is a minimum and "no caller"
    /// is not proof. Reasons are `path: component_file_unread`. `Some` with
    /// `total` 0 is a service that holds none; `None` is a blob from a scanner
    /// that did not count them, which readers treat as not known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub component_files_unread: Option<Counted>,
    /// Retired (carrick#3762): always 0, and nothing reads it. Still written
    /// on every blob because releases up to 0.3.153 require it, and a sibling
    /// on such a release fails to read the whole blob without it. Delete it
    /// only once `tests/fixtures/blob-reader-floor/FLOOR` names a release
    /// that no longer requires it; `previous_release_reads_blob_test` fails
    /// until then.
    #[serde(default)]
    pub unemitted_literal_candidates: usize,
    /// Retired with the count above: always empty, never read, written for
    /// the same readers.
    #[serde(default)]
    pub unemitted_literal_sites: Vec<String>,
    /// Candidates in files no model was asked about, with no deterministic row
    /// at their span: what a paid scan would classify and this one did not.
    /// Zero on any scan that ran the model. `None` on a blob from a scanner
    /// that did not count it — absent is not the same as counting none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub candidates_awaiting_model: Option<usize>,
    /// Why this service's types are degraded, in the sentence the scan
    /// recorded. Carried here so the boundary renderer prints it: it was on
    /// every blob and on no screen (carrick#997 item 3).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub type_extraction_status: Option<String>,
    /// Call sites that named a client member and did not resolve to it
    /// (carrick#656), so a consumer listing for those operations is incomplete.
    pub consumers_not_resolved: Counted,
    /// SDK calls that produced no edge, per package and reason. Folded in after
    /// the cross-repo join, which is where the SDK surface of the peers is
    /// known; zero before that runs.
    pub sdk_unresolved: Counted,
    /// Indexed calls whose path carries no literal segment, so no producer may
    /// claim them (`carrick_match::MatchVerdict::UnknownCallPath`).
    pub unknown_call_paths: Counted,
    /// Model rows kept as rows of their own: no deterministic source states
    /// them, so they are the model's reading alone.
    pub model_only_rows: usize,
    /// Model rows that folded into a deterministic row at their span.
    pub model_rows_joined: usize,
    /// Model methods, targets and paths discarded because the source states
    /// something else at the same span.
    pub model_contradictions_discarded: usize,
    /// Model endpoints dropped in modules a routing convention already claims
    /// (carrick#704): in such a module the route set is the exported handlers,
    /// so a row the model states there has no registration witness at all.
    /// `None` on a blob from a scanner that did not count it — absent is not
    /// the same as counting none.
    ///
    /// Not disjoint from `model_contradictions_discarded`, and the two must not
    /// be added: one model row can raise both. A claimed route module that also
    /// holds a route-shaped literal (a `fetch("/api/x")` in its loader is
    /// enough) gets that row's path re-anchored to the literal first — one
    /// discarded STATEMENT — and the re-anchored row then matches no derived
    /// route and is dropped whole — one discarded ROW. Each count is true of a
    /// different thing about the same row.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_endpoints_discarded_in_claimed_modules: Option<usize>,
    /// Model endpoint rows dropped because the id they echoed names no site
    /// the scanner listed and nothing in the file states the route
    /// (carrick#2382). Not part of the claimed-module count: a row is in one
    /// or the other. The reasons are `file:line METHOD path`. `None` on a blob
    /// from a scanner that did not count it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_endpoints_dropped_unanchored: Option<Counted>,
    /// Indexed routes the index can serve no response shape for, so nothing on
    /// the producer side of a compatibility check. Routes counted in
    /// `routes_without_body` are not in this count.
    ///
    /// One definition, stated here because two were being read off one number
    /// (carrick#1449): a route is counted when no producer-response manifest
    /// entry for its operation carries a `resolved_definition` and no alias of
    /// one is declared in the bundled `.d.ts` with a body worth reading — the
    /// question [`untyped_operations`] asks, and the question
    /// `get_endpoint_types` answers.
    ///
    /// It is NOT the count of manifest rows whose `type_state` is `unknown`,
    /// and the two are not interchangeable in either direction. A row can be
    /// `unknown` and still have a shape in the bundle, which this count calls
    /// typed (carrick#1321); a row can state no response body at all, which
    /// moves to `routes_without_body` (carrick#1159); and this counts every
    /// indexed operation of every protocol, where a manifest read is usually
    /// cut to the HTTP rows. On one service the two numbers were 53 and 29 of
    /// the same scan.
    pub routes_without_response_type: Counted,
    /// Indexed routes the analysis states send no response body at all (a
    /// redirect, a 204, a stream handed to the transport, a throw), and which
    /// have no resolved response type (carrick#1159). They have no body
    /// contract to resolve, so they are not a shortfall in
    /// `routes_without_response_type`, and are counted here instead. `None`
    /// on a blob from a scanner that did not separate them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub routes_without_body: Option<Counted>,
    /// Indexed calls with no resolved expected type, the consumer-side mirror
    /// of the line above.
    pub calls_without_expected_type: Counted,
    /// Set when type extraction failed outright for this service, in which case
    /// the two counts above are the whole index, not a shortfall in it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub types_degraded: Option<TypeDegradation>,
    /// Whether the tree had no `node_modules` when types were captured. Every
    /// type that resolves through a dependency is `any` on a bare checkout.
    pub bare_checkout: bool,
    /// What the time limits that ran out during this scan cost this service,
    /// by kind (carrick#2021): the ones that ran out while it was analysed,
    /// and the ones that ran out in the cross-service check on the checks
    /// whose verdicts this service stores. `{}` when none ran out. `None` on
    /// a blob from a scanner that did not count them, and on a run whose
    /// cross-service check failed before it could be read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub time_limits_run_out: Option<crate::time_limits::TimeLimitsRunOut>,
    /// Library packages this scan ended without after waiting for the
    /// store's builds (carrick#2496): the library rows through them are
    /// missing and the next scan asks again. `Some(0)` when the store was
    /// asked and nothing was left; `None` when it was not asked, and on a
    /// blob from a scanner that did not count it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub library_packages_pending: Option<usize>,
    /// Library packages the store answered `skipped` with `build_failed`
    /// (carrick#2496): named in the summary, not waited on. Counted beside
    /// `library_packages_pending`, with the same `None` and `Some(0)` reading.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub library_packages_failed: Option<usize>,
    /// What the pre-flight found this service scanned without, when the scan
    /// ran over an unprepared tree under the override (carrick#2556): a
    /// lockfile with no install, or a mapped directory that is not on the
    /// checkout. In memory `Some(empty)` is "the pre-flight ran and found
    /// nothing" and `None` is "it did not run in this process"; on the wire
    /// both are the absent key, so a blob from a prepared tree is the blob it
    /// was before this field existed. For the agent reading the index: never
    /// printed by [`Self::lines`].
    #[serde(default, skip_serializing_if = "unprepared_not_stated")]
    pub unprepared: Option<Vec<crate::preflight::UnpreparedRow>>,
    /// Call sites the fact layer considered and did not state as a row
    /// (`unread_sites` on the blob, carrick#3688 U4). `total` is the exact
    /// count, `reasons` the first [`MAX_REASONS`] sites, each as the line a
    /// reader prints: `file:line: <phrase>`, the phrase from
    /// `npm/carrick/src/unread-reasons.json` (the CLI resolves it, so the npm
    /// port reads text and holds no table). `None` on a blob from a scanner
    /// that did not write the field: absent is not the same as counting none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unread_sites: Option<Counted>,
    /// Whether this service's compiler walk wrote its per-position rows
    /// (carrick#4247). `Some` with `total` 0 when the service has rows;
    /// `total` 1 with one reason from a fixed set (the walk died of memory,
    /// or failed) when it was asked and wrote none; `None` when no walk was
    /// asked, and on a blob from a scanner that did not write the field. With
    /// no rows, every site that needs them reads `walk_lost`; the model
    /// and route rows stand.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub walk_rows_lost: Option<Counted>,
    /// Declaration texts of this service the end-of-run sweep could not parse
    /// (carrick#4226): one reason each, `bundle: line L, column C: <parser
    /// message>` or `stub: ...`, never the text's own bytes. `Some` with
    /// `total` 0 on every service the sweep ran on; `None` when it did not
    /// (a carried service, a held-back one, a scanner that did not write the
    /// field). A reader may conclude: every row and type of the service
    /// stands, a type quoted from that text may not be valid TypeScript, and
    /// the declarations no operation uses were not removed from it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub declarations_unparsed: Option<Counted>,
}

fn unprepared_not_stated(rows: &Option<Vec<crate::preflight::UnpreparedRow>>) -> bool {
    rows.as_ref().is_none_or(Vec::is_empty)
}

/// This service's final losses (carrick#2488), as `path: code` with the path
/// relative to the scan root: the run's record of them is kept in the form
/// the walk named the file, absolute or `./`-led.
/// The files the scan's one unread-source list holds as `does_not_parse` for
/// this service (`scan_health::record_unread_source`, the list the PR delta
/// reads too), as `path: does_not_parse`.
fn files_not_parsed(data: &CloudRepoData, prefix: &str) -> Counted {
    Counted::from_reasons(
        crate::scan_health::unread_sources_for(data.service_name.as_deref())
            .into_iter()
            .filter(|(_, reason)| *reason == crate::findings::FileNotReadReason::DoesNotParse)
            .map(|(path, reason)| {
                format!(
                    "{}: {}",
                    path.replace(prefix, "").trim_start_matches("./"),
                    reason.code()
                )
            })
            .collect(),
    )
}

/// The code [`ServiceBoundary::component_files_unread`] names each file with.
const COMPONENT_FILE_UNREAD: &str = "component_file_unread";

/// The component files a walk did not open, as the boundary states them: the
/// path relative to the scan root, then [`COMPONENT_FILE_UNREAD`]. The one
/// writer, for an analysed service and for a carried one read at HEAD.
pub fn component_files_unread(files: impl IntoIterator<Item = String>, repo_path: &str) -> Counted {
    Counted::from_reasons(
        files
            .into_iter()
            .map(|path| {
                let path = crate::utils::repo_relative_source_path(&path, repo_path);
                format!("{path}: {COMPONENT_FILE_UNREAD}")
            })
            .collect(),
    )
}

fn final_losses(data: &CloudRepoData, repo_path: &str) -> Counted {
    Counted::from_reasons(
        crate::scan_health::final_losses_for(data.service_name.as_deref())
            .into_iter()
            .map(|lost| {
                let path = crate::utils::repo_relative_source_path(&lost.path, repo_path);
                format!("{path}: {}", lost.reason)
            })
            .collect(),
    )
}

impl ServiceBoundary {
    /// Collect the boundary for one service from its finished blob and the
    /// stats of the scan that produced it.
    ///
    /// Call it once the blob is complete and its paths are repo-relative: the
    /// reason lists quote file locations, and an absolute path in the index is
    /// the leak carrick#599 exists to prevent. `repo_path` is that scan root —
    /// the counters are kept while the scan still speaks in absolute paths, so
    /// the reasons are relativised here rather than trusted.
    ///
    /// `file_results` is the merged per-file analysis the scan built its rows
    /// from (model and deterministic rows both), keyed absolute or
    /// repo-relative. It is read only for which routes state no response body.
    pub fn collect(
        data: &CloudRepoData,
        stats: &ProcessingStats,
        file_results: &HashMap<String, FileAnalysisResult>,
        repo_path: &str,
    ) -> Self {
        let prefix = format!("{}/", repo_path.trim_end_matches('/'));
        let no_body = no_body_sites(file_results, &prefix);
        let (routes_without_response_type, routes_without_body) =
            routes_without_a_type(data, &no_body);
        let lost = stats
            .errors
            .iter()
            .map(|reason| reason.replace(&prefix, ""))
            .collect();
        let dropped_unanchored = stats
            .model_endpoints_dropped_unanchored_sites
            .iter()
            .map(|site| site.replace(&prefix, ""))
            .collect();
        let library_counts = crate::scan_health::library_packages_for(data.service_name.as_deref());
        Self {
            candidates_withheld_changed_files: None,
            claim_rows_shadowed: None,
            model_rows_carried: None,
            model_rows_not_carried: None,
            model_rows_not_carried_by_reason: None,
            model_answers_unavailable: None,
            library_ask_failed: crate::scan_health::library_ask_failed_for(
                data.service_name.as_deref(),
            ),
            commit_hash: data.commit_hash.clone(),
            files_attempted: stats.files_model_dispatched,
            files_lost: Counted::new(stats.files_analysis_failed, lost),
            final_losses: Some(final_losses(data, repo_path)),
            files_not_parsed: Some(files_not_parsed(data, &prefix)),
            component_files_unread: crate::scan_health::component_files_unread_for(
                data.service_name.as_deref(),
            )
            .map(|files| component_files_unread(files, repo_path)),
            unemitted_literal_candidates: 0,
            unemitted_literal_sites: Vec::new(),
            candidates_awaiting_model: Some(stats.candidates_awaiting_model),
            type_extraction_status: data.type_extraction_status.clone(),
            consumers_not_resolved: unfollowed_members(data),
            // Known only after the cross-repo SDK join; see `fold_sdk_unresolved`.
            sdk_unresolved: Counted::default(),
            unknown_call_paths: unknown_call_paths(data),
            model_only_rows: stats.model_only_rows,
            model_rows_joined: stats.model_rows_joined,
            model_contradictions_discarded: stats.model_contradictions_discarded,
            model_endpoints_discarded_in_claimed_modules: Some(
                stats.model_endpoints_discarded_in_claimed_modules,
            ),
            model_endpoints_dropped_unanchored: Some(Counted::new(
                stats.model_endpoints_dropped_unanchored,
                dropped_unanchored,
            )),
            routes_without_response_type,
            routes_without_body: Some(routes_without_body),
            calls_without_expected_type: operations_without_a_type(data, ManifestRole::Consumer),
            types_degraded: data.types_degraded.clone(),
            bare_checkout: data
                .capture_stub
                .as_ref()
                .is_some_and(|stub| stub.bare_checkout),
            // Known once the cross-service check has run; see
            // `fold_time_limits`.
            time_limits_run_out: None,
            library_packages_pending: library_counts.map(|(pending, _)| pending),
            library_packages_failed: library_counts.map(|(_, failed)| failed),
            unprepared: crate::preflight::recorded_for(data.service_name.as_deref()),
            unread_sites: unread_sites(data),
            // Written by the service's job, which holds its walk.
            walk_rows_lost: None,
            // Written by the end-of-run sweep, which runs after `collect`.
            declarations_unparsed: None,
        }
    }

    /// Add what time limits that ran out cost this service: once with what
    /// its own analysis lost, once with what the cross-service check lost.
    ///
    /// Separate from [`Self::collect`] for the same reason as
    /// [`Self::fold_sdk_unresolved`]: the check runs over every service of
    /// the run at once, after each service's own analysis.
    pub fn fold_time_limits(&mut self, cost: &crate::time_limits::TimeLimitsRunOut) {
        self.time_limits_run_out.get_or_insert_default().merge(cost);
    }

    /// Read the call counts again once the scan has settled this service's
    /// call-through rows (carrick#1146): `corrected` of its model rows took
    /// the operation their call reaches, and are no longer the model's alone.
    ///
    /// Separate from [`Self::collect`] for the same reason as
    /// [`Self::fold_sdk_unresolved`]: the rows are settled over every service
    /// of the run at once, after each service's own analysis.
    pub fn fold_settled_calls(&mut self, data: &CloudRepoData, corrected: usize) {
        self.model_only_rows = self.model_only_rows.saturating_sub(corrected);
        self.unknown_call_paths = unknown_call_paths(data);
        self.calls_without_expected_type = operations_without_a_type(data, ManifestRole::Consumer);
    }

    /// Fold in what the cross-repo SDK join could not resolve for this service.
    ///
    /// Separate from [`Self::collect`] because the join needs the peers' SDK
    /// surfaces, which a single service's scan does not have.
    pub fn fold_sdk_unresolved(&mut self, unresolved: &[crate::cloud_storage::SdkUnresolved]) {
        let total = unresolved.iter().map(|entry| entry.count).sum();
        let reasons = unresolved
            .iter()
            .map(|entry| format!("{} ×{}: {}", entry.package, entry.count, entry.reason))
            .collect();
        self.sdk_unresolved = Counted::new(total, reasons);
    }

    /// The boundary as the CLI prints it: one line per thing this scan could
    /// not classify, and nothing for the ones it classified all of.
    ///
    /// The commit line is unconditional. A boundary with nothing under it is
    /// still an answer, and "at this commit, nothing unclassified" is the one
    /// worth reading twice.
    pub fn lines(&self, service: &str) -> Vec<String> {
        let mut out = vec![format!(
            "{service} at {}: {} file(s) sent to the analyzer",
            short_hash(&self.commit_hash),
            self.files_attempted
        )];
        let mut push = |count: &Counted, what: &str| {
            if !count.is_zero() {
                out.push(format!("  {} {what}{}", count.total, first_reason(count)));
            }
        };
        push(&self.files_lost, "file(s) the analyzer never answered for");
        push(
            &self.consumers_not_resolved,
            "call site(s) that named a client member and did not resolve to it",
        );
        push(&self.sdk_unresolved, "SDK call(s) that produced no edge");
        push(
            &self.unknown_call_paths,
            "indexed call(s) whose path no producer may claim",
        );
        push(
            &self.routes_without_response_type,
            "route(s) with no resolved response type",
        );
        if let Some(no_body) = &self.routes_without_body {
            push(
                no_body,
                "route(s) that send no response body (not counted above)",
            );
        }
        push(
            &self.calls_without_expected_type,
            "call(s) with no resolved expected type",
        );
        if let Some(unread) = &self.unread_sites {
            push(
                unread,
                "call site(s) Carrick could not resolve to a target; a row may be a call inside the service",
            );
        }
        if let Some(lost) = &self.walk_rows_lost
            && let Some(reason) = lost.reasons.first()
        {
            out.push(format!(
                "  No compiler rows for this service because {reason}. Calls that needed them are listed as unread (walk_lost)."
            ));
        }
        if let Some(unparsed) = &self.declarations_unparsed
            && let Some(reason) = unparsed.reasons.first()
        {
            out.push(format!(
                "  {} type declaration text(s) did not parse ({reason}). Routes, calls and types still stand, but a type quoted from those texts may not be valid TypeScript.",
                unparsed.total
            ));
        }
        if self.model_only_rows > 0 {
            out.push(format!(
                "  {} row(s) only the model states ({} joined a deterministic row)",
                self.model_only_rows, self.model_rows_joined
            ));
        }
        if let Some(discarded) = self.model_endpoints_discarded_in_claimed_modules
            && discarded > 0
        {
            out.push(format!(
                "  {discarded} model endpoint(s) dropped in modules a routing convention claims"
            ));
        }
        if let Some(dropped) = &self.model_endpoints_dropped_unanchored
            && !dropped.is_zero()
        {
            out.push(format!(
                "  {} route(s) found by analysis but left out of the index: their registration site could not be located{}",
                dropped.total,
                first_reason(dropped)
            ));
        }
        // One reason, once. `types_degraded` names the stage and the error;
        // `type_extraction_status` is the sentence a scan wrote about the same
        // event, and on the one path that sets only the second (the extraction
        // config, which is the model's and absent whenever no model ran) it is
        // the only record there is (carrick#997 item 3).
        if let Some(degraded) = &self.types_degraded {
            out.push(format!(
                "  types degraded at {}: {}",
                degraded.stage, degraded.detail
            ));
        } else if let Some(status) = &self.type_extraction_status {
            out.push(format!("  warning: {status}"));
        }
        if self.bare_checkout {
            out.push(
                "  types captured on a bare checkout: anything through a dependency is `any`"
                    .to_string(),
            );
        }
        if let Some(cost) = &self.time_limits_run_out {
            out.extend(cost.lines().into_iter().map(|line| format!("  {line}")));
        }
        out
    }
}

/// Rows of edited files a no-model carry did not carry, summed over the
/// services this run read (carrick#4768): `reason code -> rows`, the scanner's
/// own tally verbatim (`carried_untyped` included).
///
/// Each item is `(carried, boundary)`: `carried` is true for a service
/// `--changed-only` took from main's stored blob, whose boundary is main's and
/// is skipped. `None` unless a read service's carry looked at a row, so an
/// ordinary model-asking run states nothing; `Some({})` when it looked and
/// dropped nothing. Read by the PR result's `checked.rows_not_carried`.
pub fn rows_not_carried<'a>(
    services: impl IntoIterator<Item = (bool, &'a ServiceBoundary)>,
) -> Option<std::collections::BTreeMap<String, usize>> {
    let mut ran = false;
    let mut sum = std::collections::BTreeMap::new();
    for (_, boundary) in services.into_iter().filter(|(carried, _)| !carried) {
        if boundary.model_rows_carried.is_none() {
            continue;
        }
        ran = true;
        for (reason, rows) in boundary.model_rows_not_carried_by_reason.iter().flatten() {
            *sum.entry(reason.clone()).or_insert(0) += rows;
        }
    }
    ran.then_some(sum)
}

/// How many component files this repository's services hold that no scan opens
/// (carrick#5824), summed. `None` when no service's boundary states the count.
/// Read by the PR result's `checked.component_files_unread`.
pub fn component_files_in<'a>(
    services: impl IntoIterator<Item = &'a ServiceBoundary>,
) -> Option<usize> {
    services
        .into_iter()
        .filter_map(|boundary| boundary.component_files_unread.as_ref())
        .map(|count| count.total)
        .reduce(|sum, total| sum + total)
}

impl ServiceBoundary {
    /// What a scan left for a model to classify, as a table cell — empty when
    /// there is nothing waiting, or when this blob predates the count.
    ///
    /// A pass that ran no model reads `0 route(s) 0 call(s)` both when a
    /// service holds no API at all and when every candidate in it is waiting
    /// for the paid scan. This is the number that tells those two apart
    /// (carrick#997 item 8), and the summary tables print it beside the route
    /// and call counts. It names what resolves them: Carrick's own scan in
    /// the cloud, never a command to run here (carrick#3361).
    pub fn awaiting_model(&self) -> Option<String> {
        match self.candidates_awaiting_model {
            Some(count) if count > 0 => Some(format!(
                "{count} candidate(s) waiting for Carrick's cloud scan"
            )),
            _ => None,
        }
    }
}

/// `12 (first reason, …)` — the first reason inline, and whether there are
/// more, so a CLI line is never mistaken for the whole list.
fn first_reason(count: &Counted) -> String {
    match count.reasons.first() {
        None => String::new(),
        Some(first) if count.total > 1 => format!(" (e.g. {first})"),
        Some(first) => format!(" ({first})"),
    }
}

fn short_hash(commit: &str) -> &str {
    let end = commit.len().min(7);
    if commit.is_empty() {
        "an unknown commit"
    } else {
        &commit[..end]
    }
}

/// The unread sites the blob carries, as a count: the exact total the scan
/// kept and the first [`MAX_REASONS`] rows as `file:line: <phrase>`. `None`
/// when the blob has no `unread_sites` key.
fn unread_sites(data: &CloudRepoData) -> Option<Counted> {
    let rows = data.unread_sites.as_ref()?;
    let total = data
        .unread_sites_total
        .map_or(rows.len(), |total| total as usize);
    let reasons = rows
        .iter()
        .take(MAX_REASONS)
        .map(|site| {
            format!(
                "{}:{}: {}",
                site.file,
                site.line,
                crate::unread_sites::phrase_of(site)
            )
        })
        .collect();
    Some(Counted::new(total, reasons))
}

/// Client members the join could not follow, one entry per member name. The
/// same member is stamped on every row the join produced for it, so the rows
/// are deduped by name before the counts are added.
fn unfollowed_members(data: &CloudRepoData) -> Counted {
    let Some(graph) = data.mount_graph.as_ref() else {
        return Counted::default();
    };
    let mut by_member: std::collections::BTreeMap<&str, u32> = std::collections::BTreeMap::new();
    for call in graph.get_data_calls() {
        if let Some(unfollowed) = call.consumers_not_resolved.as_ref() {
            let entry = by_member.entry(unfollowed.member.as_str()).or_default();
            *entry = (*entry).max(unfollowed.count);
        }
    }
    let total = by_member.values().map(|count| *count as usize).sum();
    let reasons = by_member
        .iter()
        .map(|(member, count)| format!("{member} ×{count}"))
        .collect();
    Counted::new(total, reasons)
}

/// Indexed calls whose path carries no literal segment. The matcher refuses to
/// pair those with any producer, so they are in the index and unclaimable.
fn unknown_call_paths(data: &CloudRepoData) -> Counted {
    let reasons = data
        .calls
        .iter()
        // A procedure call states its key, not a path (carrick#3809).
        .filter(|call| call.procedure.is_none())
        .filter_map(|call| Some((call, call.key.as_http()?)))
        .filter(|(_, (_, path))| carrick_match::is_unknown_call_path(path))
        .map(|(call, (method, path))| format!("{method} {path} ({})", call.file_path.display()))
        .collect();
    Counted::from_reasons(reasons)
}

/// Operations with no resolved type on the side that matters for them: the
/// response a route sends, and the response a call expects.
///
/// An operation counts as typed when the manifest carries an entry for its key
/// at its own site with a resolved definition. No manifest at all — a service
/// whose type extraction failed — means every operation counts, which is the
/// honest reading: the index has no type for any of them.
fn operations_without_a_type(data: &CloudRepoData, role: ManifestRole) -> Counted {
    Counted::from_reasons(
        untyped_operations(data, role)
            .map(|(reason, _)| reason)
            .collect(),
    )
}

/// The producer half of [`operations_without_a_type`], split in two: routes
/// the analysis states send no body (carrick#1159), and every other untyped
/// route. A redirect or a 204 has no response contract to resolve, so counting
/// it as a missing type overstates the shortfall.
fn routes_without_a_type(
    data: &CloudRepoData,
    no_body: &HashSet<(String, u32)>,
) -> (Counted, Counted) {
    let (bodiless, rest): (Vec<_>, Vec<_>) = untyped_operations(data, ManifestRole::Producer)
        .partition(|(_, site)| site.as_ref().is_some_and(|site| no_body.contains(site)));
    (
        Counted::from_reasons(rest.into_iter().map(|(reason, _)| reason).collect()),
        Counted::from_reasons(bodiless.into_iter().map(|(reason, _)| reason).collect()),
    )
}

/// Every operation of `role` the index has no shape to serve for, as its
/// reason line and its `(file, line)` site when the row states one.
///
/// "Has a shape to serve" is the question `get_endpoint_types` answers, and
/// there are two ways the index answers it: the manifest entry carries a
/// `resolved_definition`, or the bundled `.d.ts` declares the entry's alias
/// with a body worth reading.
///
/// It used to be the first of those alone, and the two disagree far more often
/// than they look like they would: a shape reaches the bundle and then a
/// single `any` at any depth of its expansion — one `Record<string, any>`
/// jsonb column, reached through a relation — withholds the
/// `resolved_definition` (the mechanism carrick#540 describes). On one
/// 111-route service that was 46 routes reported as having no response type
/// while the index served a full definition for 45 of them (carrick#1321). A
/// count that contradicts what the same index serves is worse than no count.
///
/// The manifest is joined at the operation's own site, and for a PRODUCER an
/// operation the manifest anchors nowhere near falls back to the operation
/// itself. Both halves are needed, for different reasons. The site join is
/// what keeps two rows of one path in two files from typing each other. The
/// fallback is what stops the count contradicting the index a second way: a
/// GraphQL field's manifest row is anchored at the schema that declares it,
/// while the field's own row moves to the resolver the analysis located
/// (carrick#1256), so the site join misses for exactly the fields whose types
/// the scan DID resolve — 25 of one service's 41 fields, every one of them
/// served by `get_endpoint_types`, which looks an operation up by key and
/// never by file (carrick#1449). The fallback applies only where the manifest
/// holds no row at the site at all: a row that IS there decides, so an untyped
/// site is never typed by a sibling row.
///
/// Consumers get no fallback. What the index serves for a producer belongs to
/// the operation — one response shape per operation is what a reader asks for
/// and what a consumer is checked against — but the expected type of a call is
/// a property of that call site, and another site's type is no evidence about
/// it.
fn untyped_operations(
    data: &CloudRepoData,
    role: ManifestRole,
) -> impl Iterator<Item = (String, Option<(String, u32)>)> + '_ {
    let operations = match role {
        ManifestRole::Producer => &data.endpoints,
        ManifestRole::Consumer => &data.calls,
    };
    let manifest = data.type_manifest.as_deref().unwrap_or_default();
    let bundle = data.bundled_types.as_deref().unwrap_or_default();
    let entries = manifest
        .iter()
        .filter(|entry| entry.role == role)
        .filter(|entry| matches!(entry.type_kind, ManifestTypeKind::Response));
    let mut anchored: HashSet<(String, String)> = HashSet::new();
    let mut typed: HashSet<(String, String)> = HashSet::new();
    let mut typed_operations: HashSet<String> = HashSet::new();
    for entry in entries {
        let key = entry.key.canonical();
        anchored.insert((key.clone(), entry.file_path.clone()));
        let serves = entry.resolved_definition.is_some()
            || crate::type_manifest::dts_alias_serves_a_shape(bundle, &entry.type_alias);
        if serves {
            typed.insert((key.clone(), entry.file_path.clone()));
            typed_operations.insert(key);
        }
    }
    // A call through a declaration states no request at its own line, so no
    // type is asked for there (carrick#1146): where the manifest anchors
    // nothing at such a row, there is no expected type to be missing. A
    // call-through row the manifest does anchor is read like any other call.
    let calls_through: HashSet<(String, &str)> = match role {
        ManifestRole::Producer => HashSet::new(),
        ManifestRole::Consumer => data
            .mount_graph
            .iter()
            .flat_map(|graph| graph.get_data_calls())
            .filter(|call| call.role == Some(crate::mount_graph::ConsumerRole::WrapperCall))
            .map(|call| {
                (
                    crate::operation::OperationKey::http(&call.method, call.canonical_path.clone())
                        .canonical(),
                    call.file_location.as_str(),
                )
            })
            .collect(),
    };
    operations.iter().filter_map(move |operation| {
        // A procedure call's types come from its router, not from an expected
        // type at the call site (carrick#3809).
        if role == ManifestRole::Consumer && operation.procedure.is_some() {
            return None;
        }
        let location = operation.file_path.to_string_lossy();
        let (file, line) = match location.rsplit_once(':') {
            Some((file, line)) => (file, line.parse::<u32>().ok()),
            None => (location.as_ref(), None),
        };
        let key = operation.key.canonical();
        let site = (key.clone(), file.to_string());
        if typed.contains(&site) {
            return None;
        }
        if !anchored.contains(&site) && calls_through.contains(&(key.clone(), location.as_ref())) {
            return None;
        }
        if role == ManifestRole::Producer
            && !anchored.contains(&site)
            && typed_operations.contains(&key)
        {
            return None;
        }
        let reason = format!(
            "{} ({})",
            operation.key.canonical(),
            operation.file_path.display()
        );
        Some((reason, line.map(|line| (file.to_string(), line))))
    })
}

/// The `(repo-relative file, line)` of every route the merged analysis states
/// sends no response body.
fn no_body_sites(
    file_results: &HashMap<String, FileAnalysisResult>,
    prefix: &str,
) -> HashSet<(String, u32)> {
    file_results
        .iter()
        .flat_map(|(file, result)| {
            let file = file.strip_prefix(prefix).unwrap_or(file);
            let file = file.strip_prefix("./").unwrap_or(file);
            result
                .endpoints
                .iter()
                .filter(|endpoint| endpoint.emission_style == Some(EmissionStyle::NoPayload))
                .map(move |endpoint| (file.to_string(), endpoint.line_number.max(1) as u32))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cloud_storage::SdkUnresolved;

    fn carry_boundary(carried_rows: Option<usize>, by_reason: &[(&str, usize)]) -> ServiceBoundary {
        ServiceBoundary {
            model_rows_carried: carried_rows,
            model_rows_not_carried_by_reason: (!by_reason.is_empty()).then(|| {
                by_reason
                    .iter()
                    .map(|(reason, rows)| (reason.to_string(), *rows))
                    .collect()
            }),
            ..Default::default()
        }
    }

    #[test]
    fn rows_not_carried_sums_the_tallies_of_the_services_read() {
        let one = carry_boundary(
            Some(3),
            &[("registration_line_changed", 2), ("carried_untyped", 1)],
        );
        let two = carry_boundary(Some(1), &[("no_matching_call", 1)]);
        let sum = rows_not_carried([(false, &one), (false, &two)]).expect("a carry ran");
        let want: std::collections::BTreeMap<String, usize> = [
            ("registration_line_changed", 2),
            ("carried_untyped", 1),
            ("no_matching_call", 1),
        ]
        .into_iter()
        .map(|(k, v)| (k.to_string(), v))
        .collect();
        assert_eq!(sum, want);

        let clean = carry_boundary(Some(3), &[]);
        assert_eq!(
            rows_not_carried([(false, &clean)]),
            Some(Default::default())
        );
        let none = carry_boundary(None, &[]);
        assert_eq!(rows_not_carried([(false, &none)]), None);
        assert_eq!(rows_not_carried(std::iter::empty()), None);
    }

    #[test]
    fn rows_not_carried_skips_a_service_carried_from_main() {
        let stored = carry_boundary(Some(5), &[("no_matching_call", 4)]);
        let read = carry_boundary(Some(1), &[("registration_line_changed", 1)]);
        let sum = rows_not_carried([(true, &stored), (false, &read)]).unwrap();
        assert_eq!(sum.get("no_matching_call"), None);
        assert_eq!(sum.get("registration_line_changed"), Some(&1));
        assert_eq!(rows_not_carried([(true, &stored)]), None);
    }

    #[test]
    fn a_count_keeps_the_exact_total_when_the_reasons_are_capped() {
        let reasons: Vec<String> = (0..MAX_REASONS + 11).map(|n| n.to_string()).collect();
        let counted = Counted::from_reasons(reasons);
        assert_eq!(counted.total, MAX_REASONS + 11);
        assert_eq!(counted.reasons.len(), MAX_REASONS);
        assert!(counted.truncated, "a capped list says so");

        let short = Counted::from_reasons(vec!["one".to_string()]);
        assert_eq!(short.total, 1);
        assert!(!short.truncated);
    }

    #[test]
    fn the_sdk_fold_sums_the_counts_and_names_the_packages() {
        let mut boundary = ServiceBoundary::default();
        boundary.fold_sdk_unresolved(&[
            SdkUnresolved {
                package: "@org/ledger".to_string(),
                count: 3,
                reason: "member not found".to_string(),
            },
            SdkUnresolved {
                package: "@org/billing".to_string(),
                count: 1,
                reason: "peer has no surface".to_string(),
            },
        ]);
        assert_eq!(boundary.sdk_unresolved.total, 4);
        assert_eq!(boundary.sdk_unresolved.reasons.len(), 2);
        assert!(boundary.sdk_unresolved.reasons[0].contains("@org/ledger ×3"));
    }

    /// A route the index can serve a definition for is not a route without a
    /// response type, whatever the manifest's `resolved_definition` says
    /// (carrick#1321).
    ///
    /// The three rows are the three cases a real service mixes: a shape that
    /// reached the bundle but whose expansion holds one `any` at depth, so the
    /// manifest withheld its `resolved_definition`; a shape that is `any[]` and
    /// serves nothing; and the placeholder the bundler writes for an alias that
    /// never arrived. Only the last two are a shortfall.
    #[test]
    fn a_route_whose_shape_the_bundle_serves_is_not_counted_as_untyped() {
        use crate::cloud_storage::CloudRepoData;
        use crate::type_manifest::MISSING_ALIAS_MARKER;

        let endpoint = |path: &str, line: u32| {
            serde_json::json!({
                "owner": { "App": "UsersController" },
                "key": { "protocol": "http", "method": "GET", "path": path },
                "params": [],
                "request_body": null,
                "response_body": null,
                "handler_name": null,
                "request_type": null,
                "response_type": null,
                "file_path": format!("src/users.controller.ts:{line}"),
                "provenance": "route",
                "resolution_source": "decorator_route"
            })
        };
        let entry = |path: &str, line: u32, alias: &str| {
            serde_json::json!({
                "protocol": "http",
                "method": "GET",
                "path": path,
                "role": "producer",
                "type_kind": "response",
                "type_alias": alias,
                "file_path": "src/users.controller.ts",
                "line_number": line,
                "is_explicit": false,
                "type_state": "unknown",
                "evidence": {
                    "file_path": "src/users.controller.ts",
                    "span_start": null,
                    "span_end": null,
                    "line_number": line,
                    "infer_kind": "response_body",
                    "is_explicit": false,
                    "type_state": "unknown"
                }
            })
        };

        let bundle = format!(
            "export type Served = {{ id: string; tenant: {{ settings: Record<string, any> }} }};\n\
             export type TopType = any[];\n\
             export type NeverArrived = unknown; {MISSING_ALIAS_MARKER}\n"
        );
        let blob = serde_json::json!({
            "repo_name": "acme/app",
            "endpoints": [endpoint("/a", 10), endpoint("/b", 20), endpoint("/c", 30)],
            "calls": [],
            "mounts": [],
            "apps": {},
            "imported_handlers": [],
            "function_definitions": {},
            "config_json": null,
            "package_json": null,
            "packages": null,
            "last_updated": "2026-01-01T00:00:00Z",
            "commit_hash": "abc1234",
            "bundled_types": bundle,
            "type_manifest": [
                entry("/a", 10, "Served"),
                entry("/b", 20, "TopType"),
                entry("/c", 30, "NeverArrived"),
            ]
        });
        let data: CloudRepoData = serde_json::from_value(blob).expect("the blob reads");
        assert!(
            data.type_manifest
                .as_ref()
                .expect("a manifest")
                .iter()
                .all(|entry| entry.resolved_definition.is_none()),
            "the point of the test is that none of the three has one"
        );

        let boundary =
            ServiceBoundary::collect(&data, &ProcessingStats::default(), &HashMap::new(), "/repo");

        assert_eq!(
            boundary.routes_without_response_type.total, 2,
            "only the top type and the placeholder are a shortfall: {:?}",
            boundary.routes_without_response_type.reasons
        );
        let counted = boundary.routes_without_response_type.reasons.join(" ");
        assert!(
            !counted.contains("/a"),
            "the served route is not counted: {counted}"
        );
        assert!(
            counted.contains("/b") && counted.contains("/c"),
            "{counted}"
        );
    }

    /// `routes_without_response_type` is one definition, and it is not the
    /// manifest's `type_state` (carrick#1449).
    ///
    /// Two numbers were being read off one scan as if they were the same
    /// number — this count, and a count of manifest rows whose `type_state` is
    /// `unknown`. They answer different questions, so this blob is built to
    /// make every way they come apart visible at once, and asserts both
    /// numbers side by side. If a change makes either definition drift into
    /// the other, one of these assertions moves:
    ///
    /// * an `unknown` row whose alias the bundle serves is NOT counted, and an
    ///   `explicit` row whose alias is only the bundler's placeholder IS —
    ///   neither direction follows `type_state` (carrick#1321);
    /// * a GraphQL field anchored in the manifest at the schema that declares
    ///   it, while its own row sits at the resolver the analysis located, is
    ///   not counted: `get_endpoint_types` serves it (carrick#1256);
    /// * a second row of one path in another file is still counted when the
    ///   manifest has a row at ITS site saying nothing — the operation-level
    ///   fallback never overrides a row that is actually there;
    /// * an operation the manifest never mentions is counted, and appears in
    ///   no `type_state` tally at all, because it has no row to carry one.
    #[test]
    fn the_untyped_route_count_is_not_the_manifest_type_state_count() {
        use crate::cloud_storage::{CloudRepoData, ManifestTypeState};
        use crate::type_manifest::MISSING_ALIAS_MARKER;

        let route = |path: &str, file: &str, line: u32| {
            serde_json::json!({
                "owner": { "App": "app" },
                "key": { "protocol": "http", "method": "GET", "path": path },
                "params": [],
                "request_body": null,
                "response_body": null,
                "handler_name": null,
                "request_type": null,
                "response_type": null,
                "file_path": format!("{file}:{line}"),
                "provenance": "route",
                "resolution_source": "decorator_route"
            })
        };
        let field = |name: &str, file: &str, line: u32| {
            serde_json::json!({
                "owner": { "App": "app" },
                "key": { "protocol": "graphql", "kind": "mutation", "field": name },
                "params": [],
                "request_body": null,
                "response_body": null,
                "handler_name": null,
                "request_type": null,
                "response_type": null,
                "file_path": format!("{file}:{line}"),
                "provenance": "route",
                "resolution_source": null
            })
        };
        let http_entry = |path: &str, file: &str, line: u32, alias: &str, state: &str| {
            serde_json::json!({
                "protocol": "http", "method": "GET", "path": path,
                "role": "producer", "type_kind": "response",
                "type_alias": alias, "file_path": file, "line_number": line,
                "is_explicit": state == "explicit", "type_state": state,
                "evidence": {
                    "file_path": file, "span_start": null, "span_end": null,
                    "line_number": line, "infer_kind": "response_body",
                    "is_explicit": state == "explicit", "type_state": state
                }
            })
        };
        let field_entry = |name: &str, file: &str, line: u32, alias: &str, state: &str| {
            serde_json::json!({
                "protocol": "graphql", "kind": "mutation", "field": name,
                "role": "producer", "type_kind": "response",
                "type_alias": alias, "file_path": file, "line_number": line,
                "is_explicit": false, "type_state": state,
                "evidence": {
                    "file_path": file, "span_start": null, "span_end": null,
                    "line_number": line, "infer_kind": "response_body",
                    "is_explicit": false, "type_state": state
                }
            })
        };

        let bundle = format!(
            "export type Served = {{ id: string }};\n\
             export type FieldServed = {{ id: string }};\n\
             export type TwinServed = {{ id: string }};\n\
             export type NeverArrived = unknown; {MISSING_ALIAS_MARKER}\n\
             export type FieldNeverArrived = unknown; {MISSING_ALIAS_MARKER}\n\
             export type TwinNeverArrived = unknown; {MISSING_ALIAS_MARKER}\n"
        );
        let blob = serde_json::json!({
            "repo_name": "acme/app",
            "endpoints": [
                // A shape the bundle serves, whose row still says `unknown`.
                route("/served", "src/a.ts", 10),
                // The bundler's placeholder, whose row says `explicit`.
                route("/placeholder", "src/a.ts", 20),
                // Two rows of one path in two files: one typed, one not.
                route("/twin", "src/twin-a.ts", 30),
                route("/twin", "src/twin-b.ts", 40),
                // Indexed, and the manifest never mentions it.
                route("/unmentioned", "src/a.ts", 50),
                // Located at its resolver; typed under the schema's anchor.
                field("createOrder", "src/resolvers.ts", 60),
                // Never located, so its row and its anchor are both the schema.
                field("archiveOrder", "src/schema.graphql", 70),
            ],
            "calls": [],
            "mounts": [],
            "apps": {},
            "imported_handlers": [],
            "function_definitions": {},
            "config_json": null,
            "package_json": null,
            "packages": null,
            "last_updated": "2026-01-01T00:00:00Z",
            "commit_hash": "abc1234",
            "bundled_types": bundle,
            "type_manifest": [
                http_entry("/served", "src/a.ts", 10, "Served", "unknown"),
                http_entry("/placeholder", "src/a.ts", 20, "NeverArrived", "explicit"),
                http_entry("/twin", "src/twin-a.ts", 30, "TwinServed", "unknown"),
                http_entry("/twin", "src/twin-b.ts", 40, "TwinNeverArrived", "implicit"),
                field_entry("createOrder", "src/schema.graphql", 65, "FieldServed", "implicit"),
                field_entry(
                    "archiveOrder",
                    "src/schema.graphql",
                    70,
                    "FieldNeverArrived",
                    "unknown",
                ),
            ]
        });
        let data: CloudRepoData = serde_json::from_value(blob).expect("the blob reads");
        let boundary =
            ServiceBoundary::collect(&data, &ProcessingStats::default(), &HashMap::new(), "/repo");
        let counted = boundary.routes_without_response_type.reasons.join(" ");

        assert_eq!(
            boundary.routes_without_response_type.total, 4,
            "the placeholder, the untyped twin, the unmentioned route and the \
             unlocated field: {counted}"
        );
        for shortfall in [
            "/placeholder",
            "src/twin-b.ts",
            "/unmentioned",
            "archiveOrder",
        ] {
            assert!(
                counted.contains(shortfall),
                "{shortfall} is missing: {counted}"
            );
        }
        for served in ["/served", "src/twin-a.ts", "createOrder"] {
            assert!(
                !counted.contains(served),
                "{served} is served by the index and must not be counted: {counted}"
            );
        }

        let unknown_state_rows = data
            .type_manifest
            .as_deref()
            .unwrap_or_default()
            .iter()
            .filter(|entry| entry.type_state == ManifestTypeState::Unknown)
            .count();
        assert_eq!(
            unknown_state_rows, 3,
            "the manifest's own state answers a different question on the same blob"
        );
        assert_ne!(
            unknown_state_rows, boundary.routes_without_response_type.total,
            "the two numbers are not interchangeable and this blob proves it \
             (carrick#1449); if they have converged, one definition has moved"
        );
    }

    /// The scan counts its losses while it still speaks in absolute paths, so
    /// the reasons are relativised on the way into the blob. An absolute runner
    /// path in the index is the leak carrick#599 exists to prevent, and the
    /// projection's own guard does not cover this block.
    #[test]
    fn a_lost_file_is_named_by_its_repo_relative_path() {
        use crate::cloud_storage::CloudRepoData;

        let repo_path = "/home/runner/work/acme-app/acme-app";
        let blob = serde_json::json!({
            "repo_name": "acme/app",
            "endpoints": [],
            "calls": [],
            "mounts": [],
            "apps": {},
            "imported_handlers": [],
            "function_definitions": {},
            "config_json": null,
            "package_json": null,
            "packages": null,
            "last_updated": "2026-01-01T00:00:00Z",
            "commit_hash": "abc1234"
        });
        let data: CloudRepoData = serde_json::from_value(blob).expect("the blob reads");
        let stats = ProcessingStats {
            files_analysis_failed: 1,
            errors: vec![format!(
                "Failed to analyze {repo_path}/src/dead.ts: gateway timeout"
            )],
            model_endpoints_dropped_unanchored: 1,
            model_endpoints_dropped_unanchored_sites: vec![format!(
                "{repo_path}/src/worker.ts:14 GET /metrics"
            )],
            ..Default::default()
        };

        let boundary = ServiceBoundary::collect(&data, &stats, &HashMap::new(), repo_path);
        assert_eq!(
            boundary.files_lost.reasons,
            vec!["Failed to analyze src/dead.ts: gateway timeout".to_string()]
        );
        // carrick#2382: the dropped rows are named relative to the repo.
        assert_eq!(
            boundary.model_endpoints_dropped_unanchored,
            Some(Counted::new(
                1,
                vec!["src/worker.ts:14 GET /metrics".to_string()]
            ))
        );
    }

    /// A file the parser refused is counted in `files_not_parsed`,
    /// by its repo-relative path and `does_not_parse`, and is in neither
    /// `files_lost` nor `final_losses`. A blob without the field reads as None.
    #[test]
    fn a_file_that_does_not_parse_is_counted_apart_on_the_blob() {
        let blob: crate::cloud_storage::CloudRepoData = serde_json::from_value(serde_json::json!({
            "repo_name": "acme/app", "service_name": "parse-count-boundary",
            "endpoints": [], "calls": [], "mounts": [], "apps": {},
            "imported_handlers": [], "function_definitions": {},
            "last_updated": "2026-01-01T00:00:00Z", "commit_hash": "abc1234"
        }))
        .unwrap();
        crate::scan_health::forget_service_losses(Some("parse-count-boundary"));
        crate::current_service::sync_scope(Some("parse-count-boundary".to_string()), || {
            crate::scan_health::record_unread_source(
                "/work/app/types/broken.d.ts",
                crate::findings::FileNotReadReason::DoesNotParse,
            );
            crate::scan_health::record_unread_source(
                "/work/app/data.ts",
                crate::findings::FileNotReadReason::NotUtf8Text,
            );
        });
        let stats = ProcessingStats::default();
        let boundary = ServiceBoundary::collect(&blob, &stats, &HashMap::new(), "/work/app");
        crate::scan_health::forget_service_losses(Some("parse-count-boundary"));
        let written = serde_json::to_value(&boundary).unwrap();
        assert_eq!(
            written["files_not_parsed"],
            serde_json::json!({"total": 1, "reasons": ["types/broken.d.ts: does_not_parse"]})
        );
        assert_eq!(written["files_lost"]["total"], 0);
        assert!(
            written["files_lost"].get("reasons").is_none(),
            "{written:#}"
        );
        assert_eq!(written["final_losses"]["total"], 0);
        let mut older = written.clone();
        older.as_object_mut().unwrap().remove("files_not_parsed");
        let older: ServiceBoundary = serde_json::from_value(older).unwrap();
        assert_eq!(older.files_not_parsed, None);
    }

    /// carrick#4226: a declaration text that did not parse is on the blob as
    /// one counted reason, texts that parsed as a known zero, and a blob
    /// without the key reads as `None`. Only a failure prints.
    #[test]
    fn a_declaration_text_that_did_not_parse_is_counted_on_the_blob() {
        let mut boundary = ServiceBoundary::default();
        assert_eq!(boundary.declarations_unparsed, None);
        assert!(
            serde_json::to_value(&boundary)
                .unwrap()
                .get("declarations_unparsed")
                .is_none()
        );
        boundary.declarations_unparsed = Some(Counted::default());
        assert!(
            boundary
                .lines("app")
                .iter()
                .all(|line| !line.contains("did not parse")),
            "{:?}",
            boundary.lines("app")
        );
        boundary.declarations_unparsed = Some(Counted::from_reasons(vec![
            "bundle: line 2, column 13: Expected '{', got 'ident'".to_string(),
        ]));
        let written = serde_json::to_value(&boundary).unwrap();
        assert_eq!(
            written["declarations_unparsed"],
            serde_json::json!({"total": 1, "reasons": ["bundle: line 2, column 13: Expected '{', got 'ident'"]})
        );
        assert!(
            boundary
                .lines("app")
                .iter()
                .any(|line| line.contains("did not parse (bundle: line 2")),
            "{:?}",
            boundary.lines("app")
        );
        let mut older = written;
        older
            .as_object_mut()
            .unwrap()
            .remove("declarations_unparsed");
        let older: ServiceBoundary = serde_json::from_value(older).unwrap();
        assert_eq!(older.declarations_unparsed, None);
    }

    /// carrick#4247: a walk that wrote no rows is on the blob as one counted
    /// reason, a walk that wrote them as a known zero, and a blob without the
    /// key reads as `None`. Only a loss prints.
    #[test]
    fn a_walk_that_wrote_no_rows_is_counted_on_the_blob() {
        let mut boundary = ServiceBoundary::default();
        assert_eq!(boundary.walk_rows_lost, None);
        assert!(
            serde_json::to_value(&boundary)
                .unwrap()
                .get("walk_rows_lost")
                .is_none()
        );
        boundary.walk_rows_lost = Some(Counted::default());
        assert!(
            boundary
                .lines("app")
                .iter()
                .all(|line| !line.contains("No compiler rows")),
            "{:?}",
            boundary.lines("app")
        );
        boundary.walk_rows_lost = Some(Counted::new(
            1,
            vec!["the compiler walk failed".to_string()],
        ));
        let written = serde_json::to_value(&boundary).unwrap();
        assert_eq!(
            written["walk_rows_lost"],
            serde_json::json!({"total": 1, "reasons": ["the compiler walk failed"]})
        );
        assert!(
            boundary.lines("app").iter().any(|line| line
                .contains("No compiler rows for this service because the compiler walk failed.")),
            "{:?}",
            boundary.lines("app")
        );
        let mut older = written;
        older.as_object_mut().unwrap().remove("walk_rows_lost");
        let older: ServiceBoundary = serde_json::from_value(older).unwrap();
        assert_eq!(older.walk_rows_lost, None);
    }

    /// carrick#2488: a file lost for good is named apart on the blob, by its
    /// repo-relative path and the code it ended on, spelled as the shared
    /// contract (`tests/fixtures/final-losses/contract.json`) spells it. An
    /// owed loss of the same service is not among them.
    #[test]
    fn a_final_loss_is_named_apart_on_the_blob() {
        use crate::cloud_storage::CloudRepoData;
        use crate::scan_health::LossReason;

        const SERVICE: &str = "final-loss-boundary";
        let repo_path = "/home/runner/work/acme-app/acme-app";
        let contract: serde_json::Value =
            serde_json::from_str(include_str!("../tests/fixtures/final-losses/contract.json"))
                .unwrap();
        let lost = &contract["write"]["final_losses"][0];
        crate::scan_health::forget_service_losses(Some(SERVICE));
        crate::current_service::sync_scope(Some(SERVICE.to_string()), || {
            crate::scan_health::record_unanalysed_file(
                &format!("{repo_path}/{}", lost["path"].as_str().unwrap()),
                &LossReason {
                    code: lost["reason"].as_str().unwrap().to_string(),
                    is_final: true,
                },
            );
            crate::scan_health::record_unanalysed_file(
                &format!("{repo_path}/src/dead.ts"),
                &LossReason::owed("gateway_error"),
            );
        });
        let data: CloudRepoData = serde_json::from_value(serde_json::json!({
            "repo_name": "acme/app",
            "service_name": SERVICE,
            "endpoints": [], "calls": [], "mounts": [], "apps": {},
            "imported_handlers": [], "function_definitions": {},
            "last_updated": "2026-01-01T00:00:00Z",
            "commit_hash": "abc1234"
        }))
        .expect("the blob reads");

        let boundary = ServiceBoundary::collect(
            &data,
            &ProcessingStats::default(),
            &HashMap::new(),
            repo_path,
        );
        crate::scan_health::forget_service_losses(Some(SERVICE));
        let written = serde_json::to_value(&boundary).unwrap();
        assert_eq!(
            written["final_losses"], contract["boundary"]["final_losses"],
            "{written:#}"
        );

        // A service that lost nothing for good says so, rather than leaving
        // the reader to guess: absent is a blob that did not count.
        let none = ServiceBoundary::collect(
            &data,
            &ProcessingStats::default(),
            &HashMap::new(),
            repo_path,
        );
        assert_eq!(none.final_losses, Some(Counted::default()));
        let mut older = serde_json::to_value(&none).unwrap();
        older.as_object_mut().unwrap().remove("final_losses");
        let older: ServiceBoundary = serde_json::from_value(older).unwrap();
        assert_eq!(older.final_losses, None, "an older blob did not count them");
    }

    /// carrick#5824. A service that holds component files states how many and
    /// names them; one that holds none states 0; a service whose walk was not
    /// recorded, and a blob from before the field, state nothing.
    #[test]
    fn component_files_are_counted_on_the_blob_and_absent_is_not_zero() {
        const REPO: &str = "/work/app";
        let blob = |service: &str| -> crate::cloud_storage::CloudRepoData {
            serde_json::from_value(serde_json::json!({
                "repo_name": "acme/app", "service_name": service,
                "endpoints": [], "calls": [], "mounts": [], "apps": {},
                "imported_handlers": [], "function_definitions": {},
                "last_updated": "2026-01-01T00:00:00Z", "commit_hash": "abc1234"
            }))
            .unwrap()
        };
        let record = |service: &str, files: &[&str]| {
            let files: Vec<std::path::PathBuf> = files.iter().map(Into::into).collect();
            crate::current_service::sync_scope(Some(service.to_string()), || {
                crate::scan_health::record_component_files_unread(&files);
            });
        };
        record(
            "components-some",
            &["/work/app/src/Cart.vue", "/work/app/src/Menu.vue"],
        );
        record("components-none", &[]);
        let collect = |service: &str| {
            ServiceBoundary::collect(
                &blob(service),
                &ProcessingStats::default(),
                &HashMap::new(),
                REPO,
            )
        };
        let (some, none, unknown) = (
            collect("components-some"),
            collect("components-none"),
            collect("components-unrecorded"),
        );
        assert_eq!(
            serde_json::to_value(&some).unwrap()["component_files_unread"],
            serde_json::json!({
                "total": 2,
                "reasons": [
                    "src/Cart.vue: component_file_unread",
                    "src/Menu.vue: component_file_unread"
                ]
            })
        );
        assert_eq!(none.component_files_unread, Some(Counted::default()));
        assert_eq!(unknown.component_files_unread, None);
        let older = serde_json::to_value(&unknown).unwrap();
        assert!(older.get("component_files_unread").is_none(), "{older:#}");
        let older: ServiceBoundary = serde_json::from_value(older).unwrap();
        assert_eq!(older.component_files_unread, None);

        assert_eq!(component_files_in([&some, &none, &older]), Some(2));
        assert_eq!(component_files_in([&none]), Some(0));
        assert_eq!(component_files_in([&older]), None);
    }

    /// A route the analysis states sends no body (a redirect, a 204) has no
    /// response contract to resolve. It is counted in `routes_without_body`,
    /// not as a missing response type (carrick#1159). The file_results key is
    /// absolute, as the full scan passes it; the operation row is relative.
    #[test]
    fn routes_that_send_no_body_are_counted_apart_from_missing_types() {
        use crate::agents::file_analyzer_agent::FileAnalysisResult;
        use crate::analyzer::ApiEndpointDetails;
        use crate::operation::OperationKey;

        let repo_path = "/work/acme";
        let endpoint = |method: &str, path: &str, site: &str| ApiEndpointDetails {
            key: OperationKey::http(method, path.to_string()),
            file_path: std::path::PathBuf::from(site),
            ..Default::default()
        };
        let data = CloudRepoData {
            endpoints: vec![
                endpoint("GET", "/login", "src/routes.ts:4"),
                endpoint("GET", "/users", "src/routes.ts:9"),
            ],
            ..serde_json::from_value(serde_json::json!({
                "repo_name": "acme/app", "endpoints": [], "calls": [], "mounts": [],
                "apps": {}, "imported_handlers": [], "function_definitions": {},
                "last_updated": "2026-01-01T00:00:00Z", "commit_hash": "abc1234"
            }))
            .expect("the blob reads")
        };
        let row = |line: u32, style: &str| {
            serde_json::json!({
                "candidate_id": format!("span:{line}"), "line_number": line,
                "owner_node": "app", "method": "GET", "path": "/x",
                "handler_name": "anonymous", "pattern_matched": ".get(",
                "payload_expression_text": null, "payload_expression_line": null,
                "response_expression_text": null, "response_expression_line": null,
                "primary_type_symbol": null, "type_import_source": null,
                "emission_style": style
            })
        };
        let result: FileAnalysisResult = serde_json::from_value(serde_json::json!({
            "mounts": [], "data_calls": [],
            "endpoints": [row(4, "no-payload"), row(9, "imperative-send")]
        }))
        .expect("the analysis reads");
        let file_results = HashMap::from([(format!("{repo_path}/src/routes.ts"), result)]);

        let boundary =
            ServiceBoundary::collect(&data, &ProcessingStats::default(), &file_results, repo_path);
        assert_eq!(
            boundary.routes_without_response_type.reasons,
            vec!["http|GET|/users (src/routes.ts:9)".to_string()]
        );
        assert_eq!(
            boundary.routes_without_body,
            Some(Counted::from_reasons(vec![
                "http|GET|/login (src/routes.ts:4)".to_string()
            ]))
        );
        assert!(
            boundary
                .lines("orders")
                .iter()
                .any(|line| line.contains("1 route(s) that send no response body")),
        );
    }

    /// carrick#1945: a call to a route of its own service has type entries
    /// and a pair, so one with no resolved expected type is a shortfall like
    /// any other call's. The count that set these calls apart while nothing
    /// compared them (carrick#1944) is gone, and a boundary never writes it.
    #[test]
    fn a_call_to_an_own_route_without_a_type_is_counted_with_the_other_calls() {
        use crate::analyzer::ApiEndpointDetails;
        use crate::mount_graph::{DataFetchingCall, MountGraph};
        use crate::operation::OperationKey;

        let call = |method: &str, path: &str, site: &str| ApiEndpointDetails {
            key: OperationKey::http(method, path.to_string()),
            file_path: std::path::PathBuf::from(site),
            ..Default::default()
        };
        let mut graph = MountGraph::new();
        graph.data_calls.push(DataFetchingCall {
            procedure: None,
            method: "GET".to_string(),
            target_url: "/api/items".to_string(),
            canonical_path: "/api/items".to_string(),
            client: "fetch(".to_string(),
            file_location: "app/page.tsx:4".to_string(),
            call_kind: None,
            repo_name: None,
            service_name: None,
            host: None,
            line: None,
            base: None,
            consumers_not_resolved: None,
            resolution_source: None,
            dispatch: None,
            role: None,
            reaches_request: None,
            library_semantics: Vec::new(),
            own_route: true,
            static_asset: None,
            claim: None,
        });
        let data = CloudRepoData {
            calls: vec![
                call("GET", "/api/items", "app/page.tsx:4"),
                call("GET", "/billing/invoices", "lib/billing.ts:7"),
            ],
            mount_graph: Some(graph),
            ..serde_json::from_value(serde_json::json!({
                "repo_name": "acme/app", "endpoints": [], "calls": [], "mounts": [],
                "apps": {}, "imported_handlers": [], "function_definitions": {},
                "last_updated": "2026-01-01T00:00:00Z", "commit_hash": "abc1234"
            }))
            .expect("the blob reads")
        };

        let boundary =
            ServiceBoundary::collect(&data, &ProcessingStats::default(), &HashMap::new(), "/repo");

        assert_eq!(
            boundary.calls_without_expected_type,
            Counted::from_reasons(vec![
                "http|GET|/api/items (app/page.tsx:4)".to_string(),
                "http|GET|/billing/invoices (lib/billing.ts:7)".to_string(),
            ])
        );
        let written = serde_json::to_value(&boundary).unwrap();
        assert!(
            written.get("own_route_calls_not_compared").is_none(),
            "{written}"
        );
        assert!(
            !boundary
                .lines("app")
                .iter()
                .any(|line| line.contains("own route")),
            "{:?}",
            boundary.lines("app")
        );
    }

    /// carrick#3809: a tRPC procedure call states its key, not a path, and its
    /// types come from the router, so it is neither an unread call path nor a
    /// call with no expected type. Only the plain HTTP call is counted.
    #[test]
    fn a_procedure_call_is_not_an_unknown_path_or_an_untyped_call() {
        use crate::analyzer::ApiEndpointDetails;
        use crate::operation::OperationKey;

        let call = |path: &str, site: &str, procedure| ApiEndpointDetails {
            procedure,
            key: OperationKey::http("GET", path.to_string()),
            file_path: std::path::PathBuf::from(site),
            ..Default::default()
        };
        let procedure = carrick_match::ProcedureKey {
            path: "orders.list".to_string(),
            router: carrick_match::RouterId::default(),
        };
        let data = CloudRepoData {
            calls: vec![
                call("/:base/:rest", "src/http.ts:3", None),
                call("/:base/:rest", "src/trpc.ts:8", Some(procedure)),
            ],
            ..serde_json::from_value(serde_json::json!({
                "repo_name": "acme/app", "endpoints": [], "calls": [], "mounts": [],
                "apps": {}, "imported_handlers": [], "function_definitions": {},
                "last_updated": "2026-01-01T00:00:00Z", "commit_hash": "abc1234"
            }))
            .expect("the blob reads")
        };

        let boundary =
            ServiceBoundary::collect(&data, &ProcessingStats::default(), &HashMap::new(), "/repo");

        assert_eq!(boundary.unknown_call_paths.total, 1, "{boundary:?}");
        assert_eq!(
            boundary.calls_without_expected_type.total, 1,
            "{boundary:?}"
        );
    }

    #[test]
    fn the_printed_block_states_the_commit_and_only_the_non_zero_counts() {
        let mut boundary = ServiceBoundary {
            commit_hash: "0123456789abcdef".to_string(),
            files_attempted: 12,
            ..Default::default()
        };
        let clean = boundary.lines("orders");
        assert_eq!(clean.len(), 1, "nothing unclassified, one line: {clean:?}");
        assert!(clean[0].contains("orders at 0123456"));

        boundary.unknown_call_paths = Counted::from_reasons(vec![
            "GET /${base} (src/a.ts:4)".to_string(),
            "GET /${base} (src/b.ts:9)".to_string(),
        ]);
        boundary.bare_checkout = true;
        let stated = boundary.lines("orders");
        assert!(stated.iter().any(|line| line.contains("2 indexed call(s)")));
        assert!(
            stated
                .iter()
                .any(|line| line.contains("e.g. GET /${base} (src/a.ts:4)")),
            "a count names one of the things it counts: {stated:?}"
        );
        assert!(stated.iter().any(|line| line.contains("bare checkout")));
    }

    /// `unread_sites` is the one answer for HTTP sites the fact layer did not
    /// read; the route-literal count was a second reader of that question and
    /// is gone from the printed lines. Its two fields stay on the blob as 0 and
    /// `[]` (carrick#3762 broke 0.3.153 readers, which require the count), and
    /// nothing reads them: a blob that carries a count reads and prints nothing.
    #[test]
    fn a_boundary_writes_the_retired_literal_fields_as_zero_and_reads_none() {
        let value = serde_json::to_value(ServiceBoundary::default()).unwrap();
        assert_eq!(value["unemitted_literal_candidates"], serde_json::json!(0));
        assert_eq!(value["unemitted_literal_sites"], serde_json::json!([]));

        let mut old = value.clone();
        old["unemitted_literal_candidates"] = serde_json::json!(4);
        old["unemitted_literal_sites"] = serde_json::json!(["src/a.ts:4"]);
        let read: ServiceBoundary = serde_json::from_value(old).unwrap();
        let lines = read.lines("gateway");
        assert!(
            !lines.iter().any(|line| line.contains("route-literal")),
            "{lines:?}"
        );
    }

    /// carrick#2382: a model endpoint dropped for an id that names no listed
    /// site is counted and named, and a blob from a scanner that did not count
    /// it reads as `None`, not as zero.
    #[test]
    fn a_dropped_model_endpoint_is_printed_and_an_old_blob_reads_as_not_counted() {
        let mut boundary = ServiceBoundary {
            commit_hash: "0123456".to_string(),
            model_endpoints_dropped_unanchored: Some(Counted::new(
                2,
                vec!["src/worker.ts:14 GET /metrics".to_string()],
            )),
            ..Default::default()
        };
        let lines = boundary.lines("worker");
        assert!(
            lines.contains(
                &"  2 route(s) found by analysis but left out of the index: their registration site could not be located (e.g. src/worker.ts:14 GET /metrics)"
                    .to_string()
            ),
            "{lines:?}"
        );
        let json = serde_json::to_string(&boundary).unwrap();
        assert!(
            json.contains("\"model_endpoints_dropped_unanchored\":{\"total\":2,"),
            "{json}"
        );

        boundary.model_endpoints_dropped_unanchored = Some(Counted::default());
        assert_eq!(
            boundary.lines("worker").len(),
            1,
            "a counted zero prints nothing"
        );

        let mut old: serde_json::Value = serde_json::to_value(&boundary).unwrap();
        old.as_object_mut()
            .unwrap()
            .remove("model_endpoints_dropped_unanchored");
        let parsed: ServiceBoundary = serde_json::from_value(old).unwrap();
        assert_eq!(parsed.model_endpoints_dropped_unanchored, None);
        assert!(
            !serde_json::to_string(&parsed)
                .unwrap()
                .contains("model_endpoints_dropped_unanchored")
        );
    }

    /// The reason a service's types are thin is printed, once. A scan that
    /// recorded a stage keeps the line that names the stage; a scan that
    /// recorded only the sentence prints the sentence (carrick#997 item 3).
    #[test]
    fn a_degraded_type_pass_states_its_reason_once() {
        let mut boundary = ServiceBoundary {
            commit_hash: "0123456".to_string(),
            type_extraction_status: Some("machinery unwrapping disabled this run".to_string()),
            ..Default::default()
        };
        let lines = boundary.lines("gateway");
        assert_eq!(
            lines
                .iter()
                .filter(|line| line.contains("machinery unwrapping"))
                .count(),
            1,
            "{lines:?}"
        );
        assert!(
            lines.iter().any(|line| line.contains("warning:")),
            "{lines:?}"
        );

        boundary.types_degraded = Some(TypeDegradation {
            stage: "spawn".to_string(),
            detail: "sidecar unavailable".to_string(),
        });
        let lines = boundary.lines("gateway");
        assert!(
            lines
                .iter()
                .any(|line| line.contains("types degraded at spawn")),
            "{lines:?}"
        );
        assert!(
            !lines.iter().any(|line| line.contains("warning:")),
            "one event, one line: {lines:?}"
        );
    }

    /// `0 route(s) 0 call(s)` reads the same for a service with no API and for
    /// one whose every candidate is waiting for the paid scan. A blob that
    /// predates the count says nothing rather than zero (carrick#997 item 8).
    #[test]
    fn what_is_waiting_for_the_model_is_a_sentence_or_nothing() {
        let mut boundary = ServiceBoundary::default();
        assert_eq!(boundary.awaiting_model(), None, "never counted");
        boundary.candidates_awaiting_model = Some(0);
        assert_eq!(boundary.awaiting_model(), None, "counted none");
        boundary.candidates_awaiting_model = Some(8);
        assert_eq!(
            boundary.awaiting_model().as_deref(),
            Some("8 candidate(s) waiting for Carrick's cloud scan")
        );
    }

    /// carrick#2021, the index side of the count. A boundary written before
    /// the count existed carries no block and reads back as not counted; a
    /// counted boundary carries the block, `{}` when no limit ran out, and
    /// each kind that did under its own name. The block is folded from the
    /// service's own analysis and from the check, and printed one line per
    /// kind that ran out.
    #[test]
    fn the_time_limits_that_ran_out_are_written_by_kind_and_absent_is_not_zero() {
        use crate::time_limits::{TimeLimit, TimeLimitsRunOut};

        let older: ServiceBoundary =
            serde_json::from_value(serde_json::to_value(ServiceBoundary::default()).unwrap())
                .unwrap();
        assert_eq!(older.time_limits_run_out, None, "not counted");
        assert!(
            serde_json::to_value(&older)
                .unwrap()
                .get("time_limits_run_out")
                .is_none(),
            "a boundary that did not count writes nothing"
        );

        let mut boundary = ServiceBoundary {
            commit_hash: "0123456".to_string(),
            ..Default::default()
        };
        boundary.fold_time_limits(&TimeLimitsRunOut::default());
        boundary.fold_time_limits(&TimeLimitsRunOut::default());
        let counted = serde_json::to_value(&boundary).unwrap();
        assert_eq!(counted["time_limits_run_out"], serde_json::json!({}));
        assert_eq!(boundary.lines("web").len(), 1, "nothing ran out, no line");

        let mut analysed = TimeLimitsRunOut::default();
        analysed.add(TimeLimit::LibraryChecks, 4);
        let mut checked = TimeLimitsRunOut::default();
        checked.add(TimeLimit::Retype, 312);
        boundary.fold_time_limits(&analysed);
        boundary.fold_time_limits(&checked);
        let value = serde_json::to_value(&boundary).unwrap();
        assert_eq!(
            value["time_limits_run_out"],
            serde_json::json!({ "retype": 312, "library_checks": 4 })
        );
        let read: ServiceBoundary = serde_json::from_value(value.clone()).unwrap();
        assert_eq!(read, boundary);
        let lines = boundary.lines("web");
        assert!(
            lines.contains(&"  312 response checks not reached: retype time limit".to_string())
                && lines.contains(
                    &"  4 library checks not reached: library check time limit".to_string()
                ),
            "{lines:?}"
        );
    }

    /// carrick#2496. A boundary written before the count existed reads back as
    /// not counted and writes nothing; a counted one (zero included, "asked,
    /// none left") writes the number under its own name.
    #[test]
    fn library_packages_pending_is_additive_and_absent_is_not_zero() {
        let old = serde_json::to_value(ServiceBoundary::default()).unwrap();
        assert!(old.get("library_packages_pending").is_none());
        assert!(old.get("library_packages_failed").is_none());
        let read: ServiceBoundary = serde_json::from_value(old).unwrap();
        assert_eq!(read.library_packages_pending, None);
        assert_eq!(read.library_packages_failed, None);
        for count in [0usize, 3] {
            let boundary = ServiceBoundary {
                library_packages_pending: Some(count),
                library_packages_failed: Some(count + 1),
                ..Default::default()
            };
            let value = serde_json::to_value(&boundary).unwrap();
            assert_eq!(value["library_packages_pending"], count);
            assert_eq!(value["library_packages_failed"], count + 1);
            let read: ServiceBoundary = serde_json::from_value(value).unwrap();
            assert_eq!(read, boundary);
        }
    }

    fn unprepared_service(name: &str, directory: &str) -> crate::config::Config {
        crate::config::Config {
            service_name: Some(name.to_string()),
            directory: Some(directory.to_string()),
            ..Default::default()
        }
    }

    fn blob_for(service: &str) -> CloudRepoData {
        serde_json::from_value(serde_json::json!({
            "repo_name": "acme/app", "service_name": service, "endpoints": [], "calls": [],
            "mounts": [], "apps": {}, "imported_handlers": [], "function_definitions": {},
            "last_updated": "2026-01-01T00:00:00Z", "commit_hash": "abc1234"
        }))
        .expect("the blob reads")
    }

    fn collected(service: &str) -> ServiceBoundary {
        ServiceBoundary::collect(
            &blob_for(service),
            &ProcessingStats::default(),
            &HashMap::new(),
            "/repo",
        )
    }

    fn put(root: &std::path::Path, relative: &str, contents: &str) {
        let path = root.join(relative);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, contents).unwrap();
    }

    /// carrick#2556: a scan over an unprepared tree under the override puts
    /// the pre-flight's own rows on each service's boundary, and a service
    /// the pre-flight cleared states an empty list.
    #[test]
    #[serial_test::serial(allow_unprepared)]
    fn an_allowed_unprepared_scan_names_each_service_it_scanned_bare() {
        let repo = tempfile::TempDir::new().unwrap();
        let root = repo.path();
        put(
            root,
            "a/package.json",
            r#"{"dependencies":{"express":"4"}}"#,
        );
        put(root, "a/package-lock.json", "{}");
        put(
            root,
            "b/package.json",
            r#"{"dependencies":{"express":"4"}}"#,
        );
        let services = [unprepared_service("a", "a"), unprepared_service("b", "b")];

        // SAFETY: serialised on the key every test that reads this variable uses.
        unsafe { std::env::set_var(crate::preflight::ALLOW_ENV, "1") };
        let verdict = crate::preflight::require_prepared(root, &services);
        unsafe { std::env::remove_var(crate::preflight::ALLOW_ENV) };
        assert!(verdict.is_ok(), "the override lets the scan go on");

        assert_eq!(
            collected("a").unprepared,
            Some(vec![crate::preflight::UnpreparedRow::Dependencies {
                install_root: "a".to_string(),
                lockfile: "package-lock.json".to_string(),
            }])
        );
        assert_eq!(collected("b").unprepared, Some(vec![]));
        assert_eq!(
            collected("unknown").unprepared,
            Some(vec![]),
            "a service the pre-flight did not list found nothing"
        );
    }

    #[test]
    #[serial_test::serial(allow_unprepared)]
    fn a_mapping_to_an_absent_directory_is_one_mapping_row() {
        let repo = tempfile::TempDir::new().unwrap();
        let root = repo.path();
        put(
            root,
            "deno.jsonc",
            r#"{"imports":{"@generated-client/": "./src/generated/client/"}}"#,
        );
        put(
            root,
            "src/app.ts",
            "import { db } from '@generated-client/db';\nexport const a = db;",
        );
        unsafe { std::env::set_var(crate::preflight::ALLOW_ENV, "1") };
        let verdict = crate::preflight::require_prepared(root, &[unprepared_service("api", ".")]);
        unsafe { std::env::remove_var(crate::preflight::ALLOW_ENV) };
        assert!(verdict.is_ok());
        assert_eq!(
            collected("api").unprepared,
            Some(vec![crate::preflight::UnpreparedRow::Mapping {
                declared_by: "@generated-client/".to_string(),
                target: "src/generated/client".to_string(),
            }])
        );
    }

    /// A blob without the key reads as "not stated" and writes back without
    /// it; the rows never reach the printed block.
    #[test]
    fn the_unprepared_key_is_optional_and_never_printed() {
        let old = serde_json::to_value(ServiceBoundary::default()).unwrap();
        assert!(old.get("unprepared").is_none(), "None is not serialised");
        let read: ServiceBoundary = serde_json::from_value(old).unwrap();
        assert_eq!(read.unprepared, None);

        let ran_and_found_none = ServiceBoundary {
            unprepared: Some(vec![]),
            ..Default::default()
        };
        assert_eq!(
            serde_json::to_value(&ran_and_found_none).unwrap(),
            serde_json::to_value(ServiceBoundary::default()).unwrap(),
            "a prepared tree writes the blob it always wrote"
        );

        let mut stated = read.clone();
        stated.unprepared = Some(vec![crate::preflight::UnpreparedRow::Dependencies {
            install_root: ".".to_string(),
            lockfile: "package-lock.json".to_string(),
        }]);
        let value = serde_json::to_value(&stated).unwrap();
        assert_eq!(
            value["unprepared"],
            serde_json::json!([{"kind":"dependencies","install_root":".","lockfile":"package-lock.json"}])
        );
        assert_eq!(stated.lines("svc"), read.lines("svc"));
    }

    /// The boundary of a blob that carries unread sites, read through
    /// `collect` as a scan does, and the lines both ports print for it. The
    /// JSON this writes is `boundary.expected.json`: the npm port renders the
    /// same boundary and must say the same lines
    /// (`npm/carrick/test/render.test.ts`). Set `CARRICK_WRITE_FIXTURES=1` to
    /// rewrite it; otherwise the committed file must equal what this reads.
    #[test]
    fn an_unread_site_count_is_a_boundary_line() {
        let row = |file: &str, line: u32, reason: &str| {
            serde_json::json!({
                "file": file, "line": line, "span_start": line * 10,
                "span_end": line * 10 + 5, "reason": reason,
                "slot": "callee", "depth": 0
            })
        };
        let blob = serde_json::json!({
            "repo_name": "acme/app", "endpoints": [], "calls": [], "mounts": [],
            "apps": {}, "imported_handlers": [], "function_definitions": {},
            "config_json": null, "package_json": null, "packages": null,
            "last_updated": "2026-01-01T00:00:00Z", "commit_hash": "abc1234def",
            "unread_sites": [
                row("src/value-callee.ts", 4, "value_callee"),
                row("src/recursion.ts", 9, "recursion"),
            ],
            "unread_sites_total": 5,
        });
        let data: CloudRepoData = serde_json::from_value(blob).expect("the blob reads");
        let stats = ProcessingStats {
            files_model_dispatched: 3,
            ..ProcessingStats::default()
        };
        let mut boundary = ServiceBoundary::collect(&data, &stats, &HashMap::new(), "/repo");
        // The other counts both ports print, so one fixture holds every line
        // they share.
        boundary.files_lost = Counted::new(1, vec!["src/a.ts: parse error".to_string()]);
        boundary.sdk_unresolved = Counted::new(2, vec!["@acme/sdk ×2: no surface".to_string()]);
        boundary.routes_without_body = Some(Counted::new(1, vec!["GET /health".to_string()]));

        let lines = boundary.lines("svc");
        assert_eq!(
            boundary.unread_sites.as_ref().map(|count| count.total),
            Some(5),
            "the exact total, not the rows listed"
        );
        let unread = lines
            .iter()
            .find(|line| line.contains("could not resolve to a target"))
            .expect("an unread line");
        assert_eq!(
            unread,
            "  5 call site(s) Carrick could not resolve to a target; a row may be a call inside the service (e.g. src/value-callee.ts:4: the function called is a value in this code, and Carrick found no function behind it)"
        );

        let expected = serde_json::json!({
            "service": "svc",
            "boundary": boundary,
            "lines": lines,
        });
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/unread-sites/boundary.expected.json");
        let text = format!("{}\n", serde_json::to_string_pretty(&expected).unwrap());
        if std::env::var_os("CARRICK_WRITE_FIXTURES").is_some() {
            std::fs::write(&path, &text).unwrap();
        }
        assert_eq!(
            std::fs::read_to_string(&path).unwrap_or_default(),
            text,
            "{} is stale: rerun with CARRICK_WRITE_FIXTURES=1",
            path.display()
        );

        // A blob with no key states nothing, and says nothing.
        let mut old = data.clone();
        old.unread_sites = None;
        old.unread_sites_total = None;
        let none = ServiceBoundary::collect(&old, &stats, &HashMap::new(), "/repo");
        assert!(none.unread_sites.is_none());
        assert!(
            !none
                .lines("svc")
                .iter()
                .any(|l| l.contains("could not resolve to a target"))
        );
    }

    /// The wire shape the cloud reader expects, byte for byte.
    #[test]
    fn each_unprepared_row_kind_serialises_to_its_exact_wire_json() {
        let rows = vec![
            crate::preflight::UnpreparedRow::Dependencies {
                install_root: ".".to_string(),
                lockfile: "package-lock.json".to_string(),
            },
            crate::preflight::UnpreparedRow::Mapping {
                declared_by: "@app/client".to_string(),
                target: "src/generated/client".to_string(),
            },
        ];
        assert_eq!(
            serde_json::to_string(&rows).unwrap(),
            r#"[{"kind":"dependencies","install_root":".","lockfile":"package-lock.json"},{"kind":"mapping","declared_by":"@app/client","target":"src/generated/client"}]"#
        );
    }
}
