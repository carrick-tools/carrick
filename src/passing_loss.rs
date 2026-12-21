//! The passing losses: what a scan lost for a reason that need not hold on
//! the next try (carrick#5773). A loss for one of these words is never
//! carried from a stored generation: a push run with `--changed-only` scans
//! the service again ([`crate::change_scope`]), a pull request run reads the
//! alias again ([`crate::engine::type_reach`]), and the matched-pairs pass
//! reads the end again ([`crate::matched_pass`]). A loss the fresh read
//! repeats is stored as it is.
//!
//! Not here, though each is retried somewhere: `budget_exhausted` and
//! `service_over_budget` (a time budget the same service hits again on the
//! same bytes; the matched-pairs pass already never keeps them),
//! `unanswered` (a model or engine ask with no answer, owed through the
//! boundary's own counts).

use crate::cloud_storage::CloudRepoData;
use crate::request_summary::Stop;

/// The words of the passing losses, in both vocabularies they appear in:
/// `walk_lost` is an unread site's reason (the compiler walk of the service
/// died or failed), `compiler_stopped` is an unread site's reason and a type
/// reason (the compiler stopped twice on the request that would have read
/// it).
pub const PASSING: [&str; 2] = ["walk_lost", "compiler_stopped"];

/// The type reason an infer row ends with when the compiler stopped twice on
/// its request.
pub const COMPILER_STOPPED: &str = "compiler_stopped";

/// Whether `word`, an unread-site reason or a type reason, is a passing loss.
pub fn is_passing(word: &str) -> bool {
    PASSING.contains(&word)
}

/// Whether an unread site's reason is a passing loss.
pub fn stop_is_passing(stop: Stop) -> bool {
    is_passing(stop.as_str())
}

/// Whether a type row holds a passing loss: any of its findings says so.
pub fn row_is_passing(entry: &crate::cloud_storage::TypeManifestEntry) -> bool {
    entry
        .any_provenance
        .iter()
        .any(|finding| is_passing(&finding.reason))
}

/// How many passing losses a stored generation holds.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Held {
    /// Unread sites whose reason, or one of its `also` reasons, is passing.
    pub sites: usize,
    /// Type rows that hold a passing reason.
    pub types: usize,
}

impl Held {
    pub fn any(self) -> bool {
        self.sites > 0 || self.types > 0
    }
}

/// The passing losses `stored` holds. Sites are counted from the exact
/// per-reason counts, past the cap too; a site whose own reason is lasting
/// and that holds a passing word in `also` is counted where it is listed.
pub fn held(stored: &CloudRepoData) -> Held {
    let by_reason: usize = stored
        .unread_sites_by_reason
        .iter()
        .flatten()
        .filter(|(stop, _)| stop_is_passing(**stop))
        .map(|(_, count)| *count as usize)
        .sum();
    let also: usize = stored
        .unread_sites
        .iter()
        .flatten()
        .filter(|site| {
            !stop_is_passing(site.reason) && site.also.iter().any(|s| stop_is_passing(*s))
        })
        .count();
    let types = stored
        .type_manifest
        .iter()
        .flatten()
        .filter(|entry| row_is_passing(entry))
        .count();
    Held {
        sites: by_reason + also,
        types,
    }
}

/// Test fixtures: a stored type row and a stored unread site with the given
/// reasons.
#[cfg(test)]
pub(crate) mod fixtures {
    use crate::cloud_storage::TypeManifestEntry;
    use crate::cloud_storage::{ManifestRole, ManifestTypeKind, ManifestTypeState, TypeEvidence};
    use crate::operation::OperationKey;
    use crate::request_summary::Stop;
    use crate::services::type_sidecar::{InferKind, TypeProvenance};
    use crate::unread_sites::UnreadSite;

    /// A producer response row `alias` at `file:line`, untyped, whose root
    /// finding is `reason` (none when `None`).
    pub fn row(alias: &str, file: &str, line: u32, reason: Option<&str>) -> TypeManifestEntry {
        TypeManifestEntry {
            key: OperationKey::http("GET", format!("/{alias}")),
            role: ManifestRole::Producer,
            type_kind: ManifestTypeKind::Response,
            type_alias: alias.to_string(),
            file_path: file.to_string(),
            line_number: line,
            is_explicit: false,
            type_state: ManifestTypeState::Unknown,
            evidence: TypeEvidence {
                file_path: file.to_string(),
                span_start: None,
                span_end: None,
                expression_text: None,
                expression_line: None,
                line_number: line,
                infer_kind: InferKind::ResponseBody,
                is_explicit: false,
                type_state: ManifestTypeState::Unknown,
                value_spans: Vec::new(),
            },
            resolved_definition: None,
            expanded_definition: None,
            primary_type_symbol: None,
            defined_in: None,
            any_provenance: reason
                .map(|reason| TypeProvenance {
                    path: String::new(),
                    kind: "unknown".to_string(),
                    reason: reason.to_string(),
                    detail: None,
                })
                .into_iter()
                .collect(),
            unwidened_definition: None,
            unwidened_out_of_budget: false,
            response_modes: None,
            stated_values: Default::default(),
            graphql_root: None,
            v1_before_demotion: None,
            anchor_origin: None,
        }
    }

    /// An unread callee site with `reason` and `also`.
    pub fn site(reason: Stop, also: &[Stop]) -> UnreadSite {
        serde_json::from_value(serde_json::json!({
            "file": "src/a.ts",
            "line": 3,
            "span_start": 10,
            "span_end": 20,
            "reason": reason,
            "also": also,
            "slot": "callee",
            "depth": 0,
        }))
        .expect("an unread site")
    }
}

#[cfg(test)]
mod tests {
    use super::fixtures::{row, site};
    use super::*;

    fn blob() -> CloudRepoData {
        serde_json::from_value(serde_json::json!({
            "repo_name": "mono",
            "endpoints": [],
            "calls": [],
            "mounts": [],
            "apps": {},
            "imported_handlers": [],
            "function_definitions": {},
            "config_json": null,
            "package_json": null,
            "packages": null,
            "last_updated": "2026-10-01T00:00:00Z",
            "commit_hash": "abc",
        }))
        .unwrap()
    }

    #[test]
    fn the_list_names_the_two_passing_words_and_both_vocabularies_hold_them() {
        assert_eq!(PASSING, ["walk_lost", "compiler_stopped"]);
        assert!(stop_is_passing(Stop::WalkLost));
        assert!(stop_is_passing(Stop::CompilerStopped));
        assert!(!stop_is_passing(Stop::Unanswered));
        assert!(!stop_is_passing(Stop::RowsMissing));
        assert!(!is_passing("budget_exhausted"));
        let reasons: std::collections::BTreeMap<String, serde_json::Value> =
            serde_json::from_str(include_str!("sidecar/src/capture/type-reasons.json")).unwrap();
        assert!(reasons.contains_key(COMPILER_STOPPED));
    }

    #[test]
    fn held_counts_passing_sites_past_the_cap_also_words_and_type_rows() {
        let mut stored = blob();
        assert!(!held(&stored).any());
        stored.unread_sites_by_reason = Some(
            [
                (Stop::WalkLost, 3),
                (Stop::CompilerStopped, 1),
                (Stop::Unanswered, 7),
            ]
            .into_iter()
            .collect(),
        );
        stored.unread_sites = Some(vec![
            site(Stop::Unanswered, &[Stop::CompilerStopped]),
            site(Stop::Unanswered, &[]),
            site(Stop::WalkLost, &[]),
        ]);
        stored.type_manifest = Some(vec![
            row("A", "src/a.ts", 3, Some(COMPILER_STOPPED)),
            row("B", "src/b.ts", 5, Some("declared")),
            row("C", "src/c.ts", 7, None),
        ]);
        assert_eq!(held(&stored), Held { sites: 5, types: 1 });
    }
}
