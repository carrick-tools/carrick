//! Model-built index T3: the answers a scan applies to its queued sides.

use super::*;
use crate::cloud_storage::{ManifestRole, ManifestTypeKind};
use crate::services::type_sidecar::{InferredType, ManifestEntry};

/// The serving side parses its body with a schema inside a local helper, so
/// the scan placed no type for it (T2's fixture).
const HANDLER: &str = "import { z } from 'zod';\n\
const AuditBody = z.object({ actor: z.string() });\n\
function readBody(raw: unknown) {\n\
  return AuditBody.parse(raw);\n\
}\n\
export function postAudit(req: Request, res: Response) {\n\
  const body = readBody(req.body);\n\
  res.json({ ok: true, actor: body.actor });\n\
}\n";

/// The calling side: an argument built across statements.
const CALLER: &str = "export async function sendAudit(actor: string) {\n\
  const payload = { actor, at: Date.now() };\n\
  await fetch('/audit', { method: 'POST', body: JSON.stringify(payload) });\n\
}\n";

fn manifest_entry(
    role: &str,
    alias: &str,
    file: &str,
    line: u32,
    root_reason: Option<&str>,
) -> TypeManifestEntry {
    let key = crate::operation::OperationKey::http("POST", "/audit");
    let mut entry = serde_json::json!({
        "role": role,
        "type_kind": "request",
        "type_alias": alias,
        "file_path": file,
        "line_number": line,
        "is_explicit": false,
        "type_state": "unknown",
        "evidence": {
            "file_path": file,
            "span_start": null,
            "span_end": null,
            "line_number": line,
            "infer_kind": "request_body",
            "is_explicit": false,
            "type_state": "unknown"
        },
        "any_provenance": root_reason
            .map(|reason| serde_json::json!([{ "path": "", "kind": "unknown", "reason": reason }]))
            .unwrap_or_else(|| serde_json::json!([]))
    });
    for (k, v) in serde_json::to_value(&key).unwrap().as_object().unwrap() {
        entry[k] = v.clone();
    }
    serde_json::from_value(entry).expect("a manifest entry reads")
}

fn definitions(root: &Path) -> Definitions {
    let defs = serde_json::json!({
        "readBody": { "name": "readBody", "file_path": root.join("audit/src/routes.ts"), "node_type": "FunctionDeclaration", "arguments": [], "is_exported": false, "line_number": 3, "end_line": 5 },
        "postAudit": { "name": "postAudit", "file_path": root.join("audit/src/routes.ts"), "node_type": "FunctionDeclaration", "arguments": [], "is_exported": true, "line_number": 6, "end_line": 9 },
        "sendAudit": { "name": "sendAudit", "file_path": root.join("web/src/send.ts"), "node_type": "FunctionDeclaration", "arguments": [], "is_exported": true, "line_number": 1, "end_line": 4 }
    });
    serde_json::from_value(defs).expect("definitions read")
}

/// A service's blob with nothing in it.
fn blob() -> CloudRepoData {
    serde_json::from_value(serde_json::json!({
        "repo_name": "shop", "service_name": "audit", "endpoints": [], "calls": [], "mounts": [],
        "apps": {}, "imported_handlers": [], "function_definitions": {}, "config_json": null,
        "package_json": null, "packages": null, "last_updated": "2026-12-14T00:00:00Z",
        "commit_hash": "abc"
    }))
    .expect("a minimal blob reads")
}

struct Fixture {
    dir: tempfile::TempDir,
    manifest: Vec<TypeManifestEntry>,
    defs: Definitions,
}

impl Fixture {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("audit/src")).unwrap();
        std::fs::create_dir_all(dir.path().join("web/src")).unwrap();
        std::fs::write(dir.path().join("audit/src/routes.ts"), HANDLER).unwrap();
        std::fs::write(dir.path().join("web/src/send.ts"), CALLER).unwrap();
        // Paths as a scan holds them before it relativises: absolute.
        let manifest = vec![
            manifest_entry(
                "producer",
                "P_audit",
                &dir.path().join("audit/src/routes.ts").to_string_lossy(),
                6,
                Some("not_located"),
            ),
            manifest_entry(
                "consumer",
                "C_audit",
                &dir.path().join("web/src/send.ts").to_string_lossy(),
                3,
                Some("not_located"),
            ),
        ];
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

    /// The side the queue would name for manifest entry `i`.
    fn side(&self, i: usize) -> QueuedSide {
        SideReader::new(self.root())
            .side_of(&self.defs, &self.manifest[i])
            .expect("the anchor reads")
    }

    fn answered(&self, i: usize, place: ModelPlace) -> StoredTypePlace {
        StoredTypePlace {
            side: self.side(i),
            reason: None,
            status: PlaceStatus::Answered,
            place: Some(place),
            no_type_reason: None,
            place_sha256: None,
        }
    }

    fn with_status(&self, i: usize, status: PlaceStatus) -> StoredTypePlace {
        StoredTypePlace {
            side: self.side(i),
            reason: None,
            status,
            place: None,
            no_type_reason: None,
            place_sha256: None,
        }
    }

    fn plan(&self, places: &[StoredTypePlace]) -> PlacePlan {
        plan(places, &self.manifest, &self.defs, self.root())
    }
}

/// The places file of the ticket: the serving side at the helper's
/// `schema.parse(` (kind `schema`), the calling side at the caller's
/// argument (kind `expression`).
fn schema_place() -> ModelPlace {
    ModelPlace {
        file: "audit/src/routes.ts".to_string(),
        quote: "AuditBody.parse(raw)".to_string(),
        occurrence: 1,
        in_function: Some("readBody".to_string()),
        kind: PlaceKind::Schema,
    }
}

fn argument_place() -> ModelPlace {
    ModelPlace {
        file: "web/src/send.ts".to_string(),
        quote: "payload".to_string(),
        occurrence: 2,
        in_function: Some("sendAudit".to_string()),
        kind: PlaceKind::Expression,
    }
}

#[test]
fn a_valid_place_becomes_an_expression_read_at_its_span_with_the_sides_role() {
    let fx = Fixture::new();
    let plan = fx.plan(&[
        fx.answered(0, schema_place()),
        fx.answered(1, argument_place()),
    ]);
    assert!(plan.words.is_empty(), "{:?}", plan.words);
    assert_eq!(plan.requests.len(), 2);

    let serving = &plan.requests[0];
    assert_eq!(serving.alias.as_deref(), Some("P_audit_Place"));
    assert_eq!(serving.infer_kind, InferKind::Expression);
    assert_eq!(
        serving.place,
        Some(PlaceRead {
            kind: PlaceKind::Schema,
            role: ManifestRole::Producer,
            part: ManifestTypeKind::Request,
            gap: PlaceGap::RootReason,
        })
    );
    assert_eq!(
        serving.file_path,
        fx.root().join("audit/src/routes.ts").to_string_lossy()
    );
    assert_eq!(serving.line_number, 4);
    let start = HANDLER.find("AuditBody.parse(raw)").unwrap() as u32;
    assert_eq!(serving.span_start, Some(start));
    assert_eq!(
        serving.span_end,
        Some(start + "AuditBody.parse(raw)".len() as u32)
    );

    // The second `payload` in `sendAudit`: the argument, not the declaration.
    let calling = &plan.requests[1];
    assert_eq!(calling.alias.as_deref(), Some("C_audit_Place"));
    assert_eq!(calling.line_number, 3);
    assert_eq!(
        calling.place.map(|p| (p.role, p.kind)),
        Some((ManifestRole::Consumer, PlaceKind::Expression))
    );
    // The answers are kept with the hash of what holds each place.
    assert_eq!(plan.kept.len(), 2);
    assert!(plan.kept.iter().all(|kept| kept.place_sha256.is_some()));
}

#[test]
fn the_request_carries_the_place_on_the_wire_and_no_key_without_one() {
    let fx = Fixture::new();
    let plan = fx.plan(&[fx.answered(0, schema_place())]);
    let wire = serde_json::to_value(&plan.requests[0]).unwrap();
    assert_eq!(
        wire["place"],
        serde_json::json!({ "kind": "schema", "role": "producer", "part": "request" })
    );
    let mut without = plan.requests[0].clone();
    without.place = None;
    assert!(
        serde_json::to_value(&without)
            .unwrap()
            .get("place")
            .is_none()
    );
}

#[test]
fn an_edit_to_the_anchors_holder_makes_the_answer_stale() {
    let fx = Fixture::new();
    let places = [fx.answered(0, schema_place())];
    std::fs::write(
        fx.root().join("audit/src/routes.ts"),
        HANDLER.replace("ok: true", "ok: false"),
    )
    .unwrap();
    let plan = fx.plan(&places);
    assert!(plan.requests.is_empty());
    assert_eq!(plan.words["P_audit"].reason, QUESTION_STALE);
    // The stale answer is kept for the runner, which re-asks on the hash.
    assert_eq!(plan.kept.len(), 1);
}

#[test]
fn an_edit_to_the_places_holder_makes_the_answer_stale() {
    let fx = Fixture::new();
    let first = fx.plan(&[fx.answered(0, schema_place())]);
    let kept = first.kept.clone();
    // The helper holding the place changes; the handler holding the anchor
    // does not.
    std::fs::write(
        fx.root().join("audit/src/routes.ts"),
        HANDLER.replace(
            "return AuditBody.parse(raw);",
            "return AuditBody.parse(raw ?? {});",
        ),
    )
    .unwrap();
    let plan = fx.plan(&kept);
    assert!(plan.requests.is_empty());
    assert_eq!(plan.words["P_audit"].reason, QUESTION_STALE);
}

#[test]
fn a_moved_line_or_an_edit_elsewhere_is_not_stale() {
    let fx = Fixture::new();
    let kept = fx.plan(&[fx.answered(0, schema_place())]).kept;
    std::fs::write(
        fx.root().join("audit/src/routes.ts"),
        format!("// a comment above\n{HANDLER}export const unrelated = 1;\n"),
    )
    .unwrap();
    // The scan's own anchor moved with the line.
    let mut fx = fx;
    fx.manifest[0].line_number = 7;
    fx.manifest[0].evidence.line_number = 7;
    for def in fx.defs.values_mut() {
        def.line_number += 1;
        def.end_line += 1;
    }
    let plan = fx.plan(&kept);
    assert!(plan.words.is_empty(), "{:?}", plan.words);
    assert_eq!(plan.requests.len(), 1);
    assert_eq!(plan.requests[0].line_number, 5);
    // Still answered and kept, following its side: the queue asks nothing
    // again for it (R12).
    assert_eq!(plan.kept.len(), 1);
    assert_eq!(plan.kept[0].side, fx.side(0));
    assert_eq!(plan.kept[0].status, PlaceStatus::Answered);
    // Read again, the kept answer matches its side exactly.
    let again = fx.plan(&plan.kept);
    assert!(again.words.is_empty());
    assert_eq!(again.requests.len(), 1);
}

#[test]
fn every_status_states_its_reason() {
    let fx = Fixture::new();
    for (status, reason) in [
        (PlaceStatus::None, Some("no_body")),
        (PlaceStatus::FailedCheck, Some(QUESTION_FAILED_CHECK)),
        (PlaceStatus::OverBudget, Some(QUESTION_OVER_BUDGET)),
        (PlaceStatus::Pending, Some(QUESTION_PENDING)),
        (PlaceStatus::ProtocolNotAsked, None),
    ] {
        let plan = fx.plan(&[fx.with_status(0, status)]);
        assert!(plan.requests.is_empty());
        assert_eq!(
            plan.words.get("P_audit").map(|w| w.reason.as_str()),
            reason,
            "{status:?}"
        );
    }
    let mut no_type = fx.with_status(0, PlaceStatus::NoTypeStated);
    no_type.no_type_reason = Some(NoTypeReason::BuiltAcrossStatements);
    let word = &fx.plan(&[no_type]).words["P_audit"];
    assert_eq!(word.reason, "no_type_stated");
    assert!(
        word.detail
            .as_deref()
            .unwrap()
            .contains("several statements")
    );
}

#[test]
fn every_stated_reason_is_in_the_one_list() {
    let list = super::super::type_reasons();
    for word in [
        QUESTION_STALE,
        QUESTION_OVER_BUDGET,
        QUESTION_PENDING,
        QUESTION_FAILED_CHECK,
        NO_BODY,
        NO_TYPE_STATED,
    ] {
        assert!(
            list.contains_key(word),
            "{word} is not in type-reasons.json"
        );
        // None of them decides a verdict.
        assert!(!super::super::reason_decided(word, &InferKind::Expression));
    }
}

#[test]
fn a_stale_side_stays_in_the_type_queue() {
    let fx = Fixture::new();
    let mut manifest = fx.manifest.clone();
    let plan = PlacePlan {
        words: [("P_audit".to_string(), word(QUESTION_STALE, None))].into(),
        ..Default::default()
    };
    stamp_words(&mut manifest, &plan.words);
    assert_eq!(manifest[0].any_provenance[0].reason, QUESTION_STALE);
    assert_eq!(
        manifest[0]
            .any_provenance
            .iter()
            .filter(|f| f.path.is_empty())
            .count(),
        1,
        "the reason replaces the root finding"
    );
    let mut audit = blob();
    audit.function_definitions = fx.defs.clone();
    audit.type_manifest = Some(manifest);
    let outcome = crate::analyzer::PairCheckOutcome {
        pair_key: "audit/P_audit~web/C_audit".to_string(),
        pseudo_method: "POST".to_string(),
        identity: "/audit".to_string(),
        consumer_file: "web/src/send.ts".to_string(),
        consumer_line: 3,
        type_kind: ManifestTypeKind::Request,
        bucket: crate::services::type_sidecar::VerdictBucket::Unverifiable,
        gate: None,
        diagnostic: None,
        producer_alias: "P_audit".to_string(),
        consumer_alias: "C_audit".to_string(),
        producer_service: "audit".to_string(),
        consumer_service: "web".to_string(),
        resolved: false,
        unresolved_reason: Some("the producer type is 'unknown'".to_string()),
        notes: Vec::new(),
        consumer_reads: Vec::new(),
        spec_hash: String::new(),
        judged: true,
        producer_surface_hash: None,
        consumer_surface_hash: None,
        left_to_consumer: false,
        decided_by_pr_diff: false,
    };
    let queues = super::super::type_queue::build(&[outcome], &[&audit], fx.root());
    let entry = &queues.by_service["audit"].entries[0];
    assert_eq!(entry.reason, QUESTION_STALE);
    assert_eq!(entry.side, fx.side(0));
}

#[test]
fn a_reason_never_overwrites_a_typed_side() {
    let fx = Fixture::new();
    let mut manifest = fx.manifest.clone();
    manifest[0].type_state = ManifestTypeState::Implicit;
    manifest[1].anchor_origin = Some(ManifestAnchorOrigin::ModelPlace);
    let words: BTreeMap<String, TypeProvenance> = [
        ("P_audit".to_string(), word(QUESTION_STALE, None)),
        ("C_audit".to_string(), word(QUESTION_STALE, None)),
    ]
    .into();
    let before = serde_json::to_value(&manifest).unwrap();
    stamp_words(&mut manifest, &words);
    assert_eq!(serde_json::to_value(&manifest).unwrap(), before);
}

#[test]
fn no_answers_plan_nothing() {
    let fx = Fixture::new();
    let plan = fx.plan(&[]);
    assert!(plan.is_empty());
    let mut payload = blob();
    plan.attach(&mut payload);
    let wire = serde_json::to_value(&payload).unwrap();
    assert!(wire.get("type_places").is_none());
    assert!(wire.get("type_places_not_listed").is_none());
}

fn inferred(alias: &str, text: &str) -> InferredType {
    InferredType {
        alias: alias.to_string(),
        type_string: text.to_string(),
        ..Default::default()
    }
}

fn resolution(inferred: Vec<InferredType>) -> TypeResolutionResult {
    TypeResolutionResult {
        dts_content: None,
        explicit_manifest: Vec::new(),
        inferred_types: inferred,
        symbol_failures: Vec::new(),
        errors: Vec::new(),
        anchor_changes: Vec::new(),
        request_files: [
            ("P_audit".to_string(), ["a.ts".to_string()].into()),
            ("P_audit_Place".to_string(), ["b.ts".to_string()].into()),
        ]
        .into(),
        hand_back_bodies: Default::default(),
    }
}

#[test]
fn a_place_backs_up_a_side_its_own_read_left_untyped() {
    let mut res = resolution(vec![
        inferred("P_audit", "unknown"),
        inferred("P_audit_Place", "{ actor: string }"),
    ]);
    let adopted = adopt(&mut res, &[]).adopted;
    assert_eq!(adopted, ["P_audit".to_string()].into());
    assert_eq!(res.inferred_types.len(), 1);
    assert_eq!(res.inferred_types[0].alias, "P_audit");
    assert_eq!(res.inferred_types[0].type_string, "{ actor: string }");
    assert_eq!(
        res.request_files["P_audit"],
        ["a.ts".to_string(), "b.ts".to_string()].into()
    );
    assert!(!res.request_files.contains_key("P_audit_Place"));
}

#[test]
fn a_place_never_overrules_a_side_its_own_read_typed() {
    let mut res = resolution(vec![
        inferred("P_audit", "{ actor: string; at: number }"),
        inferred("P_audit_Place", "{ actor: string }"),
    ]);
    assert!(adopt(&mut res, &[]).adopted.is_empty());
    assert_eq!(res.inferred_types.len(), 1);
    assert_eq!(
        res.inferred_types[0].type_string,
        "{ actor: string; at: number }"
    );
    assert!(!res.request_files.contains_key("P_audit_Place"));
    // An explicit answer is the side's own read too.
    let mut res = resolution(vec![inferred("P_audit_Place", "{ actor: string }")]);
    res.explicit_manifest.push(ManifestEntry {
        alias: "P_audit".to_string(),
        original_name: "AuditBody".to_string(),
        source_file: "audit/src/routes.ts".to_string(),
        type_string: "AuditBody".to_string(),
        is_explicit: true,
        home: None,
    });
    assert!(adopt(&mut res, &[]).adopted.is_empty());
}

#[test]
fn a_place_that_reads_nothing_is_not_adopted() {
    let mut res = resolution(vec![inferred("P_audit_Place", "unknown")]);
    assert!(adopt(&mut res, &[]).adopted.is_empty());
    assert!(res.inferred_types.is_empty());
}

#[test]
fn an_adopted_side_is_marked_and_captured_from_its_place() {
    let fx = Fixture::new();
    let mut manifest = fx.manifest.clone();
    let adopted: BTreeSet<String> = ["P_audit".to_string()].into();
    mark_manifest(&mut manifest, &adopted);
    assert!(manifest[0].read_at_model_place());
    assert!(!manifest[1].read_at_model_place());
    assert_eq!(adopted_in(&manifest), adopted);
    let wire = serde_json::to_value(&manifest).unwrap();
    assert_eq!(wire[0]["anchor_origin"], "model_place");
    assert!(wire[1].get("anchor_origin").is_none());

    // The capture: the place request stands in for a side with no request
    // of its own, and any symbol for it goes.
    let plan = fx.plan(&[
        fx.answered(0, schema_place()),
        fx.answered(1, argument_place()),
    ]);
    let mut infer = plan.requests.clone();
    let mut explicit = vec![SymbolRequest {
        symbol_name: "AuditBody".to_string(),
        source_file: "audit/src/routes.ts".to_string(),
        alias: Some("P_audit".to_string()),
        array_depth: None,
        payload_borrow_witness: false,
        consumer_response: false,
    }];
    for_capture(&mut infer, &mut explicit, &adopted);
    assert!(explicit.is_empty());
    assert_eq!(infer.len(), 1, "the unadopted place request goes");
    assert_eq!(infer[0].alias.as_deref(), Some("P_audit"));
    assert!(infer[0].place.is_some());

    let mut anchors = vec![
        CaptureAnchor::Literal {
            alias: "P_audit".to_string(),
            type_text: "{ actor: string }".to_string(),
            anchor_origin: AnchorOrigin::DeterministicInfer,
            source_file: None,
            printed_names: Vec::new(),
            raw_text_read: false,
            absent_body_tolerated: false,
            unread_cause: None,
        },
        CaptureAnchor::Literal {
            alias: "P_audit_Unwidened".to_string(),
            type_text: "{ actor: string }".to_string(),
            anchor_origin: AnchorOrigin::DeterministicInfer,
            source_file: None,
            printed_names: Vec::new(),
            raw_text_read: false,
            absent_body_tolerated: false,
            unread_cause: None,
        },
        CaptureAnchor::Literal {
            alias: "C_audit".to_string(),
            type_text: "unknown".to_string(),
            anchor_origin: AnchorOrigin::ManifestPlaceholder,
            source_file: None,
            printed_names: Vec::new(),
            raw_text_read: false,
            absent_body_tolerated: false,
            unread_cause: Some("not_located"),
        },
    ];
    mark_anchors(&mut anchors, &adopted, &BTreeMap::new(), "/repo");
    let origins: Vec<String> = anchors
        .iter()
        .map(|a| {
            serde_json::to_value(a).unwrap()["anchor_origin"]
                .as_str()
                .unwrap()
                .to_string()
        })
        .collect();
    assert_eq!(
        origins,
        ["model-place", "model-place", "manifest-placeholder"]
    );
}

#[test]
fn the_capture_keeps_a_sides_own_request() {
    let fx = Fixture::new();
    let plan = fx.plan(&[fx.answered(0, schema_place())]);
    let own = InferRequestItem {
        alias: Some("P_audit".to_string()),
        place: None,
        ..plan.requests[0].clone()
    };
    let mut infer = vec![own.clone(), plan.requests[0].clone()];
    let mut explicit = Vec::new();
    for_capture(&mut infer, &mut explicit, &["P_audit".to_string()].into());
    assert_eq!(infer.len(), 1);
    assert!(infer[0].place.is_none(), "the side's own request stays");
}

#[test]
fn the_blob_keeps_answers_without_type_text_and_reads_unknown_ones_leniently() {
    let fx = Fixture::new();
    let plan = fx.plan(&[fx.answered(0, schema_place())]);
    let mut payload = blob();
    plan.attach(&mut payload);
    let wire = serde_json::to_value(&payload).unwrap();
    let stored = &wire["type_places"][0];
    assert_eq!(stored["status"], "answered");
    assert_eq!(stored["place"]["kind"], "schema");
    assert!(stored.get("steps").is_none());
    // The bytes one stored place adds to a blob, on this fixture (492 when
    // written).
    let bytes = serde_json::to_vec(stored).unwrap().len();
    assert!(bytes < 700, "{bytes}");
    let back: CloudRepoData = serde_json::from_value(wire.clone()).unwrap();
    assert_eq!(back.type_places, payload.type_places);

    let side = stored["side"].clone();
    let mut later = wire;
    later["type_places"]
        .as_array_mut()
        .unwrap()
        .push(serde_json::json!({ "side": side, "status": "a_later_status" }));
    let back = crate::cloud_storage::read_peer_blob_value(later).expect("the blob still reads");
    assert_eq!(back.type_places.map(|p| p.len()), Some(1));
}

#[test]
fn an_unknown_anchor_origin_reads_as_none() {
    let fx = Fixture::new();
    let mut wire = serde_json::to_value(&fx.manifest[0]).unwrap();
    wire["anchor_origin"] = serde_json::json!("a_later_origin");
    let entry: TypeManifestEntry = serde_json::from_value(wire).unwrap();
    assert_eq!(entry.anchor_origin, None);
}

#[test]
fn the_answers_file_is_read_for_one_service_and_version() {
    let fx = Fixture::new();
    let answer = serde_json::to_value(fx.answered(0, schema_place())).unwrap();
    let mut mine = answer.clone();
    mine["service"] = "audit".into();
    let mut theirs = answer;
    theirs["service"] = "web".into();
    let path = fx.root().join("type-places.json");
    std::fs::write(
        &path,
        serde_json::to_vec(
            &serde_json::json!({ "version": PLACES_VERSION, "places": [mine, theirs] }),
        )
        .unwrap(),
    )
    .unwrap();
    assert_eq!(read_file(&path, "audit").unwrap().len(), 1);
    std::fs::write(
        &path,
        r#"{ "version": "carrick.type-places/9", "places": [] }"#,
    )
    .unwrap();
    assert!(read_file(&path, "audit").is_err());
}

#[test]
fn a_run_without_the_file_reads_the_stored_answers() {
    let fx = Fixture::new();
    let mut stored = blob();
    stored.type_places = Some(vec![fx.answered(0, schema_place())]);
    // `input` reads the file only when the variable names one; no test sets
    // it, so this is the pull request run's and the carried scan's path.
    if std::env::var_os(PLACES_ENV).is_none() {
        assert_eq!(input("audit", Some(&stored)).len(), 1);
        assert!(input("audit", None).is_empty());
    }
}

#[test]
fn the_cap_counts_what_it_leaves_out() {
    let fx = Fixture::new();
    let mut manifest = Vec::new();
    let mut places = Vec::new();
    // MAX_PER_SERVICE + 2 sides at distinct lines of one file, each with an
    // answer of its own.
    let lines: String = (0..MAX_PER_SERVICE + 2)
        .map(|i| format!("const v{i} = {i};\n"))
        .collect();
    std::fs::write(fx.root().join("many.ts"), &lines).unwrap();
    for i in 0..MAX_PER_SERVICE + 2 {
        let mut entry = manifest_entry(
            "producer",
            &format!("P_{i}"),
            &fx.root().join("many.ts").to_string_lossy(),
            i as u32 + 1,
            Some("not_located"),
        );
        entry.key = crate::operation::OperationKey::http("POST", format!("/m/{i}"));
        let side = SideReader::new(fx.root())
            .side_of(&fx.defs, &entry)
            .unwrap();
        places.push(StoredTypePlace {
            side,
            reason: None,
            status: PlaceStatus::Pending,
            place: None,
            no_type_reason: None,
            place_sha256: None,
        });
        manifest.push(entry);
    }
    let plan = plan(&places, &manifest, &fx.defs, fx.root());
    assert_eq!(plan.kept.len(), MAX_PER_SERVICE);
    assert_eq!(plan.not_listed, 2);
}

/// Two calls of one operation in one function: same operation, role, part,
/// file and holder hash. Each side gets its own answer, and both are kept.
#[test]
fn two_sides_in_one_function_each_get_their_own_answer() {
    let fx = Fixture::new();
    let twice = "export async function sendBoth(a: string, b: string) {\n  \
                 await fetch('/audit', { method: 'POST', body: JSON.stringify({ first: a }) });\n  \
                 await fetch('/audit', { method: 'POST', body: JSON.stringify({ second: b }) });\n\
                 }\n";
    std::fs::write(fx.root().join("web/src/both.ts"), twice).unwrap();
    let file = fx.root().join("web/src/both.ts");
    let manifest = vec![
        manifest_entry(
            "consumer",
            "C_one",
            &file.to_string_lossy(),
            2,
            Some("not_located"),
        ),
        manifest_entry(
            "consumer",
            "C_two",
            &file.to_string_lossy(),
            3,
            Some("not_located"),
        ),
    ];
    let mut defs = fx.defs.clone();
    defs.insert(
        "sendBoth".to_string(),
        serde_json::from_value(serde_json::json!({
            "name": "sendBoth", "file_path": file, "node_type": "FunctionDeclaration",
            "arguments": [], "is_exported": true, "line_number": 1, "end_line": 4
        }))
        .unwrap(),
    );
    let side = |i: usize| {
        SideReader::new(fx.root())
            .side_of(&defs, &manifest[i])
            .unwrap()
    };
    assert_eq!(side(0).sha256, side(1).sha256, "one holder");
    let answer = |i: usize, quote: &str| StoredTypePlace {
        side: side(i),
        reason: None,
        status: PlaceStatus::Answered,
        place: Some(ModelPlace {
            file: "web/src/both.ts".to_string(),
            quote: quote.to_string(),
            occurrence: 1,
            in_function: Some("sendBoth".to_string()),
            kind: PlaceKind::Expression,
        }),
        no_type_reason: None,
        place_sha256: None,
    };
    // Listed second-first, so the order of the answers decides nothing.
    let places = [answer(1, "{ second: b }"), answer(0, "{ first: a }")];
    let plan = plan(&places, &manifest, &defs, fx.root());
    let read: Vec<(Option<&str>, u32)> = plan
        .requests
        .iter()
        .map(|r| (r.alias.as_deref(), r.span_start.unwrap()))
        .collect();
    assert_eq!(
        read,
        vec![
            (
                Some("C_one_Place"),
                twice.find("{ first: a }").unwrap() as u32
            ),
            (
                Some("C_two_Place"),
                twice.find("{ second: b }").unwrap() as u32
            ),
        ]
    );
    assert_eq!(plan.kept.len(), 2);
}

/// Whitespace in the quote matches any run of whitespace in the source, as
/// the runner's quote check squashes both.
#[test]
fn a_quote_matches_across_whitespace_runs() {
    let spaced = HANDLER.replace(
        "return AuditBody.parse(raw);",
        "return AuditBody\n    .parse(raw);",
    );
    let mut place = schema_place();
    place.quote = "AuditBody .parse(raw)".to_string();
    // The fixture over the spaced file: its sides are read from it.
    let mut fx = Fixture::new();
    std::fs::write(fx.root().join("audit/src/routes.ts"), &spaced).unwrap();
    for def in fx.defs.values_mut() {
        if def.name == "readBody" {
            def.end_line += 1;
        } else {
            def.line_number += 1;
            def.end_line += 1;
        }
    }
    fx.manifest[0].line_number = 7;
    fx.manifest[0].evidence.line_number = 7;
    let plan = fx.plan(&[fx.answered(0, place)]);
    assert_eq!(plan.requests.len(), 1, "{:?}", plan.words);
    let start = spaced.find("AuditBody\n").unwrap() as u32;
    assert_eq!(plan.requests[0].span_start, Some(start));
    assert_eq!(
        plan.requests[0].span_end,
        Some(start + "AuditBody\n    .parse(raw)".len() as u32)
    );
}

/// A place whose quote is not in the code on its first read never matched:
/// the answer failed the check, it did not go stale.
#[test]
fn a_place_not_found_on_its_first_read_failed_the_check() {
    let fx = Fixture::new();
    let mut place = schema_place();
    place.quote = "NoSuchSchema.parse(".to_string();
    let plan = fx.plan(&[fx.answered(0, place.clone())]);
    assert!(plan.requests.is_empty());
    assert_eq!(plan.words["P_audit"].reason, QUESTION_FAILED_CHECK);
    // Read once and kept, a later miss is the code moving under it.
    let mut kept = fx.answered(0, place);
    kept.place_sha256 = Some("0".repeat(64));
    assert_eq!(fx.plan(&[kept]).words["P_audit"].reason, QUESTION_STALE);
}

/// The queue names a calling side by its expression line, which the
/// capture stores on the entry after the plan reads it. The answer still
/// joins: the line only breaks ties.
#[test]
fn an_answer_joins_a_side_whose_expression_line_is_stored_later() {
    let fx = Fixture::new();
    let mut later = fx.manifest[1].clone();
    later.evidence.expression_line = Some(2);
    let queued = SideReader::new(fx.root())
        .side_of(&fx.defs, &later)
        .unwrap();
    assert_ne!(queued.anchor.line, fx.side(1).anchor.line);
    let answer = StoredTypePlace {
        side: queued,
        reason: None,
        status: PlaceStatus::Answered,
        place: Some(argument_place()),
        no_type_reason: None,
        place_sha256: None,
    };
    let plan = fx.plan(&[answer]);
    assert_eq!(plan.requests.len(), 1, "{:?}", plan.words);
    assert_eq!(plan.requests[0].alias.as_deref(), Some("C_audit_Place"));
}

#[test]
fn new_answers_in_the_file_make_a_carried_service_analysed() {
    let fx = Fixture::new();
    let answer = fx.answered(0, schema_place());
    let mut kept = answer.clone();
    kept.place_sha256 = Some("1".repeat(64));
    // The scanner's own hash is not an answer.
    assert!(!answers_differ(
        std::slice::from_ref(&answer),
        Some(std::slice::from_ref(&kept))
    ));
    assert!(answers_differ(std::slice::from_ref(&answer), None));
    assert!(answers_differ(&[], Some(std::slice::from_ref(&answer))));
    assert!(!answers_differ(&[], None));
}

/// An own read with a root finding, and the place read beside it.
fn own_and_place(own_text: &str, own_reason: Option<&str>) -> TypeResolutionResult {
    let mut own = inferred("P_audit", own_text);
    if let Some(reason) = own_reason {
        own.any_provenance = vec![TypeProvenance {
            path: String::new(),
            kind: "unknown".to_string(),
            reason: reason.to_string(),
            detail: None,
        }];
    }
    resolution(vec![own, inferred("P_audit_Place", "{ actor: string }")])
}

/// A place request for `P_audit` under `gap`.
fn place_request(gap: PlaceGap) -> InferRequestItem {
    let fx = Fixture::new();
    let mut request = fx.plan(&[fx.answered(0, schema_place())]).requests[0].clone();
    request.place = request.place.map(|place| PlaceRead { gap, ..place });
    request
}

#[test]
fn a_decided_no_contract_is_not_a_gap() {
    let requests = [place_request(PlaceGap::RootReason)];
    // A read the engine decided states no contract, at its root.
    let mut res = own_and_place("unknown", Some("no_request_body"));
    let before = res.inferred_types[0].clone();
    assert!(adopt(&mut res, &requests).adopted.is_empty());
    assert_eq!(
        serde_json::to_value(&res.inferred_types).unwrap(),
        serde_json::to_value(vec![before]).unwrap(),
        "the own read stands untouched"
    );
    // A body the handler works without, and one read as text.
    for flag in 0..2 {
        let mut res = own_and_place("unknown", None);
        if flag == 0 {
            res.inferred_types[0].absent_body_tolerated = true;
        } else {
            res.inferred_types[0].raw_text_read = true;
        }
        assert!(adopt(&mut res, &requests).adopted.is_empty(), "flag {flag}");
    }
    // Unknown for a reason the queue never asks: declared, a missing input.
    for reason in ["declared", "unresolved_import", "body_member_undecided"] {
        let mut res = own_and_place("unknown", Some(reason));
        assert!(adopt(&mut res, &requests).adopted.is_empty(), "{reason}");
    }
}

#[test]
fn a_reason_the_queue_asks_is_a_gap() {
    let requests = [place_request(PlaceGap::RootReason)];
    for reason in [Some("not_located"), Some("machinery_envelope"), None] {
        let mut res = own_and_place("unknown", reason);
        assert_eq!(
            adopt(&mut res, &requests).adopted,
            ["P_audit".to_string()].into(),
            "{reason:?}"
        );
    }
    // No own read at all (the manifest alone named the side).
    let mut res = resolution(vec![inferred("P_audit_Place", "{ actor: string }")]);
    assert_eq!(adopt(&mut res, &requests).adopted.len(), 1);
}

#[test]
fn a_retype_class_takes_the_declared_result_as_its_gap() {
    let mut res = own_and_place("any", Some("declared"));
    assert_eq!(
        adopt(&mut res, &[place_request(PlaceGap::RetypeClass)]).adopted,
        ["P_audit".to_string()].into()
    );
    // Still never a decided one.
    let mut res = own_and_place("unknown", Some("no_request_body"));
    assert!(
        adopt(&mut res, &[place_request(PlaceGap::RetypeClass)])
            .adopted
            .is_empty()
    );
}

#[test]
fn the_answers_queue_reason_picks_the_gap() {
    let fx = Fixture::new();
    let mut answer = fx.answered(1, argument_place());
    answer.reason = Some("call_takes_no_type_argument".to_string());
    let plan = fx.plan(&[answer.clone()]);
    assert_eq!(plan.requests[0].place.unwrap().gap, PlaceGap::RetypeClass);
    answer.reason = Some("not_located".to_string());
    let plan = fx.plan(&[answer]);
    assert_eq!(plan.requests[0].place.unwrap().gap, PlaceGap::RootReason);
}

#[test]
fn a_place_the_engine_refused_states_a_failed_check() {
    let mut refused = inferred("P_audit_Place", "unknown");
    refused.any_provenance = vec![TypeProvenance {
        path: String::new(),
        kind: "unknown".to_string(),
        reason: QUESTION_FAILED_CHECK.to_string(),
        detail: Some("the quote is not one node".to_string()),
    }];
    let mut res = resolution(vec![refused]);
    let reads = adopt(&mut res, &[place_request(PlaceGap::RootReason)]);
    assert!(reads.adopted.is_empty());
    assert_eq!(reads.refused, ["P_audit".to_string()].into());
    let mut plan = PlacePlan::default();
    plan.refused(&reads.refused);
    assert_eq!(plan.words["P_audit"].reason, QUESTION_FAILED_CHECK);
}

#[test]
fn a_quote_matches_on_token_boundaries_only() {
    let fx = Fixture::new();
    std::fs::write(
        fx.root().join("web/src/send.ts"),
        "export async function sendAudit(actor: string) {\n  \
         const users = [actor];\n  \
         await fetch('/audit', { method: 'POST', body: JSON.stringify(users) });\n}\n",
    )
    .unwrap();
    // Neither a prefix nor a suffix of a token is a quote of it.
    for quote in ["user", "sers"] {
        let mut place = argument_place();
        place.quote = quote.to_string();
        place.occurrence = 1;
        let plan = fx.plan(&[fx.answered(1, place)]);
        assert!(plan.requests.is_empty(), "{quote}");
        assert_eq!(
            plan.words["C_audit"].reason, QUESTION_FAILED_CHECK,
            "{quote}"
        );
    }
}

#[test]
fn an_in_function_naming_several_functions_is_a_failed_check() {
    let mut fx = Fixture::new();
    // Two functions of that name in the file: the answer does not say which.
    let mut twin = fx.defs["readBody"].clone();
    twin.line_number = 6;
    twin.end_line = 9;
    fx.defs.insert("readBody#2".to_string(), twin);
    let plan = fx.plan(&[fx.answered(0, schema_place())]);
    assert!(plan.requests.is_empty());
    assert_eq!(plan.words["P_audit"].reason, QUESTION_FAILED_CHECK);
}

#[test]
fn an_in_function_naming_nothing_counts_the_occurrence_over_the_whole_file() {
    let fx = Fixture::new();
    let mut place = schema_place();
    place.in_function = Some("noSuchFunction".to_string());
    // `AuditBody.parse(raw)` occurs once in the file: the place is read.
    let plan = fx.plan(&[fx.answered(0, place.clone())]);
    assert_eq!(plan.requests.len(), 1);
    assert_eq!(plan.requests[0].line_number, 4);
    // `AuditBody` is on its declaration and at its use: the second
    // occurrence of the whole file is the use.
    place.quote = "AuditBody".to_string();
    place.occurrence = 2;
    let plan = fx.plan(&[fx.answered(0, place.clone())]);
    assert_eq!(plan.requests.len(), 1);
    assert_eq!(plan.requests[0].line_number, 4);
    // The first is the declaration.
    place.occurrence = 1;
    let plan = fx.plan(&[fx.answered(0, place.clone())]);
    assert_eq!(plan.requests.len(), 1);
    assert_ne!(plan.requests[0].line_number, 4);
    // A third occurrence of a quote the file holds twice: refused.
    place.occurrence = 3;
    let plan = fx.plan(&[fx.answered(0, place)]);
    assert!(plan.requests.is_empty());
    assert_eq!(plan.words["P_audit"].reason, QUESTION_FAILED_CHECK);
}

#[test]
fn a_place_outside_the_repository_is_a_failed_check() {
    let fx = Fixture::new();
    for file in [
        "../audit/src/routes.ts",
        "/abs/routes.ts",
        "audit/../audit/src/routes.ts",
    ] {
        let mut place = schema_place();
        place.file = file.to_string();
        let plan = fx.plan(&[fx.answered(0, place)]);
        assert!(plan.requests.is_empty(), "{file}");
        assert_eq!(
            plan.words["P_audit"].reason, QUESTION_FAILED_CHECK,
            "{file}"
        );
    }
}

#[test]
fn a_place_in_another_packages_file_is_left_to_the_engine() {
    let fx = Fixture::new();
    std::fs::create_dir_all(fx.root().join("shared/src")).unwrap();
    std::fs::write(
        fx.root().join("shared/src/schemas.ts"),
        "import { z } from 'zod';\nexport const AuditBody = z.object({ actor: z.string() });\n",
    )
    .unwrap();
    let mut place = schema_place();
    place.file = "shared/src/schemas.ts".to_string();
    place.quote = "AuditBody = z.object({ actor: z.string() })".to_string();
    place.in_function = None;
    place.kind = PlaceKind::Schema;
    let plan = fx.plan(&[fx.answered(0, place)]);
    assert_eq!(plan.requests.len(), 1);
    assert!(
        plan.requests[0]
            .file_path
            .ends_with("shared/src/schemas.ts")
    );
    assert_eq!(plan.requests[0].line_number, 2);
}

#[test]
fn an_alias_two_entries_share_reads_no_place() {
    let mut fx = Fixture::new();
    let mut twin = fx.manifest[0].clone();
    twin.key = crate::operation::OperationKey::http("POST", "/audit/again");
    fx.manifest.push(twin);
    let plan = fx.plan(&[fx.answered(0, schema_place())]);
    assert!(plan.requests.is_empty());
    assert!(plan.words.is_empty());
    assert_eq!(plan.kept.len(), 1, "the answer is kept as given");
}

#[test]
fn an_adopted_literal_resolves_its_names_in_the_places_file() {
    let fx = Fixture::new();
    let plan = fx.plan(&[fx.answered(0, schema_place())]);
    let adopted: BTreeSet<String> = ["P_audit".to_string()].into();
    let files = place_files(&plan.requests, &adopted);
    let root = fx.root().to_string_lossy().to_string();
    let mut anchors = vec![CaptureAnchor::Literal {
        alias: "P_audit".to_string(),
        type_text: "AuditEntry".to_string(),
        anchor_origin: AnchorOrigin::DeterministicInfer,
        // The side's own request's file.
        source_file: Some("web/src/send.ts".to_string()),
        printed_names: Vec::new(),
        raw_text_read: false,
        absent_body_tolerated: false,
        unread_cause: None,
    }];
    mark_anchors(&mut anchors, &adopted, &files, &root);
    let CaptureAnchor::Literal { source_file, .. } = &anchors[0] else {
        panic!("a literal");
    };
    assert_eq!(source_file.as_deref(), Some("audit/src/routes.ts"));
}

/// A finding as the place read's walk states it (carrick#5566).
fn finding(path: &str, kind: &str, reason: &str) -> TypeProvenance {
    TypeProvenance {
        path: path.to_string(),
        kind: kind.to_string(),
        reason: reason.to_string(),
        detail: None,
    }
}

/// An untyped side and its place read, open where `findings` say.
fn open_place(text: &str, findings: Vec<TypeProvenance>) -> TypeResolutionResult {
    let mut place = inferred("P_audit_Place", text);
    place.any_provenance = findings;
    resolution(vec![inferred("P_audit", "unknown"), place])
}

/// The paths of a read's findings.
fn paths(inf: &InferredType) -> Vec<&str> {
    inf.any_provenance.iter().map(|f| f.path.as_str()).collect()
}

#[test]
fn a_place_open_only_at_a_member_its_author_declared_is_kept() {
    let mut res = open_place(
        "{ actor: string; meta: any }",
        vec![finding("meta", "any", "declared")],
    );
    assert_eq!(adopt(&mut res, &[]).adopted, ["P_audit".to_string()].into());
    assert_eq!(res.inferred_types.len(), 1);
    assert_eq!(res.inferred_types[0].alias, "P_audit");
    assert_eq!(
        paths(&res.inferred_types[0]),
        ["meta"],
        "the kept side keeps its findings for the manifest"
    );
    // A declared `unknown` member is open too; the judge decides by side.
    let mut res = open_place(
        "{ actor: string; extra: { note: unknown } }",
        vec![finding("extra.note", "unknown", "declared")],
    );
    assert_eq!(adopt(&mut res, &[]).adopted, ["P_audit".to_string()].into());
}

#[test]
fn a_place_with_a_member_an_unresolved_import_left_open_is_dropped() {
    let mut res = open_place(
        "{ actor: any; meta: any }",
        vec![
            finding("actor", "any", "unresolved_import"),
            finding("meta", "any", "declared"),
        ],
    );
    assert!(adopt(&mut res, &[]).adopted.is_empty());
    assert_eq!(res.inferred_types.len(), 1);
    assert_eq!(res.inferred_types[0].alias, "P_audit");
    assert_eq!(res.inferred_types[0].type_string, "unknown");
}

#[test]
fn a_place_open_at_its_root_is_dropped() {
    for (text, findings) in [
        ("any", vec![]),
        ("unknown", vec![]),
        ("any", vec![finding("", "any", "unresolved_import")]),
        // An open element of a list is no member.
        ("any[]", vec![finding("<0>", "any", "declared")]),
        (
            "Record<string, unknown>",
            vec![finding("[index]", "unknown", "declared")],
        ),
    ] {
        let mut res = open_place(text, findings);
        assert!(adopt(&mut res, &[]).adopted.is_empty(), "{text}");
    }
}

#[test]
fn a_place_whose_open_positions_its_findings_do_not_all_name_is_dropped() {
    for (text, findings) in [
        // No finding at all: an old read, or a walk that found nothing.
        ("{ actor: string; meta: any }", vec![]),
        // A parameter `any` the walk does not read.
        (
            "{ meta: any; run: (x: any) => void }",
            vec![finding("meta", "any", "declared")],
        ),
        // A position the walk could not finish.
        (
            "{ meta: any }",
            vec![
                finding("meta", "any", "declared"),
                finding("deep", "budget_exhausted", "budget_exhausted"),
            ],
        ),
        // A callable's return is no data member.
        (
            "{ get: () => any }",
            vec![finding("get()", "any", "declared")],
        ),
        // A typed response object: its body is a callable's return, so an
        // `unknown` there is no open member the judge reads either.
        (
            "{ status: number; json(): Promise<{ id: string; meta: unknown }> }",
            vec![finding("json()<0>.meta", "unknown", "declared")],
        ),
    ] {
        let mut res = open_place(text, findings);
        assert!(adopt(&mut res, &[]).adopted.is_empty(), "{text}");
    }
}

#[test]
fn a_kept_open_place_is_captured_from_its_text() {
    let mut res = open_place(
        "{ actor: string; meta: any };",
        vec![finding("meta", "any", "declared")],
    );
    let adopted = adopt(&mut res, &[]).adopted;
    let infer_anchor = |alias: &str| CaptureAnchor::Infer {
        alias: alias.to_string(),
        source_file: "audit/src/routes.ts".to_string(),
        anchor_origin: AnchorOrigin::DeterministicInfer,
        span_start: Some(10),
        span_end: Some(20),
        line_number: Some(3),
        expression_text: None,
        param_name: None,
        result: None,
        infer_kind: Some(InferKind::Expression),
        handler_lines: None,
    };
    let mut anchors = vec![infer_anchor("P_audit"), infer_anchor("C_audit")];
    capture_open_places(&mut anchors, &adopted, &res.inferred_types);
    let CaptureAnchor::Literal { type_text, .. } = &anchors[0] else {
        panic!("the kept side is captured from its text: {:?}", anchors[0]);
    };
    assert_eq!(type_text, "{ actor: string; meta: any }");
    assert!(
        matches!(anchors[1], CaptureAnchor::Infer { .. }),
        "a side no place was adopted for keeps its anchor"
    );
    // A side read at no model place is not touched.
    let mut anchors = vec![infer_anchor("P_audit")];
    capture_open_places(&mut anchors, &BTreeSet::new(), &res.inferred_types);
    assert!(matches!(anchors[0], CaptureAnchor::Infer { .. }));
}
