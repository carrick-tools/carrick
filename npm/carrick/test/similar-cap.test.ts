// carrick#5172: one hook result never exceeds what the harness passes whole.
// A Write of a new file with many functions that each have candidates used to
// print every block, and the host swapped the result for a stub. `fitHookText`
// is the one join every carrier uses: words first, blocks after, the last
// blocks left out whole and named in one sentence.

import assert from "node:assert/strict";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import test from "node:test";
import type { CheckResult, SimilarFunction } from "../src/contract.ts";
import { editFlow } from "../src/hook/edit-flow.ts";
import { deliverLate, printLateOnly } from "../src/hook/late.ts";
import { enqueue, lockPath } from "../src/hook/rechecks.ts";
import { sessionsDir } from "../src/hook/reuse.ts";
import { fitHookText, HOOK_TEXT_CAP_BYTES, similarLines, type SimilarBlock } from "../src/hook/similar.ts";
import type { FactOutcome } from "../src/facts/lines.ts";
import type { FactStore } from "../src/facts/store.ts";
import "./helpers.ts";

const FUNCTIONS = 20;
const FACT_LINE = "`loadOrder` is called from web/src/page.ts:3.";
const bytes = (text: string): number => Buffer.byteLength(text, "utf8");

/** One row with an intent of about 200 characters and a signature of about 120. */
function similarRow(n: number): SimilarFunction {
  return {
    name: `existing${n}`,
    repo: "app",
    file: `src/lib/existing${n}.ts`,
    line: 10 + n,
    end_line: 30 + n,
    score: 0.8,
    signature: `(${"argument: string, ".repeat(6)}last: number) => Promise<string>`.slice(0, 120),
    exported: true,
    called_from: 3,
    intent: "Turns the given input into a normalised value after checking every field, and returns the same text again. ".repeat(2),
  };
}

/** The binary's answer for a file that adds `count` functions, each with 6 candidates (about 2.2 KB a block). */
function answerFor(root: string, count: number, file = "a.ts"): CheckResult {
  return {
    schema: "carrick.check/0",
    repo: root,
    file,
    service: "app",
    stale: false,
    items: [],
    recheck: {
      ran: "extraction",
      elapsed_ms: 5,
      new_functions: Array.from({ length: count }, (_, i) => ({ name: `made${i}`, line: i + 1, end_line: i + 3, similar: [1, 2, 3, 4, 5, 6].map(similarRow) })),
    },
  } as unknown as CheckResult;
}

function block(name: string, size: number, file = "a.ts"): SimilarBlock {
  return { text: `block ${name} ${"x".repeat(size)}`, key: `k::${name}`, name, file };
}

function scratch(t: test.TestContext): { root: string; home: string } {
  const base = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), "cap-")));
  const home = path.join(base, "home");
  const root = path.join(base, "ws");
  fs.mkdirSync(home, { recursive: true });
  fs.mkdirSync(path.join(root, ".carrick"), { recursive: true });
  fs.mkdirSync(path.dirname(lockPath(root)), { recursive: true });
  // A live runner holds the lock, so the queue never starts one.
  fs.writeFileSync(lockPath(root), JSON.stringify({ pid: process.pid, started: new Date().toISOString(), touched: new Date().toISOString() }));
  fs.writeFileSync(path.join(root, "a.ts"), "export const a = 1;\n");
  const priors = { HOME: process.env["HOME"], CARRICK_COMPILER_LINES: process.env["CARRICK_COMPILER_LINES"] };
  process.env["HOME"] = home;
  process.env["CARRICK_COMPILER_LINES"] = "0";
  t.after(() => {
    for (const [name, value] of Object.entries(priors)) {
      if (value === undefined) delete process.env[name];
      else process.env[name] = value;
    }
    fs.rmSync(base, { recursive: true, force: true });
  });
  return { root, home };
}

/** What `fn` writes to stdout, parsed as the hook's one JSON object; "" when it writes nothing. */
async function additionalContext(fn: () => Promise<void>): Promise<string> {
  const write = process.stdout.write.bind(process.stdout);
  let out = "";
  process.stdout.write = ((chunk: string | Uint8Array) => {
    out += chunk.toString();
    return true;
  }) as typeof process.stdout.write;
  try {
    await fn();
  } finally {
    process.stdout.write = write;
  }
  return out === "" ? "" : (JSON.parse(out) as { hookSpecificOutput: { additionalContext: string } }).hookSpecificOutput.additionalContext;
}

test("a Write of a new file with twenty candidate-bearing functions stays under the cap, fact line first, with the left-out sentence last", async (t) => {
  const { root } = scratch(t);
  const file = path.join(root, "a.ts");
  const outcome: FactOutcome = { lines: [FACT_LINE], used: [], claims: {}, stale: false, callersRead: [], present: true, stops: {}, sameName: [], ms: 1 };
  const run = {
    openFacts: async () => ({ close() {} }) as unknown as FactStore,
    factLines: async () => outcome,
    probeEdits: async () => ({ results: [answerFor(root, FUNCTIONS)], failure: null, ms: 1 }),
  } as unknown as NonNullable<Parameters<typeof editFlow>[0]["run"]>;
  const text = await additionalContext(() =>
    editFlow({ cwd: root, session: "cap-edit", channel: "hook", run, added: new Map([[file, { whole: true }]]) }, [file]),
  );
  assert.ok(bytes(text) <= HOOK_TEXT_CAP_BYTES, `${bytes(text)} bytes`);
  assert.ok(text.indexOf(FACT_LINE) < text.indexOf("`made0` may already exist"), "the fact line comes before the first block");
  const left = /Carrick: (\d+) more new functions in a\.ts may already exist: `made(\d+)`/.exec(text);
  assert.ok(left, text);
  const kept = text.match(/may already exist\. Existing functions/g)?.length ?? 0;
  assert.equal(kept + Number(left[1]), FUNCTIONS);
  assert.equal(Number(left[2]), kept, "the left-out list starts where the kept blocks end");
  assert.ok(text.endsWith("`carrick check a.ts --recheck --no-rescan --json` lists them under `recheck.new_functions[].similar`."), text.slice(-300));
});

test("fitHookText: a result under the cap prints every part, strings first; the join is byte for byte today's text", () => {
  const a = block("a", 100);
  const b = block("b", 100);
  assert.equal(fitHookText([a, b]), `${a.text}\n\n${b.text}`);
  assert.equal(fitHookText(["words", a]), `words\n\n${a.text}`);
  assert.equal(fitHookText([a, "words"]), `words\n\n${a.text}`, "blocks print after every other part");
});

test("fitHookText: twenty blocks and a 4 KB string keep the string whole and the kept blocks a prefix", () => {
  const words = "w".repeat(4_000);
  const blocks = Array.from({ length: 20 }, (_, i) => block(`f${i}`, 2_200));
  const text = fitHookText([words, ...blocks]);
  assert.ok(bytes(text) <= HOOK_TEXT_CAP_BYTES);
  assert.ok(text.startsWith(words), "the string part is whole");
  const kept = blocks.filter((one) => text.includes(one.text));
  assert.deepEqual(kept, blocks.slice(0, kept.length));
  assert.match(text, new RegExp(`Carrick: ${20 - kept.length} more new functions in a\\.ts may already exist: \`f${kept.length}\``));
});

test("fitHookText: more than five left out names five and counts the rest; several files each get the command", () => {
  const blocks = Array.from({ length: 12 }, (_, i) => block(`f${i}`, 2_200, i % 2 === 0 ? "a.ts" : "b.ts"));
  const text = fitHookText(blocks);
  const kept = blocks.filter((one) => text.includes(one.text)).length;
  const left = 12 - kept;
  assert.ok(left > 5);
  assert.match(text, new RegExp(`${left} more new functions in [ab]\\.ts, [ab]\\.ts may already exist: \`f${kept}\`.* and ${left - 5} more\\. `));
  assert.match(text, /`carrick check a\.ts --recheck --no-rescan --json`/);
  assert.match(text, /`carrick check b\.ts --recheck --no-rescan --json`/);
});

test("fitHookText: strings alone over the cap drop every block, keep every string and log it", () => {
  const logged: string[] = [];
  const words = "w".repeat(HOOK_TEXT_CAP_BYTES + 10);
  const text = fitHookText([words, block("a", 10)], (...parts) => logged.push(parts.join(" ")));
  assert.ok(text.startsWith(words));
  assert.match(text, /^.*1 more new function in a\.ts may already exist: `a`\. Its list was left out .*; `carrick check a\.ts --recheck --no-rescan --json` lists it under /s);
  assert.deepEqual(logged, [`hook text over cap: ${bytes(text)}`]);
});

test("in a linked worktree the left-out sentence and its command name the file as the agent's folder sees it", () => {
  // `result.repo` is the main checkout; the edit is under the linked worktree the agent runs in.
  const main = "/w/main";
  const worktree = `${main}/.claude/worktrees/feature`;
  const edited = `${worktree}/npm/hook/new.ts`;
  const found = similarLines(answerFor(main, FUNCTIONS, "npm/hook/new.ts"), "npm/hook/new.ts", worktree, () => true, undefined, { whole: true }, edited);
  const text = fitHookText(found.blocks);
  assert.match(text, /more new functions in npm\/hook\/new\.ts may already exist/);
  assert.match(text, /`carrick check npm\/hook\/new\.ts --recheck --no-rescan --json`/);
  assert.doesNotMatch(text, /\.\.\//);
});

test("a late answer carrying twenty blocks, printed alone, stays under the cap and names the rest", async (t) => {
  const { root, home } = scratch(t);
  const file = path.join(root, "a.ts");
  const [entry] = enqueue(root, "cap-late", [file], Date.now(), { home });
  const at = new Date().toISOString();
  const answer = {
    seq: entry!.seq,
    session: "cap-late",
    file,
    relative: "a.ts",
    root,
    state: "answered",
    enqueued_at: at,
    started_at: at,
    finished_at: at,
    cwd: root,
    added: { whole: true },
    result: answerFor(root, FUNCTIONS),
  };
  fs.writeFileSync(path.join(sessionsDir(home), `cap-late.recheck.${entry!.seq}.answer.json`), `${JSON.stringify(answer)}\n`);
  const text = await additionalContext(() => printLateOnly("cap-late"));
  assert.ok(text !== "", "the late answer is printed");
  assert.ok(bytes(text) <= HOOK_TEXT_CAP_BYTES, `${bytes(text)} bytes`);
  assert.match(text, /Carrick: \d+ more new functions in a\.ts may already exist: `made\d+`/);
  assert.deepEqual(deliverLate("cap-late", Date.now(), new Set(), home), [], "a left-out block stays claimed: it is not offered again");
});

test("fitHookText (F1): a block the cap leaves out has its same-name line printed in its place; a kept block's is not", () => {
  const words = "w".repeat(4_000);
  const blocks = Array.from({ length: 4 }, (_, i) => ({ ...block(`f${i}`, 2_200), sameName: [`a function named f${i} is declared at web/src/f${i}.ts:3; it may do the same job`] }));
  const text = fitHookText([words, ...blocks]);
  assert.ok(bytes(text) <= HOOK_TEXT_CAP_BYTES);
  const kept = blocks.filter((one) => text.includes(one.text));
  assert.ok(kept.length > 0 && kept.length < blocks.length);
  for (const one of blocks) {
    const said = text.includes(one.sameName[0]!);
    assert.equal(said, !kept.includes(one), one.name);
  }
});
