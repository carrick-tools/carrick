/**
 * The engine bundle where no native compiler is installed (an install that
 * left out optional dependencies): it does not start, and says why in one
 * line the scanner shows (`compiler layer:` lines reach its log at info,
 * `is_engine_choice_line`). Nothing falls back to TypeScript 6 (L9-11), though
 * a TypeScript 6 sits in the layout here.
 */

import { describe, it, after, before } from 'node:test';
import * as assert from 'node:assert';
import { spawnSync } from 'node:child_process';
import * as fs from 'node:fs';
import * as path from 'node:path';
import { fileURLToPath } from 'node:url';
import { NO_NATIVE_COMPILER } from '../src/native-compiler.js';

const sidecar = path.join(path.dirname(fileURLToPath(import.meta.url)), '..', '..');
const { engineLayout } = await import(path.join(sidecar, 'scripts', 'test-files.mjs'));

describe('the engine bundle with no native compiler installed', { timeout: 120_000 }, () => {
  let layout: { dir: string; remove(): void };
  before(async () => {
    // `typescript-native` and the platform packages are left out; the real
    // TypeScript 6 (`typescript`) stays where the engine could find it.
    const leftOut = () => {};
    layout = await engineLayout('carrick-no-native-', { 'typescript-native': leftOut, '@typescript': leftOut, '@tsrs': leftOut });
  });
  after(() => layout?.remove());

  it('does not start, and its one line names the fix', () => {
    const entry = path.join(layout.dir, 'dist', 'engine', 'dist', 'src', 'index.js');
    assert.ok(fs.existsSync(entry), `the bundle is built: ${entry}`);
    assert.ok(fs.existsSync(path.join(layout.dir, 'node_modules', 'typescript', 'bin', 'tsc')), 'TypeScript 6 is in reach');
    const run = spawnSync(process.execPath, [entry], {
      input: `${JSON.stringify({ action: 'init', request_id: 'init', repo_root: layout.dir })}\n`,
      encoding: 'utf8',
      timeout: 60_000,
    });
    assert.notStrictEqual(run.status, 0, `the engine started: ${run.stdout}`);
    const lines = run.stderr.split('\n').filter((line) => line.includes('compiler layer:'));
    assert.deepStrictEqual(lines, [`[sidecar] compiler layer: ${NO_NATIVE_COMPILER}`], run.stderr);
    assert.ok(!run.stdout.includes('"ready"'), run.stdout);
  });
});
