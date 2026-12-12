/**
 * The tsrs engine answers `infer` exactly as TypeScript 6 does (READY-tsrs-infer
 * T3): the same requests on the fixture project `fixtures/tsrs-parity` (written
 * for this; no benchmark code), once with `CARRICK_TYPE_ENGINE=ts6` and once
 * with `=tsrs`, give equal responses, every field but the timing; and the tsrs
 * run says it answered on tsrs, with no fall-back. A signal hands back only the
 * question it was raised in, and the answers stay equal.
 *
 * The fixture covers string-literal unions, generics with defaults, a class
 * hierarchy, a function with properties, promise chains, a barrel re-export,
 * a JSX component, an enum, an index signature, a mapped and a conditional
 * type, optional and nullable fields, and a type from a file the reading's
 * file does not import (printed `import("<file>").Level`). The unwidened reading
 * rewrites and restores files, so the request also crosses program generations.
 *
 * Needs the built addon (`CARRICK_TSRS_ADDON`), so it runs in CI's tsrs bridge
 * job and is skipped elsewhere; with the addon, it needs Deno (the engine is
 * Deno-only, `not_deno` otherwise). Every field is compared as is: the print form
 * (the module a print names, the quotes) is the same on both engines (T4).
 */

import { describe, it, before, after } from 'node:test';
import * as assert from 'node:assert';
import * as fs from 'node:fs';
import * as os from 'node:os';
import * as path from 'node:path';
import { spawnSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';
import { TYPE_ENGINE_ENV } from '../src/tsrs-shadow.js';
import { TSRS_ADDON_ENV } from '../src/tsrs-addon.js';
import { ENGINE_WAIT_MS, SidecarClient } from './helpers.js';

const hasDeno = spawnSync('deno', ['--version']).status === 0;
const addon = process.env[TSRS_ADDON_ENV];
const FIXTURE = path.join(path.dirname(fileURLToPath(import.meta.url)), '..', '..', 'test', 'fixtures', 'tsrs-parity');

interface Inferred {
  alias: string;
  type_string?: string;
  [field: string]: unknown;
}
interface Frame {
  status: string;
  inferred_types?: Inferred[];
  errors?: string[];
  infer_timing?: unknown;
}

const requests = (repo: string) => {
  const handlers = path.join(repo, 'lib', 'handlers.ts');
  const view = path.join(repo, 'lib', 'view.tsx');
  const unwidened = path.join(repo, 'lib', 'unwidened.ts');
  const fn = (file: string, line: number, alias: string, kind = 'function_return') => ({
    file_path: file,
    line_number: line,
    infer_kind: kind,
    alias,
  });
  return [
    fn(handlers, 4, 'statuses'),
    fn(handlers, 9, 'page_of'),
    fn(handlers, 13, 'pets'),
    fn(handlers, 17, 'load_later'),
    fn(handlers, 17, 'load_later_sig', 'signature_return'),
    fn(handlers, 22, 'counter', 'variable'),
    fn(handlers, 24, 'settings'),
    fn(handlers, 28, 'unwrapped'),
    fn(handlers, 32, 'maybe'),
    fn(handlers, 36, 'speak'),
    fn(view, 1, 'badge'),
    fn(view, 5, 'badge_props'),
    fn(path.join(repo, 'lib', 'yard.ts'), 3, 'yard'),
    fn(path.join(repo, 'lib', 'yard.ts'), 7, 'ranked'),
    // An interface extending a DOM interface that extends another: the order of the inherited members (#5436).
    fn(path.join(repo, 'lib', 'gateway.ts'), 7, 'gateway'),
    // The unwidened reading's cases (T5): a conditional of two literals in a callee with an inferred return, a
    // callee in a vendored folder (its specifiers pinned by the shadow), and a literal the marking would taint.
    fn(unwidened, 7, 'switch_label'),
    fn(unwidened, 11, 'tone_of'),
    fn(unwidened, 15, 'pick_mode'),
  ];
};

/** Two functions in files the fixture's Deno config excludes: the inferrer loads them only when a question names them. */
const outside = (repo: string) => [
  { file_path: path.join(repo, 'scripts', 'report.ts'), line_number: 3, infer_kind: 'function_return', alias: 'outside_report' },
  { file_path: path.join(repo, 'scripts', 'tally.ts'), line_number: 3, infer_kind: 'function_return', alias: 'outside_tally' },
];

describe('the tsrs engine answers infer as TypeScript 6 does', { skip: !addon }, () => {
  let repo: string;
  let sandbox: string;
  let tmp: string;

  before(() => {
    // With the addon handed in, a missing Deno is a broken run, not a skip.
    assert.ok(hasDeno, 'CARRICK_TSRS_ADDON is set but deno is not installed');
    sandbox = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), 'carrick-tsrs-parity-')));
    repo = path.join(sandbox, 'repo');
    tmp = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), 'carrick-tsrs-parity-tmp-')));
    fs.cpSync(FIXTURE, repo, { recursive: true });
    // Files the Deno config excludes (a script folder): the program the shadow is written from lacks them, and a
    // question that names one makes the inferrer load it mid-request (#5431).
    const config = path.join(repo, 'deno.json');
    fs.writeFileSync(config, JSON.stringify({ ...JSON.parse(fs.readFileSync(config, 'utf8')), exclude: ['scripts/'] }, null, 2) + '\n');
    fs.mkdirSync(path.join(repo, 'scripts'));
    fs.writeFileSync(
      path.join(repo, 'scripts', 'report.ts'),
      "import { listStatuses } from '../lib/handlers.ts';\n\nexport function report(open: boolean) {\n  return { mode: open ? 'open' : 'shut', state: listStatuses(open) };\n}\n"
    );
    fs.writeFileSync(
      path.join(repo, 'scripts', 'tally.ts'),
      "export const count = 3;\n\nexport function tally(open: boolean) {\n  return { mode: open ? 'open' : 'shut', count };\n}\n"
    );
    // A package outside the project's folder is vendored: the shadow lays it out beside the project's own files
    // and pins its specifiers (`fixture-units` is an import-map name no own file uses, so only the pin reaches
    // it), and a reading that marks its literals rewrites it. (A `node_modules` package is
    // never rewritten: the reading leaves it alone.)
    const tone = path.join(sandbox, 'shared', 'tone');
    fs.mkdirSync(tone, { recursive: true });
    fs.writeFileSync(path.join(tone, 'units.ts'), "export const degrees = 'celsius';\n");
    fs.writeFileSync(
      path.join(tone, 'index.ts'),
      "import { degrees } from 'fixture-units';\n\nexport function warmth(open: boolean) {\n  return { word: open ? 'warm' : 'cold', unit: degrees };\n}\n"
    );
    const installed = spawnSync('deno', ['install', '--node-modules-dir=none'], { cwd: repo, encoding: 'utf8' });
    assert.equal(installed.status, 0, installed.stderr);
  });

  after(() => {
    fs.rmSync(sandbox, { recursive: true, force: true });
    fs.rmSync(tmp, { recursive: true, force: true });
  });

  const run = async (
    engine: 'ts6' | 'tsrs',
    extra: NodeJS.ProcessEnv = {},
    inferences = 1,
    batches: readonly object[][] = []
  ): Promise<{ frame: Frame; frames: Frame[]; stderr: string }> => {
    const client = new SidecarClient();
    await client.start({ ...process.env, [TYPE_ENGINE_ENV]: engine, [TSRS_ADDON_ENV]: addon, TMPDIR: tmp, ...extra });
    try {
      await client.send({ action: 'init', request_id: 'init', repo_root: repo }, ENGINE_WAIT_MS);
      const frames: Frame[] = [];
      for (let i = 0; i < inferences; i++) {
        frames.push(await client.send<Frame>({ action: 'infer', request_id: `infer-${i}`, requests: batches[i] ?? requests(repo) }, ENGINE_WAIT_MS));
      }
      return { frame: frames[0], frames, stderr: client.stderr() };
    } finally {
      await client.stop();
    }
  };

  it('gives equal responses under both engines, with no fall-back', async () => {
    const ts6 = await run('ts6');
    const tsrs = await run('tsrs');
    assert.strictEqual(ts6.frame.status, 'success', JSON.stringify(ts6.frame.errors));
    assert.match(tsrs.stderr, /infer engine: tsrs \(/, `no tsrs engine line in:\n${tsrs.stderr.split('\n').filter((l) => /engine|tsrs/.test(l)).join('\n')}`);
    assert.doesNotMatch(tsrs.stderr, /infer engine: ts6/);
    // The session's counters reach the log: calls per method with their time, and the re-anchorings.
    assert.match(tsrs.stderr, /tsrs bridge: \d+ call\(s\), \d+ms in the engine, \d+ms across the addon boundary, \d+ build\(s\); re-anchored \d+ handle\(s\)/);
    assert.match(tsrs.stderr, /tsrs bridge method: \S+ count=\d+ us=\d+/);
    const answers = (f: Frame) => new Map((f.inferred_types ?? []).map((t) => [t.alias, t]));
    const want = answers(ts6.frame);
    const got = answers(tsrs.frame);
    assert.deepStrictEqual([...got.keys()].sort(), [...want.keys()].sort());
    for (const [alias, answer] of want) assert.deepStrictEqual(got.get(alias), answer, alias);
    assert.deepStrictEqual(tsrs.frame.errors, ts6.frame.errors);
    // The unwidened pass is what the fixture's last three requests are for: it must have made readings, dropped
    // the tainted one, and run on tsrs without TypeScript 6 building a program for the rewrites (READY-tsrs-infer T5).
    const reading = (f: Frame, alias: string) => (f.inferred_types ?? []).find((t) => t.alias === alias)?.unwidened_type_string;
    for (const alias of ['switch_label', 'tone_of']) {
      assert.ok(reading(ts6.frame, alias), `${alias} has no unwidened reading on TypeScript 6`);
      assert.strictEqual(reading(tsrs.frame, alias), reading(ts6.frame, alias), alias);
    }
    assert.strictEqual(reading(ts6.frame, 'pick_mode'), undefined, 'the tainted reading is published');
    assert.match(ts6.stderr, /lib\/unwidened\.ts:15 dropped: marking its literals added a diagnostic/);
    assert.match(tsrs.stderr, /Unwidened reading of responses: \d+ planned, [1-9]\d* taken/);
    assert.match(
      tsrs.stderr,
      new RegExp(
        `infer engine: tsrs \\(\\d+ bridge call\\(s\\), 0 TypeScript 6 program build\\(s\\) in the unwidened pass\\) ` +
          `${requests(repo).length} question\\(s\\) on tsrs, 0 handed back to ts6, 0 unwidened reading\\(s\\) handed back; signals: none`
      )
    );
    assert.doesNotMatch(tsrs.stderr, /fall-back response saved/);
    // The fixture must reach the readings it was written for, or the equality above is vacuous.
    assert.ok((ts6.frame.inferred_types ?? []).length >= 10, `answers: ${(ts6.frame.inferred_types ?? []).length}`);
  });

  it('reads the restored text on the request after a rewrite', async () => {
    // The unwidened pass restores each file it rewrote: the bridge's generation must follow, or the next request
    // reads the marked text and answers narrower types than it published.
    const twice = await run('tsrs', {}, 2);
    assert.strictEqual([...twice.stderr.matchAll(/infer engine: tsrs \(/g)].length, 2, twice.stderr.split('\n').filter((l) => /engine/.test(l)).join('\n'));
    assert.doesNotMatch(twice.stderr, /infer engine: ts6/);
    assert.deepStrictEqual(twice.frames[1].inferred_types, twice.frames[0].inferred_types);
    assert.ok((twice.frames[0].inferred_types ?? []).some((t) => t.unwidened_type_string !== undefined));
  });

  /** The counts the engine line gives after its `(...)`: questions on tsrs, handed back, readings handed back, signals. */
  const engineCounts = (stderr: string, engine: 'tsrs' | 'ts6'): string[] =>
    [...stderr.matchAll(new RegExp(`infer engine: ${engine} \\(.*?\\) (\\d+ question.*)`, 'g'))].map((m) => m[1]);

  it('hands back only the question a signal comes in, mid-request', async () => {
    // The hand-back reads that question again on the same project and inferrer, on TypeScript 6: nothing tsrs
    // handed out, and no file a reading rewrote, may leak into its answer, and the other questions keep theirs.
    const ts6 = await run('ts6');
    const n = requests(repo).length;
    // The fixture's bridge calls 1 to about 1,900 are the request loop, the rest (to about 2,700) the unwidened
    // pass: 2100 and 2500 land in its re-reads, after the rewrite, with generations built and files rewritten.
    const inLoop = `${n - 1} question(s) on tsrs, 1 handed back to ts6, 0 unwidened reading(s) handed back; signals: forced_at_call=1`;
    const inPass = `${n} question(s) on tsrs, 0 handed back to ts6, 1 unwidened reading(s) handed back; signals: forced_at_call=1`;
    for (const [at, want] of [['40', inLoop], ['400', inLoop], ['1200', inLoop], ['2100', inPass], ['2500', inPass]]) {
      const fell = await run('tsrs', { CARRICK_TSRS_FALLBACK_AT: at, CARRICK_TSRS_KEEP_FALLBACK: '1' });
      assert.deepStrictEqual(fell.frame.inferred_types, ts6.frame.inferred_types, at);
      assert.deepStrictEqual(fell.frame.errors, ts6.frame.errors, at);
      assert.doesNotMatch(fell.stderr, /infer engine: ts6/, at);
      // Exactly one hand-back, and only the signal's name: no file name or detail.
      const counts = engineCounts(fell.stderr, 'tsrs');
      assert.deepStrictEqual(counts, [want], at);
      // The response the hand-back gave is kept in the run's temp folder, and the log names the file.
      const saved = /fall-back response saved to (\S+)/.exec(fell.stderr)?.[1];
      assert.ok(saved?.startsWith(tmp), `no saved response path under ${tmp} in:\n${fell.stderr}`);
      const kept = JSON.parse(fs.readFileSync(saved as string, 'utf8')) as { signal: string; response: unknown };
      assert.match(kept.signal, /forced_at_call/);
      assert.ok(Array.isArray(kept.response) && kept.response.length > 0, 'the saved response holds the answers');
    }
  });

  it('reads a question tsrs cannot answer on TypeScript 6 in every phase, and no other', async () => {
    // A case tsrs does not cover signals every time the question is read: in the request loop and again at its
    // unwidened re-read. Only that question goes to TypeScript 6, and the next request (without it) in the same
    // process hands back nothing: no TypeScript 6 object the hand-back made reaches a later tsrs answer.
    const ts6 = await run('ts6');
    const all = requests(repo);
    const n = all.length;
    for (const alias of ['statuses', 'switch_label', 'yard']) {
      const rest = all.filter((r) => r.alias !== alias);
      const client = new SidecarClient();
      await client.start({ ...process.env, [TYPE_ENGINE_ENV]: 'tsrs', [TSRS_ADDON_ENV]: addon, TMPDIR: tmp, CARRICK_TSRS_FALLBACK_ALIAS: alias });
      try {
        await client.send({ action: 'init', request_id: 'init', repo_root: repo }, ENGINE_WAIT_MS);
        const first = await client.send<Frame>({ action: 'infer', request_id: 'with', requests: all }, ENGINE_WAIT_MS);
        const second = await client.send<Frame>({ action: 'infer', request_id: 'without', requests: rest }, ENGINE_WAIT_MS);
        assert.deepStrictEqual(first.inferred_types, ts6.frame.inferred_types, alias);
        assert.deepStrictEqual(first.errors, ts6.frame.errors, alias);
        assert.deepStrictEqual(second.inferred_types, ts6.frame.inferred_types?.filter((t) => t.alias !== alias), alias);
        const counts = engineCounts(client.stderr(), 'tsrs');
        assert.strictEqual(counts.length, 2, `${alias}: ${client.stderr().split('\n').filter((l) => /infer engine/.test(l)).join('\n')}`);
        assert.match(
          counts[0],
          new RegExp(`^${n - 1} question\\(s\\) on tsrs, 1 handed back to ts6, (\\d+) unwidened reading\\(s\\) handed back; signals: forced_for_question=\\d+$`),
          alias
        );
        assert.strictEqual(counts[1], `${n - 1} question(s) on tsrs, 0 handed back to ts6, 0 unwidened reading(s) handed back; signals: none`, alias);
        assert.doesNotMatch(client.stderr(), /infer engine: ts6/, alias);
      } finally {
        await client.stop();
      }
    }
  });

  it('hands back the whole request at once on a signal that leaves the engine unusable', async () => {
    const ts6 = await run('ts6');
    const n = requests(repo).length;
    for (const at of ['40', '1200']) {
      const fell = await run('tsrs', { CARRICK_TSRS_FALLBACK_ENGINE_AT: at, CARRICK_TSRS_KEEP_FALLBACK: '1' });
      assert.deepStrictEqual(fell.frame.inferred_types, ts6.frame.inferred_types, at);
      assert.deepStrictEqual(fell.frame.errors, ts6.frame.errors, at);
      assert.doesNotMatch(fell.stderr, /infer engine: tsrs/, at);
      assert.deepStrictEqual(
        engineCounts(fell.stderr, 'ts6'),
        [`0 question(s) on tsrs, ${n} handed back to ts6, 0 unwidened reading(s) handed back; signals: forced_engine_at_call=1`],
        at
      );
      assert.match(fell.stderr, /infer engine: ts6 \(forced_engine_at_call\) /, at);
      assert.match(fell.stderr, /infer engine: the hand-back signal was raised in a question/, at);
    }
  });

  it('keeps a request on tsrs when a question names a file the Deno config does not list', async () => {
    const all = [...requests(repo), ...outside(repo)];
    const ts6 = await run('ts6', {}, 1, [all]);
    const tsrs = await run('tsrs', {}, 1, [all]);
    assert.strictEqual(ts6.frame.status, 'success', JSON.stringify(ts6.frame.errors));
    const answers = (f: Frame) => new Map((f.inferred_types ?? []).map((t) => [t.alias, t]));
    const want = answers(ts6.frame);
    const got = answers(tsrs.frame);
    assert.deepStrictEqual([...got.keys()].sort(), [...want.keys()].sort());
    for (const [alias, answer] of want) assert.deepStrictEqual(got.get(alias), answer, alias);
    for (const alias of ['outside_report', 'outside_tally']) {
      assert.ok(want.get(alias)?.unwidened_type_string, `${alias} has no unwidened reading on TypeScript 6`);
      assert.strictEqual(got.get(alias)?.unwidened_type_string, want.get(alias)?.unwidened_type_string, alias);
    }
    assert.match(
      tsrs.stderr,
      new RegExp(
        `infer engine: tsrs \\(\\d+ bridge call\\(s\\), 0 TypeScript 6 program build\\(s\\) in the unwidened pass\\) ` +
          `${all.length} question\\(s\\) on tsrs, 0 handed back to ts6, 0 unwidened reading\\(s\\) handed back; signals: none`
      ),
      tsrs.stderr.split('\n').filter((l) => /infer engine/.test(l)).join('\n')
    );
  });

  it('keeps the next request on tsrs after one that named such a file', async () => {
    const ts6 = await run('ts6');
    const twice = await run('tsrs', {}, 2, [[...requests(repo), ...outside(repo)], requests(repo)]);
    const lines = twice.stderr.split('\n').filter((l) => /infer engine/.test(l)).join('\n');
    assert.strictEqual([...twice.stderr.matchAll(/infer engine: tsrs \(/g)].length, 2, lines);
    assert.doesNotMatch(twice.stderr, /infer engine: ts6/, lines);
    assert.deepStrictEqual(twice.frames[1].inferred_types, ts6.frame.inferred_types);
  });

  it('writes the shadow again for a later request that names a new such file', async () => {
    const all = [...requests(repo), ...outside(repo)];
    const ts6 = await run('ts6', {}, 1, [all]);
    const late = await run('tsrs', {}, 2, [requests(repo), all]);
    const lines = late.stderr.split('\n').filter((l) => /infer engine|shadow/.test(l)).join('\n');
    assert.strictEqual([...late.stderr.matchAll(/infer engine: tsrs \(/g)].length, 2, lines);
    assert.doesNotMatch(late.stderr, /infer engine: ts6/, lines);
    assert.strictEqual([...late.stderr.matchAll(/tsrs shadow written again: [1-9]\d* file\(s\)/g)].length, 1, lines);
    assert.deepStrictEqual(late.frames[1].inferred_types, ts6.frame.inferred_types);
  });

  it('restarts the held engine at its build cap and answers the same afterwards', async () => {
    // Cap 1: every request after the first starts on a fresh engine. Three requests in one process must
    // each answer as TypeScript 6 does, and the log must say the engine restarted.
    const ts6 = await run('ts6');
    const client = new SidecarClient();
    await client.start({ ...process.env, [TYPE_ENGINE_ENV]: 'tsrs', [TSRS_ADDON_ENV]: addon, TMPDIR: tmp, CARRICK_TSRS_BUILD_CAP: '1' });
    try {
      await client.send({ action: 'init', request_id: 'init', repo_root: repo }, ENGINE_WAIT_MS);
      for (const round of [1, 2, 3]) {
        const frame = await client.send<Frame>({ action: 'infer', request_id: `infer-${round}`, requests: requests(repo) }, ENGINE_WAIT_MS);
        assert.deepStrictEqual(frame.inferred_types, ts6.frame.inferred_types, `round ${round}`);
        assert.deepStrictEqual(frame.errors, ts6.frame.errors, `round ${round}`);
      }
      const restarts = client.stderr().match(/tsrs engine restarted at its build cap/g) ?? [];
      assert.ok(restarts.length >= 2, `restarts: ${restarts.length} in:\n${client.stderr().split('\n').filter((l) => /tsrs|engine/.test(l)).join('\n')}`);
      assert.doesNotMatch(client.stderr(), /infer engine: ts6/);
    } finally {
      await client.stop();
    }
  });
});
