// carrick#5262: the index names a commit this clone has not fetched. The gate says so (`index_commit_not_fetched`, not
// `index_text_unavailable`), each edit answer looks again, locally, once, and the routes are gated when the commit is there.
// The real runtime over a fake compiler engine, as held-runtime-reanchor.test.ts. Every name is invented.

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
import { createRuntime } from "../src/held/runtime.ts";
import { buildFacts, factsPath } from "../src/facts/store.ts";
import { lend, startParser } from "./held-parser-rig.ts";

const parserRig = startParser();
after(() => parserRig.close());

const REPO = "shop";
const SERVICE = "orders";
const A = "src/a.ts";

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

/** A fake held compiler: a value breaks when it, or the initialiser of a `const` it names, holds `BROKEN`; a twin speaks at the check's start. */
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
        const init = (id: string): string => [...text.slice(0, m.index).matchAll(new RegExp(`const ${id} = ([^;]*);`, "g"))].pop()?.[1] ?? "";
        const read = [value, ...[...value.matchAll(/[A-Za-z_]\w*/g)].map((id) => init(id[0]))].join(" ");
        if (new RegExp(`type O${k} = .*__carrick_never`).test(text)) diags.push({ range: at(m.index), code: 2322, message: `Type '{}' is not assignable to type 'O${k}'.` });
        else if (/BROKEN/.test(read)) diags.push({ range: at(m.index), code: 2322, message: `Type '{ BROKEN: boolean; }' is not assignable to type 'O${k}'.` });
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

const DATE = "2026-01-01T00:00:00Z";
const git = (cwd: string, ...args: string[]): string =>
  execFileSync("git", ["-c", "user.name=t", "-c", "user.email=t@example.test", "-c", "commit.gpgsign=false", ...args], { cwd, encoding: "utf8", env: { ...process.env, GIT_AUTHOR_DATE: DATE, GIT_COMMITTER_DATE: DATE } }).trim();

type Wire = Record<string, unknown>;

const spanOf = (around: string, value: string): [number, number] => {
  const start = A_TEXT.indexOf(around) + around.indexOf(value);
  return [start, start + value.length];
};

const route = (label: string, around: string, value: string): Wire => ({
  k: "contract", side: "producer", protocol: "http", label, direction: "response", repo: REPO, service: SERVICE, file: A, line: 1, name: null, site: null,
  locator: "registration", untyped: [],
  groups: [{ type: "{ ok: boolean }", symbol: null, home: null, places: [{ service: "web", repo: REPO, file: "web/g0.ts", line: 4, loc: "web/g0.ts:4", alias: "A", infer_kind: "call_result", span: null, symbol: null, home: null }], total: 1, shown: 1, lead: "", more: "", tail: "", shortened: false }],
  total: 1, values: [{ file: A, span: spanOf(around, value) }],
});

type Rig = {
  root: string;
  /** The commit the index names, until `name` changes it. */
  missing: string;
  /** This clone's own commit: present. */
  own: string;
  ask: (kind: "edit" | "read", text: string) => Promise<{ lines: HeldLine[]; after: () => Promise<unknown> }>;
  edit: (text: string) => Promise<HeldLine[]>;
  placed: () => { armed: Wire[]; unarmed: Wire[] };
  /** Every git call the runtime made so far, as its arguments. */
  calls: () => string[];
  /** The cat-file checks among them. */
  checks: () => string[];
  /** The fact file written again, naming this commit. */
  name: (commit: string) => Promise<void>;
  /** The missing commit arrives, as a `git fetch` brings it. */
  fetch: () => void;
};

/** `ownsFile`: the route file is in this clone's commit; `missingCommit`: the index names a commit this clone lacks. */
async function rig(t: { after: (fn: () => void | Promise<void>) => void }, options: { missingCommit?: boolean; ownsFile?: boolean } = {}): Promise<Rig> {
  const dir = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), "held-fetch-")));
  t.after(() => fs.rmSync(dir, { recursive: true, force: true }));
  const root = path.join(dir, "ws");
  const upstream = path.join(dir, "up");
  const home = path.join(dir, "home");
  for (const place of [root, upstream]) {
    fs.mkdirSync(path.join(place, "src"), { recursive: true });
    fs.writeFileSync(path.join(place, A), A_TEXT);
    git(place, "init", "-q");
  }
  // The upstream's commit and this clone's are the same tree under two messages: two commits.
  git(upstream, "add", "-A");
  git(upstream, "commit", "-q", "-m", "index");
  const missing = git(upstream, "rev-parse", "HEAD");
  if (options.ownsFile !== false) git(root, "add", "-A");
  else git(root, "commit", "-q", "--allow-empty", "-m", "empty");
  if (options.ownsFile !== false) git(root, "commit", "-q", "-m", "local");
  const own = git(root, "rev-parse", "HEAD");
  fs.mkdirSync(path.join(root, ".carrick", "hosted"), { recursive: true });
  fs.writeFileSync(path.join(root, ".carrick", "hosted", "snapshot.json"), JSON.stringify({ resolution: { repos: [{ project_slug: "shop" }] } }));
  let extra = 0;
  const write = async (commit: string): Promise<void> => {
    const header = { schema: 1, writer: 12, project_id: "p", project_slug: "shop", digest: `d${extra}`, built_at: "2026-01-01T00:00:00Z", repos: [{ repo: REPO, service: SERVICE, commit }] };
    const rows = [route("GET /order", "res.json(built)", "built"), route("GET /item", "res.json({ ok: true })", "{ ok: true }"), ...(extra++ > 0 ? [route("GET /extra", "res.json({ ok: true })", "{ ok: true }")] : [])];
    await buildFacts([header, ...rows].map((l) => JSON.stringify(l)).join("\n") + "\n", factsPath(root), [{ repo: REPO, path: root }], new Date().toISOString());
  };
  await write(options.missingCommit === false ? own : missing);
  // A git that writes down every call, then runs the real one.
  const shim = path.join(dir, "bin");
  const log = path.join(dir, "git-calls.log");
  fs.mkdirSync(shim);
  fs.writeFileSync(log, "");
  const realGit = execFileSync("which", ["git"], { encoding: "utf8" }).trim();
  fs.writeFileSync(path.join(shim, "git"), `#!/bin/sh\necho "$*" >> '${log}'\nexec '${realGit}' "$@"\n`, { mode: 0o755 });
  const entry = path.join(dir, "engine.mjs");
  fs.writeFileSync(entry, FAKE_ENGINE([A]));
  const compiler = lend(new FakeCompiler(), parserRig);
  const init: ServiceInit = { repo: REPO, service: SERVICE, repo_path: root, sidecar_root: root, tsconfig: null, scan_root: root };
  const runtime = createRuntime({ root, home, entry, env: { ...process.env, PATH: `${shim}:${process.env["PATH"] ?? ""}` }, makeEngine: () => compiler });
  const started = await runtime.start(init);
  assert.ok("engine" in started, JSON.stringify(started));
  const service = started.engine;
  t.after(() => service.close());
  let n = 0;
  const ask = async (kind: "edit" | "read", text: string): Promise<{ lines: HeldLine[]; after: () => Promise<unknown> }> => {
    const file = path.join(root, A);
    fs.writeFileSync(file, text);
    const later = new Date(Date.now() + 5000 * ++n);
    fs.utimesSync(file, later, later);
    const answer = await service.answer([file], { session: `s${n}`, files: [file], kind, edited_at: Date.now() });
    return { lines: answer.lines, after: async () => answer.after?.() };
  };
  // The first answer's after-pass gates the files again (the start's own work); every test measures from the second.
  await (await ask("read", A_TEXT)).after();
  const calls = (): string[] => fs.readFileSync(log, "utf8").split("\n").filter(Boolean);
  return {
    root, missing, own, ask, calls,
    edit: async (text) => {
      const answer = await ask("edit", text);
      await answer.after();
      return answer.lines;
    },
    placed: () => JSON.parse(fs.readFileSync(placedPath(root, SERVICE, home), "utf8")) as { armed: Wire[]; unarmed: Wire[] },
    checks: () => calls().filter((c) => c.includes("cat-file")),
    name: write,
    fetch: () => void git(root, "fetch", "-q", upstream, "HEAD"),
  };
}

const reasons = (r: Rig): string[] => r.placed().unarmed.map((e) => `${e["label"]}:${e["reason"]}`).sort();
const NOT_FETCHED = ["GET /item:index_commit_not_fetched", "GET /order:index_commit_not_fetched"];
const BREAKING = A_TEXT.replace("res.json(built);", "res.json({ ...built, BROKEN: 1 });");

test("a: a commit this clone lacks is index_commit_not_fetched; another read failure stays index_text_unavailable", async (t) => {
  const lacking = await rig(t);
  assert.deepEqual(reasons(lacking), NOT_FETCHED);
  assert.deepEqual(lacking.placed().armed, []);
  // The commit is here, the file is not in it.
  const noFile = await rig(t, { missingCommit: false, ownsFile: false });
  assert.deepEqual(reasons(noFile), ["GET /item:index_text_unavailable", "GET /order:index_text_unavailable"]);
});

test("b: with the reason held an edit answer makes exactly one local check; a read answer none", async (t) => {
  const r = await rig(t);
  const before = r.checks().length;
  const read = await r.ask("read", A_TEXT);
  await read.after();
  assert.equal(r.checks().length, before, "a read answer checks nothing");
  const edit = await r.ask("edit", `${A_TEXT}// one\n`);
  assert.equal(r.checks().length, before + 1, "one check at the edit answer");
  assert.match(r.checks().at(-1)!, new RegExp(`cat-file -e ${r.missing}\\^\\{commit\\}`));
  await edit.after();
});

test("b2: an edit answer makes no git call at all when no key holds the reason", async (t) => {
  const r = await rig(t, { missingCommit: false });
  assert.deepEqual(r.placed().unarmed, []);
  const before = r.calls().length;
  await r.ask("edit", `${A_TEXT}// one\n`);
  await r.ask("edit", `${A_TEXT}// two\n`);
  assert.deepEqual(r.calls().slice(before), []);
});

test("c: when the commit appears the next after-pass arms the routes with no restart, and a breaking edit then states its line", async (t) => {
  const r = await rig(t);
  assert.deepEqual(reasons(r), NOT_FETCHED);
  r.fetch();
  assert.deepEqual(await r.edit(A_TEXT), [], "nothing is stated at the answer that finds the commit");
  assert.deepEqual(reasons(r), []);
  assert.equal(r.placed().armed.length, 2);
  const lines = await r.edit(BREAKING);
  assert.deepEqual(lines.map((l) => l.label), ["GET /order"]);
});

test("d: while the commit is still missing nothing changes and each edit answer makes one check", async (t) => {
  const r = await rig(t);
  const before = r.checks().length;
  for (let i = 1; i <= 3; i += 1) {
    assert.deepEqual(await r.edit(`${A_TEXT}// edit ${i}\n`), []);
    assert.equal(r.checks().length, before + i, `after edit answer ${i}`);
    assert.deepEqual(reasons(r), NOT_FETCHED);
  }
  assert.deepEqual(r.placed().armed, []);
});

test("e: a changed fact stamp makes the check use the commit it now names", async (t) => {
  const r = await rig(t);
  await r.edit(`${A_TEXT}// one\n`);
  assert.match(r.checks().at(-1)!, new RegExp(r.missing));
  await r.name(r.own);
  await r.edit(A_TEXT);
  assert.match(r.checks().at(-1)!, new RegExp(r.own), "the check names the new commit");
  assert.deepEqual(r.placed().unarmed, []);
  assert.equal(r.placed().armed.length, 3, "the three rows of the new fact file are armed");
});
