/**
 * The judge's GraphQL rules, exported for the held check (S-G1).
 *
 * (1) The probe text is pinned: `buildProbe(...).source` for twelve fixed
 *     pairs equals the text captured before the rules were extracted.
 * (2) Agreement (P13): over typed pairs the judge's `compatible` and
 *     `unverifiable` are silent in the held form and its `incompatible`
 *     speaks, by the native compiler over both texts.
 * (3) `write_shadow` carries the rules, and a leaf only for the roots the
 *     judge reads in the scalar form.
 */
import { describe, it, before, after } from 'node:test';
import assert from 'node:assert/strict';
import * as fs from 'node:fs';
import * as os from 'node:os';
import * as path from 'node:path';
import { spawnSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';
import {
  buildProbe,
  graphqlDeclaredDeclarations,
  graphqlDeclaredRule,
  jsonWireDeclarations,
  jsonWireRule,
  judgeTolerances,
} from '../src/capture/check-probe.js';
import { runCheck } from '../src/capture/index.js';
import { heldGraphql, heldWire } from '../src/held-shadow.js';
import type { CheckPairSpec, CheckStubInput, CheckVerdict } from '../src/capture/api.js';
import { FIXED_SPECS, SHOP_TYPES, typesOf } from './check-probe-held-graphql-specs.js';
import { nativeTsc, scratch } from './held-shadow-support.js';
import { SIDECAR_PATH } from './helpers.js';

const here = path.dirname(fileURLToPath(import.meta.url));
const GOLDEN: Record<string, string> = JSON.parse(
  fs.readFileSync(
    path.resolve(here, '..', '..', 'test', 'fixtures', 'check-probe-held-graphql.golden.json'),
    'utf8'
  )
);

describe('the judge probe text is unchanged by the rule extraction', () => {
  for (const spec of FIXED_SPECS) {
    it(`${spec.pair_key}: buildProbe source equals the captured text`, () => {
      const { source } = buildProbe(spec, (n) => `@carrick/${n}`, undefined, undefined, typesOf);
      assert.equal(source, GOLDEN[spec.pair_key]);
    });
  }

  it('the golden file holds exactly the fixed specs', () => {
    assert.deepEqual(Object.keys(GOLDEN).sort(), FIXED_SPECS.map((s) => s.pair_key).sort());
  });

  it('the declared line (carrick#4726) follows the wire line in every scalar-form probe', () => {
    const rule = [
      ...graphqlDeclaredDeclarations(''),
      `type GqlDeclared = ${graphqlDeclaredRule('GqlWire', 'GqlExpected', 'GqlComparandLeaf', '')};`,
      'declare const sentDeclared: GqlDeclared;',
      'const expectedDeclared: GqlExpected = sentDeclared;',
      `type GqlDeclaredRead = ${graphqlDeclaredRule('GqlWire', 'GqlExpected', 'GqlComparandLeaf', '', 'unread')};`,
      'declare const sentDeclaredRead: GqlDeclaredRead;',
      'const expectedDeclaredRead: GqlExpected = sentDeclaredRead;',
    ].join('\n');
    for (const key of Object.keys(GOLDEN)) {
      if (key.startsWith('scalar-')) assert.ok(GOLDEN[key].endsWith(`const expectedWire: GqlExpected = sentWire;\n${rule}\n`), key);
      else assert.ok(!GOLDEN[key].includes('GqlSdlFilled'), key);
    }
  });

  it('the declared rule names only prefixed declarations under a prefix', () => {
    const text = [
      ...graphqlDeclaredDeclarations('__carrick_'),
      graphqlDeclaredRule('W', 'X', 'L', '__carrick_'),
      graphqlDeclaredRule('W', 'X', 'L', '__carrick_', 'unread'),
    ].join('\n');
    assert.deepEqual(text.match(/(?<!__carrick_)\bGql\w+/g), null);
  });
});

interface Case {
  key: string;
  sent: string;
  expected: string;
  root?: string;
  /** The judge's bucket for the pair. */
  bucket: 'compatible' | 'incompatible' | 'unverifiable';
  /** The judge's gate, for an `unverifiable` pair. */
  gate?: string;
}

const CASES: Case[] = [
  { key: 'typename-relaxed', root: 'order', sent: '{ id: string; total: number }', expected: "{ __typename: 'Order'; id: string; total: number }", bucket: 'compatible' },
  { key: 'typename-wrong', root: 'order', sent: "{ __typename: 'Order'; id: string }", expected: "{ __typename: 'Line'; id: string }", bucket: 'incompatible' },
  { key: 'envelope-ok', root: 'orders', sent: '{ items: { id: string }[]; count: number }', expected: '{ id: string }[]', bucket: 'compatible' },
  { key: 'envelope-break', root: 'orders', sent: '{ items: { id: string }[]; count: number }', expected: '{ id: number }[]', bucket: 'incompatible' },
  { key: 'scalar-leaf', root: 'order', sent: '{ id: bigint }', expected: '{ id: string }', bucket: 'compatible' },
  // The judge's scalar rule reads any value on a built-in leaf as that scalar's type; the held form says the same.
  // The envelope unwrap moves the leaf to the envelope field's: `id` is read as an `ID` there.
  { key: 'envelope-scalar-leaf', root: 'orderPage', sent: '{ edges: { id: bigint }[]; totalCount: number }', expected: '{ id: string }[]', bucket: 'compatible' },
  { key: 'scalar-leaf-pinned', root: 'order', sent: '{ pending: string }', expected: '{ pending: boolean }', bucket: 'compatible' },
  { key: 'custom-scalar-ok', root: 'order', sent: '{ price: Date }', expected: '{ price: string }', bucket: 'compatible' },
  { key: 'custom-scalar-break', root: 'order', sent: '{ price: number }', expected: '{ price: string }', bucket: 'incompatible' },
  { key: 'list-ok', root: 'orders', sent: '{ id: string }[]', expected: '{ id: string }[]', bucket: 'compatible' },
  { key: 'list-break', root: 'orders', sent: '{ id: string }[]', expected: '{ id: number }[]', bucket: 'incompatible' },
  { key: 'null-ok', root: 'order', sent: '{ id: string } | null', expected: '{ id: string } | null', bucket: 'compatible' },
  { key: 'null-break', root: 'order', sent: '{ id: string } | null', expected: '{ id: string }', bucket: 'incompatible' },
  // carrick#4940: a root Boolean or ID the serializer rejects speaks; below an object, or where the serializer accepts, it does not.
  { key: 'reject-root-bool', root: 'confirm', sent: 'string', expected: 'boolean | null', bucket: 'incompatible' },
  { key: 'reject-root-id', root: 'tag', sent: 'boolean', expected: 'string', bucket: 'incompatible' },
  { key: 'reject-below-object', root: 'order', sent: '{ id: boolean; pending: string }', expected: '{ id: string; pending: boolean }', bucket: 'compatible' },
  { key: 'accept-root-bool-number', root: 'confirm', sent: 'number', expected: 'boolean | null', bucket: 'compatible' },
  { key: 'accept-root-string-bool', root: 'note', sent: 'boolean', expected: 'string | null', bucket: 'compatible' },
  { key: 'field-not-in-sdl', root: 'order', sent: '{ id: string }', expected: '{ id: string; missing: string }', bucket: 'incompatible' },
  // carrick#4726: a field the record lacks or converts is read in the type the schema declares, by the judge and the held form alike.
  { key: 'rf-absent-label', root: 'order', sent: '{ id: string; total: number }', expected: '{ id: string; label: string | null }', bucket: 'compatible' },
  { key: 'rf-absent-nested-sku', root: 'order', sent: '{ id: string; lines: { qty: number }[] }', expected: '{ id: string; lines: { sku: string }[] }', bucket: 'compatible' },
  { key: 'rf-converted-lines', root: 'order', sent: '{ id: string; lines: string }', expected: '{ id: string; lines: { sku: string }[] }', bucket: 'compatible' },
  { key: 'rf-absent-list', root: 'orders', sent: '{ id: string }[]', expected: '{ id: string; total: number }[]', bucket: 'compatible' },
  { key: 'rf-absent-typename', root: 'order', sent: '{ id: string; lines: { qty: number }[] }', expected: "{ __typename: 'Order'; id: string; lines: { __typename: 'Line'; sku: string }[] }", bucket: 'compatible' },
  // A key the table cannot answer (an alias) inside an absent object: the judge abstains, the held form is silent.
  { key: 'rf-absent-alias', root: 'order', sent: '{ id: string }', expected: '{ id: string; lines: { code: string }[] }', bucket: 'unverifiable', gate: 'producer:undeclared_selection' },
  // The declared type decides, so it breaks too: a nullable field read as non-null, a scalar read as another, a list read as a string.
  { key: 'rf-absent-nullable-read-non-null', root: 'order', sent: '{ id: string; total: number }', expected: '{ id: string; label: string }', bucket: 'incompatible' },
  { key: 'rf-absent-wrong-scalar', root: 'order', sent: '{ id: string }', expected: '{ id: string; total: string }', bucket: 'incompatible' },
  { key: 'rf-converted-read-as-string', root: 'order', sent: '{ id: string; lines: string }', expected: '{ id: string; lines: string }', bucket: 'compatible' },
  { key: 'rf-absent-list-read-as-string', root: 'order', sent: '{ id: string }', expected: '{ id: string; lines: string }', bucket: 'incompatible' },
  // carrick#4747: an enum is a string on the wire. A reading that can never hold one breaks, in the judge and the held form alike; one that can is untouched (values unmeasured).
  { key: 'rf-enum-number', root: 'order', sent: '{ id: string }', expected: '{ id: string; state: number }', bucket: 'incompatible' },
  { key: 'rf-enum-object', root: 'order', sent: '{ id: string }', expected: '{ id: string; state: { name: string } }', bucket: 'incompatible' },
  { key: 'rf-enum-string', root: 'order', sent: '{ id: string }', expected: '{ id: string; state: string }', bucket: 'compatible' },
  { key: 'rf-enum-union', root: 'order', sent: '{ id: string }', expected: "{ id: string; state: 'OPEN' | 'DONE' | null }", bucket: 'compatible' },
  // A real leaf mismatch beside an absent field, and a sub-field the schema does not declare, stay breaks.
  { key: 'json-ok', sent: '{ at: Date }', expected: '{ at: string }', bucket: 'compatible' },
  { key: 'json-break', sent: '{ at: number }', expected: '{ at: string }', bucket: 'incompatible' },
];

function writeStub(dir: string, serviceName: string, surface: string): void {
  const stubDir = path.join(dir, serviceName);
  fs.mkdirSync(path.join(stubDir, 'types'), { recursive: true });
  fs.writeFileSync(
    path.join(stubDir, 'package.json'),
    JSON.stringify({ name: `@carrick/${serviceName}`, version: '0.0.0-carrick', private: true, types: './types/surface.d.ts' }) + '\n'
  );
  fs.writeFileSync(path.join(stubDir, 'types', 'surface.d.ts'), surface);
}

/** The held check of one pair: the engine's declarations, then the call a placed check would write. */
function heldSource(c: Case): string {
  const hg = heldGraphql(SHOP_TYPES, [{ type: 'Query', field: 'order' }, { type: 'Query', field: 'orders' }, { type: 'Query', field: 'orderPage' }, { type: 'Query', field: 'confirm' }, { type: 'Query', field: 'tag' }, { type: 'Query', field: 'note' }]);
  const leaf = c.root === undefined ? undefined : hg.leaves[`Query.${c.root}`];
  const form = leaf === undefined ? '__carrick_GqlSent<Awaited<V>, E>' : '__carrick_GqlSentS<Awaited<V>, E, L>';
  return (
    [
      ...heldWire(),
      ...judgeTolerances('__carrick_').declarations,
      ...hg.lines,
      ...(hg.types_decl === null ? [] : [hg.types_decl]),
      `type S = ${c.sent};`,
      `type E = ${c.expected};`,
      ...(leaf === undefined ? [] : [`type L = ${JSON.stringify(leaf)};`]),
      `declare function send<V>(v: V, c: (o: ${form}) => __carrick_GqlExpected<E>): V;`,
      'declare const v: S;',
      'send(v, (o) => o);',
    ].join('\n') + '\n'
  );
}

/** The native compiler's error lines for one standalone file (strict, no libs beyond es2022). */
function tscErrors(source: string): string[] {
  const dir = scratch('held-gql-');
  const file = path.join(dir, 'a.ts');
  fs.writeFileSync(file, source);
  const run = spawnSync(nativeTsc(), ['--noEmit', '--strict', '--target', 'es2022', '--lib', 'es2022', '--ignoreConfig', '--pretty', 'false', file], {
    cwd: dir,
    encoding: 'utf8',
  });
  return run.stdout.split('\n').filter((l) => /error TS\d+/.test(l));
}

describe('the held GraphQL form agrees with the judge over typed pairs (P13)', () => {
  let root: string;
  let verdicts: Map<string, CheckVerdict>;

  before(async () => {
    root = fs.mkdtempSync(path.join(os.tmpdir(), 'carrick-held-gql-agree-'));
    writeStub(root, 'shop', CASES.map((c) => `export type S_${c.key.replace(/-/g, '_')} = ${c.sent};`).join('\n') + '\n');
    writeStub(root, 'till', CASES.map((c) => `export type E_${c.key.replace(/-/g, '_')} = ${c.expected};`).join('\n') + '\n');
    const pairs: CheckPairSpec[] = CASES.map((c) => ({
      pair_key: c.key,
      protocol: 'graphql',
      type_kind: 'response',
      producer: { service_name: 'shop', alias: `S_${c.key.replace(/-/g, '_')}` },
      consumer: { service_name: 'till', alias: `E_${c.key.replace(/-/g, '_')}` },
      ...(c.root === undefined ? {} : { graphql_root: { type: 'Query', field: c.root } }),
    }));
    const stubs: CheckStubInput[] = [
      { service_name: 'shop', stub_dir: path.join(root, 'shop'), graphql_types: SHOP_TYPES },
      { service_name: 'till', stub_dir: path.join(root, 'till') },
    ];
    const result = await runCheck({ stubs, pairs });
    assert.strictEqual(result.success, true, JSON.stringify(result.errors));
    verdicts = new Map(result.verdicts.map((v) => [v.pair_key, v]));
  });

  after(() => {
    fs.rmSync(root, { recursive: true, force: true });
  });

  for (const c of CASES) {
    it(`${c.key}: judge ${c.bucket}, held ${c.bucket === 'incompatible' ? 'speaks' : 'is silent'}`, () => {
      const v = verdicts.get(c.key);
      assert.ok(v, `verdict for ${c.key}`);
      assert.strictEqual(v.bucket, c.bucket, JSON.stringify(v));
      if (c.gate !== undefined) assert.strictEqual(v.gate, c.gate, JSON.stringify(v));
      const errors = tscErrors(heldSource(c));
      if (c.bucket === 'incompatible') assert.ok(errors.length > 0, 'held should speak');
      else assert.deepEqual(errors, []);
    });
  }
});

/**
 * A type too deep to instantiate (carrick#4726, carrick#4691): a recursive
 * JSON value beside a Date. The held form never reads compatible on it, and
 * the judge's declared line never clears it.
 */
const DOC = 'type Doc = string | number | boolean | null | Doc[] | { [key: string]: Doc };';
const DEEP: Case[] = [
  // carrick#4691, open: the TS2589 lands on the wire alias and the wire line is silent, so the judge reads compatible, as on main.
  { key: 'deep-doc', root: 'order', sent: '{ id: string; meta: Doc; placed: Date }', expected: '{ id: string; meta: { color: string }; placed: string }', bucket: 'compatible' },
  // The wire line fails, so the declared line would decide; it is built on the too-deep wire type: unverifiable (main: unverifiable, the record-field gate).
  { key: 'deep-doc-lines', root: 'order', sent: '{ id: string; lines: Doc; placed: Date }', expected: '{ id: string; lines: { sku: string }[]; label: string | null; placed: string }', bucket: 'unverifiable' },
];

describe('a too-deep type: the held form speaks, and the declared line never clears it', () => {
  let root: string;
  let verdicts: Map<string, CheckVerdict>;

  before(async () => {
    root = fs.mkdtempSync(path.join(os.tmpdir(), 'carrick-held-gql-deep-'));
    writeStub(root, 'shop', [DOC, ...DEEP.map((c) => `export type S_${c.key.replace(/-/g, '_')} = ${c.sent};`)].join('\n') + '\n');
    writeStub(root, 'till', DEEP.map((c) => `export type E_${c.key.replace(/-/g, '_')} = ${c.expected};`).join('\n') + '\n');
    const pairs: CheckPairSpec[] = DEEP.map((c) => ({
      pair_key: c.key,
      protocol: 'graphql',
      type_kind: 'response',
      producer: { service_name: 'shop', alias: `S_${c.key.replace(/-/g, '_')}` },
      consumer: { service_name: 'till', alias: `E_${c.key.replace(/-/g, '_')}` },
      graphql_root: { type: 'Query', field: c.root! },
    }));
    const stubs: CheckStubInput[] = [
      { service_name: 'shop', stub_dir: path.join(root, 'shop'), graphql_types: SHOP_TYPES },
      { service_name: 'till', stub_dir: path.join(root, 'till') },
    ];
    const result = await runCheck({ stubs, pairs });
    assert.strictEqual(result.success, true, JSON.stringify(result.errors));
    verdicts = new Map(result.verdicts.map((v) => [v.pair_key, v]));
  });

  after(() => {
    fs.rmSync(root, { recursive: true, force: true });
  });

  for (const c of DEEP) {
    it(`${c.key}: judge ${c.bucket}, the held form speaks`, () => {
      const v = verdicts.get(c.key);
      assert.ok(v, `verdict for ${c.key}`);
      assert.strictEqual(v.bucket, c.bucket, JSON.stringify(v));
      const errors = tscErrors(heldSource(c).replace('type S = ', `${DOC}\ntype S = `));
      // 7.1 renames the too-deep code TS2589 to TS5114; the held form speaks either way (carrick#4691, carrick#4726, open, unchanged).
      assert.ok(errors.some((e) => /TS2589|TS5114/.test(e)), JSON.stringify(errors));
    });
  }
});

/**
 * carrick#4940: the held check's `"wire"` mode (`npm/carrick/src/held/place.ts`) swaps a scalar-form
 * callback's `__carrick_GqlSentS` for `__carrick_GqlWire`. That held text speaks exactly where the judge's
 * own wire line (`plan.wireAssignmentLine`) fails, so the mode is the judge's line, not a second rule.
 */
const CONVERTED: Case[] = [
  // An object field each list element holds as a plain value: the declared fill reads it in the schema's type.
  { key: 'wire-converted-in-list', root: 'orders', sent: '{ id: string; lines: string }[]', expected: '{ id: string; lines: { sku: string }[] }[]', bucket: 'compatible' },
];

describe('the held wire mode speaks exactly where the judge\'s wire line fails (carrick#4940)', () => {
  const hg = heldGraphql(SHOP_TYPES, [{ type: 'Query', field: 'order' }, { type: 'Query', field: 'orders' }, { type: 'Query', field: 'orderPage' }]);
  const scalar = [...CASES, ...CONVERTED].filter((c) => c.root !== undefined && hg.leaves[`Query.${c.root}`] !== undefined);
  const alias = (side: 'S' | 'E', c: Case): string => `${side}_${c.key.replace(/-/g, '_')}`;

  /** Whether the judge's probe for the pair raises an error on its wire line, with the stub imports inlined line for line. */
  function judgeWireFails(c: Case): boolean {
    const plan = buildProbe(
      {
        pair_key: c.key,
        protocol: 'graphql',
        type_kind: 'response',
        producer: { service_name: 'shop', alias: alias('S', c) },
        consumer: { service_name: 'till', alias: alias('E', c) },
        graphql_root: { type: 'Query', field: c.root! },
      },
      (n) => `@carrick/${n}`,
      undefined,
      undefined,
      typesOf
    );
    assert.ok(plan.wireAssignmentLine !== undefined, c.key);
    const source = plan.source
      .split('\n')
      .map((line) =>
        line
          .replace(/^import type \{ \w+ as (\w+) \} from '@carrick\/shop';$/, `type $1 = ${c.sent};`)
          .replace(/^import type \{ \w+ as (\w+) \} from '@carrick\/till';$/, `type $1 = ${c.expected};`)
      )
      .join('\n');
    assert.ok(!source.includes("from '@carrick/"), `${c.key}: every stub import is inlined`);
    return tscErrors(source).some((l) => l.includes(`a.ts(${plan.wireAssignmentLine},`));
  }

  for (const c of scalar) {
    it(`${c.key}: the held wire mode agrees with the judge's wire line`, () => {
      const held = tscErrors(heldSource(c).replace('__carrick_GqlSentS<Awaited<V>, E, L>', '__carrick_GqlWire<Awaited<V>, E, L>'));
      assert.strictEqual(held.length > 0, judgeWireFails(c), JSON.stringify(held));
    });
  }

  it('the converted pairs are silent in the clean form and speak in the wire mode (the case is not vacuous)', () => {
    for (const c of [...CONVERTED, CASES.find((x) => x.key === 'rf-converted-lines')!]) {
      assert.deepEqual(tscErrors(heldSource(c)), [], c.key);
      assert.strictEqual(judgeWireFails(c), true, c.key);
    }
  });
});

describe('write_shadow carries the judge\'s GraphQL rules', () => {
  const FIXTURE = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..', '..', 'test', 'fixtures', 'held-node');

  function shadowAnswer(graphql?: object): Record<string, any> {
    const run = spawnSync('node', [SIDECAR_PATH], {
      cwd: os.tmpdir(),
      input:
        [
          { action: 'init', request_id: 'i', repo_root: FIXTURE, scan_root: FIXTURE },
          { action: 'write_shadow', request_id: 's', out_dir: scratch('held-gql-shadow-'), ...(graphql === undefined ? {} : { graphql }) },
          { action: 'shutdown', request_id: 'x' },
        ]
          .map((l) => JSON.stringify(l))
          .join('\n') + '\n',
      encoding: 'utf8',
      timeout: 120_000,
      maxBuffer: 64 * 1024 * 1024,
    });
    const answer = run.stdout
      .split('\n')
      .filter((l) => l.trim().startsWith('{'))
      .map((l) => JSON.parse(l) as Record<string, any>)
      .find((a) => a.request_id === 's');
    assert.ok(answer && answer.status === 'success', run.stdout + run.stderr);
    return answer;
  }

  it('a leaf only for the roots the judge reads in the scalar form; the table holds what they reach', () => {
    const a = shadowAnswer({
      types: SHOP_TYPES,
      roots: [
        { type: 'Query', field: 'order' },
        { type: 'Mutation', field: 'createOrder' },
        { type: 'Query', field: 'unlisted' },
      ],
    });
    assert.deepEqual(Object.keys(a.graphql.leaves).sort(), ['Mutation.createOrder', 'Query.order']);
    assert.deepEqual(a.graphql.leaves['Query.order'], { type: 'Order' });
    assert.match(a.graphql.types_decl, /^type __carrick_GqlTypes = \{"Line":/);
    assert.ok(a.graphql.lines.some((l: string) => l.startsWith('type __carrick_GqlSentS<S, E, R>')));
    assert.ok(a.graphql.lines.some((l: string) => l.startsWith('type __carrick_GqlSent<S, E>')));
  });

  it('no scalar-form root: the JSON form only, and no table is declared', () => {
    const a = shadowAnswer({ types: SHOP_TYPES, roots: [{ type: 'Query', field: 'unlisted' }] });
    assert.deepEqual(a.graphql.leaves, {});
    assert.strictEqual(a.graphql.types_decl, null);
    assert.ok(!a.graphql.lines.some((l: string) => l.includes('GqlSentS') || l.includes('GqlTypes')));
  });

  it('without a GraphQL table the answer is what it was', () => {
    const a = shadowAnswer();
    assert.strictEqual('graphql' in a, false);
    assert.deepEqual(a.wire, [...jsonWireDeclarations('__carrick_'), `type __carrick_Wire<S, E> = ${jsonWireRule('S', 'E', '__carrick_')};`]);
  });
});
