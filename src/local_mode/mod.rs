//! Local read-only mode: `carrick index | touch | check | refresh` (carrick#708).
//!
//! Local scans recompute deterministic facts without model calls or uploads.
//! Explicit index/refresh commands may read authenticated hosted indexes and
//! replay unchanged files' model answers through the incremental pipeline.
//! Hosted-only repositories participate in matching and type checks; local
//! navigation remains restricted to files in the selected workspace.
//!
//! `index` and `refresh` write; `touch` and `check` only read, in well under
//! the 300 ms an editor hook can afford, because everything they answer was
//! computed at index time. The exception is `check --recheck`, which re-judges
//! one edited file from the working tree inside a budget and still writes
//! nothing (carrick#1036, [`recheck`]).
//!
//! The output contract these commands print — the `carrick.check/0` JSON and
//! the human form beside it — is `docs/local-mode-output.md`. It is read by
//! surfaces outside this repo, so fields are added there, never renamed.

use std::path::Path;

mod changed;
mod checkout;
pub mod cli;
pub(crate) mod contract;
mod held_programs;
pub(crate) mod hosted;
pub(crate) mod index;
pub(crate) mod jobs;
mod join;
mod kept_reads;
mod matched;
pub(crate) mod query;
mod read_model;
mod reads_same;
pub(crate) mod recheck;
pub(crate) mod scan_state;
pub(crate) mod similar;
mod unread;
mod uses;
mod workspace;

pub use join::{JoinTypeCheck, LocalJoin};

/// Set to `1` to run the pipeline with its model stage switched off: no
/// framework detection, no guidance, no file-analyzer dispatch. Deterministic
/// rows are emitted exactly as they are on every other path — a file that is
/// not dispatched is not a file that failed, so `scan_health` records nothing
/// and the run does not report a partial index.
pub const NO_MODEL_ENV: &str = "CARRICK_NO_MODEL";

/// Set to `1` to stop a scan uploading the index it builds.
///
/// One caller: a resume that found the cloud holding a NEWER index than the
/// commit it is finishing at. The local read model is worth building — it is
/// what `carrick check` answers from — but replacing a newer stored index with
/// an older one is not (carrick#1229).
pub const SKIP_UPLOAD_ENV: &str = "CARRICK_SKIP_UPLOAD";

/// Why a run that skipped its upload ended: the `reason` on `close-scan`.
///
/// The same fact as [`SKIP_UPLOAD_ENV`], which has one setter, so the token
/// lives beside it rather than at the call site that sends it. A
/// `[a-z_]{1,64}` token; the cloud records anything else as `unspecified`
/// (carrick#1262).
pub const SUPERSEDED_REASON: &str = "superseded";

/// Set to a path to make a cross-repo run write [`LocalJoin`] there and exit
/// instead of printing the report. The local indexer's join phase.
pub const JOIN_OUT_ENV: &str = "CARRICK_LOCAL_JOIN_OUT";

/// Set to `1` to skip signature inference (`signature_pass`).
///
/// A scan pays the sidecar once per unannotated parameter and return slot in
/// the whole repo to compose `FunctionDefinition.signature`, which serves the
/// hosted function index and nothing a contract verdict reads. Measured on a
/// 123-file package: 4 s of scan and 9 s of signature inference (carrick#1036).
/// The re-check behind an edit sets this because it has ten seconds for the
/// whole answer and reads no signature. A run that uploads to the hosted index
/// ignores it, with one warning, so main never stores `unknown` signatures.
pub const SKIP_SIGNATURES_ENV: &str = "CARRICK_SKIP_SIGNATURES";

/// Set to `1` to run with no per-file reader answer at all: no file is sent
/// to the reader, and no previous generation's reader answer is replayed or
/// carried onto edited lines. The state after the reader is deleted, read
/// only by the compare of the model-built index plan (section 8): without
/// it, a no-model scan replays the stored reader answers and the compare
/// passes by construction.
pub const READER_OFF_ENV: &str = "CARRICK_READER_OFF";

/// Whether this process reads no per-file reader answer ([`READER_OFF_ENV`]).
pub fn reader_off() -> bool {
    std::env::var(READER_OFF_ENV).as_deref() == Ok("1")
}

/// Whether this process runs without its model stage. Read from the
/// environment rather than threaded through the pipeline because the local
/// indexer drives the scan as a subprocess, exactly as the offline eval
/// harness does.
pub fn no_model() -> bool {
    std::env::var(NO_MODEL_ENV).as_deref() == Ok("1")
}

/// Whether this process composes signatures without asking the sidecar to
/// infer the slots the source left unannotated. See [`SKIP_SIGNATURES_ENV`].
pub fn skip_signature_inference() -> bool {
    // A dispatched run composes no signatures for the same reason it generates
    // no intents: it writes no index for them to live in, and inferring the
    // slots the source left unannotated is a sidecar pass over every function
    // in the service (carrick#1229).
    let requested = std::env::var(SKIP_SIGNATURES_ENV).as_deref() == Ok("1");
    let uploads = crate::engine::uploads_to_hosted_index();
    if requested && uploads {
        static WARNED: std::sync::Once = std::sync::Once::new();
        WARNED.call_once(|| {
            tracing::warn!(
                "{SKIP_SIGNATURES_ENV} is ignored in a run that uploads: main's index must \
                 not store unresolved signatures"
            );
        });
    }
    skip_signatures_decision(requested, uploads, crate::analysis_channel::has_prompts())
}

/// The switch is honoured only where no hosted index is written: a run that
/// uploads would store `unknown` signatures the function index serves. A
/// dispatched run (`has_prompts`) writes no index and always skips.
fn skip_signatures_decision(requested: bool, uploads: bool, dispatched: bool) -> bool {
    (requested && !uploads) || dispatched
}

/// The guidance map a no-model run analyses with: one entry per LLM-routed
/// protocol, carrying no patterns.
///
/// The file orchestrator requires an HTTP entry to exist (its absence is a
/// programming error, not a state), and every field it reads is prompt
/// material that no prompt will be built from here. So the map is present and
/// empty, which is the true statement: this run asked for no guidance.
pub fn offline_guidance() -> crate::agents::framework_guidance_agent::ProtocolGuidance {
    use crate::agents::framework_guidance_agent::{FrameworkGuidance, ProtocolGuidance};
    let mut guidance = ProtocolGuidance::new();
    guidance.insert(
        crate::operation::Protocol::Http,
        FrameworkGuidance {
            mount_patterns: Vec::new(),
            endpoint_patterns: Vec::new(),
            middleware_patterns: Vec::new(),
            data_fetching_patterns: Vec::new(),
            triage_hints: String::new(),
            parsing_notes: String::new(),
            // No guidance was asked for, so there is no stored entry to name.
            guidance_key: None,
        },
    );
    guidance
}

/// The line every local surface ends on, and the reason a local index holds
/// no candidates. Kept here so the renderer and the index summary say the same
/// thing.
pub const NOT_CLASSIFIED_LOCALLY: &str =
    "candidates: not classified locally (no model runs on this machine)";

/// Split a `"file:line"` or `"file:line:col"` location into its parts.
/// Delegates to the parser the type manifest already keys on, so a local row
/// and an indexed row agree on where something is.
fn split_location(location: &str) -> (String, Option<u32>) {
    let (file, line) = crate::type_manifest::parse_file_location(location);
    // The parser hands back the whole input as the path, and line 1, when the
    // location carries no line at all. A local row says "no line recorded"
    // rather than pointing a reader at the top of the file.
    if file == location {
        return (file, None);
    }
    (file, Some(line))
}

/// A path as the index records it: repo-relative, forward slashes, no leading
/// `./`.
fn normalize_relative(path: &Path) -> String {
    let text = path.to_string_lossy().replace('\\', "/");
    text.trim_start_matches("./").to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn location_without_a_line_reports_none() {
        assert_eq!(
            split_location("src/app.ts"),
            ("src/app.ts".to_string(), None)
        );
    }

    #[test]
    fn location_with_a_line_reports_it() {
        assert_eq!(
            split_location("src/app.ts:42"),
            ("src/app.ts".to_string(), Some(42))
        );
    }

    #[test]
    fn location_with_line_and_column_keeps_the_line() {
        assert_eq!(
            split_location("src/app.ts:42:7"),
            ("src/app.ts".to_string(), Some(42))
        );
    }

    #[test]
    fn guidance_has_the_http_entry_the_orchestrator_requires() {
        // The orchestrator treats a missing HTTP entry as a hard error, so an
        // empty map would abort every no-model scan.
        assert!(offline_guidance().contains_key(&crate::operation::Protocol::Http));
    }
}

#[cfg(test)]
mod skip_signatures_tests {
    use super::skip_signatures_decision;

    #[test]
    fn an_uploading_run_ignores_the_switch_and_a_non_uploading_run_honours_it() {
        assert!(!skip_signatures_decision(true, true, false));
        assert!(skip_signatures_decision(true, false, false));
        assert!(!skip_signatures_decision(false, true, false));
        assert!(skip_signatures_decision(false, true, true));
    }
}
