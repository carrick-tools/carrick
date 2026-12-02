// carrick#5284 C0 and C1: a producer request row (the route's body, the callers' sent types) carries, per group, the
// callers' UNWIDENED type and whether reading it ran out of the scan's budget. The reader keeps both keys, and loads a
// request row only when every group has the `unwidened` key: a fact file written before the field has none, and then
// nothing about request rows reaches the held check. Every name is invented.

import test from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { buildFacts, factsPath, heldRequestRow, openFacts, type ContractRow } from "../src/facts/store.ts";

const REPO = "shop";
const group = (type: string, extra: Record<string, unknown> = {}): Record<string, unknown> => ({
  type, symbol: null, home: null, places: [{ service: "web", repo: REPO, file: "web/a.ts", line: 3, loc: "web/a.ts:3", span: null }], total: 1, shown: 0, lead: null, more: null, tail: null, shortened: false, ...extra,
});
const row = (label: string, direction: "request" | "response", groups: Array<Record<string, unknown>>): Record<string, unknown> => ({
  k: "contract", side: "producer", protocol: "http", label, direction, service: "orders", repo: REPO, file: "src/items.ts", line: 9, name: null, site: null, locator: "registration",
  values: [{ file: "src/items.ts", span: [10, 20] }], groups, untyped: [], total: groups.length,
});

async function open(t: { after: (fn: () => void) => void }, rows: Array<Record<string, unknown>>) {
  const root = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), "carrick-reqrows-")));
  t.after(() => fs.rmSync(root, { recursive: true, force: true }));
  fs.mkdirSync(path.join(root, ".carrick", "hosted"), { recursive: true });
  fs.writeFileSync(path.join(root, ".carrick", "hosted", "snapshot.json"), JSON.stringify({ resolution: { repos: [{ project_slug: "shop" }] } }));
  const header = { schema: 1, writer: 12, project_id: "p", project_slug: "shop", digest: "d", built_at: "2026-01-01T00:00:00Z", repos: [{ repo: REPO, service: "orders", commit: "c".repeat(40) }] };
  await buildFacts([header, ...rows].map((r) => JSON.stringify(r)).join("\n") + "\n", factsPath(root), [{ repo: REPO, path: root }], new Date().toISOString());
  const store = await openFacts(root);
  assert.ok(store !== null);
  t.after(() => store.close());
  return store;
}

test("a request row with the unwidened keys parses and keeps them; an older row is unchanged", async (t) => {
  const store = await open(t, [
    row("POST /items", "request", [group("{ a: string; n?: number; }", { unwidened: '{ a: "x"; n?: number; }', unwidened_unread: false }), group("{ a: string; }", { unwidened: null, unwidened_unread: true })]),
    row("POST /old", "request", [group("{ a: string; }")]),
  ]);
  const [found] = store.producerRequests();
  assert.equal(found?.label, "POST /items");
  assert.deepEqual(found?.groups.map((g) => [g.unwidened, g.unwidened_unread]), [['{ a: "x"; n?: number; }', false], [null, true]]);
  // The older row still parses; it carries neither key.
  const old = store.contracts(REPO, "src/items.ts").find((r) => r.label === "POST /old");
  assert.ok(old !== undefined);
  assert.equal("unwidened" in old.groups[0]!, false);
  assert.equal("unwidened_unread" in old.groups[0]!, false);
});

test("producerRequests: producer HTTP request rows whose groups all carry the key; nothing else", async (t) => {
  const store = await open(t, [
    row("POST /items", "request", [group("{ a: string; }", { unwidened: null })]),
    row("POST /half", "request", [group("{ a: string; }", { unwidened: null }), group("{ b: string; }")]),
    row("POST /none", "request", [group("{ a: string; }")]),
    row("GET /items", "response", [group("{ ok: boolean }", { unwidened: null })]),
    { ...row("POST /other", "request", [group("{ a: string; }", { unwidened: null })]), protocol: "graphql" },
    { ...row("POST /call", "request", [group("{ a: string; }", { unwidened: null })]), side: "consumer", locator: "call" },
  ]);
  assert.deepEqual(store.producerRequests().map((r) => r.label), ["POST /items"], "a half-keyed row is not loaded; a response, GraphQL or consumer row is not a request row");
  assert.deepEqual(store.producerResponses().map((r) => r.label), ["GET /items"], "producerResponses is unchanged");
});

test("a request row whose unwidened keys have the wrong type is not stored", async (t) => {
  const store = await open(t, [
    row("POST /a", "request", [group("{ a: string; }", { unwidened: 3 })]),
    row("POST /b", "request", [group("{ a: string; }", { unwidened: null, unwidened_unread: "no" })]),
    row("POST /c", "request", [group("{ a: string; }", { unwidened: null, unwidened_unread: false })]),
  ]);
  assert.deepEqual(store.producerRequests().map((r) => r.label), ["POST /c"]);
});

test("a request row with no group is not one the held check loads (every() holds for an empty list)", () => {
  const request = (groups: Array<Record<string, unknown>>): ContractRow => row("POST /items", "request", groups) as unknown as ContractRow;
  assert.equal(heldRequestRow(request([])), false);
  assert.equal(heldRequestRow(request([group("{ a: string }", { unwidened: null })])), true);
  assert.equal(heldRequestRow(request([group("{ a: string }")])), false, "a group without the key");
});
