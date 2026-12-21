/**
 * The judge's walks read the probes through the compiler that judged them.
 *
 * `tsc` is TypeScript 7 and the walks were TypeScript 6, each with its own
 * default library: `RequestDestination` holds `'json'` in 7's and not in 6's,
 * so the field report named a field the judge had accepted. The walks now run
 * on TypeScript 7's API, and a compiler that fails there leaves the pairs
 * unchecked. Each question is a round trip, so the walks of many pairs go side
 * by side and share them.
 */

import { describe, it, before, after } from 'node:test';
import * as assert from 'node:assert';
import * as fs from 'node:fs';
import * as os from 'node:os';
import * as path from 'node:path';
import { pathToFileURL } from 'node:url';
import { runCheck } from '../src/capture/index.js';
import { judgeCompiler, judgeTscPath } from '../src/capture/check.js';
import { resolveVendored } from '../src/native-compiler.js';
import { skipWithoutTypeScriptSix } from './typescript-six-subject.js';
import type { CheckPairSpec, CheckResult, CheckStubInput } from '../src/capture/api.js';

const SURFACES: Record<string, string[]> = {
  orders: [
    // A member of the default library's union that every release has: 'json' joined it with TypeScript 7.1, and the compiler layer's run reads TypeScript 6's library files.
    "export type Lib_P = { mode: 'document' };",
    'export type Deep_P = { id: string; rows: Array<{ payload: any }>; late: { [k: string]: unknown } };',
    'export type Fields_P = { id: string; a?: number; data: { reason: string; kind: "x" | "y" }; extra: 1 };',
    'export type Union_P = { first: string } | { third: string };',
    'export type Json = string | number | boolean | null | Json[] | { [k: string]: Json };',
    'export type Open_P = { blob: Json; label: string };',
    'export type Global_P = { s: Shared; items: string[]; at: Date };',
    'export type Keyed_P = { id: string };',
    'export type Missing_P = { gone: NotDeclaredAnywhere["x"] };',
  ],
  web: [
    'export type Lib_C = { mode: RequestDestination; token: string };',
    'export type Deep_C = { id: string; rows: Array<{ payload: { at: string } }>; late: {} };',
    'export type Fields_C = { id: number; a: number; data: { reason?: string; kind: "x" }; needed: string };',
    'export type Union_C = { first?: string; second?: string };',
    "export type Open_C = { blob: { shape: string }; label: 'a' | 'b' };",
    'export type Global_C = { s: { a: string }; items: string[]; at: string };',
    'export declare const KEY: unique symbol;',
    'export type Keyed_C = { id: string; [KEY]: any; [Symbol.iterator](): Iterator<string>; __typename: any };',
    'export type Missing_C = { gone: string };',
  ],
  third: ['export type Own_P = { b: number };'],
};
/** Global-scope files: `third` adds a member to the interface orders declares. */
const GLOBALS: Record<string, string> = {
  orders: 'interface Shared { a: string }\n',
  third: 'interface Shared { b: number }\ninterface Array<T> { extra(): T }\n',
};

const pair = (key: string, producer = 'orders', alias = `${key}_P`): CheckPairSpec => ({
  pair_key: key,
  protocol: 'http',
  type_kind: 'response',
  producer: { service_name: producer, alias },
  consumer: { service_name: 'web', alias: `${key}_C` },
});
/** A pair as GraphQL carries it, and one as a socket does: there the consumer sends. */
const graphql = (key: string): CheckPairSpec => ({ ...pair(key), pair_key: `${key}Graphql`, protocol: 'graphql' });
const socket = (key: string): CheckPairSpec => {
  const { producer, consumer } = pair(key);
  return { pair_key: `${key}Socket`, protocol: 'socket', type_kind: 'both', producer: consumer, consumer: producer };
};
const KEYS = ['Deep', 'Fields', 'Union', 'Open', 'Global', 'Keyed', 'Missing'];
const PAIRS = [
  ...KEYS.map((k) => pair(k)),
  { ...pair('Global'), pair_key: 'third', producer: { service_name: 'third', alias: 'Own_P' } },
  ...['Union', 'Global'].flatMap((k) => [graphql(k), socket(k)]),
];

describe('the walks run on the compiler that judged', () => {
  let root: string;
  let stubs: CheckStubInput[];
  const ts6 = resolveVendored(path.join('typescript', 'bin', 'tsc'));

  before(() => {
    root = fs.mkdtempSync(path.join(os.tmpdir(), 'carrick-walk-ts7-'));
    stubs = Object.entries(SURFACES).map(([service_name, lines]) => {
      const stub_dir = path.join(root, service_name);
      fs.mkdirSync(path.join(stub_dir, 'types'), { recursive: true });
      fs.writeFileSync(
        path.join(stub_dir, 'package.json'),
        JSON.stringify({ name: `@carrick/${service_name}`, version: '0.0.0-carrick', types: './types/surface.d.ts' })
      );
      const global = GLOBALS[service_name];
      if (global) fs.writeFileSync(path.join(stub_dir, 'types', 'global.d.ts'), global);
      fs.writeFileSync(
        path.join(stub_dir, 'types', 'surface.d.ts'),
        [...(global ? ['/// <reference path="./global.d.ts" />'] : []), ...lines, ''].join('\n')
      );
      return { service_name, stub_dir };
    });
  });
  after(() => fs.rmSync(root, { recursive: true, force: true }));

  /** Verdicts without `codes`, which are `tsc`'s alone: one release names a
   * depth error TS2589 and the other TS5114. */
  const bodies = (result: CheckResult) =>
    Object.fromEntries(result.verdicts.map((v) => [v.pair_key, { ...v, codes: [] }]));

  it('names only the field the judge rejected', async () => {
    const result = await runCheck({ stubs, pairs: [pair('Lib')] });
    const { bucket, diagnostic } = result.verdicts[0];
    assert.strictEqual(bucket, 'incompatible');
    assert.match(diagnostic ?? '', /Fields that differ: 'token' is required/);
    assert.doesNotMatch(diagnostic ?? '', /'mode'/);
  });

  // The walks that set verdicts, with the pairs each must fire on: a walk
  // that finds nothing on either compiler would compare equal and prove nothing.
  const GATES: Record<string, string> = {
    Union: 'producer:union',
    UnionGraphql: 'producer:union',
    UnionSocket: 'consumer:union',
    Global: 'foreign:producer',
    GlobalGraphql: 'foreign:producer',
    GlobalSocket: 'foreign:consumer',
    // carrick#5801: the consumer requires an iterator method no body carries.
    Keyed: 'consumer:built',
  };

  it('reads every shape as the TypeScript 6 walk does', async (t) => {
    if (skipWithoutTypeScriptSix(t)) return;
    const seven = await runCheck({ stubs, pairs: PAIRS });
    const six = await runCheck({ stubs, pairs: PAIRS, tscPath: ts6 });
    assert.match(seven.judge ?? '', /^(TypeScript 7|tsrs 7)/);
    assert.match(six.judge ?? '', /^TypeScript 6/);
    for (const [key, gate] of Object.entries(GATES)) {
      assert.strictEqual(bodies(seven)[key].gate, gate, key);
      assert.strictEqual(bodies(seven)[key].bucket, 'unverifiable', key);
    }
    assert.deepStrictEqual(bodies(seven), bodies(six));
  });

  it('reads a pair the same alone as beside pairs with findings', async () => {
    const together = bodies(await runCheck({ stubs, pairs: PAIRS }));
    const third = PAIRS.filter((p) => p.pair_key === 'third');
    for (const spec of PAIRS) {
      // `Global` reads what `third` adds, and a stub no pair names is not in the program.
      const pairs = spec.pair_key.startsWith('Global') ? [spec, ...third] : [spec];
      const alone = bodies(await runCheck({ stubs, pairs }));
      assert.deepStrictEqual(alone[spec.pair_key], together[spec.pair_key], spec.pair_key);
    }
  });

  const ALIKE = 40;
  const alike = (i: number): CheckPairSpec => pair(`Alike${i}`);
  /** Two services of `ALIKE` types, one pair each, that differ in `id`. */
  const alikeStubs = (name: string, type: (i: number, id: string) => string, declared = ''): CheckStubInput[] =>
    [['orders', 'P', 'string'], ['web', 'C', 'number']].map(([service_name, side, id]) => {
      const stub_dir = path.join(root, `${name}-${service_name}`);
      fs.mkdirSync(path.join(stub_dir, 'types'), { recursive: true });
      fs.writeFileSync(
        path.join(stub_dir, 'package.json'),
        JSON.stringify({ name: `@carrick/${service_name}`, version: '0.0.0-carrick', types: './types/surface.d.ts' })
      );
      const lines = Array.from({ length: ALIKE }, (_, i) => `export type Alike${i}_${side} = ${type(i, id)};`);
      fs.writeFileSync(path.join(stub_dir, 'types', 'surface.d.ts'), [declared, ...lines, ''].join('\n'));
      return { service_name, stub_dir };
    });
  /** The requests the walks send for `pairs`, each as the questions it holds. */
  const requestsOf = async (input: CheckStubInput[], pairs: CheckPairSpec[]) => {
    const module = path.join(resolveVendored('typescript-native'), 'dist', 'api', 'syncChannel.js');
    const channel = (await import(pathToFileURL(module).href)).SyncRpcChannel.prototype;
    const { requestSync, requestBinarySync } = channel;
    const requests: { method: string; params: Record<string, unknown> }[][] = [];
    const record = (method: string, payload: string | Uint8Array) => {
      const params = JSON.parse(typeof payload === 'string' ? payload : Buffer.from(payload).toString());
      requests.push(method === 'batchRequests' ? params.requests : [{ method, params }]);
    };
    channel.requestSync = function (method: string, payload: string) {
      record(method, payload);
      return requestSync.call(this, method, payload);
    };
    channel.requestBinarySync = function (method: string, payload: Uint8Array) {
      record(method, payload);
      return requestBinarySync.call(this, method, payload);
    };
    try {
      const { verdicts } = await runCheck({ stubs: input, pairs });
      assert.deepStrictEqual(verdicts.map((v) => v.bucket), pairs.map(() => 'incompatible'));
    } finally {
      Object.assign(channel, { requestSync, requestBinarySync });
    }
    return requests;
  };

  it('asks for many pairs in little more than the requests of one', async () => {
    const input = alikeStubs(
      'own',
      (i, id) => `{ id: ${id}; n${i}: number; owner: { name: string; tags${i}: string[] }; lines: { sku${i}: string }[] }`
    );
    const pairs = Array.from({ length: ALIKE }, (_, i) => alike(i));
    const one = (await requestsOf(input, [pairs[0]])).length;
    const many = (await requestsOf(input, pairs)).length;
    assert.ok(one > 20, `one pair takes ${one} requests`);
    assert.ok(many < 2 * one, `${ALIKE} pairs take ${many} requests and one takes ${one}`);
  });

  it('asks once about what many pairs share', async () => {
    const input = alikeStubs(
      'shared',
      (_, id) => `{ id: ${id}; order: Order; s: Shared }`,
      'interface Order { name: string; lines: { sku: string; at: Date }[] }\ndeclare global { interface Shared { a: string } }'
    );
    const pairs = Array.from({ length: ALIKE }, (_, i) => alike(i));
    const asked = new Map<string, number>();
    for (const { method, params } of (await requestsOf(input, pairs)).flat()) {
      if (!/^get((?:Cached)?SourceFile|PropertiesOfType|TypeOfSymbolAtLocation|TypeArguments)$/.test(method)) continue;
      // A member has one type wherever it is read from.
      const { location: _, ...about } = params;
      const question = `${method} ${JSON.stringify(about)}`;
      asked.set(question, (asked.get(question) ?? 0) + 1);
    }
    for (const method of ['getSourceFile', 'getPropertiesOfType', 'getTypeOfSymbolAtLocation']) {
      assert.ok([...asked.keys()].some((q) => q.startsWith(method)), `${method} is asked`);
    }
    assert.deepStrictEqual([...asked].filter(([, times]) => times > 1), []);
  });

  /** A platform package whose `tsc` judges as the real one does, and whose API
   * process runs `api` instead. */
  const nativeWithApi = (name: string, api: string): string => {
    const native = judgeTscPath();
    const dir = path.join(root, 'node_modules', '@typescript', `typescript-${name}`);
    fs.mkdirSync(path.join(dir, 'lib'), { recursive: true });
    fs.writeFileSync(
      path.join(dir, 'package.json'),
      JSON.stringify({ name: `@typescript/typescript-${name}`, version: judgeCompiler().version })
    );
    const tsc = path.join(dir, 'lib', 'tsc');
    fs.writeFileSync(
      tsc,
      `#!/bin/sh\nnative="${native}"\nif [ "$1" = --api ]; then ${api}; else exec "$native" "$@"; fi\n`,
      { mode: 0o755 }
    );
    return tsc;
  };
  const assertUnchecked = (result: CheckResult, gate: string, says: RegExp) => {
    assert.strictEqual(result.success, false);
    assert.match(result.errors.join('\n'), says);
    assert.strictEqual(result.verdicts.length, PAIRS.length);
    for (const v of result.verdicts) {
      assert.strictEqual(v.bucket, 'unverifiable', JSON.stringify(v));
      assert.strictEqual(v.gate, gate);
      assert.strictEqual(v.resolved, false);
      assert.match(v.unresolved_reason ?? '', says);
    }
  };

  it('checks no pair when the compiler never answers', { timeout: 60_000 }, async () => {
    const tscPath = nativeWithApi('hung', 'exec sleep 600');
    const result = await runCheck({ stubs, pairs: PAIRS, tscPath, walkAnswerLimitMs: 500 });
    assertUnchecked(result, 'walk:timeout', /the type checker did not answer within 0\.5 s/);
    assert.strictEqual(result.compiler_end?.signal, 'SIGKILL');
  });

  it('checks no pair when the compiler stops answering part way', { timeout: 60_000 }, async () => {
    const tscPath = nativeWithApi('stuck', '"$native" "$@" | { dd bs=1 count=30000 2>/dev/null; exec sleep 20 >&-; }');
    const result = await runCheck({ stubs, pairs: PAIRS, tscPath, walkAnswerLimitMs: 2_000 });
    assertUnchecked(result, 'walk:timeout', /did not answer within 2 s/);
  });

  it('checks no pair when the compiler dies part way', { timeout: 60_000 }, async () => {
    const tscPath = nativeWithApi('cut', '"$native" "$@" | { dd bs=1 count=30000 2>/dev/null; kill -9 $$; }');
    const result = await runCheck({ stubs, pairs: PAIRS, tscPath });
    assertUnchecked(result, 'walk:failed', /the type checker failed: /);
  });
});
