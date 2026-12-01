// The line that caused a break (carrick#5246), on the real native compiler over an invented fixture
// (`fixtures/held-cause`): a check wraps the value a route sends, the compiler states the break, and the compiler is
// asked where the mismatched field is written. Every name is invented.

import assert from "node:assert/strict";
import { cpSync, mkdtempSync, readdirSync, readFileSync, realpathSync, rmSync } from "node:fs";
import { createRequire } from "node:module";
import os from "node:os";
import path from "node:path";
import { after, before, test } from "node:test";
import { causesOf, probePlan, type Cause, type Spot } from "../src/held/cause.ts";
import { Ts7Lsp } from "../src/held/engine.ts";
import { attribute, overlay, plainOffset, probeOverlay } from "../src/held/place.ts";
import { testDir } from "./helpers.ts";

function nativeTsc(): string {
  const require = createRequire(path.join(testDir, "..", "package.json"));
  return path.join(path.dirname(require.resolve(`@typescript/typescript-${process.platform}-${process.arch}/package.json`)), "lib", "tsc");
}

const WIRE = ["type __carrick_Sent<S, E> = S;"];
const lineStarts = (text: string): number[] => [0, ...[...text.matchAll(/\n/g)].map((m) => m.index + 1)];
const offsetOf = (text: string, p: { line: number; character: number }): number => lineStarts(text)[p.line]! + p.character;
const positionAt = (text: string, offset: number): { line: number; character: number } => {
  const starts = lineStarts(text);
  let line = 0;
  while (line + 1 < starts.length && starts[line + 1]! <= offset) line += 1;
  return { line, character: offset - starts[line]! };
};

let cwd = "";
let engine: Ts7Lsp;
const texts = new Map<string, string>();
const program = new Set<string>();

before(() => {
  cwd = realpathSync(mkdtempSync(path.join(os.tmpdir(), "held-cause-")));
  cpSync(path.join(testDir, "fixtures", "held-cause"), cwd, { recursive: true });
  engine = new Ts7Lsp(nativeTsc(), cwd);
  for (const name of readdirSync(cwd).filter((n) => n.endsWith(".ts"))) {
    const file = path.join(cwd, name);
    texts.set(file, readFileSync(file, "utf8"));
    program.add(file);
    engine.set(file, texts.get(file)!);
  }
});
after(async () => {
  await engine.close();
  rmSync(cwd, { recursive: true, force: true });
});

type Found = { message: string; cause: Cause | undefined; planned: boolean; lookups: number };

/** Run the whole chain on the value `inner` (inside `outer`) of `routes.ts`, stated as `stated`. */
async function chain(outer: string, inner: string, stated: string, options: { locate?: Ts7Lsp["locate"] } = {}): Promise<Found> {
  const file = path.join(cwd, "routes.ts");
  const text = texts.get(file)!;
  const at = text.indexOf(outer);
  assert.ok(at >= 0 && text.indexOf(outer, at + 1) < 0, `${outer} is in routes.ts once`);
  const start = at + outer.indexOf(inner);
  const ov = overlay(file, text, [{ n: 0, value: { file: "routes.ts", start, end: start + inner.length }, groups: [{ type: stated }] }], WIRE, "clean");
  engine.set(file, ov.text);
  try {
    const pulled = (await engine.pull([file])).get(file) ?? [];
    const diags = pulled.map((d) => ({ start: offsetOf(ov.text, d.range.start), code: Number(d.code), message: d.message }));
    const own = attribute(ov, diags).lines.get("0_0");
    assert.ok(own, `the check speaks on ${inner}`);
    const message = own[0]!.message;
    const plan = probePlan(message);
    if (plan === null) return { message, cause: undefined, planned: false, lookups: 0 };
    const probe = probeOverlay(ov, [{ k: "0_0", expr: plan.expr }]);
    engine.set(file, probe.text);
    let lookups = 0;
    const real = engine.locate.bind(engine);
    const locate: NonNullable<Ts7Lsp["locate"]> = async (f, p, kind) => {
      lookups += 1;
      return (options.locate ?? real)(f, p, kind);
    };
    const spot = (place: { file: string; range: { start: { line: number; character: number }; end: { line: number; character: number } } }): Spot | null => {
      if (!program.has(place.file)) return null;
      const probed = place.file === file;
      const engineText = probed ? probe.text : texts.get(place.file)!;
      const plain = texts.get(place.file)!;
      const from = offsetOf(engineText, place.range.start);
      const to = offsetOf(engineText, place.range.end);
      const s = probed ? plainOffset(probe, from) : from;
      const l = probed ? plainOffset(probe, Math.max(to - 1, from)) : to - 1;
      if (s === null || l === null) return null;
      const e = Math.max(l + 1, s);
      const p = positionAt(plain, s);
      const lineEnd = plain.indexOf("\n", s) < 0 ? plain.length : plain.indexOf("\n", s);
      const lineStart = s - p.character;
      return { path: place.file, line: p.line + 1, start: p.character, end: Math.min(e, lineEnd) - lineStart, text: plain.slice(s, e), after: plain.slice(Math.min(e, lineEnd), lineEnd) };
    };
    const made = await causesOf(
      { locate, file, probe, positionAt: (offset) => positionAt(probe.text, offset), spot, deadline: Date.now() + 5_000 },
      new Map([["0_0", plan]]),
    );
    return { message, cause: made.get("0_0"), planned: true, lookups };
  } finally {
    engine.set(file, ov.text);
    engine.set(file, text);
  }
}

const lineOf = (name: string, needle: string): number => {
  const text = texts.get(path.join(cwd, name))!;
  return text.slice(0, text.indexOf(needle)).split("\n").length;
};

test("a field set in a helper file: the cause is the field's own line there, under the name", async () => {
  const found = await chain("return buildTotals();", "buildTotals()", "{ count: number; total: number }");
  assert.deepEqual(found.cause, {
    path: path.join(cwd, "helpers.ts"),
    line: lineOf("helpers.ts", "total: String(2 + 3)"),
    start: 4,
    end: 9,
    field: "total",
    kind: "field",
  });
});

test("a nested array field: the cause is the member of the element's interface", async () => {
  const found = await chain("{ parcels: listParcels() }", "{ parcels: listParcels() }", "{ parcels: Array<{ weight: number; title: string }> }");
  assert.equal(found.cause?.path, path.join(cwd, "helpers.ts"));
  assert.equal(found.cause?.line, lineOf("helpers.ts", "title: string | null;"));
  assert.equal(found.cause?.kind, "field");
});

test("a union member's field: the cause is the member that declares it", async () => {
  const found = await chain("{ note: pickNote() }", "{ note: pickNote() }", "{ note: { text: string; more: number } | { text: string; other: number } }");
  assert.equal(found.cause?.line, lineOf("helpers.ts", "{ text: string; more: string }"));
  assert.equal(found.cause?.field, "more");
});

test("a shorthand field: the cause is the variable that holds the value", async () => {
  const found = await chain("{ weight, ok: true }", "{ weight, ok: true }", "{ weight: number; ok: boolean }");
  assert.equal(found.cause?.kind, "variable");
  assert.equal(found.cause?.path, path.join(cwd, "routes.ts"));
  assert.equal(found.cause?.line, lineOf("routes.ts", "const weight = String(4)"));
  assert.equal(found.lookups, 2, "the field's definition, then one hop");
});

test("a missing field: the cause is the object that lacks it", async () => {
  const found = await chain("return buildEnvelope();", "buildEnvelope()", "{ count: number; label: string; extra: boolean }");
  assert.equal(found.cause?.kind, "object");
  assert.equal(found.cause?.path, path.join(cwd, "helpers.ts"));
  assert.equal(found.cause?.line, lineOf("helpers.ts", "return {\n    count: 1"));
  assert.equal(found.cause?.field, "extra");
});

test("a field in a conditional spread: the cause is the property written in the spread", async () => {
  const found = await chain("{ ok: true, ...(flag ? { next: String(7) } : {}) }", "{ ok: true, ...(flag ? { next: String(7) } : {}) }", "{ ok: boolean; next?: number }");
  assert.equal(found.cause?.path, path.join(cwd, "routes.ts"));
  assert.equal(found.cause?.line, lineOf("routes.ts", "next: String(7)"));
  assert.equal(found.cause?.kind, "field");
});

test("a computed key is no cause: the text there is not the field's name (name guard)", async () => {
  const found = await chain("return buildKeyed();", "buildKeyed()", "{ total: number }");
  assert.equal(found.planned, true, "the compiler named a field");
  assert.equal(found.cause, undefined);
});

test("a field two declarations hold is no cause: the compiler names two places (exactly-one rule)", async () => {
  const found = await chain("{ item: pickTagged(flag) }", "{ item: pickTagged(flag) }", "{ item: { id: string; tag: number } }");
  assert.equal(found.planned, true);
  assert.equal(found.cause, undefined);
});

test("a whole-type mismatch has no field path, so nothing is asked and nothing is marked", async () => {
  const found = await chain('return "plain text";', '"plain text"', "{ total: number }");
  assert.equal(found.planned, false);
  assert.equal(found.lookups, 0);
  assert.equal(found.cause, undefined);
});

test("a place in the compiler's own library is no cause", async () => {
  const found = await chain("return buildStamp();", "buildStamp()", "{ getTime: string }");
  assert.equal(found.planned, true);
  assert.equal(found.cause, undefined);
});

test("the compiler's nested form ('The types of 'a.b' are incompatible') is read by no one yet: no cause, route line only", async () => {
  const found = await chain("{ ok: true, summary: buildTotals() }", "{ ok: true, summary: buildTotals() }", "{ ok: boolean; summary: { count: number; total: number } }");
  assert.match(found.message, /The types of 'summary\.total' are incompatible/);
  assert.equal(found.planned, false);
});

test("a lookup that outlasts the answer's budget gives no cause and does not hang the answer", async () => {
  const slow: NonNullable<Ts7Lsp["locate"]> = () => new Promise(() => undefined);
  const file = path.join(cwd, "routes.ts");
  const text = texts.get(file)!;
  const inner = "{ ok: true, summary: buildTotals() }";
  const start = text.indexOf(inner);
  const ov = overlay(file, text, [{ n: 0, value: { file: "routes.ts", start, end: start + inner.length }, groups: [{ type: "{ ok: boolean; summary: { count: number; total: number } }" }] }], WIRE, "clean");
  const plan = probePlan("Type 'X' is not assignable to type 'O0_0'.\n  Types of property 'summary' are incompatible.\n    Types of property 'total' are incompatible.\n      Type 'string' is not assignable to type 'number'.")!;
  const probe = probeOverlay(ov, [{ k: "0_0", expr: plan.expr }]);
  const began = Date.now();
  const made = await causesOf({ locate: slow, file, probe, positionAt: (o) => positionAt(probe.text, o), spot: () => null, deadline: Date.now() + 60 }, new Map([["0_0", plan]]));
  assert.equal(made.size, 0);
  assert.ok(Date.now() - began < 1_000, "gave up near the budget");
});
