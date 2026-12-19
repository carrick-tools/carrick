/**
 * The `position_rows` action under the tsrs engine (`tsrs-all`): the walk asks
 * tsrs's checker, and the rows file is byte for byte the one written with the
 * engine unset. `CARRICK_TS6_TRIPWIRE=1` fails the request if TypeScript 6's
 * checker or language service is asked while the engine answers, so a silent
 * fall-back cannot pass as a move.
 *
 * Every position-rows fixture is compared, and one tree written here with the
 * shapes the corpus met that those fixtures lack.
 *
 * Needs the built addon (`CARRICK_TSRS_ADDON`), so it runs in CI's tsrs bridge
 * job and is skipped elsewhere.
 */

import { describe, it, before, after } from 'node:test';
import * as assert from 'node:assert';
import * as fs from 'node:fs';
import * as os from 'node:os';
import * as path from 'node:path';
import * as zlib from 'node:zlib';
import { fileURLToPath } from 'node:url';
import { TSRS_ADDON_ENV } from '../src/tsrs-addon.js';
import { TYPE_ENGINE_ENV } from '../src/tsrs-shadow.js';
import { TRIPWIRE_ENV } from '../src/tsrs/tripwire.js';
import { ENGINE_WAIT_MS, SidecarClient } from './helpers.js';

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const FIXTURES = path.join(__dirname, '..', '..', 'test', 'fixtures');
const addon = process.env[TSRS_ADDON_ENV];

const SHAPES: Record<string, string> = {
  'tsconfig.json': JSON.stringify({
    compilerOptions: { strict: true, target: 'es2022', module: 'esnext', moduleResolution: 'bundler', jsx: 'preserve', esModuleInterop: true, types: [] },
    include: ['src'],
  }),
  'package.json': JSON.stringify({ name: 'shapes', version: '1.0.0' }),
  // Not taken by the program: its options refuse JavaScript. What it imports is.
  'node_modules/rules/index.d.ts': 'export declare function rule(name: string): { on: boolean };\n',
  'lint.config.mjs': 'import { rule } from "rules";\nexport const on = rule("a").on && ambient(1).made;\nexport default { rules: [] };\nexport const size = [1].map((n) => n + 1);\n',
  // Loaded by a reference in a file of the program, and by nothing the config file names.
  'node_modules/ambient/index.d.ts': 'declare function ambient(at: number): { made: boolean };\n',
  'src/uses-ambient.ts': '/// <reference types="ambient" />\nexport const made = ambient(2).made;\n',
  // A script: no module symbol.
  'src/globals.ts': 'declare const VERSION: string;\ninterface Window { tag: string }\nfunction globalHelper(): string { return VERSION; }\n',
  'src/legacy.d.ts': 'declare function legacy(name: string): legacy.Handle;\ndeclare namespace legacy { interface Handle { close(): void } }\nexport = legacy;\n',
  'src/port.ts': 'export default class Port {\n  send(event: string): void {}\n}\nexport { Port as Named };\n',
  // Two installed copies of one package: each folder's files read their own.
  'packages/ui/node_modules/kit/index.d.ts': 'export interface Kit { old: string }\nexport declare function use(): Kit;\n',
  'packages/ui/src/panel.ts': "import { use } from 'kit';\nexport const panel = use().old;\n",
  'src/node_modules/kit/index.d.ts': "import * as parts from './parts';\nexport interface Kit { current: parts.Count }\nexport declare function use(): Kit;\n",
  'src/node_modules/kit/parts.d.ts': 'export type Count = number;\n',
  'src/deep/panel.ts': "import { use } from 'kit';\nimport { panel } from '../../packages/ui/src/panel';\nexport const both = [use().current, panel];\n",
  // One package version installed twice: TypeScript 6 reads the second install as the first.
  'packages/ui/node_modules/icons/package.json': JSON.stringify({ name: 'icons', version: '1.0.0', types: 'index.d.ts' }),
  'packages/ui/node_modules/icons/index.d.ts': "import { Size } from 'base';\nexport declare const Plus: { size: Size };\n",
  'packages/ui/node_modules/base/package.json': JSON.stringify({ name: 'base', version: '1.0.0', types: 'index.d.ts' }),
  'packages/ui/node_modules/base/index.d.ts': 'export interface Size { wide: number }\n',
  'src/node_modules/icons/package.json': JSON.stringify({ name: 'icons', version: '1.0.0', types: 'index.d.ts' }),
  'src/node_modules/icons/index.d.ts': "import { Size } from 'base';\nexport declare const Plus: { size: Size };\n",
  'src/node_modules/base/package.json': JSON.stringify({ name: 'base', version: '1.0.0', types: 'index.d.ts' }),
  'src/node_modules/base/index.d.ts': 'export interface Size { wide: number }\n',
  'packages/ui/src/icon.ts': "import { Plus } from 'icons';\nexport const wide = Plus.size.wide;\n",
  'src/deep/icon.ts': "import { wide } from '../../packages/ui/src/icon';\nimport { Plus } from 'icons';\nexport const both = [Plus.size.wide, Plus.size, wide];\n",
  'src/env.ts': 'declare global {\n  interface Named<T> { [name: string]: T | undefined }\n  interface Flags { [name: string]: boolean }\n  interface Env extends Named<string> { TZ?: string }\n  var process: { env: Env; own: Named<string>; on: Flags; held: { [name: string]: 1 } };\n}\nexport {};\n',
  // A print whose length is mostly module paths, which the shadow holds under a longer folder than the tree's.
  'src/long/deeply/nested/module-of-values.ts': 'export const one = 1;\n',
  'src/paths.ts': [
    'export declare function make(): {',
    ...['a', 'b', 'c', 'd'].map((name) => `  a_property_with_a_long_name_${name}: typeof import('./long/deeply/nested/module-of-values');`),
    '};',
    'export const made = make();',
    '',
  ].join('\n'),
  'src/parts.ts': 'export namespace Inner {\n  export interface Deep<T> { deep: T }\n}\n',
  'src/jsx.d.ts': "declare namespace JSX {\n  interface Element { el: true }\n  interface IntrinsicElements { button: { onClick?: (at: { x: number }) => void; title?: string }; div: { id?: string } }\n}\n",
  'src/view.tsx': 'export const view = (ids: string[]) => <div id="a">{ids.map((id) => <button title={id} onClick={(at) => at.x.toFixed()} />)}</div>;\n',
  'src/main.ts': [
    "import Port, { Named } from './port';",
    "import legacy from './legacy';",
    "const label = 'é — 日本 🚀'; // wider in UTF-8 than in UTF-16",
    'const handle = legacy(label);',
    'handle.close();',
    "new Port().send('a');",
    "new Named().send('b');",
    'type Unwrapped<T> = T extends Promise<infer U> ? U : T;',
    'type Keyed<T> = { [K in keyof T as `on${string & K}`]: (value: T[K]) => void };',
    'export function unwrap<T>(value: T): Unwrapped<T> { return value as Unwrapped<T>; }',
    'export function inside<T extends { id: string }>(value: T, held: Unwrapped<T>): string {',
    '  const copy = held;',
    '  unwrap(copy);',
    '  return value.id;',
    '}',
    'export function keyed(on: Keyed<{ open: number; shut: string }>): void { on.onopen(1); on.onshut("a"); }',
    'export interface Maker { <T>(value: T): T[]; new <T>(value: T): Set<T> }',
    'export function made(make: Maker): void { make(1).push(2); new make("a").add("b"); }',
    'export const sorted = [3, 1].sort((a, b) => a - b).reduce<Record<string, number>>((all, n) => ({ ...all, [n]: n }), {});',
    'export const entries = Object.entries(sorted).flatMap(([key, value]) => [key, value.toString()]);',
    "export const parsed = JSON.parse('{}');",
    'parsed.a.b(1);',
    'missing.call();',
    'export function pick(value: string | number | { kind: "a" } | undefined): boolean {',
    "  if (typeof value === 'object' && value.kind === 'a') return true;",
    "  return value !== undefined && value?.toString() === 'x';",
    '}',
    'export async function load(list: AsyncIterable<{ id: string }>): Promise<string[]> {',
    '  const out: string[] = [];',
    '  for await (const { id } of list) out.push(id);',
    '  return Promise.all(out.map(async (id) => id.trim()));',
    '}',
    // Wider than one print holds: the node builder cuts it short itself.
    `export const wide = { ${Array.from({ length: 60 }, (_, i) => `property_number_${i}: { value: ${i}, next: [${i}] }`).join(', ')} };`,
    'export const narrow = wide.property_number_7.next.at(0);',
    'export const homes = [process.env.HOME, process.own.HOME, process.env.TZ, process.on.a, process.held.b];',
    `export type Wide = ${Array.from({ length: 60 }, (_, i) => `'choice_${i}'`).join(' | ')};`,
    'export const chosen = (wide: Wide): string => wide.toUpperCase();',
    // TypeScript 7 parses a type's heritage as a type reference, TypeScript 6 as an expression.
    "import * as ports from './port';",
    "import * as parts from './parts';",
    'export interface Wired extends ports.Named, parts.Inner.Deep<string> { wired: true }',
    'export class Held implements parts.Inner.Deep<number> { deep = 1; }',
    'export const deep = (wired: Wired): string => wired.deep;',
    'globalHelper();',
    '',
  ].join('\n'),
};

/** A JavaScript program, typed by its doc comments. */
const SCRIPTS: Record<string, string> = {
  'tsconfig.json': JSON.stringify({
    compilerOptions: { strict: true, allowJs: true, target: 'es2022', module: 'esnext', moduleResolution: 'bundler', types: [], noEmit: true },
    include: ['src'],
  }),
  'package.json': JSON.stringify({ name: 'scripts', version: '1.0.0' }),
  'src/run.mjs': [
    '/**',
    ' * @param {string} name',
    ' * @param {(line: string) => number} print',
    ' * @param {{ deep: { on: boolean } }} options',
    ' */',
    'export function run(name, print, options) {',
    '  if (options.deep.on) print(name).toFixed();',
    '  return print;',
    '}',
    '/** @type {(at: number) => string} */',
    'const told = (at) => String(at);',
    "run('a', (line) => line.length, { deep: { on: true } })(told(1));",
    '',
  ].join('\n'),
};

/** Node's own module rules: a default import of a CommonJS file is its whole `module.exports`. */
const NODE_FORMATS: Record<string, string> = {
  'tsconfig.json': JSON.stringify({
    compilerOptions: { strict: true, target: 'es2022', module: 'nodenext', moduleResolution: 'nodenext', types: ['ambient'], noEmit: true },
    include: ['src'],
  }),
  'package.json': JSON.stringify({ name: 'formats', version: '1.0.0', type: 'module' }),
  'node_modules/old/package.json': JSON.stringify({ name: 'old', version: '1.0.0', types: 'index.d.ts' }),
  'node_modules/old/part.d.ts': 'export type Kept = number;\n',
  'node_modules/old/index.d.ts': 'import { Kept } from "./part";\ninterface Plugin { (on: string): string; kept: Kept }\ndeclare const plugin: Plugin;\nexport default plugin;\nexport declare const other: number;\n',
  // A name the program declares, installed too as a package without types.
  'node_modules/@types/ambient/index.d.ts': "declare module 'signals' {\n  export class Emitter { on(name: string): this }\n}\n",
  'node_modules/signals/package.json': JSON.stringify({ name: 'signals', version: '1.0.0', main: 'index.js' }),
  'node_modules/signals/index.js': 'exports.Emitter = class {};\n',
  'node_modules/client/package.json': JSON.stringify({ name: 'client', version: '1.0.0', types: 'index.d.ts' }),
  'node_modules/client/index.d.ts': "import { Emitter } from 'signals';\nexport declare class Client extends Emitter { ready: boolean }\n",
  'src/main.ts': [
    "import old from 'old';",
    "import { Client } from 'client';",
    "import * as shapes from './shapes.js';",
    'export const whole = old.other;',
    "export const called = old.default('a');",
    "export const ready = new Client().on('ready').ready;",
    'export const held = shapes.one + shapes.two;',
    '',
  ].join('\n'),
  'src/shapes.ts': 'export const one = 1;\nexport const two = 2;\n',
};

function sourcesIn(dir: string): string[] {
  return fs
    .readdirSync(dir, { withFileTypes: true, recursive: true })
    .filter((e) => e.isFile() && /\.[cm]?[jt]sx?$/.test(e.name) && !e.name.endsWith('.d.ts'))
    .map((e) => path.join(e.parentPath, e.name))
    .filter((file) => !file.includes(`${path.sep}node_modules${path.sep}`))
    .sort();
}

describe('position rows on the tsrs engine', { skip: !addon }, () => {
  let root: string;
  const trees: string[] = [];

  before(() => {
    root = fs.realpathSync.native(fs.mkdtempSync(path.join(os.tmpdir(), 'carrick-rows-tsrs-')));
    fs.mkdirSync(path.join(root, 'tmp'));
    fs.mkdirSync(path.join(root, 'store'));
    for (const name of fs.readdirSync(FIXTURES)) {
      if (!/^position-rows-[a-z-]+$/.test(name)) continue;
      const nested = path.join(FIXTURES, name, 'repo');
      fs.cpSync(fs.existsSync(nested) ? nested : path.join(FIXTURES, name), path.join(root, name), { recursive: true });
      const installed = path.join(FIXTURES, name, 'installed');
      if (fs.existsSync(installed)) fs.cpSync(installed, path.join(root, name, 'node_modules'), { recursive: true });
      trees.push(name);
    }
    for (const [tree, files] of Object.entries({ shapes: SHAPES, scripts: SCRIPTS, 'node-formats': NODE_FORMATS })) {
      for (const [name, text] of Object.entries(files)) {
        const file = path.join(root, tree, name);
        fs.mkdirSync(path.dirname(file), { recursive: true });
        fs.writeFileSync(file, text);
      }
      trees.push(tree);
    }
  });

  after(() => {
    fs.rmSync(root, { recursive: true, force: true });
  });

  let written = 0;
  const walk = async (tree: string, env: NodeJS.ProcessEnv): Promise<{ rows: string; stderr: string }> => {
    const repo = path.join(root, tree);
    const out = path.join(root, 'store', `${(written += 1)}.jsonl.gz`);
    const client = new SidecarClient();
    await client.start({ ...process.env, TMPDIR: path.join(root, 'tmp'), ...env });
    try {
      await client.send({ action: 'init', request_id: 'init', repo_root: repo, tsconfig_path: 'tsconfig.json', scan_root: repo, workspace_source: true }, ENGINE_WAIT_MS);
      const frame = await client.send<{ status: string; errors?: string[] }>(
        { action: 'position_rows', request_id: 'rows', files: sourcesIn(repo), scan_root: repo, out_path: out, service: 'svc' },
        ENGINE_WAIT_MS
      );
      assert.strictEqual(frame.status, 'success', JSON.stringify(frame.errors));
    } finally {
      await client.stop();
    }
    // Read once the process is gone: its last lines can arrive after its answer.
    return { rows: zlib.gunzipSync(fs.readFileSync(out)).toString('utf8'), stderr: client.stderr() };
  };
  const engineLines = (stderr: string): string[] => stderr.split('\n').filter((l) => /position_rows engine|shadow|tripwire|signal/i.test(l));

  it('tsrs walks every tree with no TypeScript 6 checker or language service, and writes the same file', async () => {
    const wrong: string[] = [];
    for (const tree of trees) {
      const ts6 = await walk(tree, { [TYPE_ENGINE_ENV]: undefined });
      const tsrs = await walk(tree, { [TYPE_ENGINE_ENV]: 'tsrs-all', [TRIPWIRE_ENV]: '1' });
      assert.doesNotMatch(ts6.stderr, /position_rows engine/);
      const line = /position_rows engine: tsrs \((\d+) bridge call\(s\)\)/.exec(tsrs.stderr);
      if (!line || Number(line[1]) === 0) wrong.push(`${tree}: ${engineLines(tsrs.stderr).join(' / ')}`);
      const [left, right] = [ts6.rows.split('\n'), tsrs.rows.split('\n')];
      left.forEach((text, i) => {
        if (text === right[i]) return;
        const rows = (t: string): string[] => ((JSON.parse(t || '{}') as { r?: unknown[] }).r ?? [t]).map((r) => JSON.stringify(r));
        const [a, b] = [rows(text), rows(right[i])];
        a.forEach((row, n) => row === b[n] || wrong.push(`${tree} line ${i}\n  ts6  ${row}\n  tsrs ${b[n]}`));
        if (a.length !== b.length) wrong.push(`${tree} line ${i}: ${a.length} row(s) against ${b.length}`);
      });
    }
    assert.ok(trees.length >= 10, trees.join());
    assert.deepStrictEqual(wrong, [], wrong.join('\n'));
  });

  it('the written tree holds the shapes it is there for', async () => {
    const { rows } = await walk('shapes', { [TYPE_ENGINE_ENV]: undefined });
    assert.match(rows, /Unwrapped<T>/);
    assert.match(rows, /\.\.\. \d+ more \.\.\./);
    assert.match(rows, /"jsx"/);
    assert.match(rows, /"lint\.config\.mjs"/);
  });

  it('a signal part way hands the walk back to TypeScript 6, which writes the same file', async () => {
    const ts6 = await walk('shapes', { [TYPE_ENGINE_ENV]: undefined });
    const back = await walk('shapes', { [TYPE_ENGINE_ENV]: 'tsrs-all', CARRICK_TSRS_FALLBACK_AT: '40' });
    assert.match(back.stderr, /position_rows engine: ts6 \(forced_at_call\)/);
    assert.doesNotMatch(back.stderr, /position_rows engine: tsrs/);
    assert.strictEqual(back.rows, ts6.rows);
  });
});
