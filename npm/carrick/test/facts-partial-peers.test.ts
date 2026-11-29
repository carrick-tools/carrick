// A fn or op line whose row ships its parts (writer 15: `lead`, `shown`,
// `others[].loc`) names the callers proven on disk and counts the rest
// (carrick#5176). A caller whose file changed since the index is left out;
// every other stop still silences the whole line. Zero proven stays silent.

import test from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { countingGit, fnRow, lineOf, workspace } from "./facts-helpers.ts";
import type { Ws } from "./facts-helpers.ts";
import { gitIn } from "./facts-repos.ts";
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
// The call line itself edited: the caller cannot be placed.
const change = (ws: Ws, n: string) => fs.writeFileSync(ws.at(`web/src/${n}.ts`), caller(`use${n}`).replace('loadOrder("1")', 'loadOrder("2")'));
// Lines added above the call: it moves down, its text unchanged.
const insertTop = (ws: Ws, n: string, count: number) => fs.writeFileSync(ws.at(`web/src/${n}.ts`), `${"// added\n".repeat(count)}${caller(`use${n}`)}`);
const insertBelow = (ws: Ws, n: string) => fs.appendFileSync(ws.at(`web/src/${n}.ts`), "// added\n");
const at = (n: string, line: number) => `web/src/${n}.ts:${line}`;
const CLAUSE = "in files that changed since the index";
const DIFF = /diff --no-ext-diff/;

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

test("all three changed and none holds the name: silent, one peer_changed", async (t) => {
  const ws = await workspace(t, files(["a", "b", "c"]), [fnWith(["a", "b", "c"])]);
  for (const n of ["a", "b", "c"]) fs.writeFileSync(ws.at(`web/src/${n}.ts`), "export {};\n");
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

test("A: a caller whose file gained lines above the call is named at its moved line", async (t) => {
  const ws = await workspace(t, files(["a", "b", "c"]), [fnWith(["a", "b", "c"])]);
  insertTop(ws, "b", 3);
  const out = await factLines(ws.root, [inLoadOrder(ws)], undefined);
  assert.deepEqual(out.lines, [`${LEAD} ${loc("a")}, ${at("b", 5)}, ${loc("c")}`]);
  assert.deepEqual(out.stops, { peer_moved_callers: 1 });
  assert.deepEqual(out.callersRead, [inLoadOrder(ws).file]);
});

test("A: lines added below the call leave its line number", async (t) => {
  const ws = await workspace(t, files(["a", "b", "c"]), [fnWith(["a", "b", "c"])]);
  insertBelow(ws, "b");
  const out = await factLines(ws.root, [inLoadOrder(ws)], undefined);
  assert.deepEqual(out.lines, [`${LEAD} ${loc("a")}, ${loc("b")}, ${loc("c")}`]);
  assert.deepEqual(out.stops, {});
});

test("A: the call line edited: unplaced, counted in the clause and in peer_changed_callers", async (t) => {
  const ws = await workspace(t, files(["a", "b", "c"]), [fnWith(["a", "b", "c"])]);
  change(ws, "b");
  const out = await factLines(ws.root, [inLoadOrder(ws)], undefined);
  assert.deepEqual(out.lines, [`${LEAD} ${loc("a")}, ${loc("c")} (+1 more ${CLAUSE})`]);
  assert.deepEqual(out.stops, { peer_changed_callers: 1 });
});

test("A: every caller file byte-identical: the text verbatim and no diff run", async (t) => {
  const row = fnWith(["a", "b", "c"]);
  const ws = await workspace(t, files(["a", "b", "c"]), [row]);
  const git = countingGit(t);
  const out = await factLines(ws.root, [inLoadOrder(ws)], undefined, { env: { ...process.env, PATH: git.path } });
  assert.deepEqual(out.lines, [row.text]);
  assert.equal(git.calls(DIFF), 0);
});

test("A: a loc that does not end in the line leaves that caller unplaced", async (t) => {
  const row = fnWith(["a", "b", "c"]);
  (row.others as unknown as Array<{ loc: string }>)[1]!.loc = "web/src/b.ts";
  const ws = await workspace(t, files(["a", "b", "c"]), [row]);
  insertTop(ws, "b", 3);
  const out = await factLines(ws.root, [inLoadOrder(ws)], undefined);
  assert.deepEqual(out.lines, [`${LEAD} ${loc("a")}, ${loc("c")} (+1 more ${CLAUSE})`]);
  assert.deepEqual(out.stops, { peer_changed_callers: 1 });
});

test("A: a diff over the line limit leaves that caller unplaced, the others still print", async (t) => {
  const ws = await workspace(t, files(["a", "b", "c"]), [fnWith(["a", "b", "c"])]);
  insertTop(ws, "b", 2001);
  insertTop(ws, "c", 3);
  const out = await factLines(ws.root, [inLoadOrder(ws)], undefined);
  assert.deepEqual(out.lines, [`${LEAD} ${loc("a")}, ${at("c", 5)} (+1 more ${CLAUSE})`]);
  assert.deepEqual(out.stops, { peer_moved_callers: 1, peer_changed_callers: 1 });
});

test("A: a diff that runs past the budget leaves that caller unplaced and no further diff runs", async (t) => {
  const ws = await workspace(t, files(["a", "b", "c"]), [fnWith(["a", "b", "c"])]);
  insertTop(ws, "b", 3);
  insertTop(ws, "c", 3);
  const git = countingGit(t, { slowOn: "diff" });
  const out = await factLines(ws.root, [inLoadOrder(ws)], undefined, { env: { ...process.env, PATH: git.path, CARRICK_FACTS_DIFF_BUDGET_MS: "800" } });
  assert.deepEqual(out.lines, [`${LEAD} ${loc("a")} (+2 more ${CLAUSE})`]);
  assert.deepEqual(out.stops, { peer_changed_callers: 2 });
  assert.equal(git.calls(DIFF), 1);
});

test("A: past the shown callers a changed file is not diffed: one diff for five callers", async (t) => {
  const names = ["c1", "c2", "c3", "c4", "c5"];
  const ws = await workspace(t, files(names), [fnWith(names)]);
  insertTop(ws, "c2", 3);
  insertTop(ws, "c4", 3);
  const git = countingGit(t);
  const out = await factLines(ws.root, [inLoadOrder(ws)], undefined, { env: { ...process.env, PATH: git.path } });
  assert.deepEqual(out.lines, [`${LEAD} ${loc("c1")}, ${at("c2", 5)}, ${loc("c3")} (+1 more, and 1 ${CLAUSE})`]);
  assert.deepEqual(out.stops, { peer_moved_callers: 1, peer_changed_callers: 1 });
  assert.equal(git.calls(DIFF), 1);
});

test("A: four callers with the call line edited in each: three diffs, then the files only", async (t) => {
  const names = ["a", "b", "c", "d"];
  const ws = await workspace(t, files(names), [fnWith(names)]);
  for (const n of names) change(ws, n);
  const git = countingGit(t);
  const out = await factLines(ws.root, [inLoadOrder(ws)], undefined, { env: { ...process.env, PATH: git.path } });
  // Three diffs found no place; the files that still hold the name are named without lines.
  assert.deepEqual(out.lines, [`${LEAD} web/src/a.ts (changed since the index), web/src/b.ts (changed since the index), web/src/c.ts (changed since the index) (+1 more)`]);
  assert.deepEqual(out.stops, { peer_changed_files_only: 1 });
  assert.equal(git.calls(DIFF), 3);
});

test("A: an op row with two peers, one moved: the op lead and both places", async (t) => {
  const others = ["a", "b"].map((n) => ({ service: "web", repo: "web", file: `src/${n}.ts`, line: 2, loc: loc(n) }));
  const row = {
    k: "op", side: "consumer", protocol: "http", label: "GET /orders", service: "api", repo: "api", file: "src/orders.ts", line: 2,
    name: "loadOrder", site: null, others, total: 0, source: "call", text: `GET /orders is called at ${loc("a")}, ${loc("b")}`,
    lead: "GET /orders is called at", shown: 3,
  };
  const ws = await workspace(t, files(["a", "b"]), [row]);
  insertTop(ws, "a", 3);
  const out = await factLines(ws.root, [inLoadOrder(ws)], undefined);
  assert.deepEqual(out.lines, [`GET /orders is called at ${at("a", 5)}, ${loc("b")}`]);
  assert.deepEqual(out.stops, { peer_moved_callers: 1 });
});

const NOTE = "(changed since the index)";
const file = (n: string) => `web/src/${n}.ts`;
const stripName = (ws: Ws, n: string) => fs.writeFileSync(ws.at(file(n)), "export function other() {\n  return 1;\n}\n");

test("B: no caller proven or placed: the files are named without lines", async (t) => {
  const ws = await workspace(t, files(["a", "b", "c"]), [fnWith(["a", "b", "c"])]);
  for (const n of ["a", "b", "c"]) change(ws, n);
  const out = await factLines(ws.root, [inLoadOrder(ws)], undefined);
  assert.deepEqual(out.lines, [`${LEAD} ${file("a")} ${NOTE}, ${file("b")} ${NOTE}, ${file("c")} ${NOTE}`]);
  assert.deepEqual(out.stops, { peer_changed_files_only: 1 });
  assert.deepEqual(out.callersRead, [inLoadOrder(ws).file]);
});

test("B: a file that no longer holds the name is left out and counted", async (t) => {
  const ws = await workspace(t, files(["a", "b", "c"]), [fnWith(["a", "b", "c"])]);
  change(ws, "a");
  stripName(ws, "b");
  change(ws, "c");
  const out = await factLines(ws.root, [inLoadOrder(ws)], undefined);
  assert.deepEqual(out.lines, [`${LEAD} ${file("a")} ${NOTE}, ${file("c")} ${NOTE} (+1 more)`]);
  assert.deepEqual(out.stops, { peer_changed_files_only: 1 });
});

test("B: no file holds the name: silent, peer_changed", async (t) => {
  const ws = await workspace(t, files(["a", "b", "c"]), [fnWith(["a", "b", "c"])]);
  for (const n of ["a", "b", "c"]) stripName(ws, n);
  const out = await factLines(ws.root, [inLoadOrder(ws)], undefined);
  assert.deepEqual(out.lines, []);
  assert.deepEqual(out.stops, { peer_changed: 1 });
});

test("B: more files than shown: the rest count in +N more", async (t) => {
  const names = ["a", "b", "c", "d"];
  const ws = await workspace(t, files(names), [fnWith(names)]);
  for (const n of names) change(ws, n);
  const out = await factLines(ws.root, [inLoadOrder(ws)], undefined);
  assert.deepEqual(out.lines, [`${LEAD} ${file("a")} ${NOTE}, ${file("b")} ${NOTE}, ${file("c")} ${NOTE} (+1 more)`]);
});

test("B: a row without lead stays silent", async (t) => {
  const ws = await workspace(t, files(["a", "b", "c"]), [fnWith(["a", "b", "c"], false)]);
  for (const n of ["a", "b", "c"]) change(ws, n);
  const out = await factLines(ws.root, [inLoadOrder(ws)], undefined);
  assert.deepEqual(out.lines, []);
  assert.deepEqual(out.stops, { peer_changed: 1 });
});

test("B: a caller in a repo with no checkout here is silent, peer_not_checked_out", async (t) => {
  const row = fnWith(["a", "b"]);
  (row.others as unknown[]).push({ repo: "billing", file: "src/x.ts", line: 2, name: "x", loc: "billing/src/x.ts:2" });
  const ws = await workspace(t, files(["a", "b"]), [row]);
  change(ws, "a");
  change(ws, "b");
  const out = await factLines(ws.root, [inLoadOrder(ws)], undefined);
  assert.deepEqual(out.lines, []);
  assert.deepEqual(out.stops, { peer_not_checked_out: 1 });
});

test("B: an op row names its files too", async (t) => {
  const others = ["a", "b"].map((n) => ({ service: "web", repo: "web", file: `src/${n}.ts`, line: 2, loc: loc(n) }));
  const row = {
    k: "op", side: "consumer", protocol: "http", label: "GET /orders", service: "api", repo: "api", file: "src/orders.ts", line: 2,
    name: "loadOrder", site: null, others, total: 0, source: "call", text: `GET /orders is called at ${loc("a")}, ${loc("b")}`,
    lead: "GET /orders is called at", shown: 3,
  };
  const ws = await workspace(t, files(["a", "b"]), [row]);
  change(ws, "a");
  change(ws, "b");
  const out = await factLines(ws.root, [inLoadOrder(ws)], undefined);
  assert.deepEqual(out.lines, [`GET /orders is called at ${file("a")} ${NOTE}, ${file("b")} ${NOTE}`]);
  assert.deepEqual(out.stops, { peer_changed_files_only: 1 });
});

test("B: the edit's own repo in a linked worktree: caller files are read there, not in the store's checkout", async (t) => {
  const own = (n: string) => ({ repo: "api", file: `src/${n}.ts`, line: 2, name: `use${n}`, loc: `api/src/${n}.ts:2` });
  const text = `${LEAD} ${own("c1").loc}, ${own("c2").loc}`;
  const row = { ...fnRow("loadOrder", text), others: [own("c1"), own("c2")], total: 2, lead: LEAD, shown: 3 };
  const ws = await workspace(t, { "api/src/orders.ts": ORDERS, "api/src/c1.ts": caller("usec1"), "api/src/c2.ts": caller("usec2") }, [row]);
  const tree = path.join(ws.root, "api-wt");
  gitIn(ws.at("api"), "worktree", "add", "-q", tree);
  t.after(() => fs.rmSync(tree, { recursive: true, force: true }));
  // In the worktree both call lines are edited and c2 no longer holds the name; the store's checkout still holds it in both.
  fs.writeFileSync(path.join(tree, "src/c1.ts"), caller("usec1").replace('loadOrder("1")', 'loadOrder("2")'));
  fs.writeFileSync(path.join(tree, "src/c2.ts"), "export function other() {\n  return 1;\n}\n");
  const edit = { file: path.join(tree, "src/orders.ts"), lines: [lineOf(ws.at("api/src/orders.ts"), "const key")], removed: [], removedText: [] };
  const out = await factLines(ws.root, [edit], undefined);
  assert.deepEqual(out.lines, [`${LEAD} api/src/c1.ts ${NOTE} (+1 more)`]);
  assert.deepEqual(out.stops, { peer_changed_files_only: 1 });
});
