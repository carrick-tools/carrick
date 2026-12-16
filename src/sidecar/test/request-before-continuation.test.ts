/**
 * carrick#5604: a request call that starts a chain whose continuation builds a
 * new value from the request's result. The request's own value is what the
 * call yields; the value the chain ends in is never the response.
 */

import { describe, it, before, after } from 'node:test';
import * as assert from 'node:assert';
import * as fs from 'node:fs';
import * as os from 'node:os';
import * as path from 'node:path';
import { fileURLToPath } from 'node:url';
import { SidecarClient } from './helpers.js';

const here = path.dirname(fileURLToPath(import.meta.url));
const FIXTURE = path.resolve(
  here,
  '..',
  '..',
  'test',
  'fixtures',
  'request-before-continuation',
  'client.ts'
);

interface InferShape {
  inferred_types?: Array<{
    alias: string;
    type_string: string;
    any_provenance?: Array<{ path: string; reason: string }>;
  }>;
}

const collapse = (text: string): string => text.replace(/\s+/g, ' ').trim();
const CART = '{ cartId: string; lines: number; }';
const RESHAPED = 'unknown (reshaped_by_callback)';

describe('carrick#5604: the request a continuation reshapes', () => {
  let client: SidecarClient;
  let repoDir: string;
  let sourcePath: string;
  let source: string;
  let seq = 0;

  before(async () => {
    repoDir = fs.mkdtempSync(path.join(os.tmpdir(), 'carrick-5604-'));
    fs.writeFileSync(
      path.join(repoDir, 'tsconfig.json'),
      JSON.stringify({
        compilerOptions: {
          strict: true,
          module: 'esnext',
          moduleResolution: 'bundler',
          target: 'es2022',
          lib: ['es2022', 'dom'],
          skipLibCheck: true,
        },
        include: ['src'],
      })
    );
    fs.mkdirSync(path.join(repoDir, 'src'), { recursive: true });
    sourcePath = path.join(repoDir, 'src', 'client.ts');
    source = fs.readFileSync(FIXTURE, 'utf8');
    fs.writeFileSync(sourcePath, source);
    client = new SidecarClient();
    await client.start();
    await client.send({ action: 'init', request_id: 'init', repo_root: repoDir });
  });

  after(async () => {
    await client.stop();
    fs.rmSync(repoDir, { recursive: true, force: true });
  });

  /** The answer as `type` or `type (root reason)`. */
  const ask = async (
    by: 'span' | 'text',
    start: string,
    end: string = start
  ): Promise<string> => {
    const from = source.indexOf(start);
    assert.ok(from >= 0, `fixture has no ${start}`);
    const to = source.indexOf(end, from) + end.length;
    const text = source.slice(from, to);
    const line = source.slice(0, from).split('\n').length;
    const alias = `A${seq++}`;
    const response = await client.send<InferShape>({
      action: 'infer',
      request_id: `infer-${alias}`,
      requests: [
        {
          file_path: sourcePath,
          line_number: line,
          infer_kind: 'call_result',
          alias,
          ...(by === 'span'
            ? { span_start: from, span_end: to }
            : { expression_text: text, expression_line: line }),
        },
      ],
    });
    const inferred = response.inferred_types?.find((t) => t.alias === alias);
    assert.ok(inferred, `no answer for ${start}`);
    const root = (inferred.any_provenance ?? []).find((p) => p.path === '');
    const printed = collapse(inferred.type_string);
    return root ? `${printed} (${root.reason})` : printed;
  };

  const openCartCall = 'transport(CartBody, `/carts/${id}`)';
  const openCartChainEnd = "meta.get('x-trace') }))";

  it('1: the request call by span reads the request value', async () => {
    assert.strictEqual(await ask('span', openCartCall), CART);
  });

  it('2: the request call by text reads the request value', async () => {
    assert.strictEqual(await ask('text', openCartCall), CART);
  });

  it('3: the whole returned chain by span is the decided abstain', async () => {
    assert.strictEqual(await ask('span', openCartCall, openCartChainEnd), RESHAPED);
  });

  it('4: the whole returned chain by text is the decided abstain', async () => {
    assert.strictEqual(await ask('text', openCartCall, openCartChainEnd), RESHAPED);
  });

  it('5: a transport call whose continuation casts and adds members is the decided abstain', async () => {
    assert.strictEqual(await ask('span', 'fetch(`/s/${id}`)'), RESHAPED);
  });

  it('6: the same transport call, bound, is the decided abstain', async () => {
    assert.strictEqual(await ask('span', 'fetch(`/u/${id}`)'), RESHAPED);
  });

  // Controls.

  it('7: a pass-through continuation keeps the request value', async () => {
    assert.strictEqual(await ask('span', 'transport(CartBody, `/b/${id}`)'), CART);
  });

  it('8: a transport call read by its own json stays untyped', async () => {
    assert.strictEqual(await ask('span', 'fetch(`/r/${id}`)'), 'any');
  });

  it('9: a bound chain reads the request value', async () => {
    assert.strictEqual(await ask('span', 'transport(CartBody, `/l/${id}`)'), CART);
  });

  it('10: a member-read continuation keeps today\'s read', async () => {
    assert.strictEqual(await ask('span', 'transport(CartBody, `/m/${id}`)'), 'string');
  });

  it('11: a continuation that returns its argument unchanged keeps today\'s read', async () => {
    assert.strictEqual(
      await ask('span', 'transport(CartBody, `/k/${id}`)'),
      '{ data: { cartId: string; lines: number; }; meta: Meta; }'
    );
  });

  it('12: a catch after a pass-through continuation keeps today\'s read', async () => {
    assert.strictEqual(
      await ask('span', 'transport(CartBody, `/c/${id}`)'),
      '{ cartId: string; lines: number; } | null'
    );
  });

  it('13: a typed body read held in a local keeps today\'s read', async () => {
    assert.strictEqual(await ask('span', 'fetch(`/t/${id}`)'), '{ a: number; }');
  });

  it('14: a status guard before a typed body read keeps today\'s read', async () => {
    assert.strictEqual(await ask('span', 'fetch(`/g/${id}`)'), '{ a: number; }');
  });
});
