import test from "node:test";
import assert from "node:assert/strict";
import {
  MAX_EDIT_LINE_CHARS,
  answersTheEdit,
  boundaryFor,
  boundaryLines,
  itemLine,
  movedLines,
  renderPostRead,
  renderPostToolUse,
  renderSessionStart,
  sessionCheckedLines,
  runningScanLine,
  serviceLine,
  hasSomethingToDo,
  shortHash,
  typedMismatchClause,
} from "../src/render.ts";
import fs from "node:fs";
import path from "node:path";
import { parseCheckResult, SCHEMA } from "../src/contract.ts";
import type { Boundary, CheckItem, CheckResult, MovedRow } from "../src/contract.ts";
import { messageOf } from "../src/diagnostics.ts";
import { asStated, fixture, statusFixture, testDir } from "./helpers.ts";

// What an edit is told (the post-edit hook): only what this edit changed or
// what needs action, a few lines at most. Never the index's stored verdict
// list: on a large repo that was 8.7 KB of rows the edit did not touch.

/** The mismatch fixture as the re-check answers it from the working tree, its judge stating both mismatches as the edit's. */
function rechecked(): CheckResult {
  return asStated({ ...fixture("check-mismatch.json"), recheck: { ran: "extraction+types", elapsed_ms: 900 } });
}

/** `count` routes that name a consumer and claim nothing: the bulk of a stale answer. */
function connectedRows(count: number): CheckItem[] {
  return Array.from({ length: count }, (_, n) => ({
    kind: "route",
    method: "GET",
    path: `/api/things/${n}`,
    line: 100 + n,
    col: 1,
    source: "fact",
    counterparts: [{ role: "consumer", service: "web", file: "src/client.ts", line: n + 1 }],
    verdict: { state: "unresolved", result: null, detail: "a side did not resolve" },
  }));
}

test("an edit the hook could not re-check prints nothing, and none of the index's verdicts", () => {
  const stale = fixture("check-mismatch.json");
  stale.items = [...(stale.items ?? []), ...connectedRows(40)];
  for (const recheck of [
    undefined,
    {
      ran: "none" as const,
      elapsed_ms: 10004,
      stale_since: "2026-09-13T22:26:26.123456789Z",
      reason: "the re-scan ran past the budget",
    },
    { ran: "none" as const, elapsed_ms: 40, known_miss: true },
  ]) {
    // A gap is not a finding: nothing is printed, and no stored verdict.
    assert.equal(renderPostToolUse({ ...stale, recheck }), null);
  }
});

test("an edit the scan reads the same gets no not-re-checked line", () => {
  const same = fixture("check-mismatch.json");
  same.stale = false;
  same.recheck = {
    ran: "none",
    elapsed_ms: 0,
    reason: "the edit changed nothing the scan reads (comments or layout); verdicts are the index's",
  };
  assert.equal(answersTheEdit(same), true);
  assert.doesNotMatch(renderPostToolUse(same) ?? "", /not re-checked/);
});

test("a late problem names the earlier edit, and a clean or unchecked file prints nothing", () => {
  const late = renderPostToolUse(rechecked(), "src/a.ts", { late: true }) ?? "";
  assert.match(late, /^Carrick re-checked src\/a\.ts after your earlier edit to it: 2 contract problems\.\n/);
});

test("a re-checked edit lists its problems and nothing that is fine", () => {
  const context = renderPostToolUse(rechecked()) ?? "";
  const lines = context.split("\n");
  assert.equal(lines[0], "Carrick re-checked src/routes/users.ts after this edit: 2 contract problems.");
  assert.match(lines[1] ?? "", /^- src\/routes\/users\.ts:42:3 route GET \/api\/users\/:id .*type_mismatch/);
  assert.match(lines[2] ?? "", /^- src\/routes\/users\.ts:61:9 call POST \/api\/orders .*method_mismatch/);
  assert.equal(lines.length, 3, context);
  // The compatible row, the row that claims nothing and the peer row are not problems.
  for (const quiet of [":12:3", ":80:5", ":95:7", "compatible"]) {
    assert.equal(context.includes(quiet), false, quiet);
  }
});

// A1 (carrick#4655): the hook states a row only when the re-check's judge
// stated it. A mismatch the index already held (on main), a row only the model
// states, and a non-HTTP row the judge did not state print nothing.

/** A re-check answer for `src/routes/orders.ts` that ran, holding `items`. */
function recheckOf(items: CheckItem[]): CheckResult {
  return {
    schema: "carrick.check/0",
    file: "src/routes/orders.ts",
    stale: true,
    items,
    recheck: { ran: "extraction+types", elapsed_ms: 900 },
  };
}

/** A resolved route mismatch at `line` in that file. */
function mismatchAt(line: number, extra: Partial<CheckItem> = {}): CheckItem {
  return {
    kind: "route",
    method: "POST",
    path: `/api/orders/${line}`,
    line,
    source: "fact",
    counterparts: [{ role: "consumer", service: "web", file: "src/client.ts", line: 7 }],
    verdict: { state: "resolved", result: "type_mismatch", detail: "a field differs" },
    ...extra,
  };
}

test("T1: a re-check answer whose mismatch the judge did not state (on main) prints nothing", () => {
  assert.equal(renderPostToolUse(recheckOf([mismatchAt(12)])), null);
  assert.equal(renderPostToolUse(recheckOf([mismatchAt(12)]), undefined, { late: true }), null);
});

test("T2: a model-only mismatch the judge did not state prints nothing", () => {
  assert.equal(renderPostToolUse(recheckOf([mismatchAt(12, { source: "candidate", resolution_source: "model" })])), null);
});

test("T3: a GraphQL row is silent unless stated, and stated when the judge said so", () => {
  const graphql = mismatchAt(12, { method: "QUERY", path: "user" });
  assert.equal(renderPostToolUse(recheckOf([graphql])), null);
  const text = renderPostToolUse(recheckOf([{ ...graphql, stated: true }])) ?? "";
  assert.match(text, /1 contract problem\./);
  assert.match(text, /route QUERY user/);
});

test("a safe edit to a file holding mismatches already on main states none; a real break in the same file is stated", () => {
  const onMain = [mismatchAt(40), mismatchAt(90, { method: "GET", source: "candidate", resolution_source: "model" })];
  const safe = recheckOf(onMain);
  assert.equal(renderPostToolUse(safe, undefined, { late: true }), null);
  const stop = sessionCheckedLines([{ result: safe, where: "src/routes/orders.ts" }], [{ result: safe, where: "src/routes/orders.ts" }]);
  assert.doesNotMatch(stop.text, /contract problem/);
  assert.doesNotMatch(stop.text, /both sides agree/);

  const broken = recheckOf([...onMain, mismatchAt(700, { stated: true })]);
  const text = renderPostToolUse(broken, undefined, { late: true }) ?? "";
  assert.match(text, /: 1 contract problem\./);
  assert.match(text, /:700/);
  assert.doesNotMatch(text, /:40:|:90:|orders\/40|orders\/90/);
  const after = sessionCheckedLines([{ result: broken, where: "src/routes/orders.ts" }], []);
  assert.match(after.text, /1 contract problem\./);
});

test("T6: Stop never names a mismatch the judge did not state as agreeing", () => {
  const compatible: CheckItem = { ...mismatchAt(5), verdict: { state: "resolved", result: "compatible", detail: "" } };
  const result = recheckOf([compatible, mismatchAt(12)]);
  const text = sessionCheckedLines([{ result, where: "src/routes/orders.ts" }], []).text;
  assert.match(text, /POST \/api\/orders\/5 at src\/routes\/orders\.ts:5\): both sides agree/);
  assert.doesNotMatch(text, /\/api\/orders\/12/);
  assert.doesNotMatch(text, /contract problem/);
});

test("the clean line names the files edited, never operations the session \"changed\"", () => {
  const result = rechecked();
  result.items = [{ ...judgedItem(), path: "/api/u0", line: 10 }];
  const one = sessionCheckedLines([{ result, where: "api/users.ts" }], []).text;
  assert.match(one, /^Carrick checked 1 operation in the file edited this session \(/);
  const two = sessionCheckedLines([{ result, where: "api/users.ts" }, { result, where: "api/other.ts" }], []).text;
  assert.match(two, /^Carrick checked 2 operations in files edited this session \(/);
  assert.doesNotMatch(one + two, /changed/);
});

test("a re-checked edit with many problems prints three and counts the rest", () => {
  const result = rechecked();
  const mismatch = result.items![0]!;
  result.items = Array.from({ length: 7 }, (_, n) => ({ ...mismatch, line: n + 1 }));
  const lines = (renderPostToolUse(result) ?? "").split("\n");
  assert.equal(lines[0], "Carrick re-checked src/routes/users.ts after this edit: 7 contract problems.");
  assert.equal(lines.filter((line) => line.startsWith("- src/")).length, 3);
  assert.equal(lines[4], "- and 4 more: `carrick check src/routes/users.ts` lists them.");
  assert.equal(lines.length, 5);
  for (const line of lines) assert.ok(line.length <= MAX_EDIT_LINE_CHARS, line);
});

test("a re-checked edit with no problem prints nothing", () => {
  const result = rechecked();
  result.items = result.items!.filter((item) => item.verdict?.result == null || item.verdict.result === "compatible");
  result.items.push(...connectedRows(40));
  assert.equal(renderPostToolUse(result), null);
});

// No run-the-check clause: the per-file re-check answered, and the Stop hook
// queues `check --changed` itself for a change it could not state (carrick#3466).
test("a re-check that judged a service at its indexed version prints nothing without a problem, and names the version with one", () => {
  const result = rechecked();
  result.items = result.items!.filter((item) => item.verdict?.result == null || item.verdict.result === "compatible");
  result.recheck = {
    ran: "extraction+types",
    elapsed_ms: 900,
    scope: { reread: ["catalog"], not_reread: [], stale: ["inventory", "billing", "ledger", "search"] },
  };
  assert.equal(renderPostToolUse(result), null);
  // With a problem, its header states what was re-read.
  const broken = rechecked();
  broken.recheck = result.recheck;
  assert.match(
    renderPostToolUse(broken) ?? "",
    /^Carrick re-checked src\/routes\/users\.ts: 2 contract problems in what it re-read; 4 services connected to this edit by import or operation were judged at their indexed version \(inventory, billing, ledger, and 1 more\)\.\n/,
  );
  // With nothing stale, the headline is the plain one.
  result.recheck.scope = { reread: ["catalog"], not_reread: [], stale: [] };
  assert.equal(renderPostToolUse(result), null);
});

/** A routed file whose pairs the check did not judge: every verdict is `not_checked`. */
function unjudged(): CheckResult {
  const result = rechecked();
  result.items = connectedRows(3).map((item) => ({
    ...item,
    verdict: { state: "not_checked", result: null, detail: "" },
  }));
  return result;
}

test("a re-check that judged no type pair prints nothing", () => {
  const result = unjudged();
  result.boundary = { types_degraded: { stage: "type check", detail: "sidecar not found" } };
  assert.equal(renderPostToolUse(result, "src/routes/users.ts"), null);
  delete result.boundary;
  assert.equal(renderPostToolUse(result, "src/routes/users.ts"), null);
});

test("a re-check whose pairs did not resolve, or whose types were not checked, prints nothing", () => {
  const result = rechecked();
  result.items = connectedRows(3);
  assert.equal(renderPostToolUse(result, "src/routes/users.ts"), null);
  result.items = connectedRows(1);
  result.boundary = { types_degraded: { stage: "type check", detail: "sidecar not found" } };
  assert.equal(renderPostToolUse(result, "src/routes/users.ts"), null);
  const unchecked = unjudged();
  unchecked.type_check = { ran: false, reason: "type checker not found.", pairs: 2, judged: 0 };
  assert.equal(renderPostToolUse(unchecked, "src/routes/users.ts"), null);
});

test("session start says when the whole index was built without type checking", () => {
  const status = statusFixture("status-workspace.json");
  status.type_check = { ran: false, reason: "type checker not found", pairs: 3, judged: 0 };
  const lines = renderSessionStart(status).split("\n");
  assert.ok(
    lines.includes(
      "Types were not checked for this index (type checker not found), so no pair has a type verdict.",
    ),
    lines.join("\n"),
  );
  status.type_check = { ran: true, pairs: 3, judged: 3 };
  assert.doesNotMatch(renderSessionStart(status), /Types were not checked/);
  delete status.type_check;
  assert.doesNotMatch(renderSessionStart(status), /Types were not checked/);
});

test("a re-check that judged pairs and found none wrong prints nothing", () => {
  const result = rechecked();
  result.items = [
    {
      kind: "route",
      method: "GET",
      path: "/api/users",
      line: 10,
      col: 1,
      source: "fact",
      counterparts: [{ role: "consumer", service: "web", file: "src/api.ts", line: 4 }],
      verdict: { state: "resolved", result: "compatible", detail: "" },
    },
  ];
  assert.equal(renderPostToolUse(result, "src/routes/users.ts"), null);
});

test("a file restored to its indexed text prints nothing", () => {
  const result = rechecked();
  result.items = [
    {
      kind: "route",
      method: "GET",
      path: "/api/users",
      line: 10,
      col: 1,
      source: "fact",
      verdict: { state: "resolved", result: "compatible", detail: "" },
    },
  ];
  result.stale = false;
  result.recheck = { ran: "none", elapsed_ms: 0, reason: "the file has not changed since the index" };
  assert.equal(renderPostToolUse(result, "src/routes/users.ts"), null);
  // With a problem in the index's own rows, the header drops "matches the index".
  const broken = rechecked();
  broken.stale = false;
  broken.recheck = { ran: "none", elapsed_ms: 0, reason: "the file has not changed since the index" };
  assert.match(renderPostToolUse(broken, "src/routes/users.ts") ?? "", /^Carrick: src\/routes\/users\.ts: 2 contract problems\.\n- /);
});

test("an edit never carries the service-wide boundary", () => {
  for (const name of ["check-mismatch.json", "check-pre-rendered-boundary.json"]) {
    const context = renderPostToolUse(fixture(name)) ?? "";
    assert.equal(context.includes("Boundary:"), false, name);
    assert.equal(context.includes("candidate(s) in this service need a model"), false, name);
    assert.equal(context.includes("sent to the analyzer"), false, name);
    assert.equal(context.includes("candidates not classified locally"), false, name);
  }
});

/** One fixture row as `itemLine` renders it, found by its path. */
function lineFor(name: string, pathPart: string): string {
  const result = fixture(name);
  const item = (result.items ?? []).find((row) => (row.path ?? "").includes(pathPart));
  assert.ok(item, pathPart);
  return itemLine(item, result.file);
}

test("a mismatch a model decided reads as unsure, never as the compiler's typed break (PJ-S3)", () => {
  // The index states a model-decided mismatch as `type_mismatch` with state
  // `unresolved` and the model-judged sentence. The typed clause is for
  // compiler-compared rows only, so it must not stand in for the result word.
  const result = fixture("check-mismatch.json");
  const item = (result.items ?? []).find((row) => (row.path ?? "").includes("/api/users/:id"));
  assert.ok(item);
  const decided: CheckItem = {
    ...item,
    verdict: {
      state: "unresolved",
      result: "type_mismatch",
      detail: "the compiler could not compare these types, so a model read the code at both ends and gave this verdict, which the compiler did not check",
    },
    actual_type: "{ id: string }",
    expected_type: "{ id: number }",
    direction: "response",
  };
  assert.equal(typedMismatchClause(decided), null);
  const line = itemLine(decided, result.file);
  assert.match(line, /type_mismatch \(no usable type on one side, so nothing is claimed\): .*unsure, not a checked result/);
  assert.equal(line.includes("compiler-compared"), false);
});

test("a candidate row is labelled as one and names what produced it", () => {
  const line = lineFor("check-mismatch.json", "/api/orders");
  assert.ok(line);
  assert.match(line, /\[candidate, model\]/);
  assert.match(line, /method_mismatch \(no type verdict\): order-service serves PUT at this path/);
});

test("consumer sites ride the item line", () => {
  const line = lineFor("check-mismatch.json", "/api/users/:id");
  assert.match(line, /Consumers: order-service src\/clients\/users\.ts:18/);
  assert.match(line, /billing-service src\/lookup\.ts:7/);
});

test("a peer counterpart gets locations and no producer or consumer word", () => {
  const line = lineFor("check-mismatch.json", "example-payments");
  assert.match(line, /Same contract in: billing-service src\/charges\.ts:31/);
  assert.equal(/consumer|producer/i.test(line), false);
});

test("a not_checked row prints the state, never the word null", () => {
  const line = lineFor("check-mismatch.json", "example-payments");
  // result is null wherever the state is the whole statement.
  assert.match(line, /no type verdict: matched to a shared external contract/);
  assert.equal(/\bnull\b/.test(line), false);
  assert.equal(line.includes("not_checked"), false);
});

test("no rendered line anywhere prints the word null", () => {
  const rendered = [
    renderPostToolUse(rechecked()) ?? "",
    renderPostToolUse(fixture("check-mismatch.json")) ?? "",
    renderPostToolUse(fixture("check-deleted.json")) ?? "",
    renderPostToolUse(fixture("check-pre-rendered-boundary.json")) ?? "",
    renderSessionStart(statusFixture("status-workspace.json")),
  ].join("\n");
  assert.equal(/\bnull\b/.test(rendered), false);
  assert.equal(rendered.includes("undefined"), false);
});

test("a verdict that claims nothing says so, and a compiler verdict stands alone", () => {
  // `unresolved` is the type layer's word: a side would not resolve, so there
  // is no result to print and nothing is asserted about the pair.
  const unresolved = lineFor("check-mismatch.json", "/api/audit/:id");
  assert.match(unresolved, /no usable type on one side, so nothing is claimed: the consumer's expected type resolved to `any`/);
  assert.equal(/type_mismatch/.test(unresolved), false);
  const compared = lineFor("check-mismatch.json", "/api/users/:id");
  assert.match(compared, /type_mismatch: the response no longer carries/);
  assert.equal(compared.includes("no type verdict"), false);
});

test("evidence rides the item line when the row states it", () => {
  const line = lineFor("check-mismatch.json", "/api/users/:id");
  assert.match(line, /Read off loader export claimed by a file-route convention/);
});

// A1 (D5): the deleted-file line stays; its `producer_removed` rows are the
// index's, not a break the re-check judge stated, so they are not listed.
test("a deleted file says so, and its index rows are not stated as problems", () => {
  const context = renderPostToolUse(fixture("check-deleted.json")) ?? "";
  const lines = context.split("\n");
  assert.equal(
    lines[0],
    "Carrick: src/routes/users.ts is gone from disk and the index still holds 1 row(s) for it, with 1 counterpart(s) still on the other side.",
  );
  assert.equal(lines.length, 1, context);
});

/** A deleted file whose index answer holds `rows` rows, each with `counterparts` counterparts. */
function deletedWith(rows: number, counterparts: number): CheckResult {
  const base = fixture("check-deleted.json");
  const template = base.items![0]!;
  const counterpart = template.counterparts![0]!;
  return {
    ...base,
    file: "src/gone/widgets.ts",
    items: Array.from({ length: rows }, (_, index) => ({
      ...template,
      path: `/api/widgets/${index}`,
      verdict: undefined,
      counterparts: Array.from({ length: index === 0 ? counterparts : 0 }, () => counterpart),
    })),
  };
}

test("a deleted file the index holds no rows for prints nothing, on the edit, late and Stop paths", () => {
  const result = deletedWith(0, 0);
  assert.equal(renderPostToolUse(result, "src/gone/widgets.ts"), null);
  assert.equal(renderPostToolUse(result, "src/gone/widgets.ts", { late: true }), null);
  assert.equal(renderPostToolUse(result, "src/gone/widgets.ts", { uses: false, late: true }), null);
  assert.equal(sessionCheckedLines([], [{ result, where: "src/gone/widgets.ts" }]).text.includes("gone from disk"), false);
  assert.equal(sessionCheckedLines([{ result, where: "src/gone/widgets.ts" }], [{ result, where: "src/gone/widgets.ts" }]).text.includes("gone from disk"), false);
});

test("a deleted file with 2 rows and 3 counterparts keeps its line", () => {
  const result = deletedWith(2, 3);
  const line =
    "Carrick: src/gone/widgets.ts is gone from disk and the index still holds 2 row(s) for it, with 3 counterpart(s) still on the other side.";
  assert.equal((renderPostToolUse(result, "src/gone/widgets.ts") ?? "").split("\n")[0], line);
  assert.equal((renderPostToolUse(result, "src/gone/widgets.ts", { late: true }) ?? "").split("\n")[0], line);
  assert.match(sessionCheckedLines([], [{ result, where: "src/gone/widgets.ts" }]).text, new RegExp(line.replace(/[()]/g, "\\$&")));
});

test("a deleted file with 1 row and 0 counterparts keeps its line", () => {
  const result = deletedWith(1, 0);
  const line =
    "Carrick: src/gone/widgets.ts is gone from disk and the index still holds 1 row(s) for it, with 0 counterpart(s) still on the other side.";
  assert.equal((renderPostToolUse(result, "src/gone/widgets.ts") ?? "").split("\n")[0], line);
  assert.match(sessionCheckedLines([], [{ result, where: "src/gone/widgets.ts" }]).text, new RegExp(line.replace(/[()]/g, "\\$&")));
});

test("a file with nothing to report prints nothing", () => {
  for (const name of ["check-silent.json", "check-clean.json"]) {
    const result = fixture(name);
    result.boundary = {};
    assert.equal(renderPostToolUse(result), null, name);
  }
});

test("an error payload prints nothing", () => {
  assert.equal(renderPostToolUse(fixture("check-not-indexed.json")), null);
});

test("no user-visible line carries an em-dash", () => {
  const rendered = [
    renderPostToolUse(rechecked()) ?? "",
    renderPostToolUse(fixture("check-mismatch.json")) ?? "",
    renderPostToolUse(fixture("check-deleted.json")) ?? "",
    renderSessionStart(statusFixture("status-workspace.json")),
    renderSessionStart(statusFixture("status-not-indexed.json")),
  ].join("\n");
  assert.equal(rendered.includes("—"), false);
  assert.equal(rendered.includes("–"), false);
});

test("the boundary keeps the CLI's wording", () => {
  const lines = boundaryLines(fixture("check-mismatch.json").boundary, "user-service");
  assert.equal(lines[0], "user-service at 6a1b2c3: 128 file(s) sent to the analyzer");
  assert.ok(
    lines.includes(
      "  2 file(s) the analyzer never answered for (e.g. src/legacy/huge.ts: analyzer timeout)",
    ),
  );
  assert.ok(
    lines.includes("  1 call site(s) that named a client member and did not resolve to it (usersClient.get)"),
  );
  assert.ok(lines.includes("  6 row(s) only the model states (11 joined a deterministic row)"));
  assert.ok(
    lines.includes("  1 model endpoint(s) dropped in modules a routing convention claims"),
  );
  assert.ok(
    lines.includes("  types captured on a bare checkout: anything through a dependency is `any`"),
  );
  assert.equal(
    lines.some((line) => line.includes("SDK call(s)")),
    false,
    "a zero count prints no line",
  );
});

test("a dropped model endpoint is printed with the row it names", () => {
  const lines = boundaryLines(
    {
      commit_hash: "abc1234def",
      files_attempted: 1,
      model_endpoints_dropped_unanchored: {
        total: 2,
        reasons: ["src/worker.ts:14 GET /metrics", "src/worker.ts:30 POST /audit"],
      },
    },
    "worker",
  );
  assert.ok(
    lines.includes(
      "  2 route(s) found by analysis but left out of the index: their registration site could not be located (e.g. src/worker.ts:14 GET /metrics)",
    ),
    lines.join("\n"),
  );
  const none = boundaryLines(
    {
      commit_hash: "abc1234def",
      files_attempted: 1,
      model_endpoints_dropped_unanchored: { total: 0 },
    },
    "worker",
  );
  assert.equal(none.some((line) => line.includes("model endpoint(s) dropped:")), false);
});

test("the CLI's own boundary lines are what boundaryFor returns", () => {
  const result = fixture("check-pre-rendered-boundary.json");
  assert.deepEqual(boundaryFor(result), result.boundary_lines);
});

test("without the CLI's lines the note leads the counts", () => {
  const result = fixture("check-mismatch.json");
  assert.equal(result.boundary_lines, undefined);
  assert.deepEqual(boundaryFor(result), [
    result.boundary_note,
    ...boundaryLines(result.boundary, result.service),
  ]);
});

test("a local index dispatches nothing, so the header drops the analyzer count", () => {
  const lines = boundaryLines({ commit_hash: "abc1234def", files_attempted: 0 }, "webapp");
  assert.deepEqual(lines, ["webapp at abc1234"]);
});

test("files the parser refused are named, two at most, with the rest counted", () => {
  const lines = boundaryLines(
    {
      commit_hash: "abc1234def",
      files_attempted: 0,
      files_not_parsed: { total: 3, reasons: ["a.d.ts: does_not_parse", "b.d.ts: does_not_parse"] },
    },
    "webapp",
  );
  assert.ok(
    lines.includes(
      "  3 file(s) did not parse (a.d.ts, b.d.ts and 1 more): the index states nothing from them, so treat a route or call missing there as a gap in the index, not a finding.",
    ),
    lines.join("\n"),
  );
});

test("an absent or zero parse count prints nothing", () => {
  for (const files_not_parsed of [undefined, { total: 0 }]) {
    const lines = boundaryLines({ commit_hash: "abc1234def", files_attempted: 0, files_not_parsed }, "webapp");
    assert.deepEqual(lines, ["webapp at abc1234"]);
  }
});

test("an old blob that still carries the removed literal count reads without a line for it", () => {
  const old = {
    commit_hash: "abc1234def",
    files_attempted: 0,
    unemitted_literal_candidates: 3,
    unemitted_literal_sites: ["src/a.ts:7"],
  } as unknown as Parameters<typeof boundaryLines>[0];
  assert.deepEqual(boundaryLines(old, "webapp"), ["webapp at abc1234"]);
});

test("a boundary with a degraded type stage says which stage", () => {
  const lines = boundaryLines(
    {
      commit_hash: "abc1234def",
      files_attempted: 3,
      sdk_unresolved: { total: 2, reasons: ["@acme/sdk x2: no surface for the member"] },
      types_degraded: { stage: "capture", detail: "the sidecar ran out of memory" },
    },
    "user-service",
  );
  assert.ok(lines.includes("  types degraded at capture: the sidecar ran out of memory"));
  // Two of them, one reason listed, so the reason reads as an example.
  assert.ok(
    lines.includes("  2 SDK call(s) that produced no edge (e.g. @acme/sdk x2: no surface for the member)"),
  );
});

test("a healthy, fresh index prints nothing at session start", () => {
  assert.equal(renderSessionStart(statusFixture("status-workspace.json")), "");
});

test("a large workspace names only the services with something to act on", () => {
  const base = statusFixture("status-workspace.json");
  const template = base.services[0]!;
  const services = Array.from({ length: 15 }, (_, index) => ({
    ...template,
    service: `svc-${index}`,
    changed_since_index: index < 10 ? 1 : 0,
    // Two of them wait on the cloud scan; the others have nothing to act on.
    boundary: index < 2 ? { ...template.boundary, candidates_awaiting_model: 4 } : undefined,
    hosted_state: index < 2 ? ("no_index_yet" as const) : ("enriched" as const),
  }));
  const lines = renderSessionStart({ ...base, services, repos: [] }).split("\n");
  assert.deepEqual(
    lines.map((line) => line.split(" ")[1]),
    ["svc-0", "svc-1"],
  );
});

test("a service line names its own count, and what is waiting for a paid scan", () => {
  const [service] = statusFixture("status-workspace.json").services;
  assert.ok(service);
  assert.match(serviceLine(service), /changed since index: 7/);
  assert.equal(
    serviceLine(service).includes("waiting for"),
    false,
    "a service with nothing waiting says nothing",
  );
  // The scan they wait for is Carrick's, never one to run here (carrick#3361).
  assert.match(
    serviceLine({ ...service, boundary: { ...service.boundary, candidates_awaiting_model: 8 } }),
    /8 candidate\(s\) waiting for Carrick's cloud scan$/,
  );
});

test("a service answered by the hosted index says nothing about candidates waiting", () => {
  const [service] = statusFixture("status-workspace.json").services;
  assert.ok(service);
  const counted = { ...service, boundary: { ...service.boundary, candidates_awaiting_model: 8 } };
  assert.equal(serviceLine({ ...counted, hosted_state: "enriched" }).includes("candidate"), false);
  assert.match(serviceLine({ ...counted, hosted_state: "no_index_yet" }), /8 candidate\(s\) waiting/);
  assert.equal(hasSomethingToDo({ ...counted, changed_since_index: 0, hosted_state: "enriched" }), false);
});

test("no index gives one line and the command that reads one in", () => {
  const rendered = renderSessionStart(statusFixture("status-not-indexed.json"));
  assert.match(rendered, /^Carrick has no index for this workspace/);
  // Carrick builds it; this machine reads it in, and never scans (carrick#3361).
  assert.match(rendered, /`carrick refresh --workspace <dir>` downloads the index\.$/);
  assert.doesNotMatch(rendered, /carrick index/);
});

test("a session start states the refusal's own sentence, not its wire code (carrick#1009)", () => {
  // Every scanner release that moves the index format refuses every existing
  // workspace, and `index_unreadable` alone names no move.
  const refused = renderSessionStart({
    schema: "carrick.status/0",
    error: "index_unreadable",
    message:
      "/w/.carrick/index.json was written by a different scanner (index format 2, this build reads 3). Run `carrick refresh` to download it again.",
    services: [],
  });
  assert.match(refused, /index format 2, this build reads 3/);
  assert.match(refused, /Run `carrick refresh` to download it again/);

  // With nothing more specific to say, the code is still the answer.
  assert.match(
    renderSessionStart({ schema: "carrick.status/0", error: "index_unreadable", services: [] }),
    /index_unreadable/,
  );
});

test("a short hash is seven characters, and an absent one says so", () => {
  assert.equal(shortHash("6a1b2c3d4e5f"), "6a1b2c3");
  assert.equal(shortHash(undefined), "an unknown commit");
});

test("an item with no counterparts and no verdict still renders one line", () => {
  const line = itemLine({ kind: "route", method: "GET", path: "/x", line: 3, col: 1 }, "a.ts");
  assert.equal(line, "- a.ts:3:1 route GET /x");
});

test("a session that starts while a scan is running is told so, not told there is no index", () => {
  // The detached scan is the ruled first run's shape (carrick#992): told "no
  // index", an agent starts a second one.
  const building = renderSessionStart({
    schema: "carrick.status/0",
    error: "not_indexed",
    services: [],
    running_scans: [
      {
        scan_id: "5089ed60",
        pid: 41234,
        started_at: "2026-09-12T10:00:00Z",
        status: "running",
        infer: true,
        phase: "indexing gateway",
        progress: { service: "gateway", phase: "files", done: 118, total: 240 },
        notice: "model busy: slowing analyze-file to 4 requests at a time",
      },
    ],
  });
  assert.match(building, /^Carrick has no index for this workspace yet, and a scan is building one\./);
  // Why it is slow rides beside the counts (carrick#1122).
  assert.match(
    building,
    /- scan 5089ed60 is running: indexing gateway, 118 of 240 files \(model busy: slowing analyze-file to 4 requests at a time\)\./,
  );
  assert.match(building, /\.carrick\/scan-5089ed60\.log/);

  const withIndex = renderSessionStart({
    ...statusFixture("status-workspace.json"),
    running_scans: [
      {
        scan_id: "abc12345",
        pid: 1,
        started_at: "2026-09-12T10:00:00Z",
        status: "failed",
        error: "the scan of api failed: A scan of acme/api is already running.\nUsing TeeStorage (laptop scan)\n... 12 line(s) not shown ...",
      },
    ],
  });
  // The reason the error leads with, and none of the log excerpt after it
  // (carrick#1103).
  assert.match(withIndex, /- scan abc12345 failed: the scan of api failed: A scan of acme\/api is already running\.$/m);
  assert.doesNotMatch(withIndex, /TeeStorage|not shown/);

  // The word the scaffold's poll loop waits for (carrick#1007 item 4).
  const done = renderSessionStart({
    ...statusFixture("status-workspace.json"),
    running_scans: [
      {
        scan_id: "5089ed60",
        pid: 41234,
        started_at: "2026-09-12T10:00:00Z",
        finished_at: "2026-09-12T10:00:58Z",
        infer: true,
        status: "finished",
      },
    ],
  });
  assert.match(done, /- scan 5089ed60 finished\. The index is written\./);
  // What a scan costs us never reaches a customer's terminal (carrick#1236).
  assert.doesNotMatch(done, /paid|US\$/);
});

// carrick#1033: the two shapes the compiler compared, in the line itself.

test("a response mismatch names both types and the consumer that reads one", () => {
  const context = renderPostToolUse(asStated(fixture("check-types.json"))) ?? "";
  const line = context.split("\n").find((text) => text.includes("GET /api/users"));
  assert.ok(line);
  assert.ok(
    line.includes(
      "GET /api/users [fact, file_based_route] response is UsersResponse { users: UserV2[] }, consumer at notification-service server.ts:25 reads number",
    ),
    line,
  );
  // The compiler's own reason is kept, as its own segment.
  assert.match(line, /Type 'UsersResponse' is not assignable to type 'number'/);
});

test("a request mismatch swaps the roles and the row says it is the reader", () => {
  const context = renderPostToolUse(asStated(fixture("check-types.json"))) ?? "";
  const line = context.split("\n").find((text) => text.includes("POST /api/users"));
  assert.ok(line);
  assert.ok(
    line.includes(
      "request is { name: string }, producer at identity-service src/routes/users.ts:14 expects CreateUser { name: string; email: string }",
    ),
    line,
  );
});

test("the typed sentence is built from the direction, and names no counterpart it cannot pin", () => {
  const response: CheckItem = {
    kind: "route",
    method: "GET",
    path: "/api/users",
    source: "fact",
    direction: "response",
    actual_type: "UsersResponse { users: UserV2[] }",
    expected_type: "number",
    verdict: { state: "resolved", result: "type_mismatch", detail: "not assignable" },
    counterparts: [
      { role: "consumer", service: "notification-service", file: "server.ts", line: 25 },
    ],
  };
  assert.equal(
    typedMismatchClause(response),
    "response is UsersResponse { users: UserV2[] }, consumer at notification-service server.ts:25 reads number",
  );

  // Two consumers: the verdict belongs to the pairing the finding named, not
  // to a consumer this row can identify, so neither is named.
  assert.equal(
    typedMismatchClause({
      ...response,
      counterparts: [
        { role: "consumer", service: "notification-service", file: "server.ts", line: 25 },
        { role: "consumer", service: "billing-service", file: "src/lookup.ts", line: 7 },
      ],
    }),
    "response is UsersResponse { users: UserV2[] }, a consumer reads number",
  );

  // The same contract read from the consumer's own file: the producer is the
  // sending side, and this row is the one that reads.
  assert.equal(
    typedMismatchClause({
      ...response,
      kind: "call",
      counterparts: [
        { role: "producer", service: "user-service", file: "src/routes/users.ts", line: 42 },
      ],
    }),
    "response is UsersResponse { users: UserV2[] } from producer at user-service src/routes/users.ts:42, this call reads number",
  );

  // A request read from the route that serves it: the roles swap again.
  assert.equal(
    typedMismatchClause({
      ...response,
      direction: "request",
      actual_type: "{ name: string }",
      expected_type: "CreateUser",
    }),
    "request is { name: string } from consumer at notification-service server.ts:25, this route expects CreateUser",
  );
});

// carrick#4770: a socket event or a pub/sub topic has no request or response
// half. The CLI states its sender in `sent_by`, and the sentence names the two
// sides from that field: the emitting code sends, the listener expects. Each
// item is the row `carrick check --recheck --json` answered for the pr-seeds
// pair in `tests/local_mode_test.rs` (the carrick#4770 tests), minus `repo`
// and a null `col`.
const C2S_DETAIL =
  "order:update (client→server) → Response not assignable to order:update (client→server) → Response\n  Property 'state' is missing in type 'order:update (client→server) → Response' but required in type '{ orderId: string; state: string; }";
const c2sListener: CheckItem = {
  actual_type: "{ orderId: string; status: string; }",
  counterparts: [{ file: "src/live.ts", line: 12, role: "consumer", service: "storefront" }],
  direction: "response",
  evidence: "library_claim",
  expected_type: "{ orderId: string; state: string; } & { orderId: string; }",
  kind: "route",
  line: 11,
  method: "CLIENT->SERVER",
  path: "order:update",
  resolution_source: "library_claim",
  sent_by: "consumer",
  source: "fact",
  stated: true,
  verdict: { detail: C2S_DETAIL, result: "type_mismatch", state: "resolved" },
};
const s2cEmitter: CheckItem = {
  actual_type: "{ orderId: string; courier: string; }",
  counterparts: [{ file: "src/live.ts", line: 15, role: "producer", service: "storefront" }],
  direction: "response",
  evidence: "library_claim",
  expected_type: "{ orderId: string; carrier: string; }",
  kind: "call",
  line: 12,
  method: "SERVER->CLIENT",
  path: "order:shipped",
  resolution_source: "library_claim",
  sent_by: "consumer",
  source: "fact",
  stated: true,
  verdict: {
    detail:
      "Property 'carrier' is missing in type 'order:shipped (server→client) → Response' but required in type 'order:shipped (server→client) → Response Fields that differ: 'carrier' is required by the producer and the consumer does not send it; 'courier' is sent by the consumer and the producer declares no such field.",
    result: "type_mismatch",
    state: "resolved",
  },
};
const pubsubSubscriber: CheckItem = {
  actual_type: "{ orderId: string; amount: number; }",
  counterparts: [{ file: "src/payments.ts", line: 10, role: "consumer", service: "storefront" }],
  direction: "response",
  evidence: "library_claim",
  expected_type: "{ orderId: string; total: number; }",
  kind: "route",
  line: 9,
  method: "PUBSUB",
  path: "payments.settled",
  resolution_source: "library_claim",
  sent_by: "consumer",
  source: "fact",
  stated: true,
  verdict: {
    detail:
      "Property 'total' is missing in type 'payments.settled (pub/sub) → Response' but required in type 'payments.settled (pub/sub) → Response Fields that differ: 'amount' is sent by the consumer and the producer declares no such field; 'total' is required by the producer and the consumer does not send it.",
    result: "type_mismatch",
    state: "resolved",
  },
};

test("a message mismatch read from the listener says the emitting code sends", () => {
  assert.equal(
    typedMismatchClause(c2sListener),
    "code at storefront src/live.ts:12 sends { orderId: string; status: string; }; this code expects { orderId: string; state: string; } & { orderId: string; }",
  );
  // Two senders: neither is named.
  assert.equal(
    typedMismatchClause({
      ...c2sListener,
      counterparts: [
        { role: "consumer", service: "storefront", file: "src/live.ts", line: 12 },
        { role: "consumer", service: "admin-ui", file: "src/live.ts", line: 4 },
      ],
    }),
    "other code sends { orderId: string; status: string; }; this code expects { orderId: string; state: string; } & { orderId: string; }",
  );
  // A pub/sub subscriber reads the same way.
  assert.equal(
    typedMismatchClause(pubsubSubscriber),
    "code at storefront src/payments.ts:10 sends { orderId: string; amount: number; }; this code expects { orderId: string; total: number; }",
  );
});

test("a message mismatch read from the emitter says this code sends and the listener expects", () => {
  assert.equal(
    typedMismatchClause(s2cEmitter),
    "this code sends { orderId: string; courier: string; }; code at storefront src/live.ts:15 expects { orderId: string; carrier: string; }",
  );
  assert.equal(
    typedMismatchClause({ ...s2cEmitter, counterparts: [] }),
    "this code sends { orderId: string; courier: string; }; other code expects { orderId: string; carrier: string; }",
  );
});

test("the surfaces print the message sentence, and never as a response", () => {
  const line = itemLine(c2sListener, "src/realtime.ts");
  assert.ok(
    line.startsWith(
      "- src/realtime.ts:11:1 route CLIENT->SERVER order:update [fact, library_claim] code at storefront src/live.ts:12 sends { orderId: string; status: string; }; this code expects { orderId: string; state: string; } & { orderId: string; }. ",
    ),
    line,
  );
  assert.ok(!line.includes("response is"), line);
  const message = messageOf(s2cEmitter);
  assert.ok(
    message.startsWith(
      "SERVER->CLIENT order:shipped: this code sends { orderId: string; courier: string; }; code at storefront src/live.ts:15 expects { orderId: string; carrier: string; }\n",
    ),
    message,
  );
  assert.ok(!message.includes("response is"), message);
});

test("an HTTP item states no sender and keeps its sentence byte for byte", () => {
  // The pr-seeds route's mismatch as main and this change both answer it.
  const http: CheckItem = {
    actual_type: "{ id: string; total: string; currency: string; } & { id: string; }",
    counterparts: [
      { file: "src/checkout.ts", line: 4, role: "consumer", service: "storefront" },
      { file: "src/orders-client.ts", line: 14, role: "consumer", service: "storefront" },
    ],
    direction: "response",
    evidence: "file_based_route, handler loader",
    expected_type: "{ id: string; total: number; currency: string; }",
    kind: "route",
    line: 9,
    method: "GET",
    path: "/api/v1/orders/:orderId",
    resolution_source: "file_based_route",
    source: "fact",
    stated: true,
    verdict: {
      detail:
        "GET /api/v1/orders/:orderId → Response not assignable to GET /api/v1/orders/:encoded → Response\n  Types of property 'total' are incompatible.\n    string not assignable to number",
      result: "type_mismatch",
      state: "resolved",
    },
  };
  assert.equal(
    typedMismatchClause(http),
    "response is { id: string; total: string; currency: string; } & { id: string; }, a consumer reads { id: string; total: number; currency: string; }",
  );
  assert.equal(
    typedMismatchClause({ ...http, counterparts: http.counterparts!.slice(1) }),
    "response is { id: string; total: string; currency: string; } & { id: string; }, consumer at storefront src/orders-client.ts:14 reads { id: string; total: number; currency: string; }",
  );
});

test("a payload with no types keeps the sentence it had", () => {
  const untyped: CheckItem = {
    kind: "route",
    method: "GET",
    path: "/api/users",
    source: "fact",
    verdict: { state: "resolved", result: "type_mismatch", detail: "not assignable" },
  };
  assert.equal(typedMismatchClause(untyped), null);
  assert.match(itemLine(untyped, "a.ts"), /type_mismatch: not assignable/);
  // Half the fields is not enough to state a side, and neither is a verdict
  // that says something other than "the compiler compared these two".
  assert.equal(
    typedMismatchClause({ ...untyped, direction: "response", actual_type: "Widget" }),
    null,
  );
  assert.equal(
    typedMismatchClause({
      ...untyped,
      direction: "response",
      actual_type: "Widget",
      expected_type: "number",
      verdict: { state: "unresolved", result: null, detail: "a side did not resolve" },
    }),
    null,
  );
});

// carrick#1229: a workspace whose analysis is being done in the cloud is not a
// workspace with no index and nothing happening. The hook renders this on
// every session start.
test("a session that starts while Carrick Cloud is analysing is told so", () => {
  const building = renderSessionStart({
    schema: "carrick.status/0",
    error: "not_indexed",
    message: "no index",
    services: [],
    analysing: [
      "Carrick Cloud is still analysing owner/api — 64% (8570 of 13389 files). Run `carrick resume` when it is done.",
    ],
  });
  assert.match(building, /a scan is building one/);
  assert.match(building, /still analysing owner\/api/);
  assert.match(building, /carrick resume/);

  const handed = runningScanLine({
    scan_id: "5089ed60",
    pid: 1,
    started_at: "2026-09-16T10:00:00Z",
    status: "dispatched",
  });
  assert.match(handed, /handed this workspace to Carrick Cloud/);
  assert.doesNotMatch(handed, /is running|\.log/, "it is not still going, and its log ended");
});

// Who uses the edited file (carrick#2067): one line that counts the uses and
// names the command that lists them, after everything else, and only when the
// hook asks. The uses themselves are the Read hook's to print.
test("an edit's uses are one counted line, never the list", () => {
  const many = Array.from({ length: 400 }, (_, n) => `- f${n} (line ${n + 1}) has 1 caller(s) outside this file: src/x.ts:${n + 1}`);
  for (const result of [
    { ...rechecked(), uses_lines: many },
    { ...fixture("check-mismatch.json"), uses_lines: many },
  ]) {
    const lines = (renderPostToolUse(result) ?? "").split("\n");
    assert.equal(
      lines.at(-1),
      "Other files use what this file declares: `carrick check src/routes/users.ts` lists the 400 uses; open them if this edit changed a signature or a type.",
    );
    assert.equal(lines.some((line) => line.startsWith("- f")), false);
  }
  const uses = fixture("check-uses.json");
  assert.equal(
    renderPostToolUse(uses),
    "Other files use what this file declares: `carrick check src/client.ts` lists the 2 uses; open them if this edit changed a signature or a type.",
  );
});

test("a hook that has already shown a file's uses prints the rest unchanged", () => {
  const uses = fixture("check-uses.json");
  const { uses_lines: _dropped, ...without } = uses;
  assert.equal(renderPostToolUse(uses, undefined, { uses: false }), renderPostToolUse(without));
});

test("a payload without uses lines renders exactly as before", () => {
  for (const name of ["check-mismatch.json", "check-counterpart.json", "check-clean.json"]) {
    const parsed = fixture(name);
    assert.equal(parsed.uses_lines, undefined, name);
    assert.equal(renderPostToolUse(parsed), renderPostToolUse(parsed, undefined, { uses: true }), name);
  }
});

// A1 (P11, D2): a moved row prints when the CLI stated it; one the index
// never judged is never stated, and prints nothing.
test("an edit names the rows outside the file that it moved and the CLI stated, and nothing else", () => {
  const result = rechecked();
  result.recheck = {
    ran: "extraction+types",
    elapsed_ms: 900,
    moved: [
      {
        file: "web/src/client.ts",
        line: 14,
        role: "call",
        method: "GET",
        path: "/api/v2/widgets/:id",
        before: "matched",
        after: "no_route",
        counterparts: [],
        reason: "the index matched this call, and no service serves it now",
        not_judged_before: false,
        stated: true,
      },
      {
        file: "api/src/widgets.ts",
        line: 9,
        role: "route",
        method: "GET",
        path: "/api/widgets/:id",
        before: "not_judged",
        after: "type_mismatch",
        counterparts: ["web web/src/client.ts:20"],
        reason: "x",
        not_judged_before: true,
      },
    ],
  };
  const text = renderPostToolUse(result) ?? "";
  assert.match(
    text,
    /- web\/src\/client\.ts:14: this call GET \/api\/v2\/widgets\/:id matched a route in the index and this edit left it with none\./,
  );
  assert.doesNotMatch(text, /api\/src\/widgets\.ts/);
  assert.doesNotMatch(text, /never judged/);
});

test("a moved row the CLI did not state prints nothing (T5)", () => {
  const result: CheckResult = {
    ...rechecked(),
    items: [],
    recheck: {
      ran: "extraction+types",
      elapsed_ms: 900,
      moved: [
        {
          file: "api/src/widgets.ts",
          line: 9,
          role: "route",
          method: "GET",
          path: "/api/widgets/:id",
          before: "compatible",
          after: "type_mismatch",
          counterparts: ["web web/src/client.ts:20"],
          reason: "x",
          not_judged_before: false,
        },
      ],
    },
  };
  assert.deepEqual(movedLines(result), []);
  assert.equal(renderPostToolUse(result), null);
});

test("a moved row of another build's index says that build may be the cause", () => {
  const result = rechecked();
  result.recheck = {
    ran: "extraction+types",
    elapsed_ms: 900,
    moved: [
      {
        file: "api/src/widgets.ts",
        line: 9,
        role: "route",
        method: "GET",
        path: "/api/widgets/:id",
        before: "compatible",
        after: "type_mismatch",
        counterparts: ["web web/src/client.ts:20"],
        reason: "x",
        not_judged_before: false,
        other_build: true,
        stated: true,
      },
    ],
  };
  const text = renderPostToolUse(result) ?? "";
  assert.match(
    text,
    /api\/src\/widgets\.ts:9: this route GET .* against web web\/src\/client\.ts:20 reads type_mismatch now; the index was built by another carrick version, so this edit may not be the cause\./,
  );
  assert.doesNotMatch(text, /agreed in the index/);
});

test("a re-check that answered with a service at its indexed version never names check --changed", () => {
  // A re-check that answered, with a service judged at its indexed version,
  // never carries it: the Stop hook queues the check (carrick#3466).
  const result = rechecked();
  result.items = result.items!.filter((item) => item.verdict?.result == null || item.verdict.result === "compatible");
  result.recheck = {
    ran: "extraction+types",
    elapsed_ms: 900,
    scope: { reread: ["catalog"], not_reread: [], stale: ["inventory"] },
  };
  assert.doesNotMatch(renderPostToolUse(result) ?? "", /check --changed/);
});

// The Stop hook's session summary speaks only when it found something.

function judgedItem(): CheckItem {
  return {
    kind: "route",
    method: "GET",
    path: "/api/users",
    line: 10,
    col: 1,
    source: "fact",
    counterparts: [{ role: "consumer", service: "web", file: "src/api.ts", line: 4 }],
    verdict: { state: "resolved", result: "compatible", detail: "" },
  };
}

test("a session whose edited files hold no route or call says nothing", () => {
  const result = rechecked();
  result.items = [];
  assert.deepEqual(sessionCheckedLines([{ result, where: "api/users.ts" }], []), { text: "", key: null });
});

test("a session with a contract problem prints the header and its items", () => {
  const result = rechecked();
  const { text, key } = sessionCheckedLines(
    [{ result, where: "src/routes/users.ts" }],
    [{ result, where: "src/routes/users.ts" }],
  );
  assert.match(text, /^Carrick checked the 1 file this session edited \([^)]*\): \d+ contract problems?\.\n- /);
  assert.equal(key, null, "a problem prints every time");
});

test("fresh lines with no problem in the covered answers still print under a header", () => {
  const result = rechecked();
  const quiet = rechecked();
  quiet.items = [];
  const { text } = sessionCheckedLines([{ result: quiet, where: "a.ts" }], [{ result, where: "a.ts" }]);
  assert.match(text, /^Carrick checked the 1 file this session edited/);
  assert.match(text, /\n- /);
});

test("judged operations with no problem are named, up to three, and the rest counted", () => {
  const result = rechecked();
  result.items = [0, 1, 2, 3, 4].map((n) => ({ ...judgedItem(), path: `/api/u${n}`, line: 10 + n }));
  const { text, key } = sessionCheckedLines([{ result, where: "api/users.ts" }], []);
  assert.match(text, /^Carrick checked 5 operations in the file edited this session \(GET \/api\/u0 at api\/users\.ts:10; GET \/api\/u1 at api\/users\.ts:11; GET \/api\/u2 at api\/users\.ts:12; and 2 more\): both sides agree\.$/);
  assert.ok(key !== null && key.split("\n").length === 5);
});

test("a call is named as a call", () => {
  const result = rechecked();
  result.items = [{ ...judgedItem(), kind: "call", method: "POST", path: "/orders", line: 40 }];
  assert.match(sessionCheckedLines([{ result, where: "web/cart.ts" }], []).text, /\(a call to POST \/orders at web\/cart\.ts:40\)/);
});

test("operations whose types were not checked print nothing: no finding, no clean result", () => {
  const result = rechecked();
  result.items = [{ ...judgedItem(), verdict: { state: "not_checked", result: null } }];
  result.type_check = { ran: false, reason: "no tsconfig found", pairs: 1, judged: 0 };
  assert.deepEqual(sessionCheckedLines([{ result, where: "api/users.ts" }], []), { text: "", key: null });
});

// A call the scan did not read (carrick#3688 U4). The CLI marks the lines the
// working tree wrote as `edited`; the hook prints the CLI's own sentence for
// those; the hooks print none of them (carrick#3932), the CLI's check text does.
function withUnread(): CheckResult {
  const result: CheckResult = { ...fixture("check-clean.json"), recheck: { ran: "extraction", elapsed_ms: 900 } };
  result.unread = [
    { file: "src/util/format.ts", line: 12, reason: "value_callee", phrase: "the function called is a value in this code, and Carrick found no function behind it", edited: true },
    { file: "src/util/format.ts", line: 40, reason: "recursion", phrase: "the calls loop back to a function already passed" },
  ];
  return result;
}

test("an edit on an unread call prints nothing (carrick#3932)", () => {
  assert.equal(renderPostToolUse(withUnread(), "util/format.ts"), null);
});

test("unread items never add a line beside a contract problem (carrick#3932)", () => {
  const result = rechecked();
  const plain = renderPostToolUse(result, "api/users.ts");
  assert.ok(plain !== null && plain.includes("api/users.ts"));
  result.unread = [12, 20, 31].map((line) => ({
    file: "api/users.ts",
    line,
    reason: "value_callee",
    phrase: "Carrick can't tell what kind of object this is",
    edited: true,
  }));
  const text = renderPostToolUse(result, "api/users.ts");
  assert.equal(text, plain);
  assert.ok(!String(text).includes("could not read the call"));
});

test("an edit elsewhere says nothing", () => {
  const result = withUnread();
  result.unread = result.unread!.map((item) => ({ ...item, edited: false }));
  assert.equal(renderPostToolUse(result, "util/format.ts"), null);
  delete result.unread;
  assert.equal(renderPostToolUse(result, "util/format.ts"), null);
});

// `tests/fixtures/unread-sites/boundary.expected.json` is written by the Rust
// test `an_unread_site_count_is_a_boundary_line` from the boundary the scanner
// collects, with the lines `ServiceBoundary::lines` prints for it.
test("the port and the cli say the same boundary lines", () => {
  const expected = JSON.parse(
    fs.readFileSync(path.join(testDir, "..", "..", "..", "tests", "fixtures", "unread-sites", "boundary.expected.json"), "utf8"),
  ) as { service: string; boundary: Boundary; lines: string[] };
  assert.deepEqual(boundaryLines(expected.boundary, expected.service), expected.lines);
  assert.ok(expected.lines.some((line) => line.includes("call site(s) Carrick could not resolve to a target; a row may be a call inside the service")));
});

// carrick#3956: a route with several dispatch cases states one row per case at
// one path. The Read hook printed each without its case, so the same sentence
// came out once per case.
function dispatchRows(cases: string[]): CheckResult {
  return {
    ...fixture("check-mismatch.json"),
    items: cases.map((value) => ({
      kind: "route",
      method: "POST",
      path: "/types/check-or-upload",
      dispatch_label: ` {action=${value}}`,
      line: 1,
      col: 1,
      source: "fact",
      counterparts: [{ role: "consumer", service: "cli", file: "src/auth/read.ts", line: 29 }],
      verdict: null,
    })),
  } as CheckResult;
}

test("the Read hook prints each dispatch case once, with its case", () => {
  const out = renderPostRead(dispatchRows(["start-scan", "list-projects", "get-type-reach"]), "index.ts");
  const lines = (out ?? "").split("\n").filter((line) => line.startsWith("- index.ts"));
  assert.equal(lines.length, 3, out ?? "");
  assert.equal(new Set(lines).size, 3);
  assert.match(lines[2] ?? "",/route POST \/types\/check-or-upload \{action=get-type-reach\}\./);
});

test("the Read hook never prints an identical line twice, and keeps its cap", () => {
  const out = renderPostRead(dispatchRows(Array(5).fill("start-scan")), "index.ts") ?? "";
  assert.equal(out.split("\n").filter((line) => line.startsWith("- index.ts")).length, 1, out);
  const many = renderPostRead(dispatchRows(Array.from({ length: 20 }, (_, n) => `case-${n}`)), "index.ts") ?? "";
  assert.equal(many.split("\n").filter((line) => line.startsWith("- index.ts")).length, 12, many);
  assert.match(many, /more are listed by/);
});

// Local-copy refresh T4: a row's line is the index's. In a file the tree has
// moved past and no re-check read, the Read hook names the file, not a line;
// a counterpart's note (changed, or another repo's commit) prints after it.
test("the Read hook withholds the row's line in a changed file and prints counterpart notes", () => {
  const base = dispatchRows(["start-scan"]);
  const item = base.items?.[0] as CheckItem;
  item.counterparts = [
    { role: "consumer", service: "cli", file: "src/a.ts", line_note: "changed since the index" },
    { role: "consumer", service: "web", file: "src/b.ts", line: 9, line_note: "line as of abc1234" },
  ];
  const steady = renderPostRead({ ...base, stale: false }, "index.ts") ?? "";
  assert.match(steady, /- index\.ts:1:1 route/);
  const moved = renderPostRead({ ...base, stale: true, recheck: { ran: "none" } } as CheckResult, "index.ts") ?? "";
  assert.match(moved, /- index\.ts route POST/);
  assert.doesNotMatch(moved, /index\.ts:1:1/);
  assert.match(moved, /cli src\/a\.ts \(changed since the index\), web src\/b\.ts:9 \(line as of abc1234\)/);
});

// Local-copy refresh T2: the Read hook says the repo's copy is kept back, with
// the clause the record holds and no wording of its own; a current copy adds nothing.
test("the Read hook ends its header with the record's kept clause, and only for a kept copy", () => {
  const base = { ...dispatchRows(["start-scan"]), index_commit: "abcdef1234567" } as CheckResult;
  const plain = renderPostRead(base, "index.ts") ?? "";
  assert.doesNotMatch(plain, /kept back/);
  const clause = "CLAUSE-FROM-THE-RECORD";
  const kept = renderPostRead({ ...base, copy_kept: { reason_short: clause, behind: 3 } }, "index.ts") ?? "";
  assert.match(kept, new RegExp(`\\(indexed at abcdef1, kept back: ${clause}\\)`));
  assert.equal(kept.replace(`, kept back: ${clause}`, ""), plain);
});

test("a check answer's copy_kept is read from the wire, and absent stays absent", () => {
  const wire = (extra: object) =>
    parseCheckResult(JSON.stringify({ schema: SCHEMA, items: [], ...extra }));
  assert.deepEqual(wire({ copy_kept: { reason_short: "x", behind: 2 } })?.copy_kept, { reason_short: "x", behind: 2 });
  assert.equal(wire({})?.copy_kept, undefined);
  assert.equal(wire({ copy_kept: { behind: 2 } })?.copy_kept, undefined);
});

// HM4 T3: an early answer's moved-rows headline follows the moved rows' roles.
test("moved call rows head their early block as calls, routes as routes, a mix as both", () => {
  const row = (role: "route" | "call") => ({
    file: "src/orders.ts", line: 6, role, method: "CLIENT->SERVER", path: "order:update",
    before: "compatible" as const, after: "type_mismatch" as const, counterparts: ["listener src/listen.ts:3"],
    reason: "x", not_judged_before: false, stated: true,
  });
  const head = (roles: Array<"route" | "call">) =>
    renderPostToolUse(
      { schema: "carrick.check/0", file: "src/types.ts", items: [], recheck: { ran: "extraction+types", elapsed_ms: 1, moved: roles.map(row) } },
      "src/types.ts",
      { early: true },
    )?.split("\n")[0];
  assert.match(head(["call"])!, /; calls in other files broke:$/);
  assert.match(head(["route"])!, /; routes in other files broke:$/);
  assert.match(head(["route", "call"])!, /; routes and calls in other files broke:$/);
});

// T2 (carrick#4742, R3; the compiler half of carrick#4720): an early row says which copy of the other side it read.
const earlyMoved = (over: Partial<MovedRow> = {}): MovedRow => ({
  file: "api/src/widgets.ts",
  line: 9,
  role: "route",
  method: "GET",
  path: "/api/widgets/:id",
  before: "compatible",
  after: "type_mismatch",
  counterparts: ["web web/src/client.ts:20"],
  reason: "x",
  not_judged_before: false,
  stated: true,
  main_commit: "0123456789abcdef0123456789abcdef01234567",
  ...over,
});
const earlyResultOf = (moved: MovedRow[]): CheckResult => ({ ...rechecked(), items: [], recheck: { ran: "extraction+types", elapsed_ms: 0, moved } });

test("T2: an early moved row agreed before the edit, not in the index, and names the commit it read", () => {
  const lines = movedLines(earlyResultOf([earlyMoved()]));
  assert.match(lines[0]!, /agreed before the edit and now reads type_mismatch\.$/);
  assert.doesNotMatch(lines.join("\n"), /in the index/);
  assert.match(lines[1]!, /^ {2}The caller's side was read from main at 0123456\.$/);
});

test("T2: an early moved row that already stood makes no claim about before", () => {
  const lines = movedLines(earlyResultOf([earlyMoved({ standing: true })]));
  assert.doesNotMatch(lines[0]!, /agreed/);
  assert.match(lines[0]!, /now reads type_mismatch\.$/);
});

test("T2: the copy line says the index has no commit when the fact file names none", () => {
  const lines = movedLines(earlyResultOf([earlyMoved({ main_commit: null })]));
  assert.equal(lines[1], "  The caller's side was read from main as of the last index.");
});

test("T2: part 2's moved row keeps its words and gets no copy line", () => {
  const { main_commit: _drop, ...part2 } = earlyMoved();
  const lines = movedLines(earlyResultOf([part2 as MovedRow]));
  assert.equal(lines.length, 1);
  assert.match(lines[0]!, /agreed in the index and now reads type_mismatch\.$/);
});

test("T2: an early item line is followed by its copy line, outside the 400-character cap", () => {
  const item: CheckItem = {
    kind: "route",
    method: "GET",
    path: "/widgets",
    line: 3,
    direction: "response",
    verdict: { state: "resolved", result: "type_mismatch", detail: "x".repeat(380) },
    stated: true,
    main_commit: "0123456789abcdef0123456789abcdef01234567",
  };
  const text = renderPostToolUse({ ...rechecked(), items: [item] }, "api/src/widgets.ts", { early: true }) ?? "";
  const rows = text.split("\n");
  const at = rows.findIndex((row) => row.startsWith("- api/src/widgets.ts:3"));
  assert.ok(rows[at]!.length <= 400, `${rows[at]!.length}`);
  assert.equal(rows[at + 1], "  The caller's side was read from main at 0123456.");
});

// carrick#4721: a narrowed check makes no claim about before the edit and names what it left out.
test("carrick#4721: an early moved row from a narrowed check says what it did not check, and claims nothing about before the edit", () => {
  const lines = movedLines(earlyResultOf([earlyMoved({ narrowed: ["id", "name"] })]));
  assert.equal(
    lines[0],
    "- api/src/widgets.ts:9: this route GET /api/widgets/:id against web web/src/client.ts:20 now reads type_mismatch, with id, name left out because they already differed from the caller's type.",
  );
  assert.doesNotMatch(lines[0]!, /agreed/);
});

test("carrick#4721: with one property left out the moved row's sentence agrees in number", () => {
  const lines = movedLines(earlyResultOf([earlyMoved({ narrowed: ["id"] })]));
  assert.equal(
    lines[0],
    "- api/src/widgets.ts:9: this route GET /api/widgets/:id against web web/src/client.ts:20 now reads type_mismatch, with id left out because it already differed from the caller's type.",
  );
});

test("carrick#4721: a moved row without `narrowed`, or with an empty list, is worded as it was", () => {
  const plain = movedLines(earlyResultOf([earlyMoved()]));
  assert.match(plain[0]!, /agreed before the edit and now reads type_mismatch\.$/);
  assert.deepEqual(movedLines(earlyResultOf([earlyMoved({ narrowed: [] })])), plain);
});

// carrick#5281: the hook names the line that caused a break, only when it is in a file other than the edited one.
const REPO = "/w/repo";
const causeAt = (over: Record<string, unknown> = {}) => ({ path: `${REPO}/api/src/shapes.ts`, line: 14, start: 2, end: 6, field: "ok", kind: "field" as const, ...over });
const withRepo = (result: CheckResult): CheckResult => ({ ...result, repo: REPO, file: "api/src/widgets.ts" });

test("carrick#5281: a moved row whose cause is in another file prints it, after the row and before the copy line, for each kind", () => {
  const cases: Array<[ReturnType<typeof causeAt>, string]> = [
    [causeAt(), "  The value's 'ok' is set at api/src/shapes.ts:14."],
    [causeAt({ kind: "variable" }), "  The value is the variable set at api/src/shapes.ts:14."],
    [causeAt({ kind: "object" }), "  The value is the object at api/src/shapes.ts:14, which has no 'ok'."],
  ];
  for (const [cause, line] of cases) {
    const lines = movedLines(withRepo(earlyResultOf([earlyMoved({ cause })])));
    assert.equal(lines.length, 3, lines.join("\n"));
    assert.match(lines[0]!, /^- api\/src\/widgets\.ts:9: /);
    assert.equal(lines[1], line);
    assert.match(lines[2]!, /^ {2}The caller's side was read from main/);
  }
});

test("carrick#5281: a cause in the edited file adds nothing, and a row with no cause reads as before", () => {
  const plain = movedLines(withRepo(earlyResultOf([earlyMoved()])));
  assert.deepEqual(movedLines(withRepo(earlyResultOf([earlyMoved({ cause: causeAt({ path: `${REPO}/api/src/widgets.ts` }) })]))), plain);
  assert.equal(plain.length, 2);
  // Without the result naming its repo the edited file is unknown: nothing is added.
  const { repo: _repo, ...unnamed } = earlyResultOf([earlyMoved({ cause: causeAt() })]);
  assert.deepEqual(movedLines(unnamed), plain);
});

test("carrick#5281: an early item whose cause is in another file prints it between its line and its copy line; in the edited file nothing", () => {
  const item = (cause: ReturnType<typeof causeAt>): CheckItem => ({
    kind: "route",
    method: "GET",
    path: "/widgets",
    line: 3,
    direction: "response",
    verdict: { state: "resolved", result: "type_mismatch", detail: "x" },
    stated: true,
    main_commit: "0123456789abcdef0123456789abcdef01234567",
    cause,
  });
  const text = (cause: ReturnType<typeof causeAt>): string[] =>
    (renderPostToolUse({ ...withRepo(rechecked()), items: [item(cause)] }, "api/src/widgets.ts", { early: true }) ?? "").split("\n");
  const rows = text(causeAt());
  const at = rows.findIndex((row) => row.startsWith("- api/src/widgets.ts:3"));
  assert.equal(rows[at + 1], "  The value's 'ok' is set at api/src/shapes.ts:14.");
  assert.equal(rows[at + 2], "  The caller's side was read from main at 0123456.");
  const same = text(causeAt({ path: `${REPO}/api/src/widgets.ts` }));
  assert.equal(same.some((row) => row.includes("is set at")), false);
  assert.equal(same.length, rows.length - 1);
});

test("carrick#5281: the cause line is cut at the same length as the others", () => {
  const lines = movedLines(withRepo(earlyResultOf([earlyMoved({ cause: causeAt({ field: "f".repeat(500) }) })])));
  assert.equal(lines[1]!.length, MAX_EDIT_LINE_CHARS);
});

// carrick#5284 C9: a moved row of the request side reads as the route's body; a response row reads as today. The
// wording is the copy-passed one.
test("carrick#5284: a moved request row names the body its callers send; a response row is unchanged", () => {
  const row = (over: Partial<MovedRow> = {}): MovedRow => ({
    file: "api/src/items.ts", line: 9, role: "route", method: "POST", path: "/items", before: "compatible", after: "type_mismatch",
    counterparts: ["web web/src/client.ts:20"], reason: "x", not_judged_before: false, stated: true, ...over,
  });
  const lines = (r: MovedRow): string[] => movedLines({ ...rechecked(), recheck: { ran: "extraction+types", elapsed_ms: 1, moved: [r] } });
  const from = "web web/src/client.ts:20";
  assert.deepEqual(lines(row({ direction: "request" })), [`- api/src/items.ts:9: this route POST /items against the request body sent from ${from} agreed in the index and now reads type_mismatch.`]);
  // An early row (it carries its copy of main) also names the copy its callers' types were read from, as a response row does.
  assert.deepEqual(lines(row({ direction: "request", main_commit: "abc1234", named_files: [] })).slice(0, 1), [`- api/src/items.ts:9: this route POST /items against the request body sent from ${from} agreed before the edit and now reads type_mismatch.`]);
  assert.deepEqual(lines(row({ direction: "request", main_commit: "abc1234", named_files: [], standing: true })).slice(0, 1), [`- api/src/items.ts:9: this route POST /items against the request body sent from ${from} now reads type_mismatch.`]);
  assert.deepEqual(lines(row({ direction: "request", counterparts: [] })), ["- api/src/items.ts:9: this route POST /items against the request body its callers send agreed in the index and now reads type_mismatch."]);
  assert.deepEqual(lines(row()), [`- api/src/items.ts:9: this route POST /items against ${from} agreed in the index and now reads type_mismatch.`]);
});

// carrick#5321 review finding 4: a refresh that could read no repo in records
// why, repo by repo. The session start states that and what to do, never
// "`carrick refresh` downloads the index", which would do the same again.
test("a workspace whose hosted index could not be read in says why and what to do", () => {
  const line =
    "orders: the hosted index is at 0123456, which this checkout's HEAD does not hold. Run `git pull` on main, or merge main into this branch, then `carrick refresh`.";
  const said = renderSessionStart({
    schema: "carrick.status/0",
    error: "not_indexed",
    message: "no index",
    services: [],
    kept_back: [{ repo: "example/orders", path: "/w/orders", line, reason_short: "not read in yet" }],
  });
  assert.match(said, /no index for this workspace yet/);
  assert.ok(said.includes(line), said);
  assert.doesNotMatch(said, /downloads the index/);

  const plain = renderSessionStart({ schema: "carrick.status/0", error: "not_indexed", message: "no index", services: [] });
  assert.match(plain, /downloads the index/, "with no record, the line is as it was");
});
