//! The implementations answers a writing scan saves in its index blob, and
//! the rule by which a pull request run takes one instead of asking.
//!
//! A run that writes the index asks the analysis sidecar the implementations
//! of every call through an interface member ([`super::implementations`]) and
//! saves each answer, by the call's file and position-row span, with the
//! build that asked and the commit it asked at. A pull request run that
//! writes nothing reads its service's saved answers from main's blob and asks
//! only the calls no saved answer still holds for. Every other run, and every
//! doubt, asks as before.
//!
//! An answer depends on the whole program, not only on the call's file: the
//! search ([`crate::services::type_sidecar::TypeSidecar::implementations`])
//! looks through every source file for declarations of the member's name.
//! So a saved answer holds for the pull request's tree only when
//! - the call's file is outside the change's reach R (its types, and so the
//!   declaration the call resolves to, are what they were);
//! - the declaration and every implementation it names are in files outside
//!   R (none moved, none was removed);
//! - no file in R holds the member's name as a word. Every implementation
//!   the search can name is a declaration spelt with that name, and a file
//!   outside R types exactly as it did, so a new implementation can only
//!   appear in a file of R;
//! - the answer named a declaration with a plain name (a call or index
//!   signature has none to look for) and was not over the sidecar's cap.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::services::type_sidecar::{ImplementationsAnswer, ImplementationsQuery};

/// The most one record of a service's saved answers may take in its blob,
/// serialized (each record kind on its own). Over it the blob saves none of
/// that kind and a pull request run asks as before.
pub const SAVED_ANSWERS_CAP_BYTES: usize = 2 * 1024 * 1024;

/// Whether `record` fits [`SAVED_ANSWERS_CAP_BYTES`]; over it, the run log
/// says so for `what` and nothing of it is saved. One that does not
/// serialize does not fit.
pub(crate) fn within_cap<T: Serialize>(record: &T, what: &str) -> bool {
    let Ok(bytes) = serde_json::to_vec(record).map(|json| json.len()) else {
        return false;
    };
    if bytes > SAVED_ANSWERS_CAP_BYTES {
        tracing::info!(
            bytes,
            cap = SAVED_ANSWERS_CAP_BYTES,
            "{what}: the answers are over the cap; none saved"
        );
        return false;
    }
    true
}

/// Whether saved answers stamped `made_by` at `made_at` may be read by
/// `this_build` (`None` for a build that is not stamped and clean, which
/// reads none) against the blob stored at `stored_commit`: the same build,
/// at that very commit. A blob restamped to a later commit without a scan
/// keeps its old `made_at`, so its answers are never read.
pub(crate) fn made_here(
    made_by: &str,
    made_at: &str,
    this_build: Option<&str>,
    stored_commit: &str,
) -> bool {
    this_build == Some(made_by) && made_at == stored_commit
}

/// One service's saved implementations answers, as the blob holds them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedImplementations {
    /// The build that asked: the walk's stamp
    /// (`<version> <commit>`, [`crate::position_rows::clean_build_stamp`]).
    pub made_by: String,
    /// The commit the answers were asked at: the commit of the blob that
    /// saved them. A blob moved to a later commit without a scan (a carried
    /// service's restamp) keeps this one, so its answers are never read.
    pub made_at: String,
    /// Each distinct answer once, as the sidecar gave it.
    pub answers: Vec<ImplementationsAnswer>,
    /// By the call's file, relative to the scan root: one
    /// `[start, end, answer]` per call, in the rows' numbering, `answer`
    /// indexing [`Self::answers`].
    pub calls: BTreeMap<String, Vec<[u32; 3]>>,
}

/// An answer that is never saved, so the call is asked again: the search did
/// not run for a reason that may not hold next time.
fn worth_saving(answer: &ImplementationsAnswer) -> bool {
    !matches!(
        answer.reason.as_deref(),
        Some("checker_threw") | Some("not_in_program")
    )
}

impl SavedImplementations {
    /// The record of `answered` (every question of a whole ask, with its
    /// answer), made by `made_by` at `made_at`. `None` when nothing is worth
    /// saving or the record would pass [`SAVED_ANSWERS_CAP_BYTES`].
    pub fn of(
        answered: &[(ImplementationsQuery, ImplementationsAnswer)],
        scan_root: &str,
        made_by: &str,
        made_at: &str,
    ) -> Option<Self> {
        let mut answers: Vec<ImplementationsAnswer> = Vec::new();
        let mut index_of: HashMap<String, u32> = HashMap::new();
        let mut calls: BTreeMap<String, Vec<[u32; 3]>> = BTreeMap::new();
        for (query, answer) in answered {
            if !worth_saving(answer) {
                continue;
            }
            let file = crate::engine::repo_relative(&query.file, scan_root);
            if Path::new(&file).is_absolute() {
                continue;
            }
            let key = serde_json::to_string(answer).ok()?;
            let at = *index_of.entry(key).or_insert_with(|| {
                answers.push(answer.clone());
                (answers.len() - 1) as u32
            });
            calls
                .entry(file)
                .or_default()
                .push([query.start, query.end, at]);
        }
        if calls.is_empty() {
            return None;
        }
        for spans in calls.values_mut() {
            spans.sort_unstable();
            spans.dedup();
        }
        let saved = SavedImplementations {
            made_by: made_by.to_string(),
            made_at: made_at.to_string(),
            answers,
            calls,
        };
        within_cap(&saved, "implementations").then_some(saved)
    }

    /// The saved answer of the call at `start..end` of `file` (relative to
    /// the scan root).
    fn at(&self, file: &str, start: u32, end: u32) -> Option<&ImplementationsAnswer> {
        let spans = self.calls.get(file)?;
        let found = spans
            .binary_search_by(|span| (span[0], span[1]).cmp(&(start, end)))
            .ok()?;
        self.answers.get(spans[found][2] as usize)
    }
}

/// The saved answers a pull request run may take, and the change they are
/// judged against.
pub struct Reuse<'a> {
    saved: &'a SavedImplementations,
    /// R: the files the change reaches, relative to the scan root.
    reached: &'a BTreeSet<String>,
    scan_root: &'a str,
    /// Every word in the text of a file of R.
    words_in_reach: HashSet<String>,
    /// How many files of R were read, for the run log.
    pub read: usize,
}

impl<'a> Reuse<'a> {
    /// The reuse of `saved` against the reach `reached`, when the answers
    /// were made by `this_build` (`None` for a build that is not stamped and
    /// clean, which reads none) at `stored_commit`, the commit of the blob
    /// that holds them. `None` otherwise: the run asks every call.
    pub fn new(
        saved: &'a SavedImplementations,
        reached: &'a BTreeSet<String>,
        scan_root: &'a str,
        this_build: Option<&str>,
        stored_commit: &str,
    ) -> Option<Self> {
        if !made_here(&saved.made_by, &saved.made_at, this_build, stored_commit) {
            return None;
        }
        let mut words_in_reach = HashSet::new();
        let mut read = 0;
        for file in reached {
            // A deleted file has no text; any answer naming it is refused
            // by its place in R.
            if let Ok(bytes) = std::fs::read(Path::new(scan_root).join(file)) {
                words_in_reach.extend(words(&String::from_utf8_lossy(&bytes)));
                read += 1;
            }
        }
        // R names files no read finds under the scan root: its paths and
        // the saved ones would not be on one base, and no rule would hold.
        if !reached.is_empty() && read == 0 {
            return None;
        }
        Some(Reuse {
            saved,
            reached,
            scan_root,
            words_in_reach,
            read,
        })
    }

    /// The saved answer `query` may take, or `None` to ask it.
    pub fn answer(&self, query: &ImplementationsQuery) -> Option<ImplementationsAnswer> {
        let file = crate::engine::repo_relative(&query.file, self.scan_root);
        if self.reached.contains(&file) {
            return None;
        }
        let answer = self.saved.at(&file, query.start, query.end)?;
        if answer.too_many {
            return None;
        }
        if let Some(declaration) = &answer.declaration {
            let name = declaration.symbol.as_deref()?;
            // `__call`, `__index`, `__@iterator@12`: no name a search reads.
            // A quoted or private name (`'user:created'`, `#send`) is not one
            // word, so the words of R cannot rule it out.
            if name.is_empty()
                || name.starts_with("__")
                || !name.chars().all(word_char)
                || self.words_in_reach.contains(name)
            {
                return None;
            }
            let moved = std::iter::once(declaration)
                .chain(&answer.implementations)
                .filter_map(|named| named.decl_file.as_deref())
                .any(|decl_file| self.reached.contains(decl_file));
            if moved {
                return None;
            }
        } else if !answer.implementations.is_empty() {
            return None;
        }
        Some(answer.clone())
    }
}

/// Whether `c` is an identifier character, as [`words`] splits text.
fn word_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_' || c == '$'
}

/// The words of `text`: maximal runs of identifier characters.
fn words(text: &str) -> impl Iterator<Item = String> + '_ {
    text.split(|c: char| !word_char(c))
        .filter(|word| !word.is_empty())
        .map(str::to_string)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::services::type_sidecar::NamedDeclaration;

    const BUILD: &str = "0.3.200 0123456789abcdef0123456789abcdef01234567";
    const COMMIT: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

    fn named(symbol: &str, file: &str) -> NamedDeclaration {
        NamedDeclaration {
            symbol: Some(symbol.to_string()),
            decl_file: Some(file.to_string()),
            decl_line: Some(3),
            decl_package: None,
        }
    }

    fn found(symbol: &str, declared: &str, implementations: &[&str]) -> ImplementationsAnswer {
        ImplementationsAnswer {
            declaration: Some(named(symbol, declared)),
            implementations: implementations
                .iter()
                .map(|file| named(symbol, file))
                .collect(),
            too_many: false,
            reason: None,
        }
    }

    fn query(root: &Path, file: &str, start: u32) -> ImplementationsQuery {
        ImplementationsQuery {
            file: root.join(file).to_string_lossy().into_owned(),
            start,
            end: start + 10,
        }
    }

    /// A scan root holding `files` (path, text).
    fn tree(files: &[(&str, &str)]) -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        for (path, text) in files {
            let at = dir.path().join(path);
            std::fs::create_dir_all(at.parent().unwrap()).unwrap();
            std::fs::write(at, text).unwrap();
        }
        dir
    }

    fn saved(root: &Path, answered: &[(&str, u32, ImplementationsAnswer)]) -> SavedImplementations {
        let answered: Vec<_> = answered
            .iter()
            .map(|(file, start, answer)| (query(root, file, *start), answer.clone()))
            .collect();
        SavedImplementations::of(&answered, &root.to_string_lossy(), BUILD, COMMIT)
            .expect("something to save")
    }

    fn reach(files: &[&str]) -> BTreeSet<String> {
        files.iter().map(|file| file.to_string()).collect()
    }

    #[test]
    fn a_call_outside_the_reach_takes_its_saved_answer() {
        let dir = tree(&[("src/edit.ts", "export const unrelated = 1;\n")]);
        let root = dir.path();
        let answer = found("notify", "src/ports.ts", &["src/http.ts"]);
        let saved = saved(root, &[("src/caller.ts", 40, answer.clone())]);
        let reached = reach(&["src/edit.ts"]);
        let root_text = root.to_string_lossy();
        let reuse = Reuse::new(&saved, &reached, &root_text, Some(BUILD), COMMIT).unwrap();
        assert_eq!(
            reuse.answer(&query(root, "src/caller.ts", 40)),
            Some(answer)
        );
        // A call the record never saw is asked.
        assert_eq!(reuse.answer(&query(root, "src/caller.ts", 99)), None);
    }

    #[test]
    fn a_reached_file_that_holds_the_member_name_asks_again() {
        // The pull request adds `class Mail implements Notifier { notify() }`
        // in a file the change reaches: a new implementation the saved
        // answer does not name.
        let dir = tree(&[(
            "src/mail.ts",
            "class Mail implements Notifier {\n  notify(p) { return p; }\n}\n",
        )]);
        let root = dir.path();
        let saved = saved(
            root,
            &[(
                "src/caller.ts",
                40,
                found("notify", "src/ports.ts", &["src/http.ts"]),
            )],
        );
        let reached = reach(&["src/mail.ts"]);
        let root_text = root.to_string_lossy();
        let reuse = Reuse::new(&saved, &reached, &root_text, Some(BUILD), COMMIT).unwrap();
        assert_eq!(reuse.answer(&query(root, "src/caller.ts", 40)), None);
    }

    #[test]
    fn an_answer_naming_a_reached_file_asks_again() {
        let dir = tree(&[
            ("src/http.ts", "export const removed = true;\n"),
            ("src/ports.ts", "export interface Ports {}\n"),
            ("src/caller.ts", "export const edited = true;\n"),
        ]);
        let root = dir.path();
        let saved = saved(
            root,
            &[
                (
                    "src/caller.ts",
                    40,
                    found("notify", "src/ports.ts", &["src/http.ts"]),
                ),
                ("src/caller.ts", 80, found("send", "src/ports.ts", &[])),
            ],
        );
        let root_text = root.to_string_lossy();
        // An implementation's file is in R (edited, or deleted).
        let reached = reach(&["src/http.ts"]);
        let reuse = Reuse::new(&saved, &reached, &root_text, Some(BUILD), COMMIT).unwrap();
        assert_eq!(reuse.answer(&query(root, "src/caller.ts", 40)), None);
        assert!(reuse.answer(&query(root, "src/caller.ts", 80)).is_some());
        // The declaration's file is in R.
        let reached = reach(&["src/ports.ts"]);
        let reuse = Reuse::new(&saved, &reached, &root_text, Some(BUILD), COMMIT).unwrap();
        assert_eq!(reuse.answer(&query(root, "src/caller.ts", 40)), None);
        assert_eq!(reuse.answer(&query(root, "src/caller.ts", 80)), None);
        // The call's own file is in R.
        let reached = reach(&["src/caller.ts"]);
        let reuse = Reuse::new(&saved, &reached, &root_text, Some(BUILD), COMMIT).unwrap();
        assert_eq!(reuse.answer(&query(root, "src/caller.ts", 80)), None);
    }

    #[test]
    fn over_the_cap_or_a_signature_without_a_name_asks_again() {
        let dir = tree(&[]);
        let root = dir.path();
        let mut over = found("notify", "src/ports.ts", &[]);
        over.too_many = true;
        let saved = saved(
            root,
            &[
                ("src/caller.ts", 10, over),
                ("src/caller.ts", 20, found("__call", "src/ports.ts", &[])),
                (
                    "src/caller.ts",
                    30,
                    found("__@iterator@12", "src/ports.ts", &[]),
                ),
            ],
        );
        let reached = reach(&[]);
        let root_text = root.to_string_lossy();
        let reuse = Reuse::new(&saved, &reached, &root_text, Some(BUILD), COMMIT).unwrap();
        for start in [10, 20, 30] {
            assert_eq!(reuse.answer(&query(root, "src/caller.ts", start)), None);
        }
    }

    #[test]
    fn a_member_name_that_is_not_one_word_asks_again() {
        let dir = tree(&[("src/edit.ts", "export const unrelated = 1;\n")]);
        let root = dir.path();
        let saved = saved(
            root,
            &[
                (
                    "src/caller.ts",
                    10,
                    found("user:created", "src/ports.ts", &[]),
                ),
                ("src/caller.ts", 20, found("#send", "src/ports.ts", &[])),
            ],
        );
        let reached = reach(&["src/edit.ts"]);
        let root_text = root.to_string_lossy();
        let reuse = Reuse::new(&saved, &reached, &root_text, Some(BUILD), COMMIT).unwrap();
        for start in [10, 20] {
            assert_eq!(reuse.answer(&query(root, "src/caller.ts", start)), None);
        }
    }

    #[test]
    fn a_reach_whose_files_are_not_under_the_scan_root_reads_none() {
        let dir = tree(&[]);
        let root = dir.path();
        let saved = saved(
            root,
            &[("src/caller.ts", 10, found("notify", "src/ports.ts", &[]))],
        );
        let reached = reach(&["elsewhere/src/edit.ts"]);
        let root_text = root.to_string_lossy();
        assert!(Reuse::new(&saved, &reached, &root_text, Some(BUILD), COMMIT).is_none());
    }

    #[test]
    fn another_build_another_commit_or_an_unstamped_build_reads_none() {
        let dir = tree(&[]);
        let root = dir.path();
        let saved = saved(
            root,
            &[("src/caller.ts", 10, found("notify", "src/ports.ts", &[]))],
        );
        let reached = reach(&[]);
        let root_text = root.to_string_lossy();
        assert!(Reuse::new(&saved, &reached, &root_text, Some("0.3.199 other"), COMMIT).is_none());
        assert!(Reuse::new(&saved, &reached, &root_text, None, COMMIT).is_none());
        assert!(Reuse::new(&saved, &reached, &root_text, Some(BUILD), &"b".repeat(40)).is_none());
    }

    #[test]
    fn answers_that_did_not_search_are_not_saved_and_equal_answers_are_kept_once() {
        let dir = tree(&[]);
        let root = dir.path();
        let threw = ImplementationsAnswer {
            declaration: None,
            implementations: Vec::new(),
            too_many: false,
            reason: Some("checker_threw".to_string()),
        };
        let shared = found("notify", "src/ports.ts", &["src/http.ts"]);
        let saved = saved(
            root,
            &[
                ("src/a.ts", 10, shared.clone()),
                ("src/b.ts", 10, shared),
                ("src/a.ts", 50, threw),
            ],
        );
        assert_eq!(saved.answers.len(), 1);
        assert_eq!(saved.calls["src/a.ts"], vec![[10, 20, 0]]);
        assert_eq!(saved.calls["src/b.ts"], vec![[10, 20, 0]]);
    }

    #[test]
    fn a_record_reads_back_as_written() {
        let dir = tree(&[]);
        let root = dir.path();
        let saved = saved(
            root,
            &[(
                "src/a.ts",
                10,
                found("notify", "src/ports.ts", &["src/http.ts"]),
            )],
        );
        let json = serde_json::to_value(&saved).unwrap();
        assert_eq!(
            serde_json::from_value::<SavedImplementations>(json).unwrap(),
            saved
        );
    }
}
