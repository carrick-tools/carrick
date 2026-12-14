/**
 * A client method's result is the body it parsed, without the members the
 * client adds. The callee is a function the program holds and returns a call
 * it makes; that call is handed a callback (a chained `.then(cb)` or a
 * function member of an options argument) whose every return spreads one
 * value, the first parameter or a member destructured from it, and adds
 * members. The call result then reads as the spread value's type.
 */

import { describe, it, before, after } from 'node:test';
import * as assert from 'node:assert';
import * as fs from 'node:fs';
import * as os from 'node:os';
import * as path from 'node:path';
import { fileURLToPath } from 'node:url';
import { SidecarClient } from './helpers.js';

const here = path.dirname(fileURLToPath(import.meta.url));
const FIXTURE = path.resolve(here, '..', '..', 'test', 'fixtures', 'client-added-members', 'shop.ts');

interface InferShape {
  inferred_types?: Array<{ alias: string; type_string: string }>;
}

const collapse = (text: string): string => text.replace(/\s+/g, ' ').trim();

describe('a client method result without the members the client adds', () => {
  let client: SidecarClient;
  let repoDir: string;
  let sourcePath: string;
  let source: string;

  before(async () => {
    repoDir = fs.mkdtempSync(path.join(os.tmpdir(), 'carrick-client-added-'));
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
    sourcePath = path.join(repoDir, 'src', 'shop.ts');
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

  const callResult = async (alias: string, expression: string): Promise<string | undefined> => {
    const index = source.split('\n').findIndex((line) => line.includes(expression));
    assert.ok(index >= 0, `fixture has no consumer of ${expression}`);
    const response = await client.send<InferShape>({
      action: 'infer',
      request_id: `infer-${alias}`,
      requests: [
        {
          file_path: sourcePath,
          line_number: index + 1,
          expression_text: expression,
          expression_line: index + 1,
          infer_kind: 'call_result',
          alias,
        },
      ],
    });
    const inferred = response.inferred_types?.find((t) => t.alias === alias);
    return inferred ? collapse(inferred.type_string) : undefined;
  };

  it('reads a chained then callback that spreads a destructured member as the spread value', async () => {
    assert.strictEqual(await callResult('Cart', "client.openCart('1')"), '{ cartId: string; lines: number; }');
  });

  it('reads an options callback that spreads its first parameter as the spread value', async () => {
    assert.strictEqual(await callResult('Item', "client.addItem('1')"), '{ itemId: string; qty: number; }');
  });

  it('reads the call the same way when the caller keeps the promise and hands it on', async () => {
    assert.strictEqual(await callResult('PendingCart', "client.openCart('2')"), '{ cartId: string; lines: number; }');
  });

  it('reads the call the same way when an arrow function returns it', async () => {
    assert.strictEqual(await callResult('ArrowItem', "client.addItem('2')"), '{ itemId: string; qty: number; }');
  });

  it('reads a cast promise whose async options callback spreads in two returns', async () => {
    assert.strictEqual(
      await callResult('Signed', "client.addSignedItem('2')"),
      '{ itemId: string; qty: number; }'
    );
  });

  it('reads the call the same way when a chained callback reads one member of the promise', async () => {
    assert.strictEqual(await callResult('ThenMember', "client.openCart('3')"), '{ cartId: string; lines: number; }');
  });

  it('reads the call the same way when one member is read off the awaited call in place', async () => {
    assert.strictEqual(await callResult('AwaitMember', "client.openCart('4')"), '{ cartId: string; lines: number; }');
  });

  // Controls: each keeps today's read.

  it('keeps a returned promise of one member read out of the result', async () => {
    assert.strictEqual(await callResult('Trace', "client.openCart('5')"), 'string');
  });

  it('keeps a method that returns the transport call unchanged', async () => {
    assert.strictEqual(await callResult('Passed', "client.passThrough('1')"), '{ cartId: string; lines: number; }');
  });

  it('keeps the members of a callback that spreads two values', async () => {
    const read = await callResult('Two', "client.twoSpreads('1')");
    assert.ok(read && read.includes('source'), `expected the added member, got ${read}`);
  });

  it('keeps a callback that returns members without a spread', async () => {
    const read = await callResult('None', "client.noSpread('1')");
    assert.ok(read && read.includes('total'), `expected the added member, got ${read}`);
  });

  it('keeps a method whose one function member in the options is not the result', async () => {
    assert.strictEqual(await callResult('Hooked', "client.withRetryHook('1')"), '{ cartId: string; lines: number; }');
  });

  it('keeps a library client read as its declaration', async () => {
    assert.strictEqual(await callResult('Lib', "lib.open('1')"), '{ id: string; headers: string; }');
  });
});
