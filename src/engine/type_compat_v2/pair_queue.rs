//! The pair queue: every pair part the compiler left "can't verify" or
//! "incompatible", with the source spans a model reads to judge it (pair
//! judge, ticket PJ-S1). It replaces the wire queue.
//!
//! The scan lists the parts and the spans ([`super::pair_packet`]); it writes
//! no packet text. The runner reads the files, builds the packet and asks. The
//! queue goes only in the run's question-queue file, beside `type_queue` and
//! `claim_queue`; nothing here is on a blob and nothing moves a verdict.
//!
//! Listed: a judged outcome whose bucket is `incompatible` or `unverifiable`,
//! or `compatible` with `resolved == false` (the index tells agents such a
//! direction establishes nothing, so it reads as unverifiable), with both
//! ends in this checkout. Never listed: an outcome that came from how the run
//! went, and a mismatch the scanner holds back on purpose (same-service, or
//! abstained for want of time). Each is counted.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::Path;

use serde::{Deserialize, Serialize};

use super::pair_packet::{self, NotListed, PacketSpan};
use super::type_queue::service_id;
use crate::analyzer::PairCheckOutcome;
use crate::cloud_storage::CloudRepoData;
use crate::services::type_sidecar::VerdictBucket;

/// At most this many entries per service.
pub(crate) const MAX_PER_SERVICE: usize = 3_000;

/// A compiler reason is cut to this many characters.
const MAX_REASON_CHARS: usize = 300;

const QUEUE_OUT_VERSION: &str = "carrick.question-queue/1";

/// The queue file's key.
const QUEUE_KEY: &str = "pair_queue";

/// The part's own place, as the call is.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub(crate) struct PairCall {
    pub file: String,
    pub line: u32,
}

/// The pair, in the words the answers key by.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub(crate) struct PairIdentity {
    pub producer_service: String,
    pub operation: String,
    pub consumer_service: String,
    pub consumer_file: String,
    /// `request` or `response`.
    pub part: String,
}

/// What the compiler said about the part.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub(crate) struct CompilerRead {
    pub bucket: String,
    pub resolved: bool,
    pub reason: String,
}

/// One listed pair part (contract F-Q).
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub(crate) struct PairQueueEntry {
    pub service: String,
    pub pair_id: String,
    pub pair: PairIdentity,
    pub call: PairCall,
    pub compiler: CompilerRead,
    pub spans: Vec<PacketSpan>,
    pub packet_sha256: String,
    pub stale_key: String,
    /// 2 for a compiler `incompatible` (a false break shown), else 1.
    pub priority: u8,
    /// Listed parts on the same operation and part.
    pub waiting: u32,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct ServicePairQueue {
    pub entries: Vec<PairQueueEntry>,
    pub not_listed: u32,
}

#[derive(Debug, Default)]
pub(crate) struct PairQueues {
    pub by_service: BTreeMap<String, ServicePairQueue>,
    /// Listed parts by protocol word.
    pub by_protocol: BTreeMap<String, usize>,
    pub other_checkout: usize,
    /// Listed parts whose other end was read in a sibling checkout.
    pub in_sibling: usize,
    pub not_judged: usize,
    pub held_by_gate: usize,
    pub no_route_span: usize,
    pub unreadable: usize,
    /// The most characters any listed packet's spans hold, before any cut.
    pub largest_pre_cut: usize,
}

/// The bucket word and priority a part is listed under, or `None` when the
/// compiler's answer stands on its own.
fn listed_bucket(outcome: &PairCheckOutcome) -> Option<(&'static str, u8)> {
    match outcome.bucket {
        VerdictBucket::Incompatible => Some(("incompatible", 2)),
        // A gate that caught the `any` is published as unverifiable too.
        VerdictBucket::Unverifiable | VerdictBucket::GateCaughtBakedAny => {
            Some(("unverifiable", 1))
        }
        // A producer wider than the call needs is published compatible.
        VerdictBucket::Compatible | VerdictBucket::ProducerWider if !outcome.resolved => {
            Some(("unverifiable", 1))
        }
        VerdictBucket::Compatible | VerdictBucket::ProducerWider => None,
    }
}

/// Gates that hold a mismatch back on purpose or for want of time: the pair
/// is not for a model. A mismatch abstained for an unstated mode is not here:
/// reading which case the call gets is what the model is asked.
fn held_by_gate(outcome: &PairCheckOutcome) -> bool {
    matches!(
        outcome.gate.as_deref(),
        Some(
            super::SAME_SERVICE_GATE
                | super::UNWIDENED_OUT_OF_BUDGET_GATE
                | super::CONSUMER_UNWIDENED_OUT_OF_BUDGET_GATE
        )
    )
}

/// The operation as the manifest names it (`http|POST|/widgets`), or as
/// `rpc|POST|/widgets.create` for a call that names a router procedure.
fn operation_of(outcome: &PairCheckOutcome, consumer: &CloudRepoData) -> String {
    consumer
        .type_manifest
        .iter()
        .flatten()
        .find(|e| e.type_alias == outcome.consumer_alias)
        .map(|e| e.key.canonical())
        .unwrap_or_else(|| match outcome.pseudo_method.as_str() {
            "SOCKET" => format!("socket|{}", outcome.identity),
            "GRAPHQL" => format!("graphql|{}", outcome.identity),
            "PUBSUB" => format!("pubsub|{}", outcome.identity),
            // A call that names a router procedure publishes no manifest
            // entry; its pair carries the alias the procedure arm gave it.
            method if names_procedure(outcome, consumer) => {
                format!("rpc|{method}|{}", outcome.identity)
            }
            method => format!("http|{method}|{}", outcome.identity),
        })
}

/// Whether the part's call names a router procedure: one of the consumer's
/// procedure calls carries the alias the pair was built with.
fn names_procedure(outcome: &PairCheckOutcome, consumer: &CloudRepoData) -> bool {
    consumer.calls.iter().any(|call| {
        call.procedure.is_some()
            && super::procedure_call_alias(call, ".").as_deref()
                == Some(outcome.consumer_alias.as_str())
    })
}

fn cut_chars(text: &str) -> String {
    text.chars().take(MAX_REASON_CHARS).collect()
}

/// Build every analysed service's pair queue from the judge's final outcomes.
/// `in_checkout` names the services whose source is under `repo_root`. A
/// part whose call is here and whose other end is in a sibling checkout
/// (`siblings`, at the end's indexed commit; its blob is in `analysed`) is
/// listed with that end read there. Any other part with an end elsewhere is
/// counted and not listed.
pub(crate) fn build(
    outcomes: &[PairCheckOutcome],
    analysed: &[&CloudRepoData],
    in_checkout: &BTreeSet<String>,
    repo_root: &Path,
    siblings: &pair_packet::SiblingCheckouts,
) -> PairQueues {
    // Listed by the compiler's verdict, never a model's (D9).
    let views = super::pair_judge::compiler_views(outcomes);
    let outcomes = views.as_deref().unwrap_or(outcomes);
    let mut queues = PairQueues::default();
    let mut spanner = pair_packet::Spanner::with_siblings(analysed, repo_root, siblings);
    let repo_of = |service: &str| analysed.iter().copied().find(|r| service_id(r) == service);
    let mut listed: BTreeMap<String, Vec<PairQueueEntry>> = BTreeMap::new();
    for outcome in outcomes {
        let Some((bucket, priority)) = listed_bucket(outcome) else {
            continue;
        };
        if !outcome.judged {
            queues.not_judged += 1;
            continue;
        }
        if held_by_gate(outcome) {
            queues.held_by_gate += 1;
            continue;
        }
        let in_sibling = !in_checkout.contains(&outcome.producer_service)
            && match (
                repo_of(&outcome.consumer_service),
                repo_of(&outcome.producer_service),
            ) {
                (Some(consumer), Some(producer)) => {
                    producer.repo_name != consumer.repo_name && siblings.of(producer).is_some()
                }
                _ => false,
            };
        if !(in_checkout.contains(&outcome.producer_service) || in_sibling)
            || !in_checkout.contains(&outcome.consumer_service)
        {
            queues.other_checkout += 1;
            continue;
        }
        let spans = match spanner.spans_of(outcome) {
            Ok(spans) => spans,
            Err(NotListed::OtherCheckout) => {
                queues.other_checkout += 1;
                continue;
            }
            Err(NotListed::NoRouteSpan) => {
                queues.no_route_span += 1;
                continue;
            }
            Err(NotListed::Unreadable) => {
                queues.unreadable += 1;
                continue;
            }
        };
        let Some(consumer) = analysed
            .iter()
            .find(|repo| service_id(repo) == outcome.consumer_service)
        else {
            queues.other_checkout += 1;
            continue;
        };
        queues.largest_pre_cut = queues.largest_pre_cut.max(spans.pre_cut_chars);
        if in_sibling {
            queues.in_sibling += 1;
        }
        let reason = outcome
            .unresolved_reason
            .as_deref()
            .filter(|r| !r.is_empty())
            .or(outcome.diagnostic.as_deref())
            .unwrap_or_default();
        let call_file = spans
            .spans
            .first()
            .map(|s| s.file.clone())
            .unwrap_or_default();
        listed
            .entry(outcome.consumer_service.clone())
            .or_default()
            .push(PairQueueEntry {
                service: outcome.consumer_service.clone(),
                pair_id: spans.pair_id.clone(),
                pair: PairIdentity {
                    producer_service: outcome.producer_service.clone(),
                    operation: operation_of(outcome, consumer),
                    consumer_service: outcome.consumer_service.clone(),
                    consumer_file: call_file.clone(),
                    part: spans.part.clone(),
                },
                call: PairCall {
                    file: call_file,
                    line: outcome.consumer_line,
                },
                compiler: CompilerRead {
                    bucket: bucket.to_string(),
                    resolved: outcome.resolved,
                    reason: cut_chars(reason),
                },
                packet_sha256: pair_packet::packet_sha256(&spans),
                stale_key: pair_packet::stale_key(&spans),
                spans: spans.spans,
                priority,
                waiting: 0,
            });
    }
    let mut waiting: HashMap<(String, String), u32> = HashMap::new();
    for entry in listed.values().flatten() {
        *waiting
            .entry((entry.pair.operation.clone(), entry.pair.part.clone()))
            .or_default() += 1;
    }
    for (service, mut entries) in listed {
        for entry in &mut entries {
            entry.waiting = waiting[&(entry.pair.operation.clone(), entry.pair.part.clone())];
            let protocol = entry.pair.operation.split('|').next().unwrap_or("http");
            *queues.by_protocol.entry(protocol.to_string()).or_default() += 1;
        }
        entries.sort_by(|a, b| {
            b.priority
                .cmp(&a.priority)
                .then_with(|| b.waiting.cmp(&a.waiting))
                .then_with(|| a.call.file.cmp(&b.call.file))
                .then_with(|| a.call.line.cmp(&b.call.line))
                .then_with(|| a.pair_id.cmp(&b.pair_id))
        });
        let not_listed = entries.len().saturating_sub(MAX_PER_SERVICE) as u32;
        entries.truncate(MAX_PER_SERVICE);
        queues.by_service.insert(
            service,
            ServicePairQueue {
                entries,
                not_listed,
            },
        );
    }
    queues
}

/// One line for the run's record: counts only.
pub(crate) fn summary_line(queues: &PairQueues) -> String {
    let listed: usize = queues.by_service.values().map(|q| q.entries.len()).sum();
    let not_listed: u32 = queues.by_service.values().map(|q| q.not_listed).sum();
    let protocols = queues
        .by_protocol
        .iter()
        .map(|(protocol, n)| format!("{protocol} {n}"))
        .collect::<Vec<_>>()
        .join(", ");
    let line = format!(
        "pair queue: {listed} part(s) listed in {} service(s) ({protocols}), {} in another \
         checkout, {} not judged, {} held by a gate, {} with no route span, {} unreadable, \
         {not_listed} past the cap, largest packet {} characters before any cut",
        queues.by_service.len(),
        queues.other_checkout,
        queues.not_judged,
        queues.held_by_gate,
        queues.no_route_span,
        queues.unreadable,
        queues.largest_pre_cut
    );
    if queues.in_sibling == 0 {
        return line;
    }
    format!(
        "{line}; {} of the listed read their other end in a sibling checkout",
        queues.in_sibling
    )
}

/// Write the queue into the run's question-queue file, replacing only its own
/// `pair_queue` key.
pub(crate) fn write_queue_out(path: &Path, queues: &PairQueues) -> std::io::Result<()> {
    let mut doc = std::fs::read_to_string(path)
        .ok()
        .and_then(|text| serde_json::from_str::<serde_json::Value>(&text).ok())
        .filter(serde_json::Value::is_object)
        .unwrap_or_else(|| serde_json::json!({}));
    let rows: Vec<serde_json::Value> = queues
        .by_service
        .values()
        .flat_map(|queue| queue.entries.iter())
        .map(|entry| serde_json::to_value(entry).expect("plain struct serialises"))
        .collect();
    doc["version"] = serde_json::Value::String(QUEUE_OUT_VERSION.to_string());
    doc[QUEUE_KEY] = serde_json::Value::Array(rows);
    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(
        path,
        serde_json::to_vec_pretty(&doc).expect("a JSON value serialises"),
    )
}

#[cfg(test)]
mod tests {
    use super::super::type_queue::sha256_hex;
    use super::super::type_queue::tests::{http, manifest_entry, outcome, service};
    use super::*;
    use crate::analyzer::ApiEndpointDetails;
    use crate::mount_graph::{HandlerSpan, MountGraph, ResolvedEndpoint};

    const CLIENT_FILE: &str = "src/clients/widgets.ts";

    /// `sendWidget` is lines 10 to 16 (before any shift); the first call is on
    /// line 14 and a second call to the same operation on line 15.
    fn client(body_note: &str) -> String {
        format!(
            "import {{ http }} from '../lib/http';\n\
import {{ Widget }} from '../types';\n\
import type {{ Gadget }} from '@acme/core';\n\n\n\n\n\n\n\
export function sendWidget(input: Widget, extra?: Gadget) {{\n\
  const widgetId = input.id;\n\
  const note = {body_note};\n\
  log(note);\n\
  return http.post(\"/widgets\", JSON.stringify({{ widgetId }}));\n\
  http.post(\"/widgets\", \"{{}}\");\n\
}}\n"
        )
    }

    /// `HttpClient.post` is lines 22 to 30.
    fn lib() -> String {
        format!(
            "{}export class HttpClient {{\n  post(path: string, body: string) {{\n\
    const url = this.base + path;\n\
    return this.send(url, body);\n\
    // one\n    // two\n    // three\n    // four\n    // five\n  }}\n}}\n",
            "\n".repeat(20)
        )
    }

    const BARREL: &str = "export { Widget } from './widget';\n";
    const WIDGET: &str = "// the widget a client sends\n\n\
export interface Widget {\n\
  id: string;\n\
  size: number;\n\
  label?: string;\n\
}\n";
    const LEGACY_WIDGET: &str = "export interface Widget { legacy: boolean }\n";

    const HANDLER_FILE: &str = "src/handlers/create.ts";
    const HANDLER: &str = "import type { Request, Response } from 'express';\n\
export interface WidgetInput {\n\
  id: string;\n\
  size: number;\n\
}\n\
export function createWidget(req: Request, res: Response) {\n\
  const input = req.body as WidgetInput;\n\
  res.json({ ok: true, id: input.id });\n\
}\n";

    /// A 40-line router that registers the imported handler on line 12.
    fn router() -> String {
        let mut lines: Vec<String> = (1..=40).map(|n| format!("// router line {n}")).collect();
        lines[0] = "import { createWidget } from '../handlers/create';".to_string();
        lines[11] = "router.post('/widgets', createWidget);".to_string();
        lines.join("\n") + "\n"
    }

    fn functions(shift: u32) -> serde_json::Value {
        let post = serde_json::json!({
            "name": "HttpClient.post", "file_path": "src/lib/http.ts",
            "line_number": 22, "call_site_line": 14 + shift
        });
        serde_json::json!({
            "sendWidget": { "name": "sendWidget", "file_path": CLIENT_FILE,
                "node_type": "FunctionDeclaration", "arguments": [], "is_exported": true,
                "line_number": 10 + shift, "end_line": 16 + shift, "calls": [post] },
            "HttpClient.post": { "name": "HttpClient.post", "file_path": "src/lib/http.ts",
                "node_type": "FunctionDeclaration", "arguments": [], "is_exported": false,
                "line_number": 22, "end_line": 30 }
        })
    }

    struct Fixture {
        dir: tempfile::TempDir,
        web: CloudRepoData,
        api: CloudRepoData,
        outcomes: Vec<PairCheckOutcome>,
    }

    fn write(dir: &Path, file: &str, text: &str) {
        let path = dir.join(file);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    fn typed(mut value: serde_json::Value, text: &str) -> serde_json::Value {
        value["expanded_definition"] = serde_json::Value::String(text.to_string());
        value
    }

    fn fixture_shifted(shift: u32) -> Fixture {
        let dir = tempfile::tempdir().unwrap();
        let padded = format!("{}{}", "\n".repeat(shift as usize), client("1"));
        write(dir.path(), CLIENT_FILE, &padded);
        write(dir.path(), "src/lib/http.ts", &lib());
        write(dir.path(), "src/types/index.ts", BARREL);
        write(dir.path(), "src/types/widget.ts", WIDGET);
        write(dir.path(), "src/legacy/widget.ts", LEGACY_WIDGET);
        // A package of the workspace, and a same-named decoy that sorts first.
        write(
            dir.path(),
            "packages/core/package.json",
            r#"{ "name": "@acme/core", "main": "src/index.ts" }"#,
        );
        write(
            dir.path(),
            "packages/core/src/index.ts",
            "export { Gadget } from './gadget';\n",
        );
        write(
            dir.path(),
            "packages/core/src/gadget.ts",
            "export interface Gadget {\n  serial: string;\n}\n",
        );
        write(
            dir.path(),
            "packages/aaa/src/gadget.ts",
            "export interface Gadget { decoy: true }\n",
        );
        write(dir.path(), "src/routes/widgets.ts", &router());
        write(dir.path(), HANDLER_FILE, HANDLER);
        let consumer = typed(
            manifest_entry(
                http("POST", "/widgets"),
                "consumer",
                "request",
                "C_widgets",
                CLIENT_FILE,
                14 + shift,
                serde_json::json!([]),
            ),
            "Widget",
        );
        let producer = typed(
            manifest_entry(
                http("POST", "/widgets"),
                "producer",
                "request",
                "P_widgets",
                "src/routes/widgets.ts",
                12,
                serde_json::json!([]),
            ),
            "WidgetInput",
        );
        let web = service("orders-web", vec![consumer], functions(shift));
        let mut api = service("orders-api", vec![producer], serde_json::json!({}));
        let mut graph = MountGraph::default();
        graph.endpoints.push(ResolvedEndpoint {
            method: "POST".to_string(),
            path: "/widgets".to_string(),
            full_path: "/widgets".to_string(),
            handler: Some("createWidget".to_string()),
            owner: "router".to_string(),
            file_location: "src/routes/widgets.ts:12".to_string(),
            handler_span: Some(HandlerSpan {
                start_line: 6,
                end_line: 9,
            }),
            handler_file: Some(HANDLER_FILE.to_string()),
            ..Default::default()
        });
        api.mount_graph = Some(graph);
        let mut o = outcome(
            ("orders-api", "P_widgets"),
            ("orders-web", "C_widgets"),
            (CLIENT_FILE, 14 + shift),
            "the producer's type is unknown",
        );
        o.identity = "/widgets".to_string();
        Fixture {
            dir,
            web,
            api,
            outcomes: vec![o],
        }
    }

    fn fixture() -> Fixture {
        fixture_shifted(0)
    }

    fn both() -> BTreeSet<String> {
        ["orders-web", "orders-api"].map(String::from).into()
    }

    impl Fixture {
        fn queue(&self, in_checkout: &BTreeSet<String>) -> PairQueues {
            build(
                &self.outcomes,
                &[&self.web, &self.api],
                in_checkout,
                self.dir.path(),
                &pair_packet::SiblingCheckouts::default(),
            )
        }

        fn entries(&self) -> Vec<PairQueueEntry> {
            self.queue(&both())
                .by_service
                .remove("orders-web")
                .map(|q| q.entries)
                .unwrap_or_default()
        }

        fn only(&self) -> PairQueueEntry {
            let mut entries = self.entries();
            assert_eq!(entries.len(), 1, "{entries:#?}");
            entries.remove(0)
        }
    }

    fn lines_text(dir: &Path, file: &str, start: u32, end: u32) -> String {
        std::fs::read_to_string(dir.join(file))
            .unwrap()
            .lines()
            .skip(start as usize - 1)
            .take((end - start + 1) as usize)
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// PJ-S2, on a real tree: an answer to the packet the queue listed
    /// applies while the code it was asked about is unchanged (moved code
    /// included), stops applying once the holder is edited, and a run with
    /// no tree at all (stored flags) publishes what the writing run did.
    #[test]
    fn an_answer_to_the_listed_packet_applies_until_its_holder_changes() {
        use super::super::pair_judge::{
            self, AnswerCall, Answers, PairAnswer, SourceAccess, StoredPairJudgement,
        };
        let entry = fixture().only();
        let answers = Answers {
            by_service: [(
                "orders-web".to_string(),
                vec![StoredPairJudgement {
                    service: None,
                    pair_id: entry.pair_id.clone(),
                    call: AnswerCall {
                        file: entry.call.file.clone(),
                        line: entry.call.line,
                    },
                    packet_sha256: entry.packet_sha256.clone(),
                    stale_key: entry.stale_key.clone(),
                    answer: PairAnswer::Compatible,
                    reason: "the call sends what the handler reads".to_string(),
                    fresh: false,
                    held_back: false,
                    ends: None,
                    read: None,
                }],
            )]
            .into(),
        };
        let on_disk = |f: &Fixture| {
            let mut outcomes = f.outcomes.clone();
            let applied = pair_judge::apply(
                &mut outcomes,
                &answers,
                &[&f.web, &f.api],
                SourceAccess::Disk(f.dir.path()),
                &both(),
                &pair_packet::SiblingCheckouts::default(),
            );
            (outcomes, applied)
        };

        let head = fixture();
        let (published, written) = on_disk(&head);
        assert_eq!(published[0].bucket, VerdictBucket::Compatible);
        assert!(!published[0].resolved);

        let moved = fixture_shifted(5);
        assert_eq!(on_disk(&moved).0[0].bucket, VerdictBucket::Compatible);

        let edited = fixture();
        write(edited.dir.path(), CLIENT_FILE, &client("2"));
        let (outcomes, _) = on_disk(&edited);
        assert_eq!(outcomes[0].bucket, VerdictBucket::Unverifiable);
        assert!(outcomes[0].judgement.is_none());

        // The tree deleted: the records the head wrote, by stored flags.
        let Fixture {
            dir,
            web,
            api,
            outcomes,
        } = head;
        drop(dir);
        let mut main_side = outcomes;
        pair_judge::apply(
            &mut main_side,
            &Answers {
                by_service: [(
                    "orders-web".to_string(),
                    written.records["orders-web"].records.clone(),
                )]
                .into(),
            },
            &[&web, &api],
            SourceAccess::StoredFlags,
            &both(),
            &pair_packet::SiblingCheckouts::default(),
        );
        assert_eq!(format!("{main_side:?}"), format!("{published:?}"));
    }

    const API_REPO: &str = "widgets-api";
    const API_COMMIT: &str = "1111111111111111111111111111111111111111";

    /// The fixture split over two repositories: the call in this checkout,
    /// the router and its handler in a sibling checkout at the producer
    /// blob's commit.
    struct TwoRepos {
        f: Fixture,
        api_dir: tempfile::TempDir,
        siblings: pair_packet::SiblingCheckouts,
    }

    fn two_repos_at(commit: &str) -> TwoRepos {
        let mut f = fixture();
        let api_dir = tempfile::tempdir().unwrap();
        for file in ["src/routes/widgets.ts", HANDLER_FILE] {
            let text = std::fs::read_to_string(f.dir.path().join(file)).unwrap();
            write(api_dir.path(), file, &text);
            std::fs::remove_file(f.dir.path().join(file)).unwrap();
        }
        f.api.repo_name = API_REPO.to_string();
        f.api.commit_hash = API_COMMIT.to_string();
        let siblings = pair_packet::SiblingCheckouts::new(vec![pair_packet::SiblingCheckout {
            repo_name: API_REPO.to_string(),
            commit: commit.to_string(),
            path: api_dir.path().to_path_buf(),
        }]);
        TwoRepos {
            f,
            api_dir,
            siblings,
        }
    }

    fn two_repos() -> TwoRepos {
        two_repos_at(API_COMMIT)
    }

    fn only(service: &str) -> BTreeSet<String> {
        [service.to_string()].into()
    }

    impl TwoRepos {
        fn queue(&self) -> PairQueues {
            build(
                &self.f.outcomes,
                &[&self.f.web, &self.f.api],
                &only("orders-web"),
                self.f.dir.path(),
                &self.siblings,
            )
        }

        fn only(&self) -> PairQueueEntry {
            let mut entries = self
                .queue()
                .by_service
                .remove("orders-web")
                .map(|q| q.entries)
                .unwrap_or_default();
            assert_eq!(entries.len(), 1, "{entries:#?}");
            entries.remove(0)
        }
    }

    /// carrick-cloud#4608: a part whose route is in another repository is
    /// listed when that repository's checkout is beside this one at the
    /// producer's indexed commit, with the route and the producer's types
    /// read there and named by repository.
    #[test]
    fn a_part_whose_route_is_in_a_sibling_checkout_is_listed_with_that_end_read_there() {
        let two = two_repos();
        let q = two.queue();
        assert_eq!(q.other_checkout, 0);
        assert_eq!(q.in_sibling, 1);
        assert!(
            summary_line(&q)
                .ends_with("; 1 of the listed read their other end in a sibling checkout"),
            "{}",
            summary_line(&q)
        );
        let e = two.only();
        let route = e
            .spans
            .iter()
            .find(|s| s.role == pair_packet::SpanRole::Route)
            .unwrap();
        assert_eq!(route.file, HANDLER_FILE);
        assert_eq!(route.repo.as_deref(), Some(API_REPO));
        assert_eq!(
            route.sha256,
            sha256_hex(&lines_text(
                two.api_dir.path(),
                HANDLER_FILE,
                route.start,
                route.end
            ))
        );
        let producer_type = e
            .spans
            .iter()
            .find(|s| s.side == Some(pair_packet::TypeSide::Producer))
            .unwrap();
        assert_eq!(producer_type.name.as_deref(), Some("WidgetInput"));
        assert_eq!(producer_type.repo.as_deref(), Some(API_REPO));
        for s in e.spans.iter().filter(|s| {
            matches!(
                s.role,
                pair_packet::SpanRole::Call | pair_packet::SpanRole::Helper
            ) || s.side == Some(pair_packet::TypeSide::Consumer)
        }) {
            assert_eq!(s.repo, None, "{s:?}");
        }
        // The same route text as the one-checkout packet, so the model is
        // shown the same code.
        let one = fixture().only();
        let one_route = one
            .spans
            .iter()
            .find(|s| s.role == pair_packet::SpanRole::Route)
            .unwrap();
        assert_eq!(
            (one_route.file.as_str(), one_route.sha256.as_str()),
            (route.file.as_str(), route.sha256.as_str())
        );
        // The hash names where each span was read.
        assert_ne!(e.packet_sha256, one.packet_sha256);
    }

    #[test]
    fn a_sibling_checkout_at_another_commit_or_none_is_not_read() {
        let moved = two_repos_at("2222222222222222222222222222222222222222");
        let q = moved.queue();
        assert_eq!((q.other_checkout, q.in_sibling), (1, 0));
        assert!(q.by_service.is_empty());
        let none = two_repos();
        let q = build(
            &none.f.outcomes,
            &[&none.f.web, &none.f.api],
            &only("orders-web"),
            none.f.dir.path(),
            &pair_packet::SiblingCheckouts::default(),
        );
        assert_eq!((q.other_checkout, q.in_sibling), (1, 0));
        assert_eq!(
            summary_line(&q),
            summary_line(&PairQueues {
                other_checkout: 1,
                ..Default::default()
            })
        );
    }

    #[test]
    fn an_edit_in_the_other_repository_moves_the_packet_hash_and_not_the_stale_key() {
        let two = two_repos();
        let before = two.only();
        write(
            two.api_dir.path(),
            HANDLER_FILE,
            &HANDLER.replace("ok: true", "ok: false"),
        );
        let after = two.only();
        assert_ne!(after.packet_sha256, before.packet_sha256);
        assert_eq!(after.stale_key, before.stale_key);
    }

    /// One checkout, no siblings: the queue file has no key this change
    /// adds, and its hash is the documented preimage (the rows keep six
    /// fields).
    #[test]
    fn a_single_repository_queue_has_no_new_key_and_the_documented_hash() {
        let f = fixture();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("question-queue.json");
        write_queue_out(&path, &f.queue(&both())).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(!text.contains("\"repo\""), "{text}");
        assert!(!text.contains("\"ends\""), "{text}");
        let e = f.only();
        let rows: Vec<serde_json::Value> = e
            .spans
            .iter()
            .map(|s| {
                serde_json::json!([
                    s.role.word(),
                    s.file,
                    s.name,
                    s.side.map(pair_packet::TypeSide::word),
                    s.sha256,
                    s.mark.map(|m| m - s.start),
                ])
            })
            .collect();
        let preimage = serde_json::json!([pair_packet::PACKET_TAG, e.pair_id, e.pair.part, rows]);
        assert_eq!(e.packet_sha256, sha256_hex(&preimage.to_string()));
        // The record a one-checkout run keeps has no `ends` either.
        let mut outcomes = f.outcomes.clone();
        let written = super::super::pair_judge::apply(
            &mut outcomes,
            &answer_to(&e),
            &[&f.web, &f.api],
            super::super::pair_judge::SourceAccess::Disk(f.dir.path()),
            &both(),
            &pair_packet::SiblingCheckouts::default(),
        );
        let records = serde_json::to_string(&written.records["orders-web"].records).unwrap();
        assert!(records.contains("\"fresh\":true"), "{records}");
        assert!(!records.contains("\"ends\""), "{records}");
    }

    fn answer_to(entry: &PairQueueEntry) -> super::super::pair_judge::Answers {
        use super::super::pair_judge::{AnswerCall, Answers, PairAnswer, StoredPairJudgement};
        Answers {
            by_service: [(
                "orders-web".to_string(),
                vec![StoredPairJudgement {
                    service: None,
                    pair_id: entry.pair_id.clone(),
                    call: AnswerCall {
                        file: entry.call.file.clone(),
                        line: entry.call.line,
                    },
                    packet_sha256: entry.packet_sha256.clone(),
                    stale_key: entry.stale_key.clone(),
                    answer: PairAnswer::Compatible,
                    reason: "the call sends what the handler reads".to_string(),
                    fresh: false,
                    held_back: false,
                    ends: None,
                    read: None,
                }],
            )]
            .into(),
        }
    }

    /// carrick-cloud#4608: the answer to a part read across two checkouts
    /// applies on the questions run that holds both, keeps each end's hash,
    /// and goes stale on a later run that holds one end when that end is
    /// edited: the calling repository's pull request, or the route's own
    /// repository's run.
    /// carrick-cloud#4608: the calling repository's run cannot re-read the
    /// route, so after an edit there its kept answer still reads fresh. An
    /// answer that decided an open pair "compatible" must not then hold back
    /// the mismatch the compiler finds against the route's new index: that
    /// answer never read the code the mismatch is about.
    #[test]
    fn a_cross_repository_answer_does_not_hold_back_a_mismatch_it_did_not_hold_back_when_read() {
        use super::super::pair_judge::{self, Answers, SourceAccess};
        let two = two_repos();
        let entry = two.only();
        let mut outcomes = two.f.outcomes.clone();
        let written = pair_judge::apply(
            &mut outcomes,
            &answer_to(&entry),
            &[&two.f.web, &two.f.api],
            SourceAccess::Disk(two.f.dir.path()),
            &only("orders-web"),
            &two.siblings,
        );
        assert_eq!(outcomes[0].bucket, VerdictBucket::Compatible);
        let records = written.records["orders-web"].records.clone();
        assert!(!records[0].held_back);
        let kept = Answers {
            by_service: [("orders-web".to_string(), records)].into(),
        };
        // The route's repository changed what it reads; checked against its
        // new index, the compiler now finds a mismatch.
        let mut now = two.f.outcomes.clone();
        now[0].bucket = VerdictBucket::Incompatible;
        now[0].diagnostic = Some("Property 'serial' is missing".to_string());
        pair_judge::apply(
            &mut now,
            &kept,
            &[&two.f.web, &two.f.api],
            SourceAccess::Disk(two.f.dir.path()),
            &only("orders-web"),
            &pair_packet::SiblingCheckouts::default(),
        );
        assert_eq!(now[0].bucket, VerdictBucket::Incompatible, "{:?}", now[0]);
    }

    #[test]
    fn an_answer_read_across_two_checkouts_goes_stale_on_an_edit_at_either_end() {
        use super::super::pair_judge::{self, Answers, SourceAccess};
        let two = two_repos();
        let entry = two.only();
        let mut outcomes = two.f.outcomes.clone();
        let written = pair_judge::apply(
            &mut outcomes,
            &answer_to(&entry),
            &[&two.f.web, &two.f.api],
            SourceAccess::Disk(two.f.dir.path()),
            &only("orders-web"),
            &two.siblings,
        );
        assert_eq!(outcomes[0].bucket, VerdictBucket::Compatible);
        let kept = written.records["orders-web"].records.clone();
        assert_eq!(kept.len(), 1);
        assert!(kept[0].fresh);
        assert!(kept[0].ends.is_some());
        let kept = Answers {
            by_service: [("orders-web".to_string(), kept)].into(),
        };

        // The calling repository alone (a pull request run: no siblings).
        let calling_side = |two: &TwoRepos| {
            let mut outcomes = two.f.outcomes.clone();
            let applied = pair_judge::apply(
                &mut outcomes,
                &kept,
                &[&two.f.web, &two.f.api],
                SourceAccess::Disk(two.f.dir.path()),
                &only("orders-web"),
                &pair_packet::SiblingCheckouts::default(),
            );
            (outcomes, applied)
        };
        let (same, rewritten) = calling_side(&two);
        assert_eq!(same[0].bucket, VerdictBucket::Compatible);
        assert!(rewritten.records["orders-web"].records[0].fresh);
        write(two.f.dir.path(), CLIENT_FILE, &client("2"));
        let (edited, rewritten) = calling_side(&two);
        assert_eq!(edited[0].bucket, VerdictBucket::Unverifiable);
        assert!(!rewritten.records["orders-web"].records[0].fresh);

        // The route's repository alone: its own run, the caller a peer.
        let two = two_repos();
        let route_side = |two: &TwoRepos| {
            let mut outcomes = two.f.outcomes.clone();
            pair_judge::apply(
                &mut outcomes,
                &kept,
                &[&two.f.web, &two.f.api],
                SourceAccess::Disk(two.api_dir.path()),
                &only("orders-api"),
                &pair_packet::SiblingCheckouts::default(),
            );
            outcomes
        };
        assert_eq!(route_side(&two)[0].bucket, VerdictBucket::Compatible);
        write(
            two.api_dir.path(),
            HANDLER_FILE,
            &HANDLER.replace("ok: true", "ok: false"),
        );
        assert_eq!(route_side(&two)[0].bucket, VerdictBucket::Unverifiable);
    }

    /// carrick#5657: the calling repository's run cannot re-read the route,
    /// so an answer read across two repositories keeps the commit of the
    /// producer's blob the route was read at, and is stale on a run holding
    /// only the call once the producer's blob names another commit: a kept
    /// "compatible" must not keep deciding an open pair after the route
    /// changed. An answer kept without that commit reads as before, and the
    /// next questions run restamps it.
    #[test]
    fn a_cross_repository_answer_is_stale_on_the_calling_side_once_the_producer_blob_moves() {
        use super::super::pair_judge::{self, Answers, SourceAccess};
        const MOVED: &str = "3333333333333333333333333333333333333333";
        let two = two_repos();
        let entry = two.only();
        let mut outcomes = two.f.outcomes.clone();
        let written = pair_judge::apply(
            &mut outcomes,
            &answer_to(&entry),
            &[&two.f.web, &two.f.api],
            SourceAccess::Disk(two.f.dir.path()),
            &only("orders-web"),
            &two.siblings,
        );
        let records = written.records["orders-web"].records.clone();
        assert_eq!(
            records[0].ends.as_ref().unwrap().producer_commit.as_deref(),
            Some(API_COMMIT)
        );
        let text = serde_json::to_string(&records[0]).unwrap();
        assert!(
            text.contains(&format!("\"producer_commit\":\"{API_COMMIT}\"")),
            "{text}"
        );
        let kept = Answers {
            by_service: [("orders-web".to_string(), records.clone())].into(),
        };
        let calling_side = |api: &CloudRepoData, kept: &Answers, access: SourceAccess<'_>| {
            let mut outcomes = two.f.outcomes.clone();
            let applied = pair_judge::apply(
                &mut outcomes,
                kept,
                &[&two.f.web, api],
                access,
                &only("orders-web"),
                &pair_packet::SiblingCheckouts::default(),
            );
            (outcomes, applied)
        };

        // The producer's blob at the commit the route was read at: fresh.
        let (same, rewritten) =
            calling_side(&two.f.api, &kept, SourceAccess::Disk(two.f.dir.path()));
        assert_eq!(same[0].bucket, VerdictBucket::Compatible);
        assert!(rewritten.records["orders-web"].records[0].fresh);

        // The route's repository indexed again at another commit: stale on
        // the calling side, on disk and by stored flags alike, and written
        // stale so a later run reads it stale too.
        let mut moved = two.f.api.clone();
        moved.commit_hash = MOVED.to_string();
        let (edited, rewritten) = calling_side(&moved, &kept, SourceAccess::Disk(two.f.dir.path()));
        assert_eq!(edited[0].bucket, VerdictBucket::Unverifiable);
        assert!(!rewritten.records["orders-web"].records[0].fresh);
        let (flags, _) = calling_side(&moved, &kept, SourceAccess::StoredFlags);
        assert_eq!(flags[0].bucket, VerdictBucket::Unverifiable);
        // A dirty producer blob at the same commit is not the code read.
        let mut dirty = two.f.api.clone();
        dirty.dirty = Some(true);
        let (dirtied, _) = calling_side(&dirty, &kept, SourceAccess::Disk(two.f.dir.path()));
        assert_eq!(dirtied[0].bucket, VerdictBucket::Unverifiable);

        // An answer kept before the commit was written reads as before.
        let mut older = records.clone();
        older[0].ends.as_mut().unwrap().producer_commit = None;
        let older = Answers {
            by_service: [("orders-web".to_string(), older)].into(),
        };
        let (before, _) = calling_side(&moved, &older, SourceAccess::Disk(two.f.dir.path()));
        assert_eq!(before[0].bucket, VerdictBucket::Compatible);

        // The next questions run, the route's checkout at the new commit,
        // binds by packet hash (the route's lines did not move), finds the
        // answer fresh and restamps the commit.
        let siblings = pair_packet::SiblingCheckouts::new(vec![pair_packet::SiblingCheckout {
            repo_name: API_REPO.to_string(),
            commit: MOVED.to_string(),
            path: two.api_dir.path().to_path_buf(),
        }]);
        let mut outcomes = two.f.outcomes.clone();
        let restamped = pair_judge::apply(
            &mut outcomes,
            &kept,
            &[&two.f.web, &moved],
            SourceAccess::Disk(two.f.dir.path()),
            &only("orders-web"),
            &siblings,
        );
        assert_eq!(outcomes[0].bucket, VerdictBucket::Compatible);
        let record = &restamped.records["orders-web"].records[0];
        assert!(record.fresh);
        assert_eq!(
            record.ends.as_ref().unwrap().producer_commit.as_deref(),
            Some(MOVED)
        );
    }

    #[test]
    fn one_entry_with_its_spans_and_the_documented_hash() {
        let f = fixture();
        let e = f.only();
        let spans: Vec<(&str, &str, u32, u32)> = e
            .spans
            .iter()
            .map(|s| (s.role.word(), s.file.as_str(), s.start, s.end))
            .collect();
        assert_eq!(spans[0], ("call", CLIENT_FILE, 10, 16));
        assert_eq!(e.spans[0].mark, Some(14));
        assert_eq!(spans[1], ("helper", "src/lib/http.ts", 22, 30));
        assert_eq!(e.spans[1].name.as_deref(), Some("post"));
        let handler_lines = HANDLER.lines().count() as u32;
        assert_eq!(spans[2], ("route", HANDLER_FILE, 1, handler_lines));
        let types: Vec<(&str, &str, &str)> = e
            .spans
            .iter()
            .filter(|s| s.role.word() == "type")
            .map(|s| {
                (
                    s.side.unwrap().word(),
                    s.name.as_deref().unwrap(),
                    s.file.as_str(),
                )
            })
            .collect();
        assert!(
            types.contains(&("consumer", "Widget", "src/types/widget.ts")),
            "{types:?}"
        );
        assert!(
            types.contains(&("producer", "WidgetInput", HANDLER_FILE)),
            "{types:?}"
        );
        // The documented preimage, rebuilt from the files.
        let rows: Vec<serde_json::Value> = e
            .spans
            .iter()
            .map(|s| {
                serde_json::json!([
                    s.role.word(),
                    s.file,
                    s.name,
                    s.side.map(|side| side.word()),
                    sha256_hex(&lines_text(f.dir.path(), &s.file, s.start, s.end)),
                    s.mark.map(|m| m - s.start),
                ])
            })
            .collect();
        let preimage = serde_json::json!(["pair-packet/1", e.pair_id, "request", rows]);
        assert_eq!(e.packet_sha256, sha256_hex(&preimage.to_string()));
        assert_eq!(e.pair.part, "request");
        assert_eq!(e.pair.operation, "http|POST|/widgets");
        assert_eq!(e.priority, 1);
        assert_eq!(e.waiting, 1);
    }

    #[test]
    fn the_barrel_names_the_widget_the_file_imports_not_the_legacy_one() {
        let e = fixture().only();
        assert!(
            e.spans
                .iter()
                .filter(|s| s.name.as_deref() == Some("Widget"))
                .all(|s| s.file == "src/types/widget.ts"),
            "{:#?}",
            e.spans
        );
        assert!(e.spans.iter().all(|s| s.file != "src/legacy/widget.ts"));
    }

    #[test]
    fn a_type_imported_by_package_name_resolves_to_that_package_not_the_decoy() {
        let e = fixture().only();
        let gadgets: Vec<&str> = e
            .spans
            .iter()
            .filter(|s| s.name.as_deref() == Some("Gadget"))
            .map(|s| s.file.as_str())
            .collect();
        assert_eq!(gadgets, ["packages/core/src/gadget.ts"], "{:#?}", e.spans);
    }

    #[test]
    fn listing_follows_the_compilers_bucket_and_whether_it_was_judged() {
        let mut f = fixture();
        f.outcomes[0].bucket = VerdictBucket::Compatible;
        f.outcomes[0].resolved = true;
        assert!(f.entries().is_empty(), "compatible and resolved");
        f.outcomes[0].resolved = false;
        assert_eq!(f.only().compiler.bucket, "unverifiable");
        f.outcomes[0].bucket = VerdictBucket::Incompatible;
        let e = f.only();
        assert_eq!(
            (e.priority, e.compiler.bucket.as_str()),
            (2, "incompatible")
        );
        f.outcomes[0].judged = false;
        let q = f.queue(&both());
        assert!(q.by_service.is_empty());
        assert_eq!(q.not_judged, 1);
    }

    #[test]
    fn a_mismatch_held_back_on_purpose_is_counted_and_an_unstated_mode_is_listed() {
        let mut f = fixture();
        f.outcomes[0].bucket = VerdictBucket::Unverifiable;
        f.outcomes[0].gate = Some(super::super::SAME_SERVICE_GATE.to_string());
        let q = f.queue(&both());
        assert!(q.by_service.is_empty());
        assert_eq!(q.held_by_gate, 1);
        f.outcomes[0].gate = Some(super::super::UNWIDENED_OUT_OF_BUDGET_GATE.to_string());
        assert_eq!(f.queue(&both()).held_by_gate, 1);
        f.outcomes[0].gate = Some(super::super::UNSTATED_MODE_GATE.to_string());
        assert_eq!(f.entries().len(), 1);
    }

    #[test]
    fn moving_the_file_keeps_both_keys_and_an_edit_moves_only_the_packet() {
        let base = fixture().only();
        let moved = fixture_shifted(5).only();
        assert_eq!(moved.call.line, 19);
        assert_eq!(moved.packet_sha256, base.packet_sha256);
        assert_eq!(moved.stale_key, base.stale_key);
        // An edit to the holder's body: same lines, other text.
        let f = fixture();
        write(f.dir.path(), CLIENT_FILE, &client("2"));
        let edited = f.only();
        assert_ne!(edited.packet_sha256, base.packet_sha256);
        assert_eq!(edited.stale_key, base.stale_key);
        // An edit to a type the packet shows.
        let f = fixture();
        write(
            f.dir.path(),
            "src/types/widget.ts",
            &WIDGET.replace("size: number", "size: string"),
        );
        let retyped = f.only();
        assert_ne!(retyped.packet_sha256, base.packet_sha256);
        assert_eq!(retyped.stale_key, base.stale_key);
    }

    #[test]
    fn two_calls_in_one_holder_share_a_stale_key_and_not_a_packet_hash() {
        let mut f = fixture();
        let mut second = f.outcomes[0].clone();
        second.consumer_line = 15;
        f.outcomes.push(second);
        let entries = f.entries();
        assert_eq!(entries.len(), 2);
        assert_ne!(entries[0].packet_sha256, entries[1].packet_sha256);
        assert_eq!(entries[0].stale_key, entries[1].stale_key);
        assert_eq!(entries[0].waiting, 2);
    }

    #[test]
    fn an_end_outside_the_checkout_is_counted_and_not_listed() {
        let f = fixture();
        let only_web: BTreeSet<String> = ["orders-web".to_string()].into();
        let q = f.queue(&only_web);
        assert!(q.by_service.is_empty());
        assert_eq!(q.other_checkout, 1);
    }

    fn registering_file(path_literal: &str) -> String {
        let mut lines: Vec<String> = (1..=300).map(|n| format!("// filler {n}")).collect();
        lines[99] = format!("app.post(\"{path_literal}\", async (req, res) => {{");
        lines[100] = "  const body = req.body;".to_string();
        lines[104] = "});".to_string();
        lines.join("\n") + "\n"
    }

    fn registered_in_the_file(f: &mut Fixture, text: &str) {
        write(f.dir.path(), "src/routes/widgets.ts", text);
        let graph = f.api.mount_graph.as_mut().unwrap();
        graph.endpoints[0].handler_file = None;
        graph.endpoints[0].file_location = "src/routes/widgets.ts:100".to_string();
        graph.endpoints[0].handler_span = Some(HandlerSpan {
            start_line: 100,
            end_line: 105,
        });
        f.api.type_manifest.as_mut().unwrap()[0].line_number = 100;
    }

    fn route_of(e: &PairQueueEntry) -> (String, u32, u32) {
        let r = e.spans.iter().find(|s| s.role.word() == "route").unwrap();
        (r.file.clone(), r.start, r.end)
    }

    #[test]
    fn a_long_registering_file_shows_the_call_that_holds_the_path() {
        let mut f = fixture();
        registered_in_the_file(&mut f, &registering_file("/widgets"));
        assert_eq!(
            route_of(&f.only()),
            ("src/routes/widgets.ts".into(), 100, 105)
        );
    }

    #[test]
    fn a_long_registering_file_without_the_path_shows_the_handler_span() {
        let mut f = fixture();
        registered_in_the_file(&mut f, &registering_file("/other"));
        assert_eq!(
            route_of(&f.only()),
            ("src/routes/widgets.ts".into(), 100, 105)
        );
        // The same file with no span either places nothing.
        f.api.mount_graph.as_mut().unwrap().endpoints[0].handler_span = None;
        let q = f.queue(&both());
        assert!(q.by_service.is_empty());
        assert_eq!(q.no_route_span, 1);
    }

    #[test]
    fn a_short_router_with_an_imported_handler_shows_the_handlers_own_file() {
        let f = fixture();
        assert_eq!(route_of(&f.only()).0, HANDLER_FILE);
        // Without the import's answer the short file is shown whole.
        let mut f = fixture();
        f.api.mount_graph.as_mut().unwrap().endpoints[0].handler_file = None;
        assert_eq!(route_of(&f.only()), ("src/routes/widgets.ts".into(), 1, 40));
    }

    #[test]
    fn writing_keeps_the_other_keys_byte_for_byte_and_writes_no_wire_queue() {
        let f = fixture();
        let q = f.queue(&both());
        let out = f.dir.path().join("queue.json");
        let before = serde_json::json!({
            "version": "carrick.question-queue/1",
            "type_queue": [{ "a": 1 }],
            "claim_queue": [{ "b": [2, 3] }],
            "pair_queue": [{ "old": true }]
        });
        std::fs::write(&out, serde_json::to_vec_pretty(&before).unwrap()).unwrap();
        write_queue_out(&out, &q).unwrap();
        let after: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&out).unwrap()).unwrap();
        assert_eq!(after["type_queue"], before["type_queue"]);
        assert_eq!(after["claim_queue"], before["claim_queue"]);
        assert!(after.get("wire_queue").is_none());
        let rows = after["pair_queue"].as_array().unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0]["service"], "orders-web");
        assert_eq!(rows[0]["pair"]["part"], "request");
        assert!(rows[0].get("old").is_none());
    }

    /// The spans of one role, as (file, start, end).
    fn spans_with(e: &PairQueueEntry, role: &str) -> Vec<(String, u32, u32)> {
        e.spans
            .iter()
            .filter(|s| s.role.word() == role)
            .map(|s| (s.file.clone(), s.start, s.end))
            .collect()
    }

    /// A client whose call (line 16) sits in a callback inside a method,
    /// wrapped by a local retry method that starts on the line before.
    const RETRYING_CLIENT: &str = "import { deliver } from '../lib/deliver';\n\
import { Widget } from '../types';\n\n\n\n\n\n\n\n\
export class WidgetClient {\n\
  private async retrying<T>(op: () => Promise<T>): Promise<T> {\n\
    return op();\n\
  }\n\
  createWidget(input: Widget) {\n\
    return this.retrying(() =>\n\
      deliver(\"/widgets\", input)\n\
    );\n\
  }\n\
}\n";

    const DELIVER: &str = "export async function deliver(path: string, body: unknown) {\n\
  const res = await fetch(path, { method: 'POST', body: JSON.stringify(body) });\n\
  return res.json();\n\
}\n\
export async function deliver(path: string): Promise<unknown>;\n";

    /// The fixture with [`RETRYING_CLIENT`] as the consumer, and the scan's
    /// function rows naming the callback as the call's holder and `deliver`
    /// by its first line only.
    fn retrying_fixture() -> Fixture {
        let mut f = fixture();
        write(f.dir.path(), CLIENT_FILE, RETRYING_CLIENT);
        write(f.dir.path(), "src/lib/deliver.ts", DELIVER);
        let deliver = serde_json::json!({
            "name": "deliver", "file_path": "src/lib/deliver.ts",
            "line_number": 1, "call_site_line": 16
        });
        let functions = serde_json::json!({
            "WidgetClient.createWidget": { "name": "WidgetClient.createWidget",
                "file_path": CLIENT_FILE, "node_type": "MethodDeclaration", "arguments": [],
                "is_exported": false, "line_number": 14, "end_line": 18, "calls": [] },
            "createWidget.callback": { "name": "createWidget.callback",
                "file_path": CLIENT_FILE, "node_type": "ArrowFunction", "arguments": [],
                "is_exported": false, "line_number": 15, "end_line": 17, "calls": [deliver] },
            "deliver": { "name": "deliver", "file_path": "src/lib/deliver.ts",
                "node_type": "FunctionDeclaration", "arguments": [], "is_exported": true,
                "line_number": 1, "end_line": 1 }
        });
        f.web.function_definitions = serde_json::from_value(functions).unwrap();
        f.web.type_manifest.as_mut().unwrap()[0].line_number = 16;
        f.outcomes[0].consumer_line = 16;
        f
    }

    #[test]
    fn the_call_span_is_the_named_function_not_the_callback_inside_it() {
        let e = retrying_fixture().only();
        assert_eq!(spans_with(&e, "call"), [(CLIENT_FILE.to_string(), 14, 18)]);
        assert_eq!(e.spans[0].mark, Some(16));
    }

    #[test]
    fn helpers_are_the_calls_on_the_line_and_the_line_before_each_with_its_body() {
        let e = retrying_fixture().only();
        let helpers = spans_with(&e, "helper");
        assert_eq!(
            helpers,
            [
                (CLIENT_FILE.to_string(), 11, 13),
                ("src/lib/deliver.ts".to_string(), 1, 4)
            ],
            "{:#?}",
            e.spans
        );
        assert!(
            e.spans
                .iter()
                .filter(|s| s.role.word() == "helper")
                .all(|s| s.end > s.start)
        );
    }

    #[test]
    fn a_client_whose_kept_answer_takes_the_name_from_its_caller_is_not_a_helper() {
        let mut f = retrying_fixture();
        let claims: crate::house_claims::ClaimsFile = serde_json::from_value(serde_json::json!({
            "version": "carrick.house-claims/1",
            "claims": [{
                "definition": { "file": "src/lib/deliver.ts", "name": "deliver",
                    "occurrence": 1, "line": 1, "sha256": "0" },
                "status": "answered",
                "answer": { "wire": "sends", "ops": [{ "op": "request", "protocol": "http",
                    "name": { "param": "path" }, "payload": { "param": "body" } }] }
            }]
        }))
        .unwrap();
        f.web.house_claims = Some(claims.clone());
        let helpers = spans_with(&f.only(), "helper");
        assert_eq!(helpers, [(CLIENT_FILE.to_string(), 11, 13)]);
        // A client that names its own operation is a helper still.
        let mut fixed = claims;
        fixed.claims[0].answer.as_mut().unwrap().ops[0].name =
            Some(serde_json::from_value(serde_json::json!({ "quote": "\"/widgets\"" })).unwrap());
        f.web.house_claims = Some(fixed);
        assert_eq!(spans_with(&f.only(), "helper").len(), 2);
    }

    /// A 300-line server file whose routes are one chain of registrations
    /// that the scan reports at the chain's first line (99).
    fn chained_server() -> String {
        let mut lines: Vec<String> = (1..=300).map(|n| format!("// filler {n}")).collect();
        lines[98] = "server".to_string();
        lines[99] = "  .route(\"/ping\", \"GET\", () => \"ok\")".to_string();
        lines[100] = "  .route(\"/widgets\", \"POST\", async (req) => {".to_string();
        lines[101] = "    const body = req.body;".to_string();
        lines[102] = "    return body;".to_string();
        lines[103] = "  });".to_string();
        lines.join("\n") + "\n"
    }

    #[test]
    fn a_chain_of_routes_at_one_location_shows_this_operations_registration() {
        let mut f = fixture();
        registered_in_the_file(&mut f, &chained_server());
        let graph = f.api.mount_graph.as_mut().unwrap();
        let mut ping = graph.endpoints[0].clone();
        ping.method = "GET".to_string();
        ping.path = "/ping".to_string();
        ping.full_path = "/ping".to_string();
        for ep in [&mut ping, &mut graph.endpoints[0]] {
            ep.file_location = "src/routes/widgets.ts:99".to_string();
            ep.handler_span = None;
        }
        graph.endpoints.insert(0, ping);
        f.api.type_manifest.as_mut().unwrap()[0].line_number = 99;
        assert_eq!(
            route_of(&f.only()),
            ("src/routes/widgets.ts".into(), 101, 104)
        );
    }

    #[test]
    fn a_path_string_outside_the_handler_span_is_not_the_registration() {
        let mut f = fixture();
        let mut lines: Vec<String> = registering_file("/other")
            .lines()
            .map(str::to_string)
            .collect();
        lines[199] = "  submit(\"/widgets\", { method: \"post\" });".to_string();
        registered_in_the_file(&mut f, &(lines.join("\n") + "\n"));
        assert_eq!(
            route_of(&f.only()),
            ("src/routes/widgets.ts".into(), 100, 105)
        );
    }

    #[test]
    fn a_long_registration_call_is_cut_to_151_lines() {
        let mut f = fixture();
        let mut lines: Vec<String> = (1..=300).map(|n| format!("  // body {n}")).collect();
        lines[99] = "app.post(\"/widgets\", async (req, res) => {".to_string();
        lines[279] = "});".to_string();
        registered_in_the_file(&mut f, &(lines.join("\n") + "\n"));
        f.api.mount_graph.as_mut().unwrap().endpoints[0].handler_span = None;
        assert_eq!(
            route_of(&f.only()),
            ("src/routes/widgets.ts".into(), 100, 250)
        );
    }

    #[test]
    fn a_class_is_not_a_type_and_a_schema_given_a_second_name_is() {
        let f = fixture();
        write(
            f.dir.path(),
            "src/types/widget.ts",
            "export class Widget {\n  id = '';\n}\n\
export const WidgetInput = WidgetShape;\n\
export const WidgetShape = schema.object({ id: schema.string() });\n",
        );
        write(
            f.dir.path(),
            HANDLER_FILE,
            "export function createWidget(req: { body: unknown }, res: { json(v: unknown): void }) {\n\
  const input = req.body as WidgetInput;\n\
  res.json({ ok: true, id: input.id });\n\
}\n",
        );
        let e = f.only();
        let types: Vec<(String, u32, u32)> = spans_with(&e, "type");
        assert!(
            !types
                .iter()
                .any(|t| t.0 == "src/types/widget.ts" && t.1 == 1),
            "{types:?}"
        );
        assert!(
            types.contains(&("src/types/widget.ts".to_string(), 4, 4)),
            "{types:?}"
        );
        assert!(
            types.contains(&("src/types/widget.ts".to_string(), 5, 5)),
            "{types:?}"
        );
    }

    // --- every protocol: a message's receivers, a resolver, a procedure ---

    /// A file of `len` comment lines with each `(line, text)` written in.
    fn lines_with(len: usize, rows: &[(usize, &str)]) -> String {
        let mut lines: Vec<String> = (1..=len).map(|n| format!("// line {n}")).collect();
        for (at, text) in rows {
            lines[at - 1] = text.to_string();
        }
        lines.join("\n") + "\n"
    }

    /// A served row of `key` registered at `location` (`file:line`).
    fn served(key: &crate::operation::OperationKey, location: &str) -> ApiEndpointDetails {
        ApiEndpointDetails {
            key: key.clone(),
            file_path: location.into(),
            ..Default::default()
        }
    }

    /// One sender (`jobs`) and one receiving service (`hub`): the sender's
    /// call on line 11 of `SENDER_FILE`, the receiver's manifest entry at
    /// `entry`, and a served row at each of `rows`.
    fn message_fixture(
        key: crate::operation::OperationKey,
        pseudo_method: &str,
        identity: &str,
        files: &[(&str, String)],
        entry: (&str, u32),
        rows: &[&str],
    ) -> Fixture {
        let dir = tempfile::tempdir().unwrap();
        for (file, text) in files {
            write(dir.path(), file, text);
        }
        let key_json = serde_json::to_value(&key).unwrap();
        let consumer = manifest_entry(
            key_json.clone(),
            "consumer",
            "response",
            "C_sent",
            SENDER_FILE,
            11,
            serde_json::json!([]),
        );
        let producer = manifest_entry(
            key_json,
            "producer",
            "response",
            "P_expected",
            entry.0,
            entry.1,
            serde_json::json!([]),
        );
        let jobs = service("jobs", vec![consumer], serde_json::json!({}));
        let mut hub = service("hub", vec![producer], serde_json::json!({}));
        hub.endpoints = rows.iter().map(|at| served(&key, at)).collect();
        let mut o = outcome(
            ("hub", "P_expected"),
            ("jobs", "C_sent"),
            (SENDER_FILE, 11),
            "the receiver's type is unknown",
        );
        o.pseudo_method = pseudo_method.to_string();
        o.identity = identity.to_string();
        o.type_kind = crate::cloud_storage::ManifestTypeKind::Response;
        Fixture {
            dir,
            web: jobs,
            api: hub,
            outcomes: vec![o],
        }
    }

    const SENDER_FILE: &str = "src/jobs/notify.ts";

    impl Fixture {
        fn only_of(&self, service: &str) -> PairQueueEntry {
            let mut queues = self.queue(&["jobs", "hub"].map(String::from).into());
            let mut entries = queues
                .by_service
                .remove(service)
                .map(|q| q.entries)
                .unwrap_or_default();
            assert_eq!(entries.len(), 1, "{queues:#?}");
            entries.remove(0)
        }
    }

    fn sender(line_11: &str) -> String {
        lines_with(
            20,
            &[
                (1, "import { bus } from '../bus';"),
                (10, "export function announce(id: string) {"),
                (11, line_11),
                (12, "}"),
            ],
        )
    }

    /// A 300-line receiving file with a registration of `name` at each line.
    fn receivers(name: &str, at: &[usize], how: &str) -> String {
        let rows: Vec<(usize, String)> = at
            .iter()
            .flat_map(|&n| {
                [
                    (
                        n,
                        format!("{how}(\"{name}\", (event: {{ id: string }}) => {{"),
                    ),
                    (n + 1, format!("  record{n}(event.id);")),
                    (n + 2, "});".to_string()),
                ]
            })
            .collect();
        let rows: Vec<(usize, &str)> = rows.iter().map(|(n, t)| (*n, t.as_str())).collect();
        lines_with(300, &rows)
    }

    /// The tested pub/sub packets show every subscriber the receiving
    /// service registers for the topic: two in one file and one in another.
    #[test]
    fn a_publish_shows_every_subscriber_the_receiving_service_registers() {
        let key = crate::operation::OperationKey::pubsub("parcel.sent");
        let f = message_fixture(
            key,
            "PUBSUB",
            "parcel.sent",
            &[
                (SENDER_FILE, sender("  bus.emit(\"parcel.sent\", { id });")),
                (
                    "src/listeners/parcels.ts",
                    receivers("parcel.sent", &[100, 200], "bus.on"),
                ),
                (
                    "src/listeners/audit.ts",
                    receivers("parcel.sent", &[50], "bus.on"),
                ),
            ],
            ("src/listeners/parcels.ts", 100),
            &[
                "src/listeners/parcels.ts:100",
                "src/listeners/parcels.ts:200",
                "src/listeners/audit.ts:50",
            ],
        );
        let e = f.only_of("jobs");
        assert_eq!(e.pair.operation, "pubsub|parcel.sent");
        assert_eq!(
            spans_with(&e, "route"),
            vec![
                ("src/listeners/parcels.ts".to_string(), 100, 102),
                ("src/listeners/audit.ts".to_string(), 50, 52),
                ("src/listeners/parcels.ts".to_string(), 200, 202),
            ]
        );
    }

    /// One subscriber: the packet is the one the bench was graded on, so its
    /// spans and hash do not move.
    #[test]
    fn a_topic_with_one_subscriber_keeps_its_one_route_span() {
        let key = crate::operation::OperationKey::pubsub("parcel.sent");
        let f = message_fixture(
            key,
            "PUBSUB",
            "parcel.sent",
            &[
                (SENDER_FILE, sender("  bus.emit(\"parcel.sent\", { id });")),
                (
                    "src/listeners/parcels.ts",
                    receivers("parcel.sent", &[100], "bus.on"),
                ),
            ],
            ("src/listeners/parcels.ts", 100),
            &["src/listeners/parcels.ts:100"],
        );
        let e = f.only_of("jobs");
        assert_eq!(
            spans_with(&e, "route"),
            vec![("src/listeners/parcels.ts".to_string(), 100, 102)]
        );
    }

    /// A socket event is a message too: every listener of the event, in the
    /// direction it flows, in the receiving service.
    #[test]
    fn an_emit_shows_every_listener_of_the_event() {
        let key = crate::operation::OperationKey::Socket {
            event: "parcel:moved".to_string(),
            direction: crate::operation::SocketDirection::ServerToClient,
        };
        let f = message_fixture(
            key,
            "SOCKET",
            "SERVER->CLIENT|parcel:moved",
            &[
                (SENDER_FILE, sender("  io.emit(\"parcel:moved\", { id });")),
                (
                    "src/client/session.ts",
                    receivers("parcel:moved", &[40, 260], "socket.on"),
                ),
            ],
            ("src/client/session.ts", 40),
            &["src/client/session.ts:40", "src/client/session.ts:260"],
        );
        let e = f.only_of("jobs");
        assert_eq!(e.pair.operation, "socket|SERVER->CLIENT|parcel:moved");
        assert_eq!(
            spans_with(&e, "route"),
            vec![
                ("src/client/session.ts".to_string(), 40, 42),
                ("src/client/session.ts".to_string(), 260, 262),
            ]
        );
    }

    /// A GraphQL operation's other end is its resolver, a property of a
    /// resolver map in a file too long to show whole.
    #[test]
    fn a_graphql_operation_lists_the_resolver_it_reaches() {
        let key = crate::operation::OperationKey::graphql(
            crate::operation::GraphqlOperationKind::Query,
            "order",
        );
        let resolvers = lines_with(
            300,
            &[
                (119, "export const resolvers = {"),
                (120, "  Query: {"),
                (
                    121,
                    "    order: async (_parent: unknown, args: { id: string }) => {",
                ),
                (122, "      return findOrder(args.id);"),
                (123, "    },"),
                (124, "  },"),
                (125, "};"),
            ],
        );
        let f = message_fixture(
            key,
            "GRAPHQL",
            "query|order",
            &[
                (
                    SENDER_FILE,
                    sender("  return client.query({ query: ORDER, variables: { id } });"),
                ),
                ("src/graph/resolvers.ts", resolvers),
            ],
            ("src/graph/resolvers.ts", 121),
            &["src/graph/resolvers.ts:121"],
        );
        let e = f.only_of("jobs");
        assert_eq!(e.pair.operation, "graphql|query|order");
        assert_eq!(
            spans_with(&e, "route"),
            vec![("src/graph/resolvers.ts".to_string(), 121, 123)]
        );
    }

    /// A call that names a router procedure is listed as `rpc`, so the runner
    /// words it as a procedure and not as an HTTP route.
    #[test]
    fn a_procedure_call_is_listed_as_rpc() {
        let mut f = fixture();
        let call = ApiEndpointDetails {
            key: crate::operation::OperationKey::http("POST", "/widgets"),
            file_path: format!("{CLIENT_FILE}:14").into(),
            procedure: Some(carrick_match::ProcedureKey {
                path: "widgets.create".to_string(),
                router: carrick_match::RouterId {
                    repo: "shop".to_string(),
                    file: "src/routes/widgets.ts".to_string(),
                    binding: "router".to_string(),
                },
            }),
            ..Default::default()
        };
        let alias = super::super::procedure_call_alias(&call, ".").unwrap();
        f.web.calls.push(call);
        f.web.type_manifest = Some(Vec::new());
        f.outcomes[0].consumer_alias = alias;
        let e = f.only();
        assert_eq!(e.pair.operation, "rpc|POST|/widgets");
        // An HTTP call with no procedure keeps its word.
        assert_eq!(fixture().only().pair.operation, "http|POST|/widgets");
    }

    /// A run set as the engine builds it: the caller's and the route's
    /// service, each analysed (`None`) or carried (`Some(main_changed)`).
    fn runs_of(
        f: &Fixture,
        web: Option<bool>,
        api: Option<bool>,
    ) -> Vec<crate::engine::ServiceRun> {
        let run = |data: &CloudRepoData, carried: Option<bool>| {
            let mut run = crate::engine::ServiceRun::carried(
                &crate::config::Config::default(),
                data.clone(),
                carried.unwrap_or(false),
            );
            run.carried = carried.is_some();
            run
        };
        vec![run(&f.web, web), run(&f.api, api)]
    }

    fn queue_of(f: &Fixture, runs: &[crate::engine::ServiceRun]) -> PairQueues {
        f.queue(&crate::engine::pair_queue_in_checkout(runs))
    }

    /// carrick#5762: a push that changed neither service carries both, and
    /// their parts are listed as they are on a run that analysed them.
    #[test]
    fn a_carried_services_parts_are_listed() {
        let f = fixture();
        let analysed = queue_of(&f, &runs_of(&f, None, None));
        assert_eq!(analysed.by_service["orders-web"].entries.len(), 1);
        let q = queue_of(&f, &runs_of(&f, Some(false), Some(false)));
        assert_eq!(q.by_service["orders-web"].entries.len(), 1, "{q:#?}");
        assert_eq!(q.other_checkout, 0);
        assert_eq!(
            q.by_service["orders-web"].entries[0].packet_sha256,
            analysed.by_service["orders-web"].entries[0].packet_sha256
        );
    }

    /// The route's service was analysed again and its caller's carried: the
    /// part is listed from the carried caller.
    #[test]
    fn a_part_with_a_changed_route_and_a_carried_caller_is_listed() {
        let f = fixture();
        let q = queue_of(&f, &runs_of(&f, Some(false), None));
        assert_eq!(q.by_service["orders-web"].entries.len(), 1, "{q:#?}");
        assert_eq!(q.other_checkout, 0);
    }

    /// A carried copy main changed since is not this tree's code: its
    /// locators may name other lines, so its parts stay unlisted, whichever
    /// end it is.
    #[test]
    fn a_carried_copy_main_changed_since_is_not_listed() {
        let f = fixture();
        for (web, api) in [(Some(true), Some(false)), (Some(false), Some(true))] {
            let q = queue_of(&f, &runs_of(&f, web, api));
            assert!(q.by_service.is_empty(), "{q:#?}");
            assert_eq!(q.other_checkout, 1);
        }
    }

    /// A carried service whose stored line no longer fits the file fails
    /// closed: counted unreadable, never listed with other lines. Code that
    /// moved but still fits reads the lines now there, so the packet hash
    /// moves and a stored answer goes stale.
    #[test]
    fn a_carried_span_that_no_longer_fits_the_file_is_unreadable_not_listed() {
        let f = fixture();
        let runs = runs_of(&f, Some(false), Some(false));
        let before = queue_of(&f, &runs);
        write(f.dir.path(), CLIENT_FILE, "export const a = 1;\n");
        let q = queue_of(&f, &runs);
        assert!(q.by_service.is_empty(), "{q:#?}");
        assert_eq!(q.unreadable, 1);
        write(f.dir.path(), CLIENT_FILE, &format!("\n{}", client("1")));
        let moved = queue_of(&f, &runs);
        assert_eq!(moved.by_service["orders-web"].entries.len(), 1);
        assert_ne!(
            moved.by_service["orders-web"].entries[0].packet_sha256,
            before.by_service["orders-web"].entries[0].packet_sha256
        );
    }
}
