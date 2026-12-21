//! The library verdicts a writing scan saves in its index blob, and the rule
//! by which a pull request run takes them instead of asking.
//!
//! The library rows of a service are its library sites read through the
//! claims the compiler engine verified ([`crate::library_claims::read`]). The
//! rows are a join of sites and verdicts, so they are never saved: a pull
//! request run reads its own sites again. Only the verification answer is,
//! and it is saved whole: the checks as they were sent, in order, and one
//! verdict per check.
//!
//! What one verification answer reads:
//! - the request itself. A verdict is not a fact of its check alone: a check
//!   on an instance or a scope reads the maker and scope claims of the same
//!   request, an adapter's `runs` reads the request's collections, and one
//!   label in the new grammar makes every `http_client` export of its package
//!   read by those rules. So an answer is taken only for the very request it
//!   answered, never check by check. The request is built from the claims the
//!   store answered and the receivers the service's sites use, so a changed
//!   claim, or a file in R that uses a receiver main's did not, changes the
//!   request and the run asks;
//! - the installed packages' declarations, as resolved from the service
//!   root, and the service's compiler options;
//! - the service's own module and global augmentations (`declare module`,
//!   `declare global`), which the verifier reads to tell the package's
//!   declarations from the service's.
//!
//! The run takes the answer only when its service's reach is known
//! (`FileReach::Reached`). That reach is the type reach, and it is the right
//! one here: it is whole for a changed tsconfig, for a manifest or lockfile
//! change that moves a package the service reads, and for a changed or added
//! augmentation or script, which are every input above other than the
//! request. A workspace package's declarations are the repository's own
//! files, which a change can move with no manifest change: a request that
//! names one is asked.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use super::saved_implementations::{made_here, within_cap};
use crate::services::type_sidecar::{LibraryCheck, SemanticsResult};

/// One service's saved library verification answer, as the blob holds it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedLibraryVerdicts {
    /// The build that asked: the walk's stamp
    /// (`<version> <commit>`, [`crate::position_rows::clean_build_stamp`]).
    pub made_by: String,
    /// The commit the request was asked at: the commit of the blob that
    /// saved it.
    pub made_at: String,
    /// The request, in the order it was sent.
    pub checks: Vec<LibraryCheck>,
    /// One verdict per check, in the same order. A verified verdict's
    /// declarations are not kept: no library row reads them, and they name
    /// files on the machine that scanned.
    pub verdicts: Vec<SemanticsResult>,
}

impl SavedLibraryVerdicts {
    /// The record of the request `checks` and its answer `verdicts`, made by
    /// `made_by` at `made_at`. `None` when the answer is not one verdict per
    /// check in order, when a check was not reached in the time limit (the
    /// next run may reach it), or when the record would pass the cap.
    pub fn of(
        checks: &[LibraryCheck],
        verdicts: &[SemanticsResult],
        made_by: &str,
        made_at: &str,
    ) -> Option<Self> {
        if checks.is_empty() || checks.len() != verdicts.len() {
            return None;
        }
        let in_order = checks.iter().zip(verdicts).all(|(check, verdict)| {
            verdict.claim_id == check.claim_id && verdict.receiver == check.receiver
        });
        if !in_order || verdicts.iter().any(SemanticsResult::not_reached_in_time) {
            return None;
        }
        let saved = SavedLibraryVerdicts {
            made_by: made_by.to_string(),
            made_at: made_at.to_string(),
            checks: checks.to_vec(),
            verdicts: verdicts
                .iter()
                .map(|verdict| SemanticsResult {
                    declarations: Vec::new(),
                    ..verdict.clone()
                })
                .collect(),
        };
        within_cap(&saved, "library verdicts").then_some(saved)
    }
}

/// The saved answer a pull request run may take, judged once per service.
pub struct LibraryReuse<'a> {
    saved: &'a SavedLibraryVerdicts,
    /// The workspace's own package names
    /// ([`crate::packages::collect_internal_package_names`]).
    internal: &'a BTreeSet<String>,
}

impl<'a> LibraryReuse<'a> {
    /// The reuse of `saved` when it was made by `this_build` (`None` for a
    /// build that is not stamped and clean, which reads none) at
    /// `stored_commit`, the commit of the blob that holds it. The caller
    /// builds one only for a service whose reach is known. `None` otherwise:
    /// the run asks.
    pub fn new(
        saved: &'a SavedLibraryVerdicts,
        internal: &'a BTreeSet<String>,
        this_build: Option<&str>,
        stored_commit: &str,
    ) -> Option<Self> {
        made_here(&saved.made_by, &saved.made_at, this_build, stored_commit)
            .then_some(LibraryReuse { saved, internal })
    }

    /// The saved verdicts of `checks`, in order, or `None` to ask: the
    /// request must be the saved one, check for check, and name no
    /// workspace package.
    pub fn verdicts(&self, checks: &[LibraryCheck]) -> Option<Vec<SemanticsResult>> {
        if checks != self.saved.checks.as_slice() {
            return None;
        }
        if checks.iter().any(|check| {
            self.internal
                .contains(super::library_sites::package_name(&check.package))
        }) {
            return None;
        }
        Some(self.saved.verdicts.clone())
    }
}

/// The library verification of `checks`: the saved answer when `reuse` takes
/// it, else `ask`. The second value is the request and the answer as asked,
/// for the blob; a taken answer is returned there too, so the record the run
/// writes stays whole.
pub fn verify_reusing<E>(
    checks: &[LibraryCheck],
    reuse: Option<&LibraryReuse<'_>>,
    ask: impl FnOnce(&[LibraryCheck]) -> Result<Vec<SemanticsResult>, E>,
) -> (Result<Vec<SemanticsResult>, E>, Verified) {
    if let Some(verdicts) = reuse.and_then(|reuse| reuse.verdicts(checks)) {
        return (
            Ok(verdicts.clone()),
            Verified {
                took: true,
                answered: Some((checks.to_vec(), verdicts)),
            },
        );
    }
    let answer = ask(checks);
    let answered = answer
        .as_ref()
        .ok()
        .map(|verdicts| (checks.to_vec(), verdicts.clone()));
    (
        answer,
        Verified {
            took: false,
            answered,
        },
    )
}

/// How one service's library verification was answered.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct Verified {
    /// The saved answer was taken: no request was sent.
    pub took: bool,
    /// The request and its answer, when one was had.
    pub answered: Option<(Vec<LibraryCheck>, Vec<SemanticsResult>)>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::services::type_sidecar::{
        LibraryClaim, LibraryRole, SemanticsDeclaration, SemanticsVerdict,
    };

    const BUILD: &str = "0.3.200 0123456789abcdef0123456789abcdef01234567";
    const COMMIT: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

    fn check(package: &str, receiver: &str) -> LibraryCheck {
        serde_json::from_value(serde_json::json!({
            "claim_id": format!("{package}:default:make"),
            "package": package,
            "export": "default",
            "role": "broker",
            "receiver": receiver,
            "claim": {"kind": "make", "form": "call", "member": "createClient"}
        }))
        .expect("a check in the wire shape")
    }

    fn verdict(
        check: &LibraryCheck,
        verdict: SemanticsVerdict,
        reason: Option<&str>,
    ) -> SemanticsResult {
        SemanticsResult {
            claim_id: check.claim_id.clone(),
            receiver: check.receiver.clone(),
            verdict,
            reason: reason.map(str::to_string),
            declarations: Vec::new(),
        }
    }

    fn saved_of(checks: &[LibraryCheck]) -> SavedLibraryVerdicts {
        let verdicts: Vec<_> = checks
            .iter()
            .map(|check| verdict(check, SemanticsVerdict::Verified, None))
            .collect();
        SavedLibraryVerdicts::of(checks, &verdicts, BUILD, COMMIT).expect("saved")
    }

    #[test]
    fn the_wire_check_parses() {
        let check = check("@fixture/queue", "export");
        assert_eq!(check.role, LibraryRole::Broker);
        assert!(matches!(check.claim, LibraryClaim::Make { .. }));
    }

    /// The very request main asked is answered from the record, and no
    /// request is sent.
    #[test]
    fn the_same_request_takes_the_saved_answer_without_asking() {
        let checks = vec![
            check("@fixture/queue", "export"),
            check("@fixture/bus", "export"),
        ];
        let saved = saved_of(&checks);
        let internal = BTreeSet::new();
        let reuse = LibraryReuse::new(&saved, &internal, Some(BUILD), COMMIT).expect("made here");
        let (answer, verified) = verify_reusing::<String>(&checks, Some(&reuse), |_| {
            panic!("a saved request is not asked")
        });
        assert_eq!(answer.unwrap(), saved.verdicts);
        assert!(verified.took);
        assert_eq!(verified.answered.unwrap().0, checks);
    }

    /// A file in the reach that uses a receiver main's did not adds a check:
    /// the request is not the saved one, so the whole of it is asked.
    #[test]
    fn a_request_the_reach_changed_is_asked_whole() {
        let checks = vec![check("@fixture/queue", "export")];
        let saved = saved_of(&checks);
        let internal = BTreeSet::new();
        let reuse = LibraryReuse::new(&saved, &internal, Some(BUILD), COMMIT).expect("made here");
        let mut grown = checks.clone();
        grown.push(check("@fixture/queue", "instance:send"));
        let mut asked = Vec::new();
        let (_, verified) = verify_reusing::<String>(&grown, Some(&reuse), |sent| {
            asked = sent.to_vec();
            Ok(sent
                .iter()
                .map(|check| verdict(check, SemanticsVerdict::Failed, None))
                .collect())
        });
        assert_eq!(asked, grown);
        assert!(!verified.took);
        // A reordered request is another request too.
        let swapped = vec![
            check("@fixture/bus", "export"),
            check("@fixture/queue", "export"),
        ];
        let saved = saved_of(&[swapped[1].clone(), swapped[0].clone()]);
        let reuse = LibraryReuse::new(&saved, &internal, Some(BUILD), COMMIT).unwrap();
        assert_eq!(reuse.verdicts(&swapped), None);
    }

    /// A workspace package's declarations are the repository's own files:
    /// a request naming one is asked, subpath or not.
    #[test]
    fn a_request_naming_a_workspace_package_is_asked() {
        let checks = vec![
            check("@fixture/queue", "export"),
            check("@acme/events/client", "export"),
        ];
        let saved = saved_of(&checks);
        let internal = BTreeSet::from(["@acme/events".to_string()]);
        let reuse = LibraryReuse::new(&saved, &internal, Some(BUILD), COMMIT).unwrap();
        assert_eq!(reuse.verdicts(&checks), None);
        let none = BTreeSet::new();
        let reuse = LibraryReuse::new(&saved, &none, Some(BUILD), COMMIT).unwrap();
        assert!(reuse.verdicts(&checks).is_some());
    }

    /// Another build, another commit, or an unstamped build reads nothing.
    #[test]
    fn only_this_build_at_the_stored_commit_reads_the_record() {
        let saved = saved_of(&[check("@fixture/queue", "export")]);
        let internal = BTreeSet::new();
        assert!(LibraryReuse::new(&saved, &internal, Some("0.3.199 x"), COMMIT).is_none());
        assert!(LibraryReuse::new(&saved, &internal, Some(BUILD), "bbbb").is_none());
        assert!(LibraryReuse::new(&saved, &internal, None, COMMIT).is_none());
    }

    /// A check the time limit did not reach, or an answer out of order, saves
    /// nothing; declarations are not kept.
    #[test]
    fn only_a_whole_answer_in_order_is_saved() {
        let checks = vec![
            check("@fixture/queue", "export"),
            check("@fixture/bus", "export"),
        ];
        let budget = vec![
            verdict(&checks[0], SemanticsVerdict::Verified, None),
            verdict(&checks[1], SemanticsVerdict::Unchecked, Some("budget")),
        ];
        assert_eq!(
            SavedLibraryVerdicts::of(&checks, &budget, BUILD, COMMIT),
            None
        );
        let swapped = vec![
            verdict(&checks[1], SemanticsVerdict::Verified, None),
            verdict(&checks[0], SemanticsVerdict::Verified, None),
        ];
        assert_eq!(
            SavedLibraryVerdicts::of(&checks, &swapped, BUILD, COMMIT),
            None
        );
        assert_eq!(
            SavedLibraryVerdicts::of(&checks, &budget[..1], BUILD, COMMIT),
            None
        );
        let mut declared = verdict(&checks[0], SemanticsVerdict::Verified, None);
        declared.declarations.push(SemanticsDeclaration {
            decl_file: "/home/runner/x/node_modules/q/index.d.ts".to_string(),
            decl_line: 3,
        });
        let other = verdict(
            &checks[1],
            SemanticsVerdict::Unchecked,
            Some("member_untyped"),
        );
        let saved = SavedLibraryVerdicts::of(&checks, &[declared, other.clone()], BUILD, COMMIT)
            .expect("a whole answer saves");
        assert!(saved.verdicts[0].declarations.is_empty());
        assert_eq!(saved.verdicts[1], other);
        let json = serde_json::to_value(&saved).unwrap();
        let back: SavedLibraryVerdicts = serde_json::from_value(json).unwrap();
        assert_eq!(back, saved);
    }

    /// A failed ask is returned as it came, with nothing to save.
    #[test]
    fn a_failed_ask_saves_nothing() {
        let checks = vec![check("@fixture/queue", "export")];
        let (answer, verified) = verify_reusing(&checks, None, |_| Err("gone".to_string()));
        assert!(answer.is_err());
        assert_eq!(verified, Verified::default());
    }
}
