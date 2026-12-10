/**
 * Under the tsrs engine (`CARRICK_TYPE_ENGINE=tsrs`) a project that does not
 * resolve through the Deno module graph stays on TypeScript 6 and writes
 * nothing (`not_deno`); with the variable unset nothing is written either. The
 * Deno case, which writes the shadow, is `deno-project-tsrs-shadow.test.ts`.
 * The edit map's span mapping is pinned here without a process.
 */

import { describe, it, beforeEach, afterEach } from 'node:test';
import * as assert from 'node:assert';
import * as fs from 'node:fs';
import * as os from 'node:os';
import * as path from 'node:path';
import { TYPE_ENGINE_ENV } from '../src/tsrs-shadow.js';
import { mapFileSpan, mapNodeSpan, mapSpanToShadow, type ShadowEdits } from '../src/shadow-edits.js';
import { ENGINE_WAIT_MS, SidecarClient } from './helpers.js';

interface Frame {
  status: string;
  inferred_types?: Array<{ alias: string; type_string: string }>;
  errors?: string[];
}

describe('the shadow edit map', () => {
  // `./shape` (7 chars) became `./shape.js` (10): a delta of 3 from offset 30 on.
  const edits = [{ orig_start: 23, orig_end: 30, new_text: './shape.js' }];

  it('maps a span before an edit unchanged and a span after it by the edit\'s delta', () => {
    assert.deepStrictEqual(mapSpanToShadow(edits, 0, 6), { start: 0, end: 6 });
    assert.deepStrictEqual(mapSpanToShadow(edits, 30, 40), { start: 33, end: 43 });
    assert.deepStrictEqual(mapSpanToShadow([], 30, 40), { start: 30, end: 40 });
  });

  it('does not map a span that overlaps an edit', () => {
    assert.strictEqual(mapSpanToShadow(edits, 24, 26), 'span_unmapped');
    assert.strictEqual(mapSpanToShadow(edits, 20, 24), 'span_unmapped');
    assert.strictEqual(mapSpanToShadow(edits, 29, 35), 'span_unmapped');
  });

  it('maps a node that holds an edit whole, both ways, and not one that ends inside an edit', () => {
    // A node over [20, 40) holds the edit [23, 30): its end moves by the delta, its start does not.
    assert.deepStrictEqual(mapNodeSpan(edits, 20, 40, 'to'), { start: 20, end: 43 });
    assert.deepStrictEqual(mapNodeSpan(edits, 20, 43, 'from'), { start: 20, end: 40 });
    assert.deepStrictEqual(mapNodeSpan(edits, 33, 43, 'from'), { start: 30, end: 40 });
    assert.strictEqual(mapNodeSpan(edits, 20, 25, 'to'), 'span_unmapped');
    assert.strictEqual(mapNodeSpan(edits, 25, 40, 'from'), 'span_unmapped');
  });

  it('does not map a file that has no entry', () => {
    const map: ShadowEdits = { 'v/a.d.ts': [], 'v/b.d.ts': edits };
    assert.deepStrictEqual(mapFileSpan(map, 'v/a.d.ts', 5, 9), { start: 5, end: 9 });
    assert.deepStrictEqual(mapFileSpan(map, 'v/b.d.ts', 30, 40), { start: 33, end: 43 });
    assert.strictEqual(mapFileSpan(map, 'v/c.d.ts', 5, 9), 'span_unmapped');
  });
});

describe('the tsrs engine on a project that is not Deno (infer)', () => {
  let root: string;
  let tmp: string;
  let client: SidecarClient;

  beforeEach(() => {
    root = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), 'carrick-engine-tree-')));
    tmp = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), 'carrick-engine-tmp-')));
    fs.mkdirSync(path.join(root, 'src'));
    fs.writeFileSync(
      path.join(root, 'tsconfig.json'),
      JSON.stringify({ compilerOptions: { target: 'es2020', module: 'commonjs', strict: true, skipLibCheck: true, types: [] }, include: ['src/**/*.ts'] })
    );
    fs.writeFileSync(path.join(root, 'src', 'orders.ts'), `export function label() {\n  return { title: 'a' };\n}\n`);
    client = new SidecarClient();
  });

  afterEach(async () => {
    await client.stop();
    fs.rmSync(root, { recursive: true, force: true });
    fs.rmSync(tmp, { recursive: true, force: true });
  });

  const infer = async (): Promise<Frame> => {
    await client.send({ action: 'init', request_id: 'init', repo_root: root }, ENGINE_WAIT_MS);
    return client.send<Frame>(
      {
        action: 'infer',
        request_id: 'infer',
        requests: [{ file_path: path.join(root, 'src', 'orders.ts'), line_number: 1, infer_kind: 'signature_return', alias: 'label_return' }],
      },
      ENGINE_WAIT_MS
    );
  };

  it('stays on TypeScript 6 and writes nothing', async () => {
    await client.start({ ...process.env, [TYPE_ENGINE_ENV]: 'tsrs', TMPDIR: tmp });
    const answer = await infer();
    assert.strictEqual(answer.status, 'success', JSON.stringify(answer.errors));
    assert.match(answer.inferred_types?.[0]?.type_string ?? '', /title: string/);
    assert.match(client.stderr(), /infer engine: ts6 \(not_deno\)/);
    assert.deepStrictEqual(fs.readdirSync(tmp), []);
  });

  it('writes nothing and logs nothing with the variable unset', async () => {
    const env: NodeJS.ProcessEnv = { ...process.env, TMPDIR: tmp };
    delete env[TYPE_ENGINE_ENV];
    await client.start(env);
    const answer = await infer();
    assert.strictEqual(answer.status, 'success', JSON.stringify(answer.errors));
    assert.ok(!/tsrs shadow|infer engine/.test(client.stderr()), client.stderr());
    assert.deepStrictEqual(fs.readdirSync(tmp), []);
  });
});
