// Turning a check payload into lines a model reads.
//
// Shape, from the design (§4.4) and carried by both hooks: locations first,
// boundary last, one line per item. The boundary wording is a port of
// `ServiceBoundary::lines` in src/boundary.rs, so the CLI, the PR comment and
// this hook say the same sentence about the same count.

import {
  connectedItems,
  operationLabel,
  problemItems,
  propertyList,
  statedMoved,
  type Boundary,
  type ChangedResult,
  type CheckItem,
  type CheckResult,
  type Counted,
  type Counterpart,
  type RunningScan,
  type StatusResult,
  type StatusService,
} from "./contract.ts";
import type { FactsProject, GenerationGap, SyncRecord, SyncedRepo } from "./hosted-snapshot.ts";
import path from "node:path";

/** How many item lines one hook message carries before it says how many are left. */
export const MAX_ITEM_LINES = 12;
/** How many counterpart sites one item line names before the same. */
export const MAX_COUNTERPARTS = 4;
/** How many uses lines one hook message carries before it says how many are left. */
export const MAX_USE_LINES = 8;

export function shortHash(commit: string | undefined): string {
  if (!commit) return "an unknown commit";
  return commit.slice(0, 7);
}

function firstReason(count: Counted): string {
  const first = count.reasons?.[0];
  if (!first) return "";
  return count.total > 1 ? ` (e.g. ${first})` : ` (${first})`;
}

/**
 * The boundary as the CLI prints it: one line per thing the scan could not
 * classify, and nothing for the ones it classified all of.
 */
export function boundaryLines(boundary: Boundary | undefined, service: string | undefined): string[] {
  if (!boundary) return [];
  const who = service ?? "this workspace";
  // Local mode dispatches nothing to the analyzer, so the count is 0 on every
  // laptop index and the clause would be noise on every edit. The commit is
  // the part of the header that always says something.
  const attempted = boundary.files_attempted ?? 0;
  const out: string[] = [
    attempted > 0
      ? `${who} at ${shortHash(boundary.commit_hash)}: ${attempted} file(s) sent to the analyzer`
      : `${who} at ${shortHash(boundary.commit_hash)}`,
  ];
  const push = (count: Counted | undefined, what: string): void => {
    if (!count || count.total === 0) return;
    out.push(`  ${count.total} ${what}${firstReason(count)}`);
  };
  push(boundary.files_lost, "file(s) the analyzer never answered for");
  const unparsed = boundary.files_not_parsed;
  if (unparsed && unparsed.total > 0) {
    const paths = (unparsed.reasons ?? []).map((reason) => reason.replace(/: does_not_parse$/, ""));
    const named = paths.slice(0, 2).join(", ");
    const rest = unparsed.total - Math.min(2, paths.length);
    const where = named ? ` (${named}${rest > 0 ? ` and ${rest} more` : ""})` : "";
    out.push(
      `  ${unparsed.total} file(s) did not parse${where}: the index states nothing from ${unparsed.total === 1 ? "it" : "them"}, so treat a route or call missing there as a gap in the index, not a finding.`,
    );
  }
  push(
    boundary.consumers_not_resolved,
    "call site(s) that named a client member and did not resolve to it",
  );
  push(boundary.sdk_unresolved, "SDK call(s) that produced no edge");
  push(boundary.unknown_call_paths, "indexed call(s) whose path no producer may claim");
  push(boundary.routes_without_response_type, "route(s) with no resolved response type");
  push(boundary.routes_without_body, "route(s) that send no response body (not counted above)");
  push(boundary.calls_without_expected_type, "call(s) with no resolved expected type");
  push(boundary.unread_sites, "call site(s) Carrick could not resolve to a target; a row may be a call inside the service");
  if ((boundary.model_only_rows ?? 0) > 0) {
    out.push(
      `  ${boundary.model_only_rows} row(s) only the model states (${boundary.model_rows_joined ?? 0} joined a deterministic row)`,
    );
  }
  if ((boundary.model_endpoints_discarded_in_claimed_modules ?? 0) > 0) {
    out.push(
      `  ${boundary.model_endpoints_discarded_in_claimed_modules} model endpoint(s) dropped in modules a routing convention claims`,
    );
  }
  push(
    boundary.model_endpoints_dropped_unanchored,
    "route(s) found by analysis but left out of the index: their registration site could not be located",
  );
  // One event, one line: the stage when the scan recorded one, otherwise the
  // sentence it wrote about the same event (carrick#997 item 3).
  if (boundary.types_degraded) {
    out.push(
      `  types degraded at ${boundary.types_degraded.stage ?? "an unnamed stage"}: ${boundary.types_degraded.detail ?? "no detail"}`,
    );
  } else if (boundary.type_extraction_status) {
    out.push(`  warning: ${boundary.type_extraction_status}`);
  }
  if (boundary.bare_checkout) {
    out.push("  types captured on a bare checkout: anything through a dependency is `any`");
  }
  return out;
}

/**
 * The boundary for one payload: the CLI's own lines when it sent them,
 * otherwise this port of `ServiceBoundary::lines`.
 *
 * `boundary_lines` is printed exactly as it arrives, so the hook, the
 * diagnostic and `carrick check` in a terminal say the same sentence about the
 * same count. Nothing here reformats or re-orders it.
 */
export function boundaryFor(result: CheckResult): string[] {
  if (result.boundary_lines?.length) return result.boundary_lines;
  const counts = boundaryLines(result.boundary, result.service);
  // `boundary_note` is the sentence about what a local index cannot hold at
  // all, and it leads the CLI's own lines, so it leads these too.
  if (result.boundary_note) return [result.boundary_note, ...counts];
  return counts;
}

function counterpartText(counterparts: Counterpart[]): string {
  const shown = counterparts.slice(0, MAX_COUNTERPARTS);
  const rendered = shown
    .map((counterpart) => {
      const place = counterpart.file
        ? `${counterpart.file}${counterpart.line ? `:${counterpart.line}` : ""}`
        : "an unnamed file";
      const where = counterpart.line_note ? `${place} (${counterpart.line_note})` : place;
      return counterpart.service ? `${counterpart.service} ${where}` : where;
    })
    .join(", ");
  const rest = counterparts.length - shown.length;
  return rest > 0 ? `${rendered}, and ${rest} more` : rendered;
}

/**
 * What to call the other side. A `peer` is a shared external contract, so it
 * gets no producer/consumer word: the locations are the whole answer.
 */
function roleLabel(counterparts: Counterpart[]): string {
  const roles = new Set(counterparts.map((counterpart) => counterpart.role));
  if (roles.size === 1 && roles.has("consumer")) return "Consumers";
  if (roles.size === 1 && roles.has("producer")) return "Producers";
  if (roles.size === 1 && roles.has("peer")) return "Same contract in";
  return "Counterparts";
}

/** `[fact]` or `[candidate, model]`: R1's label, plus what produced the row. */
function sourceLabel(item: CheckItem): string {
  const parts: string[] = [];
  if (item.source) parts.push(item.source);
  if (item.resolution_source) parts.push(item.resolution_source);
  return parts.length ? ` [${parts.join(", ")}]` : "";
}

/**
 * The verdict state in words. It is the type layer's word and only that: it
 * says nothing about freshness, which `stale` and `changed_since_index` carry.
 */
export function stateWord(state: string | undefined): string {
  if (state === "not_checked") return "no type verdict";
  if (state === "unresolved") return "no usable type on one side, so nothing is claimed";
  if (state === "resolved") return "compiler-compared";
  return state ?? "";
}

/**
 * The two shapes a mismatch is about, in one sentence, or null where the
 * payload does not hold them (carrick#1033).
 *
 * Both surfaces print this: the LSP diagnostic and the post-edit hook line.
 * The compiler compared two shapes during the scan, and a line that states
 * only the outcome makes the reader open the counterpart file to learn what it
 * expected.
 *
 * The sentence is built from the direction and nothing else. The direction's
 * payload IS the actual type — the producer's response, or the consumer's
 * request body — and the side that reads that payload is the one named with
 * the type it declares. So the roles swap with the direction, and the row's
 * own side decides whether the counterpart is the reader (named by service and
 * location) or the sender (named the same way, with the row itself as the
 * reader).
 *
 * A counterpart is NAMED only when exactly one of them carries the role in
 * question. A route with two consumers takes its verdict from the first
 * finding that names the operation, so naming one of them would state that
 * THAT consumer reads the type — which the payload does not say. The
 * unchanged Counterparts line lists them all.
 *
 * A socket event or a pub/sub topic has no request or response half, so the
 * CLI states its sender in `sent_by` (decided once, `typed_sides` in
 * `src/local_mode/join.rs`, carrick#4770), and the sentence names the two sides
 * from that field and never from the direction: the sending code sends, the
 * listener expects.
 */
export function typedMismatchClause(item: CheckItem): string | null {
  const direction = item.direction;
  const actual = item.actual_type;
  const expected = item.expected_type;
  if (!actual || !expected) return null;
  if (direction !== "request" && direction !== "response") return null;
  // The clause replaces the result and state words, so it is used only where
  // those words are exactly "the compiler compared these two and they differ".
  if (item.verdict?.state !== "resolved" || item.verdict?.result !== "type_mismatch") return null;

  const rowSide = item.kind === "route" ? "producer" : item.kind === "call" ? "consumer" : null;
  const site = (role: string): string | null => {
    const named = (item.counterparts ?? []).filter((counterpart) => counterpart.role === role);
    if (named.length !== 1) return null;
    const only = named[0];
    if (!only?.file) return null;
    const where = `${only.file}${only.line ? `:${only.line}` : ""}`;
    return only.service ? `${only.service} ${where}` : where;
  };

  if (item.sent_by === "producer" || item.sent_by === "consumer") {
    const sender = item.sent_by;
    const reader = sender === "producer" ? "consumer" : "producer";
    if (rowSide === reader) {
      const from = site(sender);
      return `${from ? `code at ${from}` : "other code"} sends ${actual}; this code expects ${expected}`;
    }
    const at = site(reader);
    return `this code sends ${actual}; ${at ? `code at ${at}` : "other code"} expects ${expected}`;
  }

  const verb = direction === "response" ? "reads" : "expects";
  const sender = direction === "response" ? "producer" : "consumer";
  const reader = direction === "response" ? "consumer" : "producer";
  const payload = `${direction} is ${actual}`;

  if (rowSide === reader) {
    const from = site(sender);
    const lead = from ? `${payload} from ${sender} at ${from}` : payload;
    return `${lead}, this ${item.kind} ${verb} ${expected}`;
  }
  const at = site(reader);
  return at
    ? `${payload}, ${reader} at ${at} ${verb} ${expected}`
    : `${payload}, a ${reader} ${verb} ${expected}`;
}

/**
 * What is known about the contract at this row.
 *
 * `result` is null wherever the state is the whole statement, so there is no
 * result word to print and the state carries the line. Where both are present
 * the state qualifies the result, because `method_mismatch` with no type
 * verdict behind it is a different claim from a compiler-compared mismatch.
 */
function verdictText(item: CheckItem): string {
  if (!item.verdict) return "";
  const typed = typedMismatchClause(item);
  // The typed sentence stands in for the result word, and the compiler's own
  // reason follows it as its own segment rather than being lost.
  if (typed) return ` ${typed}`;
  const { state, result, detail } = item.verdict;
  const head =
    result == null
      ? stateWord(state)
      : state === "resolved"
        ? result
        : `${result} (${stateWord(state)})`;
  if (!head) return detail ? ` ${detail}` : "";
  return detail ? ` ${head}: ${detail}` : ` ${head}`;
}

/** One line for one route or call: where it is, what it is, what is known about it. */
export function itemLine(
  item: CheckItem,
  file: string | undefined,
  options: { locatorsOnly?: boolean; withholdLine?: boolean } = {},
): string {
  // The row's line is the index's. In a file the tree has moved past, and no
  // re-check read, it points at other code: name the file, not a line.
  const where = options.withholdLine
    ? `${file ?? "this file"}`
    : `${file ?? "this file"}:${item.line ?? 1}:${item.col ?? 1}`;
  const operation = operationLabel(item);
  const counterparts = item.counterparts ?? [];
  // Locators only (carrick#2069): where the row is, what it is, and who is on
  // the other side. The Read hook has no edit to judge, so no verdict words.
  if (options.locatorsOnly) {
    const head = `- ${where} ${item.kind}${operation ? ` ${operation}` : ""}`;
    return counterparts.length
      ? `${head}. ${roleLabel(counterparts)}: ${counterpartText(counterparts)}`
      : head;
  }
  const segments = [
    `- ${where} ${item.kind}${operation ? ` ${operation}` : ""}${sourceLabel(item)}${verdictText(item)}`,
  ];
  // The typed sentence replaced the result word and the detail with it, so the
  // compiler's reason follows as its own segment (carrick#1033).
  if (typedMismatchClause(item) && item.verdict?.detail) segments.push(item.verdict.detail);
  if (item.evidence) segments.push(`Read off ${item.evidence}`);
  if (counterparts.length) {
    segments.push(`${roleLabel(counterparts)}: ${counterpartText(counterparts)}`);
  }
  return segments.map((segment) => segment.replace(/\.+$/, "")).join(". ");
}

/** Problem lines one edit's message carries before it counts the rest. */
export const MAX_EDIT_PROBLEMS = 3;

/** Rows outside the edited file that one edit may name (`recheck.moved`). */
export const MAX_MOVED_ROWS = 3;

/**
 * The rows outside the edited file that this edit moved and the CLI stated
 * (`recheck.moved` rows marked `stated`): one line each, naming the row and,
 * for a pair, its counterpart. A row the index never judged is never stated.
 */
export function movedLines(result: CheckResult): string[] {
  const moved = statedMoved(result);
  const lines = moved.slice(0, MAX_MOVED_ROWS).flatMap((row) => {
    const at = `${row.file}${row.line ? `:${row.line}` : ""}`;
    const what = `${row.role} ${row.method} ${row.path}`;
    if (row.after === "no_route") {
      return [cutLine(`- ${at}: this ${what} matched a route in the index and this edit left it with none.`)];
    }
    const other = row.counterparts.length > 0 ? ` against ${row.counterparts.join(", ")}` : "";
    // An early row (it carries its copy of main) is the compiler's clean pass on the working tree, never an index verdict (T2 P2.4);
    // one that already stood at the previous edit makes no claim about before it.
    const agreed = row.main_commit === undefined ? "agreed in the index and now reads" : row.standing ? "now reads" : "agreed before the edit and now reads";
    // carrick#4721: a narrowed check makes no claim about before the edit (the gate text can already hold an edit) and names what it left out.
    const verdict = row.other_build
      ? `reads ${row.after} now; the index was built by another carrick version, so this edit may not be the cause`
      : row.narrowed !== undefined && row.narrowed.length > 0
        ? `now reads ${row.after}, with ${propertyList(row.narrowed)} left out because ${row.narrowed.length === 1 ? "it" : "they"} already differed from the caller's type`
        : `${agreed} ${row.after}`;
    // A request row (carrick#5284) is the route's body read against its callers' sent bodies.
    const subject = row.direction === "request" ? `this ${what} against the request body ${row.counterparts.length > 0 ? `sent from ${row.counterparts.join(", ")}` : "its callers send"}` : `this ${what}${other}`;
    return [cutLine(`- ${at}: ${subject} ${verdict}.`), ...causeLines(row, result), ...heldCopyLines(row, row.role === "route")];
  });
  if (moved.length > MAX_MOVED_ROWS) {
    lines.push(`- and ${moved.length - MAX_MOVED_ROWS} more rows outside this file moved: \`carrick check --changed\` lists them.`);
  }
  return lines;
}
/**
 * An early row's cause line (carrick#5281): where the break's field is written, only when that is a file other than the
 * edited one (the row's own line already points into the edited file). The edited file is `result.repo` + `result.file`
 * (both real, `earlyResult`); the cause's path is printed relative to the repo, as a row's own file is. Nothing without
 * a cause or a repo, so every row part 2 or the CLI states reads as before.
 */
function causeLines(row: Pick<CheckItem, "cause">, result: Pick<CheckResult, "repo" | "file">): string[] {
  const { cause } = row;
  if (cause === undefined || result.repo === undefined || result.file === undefined) return [];
  if (path.resolve(result.repo, result.file) === cause.path) return [];
  const at = `${path.relative(result.repo, cause.path)}:${cause.line}`;
  const text =
    cause.kind === "field"
      ? `The value's '${cause.field}' is set at ${at}.`
      : cause.kind === "variable"
        ? `The value is the variable set at ${at}.`
        : `The value is the object at ${at}, which has no '${cause.field}'.`;
  return [cutLine(`  ${text}`)];
}

/**
 * An early row's copy line (T2, R3): which copy of the other side the compiler
 * read. A row whose other side this session edited never reaches here
 * (`withoutStaleCopyBreaks`, hook/late.ts). Its own line, so the line cap never
 * cuts it. Nothing for a row part 2 or the CLI states: it carries no `main_commit`.
 */
function heldCopyLines(row: Pick<CheckItem, "main_commit">, caller: boolean): string[] {
  if (row.main_commit === undefined) return [];
  return [cutLine(`  The ${caller ? "caller's" : "other"} side was read from main ${row.main_commit === null ? "as of the last index" : `at ${row.main_commit.slice(0, 7)}`}.`)];
}

/** How long one problem line of an edit's message may run before it is cut. */
export const MAX_EDIT_LINE_CHARS = 400;

function cutLine(text: string): string {
  return text.length <= MAX_EDIT_LINE_CHARS ? text : `${text.slice(0, MAX_EDIT_LINE_CHARS - 3)}...`;
}

/**
 * Whether the items describe the file as it is on disk now: the file has not
 * moved past the index, a re-check answered from the working tree, or the
 * file is gone (its rows then say what the deletion leaves behind).
 */
export function answersTheEdit(result: CheckResult): boolean {
  if (!result.stale || result.deleted) return true;
  const ran = result.recheck?.ran;
  return ran !== undefined && ran !== "none";
}

/** Services a stale re-check line names before it counts the rest. */
const MAX_STALE_SERVICES = 3;

/** "N services connected to <subject> by import or operation were judged at their indexed version (a, b, and K more)". */
export function staleClause(stale: readonly string[], subject: string): string {
  const names = stale.slice(0, MAX_STALE_SERVICES).join(", ");
  const more = stale.length > MAX_STALE_SERVICES ? `, and ${stale.length - MAX_STALE_SERVICES} more` : "";
  return stale.length === 1
    ? `1 service connected to ${subject} by import or operation was judged at its indexed version (${names})`
    : `${stale.length} services connected to ${subject} by import or operation were judged at their indexed version (${names}${more})`;
}

/** Operations a Stop line names before it counts the rest. */
const MAX_NAMED_OPERATIONS = 3;

/** One checked operation, as a clause: "GET /users/:id at api/users.ts:12". */
function operationClause(item: CheckItem, where: string): string {
  const op = `${item.method ?? ""} ${item.path ?? ""}`.trim();
  const at = `${where}${item.line ? `:${item.line}` : ""}`;
  return item.kind === "call" ? `a call to ${op} at ${at}` : `${op} at ${at}`;
}

/** Up to three clauses, then "and N more". */
function namedOperations(clauses: readonly string[]): string {
  const shown = clauses.slice(0, MAX_NAMED_OPERATIONS).join("; ");
  const more = clauses.length - MAX_NAMED_OPERATIONS;
  return more > 0 ? `${shown}; and ${more} more` : shown;
}

/**
 * The Stop hook's words for a change whose every edited file a per-file
 * re-check answered after its last edit (carrick#3466). It speaks only with
 * something to say:
 * - problems: a header and the problem and moved lines of `fresh` (the
 *   answers this Stop delivers; the others were printed when they landed);
 * - judged operations with no problem: one line naming them (the answer does
 *   not say which operations the edit touched, so the line says they are in
 *   the edited files, never that the session changed them);
 * - no route or call in any edited file: nothing.
 * `key` is the sorted list of the operations a clean or not-checked line
 * names, so the caller prints the same set once; null when problems print.
 */
export function sessionCheckedLines(
  covered: ReadonlyArray<{ result: CheckResult; where: string }>,
  fresh: ReadonlyArray<{ result: CheckResult; where: string }>,
): { text: string; key: string | null } {
  const results = covered.map((entry) => entry.result);
  const files = results.length;
  const services = [...new Set(results.map((result) => result.service).filter((s): s is string => Boolean(s)))];
  const where = services.length > 0 ? ` (${services.join(", ")})` : "";
  const problems = results.reduce((total, result) => total + problemItems(result).length, 0);

  const lines: string[] = [];
  for (const { result, where: file } of fresh) {
    const gone = result.deleted ? deletedLine(result, file) : null;
    if (gone !== null) lines.push(gone);
    const found = problemItems(result).sort((a, b) => (a.line ?? 0) - (b.line ?? 0));
    for (const item of found.slice(0, MAX_EDIT_PROBLEMS)) lines.push(cutLine(itemLine(item, file)));
    const hidden = found.length - Math.min(found.length, MAX_EDIT_PROBLEMS);
    if (hidden > 0) lines.push(`- and ${hidden} more: \`carrick check ${file}\` lists them.`);
    lines.push(...movedLines(result));
  }
  if (problems > 0 || lines.length > 0) {
    const tail = problems > 0 ? `${problems} contract ${problems === 1 ? "problem" : "problems"}` : "this change affects other code";
    return {
      text: [`Carrick checked the ${files} ${files === 1 ? "file" : "files"} this session edited${where}: ${tail}.`, ...lines].join("\n"),
      key: null,
    };
  }

  type Named = { clause: string; id: string };
  const judged: Named[] = [];
  for (const { result, where: file } of covered) {
    const named = (item: CheckItem): Named => ({
      clause: operationClause(item, file),
      id: `${file}|${item.kind}|${item.method ?? ""}|${item.path ?? ""}`,
    });
    const items = result.items ?? [];
    if (judgedAnyPair(result)) {
      judged.push(...items.filter((item) => item.verdict?.state === "resolved" && item.verdict.result === "compatible").map(named));
    }
  }
  const out: string[] = [];
  const noun = (n: number) => `${n} ${n === 1 ? "operation" : "operations"}`;
  if (judged.length > 0) {
    out.push(
      `Carrick checked ${noun(judged.length)} in ${files === 1 ? "the file" : "files"} edited this session (${namedOperations(judged.map((n) => n.clause))}): both sides agree.`,
    );
  }
  if (out.length === 0) return { text: "", key: null };
  const key = judged.map((n) => n.id).sort().join("\n");
  return { text: out.join("\n"), key };
}

/** What a background `check --changed` found: its problem lines, or "" when it found none. */
export function changedLines(changed: ChangedResult): string {
  const head = "Carrick ran `carrick check --changed` for this session's change";
  const files = `${changed.files} changed ${changed.files === 1 ? "file" : "files"}`;
  // The problems a plain `check --changed` lists (`stated`): the rule the
  // per-file lines follow, so the two never differ. One resting on an index
  // another build wrote is stated though the run exits 2.
  const failing = changed.problems.filter((problem) => problem.stated === true);
  if (failing.length > 0) {
    const lines = [
      `${head}: ${failing.length} contract ${failing.length === 1 ? "problem" : "problems"} in ${files}.`,
    ];
    for (const problem of failing.slice(0, MAX_EDIT_PROBLEMS)) {
      const at = `${problem.file}${problem.line ? `:${problem.line}` : ""}`;
      const other = problem.other.length > 0 ? ` (against ${problem.other.join(", ")})` : "";
      lines.push(cutLine(`- ${at} ${problem.role} ${problem.method} ${problem.path}: ${problem.reason.replace(/\.+$/, "")}${other}.`));
    }
    if (failing.length > MAX_EDIT_PROBLEMS) {
      lines.push(`- and ${failing.length - MAX_EDIT_PROBLEMS} more: \`carrick check --changed\` lists them.`);
    }
    return lines.join("\n");
  }
  // A run with no stated problem, and a run that gave no answer, say nothing:
  // only a problem is worth the agent's attention (hook-wording audit T3).
  return "";
}

/** The line for a deleted file, or null when the index held no rows for it: nothing to tell. */
function deletedLine(result: CheckResult, where: string): string | null {
  if ((result.items ?? []).length === 0) return null;
  const consumers = (result.items ?? []).reduce(
    (total, item) => total + (item.counterparts ?? []).length,
    0,
  );
  return `Carrick: ${where} is gone from disk and the index still holds ${(result.items ?? []).length} row(s) for it, with ${consumers} counterpart(s) still on the other side.`;
}

/**
 * Whether the answer says no re-check ran: the file matches the index, or a
 * warranted re-check did not finish. The CLI sends `recheck` on every
 * `--recheck` read, so a `none` there is its statement that nothing ran.
 */
function recheckDidNotRun(result: CheckResult): boolean {
  return result.recheck?.ran === "none";
}

/**
 * Whether the answer holds a type verdict: a pair the compiler compared, whose
 * result is `compatible` or a mismatch. `not_checked` and `unresolved` rows
 * are pairs nobody judged, so a file with only those has no type verdict.
 */
function judgedAnyPair(result: CheckResult): boolean {
  return (result.items ?? []).some(
    (item) => item.verdict?.state === "resolved" && item.verdict.result != null,
  );
}

/** Why no pair was judged, in the words the index recorded, else a plain statement. */
function notJudgedReason(result: CheckResult): string {
  // The build's own statement first: a type check that did not run is the
  // cause of every unjudged pair, whatever the boundary says (carrick#3204).
  const stated = result.type_check;
  if (stated && !stated.ran && stated.reason) return stated.reason.replace(/\.+$/, "");
  const boundary = result.boundary;
  const degraded = boundary?.types_degraded;
  if (degraded?.detail) return degraded.detail.replace(/\.+$/, "");
  if (boundary?.type_extraction_status) return boundary.type_extraction_status.replace(/\.+$/, "");
  // Pairs the index compared whose sides did not resolve to a usable type.
  const unresolved = (result.items ?? []).filter((item) => item.verdict?.state === "unresolved").length;
  if (unresolved > 0) {
    return unresolved === 1
      ? "1 pair was compared but did not resolve"
      : `${unresolved} pairs were compared but none resolved`;
  }
  return "no pair in this file was compared";
}

/**
 * The first line of an edit's message, or `null` when the edit has no finding
 * to head: a clean file, a file that matches the index and a file no
 * re-check answered for are all silent (hook-wording audit T4, 568 firings and
 * no finding). A header exists only to introduce a problem or a moved row.
 */
function headline(result: CheckResult, where: string, problems: number, late: boolean, early: boolean): string | null {
  const moved = movedLines(result).length > 0;
  if (early) return earlyHeadline(where, problems, moved ? statedMoved(result).map((row) => row.role) : [], late);
  if (problems === 0) return moved ? `Carrick re-checked ${where} after ${late ? "your earlier edit to it" : "this edit"}; rows elsewhere moved:` : null;
  const count = `${problems} contract ${problems === 1 ? "problem" : "problems"}`;
  if (recheckDidNotRun(result)) return `Carrick: ${where}: ${count}.`;
  const stale = result.recheck?.scope?.stale ?? [];
  // A service connected to this file by import or operation was judged at a version that
  // predates the work, so the problems are stated for what was re-read; the Stop hook queues
  // `check --changed` for it (carrick#3466).
  if (stale.length > 0) return `Carrick re-checked ${where}: ${count} in what it re-read; ${staleClause(stale, "this edit")}.`;
  return `Carrick re-checked ${where} after ${late ? "your earlier edit to it" : "this edit"}: ${count}.`;
}

/**
 * The headline of an early answer (part 3, B1): the held compiler engine's
 * check of an HTTP route's response, which the full re-check later confirms or
 * corrects (`hook/confirm.ts`). Null when it states no break.
 */
function earlyHeadline(where: string, problems: number, movedRoles: string[], late: boolean): string | null {
  const after = late ? "your earlier edit to it" : "this edit";
  if (problems > 0) return `Carrick's compiler engine checked ${where} after ${after}: ${problems} contract ${problems === 1 ? "problem" : "problems"}.`;
  if (movedRoles.length === 0) return null;
  // The noun follows the moved rows' roles.
  const what = movedRoles.every((r) => r === "call") ? "calls" : movedRoles.some((r) => r === "call") ? "routes and calls" : "routes";
  return `Carrick's compiler engine checked ${where} after ${after}; ${what} in other files broke:`;
}

/**
 * The line for an early break the full re-check found compatible (part 3, B1):
 * the earlier line no longer holds.
 */
export function correctionLine(where: string, label: string): string {
  return `Carrick: the full re-check of ${where} found ${label} compatible, so the compiler engine's earlier problem for it no longer applies.`;
}

/**
 * The PostToolUse context, or `null` for an error payload.
 *
 * Only what this edit changed or what needs action, a few lines at most: on a
 * large repo the index's stored verdicts for one file ran to 8.7 KB per edit,
 * every one of them about rows the edit did not touch. So:
 *
 * - A file the re-check did not answer for, or one that matches the index:
 *   nothing, and no stored verdict, because those describe the file before
 *   the edit. The Stop hook names a gap once.
 * - A file answered from the working tree: its problems (a result other than
 *   `compatible`), at most three, and nothing about the rows that are fine.
 * - `options.early`: the answer is the held compiler engine's early one
 *   (part 3, B1); only the headline differs.
 * - Then, unless `options.uses` is `false`, one line counting who uses this
 *   file from elsewhere (carrick#2067); the hook shows it once per file per
 *   session, and the uses themselves are the Read hook's to list.
 *
 * A clean file prints nothing. Silence is the answer: 568 clean firings
 * carried no information and cost the reader attention.
 */
export function renderPostToolUse(
  result: CheckResult,
  displayFile?: string,
  options: { uses?: boolean; late?: boolean; early?: boolean } = {},
): string | null {
  if (result.error) return null;
  // `result.file` is relative to the repo that owns it, so the caller's own
  // workspace-relative path is the one a reader can open; it wins when given.
  const where = displayFile ?? result.file ?? "this file";
  const lines: string[] = [];
  if (answersTheEdit(result)) {
    const problems = problemItems(result).sort((a, b) => (a.line ?? 0) - (b.line ?? 0));
    if (result.deleted) {
      const gone = deletedLine(result, where);
      if (gone !== null) lines.push(gone);
    } else {
      const head = headline(result, where, problems.length, options.late === true, options.early === true);
      if (head !== null) lines.push(head);
    }
    for (const item of problems.slice(0, MAX_EDIT_PROBLEMS)) lines.push(cutLine(itemLine(item, where)), ...causeLines(item, result), ...heldCopyLines(item, item.kind === "route"));
    const hidden = problems.length - Math.min(problems.length, MAX_EDIT_PROBLEMS);
    if (hidden > 0) lines.push(`- and ${hidden} more: \`carrick check ${where}\` lists them.`);
    lines.push(...movedLines(result));
    // Unread calls are not printed here: the agent cannot act on a limit of the
    // scan. `carrick check <file>` and `carrick status` still show them (carrick#3932).
  }
  const uses = options.uses === false ? 0 : (result.uses_lines ?? []).length;
  if (uses > 0) {
    const them = uses === 1 ? "the 1 use; open it" : `the ${uses} uses; open them`;
    lines.push(
      `Other files use what this file declares: \`carrick check ${where}\` lists ${them} if this edit changed a signature or a type.`,
    );
  }
  return lines.length > 0 ? lines.join("\n") : null;
}

/**
 * `, kept back: <why>` for an edit-time line whose repo's local copy is kept
 * back from the hosted index, the clause the Rust side wrote into the record
 * (`kept_short`, carried by the check answer as `copy_kept`); empty for a
 * current copy. Nothing is worded here.
 */
export function keptClause(result: CheckResult): string {
  return result.copy_kept ? `, kept back: ${result.copy_kept.reason_short}` : "";
}

/**
 * The PostToolUse context for a file the agent has just read (carrick#2069), or
 * `null` when there is nothing to say: no header on an empty answer, because a
 * header on every Read would be noise.
 *
 * Locations only, never verdicts: nothing has been edited, so there is nothing
 * to judge. The CLI's `uses_lines` first, then one line for each route or call
 * that names a counterpart in another service.
 */
export function renderPostRead(result: CheckResult, displayFile?: string): string | null {
  if (result.error) return null;
  const where = displayFile ?? result.file ?? "this file";
  const uses = result.uses_lines ?? [];
  const items = connectedItems(result).sort((a, b) => (a.line ?? 0) - (b.line ?? 0));
  if (uses.length === 0 && items.length === 0) return null;

  const lines: string[] = [
    `Carrick: other code depends on ${where} (indexed at ${shortHash(result.index_commit)}${keptClause(result)}). Open these before you change what they use:`,
  ];
  lines.push(...uses.slice(0, MAX_USE_LINES));
  // A line printed twice tells the agent nothing the first did not (carrick#3956).
  const itemLines = [...new Set(items.map((item) => itemLine(item, where, { locatorsOnly: true, withholdLine: !answersTheEdit(result) })))];
  lines.push(...itemLines.slice(0, MAX_ITEM_LINES));
  if (uses.length > MAX_USE_LINES || itemLines.length > MAX_ITEM_LINES) {
    lines.push(`- more are listed by \`carrick check ${where}\`.`);
  }
  return lines.join("\n");
}

/**
 * Candidates only `carrick index` resolves, or 0 when the hosted index is the
 * index answering for this service: an index read in from the hosted rows
 * (`hosted_state` "enriched") was built with the model, so the local
 * pre-model count describes nothing the agent can act on.
 */
export function candidatesWaiting(service: StatusService): number {
  if (service.hosted_state === "enriched") return 0;
  return service.boundary?.candidates_awaiting_model ?? 0;
}

/**
 * One line per service: what it holds, at which commit, how far the part of
 * the tree it reads has moved since, and what is waiting for a paid scan.
 *
 * Services of one repo share a commit and no longer share a changed-file
 * count: each is told how many files its own scan reads have changed, and the
 * repo's own line carries what belongs to no service (carrick#997 item 4).
 * Never the files themselves: `carrick status` lists them (carrick#3477).
 */
export function serviceLine(service: StatusService): string {
  const head = `- ${service.service} at ${shortHash(service.index_commit)}: ${service.routes} route(s), ${service.calls} call(s)`;
  const waiting = candidatesWaiting(service);
  const awaiting = waiting ? `, ${waiting} candidate(s) waiting for Carrick's cloud scan` : "";
  return `${head}, changed since index: ${service.changed_since_index}${awaiting}`;
}

/**
 * One line for a scan happening right now, which is the only thing in a status
 * answer that is not about the past (carrick#992). A session that starts while
 * the first index is still being built should be told that, rather than told
 * there is no index and left to start a second one.
 */
export function runningScanLine(scan: RunningScan): string {
  const counts = scan.progress?.total
    ? `, ${scan.progress.done ?? 0} of ${scan.progress.total} ${scan.progress.phase ?? "files"}`
    : "";
  const where = scan.phase ? `: ${scan.phase}` : "";
  if (scan.status === "failed") {
    // The error's first line is the reason; the lines after it are an excerpt
    // of the scan's own log, which is for the log's reader, not a session
    // start (carrick#1103).
    const reason = scan.error?.split("\n").find((line) => line.trim())?.trim();
    return `- scan ${scan.scan_id} failed${reason ? `: ${reason}` : ""}`;
  }
  if (scan.status === "finished") {
    return `- scan ${scan.scan_id} finished. The index is written.`;
  }
  // Neither running nor finished: the prompts went to Carrick Cloud and the
  // index arrives when something collects them (carrick#1229). Without this
  // case the line below claims a scan is still going and points at a log that
  // ended.
  if (scan.status === "dispatched") {
    return `- scan ${scan.scan_id} handed this workspace to Carrick Cloud to analyse. \`carrick resume\` builds the index when it is done.`;
  }
  const slow = scan.notice ? ` (${scan.notice})` : "";
  return `- scan ${scan.scan_id} is running${where}${counts}${slow}. Its output is in .carrick/scan-${scan.scan_id}.log`;
}

/** `2 h ago`, `8 days ago`: how long before `now` the time `iso` was. */
export function ago(iso: string, now: number): string | null {
  const then = Date.parse(iso);
  if (!Number.isFinite(then)) return null;
  const minutes = Math.max(0, Math.round((now - then) / 60_000));
  if (minutes < 60) return `${Math.max(1, minutes)} min ago`;
  const hours = Math.round(minutes / 60);
  if (hours < 48) return `${hours} h ago`;
  return `${Math.round(hours / 24)} days ago`;
}

/** The repo's own name, as `example/api` is `api`. */
function repoName(repo: SyncedRepo): string {
  return repo.repo.split("/").pop() ?? repo.repo;
}

/** `api at abc1234 (scanned 2 h ago)`. */
function indexAt(repo: SyncedRepo, commit: string, scannedAt: string | null, now: number): string {
  const age = scannedAt ? ago(scannedAt, now) : null;
  return `${repoName(repo)} at ${commit.slice(0, 7)}${age ? ` (scanned ${age})` : ""}`;
}

/** Up to this many repos a hosted line names before it counts the rest. */
const NAMED_REPOS = 3;

function named(parts: string[]): string {
  const shown = parts.slice(0, NAMED_REPOS);
  const rest = parts.length - shown.length;
  return rest > 0 ? `${shown.join(", ")}, +${rest} more` : shown.join(", ");
}

/** A record older than this says when it was taken: the cloud may have moved since. */
const STALE_RECORD_MS = 60 * 60_000;

/**
 * Which index each part reads (carrick#3434): the MCP tools and the fact lines
 * read the hosted index, the re-check, Read, uses and search lines read this
 * machine's copy. The one wording, for the session start and for the first
 * part-2 line of an edit or a Read.
 */
function generationStatement(hosted: string, copy: string, factsOn: boolean): string {
  return `Carrick's MCP tools${factsOn ? " and fact lines" : ""} read the hosted index: ${hosted}. The re-check, Read, uses and search lines read this machine's copy: ${copy}.`;
}

/**
 * The statement for a fact file and a local copy at different commits: each
 * repo's fact-file commit (dated by when the fact file was built) beside its
 * local one (dated by that copy's own scan). Null when no repo differs.
 */
export function generationSentence(gaps: readonly GenerationGap[], factBuiltAt: string | null, now: number): string | null {
  if (gaps.length === 0) return null;
  const at = (repo: string, commit: string, when: string | null, word: string): string => {
    const age = when ? ago(when, now) : null;
    return `${repo.split("/").pop() ?? repo} at ${commit.slice(0, 7)}${age ? ` (${word} ${age})` : ""}`;
  };
  const facts = gaps.map((gap) => at(gap.repo, gap.fact, factBuiltAt, "built"));
  const copies = gaps.map((gap) => at(gap.repo, gap.local, gap.localIndexedAt, "scanned"));
  return generationStatement(named(facts), named(copies), true);
}

/**
 * What a folder's fact-line scope needs said, in one sentence per case, for
 * session start and `carrick doctor`: a tie between projects (fact lines are
 * off here and how to turn them on), or a project picked while other projects'
 * repos are here (edits in those get no fact lines). Null when `choice` is
 * whole or names no project: the not-indexed text already speaks. The caller
 * checks `factsEnabled` first.
 */
export function factsScopeSentence(choice: FactsProject, root: string): string | null {
  if (choice.project === null) {
    if (choice.reason !== "tie") return null;
    const counts = choice.projects.map((entry) => `${entry.slug}: ${entry.repos.length} repo${entry.repos.length === 1 ? "" : "s"}`).join(", ");
    return `Carrick fact lines are off in this folder. Its repos are in ${choice.projects.length} projects and no one project has the most (${counts}). To turn them on, add the repos of all projects but one to "exclude" in ${root}/carrick-workspace.json, then run \`carrick refresh --workspace ${root}\`.`;
  }
  if (choice.others.length === 0) return null;
  const clauses = choice.others.map((other) => {
    const names = other.repos.map((repo) => repo.split("/").pop() ?? repo);
    return `${named(names)} ${names.length === 1 ? "is" : "are"} in project ${other.slug}, so edits there get no fact lines.`;
  });
  return `Carrick fact lines in this folder come from project ${choice.project}. ${clauses.join(" ")}`;
}

/**
 * The first session-start line where the hosted copy has a record
 * (carrick#3432): which hosted index the MCP tools answer from and how old it
 * is, and, where this machine's copy is older, that copy apart. The status
 * line's own date is this machine's scan, which an agent read as the age of
 * every answer.
 */
export function hostedLine(sync: SyncRecord, now: number, factsOn = true): string | null {
  const older = sync.repos.filter((repo) => repo.copy_commit !== repo.hosted_commit);
  // A copy at the hosted commit is a fresh index: nothing to say.
  if (!older.length) return null;
  // A repo with no single hosted commit (empty) has none to name here; its
  // own sentence is the record's `kept_line`.
  const hosted = sync.repos
    .filter((repo) => repo.hosted_commit !== "")
    .map((repo) => indexAt(repo, repo.hosted_commit, repo.hosted_scanned_at, now));
  const copies = older.map((repo) => indexAt(repo, repo.copy_commit, repo.copy_scanned_at, now));
  let line = generationStatement(named(hosted), named(copies), factsOn);
  const checked = Date.parse(sync.at);
  if (Number.isFinite(checked) && now - checked > STALE_RECORD_MS) {
    line += ` Last checked ${ago(sync.at, now)}.`;
  }
  return line;
}

/**
 * The SessionStart line, from `carrick status --json`.
 *
 * `check` and `touch` each take exactly one file, so this is the only read that
 * answers for a workspace. It carries no verdict: `status` states what is
 * indexed and what each service could not classify, and nothing about whether a
 * contract holds.
 */
export function renderSessionStart(status: StatusResult): string {
  const scans = [...(status.running_scans ?? []).map(runningScanLine), ...(status.analysing ?? [])];
  if (status.error === "not_indexed") {
    // A first index being built right now is the answer, not "there is none":
    // told the latter, an agent starts a second scan (carrick#992). The same
    // holds for one being built in the cloud (carrick#1229).
    if (scans.length) {
      return [
        "Carrick has no index for this workspace yet, and a scan is building one.",
        ...scans,
      ].join("\n");
    }
    // A hosted read that could read no repo in recorded why, repo by repo,
    // with what to do: that is the line, since `carrick refresh` alone would
    // do the same again (carrick#5321).
    const kept = (status.kept_back ?? []).flatMap((repo) => (repo.line ? [repo.line] : []));
    if (kept.length) {
      return [
        "Carrick has no index for this workspace yet, so nothing in this session is checked against the other services.",
        ...kept,
      ].join("\n");
    }
    // Carrick builds the index in the cloud; what this machine can do is read
    // it in (carrick#3361).
    return "Carrick has no index for this workspace, so nothing in this session is checked against the other services. `carrick refresh --workspace <dir>` downloads the index.";
  }
  if (status.error) {
    // The CLI's own sentence, which names the move: a format mismatch says
    // which scanner wrote the index and that `carrick refresh` rebuilds it.
    // The wire code alone told a reader nothing they could act on
    // (carrick#1009).
    return `Carrick could not read its index for this workspace: ${status.message ?? status.error}`;
  }
  if (!status.services.length) {
    return `Carrick has an index at ${status.workspace ?? "this workspace"} and it holds no services.`;
  }

  // A healthy, fresh index prints nothing: the counts, the per-service block
  // and the rule line are `carrick status` and AGENTS.md's to give. What is
  // left is what an agent can act on now.
  const lines: string[] = [...scans];
  // Said once for the whole index: every verdict is missing, and an agent that
  // reads "no contract problem" later would otherwise take that as an answer
  // (carrick#3204).
  if (status.type_check && !status.type_check.ran) {
    const reason = status.type_check.reason?.replace(/\.+$/, "") ?? "no reason recorded";
    lines.push(
      `Types were not checked for this index (${reason}), so no pair has a type verdict.`,
    );
  }
  for (const service of status.services.filter(hasSomethingToDo)) lines.push(serviceLine(service));
  return lines.join("\n");
}

/**
 * Whether a service is worth a line at the start of a session.
 *
 * Two things a reader can act on now: the service is holding candidates that
 * only `carrick index` resolves, or the hosted rows are not the ones being
 * answered from. Local changes are a count at the session start, not a reason
 * to name the service (carrick#3477). A service that is neither is in the
 * total on the first line and nowhere else.
 */
export function hasSomethingToDo(service: StatusService): boolean {
  if (candidatesWaiting(service) > 0) return true;
  return service.hosted_state !== undefined && service.hosted_state !== "enriched";
}
