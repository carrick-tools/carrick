//! The wire queue: every typed consumer side, with what a reader needs to ask
//! "is this stated type the value on the wire?" (wire check, ticket S1).
//!
//! The scan lists the sides and the spans a question packet is cut from; it
//! writes no packet text. The runner reads the files and builds the packet.
//! The queue goes only in the run's question-queue file, beside `type_queue`
//! and `claim_queue`; nothing here is on a blob and nothing moves a verdict.
//!
//! Listed: each manifest entry of an analysed service with role `consumer`, a
//! printed type that is not a bare top type, of at most [`MAX_TYPE_CHARS`]
//! characters, and a readable anchor. `waiting` counts the distinct consumer
//! sites of resolved outcomes naming the entry, and may be 0.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::Path;

use serde::{Deserialize, Serialize};

use super::type_queue::{QueuedSide, SideReader, holder_definition, service_id, sha256_hex};
use crate::analyzer::PairCheckOutcome;
use crate::cloud_storage::{CloudRepoData, ManifestRole};

/// At most this many entries per service.
pub(crate) const MAX_PER_SERVICE: usize = 3_000;

/// A printed type longer than this is not listed: a type cut to fit would be
/// judged by a model that cannot see it whole.
const MAX_TYPE_CHARS: usize = 12_000;

/// An excerpt is cut to this many lines.
const MAX_CONTEXT_LINES: u32 = 80;

/// Lines either side of a call that no function holds.
const LOOSE_RADIUS: u32 = 20;

/// Wrapper bodies a packet shows, at most.
const MAX_CALLEES: usize = 2;

const QUEUE_OUT_VERSION: &str = "carrick.question-queue/1";

/// The call's own place.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct WireCall {
    pub file: String,
    pub line: u32,
}

/// A span of source to show, with the line the question is about.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct WireContext {
    pub file: String,
    pub start: u32,
    pub end: u32,
    pub mark: u32,
}

/// A same-repo wrapper the call goes into, by the claim queue's identity.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct WireCallee {
    pub file: String,
    pub name: String,
    pub occurrence: u32,
    pub line: u32,
    pub sha256: String,
}

/// One listed side.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct WireQueueEntry {
    pub side: QueuedSide,
    /// sha256 of the printed type, exactly as stored.
    pub type_sha256: String,
    pub stated_type: String,
    pub call: WireCall,
    pub context: Vec<WireContext>,
    pub callees: Vec<WireCallee>,
    pub waiting: u32,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct ServiceWireQueue {
    pub entries: Vec<WireQueueEntry>,
    pub not_listed: u32,
}

#[derive(Debug, Default)]
pub(crate) struct WireQueues {
    pub by_service: BTreeMap<String, ServiceWireQueue>,
    /// Typed consumer sides of the run that no resolved outcome names.
    pub unpaired: usize,
    pub type_too_long: usize,
    pub unreadable: usize,
}

/// The lines `[start, end]` of the span a question shows around `line`: the
/// holder's span cut to [`MAX_CONTEXT_LINES`] centred on `line`, or the
/// loose radius when no function holds it.
fn cut(span: Option<(u32, u32)>, line: u32, file_len: u32) -> (u32, u32) {
    let (first, last) = match span {
        Some((start, end)) => (start.max(1), end.min(file_len).max(start.max(1))),
        None => (
            line.saturating_sub(LOOSE_RADIUS).max(1),
            (line + LOOSE_RADIUS).min(file_len).max(line),
        ),
    };
    if last - first < MAX_CONTEXT_LINES {
        return (first, last);
    }
    let start = line
        .saturating_sub(MAX_CONTEXT_LINES / 2)
        .clamp(first, last + 1 - MAX_CONTEXT_LINES);
    (start, start + MAX_CONTEXT_LINES - 1)
}

/// The wrappers of the holder the call at `line` goes into.
pub(super) fn callees_of(
    definitions: &super::type_queue::Definitions,
    holder: &crate::visitor::FunctionDefinition,
    call_line_text: &str,
    line: u32,
    root: &Path,
) -> Vec<WireCallee> {
    let holder_file = crate::site_rows::relative(root, &holder.file_path.to_string_lossy());
    let own = |call: &&crate::visitor::FunctionCallRef| {
        call.possible_through.is_none()
            && !(call.name == holder.name
                && crate::site_rows::relative(root, &call.file_path) == holder_file)
    };
    let named_on_line = |call: &&crate::visitor::FunctionCallRef| {
        let last = call.name.rsplit('.').next().unwrap_or(&call.name);
        !last.is_empty() && call_line_text.contains(&format!("{last}("))
    };
    let mut chosen: Vec<&crate::visitor::FunctionCallRef> = holder
        .calls
        .iter()
        .filter(own)
        .filter(|c| c.call_site_line == line)
        .collect();
    if chosen.is_empty() {
        chosen = holder
            .calls
            .iter()
            .filter(own)
            .filter(named_on_line)
            .collect();
    }
    chosen
        .into_iter()
        .filter_map(|call| {
            let file = crate::site_rows::relative(root, &call.file_path);
            let found =
                crate::claim_queue::definition_at(definitions, root, &file, &call.name).ok()?;
            Some(WireCallee {
                file: found.file,
                name: found.name,
                occurrence: found.occurrence,
                line: found.line,
                sha256: found.sha256,
            })
        })
        .take(MAX_CALLEES)
        .collect()
}

/// Build every analysed service's wire queue from the judge's final outcomes.
pub(crate) fn build(
    outcomes: &[PairCheckOutcome],
    analysed: &[&CloudRepoData],
    repo_root: &Path,
) -> WireQueues {
    let mut sites: HashMap<(&str, &str), BTreeSet<(&str, u32)>> = HashMap::new();
    for outcome in outcomes.iter().filter(|o| o.resolved) {
        sites
            .entry((
                outcome.consumer_service.as_str(),
                outcome.consumer_alias.as_str(),
            ))
            .or_default()
            .insert((outcome.consumer_file.as_str(), outcome.consumer_line));
    }
    let root = repo_root.to_string_lossy().to_string();
    let mut reader = SideReader::new(repo_root);
    let mut queues = WireQueues::default();
    for repo in analysed {
        let service = service_id(repo);
        let mut listed: Vec<WireQueueEntry> = Vec::new();
        for entry in repo.type_manifest.iter().flatten() {
            if entry.role != ManifestRole::Consumer {
                continue;
            }
            let Some(text) = entry.expanded_definition.as_deref() else {
                continue;
            };
            if super::text_is_bare_top_type(text) {
                continue;
            }
            if text.chars().count() > MAX_TYPE_CHARS {
                queues.type_too_long += 1;
                continue;
            }
            let Some(side) = reader.side_of(&repo.function_definitions, entry) else {
                queues.unreadable += 1;
                continue;
            };
            let waiting = sites
                .get(&(service, entry.type_alias.as_str()))
                .map_or(0, |s| s.len() as u32);
            if waiting == 0 {
                queues.unpaired += 1;
            }
            let call_file = reader.relative(&entry.file_path);
            let call_line = entry.line_number;
            let holder =
                holder_definition(&repo.function_definitions, &call_file, call_line, &root);
            let file_len = reader.lines(&call_file).map_or(0, |l| l.len() as u32);
            let (start, end) = cut(
                holder.map(|h| (h.line_number, h.end_line)),
                call_line,
                file_len,
            );
            let mut context = vec![WireContext {
                file: call_file.clone(),
                start,
                end,
                mark: call_line,
            }];
            let (anchor_file, anchor_line) = (side.anchor.file.clone(), side.anchor.line);
            if anchor_file != call_file || anchor_line < start || anchor_line > end {
                let span =
                    holder_definition(&repo.function_definitions, &anchor_file, anchor_line, &root)
                        .map(|h| (h.line_number, h.end_line));
                let len = reader.lines(&anchor_file).map_or(0, |l| l.len() as u32);
                let (start, end) = cut(span, anchor_line, len);
                context.push(WireContext {
                    file: anchor_file,
                    start,
                    end,
                    mark: anchor_line,
                });
            }
            let callees = holder
                .map(|holder| {
                    let text = reader
                        .lines(&call_file)
                        .and_then(|l| l.get((call_line as usize).checked_sub(1)?))
                        .cloned()
                        .unwrap_or_default();
                    callees_of(
                        &repo.function_definitions,
                        holder,
                        &text,
                        call_line,
                        repo_root,
                    )
                })
                .unwrap_or_default();
            listed.push(WireQueueEntry {
                side,
                type_sha256: sha256_hex(text),
                stated_type: text.to_string(),
                call: WireCall {
                    file: call_file,
                    line: call_line,
                },
                context,
                callees,
                waiting,
            });
        }
        if listed.is_empty() {
            continue;
        }
        listed.sort_by(|a, b| {
            b.waiting
                .cmp(&a.waiting)
                .then_with(|| a.call.file.cmp(&b.call.file))
                .then_with(|| a.call.line.cmp(&b.call.line))
                .then_with(|| a.side.operation.cmp(&b.side.operation))
                .then_with(|| (a.side.part as u8).cmp(&(b.side.part as u8)))
        });
        let not_listed = listed.len().saturating_sub(MAX_PER_SERVICE) as u32;
        listed.truncate(MAX_PER_SERVICE);
        queues.by_service.insert(
            service.to_string(),
            ServiceWireQueue {
                entries: listed,
                not_listed,
            },
        );
    }
    queues
}

/// One line for the run's record: counts only.
pub(crate) fn summary_line(queues: &WireQueues) -> String {
    let listed: usize = queues.by_service.values().map(|q| q.entries.len()).sum();
    let not_listed: u32 = queues.by_service.values().map(|q| q.not_listed).sum();
    format!(
        "wire queue: {listed} side(s) listed in {} service(s), {} unpaired, {} with a type too \
         long, {} with an unreadable anchor, {not_listed} past the cap",
        queues.by_service.len(),
        queues.unpaired,
        queues.type_too_long,
        queues.unreadable
    )
}

/// Write the queue into the run's question-queue file, replacing only its own
/// `wire_queue` key.
pub(crate) fn write_queue_out(path: &Path, queues: &WireQueues) -> std::io::Result<()> {
    let mut doc = std::fs::read_to_string(path)
        .ok()
        .and_then(|text| serde_json::from_str::<serde_json::Value>(&text).ok())
        .filter(serde_json::Value::is_object)
        .unwrap_or_else(|| serde_json::json!({}));
    let rows: Vec<serde_json::Value> = queues
        .by_service
        .iter()
        .flat_map(|(service, queue)| {
            queue.entries.iter().map(move |entry| {
                let mut row = serde_json::to_value(entry).expect("plain struct serialises");
                row["service"] = serde_json::Value::String(service.clone());
                row
            })
        })
        .collect();
    doc["version"] = serde_json::Value::String(QUEUE_OUT_VERSION.to_string());
    doc["wire_queue"] = serde_json::Value::Array(rows);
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
    use super::super::type_queue::tests::{http, manifest_entry, outcome, service};
    use super::*;

    // The call is on line 14, inside `sendWidget` (lines 10 to 16).
    const CLIENT: &str = "import { http } from './lib/http';\n\n\n\n\n\n\n\n\n\
export function sendWidget(input: { id: string }) {\n\
  const widgetId = input.id;\n\
  const note = 1;\n\
  log(note);\n\
  return http.post(\"/widgets\", JSON.stringify({ widgetId }));\n\
  // after\n\
}\n";
    // `HttpClient.post` is lines 22 to 25.
    const LIB: &str = "\n\n\n\n\n\n\n\n\n\n\n\n\n\n\n\n\n\n\n\n\n\
  post(path: string, body: string) {\n\
    const url = this.base + path;\n\
    return this.send(url, body);\n\
  }\n\n\n";

    fn typed(mut value: serde_json::Value, text: &str) -> serde_json::Value {
        value["expanded_definition"] = serde_json::Value::String(text.to_string());
        value
    }

    fn consumer(alias: &str, line: u32, text: &str) -> serde_json::Value {
        typed(
            manifest_entry(
                http("POST", "/widgets"),
                "consumer",
                "request",
                alias,
                "src/clients/widgets.ts",
                line,
                serde_json::json!([]),
            ),
            text,
        )
    }

    fn functions(through: Option<&str>, call_site_line: u32) -> serde_json::Value {
        let mut call = serde_json::json!({
            "name": "HttpClient.post", "file_path": "src/lib/http.ts",
            "line_number": 22, "call_site_line": call_site_line
        });
        if let Some(through) = through {
            call["possible_through"] = serde_json::Value::String(through.to_string());
        }
        // Another wrapper the holder calls, on a different line.
        let other = serde_json::json!({
            "name": "HttpClient.send", "file_path": "src/lib/http.ts",
            "line_number": 26, "call_site_line": 13
        });
        serde_json::json!({
            "sendWidget": { "name": "sendWidget", "file_path": "src/clients/widgets.ts",
                "node_type": "FunctionDeclaration", "arguments": [], "is_exported": true,
                "line_number": 10, "end_line": 16, "calls": [other, call] },
            "HttpClient.post": { "name": "HttpClient.post", "file_path": "src/lib/http.ts",
                "node_type": "FunctionDeclaration", "arguments": [], "is_exported": false,
                "line_number": 22, "end_line": 25 },
            "HttpClient.send": { "name": "HttpClient.send", "file_path": "src/lib/http.ts",
                "node_type": "FunctionDeclaration", "arguments": [], "is_exported": false,
                "line_number": 26, "end_line": 27 }
        })
    }

    struct Fixture {
        dir: tempfile::TempDir,
        orders: CloudRepoData,
        outcomes: Vec<PairCheckOutcome>,
    }

    fn fixture_with(entry: serde_json::Value, funcs: serde_json::Value) -> Fixture {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("src/clients")).unwrap();
        std::fs::create_dir_all(dir.path().join("src/lib")).unwrap();
        std::fs::write(dir.path().join("src/clients/widgets.ts"), CLIENT).unwrap();
        std::fs::write(dir.path().join("src/lib/http.ts"), LIB).unwrap();
        let producer = typed(
            manifest_entry(
                http("POST", "/widgets"),
                "producer",
                "request",
                "P_widgets",
                "src/routes.ts",
                3,
                serde_json::json!([]),
            ),
            "{ widgetId: string }",
        );
        let orders = service("orders-api", vec![producer, entry], funcs);
        let mut resolved = outcome(
            ("orders-api", "P_widgets"),
            ("orders-api", "C_widgets"),
            ("src/clients/widgets.ts", 14),
            "",
        );
        resolved.resolved = true;
        Fixture {
            dir,
            orders,
            outcomes: vec![resolved],
        }
    }

    fn fixture() -> Fixture {
        fixture_with(consumer("C_widgets", 14, "string"), functions(None, 14))
    }

    #[test]
    fn a_typed_consumer_side_is_listed_with_its_hash_and_its_holder_span() {
        let f = fixture();
        let q = build(&f.outcomes, &[&f.orders], f.dir.path());
        let entries = &q.by_service["orders-api"].entries;
        assert_eq!(entries.len(), 1);
        let e = &entries[0];
        assert_eq!(e.waiting, 1);
        assert_eq!(e.type_sha256, sha256_hex("string"));
        assert_eq!(e.stated_type, "string");
        assert_eq!(
            e.context,
            vec![WireContext {
                file: "src/clients/widgets.ts".into(),
                start: 10,
                end: 16,
                mark: 14
            }]
        );
        assert_eq!(e.call.line, 14);
    }

    #[test]
    fn a_producer_side_is_not_listed() {
        let f = fixture();
        let q = build(&f.outcomes, &[&f.orders], f.dir.path());
        let entries = &q.by_service["orders-api"].entries;
        assert_eq!(entries.len(), 1);
        assert!(
            entries
                .iter()
                .all(|e| e.side.role == ManifestRole::Consumer)
        );
    }

    #[test]
    fn a_consumer_typed_unknown_is_not_listed() {
        let f = fixture_with(consumer("C_widgets", 14, "unknown"), functions(None, 14));
        let q = build(&f.outcomes, &[&f.orders], f.dir.path());
        assert!(q.by_service.is_empty());
    }

    #[test]
    fn the_callee_carries_the_claim_queue_hash() {
        let f = fixture();
        let q = build(&f.outcomes, &[&f.orders], f.dir.path());
        let callees = &q.by_service["orders-api"].entries[0].callees;
        assert_eq!(callees.len(), 1, "only the edge at the call's own line");
        let callee = &callees[0];
        assert_eq!(callee.name, "HttpClient.post");
        assert_eq!(callee.file, "src/lib/http.ts");
        assert_eq!(callee.line, 22);
        let lines: Vec<&str> = LIB.lines().collect();
        assert_eq!(callee.sha256, sha256_hex(&lines[21..25].join("\n")));
        let known = crate::claim_queue::definition_at(
            &f.orders.function_definitions,
            f.dir.path(),
            "src/lib/http.ts",
            "HttpClient.post",
        )
        .unwrap();
        assert_eq!(callee.sha256, known.sha256);
    }

    #[test]
    fn a_call_through_a_value_has_no_callee() {
        let f = fixture_with(
            consumer("C_widgets", 14, "string"),
            functions(Some("deps.post"), 14),
        );
        let q = build(&f.outcomes, &[&f.orders], f.dir.path());
        assert!(q.by_service["orders-api"].entries[0].callees.is_empty());
    }

    #[test]
    fn a_repeated_call_is_found_by_name_when_the_edge_records_another_line() {
        // A second `http.post(` on line 15; the edge records line 14.
        let client = CLIENT.replace(
            "// after\n",
            "return http.post(\"/widgets\", JSON.stringify({ widgetId }));\n",
        );
        let f = fixture_with(consumer("C_widgets", 15, "string"), functions(None, 14));
        std::fs::write(f.dir.path().join("src/clients/widgets.ts"), client).unwrap();
        let q = build(&f.outcomes, &[&f.orders], f.dir.path());
        let e = &q.by_service["orders-api"].entries[0];
        assert_eq!(e.callees.len(), 1);
        assert_eq!(e.callees[0].name, "HttpClient.post");
    }

    #[test]
    fn a_typed_consumer_with_no_outcome_is_listed_with_waiting_zero() {
        let mut f = fixture();
        f.outcomes.clear();
        let q = build(&f.outcomes, &[&f.orders], f.dir.path());
        assert_eq!(q.by_service["orders-api"].entries[0].waiting, 0);
        assert_eq!(q.unpaired, 1);
    }

    #[test]
    fn a_type_over_the_limit_is_not_listed_and_is_counted() {
        let long = "a".repeat(MAX_TYPE_CHARS + 1);
        let f = fixture_with(consumer("C_widgets", 14, &long), functions(None, 14));
        let q = build(&f.outcomes, &[&f.orders], f.dir.path());
        assert!(q.by_service.is_empty());
        assert_eq!(q.type_too_long, 1);
    }

    #[test]
    fn writing_replaces_only_the_wire_queue_key() {
        let f = fixture();
        let q = build(&f.outcomes, &[&f.orders], f.dir.path());
        let out = f.dir.path().join("queue.json");
        let before = serde_json::json!({
            "version": "carrick.question-queue/1",
            "type_queue": [{ "a": 1 }],
            "claim_queue": [{ "b": [2, 3] }],
            "wire_queue": [{ "old": true }]
        });
        std::fs::write(&out, serde_json::to_vec_pretty(&before).unwrap()).unwrap();
        write_queue_out(&out, &q).unwrap();
        let after: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&out).unwrap()).unwrap();
        assert_eq!(after["type_queue"], before["type_queue"]);
        assert_eq!(after["claim_queue"], before["claim_queue"]);
        assert_eq!(after["wire_queue"].as_array().unwrap().len(), 1);
        assert_eq!(after["wire_queue"][0]["service"], "orders-api");
        assert_eq!(after["wire_queue"][0]["type_sha256"], sha256_hex("string"));
    }
}
