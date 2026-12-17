//! The apply table (PJ-S2), with invented services: `orders-web` calls
//! `orders-api`'s `POST /widgets`.

use std::collections::{BTreeMap, BTreeSet};

use super::*;
use crate::analyzer::{PairCheckOutcome, PairDirections, type_pair_key};
use crate::cloud_storage::{CloudRepoData, ManifestTypeKind};
use crate::services::type_sidecar::VerdictBucket;

const WEB: &str = "orders-web";
const API: &str = "orders-api";
const FILE: &str = "src/clients/widgets.ts";
/// The model's line: it must never reach a reason, diagnostic or note.
const RAW: &str = "raw text: the handler reads body.name and the call sends title";

fn outcome(line: u32, bucket: VerdictBucket, resolved: bool) -> PairCheckOutcome {
    PairCheckOutcome {
        pair_key: format!("{API}/P~{WEB}/C{line}"),
        pseudo_method: "POST".to_string(),
        identity: "/widgets".to_string(),
        consumer_file: FILE.to_string(),
        consumer_line: line,
        type_kind: ManifestTypeKind::Request,
        bucket,
        gate: None,
        diagnostic: (bucket == VerdictBucket::Incompatible)
            .then(|| "Property 'title' is missing in type 'Widget'".to_string()),
        producer_alias: "P".to_string(),
        consumer_alias: format!("C{line}"),
        producer_service: API.to_string(),
        consumer_service: WEB.to_string(),
        resolved,
        unresolved_reason: (!resolved).then(|| "the consumer type is 'unknown'".to_string()),
        notes: vec!["a note the compiler made".to_string()],
        consumer_reads: if bucket == VerdictBucket::Incompatible {
            vec![line + 1]
        } else {
            Vec::new()
        },
        spec_hash: format!("spec-{line}"),
        judged: true,
        producer_surface_hash: None,
        consumer_surface_hash: None,
        left_to_consumer: false,
        decided_by_pr_diff: false,
        judgement: None,
    }
}

fn unverifiable(line: u32) -> PairCheckOutcome {
    outcome(line, VerdictBucket::Unverifiable, false)
}

fn incompatible(line: u32) -> PairCheckOutcome {
    outcome(line, VerdictBucket::Incompatible, true)
}

/// The packet keys a tree would give: the hash names the call line's code
/// (`code`), the stale key the call's holder.
fn keys(packet: &str, holder: &str) -> PacketKeys {
    PacketKeys {
        packet_sha256: format!("packet-{packet}"),
        stale_key: format!("holder-{holder}"),
        ends: None,
    }
}

fn record(
    o: &PairCheckOutcome,
    k: &PacketKeys,
    answer: PairAnswer,
    fresh: bool,
    held_back: bool,
) -> StoredPairJudgement {
    StoredPairJudgement {
        service: None,
        pair_id: type_pair_key(o),
        call: AnswerCall {
            file: FILE.to_string(),
            line: o.consumer_line,
        },
        packet_sha256: k.packet_sha256.clone(),
        stale_key: k.stale_key.clone(),
        answer,
        reason: RAW.to_string(),
        fresh,
        held_back,
        ends: None,
    }
}

fn answers(records: Vec<StoredPairJudgement>) -> Answers {
    Answers {
        by_service: BTreeMap::from([(WEB.to_string(), records)]),
    }
}

fn checkout() -> BTreeSet<String> {
    BTreeSet::from([WEB.to_string(), API.to_string()])
}

/// Apply with the sources "on disk": each outcome's keys by its line.
fn apply_keys(
    outcomes: &mut [PairCheckOutcome],
    given: &Answers,
    by_line: &BTreeMap<u32, PacketKeys>,
) -> Applied {
    let read = |o: &PairCheckOutcome| {
        by_line
            .get(&o.consumer_line)
            .cloned()
            .ok_or(NotListed::NoRouteSpan)
    };
    apply(
        outcomes,
        given,
        &[],
        SourceAccess::Keys(&read),
        &checkout(),
        &SiblingCheckouts::default(),
    )
}

fn apply_flags(outcomes: &mut [PairCheckOutcome], given: &Answers) -> Applied {
    apply(
        outcomes,
        given,
        &[],
        SourceAccess::StoredFlags,
        &checkout(),
        &SiblingCheckouts::default(),
    )
}

fn effect(o: &PairCheckOutcome) -> Option<Effect> {
    o.judgement.as_ref().map(|j| j.effect)
}

fn sentence(word: &str) -> Option<String> {
    Some(super::super::reason_sentence(word).to_string())
}

/// The brief's first test: an old and a new answer for one part are both
/// kept. The answer whose packet is this scan's applies, the old one is
/// stale and moves nothing, wherever the two sit in the list.
#[test]
fn an_old_and_a_new_answer_for_one_part_are_both_kept() {
    let now = keys("edited", "sendWidget");
    let before = keys("first", "sendWidget");
    for order in [false, true] {
        let mut outcomes = vec![unverifiable(14)];
        let old = record(&outcomes[0], &before, PairAnswer::Compatible, true, false);
        let new = record(&outcomes[0], &now, PairAnswer::Incompatible, false, false);
        let given = if order {
            answers(vec![old.clone(), new.clone()])
        } else {
            answers(vec![new.clone(), old.clone()])
        };
        let applied = apply_keys(&mut outcomes, &given, &BTreeMap::from([(14, now.clone())]));
        assert_eq!(
            outcomes[0].bucket,
            VerdictBucket::Incompatible,
            "order {order}"
        );
        assert_eq!(effect(&outcomes[0]), Some(Effect::Decided));
        // The new one is written fresh; the old one shares its holder and a
        // fresh answer exists for it, so it is dropped.
        let kept = &applied.records[WEB].records;
        assert_eq!(kept.len(), 1);
        assert_eq!(kept[0].packet_sha256, now.packet_sha256);
        assert!(kept[0].fresh);
    }

    // The same pair read by stored flags: the record the writing scan marked
    // fresh applies, the stale one beside it does not.
    let mut outcomes = vec![unverifiable(14)];
    let old = record(&outcomes[0], &before, PairAnswer::Compatible, false, false);
    let new = record(&outcomes[0], &now, PairAnswer::Incompatible, true, false);
    apply_flags(&mut outcomes, &answers(vec![old, new]));
    assert_eq!(outcomes[0].bucket, VerdictBucket::Incompatible);
}

/// Test 1: no answers, nothing moves; the directions and the settle record
/// are byte-identical.
#[test]
fn no_answers_moves_nothing() {
    let base = vec![unverifiable(14), incompatible(20)];
    let mut outcomes = base.clone();
    let applied = apply_keys(&mut outcomes, &Answers::default(), &BTreeMap::new());
    assert!(applied.records.is_empty());
    assert_eq!(format!("{outcomes:?}"), format!("{base:?}"));
    assert!(compiler_views(&outcomes).is_none());

    // Two compiler mismatches on one direction, the first without a
    // diagnostic: the direction's reason is what it was before answers.
    let mut first = incompatible(14);
    first.diagnostic = None;
    let mut second = incompatible(14);
    second.pair_key = format!("{API}/Q~{WEB}/D14");
    let directions = PairDirections::from_outcomes(&[first, second]);
    assert_eq!(
        directions.reasons_for_tests(),
        vec![Some(
            "producer and consumer types are incompatible".to_string()
        )]
    );
    assert!(directions_models(&directions).is_empty());
}

/// Test 2: each fresh row of the apply table.
#[test]
fn each_fresh_row_of_the_apply_table() {
    let k = keys("a", "h");
    let at = BTreeMap::from([(14, k.clone())]);
    let run = |mut o: PairCheckOutcome, answer: PairAnswer| {
        let r = record(&o, &k, answer, false, false);
        let mut list = vec![o.clone()];
        apply_keys(&mut list, &answers(vec![r]), &at);
        o = list.remove(0);
        o
    };

    // unverifiable, fresh COMPATIBLE: decided compatible, unsure.
    let o = run(unverifiable(14), PairAnswer::Compatible);
    assert_eq!(o.bucket, VerdictBucket::Compatible);
    assert!(!o.resolved);
    assert_eq!(o.unresolved_reason, sentence(MODEL_JUDGED));
    assert_eq!(effect(&o), Some(Effect::Decided));

    // compatible and unresolved, fresh INCOMPATIBLE: decided incompatible.
    let o = run(
        outcome(14, VerdictBucket::Compatible, false),
        PairAnswer::Incompatible,
    );
    assert_eq!(o.bucket, VerdictBucket::Incompatible);
    assert!(!o.resolved);
    assert_eq!(o.diagnostic, sentence(MODEL_JUDGED));
    assert_eq!(o.unresolved_reason, sentence(MODEL_JUDGED));
    assert!(o.consumer_reads.is_empty());
    assert_eq!(effect(&o), Some(Effect::Decided));

    // unverifiable, fresh CANNOT_TELL: unchanged, effect none.
    let o = run(unverifiable(14), PairAnswer::CannotTell);
    let mut expected = unverifiable(14);
    expected.judgement = o.judgement.clone();
    assert_eq!(format!("{o:?}"), format!("{expected:?}"));
    assert_eq!(effect(&o), Some(Effect::None));

    // incompatible, fresh INCOMPATIBLE: agreed, the compiler's fact.
    let o = run(incompatible(14), PairAnswer::Incompatible);
    assert_eq!(o.bucket, VerdictBucket::Incompatible);
    assert!(o.resolved);
    assert_eq!(o.unresolved_reason, None);
    assert_eq!(effect(&o), Some(Effect::Agreed));

    // incompatible, fresh COMPATIBLE: held back.
    let o = run(incompatible(14), PairAnswer::Compatible);
    assert_eq!(o.bucket, VerdictBucket::Unverifiable);
    assert!(!o.resolved);
    assert_eq!(o.unresolved_reason, sentence(MODEL_DISAGREES));
    assert_eq!(
        o.diagnostic.as_deref(),
        Some("Property 'title' is missing in type 'Widget'")
    );
    assert!(o.notes.is_empty() && o.consumer_reads.is_empty());
    assert_eq!(effect(&o), Some(Effect::HeldBack));

    // incompatible, fresh CANNOT_TELL: held back, unconfirmed.
    let o = run(incompatible(14), PairAnswer::CannotTell);
    assert_eq!(o.bucket, VerdictBucket::Unverifiable);
    assert_eq!(o.unresolved_reason, sentence(MODEL_UNCONFIRMED));
    assert_eq!(effect(&o), Some(Effect::HeldBack));
}

/// Two fresh answers that disagree count as CANNOT_TELL; an unparsed reply,
/// fresh or stale, moves nothing.
#[test]
fn disagreeing_answers_cannot_tell_and_unparsed_moves_nothing() {
    let k = keys("a", "h");
    let at = BTreeMap::from([(14, k.clone())]);
    let mut list = vec![incompatible(14)];
    let both = answers(vec![
        record(&list[0], &k, PairAnswer::Compatible, false, false),
        record(&list[0], &k, PairAnswer::Incompatible, false, false),
    ]);
    apply_keys(&mut list, &both, &at);
    assert_eq!(list[0].unresolved_reason, sentence(MODEL_UNCONFIRMED));

    for target in [incompatible(14), unverifiable(14)] {
        let mut list = vec![target.clone()];
        let unparsed = answers(vec![record(
            &list[0],
            &k,
            PairAnswer::Unparsed,
            false,
            false,
        )]);
        let applied = apply_keys(&mut list, &unparsed, &at);
        assert_eq!(format!("{list:?}"), format!("{:?}", vec![target]));
        assert_eq!(applied.counts.unparsed, 1);
        // Kept, so the runner does not pay for it again.
        assert_eq!(applied.records[WEB].records.len(), 1);
    }

    // A fresh unparsed reply beside a stale answer that held this mismatch
    // back: the cut reply is no answer, and the stale one is not read, so a
    // real break is not held back for good by a reply that never finished.
    let mut list = vec![incompatible(14)];
    let old = keys("old", "h");
    let given = answers(vec![
        record(&list[0], &k, PairAnswer::Unparsed, false, false),
        record(&list[0], &old, PairAnswer::Compatible, false, true),
    ]);
    apply_keys(&mut list, &given, &at);
    assert_eq!(list[0].bucket, VerdictBucket::Incompatible);
}

/// Test 3: the stale rows.
#[test]
fn a_stale_answer_holds_back_only_what_it_held_back_while_fresh() {
    let now = keys("now", "h");
    let at = BTreeMap::from([(14, now.clone())]);
    let then = keys("then", "h");

    // Held back while fresh, the compiler still finds the mismatch.
    let mut list = vec![incompatible(14)];
    let held = record(&list[0], &then, PairAnswer::Compatible, false, true);
    let applied = apply_keys(&mut list, &answers(vec![held.clone()]), &at);
    assert_eq!(list[0].bucket, VerdictBucket::Unverifiable);
    assert_eq!(list[0].unresolved_reason, sentence(MODEL_READ_STALE));
    assert_eq!(effect(&list[0]), Some(Effect::HeldBack));
    let kept = &applied.records[WEB].records;
    assert!(
        !kept[0].fresh && kept[0].held_back,
        "the stale record keeps its flag"
    );

    // The same stale answer on an unverifiable: no change.
    let mut list = vec![unverifiable(14)];
    apply_keys(&mut list, &answers(vec![held]), &at);
    assert_eq!(format!("{list:?}"), format!("{:?}", vec![unverifiable(14)]));

    // A stale COMPATIBLE given while the compiler said unverifiable
    // (held_back false) leaves a new resolved incompatible standing.
    let mut list = vec![incompatible(14)];
    let given_open = record(&list[0], &then, PairAnswer::Compatible, false, false);
    let applied = apply_keys(&mut list, &answers(vec![given_open]), &at);
    assert_eq!(list[0].bucket, VerdictBucket::Incompatible);
    assert!(list[0].resolved);
    assert!(list[0].judgement.is_none());
    assert_eq!(applied.counts.stale_unused, 1);
}

/// Two calls to one operation in one holder share a stale key and differ by
/// their packet. One call's fresh answer that holds its mismatch back is not
/// a stale answer for the other.
#[test]
fn a_fresh_answer_for_one_call_is_not_stale_for_its_sibling() {
    let a = keys("call-a", "h");
    let b = keys("call-b", "h");
    let at = BTreeMap::from([(14, a.clone()), (18, b.clone())]);
    let mut list = vec![incompatible(14), incompatible(18)];
    let given = answers(vec![record(
        &list[1],
        &b,
        PairAnswer::Compatible,
        true,
        true,
    )]);
    let applied = apply_keys(&mut list, &given, &at);
    assert_eq!(list[0].bucket, VerdictBucket::Incompatible, "call A stands");
    assert!(list[0].judgement.is_none());
    assert_eq!(
        list[1].bucket,
        VerdictBucket::Unverifiable,
        "call B is held back"
    );
    let kept = &applied.records[WEB].records;
    assert_eq!(kept.len(), 1);
    assert!(kept[0].fresh && kept[0].held_back);
}

/// Test 4: the model's line reaches only the judgement and the published
/// `model` object, and the type queue reads the compiler's sides.
#[test]
fn the_model_line_rides_only_the_model_object() {
    let k = keys("a", "h");
    let at = BTreeMap::from([(14, k.clone())]);
    let mut list = vec![unverifiable(14), incompatible(20)];
    let given = answers(vec![
        record(&list[0], &k, PairAnswer::Incompatible, false, false),
        record(
            &list[1],
            &keys("b", "g"),
            PairAnswer::Compatible,
            false,
            false,
        ),
    ]);
    apply_keys(
        &mut list,
        &given,
        &BTreeMap::from([(14, k), (20, keys("b", "g"))]),
    );
    let _ = at;
    for o in &list {
        let shown = format!(
            "{:?}{:?}{:?}{:?}",
            o.diagnostic, o.unresolved_reason, o.notes, o.gate
        );
        assert!(!shown.contains("raw text"), "{shown}");
    }
    assert!(
        list[0]
            .judgement
            .as_ref()
            .unwrap()
            .reason
            .contains("raw text")
    );
    let directions = PairDirections::from_outcomes(&list);
    let models: Vec<_> = directions_models(&directions);
    assert!(models.iter().all(|m| m.reason.contains("raw text")));
    assert_eq!(models.len(), 2);

    // The type queue lists the same sides with and without answers.
    let without = vec![unverifiable(14), incompatible(20)];
    let queue = |outcomes: &[PairCheckOutcome]| {
        let views = compiler_views(outcomes);
        let outcomes = views.as_deref().unwrap_or(outcomes);
        format!("{outcomes:?}")
    };
    assert_eq!(queue(&list), queue(&without));
}

fn directions_models(directions: &PairDirections) -> Vec<ModelVerdict> {
    directions.models_for_tests()
}

/// Test 5 (settle): the stored record is the compiler's view, so a pull
/// request run that settles from it and applies the answers again gives
/// main's published outcome while fresh, and reverts once the holder moves.
#[test]
fn the_settle_store_keeps_the_compiler_verdict() {
    let k = keys("a", "h");
    let at = BTreeMap::from([(14, k.clone())]);
    let blob = |outcomes: &[PairCheckOutcome]| {
        let mut payloads = vec![payload(WEB), payload(API)];
        crate::cloud_storage::attach_pair_outcomes(&mut payloads, outcomes, "c", None);
        serde_json::to_string(&payloads[0].pair_outcomes).unwrap()
    };
    let plain = vec![unverifiable(14)];
    let mut judged = plain.clone();
    let given = answers(vec![record(
        &judged[0],
        &k,
        PairAnswer::Compatible,
        false,
        false,
    )]);
    apply_keys(&mut judged, &given, &at);
    assert_eq!(judged[0].bucket, VerdictBucket::Compatible);
    assert_eq!(blob(&judged), blob(&plain));

    // A PR run settles main's stored (compiler) outcome and applies again.
    let mut settled = plain.clone();
    apply_keys(&mut settled, &given, &at);
    assert_eq!(format!("{settled:?}"), format!("{judged:?}"));

    // The consumer's holder edited, the spec unchanged: back to unverifiable.
    let mut edited = plain.clone();
    apply_keys(&mut edited, &given, &BTreeMap::from([(14, keys("b", "h"))]));
    assert_eq!(edited[0].bucket, VerdictBucket::Unverifiable);
    assert!(edited[0].judgement.is_none());

    // And for a mismatch the answer held back while fresh, it stays held.
    let mut mismatch = vec![incompatible(14)];
    let held = answers(vec![record(
        &mismatch[0],
        &k,
        PairAnswer::Compatible,
        false,
        false,
    )]);
    let written = apply_keys(&mut mismatch, &held, &at);
    let mut edited = vec![incompatible(14)];
    apply_keys(
        &mut edited,
        &answers(written.records[WEB].records.clone()),
        &BTreeMap::from([(14, keys("b", "h"))]),
    );
    assert_eq!(edited[0].unresolved_reason, sentence(MODEL_READ_STALE));
}

/// Tests 7 and 8: stored flags read no source, and give the head's published
/// outcome for an unchanged pair when the records are the ones the head's
/// run wrote (restamped to its call).
#[test]
fn stored_flags_give_the_published_outcome_of_the_writing_run() {
    let k = keys("a", "h");
    let at = BTreeMap::from([(14, k.clone()), (20, keys("b", "g"))]);
    let base = vec![unverifiable(14), incompatible(20)];
    let mut head = base.clone();
    // The runner's records carry scan 1's call lines; the code then moved.
    let mut first = record(&head[0], &k, PairAnswer::Incompatible, false, false);
    first.call.line = 9;
    let mut second = record(
        &head[1],
        &keys("b", "g"),
        PairAnswer::Compatible,
        false,
        false,
    );
    second.call.line = 3;
    let written = apply_keys(&mut head, &answers(vec![first, second]), &at);

    let mut main_side = base.clone();
    apply_flags(
        &mut main_side,
        &answers(written.records[WEB].records.clone()),
    );
    assert_eq!(format!("{main_side:?}"), format!("{head:?}"));
}

/// Test 9: a carried consumer whose records changed is written.
#[test]
fn a_carried_consumer_whose_records_changed_is_written() {
    let stored = payload(WEB);
    let mut changed = stored.clone();
    assert!(!crate::change_scope::join_fields_changed(&changed, &stored));
    let o = unverifiable(14);
    changed.pair_judgements = Some(vec![record(
        &o,
        &keys("a", "h"),
        PairAnswer::CannotTell,
        true,
        false,
    )]);
    assert!(crate::change_scope::join_fields_changed(&changed, &stored));
}

/// Test 10: lenient reads.
#[test]
fn blobs_read_leniently() {
    let mut blob = serde_json::to_value(payload(WEB)).unwrap();
    let old: CloudRepoData = serde_json::from_value(blob.clone()).unwrap();
    assert_eq!(old.pair_judgements, None);
    assert!(
        !serde_json::to_string(&old)
            .unwrap()
            .contains("pair_judgements")
    );

    let o = unverifiable(14);
    let good = serde_json::to_value(record(
        &o,
        &keys("a", "h"),
        PairAnswer::Compatible,
        true,
        false,
    ))
    .unwrap();
    let mut later = good.clone();
    later["answer"] = serde_json::json!("a_later_answer");
    blob["pair_judgements"] = serde_json::json!([good, later]);
    let read: CloudRepoData = serde_json::from_value(blob).unwrap();
    assert_eq!(read.pair_judgements.unwrap().len(), 1);

    let direction: crate::cloud_storage::DirectionVerdict = serde_json::from_value(
        serde_json::json!({"verdict": "compatible", "resolved": false,
            "model": {"answer": "compatible", "effect": "a_later_effect", "reason": "x"}}),
    )
    .unwrap();
    assert_eq!(direction.model, None);
}

/// Test 11: at most 2,000 records a service, the rest counted; at most two
/// stale records for a holder with no fresh one.
#[test]
fn caps() {
    let o = unverifiable(14);
    let many: Vec<StoredPairJudgement> = (0..2_003)
        .map(|i| {
            let mut r = record(
                &o,
                &keys(&i.to_string(), &i.to_string()),
                PairAnswer::CannotTell,
                false,
                false,
            );
            r.fresh = true;
            r
        })
        .collect();
    let kept = prune(many);
    assert_eq!(kept.records.len(), MAX_PER_SERVICE);
    assert_eq!(kept.not_listed, 3);

    let stale: Vec<StoredPairJudgement> = (0..4)
        .map(|i| {
            record(
                &o,
                &keys(&i.to_string(), "h"),
                PairAnswer::CannotTell,
                false,
                false,
            )
        })
        .collect();
    assert_eq!(prune(stale).records.len(), 2);
}

/// Test 12: an outcome of how the run went, a held-back same-service pair and
/// a pair with no body at either end are never touched.
#[test]
fn outcomes_no_answer_may_touch() {
    let k = keys("a", "h");
    let at = BTreeMap::from([(14, k.clone())]);
    let mut not_judged = incompatible(14);
    not_judged.judged = false;
    let mut same_service = unverifiable(14);
    same_service.gate = Some("same_service".to_string());
    let mut no_body = outcome(14, VerdictBucket::Compatible, true);
    no_body.notes = vec![super::super::NO_BODY_EITHER_SIDE_NOTE.to_string()];
    for target in [not_judged, same_service, no_body] {
        let mut list = vec![target.clone()];
        let given = answers(vec![record(
            &list[0],
            &k,
            PairAnswer::Incompatible,
            false,
            false,
        )]);
        apply_keys(&mut list, &given, &at);
        assert_eq!(format!("{list:?}"), format!("{:?}", vec![target]));
    }
}

/// A compiler mismatch beside a model-decided sibling on one direction is
/// stated as the compiler's: no `model`, the compiler's diagnostic.
#[test]
fn a_compiler_mismatch_folds_over_a_decided_sibling() {
    let k = keys("a", "h");
    let mut list = vec![unverifiable(14)];
    let given = answers(vec![record(
        &list[0],
        &k,
        PairAnswer::Incompatible,
        false,
        false,
    )]);
    apply_keys(&mut list, &given, &BTreeMap::from([(14, k)]));
    assert_eq!(effect(&list[0]), Some(Effect::Decided));
    // Alone, the direction states the model's answer.
    assert_eq!(
        directions_models(&PairDirections::from_outcomes(&list)).len(),
        1
    );
    // A second manifest pair at the same call that the compiler found
    // incompatible: the direction is the compiler's.
    let mut fact = incompatible(14);
    fact.pair_key = format!("{API}/Q~{WEB}/D14");
    fact.producer_alias = "Q".to_string();
    list.push(fact);
    let directions = PairDirections::from_outcomes(&list);
    assert!(directions_models(&directions).is_empty());
    let reasons = directions.reasons_for_tests();
    assert_eq!(
        reasons,
        vec![Some(
            "Property 'title' is missing in type 'Widget'".to_string()
        )]
    );
}

fn payload(service: &str) -> CloudRepoData {
    serde_json::from_value(serde_json::json!({
        "repo_name": "shop", "service_name": service, "endpoints": [],
        "calls": [], "mounts": [], "apps": {}, "imported_handlers": [],
        "function_definitions": {}, "config_json": null, "package_json": null,
        "packages": null, "last_updated": "2026-12-16T00:00:00Z",
        "commit_hash": "abc"
    }))
    .expect("a minimal blob reads")
}

/// An agreed mismatch beside a model-decided one on one direction is stated
/// as agreed, never decided.
#[test]
fn an_agreed_mismatch_beside_a_decided_one_states_agreed() {
    let open = keys("a", "h");
    let fact = keys("b", "h");
    let mut decided = unverifiable(14);
    let mut agreed = incompatible(14);
    agreed.pair_key = format!("{API}/Q~{WEB}/D14");
    agreed.consumer_alias = "D14".to_string();
    let given = answers(vec![
        record(&decided, &open, PairAnswer::Incompatible, false, false),
        record(&agreed, &fact, PairAnswer::Incompatible, false, false),
    ]);
    let read = |o: &PairCheckOutcome| {
        Ok(if o.consumer_alias == "D14" {
            fact.clone()
        } else {
            open.clone()
        })
    };
    let mut list = vec![decided.clone(), agreed.clone()];
    apply(
        &mut list,
        &given,
        &[],
        SourceAccess::Keys(&read),
        &checkout(),
        &SiblingCheckouts::default(),
    );
    decided = list[0].clone();
    agreed = list[1].clone();
    assert_eq!(effect(&decided), Some(Effect::Decided));
    assert_eq!(effect(&agreed), Some(Effect::Agreed));
    let models = directions_models(&PairDirections::from_outcomes(&[decided, agreed]));
    assert_eq!(models.len(), 1);
    assert_eq!(models[0].effect, Effect::Agreed);
}

fn empty_dir() -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "pj-s2-{}-{:?}",
        std::process::id(),
        std::thread::current().id()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// Two calls to one operation in one holder share a stale key: a stale
/// hold-back cannot be told to belong to either, so it applies to neither,
/// and is written so that stored flags read the same as the head.
#[test]
fn a_stale_record_is_written_at_every_call_it_reached() {
    let then = keys("then", "h");
    let at = BTreeMap::from([(14, keys("a2", "h")), (18, keys("b2", "h"))]);
    let base = vec![incompatible(14), incompatible(18)];
    let mut head = base.clone();
    let held = record(&head[0], &then, PairAnswer::Compatible, false, true);
    let written = apply_keys(&mut head, &answers(vec![held]), &at);
    assert_eq!(format!("{head:?}"), format!("{base:?}"));
    let kept = &written.records[WEB].records;
    assert_eq!(kept.len(), 2);
    assert!(kept.iter().all(|r| !r.fresh && !r.held_back));

    let mut main_side = base;
    apply_flags(&mut main_side, &answers(kept.clone()));
    assert_eq!(format!("{main_side:?}"), format!("{head:?}"));
}

/// A stale hold-back applies only where one current call carries its stale
/// key: with two, a new compiler-found mismatch at either stays published.
#[test]
fn a_stale_hold_back_applies_to_one_call_only() {
    let then = keys("then", "h");
    // (a) two calls share the key.
    let at = BTreeMap::from([(14, keys("a2", "h")), (18, keys("b2", "h"))]);
    let mut list = vec![incompatible(14), incompatible(18)];
    let held = record(&list[0], &then, PairAnswer::Compatible, false, true);
    apply_keys(&mut list, &answers(vec![held.clone()]), &at);
    for o in &list {
        assert_eq!(o.bucket, VerdictBucket::Incompatible);
        assert!(o.resolved);
        assert!(o.judgement.is_none());
    }
    // (b) one call carries it.
    let at = BTreeMap::from([(14, keys("a2", "h"))]);
    let mut list = vec![incompatible(14)];
    apply_keys(&mut list, &answers(vec![held]), &at);
    assert_eq!(list[0].unresolved_reason, sentence(MODEL_READ_STALE));
}

/// A record bound by its stored flags (this run holds no packet for it) is
/// written as it came in.
#[test]
fn a_record_read_by_stored_flags_keeps_its_flags_in_a_disk_run() {
    let mut list = vec![unverifiable(14)];
    let kept = record(
        &list[0],
        &keys("a", "h"),
        PairAnswer::Compatible,
        true,
        true,
    );
    let only_web = BTreeSet::from([WEB.to_string()]);
    let dir = empty_dir();
    let applied = apply(
        &mut list,
        &answers(vec![kept.clone()]),
        &[],
        SourceAccess::Disk(&dir),
        &only_web,
        &SiblingCheckouts::default(),
    );
    let out = &applied.records[WEB].records;
    assert_eq!(out.len(), 1);
    assert!(out[0].fresh && out[0].held_back);
    assert_eq!(out[0], kept);
}

/// The checkout is walked only when an answer names an outcome.
#[test]
fn the_checkout_is_not_walked_when_no_answer_names_an_outcome() {
    let dir = empty_dir();
    let builds = || SPANNER_BUILDS.with(std::cell::Cell::get);
    let before = builds();
    // Answers for a pair no outcome has.
    let other = unverifiable(14);
    let mut stranger = record(&other, &keys("a", "h"), PairAnswer::Compatible, true, false);
    stranger.pair_id = "some-other-pair".to_string();
    let mut list = vec![unverifiable(14)];
    apply(
        &mut list,
        &answers(vec![stranger]),
        &[],
        SourceAccess::Disk(&dir),
        &checkout(),
        &SiblingCheckouts::default(),
    );
    // A file with the key and no answers.
    let mut list = vec![unverifiable(14)];
    apply(
        &mut list,
        &answers(Vec::new()),
        &[],
        SourceAccess::Disk(&dir),
        &checkout(),
        &SiblingCheckouts::default(),
    );
    assert_eq!(builds(), before);
    // An answer for an outcome builds it, once.
    let mut list = vec![unverifiable(14), unverifiable(18)];
    let named = record(
        &list[0],
        &keys("a", "h"),
        PairAnswer::Compatible,
        true,
        false,
    );
    apply(
        &mut list,
        &answers(vec![named]),
        &[],
        SourceAccess::Disk(&dir),
        &checkout(),
        &SiblingCheckouts::default(),
    );
    assert_eq!(builds(), before + 1);
}

/// The answers file speaks for the services of this checkout: a service it
/// gives none keeps none; without the key, or for a peer, the blob's answers
/// apply; a record of another service is not read as this one's.
#[test]
fn the_answers_file_speaks_for_this_checkout() {
    let o = unverifiable(14);
    let kept = record(&o, &keys("a", "h"), PairAnswer::Compatible, true, false);
    let mut web = payload(WEB);
    web.pair_judgements = Some(vec![kept.clone()]);
    let mut peer = payload("orders-peer");
    peer.pair_judgements = Some(vec![kept.clone()]);
    let repos = vec![web, peer];
    let here = BTreeSet::from([WEB.to_string()]);

    // No file: every blob's answers.
    let read = input_from(None, &repos, &here);
    assert_eq!(read.by_service.len(), 2);

    // A file with the key and none for this service: it keeps none; the
    // peer keeps its own.
    let read = input_from(Some(Vec::new()), &repos, &here);
    assert_eq!(read.by_service[WEB], Vec::new());
    assert_eq!(read.by_service["orders-peer"].len(), 1);

    // A file record names its service; one for a peer is not read.
    let mut ours = kept.clone();
    ours.service = Some(WEB.to_string());
    ours.answer = PairAnswer::Incompatible;
    let mut theirs = kept.clone();
    theirs.service = Some("orders-peer".to_string());
    let read = input_from(Some(vec![ours, theirs]), &repos, &here);
    assert_eq!(read.by_service[WEB].len(), 1);
    assert_eq!(read.by_service[WEB][0].answer, PairAnswer::Incompatible);
    assert_eq!(read.by_service[WEB][0].service, None);
    assert_eq!(read.by_service["orders-peer"], vec![kept]);

    // And the apply writes the empty list, which clears the blob's records.
    let mut list = vec![unverifiable(14)];
    let applied = apply_keys(
        &mut list,
        &input_from(Some(Vec::new()), &repos, &here),
        &BTreeMap::new(),
    );
    let mut payloads = vec![repos[0].clone()];
    attach(&mut payloads, &applied.records);
    assert_eq!(payloads[0].pair_judgements, None);
}

/// A file with the key and `[]` wipes the stored answers of an in-checkout
/// service, with nothing to hash: no file reader is built, the written blob
/// holds no answers and no direction carries a model verdict.
#[test]
fn an_empty_answers_file_wipes_stored_answers_without_walking_the_checkout() {
    let o = unverifiable(14);
    let prior = record(&o, &keys("a", "h"), PairAnswer::Compatible, true, false);
    let mut web = payload(WEB);
    web.pair_judgements = Some(vec![prior]);
    let repos = vec![web];
    let here = BTreeSet::from([WEB.to_string()]);
    let dir = empty_dir();
    let before = SPANNER_BUILDS.with(std::cell::Cell::get);

    let given = input_from(Some(Vec::new()), &repos, &here);
    let mut list = vec![unverifiable(14)];
    let refs: Vec<&CloudRepoData> = repos.iter().collect();
    let applied = apply(
        &mut list,
        &given,
        &refs,
        SourceAccess::Disk(&dir),
        &here,
        &SiblingCheckouts::default(),
    );
    let mut payloads = repos.clone();
    attach(&mut payloads, &applied.records);

    assert_eq!(payloads[0].pair_judgements, None);
    assert!(list[0].judgement.is_none());
    assert!(directions_models(&PairDirections::from_outcomes(&list)).is_empty());
    assert_eq!(SPANNER_BUILDS.with(std::cell::Cell::get), before);
}
