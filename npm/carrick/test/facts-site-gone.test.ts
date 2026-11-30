// T-I5: an edit that leaves an op row's stored site unwritten says so, with the
// index's other ends. The rule that decides "this call writes this row" is
// `callFits` (src/facts/lines.ts); the text before the edit is the index commit's.

import test from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import { factLines } from "../src/facts/lines.ts";
import { context, ELSEWHERE, lineOf, patchEdit, workspace } from "./facts-helpers.ts";
import type { Ws } from "./facts-helpers.ts";

const PLACE = "web/src/client.ts:7";
const OTHERS = [{ ...ELSEWHERE, loc: PLACE }];

const op = (fields: Record<string, unknown>) => ({
  k: "op",
  protocol: "http",
  service: "api",
  repo: "api",
  file: "src/orders.ts",
  line: 1,
  name: null,
  others: OTHERS,
  total: 1,
  source: "handler",
  text: "standing line",
  ...fields,
});

const PRODUCER = op({ side: "producer", label: "POST /orders", site: "/orders" });
const CONSUMER = op({ side: "consumer", label: "GET /orders", site: "/orders", source: "call" });
const GONE = (label: string) => `${label} is no longer written where the index recorded it. The code on the other side of it, held by the index at ${PLACE}, is worth a look.`;

const ORIGINAL = [
  'router.post("/orders", async (req, res) => {',
  "  res.json(await create(req.body));",
  "});",
  'const list = await client.get("/orders");',
  "export const unrelated = 1;",
  "",
].join("\n");

async function setup(t: { after: (fn: () => void) => void }, rows: Array<Record<string, unknown>>, original = ORIGINAL): Promise<Ws> {
  return workspace(t, { "api/src/orders.ts": original }, rows);
}

/** Write `next` over the committed file, then the lines for an edit whose new text holds `snippet`. */
async function afterEdit(ws: Ws, next: string, snippet: string): Promise<string[]> {
  fs.writeFileSync(ws.at("api/src/orders.ts"), next);
  return (await factLines(ws.root, [{ file: ws.at("api/src/orders.ts"), snippets: [snippet] }], undefined)).lines;
}

test("a producer's path literal renamed gives one line with the stored other ends", async (t) => {
  const ws = await setup(t, [PRODUCER]);
  const lines = await afterEdit(ws, ORIGINAL.replace('"/orders"', '"/orders/new"').replace('client.get("/orders")', 'client.get("/x")'), '"/orders/new"');
  assert.deepEqual(lines, [GONE("POST /orders")]);
});

test("a producer's method callee changed gives one line", async (t) => {
  const ws = await setup(t, [PRODUCER]);
  const lines = await afterEdit(ws, ORIGINAL.replace("router.post(", "router.put("), "router.put(");
  assert.deepEqual(lines, [GONE("POST /orders")]);
});

test("a consumer call's path changed gives one line naming the stored producer", async (t) => {
  const ws = await setup(t, [CONSUMER]);
  const lines = await afterEdit(ws, ORIGINAL.replace('client.get("/orders")', 'client.get("/order-list")'), '"/order-list"');
  assert.deepEqual(lines, [GONE("GET /orders")]);
});

test("an edit elsewhere in the file gives none, and a row still written prints as it did", async (t) => {
  const ws = await setup(t, [PRODUCER]);
  assert.deepEqual(await afterEdit(ws, ORIGINAL.replace("unrelated = 1", "unrelated = 2"), "unrelated = 2"), []);
  // The row's own text still prints when its handler is edited and its site stays written.
  const ws2 = await setup(t, [PRODUCER]);
  assert.deepEqual(await afterEdit(ws2, ORIGINAL.replace("create(req.body)", "create(req.body, 1)"), "create(req.body, 1)"), ["standing line"]);
});

test("a named row whose site is gone prints its own line, not the row's standing line", async (t) => {
  const named = ['async function createOrder(req, res) {', "  res.json(await create(req.body));", "}", 'router.post("/orders", createOrder);', ""].join("\n");
  const ws = await setup(t, [{ ...PRODUCER, name: "createOrder" }], named);
  const lines = await afterEdit(ws, named.replace('"/orders"', '"/orders/new"').replace("create(req.body)", "create(req.body, 1)"), "create(req.body, 1)");
  assert.deepEqual(lines, [GONE("POST /orders")]);
});

test("a site written twice before the edit, or not written before it, is skipped", async (t) => {
  const twice = ORIGINAL + 'router.post("/orders", other);\n';
  const ws = await setup(t, [PRODUCER], twice);
  assert.deepEqual(await afterEdit(ws, twice.replaceAll("router.post(", "router.put("), "router.put("), []);
  // Already unwritten at the index commit (a variable, not a literal): the edit did not leave it.
  const indirect = ORIGINAL.replace('router.post("/orders"', "router.post(PATH");
  const ws2 = await setup(t, [PRODUCER], indirect);
  assert.deepEqual(await afterEdit(ws2, indirect.replace("router.post(PATH", "router.put(PATH"), "router.put("), []);
});

test("a consumer emit or publish never fits, so a socket consumer row says nothing", async (t) => {
  const emit = 'socket.emit("chat:send", text);\nexport const keep = 1;\n';
  const ws = await setup(t, [op({ side: "consumer", protocol: "socket", label: "CLIENT->SERVER chat:send", site: "chat:send", source: "call" })], emit);
  assert.deepEqual(await afterEdit(ws, emit.replace("chat:send", "chat:said"), "chat:said"), []);
});

test("a subscriber producer's topic renamed gives one line through the same rule", async (t) => {
  const sub = 'bus.subscribe("orders.created", async (message) => {\n  await mirror(message);\n});\n';
  const ws = await setup(t, [op({ side: "producer", protocol: "pubsub", label: "PUBSUB orders.created", site: "orders.created" })], sub);
  assert.deepEqual(await afterEdit(ws, sub.replace("orders.created", "orders.made"), "orders.made"), [GONE("PUBSUB orders.created")]);
});

test("the hook prints the line once per session", async (t) => {
  const ws = await setup(t, [PRODUCER]);
  const file = ws.at("api/src/orders.ts");
  fs.writeFileSync(file, ORIGINAL.replace("router.post(", "router.put("));
  const at = lineOf(file, "router.put(");
  const hunk = [{ newStart: at, lines: ['+router.put("/orders", async (req, res) => {'] }];
  const first = context((await patchEdit(ws, file, hunk, { session: "gone-once" })).stdout);
  assert.ok(first.includes(GONE("POST /orders")), first);
  const second = context((await patchEdit(ws, file, hunk, { session: "gone-once" })).stdout);
  assert.ok(!second.includes("no longer written"), second);
});
