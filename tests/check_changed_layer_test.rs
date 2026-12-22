//! Does `carrick check --changed` answer the same on the engine bundle that
//! holds no TypeScript 6 (`src/sidecar/lister/ts7-bundle.mjs`) as on the
//! engine that ships today? ($0, no model, no cloud.)
//!
//! Six edits, each run on two copies of one workspace indexed by today's
//! engine: once with the check on today's engine, once with it on the bundle.
//! The whole JSON answer is compared, less the time it took. Each edit also
//! states what today's engine must find, so two empty answers never pass.

use serde_json::Value;
use serial_test::serial;
use std::path::{Path, PathBuf};
use std::process::Command;

#[path = "support/hosted_index.rs"]
mod hosted_index;

fn repo_file(rel: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(rel)
}

fn copy_tree(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).expect("create the destination");
    for entry in std::fs::read_dir(from).unwrap_or_else(|e| panic!("read {}: {e}", from.display()))
    {
        let entry = entry.expect("dir entry");
        let target = to.join(entry.file_name());
        if entry.file_type().expect("file type").is_dir() {
            copy_tree(&entry.path(), &target);
        } else {
            std::fs::copy(entry.path(), &target).expect("copy a fixture file");
        }
    }
}

/// Commit at a fixed time, so the base commit both runs print is the same.
fn git(repo: &Path, args: &[&str]) {
    let out = Command::new("git")
        .arg("-C")
        .arg(repo)
        .args([
            "-c",
            "user.email=fixture@carrick.test",
            "-c",
            "user.name=fixture",
        ])
        .args(args)
        .env("GIT_AUTHOR_DATE", "2026-01-01T00:00:00Z")
        .env("GIT_COMMITTER_DATE", "2026-01-01T00:00:00Z")
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .env_remove("GIT_INDEX_FILE")
        .output()
        .unwrap_or_else(|e| panic!("git {args:?}: {e}"));
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}

/// The fixture as a workspace of one repo, committed, with its package
/// installed where a package manager puts it.
fn workspace() -> tempfile::TempDir {
    let dir = tempfile::tempdir().expect("temp dir");
    let repo = dir.path().join("mono");
    let fixture = repo_file("tests/fixtures/six-edits");
    copy_tree(&fixture.join("apps"), &repo.join("apps"));
    std::fs::copy(fixture.join("carrick.json"), repo.join("carrick.json")).expect("carrick.json");
    std::fs::write(repo.join(".gitignore"), "node_modules\n").expect("write .gitignore");
    for service in ["people", "orders", "notices"] {
        copy_tree(
            &fixture.join("installed"),
            &repo.join("apps").join(service).join("node_modules"),
        );
    }
    git(&repo, &["init", "-q", "."]);
    git(&repo, &["add", "-A"]);
    git(&repo, &["commit", "-qm", "fixture"]);
    std::fs::write(
        dir.path().join("carrick-workspace.json"),
        "{ \"repos\": [\"./mono\"] }\n",
    )
    .expect("write the workspace file");
    dir
}

/// A command as a customer's machine runs it, on the engine in `engine`.
fn command(root: &Path, engine: &Path) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_carrick"));
    command
        .current_dir(root)
        .env_remove("CARRICK_INTERNAL_SCAN")
        .env_remove("CARRICK_TOKEN")
        .env_remove("CARRICK_CHECK_RESCAN")
        .env("CARRICK_SIDECAR_DIR", engine)
        .env("HOME", root.join("home"))
        .env("XDG_CONFIG_HOME", root.join(".test-credentials"))
        .env("CARRICK_MOCK_ALL", "1")
        // How axios wraps a payload, which a real index asks a model once.
        .env(
            "CARRICK_MOCK_FIXTURE_DIR",
            repo_file("tests/fixtures/six-edits/__llm__"),
        )
        .env("CARRICK_CHECK_BUDGET_MS", "600000")
        .env("RUST_LOG", "debug");
    command
}

type Edit = &'static [(&'static str, &'static str, &'static str)];

fn apply(root: &Path, edit: Edit) {
    for (file, from, to) in edit {
        let path = root.join("mono/apps").join(file);
        let text = std::fs::read_to_string(&path).expect("read the file to edit");
        assert!(
            text.contains(from),
            "{file} no longer contains {from:?}:\n{text}"
        );
        std::fs::write(&path, text.replace(from, to)).expect("write the edit");
    }
}

struct Checked {
    answer: Value,
    log: String,
}

/// Index the fixture on today's engine, make `edit`, and check it on `engine`.
fn check(edit: Edit, engine: &Path, env: &[(&str, &str)]) -> Checked {
    let dir = workspace();
    let root = dir.path();
    let today = repo_file("src/sidecar");
    let indexed = hosted_index::hosted_index_inferred(root, &|| command(root, &today));
    assert!(
        indexed.status.success(),
        "refresh: {}",
        String::from_utf8_lossy(&indexed.stderr)
    );
    let _ = std::fs::remove_dir_all(root.join("home/.carrick/logs"));
    apply(root, edit);

    let out = command(root, engine)
        .args(["check", "--changed", "--json", "--workspace"])
        .arg(root)
        .envs(env.iter().copied())
        .output()
        .expect("spawn check --changed --json");
    let text = String::from_utf8_lossy(&out.stdout)
        .replace(
            &root.canonicalize().expect("the root").display().to_string(),
            "<root>",
        )
        .replace(&root.display().to_string(), "<root>");
    let mut answer: Value = serde_json::from_str(&text).unwrap_or_else(|e| {
        panic!(
            "not JSON: {e}\n{text}\n{}",
            String::from_utf8_lossy(&out.stderr)
        )
    });
    answer
        .as_object_mut()
        .expect("an object")
        .remove("elapsed_ms");

    let mut log = String::from_utf8_lossy(&out.stderr).into_owned();
    if let Ok(entries) = std::fs::read_dir(root.join("home/.carrick/logs/runs")) {
        for entry in entries.flatten() {
            log.push_str(&std::fs::read_to_string(entry.path()).unwrap_or_default());
        }
    }
    Checked { answer, log }
}

/// The bundle, or `None` where neither it nor the engine it is made of is
/// built. In CI its absence is a failure: the job builds it.
fn bundle() -> Option<PathBuf> {
    let bundle = repo_file("src/sidecar/dist/ts7-bundle");
    if bundle.join("dist/src/index.js").exists() {
        return Some(bundle);
    }
    assert!(
        std::env::var_os("CI").is_none(),
        "CI did not build the engine bundle"
    );
    eprintln!("Skipping: run `node lister/ts7-bundle.mjs` in src/sidecar first");
    None
}

/// `found` is what each problem's reason must hold, on today's engine, or
/// `None` where the edit breaks nothing. The workspace is one repo with both
/// ends in it, so a break is listed at each.
fn same_answer(edit: Edit, found: Option<&str>) {
    let Some(bundle) = bundle() else { return };
    let today = check(edit, &repo_file("src/sidecar"), &[]);
    let problems = today.answer["problems"].as_array().expect("problems");
    let expected = if found.is_some() { 2 } else { 0 };
    assert_eq!(problems.len(), expected, "{:#}", today.answer);
    for problem in problems {
        assert_eq!(problem["kind"], "incompatible");
        let reason = problem["reason"].as_str().unwrap_or_default();
        assert!(reason.contains(found.unwrap_or_default()), "{reason}");
    }
    let ran_on_layer = |checked: &Checked| checked.log.contains("compiler layer: ");
    assert!(
        !ran_on_layer(&today),
        "today's engine runs no compiler layer"
    );

    let layer = check(edit, &bundle, &[]);
    assert!(
        ran_on_layer(&layer),
        "the check did not run on the layer:\n{}",
        layer.log
    );
    assert_eq!(
        format!("{:#}", layer.answer),
        format!("{:#}", today.answer),
        "the bundle's answer is not today's"
    );
}

/// A: the route's response declares one field with another type.
const ROUTE_TYPE: Edit = &[
    (
        "people/src/people.controller.ts",
        "list(): PeopleResponse {",
        "list(): { success: boolean; data: Person[]; count: string } {",
    ),
    (
        "people/src/people.controller.ts",
        "const response: PeopleResponse = {",
        "const response = {",
    ),
    (
        "people/src/people.controller.ts",
        "count: data.length,",
        "count: String(data.length),",
    ),
];

/// B: the call states another type for the response.
const CALL_TYPE: Edit = &[
    (
        "notices/src/server.ts",
        "axios.get<PeopleResponse>",
        "axios.get<{ count: string }>",
    ),
    (
        "notices/src/server.ts",
        "people.data.count || 0",
        "Number(people.data.count) || 0",
    ),
];

/// C: the call states no type, and its code uses the field as another one.
const UNTYPED_CALL: Edit = &[
    (
        "notices/src/server.ts",
        "axios.get<PeopleResponse>",
        "axios.get",
    ),
    (
        "notices/src/server.ts",
        "people.data.count || 0",
        "Number(people.data.count.toUpperCase())",
    ),
];

/// D: the call goes through a client made with a base address.
const CLIENT_INSTANCE: Edit = &[
    (
        "notices/src/server.ts",
        "@Controller(\"api/notices\")",
        "const people = axios.create({ baseURL: PEOPLE_SERVICE_URL });\n\n@Controller(\"api/notices\")",
    ),
    (
        "notices/src/server.ts",
        "const people = await axios.get<PeopleResponse>(`${PEOPLE_SERVICE_URL}/api/people`)",
        "const listed = await people.get<{ count: string }>(\"/api/people\")",
    ),
    (
        "notices/src/server.ts",
        "people.data.count || 0",
        "Number(listed.data.count) || 0",
    ),
];

/// E: a new call inside a class behind an interface.
const PORT: Edit = &[(
    "people/src/people.service.ts",
    "export class PeopleService {",
    r#"export interface OrdersPort {
  list(path: string): Promise<{ id: string }[]>;
}

export class HttpOrdersPort implements OrdersPort {
  async list(path: string): Promise<{ id: string }[]> {
    const response = await axios.get<{ id: string }[]>(`${ORDER_SERVICE_URL}${path}`);
    return response.data;
  }
}

export async function orderIds(port: OrdersPort): Promise<string[]> {
  const orders = await port.list("/api/orders");
  return orders.map((order) => order.id);
}

export const readIds = () => orderIds(new HttpOrdersPort());

export class PeopleService {"#,
)];

/// F: the call is a `fetch`, and the body is asserted to be another type.
const FETCH_ASSERTED: Edit = &[
    (
        "notices/src/server.ts",
        "await axios.get<PeopleResponse>(`${PEOPLE_SERVICE_URL}/api/people`)",
        "{ data: (await (await fetch(`${PEOPLE_SERVICE_URL}/api/people`)).json()) as { count: string } }",
    ),
    (
        "notices/src/server.ts",
        "people.data.count || 0",
        "Number(people.data.count) || 0",
    ),
];

#[test]
#[serial]
fn edit_a_route_type() {
    same_answer(ROUTE_TYPE, Some("'count' is string on the producer"));
}

#[test]
#[serial]
fn edit_b_call_type() {
    same_answer(CALL_TYPE, Some("'count' is number on the producer"));
}

#[test]
#[serial]
fn edit_c_untyped_call() {
    same_answer(
        UNTYPED_CALL,
        Some("'toUpperCase' does not exist on type 'number"),
    );
}

#[test]
#[serial]
fn edit_d_client_instance() {
    same_answer(CLIENT_INSTANCE, Some("'count' is number on the producer"));
}

#[test]
#[serial]
fn edit_e_port() {
    same_answer(PORT, None);
}

#[test]
#[serial]
fn edit_f_fetch_asserted() {
    same_answer(FETCH_ASSERTED, Some("'count' is number on the producer"));
}

/// The bundle with a compiler that dies part way through the first `cuts`
/// times it runs, and answers after that.
#[cfg(unix)]
fn bundle_on_dying_compiler(cuts: u32) -> Option<tempfile::TempDir> {
    use std::os::unix::fs::PermissionsExt;
    let bundle = bundle()?;
    // Under the engine's folder, where the judge finds its installer.
    let dir = tempfile::tempdir_in(bundle.parent().expect("dist")).expect("temp dir");
    let copied = Command::new("cp")
        .arg("-R")
        .arg(format!("{}/.", bundle.display()))
        .arg(dir.path())
        .status();
    assert!(copied.expect("run cp").success());
    // The engine finds the compiler npm installed from its own place, so a
    // copy of that install beside it is the one it runs: the API package by
    // link, the platform package copied, so the executable's own folder (the
    // one the compiler names its library files by) holds the stand-in.
    let installed = repo_file("src/sidecar/node_modules");
    let modules = dir.path().join("node_modules");
    std::fs::create_dir_all(modules.join("@typescript")).expect("node_modules");
    std::os::unix::fs::symlink(
        installed.join("typescript-native"),
        modules.join("typescript-native"),
    )
    .expect("link the compiler's API");
    let platform = std::fs::read_dir(installed.join("@typescript"))
        .expect("the compiler")
        .next()
        .expect("a platform")
        .expect("dir entry")
        .path();
    let copied = Command::new("cp")
        .arg("-R")
        .arg(&platform)
        .arg(modules.join("@typescript"))
        .status();
    assert!(copied.expect("run cp").success());
    let lib = modules
        .join("@typescript")
        .join(platform.file_name().expect("platform name"))
        .join("lib");
    let (tsc, real) = (lib.join("tsc"), lib.join("real-tsc"));
    std::fs::rename(&tsc, &real).expect("move the compiler");
    let script = format!(
        "#!/bin/sh\nreal='{}'\nruns='{}'\n\
         if [ \"$1\" != --api ]; then exec \"$real\" \"$@\"; fi\n\
         echo run >> \"$runs\"\n\
         if [ \"$(wc -l < \"$runs\")\" -gt {cuts} ]; then exec \"$real\" \"$@\"; fi\n\
         \"$real\" \"$@\" | {{ dd bs=1 count=60000 2>/dev/null; kill -9 $$; }}\n",
        real.display(),
        dir.path().join("runs").display(),
    );
    std::fs::write(&tsc, script).expect("write the stand-in");
    std::fs::set_permissions(&tsc, std::fs::Permissions::from_mode(0o755)).expect("chmod");
    Some(dir)
}

/// One crash costs time and nothing else: the request is asked again of a new
/// compiler, and the answer is today's.
#[test]
#[serial]
#[cfg(unix)]
fn a_compiler_that_dies_once_changes_no_answer() {
    let Some(engine) = bundle_on_dying_compiler(1) else {
        return;
    };
    let today = check(CALL_TYPE, &repo_file("src/sidecar"), &[]);
    let layer = check(CALL_TYPE, engine.path(), &[]);
    assert!(
        layer.log.contains("asking this request once more"),
        "{}",
        layer.log
    );
    assert_eq!(format!("{:#}", layer.answer), format!("{:#}", today.answer));
}

/// A compiler that always dies: the check finishes, states no break, and lists
/// the sites it could not read. The walk's sites say `compiler_stopped`: the
/// engine marks the answer, and the reason has words of its own.
#[test]
#[serial]
#[cfg(unix)]
fn a_compiler_that_always_dies_leaves_the_sites_unread() {
    let Some(engine) = bundle_on_dying_compiler(u32::MAX) else {
        return;
    };
    let checked = check(CALL_TYPE, engine.path(), &[]);
    assert!(
        checked
            .log
            .contains("the compiler stopped twice on this request"),
        "{}",
        checked.log
    );
    let sites = |list: &str| -> Vec<(u64, String)> {
        let rows = checked.answer[list].as_array().expect("a list").iter();
        rows.map(|row| {
            let reason = row["reason"].as_str().unwrap_or_default();
            (row["line"].as_u64().expect("line"), reason.to_string())
        })
        .collect()
    };
    assert_eq!(checked.answer["problems"], serde_json::json!([]));
    let lost = "compiler_stopped".to_string();
    assert_eq!(sites("unread"), [(29, lost.clone()), (38, lost)]);
    let untyped = sites("not_type_checked");
    assert_eq!(
        untyped.iter().map(|(line, _)| *line).collect::<Vec<_>>(),
        [28, 31]
    );
    assert!(
        untyped
            .iter()
            .all(|(_, reason)| reason.contains("nothing is claimed")),
        "{untyped:?}"
    );
}
