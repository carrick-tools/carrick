//! Where the reader read a value: the place stored on a manifest entry whose
//! ask points at a value (carrick#4244).
//!
//! # The rule
//!
//! A manifest entry's `evidence.span_start` and `evidence.span_end` name the
//! node the type text was read from, as TypeScript positions: UTF-16 code
//! units counted from the start of the file (a leading byte-order mark is not
//! counted), `[start, end)`. That is the unit the compiler engine locates by
//! and the unit `contractPlace` reads in the cloud, so a reader that wants the
//! place of a contract row needs no conversion.
//!
//! One writer, [`store_read_places`], sets it. It takes the first ask for a
//! consumer entry's alias that names a value (a call, a call's payload, a
//! document).
//!
//! The ask's own span is the place. An ask located by text carries none, so
//! the place is the node the compiler engine's answer read (its
//! `source_location`), converted to an offset.
//!
//! # Producers: `value_spans`
//!
//! A producer entry's ask names the registration, not a value, so it gets no
//! `span_start`. The compiler engine's answer lists the nodes the published
//! text was built from (`read_spans`); they are stored as
//! `evidence.value_spans`, repo-relative, unless the alias has an explicit
//! symbol entry (its text did not come from the answer) or the span is in a
//! file outside the repo.
//!
//! A listener or subscriber entry (a socket, pub/sub or queue receive, typed
//! through its handler's message parameter) has no read spans: its answer
//! names the parameter, and that node is stored as its one value span. An HTTP
//! handler's parameter is not its body (carrick#4197), so an HTTP entry never
//! takes one (carrick#4677).
//!
//! # What is never placed
//!
//! - An HTTP producer's `span_start`: the ask's span is the registration
//!   call, not a value.
//! - A call result asked by line alone (no span, no text): its answer names
//!   the result node, not the call (a named gap).
//! - A call whose result label went unanswered (carrick#4154): it has no
//!   body, so it has no place.
//! - GraphQL resolver returns, RPC procedures and queues (named gaps).
//!
//! A stored blob without a place reads "not placed", never a default.

use std::collections::{HashMap, HashSet};
use std::path::Path;

use crate::cloud_storage::{ManifestRole, TypeManifestEntry, ValueSpan};
use crate::operation::Protocol;
use crate::services::type_sidecar::{InferKind, InferRequestItem, InferredType, SourceLocation};

/// Write the place of every entry whose ask points at a value, into its
/// evidence. `infer` is the asks as the capture sent them (absolute paths),
/// `answers` the compiler engine's answers to them, and `read_file` reads a
/// file's text for an answer's line and column offsets.
///
/// A call result also keeps the call's text and line as the ask had them, so
/// a later `--changed-only` run retypes the same call from the stored blob
/// (carrick#2567).
pub(crate) fn store_read_places(
    manifest: &mut [TypeManifestEntry],
    infer: &[InferRequestItem],
    answers: &[InferredType],
    explicit: &HashSet<&str>,
    repo_root: &Path,
    read_file: &dyn Fn(&str) -> Option<String>,
) {
    let mut asks: HashMap<&str, Vec<&InferRequestItem>> = HashMap::new();
    for ask in infer {
        if let Some(alias) = ask.alias.as_deref() {
            asks.entry(alias).or_default().push(ask);
        }
    }
    let mut answered: HashMap<&str, &InferredType> = HashMap::new();
    for answer in answers {
        answered.entry(answer.alias.as_str()).or_insert(answer);
    }
    for entry in manifest.iter_mut() {
        if entry.role == ManifestRole::Producer {
            // The precedence of `enrich_manifest_with_type_resolution`: an
            // explicit symbol entry's text wins, so no read made it.
            let alias = entry.type_alias.as_str();
            let read = answered
                .get(alias)
                .filter(|_| !explicit.contains(alias))
                .map(|answer| {
                    let spans = value_spans(answer, repo_root);
                    if !spans.is_empty() {
                        return spans;
                    }
                    let own_asks = asks.get(alias).map(Vec::as_slice).unwrap_or_default();
                    message_parameter_span(entry, own_asks, answer, repo_root, read_file)
                        .into_iter()
                        .collect()
                });
            if let Some(spans) = read {
                entry.evidence.value_spans = spans;
            }
            continue;
        }
        let Some(ask) = asks
            .get(entry.type_alias.as_str())
            .and_then(|asks| asks.iter().find(|ask| names_a_value(entry, ask)))
        else {
            continue;
        };
        if ask.infer_kind == InferKind::CallResult {
            entry.evidence.expression_text = ask.expression_text.clone();
            entry.evidence.expression_line = ask.expression_line;
        }
        let place = match (ask.span_start, ask.span_end) {
            (Some(start), Some(end)) => Some((start, end)),
            // A call result asked by line alone stays unplaced, as on main:
            // its answer names the result node, and a replay by that span
            // would retype the result, not the call.
            _ if ask.infer_kind == InferKind::CallResult && ask.expression_text.is_none() => None,
            _ => answered
                .get(entry.type_alias.as_str())
                .and_then(|answer| answer_place(answer, &ask.file_path, read_file)),
        };
        if let Some((start, end)) = place {
            entry.evidence.span_start = Some(start);
            entry.evidence.span_end = Some(end);
        }
    }
}

/// The values an answer read, as repo-relative spans. A span in a file
/// outside the repo is dropped: a reader of the blob has no file to open.
fn value_spans(answer: &InferredType, repo_root: &Path) -> Vec<ValueSpan> {
    answer
        .read_spans
        .iter()
        .filter_map(|span| {
            Some(ValueSpan {
                file_path: repo_relative(&span.file_path, repo_root)?,
                span_start: span.start,
                span_end: span.end,
            })
        })
        .collect()
}

/// `path` under `repo_root`, `/`-separated; `None` outside the repo.
fn repo_relative(path: &str, repo_root: &Path) -> Option<String> {
    let relative = Path::new(path).strip_prefix(repo_root).ok()?;
    Some(
        relative
            .components()
            .map(|part| part.as_os_str().to_string_lossy())
            .collect::<Vec<_>>()
            .join("/"),
    )
}

/// The place of the message parameter a listener or subscriber entry was typed
/// through: its `FunctionParam` ask's answer read that parameter. An HTTP
/// entry, an ask at the registration, an unanswered ask or an ask in another
/// file gives none (carrick#4677).
fn message_parameter_span(
    entry: &TypeManifestEntry,
    asks: &[&InferRequestItem],
    answer: &InferredType,
    repo_root: &Path,
    read_file: &dyn Fn(&str) -> Option<String>,
) -> Option<ValueSpan> {
    if entry.key.protocol() == Protocol::Http {
        return None;
    }
    let ask = asks.iter().find(|ask| {
        ask.infer_kind == InferKind::FunctionParam
            && !ask.result_unanswered
            && !ask.at_registration
            && in_entry_file(entry, ask)
    })?;
    let (start, end) = answer_place(answer, &ask.file_path, read_file)?;
    Some(ValueSpan {
        file_path: repo_relative(&ask.file_path, repo_root)?,
        span_start: start,
        span_end: end,
    })
}

/// Whether `ask` sits in the file `entry` was found in.
fn in_entry_file(entry: &TypeManifestEntry, ask: &InferRequestItem) -> bool {
    Path::new(&ask.file_path).ends_with(entry.evidence.file_path.trim_start_matches("./"))
}

/// Whether `ask` points at the value `entry`'s type was read from.
fn names_a_value(entry: &TypeManifestEntry, ask: &InferRequestItem) -> bool {
    if ask.result_unanswered || ask.at_registration {
        return false;
    }
    // The place sits beside `evidence.file_path`, so an ask in another file
    // (a wrapper's body) is not this entry's place.
    if !in_entry_file(entry, ask) {
        return false;
    }
    // Producers are placed by `value_spans`, never here.
    entry.role == ManifestRole::Consumer
        && !matches!(
            ask.infer_kind,
            InferKind::RequestConfig | InferKind::ReceiverType
        )
}

/// The `[start, end)` positions of the node an answer read, when it read one
/// in the file the ask named.
fn answer_place(
    answer: &InferredType,
    ask_file: &str,
    read_file: &dyn Fn(&str) -> Option<String>,
) -> Option<(u32, u32)> {
    let location = &answer.source_location;
    if !same_file(&location.file_path, ask_file) {
        return None;
    }
    let text = read_file(&location.file_path)?;
    location_offsets(&text, location)
}

fn same_file(a: &str, b: &str) -> bool {
    a == b
        || matches!(
            (std::fs::canonicalize(a), std::fs::canonicalize(b)),
            (Ok(a), Ok(b)) if a == b
        )
}

/// A location as TypeScript positions in `text`. The compiler engine counts a
/// column from the start of the node's first line, for both ends, in UTF-16
/// units (`getNodeLocation`), so a node that spans lines ends at its first
/// line's offset plus its end column.
fn location_offsets(text: &str, location: &SourceLocation) -> Option<(u32, u32)> {
    let (start, end) = (location.start_column?, location.end_column?);
    let line_start = line_start_utf16(text, location.start_line)?;
    (end >= start).then_some((line_start + start, line_start + end))
}

/// The UTF-16 offset a 1-based line starts at. Lines end at `\n`, `\r\n`,
/// `\r`, U+2028 and U+2029, as TypeScript counts them; a leading byte-order
/// mark is dropped, as TypeScript drops it.
fn line_start_utf16(text: &str, line: u32) -> Option<u32> {
    if line == 0 {
        return None;
    }
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut current = 1;
    let mut offset = 0u32;
    let mut chars = text.chars().peekable();
    while current < line {
        let c = chars.next()?;
        offset += c.len_utf16() as u32;
        match c {
            '\r' => {
                if chars.peek() == Some(&'\n') {
                    chars.next();
                    offset += 1;
                }
                current += 1;
            }
            '\n' | '\u{2028}' | '\u{2029}' => current += 1,
            _ => {}
        }
    }
    Some(offset)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cloud_storage::{ManifestTypeKind, ManifestTypeState, TypeEvidence};
    use crate::operation::OperationKey;

    fn entry(
        key: OperationKey,
        role: ManifestRole,
        kind: ManifestTypeKind,
        alias: &str,
        infer_kind: InferKind,
    ) -> TypeManifestEntry {
        TypeManifestEntry {
            key,
            role,
            type_kind: kind,
            type_alias: alias.to_string(),
            file_path: "src/a.ts".to_string(),
            line_number: 1,
            is_explicit: false,
            type_state: ManifestTypeState::Implicit,
            evidence: TypeEvidence {
                file_path: "src/a.ts".to_string(),
                span_start: None,
                span_end: None,
                expression_text: None,
                expression_line: None,
                line_number: 1,
                infer_kind,
                is_explicit: false,
                type_state: ManifestTypeState::Implicit,
                value_spans: Vec::new(),
            },
            resolved_definition: None,
            expanded_definition: None,
            primary_type_symbol: None,
            defined_in: None,
            any_provenance: Vec::new(),
            unwidened_definition: None,
            unwidened_out_of_budget: false,
            response_modes: None,
            stated_values: Default::default(),
            graphql_root: None,
            v1_before_demotion: None,
            anchor_origin: None,
            wire_check: None,
        }
    }

    fn ask(alias: &str, kind: InferKind, span: Option<(u32, u32)>) -> InferRequestItem {
        InferRequestItem {
            member: None,
            result: None,
            file_path: "/repo/src/a.ts".to_string(),
            line_number: 1,
            span_start: span.map(|s| s.0),
            span_end: span.map(|s| s.1),
            expression_text: None,
            expression_line: None,
            infer_kind: kind,
            alias: Some(alias.to_string()),
            param_name: None,
            route_path: None,
            at_registration: false,
            result_unanswered: false,
            through_call: None,
            handler_lines: None,
            place: None,
        }
    }

    fn answer(alias: &str, location: SourceLocation) -> InferredType {
        InferredType {
            alias: alias.to_string(),
            type_string: "unknown".to_string(),
            is_explicit: false,
            source_location: location,
            infer_kind: InferKind::CallResult,
            ..Default::default()
        }
    }

    fn no_file(_: &str) -> Option<String> {
        None
    }

    fn at(start_line: u32, start: u32, end: u32) -> SourceLocation {
        SourceLocation {
            file_path: "/repo/src/a.ts".to_string(),
            start_line,
            end_line: start_line,
            start_column: Some(start),
            end_column: Some(end),
        }
    }

    #[test]
    fn every_value_ask_stores_the_node_it_read() {
        let http = |role, kind, alias, infer| {
            entry(
                OperationKey::http("POST", "/orders"),
                role,
                kind,
                alias,
                infer,
            )
        };
        let topic = OperationKey::pubsub("orders.created");
        let mut manifest = vec![
            http(
                ManifestRole::Consumer,
                ManifestTypeKind::Request,
                "ConsumerBody",
                InferKind::RequestBody,
            ),
            http(
                ManifestRole::Consumer,
                ManifestTypeKind::Response,
                "ConsumerResult",
                InferKind::CallResult,
            ),
            entry(
                topic,
                ManifestRole::Consumer,
                ManifestTypeKind::Request,
                "Publish",
                InferKind::Expression,
            ),
            http(
                ManifestRole::Producer,
                ManifestTypeKind::Request,
                "ProducerBody",
                InferKind::RequestBody,
            ),
            http(
                ManifestRole::Producer,
                ManifestTypeKind::Response,
                "ProducerResponse",
                InferKind::ResponseBody,
            ),
        ];
        let infer = vec![
            ask("ConsumerBody", InferKind::RequestBody, Some((10, 20))),
            ask("ConsumerResult", InferKind::CallResult, Some((30, 40))),
            ask("Publish", InferKind::Expression, Some((50, 60))),
            ask("ProducerBody", InferKind::RequestBody, Some((70, 80))),
            ask("ProducerResponse", InferKind::ResponseBody, Some((90, 99))),
        ];
        store_read_places(
            &mut manifest,
            &infer,
            &[],
            &HashSet::new(),
            Path::new("/repo"),
            &no_file,
        );
        let places: Vec<_> = manifest
            .iter()
            .map(|e| (e.evidence.span_start, e.evidence.span_end))
            .collect();
        assert_eq!(
            places,
            vec![
                (Some(10), Some(20)),
                (Some(30), Some(40)),
                (Some(50), Some(60)),
                (None, None),
                (None, None),
            ],
            "consumer and payload asks place; an HTTP producer's registration ask never does"
        );
    }

    fn read_span(file: &str, start: u32, end: u32) -> crate::services::type_sidecar::ReadSpan {
        crate::services::type_sidecar::ReadSpan {
            file_path: file.to_string(),
            start,
            end,
        }
    }

    #[test]
    fn a_producer_entry_stores_each_value_its_answer_read() {
        let producer = |kind, alias, infer| {
            entry(
                OperationKey::http("GET", "/items"),
                ManifestRole::Producer,
                kind,
                alias,
                infer,
            )
        };
        let mut manifest = vec![
            producer(ManifestTypeKind::Response, "Sends", InferKind::ResponseBody),
            producer(ManifestTypeKind::Request, "Body", InferKind::RequestBody),
            producer(
                ManifestTypeKind::Response,
                "Stated",
                InferKind::ResponseBody,
            ),
            producer(
                ManifestTypeKind::Response,
                "Outside",
                InferKind::ResponseBody,
            ),
            producer(ManifestTypeKind::Response, "Bare", InferKind::ResponseBody),
        ];
        let infer: Vec<_> = ["Sends", "Body", "Stated", "Outside", "Bare"]
            .iter()
            .map(|alias| ask(alias, InferKind::ResponseBody, Some((1, 2))))
            .collect();
        let mut answers = vec![
            answer("Sends", at(1, 0, 1)),
            answer("Body", at(1, 0, 1)),
            answer("Stated", at(1, 0, 1)),
            answer("Outside", at(1, 0, 1)),
            answer("Bare", at(1, 0, 1)),
        ];
        // The absolute path carries a `/./` the way a root service's does.
        answers[0].read_spans = vec![
            read_span("/repo/./src/a.ts", 10, 20),
            read_span("/repo/src/handlers.ts", 30, 40),
        ];
        answers[1].read_spans = vec![read_span("/repo/src/a.ts", 5, 9)];
        answers[2].read_spans = vec![read_span("/repo/src/a.ts", 50, 60)];
        answers[3].read_spans = vec![
            read_span("/elsewhere/x.ts", 1, 2),
            read_span("/repo/src/a.ts", 7, 8),
        ];
        let explicit: HashSet<&str> = ["Stated"].into_iter().collect();
        store_read_places(
            &mut manifest,
            &infer,
            &answers,
            &explicit,
            Path::new("/repo"),
            &no_file,
        );
        let spans = |i: usize| {
            manifest[i]
                .evidence
                .value_spans
                .iter()
                .map(|v| (v.file_path.as_str(), v.span_start, v.span_end))
                .collect::<Vec<_>>()
        };
        assert_eq!(
            spans(0),
            vec![("src/a.ts", 10, 20), ("src/handlers.ts", 30, 40)]
        );
        assert_eq!(spans(1), vec![("src/a.ts", 5, 9)]);
        assert!(spans(2).is_empty(), "an explicit symbol entry wins");
        assert_eq!(
            spans(3),
            vec![("src/a.ts", 7, 8)],
            "a span outside the repo is dropped"
        );
        assert!(spans(4).is_empty(), "no read, no spans");
        assert_eq!(
            manifest[0].evidence.span_start, None,
            "the registration ask is still no place"
        );
    }

    /// `inbox:ping` listener and `order:placed` subscriber sources: the message
    /// parameter sits on line 2, after a two-unit character on line 1.
    const RECEIVE_SOURCE: &str =
        "\u{1F600};\nonPing(msg: OrderPlaced);\non({ id }: OrderPlaced);\n";

    fn receive_entry(key: OperationKey, alias: &str) -> TypeManifestEntry {
        entry(
            key,
            ManifestRole::Producer,
            ManifestTypeKind::Request,
            alias,
            InferKind::FunctionParam,
        )
    }

    fn param_ask(alias: &str) -> InferRequestItem {
        ask(alias, InferKind::FunctionParam, Some((900, 901)))
    }

    fn stored(entry: &TypeManifestEntry) -> Vec<(String, u32, u32)> {
        entry
            .evidence
            .value_spans
            .iter()
            .map(|v| (v.file_path.clone(), v.span_start, v.span_end))
            .collect()
    }

    fn run(
        manifest: &mut [TypeManifestEntry],
        infer: &[InferRequestItem],
        answers: &[InferredType],
    ) {
        let read = |_: &str| Some(RECEIVE_SOURCE.to_string());
        store_read_places(
            manifest,
            infer,
            answers,
            &HashSet::new(),
            Path::new("/repo"),
            &read,
        );
    }

    #[test]
    fn a_listener_entry_stores_the_span_of_its_message_parameter() {
        let mut manifest = vec![receive_entry(
            OperationKey::socket(
                "inbox:ping",
                crate::operation::SocketDirection::ClientToServer,
            ),
            "Ping",
        )];
        // `msg: OrderPlaced` on line 2: 2 units of line 1, `;`, `\n`, then
        // `onPing(` is 7 columns.
        run(
            &mut manifest,
            &[param_ask("Ping")],
            &[answer("Ping", at(2, 7, 23))],
        );
        assert_eq!(
            stored(&manifest[0]),
            vec![("src/a.ts".to_string(), 4 + 7, 4 + 23)]
        );
        assert_eq!(
            manifest[0].evidence.span_start, None,
            "the entry's own span stays as it was"
        );
    }

    #[test]
    fn a_subscriber_with_a_destructured_message_stores_the_binding_span() {
        let mut manifest = vec![receive_entry(
            OperationKey::pubsub("order:placed"),
            "Placed",
        )];
        // Line 3 starts at 4 + 26 = 30; the binding `{ id }: OrderPlaced`.
        run(
            &mut manifest,
            &[param_ask("Placed")],
            &[answer("Placed", at(3, 3, 22))],
        );
        assert_eq!(
            stored(&manifest[0]),
            vec![("src/a.ts".to_string(), 30 + 3, 30 + 22)]
        );
    }

    #[test]
    fn a_listener_whose_parameter_went_unanswered_stores_no_value_span() {
        let mut gone = param_ask("Gone");
        gone.result_unanswered = true;
        let mut at_site = param_ask("AtSite");
        at_site.at_registration = true;
        let mut manifest = vec![
            receive_entry(OperationKey::pubsub("order:placed"), "Gone"),
            receive_entry(OperationKey::pubsub("order:placed"), "AtSite"),
            receive_entry(OperationKey::pubsub("order:placed"), "NoAnswer"),
        ];
        run(
            &mut manifest,
            &[gone, at_site, param_ask("NoAnswer")],
            &[answer("Gone", at(2, 7, 23)), answer("AtSite", at(2, 7, 23))],
        );
        for entry in &manifest {
            assert!(stored(entry).is_empty(), "{}", entry.type_alias);
        }
    }

    #[test]
    fn an_http_handler_parameter_entry_stores_no_value_span() {
        let mut manifest = vec![receive_entry(
            OperationKey::http("POST", "/orders"),
            "Handler",
        )];
        run(
            &mut manifest,
            &[param_ask("Handler")],
            &[answer("Handler", at(2, 7, 23))],
        );
        assert!(stored(&manifest[0]).is_empty());
    }

    #[test]
    fn a_producer_entry_with_read_spans_keeps_them() {
        let mut manifest = vec![
            receive_entry(OperationKey::http("GET", "/items"), "Http"),
            receive_entry(OperationKey::pubsub("order:placed"), "Bus"),
        ];
        let mut answers = vec![answer("Http", at(2, 7, 23)), answer("Bus", at(2, 7, 23))];
        answers[0].read_spans = vec![read_span("/repo/src/a.ts", 10, 20)];
        answers[1].read_spans = vec![read_span("/repo/src/a.ts", 30, 40)];
        run(
            &mut manifest,
            &[param_ask("Http"), param_ask("Bus")],
            &answers,
        );
        assert_eq!(stored(&manifest[0]), vec![("src/a.ts".to_string(), 10, 20)]);
        assert_eq!(
            stored(&manifest[1]),
            vec![("src/a.ts".to_string(), 30, 40)],
            "read spans win; the parameter is not added"
        );
    }

    #[test]
    fn a_text_located_call_takes_the_place_its_answer_read() {
        // Line 2 starts after "é;\n" = 3 UTF-16 units; the call sits at
        // columns 4..12 of it.
        let source = "é;\n    api.go();\n";
        let read = |_: &str| Some(source.to_string());
        let mut manifest = vec![entry(
            OperationKey::http("GET", "/x"),
            ManifestRole::Consumer,
            ManifestTypeKind::Response,
            "ByText",
            InferKind::CallResult,
        )];
        let mut text_ask = ask("ByText", InferKind::CallResult, None);
        text_ask.expression_text = Some("api.go()".to_string());
        text_ask.expression_line = Some(2);
        let answers = [answer("ByText", at(2, 4, 12))];
        store_read_places(
            &mut manifest,
            &[text_ask],
            &answers,
            &HashSet::new(),
            Path::new("/repo"),
            &read,
        );
        let evidence = &manifest[0].evidence;
        assert_eq!(
            (evidence.span_start, evidence.span_end),
            (Some(3 + 4), Some(3 + 12))
        );
        assert_eq!(evidence.expression_text.as_deref(), Some("api.go()"));
    }

    #[test]
    fn stored_call_locators_replay_the_same_calls() {
        use crate::engine::type_compat_v2::{consumer_call_locators, stored_call_locators};
        let call = |alias: &str, unanswered: bool| {
            let mut a = ask(alias, InferKind::CallResult, None);
            a.expression_text = Some("api.go()".to_string());
            a.expression_line = Some(2);
            a.result_unanswered = unanswered;
            a
        };
        let consumer = |alias: &str| {
            entry(
                OperationKey::http("GET", "/x"),
                ManifestRole::Consumer,
                ManifestTypeKind::Response,
                alias,
                InferKind::CallResult,
            )
        };
        let infer = [call("Live", false), call("Gone", true)];
        let mut manifest = vec![consumer("Live"), consumer("Gone")];
        let source = "\n    api.go();\n";
        let read = |_: &str| Some(source.to_string());
        let answers = [answer("Live", at(2, 4, 12))];
        store_read_places(
            &mut manifest,
            &infer,
            &answers,
            &HashSet::new(),
            Path::new("/repo"),
            &read,
        );
        let mut now: Vec<_> = stored_call_locators(&manifest, Path::new("/repo"))
            .into_keys()
            .collect();
        now.sort();
        let mut before: Vec<_> = consumer_call_locators(&infer).into_keys().collect();
        before.sort();
        assert_eq!(
            now, before,
            "the stored blob replays the calls the scan retyped"
        );
        assert_eq!(now, vec!["Live".to_string()]);
    }

    /// The span stored on a text-located call names the node its answer read,
    /// not the call the text finds, so the replay keeps locating it by text.
    #[test]
    fn a_text_located_call_replays_to_the_same_node() {
        use crate::engine::type_compat_v2::{consumer_call_locators, stored_call_locators};
        let mut text_ask = ask("T", InferKind::CallResult, None);
        text_ask.expression_text = Some("api.go()".to_string());
        text_ask.expression_line = Some(2);
        let mut manifest = vec![entry(
            OperationKey::http("GET", "/x"),
            ManifestRole::Consumer,
            ManifestTypeKind::Response,
            "T",
            InferKind::CallResult,
        )];
        let read = |_: &str| Some("\n    api.go();\n".to_string());
        store_read_places(
            &mut manifest,
            &[text_ask.clone()],
            &[answer("T", at(2, 4, 12))],
            &HashSet::new(),
            Path::new("/repo"),
            &read,
        );
        assert_eq!(manifest[0].evidence.span_start, Some(5));
        let stored = stored_call_locators(&manifest, Path::new("/repo"));
        let scanned = consumer_call_locators(&[text_ask]);
        assert_eq!(stored["T"].span_start, None);
        assert_eq!(stored["T"].span_start, scanned["T"].span_start);
        assert_eq!(stored["T"].expression_text, scanned["T"].expression_text);
        assert_eq!(stored["T"].expression_line, scanned["T"].expression_line);
    }

    /// A call result asked by line alone (no span, no text) is not located
    /// on main, and stays out of the replay: an answer-derived span would aim
    /// the replay at the result node, not the call.
    #[test]
    fn a_line_only_call_result_stays_unplaced_and_unreplayed() {
        use crate::engine::type_compat_v2::stored_call_locators;
        let mut manifest = vec![entry(
            OperationKey::http("GET", "/x"),
            ManifestRole::Consumer,
            ManifestTypeKind::Response,
            "LineOnly",
            InferKind::CallResult,
        )];
        let line_only = ask("LineOnly", InferKind::CallResult, None);
        let read = |_: &str| Some("\n    api.go();\n".to_string());
        let answers = [answer("LineOnly", at(2, 4, 12))];
        store_read_places(
            &mut manifest,
            &[line_only],
            &answers,
            &HashSet::new(),
            Path::new("/repo"),
            &read,
        );
        assert_eq!(manifest[0].evidence.span_start, None);
        assert!(stored_call_locators(&manifest, Path::new("/repo")).is_empty());
    }

    #[test]
    fn an_unanswered_call_result_is_not_placed() {
        let mut manifest = vec![entry(
            OperationKey::http("GET", "/x"),
            ManifestRole::Consumer,
            ManifestTypeKind::Response,
            "Gone",
            InferKind::CallResult,
        )];
        let mut gone = ask("Gone", InferKind::CallResult, Some((1, 2)));
        gone.result_unanswered = true;
        store_read_places(
            &mut manifest,
            &[gone],
            &[],
            &HashSet::new(),
            Path::new("/repo"),
            &no_file,
        );
        assert_eq!(manifest[0].evidence.span_start, None);
    }

    #[test]
    fn line_starts_count_utf16_units_and_every_terminator() {
        let text = "\u{feff}a😀\r\nb\rc\u{2028}d\ne";
        // a(1) 😀(2) \r\n(2) -> line 2 at 5; b\r -> line 3 at 7; c  -> 4 at 9; d\n -> 5 at 11.
        assert_eq!(line_start_utf16(text, 1), Some(0));
        assert_eq!(line_start_utf16(text, 2), Some(5));
        assert_eq!(line_start_utf16(text, 3), Some(7));
        assert_eq!(line_start_utf16(text, 4), Some(9));
        assert_eq!(line_start_utf16(text, 5), Some(11));
        assert_eq!(line_start_utf16(text, 6), None);
    }
}
