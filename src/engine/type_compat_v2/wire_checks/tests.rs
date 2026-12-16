//! Wire check S2: the kept answers a scan applies before the judge.

use super::*;
use crate::cloud_storage::ManifestTypeKind;
use crate::engine::type_compat_v2::type_places::{
    ModelPlace, PlaceStatus, StoredTypePlace, adopt, mark_manifest, plan as plan_places,
};
use crate::engine::type_compat_v2::type_queue::{self, QueueAnchor};
use crate::services::type_sidecar::{InferredType, PlaceKind, TypeResolutionResult, VerdictBucket};
use serial_test::serial;

const OLD_TYPE: &str = "string";
const NEW_TYPE: &str = "{ widgetId: string }";

/// The calling file: `sendWidget` holds lines 10 to 16 and posts at line 14.
fn widgets_source() -> String {
    let mut lines: Vec<String> = (1..=20).map(|n| format!("// line {n}")).collect();
    lines[9] = "export async function sendWidget(input: { id: string }) {".to_string();
    lines[10] = "  const widgetId = input.id;".to_string();
    lines[13] = "  return http.post(\"/widgets\", JSON.stringify({ widgetId }));".to_string();
    lines[15] = "}".to_string();
    lines.join("\n") + "\n"
}

/// The wrapper file: `HttpClient.post` holds lines 22 to 30.
fn http_source(body: &str) -> String {
    let mut lines: Vec<String> = (1..=32).map(|n| format!("// line {n}")).collect();
    lines[21] = "  post(path: string, body: string) {".to_string();
    lines[22] = body.to_string();
    lines[29] = "  }".to_string();
    lines.join("\n") + "\n"
}

fn consumer_entry(dir: &Path, alias: &str, expanded: Option<&str>) -> TypeManifestEntry {
    entry_json(
        "consumer",
        "request",
        alias,
        &dir.join("src/clients/widgets.ts").to_string_lossy(),
        14,
        expanded,
    )
}

fn entry_json(
    role: &str,
    kind: &str,
    alias: &str,
    file: &str,
    line: u32,
    expanded: Option<&str>,
) -> TypeManifestEntry {
    let key = crate::operation::OperationKey::http("POST", "/widgets");
    let mut entry = serde_json::json!({
        "role": role,
        "type_kind": kind,
        "type_alias": alias,
        "file_path": file,
        "line_number": line,
        "is_explicit": false,
        "type_state": "implicit",
        "evidence": {
            "file_path": file,
            "span_start": null,
            "span_end": null,
            "line_number": line,
            "infer_kind": "request_body",
            "is_explicit": false,
            "type_state": "implicit"
        },
        "any_provenance": [],
        "expanded_definition": expanded
    });
    for (k, v) in serde_json::to_value(&key).unwrap().as_object().unwrap() {
        entry[k] = v.clone();
    }
    serde_json::from_value(entry).expect("a manifest entry reads")
}

fn definitions(root: &Path) -> Definitions {
    serde_json::from_value(serde_json::json!({
        "sendWidget": {
            "name": "sendWidget",
            "file_path": root.join("src/clients/widgets.ts"),
            "node_type": "FunctionDeclaration", "arguments": [], "is_exported": true,
            "line_number": 10, "end_line": 16,
            "calls": [{
                "name": "HttpClient.post",
                "file_path": root.join("src/lib/http.ts"),
                "line_number": 22,
                "call_site_line": 14
            }]
        },
        "HttpClient.post": {
            "name": "HttpClient.post",
            "file_path": root.join("src/lib/http.ts"),
            "node_type": "MethodDefinition", "arguments": [], "is_exported": false,
            "line_number": 22, "end_line": 30
        }
    }))
    .expect("definitions read")
}

struct Fixture {
    dir: tempfile::TempDir,
    manifest: Vec<TypeManifestEntry>,
    defs: Definitions,
}

impl Fixture {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("src/clients")).unwrap();
        std::fs::create_dir_all(dir.path().join("src/lib")).unwrap();
        std::fs::write(dir.path().join("src/clients/widgets.ts"), widgets_source()).unwrap();
        std::fs::write(
            dir.path().join("src/lib/http.ts"),
            http_source("    send(path, body);"),
        )
        .unwrap();
        let manifest = vec![consumer_entry(dir.path(), "C_widgets", Some(OLD_TYPE))];
        let defs = definitions(dir.path());
        Self {
            dir,
            manifest,
            defs,
        }
    }

    fn root(&self) -> &Path {
        self.dir.path()
    }

    fn side(&self) -> QueuedSide {
        SideReader::new(self.root())
            .side_of(&self.defs, &self.manifest[0])
            .expect("the anchor reads")
    }

    /// The wrapper's hash, as a reader of its lines 22 to 30 sees it.
    fn wrapper_sha(&self) -> String {
        let text = std::fs::read_to_string(self.root().join("src/lib/http.ts")).unwrap();
        let lines: Vec<&str> = text.lines().collect();
        sha256_hex(&lines[21..30].join("\n"))
    }

    fn answer(
        &self,
        verdict: WireVerdict,
        type_text: &str,
        reason: Option<&str>,
    ) -> StoredWireCheck {
        StoredWireCheck {
            side: self.side(),
            type_sha256: sha256_hex(type_text),
            callees_sha256: vec![self.wrapper_sha()],
            verdict,
            reason: reason.map(str::to_string),
        }
    }

    fn plan(&self, answers: &[StoredWireCheck]) -> WirePlan {
        plan(answers, &self.manifest, &self.defs, self.root())
    }

    fn edit_holder(&self) {
        let path = self.root().join("src/clients/widgets.ts");
        let text = std::fs::read_to_string(&path).unwrap();
        std::fs::write(
            path,
            text.replace(
                "const widgetId = input.id;",
                "const widgetId = input.id.trim();",
            ),
        )
        .unwrap();
    }
}

const REASON: &str = "The call sends the object passed to JSON.stringify, not a string.";

fn stamped(fx: &Fixture, answers: &[StoredWireCheck], held: bool) -> Vec<TypeManifestEntry> {
    let mut manifest = fx.manifest.clone();
    fx.plan(answers).stamp(&mut manifest, held);
    manifest
}

// (1)
#[test]
fn no_answers_plan_nothing_and_the_blob_is_unchanged() {
    let fx = Fixture::new();
    let plan = fx.plan(&[]);
    assert!(plan.is_empty());
    assert!(plan.not_wire_sides.is_empty());
    let mut manifest = fx.manifest.clone();
    let before = serde_json::to_value(&manifest).unwrap();
    plan.stamp(&mut manifest, true);
    assert_eq!(serde_json::to_value(&manifest).unwrap(), before);
    assert!(before[0].get("wire_check").is_none());

    let mut blob = blank_blob();
    let before = serde_json::to_vec(&blob).unwrap();
    plan.attach(&mut blob);
    assert_eq!(serde_json::to_vec(&blob).unwrap(), before);
    let wire = serde_json::to_value(&blob).unwrap();
    assert!(wire.get("wire_checks").is_none());
    assert!(wire.get("wire_checks_not_listed").is_none());
}

fn blank_blob() -> CloudRepoData {
    serde_json::from_value(serde_json::json!({
        "repo_name": "shop", "service_name": "orders-api", "endpoints": [], "calls": [], "mounts": [],
        "apps": {}, "imported_handlers": [], "function_definitions": {}, "config_json": null,
        "package_json": null, "packages": null, "last_updated": "2026-12-14T00:00:00Z",
        "commit_hash": "abc"
    }))
    .expect("a minimal blob reads")
}

/// A pair built from the producer route and the (marked) consumer entry.
fn built_pair(consumer: &TypeManifestEntry) -> super::super::BuiltPair {
    let producer = entry_json(
        "producer",
        "request",
        "P_widgets",
        "src/routes.ts",
        5,
        Some("string"),
    );
    let side = |service_id, entry| super::super::ServiceEntry {
        service_id,
        has_surface: true,
        types_degraded: None,
        entry,
        name_scope: None,
        procedure: false,
        graphql_types: None,
    };
    super::super::build_pair(
        &side("orders-api", &producer),
        &side("orders-web", consumer),
    )
    .expect("the pair builds")
}

// (2)
#[test]
fn a_current_not_wire_marks_the_side_and_its_pair_is_not_compared_with_a_fixed_reason() {
    let fx = Fixture::new();
    let answer = fx.answer(WireVerdict::NotWire, OLD_TYPE, Some(REASON));
    let manifest = stamped(&fx, &[answer], false);
    assert_eq!(
        manifest[0].wire_check,
        Some(WireMark {
            reason: WireMarkReason::NotWireValue,
            detail: Some(REASON.to_string())
        })
    );
    let pair = built_pair(&manifest[0]);
    let sentence = super::super::type_reasons()["not_wire_value"]
        .sentence
        .clone();
    assert_eq!(
        pair.pre_verdict.as_ref().map(|p| match p {
            super::super::PreVerdict::NotCompared { reason } => reason.clone(),
            _ => String::new(),
        }),
        Some(format!(
            "the calling side's type was not compared: {sentence}"
        ))
    );
    assert!(!sentence.contains("JSON.stringify"));
    // (8) never left to the consumer's code: the retype would undo the check.
    assert_eq!(pair.pre_verdict_side, None);
}

// (3)
#[test]
fn wire_and_cannot_tell_leave_the_side_judged() {
    let fx = Fixture::new();
    for verdict in [WireVerdict::Wire, WireVerdict::CannotTell] {
        let manifest = stamped(&fx, &[fx.answer(verdict, OLD_TYPE, None)], false);
        assert_eq!(manifest[0].wire_check, None, "{verdict:?}");
        assert!(built_pair(&manifest[0]).pre_verdict.is_none());
    }
}

// (4)
#[test]
fn a_not_wire_side_takes_a_usable_place_over_its_usable_own_read() {
    let fx = Fixture::new();
    let answer = fx.answer(WireVerdict::NotWire, OLD_TYPE, Some(REASON));
    let wire = fx.plan(std::slice::from_ref(&answer));
    assert_eq!(wire.not_wire_sides, ["C_widgets".to_string()].into());

    // The side's place answer, planned as the type stage plans it.
    let place = StoredTypePlace {
        side: fx.side(),
        reason: None,
        status: PlaceStatus::Answered,
        place: Some(ModelPlace {
            file: "src/clients/widgets.ts".to_string(),
            quote: "{ widgetId }".to_string(),
            occurrence: 1,
            in_function: Some("sendWidget".to_string()),
            kind: PlaceKind::Expression,
        }),
        no_type_reason: None,
        place_sha256: None,
    };
    let mut place_plan = plan_places(&[place], &fx.manifest, &fx.defs, fx.root());
    assert_eq!(place_plan.requests.len(), 1);
    let resolve = || TypeResolutionResult {
        dts_content: None,
        explicit_manifest: Vec::new(),
        inferred_types: vec![
            InferredType {
                alias: "C_widgets".to_string(),
                type_string: OLD_TYPE.to_string(),
                ..Default::default()
            },
            InferredType {
                alias: "C_widgets_Place".to_string(),
                type_string: NEW_TYPE.to_string(),
                ..Default::default()
            },
        ],
        symbol_failures: Vec::new(),
        errors: Vec::new(),
        anchor_changes: Vec::new(),
        request_files: Default::default(),
        hand_back_bodies: Default::default(),
    };
    // Without the answer the own usable read stands.
    let mut res = resolve();
    assert!(adopt(&mut res, &place_plan.requests).adopted.is_empty());
    // With it the place wins.
    place_plan.mark_not_wire(&wire.not_wire_sides);
    let mut res = resolve();
    let placed = adopt(&mut res, &place_plan.requests);
    assert_eq!(placed.adopted, ["C_widgets".to_string()].into());
    assert_eq!(res.inferred_types[0].type_string, NEW_TYPE);

    // The entry now prints the place's type, read at a model place: judged.
    let mut manifest = vec![consumer_entry(fx.root(), "C_widgets", Some(NEW_TYPE))];
    mark_manifest(&mut manifest, &placed.adopted);
    let counts = wire.stamp(&mut manifest, false);
    assert_eq!(manifest[0].wire_check, None);
    assert_eq!(counts.place_over_own_read, 1);
    assert!(built_pair(&manifest[0]).pre_verdict.is_none());
}

// (5)
#[test]
fn an_edit_to_the_holder_makes_a_not_wire_stale_and_it_is_not_judged_on_either_run_kind() {
    let fx = Fixture::new();
    let answer = fx.answer(WireVerdict::NotWire, OLD_TYPE, Some(REASON));
    fx.edit_holder();
    for held in [false, true] {
        let manifest = stamped(&fx, std::slice::from_ref(&answer), held);
        assert_eq!(
            manifest[0].wire_check,
            Some(WireMark {
                reason: WireMarkReason::WireCheckStale,
                detail: None
            }),
            "held {held}"
        );
        assert!(matches!(
            built_pair(&manifest[0]).pre_verdict,
            Some(super::super::PreVerdict::NotCompared { .. })
        ));
    }
    // Not a current answer: it gives no place gap.
    assert!(fx.plan(&[answer]).not_wire_sides.is_empty());
}

#[test]
fn an_edit_to_a_shown_wrapper_makes_the_answer_stale() {
    let fx = Fixture::new();
    let answer = fx.answer(WireVerdict::NotWire, OLD_TYPE, Some(REASON));
    std::fs::write(
        fx.root().join("src/lib/http.ts"),
        http_source("    send(path, body + \"!\");"),
    )
    .unwrap();
    let manifest = stamped(&fx, &[answer], false);
    assert_eq!(
        manifest[0].wire_check.as_ref().map(|m| m.reason),
        Some(WireMarkReason::WireCheckStale)
    );
}

// (6)
#[test]
fn a_not_wire_about_another_type_is_judged_on_a_writing_run_and_held_on_a_held_one() {
    let fx = Fixture::new();
    // The answer was given for the type the scan read before a fix landed.
    let answer = fx.answer(WireVerdict::NotWire, OLD_TYPE, Some(REASON));
    let mut manifest = vec![consumer_entry(fx.root(), "C_widgets", Some(NEW_TYPE))];
    let wire = fx.plan(std::slice::from_ref(&answer));

    wire.stamp(&mut manifest, false);
    assert_eq!(manifest[0].wire_check, None, "writing run: judged");
    wire.stamp(&mut manifest, true);
    assert_eq!(
        manifest[0].wire_check.as_ref().map(|m| m.reason),
        Some(WireMarkReason::WireCheckStale),
        "held run: not judged"
    );

    // With a place the place is adopted and judged on both run kinds, and
    // the summary line counts it.
    mark_manifest(&mut manifest, &["C_widgets".to_string()].into());
    for held in [false, true] {
        let counts = wire.stamp(&mut manifest, held);
        assert_eq!(manifest[0].wire_check, None, "held {held}");
        assert_eq!(counts.place_over_own_read, 1);
    }
}

// (7)
#[test]
fn a_marked_side_is_queued_for_a_place_whatever_the_models_sentence_says() {
    let fx = Fixture::new();
    let answer = fx.answer(
        WireVerdict::NotWire,
        OLD_TYPE,
        Some("the body is sent as raw text"),
    );
    let mut service = blank_blob();
    service.type_manifest = Some(stamped(&fx, &[answer], false));
    service.function_definitions = fx.defs.clone();
    let outcome = |reason: &str| crate::engine::type_compat_v2::PairCheckOutcome {
        pair_key: "orders-api/P_widgets~orders-api/C_widgets".to_string(),
        pseudo_method: "POST".to_string(),
        identity: "/widgets".to_string(),
        consumer_file: "src/clients/widgets.ts".to_string(),
        consumer_line: 14,
        type_kind: ManifestTypeKind::Request,
        bucket: VerdictBucket::Unverifiable,
        gate: None,
        diagnostic: None,
        producer_alias: "P_widgets".to_string(),
        consumer_alias: "C_widgets".to_string(),
        producer_service: "orders-api".to_string(),
        consumer_service: "orders-api".to_string(),
        resolved: false,
        unresolved_reason: Some(reason.to_string()),
        notes: Vec::new(),
        consumer_reads: Vec::new(),
        spec_hash: String::new(),
        judged: true,
        producer_surface_hash: None,
        consumer_surface_hash: None,
        left_to_consumer: false,
        decided_by_pr_diff: false,
    };
    // The pair's own reason carries a phrase that hides every other side.
    let queues = type_queue::build(
        &[outcome(
            "the calling side's type was not compared: the body is sent as raw text",
        )],
        &[&service],
        fx.root(),
    );
    let queue = &queues.by_service["orders-api"];
    assert_eq!(queue.entries.len(), 1);
    assert_eq!(queue.entries[0].reason, "not_wire_value");
    assert_eq!(queue.entries[0].waiting, 1);

    // A side with no mark is not listed for this reason.
    service.type_manifest = Some(fx.manifest.clone());
    let queues = type_queue::build(&[outcome("something else")], &[&service], fx.root());
    assert!(queues.by_service.is_empty());
}

// (9)
#[test]
fn the_matched_pass_gives_the_same_pre_verdict() {
    let fx = Fixture::new();
    let manifest = stamped(
        &fx,
        &[fx.answer(WireVerdict::NotWire, OLD_TYPE, Some(REASON))],
        false,
    );
    let producer = entry_json(
        "producer",
        "request",
        "P_widgets",
        "src/routes.ts",
        5,
        Some("string"),
    );
    let matched =
        super::super::build_matched_pair("orders-api", &producer, "orders-web", &manifest[0], None)
            .expect("the pair builds");
    let built = built_pair(&manifest[0]);
    assert!(matches!(
        matched.pre_verdict,
        Some(super::super::PreVerdict::NotCompared { .. })
    ));
    assert_eq!(
        format!("{:?}", matched.pre_verdict),
        format!("{:?}", built.pre_verdict)
    );
    assert_eq!(matched.pre_verdict_side, None);
}

// (10)
#[test]
#[serial]
fn a_file_with_other_wire_answers_differs_and_no_file_never_does() {
    let fx = Fixture::new();
    let answer = fx.answer(WireVerdict::NotWire, OLD_TYPE, Some(REASON));
    let mut stored = blank_blob();
    stored.wire_checks = Some(vec![answer.clone()]);

    unsafe { std::env::remove_var(PLACES_ENV) };
    assert!(!file_answers_differ(&stored));

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("answers.json");
    let mut row = serde_json::to_value(&answer).unwrap();
    row["service"] = "orders-api".into();
    let write = |rows: Vec<serde_json::Value>| {
        std::fs::write(
            &path,
            serde_json::json!({ "version": PLACES_VERSION, "places": [], "wire_checks": rows })
                .to_string(),
        )
        .unwrap();
    };
    unsafe { std::env::set_var(PLACES_ENV, &path) };
    write(vec![row.clone()]);
    assert!(!file_answers_differ(&stored));
    write(Vec::new());
    assert!(file_answers_differ(&stored));
    let mut other = row.clone();
    other["verdict"] = "wire".into();
    write(vec![other]);
    assert!(file_answers_differ(&stored));
    // The file's answers win over the stored ones.
    assert_eq!(input("orders-api", Some(&stored)).len(), 1);
    assert_eq!(
        input("orders-api", Some(&stored))[0].verdict,
        WireVerdict::Wire
    );
    unsafe { std::env::remove_var(PLACES_ENV) };
}

// (11)
#[test]
fn a_blob_from_before_the_field_has_no_answers_and_an_unknown_record_is_dropped() {
    let mut value = serde_json::to_value(blank_blob()).unwrap();
    let blob: CloudRepoData = serde_json::from_value(value.clone()).unwrap();
    assert!(blob.wire_checks.is_none());

    let fx = Fixture::new();
    let good = serde_json::to_value(fx.answer(WireVerdict::Wire, OLD_TYPE, None)).unwrap();
    value["wire_checks"] = serde_json::json!([good, { "verdict": "maybe" }, 7]);
    let blob: CloudRepoData = serde_json::from_value(value.clone()).unwrap();
    assert_eq!(blob.wire_checks.map(|c| c.len()), Some(1));

    value["wire_checks"] = serde_json::json!("not a list");
    let blob: CloudRepoData = serde_json::from_value(value).unwrap();
    assert_eq!(blob.wire_checks, Some(Vec::new()));

    // A manifest mark in a shape this build does not know reads as none.
    let mut entry = serde_json::to_value(&fx.manifest[0]).unwrap();
    entry["wire_check"] = serde_json::json!({ "reason": "from_a_later_release" });
    let entry: TypeManifestEntry = serde_json::from_value(entry).unwrap();
    assert_eq!(entry.wire_check, None);
}

// (12)
#[test]
fn at_most_four_answers_per_side_and_a_thousand_per_service_the_rest_counted() {
    let fx = Fixture::new();
    let answers: Vec<StoredWireCheck> = (0..6)
        .map(|n| fx.answer(WireVerdict::Wire, &format!("type {n}"), None))
        .collect();
    let plan = fx.plan(&answers);
    assert_eq!(plan.kept.len(), MAX_PER_SIDE);
    assert_eq!(plan.not_listed, 0);

    // A thousand and one sides, one answer each.
    let mut manifest = Vec::new();
    for n in 0..=MAX_PER_SERVICE {
        manifest.push(consumer_entry(fx.root(), &format!("C_{n}"), Some(OLD_TYPE)));
    }
    let answer = fx.answer(WireVerdict::Wire, OLD_TYPE, None);
    let plan = plan_all(&answer, &manifest, &fx);
    assert_eq!(plan.kept.len(), MAX_PER_SERVICE);
    assert_eq!(plan.not_listed, 1);
    let mut blob = blank_blob();
    plan.attach(&mut blob);
    assert_eq!(blob.wire_checks_not_listed, Some(1));
}

fn plan_all(answer: &StoredWireCheck, manifest: &[TypeManifestEntry], fx: &Fixture) -> WirePlan {
    plan(std::slice::from_ref(answer), manifest, &fx.defs, fx.root())
}

#[test]
fn the_answers_side_follows_a_moved_line_and_other_sides_answers_are_not_taken() {
    let fx = Fixture::new();
    let mut answer = fx.answer(WireVerdict::NotWire, OLD_TYPE, Some(REASON));
    answer.side.anchor = QueueAnchor {
        file: answer.side.anchor.file.clone(),
        line: 13,
        quote: "an older line".to_string(),
    };
    // Another line and another quote, of text no call has now: this side's
    // answer, stale, kept as it stands.
    let stale = fx.plan(std::slice::from_ref(&answer));
    assert_eq!(stale.kept, vec![answer.clone()]);
    // The same quote at another line: this side's, kept at the current line.
    answer.side.anchor.quote = fx.side().anchor.quote;
    let plan = fx.plan(&[answer.clone()]);
    assert_eq!(plan.kept.len(), 1);
    assert_eq!(plan.kept[0].side.anchor.line, 14);
    // Another operation's answer is nobody's.
    answer.side.operation = "http|POST|/gadgets".to_string();
    assert!(fx.plan(&[answer]).kept.is_empty());
}

#[test]
#[serial]
fn a_held_run_reads_the_stored_answers_with_no_file() {
    let fx = Fixture::new();
    let mut stored = blank_blob();
    stored.wire_checks = Some(vec![fx.answer(WireVerdict::Wire, OLD_TYPE, None)]);
    unsafe { std::env::remove_var(PLACES_ENV) };
    assert_eq!(input("orders-api", Some(&stored)).len(), 1);
    assert!(input("orders-api", None).is_empty());
}

#[test]
fn the_two_reason_words_are_in_the_one_list_and_never_decided() {
    for word in [NOT_WIRE_VALUE, WIRE_CHECK_STALE] {
        let entry = super::super::type_reasons().get(word).expect(word);
        assert!(!entry.sentence.is_empty());
        assert!(!super::super::reason_decided(
            word,
            &crate::services::type_sidecar::InferKind::RequestBody
        ));
    }
}

/// Move `sendWidget` down by `shift` lines (comment lines on top), with its
/// definition, call edge and the manifest entries following it.
fn shift_holder(fx: &mut Fixture, shift: i32) {
    let up = shift.unsigned_abs();
    let path = fx.root().join("src/clients/widgets.ts");
    let text = std::fs::read_to_string(&path).unwrap();
    let moved = if shift >= 0 {
        let top: String = (0..up).map(|_| "// moved\n").collect();
        top + &text
    } else {
        text.split_inclusive('\n').skip(up as usize).collect()
    };
    std::fs::write(&path, moved).unwrap();
    let mut defs = serde_json::to_value(&fx.defs).unwrap();
    let send = &mut defs["sendWidget"];
    send["line_number"] = (send["line_number"].as_i64().unwrap() + i64::from(shift)).into();
    send["end_line"] = (send["end_line"].as_i64().unwrap() + i64::from(shift)).into();
    let site = send["calls"][0]["call_site_line"].as_i64().unwrap();
    send["calls"][0]["call_site_line"] = (site + i64::from(shift)).into();
    fx.defs = serde_json::from_value(defs).unwrap();
    for entry in &mut fx.manifest {
        entry.line_number = (i64::from(entry.line_number) + i64::from(shift)) as u32;
    }
}

#[test]
fn a_stale_answer_is_not_written_back_as_current() {
    let fx = Fixture::new();
    let answer = fx.answer(WireVerdict::NotWire, OLD_TYPE, Some(REASON));
    fx.edit_holder();
    let first = fx.plan(std::slice::from_ref(&answer));
    assert_eq!(first.kept.len(), 1);
    assert_eq!(first.kept[0].side.sha256, answer.side.sha256);
    // One write and read later it is still stale.
    let mut manifest = fx.manifest.clone();
    let counts = fx.plan(&first.kept).stamp(&mut manifest, true);
    assert_eq!(counts.not_wire_value, 0);
    assert_eq!(
        manifest[0].wire_check.as_ref().map(|m| m.reason),
        Some(WireMarkReason::WireCheckStale)
    );
}

#[test]
fn a_stale_not_wire_is_found_again_when_the_edit_moves_the_calls_line() {
    let mut fx = Fixture::new();
    let answer = fx.answer(WireVerdict::NotWire, OLD_TYPE, Some(REASON));
    fx.edit_holder();
    shift_holder(&mut fx, 2);
    for held in [true, false] {
        let manifest = stamped(&fx, std::slice::from_ref(&answer), held);
        assert_eq!(
            manifest[0].wire_check.as_ref().map(|m| m.reason),
            Some(WireMarkReason::WireCheckStale),
            "held {held}"
        );
    }
}

#[test]
fn identical_calls_in_one_function_keep_their_own_answers_when_the_function_moves() {
    let mut fx = Fixture::new();
    // Two calls with the same text, lines 14 and 15; the function holds 10-17.
    let path = fx.root().join("src/clients/widgets.ts");
    let text = std::fs::read_to_string(&path).unwrap();
    let call = "  return http.post(\"/widgets\", JSON.stringify({ widgetId }));";
    std::fs::write(
        &path,
        text.replace(&format!("{call}\n"), &format!("{call}\n{call}\n")),
    )
    .unwrap();
    let mut defs = serde_json::to_value(&fx.defs).unwrap();
    defs["sendWidget"]["end_line"] = 17.into();
    fx.defs = serde_json::from_value(defs).unwrap();
    let second = {
        let mut entry = fx.manifest[0].clone();
        entry.type_alias = "C_widgets_two".to_string();
        entry.line_number = 15;
        entry
    };
    fx.manifest.push(second);
    let side_of = |fx: &Fixture, n: usize| {
        SideReader::new(fx.root())
            .side_of(&fx.defs, &fx.manifest[n])
            .unwrap()
    };
    let mut not_wire = fx.answer(WireVerdict::NotWire, OLD_TYPE, Some(REASON));
    not_wire.side = side_of(&fx, 0);
    let mut wire = fx.answer(WireVerdict::Wire, OLD_TYPE, None);
    wire.side = side_of(&fx, 1);
    // Unmoved: each side has its own answer.
    let answers = [not_wire.clone(), wire.clone()];
    let mut manifest = fx.manifest.clone();
    plan(&answers, &manifest, &fx.defs, fx.root()).stamp(&mut manifest, true);
    assert_eq!(
        manifest[0].wire_check.as_ref().map(|m| m.reason),
        Some(WireMarkReason::NotWireValue)
    );
    assert_eq!(
        manifest[1].wire_check.as_ref().map(|m| m.reason),
        Some(WireMarkReason::NotWireValue)
    );
    // The function moves down: the calls pair with their answers by order.
    shift_holder(&mut fx, 3);
    for held in [true, false] {
        let mut manifest = fx.manifest.clone();
        plan(&answers, &manifest, &fx.defs, fx.root()).stamp(&mut manifest, held);
        assert_eq!(
            manifest[0].wire_check.as_ref().map(|m| m.reason),
            Some(WireMarkReason::NotWireValue),
            "held {held}"
        );
        assert_eq!(
            manifest[1].wire_check.as_ref().map(|m| m.reason),
            Some(WireMarkReason::NotWireValue),
            "held {held}"
        );
    }
}

#[test]
fn a_side_the_wire_queue_lists_a_callee_for_gets_a_fresh_match() {
    let mut fx = Fixture::new();
    // The call edge carries a line the definition does not (an edge from a
    // wrapper's other form): the wire queue lists it all the same.
    let mut defs = serde_json::to_value(&fx.defs).unwrap();
    defs["sendWidget"]["calls"][0]["line_number"] = 23.into();
    fx.defs = serde_json::from_value(defs).unwrap();
    let side = fx.side();
    let holder = type_queue::holder_definition(
        &fx.defs,
        &side.anchor.file,
        side.anchor.line,
        &fx.root().to_string_lossy(),
    )
    .unwrap();
    let text = widgets_source().lines().nth(13).unwrap().to_string();
    let queue_callees =
        super::super::wire_queue::callees_of(&fx.defs, holder, &text, 14, fx.root());
    assert_eq!(queue_callees.len(), 1);
    let answer = fx.answer(WireVerdict::NotWire, OLD_TYPE, Some(REASON));
    assert_eq!(answer.callees_sha256, vec![queue_callees[0].sha256.clone()]);
    let manifest = stamped(&fx, &[answer], true);
    assert_eq!(
        manifest[0].wire_check.as_ref().map(|m| m.reason),
        Some(WireMarkReason::NotWireValue)
    );
}

#[test]
#[serial]
fn an_answers_file_without_the_key_uses_the_stored_answers_and_an_empty_key_means_none() {
    let fx = Fixture::new();
    let mut stored = blank_blob();
    stored.wire_checks = Some(vec![fx.answer(WireVerdict::Wire, OLD_TYPE, None)]);
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("answers.json");
    unsafe { std::env::set_var(PLACES_ENV, &path) };
    std::fs::write(
        &path,
        serde_json::json!({ "version": PLACES_VERSION, "places": [] }).to_string(),
    )
    .unwrap();
    assert_eq!(input("orders-api", Some(&stored)).len(), 1);
    assert!(!file_answers_differ(&stored));
    std::fs::write(
        &path,
        serde_json::json!({ "version": PLACES_VERSION, "places": [], "wire_checks": [] })
            .to_string(),
    )
    .unwrap();
    assert!(input("orders-api", Some(&stored)).is_empty());
    assert!(file_answers_differ(&stored));
    unsafe { std::env::remove_var(PLACES_ENV) };
}

#[test]
fn an_answer_for_a_side_that_is_not_http_marks_nothing() {
    let mut fx = Fixture::new();
    let key = crate::operation::OperationKey::pubsub("widgets");
    let mut value = serde_json::to_value(&fx.manifest[0]).unwrap();
    for (k, v) in serde_json::to_value(&key).unwrap().as_object().unwrap() {
        value[k] = v.clone();
    }
    fx.manifest[0] = serde_json::from_value(value).unwrap();
    assert!(fx.side().operation.starts_with("pubsub|"));
    let answer = fx.answer(WireVerdict::NotWire, OLD_TYPE, Some(REASON));
    let plan = fx.plan(&[answer]);
    assert!(plan.kept.is_empty() && plan.not_wire_sides.is_empty());
}

#[test]
fn identical_calls_one_line_apart_do_not_swap_answers_when_the_function_moves_by_one() {
    for shift in [1, -1] {
        let mut fx = Fixture::new();
        let path = fx.root().join("src/clients/widgets.ts");
        let text = std::fs::read_to_string(&path).unwrap();
        let call = "  return http.post(\"/widgets\", JSON.stringify({ widgetId }));";
        std::fs::write(
            &path,
            text.replace(&format!("{call}\n"), &format!("{call}\n{call}\n")),
        )
        .unwrap();
        let mut defs = serde_json::to_value(&fx.defs).unwrap();
        defs["sendWidget"]["end_line"] = 17.into();
        fx.defs = serde_json::from_value(defs).unwrap();
        let mut second = fx.manifest[0].clone();
        second.type_alias = "C_widgets_two".to_string();
        second.line_number = 15;
        fx.manifest.push(second);
        let side_of = |fx: &Fixture, n: usize| {
            SideReader::new(fx.root())
                .side_of(&fx.defs, &fx.manifest[n])
                .unwrap()
        };
        let mut not_wire = fx.answer(WireVerdict::NotWire, OLD_TYPE, Some(REASON));
        not_wire.side = side_of(&fx, 0);
        let mut wire = fx.answer(WireVerdict::Wire, OLD_TYPE, None);
        wire.side = side_of(&fx, 1);
        shift_holder(&mut fx, shift);
        let answers = [not_wire, wire];
        for held in [true, false] {
            let mut manifest = fx.manifest.clone();
            plan(&answers, &manifest, &fx.defs, fx.root()).stamp(&mut manifest, held);
            assert_eq!(
                manifest[0].wire_check.as_ref().map(|m| m.reason),
                Some(WireMarkReason::NotWireValue),
                "shift {shift} held {held}"
            );
            assert_eq!(
                manifest[1].wire_check.as_ref().map(|m| m.reason),
                Some(WireMarkReason::NotWireValue),
                "shift {shift} held {held}"
            );
        }
    }
}

/// Two calls with the same text `gap` lines apart in `sendWidget`, the first
/// answered `NOT_WIRE` about `OLD_TYPE`, the second `WIRE` about `NEW_TYPE`.
fn two_calls(gap: u32) -> (Fixture, [StoredWireCheck; 2]) {
    let mut fx = Fixture::new();
    let path = fx.root().join("src/clients/widgets.ts");
    let text = std::fs::read_to_string(&path).unwrap();
    let call = "  return http.post(\"/widgets\", JSON.stringify({ widgetId }));";
    let filler: String = (1..gap).map(|n| format!("  // filler {n}\n")).collect();
    std::fs::write(
        &path,
        text.replace(&format!("{call}\n"), &format!("{call}\n{filler}{call}\n")),
    )
    .unwrap();
    let mut defs = serde_json::to_value(&fx.defs).unwrap();
    defs["sendWidget"]["end_line"] = (16 + gap).into();
    fx.defs = serde_json::from_value(defs).unwrap();
    let mut second = fx.manifest[0].clone();
    second.type_alias = "C_widgets_two".to_string();
    second.line_number = 14 + gap;
    second.expanded_definition = Some(NEW_TYPE.to_string());
    fx.manifest.push(second);
    let side_of = |fx: &Fixture, n: usize| {
        SideReader::new(fx.root())
            .side_of(&fx.defs, &fx.manifest[n])
            .unwrap()
    };
    let mut not_wire = fx.answer(WireVerdict::NotWire, OLD_TYPE, Some(REASON));
    not_wire.side = side_of(&fx, 0);
    let mut wire = fx.answer(WireVerdict::Wire, NEW_TYPE, None);
    wire.side = side_of(&fx, 1);
    (fx, [not_wire, wire])
}

#[test]
fn calls_k_lines_apart_keep_their_own_answers_when_the_function_moves_by_k() {
    for k in [2u32, 5] {
        let (mut fx, answers) = two_calls(k);
        shift_holder(&mut fx, k as i32);
        for held in [true, false] {
            let mut manifest = fx.manifest.clone();
            plan(&answers, &manifest, &fx.defs, fx.root()).stamp(&mut manifest, held);
            assert_eq!(
                manifest[0].wire_check.as_ref().map(|m| m.reason),
                Some(WireMarkReason::NotWireValue),
                "k {k} held {held}"
            );
            assert_eq!(manifest[1].wire_check, None, "k {k} held {held}");
        }
    }
}

#[test]
fn one_answered_call_of_two_identical_ones_answers_both_when_the_function_moves() {
    let (mut fx, answers) = two_calls(1);
    // Only the first call was ever answered; the calls print the same text,
    // so its answer is fresh for both.
    let only = [answers[0].clone()];
    shift_holder(&mut fx, 3);
    let mut manifest = fx.manifest.clone();
    let counts = plan(&only, &manifest, &fx.defs, fx.root()).stamp(&mut manifest, true);
    assert_eq!(counts.not_wire_value, 1);
    assert_eq!(
        manifest[0].wire_check.as_ref().map(|m| m.reason),
        Some(WireMarkReason::NotWireValue)
    );
    // The second call prints another type: the answer is not about it.
    assert_eq!(
        manifest[1].wire_check.as_ref().map(|m| m.reason),
        Some(WireMarkReason::WireCheckStale)
    );
}

/// The answers file after an edit and a questions run: the old answer `a`
/// and the new answer `b` of one current side. `b` is current; the side
/// prints `OLD_TYPE`.
fn old_and_new_answers(
    fx: &Fixture,
    old_line: Option<u32>,
    old_verdict: WireVerdict,
) -> (StoredWireCheck, StoredWireCheck) {
    let mut old = fx.answer(old_verdict, OLD_TYPE, None);
    fx.edit_holder();
    let new = fx.answer(WireVerdict::NotWire, OLD_TYPE, Some(REASON));
    if let Some(line) = old_line {
        old.side.anchor.line = line;
    }
    (old, new)
}

fn assert_new_answer_is_current(fx: &Fixture, answers: &[StoredWireCheck], new: &StoredWireCheck) {
    let plan = fx.plan(answers);
    assert_eq!(plan.kept, vec![new.clone()]);
    let mut manifest = fx.manifest.clone();
    plan.stamp(&mut manifest, true);
    assert_eq!(
        manifest[0].wire_check.as_ref().map(|m| m.reason),
        Some(WireMarkReason::NotWireValue)
    );
}

#[test]
fn the_old_answer_at_the_same_line_does_not_hide_the_new_answer() {
    let fx = Fixture::new();
    let (old, new) = old_and_new_answers(&fx, None, WireVerdict::Wire);
    assert_new_answer_is_current(&fx, &[old, new.clone()], &new);
}

#[test]
fn the_old_answer_at_an_old_line_does_not_hide_the_new_answer() {
    let fx = Fixture::new();
    let (old, new) = old_and_new_answers(&fx, Some(11), WireVerdict::Wire);
    assert_new_answer_is_current(&fx, &[old, new.clone()], &new);
}

#[test]
fn a_pure_shift_leftover_and_the_new_answer_are_kept_once_at_the_current_line() {
    let fx = Fixture::new();
    fx.edit_holder();
    let new = fx.answer(WireVerdict::NotWire, OLD_TYPE, Some(REASON));
    let mut leftover = new.clone();
    leftover.side.anchor.line = 11;
    assert_new_answer_is_current(&fx, &[leftover, new.clone()], &new);
}

#[test]
fn an_edit_to_the_calls_own_text_and_its_line_leaves_a_stale_not_wire() {
    let mut fx = Fixture::new();
    let answer = fx.answer(WireVerdict::NotWire, OLD_TYPE, Some(REASON));
    let path = fx.root().join("src/clients/widgets.ts");
    let text = std::fs::read_to_string(&path).unwrap();
    std::fs::write(
        &path,
        text.replace("{ widgetId }", "{ widgetId, extra: 1 }"),
    )
    .unwrap();
    shift_holder(&mut fx, 2);
    let manifest = stamped(&fx, std::slice::from_ref(&answer), true);
    assert_eq!(
        manifest[0].wire_check.as_ref().map(|m| m.reason),
        Some(WireMarkReason::WireCheckStale)
    );
}

#[test]
fn a_new_call_in_the_same_file_takes_nothing_from_the_answered_call() {
    let mut fx = Fixture::new();
    let answer = fx.answer(WireVerdict::NotWire, OLD_TYPE, Some(REASON));
    // A new call of the same operation outside any function of the file.
    let path = fx.root().join("src/clients/widgets.ts");
    let text = std::fs::read_to_string(&path).unwrap();
    std::fs::write(
        &path,
        text.replace("// line 19", "http.post(\"/widgets\", other);"),
    )
    .unwrap();
    let mut other = fx.manifest[0].clone();
    other.type_alias = "C_widgets_new".to_string();
    other.line_number = 19;
    fx.manifest.push(other);
    let mut manifest = fx.manifest.clone();
    let plan = fx.plan(std::slice::from_ref(&answer));
    plan.stamp(&mut manifest, true);
    assert_eq!(
        manifest[0].wire_check.as_ref().map(|m| m.reason),
        Some(WireMarkReason::NotWireValue)
    );
    assert_eq!(manifest[1].wire_check, None);
    assert_eq!(plan.kept, vec![answer]);
}
