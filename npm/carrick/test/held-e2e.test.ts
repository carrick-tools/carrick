// The held compiler end to end (part 3, L2): the real compiler engine action
// writes the shadow, a real TypeScript 7 language server holds it, and the
// real placer arms checks at the send positions a producer row stores
// (`values`), in three framework shapes (Hono-, Express- and Lambda-style).
// Fails, never skips, when the native compiler or the built engine is missing.
// Every name here is invented.

import test from "node:test";
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { HeldDaemon, type HeldAnswer, type ServiceInit } from "../src/held/daemon.ts";
import { heldDetail } from "../src/held/early.ts";
import { StalePull, Ts7Lsp, type Engine } from "../src/held/engine.ts";
import { createRuntime } from "../src/held/runtime.ts";
import { logPath, placedPath } from "../src/held/paths.ts";
import { breakDiagnostics, breakNotice } from "../src/break-on-save.ts";
import type { ContractRow, GraphqlTypeTable } from "../src/facts/store.ts";
import { messageSendRows } from "../src/held/message-rows.ts";
import { testDir } from "./helpers.ts";

const SIDECAR = path.resolve(testDir, "..", "..", "..", "src", "sidecar");
const FIXTURE = path.join(SIDECAR, "test", "fixtures", "held-node");

type Value = { file: string; span: [number, number] };

/** The `[start, end)` of `snippet`'s `nth` occurrence in `text`. */
function spanOf(text: string, snippet: string, nth = 0): [number, number] {
  let at = -1;
  for (let i = 0; i <= nth; i++) at = text.indexOf(snippet, at + 1);
  assert.ok(at >= 0, `no ${snippet} in the text`);
  return [at, at + snippet.length];
}

const lineAt = (text: string, snippet: string): number => text.slice(0, text.indexOf(snippet)).split("\n").length;

function row(label: string, file: string, type: string, values: Value[] | undefined): ContractRow {
  return {
    side: "producer",
    protocol: "http",
    label,
    direction: "response",
    service: "orders-api",
    repo: "shop",
    file,
    line: 1,
    name: null,
    site: null,
    locator: "call",
    ...(values === undefined ? {} : { values }),
    groups: [{ type, symbol: null, places: [{ service: "web", repo: "shop", file: "web/a.ts", line: 3, loc: "web/a.ts:3" }] }],
    untyped: [],
    total: 1,
  } as unknown as ContractRow;
}

type Placed = {
  armed: Array<{ label: string; file: string; position: number; narrowed?: string[]; group?: number; direction?: string }>;
  unarmed: Array<{ label: string; reason: string; direction?: string }>;
};

type Rig = {
  /** The first answer the ready engine gave. */
  first: HeldAnswer;
  root: string;
  file: (rel: string) => string;
  text: (rel: string) => string;
  placed: () => Placed;
  /** The daemon's request log, one parsed row per line. */
  log: () => Array<Record<string, unknown>>;
  edit: (rel: string, text: string, guest?: boolean) => Promise<HeldAnswer>;
  ask: (rel: string, kind?: "read" | "edit", guest?: boolean) => Promise<HeldAnswer>;
  /** The daemon's home, where the placed file the status notice counts from lives. */
  home: string;
  /** A fact refresh: the rows the daemon reads from now on, under a new stamp. */
  refresh: (next: ContractRow[]) => void;
};

const git = (cwd: string, ...args: string[]): string =>
  execFileSync("git", ["-c", "user.name=t", "-c", "user.email=t@example.test", "-c", "commit.gpgsign=false", ...args], { cwd, encoding: "utf8" }).trim();

/**
 * A copy of the fixture, committed (the index commit), then `before` changes
 * the files on disk, then the daemon starts over `rowsOf(texts at the commit)`.
 */
async function rig(
  t: { after: (fn: () => void | Promise<void>) => void },
  rowsOf: (text: (rel: string) => string) => ContractRow[],
  before: (root: string) => void = () => undefined,
  /** Sees every call to the held compiler (a test's spy). */
  wrap: (engine: Engine) => Engine = (engine) => engine,
  /** Starts the held compiler (a test puts a relay in front of it). */
  lsp: (command: string, cwd: string) => Ts7Lsp = (command, cwd) => new Ts7Lsp(command, cwd),
  /** Files added to the fixture before the index commit, by path from the root. */
  files: Record<string, string> = {},
  /** A service's GraphQL SDL table, for a rig whose rows include a GraphQL one. */
  graphqlTypes?: () => Promise<GraphqlTypeTable | null>,
): Promise<Rig> {
  const dir = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), "held-e2e-")));
  t.after(() => fs.rmSync(dir, { recursive: true, force: true }));
  const root = path.join(dir, "ws");
  const home = path.join(dir, "home");
  fs.cpSync(FIXTURE, root, { recursive: true, dereference: true });
  for (const [rel, text] of Object.entries(files)) fs.writeFileSync(path.join(root, rel), text);
  // `total` takes its type from the helper, so a change to the helper alone reaches the route.
  const orders = path.join(root, "src", "orders.ts");
  fs.writeFileSync(orders, fs.readFileSync(orders, "utf8").replace("const total: number =", "const total ="));
  git(root, "init", "-q");
  git(root, "add", "-A");
  git(root, "commit", "-q", "-m", "index");
  const commit = git(root, "rev-parse", "HEAD");
  const committed = (rel: string): string => fs.readFileSync(path.join(root, rel), "utf8");
  let rows = rowsOf(committed);
  let stamp = "fixed";
  before(root);
  const init: ServiceInit = { repo: "shop", service: "orders-api", repo_path: root, sidecar_root: root, tsconfig: null, scan_root: root };
  const env = { ...process.env, CARRICK_COMPILER_LINES: "1", CARRICK_CONTRACT_LINES: "1" };
  const runtime = createRuntime({
    root,
    home,
    env,
    entry: path.join(SIDECAR, "dist", "engine", "dist", "src", "index.js"),
    rows: async () => rows,
    commits: async () => ({ shop: commit }),
    stamp: () => stamp,
    makeEngine: (command, cwd) => wrap(lsp(command, cwd)),
    ...(graphqlTypes === undefined ? {} : { graphqlTypes: async () => graphqlTypes() }),
  });
  const daemon = new HeldDaemon({ root, home, env, programs: async () => [init], runtime });
  t.after(() => daemon.close());
  let session = 0;
  const file = (rel: string): string => path.join(root, rel);
  const ask = (rel: string, kind: "read" | "edit" = "edit", guest = false): Promise<HeldAnswer> =>
    daemon.handle({ session: `s${session++}`, files: [file(rel)], kind, edited_at: Date.now(), ...(guest ? { guest: true as const } : {}) });
  const edit = async (rel: string, text: string, guest = false): Promise<HeldAnswer> => {
    fs.writeFileSync(file(rel), text);
    // Bump the mtime past the filesystem's resolution.
    const later = new Date(Date.now() + 5000 * (session + 1));
    fs.utimesSync(file(rel), later, later);
    return ask(rel, "edit", guest);
  };
  // The first request starts the engine and answers cold; wait for it to be ready.
  assert.equal((await ask("src/orders.ts", "read")).state, "cold");
  let ready: HeldAnswer | null = null;
  for (let i = 0; i < 200 && ready === null; i++) {
    await new Promise((resolve) => setTimeout(resolve, 500));
    const answer = await ask("src/orders.ts");
    if (answer.state === "ready") ready = answer;
  }
  assert.ok(ready, "the engine never became ready");
  return {
    first: ready,
    root,
    home,
    file,
    text: (rel) => fs.readFileSync(file(rel), "utf8"),
    placed: () => JSON.parse(fs.readFileSync(placedPath(root, "orders-api", home), "utf8")) as Placed,
    log: () =>
      fs
        .readFileSync(logPath(root, home), "utf8")
        .trim()
        .split("\n")
        .map((l) => JSON.parse(l) as Record<string, unknown>),
    edit,
    ask,
    refresh: (next) => {
      rows = next;
      stamp = `refreshed-${session}`;
    },
  };
}

const ORDERS = "src/orders.ts";
const EXPRESS = "src/express-orders.ts";
const LAMBDA = "src/lambda.ts";
const SHARED = "src/shared-send.ts";

const rows = (text: (rel: string) => string): ContractRow[] => [
  row("GET /orders", ORDERS, '{ total: number; a: "one"; b: "two" }', [{ file: ORDERS, span: spanOf(text(ORDERS), "{ total, a, b }") }]),
  row("POST /orders", ORDERS, "{ created: boolean }", [{ file: ORDERS, span: spanOf(text(ORDERS), "{ created: true }") }]),
  row("GET /express/orders", EXPRESS, "{ orders: string[]; total: number }", [{ file: EXPRESS, span: spanOf(text(EXPRESS), "{ orders, total }") }]),
  row("GET /express/order", EXPRESS, "{ id: string; settled: boolean; placedAt: string }", [{ file: EXPRESS, span: spanOf(text(EXPRESS), "{ id, settled, placedAt }") }]),
  row("GET /express/pick", EXPRESS, "{ n: number }", [
    { file: EXPRESS, span: spanOf(text(EXPRESS), "{ n: 1 }") },
    { file: EXPRESS, span: spanOf(text(EXPRESS), "{ n: 2 }") },
  ]),
  row("POST /lambda", LAMBDA, "{ ok: boolean; count: number }", [{ file: LAMBDA, span: spanOf(text(LAMBDA), "payload", 1) }]),
  // The send is in another file than the route.
  row("GET /shared", ORDERS, "{ label: string }", [{ file: SHARED, span: spanOf(text(SHARED), "{ label }") }]),
  // A receiver declared void or undefined states no contract (K-a): its check arms (clean passes) and never speaks, so a break of the value it shares with the row above is still one line.
  row("GET /void", ORDERS, "undefined", [{ file: SHARED, span: spanOf(text(SHARED), "{ label }") }]),
  // A request-direction row is never placed, whatever it carries.
  { ...row("POST /request-side", ORDERS, "{ a: number }", [{ file: ORDERS, span: spanOf(text(ORDERS), "{ created: true }") }]), direction: "request" } as ContractRow,
  // A send in a file outside the program the compiler engine loaded (case row 10).
  row("GET /ghost", ORDERS, "{ a: number }", [{ file: "docs/ghost.ts", span: [0, 5] }]),
  // A writer-7 row (no `values`) and one whose scan read none.
  row("GET /legacy", ORDERS, "{ a: number }", undefined),
  row("GET /unread", ORDERS, "{ a: number }", []),
];

const MACHINERY = /__C|\bsend\d|\bO\d+_\d+|__carrick_/;

test("three framework shapes arm on real TypeScript 7; a break is one line at the send, a half-written edit none, moved lines stay armed", { timeout: 300_000 }, async (t) => {
  const r = await rig(t, rows);
  const original = Object.fromEntries([ORDERS, EXPRESS, LAMBDA, SHARED].map((rel) => [rel, r.text(rel)]));

  // (a) every row with values arms; the two without say why and stay silent.
  const placed = r.placed();
  assert.deepEqual(
    placed.armed.map((a) => `${a.label}#${a.position}`).sort(),
    ["GET /express/order#0", "GET /express/orders#0", "GET /express/pick#0", "GET /express/pick#1", "GET /orders#0", "GET /shared#0", "GET /void#0", "POST /lambda#0", "POST /orders#0"],
  );
  assert.deepEqual(placed.unarmed.map((u) => `${u.label}:${u.reason}`).sort(), ["GET /ghost:value_outside_service", "GET /legacy:no_values", "GET /unread:no_values"]);
  assert.ok(![...placed.armed, ...placed.unarmed].some((p) => p.label === "POST /request-side"), "a request-side row is ignored");
  assert.deepEqual(placed.armed.find((a) => a.label === "GET /shared")!.file, SHARED);
  assert.deepEqual((await r.ask(ORDERS)).lines, [], "the unedited file says nothing");

  // The log says where each answer's time went: the sweep, the edit's apply, the pull; and the twin pass after.
  const logged = r.log();
  const answered = logged.filter((row) => row["kind"] === "edit" && row["state"] === "ready");
  assert.ok(answered.length > 0, "an answered edit is logged");
  for (const row of answered) {
    const steps = row["steps"] as Record<string, number>;
    for (const name of ["programs", "queue_wait", "engine", "refresh", "sweep"]) assert.equal(typeof steps[name], "number", `${name} in ${JSON.stringify(row)}`);
  }
  assert.ok(answered.some((row) => typeof (row["steps"] as Record<string, number>)["pull"] === "number"), "an edit's row names the pull");
  assert.ok(logged.some((row) => row["kind"] === "after"), "the after-answer work has a row");

  // (b) removing a required member from each shape: exactly one line, at the send's line.
  const breaks: Array<{ rel: string; from: string; to: string; label: string; at: string }> = [
    { rel: ORDERS, from: "c.json({ total, a, b })", to: "c.json({ a, b })", label: "GET /orders", at: "c.json({ a, b })" },
    { rel: EXPRESS, from: "res.json({ orders, total })", to: "res.json({ orders })", label: "GET /express/orders", at: "res.json({ orders })" },
    { rel: LAMBDA, from: "payload: { ok: boolean; count: number }", to: "payload: { ok: boolean }", label: "POST /lambda", at: "JSON.stringify(payload)" },
    { rel: SHARED, from: "res.json({ label })", to: "res.json({ label: 1 })", label: "GET /shared", at: "res.json({ label: 1 })" },
  ];
  for (const b of breaks) {
    const next = original[b.rel]!.replace(b.from, b.to);
    const answer = await r.edit(b.rel, next);
    assert.equal(answer.state, "ready");
    assert.equal(answer.lines.length, 1, `${b.label}: ${JSON.stringify(answer.lines)}`);
    assert.equal(answer.lines[0]!.label, b.label);
    assert.equal(answer.lines[0]!.file, b.label === "GET /shared" ? SHARED : b.rel);
    assert.equal(answer.lines[0]!.line, lineAt(next, b.at), b.label);
    const said = heldDetail(answer.lines[0]!);
    assert.ok(said, `${b.label}: the line is printable: ${answer.lines[0]!.message}`);
    assert.ok(!MACHINERY.test(said), said);
    assert.deepEqual((await r.edit(b.rel, original[b.rel]!)).lines, [], `${b.label}: restored`);
  }

  // An edit changed text, so its after-answer row has the twin pass.
  assert.ok(r.log().some((row) => row["kind"] === "after" && typeof (row["steps"] as Record<string, number>)["twin"] === "number"), "the twin pass has a row");

  // (c) half-written inside a send: a syntax error is never a line.
  const half = await r.edit(EXPRESS, original[EXPRESS]!.replace("{ orders, total }", "{ orders, total: orders. }"));
  assert.equal(half.state, "ready");
  assert.deepEqual(half.lines, []);
  assert.deepEqual((await r.edit(EXPRESS, original[EXPRESS]!)).lines, []);

  // (d) a comment line above shifts every send; they stay armed and a break is still one line.
  const moved = "// moved\n" + original[EXPRESS]!;
  assert.deepEqual((await r.edit(EXPRESS, moved)).lines, []);
  const movedBroken = await r.edit(EXPRESS, moved.replace("res.json({ orders, total })", "res.json({ orders })"));
  assert.equal(movedBroken.lines.length, 1, JSON.stringify(movedBroken.lines));
  assert.equal(movedBroken.lines[0]!.line, lineAt(moved, "res.json({ orders, total })"));
  await r.edit(EXPRESS, original[EXPRESS]!);

  // (e) a rename whose second edit sits inside the value: each run of changed lines moves the value by its own region,
  // so the check stays armed, and a break made in this same edit gives its line.
  const renamed = original[EXPRESS]!.replace("const orders = list", "const kept = list").replace("{ orders, total }", "{ orders: kept, total }");
  assert.deepEqual((await r.edit(EXPRESS, renamed)).lines, []);
  const renamedBroken = original[EXPRESS]!.replace("const orders = list", "const kept = list").replace("{ orders, total }", "{ orders: kept }");
  const brokenAnswer = await r.edit(EXPRESS, renamedBroken);
  assert.deepEqual(brokenAnswer.lines.map((l) => l.label), ["GET /express/orders"], "a break in the same edit as the rename is one line");
  assert.equal(brokenAnswer.lines[0]!.line, lineAt(renamedBroken, "res.json({ orders: kept })"));
  await r.edit(EXPRESS, original[EXPRESS]!);

  // (h) a `Date` value against `string` arms (the wire form); (j) breaking each member prints a line without machinery.
  for (const [from, to] of [["id: string", "id: number"], ["settled: boolean", "settled: string"], ["placedAt: Date", "placedAt: number"]] as const) {
    const answer = await r.edit(EXPRESS, original[EXPRESS]!.replace(from, to));
    assert.equal(answer.lines.length, 1, `${to}: ${JSON.stringify(answer.lines)}`);
    assert.equal(answer.lines[0]!.label, "GET /express/order");
    const said = heldDetail(answer.lines[0]!);
    assert.ok(said, `${to}: ${answer.lines[0]!.message}`);
    assert.ok(!MACHINERY.test(said), said);
    await r.edit(EXPRESS, original[EXPRESS]!);
  }

  // (i) a route with two sends: breaking either gives a line, at that send; both give one line.
  for (const [snippet, other] of [["{ n: 1 }", "{ n: 2 }"], ["{ n: 2 }", "{ n: 1 }"]] as const) {
    const next = original[EXPRESS]!.replace(snippet, '{ n: "x" }');
    const answer = await r.edit(EXPRESS, next);
    assert.equal(answer.lines.length, 1, JSON.stringify(answer.lines));
    assert.equal(answer.lines[0]!.line, lineAt(next, '{ n: "x" }'), other);
    await r.edit(EXPRESS, original[EXPRESS]!);
  }
  // Breaking the second send too, in a second edit, still says one line: the first broken send's.
  const first = original[EXPRESS]!.replace("{ n: 1 }", '{ n: "x" }');
  assert.equal((await r.edit(EXPRESS, first)).lines.length, 1);
  const both = await r.edit(EXPRESS, first.replace("{ n: 2 }", '{ n: "y" }'));
  assert.equal(both.lines.length, 1, JSON.stringify(both.lines));
  assert.equal(both.lines[0]!.line, lineAt(first, '{ n: "x" }'), "the first broken send is named");
  await r.edit(EXPRESS, original[EXPRESS]!);

  // A file the hook never named changes on disk behind the daemon (a checkout, a
  // formatter): it is synced before the answer, and the route it reaches speaks.
  const helper = path.join(r.root, "src", "helper.ts");
  const helperOriginal = fs.readFileSync(helper, "utf8");
  fs.writeFileSync(helper, helperOriginal.replace('Number(process.env.LIMIT ?? "10")', '"ten"'));
  const later = new Date(Date.now() + 90_000);
  fs.utimesSync(helper, later, later);
  const drift = await r.ask(ORDERS);
  assert.equal(drift.lines.length, 1, JSON.stringify(drift.lines));
  assert.equal(drift.lines[0]!.label, "GET /orders");
  fs.writeFileSync(helper, helperOriginal);
  const back = new Date(Date.now() + 180_000);
  fs.utimesSync(helper, back, back);
  assert.deepEqual((await r.edit(EXPRESS, r.text(EXPRESS).replace("res.json({ orders })", "res.json({ orders, total })"))).lines, []);
});

test("carrick#5242: a send value replaced by a breaking expression on an armed route is one line at that answer; a harmless replacement stays armed and silent", { timeout: 300_000 }, async (t) => {
  const r = await rig(t, rows);
  const original = r.text(EXPRESS);
  // Both edits replace the value from its first character: no arithmetic places it, its holder does.
  const harmless = original.replace("res.json({ orders, total })", "res.json(Object.assign({}, { orders, total }))");
  assert.deepEqual((await r.edit(EXPRESS, harmless)).lines, [], "a replacement the compiler finds no mismatch in states nothing");
  assert.ok(r.placed().armed.some((a) => a.label === "GET /express/orders"), "and the check is still armed in the placed file");
  const next = original.replace("res.json({ orders, total })", 'res.json(Object.assign({ orders }, { total: "x" }))');
  const answer = await r.edit(EXPRESS, next);
  assert.equal(answer.state, "ready");
  assert.equal(answer.lines.length, 1, JSON.stringify(answer.lines));
  assert.equal(answer.lines[0]!.label, "GET /express/orders");
  assert.equal(answer.lines[0]!.line, lineAt(next, "res.json(Object.assign({ orders }"));
  assert.deepEqual((await r.edit(EXPRESS, original)).lines, [], "restored");
});

test("carrick#5242: an arrow's expression body rewritten as a block body on an armed route states no line, and the check is lost with value_edited", { timeout: 300_000 }, async (t) => {
  const ARROW = "src/arrow.ts";
  const text = "type Order = { id: string; total: number };\ndeclare function loadOrder(id: string): Order;\nexport const readOrder = (args: { id: string }) => loadOrder(args.id);\n";
  const r = await rig(t, (read) => [row("GET /arrow", ARROW, "{ id: string; total: number }", [{ file: ARROW, span: spanOf(read(ARROW), "loadOrder(args.id)") }])], undefined, undefined, undefined, { [ARROW]: text });
  assert.deepEqual(r.placed().armed.map((a) => a.label), ["GET /arrow"]);
  const answer = await r.edit(ARROW, text.replace("=> loadOrder(args.id);", "=> {\n  return loadOrder(args.id);\n};"));
  assert.equal(answer.state, "ready");
  assert.deepEqual(answer.lines, [], "the block is no value: a correct value is not stated as a break");
  // The placed file is written after the answer.
  for (let i = 0; i < 40 && r.placed().unarmed.length === 0; i++) await new Promise((resolve) => setTimeout(resolve, 250));
  assert.deepEqual(r.placed().unarmed.map((u) => `${u.label}:${u.reason}`), ["GET /arrow:value_edited"]);
});

test("an uncommitted change made before the engine starts still places (the hunk map); a row without values is silent", { timeout: 300_000 }, async (t) => {
  const r = await rig(t, rows, (root) => {
    // Lines added above both sends and a rename, none committed: the stored spans are the committed text's.
    const file = path.join(root, EXPRESS);
    fs.writeFileSync(file, "// one\n// two\n" + fs.readFileSync(file, "utf8").replace("const orders = list", "const orders = [...list]"));
  });
  const armed = r.placed().armed.map((a) => a.label);
  assert.ok(armed.includes("GET /express/orders"), armed.join(", "));
  assert.ok(armed.includes("GET /express/pick"), armed.join(", "));
  const next = r.text(EXPRESS).replace("res.json({ orders, total })", "res.json({ orders })");
  const answer = await r.edit(EXPRESS, next);
  assert.equal(answer.lines.length, 1, JSON.stringify(answer.lines));
  assert.equal(answer.lines[0]!.line, lineAt(next, "res.json({ orders })"));
  // (g) the writer-7 row.
  assert.ok(r.placed().unarmed.some((u) => u.label === "GET /legacy" && u.reason === "no_values"));
  assert.deepEqual((await r.edit(EXPRESS, r.text(EXPRESS).replace("res.json({ orders })", "res.json({ orders, total })"))).lines, []);
});

test("the twin pass runs after a request that changed text, never after one that changed none", { timeout: 300_000 }, async (t) => {
  let pulls: string[][] = [];
  const calls = (): string[][] => pulls;
  const r = await rig(t, rows, undefined, (engine) => ({
    set: (file, text) => engine.set(file, text),
    pull: (files) => {
      pulls.push(files);
      return engine.pull(files);
    },
    rss: () => engine.rss(),
    close: () => engine.close(),
  }));
  // A request waits for the one before it to finish, after-answer work included: this ask flushes the queue.
  const settle = (): Promise<HeldAnswer> => r.ask(ORDERS, "read");
  await settle();
  pulls = [];
  for (let i = 0; i < 3; i += 1) await r.ask(EXPRESS, "read");
  // A file of the program no check sits in, read for the first time, is as the shadow has it.
  await r.ask("src/helper.ts", "read");
  await settle();
  assert.deepEqual(pulls, [], "reads of unchanged files pull nothing, in the answer or after it");
  const next = r.text(EXPRESS).replace("res.json({ orders, total })", "res.json({ orders })");
  const answer = await r.edit(EXPRESS, next);
  assert.equal(answer.lines.length, 1);
  await settle();
  // One pull for the answer and one for the twin pass, which asks for every armed file side by side.
  const [answered, twinned] = calls();
  assert.equal(calls().length, 2, JSON.stringify(calls()));
  assert.ok(twinned!.length > 1, `the twin pass pulls all armed files at once: ${JSON.stringify(twinned)}`);
  assert.deepEqual([...twinned!].sort(), [...answered!].sort(), "the same files as the answer");
  pulls = [];
  await r.ask(EXPRESS, "read");
  await settle();
  assert.deepEqual(pulls, [], "a read after the edit changes nothing, so no twin pass");
  await r.edit(EXPRESS, r.text(EXPRESS).replace("res.json({ orders })", "res.json({ orders, total })"));
});

test("a stale report of the twin text, served once after an idle spell, states no break on a comment-only edit", { timeout: 300_000 }, async (t) => {
  const trigger = path.join(fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), "held-relay-"))), "stale");
  t.after(() => fs.rmSync(path.dirname(trigger), { recursive: true, force: true }));
  const relay = path.join(testDir, "stale-relay.mjs");
  const r = await rig(t, rows, undefined, undefined, (command, cwd) => new Ts7Lsp(process.execPath, cwd, [relay, trigger, command, "--lsp", "--stdio"]));
  const settle = (): Promise<HeldAnswer> => r.ask(ORDERS, "read");
  // A text-moving edit: the twin pass after it is the last report the language server gave for every armed file.
  assert.deepEqual((await r.edit(ORDERS, `${r.text(ORDERS)}// one\n`)).lines, []);
  await settle();
  await settle();
  fs.writeFileSync(trigger, "");
  const answer = await r.edit(ORDERS, `${r.text(ORDERS)}// two\n`);
  assert.equal(fs.existsSync(trigger), false, "the relay served the stale reports");
  assert.equal(answer.state, "ready");
  assert.deepEqual(answer.lines, [], "a comment moves no check");
  await settle();
  assert.deepEqual(r.placed().armed.length, 9, "every check stays armed");
});

test("a gate pull with no answer for its text arms nothing and records no reason; the file is gated again after the next answer", { timeout: 300_000 }, async (t) => {
  let failures = 1;
  const r = await rig(t, rows, undefined, (engine) => ({
    set: (file, text) => engine.set(file, text),
    pull: (files) => (failures-- > 0 ? Promise.reject(new StalePull("no answer for the text just sent")) : engine.pull(files)),
    rss: () => engine.rss(),
    close: () => engine.close(),
  }));
  // The start gated one file without an answer: the engine still starts, and that file's checks are neither armed nor unarmed.
  const first = r.placed();
  assert.ok(first.armed.length < 9, JSON.stringify(first.armed));
  assert.ok(!first.unarmed.some((u) => !["value_outside_service", "no_values"].includes(u.reason)), JSON.stringify(first.unarmed));
  await r.ask(ORDERS, "read");
  await r.ask(ORDERS, "read");
  assert.equal(r.placed().armed.length, 9, "gated again after the next answer");
});

// A handler that logs one object and then replies with another, through a json call. The stored value is the reply.
const UPLOAD = "src/upload.ts";
const UPLOAD_TEXT = [
  'import { Hono } from "hono";',
  "",
  "declare const log: { info(fields: object, message: string): void };",
  "declare function save(): Promise<{ id: string; dupe: boolean; name: string }>;",
  "",
  "const app = new Hono();",
  'app.post("/upload", async (c) => {',
  "  const saved = await save();",
  '  log.info({ id: saved.id, team: "t1", dupe: saved.dupe }, "saved");',
  "  return c.json({ ok: true, id: saved.id, name: saved.name });",
  "});",
  "export default app;",
  "",
].join("\n");
const REPLY = "{ ok: true, id: saved.id, name: saved.name }";
/** Two edits to the file, one above the reply (new constants) and one below it (a new handler); neither touches the reply. */
const UPLOAD_TWO_EDITS = UPLOAD_TEXT.replace(
  "const app = new Hono();",
  ["const LIMIT = 5;", 'const TEAM_HEADER = "x-team-id";', "const RETRY_AFTER_SECONDS = 30;", "const app = new Hono();"].join("\n"),
).replace(
  "export default app;",
  ['app.post("/code", (c) => c.json({ code: String(LIMIT), header: TEAM_HEADER, retry: RETRY_AFTER_SECONDS }));', "export default app;"].join("\n"),
);
const uploadRows = (text: (rel: string) => string): ContractRow[] => [
  row("POST /upload", UPLOAD, "{ ok: boolean; id: string; name: string }", [{ file: UPLOAD, span: spanOf(text(UPLOAD), REPLY) }]),
];

test("two edits around a stored reply, made while the engine starts, state no break now or at the next answer", { timeout: 300_000 }, async (t) => {
  let root = "";
  const r = await rig(
    t,
    uploadRows,
    (at) => {
      root = at;
    },
    // The engine is made after the start read the file and before its gate: the edit lands during the start.
    (engine) => {
      fs.writeFileSync(path.join(root, UPLOAD), UPLOAD_TWO_EDITS);
      return engine;
    },
    undefined,
    { [UPLOAD]: UPLOAD_TEXT },
  );
  assert.deepEqual(r.first.lines, [], "the first answer after the start");
  assert.deepEqual((await r.ask(ORDERS)).lines, [], "the next answer: no standing row");
  assert.deepEqual(r.placed().armed.map((a) => a.label), ["POST /upload"], "the check moved with the reply and stays armed");
});

test("two edits around a stored reply in one answer state no break; a real break of the reply is still stated", { timeout: 300_000 }, async (t) => {
  const r = await rig(t, uploadRows, undefined, undefined, undefined, { [UPLOAD]: UPLOAD_TEXT });
  assert.deepEqual((await r.edit(UPLOAD, UPLOAD_TWO_EDITS)).lines, [], "one answer for both edits");
  assert.deepEqual((await r.ask(ORDERS)).lines, [], "the next answer: no standing row");
  assert.deepEqual(r.placed().armed.map((a) => a.label), ["POST /upload"]);
  const broken = UPLOAD_TWO_EDITS.replace("name: saved.name }", "title: saved.name }");
  const said = await r.edit(UPLOAD, broken);
  assert.equal(said.lines.length, 1, JSON.stringify(said.lines));
  assert.equal(said.lines[0]!.label, "POST /upload");
  assert.equal(said.lines[0]!.line, lineAt(broken, "return c.json({ ok: true"));
  // The same break arriving in one answer with the two edits around it is stated too: the reply was moved, not dropped.
  assert.deepEqual((await r.edit(UPLOAD, UPLOAD_TEXT)).lines, []);
  const together = await r.edit(UPLOAD, broken);
  assert.equal(together.lines.length, 1, JSON.stringify(together.lines));
  assert.equal(together.lines[0]!.line, lineAt(broken, "return c.json({ ok: true"));
});

test("a real break of the reply, made with two edits around it while the engine starts, is stated at the first answer", { timeout: 300_000 }, async (t) => {
  let root = "";
  const broken = UPLOAD_TWO_EDITS.replace("name: saved.name }", "title: saved.name }");
  const r = await rig(
    t,
    uploadRows,
    (at) => {
      root = at;
    },
    (engine) => {
      fs.writeFileSync(path.join(root, UPLOAD), broken);
      return engine;
    },
    undefined,
    { [UPLOAD]: UPLOAD_TEXT },
  );
  assert.equal(r.first.lines.length, 1, JSON.stringify(r.first.lines));
  assert.equal(r.first.lines[0]!.label, "POST /upload");
  assert.equal(r.first.lines[0]!.line, lineAt(broken, "return c.json({ ok: true"));
});

// ---------------------------------------------------------------------------
// carrick#5264: break on save across protocols, on the real compiler. One
// fixture service (`test/fixtures/break-protocols`): an HTTP reply, a GraphQL
// resolver's return (a field-level row) and a socket emit, each with a
// consumer, and a helper file that builds each value. Every name is invented.
// ---------------------------------------------------------------------------

const BP_FIXTURE = path.join(testDir, "fixtures", "break-protocols", "src");
const bpFiles = (): Record<string, string> =>
  Object.fromEntries(fs.readdirSync(BP_FIXTURE).map((name) => [`src/${name}`, fs.readFileSync(path.join(BP_FIXTURE, name), "utf8")]));

const BP = {
  routes: "src/bp-routes.ts",
  httpTotal: "src/bp-http-total.ts",
  resolvers: "src/bp-resolvers.ts",
  gqlTotal: "src/bp-gql-total.ts",
  notify: "src/bp-notify.ts",
  status: "src/bp-status.ts",
  client: "src/bp-web-client.ts",
  query: "src/bp-web-query.ts",
  listen: "src/bp-web-listen.ts",
};
const HTTP_LABEL = "GET /orders/:id";
const GQL_LABEL = "QUERY order";
const SOCKET_LABEL = "SERVER->CLIENT order:update";
const HTTP_VALUE = "{\n    id: req.params.id,\n    total,\n  }";
const GQL_VALUE = "{\n        id: args.id,\n        total,\n      }";
const SOCKET_VALUE = "{\n    id,\n    status,\n  }";
const GQL_FIELD_TYPE = "{ id: string; total: number } | null";
const GQL_WRAPPED_TYPE = "{ order: { id: string; total: number } | null }";
const GQL_TABLE = {
  Query: { fields: { order: { type: "Order" } } },
  Order: { fields: { id: { non_null: { scalar: "ID" } }, total: { non_null: { scalar: "Int" } } } },
};

const bpGroup = (type: string, service: string, file: string, line: number, span?: [number, number]) => ({
  type,
  symbol: null,
  places: [{ service, repo: "shop", file, line, loc: `${file}:${line}`, ...(span === undefined ? {} : { span }) }],
});

/** The fixture's rows: the HTTP and GraphQL producer replies and the socket pair, the emitter joined to its payload as the runtime joins it. */
function bpRows(text: (rel: string) => string, gqlType: string, socketType = '{ id: string; status: "paid" | "open" }'): ContractRow[] {
  const base = { direction: "response", repo: "shop", name: null, site: null, untyped: [], total: 1 };
  const clientLine = lineAt(text(BP.client), "fetch(");
  const queryLine = lineAt(text(BP.query), "await request(");
  const listenLine = lineAt(text(BP.listen), "socket.on(");
  const emitLine = lineAt(text(BP.notify), "io.emit(");
  const rows = [
    { ...base, side: "producer", protocol: "http", label: HTTP_LABEL, service: "orders-api", file: BP.routes, line: lineAt(text(BP.routes), "app.get("), locator: "registration",
      groups: [bpGroup("{ id: string; total: number }", "web", BP.client, clientLine)], values: [{ file: BP.routes, span: spanOf(text(BP.routes), HTTP_VALUE) }] },
    { ...base, side: "producer", protocol: "graphql", label: GQL_LABEL, service: "orders-api", file: BP.resolvers, line: lineAt(text(BP.resolvers), "order: async"), locator: "registration",
      groups: [bpGroup(gqlType, "web", BP.query, queryLine)], values: [{ file: BP.resolvers, span: spanOf(text(BP.resolvers), GQL_VALUE) }], graphql_root: { type: "Query", field: "order" } },
    // The listener (producer) carries the emit's payload span in its place; the emitter (consumer) is what arms.
    { ...base, side: "producer", protocol: "socket", label: SOCKET_LABEL, service: "web", file: BP.listen, line: listenLine, locator: "registration",
      groups: [bpGroup(socketType, "orders-api", BP.notify, emitLine, spanOf(text(BP.notify), SOCKET_VALUE))], values: [{ file: BP.listen, span: spanOf(text(BP.listen), "payload") }] },
    { ...base, side: "consumer", protocol: "socket", label: SOCKET_LABEL, service: "orders-api", file: BP.notify, line: emitLine, locator: "call",
      groups: [bpGroup(socketType, "web", BP.listen, listenLine)] },
  ] as unknown as ContractRow[];
  return [...rows.filter((r) => r.protocol !== "socket"), ...messageSendRows(rows.filter((r) => r.protocol === "socket"))];
}

type BpCase = {
  protocol: "http" | "graphql" | "socket";
  label: string;
  rowFile: string;
  helperFile: string;
  /** The file the consumer sits in: a related location of the route row. */
  consumerFile: string;
  /** A breaking edit in the row's file, and the snippet whose line is the line stated. */
  rowBreak: { from: string; to: string; at: string };
  helperBreak: { from: string; to: string };
  harmless: { from: string; to: string };
  /** The line the helper's result is bound at, where a guest ask's cause names it. Unset for sockets: no cause is given today (carrick#5266). */
  boundAt?: string;
};

const BP_CASES: BpCase[] = [
  {
    protocol: "http",
    label: HTTP_LABEL,
    rowFile: BP.routes,
    helperFile: BP.httpTotal,
    consumerFile: BP.client,
    rowBreak: { from: "    total,\n  });", to: "    total: String(total),\n  });", at: "total: String(total),\n  })" },
    helperBreak: { from: "): number {\n  return id.length * 2;", to: "): string {\n  return String(id.length * 2);" },
    harmless: { from: "app.get(", to: "// a note above the route\napp.get(" },
    boundAt: "const total = httpTotal(",
  },
  {
    protocol: "graphql",
    label: GQL_LABEL,
    rowFile: BP.resolvers,
    helperFile: BP.gqlTotal,
    consumerFile: BP.query,
    rowBreak: { from: "        id: args.id,", to: "        id: args.id || undefined,", at: "id: args.id || undefined,\n        total,\n      }" },
    helperBreak: { from: "): number {\n  return id.length * 3;", to: "): number | undefined {\n  return id ? id.length * 3 : undefined;" },
    harmless: { from: "  Query: {", to: "  // a note above the root\n  Query: {" },
    boundAt: "const total = gqlTotal(",
  },
  {
    protocol: "socket",
    label: SOCKET_LABEL,
    rowFile: BP.notify,
    helperFile: BP.status,
    consumerFile: BP.listen,
    rowBreak: { from: "    status,\n  });", to: '    status: "closed",\n  });', at: 'status: "closed",\n  }' },
    helperBreak: { from: '): "paid" | "open" {', to: "): string {" },
    harmless: { from: "export function pushUpdate", to: "// a note above the emit\nexport function pushUpdate" },
  },
];

test("carrick#5264: HTTP, GraphQL (field-level row) and socket emit arm on the real compiler; each break is one line, a harmless edit none, the revert none; the editor's rows and notice are as pinned", { timeout: 300_000 }, async (t) => {
  const r = await rig(t, (text) => bpRows(text, GQL_FIELD_TYPE), undefined, undefined, undefined, bpFiles(), async () => GQL_TABLE);

  // Every protocol arms.
  const placed = r.placed();
  assert.deepEqual(placed.armed.map((a) => `${a.label}#${a.position}`).sort(), [`${GQL_LABEL}#0`, `${HTTP_LABEL}#0`, `${SOCKET_LABEL}#0`].sort());
  assert.deepEqual(placed.unarmed, []);

  for (const c of BP_CASES) {
    const original = { row: r.text(c.rowFile), helper: r.text(c.helperFile) };

    // A break in the row's file: one line, the right label, at the broken line; the notice counts it and one route of one.
    const rowText = original.row.replace(c.rowBreak.from, c.rowBreak.to);
    assert.notEqual(rowText, original.row, `${c.protocol}: the edit applies`);
    const broken = await r.edit(c.rowFile, rowText, true);
    assert.equal(broken.state, "ready", c.protocol);
    assert.equal(broken.lines.length, 1, `${c.protocol} row-file break: ${JSON.stringify(broken.lines)}`);
    assert.equal(broken.lines[0]!.label, c.label);
    // The engine states the value's closing line, where the value ends.
    assert.equal(broken.lines[0]!.line, lineAt(rowText, c.rowBreak.at) + c.rowBreak.at.split("\n").length - 1, `${c.protocol}: the line`);
    const rowNote = breakNotice(r.root, r.file(c.rowFile), "orders-api", broken, r.home, 1);
    assert.deepEqual([rowNote?.breaks, rowNote?.checked, rowNote?.total], [1, 1, 1], `${c.protocol}: row-file notice`);

    // A break in the helper file: one line, the same label.
    await r.edit(c.rowFile, original.row, true);
    const helperText = original.helper.replace(c.helperBreak.from, c.helperBreak.to);
    assert.notEqual(helperText, original.helper, `${c.protocol}: the helper edit applies`);
    const viaHelper = await r.edit(c.helperFile, helperText, true);
    assert.equal(viaHelper.lines.length, 1, `${c.protocol} helper break: ${JSON.stringify(viaHelper.lines)}`);
    assert.equal(viaHelper.lines[0]!.label, c.label);

    // The editor's rows: the route row with the consumer as a related location, and the cause row where there is a cause.
    const shown = [...breakDiagnostics(viaHelper.lines, { root: r.root }).values()].flat();
    const routeRows = shown.filter((d) => d.data?.cause !== true);
    const causeRows = shown.filter((d) => d.data?.cause === true);
    assert.equal(routeRows.length, 1, `${c.protocol}: one route row`);
    assert.ok(routeRows[0]!.message.startsWith(c.label), routeRows[0]!.message);
    assert.ok((routeRows[0]!.relatedInformation ?? []).some((rel) => rel.location.uri.endsWith(c.consumerFile)), `${c.protocol}: the consumer is a related location`);
    if (c.boundAt !== undefined) {
      // A guest ask names the cause: where the helper's result is bound in the row's file.
      assert.equal(viaHelper.lines[0]!.cause?.path, r.file(c.rowFile), `${c.protocol}: cause file`);
      assert.equal(viaHelper.lines[0]!.cause?.line, lineAt(original.row, c.boundAt), `${c.protocol}: cause line`);
      assert.equal(causeRows.length, 1, `${c.protocol}: one cause row`);
      assert.equal(causeRows[0]!.range.start.line + 1, lineAt(original.row, c.boundAt));
      assert.ok(causeRows[0]!.relatedInformation!.some((rel) => rel.location.uri.endsWith(c.rowFile) && rel.message === "the route"), `${c.protocol}: the cause links the route`);
      assert.ok(routeRows[0]!.relatedInformation!.some((rel) => rel.message.startsWith("where '")), `${c.protocol}: the route links the cause`);
    } else {
      // KNOWN GAP carrick#5266: a socket emit gets no cause line, so a break made in a helper shows on the emit only.
      // This fails when the gap is fixed; then assert the cause as the other protocols do.
      assert.equal(viaHelper.lines[0]!.cause, undefined, "carrick#5266: the socket line carries no cause today");
      assert.equal(causeRows.length, 0, "carrick#5266: the socket has no cause row today");
    }

    // The helper's notice counts the break and no routes (the helper file has none).
    const note = breakNotice(r.root, r.file(c.helperFile), "orders-api", viaHelper, r.home, routeRows.length);
    assert.deepEqual([note?.breaks, note?.checked, note?.total], [1, undefined, undefined], `${c.protocol}: helper notice`);

    // A harmless edit: no line, one route of one checked. The reverts: none.
    await r.edit(c.helperFile, original.helper, true);
    const harmless = await r.edit(c.rowFile, original.row.replace(c.harmless.from, c.harmless.to), true);
    assert.deepEqual(harmless.lines, [], `${c.protocol}: a harmless edit`);
    const harmlessNote = breakNotice(r.root, r.file(c.rowFile), "orders-api", harmless, r.home, 0);
    assert.deepEqual([harmlessNote?.breaks, harmlessNote?.checked, harmlessNote?.total], [0, 1, 1], `${c.protocol}: harmless notice`);
    assert.deepEqual((await r.edit(c.rowFile, original.row, true)).lines, [], `${c.protocol}: the revert`);
  }
});

test("carrick#5265: a GraphQL row stored in the wrapped form is unarmed today with clean_check_fails, and a break of its resolver states nothing", { timeout: 300_000 }, async (t) => {
  const r = await rig(t, (text) => bpRows(text, GQL_WRAPPED_TYPE), undefined, undefined, undefined, bpFiles(), async () => GQL_TABLE);
  // KNOWN GAP carrick#5265: the expected side is not unwrapped by its root field. When it is fixed the row arms: update this test.
  const gql = r.placed().unarmed.filter((u) => u.label === GQL_LABEL);
  assert.equal(gql.length, 1, JSON.stringify(r.placed()));
  assert.ok(gql[0]!.reason.startsWith("clean_check_fails"), gql[0]!.reason);
  assert.ok(!r.placed().armed.some((a) => a.label === GQL_LABEL));
  const original = r.text(BP.resolvers);
  const c = BP_CASES[1]!;
  const answer = await r.edit(BP.resolvers, original.replace(c.rowBreak.from, c.rowBreak.to), true);
  assert.deepEqual(answer.lines, []);
  await r.edit(BP.resolvers, original, true);
});

const NARROW = "src/narrow-sends.ts";
const NARROW_ROWS = (text: (rel: string) => string): ContractRow[] => [
  row("GET /item", NARROW, "{ id: string; name: string; tags: string[]; note?: string }", [{ file: NARROW, span: spanOf(text(NARROW), '{ id: 1, name: "x", tags: [] }') }]),
  row("GET /basket", NARROW, "{ items: { id: string }[]; total: number }", [{ file: NARROW, span: spanOf(text(NARROW), '{ items: [{ id: "a" }] }') }]),
  row("GET /tagged", NARROW, "{ id: string; note?: string; label?: string }", [{ file: NARROW, span: spanOf(text(NARROW), "{ id: 1 }", 0) }]),
  row("GET /bare", NARROW, "{ note?: string; label?: string }", [{ file: NARROW, span: spanOf(text(NARROW), "{ id: 1 }", 1) }]),
];

test("carrick#4721: a route whose reply already differs from its caller's type is checked on the properties that do not differ", { timeout: 300_000 }, async (t) => {
  const fixture = fs.readFileSync(path.join(testDir, "fixtures", "held", "narrow-sends.ts"), "utf8");
  const r = await rig(t, NARROW_ROWS, undefined, undefined, undefined, { [NARROW]: fixture });
  const original = r.text(NARROW);
  const at = (label: string): { narrowed?: string[] } | undefined => r.placed().armed.find((a) => a.label === label);

  // The gate: the first route fails clean on `id` alone (TS2322 today), so it is armed with that one property left out.
  assert.deepEqual(at("GET /item")?.narrowed, ["id"], JSON.stringify(r.placed()));
  assert.deepEqual(at("GET /basket")?.narrowed, ["total"], "(f) a property missing at the gate is dropped");
  assert.deepEqual(at("GET /tagged")?.narrowed, ["id"], "(e) the only required property is dropped, and the rest is not a weak type");
  assert.equal(at("GET /bare"), undefined, "L4: no property differs, the row fails only by the weak-type rule and stays unarmed");
  assert.match(r.placed().unarmed.find((u) => u.label === "GET /bare")?.reason ?? "", /^clean_check_fails/);

  // (a) edits that break nothing the check reads.
  const quiet = [
    original.replace("export function getItem", "// a note above the route\nexport function getItem"),
    original.replace('{ id: 1, name: "x", tags: [] }', '{ tags: [], name: "x", id: 1 }'),
    original.replace('{ id: 1, name: "x", tags: [] }', '{ id: 1, name: "x", tags: [], extra: 1 }'),
    original.replace('res.json({ id: 1, name: "x", tags: [] });', 'const value = { id: 1, name: "x", tags: [] };\n  res.json({ ...value });'),
  ];
  for (const text of quiet) {
    assert.deepEqual((await r.edit(NARROW, text)).lines, [], text);
    assert.deepEqual((await r.edit(NARROW, original)).lines, []);
  }
  // (e) an added property on the route whose only required property differs: not a weak type.
  assert.deepEqual((await r.edit(NARROW, original.replace("res.json({ id: 1 });", "res.json({ id: 1, extra: 2 });"))).lines, []);
  assert.deepEqual((await r.edit(NARROW, original)).lines, []);

  // (b) a property that did not differ now does: one line naming it.
  const b = await r.edit(NARROW, original.replace('name: "x"', "name: 1"));
  assert.equal(b.lines.length, 1, JSON.stringify(b.lines));
  assert.equal(b.lines[0]!.label, "GET /item");
  assert.deepEqual(b.lines[0]!.narrowed, ["id"]);
  assert.match(heldDetail(b.lines[0]!) ?? "", /name/);
  assert.deepEqual((await r.edit(NARROW, original)).lines, []);

  // (c) a property already left out is not stated.
  assert.deepEqual((await r.edit(NARROW, original.replace("id: 1,", "id: true,"))).lines, []);
  assert.deepEqual((await r.edit(NARROW, original)).lines, []);

  // (f) the second route: an element's wrong property is one line.
  const f = await r.edit(NARROW, original.replace('[{ id: "a" }]', "[{ id: 2 }]"));
  assert.equal(f.lines.length, 1, JSON.stringify(f.lines));
  assert.equal(f.lines[0]!.label, "GET /basket");
  assert.deepEqual((await r.edit(NARROW, original)).lines, []);

  // (d) every dropped property fixed, then broken again: the whole check takes over (widened), so the second edit is a line.
  assert.deepEqual((await r.edit(NARROW, original.replace("id: 1,", 'id: "1",'))).lines, []);
  const d = await r.edit(NARROW, original);
  assert.equal(d.lines.length, 1, JSON.stringify(d.lines));
  assert.equal(d.lines[0]!.label, "GET /item");
  assert.equal(d.lines[0]!.narrowed, undefined, "the list is emptied once the whole row passed");
  for (let i = 0; i < 40 && at("GET /item")?.narrowed !== undefined; i++) await new Promise((resolve) => setTimeout(resolve, 250));
  assert.equal(at("GET /item")?.narrowed, undefined);
});

/** Waits for the after-answer work (the widen pass) to leave a route's list as `want` says, up to ten seconds. */
async function listSettles(r: Rig, label: string, emptied: boolean): Promise<void> {
  for (let i = 0; i < 40; i++) {
    if ((r.placed().armed.find((a) => a.label === label)?.narrowed === undefined) === emptied) return;
    await new Promise((resolve) => setTimeout(resolve, 250));
  }
}

test("carrick#4721: a half-written edit (a name not declared yet) does not empty the list, and declaring the name later states nothing", { timeout: 300_000 }, async (t) => {
  const fixture = fs.readFileSync(path.join(testDir, "fixtures", "held", "narrow-sends.ts"), "utf8");
  const r = await rig(t, NARROW_ROWS, undefined, undefined, undefined, { [NARROW]: fixture });
  const original = r.text(NARROW);
  const at = (): { narrowed?: string[] } | undefined => r.placed().armed.find((a) => a.label === "GET /item");
  assert.deepEqual(at()?.narrowed, ["id"]);
  // Step 1: `id` is given a name that is not declared yet. The compiler reads it as `any`, and the reply holds an error.
  const step1 = original.replace("id: 1,", "id: later,");
  assert.deepEqual((await r.edit(NARROW, step1)).lines, []);
  await r.ask(NARROW, "read");
  await listSettles(r, "GET /item", true);
  assert.deepEqual(at()?.narrowed, ["id"], "the list stands while the reply holds a compile error");
  // Step 2: the name is declared (a number, as `id` was at the gate): an old difference is not a new break.
  const step2 = step1.replace("export function getItem", "const later = 1;\nexport function getItem");
  const second = await r.edit(NARROW, step2);
  assert.deepEqual(second.lines, [], JSON.stringify(second.lines));
});

const GQL_ENVELOPE_TYPE = "{ id: string; total: string }";
/** A table with no entry for the row's root: the root has no scalar leaf, so the row is read in the JSON form. */
const GQL_JSON_FORM_TABLE = {
  Query: { fields: { orderCount: { non_null: { scalar: "Int" } } } },
};

test("carrick#4721: a GraphQL row is not narrowed (a gap): with one property differing it stays unarmed, and wrapping its reply in an envelope states nothing", { timeout: 300_000 }, async (t) => {
  const r = await rig(t, (text) => bpRows(text, GQL_ENVELOPE_TYPE), undefined, undefined, undefined, bpFiles(), async () => GQL_JSON_FORM_TABLE);
  const gql = r.placed().unarmed.filter((u) => u.label === GQL_LABEL);
  assert.equal(gql.length, 1, JSON.stringify(r.placed()));
  assert.ok(gql[0]!.reason.startsWith("clean_check_fails"), gql[0]!.reason);
  assert.ok(!r.placed().armed.some((a) => a.label === GQL_LABEL), "no GraphQL row is armed, narrowed or not");
  const original = r.text(BP.resolvers);
  const wrapped = original.replace(GQL_VALUE, `{ order: ${GQL_VALUE} }`);
  assert.notEqual(wrapped, original);
  assert.deepEqual((await r.edit(BP.resolvers, wrapped, true)).lines, []);
  await r.edit(BP.resolvers, original, true);
});

test("carrick#4721: a socket emit whose stated type differs on one property is armed without it; a break of a kept property is one line, a harmless edit none", { timeout: 300_000 }, async (t) => {
  // `id` is sent as a string and stated as a number: it differs at the gate. `status` is the kept property.
  const r = await rig(t, (text) => bpRows(text, GQL_FIELD_TYPE, '{ id: number; status: "paid" | "open" }'), undefined, undefined, undefined, bpFiles(), async () => GQL_TABLE);
  const armed = r.placed().armed.find((a) => a.label === SOCKET_LABEL);
  assert.deepEqual(armed?.narrowed, ["id"], JSON.stringify(r.placed()));
  const original = r.text(BP.notify);
  assert.deepEqual((await r.edit(BP.notify, original.replace("export function pushUpdate", "// a note above the emit\nexport function pushUpdate"), true)).lines, [], "a harmless edit");
  await r.edit(BP.notify, original, true);
  const broken = original.replace("    status,\n  });", '    status: "closed",\n  });');
  assert.notEqual(broken, original);
  const answer = await r.edit(BP.notify, broken, true);
  assert.equal(answer.lines.length, 1, JSON.stringify(answer.lines));
  assert.equal(answer.lines[0]!.label, SOCKET_LABEL);
  assert.deepEqual(answer.lines[0]!.narrowed, ["id"]);
  assert.deepEqual((await r.edit(BP.notify, original, true)).lines, [], "the revert");
});

// carrick#5284: the request form on the real compiler. A route reads its body through a zod schema; each caller's sent
// type is held fixed and must be accepted by what the route reads from the schema. The schema library is the compiler
// engine's own dependency (zod 3.25, which carries zod 4 as `zod/v4`: the fixture imports that, one case imports zod 3),
// copied into the fixture's `node_modules` before the engine starts.
const REQ = "src/request-schemas.ts";
const REQ_SOURCE = fs.readFileSync(path.join(testDir, "fixtures", "held", "request-schemas.ts"), "utf8");
const SCHEMA = "z.object({ a: z.string(), n: z.number().optional() })";
const CALLER = "{ a: string; n?: number; }";
const reqGroup = (type: string, unwidened: string | null = null): Record<string, unknown> => ({
  type, symbol: null, home: null, places: [{ service: "web", repo: "shop", file: "web/items.ts", line: 4, loc: "web/items.ts:4" }], total: 1, shown: 0, lead: null, more: null, tail: null, shortened: false, unwidened, unwidened_unread: false,
});
const reqRows =
  (groups: Array<Record<string, unknown>>) =>
  (text: (rel: string) => string): ContractRow[] => {
    const source = text(REQ);
    const base = { side: "producer", protocol: "http", service: "orders-api", repo: "shop", file: REQ, name: null, site: null, locator: "registration", untyped: [], total: 1 };
    return [
      { ...base, label: "POST /items", direction: "request", line: lineAt(source, 'app.post("/items"'), groups, values: [{ file: REQ, span: spanOf(source, "createBody", 1) }] },
      { ...base, label: "POST /notes", direction: "request", line: lineAt(source, 'app.post("/notes"'), groups: [reqGroup("{ text: string; }")], values: [{ file: REQ, span: [source.indexOf("const body") + "const ".length, source.indexOf("const body") + "const body".length] }] },
      { ...base, label: "POST /items", direction: "response", line: lineAt(source, 'app.post("/items"'), groups: [{ ...reqGroup("{ ok: boolean }"), shown: 1, lead: "", more: "", tail: "" }], values: [{ file: REQ, span: spanOf(source, "{ ok: true }") }] },
    ] as unknown as ContractRow[];
  };
const withZod = (root: string): void => {
  fs.cpSync(path.join(SIDECAR, "node_modules", "zod"), path.join(root, "node_modules", "zod"), { recursive: true, dereference: true });
};
const reqRig = (t: Parameters<typeof rig>[0], groups: Array<Record<string, unknown>> = [reqGroup(CALLER)], source: string = REQ_SOURCE): Promise<Rig> =>
  rig(t, reqRows(groups), withZod, undefined, undefined, { [REQ]: source });
const withSchema = (text: string, schema: string): string => text.replace(SCHEMA, schema);

test("carrick#5284: a route's body schema arms its callers' request check; the placed file marks it; a binding name is not wrapped", { timeout: 300_000 }, async (t) => {
  const r = await reqRig(t);
  const placed = r.placed();
  // (a) the schema route arms, as a request; (g) the binding-name row says why, and its neighbour in the same file still arms.
  assert.deepEqual(placed.armed.map((a) => `${a.label}:${a.direction ?? "response"}`).sort(), ["POST /items:request", "POST /items:response"]);
  assert.deepEqual(placed.unarmed.map((u) => `${u.label}:${u.direction}:${u.reason}`), ["POST /notes:request:value_not_an_expression"]);
  // (h) the response row of the same route keeps its key and its entry, and a reply edit gives today's line.
  const response = placed.armed.find((a) => a.direction === undefined)!;
  assert.deepEqual(Object.keys(response).sort(), ["file", "group", "label", "position", "protocol"]);
  const original = r.text(REQ);
  const answer = await r.edit(REQ, original.replace("{ ok: true }", "{ ok: 1 }"));
  assert.equal(answer.lines.length, 1, JSON.stringify(answer.lines));
  const line = answer.lines[0]!;
  assert.deepEqual(Object.keys(line).filter((k) => ["direction", "side", "reads", "narrowed"].includes(k)), [], "no request-side field on a response line");
  assert.equal(line.label, "POST /items");
  assert.equal(line.expected, "{ ok: boolean }");
  assert.match(line.row_key, /^contract::shop::src\/request-schemas\.ts::producer::POST \/items::0$/, "the response key is today's");
  assert.equal(line.line, lineAt(original.replace("{ ok: true }", "{ ok: 1 }"), "{ ok: 1 }"));
  assert.deepEqual((await r.edit(REQ, original)).lines, []);
  // The two rows of one route keep their own places: the request row (the schema) still speaks after the reply was edited.
  const required = await r.edit(REQ, withSchema(original, "z.object({ a: z.string(), m: z.string() })"));
  assert.deepEqual(required.lines.map((l) => l.direction ?? "response"), ["request"], JSON.stringify(required.lines));
  assert.match(heldDetail(required.lines[0]!) ?? required.lines[0]!.message, /^'m' is missing\. The caller sends /);
});

test("carrick#5284: a field the route starts requiring is one line in the caller's voice; harmless schema edits are none", { timeout: 300_000 }, async (t) => {
  const r = await reqRig(t);
  const original = r.text(REQ);
  // (b) a required field the callers do not send.
  const broken = await r.edit(REQ, withSchema(original, "z.object({ a: z.string(), n: z.number().optional(), m: z.string() })"));
  assert.equal(broken.lines.length, 1, JSON.stringify(broken.lines));
  const line = broken.lines[0]!;
  assert.equal(line.direction, "request");
  assert.equal(line.label, "POST /items");
  assert.equal(line.expected, CALLER);
  const said = heldDetail(line);
  assert.ok(said !== null && said.startsWith("'m' is missing. The caller sends "), String(said));
  assert.match(said!, /; this code expects /);
  assert.ok(!MACHINERY.test(said!), said!);
  assert.equal("cause" in line, false);
  assert.deepEqual((await r.edit(REQ, original)).lines, [], "reverted");
  // (c) edits the callers do not feel.
  const harmless = [
    "z.object({ a: z.string(), n: z.number().optional(), m: z.string().optional() })",
    'z.object({ a: z.string(), n: z.number().optional(), m: z.string().default("x") })',
    "z.object({ n: z.number().optional(), a: z.string() })",
    "z.object({ a: z.string().refine(() => true), n: z.number().optional() })",
    `${SCHEMA}.partial()`,
  ];
  for (const schema of harmless) {
    assert.deepEqual((await r.edit(REQ, withSchema(original, schema))).lines, [], schema);
    assert.deepEqual((await r.edit(REQ, original)).lines, [], `${schema}: reverted`);
  }
  assert.deepEqual((await r.edit(REQ, `// a note above the schema\n${original}`)).lines, [], "a comment");
});

test("carrick#5284: an empty schema and a schema sharing no name with the caller state nothing", { timeout: 300_000 }, async (t) => {
  const r = await reqRig(t);
  const original = r.text(REQ);
  // (d) removing every field: the route reads `{}`, never `Record<string, never>` (NoKeys).
  assert.deepEqual((await r.edit(REQ, withSchema(original, "z.object({})"))).lines, [], "an empty object reads {}");
  assert.deepEqual((await r.edit(REQ, original)).lines, []);
  // The only field renamed to an optional one: a stripping schema ignores names it does not read (NotWeakR).
  assert.deepEqual((await r.edit(REQ, withSchema(original, "z.object({ c: z.string().optional() })"))).lines, [], "a renamed optional field is not a break");
  assert.deepEqual((await r.edit(REQ, original)).lines, []);
});

test("carrick#5284: the stated type is the caller's unwidened one", { timeout: 300_000 }, async (t) => {
  const narrowed = withSchema(REQ_SOURCE, "z.object({ a: z.enum([\"x\", \"y\"]), n: z.number().optional() })");
  // (e) the caller writes the literal "x": its unwidened type is accepted.
  const unwidened = await reqRig(t, [reqGroup(CALLER, '{ a: "x"; n?: number; }')]);
  assert.deepEqual((await unwidened.edit(REQ, narrowed)).lines, []);
  // With no unwidened type, the printed `string` is stated, and a narrowing is a line.
  const printed = await reqRig(t);
  const answer = await printed.edit(REQ, narrowed);
  assert.equal(answer.lines.length, 1, JSON.stringify(answer.lines));
  assert.equal(answer.lines[0]!.direction, "request");
});

test("carrick#5284: a fact refresh that changes only the unwidened type does not restate an old difference as this edit's break; one that flips unwidened_unread unarms the check", { timeout: 300_000 }, async (t) => {
  const narrowed = withSchema(REQ_SOURCE, 'z.object({ a: z.enum(["x", "y"]), n: z.number().optional() })');
  const entry = (r: Rig): { armed: boolean; reason?: string } | null => {
    const placed = r.placed();
    const own = (x: { label: string; direction?: string }): boolean => x.label === "POST /items" && x.direction === "request";
    const unarmed = placed.unarmed.find(own);
    return placed.armed.some(own) ? { armed: true } : unarmed === undefined ? null : { armed: false, reason: unarmed.reason };
  };
  // The gate runs after the answer: wait for the placed file to decide the check, so no later edit races it.
  const decided = async (r: Rig, want: (e: ReturnType<typeof entry>) => boolean): Promise<void> => {
    for (let i = 0; i < 40 && !want(entry(r)); i++) await new Promise((resolve) => setTimeout(resolve, 250));
    assert.ok(want(entry(r)), JSON.stringify(r.placed()));
  };
  const r = await rig(t, reqRows([reqGroup(CALLER, '{ a: "x"; n?: number; }')]), withZod, undefined, undefined, { [REQ]: narrowed });
  assert.equal(entry(r)?.armed, true);
  const original = r.text(REQ);
  assert.deepEqual((await r.edit(REQ, "// note\n" + original)).lines, []);
  // The refresh drops the unwidened type: the stated type is now the printed one, which the enum does not accept.
  r.refresh(reqRows([reqGroup(CALLER, null)])(() => original));
  assert.deepEqual((await r.edit(REQ, "// note 2\n" + original)).lines, [], "a comment-only edit states no old difference");
  await decided(r, (e) => e !== null);
  assert.deepEqual((await r.edit(REQ, "// note 3\n" + original)).lines, [], "nor does the next one, now that the check is decided on this type");
  // A refresh that says the callers' literals were not read unarms the check.
  r.refresh(reqRows([{ ...reqGroup(CALLER, '{ a: "x"; n?: number; }'), unwidened_unread: true }])(() => original));
  assert.deepEqual((await r.edit(REQ, "// note 4\n" + original)).lines, []);
  await decided(r, (e) => e?.armed === false);
  assert.equal(entry(r)?.reason, "unwidened_unread");
  assert.deepEqual((await r.edit(REQ, withSchema("// note 5\n" + original, "z.object({ a: z.string(), m: z.string() })"))).lines.filter((l) => l.direction === "request"), [], "an unarmed check never speaks");
});

test("carrick#5284: a caller group that sends a form body or nothing is unarmed (twin_passes), alone or beside a group that reads the schema; the group that reads it still speaks", { timeout: 300_000 }, async (t) => {
  const reasons = (r: Rig, group: number): string[] => r.placed().unarmed.filter((u: { label: string; direction?: string; group?: number }) => u.label === "POST /items" && u.direction === "request" && u.group === group).map((u) => u.reason);
  const armedGroups = (r: Rig): Array<number | undefined> => r.placed().armed.filter((a) => a.label === "POST /items" && a.direction === "request").map((a) => a.group);
  for (const sent of ["FormData", "undefined"]) {
    const lone = await reqRig(t, [reqGroup(sent)]);
    assert.deepEqual([armedGroups(lone), reasons(lone, 0)], [[], ["twin_passes"]], `${sent} alone`);
    // The sibling reads the schema; the group of the form body is the outer check, whichever side it is listed on.
    for (const groups of [[reqGroup(CALLER), reqGroup(sent)], [reqGroup(sent), reqGroup(CALLER)]]) {
      const beside = await reqRig(t, groups);
      const form = groups.findIndex((g) => g["type"] === sent);
      assert.deepEqual(armedGroups(beside), [1 - form], `${sent} beside a schema group: only the schema group is armed`);
      assert.deepEqual(reasons(beside, form), ["twin_passes"], `${sent} beside a schema group`);
      const answer = await beside.edit(REQ, withSchema(beside.text(REQ), "z.object({ a: z.string(), m: z.string() })"));
      assert.deepEqual(answer.lines.map((l) => l.group), [1 - form], `${sent}: one line, for the group that reads the schema`);
    }
  }
});

test("carrick#5284: two caller groups are two checks; a field made required is a line for the group that does not send it only", { timeout: 300_000 }, async (t) => {
  // (f)
  const r = await reqRig(t, [reqGroup("{ a: string; n: number; }"), reqGroup("{ a: string; }")]);
  assert.deepEqual(r.placed().armed.filter((a) => a.label === "POST /items" && a.direction === "request").map((a) => a.group), [0, 1]);
  const answer = await r.edit(REQ, withSchema(r.text(REQ), "z.object({ a: z.string(), n: z.number() })"));
  assert.equal(answer.lines.length, 1, JSON.stringify(answer.lines));
  assert.equal(answer.lines[0]!.group, 1);
  assert.equal(answer.lines[0]!.expected, "{ a: string; }");
});

test("carrick#5284: the same checks on zod 3 (its input type is read from `_input`)", { timeout: 300_000 }, async (t) => {
  const r = await reqRig(t, undefined, REQ_SOURCE.replace('"zod/v4"', '"zod"'));
  assert.deepEqual(r.placed().armed.map((a) => `${a.label}:${a.direction ?? "response"}`).sort(), ["POST /items:request", "POST /items:response"]);
  const original = r.text(REQ);
  assert.deepEqual((await r.edit(REQ, withSchema(original, "z.object({ a: z.string(), n: z.number().optional(), m: z.string().optional() })"))).lines, []);
  const answer = await r.edit(REQ, withSchema(original, "z.object({ a: z.string(), n: z.number().optional(), m: z.string() })"));
  assert.equal(answer.lines.length, 1, JSON.stringify(answer.lines));
  assert.match(heldDetail(answer.lines[0]!) ?? "", /^'m' is missing\. The caller sends /);
});

test("carrick#5284: a request line reaches the editor's diagnostic through the same earlyResult", { timeout: 300_000 }, async (t) => {
  const r = await reqRig(t);
  const answer = await r.edit(REQ, withSchema(r.text(REQ), "z.object({ a: z.string(), m: z.string() })"), true);
  assert.equal(answer.lines.length, 1, JSON.stringify(answer.lines));
  const byFile = breakDiagnostics(answer.lines, { root: r.root });
  const rows = byFile.get(r.file(REQ)) ?? [];
  assert.equal(rows.length, 1, JSON.stringify([...byFile]));
  assert.match(rows[0]!.message, /POST \/items/);
  assert.match(rows[0]!.message, /'m' is missing\. The caller sends /);
});
