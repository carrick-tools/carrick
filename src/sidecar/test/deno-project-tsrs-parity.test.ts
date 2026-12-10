/**
 * The tsrs engine answers `infer` exactly as TypeScript 6 does (READY-tsrs-infer
 * T3): the same requests on the fixture project `fixtures/tsrs-parity` (written
 * for this; no benchmark code), once with `CARRICK_TYPE_ENGINE=ts6` and once
 * with `=tsrs`, give equal responses, every field but the timing; and the tsrs
 * run says it answered on tsrs, with no fall-back.
 *
 * The fixture covers string-literal unions, generics with defaults, a class
 * hierarchy, a function with properties, promise chains, a barrel re-export,
 * a JSX component, an enum, an index signature, a mapped and a conditional
 * type, and optional and nullable fields. The unwidened reading rewrites and
 * restores files, so the request also crosses program generations.
 *
 * Needs the built addon (`CARRICK_TSRS_ADDON`), so it runs in CI's tsrs bridge
 * job and is skipped elsewhere; with the addon, it needs Deno (the engine is
 * Deno-only, `not_deno` otherwise). Until the module-specifier patch (T4), a print that names
 * another module may differ in its specifier form only, which `printForm`
 * strips from both sides before comparing.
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

/**
 * Reads whose print names a module through a re-export: TypeScript 6 writes
 * the declaring file and its own namespace name (`import("<file>").JSXInternal.Element`),
 * tsrs the re-exporting package and the re-exported name (`import("<package>").JSX.Element`).
 * That is the specifier patch's case (T4); until it lands, these compare on
 * every field but the print, and the print's last name.
 */
const PRINT_FORM_UNTIL_T4 = new Set(['badge']);

/** `import("<anything>").` written the same way on both sides, until T4 makes the specifier form equal. */
function printForm(value: unknown): unknown {
  return JSON.parse(JSON.stringify(value).replace(/import\(\\"[^"\\]*\\"\)/g, 'import(<module>)'));
}

const requests = (repo: string) => {
  const handlers = path.join(repo, 'lib', 'handlers.ts');
  const view = path.join(repo, 'lib', 'view.tsx');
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
  ];
};

describe('the tsrs engine answers infer as TypeScript 6 does', { skip: !addon }, () => {
  let repo: string;
  let tmp: string;

  before(() => {
    // With the addon handed in, a missing Deno is a broken run, not a skip.
    assert.ok(hasDeno, 'CARRICK_TSRS_ADDON is set but deno is not installed');
    repo = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), 'carrick-tsrs-parity-')));
    tmp = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), 'carrick-tsrs-parity-tmp-')));
    fs.cpSync(FIXTURE, repo, { recursive: true });
    const installed = spawnSync('deno', ['install', '--node-modules-dir=none'], { cwd: repo, encoding: 'utf8' });
    assert.equal(installed.status, 0, installed.stderr);
  });

  after(() => {
    fs.rmSync(repo, { recursive: true, force: true });
    fs.rmSync(tmp, { recursive: true, force: true });
  });

  const run = async (engine: 'ts6' | 'tsrs', extra: NodeJS.ProcessEnv = {}): Promise<{ frame: Frame; stderr: string }> => {
    const client = new SidecarClient();
    await client.start({ ...process.env, [TYPE_ENGINE_ENV]: engine, [TSRS_ADDON_ENV]: addon, TMPDIR: tmp, ...extra });
    try {
      await client.send({ action: 'init', request_id: 'init', repo_root: repo }, ENGINE_WAIT_MS);
      const frame = await client.send<Frame>({ action: 'infer', request_id: 'infer', requests: requests(repo) }, ENGINE_WAIT_MS);
      return { frame, stderr: client.stderr() };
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
    const answers = (f: Frame) => new Map((f.inferred_types ?? []).map((t) => [t.alias, printForm(t)]));
    const want = answers(ts6.frame);
    const got = answers(tsrs.frame);
    assert.deepStrictEqual([...got.keys()].sort(), [...want.keys()].sort());
    for (const [alias, answer] of want) {
      if (!PRINT_FORM_UNTIL_T4.has(alias)) {
        assert.deepStrictEqual(got.get(alias), answer, alias);
        continue;
      }
      const { type_string: wanted, ...rest } = answer as Inferred;
      const { type_string: gotten, ...gotRest } = got.get(alias) as Inferred;
      assert.deepStrictEqual(gotRest, rest, alias);
      assert.strictEqual(gotten?.split('.').pop(), wanted?.split('.').pop(), alias);
    }
    assert.deepStrictEqual(tsrs.frame.errors, ts6.frame.errors);
    // The fixture must reach the readings it was written for, or the equality above is vacuous.
    assert.ok((ts6.frame.inferred_types ?? []).length >= 10, `answers: ${(ts6.frame.inferred_types ?? []).length}`);
  });

  it('answers exactly as TypeScript 6 alone when a signal comes mid-request', async () => {
    // The fall-back reruns the request on the same project and inferrer: nothing tsrs handed out, and no
    // file a reading rewrote, may leak into the TypeScript 6 answer.
    const ts6 = await run('ts6');
    for (const at of ['40', '400']) {
      const fell = await run('tsrs', { CARRICK_TSRS_FALLBACK_AT: at });
      assert.match(fell.stderr, new RegExp(`infer engine: ts6 \\(forced_at_call at ${at}\\)`), at);
      assert.deepStrictEqual(fell.frame.inferred_types, ts6.frame.inferred_types, at);
      assert.deepStrictEqual(fell.frame.errors, ts6.frame.errors, at);
    }
  });
});
