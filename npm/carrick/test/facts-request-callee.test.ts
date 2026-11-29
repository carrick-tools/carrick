// New code that calls a sender by its exact name reaches the sender's contract
// rows (`facts/lines.ts`, carrick#5204 part 2a). Every service, file and type here is invented.

import test from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { drainRunner } from "./helpers.ts";
import { commitRepos } from "./facts-repos.ts";
import type { Ws } from "./facts-helpers.ts";
import { buildFacts, factsPath } from "../src/facts/store.ts";
import { factLines } from "../src/facts/lines.ts";
import { markFacts } from "../src/hook/reuse.ts";

const SLUG = "request-callee-demo";
const FULL_COMMIT = "abcdef0123456789abcdef0123456789abcdef01";
const NOTE = " (another repo, indexed at abcdef01, not checked out here)";
const OUT = "{ id: string }";
const BODY = "{ title: string }";

const CLIENT = `// client
export const api = {
  create: (body) => http.post("/tasks", body),
  get: (id) => http.get("/tasks/" + id),
};
export function listAll() {
  return cache.get("k");
}
export function createSpecial(x) {
  return api.create({ title: x });
}
export function createOptional(x) {
  return api?.create({ title: x });
}
export const f = api.create;
`;
const place = (n: number) => ({ service: "ext", repo: "ext", file: `src/view${n}.ts`, line: n, loc: `ext/src/view${n}.ts:${n}` });
function group(lead: string, type: string, n: number) {
  return { type, symbol: null, home: null, places: [place(n)], total: 1, shown: 1, lead, more: "", tail: `, which expects: ${type}`, shortened: false };
}
function row(label: string, name: string, line: number, direction: "request" | "response", groups: unknown[]) {
  return { k: "contract", side: "consumer", protocol: "http", label, direction, service: "web", repo: "web", file: "src/client.ts", line, name, site: null, locator: "call", groups, untyped: [], total: groups.length };
}
const response = (label: string, name: string, line: number) => row(label, name, line, "response", [group(`Carrick: ${label} is served by `, OUT, 4)]);
const request = (label: string, name: string, line: number) => row(label, name, line, "request", [group(`Carrick: ${label} takes a body from `, BODY, 6)]);

async function workspace(t: { after: (fn: () => void) => void }): Promise<Ws> {
  const root = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), "carrick-callee-")));
  const home = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), "carrick-callee-home-")));
  t.after(async () => {
    await drainRunner(root);
    fs.rmSync(root, { recursive: true, force: true });
    fs.rmSync(home, { recursive: true, force: true });
  });
  fs.mkdirSync(path.join(root, "web/src"), { recursive: true });
  fs.writeFileSync(path.join(root, "web/src/client.ts"), CLIENT);
  fs.mkdirSync(path.join(root, ".carrick", "hosted"), { recursive: true });
  fs.writeFileSync(path.join(root, ".carrick", "hosted", "snapshot.json"), JSON.stringify({ resolution: { repos: [{ project_slug: SLUG }] } }));
  const header = JSON.stringify({
    schema: 1, writer: 9, project_id: "p", project_slug: SLUG, digest: "d1", built_at: "2026-01-01T00:00:00Z",
    repos: [{ repo: "web", service: "web", commit: "1" }, { repo: "ext", service: "ext", commit: FULL_COMMIT }],
    counts: { rows: 0, producers: 0, consumers: 0 },
  });
  const rows = [
    response("POST /tasks", "api.create", 3), request("POST /tasks", "api.create", 3),
    response("GET /tasks/:id", "api.get", 4),
  ];
  const text = `${[header, ...rows.map((one) => JSON.stringify(one))].join("\n")}\n`;
  await buildFacts(commitRepos(root, text, ["web"]), factsPath(root), [{ repo: "web", path: path.join(root, "web") }], new Date().toISOString());
  return { root, home, at: (rel) => path.join(root, rel) };
}

/** An edit of one line of the client file; the file's tier-3 line is closed, so only reached rows print. */
async function edit(ws: Ws, snippet: string) {
  markFacts("s1", { "contract::web::src/client.ts::consumer::x::0": { at: 1, named: [] } }, ws.home);
  return factLines(ws.root, [{ file: ws.at("web/src/client.ts"), snippets: [snippet] }], "s1", { home: ws.home, contract: true });
}
const KEY = "contract::web::src/client.ts::consumer::POST /tasks";
const REACHED = [`${KEY}::0`, `${KEY}::request::0`];

test("a new function that calls api.create reaches its response line, then its request line", async (t) => {
  const out = await edit(await workspace(t), "return api.create({ title: x });");
  assert.deepEqual(out.used, REACHED);
  assert.deepEqual(out.lines, [
    `Carrick: POST /tasks is served by ext/src/view4.ts:4${NOTE}, which expects: ${OUT}`,
    `Carrick: POST /tasks takes a body from ext/src/view6.ts:6${NOTE}, which expects: ${BODY}`,
  ]);
});

test("an optional call api?.create(...) reaches the same rows", async (t) => {
  const out = await edit(await workspace(t), "return api?.create({ title: x });");
  assert.deepEqual(out.used, REACHED);
});

test("cache.get(...) does not reach api.get: the whole callee text must match", async (t) => {
  const out = await edit(await workspace(t), 'return cache.get("k");');
  assert.deepEqual(out.lines, []);
});

test("a value reference to api.create, with no call, reaches nothing", async (t) => {
  const out = await edit(await workspace(t), "export const f = api.create;");
  assert.deepEqual(out.lines, []);
});
