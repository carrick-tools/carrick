// The name line's gate (F1): said only when the similar answer lists the declaration,
// by the printed block when it holds that row, else as a line with what it does.

import assert from "node:assert/strict";
import test from "node:test";
import type { CheckResult } from "../src/contract.ts";
import type { FactOutcome } from "../src/facts/lines.ts";
import type { NameCandidate } from "../src/facts/rules/same-name.ts";
import { sameNameGate } from "../src/hook/same-name-gate.ts";
import type { SimilarBlock } from "../src/hook/similar.ts";
import "./helpers.ts";

const EDITED = "/w/api/src/hook.ts";

const candidate = (repo: string, file: string, holds: NameCandidate["holds"] = () => null): NameCandidate => ({
  key: "name::readStdin",
  text: `a function named readStdin is declared at ${repo}/${file}:3`,
  named: [`/w/${repo}/${file}`],
  holds,
  name: "readStdin",
  repo,
  top: `/w/${repo}`,
  file,
  edited: EDITED,
});

const answer = (rows: Array<{ name: string; repo: string; file: string; intent?: string }>): CheckResult =>
  ({
    schema: "carrick.check/0",
    file: "src/hook.ts",
    items: [],
    recheck: { ran: "none", new_functions: [{ name: "readStdin", line: 6, end_line: 8, similar: rows.map((row) => ({ ...row, line: 3, end_line: 5, score: 0.9, exported: true, called_from: 0 })) }] },
  }) as unknown as CheckResult;

function gate(pending: NameCandidate[], result: CheckResult | null, block: SimilarBlock | null = null, limit = 3) {
  const claims: FactOutcome["claims"] = {};
  const stops: Record<string, number> = {};
  const out = sameNameGate(pending, { resultOf: (file) => (file === EDITED ? result : null), blockOf: () => block, limit, now: 1, claims, stops });
  return { ...out, claims, stops };
}

test("same job: the line, with the intent, claimed", () => {
  const out = gate([candidate("web", "src/stdin.ts")], answer([{ name: "readStdin", repo: "web", file: "src/stdin.ts", intent: "Reads stdin." }]));
  assert.deepEqual(out.lines, ["a function named readStdin is declared at web/src/stdin.ts:3; it may do the same job: Reads stdin."]);
  assert.deepEqual(Object.keys(out.claims), ["name::readStdin"]);
});

test("same job, no intent: the line without one", () => {
  const out = gate([candidate("web", "src/stdin.ts")], answer([{ name: "readStdin", repo: "web", file: "src/stdin.ts" }]));
  assert.deepEqual(out.lines, ["a function named readStdin is declared at web/src/stdin.ts:3; it may do the same job"]);
});

test("different job: the answer lists other functions, or the same name in another file: silent, counted", () => {
  const other = gate([candidate("web", "src/stdin.ts")], answer([{ name: "readAll", repo: "web", file: "src/stdin.ts" }, { name: "readStdin", repo: "web", file: "src/old.ts" }]));
  assert.deepEqual(other.lines, []);
  assert.deepEqual(other.claims, {});
  assert.deepEqual(other.stops, { other_job: 1 });
});

test("nothing compared (no answer, or the answer does not hold the function): the line, labelled, claimed", () => {
  const LABELLED = "a function named readStdin is declared at web/src/stdin.ts:3 (same name; what the two do was not compared)";
  const none = gate([candidate("web", "src/stdin.ts")], null);
  assert.deepEqual(none.lines, [LABELLED]);
  assert.deepEqual(Object.keys(none.claims), ["name::readStdin"]);
  const elsewhere = answer([]);
  (elsewhere.recheck!.new_functions![0] as { name: string }).name = "readAll";
  const block: SimilarBlock = { text: "block", key: "lead::x", name: "readStdin", file: "src/hook.ts" };
  assert.deepEqual(gate([candidate("web", "src/stdin.ts")], elsewhere, block).lines, [LABELLED]);
  assert.equal(block.sameName, undefined);
});

test("the repo joins by the fact file's name or the checkout folder's, case-blind", () => {
  const byFolder = { ...candidate("acme/web", "src/stdin.ts"), top: "/w/Web" };
  assert.equal(gate([byFolder], answer([{ name: "readStdin", repo: "web", file: "src/stdin.ts" }])).lines.length, 1);
  assert.equal(gate([candidate("WEB", "src/stdin.ts")], answer([{ name: "readStdin", repo: "web", file: "src/stdin.ts" }])).lines.length, 1);
});

test("a printed block that holds the row says it: no line, no claim, the line kept for the cap", () => {
  const block: SimilarBlock = { text: "block", key: "lead::x", name: "readStdin", file: "src/hook.ts" };
  const out = gate([candidate("web", "src/stdin.ts")], answer([{ name: "readStdin", repo: "web", file: "src/stdin.ts" }]), block);
  assert.deepEqual(out.lines, []);
  assert.deepEqual(out.claims, {});
  assert.deepEqual(block.sameName, ["a function named readStdin is declared at web/src/stdin.ts:3; it may do the same job"]);
});

test("a failed check moves to the next listed declaration; one line per key; the limit holds", () => {
  const rows = answer([{ name: "readStdin", repo: "api", file: "src/io.ts" }, { name: "readStdin", repo: "web", file: "src/stdin.ts" }]);
  const out = gate([candidate("api", "src/io.ts", () => "peer_changed"), candidate("web", "src/stdin.ts"), candidate("web", "src/stdin.ts")], rows);
  assert.deepEqual(out.lines, ["a function named readStdin is declared at web/src/stdin.ts:3; it may do the same job"]);
  assert.deepEqual(out.stops, { peer_changed: 1 });
  assert.deepEqual(gate([candidate("web", "src/stdin.ts")], rows, null, 0).lines, []);
});
