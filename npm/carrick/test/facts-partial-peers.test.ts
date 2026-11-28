// A fn or op line whose row ships its parts (writer 15: `lead`, `shown`,
// `others[].loc`) names the callers proven on disk and counts the rest
// (carrick#5176). A caller whose file changed since the index is left out;
// every other stop still silences the whole line. Zero proven stays silent.

import test from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import { fnRow, lineOf, workspace } from "./facts-helpers.ts";
import type { Ws } from "./facts-helpers.ts";
import { factLines } from "../src/facts/lines.ts";

const ORDERS = ["export function loadOrder(id: string) {", "  const key = `order:${id}`;", "  return cache.get(key);", "}", ""].join("\n");
const caller = (name: string) => `export function ${name}() {\n  return loadOrder("1");\n}\n`;
const LEAD = "loadOrder is called from";
const loc = (n: string) => `web/src/${n}.ts:2`;
const peer = (n: string) => ({ repo: "web", file: `src/${n}.ts`, line: 2, name: `use${n}`, loc: loc(n) });
const files = (names: string[]) => ({ "api/src/orders.ts": ORDERS, ...Object.fromEntries(names.map((n) => [`web/src/${n}.ts`, caller(`use${n}`)])) });
const fnWith = (names: string[], parts = true) => {
  const others = names.map(peer);
  const text = `${LEAD} ${others.slice(0, 3).map((o) => o.loc).join(", ")}${others.length > 3 ? ` (+${others.length - 3} more)` : ""}`;
  const base = { ...fnRow("loadOrder", text), others: parts ? others : others.map(({ loc: _loc, ...rest }) => rest), total: others.length };
  return parts ? { ...base, lead: LEAD, shown: 3 } : base;
};
const inLoadOrder = (ws: Ws) => {
  const file = ws.at("api/src/orders.ts");
  return { file, lines: [lineOf(file, "const key")], removed: [], removedText: [] };
};
const change = (ws: Ws, n: string) => fs.writeFileSync(ws.at(`web/src/${n}.ts`), `// moved\n${caller(`use${n}`)}`);

test("one of three callers changed: the line names the two proven and counts the one", async (t) => {
  const ws = await workspace(t, files(["a", "b", "c"]), [fnWith(["a", "b", "c"])]);
  change(ws, "b");
  const out = await factLines(ws.root, [inLoadOrder(ws)], undefined);
  assert.deepEqual(out.lines, [`${LEAD} ${loc("a")}, ${loc("c")} (+1 more in files that changed since the index)`]);
  assert.deepEqual(out.stops, { peer_changed_callers: 1 });
  assert.deepEqual(out.callersRead, [inLoadOrder(ws).file]);
});

test("all unchanged: the text prints verbatim", async (t) => {
  const row = fnWith(["a", "b", "c"]);
  const ws = await workspace(t, files(["a", "b", "c"]), [row]);
  const out = await factLines(ws.root, [inLoadOrder(ws)], undefined);
  assert.deepEqual(out.lines, [row.text]);
  assert.deepEqual(out.stops, {});
});

test("all three changed: silent, one peer_changed", async (t) => {
  const ws = await workspace(t, files(["a", "b", "c"]), [fnWith(["a", "b", "c"])]);
  for (const n of ["a", "b", "c"]) change(ws, n);
  const out = await factLines(ws.root, [inLoadOrder(ws)], undefined);
  assert.deepEqual(out.lines, []);
  assert.deepEqual(out.stops, { peer_changed: 1 });
  // Silent: the binary's uses-count line is not suppressed.
  assert.deepEqual(out.callersRead, []);
});

test("five callers, one changed: the clause counts the proven past three and the left out", async (t) => {
  const names = ["a", "b", "c", "d", "e"];
  const ws = await workspace(t, files(names), [fnWith(names)]);
  change(ws, "d");
  const out = await factLines(ws.root, [inLoadOrder(ws)], undefined);
  assert.deepEqual(out.lines, [`${LEAD} ${loc("a")}, ${loc("b")}, ${loc("c")} (+1 more, and 1 in files that changed since the index)`]);
  assert.deepEqual(out.stops, { peer_changed_callers: 1 });
});

test("an op row with two peers, one changed: the op lead plus the proven place", async (t) => {
  const others = ["a", "b"].map((n) => ({ service: "web", repo: "web", file: `src/${n}.ts`, line: 2, loc: loc(n) }));
  const row = {
    k: "op", side: "consumer", protocol: "http", label: "GET /orders", service: "api", repo: "api", file: "src/orders.ts", line: 2,
    name: "loadOrder", site: null, others, total: 0, source: "call", text: `GET /orders is called at ${loc("a")}, ${loc("b")}`,
    lead: "GET /orders is called at", shown: 3,
  };
  const ws = await workspace(t, files(["a", "b"]), [row]);
  change(ws, "a");
  const out = await factLines(ws.root, [inLoadOrder(ws)], undefined);
  assert.deepEqual(out.lines, [`GET /orders is called at ${loc("b")} (+1 more in files that changed since the index)`]);
  assert.deepEqual(out.stops, { peer_changed_callers: 1 });
});

test("a row without lead keeps the all-or-nothing proof", async (t) => {
  const ws = await workspace(t, files(["a", "b", "c"]), [fnWith(["a", "b", "c"], false)]);
  change(ws, "b");
  const out = await factLines(ws.root, [inLoadOrder(ws)], undefined);
  assert.deepEqual(out.lines, []);
  assert.deepEqual(out.stops, { peer_changed: 1 });
});

test("a caller in a repo with no checkout here silences the whole line", async (t) => {
  const row = fnWith(["a", "b"]);
  (row.others as unknown[]).push({ repo: "billing", file: "src/x.ts", line: 2, name: "x", loc: "billing/src/x.ts:2" });
  const ws = await workspace(t, files(["a", "b"]), [row]);
  change(ws, "a");
  const out = await factLines(ws.root, [inLoadOrder(ws)], undefined);
  assert.deepEqual(out.lines, []);
  assert.deepEqual(out.stops, { peer_not_checked_out: 1 });
});
