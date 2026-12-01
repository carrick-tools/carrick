// carrick#5284 C8: confirm or correct for an early REQUEST break (a route's body read against its callers). An early
// request row joins part 2's request-side route item or moved row; part 2's response-side break of the same route is
// another statement and leaves the early request break standing. Early RESPONSE rows keep today's rule. Hand-built
// results, no runtime. Every name is invented.

import test from "node:test";
import assert from "node:assert/strict";
import { compareEarly, confirmedResult, earlyRows, toldBreak, withEarlyBreaks, withoutTold, withoutUnsettled } from "../src/hook/confirm.ts";
import type { CheckItem, CheckResult, MovedRow } from "../src/contract.ts";

const detail = "'m' is missing. The caller sends '{ a: string; }'; this code expects '{ m: string; }'.";
const RAN = { ran: "extraction+types" as const, elapsed_ms: 1 };

const route = (direction: "request" | "response", over: Partial<CheckItem> = {}): CheckItem => ({
  kind: "route", method: "POST", path: "/items", line: 4, direction,
  verdict: { state: "resolved", result: "type_mismatch", detail },
  counterparts: [{ role: "consumer", service: "web", file: "src/web.ts", line: 8 }], stated: true, ...over,
});
const result = (items: CheckItem[], moved: MovedRow[] = []): CheckResult => ({ schema: "carrick.check/0", file: "src/items.ts", items, recheck: { ...RAN, ...(moved.length > 0 ? { moved } : {}) } });
const movedRow = (direction: "request" | undefined, over: Partial<MovedRow> = {}): MovedRow => ({
  file: "src/other.ts", line: 4, role: "route", method: "POST", path: "/items", before: "compatible", after: "type_mismatch", counterparts: [], reason: detail, not_judged_before: false, stated: true,
  ...(direction === undefined ? {} : { direction }), ...over,
});

test("an early request break and part 2's request break of the route: same", () => {
  const compared = compareEarly(result([route("request")]), result([route("request", { verdict: { state: "resolved", result: "type_mismatch", detail: "part 2's words" } })]));
  assert.equal(compared.rows[0]?.outcome, "same");
  assert.equal(compared.part2Only.length, 0);
});

test("part 2's response break only: the early request break stands", () => {
  const compared = compareEarly(result([route("request")]), result([route("response")]));
  assert.equal(compared.rows[0]?.outcome, "part3_only");
  assert.equal(compared.rows[0]?.p2_state, "absent");
  // Part 2's response row is the route's other statement: it prints as its own row.
  assert.equal(compared.part2Only.length, 1);
});

test("part 2 calls the request side compatible: corrected, whatever its response side says", () => {
  const compatible = route("request", { verdict: { state: "resolved", result: "compatible" }, stated: false });
  const compared = compareEarly(result([route("request")]), result([compatible, route("response")]));
  assert.equal(compared.rows[0]?.outcome, "differ");
  assert.equal(compared.rows[0]?.corrected, true);
});

test("an early response break still joins a response-side item, and states 'part 2 says a request break' as part2_only", () => {
  const same = compareEarly(result([route("response")]), result([route("response")]));
  assert.equal(same.rows[0]?.outcome, "same");
  const request = compareEarly(result([route("response")]), result([route("request")]));
  assert.equal(request.rows[0]?.outcome, "part3_only", "a request-side break of part 2 leaves the early response break standing");
  assert.equal(request.part2Only.length, 1);
  // An item with no direction is the response side, as before.
  const bare = compareEarly(result([route("response")]), result([route("response", { direction: undefined })]));
  assert.equal(bare.rows[0]?.outcome, "same");
});

test("a moved request row joins part 2's moved row (it has no side); keys and listings keep the two sides apart", () => {
  const early = result([], [movedRow("request")]);
  assert.equal(compareEarly(early, result([], [movedRow("request")])).rows[0]?.outcome, "same");
  // The CLI writes no side on a moved row: a part-2 row with none answers an early row of either side (interim; carrick#5284).
  assert.equal(compareEarly(early, result([], [movedRow(undefined)])).rows[0]?.outcome, "same", "part 2's moved row has no side, as the CLI writes it");
  assert.equal(compareEarly(result([], [movedRow(undefined)]), result([], [movedRow(undefined)])).rows[0]?.outcome, "same", "response rows: today's rule");
  const [request] = earlyRows(early);
  const [response] = earlyRows(result([], [movedRow(undefined)]));
  assert.notEqual(request!.key, response!.key);
  assert.equal(request!.key, "src/other.ts\0POST /items\0request");
  assert.equal(response!.key, "src/other.ts\0POST /items", "a response key keeps its bytes");
  assert.match(request!.listed, /::request::/);
  const [item] = earlyRows(result([route("request")]));
  assert.equal(item!.key, "src/items.ts\0POST /items\0request");
  assert.equal(earlyRows(result([route("response")]))[0]!.key, "src/items.ts\0POST /items");
});

test("a request break part 2 did not judge counts as the early item it was, in the request direction", () => {
  const early = result([], [movedRow("request")]);
  const counted = withEarlyBreaks(result([]), early);
  assert.equal(counted.items?.[0]?.direction, "request");
  assert.equal(withEarlyBreaks(result([]), result([], [movedRow(undefined)])).items?.[0]?.direction, "response");
});

test("confirmedResult drops part 2's request item an early request row said, and keeps its response item", () => {
  const early = result([route("request")]);
  const full = result([route("request"), route("response")]);
  const said = new Set(earlyRows(early).map((r) => r.key));
  const confirmed = confirmedResult(full, early, said).result;
  assert.deepEqual(confirmed.items?.map((i) => i.direction), ["response"]);
});

// The shape the CLI writes (`MovedRow`, src/local_mode/contract.rs): no `direction`, no `main_commit`, `run` or `named_files`.
const cliMoved = (over: Partial<MovedRow> = {}): MovedRow => movedRow(undefined, over);

test("a request break in another file than the route: part 2's moved row (no side) answers it, once", () => {
  const early = result([], [movedRow("request")]);
  const full = result([], [cliMoved({ reason: "part 2's words" })]);
  const compared = compareEarly(early, full);
  assert.equal(compared.rows[0]?.outcome, "same");
  assert.equal(compared.part2Only.length, 0, "part 2's row is not a second statement");
  const said = new Set(earlyRows(early).map((r) => r.key));
  assert.equal(confirmedResult(full, early, said).result.recheck?.moved?.length ?? 0, 0, "the break prints once: part 2's row is dropped");
  const counted = withEarlyBreaks(full, early);
  assert.equal(counted.items?.length ?? 0, 0, "and is counted once");
  assert.equal(counted.recheck?.moved?.length, 1);
});

test("an early response row and an early request row of one route are answered one to one by two part-2 moved rows", () => {
  const early = result([], [movedRow(undefined, { after: "type_mismatch" }), movedRow("request", { after: "type_mismatch" })]);
  const two = compareEarly(early, result([], [cliMoved(), cliMoved({ reason: "second" })]));
  assert.deepEqual(two.rows.map((c) => c.outcome), ["same", "same"]);
  assert.notEqual(two.rows[0]!.match, two.rows[1]!.match, "each early row has its own part-2 row");
  assert.equal(two.part2Only.length, 0);
  // One part-2 row cannot answer both: the other early row stands.
  const one = compareEarly(early, result([], [cliMoved()]));
  assert.deepEqual(one.rows.map((c) => c.outcome).sort(), ["part3_only", "same"]);
});

test("a request break already told is not printed again as part 2's moved row (no side)", () => {
  const early = result([], [movedRow("request", { run: "e1.1" })]);
  const [row] = earlyRows(early);
  const told = new Set([toldBreak(row!.listed, row!.run)]);
  const out = withoutTold(result([], [cliMoved()]), "src/items.ts", [early], (key) => told.has(key));
  assert.equal(out.result.recheck?.moved?.length ?? 0, 0, "withheld: the request break was told");
  const untold = withoutTold(result([], [cliMoved()]), "src/items.ts", [early], () => false);
  assert.equal(untold.result.recheck?.moved?.length, 1, "printed when it was not told");
});

test("an unsettled early request break leaves part 2's response item of the route; an unsettled response break leaves its request item", () => {
  const unsettled = (early: CheckResult): CheckResult => {
    const newest = new Map([["orders", { result: early, engine: "e2" }]]);
    const full = result([route("request"), route("response")]);
    return withoutUnsettled(full, [{ result: early, service: "orders" }], newest);
  };
  assert.deepEqual(unsettled(result([route("request", { run: "e1.1" })])).items?.map((i) => i.direction), ["response"]);
  assert.deepEqual(unsettled(result([route("response", { run: "e1.1" })])).items?.map((i) => i.direction), ["request"]);
});
