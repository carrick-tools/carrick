/**
 * The compiler tools (`carrick __tsq`): go to definition, references and the
 * type at a quoted expression, answered by the engine's own project loader.
 * Invented fixture: a constant imported across files, an import written
 * through a tsconfig `paths` alias, and an import through an alias no config
 * declares.
 */

import { describe, it, before, after } from 'node:test';
import * as assert from 'node:assert';
import * as fs from 'node:fs';
import * as os from 'node:os';
import * as path from 'node:path';
import { TsqSession, NOT_RESOLVED_REASON } from '../src/tsq.js';

function write(root: string, rel: string, text: string): void {
  const file = path.join(root, rel);
  fs.mkdirSync(path.dirname(file), { recursive: true });
  fs.writeFileSync(file, text);
}

describe('tsq compiler tools', () => {
  let scratch: string;
  let session: TsqSession;

  before(() => {
    scratch = fs.mkdtempSync(path.join(os.tmpdir(), 'tsq-'));
    write(scratch, 'tsconfig.json', JSON.stringify({
      compilerOptions: {
        target: 'ES2022', module: 'ESNext', moduleResolution: 'Bundler', strict: true,
        skipLibCheck: true, baseUrl: '.', paths: { '@lib/*': ['src/lib/*'] },
      },
      include: ['src'],
    }));
    write(scratch, 'src/config.ts', 'export const API_BASE = "https://api.example.test/v1";\n');
    write(scratch, 'src/lib/paths.ts', 'export const ROOT_PATH = "/items";\n');
    write(scratch, 'src/client.ts', [
      'import { API_BASE } from "./config";',
      'import { ROOT_PATH } from "@lib/paths";',
      'import { ghostBase } from "@ghost/never-declared";',
      'export const url = API_BASE + ROOT_PATH;',
      'export const other = ghostBase + "/x";',
      '',
    ].join('\n'));
    write(scratch, 'src/handlers/orders.ts', [
      'export function handleCreateOrder(req: { body: string }) {',
      '  return { ok: true, echo: req.body };',
      '}',
      '',
    ].join('\n'));
    write(scratch, 'src/serve.ts', [
      'import { handleCreateOrder } from "./handlers/orders";',
      'export const routes = [handleCreateOrder];',
      '',
    ].join('\n'));
    session = new TsqSession(scratch);
  });

  after(() => fs.rmSync(scratch, { recursive: true, force: true }));

  it('def on an imported constant lands on its declaration', () => {
    const a = session.answer({ op: 'def', file: 'src/client.ts', quote: 'API_BASE', occurrence: 2 });
    assert.ok(a.ok, JSON.stringify(a));
    assert.match(a.text, /src\/config\.ts:1/);
    assert.match(a.text, /API_BASE = "https:\/\/api\.example\.test\/v1"/);
  });

  // The cloud runner reads these rows (`- <path>:<start>-<end>`, a header line
  // before them) to find a function to show the pair judge: pinned here.
  it('def on an imported function answers its file and line span as a row', () => {
    const a = session.answer({ op: 'def', file: 'src/serve.ts', quote: 'handleCreateOrder', occurrence: 2 });
    assert.ok(a.ok, JSON.stringify(a));
    const lines = a.text.split('\n');
    assert.strictEqual(lines[0], 'Definitions of `handleCreateOrder`:');
    assert.ok(lines.includes('- src/handlers/orders.ts:1-3'), a.text);
  });

  it('type reads the literal type of an imported constant', () => {
    const a = session.answer({ op: 'type', file: 'src/client.ts', quote: 'API_BASE', occurrence: 2 });
    assert.ok(a.ok, JSON.stringify(a));
    assert.match(a.text, /"https:\/\/api\.example\.test\/v1"/);
  });

  it('an import through a declared tsconfig alias resolves', () => {
    const a = session.answer({ op: 'def', file: 'src/client.ts', quote: 'ROOT_PATH', occurrence: 2 });
    assert.ok(a.ok, JSON.stringify(a));
    assert.match(a.text, /src\/lib\/paths\.ts:1/);
  });

  it('refs lists the declaration and every use', () => {
    const a = session.answer({ op: 'refs', file: 'src/config.ts', quote: 'API_BASE' });
    assert.ok(a.ok, JSON.stringify(a));
    assert.match(a.text, /src\/client\.ts:4/);
  });

  for (const op of ['def', 'refs', 'type'] as const) {
    it(`${op} on an import no configuration declares answers not_resolved`, () => {
      const a = session.answer({ op, file: 'src/client.ts', quote: 'ghostBase', occurrence: 2 });
      assert.strictEqual(a.ok, false);
      assert.ok(!a.ok);
      assert.strictEqual(a.status, 'not_resolved');
      assert.strictEqual(a.reason, NOT_RESOLVED_REASON);
    });
  }

  it('a use through an unresolved import is not_resolved even inside a larger expression', () => {
    const a = session.answer({ op: 'type', file: 'src/client.ts', quote: 'ghostBase + "/x"' });
    assert.ok(!a.ok);
    assert.strictEqual(a.status, 'not_resolved');
  });

  it('a quote that is not in the file is an error, not a guess', () => {
    const a = session.answer({ op: 'def', file: 'src/client.ts', quote: 'nowhereToBeFound' });
    assert.ok(!a.ok);
    assert.strictEqual(a.status, 'error');
  });
});
