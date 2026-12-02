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

/// A printed copy that holds a field the code no longer defines is not
/// read as served (precision first): the report hints at the setting, as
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
