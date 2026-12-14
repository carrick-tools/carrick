/**
 * The capture result says how much of the first stub's tree its surface
 * reaches (files and bytes), read from the walk `surface_hash` uses. Counts
 * only: the manifest and every hash are unchanged.
 *
 *  1. a file only a value import brings into the program is not in the tree
 *     (closure emit), so the tree is all reached;
 *  2. a file that declares a global augmentation is reached whoever imports it.
 */

import { describe, it, after } from 'node:test';
import * as assert from 'node:assert';
import * as fs from 'node:fs';
import * as os from 'node:os';
import * as path from 'node:path';
import { captureStub } from '../src/capture/index.js';

const roots: string[] = [];

after(() => {
  for (const root of roots) fs.rmSync(root, { recursive: true, force: true });
});

function tree(prefix: string, files: Record<string, string>): string {
  const root = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), prefix)));
  roots.push(root);
  for (const [rel, text] of Object.entries(files)) {
    const abs = path.join(root, rel);
    fs.mkdirSync(path.dirname(abs), { recursive: true });
    fs.writeFileSync(abs, text);
  }
  return root;
}

const TYPES_TS = [
  "import { helper } from './util';",
  'export interface Order { id: string }',
  'export function make(): Order { return helper(); }',
  '',
].join('\n');
const UTIL_TS = 'export function helper(): any { return { id: "1" }; }\n';
const AUGMENT_TS = 'export {};\ndeclare global { var carrickProbe: number }\n';

function capture(prefix: string, extra: Record<string, string>, include: string[]) {
  const root = tree(prefix, {
    'package.json': JSON.stringify({ name: 'reach', version: '1.0.0' }),
    'tsconfig.json': JSON.stringify({
      compilerOptions: { target: 'ES2022', module: 'ESNext', moduleResolution: 'Bundler', strict: true, skipLibCheck: true },
      include,
    }),
    'src/types.ts': TYPES_TS,
    'src/util.ts': UTIL_TS,
    ...extra,
  });
  const result = captureStub({
    repoRoot: root,
    serviceName: 'reach',
    outDir: path.join(root, '.carrick', 'stub'),
    anchors: [
      { kind: 'symbol', alias: 'Endpoint_order_Response', symbol_name: 'Order', source_file: 'src/types.ts', anchor_origin: 'llm-symbol' },
    ],
  });
  assert.ok(result.success, result.errors.join('\n'));
  return result;
}

describe('surface reach', () => {
  it('leaves a file the surface does not reach out of the tree', () => {
    const result = capture('carrick-reach-plain-', {}, ['src']);
    const reach = result.surface_reach;
    assert.ok(reach, `no surface_reach on the result: ${JSON.stringify(result.emitted_files)}`);
    // The closure emit leaves the dead `util.d.ts` out of the tree (the
    // capture-scales T1), so the tree is what the surface reaches.
    assert.strictEqual(reach.tree_files, 2, JSON.stringify(result.emitted_files));
    assert.strictEqual(reach.files, 2, JSON.stringify(reach));
    assert.ok(reach.bytes > 0 && reach.bytes === reach.tree_bytes, JSON.stringify(reach));
  });

  it('counts a global-scope file as reached', () => {
    const result = capture('carrick-reach-global-', { 'src/augment.ts': AUGMENT_TS }, ['src']);
    const reach = result.surface_reach;
    assert.ok(reach, 'no surface_reach on the result');
    assert.strictEqual(reach.tree_files, 3, JSON.stringify(result.emitted_files));
    assert.strictEqual(reach.files, 3, JSON.stringify(reach));
  });
});
