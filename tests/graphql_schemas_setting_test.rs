//! Declared GraphQL schemas for a code-first server (carrick#1099).
//!
//! Drives the real scanner binary offline over
//! `tests/fixtures/graphql-schemas-setting/`: a two-service monorepo whose
//! `widgets-api` serves a GraphQL schema built by schema-builder calls in
//! side-effect modules with no exports (nothing in its source is SDL), behind
//! one HTTP route, and also sends a document to a third-party GraphQL API. The
//! printed schema sits under `apps/web/dist/`, a build folder of ANOTHER
//! service, which no SDL walk reads. `carrick.json` names it in
//! `widgets-api`'s `graphqlSchemas` with a glob.
//!
//! The cassettes answer only the Hono routes in `index.ts`; every other file
//! gets an empty answer, so every GraphQL row below is deterministic.
//!
//! Before this setting existed, the ticket's free reproduction measured zero
//! GraphQL producers for this tree shape, and the only GraphQL note in the
//! report was suppressed by any GraphQL row, so the service's consumer row
//! silenced it.
//!
//! Answer key: the five root fields of `apps/web/dist/graphql/schema.graphql`,
//! read by hand, each served in the module whose builder call defines it.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::Command;

fn fixture_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/graphql-schemas-setting")
}

/// A copy of the fixture with `widgets-api`'s `graphqlSchemas` replaced, so the
/// fixture on disk stays the answer key and each variant differs from it in
/// exactly that one field. `None` removes the field.
fn variant(graphql_schemas: Option<&[&str]>) -> tempfile::TempDir {
    let dir = tempfile::tempdir().expect("temp fixture dir");
    copy_tree(&fixture_dir(), dir.path());
    let config_path = dir.path().join("carrick.json");
    let mut config: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&config_path).expect("read carrick.json"))
            .expect("parse carrick.json");
    let api = config["services"][0]
        .as_object_mut()
        .expect("first service is an object");
    assert_eq!(api["serviceName"], "widgets-api");
    match graphql_schemas {
        Some(entries) => {
            api.insert("graphqlSchemas".into(), serde_json::json!(entries));
        }
        None => {
            api.remove("graphqlSchemas");
        }
    }
    std::fs::write(&config_path, serde_json::to_vec_pretty(&config).unwrap())
        .expect("write carrick.json");
    dir
}

fn copy_tree(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).expect("create dir");
    for entry in std::fs::read_dir(from).expect("read dir").flatten() {
        let target = to.join(entry.file_name());
        if entry.path().is_dir() {
            copy_tree(&entry.path(), &target);
        } else {
            std::fs::copy(entry.path(), &target).expect("copy file");
        }
    }
}

struct Scan {
    /// `service -> blob`.
    blobs: Vec<(String, serde_json::Value)>,
    stdout: String,
}

impl Scan {
    fn blob(&self, service: &str) -> &serde_json::Value {
        &self
            .blobs
            .iter()
            .find(|(name, _)| name == service)
            .unwrap_or_else(|| panic!("no blob for {service}"))
            .1
    }

    /// `(kind|field, file)` for every GraphQL row in `section` of a service.
    fn graphql_rows(&self, service: &str, section: &str) -> BTreeSet<(String, String)> {
        self.blob(service)[section]
            .as_array()
            .unwrap_or_else(|| panic!("{service} blob has no {section}"))
            .iter()
            .filter(|row| row["key"]["protocol"] == "graphql")
            .map(|row| {
                let file = row["file_path"].as_str().unwrap_or_default();
                let file = file.split(':').next().unwrap_or_default().to_string();
                (
                    format!(
                        "{}|{}",
                        row["key"]["kind"].as_str().unwrap_or_default(),
                        row["key"]["field"].as_str().unwrap_or_default()
                    ),
                    file,
                )
            })
            .collect()
    }
}

fn scan(repo: &Path) -> Scan {
    let storage = tempfile::tempdir().expect("temp storage dir");
    let cache = tempfile::tempdir().expect("temp cache dir");
    let mut cmd = Command::new(PathBuf::from(env!("CARGO_BIN_EXE_carrick")));
    cmd.arg(repo)
        .env("CARRICK_LOCAL_STORAGE_DIR", storage.path())
        .env("CARRICK_LOCAL_STORAGE_ISOLATE", "1")
        .env("CARRICK_CACHE_DIR", cache.path())
        .env("CARRICK_MOCK_ALL", "1")
        .env(
            "CARRICK_MOCK_FIXTURE_DIR",
            format!("{}/", fixture_dir().join("__llm__").display()),
        )
        .env("CARRICK_SKIP_INTENTS", "1")
        // Rows and report lines are under test, not the type layer.
        .env("CARRICK_ALLOW_MISSING_TYPES", "1");
    for var in [
        "GITHUB_REPOSITORY",
        "GITHUB_REF",
        "GITHUB_EVENT_NAME",
        "GITHUB_SHA",
        "GITHUB_RUN_ID",
        "GITHUB_ACTIONS",
        "GITHUB_WORKSPACE",
        "CI",
        "ACTIONS_ID_TOKEN_REQUEST_URL",
        "ACTIONS_ID_TOKEN_REQUEST_TOKEN",
    ] {
        cmd.env_remove(var);
    }
    let output = cmd.output().expect("failed to spawn carrick");
    let stdout = String::from_utf8_lossy(&output.stdout).to_string();
    assert!(
        output.status.success(),
        "scan exited non-zero:\n{}",
        String::from_utf8_lossy(&output.stderr)
    );

    let mut blobs = Vec::new();
    for entry in std::fs::read_dir(storage.path())
        .expect("storage dir")
        .flatten()
        // Blobs only: a type-reach record sits beside each (carrick#3101).
        .filter(|entry| entry.path().extension().is_some_and(|ext| ext == "json"))
    {
        let blob: serde_json::Value =
            serde_json::from_slice(&std::fs::read(entry.path()).expect("read blob"))
                .expect("parse blob");
        let service = blob["service_name"]
            .as_str()
            .expect("blob names its service")
            .to_string();
        blobs.push((service, blob));
    }
    Scan { blobs, stdout }
}

fn rows(items: &[(&str, &str)]) -> BTreeSet<(String, String)> {
    items
        .iter()
        .map(|(key, file)| (key.to_string(), file.to_string()))
        .collect()
}

#[test]
fn declared_schema_attributes_its_root_fields_to_the_serving_service() {
    let scan = scan(&fixture_dir());

    // The declared schema keys the builder's fields objects, so each field is
    // served where its module defines it, though the model is asked about
    // none of them (carrick#1295).
    let queries = "apps/api/src/graphql/widgets/queries.ts";
    let mutations = "apps/api/src/graphql/widgets/mutations.ts";
    assert_eq!(
        scan.graphql_rows("widgets-api", "endpoints"),
        rows(&[
            ("mutation|createWidget", mutations),
            ("mutation|disposeWidget", mutations),
            ("query|health", "apps/api/src/graphql/builder.ts"),
            ("query|widget", queries),
            ("query|widgets", queries),
        ]),
        "every root field of the declared schema is a widgets-api producer"
    );
    // The printed schema sits in widgets-web's directory, and that service
    // declares nothing: it serves none of it.
    assert!(
        scan.graphql_rows("widgets-web", "endpoints").is_empty(),
        "widgets-web must not be credited with the schema under its dist/"
    );
    // Consumer documents are attributed exactly as before.
    assert_eq!(
        scan.graphql_rows("widgets-api", "calls"),
        rows(&[("query|openInvoices", "apps/api/src/billing/invoices.ts")])
    );
    assert_eq!(
        scan.graphql_rows("widgets-web", "calls"),
        rows(&[("query|widgets", "apps/web/src/catalogue.ts")])
    );
    assert!(
        !scan.stdout.contains("graphqlSchemas"),
        "a declaration that worked prints no hint and no warning:\n{}",
        scan.stdout
    );
}

/// Write `content` to `relative` under a variant's root.
fn write(repo: &Path, relative: &str, content: &str) {
    let path = repo.join(relative);
    std::fs::create_dir_all(path.parent().unwrap()).expect("create dir");
    std::fs::write(path, content).expect("write file");
}

/// The five root fields of the printed schema, each where its module
/// defines it.
fn widget_producers() -> BTreeSet<(String, String)> {
    let queries = "apps/api/src/graphql/widgets/queries.ts";
    let mutations = "apps/api/src/graphql/widgets/mutations.ts";
    rows(&[
        ("mutation|createWidget", mutations),
        ("mutation|disposeWidget", mutations),
        ("query|health", "apps/api/src/graphql/builder.ts"),
        ("query|widget", queries),
        ("query|widgets", queries),
    ])
}

/// carrick#5307: a generated config names no `graphqlSchemas`. The printed
/// schema is committed, and widgets-api's code defines every one of its root
/// fields, so the scan finds it and serves it exactly as if it were declared.
#[test]
fn without_the_setting_the_printed_schema_the_code_defines_is_served() {
    let repo = variant(None);
    let scan = scan(repo.path());

    assert_eq!(
        scan.graphql_rows("widgets-api", "endpoints"),
        widget_producers(),
        "every root field of the printed schema is a widgets-api producer"
    );
    assert!(scan.graphql_rows("widgets-web", "endpoints").is_empty());
    assert_eq!(
        scan.graphql_rows("widgets-web", "calls"),
        rows(&[("query|widgets", "apps/web/src/catalogue.ts")]),
        "the frontend's document is a call to the served schema"
    );
    assert_eq!(
        scan.graphql_rows("widgets-api", "calls"),
        rows(&[("query|openInvoices", "apps/api/src/billing/invoices.ts")])
    );
    assert!(
        !scan.stdout.contains("graphqlSchemas"),
        "a schema found in the code prints no hint:\n{}",
        scan.stdout
    );
    assert!(
        !scan
            .stdout
            .contains("which no service in this repository serves"),
        "{}",
        scan.stdout
    );
}

/// A committed schema whose root fields the code does not all define is not
/// found: a vendor copy that one module-scope call happens to key on stays
/// another API's, and the server's own fields are still served.
#[test]
fn a_vendor_schema_the_code_only_touches_stays_another_apis() {
    let repo = variant(None);
    write(
        repo.path(),
        "tools/vendor/billing.graphql",
        "type Query {\n  openInvoices: [Invoice!]!\n  invoice(id: ID!): Invoice\n}\n\n\
         type Invoice {\n  id: ID!\n  total: Float!\n}\n",
    );
    // A module-scope call through a package whose object keys one vendor
    // root field with a function: the reader places it, and only it.
    write(
        repo.path(),
        "apps/web/src/menu.ts",
        "import { defineMenu } from 'menu-kit';\n\n\
         export const menu = defineMenu({\n  openInvoices: () => 'Open invoices',\n});\n",
    );
    let scan = scan(repo.path());

    assert_eq!(
        scan.graphql_rows("widgets-api", "endpoints"),
        widget_producers()
    );
    assert!(scan.graphql_rows("widgets-web", "endpoints").is_empty());
    // The api's billing document is now attributed to the vendor copy: a
    // call to another team's API, not indexed.
    assert!(scan.graphql_rows("widgets-api", "calls").is_empty());
    assert!(
        scan.stdout.contains("tools/vendor/billing.graphql"),
        "the vendor copy is reported as a schema no service serves:\n{}",
        scan.stdout
    );
}

/// Two services whose code each defines every root field of the printed
/// schema: which one serves it is not read, so neither does.
#[test]
fn a_printed_schema_two_services_define_is_served_by_neither() {
    let repo = variant(None);
    copy_tree(
        &fixture_dir().join("apps/api/src/graphql"),
        &repo.path().join("apps/web/src/graphql"),
    );
    let scan = scan(repo.path());

    assert!(scan.graphql_rows("widgets-api", "endpoints").is_empty());
    assert!(scan.graphql_rows("widgets-web", "endpoints").is_empty());
}

/// Six more query fields, defined in code, for the share tests: with the
/// fixture's five, a print of eleven defined fields.
const EXTRA_FIELDS: [&str; 6] = ["gadgets", "gizmos", "sprockets", "cogs", "levers", "dials"];

fn add_extra_fields(repo: &Path) {
    let fields: String = EXTRA_FIELDS
        .iter()
        .map(|name| format!("  {name}: t.string({{ resolve: () => '{name}' }}),\n"))
        .collect();
    write(
        repo,
        "apps/api/src/graphql/widgets/extra.ts",
        &format!(
            "import {{ builder }} from '../builder';\n\nbuilder.queryFields((t) => ({{\n{fields}}}));\n"
        ),
    );
}

fn print_query_fields(repo: &Path, fields: &[&str]) {
    let printed = repo.join("apps/web/dist/graphql/schema.graphql");
    let content = std::fs::read_to_string(&printed).expect("read printed schema");
    let lines: String = fields.iter().map(|field| format!("  {field}\n")).collect();
    std::fs::write(
        &printed,
        content.replacen("type Query {\n", &format!("type Query {{\n{lines}"), 1),
    )
    .expect("write printed schema");
}

/// carrick#5307: a print that still holds a field the code dropped, with 11
/// of its 12 root fields defined (92%, over the 90% share): the 11 are
/// served and the dropped one is not stated.
#[test]
fn a_print_one_field_behind_a_removal_serves_only_the_fields_the_code_defines() {
    let repo = variant(None);
    add_extra_fields(repo.path());
    let mut printed: Vec<String> = EXTRA_FIELDS
        .iter()
        .map(|name| format!("{name}: String!"))
        .collect();
    printed.push("retiredWidget: Widget".to_string());
    print_query_fields(
        repo.path(),
        &printed.iter().map(String::as_str).collect::<Vec<_>>(),
    );
    let scan = scan(repo.path());

    let mut wanted = widget_producers();
    for name in EXTRA_FIELDS {
        wanted.insert((
            format!("query|{name}"),
            "apps/api/src/graphql/widgets/extra.ts".to_string(),
        ));
    }
    assert_eq!(scan.graphql_rows("widgets-api", "endpoints"), wanted);
}

/// carrick#5307: a field the code gained since the print. The print's five
/// fields are all served, the fields object holding the new key included,
/// and the new field is not stated.
#[test]
fn a_print_behind_an_added_field_still_serves_its_fields() {
    let repo = variant(None);
    let queries = repo.path().join("apps/api/src/graphql/widgets/queries.ts");
    let content = std::fs::read_to_string(&queries).expect("read queries");
    std::fs::write(
        &queries,
        content.replacen(
            "builder.queryFields((t) => ({\n",
            "builder.queryFields((t) => ({\n  widgetCount: t.int({ resolve: () => 0 }),\n",
            1,
        ),
    )
    .expect("write queries");
    let scan = scan(repo.path());

    assert_eq!(
        scan.graphql_rows("widgets-api", "endpoints"),
        widget_producers()
    );
}

/// A printed copy whose root fields the code defines below the 90% share
/// (5 of 6) is not read as served: the report hints at the setting, as
/// before the scan could find printed schemas.
#[test]
fn a_stale_printed_copy_is_not_served_and_the_report_hints_at_the_setting() {
    let repo = variant(None);
    let printed = repo.path().join("apps/web/dist/graphql/schema.graphql");
    let content = std::fs::read_to_string(&printed).expect("read printed schema");
    std::fs::write(
        &printed,
        content.replacen(
            "type Query {\n",
            "type Query {\n  retiredWidget: Widget\n",
            1,
        ),
    )
    .expect("write printed schema");
    let scan = scan(repo.path());

    assert!(scan.graphql_rows("widgets-api", "endpoints").is_empty());
    // The consumer row that used to suppress the only GraphQL note.
    assert_eq!(
        scan.graphql_rows("widgets-api", "calls"),
        rows(&[("query|openInvoices", "apps/api/src/billing/invoices.ts")])
    );
    let hints: Vec<&str> = scan
        .stdout
        .lines()
        .filter(|line| line.contains("uses GraphQL"))
        .collect();
    assert_eq!(
        hints.len(),
        1,
        "exactly one code-first hint, for the server only (widgets-web serves no route):\n{}",
        scan.stdout
    );
    assert!(
        hints[0].contains("Service 'widgets-api' uses GraphQL (`graphql`, `graphql-request`)"),
        "{}",
        hints[0]
    );
    // Undeclared, the printed schema is a schema no service serves
    // (carrick#1134), so widgets-web's document against it is not a call, and
    // the report says which file to declare.
    assert!(scan.graphql_rows("widgets-web", "calls").is_empty());
    let external: Vec<&str> = scan
        .stdout
        .lines()
        .filter(|line| line.contains("which no service in this repository serves"))
        .collect();
    assert_eq!(external.len(), 1, "{}", scan.stdout);
    assert!(
        external[0].contains(
            "Service 'widgets-web': 1 GraphQL document operation(s) are written against \
             'apps/web/dist/graphql/schema.graphql'"
        ),
        "{}",
        external[0]
    );
}

#[test]
fn a_declared_entry_that_matches_nothing_is_reported() {
    let repo = variant(Some(&[
        "apps/api/schema.graphql",
        "apps/web/dist/**/*.graphql",
    ]));
    let scan = scan(repo.path());

    // The entry that matched still declares its fields.
    assert_eq!(scan.graphql_rows("widgets-api", "endpoints").len(), 5);
    let warnings: Vec<&str> = scan
        .stdout
        .lines()
        .filter(|line| line.contains("matches no file"))
        .collect();
    assert_eq!(warnings.len(), 1, "{}", scan.stdout);
    assert!(
        warnings[0].contains(
            "Service 'widgets-api': `graphqlSchemas` entry 'apps/api/schema.graphql' matches no \
             file in this repository"
        ),
        "{}",
        warnings[0]
    );
}

/// carrick#5307 review: a service that declares its schema reads it exactly
/// as before printed schemas could be found. A module-scope package call
/// whose object holds two printed root fields and one key the print lacks
/// is no fields object for it, so each field stays placed where its builder
/// call defines it, not made ambiguous by a second place.
#[test]
fn a_declaring_service_reads_an_object_with_an_unprinted_key_as_before() {
    let repo = variant(Some(&["apps/web/dist/**/*.graphql"]));
    write(
        repo.path(),
        "apps/api/src/graphql/registry.ts",
        "import { register } from 'registry-kit';\n\
         import { findWidget, listWidgets } from './widgets/store';\n\n\
         register({\n  widgets: () => listWidgets(),\n  \
         widget: (id: string) => findWidget(id),\n  widgetCount: () => 0,\n});\n",
    );
    let scan = scan(repo.path());

    assert_eq!(
        scan.graphql_rows("widgets-api", "endpoints"),
        widget_producers()
    );
}

fn git(dir: &Path, args: &[&str]) {
    let output = Command::new("git")
        .args(args)
        .current_dir(dir)
        .env("GIT_AUTHOR_NAME", "t")
        .env("GIT_AUTHOR_EMAIL", "t@t")
        .env("GIT_COMMITTER_NAME", "t")
        .env("GIT_COMMITTER_EMAIL", "t@t")
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .env_remove("GIT_INDEX_FILE")
        .output()
        .expect("git failed to spawn");
    assert!(output.status.success(), "git {args:?} failed");
}

fn commit(dir: &Path, message: &str) {
    git(dir, &["add", "-A"]);
    git(dir, &["commit", "-q", "-m", message]);
}

/// A scan that reads and writes `storage` as an incremental run does
/// (`tests/changed_only_test.rs`): types on, nothing isolated. Returns the
/// scan's blobs and its combined output.
fn scan_stored(repo: &Path, storage: &Path, home: &Path, flags: &[&str]) -> (Scan, String) {
    let mut cmd = Command::new(PathBuf::from(env!("CARGO_BIN_EXE_carrick")));
    cmd.arg(repo)
        .args(["--repo", "fixture/widgets"])
        .args(flags)
        .env("HOME", home)
        .env("CARRICK_LOCAL_STORAGE_DIR", storage)
        .env("CARRICK_MOCK_ALL", "1")
        .env(
            "CARRICK_MOCK_FIXTURE_DIR",
            format!("{}/", fixture_dir().join("__llm__").display()),
        )
        .env("CARRICK_SKIP_INTENTS", "1")
        .env("CARRICK_ALLOW_UNPREPARED", "1")
        .env("CARRICK_NO_UPDATE_CHECK", "1");
    for var in [
        "GITHUB_REPOSITORY",
        "GITHUB_REF",
        "GITHUB_EVENT_NAME",
        "GITHUB_SHA",
        "GITHUB_RUN_ID",
        "GITHUB_ACTIONS",
        "GITHUB_WORKSPACE",
        "CI",
        "CARRICK_OUTPUT_JSON",
        "CARRICK_LOCAL_STORAGE_ISOLATE",
        "CARRICK_ALLOW_MISSING_TYPES",
        "ACTIONS_ID_TOKEN_REQUEST_URL",
        "ACTIONS_ID_TOKEN_REQUEST_TOKEN",
    ] {
        cmd.env_remove(var);
    }
    let output = cmd.output().expect("failed to spawn carrick");
    let said = format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(output.status.success(), "scan exited non-zero:\n{said}");
    let mut blobs = Vec::new();
    for entry in std::fs::read_dir(storage)
        .expect("storage dir")
        .flatten()
        .filter(|entry| entry.path().extension().is_some_and(|ext| ext == "json"))
    {
        let blob: serde_json::Value =
            serde_json::from_slice(&std::fs::read(entry.path()).expect("read blob"))
                .expect("parse blob");
        let service = blob["service_name"]
            .as_str()
            .expect("blob names its service")
            .to_string();
        blobs.push((service, blob));
    }
    (
        Scan {
            blobs,
            stdout: said.clone(),
        },
        said,
    )
}

/// The scope line a `--changed-only` run printed for `service`.
fn scope(said: &str, service: &str) -> String {
    let prefix = format!("scope: {service} ");
    said.lines()
        .find_map(|line| Some(line[line.find(&prefix)? + prefix.len()..].to_string()))
        .unwrap_or_else(|| panic!("no scope line for {service}:\n{said}"))
}

/// carrick#5307 review: which printed schema a service serves is read from
/// every service's code, not from its own inputs. With nothing it reads
/// changed, the server is carried with its found schema's rows; once a
/// sibling's code defines one of the print's fields, the print is no
/// longer the server's alone, so the server is analysed again though none
/// of its inputs changed, and the rows go.
#[test]
fn a_found_schema_is_carried_until_a_sibling_defines_one_of_its_fields() {
    let repo = variant(None);
    let storage = tempfile::tempdir().expect("temp storage dir");
    let home = tempfile::tempdir().expect("temp home dir");
    git(repo.path(), &["init", "-q", "-b", "main"]);
    commit(repo.path(), "A");
    let (first, _) = scan_stored(repo.path(), storage.path(), home.path(), &[]);
    assert_eq!(
        first.graphql_rows("widgets-api", "endpoints"),
        widget_producers()
    );

    write(
        repo.path(),
        "apps/web/src/notes.ts",
        "export const note = 'n';\n",
    );
    commit(repo.path(), "B");
    let (_, said) = scan_stored(
        repo.path(),
        storage.path(),
        home.path(),
        &["--changed-only"],
    );
    assert!(
        scope(&said, "widgets-api").starts_with("carried"),
        "nothing the server reads changed: {said}"
    );

    write(
        repo.path(),
        "apps/web/src/preview.ts",
        "import { kit } from 'preview-kit';\n\n\
         kit.queryFields((t) => ({\n  widgets: t.field({ resolve: () => [] }),\n}));\n",
    );
    commit(repo.path(), "C");
    let (scan, said) = scan_stored(
        repo.path(),
        storage.path(),
        home.path(),
        &["--changed-only"],
    );
    assert!(
        scope(&said, "widgets-api").starts_with("analysed"),
        "{said}"
    );
    assert!(scan.graphql_rows("widgets-api", "endpoints").is_empty());
}

/// carrick#5307 review: a frontend keeps its codegen copy of the printed
/// schema in its own source folder, which its SDL walk reads. The server
/// whose code defines it still serves it, the frontend serves none of it,
/// and its document is a call to the server.
#[test]
fn a_print_inside_a_frontends_walked_folder_is_served_by_the_server() {
    let repo = variant(None);
    std::fs::rename(
        repo.path().join("apps/web/dist/graphql/schema.graphql"),
        repo.path().join("apps/web/src/schema.graphql"),
    )
    .expect("move the print into the frontend's source");
    let scan = scan(repo.path());

    assert_eq!(
        scan.graphql_rows("widgets-api", "endpoints"),
        widget_producers()
    );
    assert!(
        scan.graphql_rows("widgets-web", "endpoints").is_empty(),
        "the frontend's copy is not a second server"
    );
    assert_eq!(
        scan.graphql_rows("widgets-web", "calls"),
        rows(&[("query|widgets", "apps/web/src/catalogue.ts")])
    );
}

/// carrick#5307 review: a service that declares a schema still counts as a
/// definer. A second printed schema that both the declaring server and an
/// undeclared sibling define is served by neither.
#[test]
fn a_printed_schema_a_declaring_sibling_also_defines_is_served_by_neither() {
    let repo = variant(Some(&["apps/web/dist/**/*.graphql"]));
    let printed =
        std::fs::read_to_string(fixture_dir().join("apps/web/dist/graphql/schema.graphql"))
            .expect("read printed schema");
    write(repo.path(), "tools/print/schema.graphql", &printed);
    copy_tree(
        &fixture_dir().join("apps/api/src/graphql"),
        &repo.path().join("apps/web/src/graphql"),
    );
    let scan = scan(repo.path());

    assert_eq!(
        scan.graphql_rows("widgets-api", "endpoints"),
        widget_producers()
    );
    assert!(
        scan.graphql_rows("widgets-web", "endpoints").is_empty(),
        "widgets-web must not serve a schema the declaring api also defines"
    );
}

/// carrick#5307 review: a frontend's operation-keyed client wrapper whose
/// keys are every root field of a small vendor schema defines none of them,
/// so the vendor copy is not served by the frontend.
#[test]
fn a_client_wrapper_keyed_on_a_vendor_schema_serves_nothing() {
    let repo = variant(None);
    write(
        repo.path(),
        "tools/vendor/rates.graphql",
        "type Query {\n  rates: [Rate!]!\n  currencies: [String!]!\n  convert(amount: Float!): Float!\n}\n\n\
         type Rate {\n  code: String!\n  value: Float!\n}\n",
    );
    write(
        repo.path(),
        "apps/web/src/rates.ts",
        "import { createApi } from 'fetch-kit';\n\n\
         export const ratesApi = createApi({\n  endpoints: (build) => ({\n    \
         rates: build.query({ query: () => '/rates' }),\n    \
         currencies: build.query({ query: () => '/currencies' }),\n    \
         convert: build.query({ query: (amount: number) => `/convert?amount=${amount}` }),\n  \
         }),\n});\n",
    );
    let scan = scan(repo.path());

    assert!(
        scan.graphql_rows("widgets-web", "endpoints").is_empty(),
        "a client wrapper serves no schema"
    );
    assert_eq!(
        scan.graphql_rows("widgets-api", "endpoints"),
        widget_producers()
    );
}

/// carrick#5307 review: a one-field vendor schema whose one field the server
/// happens to define says too little to be the server's: under the floor it
/// stays another API's, and only the server's own print is served.
#[test]
fn a_one_field_schema_is_not_found_whatever_defines_it() {
    let repo = variant(None);
    write(
        repo.path(),
        "tools/vendor/status.graphql",
        "type Query {\n  uptime: Int!\n}\n",
    );
    write(
        repo.path(),
        "apps/api/src/graphql/status.ts",
        "import { builder } from './builder';\n\n\
         builder.queryFields((t) => ({\n  uptime: t.int({ resolve: () => 0 }),\n}));\n",
    );
    let scan = scan(repo.path());

    assert_eq!(
        scan.graphql_rows("widgets-api", "endpoints"),
        widget_producers()
    );
}

/// carrick#5307 review: a permissions map keyed by root type names a field
/// the code no longer resolves. Its values come out of a package, so it
/// defines no field, and the removed field is not served.
#[test]
fn a_permissions_map_does_not_keep_a_removed_field_served() {
    let repo = variant(None);
    add_extra_fields(repo.path());
    let mut printed: Vec<String> = EXTRA_FIELDS
        .iter()
        .map(|name| format!("{name}: String!"))
        .collect();
    printed.push("retiredWidget: Widget".to_string());
    print_query_fields(
        repo.path(),
        &printed.iter().map(String::as_str).collect::<Vec<_>>(),
    );
    write(
        repo.path(),
        "apps/api/src/graphql/permissions.ts",
        "import { allow, shield } from 'guard-kit';\n\n\
         export const permissions = shield({\n  Query: { retiredWidget: allow, widgets: allow },\n});\n",
    );
    let scan = scan(repo.path());

    let mut wanted = widget_producers();
    for name in EXTRA_FIELDS {
        wanted.insert((
            format!("query|{name}"),
            "apps/api/src/graphql/widgets/extra.ts".to_string(),
        ));
    }
    assert_eq!(scan.graphql_rows("widgets-api", "endpoints"), wanted);
}
