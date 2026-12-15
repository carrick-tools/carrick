/**
 * carrick#5566: a model place's read whose text is open states why each open
 * position is, as a captured side's record does, so the scanner keeps the
 * read only when every open member is one its author declared.
 *
 * The findings come from the capture's own walk run at the place: a member
 * the author wrote `any` or `unknown` reads `declared`, and a member typed
 * from a workspace package whose types do not resolve on the checkout reads
 * `unresolved_import`, at any depth. A closed read states nothing.
 */

import { describe, it, before, after } from 'node:test';
import * as assert from 'node:assert';
import * as fs from 'node:fs';
import * as os from 'node:os';
import * as path from 'node:path';
import { SidecarClient } from './helpers.js';

const ROUTE = 'src/route.ts';

const OWN_ANY = '{ actor: "a", meta: authorAny as any, extra: { note: authorUnknown } }';
const FROM_PACKAGE = '{ actor: "a", id: fromPackage(), deep: { inner: { v: fromPackage() } }, meta: authorAny }';
const CLOSED = '{ actor: "a", count: 1 }';
const ROOT_ANY = 'authorAny';
const REPLY = 'Response.json({ actor: "a", meta: authorAny })';

const ROUTE_TS = [
  "import { fromPackage } from '@fixture/ids';",
  'declare const authorAny: any;',
  'declare const authorUnknown: unknown;',
  '',
  `export const ownAny = ${OWN_ANY};`,
  `export const fromPkg = ${FROM_PACKAGE};`,
  `export const closed = ${CLOSED};`,
  `export const rootAny = ${ROOT_ANY};`,
  `export function reply() { return ${REPLY}; }`,
  '',
].join('\n');

const FILES: Record<string, string> = {
  'package.json': JSON.stringify({ name: 'mono', private: true, workspaces: ['packages/*', 'services/*'] }),
  // Built output named, never built: only the source is on the checkout.
  'packages/ids/package.json': JSON.stringify({
    name: '@fixture/ids',
    version: '1.0.0',
    main: 'dist/index.js',
    types: 'dist/index.d.ts',
  }),
  'packages/ids/src/index.ts': 'export function fromPackage(): string { return "x"; }\n',
  'services/api/package.json': JSON.stringify({ name: 'api', dependencies: { '@fixture/ids': '*' } }),
  'services/api/tsconfig.json': JSON.stringify({
    compilerOptions: {
      target: 'ES2022',
      module: 'ESNext',
      moduleResolution: 'Bundler',
      strict: true,
      skipLibCheck: true,
      lib: ['ES2022', 'DOM'],
    },
    include: ['src'],
  }),
  [`services/api/${ROUTE}`]: ROUTE_TS,
};

interface Answer {
  alias: string;
  type_string: string;
  any_provenance?: Array<{ path: string; kind: string; reason: string }>;
}

describe('carrick#5566: a place read states why each open member is open', () => {
  let root: string;
  let service: string;
  let client: SidecarClient;

  before(async () => {
    root = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), 'carrick-5566-')));
    for (const [rel, text] of Object.entries(FILES)) {
      fs.mkdirSync(path.dirname(path.join(root, rel)), { recursive: true });
      fs.writeFileSync(path.join(root, rel), text);
    }
    // The link an install writes for a workspace package.
    fs.mkdirSync(path.join(root, 'node_modules/@fixture'), { recursive: true });
    fs.symlinkSync(path.join(root, 'packages/ids'), path.join(root, 'node_modules/@fixture/ids'));
    service = path.join(root, 'services/api');
    client = new SidecarClient();
    await client.start();
    await client.send({ action: 'init', request_id: 'init', repo_root: service });
  });

  after(async () => {
    await client.stop();
    fs.rmSync(root, { recursive: true, force: true });
  });

  /** The place read of the quoted text, as the scanner asks for one. */
  const placeRead = async (
    quote: string,
    role: 'producer' | 'consumer',
    part: 'request' | 'response'
  ): Promise<Answer> => {
    const at = ROUTE_TS.indexOf(quote);
    assert.ok(at >= 0, `fixture must contain: ${quote}`);
    const alias = `Endpoint_${role}_${part}_${at}_Place`;
    const response = await client.send<{ inferred_types?: Answer[] }>({
      action: 'infer',
      request_id: alias,
      requests: [
        {
          file_path: path.join(service, ROUTE),
          line_number: ROUTE_TS.slice(0, at).split('\n').length,
          span_start: at,
          span_end: at + quote.length,
          infer_kind: 'expression',
          alias,
          place: { kind: 'expression', role, part },
        },
      ],
    });
    const answer = response.inferred_types?.find((t) => t.alias === alias);
    assert.ok(answer, `the place must answer: ${JSON.stringify(response)}`);
    return answer;
  };

  const reasons = (answer: Answer) =>
    (answer.any_provenance ?? []).map((p) => [p.path, p.kind, p.reason]);

  it("members the author wrote any and unknown are declared, on a consumer's request", async () => {
    const answer = await placeRead(OWN_ANY, 'consumer', 'request');
    assert.deepStrictEqual(reasons(answer), [
      ['meta', 'any', 'declared'],
      ['extra.note', 'unknown', 'declared'],
    ]);
  });

  it("members from the unresolved package are unresolved imports at any depth, beside the author's any", async () => {
    const answer = await placeRead(FROM_PACKAGE, 'producer', 'response');
    assert.deepStrictEqual(reasons(answer).sort(), [
      ['deep.inner.v', 'any', 'unresolved_import'],
      ['id', 'any', 'unresolved_import'],
      ['meta', 'any', 'declared'],
    ]);
  });

  it('a closed read states no finding', async () => {
    const answer = await placeRead(CLOSED, 'producer', 'response');
    assert.strictEqual(answer.any_provenance, undefined);
  });

  it("a reply's body read out of the response it builds states the author's any as declared", async () => {
    const answer = await placeRead(REPLY, 'producer', 'response');
    assert.doesNotMatch(answer.type_string, /json\(\)/, answer.type_string);
    assert.deepStrictEqual(reasons(answer), [['meta', 'any', 'declared']]);
  });

  it("a root the author wrote any states no member finding", async () => {
    const answer = await placeRead(ROOT_ANY, 'consumer', 'request');
    assert.ok(
      (answer.any_provenance ?? []).every((p) => p.path === ''),
      JSON.stringify(answer.any_provenance)
    );
  });
});
