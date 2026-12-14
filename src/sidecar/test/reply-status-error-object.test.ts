/**
 * carrick#5511 T1: a status read off an Error object is an error status.
 *
 * `{ status: e.status ?? 400 }` where `e` is an Error subclass sends the
 * route's error reply, so its body is not the route's contract. The status
 * reader answers `error` for a `status` / `statusCode` member of an Error
 * (alone, or left of `??` / `||` with a 4xx or 5xx literal fallback). A 2xx or
 * 3xx fallback, a status on a plain object, and a mixed computed status keep
 * their bodies. Fixture: `fixtures/reply-status-error-object`.
 */

import { describe, it, before, after } from 'node:test';
import * as assert from 'node:assert';
import * as fs from 'node:fs';
import * as os from 'node:os';
import * as path from 'node:path';
import { fileURLToPath } from 'node:url';
import { SidecarClient } from './helpers.js';

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const FIXTURE = path.join(__dirname, '..', '..', 'test', 'fixtures', 'reply-status-error-object');

interface InferShape {
  inferred_types?: Array<{ alias: string; type_string: string }>;
}

const collapse = (text: string | undefined): string => (text ?? '').replace(/\s+/g, ' ').trim();

describe('carrick#5511: a status read off an Error object is an error status', () => {
  let root: string;
  let file: string;
  let source: string;
  let client: SidecarClient;
  let id = 0;

  before(async () => {
    root = fs.mkdtempSync(path.join(os.tmpdir(), 'carrick-5511-'));
    fs.cpSync(FIXTURE, root, { recursive: true });
    file = path.join(root, 'src', 'route.ts');
    source = fs.readFileSync(file, 'utf8');
    client = new SidecarClient();
    await client.start();
    await client.send({ action: 'init', request_id: 'init', repo_root: root });
  });

  after(async () => {
    await client.stop();
    fs.rmSync(root, { recursive: true, force: true });
  });

  const lineOf = (text: string, from = 0): number => {
    const at = source.indexOf(text, from);
    assert.ok(at >= 0, `fixture contains: ${text}`);
    return source.slice(0, at).split('\n').length;
  };

  const ask = async (request: Record<string, unknown>): Promise<string> => {
    const alias = `A${id}`;
    const response = await client.send<InferShape>({
      action: 'infer',
      request_id: `infer-${id++}`,
      requests: [{ file_path: file, alias, ...request }],
    });
    return collapse(response.inferred_types?.find((t) => t.alias === alias)?.type_string);
  };

  const returnOf = (declaration: string) =>
    ask({ line_number: lineOf(declaration), infer_kind: 'function_return' });

  it('a plain function: function_return drops the Error-status branch', async () => {
    const got = await returnOf('export async function action');
    assert.match(got, /planId: string/, got);
    assert.doesNotMatch(got, /reason/, got);
  });

  it('a helper callback: function_return drops the Error-status branch', async () => {
    const got = await returnOf('const { action: helperAction }');
    assert.match(got, /planId: string/, got);
    assert.doesNotMatch(got, /reason/, got);
  });

  for (const [form, declaration] of [
    ['a plain function', 'export async function action'],
    ['a helper callback', 'const { action: helperAction }'],
  ] as const) {
    it(`${form}: a response_body ask located on the success send answers the success body alone`, async () => {
      const text = "{ planId: '1' }";
      const from = source.indexOf(declaration);
      const got = await ask({
        line_number: lineOf(declaration),
        infer_kind: 'response_body',
        expression_text: text,
        expression_line: lineOf(text, from),
      });
      assert.match(got, /planId: string/, got);
      assert.doesNotMatch(got, /reason/, got);
    });
  }

  it('control: a mixed computed status keeps both bodies', async () => {
    const got = await returnOf('export async function mixed');
    assert.match(got, /conflict: true/, got);
    assert.match(got, /done: true/, got);
  });

  it('control: a status on a plain object keeps its body', async () => {
    const got = await returnOf('export async function plainObject');
    assert.match(got, /relayed: true/, got);
    assert.match(got, /done: true/, got);
  });

  it('control: an Error status with a success fallback keeps its body', async () => {
    const got = await returnOf('export async function successFallback');
    assert.match(got, /late: true/, got);
    assert.match(got, /done: true/, got);
  });

  it('control: a Response status is not an Error status', async () => {
    const got = await returnOf('export async function responseStatus');
    assert.match(got, /relayed: true/, got);
    assert.match(got, /done: true/, got);
  });
});
