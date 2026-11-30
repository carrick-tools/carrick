// The editor's ask must not change what an agent's hook is told (carrick#878,
// T-G G3). The daemon commits an answer (what the next answer marks `standing`
// against) only when it files it as an early answer, and it files only an ask
// that carries a queue entry's `seq`. The editor's ask (`editorAsk`) carries
// none. Here the real daemon and the real runtime run over a fake compiler (as
// `held-standing.test.ts` does): a hook ask, an editor ask, a hook ask gives the
// second hook ask the answer it gets with no editor ask between. Every name is
// invented: service `orders`, routes `GET /a`, `GET /b`.

import test from "node:test";
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import ts from "typescript";
import { editorAsk, editorMayAsk } from "../src/break-on-save.ts";
import { HeldDaemon } from "../src/held/daemon.ts";
import type { HeldLine, HeldRequest, ServiceEngine, ServiceInit, ServiceRuntime } from "../src/held/daemon.ts";
import type { Diag, Engine } from "../src/held/engine.ts";
import { createRuntime } from "../src/held/runtime.ts";
import { enqueue } from "../src/hook/rechecks.ts";
import { buildFacts, factsPath } from "../src/facts/store.ts";

const ON = { CARRICK_COMPILER_LINES: "1", CARRICK_CONTRACT_LINES: "1" };
const REPO = "shop";
const SERVICE = "orders";
const A = "src/a.ts";
const B = "src/b.ts";
const A_TEXT = "export const a = () => ({ ok: true });\n";
const B_TEXT = "export const b = () => ({ ok: true });\n";
const BROKEN_A = A_TEXT.replace("ok: true", "BROKEN: true");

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

/** A twin speaks at the check's start; a value holding `BROKEN` speaks there too. */
class FakeCompiler implements Engine {
  readonly texts = new Map<string, string>();
  set(file: string, text: string): void {
    this.texts.set(file, text);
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
        const broke = /BROKEN\w*/.exec(value)?.[0];
        if (new RegExp(`type O${k} = .*__carrick_never`).test(text)) diags.push({ range: at(m.index), code: 2322, message: `Type '{}' is not assignable to type 'O${k}'.` });
        else if (broke) diags.push({ range: at(m.index), code: 2322, message: `Type '{ ${broke}: boolean; }' is not assignable to type 'O${k}'.` });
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

function spanOf(text: string, snippet: string): [number, number] {
  const at = text.indexOf(snippet);
  assert.ok(at >= 0, snippet);
  return [at, at + snippet.length];
}

type Wire = Record<string, unknown>;
const place = (file: string, line: number): Wire => ({ service: "web", repo: REPO, file, line, loc: `${file}:${line}`, alias: "A", infer_kind: "call_result", span: null, symbol: null, home: null });
const group = (places: Wire[]): Wire => ({ type: "{ ok: boolean }", symbol: null, home: null, places, total: places.length, shown: places.length, lead: "", more: "", tail: "", shortened: false });
const route = (label: string, file: string, text: string): Wire => ({
  k: "contract", side: "producer", protocol: "http", label, direction: "response", repo: REPO, service: SERVICE, file, line: 1, name: null, site: null,
  locator: "registration", untyped: [], groups: [group([place(`web/${label.slice(5)}.ts`, 4)])], total: 1, values: [{ file, span: spanOf(text, "{ ok: true }") }],
});

type Rig = {
  root: string;
  commit: string;
  /** An agent's edit: written, queued as the hook queues it, asked with the entry's seq (so its answer is filed and committed). */
  hook: (rel: string, text: string) => Promise<HeldLine[]>;
  /** An editor save: written, asked as the language server asks (`editorAsk`): no seq. */
  editor: (rel: string, text: string) => Promise<HeldLine[]>;
  /** Asked like a hook ask but under another session: filed, so committed. What the editor must never be. */
  filedOther: (rel: string, text: string) => Promise<HeldLine[]>;
};

async function rig(t: { after: (fn: () => void | Promise<void>) => void }): Promise<Rig> {
  const dir = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), "held-editor-")));
  t.after(() => fs.rmSync(dir, { recursive: true, force: true }));
  const root = path.join(dir, "ws");
  const home = path.join(dir, "home");
  fs.mkdirSync(path.join(root, "src"), { recursive: true });
  fs.writeFileSync(path.join(root, A), A_TEXT);
  fs.writeFileSync(path.join(root, B), B_TEXT);
  git(root, "init", "-q");
  git(root, "add", "-A");
  git(root, "commit", "-q", "-m", "index");
  const commit = git(root, "rev-parse", "HEAD");
  fs.mkdirSync(path.join(root, ".carrick", "hosted"), { recursive: true });
  fs.writeFileSync(path.join(root, ".carrick", "hosted", "snapshot.json"), JSON.stringify({ resolution: { repos: [{ project_slug: "shop" }] } }));
  const header = { schema: 1, writer: 12, project_id: "p", project_slug: "shop", digest: "d", built_at: "2026-01-01T00:00:00Z", repos: [{ repo: REPO, service: SERVICE, commit }] };
  const facts = [header, route("GET /a", A, A_TEXT), route("GET /b", B, B_TEXT)];
  await buildFacts(facts.map((l) => JSON.stringify(l)).join("\n") + "\n", factsPath(root), [{ repo: REPO, path: root }], new Date().toISOString());
  const entry = path.join(dir, "engine.mjs");
  fs.writeFileSync(entry, FAKE_ENGINE);
  const compiler = new FakeCompiler();
  const init: ServiceInit = { repo: REPO, service: SERVICE, repo_path: root, sidecar_root: root, tsconfig: null, scan_root: root };
  const env = { ...process.env, ...ON };
  const runtime = createRuntime({ root, home, entry, env, makeEngine: () => compiler });
  const daemon = new HeldDaemon({ root, home, env, totalmem: () => 64 * 1024 ** 3, programs: async () => [init], runtime });
  t.after(() => daemon.close());
  // Started and gated on the clean text, as an open in the editor or a Read would.
  for (let i = 0; i < 200; i += 1) {
    if ((await daemon.handle({ session: "warm", files: [path.join(root, A)], kind: "read" })).state === "ready") break;
    await new Promise((r) => setTimeout(r, 20));
  }
  let n = 0;
  const write = (rel: string, text: string): string => {
    const file = path.join(root, rel);
    fs.writeFileSync(file, text);
    const later = new Date(Date.now() + 5000 * ++n);
    fs.utimesSync(file, later, later);
    return file;
  };
  const filed = async (session: string, rel: string, text: string): Promise<HeldLine[]> => {
    const file = write(rel, text);
    const [queued] = enqueue(root, session, [file], Date.now() + n, { home });
    assert.ok(queued, "the hook's queue entry");
    const answer = await daemon.handle({ session, files: [file], kind: "edit", edited_at: Date.now(), seq: queued.seq });
    assert.equal(answer.state, "ready");
    return answer.lines;
  };
  const editor = async (rel: string, text: string): Promise<HeldLine[]> => {
    const file = write(rel, text);
    const ask = editorAsk("edit", Date.now(), env, home);
    // The request exactly as `askHeld` builds it from these options (held/client.ts).
    const request: HeldRequest = { session: ask.session, files: [file], kind: ask.kind, wait_ms: ask.waitMs!, ...(ask.editedAt === undefined ? {} : { edited_at: ask.editedAt }), ...(ask.seq === undefined ? {} : { seq: ask.seq }) };
    const answer = await daemon.handle(request);
    assert.equal(answer.state, "ready");
    return answer.lines;
  };
  return { root, commit, hook: (rel, text) => filed("agent", rel, text), editor, filedOther: (rel, text) => filed("other", rel, text) };
}

/** A line as the hook reads it, with the rig's own folder and commit taken out. */
const norm = (r: Rig, lines: HeldLine[]): string => JSON.stringify(lines).replaceAll(r.root, "ROOT").replaceAll(r.commit, "COMMIT");
const marks = (lines: HeldLine[]): Array<[string, boolean]> => lines.map((l) => [l.label, l.standing === true]);

test("the editor's ask carries no seq and its own session", () => {
  const ask = editorAsk("edit", 1, {});
  assert.equal(ask.seq, undefined);
  assert.match(ask.session, /^editor-\d+$/);
});

test("a break the agent was told stays standing, run and all, whatever the editor asked between", async (t) => {
  const control = await rig(t);
  await control.hook(A, BROKEN_A);
  const without = await control.hook(B, `${B_TEXT}// a comment\n`);

  const mixed = await rig(t);
  await mixed.hook(A, BROKEN_A);
  const seen = await mixed.editor(B, `${B_TEXT}// an editor save\n`);
  assert.deepEqual(marks(seen), [["GET /a", true]], "the editor reads the break, standing against the hook's answer");
  const after = await mixed.hook(B, `${B_TEXT}// a comment\n`);

  assert.deepEqual(marks(after), [["GET /a", true]]);
  assert.equal(norm(mixed, after).replace(/"run":"[^"]*"/g, ""), norm(control, without).replace(/"run":"[^"]*"/g, ""));
  assert.equal(after[0]!.run?.split(".").pop(), without[0]!.run?.split(".").pop(), "the run is the hook's first answer's in both");
});

test("a break the editor saw first is still the agent's own edit's break at the agent's next ask", async (t) => {
  const control = await rig(t);
  await control.hook(B, `${B_TEXT}// a comment\n`);
  const without = await control.hook(A, BROKEN_A);

  const mixed = await rig(t);
  await mixed.hook(B, `${B_TEXT}// a comment\n`);
  assert.deepEqual(marks(await mixed.editor(A, BROKEN_A)), [["GET /a", false]]);
  const after = await mixed.hook(A, BROKEN_A);

  assert.deepEqual(marks(after), [["GET /a", false]], "not standing: the editor's answer was never committed");
  // Only the run's answer counter differs: the editor's answer was computed (and counted) but never filed.
  assert.equal(norm(mixed, after).replace(/"run":"[^"]*"/g, ""), norm(control, without).replace(/"run":"[^"]*"/g, ""));
});

// The sensitivity of the test above: an ask that IS filed between the two (what the editor's ask would be with a seq)
// commits its answer, and the agent's next ask then reads its own break as standing. So the test can fail.
test("a filed ask between the two would change the agent's answer", async (t) => {
  const mixed = await rig(t);
  await mixed.hook(B, `${B_TEXT}// a comment\n`);
  await mixed.filedOther(A, BROKEN_A);
  assert.deepEqual(marks(await mixed.hook(A, BROKEN_A)), [["GET /a", true]]);
});

// The ruling of 30 Nov: an editor ask never costs an agent its engine. With room for one engine only, the agent's
// engine for service A live and idle past the eviction time, the editor does not ask about a file of service B, and A's
// next answer is as it was. The counterfactual (asking anyway) evicts A, so the test can fail.
async function twoServices(t: { after: (fn: () => void | Promise<void>) => void }) {
  const dir = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), "held-room-")));
  t.after(() => fs.rmSync(dir, { recursive: true, force: true }));
  const root = path.join(dir, "ws");
  const home = path.join(dir, "home");
  const inits: ServiceInit[] = ["api", "billing"].map((name) => {
    fs.mkdirSync(path.join(root, name, "src"), { recursive: true });
    fs.writeFileSync(path.join(root, name, "src", "a.ts"), "export const a = 1;\n");
    return { repo: "shop", service: name, repo_path: root, sidecar_root: path.join(root, name), tsconfig: null, scan_root: root };
  });
  const clock = { now: 1_000_000 };
  const runtime: ServiceRuntime = {
    async start() {
      const engine: ServiceEngine = { answer: async () => ({ lines: [] }), rss: () => 2000, close: async () => undefined };
      return { engine };
    },
  };
  // Room for one engine of the plateau size.
  const env = { ...process.env, ...ON, CARRICK_HELD_MEMORY_MB: "3000" };
  const daemon = new HeldDaemon({ root, home, env, clock: () => clock.now, totalmem: () => 16 * 1024 ** 3, programs: async () => inits, runtime });
  t.after(() => daemon.close());
  const file = (service: string): string => path.join(root, service, "src", "a.ts");
  const ask = (service: string) => daemon.handle({ session: "agent", files: [file(service)], kind: "edit", edited_at: clock.now });
  for (let i = 0; i < 100 && (await ask("api")).state !== "ready"; i += 1) await new Promise((r) => setTimeout(r, 10));
  clock.now += 3 * 60_000;
  return { root, home, env, file, ask };
}

test("with no room, the editor does not ask about another service, and the agent's engine is kept", async (t) => {
  const w = await twoServices(t);
  const decided = editorMayAsk(w.root, w.file("billing"), "billing", w.env, w.home);
  assert.equal(decided.ask, false);
  assert.deepEqual(decided.ask ? null : { state: decided.note.state, budget_mb: decided.note.budget_mb, holders: decided.note.holders }, { state: "capped", budget_mb: 3000, holders: 1 });
  assert.equal(editorMayAsk(w.root, w.file("api"), "api", w.env, w.home).ask, true, "the agent's live engine may be asked");
  assert.equal((await w.ask("api")).state, "ready", "not cold, not capped");
});

test("asking anyway would have evicted the agent's engine", async (t) => {
  const w = await twoServices(t);
  await w.ask("billing");
  // api was evicted to start billing, and billing now holds the room: the agent's next edit is not checked.
  assert.equal((await w.ask("api")).state, "capped");
});
