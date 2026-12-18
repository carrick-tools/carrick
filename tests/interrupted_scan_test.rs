//! What a run does when it is stopped, driven at the built binary with real
//! signals and real streams (carrick#1386, carrick#1387).
//!
//! Both defects were found this way and neither can be reproduced any other
//! way: a mocked scan inside a test process has no terminal to lose and no
//! pass whose thread a signal has to reach. Each case here fails the way the
//! field report did — a run that ignores the signal and finishes, a run that
//! panics on a print — rather than by an assertion on an intermediate.

#![cfg(unix)]

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

/// The binary, with the variable the cloud runner's scan needs: these tests
/// signal that scan, which nothing a customer runs can start (carrick#5321).
fn carrick_command() -> std::process::Command {
    let mut command = std::process::Command::new(env!("CARGO_BIN_EXE_carrick"));
    command.env("CARRICK_INTERNAL_SCAN", "1");
    command
}

/// Far past what any of these runs needs, and short enough that a run which
/// ignores its signal fails the test rather than holding CI.
const DEADLINE: Duration = Duration::from_secs(120);

/// The exit code a run stopped by SIGTERM reports: 128 plus the signal.
const TERMINATED: i32 = 143;

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

/// A mocked scan of `target`, with a home of its own so its log file and
/// credential lookups cannot touch the developer's.
fn scan(target: &Path, home: &Path) -> Command {
    let mut command = carrick_command();
    command
        .arg(target)
        .arg("--allow-unprepared")
        .env("HOME", home)
        .env("CARRICK_MOCK_ALL", "1")
        // A fixture tree has no node_modules, so every endpoint it indexes
        // would be typeless; this run is about the signal, not the types.
        .env("CARRICK_ALLOW_MISSING_TYPES", "1")
        .env_remove("CARRICK_RUN_ID")
        .env_remove("CARRICK_RUN_PHASE")
        .env_remove("GITHUB_REPOSITORY")
        .env_remove("GITHUB_ACTIONS")
        .env_remove("CI")
        .stdin(Stdio::null());
    command
}

fn send(child: &Child, signal: libc::c_int) {
    // SAFETY: a signal to a child this test spawned and has not reaped.
    let sent = unsafe { libc::kill(child.id() as libc::pid_t, signal) };
    assert_eq!(sent, 0, "could not signal the scan");
}

/// The run's exit code, or a failure naming how long it went on for.
fn code_within(child: &mut Child, deadline: Duration, what: &str) -> i32 {
    let start = Instant::now();
    loop {
        if let Some(status) = child.try_wait().expect("poll the scan") {
            return status.code().unwrap_or_else(|| {
                panic!("the scan was killed by a signal rather than ending itself")
            });
        }
        if start.elapsed() > deadline {
            let _ = child.kill();
            let _ = child.wait();
            panic!("{what} after {:.0}s", start.elapsed().as_secs_f64());
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// A signal during a CPU-bound pass ends the run, rather than being noticed
/// when the pass that was running happens to finish (carrick#1387).
///
/// The scan is of this repo's whole fixture tree, which takes several seconds
/// of parsing and analysis with nothing in it that awaits; the signal lands
/// while that is going on. Before the watcher, every such signal was acted on
/// only at the end: SIGTERM at one second of a nine-second scan ran to
/// completion and exited 0.
#[test]
fn a_signal_during_an_analysis_pass_ends_the_run() {
    let home = tempfile::tempdir().expect("a home for the run");
    let mut child = scan(&repo_root().join("tests/fixtures"), home.path())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("start a scan");

    // Into the analysis, and nowhere near the end of it.
    std::thread::sleep(Duration::from_secs(2));
    assert!(
        child.try_wait().expect("poll the scan").is_none(),
        "the scan was over before it could be signalled"
    );
    send(&child, libc::SIGTERM);

    let code = code_within(&mut child, DEADLINE, "the signalled scan was still running");
    assert_eq!(
        code, TERMINATED,
        "a signalled run ends with the signal's code, not with the run's"
    );
}

/// The same, for the wait on the type sidecar: a blocking wait, and where a
/// scan of a large repo spends its minutes (carrick#1387).
///
/// The sidecar here answers nothing at all, so the wait is the readiness
/// budget in full — five minutes, set higher than the deadline on purpose. A
/// run that can only notice the signal when the wait ends fails this by
/// outliving it.
#[test]
fn a_signal_during_the_wait_on_the_sidecar_ends_the_run() {
    let home = tempfile::tempdir().expect("a home for the run");
    let sidecar = home.path().join("sidecar/dist/src");
    std::fs::create_dir_all(&sidecar).expect("a directory for the sidecar");
    // Node is already required to run the real one, and this is the whole of
    // a sidecar that never becomes ready: it holds its streams open and
    // answers nothing.
    std::fs::write(
        sidecar.join("index.js"),
        "process.stdin.on('end', () => process.exit(0));\nprocess.stdin.resume();\n",
    )
    .expect("write the sidecar that never answers");

    let mut child = scan(&repo_root().join("examples/express-single"), home.path())
        .env("CARRICK_SIDECAR_DIR", home.path().join("sidecar"))
        .env("CARRICK_SIDECAR_READY_TIMEOUT_SECS", "600")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("start a scan");

    std::thread::sleep(Duration::from_secs(2));
    assert!(
        child.try_wait().expect("poll the scan").is_none(),
        "the scan was over before it could be signalled"
    );
    send(&child, libc::SIGTERM);

    let code = code_within(
        &mut child,
        DEADLINE,
        "the scan served the whole readiness budget after being signalled",
    );
    assert_eq!(code, TERMINATED);
}

/// And for the wait on a sidecar FRAME, which is where a ready sidecar keeps
/// the scan: `capture_v2` and `check_v2` read their answer there, for up to
/// fifteen minutes per frame, on the thread the analysis is on (carrick#1387).
///
/// The sidecar here becomes ready, answers everything the run asks before the
/// capture, and then goes silent on the capture itself. A run that can only
/// notice the signal when that frame arrives fails this by outliving the
/// deadline, which is an eighth of the budget it would be serving.
#[test]
fn a_signal_during_the_wait_on_a_sidecar_frame_ends_the_run() {
    let home = tempfile::tempdir().expect("a home for the run");
    let sidecar = home.path().join("sidecar/dist/src");
    std::fs::create_dir_all(&sidecar).expect("a directory for the sidecar");
    // Marker rather than a sleep: the run has to have ASKED for the capture
    // before the signal means anything, and how long it takes to get there is
    // the machine's business.
    let asked = home.path().join("capture-asked");
    std::fs::write(
        sidecar.join("index.js"),
        format!(
            r#"const fs = require("fs");
let buffered = "";
process.stdin.on("data", (chunk) => {{
  buffered += chunk;
  let end;
  while ((end = buffered.indexOf("\n")) >= 0) {{
    const line = buffered.slice(0, end);
    buffered = buffered.slice(end + 1);
    if (!line.trim()) continue;
    let request;
    try {{ request = JSON.parse(line); }} catch (e) {{ continue; }}
    const answer = (fields) =>
      process.stdout.write(
        JSON.stringify(Object.assign({{ request_id: request.request_id }}, fields)) + "\n"
      );
    switch (request.action) {{
      case "init":
        answer({{ status: "ready", init_time_ms: 1 }});
        break;
      case "bundle":
        answer({{ status: "success", dts_content: "", manifest: [], symbol_failures: [] }});
        break;
      case "infer":
        answer({{ status: "success", inferred_types: [] }});
        break;
      case "resolve_definitions":
        answer({{ status: "success", definitions: [] }});
        break;
      case "capture_v2":
        // Asked, and never answered: this is the wait under test.
        fs.writeFileSync({asked:?}, "asked");
        break;
      default:
        answer({{ status: "success" }});
    }}
  }}
}});
process.stdin.on("end", () => process.exit(0));
process.stdin.resume();
"#,
            asked = asked.to_string_lossy()
        ),
    )
    .expect("write the sidecar that answers everything but the capture");

    let mut child = scan(&repo_root().join("examples/express-single"), home.path())
        .env("CARRICK_SIDECAR_DIR", home.path().join("sidecar"))
        .env("CARRICK_SIDECAR_READY_TIMEOUT_SECS", "600")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("start a scan");

    let start = Instant::now();
    while !asked.exists() {
        if start.elapsed() > DEADLINE {
            let _ = child.kill();
            let _ = child.wait();
            panic!("the scan never asked the sidecar for a capture");
        }
        assert!(
            child.try_wait().expect("poll the scan").is_none(),
            "the scan was over before it could be signalled"
        );
        std::thread::sleep(Duration::from_millis(50));
    }
    send(&child, libc::SIGTERM);

    let code = code_within(
        &mut child,
        DEADLINE,
        "the scan was still waiting on the capture frame",
    );
    assert_eq!(code, TERMINATED);
}

/// The exit code a run stopped by SIGINT reports: 128 plus the signal.
const INTERRUPTED: i32 = 130;

/// A signal while several services are analysed side by side, each on a
/// thread of its own and each waiting on a sidecar of its own, ends the run
/// (carrick#2216).
///
/// The first sidecar process, the one `main` starts, becomes ready. Every
/// process started for a service answers nothing, so four service threads sit
/// in their readiness waits when the signal lands. A run that can only notice
/// the signal on the thread it arrived on, or once a service ends, fails this
/// by outliving the deadline.
#[test]
fn a_signal_while_services_run_side_by_side_ends_the_run() {
    let home = tempfile::tempdir().expect("a home for the run");
    let sidecar = home.path().join("sidecar/dist/src");
    std::fs::create_dir_all(&sidecar).expect("a directory for the sidecar");
    let marks = home.path().join("marks");
    std::fs::create_dir_all(&marks).expect("a directory for the marks");
    std::fs::write(
        sidecar.join("index.js"),
        format!(
            r#"const fs = require("fs");
const path = require("path");
let first = true;
try {{ fs.writeFileSync(path.join({marks:?}, "main"), "", {{ flag: "wx" }}); }} catch (e) {{ first = false; }}
if (!first) fs.writeFileSync(path.join({marks:?}, `service-${{process.pid}}`), "");
let buffered = "";
process.stdin.on("data", (chunk) => {{
  buffered += chunk;
  let end;
  while ((end = buffered.indexOf("\n")) >= 0) {{
    const line = buffered.slice(0, end);
    buffered = buffered.slice(end + 1);
    if (!line.trim() || !first) continue;
    let request;
    try {{ request = JSON.parse(line); }} catch (e) {{ continue; }}
    process.stdout.write(JSON.stringify({{ request_id: request.request_id, status: "ready", init_time_ms: 1 }}) + "\n");
  }}
}});
process.stdin.on("end", () => process.exit(0));
process.stdin.resume();
"#,
            marks = marks.to_string_lossy()
        ),
    )
    .expect("write the sidecar that serves only the first process");

    let mut child = scan(
        &repo_root().join("tests/fixtures/parallel-services"),
        home.path(),
    )
    .env("CARRICK_SIDECAR_DIR", home.path().join("sidecar"))
    .env("CARRICK_SIDECAR_READY_TIMEOUT_SECS", "600")
    .env("CARRICK_SERVICE_CONCURRENCY", "4")
    .stdout(Stdio::null())
    .stderr(Stdio::null())
    .spawn()
    .expect("start a scan");

    let start = Instant::now();
    let waiting = || {
        std::fs::read_dir(&marks)
            .map(|entries| {
                entries
                    .filter_map(Result::ok)
                    .filter(|entry| entry.file_name().to_string_lossy().starts_with("service-"))
                    .count()
            })
            .unwrap_or(0)
    };
    while waiting() < 4 {
        if start.elapsed() > DEADLINE {
            let _ = child.kill();
            let _ = child.wait();
            panic!(
                "only {} service sidecar(s) were started side by side",
                waiting()
            );
        }
        assert!(
            child.try_wait().expect("poll the scan").is_none(),
            "the scan was over before it could be signalled"
        );
        std::thread::sleep(Duration::from_millis(50));
    }
    send(&child, libc::SIGINT);

    let code = code_within(
        &mut child,
        DEADLINE,
        "the scan was still waiting on its services' sidecars",
    );
    assert_eq!(code, INTERRUPTED);
}

/// A run whose terminal goes away finishes instead of panicking on its next
/// print (carrick#1386).
///
/// The read end of the child's stdout is closed while the scan runs, which is
/// what a parent that held the pipes and died leaves behind — an agent harness
/// stopping a run, the case this was found in. Every write after that answers
/// `EPIPE`, and `println!` answers an error by panicking: on the main thread,
/// inside the analysis future, exit 101 before anything could be said to the
/// cloud.
#[test]
fn a_run_whose_output_nobody_reads_still_finishes() {
    let home = tempfile::tempdir().expect("a home for the run");
    let mut child = scan(&repo_root().join("examples/express-multi"), home.path())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("start a scan");

    // The terminal goes away. Dropped now rather than after a wait, because
    // nothing is written to stdout until the run has something to report:
    // every write this run makes to it is a write to a stream that is already
    // gone, which is the case being proven and is not a race.
    drop(child.stdout.take().expect("the scan's stdout"));
    // Its stderr is held to the end, for the panic message a failing run
    // leaves there.
    let mut stderr = child.stderr.take().expect("the scan's stderr");
    let reader = std::thread::spawn(move || {
        let mut text = String::new();
        let _ = stderr.read_to_string(&mut text);
        text
    });
    let said = reader.join().expect("read what the run said");

    let code = code_within(&mut child, DEADLINE, "the scan never ended");
    assert_eq!(
        code, 0,
        "a run whose output nobody can read still finishes: it said {said:?}"
    );
    assert!(
        !said.contains("failed printing to"),
        "the run panicked on a print: {said}"
    );
}

/// A type sidecar that is busy: it records its pid, installs the handlers the
/// real one installs, and then runs synchronous work forever, the way the real
/// one does while it builds a large program. Node runs a signal handler and
/// notices its stdin close only between turns of its event loop, so such a
/// process hears neither a SIGTERM nor its parent going away.
///
/// The first process, the one `main` starts, becomes ready; every process
/// started for a service writes `busy-<pid>` into `marks` and goes busy.
fn busy_sidecars(home: &Path, marks: &Path) {
    let sidecar = home.join("sidecar/dist/src");
    std::fs::create_dir_all(&sidecar).expect("a directory for the sidecar");
    std::fs::create_dir_all(marks).expect("a directory for the marks");
    std::fs::write(
        sidecar.join("index.js"),
        format!(
            r#"const fs = require("fs");
const path = require("path");
process.on("SIGTERM", () => process.exit(0));
process.on("SIGINT", () => process.exit(0));
process.stdin.on("end", () => process.exit(0));
let first = true;
try {{ fs.writeFileSync(path.join({marks:?}, "main"), "", {{ flag: "wx" }}); }} catch (e) {{ first = false; }}
if (!first) {{
  fs.writeFileSync(path.join({marks:?}, `busy-${{process.pid}}`), "");
  for (;;) {{}}
}}
let buffered = "";
process.stdin.on("data", (chunk) => {{
  buffered += chunk;
  let end;
  while ((end = buffered.indexOf("\n")) >= 0) {{
    const line = buffered.slice(0, end);
    buffered = buffered.slice(end + 1);
    if (!line.trim()) continue;
    let request;
    try {{ request = JSON.parse(line); }} catch (e) {{ continue; }}
    process.stdout.write(JSON.stringify({{ request_id: request.request_id, status: "ready", init_time_ms: 1 }}) + "\n");
  }}
}});
process.stdin.resume();
"#,
            marks = marks.to_string_lossy()
        ),
    )
    .expect("write the busy sidecars");
}

/// The pids of the busy sidecars started so far.
fn busy_pids(marks: &Path) -> Vec<libc::pid_t> {
    std::fs::read_dir(marks)
        .map(|entries| {
            entries
                .filter_map(Result::ok)
                .filter_map(|entry| {
                    entry
                        .file_name()
                        .to_string_lossy()
                        .strip_prefix("busy-")?
                        .parse()
                        .ok()
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Fail, and clean up, if `pid` outlives the grace.
fn gone_within(pid: libc::pid_t, grace: Duration, what: &str) {
    let start = Instant::now();
    while alive(pid) {
        if start.elapsed() > grace {
            // SAFETY: a descendant this test started, left running by the
            // failure it is about to report.
            unsafe { libc::kill(pid, libc::SIGKILL) };
            panic!(
                "{what} was still running {:.0}s after its parent ended",
                start.elapsed().as_secs_f64()
            );
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// A scan stopped by SIGTERM ends its services' type sidecars too, even ones
/// too busy to hear the signal or notice their stdin close. Before, the scan
/// exited 143 and the sidecars its service threads held ran on until someone
/// sent them SIGKILL.
#[test]
fn a_signalled_scan_ends_its_busy_type_sidecars() {
    let home = tempfile::tempdir().expect("a home for the run");
    let marks = home.path().join("marks");
    busy_sidecars(home.path(), &marks);

    let mut child = scan(
        &repo_root().join("tests/fixtures/parallel-services"),
        home.path(),
    )
    .env("CARRICK_SIDECAR_DIR", home.path().join("sidecar"))
    .env("CARRICK_SIDECAR_READY_TIMEOUT_SECS", "600")
    .env("CARRICK_SERVICE_CONCURRENCY", "4")
    .stdout(Stdio::null())
    .stderr(Stdio::null())
    .spawn()
    .expect("start a scan");

    let start = Instant::now();
    while busy_pids(&marks).is_empty() {
        if start.elapsed() > DEADLINE {
            let _ = child.kill();
            panic!(
                "no service sidecar started in {:.0}s",
                start.elapsed().as_secs_f64()
            );
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    send(&child, libc::SIGTERM);

    let code = code_within(&mut child, DEADLINE, "the signalled scan was still running");
    assert_eq!(code, TERMINATED);
    let busy = busy_pids(&marks);
    for pid in &busy {
        if let Err(failure) = std::panic::catch_unwind(|| {
            gone_within(*pid, Duration::from_secs(10), "a busy sidecar")
        }) {
            for pid in &busy {
                // SAFETY: descendants this test started, left running by
                // the failure it is about to report.
                unsafe { libc::kill(*pid, libc::SIGKILL) };
            }
            std::panic::resume_unwind(failure);
        }
    }
}

/// Whether `pid` still names a process. `kill(pid, 0)` answers exactly that
/// and sends nothing.
fn alive(pid: libc::pid_t) -> bool {
    // SAFETY: signal zero performs no delivery; it is the existence check.
    unsafe { libc::kill(pid, 0) == 0 }
}
