/**
 * `CARRICK_TYPE_ENGINE=tsrs-all`: the tsrs engine answers a project that is not
 * Deno too. On a plain tsconfig project the `infer` logs `infer engine: tsrs`
 * and every `inferred_types` entry equals the TypeScript 6 run's; under `tsrs`
 * the same project is still `ts6 (not_deno)`. Needs the built addon
 * (`CARRICK_TSRS_ADDON`), so it runs in CI's tsrs bridge job and is skipped
 * elsewhere. The Deno case is `deno-project-tsrs-parity.test.ts`.
 */

import { describe, it, before, after } from 'node:test';
import * as assert from 'node:assert';
import * as fs from 'node:fs';
import * as os from 'node:os';
import * as path from 'node:path';
import { TYPE_ENGINE_ENV } from '../src/tsrs-shadow.js';
import { TSRS_ADDON_ENV } from '../src/tsrs-addon.js';
import { ENGINE_WAIT_MS, SidecarClient } from './helpers.js';

interface Inferred {
  alias: string;
  [field: string]: unknown;
}
interface Frame {
  status: string;
  inferred_types?: Inferred[];
  errors?: string[];
}

const addon = process.env[TSRS_ADDON_ENV];

describe('the tsrs-all engine on a project that is not Deno', { skip: !addon }, () => {
  let root: string;
  let tmp: string;

  before(() => {
    root = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), 'carrick-tsrs-all-tree-')));
    tmp = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), 'carrick-tsrs-all-tmp-')));
    fs.mkdirSync(path.join(root, 'src'));
    fs.writeFileSync(
      path.join(root, 'tsconfig.json'),
      JSON.stringify({ compilerOptions: { target: 'es2020', module: 'commonjs', strict: true, skipLibCheck: true, types: [] }, include: ['src/**/*.ts'] })
    );
    fs.writeFileSync(
      path.join(root, 'src', 'orders.ts'),
      [
        `export interface Order { id: number; note?: string; tags: string[] }`,
        `export function label() {`,
        `  return { title: 'a', open: true };`,
        `}`,
        `export function orders(): Promise<Order[]> {`,
        `  return Promise.resolve([{ id: 1, tags: [] }]);`,
        `}`,
        `export function pick(open: boolean) {`,
        `  return open ? 'warm' : 'cold';`,
        `}`,
        `export const counter = { n: 0 };`,
        ``,
      ].join('\n')
    );
  });

  after(() => {
    fs.rmSync(root, { recursive: true, force: true });
    fs.rmSync(tmp, { recursive: true, force: true });
  });

  const run = async (engine: string): Promise<{ frame: Frame; stderr: string }> => {
    const client = new SidecarClient();
    await client.start({ ...process.env, [TYPE_ENGINE_ENV]: engine, [TSRS_ADDON_ENV]: addon, TMPDIR: tmp });
    try {
      await client.send({ action: 'init', request_id: 'init', repo_root: root }, ENGINE_WAIT_MS);
      const file = path.join(root, 'src', 'orders.ts');
      const frame = await client.send<Frame>(
        {
          action: 'infer',
          request_id: 'infer',
          requests: [
            { file_path: file, line_number: 2, infer_kind: 'function_return', alias: 'label_fn' },
            { file_path: file, line_number: 2, infer_kind: 'signature_return', alias: 'label_sig' },
            { file_path: file, line_number: 5, infer_kind: 'function_return', alias: 'orders_fn' },
            { file_path: file, line_number: 8, infer_kind: 'function_return', alias: 'pick_fn' },
            { file_path: file, line_number: 11, infer_kind: 'variable', alias: 'counter_var' },
          ],
        },
        ENGINE_WAIT_MS
      );
      return { frame, stderr: client.stderr() };
    } finally {
      await client.stop();
    }
  };

  it('tsrs-all answers on tsrs, and every answer equals the TypeScript 6 run', async () => {
    const ts6 = await run('ts6');
    const all = await run('tsrs-all');
    assert.strictEqual(ts6.frame.status, 'success', JSON.stringify(ts6.frame.errors));
    assert.match(all.stderr, /infer engine: tsrs \(/, all.stderr.split('\n').filter((l) => /engine|tsrs/.test(l)).join('\n'));
    assert.doesNotMatch(all.stderr, /infer engine: ts6/);
    const answers = (f: Frame) => new Map((f.inferred_types ?? []).map((t) => [t.alias, t]));
    const want = answers(ts6.frame);
    const got = answers(all.frame);
    assert.ok(want.size >= 4, `answers: ${want.size}`);
    assert.deepStrictEqual([...got.keys()].sort(), [...want.keys()].sort());
    for (const [alias, answer] of want) assert.deepStrictEqual(got.get(alias), answer, alias);
    assert.deepStrictEqual(all.frame.errors, ts6.frame.errors);
  });

  it('tsrs keeps the not_deno gate on the same project', async () => {
    const gated = await run('tsrs');
    assert.match(gated.stderr, /infer engine: ts6 \(not_deno\)/);
    assert.doesNotMatch(gated.stderr, /infer engine: tsrs \(/);
  });
});
