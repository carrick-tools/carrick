/**
 * `apply_changed_files`: a process built on main's tree, given a diff's
 * changed files, answers as a process started on the changed tree does.
 *
 * The tree: a port interface with one implementing class, a module that makes
 * an order, and a handler (never edited) that imports the order and sends it
 * through the port. The diff edits only the order module: it adds lines above
 * everything (so every line after them moves), widens the order, and adds a
 * second class implementing the port. So each of `infer`, `capture_v2` and
 * `implementations` answers differently on the two trees, and an edit in one
 * file is read through an import from another.
 *
 * The warm process answers all three on main first, so every program it
 * holds is built from main's text before the diff is set: a program built
 * only after the diff would read the changed tree from disk and pass without
 * the action.
 */

import { describe, it, after } from 'node:test';
import * as assert from 'node:assert';
import * as fs from 'node:fs';
import * as os from 'node:os';
import * as path from 'node:path';
import { SidecarClient } from './helpers.js';

const TSCONFIG = JSON.stringify({
  compilerOptions: {
    target: 'ES2022',
    module: 'NodeNext',
    moduleResolution: 'NodeNext',
    strict: true,
    skipLibCheck: true,
  },
  include: ['src/**/*'],
});

const MAIN: Record<string, string> = {
  'package.json': JSON.stringify({ name: 'svc', version: '1.0.0', type: 'module' }),
  'tsconfig.json': TSCONFIG,
  'src/port.ts': 'export interface Port {\n  send(topic: string, body: unknown): void;\n}\n',
  'src/http-port.ts':
    "import type { Port } from './port.js';\n\n" +
    'export class HttpPort implements Port {\n  send(topic: string, body: unknown): void {\n    void topic;\n    void body;\n  }\n}\n',
  'src/order.ts':
    'export interface Order {\n  id: number;\n}\n\n' +
    'export function makeOrder() {\n  const order: Order = { id: 1 };\n  return order;\n}\n',
  'src/handler.ts':
    "import type { Port } from './port.js';\nimport { makeOrder } from './order.js';\n\n" +
    "export function handle(port: Port) {\n  const order = makeOrder();\n  port.send('created', order);\n  return order;\n}\n",
};

/** The diff: one modified file. */
const CHANGED_ORDER =
  "import type { Port } from './port.js';\n\n" +
  'export class QueuePort implements Port {\n  send(topic: string, body: unknown): void {\n    void topic;\n    void body;\n  }\n}\n\n' +
  "export type Currency = 'EUR' | 'USD';\n\n" +
  'export interface Order {\n  id: number;\n  total: number;\n  currency: Currency;\n}\n\n' +
  "export function makeOrder() {\n  const order: Order = { id: 1, total: 2, currency: 'EUR' };\n  return { ...order, lines: [order.id] };\n}\n";

const ANSWER_WITHIN_MS = 120_000;

interface Frame {
  request_id: string;
  status: string;
  errors?: string[];
  [field: string]: unknown;
}

const roots: string[] = [];
const clients: SidecarClient[] = [];

after(async () => {
  for (const client of clients) await client.stop();
  for (const root of roots) fs.rmSync(root, { recursive: true, force: true });
});

function writeFiles(root: string, files: Record<string, string>): void {
  for (const [file, text] of Object.entries(files)) {
    fs.mkdirSync(path.dirname(path.join(root, file)), { recursive: true });
    fs.writeFileSync(path.join(root, file), text);
  }
}

function tempDir(prefix: string): string {
  const dir = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), prefix)));
  roots.push(dir);
  return dir;
}

let requests = 0;

async function send(client: SidecarClient, request: Record<string, unknown>): Promise<Frame> {
  const frame = await client.send<Frame>({ ...request, request_id: `r-${++requests}` }, ANSWER_WITHIN_MS);
  assert.notStrictEqual(frame.status, 'error', JSON.stringify(frame.errors));
  return frame;
}

async function processFor(root: string): Promise<SidecarClient> {
  const client = new SidecarClient();
  clients.push(client);
  await client.start();
  const init = await send(client, { action: 'init', repo_root: root, scan_root: root });
  assert.strictEqual(init.status, 'ready');
  return client;
}

/** 1-based line of the first line of `root`'s `file` starting with `prefix`. */
function lineOf(root: string, file: string, prefix: string): number {
  const index = fs.readFileSync(path.join(root, file), 'utf8').split('\n').findIndex((l) => l.startsWith(prefix));
  assert.ok(index >= 0, `${prefix} is in ${file}`);
  return index + 1;
}

/**
 * The clock's fields, which no two runs share: `infer_timing` and every
 * field named `*_ms`. Nothing else is left out of an answer.
 */
function isClockField(key: string): boolean {
  return key === 'infer_timing' || key.endsWith('_ms');
}

/**
 * A frame without its request id and the clock's fields: everything else in
 * it, the order of its fields included, is the answer.
 */
function answerOf(frame: Frame): string {
  const { request_id: _id, ...answer } = frame;
  return JSON.stringify(answer, (key, value) => (isClockField(key) ? undefined : value));
}

/** The files of a directory by relative path, with their text. */
function readTree(dir: string): Record<string, string> {
  const files: Record<string, string> = {};
  for (const entry of fs.readdirSync(dir, { recursive: true, withFileTypes: true })) {
    if (!entry.isFile()) continue;
    const absolute = path.join(entry.parentPath, entry.name);
    files[path.relative(dir, absolute)] = fs.readFileSync(absolute, 'utf8');
  }
  return files;
}

interface Answers {
  infer: string;
  implementations: string;
  capture: string;
  stub: Record<string, string>;
}

/** The same three questions, in the same order, of `client` on `root`'s current tree. */
async function ask(client: SidecarClient, root: string, out: string): Promise<Answers> {
  const infer = await send(client, {
    action: 'infer',
    requests: [
      {
        file_path: path.join(root, 'src/order.ts'),
        line_number: lineOf(root, 'src/order.ts', 'export function makeOrder('),
        infer_kind: 'signature_return',
        alias: 'MakeOrder',
      },
      {
        file_path: path.join(root, 'src/handler.ts'),
        line_number: lineOf(root, 'src/handler.ts', 'export function handle('),
        infer_kind: 'signature_return',
        alias: 'Handle',
      },
    ],
  });
  const handler = fs.readFileSync(path.join(root, 'src/handler.ts'), 'utf8');
  const call = "port.send('created', order)";
  const start = handler.indexOf(call);
  const implementations = await send(client, {
    action: 'implementations',
    queries: [{ file: path.join(root, 'src/handler.ts'), start, end: start + call.length }],
    scan_root: root,
  });
  fs.rmSync(out, { recursive: true, force: true });
  const capture = await send(client, {
    action: 'capture_v2',
    repo_root: root,
    service_name: 'svc',
    anchors: [
      {
        kind: 'infer',
        alias: 'Created_Payload',
        source_file: 'src/handler.ts',
        anchor_origin: 'deterministic-infer',
        expression_text: 'makeOrder()',
      },
    ],
    out_dir: out,
    scan_root: root,
  });
  return {
    infer: answerOf(infer),
    implementations: answerOf(implementations),
    capture: answerOf(capture),
    stub: readTree(out),
  };
}

async function apply(client: SidecarClient, files: Array<{ path: string; change: string }>): Promise<Frame> {
  return send(client, { action: 'apply_changed_files', files });
}

describe('apply_changed_files', () => {
  it('a process built on main and given the changed files answers as a cold process on the changed tree', async () => {
    const root = tempDir('carrick-warm-');
    const out = path.join(tempDir('carrick-warm-out-'), 'stub');
    writeFiles(root, MAIN);

    const warm = await processFor(root);
    const onMain = await ask(warm, root, out);

    writeFiles(root, { 'src/order.ts': CHANGED_ORDER });
    const applied = await apply(warm, [{ path: 'src/order.ts', change: 'modified' }]);
    assert.strictEqual(applied.applied, true, JSON.stringify(applied));
    assert.strictEqual(applied.files, 1, 'the changed file was set in a built program');
    assert.match(warm.stderr(), /program rebuilt in \d+ ms after 1 files/);
    const warmOnChanged = await ask(warm, root, out);

    const cold = await processFor(root);
    const coldOnChanged = await ask(cold, root, out);

    const questions = ['infer', 'implementations', 'capture', 'stub'] as const;
    // Equality proves nothing unless the diff changed the answer.
    assert.deepStrictEqual(
      questions.filter((q) => JSON.stringify(onMain[q]) === JSON.stringify(coldOnChanged[q])),
      [],
      'the diff changes every answer'
    );
    assert.deepStrictEqual(
      questions.filter((q) => JSON.stringify(warmOnChanged[q]) !== JSON.stringify(coldOnChanged[q])),
      [],
      'the warm process answers as the cold one'
    );
    assert.deepStrictEqual(warmOnChanged, coldOnChanged);
  });

  for (const change of ['added', 'deleted', 'renamed']) {
    it(`refuses a diff with a ${change} file and changes nothing`, async () => {
      const root = tempDir('carrick-refuse-');
      writeFiles(root, MAIN);
      const client = await processFor(root);
      const before = await infer(client, root);

      writeFiles(root, { 'src/order.ts': CHANGED_ORDER });
      const refused = await apply(client, [
        { path: 'src/order.ts', change: 'modified' },
        { path: 'src/extra.ts', change },
      ]);
      assert.strictEqual(refused.applied, false);
      assert.deepStrictEqual(refused.refused, [{ path: 'src/extra.ts', reason: `${change} file` }]);
      assert.doesNotMatch(client.stderr(), /program rebuilt in/);
      assert.strictEqual(await infer(client, root, MAIN['src/order.ts']), before, 'the program still holds main');
    });
  }

  it('refuses manifests, lockfiles, configs and schemas, and a modified file not on disk', async () => {
    const root = tempDir('carrick-refuse-');
    writeFiles(root, MAIN);
    const client = await processFor(root);
    const files = ['package.json', 'pnpm-lock.yaml', 'tsconfig.json', 'deno.json', 'schema.graphql', 'src/gone.ts'];
    const refused = await apply(client, [
      ...files.map((file) => ({ path: file, change: 'modified' })),
      { path: 'README.md', change: 'modified' },
    ]);
    assert.strictEqual(refused.applied, false);
    assert.deepStrictEqual(
      refused.refused,
      [
        ...files.slice(0, 5).map((file) => ({ path: file, reason: 'not TypeScript or JavaScript source' })),
        { path: 'src/gone.ts', reason: 'not on disk' },
      ],
      'prose is not refused'
    );
  });
});

/** The printed return type of `makeOrder`, as `text` places it. */
async function infer(client: SidecarClient, root: string, text: string = MAIN['src/order.ts']): Promise<string> {
  const line = text.split('\n').findIndex((l) => l.startsWith('export function makeOrder(')) + 1;
  const frame = await send(client, {
    action: 'infer',
    requests: [
      { file_path: path.join(root, 'src/order.ts'), line_number: line, infer_kind: 'signature_return', alias: 'MakeOrder' },
    ],
  });
  return answerOf(frame);
}
