// carrick#5242 / carrick#5234: an armed check keeps its place and its verdict when an edit rewrites the value a route
// sends. The real runtime over a fake compiler engine (a script speaking the engine's stdio protocol) and a fake held
// compiler that answers from the overlay text, so no TypeScript 7 is needed. Every name is invented: service `orders`,
// routes `GET /order`, `GET /item`, `GET /second`, `GET /old`.

import test, { after } from "node:test";
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import ts from "typescript";
import type { HeldLine, ServiceInit } from "../src/held/daemon.ts";
import type { Diag, Engine } from "../src/held/engine.ts";
import { placedPath } from "../src/held/paths.ts";
import { anchorParses } from "../src/held/anchor.ts";
import { lend, startParser } from "./held-parser-rig.ts";

const parserRig = startParser();
after(() => parserRig.close());
import { createRuntime } from "../src/held/runtime.ts";
import { buildFacts, factsPath } from "../src/facts/store.ts";

const REPO = "shop";
const SERVICE = "orders";
const A = "src/a.ts";
const B = "src/b.ts";
const C = "src/c.ts";
const D = "src/d.ts";

const A_TEXT = [
  "declare const res: { json(body?: any): unknown };",
  "declare const order: { id: string };",
  "",
  "export function readOrder(): unknown {",
  "  const built = { id: order.id };",
  "  res.json(built);",
  "}",
  "",
  "export function readItem(): unknown {",
  "  res.json({ ok: true });",
  "}",
  "",
].join("\n");
/** Two handlers that send the same line: each builds its own value. */
const C_TEXT = [
  "declare const res: { json(body?: any): unknown };",
  "",
  "export function first(): unknown {",
  "  const built = { id: 1 };",
  "  res.json(built);",
  "}",
  "",
  "export function second(): unknown {",
  "  const built = { id: 2 };",
  "  res.json(built);",
  "}",
  "",
].join("\n");
/** A route whose value already breaks at the index commit: its clean check fails at the gate. */
/** One route stated by two consumers: its first group passes at the gate, its second never does (it states a type no value fits). */
const D_TEXT = "declare const res: { json(body?: any): unknown };\nexport function both(): unknown {\n  res.json({ both: 1 });\n}\n";
const B_TEXT = "declare const res: { json(body?: any): unknown };\nexport function old(): unknown {\n  res.json({ BROKEN_AT_INDEX: true });\n}\n";

const FAKE_ENGINE = (own: string[]): string => `
import fs from "node:fs";
import path from "node:path";
const lines = fs.readFileSync(0, "utf8").split("\\n").filter(Boolean).map((l) => JSON.parse(l));
for (const r of lines) {
  if (r.action === "init") { console.log(JSON.stringify({ request_id: r.request_id, status: "ready" })); continue; }
  if (r.action !== "write_shadow") continue;
  fs.mkdirSync(path.join(r.out_dir, "w"), { recursive: true });
  fs.writeFileSync(path.join(r.out_dir, "w", "tsconfig.json"), "{}");
  const fit = { strictNullChecks: true, strictFunctionTypes: true, exactOptionalPropertyTypes: false };
  console.log(JSON.stringify({
    request_id: r.request_id, status: "success", tsconfig: path.join(r.out_dir, "w", "tsconfig.json"),
    own_files: ${JSON.stringify(own)}, native_tsc: "/bin/true",
    wire: ["type __carrick_Wire<S, E> = S;"], tolerances: { unwidened_alias_suffix: "", declarations: ["type __carrick_IsVoid<E> = false;"] },
    options: { service: fit, judge: fit },
  }));
}
`;

const POST = ", (o) => o)";

/**
 * A fake held compiler. A twin (its alias intersected with `__carrick_never`) speaks at the check's start. A value breaks
 * when it, or the initialiser of a `const` it names, holds `BROKEN`: the diagnostic names the check's alias, at its start.
 */
class FakeCompiler implements Engine {
  readonly texts = new Map<string, string>();
  /** The files the service closed because they were deleted (carrick#5745), in order. */
  readonly closed: string[] = [];
  set(file: string, text: string): void {
    this.texts.set(file, text);
  }
  closeDocument(file: string): void {
    this.closed.push(file);
    this.texts.delete(file);
  }
  async pull(files: string[]): Promise<Map<string, Diag[]>> {
    const out = new Map<string, Diag[]>();
    for (const file of files) {
      const text = this.texts.get(file) ?? "";
      const sf = ts.createSourceFile("x.ts", text, ts.ScriptTarget.Latest, false);
      const at = (offset: number): Diag["range"] => {
        const p = sf.getLineAndCharacterOfPosition(offset);
        return { start: p, end: p };
      };
      const diags: Diag[] = [];
      for (const m of text.matchAll(/__C\.send(\d+_\d+)\(/g)) {
        const k = m[1]!;
        const value = text.slice(m.index + m[0].length, text.indexOf(POST, m.index));
        // A name's initialiser is the nearest `const` above the send.
        const init = (id: string): string => [...text.slice(0, m.index).matchAll(new RegExp(`const ${id} = ([^;]*);`, "g"))].pop()?.[1] ?? "";
        const read = [value, ...[...value.matchAll(/[A-Za-z_]\w*/g)].map((id) => init(id[0]))].join(" ");
        const fails = new RegExp(`type O${k} = .*FAILS`).test(text);
        if (new RegExp(`type O${k} = .*__carrick_never`).test(text)) diags.push({ range: at(m.index), code: 2322, message: `Type '{}' is not assignable to type 'O${k}'.` });
        else if (fails || /BROKEN/.test(read)) diags.push({ range: at(m.index), code: 2322, message: `Type '{ BROKEN: boolean; }' is not assignable to type 'O${k}'.` });
      }
      out.set(file, diags);
    }
    return out;
  }
  rss(): number | null {
    return 1;
  }
  async close(): Promise<void> {}
}

const git = (cwd: string, ...args: string[]): string =>
  execFileSync("git", ["-c", "user.name=t", "-c", "user.email=t@example.test", "-c", "commit.gpgsign=false", ...args], { cwd, encoding: "utf8" }).trim();

type Wire = Record<string, unknown>;
type Site = { label: string; file: string; text: string; /** The text round the value, and the value inside it. */ around: string; value: string; nth?: number; /** The type each group states; one group by default. */ types?: string[] };

/** The `[start, end)` of `site.value` inside the `nth` occurrence of `site.around`. */
function spanOf(site: Site): [number, number] {
  let at = -1;
  for (let i = 0; i <= (site.nth ?? 0); i += 1) at = site.text.indexOf(site.around, at + 1);
  assert.ok(at >= 0, site.around);
  const start = at + site.around.indexOf(site.value);
  return [start, start + site.value.length];
}

const route = (site: Site, values = true): Wire => ({
  k: "contract", side: "producer", protocol: "http", label: site.label, direction: "response", repo: REPO, service: SERVICE, file: site.file, line: 1, name: null, site: null,
  locator: "registration", untyped: [],
  groups: (site.types ?? ["{ ok: boolean }"]).map((type, g) => ({ type, symbol: null, home: null, places: [{ service: "web", repo: REPO, file: `web/g${g}.ts`, line: 4, loc: `web/g${g}.ts:4`, alias: "A", infer_kind: "call_result", span: null, symbol: null, home: null }], total: 1, shown: 1, lead: "", more: "", tail: "", shortened: false })),
  total: 1, ...(values ? { values: [{ file: site.file, span: spanOf(site) }] } : {}),
});

const ORDER: Site = { label: "GET /order", file: A, text: A_TEXT, around: "res.json(built)", value: "built" };
const ITEM: Site = { label: "GET /item", file: A, text: A_TEXT, around: "res.json({ ok: true })", value: "{ ok: true }" };
const OLD: Site = { label: "GET /old", file: B, text: B_TEXT, around: "res.json({ BROKEN_AT_INDEX: true })", value: "{ BROKEN_AT_INDEX: true }" };
const BOTH: Site = { label: "GET /both", file: D, text: D_TEXT, around: "res.json({ both: 1 })", value: "{ both: 1 }", types: ["{ ok: boolean }", "{ FAILS: boolean }"] };
const E = "src/e.ts";
const E_TEXT = "declare function loadOrder(id: string): { id: string };\nexport const readOrder = (args: { id: string }) => loadOrder(args.id);\n";
const ARROW: Site = { label: "GET /arrow", file: E, text: E_TEXT, around: "=> loadOrder(args.id)", value: "loadOrder(args.id)" };
const FIRST: Site = { label: "GET /first", file: C, text: C_TEXT, around: "res.json(built)", value: "built", nth: 0 };
const SECOND: Site = { label: "GET /second", file: C, text: C_TEXT, around: "res.json(built)", value: "built", nth: 1 };

type Answer = { lines: HeldLine[]; after: () => Promise<unknown> };
type Rig = {
  root: string;
  compiler: FakeCompiler;
  /** An edit answer, before its after-answer work runs. */
  ask: (rel: string, text: string) => Promise<Answer>;
  /** An edit answer with its after-answer work done: the lines. */
  edit: (rel: string, text: string) => Promise<HeldLine[]>;
  /** The file deleted from the working tree, then one answer that names it. */
  drop: (rel: string) => Promise<void>;
  placed: () => { armed: Wire[]; unarmed: Wire[] };
  /** The fact file written again with one more row, so its stamp changes. */
  refreshFacts: () => Promise<void>;
  shadow: (rel: string) => string;
};

type Options = { files?: Record<string, string>; sites?: Site[]; /** Texts written to the working tree after the index commit, before the engine starts. */ work?: Record<string, string> };

async function rig(t: { after: (fn: () => void | Promise<void>) => void }, options: Options = {}): Promise<Rig> {
  const files = options.files ?? { [A]: A_TEXT, [B]: B_TEXT, [C]: C_TEXT, [D]: D_TEXT };
  const sites = options.sites ?? [ORDER, ITEM, FIRST, SECOND];
  const dir = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), "held-reanchor-")));
  t.after(() => fs.rmSync(dir, { recursive: true, force: true }));
  const root = path.join(dir, "ws");
  const home = path.join(dir, "home");
  fs.mkdirSync(path.join(root, "src"), { recursive: true });
  for (const [rel, text] of Object.entries(files)) fs.writeFileSync(path.join(root, rel), text);
  git(root, "init", "-q");
  git(root, "add", "-A");
  git(root, "commit", "-q", "-m", "index");
  const commit = git(root, "rev-parse", "HEAD");
  fs.mkdirSync(path.join(root, ".carrick", "hosted"), { recursive: true });
  fs.writeFileSync(path.join(root, ".carrick", "hosted", "snapshot.json"), JSON.stringify({ resolution: { repos: [{ project_slug: "shop" }] } }));
  const header = { schema: 1, writer: 12, project_id: "p", project_slug: "shop", digest: "d", built_at: "2026-01-01T00:00:00Z", repos: [{ repo: REPO, service: SERVICE, commit }] };
  const write = async (extra: Wire[]): Promise<void> => {
    await buildFacts([header, ...sites.map((s) => route(s)), ...extra].map((l) => JSON.stringify(l)).join("\n") + "\n", factsPath(root), [{ repo: REPO, path: root }], new Date().toISOString());
  };
  for (const [rel, text] of Object.entries(options.work ?? {})) fs.writeFileSync(path.join(root, rel), text);
  await write([]);
  const entry = path.join(dir, "engine.mjs");
  fs.writeFileSync(entry, FAKE_ENGINE(Object.keys(files)));
  const compiler = lend(new FakeCompiler(), parserRig);
  const init: ServiceInit = { repo: REPO, service: SERVICE, repo_path: root, sidecar_root: root, tsconfig: null, scan_root: root };
  const runtime = createRuntime({ root, home, entry, env: { ...process.env }, makeEngine: () => compiler });
  const started = await runtime.start(init);
  assert.ok("engine" in started, JSON.stringify(started));
  const service = started.engine;
  t.after(() => service.close());
  let n = 0;
  const ask = async (rel: string, text: string): Promise<Answer> => {
    const file = path.join(root, rel);
    fs.writeFileSync(file, text);
    const later = new Date(Date.now() + 5000 * ++n);
    fs.utimesSync(file, later, later);
    const answer = await service.answer([file], { session: `s${n}`, files: [file], kind: "edit", edited_at: Date.now() });
    return { lines: answer.lines, after: async () => answer.after?.() };
  };
  const edit = async (rel: string, text: string): Promise<HeldLine[]> => {
    const answer = await ask(rel, text);
    await answer.after();
    return answer.lines;
  };
  const drop = async (rel: string): Promise<void> => {
    const file = path.join(root, rel);
    fs.rmSync(file);
    const answer = await service.answer([file], { session: `s${++n}`, files: [file], kind: "edit", edited_at: Date.now() });
    await answer.after?.();
  };
  const placed = (): { armed: Wire[]; unarmed: Wire[] } => JSON.parse(fs.readFileSync(placedPath(root, SERVICE, home), "utf8")) as { armed: Wire[]; unarmed: Wire[] };
  const refreshFacts = async (): Promise<void> => write([{ ...route({ ...ORDER, label: "GET /extra" }, false) }]);
  return { root, compiler, ask, edit, drop, placed, refreshFacts, shadow: (rel) => [...compiler.texts.keys()].find((file) => file.endsWith(rel))! };
}

const labels = (lines: HeldLine[]): string[] => lines.map((l) => l.label);
const armedLabels = (r: Rig): string[] => r.placed().armed.map((e) => `${e["label"]}#${e["position"]}`).sort();
const unarmedOf = (r: Rig): string[] => r.placed().unarmed.map((e) => `${e["label"]}#${e["position"]}:${e["reason"]}`).sort();
const ALL_ARMED = ["GET /first#0", "GET /item#0", "GET /order#0", "GET /second#0"];
/** The checks wrapped into the engine's copy of `rel` now. */
const wrapped = (r: Rig, rel: string): number => (r.compiler.texts.get(r.shadow(rel))!.match(/__C\.send\d+_\d+\(/g) ?? []).length;

const REWRITE = A_TEXT.replace("res.json(built);", "res.json({ ...built });");

// (a)
test("a: an armed check, an edit replaces the value with a breaking one: one line at that answer", async (t) => {
  const r = await rig(t);
  assert.deepEqual(armedLabels(r), ALL_ARMED);
  const lines = await r.edit(A, A_TEXT.replace("res.json(built);", "res.json({ ...built, BROKEN: 1 });"));
  assert.deepEqual(labels(lines), ["GET /order"]);
  assert.deepEqual(armedLabels(r), ALL_ARMED, "still armed in the placed file");
});

// (b)
test("b: the same with a harmless value: no line, and the check is still armed in the placed file", async (t) => {
  const r = await rig(t);
  assert.deepEqual(await r.edit(A, REWRITE), []);
  assert.deepEqual(armedLabels(r), ALL_ARMED);
  assert.deepEqual(r.placed().unarmed, []);
});

// (c)
test("c: carrick#5234: a rewrite (no line), the revert on disk with no ask, then a break of the line that builds the value: one line at the third answer", async (t) => {
  const r = await rig(t);
  assert.deepEqual(await r.edit(A, REWRITE), [], "the rewrite states nothing");
  fs.writeFileSync(path.join(r.root, A), A_TEXT);
  const lines = await r.edit(A, A_TEXT.replace("{ id: order.id }", "{ id: BROKEN }"));
  assert.deepEqual(labels(lines), ["GET /order"]);
  assert.deepEqual(armedLabels(r), ALL_ARMED);
});

// (d)
test("d: a refused edit: no line and value_edited in the placed file; the revert arms the check again at that answer with no regate", async (t) => {
  const r = await rig(t);
  const refused = A_TEXT.replace("res.json(built);", "res.text(BROKEN);");
  assert.deepEqual(await r.edit(A, refused), [], "the callee and the value changed: the value is not re-found, and nothing is stated");
  assert.deepEqual(unarmedOf(r), ["GET /order#0:value_edited"]);
  assert.deepEqual(armedLabels(r), ["GET /first#0", "GET /item#0", "GET /second#0"]);
  // The revert comes back with a break in the line that builds the value: the check speaks at this very answer.
  const answer = await r.ask(A, A_TEXT.replace("{ id: order.id }", "{ id: BROKEN }"));
  assert.equal(wrapped(r, A), 2, "both checks of the file are in the engine's copy at this answer, before any regate ran");
  assert.deepEqual(labels(answer.lines), ["GET /order"]);
  await answer.after();
  assert.deepEqual(armedLabels(r), ALL_ARMED);
  assert.deepEqual(r.placed().unarmed, []);
});

// (e)
test("e: a row whose clean check fails at the gate stays unarmed after a harmless and after a breaking edit", async (t) => {
  const r = await rig(t, { sites: [ORDER, ITEM, OLD] });
  assert.deepEqual(unarmedOf(r).map((s) => s.replace(/:TS\d+$/, "")), ["GET /old#0:clean_check_fails"]);
  assert.deepEqual(await r.edit(B, B_TEXT.replace("old()", "older()")), []);
  assert.match(unarmedOf(r)[0]!, /^GET \/old#0:clean_check_fails/);
  assert.deepEqual(await r.edit(B, B_TEXT.replace("res.json({ BROKEN_AT_INDEX: true })", "res.json({ ...{ BROKEN_AT_INDEX: true }, BROKEN: 1 })")), []);
  assert.match(unarmedOf(r)[0]!, /^GET \/old#0:clean_check_fails/);
});

// (f)
test("f: the fact file changes while a check is lost: it is not placed again from the old index text", async (t) => {
  const r = await rig(t);
  assert.deepEqual(await r.edit(A, A_TEXT.replace("res.json(built);", "res.text(BROKEN);")), []);
  assert.deepEqual(unarmedOf(r), ["GET /order#0:value_edited"]);
  await r.refreshFacts();
  const lines = await r.edit(A, A_TEXT.replace("{ id: order.id }", "{ id: BROKEN }"));
  assert.deepEqual(lines, [], "the spans are new and the cached text is gone: the check stays lost");
  assert.deepEqual(unarmedOf(r), ["GET /extra#null:no_values", "GET /order#0:value_edited"]);
  // The index text was read again for the lost check (carrick#5242 R2, refilled explicitly): the next answer places it, and it keeps speaking.
  const broke = A_TEXT.replace("{ id: order.id }", "{ id: BROKEN }");
  assert.deepEqual(labels(await r.edit(A, `${broke}// one\n`)), ["GET /order"], "placed again from the refilled index text at the second answer");
  assert.deepEqual(labels(await r.edit(A, `${broke}// two\n`)), ["GET /order"], "and again at the third");
});

// (g)
test("g: the same send line in two handlers: rewriting one never moves the other's check", async (t) => {
  const r = await rig(t);
  const first = C_TEXT.replace("  res.json(built);", "  res.json({ ...built });");
  assert.deepEqual(await r.edit(C, first), []);
  assert.deepEqual(armedLabels(r), ALL_ARMED);
  // A break in the second handler's value is the second route's alone.
  const second = first.replace("{ id: 2 }", "{ id: BROKEN }");
  assert.deepEqual(labels(await r.edit(C, second)), ["GET /second"]);
  // And the first's own break is the first route's alone.
  assert.deepEqual(labels(await r.edit(C, first.replace("{ id: 1 }", "{ id: BROKEN }"))), ["GET /first"]);
});

// (h)
test("h: a file with a BOM re-anchors to the right span", async (t) => {
  const bom = `﻿${A_TEXT}`;
  const r = await rig(t, { files: { [A]: bom }, sites: [ORDER, ITEM] });
  assert.deepEqual(armedLabels(r), ["GET /item#0", "GET /order#0"]);
  const lines = await r.edit(A, bom.replace("res.json(built);", "res.json({ ...built, BROKEN: 1 });"));
  assert.deepEqual(labels(lines), ["GET /order"]);
  assert.match(r.compiler.texts.get(r.shadow(A))!, /__C\.send\d+_\d+\(\{ \.\.\.built, BROKEN: 1 \}, \(o\) => o\)/, "the check wraps the new value exactly");
});

// Guards for the two rules the cases above cannot tell apart on their own (a delete-check of either leaves (a) to (h) green).
test("a2: a crossing edit is placed by the edit's own re-anchor when the index text is not held (the fact file changed first)", async (t) => {
  const r = await rig(t);
  await r.refreshFacts();
  const lines = await r.edit(A, A_TEXT.replace("res.json(built);", "res.json({ ...built, BROKEN: 1 });"));
  assert.deepEqual(labels(lines), ["GET /order"]);
});

test("i: a position with one armed group and one that fails its clean check: the armed group keeps its verdict through the other's regate", async (t) => {
  const r = await rig(t, { sites: [BOTH] });
  assert.deepEqual(armedLabels(r), ["GET /both#0"]);
  assert.match(unarmedOf(r)[0]!, /^GET \/both#0:clean_check_fails/);
  // A break is stated at its answer; the unarmed group's regate then judges the broken text, and must not unarm the armed group.
  assert.deepEqual(labels(await r.edit(D, D_TEXT.replace("{ both: 1 }", "{ both: BROKEN }"))), ["GET /both"]);
  assert.deepEqual(labels(await r.edit(D, `${D_TEXT.replace("{ both: 1 }", "{ both: BROKEN }")}// a note\n`)), ["GET /both"], "still stated at the next answer");
  assert.deepEqual(armedLabels(r), ["GET /both#0"]);
});

// carrick#5267 review fixes.
test("j: an arrow's expression body rewritten as a block body states no line, and the check says value_edited (a block is no value)", async (t) => {
  const r = await rig(t, { files: { [A]: A_TEXT, [E]: E_TEXT }, sites: [ARROW, ITEM] });
  assert.deepEqual(armedLabels(r), ["GET /arrow#0", "GET /item#0"]);
  assert.deepEqual(await r.edit(E, E_TEXT.replace("=> loadOrder(args.id);", "=> {\n  return loadOrder(args.id);\n};")), []);
  assert.deepEqual(unarmedOf(r), ["GET /arrow#0:value_edited"]);
  assert.deepEqual(armedLabels(r), ["GET /item#0"]);
});

test("k: the working tree already crosses the value when the engine starts: the gate's own re-anchor arms the check (R3)", async (t) => {
  const r = await rig(t, { work: { [A]: REWRITE } });
  assert.deepEqual(armedLabels(r), ALL_ARMED);
  assert.deepEqual(r.placed().unarmed, []);
});

test("l: a check that stays lost parses the index text once, not at every later answer", async (t) => {
  const r = await rig(t);
  const refused = A_TEXT.replace("res.json(built);", "res.text(BROKEN);");
  const parses = async (text: string): Promise<number> => {
    const before = anchorParses.count;
    await r.edit(A, text);
    return anchorParses.count - before;
  };
  assert.equal(await parses(refused), 4, "the answer that loses the check: both texts of the edit and both of the retry");
  assert.equal(await parses(`${refused}// one\n`), 1, "only the new text: the index text's parse is kept");
  assert.equal(await parses(`${refused}// two\n`), 1);
  assert.deepEqual(unarmedOf(r), ["GET /order#0:value_edited"]);
});

test("m: lost, then the facts refresh, then an answer whose after-answer work never runs: the next answer still places the check from the refilled index text", async (t) => {
  const r = await rig(t);
  assert.deepEqual(await r.edit(A, A_TEXT.replace("res.json(built);", "res.text(BROKEN);")), []);
  await r.refreshFacts();
  const broke = A_TEXT.replace("{ id: order.id }", "{ id: BROKEN }");
  assert.deepEqual((await r.ask(A, broke)).lines, [], "this answer is the first after the refresh: nothing is placed yet");
  assert.deepEqual(labels(await r.edit(A, `${broke}// one\n`)), ["GET /order"]);
});

test("n: carrick#5745: a deleted file is closed in the engine; restoring the same text is an edit again, and the check is armed on it as before", async (t) => {
  const r = await rig(t);
  assert.deepEqual(await r.edit(A, REWRITE), []);
  const before = wrapped(r, A);
  assert.ok(before > 0, "the checks are wrapped into the engine's copy");
  await r.drop(A);
  assert.deepEqual(r.compiler.closed.map((file) => path.basename(file)), ["a.ts"], "closed once, by its shadow path");
  assert.deepEqual([...r.compiler.texts.keys()].filter((file) => file.endsWith(A)), [], "the engine holds no text of it");
  assert.deepEqual(await r.edit(A, REWRITE), [], "the same text, restored: no line");
  assert.equal(wrapped(r, A), before, "the engine is given the file again, with its checks");
  assert.deepEqual(armedLabels(r), ALL_ARMED);
  const lines = await r.edit(A, REWRITE.replace("res.json({ ...built });", "res.json({ ...built, BROKEN: 1 });"));
  assert.deepEqual(labels(lines), ["GET /order"], "and a break after the restore is still one line");
});
