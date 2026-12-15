/**
 * carrick#5557: a value typed by a workspace package whose types do not
 * resolve on the scanned checkout is never stored as an `any` the author
 * declared.
 *
 * The package's manifest names its types at `dist/index.d.ts`, built output
 * the checkout does not have; its source says the members are `string`. The
 * compiler reads the import as its unresolved-reference placeholder, and the
 * capture already labels a position holding that placeholder
 * `unresolved_import` (carrick#1164). Some positions lose the placeholder on
 * the way: a callback handed to a function of the package has no contextual
 * type, so its parameters are a plain `any`, and spreading the placeholder
 * into an object literal makes a plain `any` too. Those read like an `any`
 * the author wrote, and `declared` is a decided reason: no one asks about the
 * side again, and the judge treats an author's open member as acceptable.
 *
 * An `any` the author wrote, here or in a callback's annotation, stays
 * `declared`, and so does a callback parameter a resolved signature types
 * `any`. A third-party package that ships no types reads as it did.
 */

import { describe, it, before, after } from 'node:test';
import * as assert from 'node:assert';
import * as fs from 'node:fs';
import * as os from 'node:os';
import * as path from 'node:path';
import { captureStub } from '../src/capture/index.js';
import type { CaptureAliasRecord, CaptureAnchorRequest } from '../src/capture/api.js';
import { SidecarClient } from './helpers.js';

const ROUTE = 'src/route.ts';

const ROUTE_TS = [
  "import { fromPackage, bus, load, Worker } from '@fixture/ids';",
  "import { untyped } from 'plain-js';",
  "import type { ServerInstance } from 'fixture-server';",
  'declare const authorAny: any;',
  'declare function typedLocally(callback: (value: any) => void): void;',
  '',
  'export function body() {',
  '  const mixed = { id: fromPackage(), note: authorAny };',
  '  return mixed;',
  '}',
  'export function whole() {',
  '  const all = fromPackage();',
  '  return all;',
  '}',
  'export function deepImport() {',
  '  const deep = { outer: { mid: { inner: fromPackage() } }, ok: 1 };',
  '  return deep;',
  '}',
  'export function destructured() {',
  "  bus.on('event', ({ lsn }) => {",
  '    const fromCallback = { lsn, n: 1 };',
  '    return fromCallback;',
  '  });',
  '}',
  'export function memberRead() {',
  "  bus.on('event', (evt) => {",
  '    const fromEvent = { lsn: evt.lsn, nested: { a: { b: evt.meta.b } }, n: 1 };',
  '    return fromEvent;',
  '  });',
  '}',
  'export function wholeEvent() {',
  "  bus.on('event', (evt) => {",
  '    const event = evt;',
  '    return event;',
  '  });',
  '}',
  'export function spread() {',
  '  const spreadOut = { ...load(), n: 1 };',
  '  return spreadOut;',
  '}',
  'export function annotated() {',
  "  bus.on('event', (evt: any) => {",
  '    const written = { lsn: evt.lsn, n: 1 };',
  '    return written;',
  '  });',
  '}',
  'export function contextual() {',
  '  typedLocally((value) => {',
  '    const local = { value, n: 1 };',
  '    return local;',
  '  });',
  '}',
  'export function thirdParty() {',
  '  const third = { v: untyped(), w: 2 };',
  '  return third;',
  '}',
  'export function subscribers() {',
  "  bus.on('acknowledge', ({ lsn }) => { void lsn; });",
  "  bus.on('annotated', ({ lsn }: { lsn: any }) => { void lsn; });",
  '  new Worker({',
  '    jobs: {',
  "      'deliver': async ({ payload }) => { void payload; },",
  '      perform({ payload }) { void payload; },',
  '    },',
  '  });',
  '}',
  'export async function routes(app: ServerInstance) {',
  "  app.post('/sent', async (_request, reply) => reply.send(fromPackage()));",
  "  app.post('/sent-any', async (_request, reply) => reply.send(authorAny));",
  '}',
  '',
].join('\n');

const SERVER_D_TS = `export interface ServerRequest { body: unknown }
export interface ServerReply {
  send(payload?: unknown): ServerReply;
  code(status: number): ServerReply;
}
export type Handler = (request: ServerRequest, reply: ServerReply) => unknown;
export interface ServerInstance { post(path: string, handler: Handler): ServerInstance }
`;

const FILES: Record<string, string> = {
  'package.json': JSON.stringify({ name: 'mono', private: true, workspaces: ['packages/*', 'services/*'] }),
  // Built output named, never built: only the source is on the checkout.
  'packages/ids/package.json': JSON.stringify({
    name: '@fixture/ids',
    version: '1.0.0',
    main: 'dist/index.js',
    types: 'dist/index.d.ts',
  }),
  'packages/ids/src/index.ts': [
    'export function fromPackage(): string { return "x"; }',
    'export function load(): { a: string } { return { a: "" }; }',
    'export const bus = { on(_e: string, _f: (evt: { lsn: string; meta: { b: string } }) => void) {} };',
    'export class Worker { constructor(_o: { jobs: Record<string, (j: { payload: { id: string } }) => void> }) {} }',
    '',
  ].join('\n'),
  'services/api/package.json': JSON.stringify({ name: 'api', dependencies: { '@fixture/ids': '*' } }),
  'services/api/tsconfig.json': JSON.stringify({
    compilerOptions: {
      target: 'ES2022',
      module: 'ESNext',
      moduleResolution: 'Bundler',
      strict: true,
      skipLibCheck: true,
    },
    include: ['src'],
  }),
  [`services/api/${ROUTE}`]: ROUTE_TS,
  // A third-party package that ships JavaScript and no types.
  'node_modules/plain-js/package.json': JSON.stringify({ name: 'plain-js', version: '1.0.0', main: 'index.js' }),
  'node_modules/plain-js/index.js': 'exports.untyped = () => 1;\n',
  'node_modules/fixture-server/package.json': JSON.stringify({
    name: 'fixture-server',
    version: '1.0.0',
    types: 'index.d.ts',
  }),
  'node_modules/fixture-server/index.d.ts': SERVER_D_TS,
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

/** A parameter anchor, as the driver sends one for what a handler receives. */
function received(alias: string, line: string, param: string): CaptureAnchorRequest {
  return {
    kind: 'infer',
    alias: `Endpoint_${alias}_Response`,
    source_file: ROUTE,
    anchor_origin: 'deterministic-infer',
    line_number: lineOf(line),
    param_name: param,
  };
}

/** `[path, reason]` per finding, in the record's order. */
function reasons(record: CaptureAliasRecord | undefined): Array<[string, string]> {
  assert.ok(record, 'the alias must have a record');
  return (record.any_provenance ?? []).map((finding) => [finding.path, finding.reason]);
}

describe('carrick#5557: an unresolved workspace package never reads as declared', () => {
  let root: string;
  let service: string;
  let records: Map<string, CaptureAliasRecord>;
  const record = (name: string) => records.get(`Endpoint_${name}_Response`);

  before(() => {
    root = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), 'carrick-5557-')));
    for (const [rel, text] of Object.entries(FILES)) {
      fs.mkdirSync(path.dirname(path.join(root, rel)), { recursive: true });
      fs.writeFileSync(path.join(root, rel), text);
    }
    // The link an install writes for a workspace package.
    fs.mkdirSync(path.join(root, 'node_modules/@fixture'), { recursive: true });
    fs.symlinkSync(path.join(root, 'packages/ids'), path.join(root, 'node_modules/@fixture/ids'));
    service = path.join(root, 'services/api');
    const names = [
      'mixed',
      'all',
      'deep',
      'fromCallback',
      'fromEvent',
      'event',
      'spreadOut',
      'written',
      'local',
      'third',
    ];
    const result = captureStub({
      repoRoot: service,
      serviceName: 'api',
      outDir: path.join(root, 'stub'),
      anchors: [
        ...names.map(returned),
        received('ackPattern', "bus.on('acknowledge'", '{ lsn }'),
        received('ackMember', "bus.on('acknowledge'", 'lsn'),
        received('annotatedPattern', "bus.on('annotated'", '{ lsn }'),
        received('jobPattern', "'deliver': async", '{ payload }'),
        received('jobMember', "'deliver': async", 'payload'),
        received('methodMember', 'perform({ payload })', 'payload'),
      ],
    });
    assert.ok(result.success, `capture failed: ${JSON.stringify(result.errors)}`);
    records = new Map(result.aliases.map((r) => [r.alias, r]));
  });

  after(() => {
    fs.rmSync(root, { recursive: true, force: true });
  });

  it("a member from the package is an unresolved import beside the author's any", () => {
    assert.deepStrictEqual(reasons(record('mixed')), [
      ['id', 'unresolved_import'],
      ['note', 'declared'],
    ]);
  });

  it('a whole value from the package is an unresolved import at the root', () => {
    assert.strictEqual(record('all')?.unread_cause, 'unresolved_import');
  });

  it('a member three levels down from the package is an unresolved import', () => {
    assert.deepStrictEqual(reasons(record('deep')), [['outer.mid.inner', 'unresolved_import']]);
  });

  it("a callback parameter destructured from the package's event is an unresolved import", () => {
    assert.deepStrictEqual(reasons(record('fromCallback')), [['lsn', 'unresolved_import']]);
  });

  it("members read off the package's event, at any depth, are unresolved imports", () => {
    assert.deepStrictEqual(reasons(record('fromEvent')), [
      ['lsn', 'unresolved_import'],
      ['nested.a.b', 'unresolved_import'],
    ]);
  });

  it("the package's whole event is an unresolved import at the root", () => {
    assert.strictEqual(record('event')?.unread_cause, 'unresolved_import');
  });

  it('a spread of a value from the package is an unresolved import at the root', () => {
    assert.strictEqual(record('spreadOut')?.unread_cause, 'unresolved_import');
  });

  it('a callback parameter the author annotates any stays declared', () => {
    assert.deepStrictEqual(reasons(record('written')), [['lsn', 'declared']]);
  });

  it('a callback parameter a resolved signature types any stays declared', () => {
    assert.deepStrictEqual(reasons(record('local')), [['value', 'declared']]);
  });

  it("a subscriber's destructured parameter on the package's event is an unresolved import", () => {
    assert.deepStrictEqual(reasons(record('ackPattern')), [['lsn', 'unresolved_import']]);
    assert.strictEqual(record('ackMember')?.unread_cause, 'unresolved_import');
  });

  it('a destructured parameter the author annotates any stays declared', () => {
    assert.deepStrictEqual(reasons(record('annotatedPattern')), [['lsn', 'declared']]);
  });

  it("a job handler in an object literal handed to the package's class is an unresolved import", () => {
    assert.deepStrictEqual(reasons(record('jobPattern')), [['payload', 'unresolved_import']]);
    assert.strictEqual(record('jobMember')?.unread_cause, 'unresolved_import');
    assert.strictEqual(record('methodMember')?.unread_cause, 'unresolved_import');
  });

  it('a third-party package with no types reads as before: an unresolved import', () => {
    assert.deepStrictEqual(reasons(record('third')), [['v', 'unresolved_import']]);
  });

  describe('the inferrer: a reply that sends a value from the package', () => {
    let client: SidecarClient;

    before(async () => {
      client = new SidecarClient();
      await client.start();
      await client.send({ action: 'init', request_id: 'init', repo_root: service });
    });

    after(async () => {
      await client.stop();
    });

    const sent = async (route: string) => {
      const alias = `Sent_${route.replace(/\W/g, '_')}`;
      const response = await client.send<{
        inferred_types?: Array<{
          alias: string;
          type_string: string;
          any_provenance?: Array<{ path: string; kind: string; reason: string }>;
        }>;
      }>({
        action: 'infer',
        request_id: alias,
        requests: [
          {
            file_path: path.join(service, ROUTE),
            line_number: lineOf(`app.post('${route}'`),
            infer_kind: 'response_body',
            alias,
          },
        ],
      });
      const answer = response.inferred_types?.find((t) => t.alias === alias);
      assert.ok(answer, `${route} must answer`);
      return (answer.any_provenance ?? []).map((p) => [p.path, p.kind, p.reason]);
    };

    it('a sent value from the package is an unresolved import, not declared', async () => {
      assert.deepStrictEqual(await sent('/sent'), [['', 'any', 'unresolved_import']]);
    });

    it("a sent value the author declared any stays declared", async () => {
      assert.deepStrictEqual(await sent('/sent-any'), [['', 'any', 'declared']]);
    });
  });
});
