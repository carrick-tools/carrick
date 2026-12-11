/**
 * A row's type text is the same from every checkout path (carrick#5467).
 *
 * The compiler prints a type with absolute module paths and cuts the print at
 * 320 characters. Rewriting the paths to repo-relative ones after the cut made
 * the stored text depend on the length of the root: a complete import shrank
 * by the root length, and an import the cut landed inside kept its absolute
 * path. The rewrite now runs before the cut.
 */
import { describe, it } from 'node:test';
import * as assert from 'node:assert';
import * as fs from 'node:fs';
import * as os from 'node:os';
import * as path from 'node:path';
import * as zlib from 'node:zlib';
import { SidecarClient } from './helpers.js';

type Row = [string, number, number, string | null, string | null, number | null, string | null, string | null, number];

const PAD = 'a_property_with_a_long_name_';

function write(file: string, text: string): void {
  fs.mkdirSync(path.dirname(file), { recursive: true });
  fs.writeFileSync(file, text);
}

/** One fixture, copied under a root whose directory name has `extra` more characters. */
async function rowsAt(extra: number): Promise<{ root: string; rows: Row[] }> {
  const base = fs.realpathSync.native(fs.mkdtempSync(path.join(os.tmpdir(), 'carrick-cut-rewrite-')));
  const root = path.join(base, 'tree', 'r'.repeat(5 + extra));
  try {
    write(path.join(root, 'tsconfig.json'), JSON.stringify({ compilerOptions: { strict: true, target: 'es2022', module: 'esnext', moduleResolution: 'bundler' }, include: ['src'] }));
    write(path.join(root, 'src', 'first', 'deeply', 'nested', 'first-module.ts'), 'export const one = 1;\n');
    write(path.join(root, 'src', 'second', 'deeply', 'nested', 'second-module.ts'), 'export const two = 2;\n');
    write(
      path.join(root, 'src', 'lib.ts'),
      `export function make(): {\n  ${PAD}a: typeof import('./first/deeply/nested/first-module');\n  ${PAD}b: typeof import('./second/deeply/nested/second-module');\n  ${PAD}c: typeof import('./second/deeply/nested/second-module');\n  ${PAD}d: typeof import('./first/deeply/nested/first-module');\n} { throw new Error(); }\n`
    );
    write(path.join(root, 'src', 'main.ts'), "import { make } from './lib';\nexport const made = make();\n");
    const client = new SidecarClient();
    await client.start();
    try {
      const ready = await client.send<{ status: string }>({
        action: 'init',
        request_id: 'init',
        repo_root: root,
        tsconfig_path: 'tsconfig.json',
        scan_root: root,
      });
      assert.strictEqual(ready.status, 'ready');
      fs.mkdirSync(path.join(base, 'store'));
      const out = path.join(base, 'store', 'rows.jsonl.gz');
      const answer = await client.send<{ status: string; errors?: string[] }>(
        {
          action: 'position_rows',
          request_id: 'rows',
          files: [path.join(root, 'src', 'main.ts')],
          scan_root: root,
          out_path: out,
          service: 'svc',
        },
        60_000
      );
      assert.strictEqual(answer.status, 'success', JSON.stringify(answer.errors));
      const lines = zlib.gunzipSync(fs.readFileSync(out)).toString('utf8').trimEnd().split('\n');
      return { root, rows: (JSON.parse(lines[1]) as { r: Row[] }).r };
    } finally {
      await client.stop();
    }
  } finally {
    fs.rmSync(base, { recursive: true, force: true });
  }
}

describe('position_rows: the 320-character cut counts the rewritten text (carrick#5467)', () => {
  it('stores the same rows from two roots of different length, with no root in any row', async () => {
    const short = await rowsAt(0);
    const long = await rowsAt(23);
    assert.notStrictEqual(short.root.length, long.root.length);
    const text = (rows: Row[]) => rows.map((r) => r[7] ?? '');
    const longest = Math.max(...text(short.rows).map((t) => t.length));
    assert.ok(longest >= 300, `fixture print too short to reach the cut: ${longest}`);
    assert.ok(text(short.rows).some((t) => t.includes('import("src/first')), 'in-tree import rewritten');
    assert.deepStrictEqual(long.rows, short.rows);
    for (const { root, rows } of [short, long]) {
      for (const t of text(rows)) assert.ok(!t.includes(root), `row holds the root: ${t}`);
    }
  });
});
