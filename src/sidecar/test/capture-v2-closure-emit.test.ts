/**
 * Capture emits, writes and self-checks only what the surface reaches: a file
 * no surface declaration reaches changes nothing in the stub. Dead means in
 * the emit program (a value import, a side-effect import, a reference path)
 * and named by no emitted declaration.
 *
 *  1. a dead file is not emitted;
 *  2. a dead file's pins go, and editing a dead file changes nothing;
 *  3. global-scope files stay, and only they;
 *  4. every edge the hash walk follows is followed (an inferred import, a
 *     `require`);
 *  5. a `paths` import is followed.
 */

import { describe, it, after } from 'node:test';
import * as assert from 'node:assert';
import * as fs from 'node:fs';
import * as os from 'node:os';
import * as path from 'node:path';
import { captureStub } from '../src/capture/index.js';
import type { CaptureStubResult } from '../src/capture/api.js';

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

function tsconfig(extra: Record<string, unknown> = {}): string {
  return JSON.stringify({
    compilerOptions: { target: 'ES2022', module: 'ESNext', moduleResolution: 'Bundler', strict: true, skipLibCheck: true, ...extra },
    include: ['src'],
  });
}

function pkg(name: string, version: string, dts: string): Record<string, string> {
  return {
    [`node_modules/${name}/package.json`]: JSON.stringify({ name, version, types: 'index.d.ts' }),
    [`node_modules/${name}/index.d.ts`]: dts,
  };
}

function capture(prefix: string, files: Record<string, string>, config: string = tsconfig()): CaptureStubResult {
  const root = tree(prefix, {
    'package.json': JSON.stringify({ name: 'closure', version: '1.0.0' }),
    'tsconfig.json': config,
    'src/types.ts': TYPES_TS,
    'src/util.ts': UTIL_TS,
    ...files,
  });
  const result = captureStub({
    repoRoot: root,
    serviceName: 'closure',
    outDir: path.join(root, '.carrick', 'stub'),
    anchors: [
      { kind: 'symbol', alias: 'Endpoint_order_Response', symbol_name: 'Order', source_file: 'src/types.ts', anchor_origin: 'llm-symbol' },
    ],
  });
  assert.ok(result.success, result.errors.join('\n'));
  return result;
}

/** Every file of the stub, by stub-relative path. */
function stubFiles(result: CaptureStubResult): Record<string, string> {
  const out: Record<string, string> = {};
  const walk = (dir: string): void => {
    for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
      const abs = path.join(dir, entry.name);
      if (entry.isDirectory()) walk(abs);
      else out[path.relative(result.stub_dir, abs).split(path.sep).join('/')] = fs.readFileSync(abs, 'utf8');
    }
  };
  walk(result.stub_dir);
  return out;
}

const emitted = (result: CaptureStubResult): string[] => [...result.emitted_files].sort();
const names = (result: CaptureStubResult): string[] => emitted(result).map((f) => f.replace(/^types\/(src\/)?/, ''));

describe('closure emit', () => {
  it('1. does not emit a dead file', () => {
    const result = capture('carrick-closure-dead-', {});
    assert.deepStrictEqual(emitted(result), ['types/src/types.d.ts', 'types/surface.d.ts']);
    assert.strictEqual(result.surface_reach?.tree_files, 2, JSON.stringify(result.surface_reach));
    assert.strictEqual(result.surface_reach?.files, 2, JSON.stringify(result.surface_reach));
  });

  it('2. drops a dead file\'s pins, and editing a dead file changes nothing', () => {
    const live = {
      'src/types.ts': [
        "import { helper } from './util';",
        "import type { Widget } from 'livepkg';",
        'export interface Order { id: string; w: Widget }',
        'export function make(): Order { return helper(); }',
        '',
      ].join('\n'),
      ...pkg('livepkg', '2.0.0', 'export interface Widget { n: number }\n'),
      ...pkg('deadpkg', '1.0.0', 'export interface Gadget { g: number }\n'),
    };
    const withDead = capture('carrick-closure-pins-a-', {
      ...live,
      'src/util.ts': UTIL_TS + "import type { Gadget } from 'deadpkg';\nexport type DeadGadget = Gadget;\n",
    });
    const without = capture('carrick-closure-pins-b-', { ...live, 'src/util.ts': UTIL_TS });
    assert.deepStrictEqual(withDead.pinned_dependencies, { livepkg: '2.0.0' });
    assert.deepStrictEqual(stubFiles(withDead), stubFiles(without));
    assert.deepStrictEqual(withDead.aliases, without.aliases);
    assert.ok(withDead.aliases.every((a) => /^[0-9a-f]{64}$/.test(String(a.surface_hash))));
  });

  it('3. keeps global-scope files, and only them', () => {
    const result = capture('carrick-closure-globals-', {
      'src/util.ts': [
        '/// <reference path="./env.d.ts" />',
        UTIL_TS,
        "import type { L } from './legacy';",
        "import './keep-ref';",
        "import './drop-ref';",
        'export type Legacy = L;',
        '',
      ].join('\n'),
      'src/env.d.ts': 'declare var BUILD_ID: string;\n',
      'src/legacy.d.ts': '/// <reference path="./shim.d.ts" />\nexport type L = number;\n',
      'src/shim.d.ts': 'declare var shimmed: string;\n',
      'src/augment.ts': 'export {};\ndeclare global { var carrickProbe: number }\n',
      'src/keep-ref.ts': '/// <reference types="fakenode" preserve="true" />\nexport const k = 1;\n',
      'src/drop-ref.ts': '/// <reference types="fakenode" />\nexport const d = 1;\n',
      'node_modules/@types/fakenode/package.json': JSON.stringify({ name: '@types/fakenode', version: '1.0.0', types: 'index.d.ts' }),
      'node_modules/@types/fakenode/index.d.ts': 'declare var fakeNodeGlobal: number;\n',
    });
    const got = names(result);
    for (const kept of ['env.d.ts', 'legacy.d.ts', 'shim.d.ts', 'augment.d.ts', 'keep-ref.d.ts']) {
      assert.ok(got.includes(kept), `${kept} missing: ${JSON.stringify(got)}`);
    }
    for (const dead of ['util.d.ts', 'drop-ref.d.ts']) {
      assert.ok(!got.includes(dead), `${dead} emitted: ${JSON.stringify(got)}`);
    }
  });

  it('4. follows every edge the hash walk follows', () => {
    const files = {
      'src/types.ts': [
        "import { helper } from './util';",
        "import { makeModel } from './factory';",
        'export const mk = () => makeModel();',
        'export interface Order { id: string; m: ReturnType<typeof mk> }',
        'export function make(): Order { return helper(); }',
        '',
      ].join('\n'),
      'src/factory.ts': "import type { Model } from './model';\nexport function makeModel(): Model { return { n: 1 }; }\n",
      'src/model.ts': 'export interface Model { n: number }\n',
    };
    const inferred = capture('carrick-closure-inferred-', files);
    assert.ok(names(inferred).includes('model.d.ts'), JSON.stringify(emitted(inferred)));
    assert.ok(!names(inferred).includes('factory.d.ts'), JSON.stringify(emitted(inferred)));
    assert.ok(inferred.aliases.every((a) => a.self_check === 'ok'), JSON.stringify(inferred.aliases));

    const cjs = capture(
      'carrick-closure-require-',
      {
        'src/types.ts': [
          "import { helper } from './util';",
          "import cjs = require('./cjs');",
          'export interface Order { id: string; c: typeof cjs }',
          'export function make(): Order { return helper(); }',
          '',
        ].join('\n'),
        'src/cjs.ts': 'const c = { n: 1 };\nexport = c;\n',
      },
      tsconfig({ module: 'commonjs', moduleResolution: 'node10' })
    );
    assert.ok(names(cjs).includes('cjs.d.ts'), JSON.stringify(emitted(cjs)));
    assert.ok(cjs.aliases.every((a) => a.self_check === 'ok'), JSON.stringify(cjs.aliases));
  });

  it('5. follows a `paths` import', () => {
    const result = capture(
      'carrick-closure-paths-',
      {
        'src/types.ts': [
          "import { helper } from './util';",
          "import type { Money } from '@app/money';",
          'export interface Order { id: string; m: Money }',
          'export function make(): Order { return helper(); }',
          '',
        ].join('\n'),
        'src/lib/money.ts': 'export interface Money { cents: number }\n',
      },
      tsconfig({ baseUrl: '.', paths: { '@app/*': ['src/lib/*'] } })
    );
    assert.ok(names(result).includes('lib/money.d.ts'), JSON.stringify(emitted(result)));
    assert.ok(result.aliases.every((a) => a.self_check === 'ok'), JSON.stringify(result.aliases));
  });

  it('6. noEmitOnError: a semantic error never blocks the emit (capture emits unchecked), in a dead or a live file', () => {
    const config = tsconfig({ noEmitOnError: true });
    const dead = capture('carrick-closure-noeoe-dead-', { 'src/util.ts': UTIL_TS + 'export const bad: number = "x";\n' }, config);
    assert.deepStrictEqual(emitted(dead), ['types/src/types.d.ts', 'types/surface.d.ts']);
    const live = capture(
      'carrick-closure-noeoe-live-',
      { 'src/types.ts': TYPES_TS + 'export const bad: number = "x";\n' },
      config
    );
    assert.ok(live.aliases.every((a) => a.self_check === 'ok'), JSON.stringify(live.aliases));
    assert.ok(!live.errors.some((e) => /partial/.test(e)), JSON.stringify(live.errors));
  });
});
