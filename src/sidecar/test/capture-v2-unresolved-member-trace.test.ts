/**
 * carrick#5557, part 3: the trace from a plain `any` back to a value an
 * unresolved import gave (`traceValueOrigin`) must not read `declared`
 * where it could not reach the value's origin.
 *  - A member read whose object is typed (`account.owner` on the object an
 *    un-annotated function returned) follows the member's own declaration:
 *    the returned literal's `owner: evt.seq` is followed like any other
 *    initializer, to the event of a package whose types do not resolve. A
 *    member the source annotates is the author's statement and ends the
 *    trace.
 *  - A trace cut at its cap is not a reading of the author's intent: the
 *    member reads `budget_exhausted`, never `declared`. A name or member
 *    read the compiler types as something other than `any` ends the trace
 *    however far it has come, so a typed operand met after the cap is no
 *    cut; a call, `await` or choice is still read on.
 *  - An annotation naming a type from an unresolved import ends the trace
 *    as that import's, not the author's.
 * Beside each sits a twin built from an `any` the author wrote, which stays
 * `declared`.
 */

import { describe, it, before, after } from 'node:test';
import * as assert from 'node:assert';
import * as fs from 'node:fs';
import * as os from 'node:os';
import * as path from 'node:path';
import { captureStub } from '../src/capture/index.js';
import type { CaptureAliasRecord, CaptureAnchorRequest } from '../src/capture/api.js';

const ROUTE = 'src/route.ts';

/** `const <prefix>1 = <start>; const <prefix>2 = <prefix>1; ...` */
function chain(prefix: string, start: string, length: number): string[] {
  const lines = [`    const ${prefix}1 = ${start};`];
  for (let i = 2; i <= length; i++) lines.push(`    const ${prefix}${i} = ${prefix}${i - 1};`);
  return lines;
}

const ROUTE_TS = [
  "import { bus } from '@fixture/events';",
  "import type { Evt } from '@fixture/events';",
  'declare const authorAny: any;',
  'declare const flag: boolean;',
  '',
  'export function member() {',
  "  bus.on('event', (evt) => {",
  "    const load = () => ({ owner: evt.seq, name: 'n' });",
  '    const account = load();',
  '    const viaMember = { v: account.owner || false, n: 1 };',
  '    return viaMember;',
  '  });',
  '}',
  'export function memberTwin() {',
  "  const load = () => ({ owner: authorAny, name: 'n' });",
  '  const account = load();',
  '  const memberTwin = { v: account.owner || false, n: 1 };',
  '  return memberTwin;',
  '}',
  'interface Stated {',
  '  owner: any;',
  '}',
  'declare function loadStated(): Stated;',
  'export function statedMember() {',
  '  const account = loadStated();',
  '  const statedMember = { v: account.owner, n: 1 };',
  '  return statedMember;',
  '}',
  'export function long() {',
  "  bus.on('event', (evt) => {",
  ...chain('a', 'evt.seq', 12),
  '    const viaLong = { v: a12, n: 1 };',
  '    return viaLong;',
  '    const evtStated: Evt = authorAny;',
  '    const viaBoth = { v: evtStated, w: a12, n: 1 };',
  '    return viaBoth;',
  '  });',
  '}',
  'export function longTwin() {',
  ...chain('b', 'authorAny', 2),
  '  const shortTwin = { v: b2, n: 1 };',
  '  return shortTwin;',
  '}',
  'export function awaited() {',
  "  bus.on('event', async (evt) => {",
  '    const loadA = async () => evt.seq;',
  "    const loadB = async () => 'none';",
  '    const viaAwaited = { v: await (flag ? loadA() : loadB()), n: 1 };',
  '    return viaAwaited;',
  '  });',
  '}',
  'export function typedAfterCap() {',
  ...chain('c', 'authorAny', 6),
  '  const typedAfterCap = { v: (c6) || flag, n: 1 };',
  '  return typedAfterCap;',
  '}',
  'export function annotated() {',
  '  const stated: Evt = authorAny;',
  '  const viaAnnotation = { v: stated, n: 1 };',
  '  return viaAnnotation;',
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

describe('carrick#5557 part 3: a member read follows its declaration, and a cut trace is not declared', () => {
  let root: string;
  let records: Map<string, CaptureAliasRecord>;
  const record = (name: string) => records.get(`Endpoint_${name}_Response`);

  before(() => {
    root = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), 'carrick-5557-member-')));
    for (const [rel, text] of Object.entries(FILES)) {
      fs.mkdirSync(path.dirname(path.join(root, rel)), { recursive: true });
      fs.writeFileSync(path.join(root, rel), text);
    }
    // The link an install writes for a workspace package.
    fs.mkdirSync(path.join(root, 'node_modules/@fixture'), { recursive: true });
    fs.symlinkSync(path.join(root, 'packages/events'), path.join(root, 'node_modules/@fixture/events'));
    const service = path.join(root, 'services/api');
    const names = [
      'viaMember',
      'memberTwin',
      'statedMember',
      'viaLong',
      'shortTwin',
      'typedAfterCap',
      'viaAnnotation',
      'viaBoth',
      'viaAwaited',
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

  it("a member of a typed object follows the member's declaration to an unresolved import", () => {
    assert.deepStrictEqual(reasons(record('viaMember')), [['v', 'unresolved_import']]);
  });

  it("a member of a typed object holding the author's any stays declared", () => {
    assert.deepStrictEqual(reasons(record('memberTwin')), [['v', 'declared']]);
  });

  it('a member the source annotates any ends the trace as declared', () => {
    assert.deepStrictEqual(reasons(record('statedMember')), [['v', 'declared']]);
  });

  it('a trace cut at its cap reads budget_exhausted, never declared', () => {
    assert.deepStrictEqual(reasons(record('viaLong')), [['v', 'budget_exhausted']]);
  });

  it("a short chain from the author's any stays declared", () => {
    assert.deepStrictEqual(reasons(record('shortTwin')), [['v', 'declared']]);
  });

  it('a choice of awaited calls is read on into the functions it calls', () => {
    assert.deepStrictEqual(reasons(record('viaAwaited')), [['v', 'unresolved_import']]);
  });

  it("a typed operand met once the budget is spent ends the trace, so the author's any stays declared", () => {
    assert.deepStrictEqual(reasons(record('typedAfterCap')), [['v', 'declared']]);
  });

  it('an annotation that names a type from an unresolved import is an unresolved import', () => {
    assert.deepStrictEqual(reasons(record('viaAnnotation')), [['v', 'unresolved_import']]);
  });

  it('a cut member beside a member whose name the print substituted keeps its own reason', () => {
    assert.deepStrictEqual(reasons(record('viaBoth')), [
      ['v', 'unresolved_import'],
      ['w', 'budget_exhausted'],
    ]);
  });
});
