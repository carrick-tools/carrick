/**
 * A capture asked after a `warm_capture` finds the files its analysis program
 * is built from already read, and its stub is the one a cold capture writes
 * (carrick#5422).
 *
 * The driver asks for the warm-up while the service's types are still being
 * resolved in another process, so the capture's program build is off the
 * critical path. That is only worth having if it changes nothing the capture
 * says: the stub's files, its aliases and its fidelity are read cold and
 * warmed, and compared whole.
 */

import { describe, it, before, after, mock } from 'node:test';
import * as assert from 'node:assert';
import fs from 'node:fs';
import * as os from 'node:os';
import * as path from 'node:path';
import { captureStub, warmCapture } from '../src/capture/index.js';
import { warmFilesKept } from '../src/capture/warm-files.js';
import type { CaptureAnchorRequest } from '../src/capture/api.js';

describe('carrick#5422: a warmed capture reads its files once and writes the cold capture\'s stub', () => {
  let root: string;
  const outs: string[] = [];

  before(() => {
    root = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), 'carrick-5422-warm-')));
    fs.mkdirSync(path.join(root, 'src'), { recursive: true });
    fs.writeFileSync(path.join(root, 'package.json'), JSON.stringify({ name: 'orders', version: '1.0.0' }));
    fs.writeFileSync(
      path.join(root, 'tsconfig.json'),
      JSON.stringify({
        compilerOptions: { target: 'es2022', module: 'commonjs', strict: true, skipLibCheck: true, types: [] },
        include: ['src/**/*.ts'],
      })
    );
    fs.writeFileSync(
      path.join(root, 'src', 'model.ts'),
      ['export interface Line { sku: string; qty: number }', 'export type Status = "open" | "closed";', ''].join('\n')
    );
    fs.writeFileSync(
      path.join(root, 'src', 'orders.ts'),
      [
        "import { Line, Status } from './model';",
        'export interface Order { id: string; lines: Line[]; status: Status }',
        'export function orders(): Order[] { return []; }',
        '',
      ].join('\n')
    );
  });

  after(() => {
    fs.rmSync(root, { recursive: true, force: true });
    for (const out of outs) fs.rmSync(out, { recursive: true, force: true });
  });

  const anchors: CaptureAnchorRequest[] = [
    { kind: 'symbol', alias: 'Capture_Order', symbol_name: 'Order', source_file: 'src/orders.ts', anchor_origin: 'llm-symbol' },
    { kind: 'handler_return', alias: 'Capture_Orders', symbol_name: 'orders', source_file: 'src/orders.ts', anchor_origin: 'llm-symbol' },
  ];

  const outDir = (): string => {
    const dir = path.join(os.tmpdir(), `carrick-5422-out-${process.pid}-${outs.length}`);
    outs.push(dir);
    return dir;
  };

  /** Every file of a stub tree, by path inside it. */
  const treeOf = (dir: string): Record<string, string> => {
    const files: Record<string, string> = {};
    const walk = (current: string): void => {
      for (const entry of fs.readdirSync(current, { withFileTypes: true })) {
        const full = path.join(current, entry.name);
        if (entry.isDirectory()) walk(full);
        else files[path.relative(dir, full)] = fs.readFileSync(full, 'utf8');
      }
    };
    walk(dir);
    return files;
  };

  /** One capture, and how many times the compiler read `file` from disk during it. */
  const capture = (out: string, file: string): { result: ReturnType<typeof captureStub>; reads: number } => {
    const read = mock.method(fs, 'readFileSync');
    try {
      const result = captureStub({ repoRoot: root, serviceName: 'orders', anchors, outDir: out });
      const reads = read.mock.calls.filter((call) => String(call.arguments[0]) === file).length;
      return { result, reads };
    } finally {
      read.mock.restore();
    }
  };

  it('reads a warmed file once fewer times, and the stub is the cold capture\'s', () => {
    const model = path.join(root, 'src', 'model.ts');
    const cold = capture(outDir(), model);
    assert.strictEqual(cold.result.success, true, cold.result.errors.join('; '));

    const warmed = warmCapture({ repoRoot: root, files: ['src/orders.ts'] });
    assert.strictEqual(warmed.skipped, undefined);
    assert.ok(warmed.kept >= 2, `the closure of the file was read (${warmed.kept})`);
    assert.strictEqual(warmFilesKept(), warmed.kept);

    const hot = capture(outDir(), model);
    assert.strictEqual(hot.result.success, true, hot.result.errors.join('; '));
    assert.ok(cold.reads >= 1, 'a cold capture reads the file');
    assert.strictEqual(hot.reads, cold.reads - 1, 'the analysis program did not read it again');

    // Whole stub, not a sample: files, aliases and fidelity.
    assert.deepStrictEqual(treeOf(hot.result.stub_dir), treeOf(cold.result.stub_dir));
    assert.deepStrictEqual(hot.result.aliases, cold.result.aliases);
    assert.deepStrictEqual(hot.result.fidelity, cold.result.fidelity);
    assert.deepStrictEqual(hot.result.emitted_files, cold.result.emitted_files);
  });

  it('forgets the files once the capture has read its anchors', () => {
    warmCapture({ repoRoot: root, files: ['src/orders.ts'] });
    assert.ok(warmFilesKept() > 0);
    captureStub({ repoRoot: root, serviceName: 'orders', anchors, outDir: outDir() });
    assert.strictEqual(warmFilesKept(), 0);
  });

  it('keeps nothing for a service it cannot warm, and the capture reads as it did', () => {
    const bare = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), 'carrick-5422-bare-')));
    try {
      fs.writeFileSync(path.join(bare, 'a.ts'), 'export const a = 1;\n');
      assert.deepStrictEqual(warmCapture({ repoRoot: bare, files: ['a.ts'] }), { kept: 0, skipped: 'no tsconfig' });
      assert.deepStrictEqual(warmCapture({ repoRoot: root, files: ['src/missing.ts'] }), { kept: 0, skipped: 'no files' });
      assert.strictEqual(warmFilesKept(), 0);
    } finally {
      fs.rmSync(bare, { recursive: true, force: true });
    }
  });
});
