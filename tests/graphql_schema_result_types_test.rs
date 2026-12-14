//! A GraphQL consumer row at a call whose generated document module is not on
//! the scanned tree is typed from the served schema and the document's
//! selection (carrick#5500).
//!
//! Drives the real scanner binary offline over
//! `tests/fixtures/graphql-schema-result-types/` with the compiler engine LIVE
//! (no `CARRICK_ALLOW_MISSING_TYPES`), twice:
//!
//! - arm A keeps `apps/web/src/generated/graphql.ts`, the client's generated
//!   module, which declares each operation's result type;
//! - arm B deletes it, so the not-on-disk arm reads each operation from
//!   `apps/web/src/graphql/parcels.graphql` and the type is printed from
//!   `apps/api/src/schema.graphql`.
//!
//! Answer key, read by hand from the fixture:
//!
//! | row | arm B |
//! |---|---|
//! | `query parcel` (`ParcelPage.tsx:6`) | typed, the same text as arm A |
//! | `mutation markDelivered` (`ParcelPage.tsx:7`) | typed, the same text as arm A |
//! | `query parcels` (`ParcelListPage.tsx:10`) | typed, the same text as arm A |
//! | `query count` (`ParcelListPage.tsx:11`) | typed, the same text as arm A |
//! | `query serverTime` (`ParcelListPage.tsx:12`) | untyped: the root is a custom scalar |
//! | `query depot` (`ParcelListPage.tsx:13`) | untyped: the document writes a directive |

use std::path::{Path, PathBuf};
use std::process::Command;

fn fixture_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/graphql-schema-result-types")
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

/// One offline scan of a copy of the fixture, with the generated module kept
/// (`module_present`) or deleted.
struct Arm {
    blobs: Vec<serde_json::Value>,
    storage: tempfile::TempDir,
    // Held so the scanned tree outlives the scan's readers.
    _tree: tempfile::TempDir,
}

fn scan(module_present: bool) -> Arm {
    let tree = tempfile::tempdir().expect("temp tree");
    copy_tree(&fixture_dir(), tree.path());
    if !module_present {
        std::fs::remove_file(tree.path().join("apps/web/src/generated/graphql.ts"))
            .expect("delete the generated module");
    }
    let storage = tempfile::tempdir().expect("temp storage dir");
    let cache = tempfile::tempdir().expect("temp cache dir");
    let mut cmd = Command::new(PathBuf::from(env!("CARGO_BIN_EXE_carrick")));
    cmd.arg(tree.path())
        .env("CARRICK_LOCAL_STORAGE_DIR", storage.path())
        .env("CARRICK_LOCAL_STORAGE_ISOLATE", "1")
        .env("CARRICK_CACHE_DIR", cache.path())
        .env("CARRICK_MOCK_ALL", "1")
        .env(
            "CARRICK_MOCK_FIXTURE_DIR",
            format!("{}/", tree.path().join("__llm__").display()),
        )
        .env("CARRICK_SKIP_INTENTS", "1")
        .env_remove("CARRICK_ALLOW_MISSING_TYPES");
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
    assert!(
        output.status.success(),
        "scan exited non-zero:\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let blobs = std::fs::read_dir(storage.path())
        .expect("storage dir")
        .flatten()
        // Blobs only: a type-reach record sits beside each (carrick#3101).
        .filter(|entry| entry.path().extension().is_some_and(|ext| ext == "json"))
        .map(|entry| {
            serde_json::from_slice(&std::fs::read(entry.path()).expect("read blob"))
                .expect("parse blob")
        })
        .collect();
    Arm {
        blobs,
        storage,
        _tree: tree,
    }
}

impl Arm {
    fn web(&self) -> &serde_json::Value {
        self.blobs
            .iter()
            .find(|blob| blob["service_name"] == "parcel-web")
            .expect("no blob for parcel-web")
    }

    /// The consumer response entry for `key` (`kind|field`) at `file:line`.
    fn entry(&self, key: &str, site: (&str, u64)) -> &serde_json::Value {
        self.web()["type_manifest"]
            .as_array()
            .expect("type_manifest")
            .iter()
            .find(|entry| {
                entry["protocol"] == "graphql"
                    && entry["role"] == "consumer"
                    && entry["type_kind"] == "response"
                    && format!(
                        "{}|{}",
                        entry["kind"].as_str().unwrap_or_default(),
                        entry["field"].as_str().unwrap_or_default()
                    ) == key
                    && entry["file_path"] == site.0
                    && entry["line_number"] == site.1
            })
            .unwrap_or_else(|| panic!("no consumer response entry for {key} at {site:?}"))
    }

    /// The stored response verdict on the consumer's pair for `key`
    /// (`graphql|kind|field`).
    fn verdict(&self, key: &str) -> String {
        self.web()["compat_verdicts"]
            .as_array()
            .expect("compat_verdicts")
            .iter()
            .find(|verdict| verdict["consumer_key"] == key)
            .unwrap_or_else(|| panic!("no verdict for {key}"))["response"]["verdict"]
            .as_str()
            .unwrap_or_default()
            .to_string()
    }

    /// The capture's record for `alias`, from the `carrick-manifest.json` the
    /// service's stored capture stub carries.
    fn capture_record(&self, alias: &str) -> serde_json::Value {
        let manifest = self.web()["capture_stub"]["files"]["carrick-manifest.json"]
            .as_str()
            .expect("the stub's carrick-manifest.json");
        let manifest: serde_json::Value = serde_json::from_str(manifest).expect("parse manifest");
        manifest["aliases"]
            .as_array()
            .expect("aliases")
            .iter()
            .find(|record| record["alias"] == alias)
            .unwrap_or_else(|| panic!("no capture record for {alias}"))
            .clone()
    }

    /// The files the service's type-reach record lists for `alias`.
    fn reach_files(&self, alias: &str) -> Vec<String> {
        let path = std::fs::read_dir(self.storage.path())
            .expect("storage dir")
            .flatten()
            .map(|entry| entry.path())
            .find(|path| {
                path.file_name()
                    .and_then(|name| name.to_str())
                    .is_some_and(|name| name.ends_with("parcel-web.type-reach.json.gz"))
            })
            .expect("the type-reach record of parcel-web");
        let mut text = String::new();
        std::io::Read::read_to_string(
            &mut flate2::read::GzDecoder::new(std::fs::File::open(path).expect("open record")),
            &mut text,
        )
        .expect("decompress record");
        let record: serde_json::Value = serde_json::from_str(&text).expect("parse record");
        record["aliases"][alias]
            .as_array()
            .unwrap_or_else(|| panic!("no reach entry for {alias}"))
            .iter()
            .filter_map(|file| file.as_str().map(str::to_string))
            .collect()
    }
}

const TYPED: [(&str, &str, u64); 4] = [
    ("query|parcel", "apps/web/src/pages/ParcelPage.tsx", 6),
    (
        "mutation|markDelivered",
        "apps/web/src/pages/ParcelPage.tsx",
        7,
    ),
    ("query|parcels", "apps/web/src/pages/ParcelListPage.tsx", 10),
    ("query|count", "apps/web/src/pages/ParcelListPage.tsx", 11),
];

/// The row's printed type is the one the client's generated module declares,
/// and it is judged against the resolvers like any consumer type.
#[test]
fn a_call_with_no_generated_module_is_typed_as_the_module_types_it() {
    let with_module = scan(true);
    let without_module = scan(false);
    for (key, file, line) in TYPED {
        let a = with_module.entry(key, (file, line));
        let b = without_module.entry(key, (file, line));
        let definition = b["expanded_definition"].as_str().unwrap_or_default();
        assert_ne!(
            b["type_state"], "unknown",
            "{key} is typed from the schema: {b}"
        );
        assert!(
            !b["any_provenance"]
                .to_string()
                .contains("unresolved_import"),
            "{key} no longer states an unresolved import: {b}"
        );
        assert_eq!(
            definition,
            a["expanded_definition"].as_str().unwrap_or_default(),
            "{key}: the schema-read type is the module's, byte for byte"
        );
        let graphql_key = format!("graphql|{key}");
        assert_eq!(
            without_module.verdict(&graphql_key),
            with_module.verdict(&graphql_key),
            "{key}: the same verdict as the tree with the module"
        );
        assert_eq!(without_module.verdict(&graphql_key), "compatible", "{key}");
        let alias = b["type_alias"].as_str().expect("type_alias");
        assert_eq!(
            without_module.capture_record(alias)["anchor_origin"],
            "graphql-schema",
            "{key}: the capture says where the type was read from"
        );
    }
}

/// A root custom scalar and a directive in the document are not printed: the
/// row keeps its placeholder and states why it is unread.
#[test]
fn a_selection_the_printer_cannot_state_stays_unread() {
    let without_module = scan(false);
    for (key, line) in [("query|serverTime", 12), ("query|depot", 13)] {
        let entry = without_module.entry(key, ("apps/web/src/pages/ParcelListPage.tsx", line));
        assert_eq!(entry["type_state"], "unknown", "{key}: {entry}");
        assert!(
            entry["any_provenance"]
                .to_string()
                .contains("unresolved_import"),
            "{key} keeps its reason: {entry}"
        );
    }
}

/// A pull request that edits only the document or the schema must reach the
/// alias, so the record lists both among the alias's files, in the form the
/// record keys every file (relative to the repository root).
#[test]
fn the_type_reach_record_lists_the_document_and_the_schema_of_a_schema_read_alias() {
    let without_module = scan(false);
    let entry = without_module.entry("query|parcel", ("apps/web/src/pages/ParcelPage.tsx", 6));
    let files = without_module.reach_files(entry["type_alias"].as_str().expect("type_alias"));
    for expected in [
        "apps/web/src/graphql/parcels.graphql",
        "apps/api/src/schema.graphql",
    ] {
        assert!(
            files.iter().any(|file| file == expected),
            "{expected} is among {files:?}"
        );
    }
}
