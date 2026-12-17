// The Read moment: a Read, or a shell command that only reads, of a TypeScript
// file takes the binary's `check` answer, whatever the fact file holds. Rows are
// hand-written in the wire's shape; peers sit in the committed `web` repo
// (`facts-helpers.ts`).

import test from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { renderPostRead } from "../src/render.ts";
import { FACTS_MARKER } from "../src/facts/fetch.ts";
import { FACTS_STALE_MS, touchFetched } from "../src/facts/store.ts";
import { fakeEnv, fixture, fixturePath, runHook } from "./helpers.ts";
import { context, workspace } from "./facts-helpers.ts";
import type { Ws } from "./facts-helpers.ts";

const FN_NAMES = ["listOrders", "createOrder", "cancelOrder", "refundOrder", "shipOrder", "archiveOrder"];
const ORDERS = [
  'import { Router } from "express";',
  "export const router = Router();",
  "",
  "export function listOrders(req, res) {",
  "  return res.json([]);",
  "}",
  'router.get("/orders", listOrders);',
  'router.post("/", (req, res) => {',
  "  res.json({});",
  "});",
  "",
  ...FN_NAMES.slice(1).flatMap((name, i) => [`export function ${name}() {`, `  return ${i};`, "}", ""]),
].join("\n");
const MORE = ['import { Router } from "express";', "export const more = Router();", 'more.get("/more", (req, res) => {', "  res.json([]);", "});", ""].join("\n");
const TYPES = "export type Order = { id: string };\nexport interface Page { n: number }\n";

const fnText = (name: string): string => `${name} is called from web/src/${name}.ts:2`;
const NAMED_OP = "GET /orders is called at web/src/client.ts:1";
const INLINE_OP = "POST / is called at web/src/client.ts:1";
const MORE_OP = "GET /more is called at web/src/client.ts:1";
const WEB = { service: "web", repo: "web", file: "src/client.ts", line: 1 };

const fnRows = FN_NAMES.map((name, i) => ({
  k: "fn",
  repo: "api",
  file: "src/orders.ts",
  line: i * 4 + 4,
  name,
  others: [{ repo: "web", file: `src/${name}.ts`, line: 2, name: `use${name}` }],
  total: 1,
  text: fnText(name),
}));
const op = (name: string | null, label: string, text: string, file: string, site: string | null = null) => ({
  k: "op",
  side: "producer",
  protocol: "http",
  label,
  service: "api",
  repo: "api",
  file,
  line: 1,
  name,
  site,
  others: [WEB],
  total: 1,
  source: "route",
  text,
});
const ROWS = [
  op("listOrders", "GET /orders", NAMED_OP, "src/orders.ts"),
  op(null, "POST /", INLINE_OP, "src/orders.ts", "/"),
  op(null, "GET /more", MORE_OP, "src/more.ts", "/more"),
  ...fnRows,
];
const webFiles = Object.fromEntries(FN_NAMES.map((name) => [`web/src/${name}.ts`, `export function use${name}() {\n  return ${name}();\n}\n`]));
const FILES = { "api/src/orders.ts": ORDERS, "api/src/more.ts": MORE, "api/src/types.ts": TYPES, "web/src/client.ts": "export const c = 1;\n", ...webFiles };

function argvCalls(log: string): number {
  return fs.existsSync(log) ? fs.readFileSync(log, "utf8").split("\n").filter((line) => line.trim() !== "").length : 0;
}

function logPath(t: { after: (fn: () => void) => void }): string {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "carrick-read-log-"));
  t.after(() => fs.rmSync(dir, { recursive: true, force: true }));
  return path.join(dir, "argv.log");
}

/** Run post-read for a Read of `rel`; `env` can change the switches. */
function read(ws: Ws, rel: string, session: string, argvLog: string, env: Record<string, string> = {}) {
  const file = ws.at(rel);
  return runHook("post-read.ts", {
    payload: {
      hook_event_name: "PostToolUse",
      tool_name: "Read",
      session_id: session,
      cwd: ws.root,
      tool_input: { file_path: file },
      tool_response: { file: { filePath: file, content: "x" } },
    },
    env: fakeEnv({ HOME: ws.home, CLAUDE_PROJECT_DIR: ws.root, CARRICK_FAKE_FIXTURE: fixturePath("check-uses.json"), CARRICK_FAKE_ARGV_LOG: argvLog, ...env }),
  });
}

/** Run post-bash for a shell command with no output; `env` can change the switches. */
function shell(ws: Ws, command: string, session: string, argvLog: string, env: Record<string, string> = {}) {
  return runHook("post-bash.ts", {
    payload: { hook_event_name: "PostToolUse", tool_name: "Bash", session_id: session, cwd: ws.root, tool_input: { command }, tool_response: { stdout: "" } },
    env: fakeEnv({ HOME: ws.home, CLAUDE_PROJECT_DIR: ws.root, CARRICK_FAKE_FIXTURE: fixturePath("check-uses.json"), CARRICK_FAKE_ARGV_LOG: argvLog, ...env }),
  });
}

/**
 * Compare `stdout` with the snapshot `name`, written from origin/main's hooks
 * (`UPDATE_SNAPSHOTS=1` with main's `src/` checked out) so equal means what
 * main prints today.
 */
function sameAsMain(stdout: string, name: string): void {
  const snapshot = path.join(import.meta.dirname, "fixtures", name);
  if (process.env["UPDATE_SNAPSHOTS"] === "1") fs.writeFileSync(snapshot, stdout);
  assert.equal(stdout, fs.readFileSync(snapshot, "utf8"));
}

test("a Read prints byte for byte what main prints", async (t) => {
  const ws = await workspace(t, FILES, ROWS);
  const log = logPath(t);
  const run = await read(ws, "api/src/orders.ts", "read-unset", log, {});
  assert.equal(argvCalls(log), 1);
  sameAsMain(run.stdout, "facts-read-unset-read.snapshot.txt");
});

// `CARRICK_READ_LINES` once opted a Read into whole-file fact lines read locally;
// that path is gone, so the variable changes nothing (carrick#4249).
test("CARRICK_READ_LINES=1 changes nothing: a Read and a shell read print what they print with it unset", async (t) => {
  const ws = await workspace(t, FILES, ROWS);
  const readLog = logPath(t);
  const run = await read(ws, "api/src/orders.ts", "read-removed", readLog, { CARRICK_READ_LINES: "1" });
  assert.equal(argvCalls(readLog), 1);
  sameAsMain(run.stdout, "facts-read-unset-read.snapshot.txt");
  const shellLog = logPath(t);
  const ran = await shell(ws, "cat api/src/orders.ts api/src/more.ts", "read-removed-shell", shellLog, { CARRICK_READ_LINES: "1" });
  assert.equal(argvCalls(shellLog), 2);
  sameAsMain(ran.stdout, "facts-read-unset-shell.snapshot.txt");
});

test("a shell read prints byte for byte what main prints", async (t) => {
  const ws = await workspace(t, FILES, ROWS);
  const log = logPath(t);
  const run = await shell(ws, "cat api/src/orders.ts api/src/more.ts", "read-unset-shell", log, {});
  assert.equal(argvCalls(log), 2);
  sameAsMain(run.stdout, "facts-read-unset-shell.snapshot.txt");
});

test("a stale fact file starts the refresh at a Read, a fresh one does not", async (t) => {
  const refresh = { CARRICK_NO_FACTS_REFRESH: "" };
  const marker = (ws: Ws) => path.join(ws.root, ".carrick", FACTS_MARKER);
  const fresh = await workspace(t, FILES, ROWS);
  await read(fresh, "api/src/orders.ts", "read-fresh", logPath(t), refresh);
  assert.equal(fs.existsSync(marker(fresh)), false, "a fresh file starts no refresh");
  const old = await workspace(t, FILES, ROWS);
  await touchFetched(old.root, new Date(Date.now() - 2 * FACTS_STALE_MS).toISOString());
  await read(old, "api/src/orders.ts", "read-stale", logPath(t), refresh);
  assert.equal(fs.existsSync(marker(old)), true, "a stale file starts the refresh");
});

test("a types-only file keeps today's answer", async (t) => {
  const ws = await workspace(t, FILES, ROWS);
  const log = logPath(t);
  const run = await read(ws, "api/src/types.ts", "read-types", log);
  assert.equal(argvCalls(log), 1);
  assert.equal(context(run.stdout), renderPostRead(fixture("check-uses.json"), "api/src/types.ts"));
});

test("with fact lines off, a Read is byte-identical to before", async (t) => {
  const ws = await workspace(t, FILES, ROWS);
  const log = logPath(t);
  const env = fakeEnv({ HOME: ws.home, CLAUDE_PROJECT_DIR: ws.root, CARRICK_FAKE_FIXTURE: fixturePath("check-uses.json"), CARRICK_FAKE_ARGV_LOG: log, CARRICK_FACT_LINES: "0" });
  const file = ws.at("api/src/orders.ts");
  const run = await runHook("post-read.ts", {
    payload: { hook_event_name: "PostToolUse", tool_name: "Read", session_id: "read-off", cwd: ws.root, tool_input: { file_path: file }, tool_response: { file: { filePath: file, content: "x" } } },
    env,
  });
  assert.equal(argvCalls(log), 1);
  const snapshot = path.join(import.meta.dirname, "fixtures", "facts-read-no-file.snapshot.txt");
  if (process.env["UPDATE_SNAPSHOTS"] === "1") fs.writeFileSync(snapshot, context(run.stdout));
  assert.equal(context(run.stdout), fs.readFileSync(snapshot, "utf8"));
});

test("a second Read of the same file says nothing", async (t) => {
  const ws = await workspace(t, FILES, ROWS);
  const log = logPath(t);
  assert.notEqual(context((await read(ws, "api/src/orders.ts", "read-twice", log)).stdout), "");
  assert.equal((await read(ws, "api/src/orders.ts", "read-twice", log)).stdout.trim(), "");
});
