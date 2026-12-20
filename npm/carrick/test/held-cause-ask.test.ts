// The cause lookup runs for every edit ask that has a broken check, a hook's or an editor's (carrick#5246; carrick#5281
// lifted the editor-only gate G19), through the real daemon and the real runtime over a fake compiler (as
// `held-editor-ask.test.ts` does). The answer carries the line that caused the break, mapped onto the real file and the
// plain text; an answer with no break makes no lookup and no extra `set`.
// Every name is invented: service `orders`, route `GET /a`.

import test, { after } from "node:test";
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import ts from "typescript";
import { HeldDaemon } from "../src/held/daemon.ts";
import type { HeldLine, ServiceInit } from "../src/held/daemon.ts";
import type { Diag, Engine, Place } from "../src/held/engine.ts";
import { createRuntime } from "../src/held/runtime.ts";
import { causesOf, MAX_LOOKUPS, type Plan } from "../src/held/cause.ts";
import { buildFacts, factsPath } from "../src/facts/store.ts";
import { lend, startParser } from "./held-parser-rig.ts";

const parserRig = startParser();
after(() => parserRig.close());

const ON = { CARRICK_COMPILER_LINES: "1", CARRICK_CONTRACT_LINES: "1" };
const REPO = "shop";
const SERVICE = "orders";
const A = "src/a.ts";
const A_TEXT = "const flag = 1;\nexport const a = () => ({ ok: true });\n";
const BROKEN_A = A_TEXT.replace("ok: true", "ok: true /*BROKEN*/");

const FAKE_ENGINE = `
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
    own_files: ${JSON.stringify([A])}, native_tsc: "/bin/true",
    wire: ["type __carrick_Wire<S, E> = S;"], tolerances: { unwidened_alias_suffix: "", declarations: ["type __carrick_IsVoid<E> = false;"] },
    options: { service: fit, judge: fit },
  }));
}
`;

const POST = ", (o) => o)";
const MESSAGE = (k: string): string => `Type '{ ok: string; }' is not assignable to type 'O${k}'.\n  Types of property 'ok' are incompatible.\n    Type 'string' is not assignable to type 'boolean'.`;

/** A twin speaks at the check's start; a value holding `BROKEN` speaks there too, naming the field `ok`. `locate` answers where `ok` is in the text it holds. */
class FakeCompiler implements Engine {
  readonly texts = new Map<string, string>();
  readonly asked: Array<{ file: string; kind: string }> = [];
  /** Every text handed to the engine, in order. */
  readonly sets: Array<{ file: string; text: string }> = [];
  /** When set, a lookup never answers. */
  hang = false;
  /** When set, a lookup answers after this long. */
  delayMs = 0;
  /** Where the answer to a lookup points: the text's own `ok` unless a test points it elsewhere. */
  target: (file: string, text: string) => Place[] = (file, text) => {
    const at = text.indexOf("ok:");
    const sf = ts.createSourceFile("x.ts", text, ts.ScriptTarget.Latest, false);
    const [start, end] = [sf.getLineAndCharacterOfPosition(at), sf.getLineAndCharacterOfPosition(at + 2)];
    return [{ file, range: { start, end } }];
  };
  set(file: string, text: string): void {
    this.texts.set(file, text);
    this.sets.push({ file, text });
  }
  async locate(file: string, _position: { line: number; character: number }, kind: "definition" | "typeDefinition"): Promise<Place[]> {
    this.asked.push({ file, kind });
    if (this.hang) return new Promise<Place[]>(() => undefined);
    if (this.delayMs > 0) await new Promise((r) => setTimeout(r, this.delayMs));
    return this.target(file, this.texts.get(file) ?? "");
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
        if (new RegExp(`type O${k} = .*__carrick_never`).test(text)) diags.push({ range: at(m.index), code: 2322, message: `Type '{}' is not assignable to type 'O${k}'.` });
        else if (/BROKEN/.test(value)) diags.push({ range: at(m.index), code: 2322, message: MESSAGE(k) });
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

async function rig(t: { after: (fn: () => void | Promise<void>) => void }) {
  const dir = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), "held-cause-ask-")));
  t.after(() => fs.rmSync(dir, { recursive: true, force: true }));
  const root = path.join(dir, "ws");
  const home = path.join(dir, "home");
  fs.mkdirSync(path.join(root, "src"), { recursive: true });
  fs.writeFileSync(path.join(root, A), A_TEXT);
  git(root, "init", "-q");
  git(root, "add", "-A");
  git(root, "commit", "-q", "-m", "index");
  const commit = git(root, "rev-parse", "HEAD");
  fs.mkdirSync(path.join(root, ".carrick", "hosted"), { recursive: true });
  fs.writeFileSync(path.join(root, ".carrick", "hosted", "snapshot.json"), JSON.stringify({ resolution: { repos: [{ project_slug: "shop" }] } }));
  const header = { schema: 1, writer: 12, project_id: "p", project_slug: "shop", digest: "d", built_at: "2026-01-01T00:00:00Z", repos: [{ repo: REPO, service: SERVICE, commit }] };
  const start = A_TEXT.indexOf("{ ok: true }");
  const place: Wire = { service: "web", repo: REPO, file: "web/a.ts", line: 4, loc: "web/a.ts:4", alias: "A", infer_kind: "call_result", span: null, symbol: null, home: null };
  const group: Wire = { type: "{ ok: boolean }", symbol: null, home: null, places: [place], total: 1, shown: 1, lead: "", more: "", tail: "", shortened: false };
  const row: Wire = {
    k: "contract", side: "producer", protocol: "http", label: "GET /a", direction: "response", repo: REPO, service: SERVICE, file: A, line: 2, name: null, site: null,
    locator: "registration", untyped: [], groups: [group], total: 1, values: [{ file: A, span: [start, start + "{ ok: true }".length] }],
  };
  await buildFacts([header, row].map((l) => JSON.stringify(l)).join("\n") + "\n", factsPath(root), [{ repo: REPO, path: root }], new Date().toISOString());
  const entry = path.join(dir, "engine.mjs");
  fs.writeFileSync(entry, FAKE_ENGINE);
  const compiler = lend(new FakeCompiler(), parserRig);
  const init: ServiceInit = { repo: REPO, service: SERVICE, repo_path: root, sidecar_root: root, tsconfig: null, scan_root: root };
  const env = { ...process.env, ...ON };
  const runtime = createRuntime({ root, home, entry, env, makeEngine: () => compiler });
  const daemon = new HeldDaemon({ root, home, env, totalmem: () => 64 * 1024 ** 3, programs: async () => [init], runtime });
  t.after(() => daemon.close());
  for (let i = 0; i < 200; i += 1) {
    if ((await daemon.handle({ session: "warm", files: [path.join(root, A)], kind: "read" })).state === "ready") break;
    await new Promise((r) => setTimeout(r, 20));
  }
  let n = 0;
  const ask = async (guest: boolean, text: string, waitMs?: number): Promise<HeldLine[]> => {
    const file = path.join(root, A);
    fs.writeFileSync(file, text);
    const later = new Date(Date.now() + 5000 * ++n);
    fs.utimesSync(file, later, later);
    const answer = await daemon.handle({ session: guest ? "editor-1" : "agent", files: [file], kind: "edit", edited_at: Date.now(), ...(waitMs === undefined ? {} : { wait_ms: waitMs }), ...(guest ? { guest: true as const } : {}) });
    assert.equal(answer.state, "ready");
    return answer.lines;
  };
  return { root, compiler, guest: (text: string) => ask(true, text), hook: (text: string, waitMs?: number) => ask(false, text, waitMs), real: path.join(root, A) };
}

test("a guest's answer carries the line that caused the break, on the real file and the plain text; the clean text goes back", async (t) => {
  const r = await rig(t);
  const [line] = await r.guest(BROKEN_A);
  assert.equal(line?.label, "GET /a");
  const column = BROKEN_A.split("\n")[1]!.indexOf("ok:");
  assert.deepEqual(line?.cause, { path: r.real, line: 2, start: column, end: column + 2, field: "ok", kind: "field" });
  assert.deepEqual(r.compiler.asked.map((a) => a.kind), ["definition"]);
  const held = [...r.compiler.texts].find(([file]) => file.endsWith(A))![1];
  assert.equal(held.includes("(v) =>"), false, "the probe text is gone: the clean text is back in the engine");
});

test("a location in the vendored program or outside the shadow is no cause", async (t) => {
  const r = await rig(t);
  r.compiler.target = (file) => [{ file: file.replace(`${path.sep}w${path.sep}`, `${path.sep}v${path.sep}`), range: { start: { line: 0, character: 0 }, end: { line: 0, character: 2 } } }];
  const [line] = await r.guest(BROKEN_A);
  assert.equal(line?.label, "GET /a", "the break is still stated");
  assert.equal(line?.cause, undefined);
  r.compiler.target = () => [{ file: "/usr/lib/typescript/lib.es5.d.ts", range: { start: { line: 0, character: 0 }, end: { line: 0, character: 2 } } }];
  assert.equal((await r.guest(BROKEN_A.replace("/*BROKEN*/", "/*BROKEN2*/")))[0]?.cause, undefined);
});

test("a location inside the text a check added is no cause", async (t) => {
  const r = await rig(t);
  r.compiler.target = (file, text) => {
    const at = text.indexOf("__C.send");
    return [{ file, range: { start: { line: 1, character: text.split("\n")[1]!.indexOf("__C.send") }, end: { line: 1, character: text.split("\n")[1]!.indexOf("__C.send") + 2 } } }].filter(() => at >= 0);
  };
  assert.equal((await r.guest(BROKEN_A))[0]?.cause, undefined);
});

test("carrick#5281: a hook's (non-guest) breaking ask carries the cause, as a guest's does", async (t) => {
  const r = await rig(t);
  const [line] = await r.hook(BROKEN_A);
  assert.equal(line?.label, "GET /a");
  const column = BROKEN_A.split("\n")[1]!.indexOf("ok:");
  assert.deepEqual(line?.cause, { path: r.real, line: 2, start: column, end: column + 2, field: "ok", kind: "field" });
  assert.deepEqual(r.compiler.asked.map((a) => a.kind), ["definition"]);
});

test("carrick#5281: a clean edit answer makes no lookup and no probe set; a breaking one makes lookups", async (t) => {
  const r = await rig(t);
  const probed = () => r.compiler.sets.filter((s) => s.text.includes("(v) =>")).length;
  assert.deepEqual(await r.hook(A_TEXT + "// clean\n"), []);
  assert.equal(r.compiler.asked.length, 0, "no break, so no lookup");
  assert.equal(probed(), 0, "no break, so no probe text set on the engine");
  const setsClean = r.compiler.sets.length;
  await r.hook(BROKEN_A);
  assert.ok(r.compiler.asked.length >= 1, "a break makes at least one lookup");
  assert.ok(probed() >= 1, "the probe text is set for the lookup");
  assert.ok(r.compiler.sets.length > setsClean);
});

test("carrick#5281: a hook's ask that outlasts the 250 ms budget gives no cause and does not hang the answer", async (t) => {
  const r = await rig(t);
  r.compiler.hang = true;
  const began = Date.now();
  const [line] = await r.hook(BROKEN_A);
  assert.equal(line?.label, "GET /a", "the break is still stated");
  assert.equal(line?.cause, undefined);
  assert.ok(Date.now() - began < 3_000, "gave up near the budget");
});

test("carrick#5281: a lookup never outlasts the asker's wait: a slow one gives no cause, the break is still stated", async (t) => {
  const r = await rig(t);
  // 150 ms is inside the 250 ms budget, and past what a 120 ms wait leaves.
  r.compiler.delayMs = 150;
  const [line] = await r.hook(BROKEN_A, 120);
  assert.equal(line?.label, "GET /a", "the break is still stated");
  assert.equal(line?.cause, undefined, "the lookup was cut at the asker's wait");
  const [unbounded] = await r.hook(BROKEN_A + "// again\n");
  assert.notEqual(unbounded?.cause, undefined, "an ask that states no wait keeps the whole budget");
});

test("carrick#5281: an ask with no wait left makes no lookup and sets no probe text", async (t) => {
  const r = await rig(t);
  const [line] = await r.hook(BROKEN_A, 1);
  assert.equal(line?.label, "GET /a", "the break is still stated");
  assert.equal(line?.cause, undefined);
  assert.equal(r.compiler.asked.length, 0, "no lookup");
  assert.equal(r.compiler.sets.filter((s) => s.text.includes("(v) =>")).length, 0, "no probe text");
});

test("carrick#5281: the lookup cap of 10 holds", async () => {
  const plans = new Map<string, Plan>();
  const probes = new Map<string, number>();
  for (let i = 0; i < 25; i += 1) {
    plans.set(`k${i}`, { expr: "v.ok", parts: ["ok"], field: "ok", missing: false } as unknown as Plan);
    probes.set(`k${i}`, i);
  }
  let asked = 0;
  await causesOf({ locate: async () => (asked += 1, []), file: "x.ts", probe: { probes } as never, positionAt: () => ({ line: 0, character: 0 }), spot: () => null, deadline: Date.now() + 5_000 }, plans);
  assert.equal(asked, MAX_LOOKUPS);
});

test("an engine without a lookup states no cause and does not fail the answer", async (t) => {
  const r = await rig(t);
  (r.compiler as { locate?: unknown }).locate = undefined;
  const [line] = await r.guest(BROKEN_A);
  assert.equal(line?.label, "GET /a");
  assert.equal(line?.cause, undefined);
});

test("carrick#5242: a guest's ask on a re-anchored breaking value still carries its cause", async (t) => {
  const r = await rig(t);
  // The edit crosses the value's end (an `as` added after it): its holder, the arrow function, re-anchors it.
  const crossed = A_TEXT.replace("({ ok: true })", "({ ok: true } /*BROKEN*/ as { ok: boolean })");
  const [line] = await r.guest(crossed);
  assert.equal(line?.label, "GET /a", "the re-anchored value is checked at this answer");
  const column = crossed.split("\n")[1]!.indexOf("ok:");
  assert.deepEqual(line?.cause, { path: r.real, line: 2, start: column, end: column + 2, field: "ok", kind: "field" });
  assert.deepEqual(r.compiler.asked.map((a) => a.kind), ["definition"]);
});
