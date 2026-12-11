/**
 * `program_files` on `position_rows` (walk P4): the program is built from
 * every listed file and rows are written only for `files`. A global declared
 * in a file that is not walked still resolves, so the subset's rows equal the
 * whole walk's for those files; without the field the unsent declaration is
 * not in the program and the same rows lose the type.
 */

import { describe, it, before, after } from 'node:test';
import * as assert from 'node:assert';
import * as fs from 'node:fs';
import * as os from 'node:os';
import * as path from 'node:path';
import * as zlib from 'node:zlib';
import { SidecarClient } from './helpers.js';

interface FileLine {
  f: string;
  h?: string;
  skip?: string;
  r: unknown[];
}

describe('position_rows program_files', () => {
  let dir: string;
  let repo: string;

  before(() => {
    dir = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), 'carrick-program-files-')));
    repo = path.join(dir, 'repo');
    fs.mkdirSync(path.join(dir, 'out'));
    fs.mkdirSync(path.join(repo, 'src'), { recursive: true });
    // No file is in the config's own program: it holds exactly what a walk adds.
    fs.writeFileSync(
      path.join(repo, 'tsconfig.json'),
      JSON.stringify({ compilerOptions: { strict: true, target: 'es2022', module: 'esnext', moduleResolution: 'bundler', noEmit: true }, include: [] })
    );
    fs.writeFileSync(path.join(repo, 'src', 'globals.d.ts'), 'declare const SETTINGS: { name: string; retries: number };\n');
    fs.writeFileSync(
      path.join(repo, 'src', 'main.ts'),
      'export const size = SETTINGS.name.length + SETTINGS.retries;\n'
    );
    fs.writeFileSync(path.join(repo, 'src', 'other.ts'), 'export const two = Math.max(1, 2);\n');
  });

  after(() => fs.rmSync(dir, { recursive: true, force: true }));

  let lastStderr = '';
  let lastSkipped: number | undefined;

  async function walk(out: string, files: string[], programFiles?: string[]): Promise<Map<string, FileLine>> {
    const client = new SidecarClient();
    await client.start();
    try {
      const ready = await client.send<{ status: string }>({
        action: 'init',
        request_id: 'init',
        repo_root: repo,
        tsconfig_path: 'tsconfig.json',
        scan_root: repo,
      });
      assert.strictEqual(ready.status, 'ready');
      const answer = await client.send<{ status: string; errors?: string[]; result?: { files: number; program_files_skipped: number } }>(
        {
          action: 'position_rows',
          request_id: 'rows',
          files: files.map((f) => path.join(repo, f)),
          ...(programFiles ? { program_files: programFiles.map((f) => path.join(repo, f)) } : {}),
          scan_root: repo,
          out_path: path.join(dir, 'out', out),
          service: 'svc',
        },
        60_000
      );
      if (answer.status !== 'success') throw new Error(JSON.stringify(answer.errors));
      lastSkipped = answer.result?.program_files_skipped;
      lastStderr = client.stderr();
      const text = zlib.gunzipSync(fs.readFileSync(path.join(dir, 'out', out))).toString('utf8');
      const lines = text.trimEnd().split('\n').slice(1).map((line) => JSON.parse(line) as FileLine);
      assert.deepStrictEqual(lines.map((l) => l.f), files, 'one line per listed file, in request order');
      return new Map(lines.map((l) => [l.f, l]));
    } finally {
      await client.stop();
    }
  }

  const ALL = ['src/globals.d.ts', 'src/main.ts', 'src/other.ts'];

  it('rows for a subset equal the whole walk when the unsent file declares a global', async () => {
    const whole = await walk('whole.gz', ALL);
    const subset = await walk('subset.gz', ['src/main.ts'], ALL);
    assert.strictEqual(subset.size, 1);
    assert.deepStrictEqual(subset.get('src/main.ts'), whole.get('src/main.ts'));
    assert.ok(
      JSON.stringify(whole.get('src/main.ts')?.r).includes('"name"'),
      'the whole walk resolves the global'
    );
  });

  it('without program_files the unsent declaration is not in the program', async () => {
    const whole = await walk('whole2.gz', ALL);
    const naive = await walk('naive.gz', ['src/main.ts']);
    assert.notDeepStrictEqual(naive.get('src/main.ts'), whole.get('src/main.ts'));
  });

  it('refuses a walked file that program_files does not list', async () => {
    await assert.rejects(walk('bad.gz', ['src/main.ts'], ['src/globals.d.ts']), /program_files does not list/);
  });

  it('logs a program file that cannot be loaded at warn and counts it', async () => {
    const missing = 'src/gone.ts';
    await walk('skip.gz', ['src/main.ts'], [...ALL, missing]);
    assert.strictEqual(lastSkipped, 1);
    assert.match(lastStderr, /\[sidecar:warn\] position_rows program_files: skipped .*src\/gone\.ts: /);
    await walk('noskip.gz', ['src/main.ts'], ALL);
    assert.strictEqual(lastSkipped, 0);
  });
});
