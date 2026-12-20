// carrick#5284 C1-C6: the held runtime arms producer REQUEST rows beside response rows. A fake compiler engine answers
// `write_shadow` (with or without the request rules) and a fake held compiler answers diagnostics from the overlay text,
// so no TypeScript 7 is needed. The rows come from a fact file built from the wire, so the request rows go through the
// real store reader (`producerRequests`). Every name is invented.

import test, { after } from "node:test";
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import ts from "typescript";
import type { ServiceEngine, ServiceInit } from "../src/held/daemon.ts";
import type { Diag, Engine } from "../src/held/engine.ts";
import { fileCoverage } from "../src/held/coverage.ts";
import { placedPath } from "../src/held/paths.ts";
import { createRuntime } from "../src/held/runtime.ts";
import { buildFacts, factsPath } from "../src/facts/store.ts";
import { lend, startParser } from "./held-parser-rig.ts";

const parserRig = startParser();
after(() => parserRig.close());

const REPO = "shop";
const SERVICE = "orders";
const REL = "src/request-schemas.ts";
const TEXT = fs.readFileSync(new URL("./fixtures/held/request-schemas.ts", import.meta.url), "utf8");
const MSG_LINES = ["type __carrick_IsAny<T> = false;", "type __carrick_MsgSent<S, E> = S;"];
const REQ_LINES = ["type __carrick_ReqRead<V> = unknown;", "type __carrick_ReqSent<S, E> = S;", "type __carrick_ReqExpected<V, T> = T;"];
const CALLER = "{ a: string; n?: number; }";

/** A fake compiler engine: answers `init` and `write_shadow`; `FAKE_NO_REQUEST` answers as an engine built before the request rules. */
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
    own_files: ${JSON.stringify([REL])}, native_tsc: "/bin/true",
    wire: ["type __carrick_Wire<S, E> = S;"], tolerances: { unwidened_alias_suffix: "", declarations: ["type __carrick_IsVoid<E> = false;"] },
    options: { service: fit, judge: fit },
    message: ${JSON.stringify(MSG_LINES)},
    ...(process.env.FAKE_NO_REQUEST ? {} : { request: ${JSON.stringify(REQ_LINES)} }),
  }));
}
`;

const POST = ", (o) => o)";

/**
 * A fake held compiler. A request check (`__carrick_ReqSent`): its twin speaks at the check's start; a stated type
 * holding `CLEANFAILS` speaks there in both modes; a value that starts with `brokenBody` speaks at the callback body.
 * A response check: its twin speaks; a value holding `BROKEN` speaks at the callback. `locate` counts the cause lookups.
 */
class FakeCompiler implements Engine {
  readonly texts = new Map<string, string>();
  readonly sets: string[] = [];
  locates = 0;
  set(file: string, text: string): void {
    this.texts.set(file, text);
    this.sets.push(text);
  }
  async locate(): Promise<[]> {
    this.locates += 1;
    return [];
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
        const post = text.indexOf(POST, m.index);
        const value = text.slice(m.index + m[0].length, post);
        const callback = post + POST.indexOf("=> o") + 3;
        const request = text.includes(`c: (o: __carrick_ReqSent<O${k}, `);
        const stated = new RegExp(`type O${k} = (.*);`).exec(text)?.[1] ?? "";
        if (request && /CLEANFAILS/.test(stated)) diags.push({ range: at(m.index), code: 2322, message: "Type 'x' is not assignable to type 'y'." });
        else if (request && text.includes(`type __carrick_Tw${k} = { readonly __carrick_never`)) diags.push({ range: at(m.index), code: 2322, message: "twin" });
        else if (request && value.startsWith("brokenBody")) diags.push({ range: at(callback), code: 2741, message: `Property 'm' is missing in type 'O${k}' but required in type '{ m: string; }'.` });
        else if (!request && new RegExp(`type O${k} = .*__carrick_never`).test(text)) diags.push({ range: at(m.index), code: 2322, message: `Type '{}' is not assignable to type 'O${k}'.` });
        else if (!request && value.includes("BROKEN")) diags.push({ range: at(callback), code: 2322, message: `Type '{ ok: string; }' is not assignable to type 'O${k}'.\n  Types of property 'ok' are incompatible.\n    Type 'string' is not assignable to type 'boolean'.` });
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
const spanOf = (snippet: string, from = 0): [number, number] => {
  const at = TEXT.indexOf(snippet, from);
  assert.ok(at >= 0, snippet);
  return [at, at + snippet.length];
};
const lineOf = (snippet: string): number => TEXT.slice(0, TEXT.indexOf(snippet)).split("\n").length;

const place = (service: string, file: string, line: number): Wire => ({ service, repo: REPO, file, line, loc: `${file}:${line}`, span: null });
const group = (type: string, extra: Wire = {}, shown = 0): Wire => ({
  type, symbol: null, home: null, places: [place("web", "web/items.ts", 4)], total: 1, shown, lead: shown === 0 ? null : "", more: shown === 0 ? null : "", tail: shown === 0 ? null : "", shortened: false, ...extra,
});
const common = { k: "contract", side: "producer", protocol: "http", service: SERVICE, repo: REPO, file: REL, name: null, site: null, locator: "registration", untyped: [] };
const keys = (unwidened: string | null = null, unread = false): Wire => ({ unwidened, unwidened_unread: unread });

const CREATE = spanOf("createBody", TEXT.indexOf("validator("));
/** The request row of the schema route; `groups` are its callers' types, with the keys PR B's writer adds unless `old`. */
const requestRow = (opts: { groups?: Wire[]; old?: boolean } = {}): Wire => ({
  ...common, label: "POST /items", direction: "request", line: lineOf('app.post("/items"'),
  groups: opts.groups ?? [group(CALLER, opts.old ? {} : keys())], total: 1, values: [{ file: REL, span: CREATE }],
});
/** The request row whose stored position is a variable's name. */
const bindingRow = (old = false): Wire => ({
  ...common, label: "POST /notes", direction: "request", line: lineOf('app.post("/notes"'),
  groups: [group("{ text: string; }", old ? {} : keys())], total: 1, values: [{ file: REL, span: spanOf("body", TEXT.indexOf("const body")) }],
});
/** The response row of the schema route: the same label and file as its request row. */
const responseRow = (): Wire => ({
  ...common, label: "POST /items", direction: "response", line: lineOf('app.post("/items"'),
  groups: [group("{ ok: boolean }", {}, 1)], total: 1, values: [{ file: REL, span: spanOf("{ ok: true }") }],
});

type Rig = {
  root: string;
  home: string;
  service: ServiceEngine;
  compiler: FakeCompiler;
  placed: () => { armed: Wire[]; unarmed: Wire[] };
  edit: (text: string) => Promise<Array<Record<string, unknown>>>;
};

async function rig(t: { after: (fn: () => void | Promise<void>) => void }, rows: Wire[], extraEnv: Record<string, string> = {}): Promise<Rig> {
  const dir = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), "held-req-runtime-")));
  t.after(() => fs.rmSync(dir, { recursive: true, force: true }));
  const root = path.join(dir, "ws");
  const home = path.join(dir, "home");
  fs.mkdirSync(path.join(root, "src"), { recursive: true });
  fs.writeFileSync(path.join(root, REL), TEXT);
  git(root, "init", "-q");
  git(root, "add", "-A");
  git(root, "commit", "-q", "-m", "index");
  const commit = git(root, "rev-parse", "HEAD");
  fs.mkdirSync(path.join(root, ".carrick", "hosted"), { recursive: true });
  fs.writeFileSync(path.join(root, ".carrick", "hosted", "snapshot.json"), JSON.stringify({ resolution: { repos: [{ project_slug: "shop" }] } }));
  const header = { schema: 1, writer: 12, project_id: "p", project_slug: "shop", digest: "d", built_at: "2026-01-01T00:00:00Z", repos: [{ repo: REPO, service: SERVICE, commit }] };
  await buildFacts([header, ...rows].map((l) => JSON.stringify(l)).join("\n") + "\n", factsPath(root), [{ repo: REPO, path: root }], new Date().toISOString());
  const entry = path.join(dir, "engine.mjs");
  fs.writeFileSync(entry, FAKE_ENGINE);
  const compiler = lend(new FakeCompiler(), parserRig);
  const init: ServiceInit = { repo: REPO, service: SERVICE, repo_path: root, sidecar_root: root, tsconfig: null, scan_root: root };
  const runtime = createRuntime({ root, home, entry, env: { ...process.env, ...extraEnv }, makeEngine: () => compiler });
  const started = await runtime.start(init);
  assert.ok("engine" in started, JSON.stringify(started));
  const service = started.engine;
  t.after(() => service.close());
  const placed = (): { armed: Wire[]; unarmed: Wire[] } => JSON.parse(fs.readFileSync(placedPath(root, SERVICE, home), "utf8")) as { armed: Wire[]; unarmed: Wire[] };
  let n = 0;
  const edit = async (text: string): Promise<Array<Record<string, unknown>>> => {
    const file = path.join(root, REL);
    fs.writeFileSync(file, text);
    const later = new Date(Date.now() + 5000 * ++n);
    fs.utimesSync(file, later, later);
    const answer = await service.answer([file], { session: `s${n}`, files: [file], kind: "edit", edited_at: Date.now() });
    await answer.after?.();
    return answer.lines as unknown as Array<Record<string, unknown>>;
  };
  return { root, home, service, compiler, placed, edit };
}

const shadowText = (r: Rig): string => [...r.compiler.texts].find(([file]) => file.endsWith(REL))![1];
const count = (text: string, needle: string): number => text.split(needle).length - 1;
const summary = (entries: Wire[]): string[] =>
  entries.map((e) => `${e["label"]} ${e["direction"] ?? "response"} g${e["group"]}#${e["position"]}${e["reason"] ? `:${e["reason"]}` : ""}`).sort();
const BREAK = TEXT.replace('validator("json", createBody)', 'validator("json", brokenBody)');

test("request rows arm beside the response row of the same route; the placed file marks them; a binding name is value_not_an_expression", async (t) => {
  const r = await rig(t, [responseRow(), requestRow(), bindingRow()]);
  assert.deepEqual(summary(r.placed().armed), ["POST /items request g0#0", "POST /items response g0#0"], "one armed entry per direction, the same label");
  assert.deepEqual(summary(r.placed().unarmed), ["POST /notes request g0#0:value_not_an_expression"]);
  const response = r.placed().armed.find((e) => e["direction"] === undefined)!;
  assert.deepEqual(Object.keys(response).sort(), ["file", "group", "label", "position", "protocol"], "a response entry has today's fields");
  const text = shadowText(r);
  assert.equal(count(text, "__carrick_ReqSent<O"), 1, "one request check");
  assert.match(text, /validator\("json", __C\.send\d+_0\(createBody, \(o\) => o\)\)/);
  for (const line of [...MSG_LINES, ...REQ_LINES]) assert.equal(count(text, line), 1, `${line} is appended once`);
  assert.ok(text.indexOf(MSG_LINES[0]!) < text.indexOf(REQ_LINES[0]!), "the request rules come after the message rules");
  assert.equal(count(text, "const body = await"), 1, "the binding name is not wrapped");
});

test("a request break is one line with direction request: the stated type, no cause lookup, no narrowing", async (t) => {
  const r = await rig(t, [requestRow()]);
  const lines = await r.edit(BREAK);
  assert.equal(lines.length, 1, JSON.stringify(lines));
  const line = lines[0]!;
  assert.equal(line["direction"], "request");
  assert.equal(line["label"], "POST /items");
  assert.equal(line["expected"], CALLER, "the text the check stated");
  assert.equal(line["file"], REL);
  assert.equal(line["row_line"], lineOf('app.post("/items"'));
  assert.ok(!("cause" in line) && !("narrowed" in line) && !("side" in line));
  assert.match(String(line["row_key"]), /::request::/);
  assert.equal(r.compiler.locates, 0, "a request row gets no cause lookup");
  assert.deepEqual(await r.edit(TEXT), [], "reverted: silent");
});

test("a response break on the same route keeps its bytes: no direction, and a cause lookup is made", async (t) => {
  const r = await rig(t, [responseRow(), requestRow()]);
  const lines = await r.edit(TEXT.replace("{ ok: true }", "{ ok: BROKEN }"));
  assert.equal(lines.length, 1, JSON.stringify(lines));
  assert.equal("direction" in lines[0]!, false);
  assert.equal(lines[0]!["expected"], "{ ok: boolean }");
  assert.doesNotMatch(String(lines[0]!["row_key"]), /::request::/);
  assert.ok(r.compiler.locates > 0, "the control: a response break is looked up");
  const both = await r.edit(BREAK.replace("{ ok: true }", "{ ok: BROKEN }"));
  assert.deepEqual(both.map((l) => l["direction"] ?? "response").sort(), ["request", "response"]);
  assert.equal(new Set(both.map((l) => l["row_key"])).size, 2);
});

test("the stated type is the unwidened one when the row has it, the printed one when it has none", async (t) => {
  const widened = await rig(t, [requestRow({ groups: [group(CALLER, keys('{ a: "x"; n?: number; }'))] })]);
  assert.match(shadowText(widened), /type O\d+_0 = \(\{ a: "x"; n\?: number; \}\);/);
  const lines = await widened.edit(BREAK);
  assert.equal(lines[0]!["expected"], '{ a: "x"; n?: number; }');
  const printed = await rig(t, [requestRow()]);
  assert.match(shadowText(printed), /type O\d+_0 = \(\{ a: string; n\?: number; \}\);/);
});

test("an engine without the request rules leaves request rows unarmed (request_rules_missing); response rows still arm", async (t) => {
  const r = await rig(t, [responseRow(), requestRow(), bindingRow()], { FAKE_NO_REQUEST: "1" });
  assert.deepEqual(summary(r.placed().armed), ["POST /items response g0#0"]);
  assert.deepEqual(summary(r.placed().unarmed), ["POST /items request g0#0:request_rules_missing", "POST /notes request g0#0:request_rules_missing"]);
  assert.equal(count(shadowText(r), "__carrick_Req"), 0, "no request check is placed");
});

test("a group whose callers' literals were not read is unarmed (unwidened_unread); the row's other group arms", async (t) => {
  const r = await rig(t, [requestRow({ groups: [group(CALLER, keys(null, true)), group("{ a: string; }", keys())] })]);
  assert.deepEqual(summary(r.placed().armed), ["POST /items request g1#0"]);
  assert.deepEqual(summary(r.placed().unarmed), ["POST /items request g0#0:unwidened_unread"]);
  // Every group unread: the row is blocked at the start, like any row blocked as a whole (no position).
  const all = await rig(t, [requestRow({ groups: [group(CALLER, keys(null, true))] })]);
  assert.deepEqual(summary(all.placed().unarmed), ["POST /items request g0#null:unwidened_unread"]);
});

test("a fact file without the unwidened keys: no request row is loaded; every output keeps its bytes", async (t) => {
  const bare = await rig(t, [responseRow()]);
  const old = await rig(t, [responseRow(), requestRow({ old: true }), bindingRow(true)]);
  const stripped = (r: Rig): string => JSON.stringify({ ...r.placed(), at: null });
  assert.equal(stripped(old), stripped(bare), "the placed file is the same as with no request row");
  assert.equal(shadowText(old), shadowText(bare), "the shadow's text is the same");
  assert.equal(old.compiler.sets.join("\0"), bare.compiler.sets.join("\0"), "the engine was given the same texts");
  assert.equal(count(shadowText(old), "__carrick_Req"), 0);
});

test("a request row is never split: a check that fails clean stays unarmed with its reason", async (t) => {
  const r = await rig(t, [requestRow({ groups: [group("{ a: string; CLEANFAILS: number; }", keys())] })]);
  assert.deepEqual(summary(r.placed().armed), []);
  assert.deepEqual(summary(r.placed().unarmed), ["POST /items request g0#0:clean_check_fails:TS2322"]);
  assert.ok(r.compiler.sets.every((text) => !text.includes("__carrick_Only")), "no split overlay was given to the engine");
});

test("the editor's route list and the doctor's words name a request row", async (t) => {
  const r = await rig(t, [responseRow(), requestRow(), bindingRow()]);
  const cover = fileCoverage(r.root, SERVICE, (file) => file === REL, r.home)!;
  const byLabel = Object.fromEntries(cover.routes.map((x) => [x.label, x]));
  assert.equal(byLabel["POST /items"]?.checked, true, "the response row keeps its label");
  assert.equal(byLabel["POST /items (request body)"]?.checked, true);
  assert.equal(byLabel["POST /notes (request body)"]?.checked, false);
  assert.match(String(byLabel["POST /notes (request body)"]?.why), /request position is a variable, not the schema/);
  // The two other reasons, from a hand-written placed file.
  const file = placedPath(r.root, SERVICE, r.home);
  const placed = JSON.parse(fs.readFileSync(file, "utf8")) as { unarmed: Wire[] };
  const row = (reason: string): Wire => ({ label: "POST /x", protocol: "http", file: REL, reason, group: 0, position: 0, direction: "request" });
  fs.writeFileSync(file, JSON.stringify({ ...placed, armed: [], unarmed: [row("request_rules_missing"), row("unwidened_unread")] }));
  const why = fileCoverage(r.root, SERVICE, (f) => f === REL, r.home)!.routes.map((x) => x.why);
  assert.match(String(why[0]), /with no request rules from the compiler engine, usually an older version/);
  assert.match(String(why[1]), /where the scan ran out of time reading a caller's literal value/);
});

// carrick#5292: a break row's line is the route's line in the text being checked, not the index's line.
const ROUTE_LINE = lineOf('app.post("/items"');
const REPLY_BREAK = TEXT.replace("{ ok: true }", "{ ok: BROKEN }");
const ROUTE = 'app.post("/items"';
const above = (text: string, add: string): string => text.replace(`\n\n${ROUTE}`, `\n${add}\n\n${ROUTE}`);
const removedAbove = (text: string): string => text.replace("declare const ctx: { req: { json<T>(): Promise<T> } };\n", "");
const addedTop = (text: string): string => `// one more\n${text}`;

for (const kind of ["reply", "request"] as const) {
  const rows = (): Wire[] => (kind === "reply" ? [responseRow()] : [requestRow()]);
  const broken = (): string => (kind === "reply" ? REPLY_BREAK : BREAK);
  const rowLine = async (r: Rig, text: string): Promise<unknown> => {
    const lines = await r.edit(text);
    assert.equal(lines.length, 1, JSON.stringify(lines));
    return lines[0]!["row_line"];
  };

  test(`${kind} row: a line added just above the route moves row_line by one`, async (t) => {
    const r = await rig(t, rows());
    assert.equal(await rowLine(r, above(broken(), "// added")), ROUTE_LINE + 1);
  });

  test(`${kind} row: a line added at the top and one removed above move it; an edit below does not`, async (t) => {
    const r = await rig(t, rows());
    assert.equal(await rowLine(r, addedTop(broken())), ROUTE_LINE + 1, "added above");
    assert.equal(await rowLine(r, removedAbove(broken())), ROUTE_LINE - 1, "removed above");
    assert.equal(await rowLine(r, `${broken()}\n// tail\n`), ROUTE_LINE, "added below");
  });
}
