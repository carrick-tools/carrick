/**
 * carrick#5557, the rest: the trace from a plain `any` back to a value an
 * unresolved import gave (`valueFromUnresolved`) follows five more forms the
 * source writes a value through:
 *  - `a ?? b` and `a || b`: either operand;
 *  - `c ? a : b`: either branch;
 *  - an array literal: any element, reached here through a destructuring;
 *  - a call to a function declared in the scanned tree with no return
 *    annotation: any of its `return` expressions.
 *
 * Each form reads a value off the event of a workspace package whose types do
 * not resolve on the checkout: the callback that receives it has no signature
 * to be typed by, so the value is a plain `any`, which reads like an `any` the
 * author wrote. Beside each sits a twin built from an `any` the author wrote,
 * which stays `declared`; a function whose return the author annotates `any`
 * ends the trace there.
 */

import { describe, it, before, after } from 'node:test';
import * as assert from 'node:assert';
import * as fs from 'node:fs';
import * as os from 'node:os';
import * as path from 'node:path';
import { captureStub } from '../src/capture/index.js';
import type { CaptureAliasRecord, CaptureAnchorRequest } from '../src/capture/api.js';

const ROUTE = 'src/route.ts';

const ROUTE_TS = [
  "import { bus } from '@fixture/events';",
  'declare const authorAny: any;',
  'declare const flag: boolean;',
  '',
  'export function nullish() {',
  "  bus.on('event', (evt) => {",
  "    const viaNullish = { v: evt.seq ?? 'none', n: 1 };",
  '    return viaNullish;',
  '  });',
  "  const nullishTwin = { v: authorAny ?? 'none', n: 1 };",
  '  return nullishTwin;',
  '}',
  'export function either() {',
  "  bus.on('event', (evt) => {",
  "    const viaOr = { v: evt.seq || 'none', n: 1 };",
  '    return viaOr;',
  '  });',
  "  const orTwin = { v: authorAny || 'none', n: 1 };",
  '  return orTwin;',
  '}',
  'export function branch() {',
  "  bus.on('event', (evt) => {",
  "    const viaBranch = { v: flag ? 'none' : evt.seq, n: 1 };",
  '    return viaBranch;',
  '  });',
  "  const branchTwin = { v: flag ? 'none' : authorAny, n: 1 };",
  '  return branchTwin;',
  '}',
  'export function listed() {',
  "  bus.on('event', (evt) => {",
  '    const [first] = [evt.seq, 1];',
  '    const viaArray = { v: first, n: 1 };',
  '    return viaArray;',
  '  });',
  '  const [firstAny] = [authorAny, 1];',
  '  const arrayTwin = { v: firstAny, n: 1 };',
  '  return arrayTwin;',
  '}',
  'export function called() {',
  "  bus.on('event', (evt) => {",
  '    const read = () => evt.seq;',
  '    function readBlock() {',
  "      if (flag) return 'none';",
  '      return evt.seq;',
  '    }',
  '    const readStated = (): any => evt.seq;',
  '    const viaCall = { v: read(), w: readBlock(), n: 1 };',
  '    return viaCall;',
  '    const statedCall = { v: readStated(), n: 1 };',
  '    return statedCall;',
  '  });',
  '  const readAny = () => authorAny;',
  '  const callTwin = { v: readAny(), n: 1 };',
  '  return callTwin;',
  '}',
  '',
].join('\n');

const FILES: Record<string, string> = {
  'package.json': JSON.stringify({ name: 'mono', private: true, workspaces: ['packages/*', 'services/*'] }),
  // Built output named, never built: only the source is on the checkout.
  'packages/events/package.json': JSON.stringify({
    name: '@fixture/events',
    version: '1.0.0',
    main: 'dist/index.js',
    types: 'dist/index.d.ts',
  }),
  'packages/events/src/index.ts':
    'export const bus = { on(_e: string, _f: (evt: { seq: string }) => void) {} };\n',
  'services/api/package.json': JSON.stringify({ name: 'api', dependencies: { '@fixture/events': '*' } }),
  'services/api/tsconfig.json': JSON.stringify({
    compilerOptions: {
      target: 'ES2022',
      module: 'ESNext',
      moduleResolution: 'Bundler',
      strict: true,
      skipLibCheck: true,
      allowUnreachableCode: true,
    },
    include: ['src'],
  }),
  [`services/api/${ROUTE}`]: ROUTE_TS,
};

function lineOf(text: string): number {
  const at = ROUTE_TS.indexOf(text);
  assert.ok(at >= 0, `fixture must contain: ${text}`);
  return ROUTE_TS.slice(0, at).split('\n').length;
}

/** An infer anchor at `return <name>;`, as the driver sends one for an open text. */
function returned(name: string): CaptureAnchorRequest {
  return {
    kind: 'infer',
    alias: `Endpoint_${name}_Response`,
    source_file: ROUTE,
    anchor_origin: 'deterministic-infer',
    line_number: lineOf(`return ${name};`),
    expression_text: name,
  };
}

/** `[path, reason]` per finding, in the record's order. */
function reasons(record: CaptureAliasRecord | undefined): Array<[string, string]> {
  assert.ok(record, 'the alias must have a record');
  return (record.any_provenance ?? []).map((finding) => [finding.path, finding.reason]);
}

describe('carrick#5557: the value trace follows ??, ||, ?:, array literals and in-tree calls', () => {
  let root: string;
  let records: Map<string, CaptureAliasRecord>;
  const record = (name: string) => records.get(`Endpoint_${name}_Response`);

  before(() => {
    root = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), 'carrick-5557-forms-')));
    for (const [rel, text] of Object.entries(FILES)) {
      fs.mkdirSync(path.dirname(path.join(root, rel)), { recursive: true });
      fs.writeFileSync(path.join(root, rel), text);
    }
    // The link an install writes for a workspace package.
    fs.mkdirSync(path.join(root, 'node_modules/@fixture'), { recursive: true });
    fs.symlinkSync(path.join(root, 'packages/events'), path.join(root, 'node_modules/@fixture/events'));
    const service = path.join(root, 'services/api');
    const names = [
      'viaNullish',
      'nullishTwin',
      'viaOr',
      'orTwin',
      'viaBranch',
      'branchTwin',
      'viaArray',
      'arrayTwin',
      'viaCall',
      'statedCall',
      'callTwin',
    ];
    const result = captureStub({
      repoRoot: service,
      serviceName: 'api',
      outDir: path.join(root, 'stub'),
      anchors: names.map(returned),
    });
    assert.ok(result.success, `capture failed: ${JSON.stringify(result.errors)}`);
    records = new Map(result.aliases.map((r) => [r.alias, r]));
  });

  after(() => {
    fs.rmSync(root, { recursive: true, force: true });
  });

  it('a ?? b: an operand from the package is an unresolved import', () => {
    assert.deepStrictEqual(reasons(record('viaNullish')), [['v', 'unresolved_import']]);
  });

  it("a ?? b: the author's any stays declared", () => {
    assert.deepStrictEqual(reasons(record('nullishTwin')), [['v', 'declared']]);
  });

  it('a || b: an operand from the package is an unresolved import', () => {
    assert.deepStrictEqual(reasons(record('viaOr')), [['v', 'unresolved_import']]);
  });

  it("a || b: the author's any stays declared", () => {
    assert.deepStrictEqual(reasons(record('orTwin')), [['v', 'declared']]);
  });

  it('c ? a : b: a branch from the package is an unresolved import', () => {
    assert.deepStrictEqual(reasons(record('viaBranch')), [['v', 'unresolved_import']]);
  });

  it("c ? a : b: the author's any stays declared", () => {
    assert.deepStrictEqual(reasons(record('branchTwin')), [['v', 'declared']]);
  });

  it('an array literal: an element from the package is an unresolved import', () => {
    assert.deepStrictEqual(reasons(record('viaArray')), [['v', 'unresolved_import']]);
  });

  it("an array literal: the author's any stays declared", () => {
    assert.deepStrictEqual(reasons(record('arrayTwin')), [['v', 'declared']]);
  });

  it('a call to an in-tree function with no return annotation: a return from the package is an unresolved import', () => {
    assert.deepStrictEqual(reasons(record('viaCall')), [
      ['v', 'unresolved_import'],
      ['w', 'unresolved_import'],
    ]);
  });

  it('a call whose function the author annotates any stays declared', () => {
    assert.deepStrictEqual(reasons(record('statedCall')), [['v', 'declared']]);
  });

  it("a call to an in-tree function returning the author's any stays declared", () => {
    assert.deepStrictEqual(reasons(record('callTwin')), [['v', 'declared']]);
  });
});
