// carrick#4721, the runtime half over a fake compiler (as held-cause-ask.test.ts does): a route whose reply already
// differs from its caller's type is armed on the properties that do not differ; the list of left-out properties is
// fixed at the gate, cleared with the key's state, and emptied once the whole type passes. The fake answers from the
// overlay text: `BAD` is a value of the wrong type, `GOOD` one of the right type, and a check speaks at its callback
// for any property it states whose value is `BAD` (the stated type is read as the runtime writes it).
// Every name is invented: service `orders`, routes `GET /a` and `GET /b`.

import test, { after } from "node:test";
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import ts from "typescript";
import { HeldDaemon } from "../src/held/daemon.ts";
import type { HeldLine, ServiceInit } from "../src/held/daemon.ts";
import { StalePull, type Diag, type Engine, type Place } from "../src/held/engine.ts";
import { placedPath } from "../src/held/paths.ts";
import { createRuntime } from "../src/held/runtime.ts";
import { buildFacts, factsPath } from "../src/facts/store.ts";
import { lend, startParser } from "./held-parser-rig.ts";

const parserRig = startParser();
after(() => parserRig.close());

const ON = { CARRICK_COMPILER_LINES: "1", CARRICK_CONTRACT_LINES: "1" };
const REPO = "shop";
const SERVICE = "orders";
const A = "src/a.ts";
const B = "src/b.ts";
const TYPE = "{ id: string; name: string }";
const text = (value: string): string => `declare const BAD: number;\ndeclare const GOOD: string;\nexport const a = () => (${value});\n`;
const A_AT_GATE = text("{ id: BAD, name: GOOD }");
const B_AT_GATE = A_AT_GATE.replace("const a", "const b");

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
    own_files: ${JSON.stringify([A, B])}, native_tsc: "/bin/true",
    wire: ["type __carrick_Wire<S, E> = S;"], tolerances: { unwidened_alias_suffix: "", declarations: ["type __carrick_IsVoid<E> = false;"] },
    options: { service: fit, judge: fit },
  }));
}
`;

const POST = ", (o) => o)";
/** Where the send opened just before `from` closes, with sends nested inside it skipped. */
function closeOf(body: string, from: number): number {
  let depth = 1;
  for (let at = from; at < body.length; at += 1) {
    if (body.startsWith("__C.send", at)) depth += 1;
    else if (body.startsWith(POST, at) && (depth -= 1) === 0) return at;
  }
  throw new Error("no close");
}
const keysIn = (type: string): string[] => [...type.matchAll(/(\w+)\??:/g)].map((m) => m[1]!);
const message = (k: string, field: string): string => `Type '{ ${field}: number; }' is not assignable to type 'O${k}'.\n  Types of property '${field}' are incompatible.\n    Type 'number' is not assignable to type 'string'.`;

/** One pull as the fake saw it: the files, and whether any held a whole-type check with no narrowing (the widen pass). */
type Pull = { files: string[]; split: boolean; narrowed: boolean; wide: boolean; twin: boolean };

class FakeCompiler implements Engine {
  readonly texts = new Map<string, string>();
  readonly pulls: Pull[] = [];
  /** The field a cause lookup points at. */
  field = "name";
  /** How many pulls of a split text are answered as stale (a StalePull) before the rest are answered. */
  staleSplits = 0;
  set(file: string, body: string): void {
    this.texts.set(file, body);
  }
  async locate(file: string): Promise<Place[]> {
    const body = this.texts.get(file) ?? "";
    const sf = ts.createSourceFile("x.ts", body, ts.ScriptTarget.Latest, false);
    const at = body.indexOf(`${this.field}:`);
    return [{ file, range: { start: sf.getLineAndCharacterOfPosition(at), end: sf.getLineAndCharacterOfPosition(at + this.field.length) } }];
  }
  async pull(files: string[]): Promise<Map<string, Diag[]>> {
    const out = new Map<string, Diag[]>();
    const all = files.map((file) => this.texts.get(file) ?? "");
    if (this.staleSplits > 0 && all.some((t) => t.includes("= (__carrick_Only<("))) {
      this.staleSplits -= 1;
      throw new StalePull("no answer for the text just sent");
    }
    this.pulls.push({
      files,
      split: all.some((t) => t.includes("= (__carrick_Only<(")),
      narrowed: all.some((t) => t.includes("= (__carrick_Omit<(")),
      twin: all.some((t) => t.includes("__carrick_never")),
      wide: all.some((t) => /type O\d+_\d+ = \(\{ id: string; name: string \}\);/.test(t) && !t.includes("__carrick_never")),
    });
    for (const file of files) {
      const body = this.texts.get(file) ?? "";
      const sf = ts.createSourceFile("x.ts", body, ts.ScriptTarget.Latest, false);
      const at = (offset: number): Diag["range"] => {
        const p = sf.getLineAndCharacterOfPosition(offset);
        return { start: p, end: p };
      };
      const diags: Diag[] = [];
      for (const m of body.matchAll(/__C\.send(\d+_\d+)\(/g)) {
        const k = m[1]!;
        const post = closeOf(body, m.index + m[0].length);
        const value = body.slice(m.index + m[0].length, post);
        const stated = new RegExp(`type O${k} = (.*);`).exec(body)![1]!;
        if (stated.includes("__carrick_never")) {
          diags.push({ range: at(m.index), code: 2322, message: `Type '{}' is not assignable to type 'O${k}'.` });
          continue;
        }
        const only = /__carrick_Only<\((.*)\), "(\w+)">/.exec(stated);
        const omit = /__carrick_Omit<\((.*)\), ([^>]*)>/.exec(stated);
        const stating = only ? [only[2]!] : omit ? keysIn(omit[1]!).filter((key) => !omit[2]!.includes(`"${key}"`)) : keysIn(stated);
        const bad = stating.find((key) => new RegExp(`\\b${key}: BAD\\b`).test(value));
        if (bad !== undefined) diags.push({ range: at(post + POST.indexOf("=> o") + 3), code: 2322, message: message(k, bad) });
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

/** The two members of the runtime's service these tests read: the left-out lists, and a full gate. */
type HeldInternals = { dropped: Map<string, string[]>; gate: (onlyNew: boolean) => Promise<void> };

type Wire = Record<string, unknown>;
const sleep = (ms: number): Promise<void> => new Promise((resolve) => setTimeout(resolve, ms));

type Placed = { armed: Array<{ label: string; narrowed?: string[] }>; unarmed: Array<{ label: string; reason: string }> };

async function rig(t: { after: (fn: () => void | Promise<void>) => void }, files: Record<string, string> = { [A]: A_AT_GATE, [B]: B_AT_GATE }) {
  const dir = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), "held-narrow-")));
  t.after(() => fs.rmSync(dir, { recursive: true, force: true }));
  const root = path.join(dir, "ws");
  const home = path.join(dir, "home");
  fs.mkdirSync(path.join(root, "src"), { recursive: true });
  for (const [rel, body] of Object.entries(files)) fs.writeFileSync(path.join(root, rel), body);
  git(root, "init", "-q");
  git(root, "add", "-A");
  git(root, "commit", "-q", "-m", "index");
  const commit = git(root, "rev-parse", "HEAD");
  fs.mkdirSync(path.join(root, ".carrick", "hosted"), { recursive: true });
  fs.writeFileSync(path.join(root, ".carrick", "hosted", "snapshot.json"), JSON.stringify({ resolution: { repos: [{ project_slug: "shop" }] } }));
  const header = { schema: 1, writer: 12, project_id: "p", project_slug: "shop", digest: "d", built_at: "2026-01-01T00:00:00Z", repos: [{ repo: REPO, service: SERVICE, commit }] };
  const place: Wire = { service: "web", repo: REPO, file: "web/a.ts", line: 4, loc: "web/a.ts:4", alias: "A", infer_kind: "call_result", span: null, symbol: null, home: null };
  const rowFor = (rel: string, label: string, type = TYPE): Wire => {
    const found = /\{ id: [^}]* \}/.exec(files[rel]!)!;
    const start = found.index;
    const value = found[0];
    const group: Wire = { type, symbol: null, home: null, places: [place], total: 1, shown: 1, lead: "", more: "", tail: "", shortened: false };
    return {
      k: "contract", side: "producer", protocol: "http", label, direction: "response", repo: REPO, service: SERVICE, file: rel, line: 3, name: null, site: null,
      locator: "registration", untyped: [], groups: [group], total: 1, values: [{ file: rel, span: [start, start + value.length] }],
    };
  };
  const writeFacts = async (rows: Wire[]): Promise<void> => {
    await buildFacts([header, ...rows].map((l) => JSON.stringify(l)).join("\n") + "\n", factsPath(root), [{ repo: REPO, path: root }], new Date().toISOString());
  };
  await writeFacts(Object.keys(files).map((rel, i) => rowFor(rel, i === 0 ? "GET /a" : "GET /b")));
  const entry = path.join(dir, "engine.mjs");
  fs.writeFileSync(entry, FAKE_ENGINE);
  const compiler = lend(new FakeCompiler(), parserRig);
  const init: ServiceInit = { repo: REPO, service: SERVICE, repo_path: root, sidecar_root: root, tsconfig: null, scan_root: root };
  const env = { ...process.env, ...ON };
  const real = createRuntime({ root, home, entry, env, makeEngine: () => compiler });
  let held: HeldInternals | null = null;
  const runtime = {
    ...real,
    start: async (i: ServiceInit, o?: Parameters<typeof real.start>[1]) => {
      const started = await real.start(i, o);
      if ("engine" in started) held = started.engine as unknown as HeldInternals;
      return started;
    },
  };
  const daemon = new HeldDaemon({ root, home, env, totalmem: () => 64 * 1024 ** 3, programs: async () => [init], runtime });
  t.after(() => daemon.close());
  for (let i = 0; i < 200; i += 1) {
    if ((await daemon.handle({ session: "warm", files: [path.join(root, A)], kind: "read" })).state === "ready") break;
    await sleep(20);
  }
  let n = 0;
  const ask = async (rel: string, body: string, guest = false): Promise<HeldLine[]> => {
    const file = path.join(root, rel);
    fs.writeFileSync(file, body);
    const later = new Date(Date.now() + 5000 * ++n);
    fs.utimesSync(file, later, later);
    const answer = await daemon.handle({ session: guest ? "editor-1" : "agent", files: [file], kind: "edit", edited_at: Date.now(), ...(guest ? { guest: true as const } : {}) });
    assert.equal(answer.state, "ready");
    return answer.lines;
  };
  const placed = (): Placed => JSON.parse(fs.readFileSync(placedPath(root, SERVICE, home), "utf8")) as Placed;
  const armedOf = (label: string): { label: string; narrowed?: string[] } | undefined => placed().armed.find((a) => a.label === label);
  /** Wait for the after-answer work of the last ask: the pull count stops moving. */
  const settle = async (): Promise<void> => {
    let seen = -1;
    while (seen !== compiler.pulls.length) {
      seen = compiler.pulls.length;
      await sleep(120);
    }
  };
  return { root, compiler, ask, placed, armedOf, settle, writeFacts, rowFor, daemon, service: (): HeldInternals => held! };
}

test("the gate arms a route that fails clean on some properties, on the others; a break of one of those is one line, the left-out ones are silent", async (t) => {
  const r = await rig(t);
  assert.deepEqual(r.placed().armed.map((a) => `${a.label}:${a.narrowed}`).sort(), ["GET /a:id", "GET /b:id"]);
  assert.deepEqual(r.placed().unarmed, []);
  assert.deepEqual(await r.ask(A, A_AT_GATE.replace("export const a", "// a note\nexport const a")), []);
  assert.deepEqual(await r.ask(A, A_AT_GATE), []);
  // `id` already differed: a second wrong value there is not stated.
  assert.deepEqual(await r.ask(A, A_AT_GATE.replace("id: BAD", "id: BAD /* again */")), []);
  const [line, ...more] = await r.ask(A, A_AT_GATE.replace("name: GOOD", "name: BAD"));
  assert.equal(more.length, 0);
  assert.equal(line?.label, "GET /a");
  assert.deepEqual(line?.narrowed, ["id"]);
  assert.match(line?.message ?? "", /'name'/);
});

test("the cause lookup of a guest's ask works on a narrowed check: the line names where the field is written", async (t) => {
  const r = await rig(t);
  const broken = A_AT_GATE.replace("name: GOOD", "name: BAD");
  const [line] = await r.ask(A, broken, true);
  assert.equal(line?.label, "GET /a");
  assert.deepEqual(line?.narrowed, ["id"]);
  const column = broken.split("\n")[2]!.indexOf("name:");
  assert.deepEqual(line?.cause, { path: path.join(r.root, A), line: 3, start: column, end: column + 4, field: "name", kind: "field" });
  const held = [...r.compiler.texts].find(([file]) => file.endsWith(A))![1];
  assert.equal(held.includes("(v) =>"), false, "the probe text is gone from the engine");
});

test("the widen pass runs only for the files an answer changed, and empties the list of a check whose whole type passes", async (t) => {
  const r = await rig(t);
  await r.settle();
  const before = r.compiler.pulls.filter((p) => p.wide).length;
  // A comment-only edit of A: a widen pull for A alone (B did not change), and the check keeps its list (id still differs).
  await r.ask(A, A_AT_GATE.replace("export const a", "// a note\nexport const a"));
  await r.settle();
  const wide = r.compiler.pulls.filter((p) => p.wide);
  assert.equal(wide.length - before, 1);
  assert.deepEqual(wide.at(-1)!.files.map((f) => path.basename(f)), ["a.ts"]);
  assert.deepEqual(r.armedOf("GET /a")?.narrowed, ["id"]);
  // A read of B changes nothing: no widen pull.
  const count = wide.length;
  await r.daemon.handle({ session: "read", files: [path.join(r.root, B)], kind: "read" });
  await r.settle();
  assert.equal(r.compiler.pulls.filter((p) => p.wide).length, count);
  // Every left-out property fixed: the whole check passes, the list is emptied and the next break of `id` is a line.
  assert.deepEqual(await r.ask(A, A_AT_GATE.replace("id: BAD", "id: GOOD")), []);
  await r.settle();
  assert.equal(r.armedOf("GET /a")?.narrowed, undefined);
  assert.deepEqual(r.armedOf("GET /b")?.narrowed, ["id"], "B was not changed: its list stands");
  const [line] = await r.ask(A, A_AT_GATE);
  assert.equal(line?.label, "GET /a");
  assert.equal(line?.narrowed, undefined);
});

test("a row that fails clean on every property stays unarmed; an edit that leaves some passing re-gates it with the split", async (t) => {
  const allBad = text("{ id: BAD, name: BAD }");
  const r = await rig(t, { [A]: allBad, [B]: B_AT_GATE });
  assert.deepEqual(r.placed().unarmed.map((u) => `${u.label}:${u.reason}`), ["GET /a:clean_check_fails:TS2322"]);
  assert.deepEqual(r.armedOf("GET /a"), undefined);
  await r.settle();
  const splits = (): number => r.compiler.pulls.filter((p) => p.split).length;
  const before = splits();
  assert.deepEqual(await r.ask(A, allBad.replace("export const a", "// a note\nexport const a")), []);
  await r.settle();
  assert.equal(splits() - before, 1, "the regate of the edited text splits it once");
  assert.equal(r.armedOf("GET /a"), undefined, "still no property passes");
  // The same text again (a save with no change) is not split again.
  await r.daemon.handle({ session: "read", files: [path.join(r.root, A)], kind: "read" });
  await r.settle();
  assert.equal(splits() - before, 1);
  assert.deepEqual(await r.ask(A, allBad.replace("name: BAD", "name: GOOD")), []);
  await r.settle();
  assert.deepEqual(r.armedOf("GET /a")?.narrowed, ["id"]);
});

test("the list is cleared when the fact file reloads without the row, and when a full gate unarms the key", async (t) => {
  const r = await rig(t);
  assert.equal(r.service().dropped.size, 2);
  // A full gate on text where every property fails unarms the key and with it the list.
  await r.ask(A, A_AT_GATE.replace("name: GOOD", "name: BAD"));
  await r.service().gate(false);
  assert.deepEqual(r.placed().unarmed.map((u) => u.label), ["GET /a"]);
  assert.equal(r.service().dropped.size, 1, "A's list went with its key; B's stands");
  // The fact file reloads without B's row: its list goes.
  await r.writeFacts([r.rowFor(A, "GET /a")]);
  await r.ask(A, A_AT_GATE);
  await r.settle();
  assert.equal([...r.service().dropped.keys()].some((key) => key.includes("GET /b")), false);
});

test("a split pull that gets no answer leaves the row to be split again at the next gate of the same text", async (t) => {
  const allBad = text("{ id: BAD, name: BAD }");
  const r = await rig(t, { [A]: allBad, [B]: B_AT_GATE });
  await r.settle();
  assert.equal(r.armedOf("GET /a"), undefined);
  // The edit leaves `name` passing; the first split of its text is not answered, the queued gate of the same text splits again.
  r.compiler.staleSplits = 1;
  const edited = allBad.replace("name: BAD", "name: GOOD");
  assert.deepEqual(await r.ask(A, edited), []);
  await r.settle();
  assert.equal(r.compiler.staleSplits, 0, "the stale answer was served");
  assert.equal(r.armedOf("GET /a"), undefined, "nothing armed on a split nobody answered");
  // The next answer gates the same text again (the queued gate): it splits again and arms.
  await r.daemon.handle({ session: "read", files: [path.join(r.root, A)], kind: "read" });
  await r.settle();
  assert.deepEqual(r.armedOf("GET /a")?.narrowed, ["id"]);
});
