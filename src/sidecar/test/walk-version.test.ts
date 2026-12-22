/**
 * The guard for the walk version (carrick#3245).
 *
 * The scanner stamps a rows file `walk <W> rows <F> engine <E> lang <M.m> lib
 * <L>` (`src/position_rows.rs`), so rows another release walked are read as
 * they are. That holds only while a walk writes the same rows for the same
 * input. `<W>` is `walk` in `walk-version.json`, bumped by any change to what
 * a walk writes; this test is what makes the bump unforgettable.
 *
 * It walks the `position-rows-*` fixtures, hashes the rows, and compares the
 * hash with the `digests` entry for the compiler that walked, keyed
 * `<engine> <lang>` as the walk's own reply states them. It runs on TypeScript
 * 6 (the `rest-*` shards) and on the compiler layer over each executable: over
 * TypeScript 7.1.2 (`ts7-layer-*`) and over tsrs (the `tsrs-layer` shard). The
 * two layers share one key, so a compiler bump that changes a row fails it. The
 * key cannot say which executable walked, so the tsrs shard names the compiler
 * it must have run (`CARRICK_EXPECT_LAYER_COMPILER`, `<name> <version>`) and the
 * test reads it back from the layer's start line in the engine's log.
 *
 * - The rows moved and `walk` did not: bump `walk`, then re-bless.
 * - `walk` moved: the digests are of an older walk; re-bless.
 * - Re-bless on each engine: `CARRICK_BLESS_WALK=1 node scripts/test-files.mjs run ...`
 *   (the layer's key is written by a run on the layer).
 *
 * Rejected: a digest of the walk's source files. A refactor would bump it, and
 * every bump makes every machine walk until the cloud has walked again.
 */
import { describe, it, before, after } from 'node:test';
import * as assert from 'node:assert';
import * as crypto from 'node:crypto';
import * as fs from 'node:fs';
import * as os from 'node:os';
import * as path from 'node:path';
import * as zlib from 'node:zlib';
import { fileURLToPath } from 'node:url';
import { SidecarClient } from './helpers.js';

const here = path.dirname(fileURLToPath(import.meta.url));
const SIDECAR = path.join(here, '..', '..');
const VERSION_FILE = path.join(SIDECAR, 'walk-version.json');
const FIXTURES = path.join(SIDECAR, 'test', 'fixtures');
/** Every `position-rows-*` project: each is a root with a `tsconfig.json`, itself or in its `repo/`. */
const WALKED = fs
  .readdirSync(FIXTURES, { withFileTypes: true })
  .filter((entry) => entry.isDirectory() && entry.name.startsWith('position-rows-'))
  .map((entry) => entry.name)
  .sort();
const rootOf = (copy: string): string => (fs.existsSync(path.join(copy, 'tsconfig.json')) ? copy : path.join(copy, 'repo'));

interface Pinned {
  walk: number;
  pins: Record<string, string>;
  digests: Record<string, { walk: number; sha256: string }>;
}
const read = (): Pinned => JSON.parse(fs.readFileSync(VERSION_FILE, 'utf8')) as Pinned;

/** The service's source files, sorted. */
function sourcesUnder(dir: string): string[] {
  const found: string[] = [];
  const visit = (at: string): void => {
    for (const entry of fs.readdirSync(at, { withFileTypes: true }).sort((a, b) => (a.name < b.name ? -1 : 1))) {
      if (entry.name === 'node_modules') continue;
      const next = path.join(at, entry.name);
      if (entry.isDirectory()) visit(next);
      else if (/\.[cm]?[jt]sx?$/.test(entry.name) && !entry.name.endsWith('.d.ts')) found.push(next);
    }
  };
  visit(dir);
  return found;
}

/** A checkout's own line endings are not part of what is measured: copy with LF. */
function copyAsLf(from: string, to: string): void {
  fs.mkdirSync(to, { recursive: true });
  for (const entry of fs.readdirSync(from, { withFileTypes: true })) {
    const source = path.join(from, entry.name);
    const target = path.join(to, entry.name);
    if (entry.isDirectory()) copyAsLf(source, target);
    else if (/\.(?:[cm]?[jt]sx?|json)$/.test(entry.name)) fs.writeFileSync(target, fs.readFileSync(source, 'utf8').replace(/\r\n/g, '\n'));
    else fs.copyFileSync(source, target);
  }
}

describe('the walk version guards what a walk writes (carrick#3245)', { skip: process.platform === 'win32' && 'digests are blessed on Linux and macOS; Windows is unmeasured' }, () => {
  let root: string;
  let key: string;
  let lib: string;
  let sha256: string;
  let log = '';

  before(async () => {
    root = fs.realpathSync.native(fs.mkdtempSync(path.join(os.tmpdir(), 'carrick-walk-version-')));
    fs.mkdirSync(path.join(root, 'store'));
    const hash = crypto.createHash('sha256');
    let walkedWith: { engine: string; lang: string; lib: string } | undefined;
    const client = new SidecarClient();
    await client.start();
    try {
      for (const name of WALKED) {
        const copy = path.join(root, 'repo', name);
        copyAsLf(path.join(FIXTURES, name), copy);
        const repo = rootOf(copy);
        const ready = await client.send<{ status: string }>({
          action: 'init',
          request_id: `init-${name}`,
          repo_root: repo,
          tsconfig_path: 'tsconfig.json',
          scan_root: repo,
        });
        assert.strictEqual(ready.status, 'ready');
        const out = path.join(root, 'store', `${name}.jsonl.gz`);
        const answer = await client.send<{
          status: string;
          errors?: string[];
          result?: { walked_with: { engine: string; lang: string; lib: string } };
        }>(
          { action: 'position_rows', request_id: `rows-${name}`, files: sourcesUnder(repo), scan_root: repo, out_path: out, service: name },
          120_000
        );
        assert.strictEqual(answer.status, 'success', JSON.stringify(answer.errors));
        walkedWith ??= answer.result?.walked_with;
        const lines = zlib.gunzipSync(fs.readFileSync(out)).toString('utf8').trimEnd().split('\n');
        // The header names the service and the library version; the key holds the second. Its lines are rows.
        hash.update(`${name}\n${lines.slice(1).join('\n')}\n`);
      }
    } finally {
      await client.stop();
      log = client.stderr();
    }
    assert.ok(walkedWith, 'the walk states what it walked with');
    key = `${walkedWith.engine} ${walkedWith.lang}`;
    lib = walkedWith.lib;
    sha256 = hash.digest('hex');
  });

  after(() => {
    fs.rmSync(root, { recursive: true, force: true });
  });

  it('writes the rows the digest for its compiler was blessed on', () => {
    const pinned = read();
    if (process.env.CARRICK_BLESS_WALK) {
      pinned.digests[key] = { walk: pinned.walk, sha256 };
      fs.writeFileSync(VERSION_FILE, `${JSON.stringify(pinned, null, 2)}\n`);
      return;
    }
    const blessed = pinned.digests[key];
    assert.ok(blessed, `walk-version.json has no digest for "${key}": bless it (CARRICK_BLESS_WALK=1)`);
    if (blessed.sha256 === sha256) return;
    assert.fail(
      blessed.walk === pinned.walk
        ? `rows changed under "${key}" with walk ${pinned.walk} unchanged: bump walk and re-bless (CARRICK_BLESS_WALK=1)`
        : `walk is ${pinned.walk} and the digest for "${key}" was blessed at walk ${blessed.walk}: re-bless it (CARRICK_BLESS_WALK=1)`
    );
  });

  const expected = process.env.CARRICK_EXPECT_LAYER_COMPILER;
  it('walked on the compiler its shard names', { skip: !expected && 'no compiler is named for this shard' }, () => {
    assert.strictEqual(key, 'layer 7.1', 'the layer walked');
    assert.strictEqual(lib, '6.0.2', 'over TypeScript 6.0.2 library files');
    assert.ok(log.includes(`compiler layer: ${expected} at `), `the layer started ${expected}; the log says: ${log.split('\n').filter((l) => l.includes('compiler layer')).join(' | ')}`);
  });

  it('names a compiler the stamp can carry', () => {
    assert.match(key, /^(typescript-6|layer) \d+\.\d+$/);
  });
});
