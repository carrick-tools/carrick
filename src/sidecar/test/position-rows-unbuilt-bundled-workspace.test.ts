/**
 * carrick#5554: in the position rows' process, a workspace package whose
 * manifest names build output no tsconfig writes is read from its source.
 *
 * carrick#1910 maps a package's missing output to its source through the
 * package's own `tsconfig*.json` files. A package built by a bundler names an
 * entry (`dist/index.d.ts`) that its tsconfig never writes (a composite
 * config with no `rootDir` writes `dist/src/index.d.ts`), so the import still
 * read as the error type. The manifest itself now says where the source is,
 * only when the named file is absent:
 *
 *  1. an `exports` entry's condition that names a TypeScript source file
 *     the package holds (`@acme/conditioned`);
 *  2. else the tsconfig mapping (`@acme/mapped`, which also has a decoy
 *     `src/`);
 *  3. else `src/<the same relative path>` beside the missing build folder
 *     (`@acme/queue`, its root entry and its `./client` subpath).
 *
 * Only a file the manifest names is read this way: a package's import of
 * generated code that is absent stays unresolved. A package whose build
 * output exists reads it as before (`@acme/built`), and a package with no
 * source stays unresolved (`@acme/nosource`).
 *
 * The fixture (`test/fixtures/unbuilt-bundled-workspace/`) is materialised in
 * a temp dir with the links a workspace install writes; `@acme/built`'s
 * `dist/` is written here because the repository ignores `dist/` folders.
 */

import { describe, it, before, after } from 'node:test';
import * as assert from 'node:assert';
import * as fs from 'node:fs';
import * as os from 'node:os';
import * as path from 'node:path';
import * as zlib from 'node:zlib';
import { fileURLToPath } from 'node:url';
import { FLAG_ERROR_TYPE, type PositionRow } from '../src/position-rows.js';
import { SidecarClient } from './helpers.js';

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const FIXTURE = path.join(__dirname, '..', '..', 'test', 'fixtures', 'unbuilt-bundled-workspace');
const PACKAGES = ['queue', 'conditioned', 'built', 'nosource', 'mapped'];
const JOBS = 'services/worker/src/jobs.ts';
const SOURCE = fs.readFileSync(path.join(FIXTURE, JOBS), 'utf8');
const BUILT_DECLARATION = 'export declare function stockOf(sku: string): { sku: string; fromBuild: true };\n';

const roots: string[] = [];
after(() => {
  for (const root of roots) fs.rmSync(root, { recursive: true, force: true });
});

interface Workspace {
  repo: string;
  service: string;
  jobs: string;
  store: string;
}

/** The fixture in a temp dir, as a checkout an install linked and nothing built but `@acme/built`. */
function materialise(): Workspace {
  const root = fs.realpathSync.native(fs.mkdtempSync(path.join(os.tmpdir(), 'carrick-5554-')));
  roots.push(root);
  const repo = path.join(root, 'repo');
  fs.cpSync(FIXTURE, repo, { recursive: true });
  fs.mkdirSync(path.join(repo, '.git'));
  fs.mkdirSync(path.join(repo, 'packages', 'built', 'dist'));
  fs.writeFileSync(path.join(repo, 'packages', 'built', 'dist', 'index.d.ts'), BUILT_DECLARATION);
  fs.mkdirSync(path.join(repo, 'node_modules', '@acme'), { recursive: true });
  for (const name of PACKAGES) {
    fs.symlinkSync(path.join('..', '..', 'packages', name), path.join(repo, 'node_modules', '@acme', name), 'dir');
  }
  return {
    repo,
    service: path.join(repo, 'services', 'worker'),
    jobs: path.join(repo, JOBS),
    store: path.join(root, 'store'),
  };
}

/** The walk's rows for the jobs file, from a fresh sidecar initialised as the rows' process is. */
async function jobRows(ws: Workspace): Promise<PositionRow[]> {
  const client = new SidecarClient();
  await client.start();
  try {
    const ready = await client.send<{ status: string; errors?: string[] }>({
      action: 'init',
      request_id: 'init',
      repo_root: ws.service,
      tsconfig_path: 'tsconfig.json',
      scan_root: ws.repo,
      workspace_source: true,
    });
    assert.strictEqual(ready.status, 'ready', JSON.stringify(ready.errors));
    const outPath = path.join(ws.store, 'rows.jsonl.gz');
    const answer = await client.send<{ status: string; errors?: string[] }>(
      {
        action: 'position_rows',
        request_id: 'rows',
        files: [ws.jobs],
        scan_root: ws.repo,
        out_path: outPath,
        service: 'worker',
      },
      60_000
    );
    assert.strictEqual(answer.status, 'success', JSON.stringify(answer.errors));
    const lines = zlib
      .gunzipSync(fs.readFileSync(outPath))
      .toString('utf8')
      .split('\n')
      .filter((line) => line.trim() !== '')
      .map((line) => JSON.parse(line) as { f: string; r: PositionRow[] });
    const file = lines.find((line) => line.f === JOBS);
    assert.ok(file, `no rows for the jobs file: ${lines.map((l) => l.f).join(', ')}`);
    return file.r;
  } finally {
    await client.stop();
  }
}

function rowAt(rows: PositionRow[], text: string, kind: string): PositionRow {
  const at = SOURCE.indexOf(text);
  assert.ok(at >= 0, `the fixture must contain: ${text}`);
  const row = rows.find((r) => r[0] === kind && r[1] === at && r[2] === at + text.length);
  assert.ok(row, `no ${kind} row at ${at} (${text}): ${JSON.stringify(rows.filter((r) => r[1] >= at && r[2] <= at + text.length))}`);
  return row;
}

const hasError = (row: PositionRow): boolean => (row[8] & FLAG_ERROR_TYPE) !== 0;

describe('carrick#5554: the rows process reads a bundled workspace package from its source', () => {
  let ws: Workspace;
  let rows: PositionRow[];

  before(async () => {
    ws = materialise();
    rows = await jobRows(ws);
  });

  it('an entry no tsconfig writes resolves to src/ beside the missing build folder', () => {
    const call = rowAt(rows, "enqueue('orders', { orderId })", 'call');
    assert.ok(!hasError(call), JSON.stringify(call));
    assert.strictEqual(call[4], 'packages/queue/src/index.ts', JSON.stringify(call));
    assert.match(String(call[7]), /JobReceipt/, JSON.stringify(call));
  });

  it('a subpath export resolves the same way', () => {
    const send = rowAt(rows, "client.send('orders', { orderId })", 'call');
    assert.ok(!hasError(send), JSON.stringify(send));
    assert.strictEqual(send[4], 'packages/queue/src/client.ts', JSON.stringify(send));
    assert.match(String(send[7]), /accepted: boolean/, JSON.stringify(send));
  });

  it('an exports condition naming a source file is followed', () => {
    const call = rowAt(rows, "priceOf('sku-1')", 'call');
    assert.ok(!hasError(call), JSON.stringify(call));
    assert.strictEqual(call[4], 'packages/conditioned/lib/entry.ts', JSON.stringify(call));
    assert.match(String(call[7]), /cents: number/, JSON.stringify(call));
  });

  it('a package whose build output exists reads the build output', () => {
    const call = rowAt(rows, "stockOf('sku-1')", 'call');
    assert.ok(!hasError(call), JSON.stringify(call));
    assert.strictEqual(call[4], 'packages/built/dist/index.d.ts', JSON.stringify(call));
    assert.match(String(call[7]), /fromBuild: true/, JSON.stringify(call));
  });

  it('a package with no source stays unresolved', () => {
    assert.ok(hasError(rowAt(rows, 'missing()', 'call')));
  });

  it('a missing file the manifest does not name stays unresolved', () => {
    // `../generated/client` would map to `src/client.ts` if any missing file
    // of a package were taken for a build output.
    assert.ok(hasError(rowAt(rows, 'generatedClient()', 'call')));
  });

  it("the package's tsconfig mapping wins over src/ beside the build folder", () => {
    const call = rowAt(rows, "rateOf('eur')", 'call');
    assert.ok(!hasError(call), JSON.stringify(call));
    assert.strictEqual(call[4], 'packages/mapped/lib/index.ts', JSON.stringify(call));
    assert.match(String(call[7]), /fromConfig: true/, JSON.stringify(call));
  });
});
