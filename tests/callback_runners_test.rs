//! A function handed to a runner is named only where it was handed
//! (carrick#5288): a runner `run(fn, path)` that calls `fn(path)` is called
//! twice, once handing `sendA` and once `sendB`, and `sendA`'s request is the
//! first call's path, not the second's. Held in a member (`deps.postA`), an
//! object key (`{ go: postA }`), passed on through a wrapper, imported, a
//! `const` arrow or a static method, the answer is the same. A function
//! written in place at the runner's call (`cb-*`, carrick#3814 slice 1) is
//! named at the call that runs it, else at the call that handed it.
//!
//! Drives the real scanner binary on `.`, as the Action runs it, over a
//! committed copy of `tests/fixtures/callback-runners/repo` (one root
//! service), offline, with the fixture's store answer replayed as the
//! library store's. The key is `rows.expected.json`:
//! - `rows`: every non-model row of a file, as `[line, name]` (name = path,
//!   topic or event), exactly;
//! - `leads`: every possible call of a file, as `[line, slot, reason]`,
//!   exactly. A file in `rows` and in neither `leads` nor `leads_unchecked`
//!   holds no possible call;
//! - `leads_unchecked`: a function handed by name keeps a `name_never_bound`
//!   lead at its own labelled call until carrick#3814 gives it its run calls
//!   as callers;
//! - `rows_unchecked`: a file whose rows the key does not assert.
//!
//! Protocols: HTTP calls and socket events; a broker topic whose kind the
//! label leaves to the model (`cb-topic`) stays a possible call.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::Command;

fn fixture_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/callback-runners")
}

fn run_git(dir: &Path, args: &[&str]) {
    let status = Command::new("git")
        .args(args)
        .current_dir(dir)
        .env("GIT_AUTHOR_NAME", "carrick-test")
        .env("GIT_AUTHOR_EMAIL", "test@example.com")
        .env("GIT_COMMITTER_NAME", "carrick-test")
        .env("GIT_COMMITTER_EMAIL", "test@example.com")
        .status()
        .expect("git runs");
    assert!(status.success(), "git {args:?} failed");
}

fn copy_dir(src: &Path, dst: &Path) {
    std::fs::create_dir_all(dst).unwrap();
    for entry in std::fs::read_dir(src).unwrap() {
        let entry = entry.unwrap();
        let to = dst.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_dir(&entry.path(), &to);
        } else {
            std::fs::copy(entry.path(), &to).unwrap();
        }
    }
}

/// What one scan wrote, by file.
struct Scan {
    /// The rows not found by the model: `(line, name)`.
    rows: BTreeMap<String, BTreeSet<(u64, String)>>,
    /// The possible calls: `(line, slot, reason)`.
    leads: BTreeMap<String, BTreeSet<(u64, String, String)>>,
}

fn scan() -> Scan {
    let tmp = tempfile::tempdir().expect("temp dir");
    let repo = tmp.path().join("workspace");
    copy_dir(&fixture_dir().join("repo"), &repo);
    run_git(&repo, &["init", "-q"]);
    run_git(&repo, &["add", "-A", "-f"]);
    run_git(&repo, &["commit", "-q", "-m", "init"]);
    let cassettes = tmp.path().join("cassettes");
    std::fs::create_dir_all(cassettes.join("library-claims")).unwrap();
    std::fs::copy(
        fixture_dir().join("library-claims.json"),
        cassettes.join("library-claims/default.json"),
    )
    .unwrap();
    let storage = tmp.path().join("storage");
    std::fs::create_dir_all(&storage).unwrap();
    let home = tmp.path().join("home");
    std::fs::create_dir_all(&home).unwrap();
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_carrick"));
    cmd.arg(".")
        .current_dir(&repo)
        .env("CARRICK_LOCAL_STORAGE_DIR", &storage)
        .env("CARRICK_LOCAL_STORAGE_ISOLATE", "1")
        .env("CARRICK_CACHE_DIR", tmp.path().join("cache"))
        .env("HOME", &home)
        .env("CARRICK_MOCK_ALL", "1")
        .env(
            "CARRICK_MOCK_FIXTURE_DIR",
            format!("{}/", cassettes.display()),
        )
        .env("CARRICK_SKIP_INTENTS", "1");
    for var in [
        "GITHUB_REPOSITORY",
        "GITHUB_REF",
        "GITHUB_EVENT_NAME",
        "GITHUB_EVENT_PATH",
        "GITHUB_SHA",
        "GITHUB_RUN_ID",
        "GITHUB_ACTIONS",
        "GITHUB_WORKSPACE",
        "CI",
        "CARRICK_OUTPUT_JSON",
        "ACTIONS_ID_TOKEN_REQUEST_URL",
        "ACTIONS_ID_TOKEN_REQUEST_TOKEN",
    ] {
        cmd.env_remove(var);
    }
    let output = cmd.output().expect("spawn carrick");
    assert!(
        output.status.success(),
        "scan exited non-zero:\n{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let mut rows: BTreeMap<String, BTreeSet<(u64, String)>> = BTreeMap::new();
    let mut leads: BTreeMap<String, BTreeSet<(u64, String, String)>> = BTreeMap::new();
    let mut blobs = 0;
    for entry in std::fs::read_dir(&storage).expect("the store reads") {
        let path = entry.expect("dir entry").path();
        if path.extension().is_none_or(|ext| ext != "json") {
            continue;
        }
        blobs += 1;
        let blob: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        for side in ["endpoints", "calls"] {
            for row in blob[side].as_array().into_iter().flatten() {
                if row["resolution_source"] == "model" {
                    continue;
                }
                let key = &row["key"];
                let name = ["path", "topic", "event", "field"]
                    .iter()
                    .find_map(|field| key[field].as_str())
                    .unwrap_or_default();
                let file = row["file_path"].as_str().unwrap_or_default();
                // The row's place is `file:line`.
                let (file, line) = file.rsplit_once(':').expect("a row names file:line");
                rows.entry(file.to_string())
                    .or_default()
                    .insert((line.parse().expect("a line"), name.to_string()));
            }
        }
        for lead in blob["possible_calls"].as_array().into_iter().flatten() {
            leads
                .entry(lead["file_path"].as_str().unwrap().to_string())
                .or_default()
                .insert((
                    lead["line_number"].as_u64().unwrap(),
                    lead["unread"]["slot"].as_str().unwrap().to_string(),
                    lead["unread"]["reason"].as_str().unwrap().to_string(),
                ));
        }
    }
    assert_eq!(blobs, 1, "the scan stored one blob");
    Scan { rows, leads }
}

fn key() -> serde_json::Value {
    serde_json::from_str(
        &std::fs::read_to_string(fixture_dir().join("rows.expected.json")).unwrap(),
    )
    .unwrap()
}

fn files(key: &serde_json::Value, field: &str) -> BTreeSet<String> {
    key[field]
        .as_array()
        .unwrap()
        .iter()
        .map(|file| file.as_str().unwrap().to_string())
        .collect()
}

/// A function handed to a runner states its request at the call that
/// handed it, and no other call of the runner adds a row for it.
#[test]
fn a_function_handed_to_a_runner_is_named_only_where_it_was_handed() {
    let scan = scan();
    let key = key();
    let rows_unchecked = files(&key, "rows_unchecked");
    let leads_unchecked = files(&key, "leads_unchecked");
    let mut wrong = Vec::new();
    for (file, want) in key["rows"].as_object().unwrap() {
        if rows_unchecked.contains(file) {
            continue;
        }
        let want: BTreeSet<(u64, String)> = want
            .as_array()
            .unwrap()
            .iter()
            .map(|row| {
                (
                    row[0].as_u64().unwrap(),
                    row[1].as_str().unwrap().to_string(),
                )
            })
            .collect();
        let got = scan.rows.get(file).cloned().unwrap_or_default();
        if got != want {
            wrong.push(format!("{file}: want rows {want:?}, got {got:?}"));
        }
    }
    let leads = key["leads"].as_object().unwrap();
    for (file, want) in leads {
        let want: BTreeSet<(u64, String, String)> = want
            .as_array()
            .unwrap()
            .iter()
            .map(|lead| {
                (
                    lead[0].as_u64().unwrap(),
                    lead[1].as_str().unwrap().to_string(),
                    lead[2].as_str().unwrap().to_string(),
                )
            })
            .collect();
        let got = scan.leads.get(file).cloned().unwrap_or_default();
        if got != want {
            wrong.push(format!("{file}: want possible calls {want:?}, got {got:?}"));
        }
    }
    for (file, got) in &scan.leads {
        if !leads.contains_key(file) && !leads_unchecked.contains(file) {
            wrong.push(format!("{file}: want no possible call, got {got:?}"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
