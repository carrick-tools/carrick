//! No command scans a repository on a developer's machine (carrick#5321,
//! carrick#5324). `index` and `resume` are retired: whatever their flags and
//! whatever `CARRICK_INTERNAL_SCAN` says, each refuses with one line pointing
//! at `carrick refresh`, exits 2, and writes, logs and spawns nothing. The
//! bare `carrick <path>` scan runs only where Carrick builds the index, with
//! `CARRICK_INTERNAL_SCAN=1`, and refuses the same way without it.
//!
//! This repo's `.cargo/config.toml` sets the variable for every test, so each
//! refusal here removes it or sets it on purpose.
use std::path::Path;
use std::process::{Command, Output};

const VAR: &str = "CARRICK_INTERNAL_SCAN";
const REFUSAL: &str = "Carrick builds your index in the cloud and does not scan this machine. \
                       Run `carrick refresh` to download it.";

fn git(path: &Path, args: &[&str]) {
    let out = Command::new("git")
        .arg("-C")
        .arg(path)
        .args(args)
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .env_remove("GIT_INDEX_FILE")
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
}

/// One committed repo with one route, inside a folder that is its own HOME,
/// so a log or a lock written anywhere under HOME is seen.
fn fixture() -> tempfile::TempDir {
    let temp = tempfile::tempdir().unwrap();
    let repo = temp.path().join("orders");
    std::fs::create_dir_all(&repo).unwrap();
    std::fs::write(
        repo.join("app.ts"),
        "declare const app: { get(path: string, handler: () => unknown): void };\n\
         app.get(\"/orders\", () => ({ id: 1 }));\n",
    )
    .unwrap();
    std::fs::write(
        repo.join("package.json"),
        r#"{"name":"orders","version":"1.0.0"}"#,
    )
    .unwrap();
    std::fs::write(
        repo.join("carrick.json"),
        r#"{"service_name":"orders","include":["."]}"#,
    )
    .unwrap();
    git(&repo, &["init", "-q"]);
    git(&repo, &["config", "user.email", "fixture@carrick.test"]);
    git(&repo, &["config", "user.name", "fixture"]);
    git(&repo, &["add", "."]);
    git(&repo, &["commit", "-qm", "fixture"]);
    temp
}

fn run(temp: &Path, args: &[&str], allowed: bool) -> Output {
    let home = temp.join("home");
    std::fs::create_dir_all(&home).unwrap();
    let mut command = Command::new(env!("CARGO_BIN_EXE_carrick"));
    command
        .args(args)
        .current_dir(temp.join("orders"))
        .env("HOME", &home)
        .env("XDG_CONFIG_HOME", home.join(".config"))
        .env("CARRICK_MOCK_ALL", "1")
        .env("CARRICK_NO_KEEP_AWAKE", "1")
        .env("CARRICK_NO_UPDATE_CHECK", "1")
        .env("HTTPS_PROXY", "http://127.0.0.1:1")
        .env_remove("CARRICK_TOKEN")
        .env_remove(VAR);
    if allowed {
        command.env(VAR, "1");
    }
    command.output().unwrap()
}

/// Every file under `dir`, relative, sorted: what a run left behind.
fn files(dir: &Path) -> Vec<String> {
    let mut out = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(next) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&next) else {
            continue;
        };
        for entry in entries {
            let path = entry.unwrap().path();
            if path.file_name().is_some_and(|name| name == ".git") {
                continue;
            }
            if path.is_dir() {
                stack.push(path);
            } else {
                out.push(path.strip_prefix(dir).unwrap().display().to_string());
            }
        }
    }
    out.sort();
    out
}

#[test]
fn every_scan_refuses_without_the_internal_variable_and_leaves_nothing() {
    let cases: [(&[&str], &str); 5] = [
        (&["index"], "carrick index: "),
        (&["index", "--dispatch"], "carrick index: "),
        (&["index", "--detach"], "carrick index: "),
        (&["resume"], "carrick resume: "),
        (&["."], "carrick: "),
    ];
    for (args, prefix) in cases {
        refuses(args, prefix, false);
    }
}

/// The retired commands refuse with the variable set too: no flag and no
/// environment brings the laptop scan back (carrick#5324).
#[test]
fn index_and_resume_refuse_even_with_the_internal_variable() {
    let cases: [(&[&str], &str); 6] = [
        (&["index"], "carrick index: "),
        (&["index", "--dispatch"], "carrick index: "),
        (
            &["index", "--infer", "--allow-unprepared"],
            "carrick index: ",
        ),
        (&["index", "--detach", "--no-keep-awake"], "carrick index: "),
        (&["resume"], "carrick resume: "),
        (&["resume", "--json"], "carrick resume: "),
    ];
    for (args, prefix) in cases {
        refuses(args, prefix, true);
    }
}

/// Run `args` on a fresh fixture and assert the one-line refusal, exit 2,
/// and nothing written.
fn refuses(args: &[&str], prefix: &str, allowed: bool) {
    let temp = fixture();
    let before = files(temp.path());
    let output = run(temp.path(), args, allowed);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(2), "{args:?}: {stderr}");
    assert_eq!(
        stderr.trim_end(),
        format!("{prefix}{REFUSAL}"),
        "{args:?}: one line, and only that line"
    );
    assert!(output.stdout.is_empty(), "{args:?}: nothing on stdout");
    assert_eq!(
        files(temp.path()),
        before,
        "{args:?}: no index, log, lock or job file was written"
    );
}

/// The bare scan with no path is the scan of the current folder.
#[test]
fn the_bare_scan_with_no_path_refuses_too() {
    let temp = fixture();
    let output = run(temp.path(), &[], false);
    assert_eq!(output.status.code(), Some(2));
    assert_eq!(
        String::from_utf8_lossy(&output.stderr).trim_end(),
        format!("carrick: {REFUSAL}")
    );
}

/// Asking which build this is, or for help, scans nothing and stays open.
#[test]
fn version_and_help_answer_without_the_variable() {
    let temp = fixture();
    for args in [&["--version"][..], &["--help"][..]] {
        let output = run(temp.path(), args, false);
        assert_eq!(output.status.code(), Some(0), "{args:?}");
        assert!(
            !String::from_utf8_lossy(&output.stderr).contains(REFUSAL),
            "{args:?}"
        );
    }
}

/// The control: with the variable set, the bare scan runs. The refusal above
/// is the gate, not a scan that fails on this fixture.
#[test]
fn with_the_internal_variable_the_scan_runs() {
    let temp = fixture();
    let output = run(temp.path(), &["."], true);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{stderr}");
    assert!(!stderr.contains(REFUSAL), "{stderr}");
}

/// The hidden laptop build is gone, not gated: it is no command at all.
#[test]
fn the_hidden_local_index_build_is_no_command() {
    let temp = fixture();
    let output = run(temp.path(), &["__local-index"], true);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(2), "{stderr}");
    assert!(
        stderr.contains("`__local-index` is not a carrick command"),
        "{stderr}"
    );
    assert!(!temp.path().join("orders/.carrick").exists());
}
