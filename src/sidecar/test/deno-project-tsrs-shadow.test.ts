/**
 * Under the tsrs engine (`CARRICK_TYPE_ENGINE=tsrs`) the first `infer` of a Deno
 * project's process writes the shadow of its program in process, beside the
 * edit map the bridge reads, and the process deletes it on exit.
 *
 * Pinned over stdio, as a scan's process is asked:
 * - the shadow exists while the request is answered, and `edits.json` has an
 *   entry for every vendored file, each file's shadow text being its tree text
 *   with exactly those edits applied (the pinned specifiers), and a span after
 *   an edit mapping to the same text;
 * - the directory is gone after shutdown;
 * - the shadow of a process that was killed is removed by the next one.
 *
 * Named `deno-project-*` so the heavy shard runs it, where Deno is installed
 * (scripts/test-files.mjs).
 */

import { describe, it, beforeEach, afterEach } from 'node:test';
import * as assert from 'node:assert';
import * as fs from 'node:fs';
import * as os from 'node:os';
import * as path from 'node:path';
import { spawnSync } from 'node:child_process';
import { TYPE_ENGINE_ENV } from '../src/tsrs-shadow.js';
import { TSRS_ADDON_ENV } from '../src/tsrs-addon.js';
import { mapFileSpan, type ShadowEdits } from '../src/shadow-edits.js';
import { ENGINE_WAIT_MS, SidecarClient } from './helpers.js';

const hasDeno = spawnSync('deno', ['--version']).status === 0;

interface Frame {
  status: string;
  errors?: string[];
}

describe('the tsrs engine writes the shadow in process on a Deno project (infer)', { skip: !hasDeno }, () => {
  let repo: string;
  let tmp: string;
  let client: SidecarClient;

  beforeEach(() => {
    repo = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), 'carrick-engine-deno-')));
    tmp = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), 'carrick-engine-tmp-')));
    fs.writeFileSync(path.join(repo, 'deno.json'), JSON.stringify({ imports: { hono: 'npm:hono@4.6.14' }, nodeModulesDir: 'none' }));
    fs.writeFileSync(
      path.join(repo, 'main.ts'),
      'import { Hono } from "hono";\nconst app = new Hono();\nexport function ping() {\n  return { ok: true };\n}\napp.get("/ping", (c) => c.json(ping()));\nexport default app;\n'
    );
    const installed = spawnSync('deno', ['install', '--node-modules-dir=none'], { cwd: repo, encoding: 'utf8' });
    assert.equal(installed.status, 0, installed.stderr);
    client = new SidecarClient();
  });

  afterEach(async () => {
    await client.stop();
    fs.rmSync(repo, { recursive: true, force: true });
    fs.rmSync(tmp, { recursive: true, force: true });
  });

  const infer = async (): Promise<Frame> => {
    await client.send({ action: 'init', request_id: 'init', repo_root: repo }, ENGINE_WAIT_MS);
    return client.send<Frame>(
      {
        action: 'infer',
        request_id: 'infer',
        requests: [{ file_path: path.join(repo, 'main.ts'), line_number: 3, infer_kind: 'signature_return', alias: 'ping_return' }],
      },
      ENGINE_WAIT_MS
    );
  };

  const start = (): Promise<void> => client.start({ ...process.env, [TYPE_ENGINE_ENV]: 'tsrs', CARRICK_TSRS_ADDON: '', TMPDIR: tmp });

  it('writes the shadow and its edit map while the request is answered, and deletes them on exit', async () => {
    await start();
    const answer = await infer();
    assert.strictEqual(answer.status, 'success', JSON.stringify(answer.errors));

    const dir = /tsrs shadow written: (\S+)/.exec(client.stderr())?.[1];
    assert.ok(dir, `no shadow line in:\n${client.stderr()}`);
    assert.ok(fs.existsSync(path.join(dir, 'w', 'tsconfig.json')), 'the shadow is there during the request');
    assert.match(client.stderr(), /infer engine: ts6 \(addon_missing\)/);

    const edits = JSON.parse(fs.readFileSync(path.join(dir, 'edits.json'), 'utf8')) as ShadowEdits;
    const keys = Object.keys(edits);
    assert.ok(keys.length > 3, `vendored entries: ${keys.length}`);
    let edited = 0;
    for (const key of keys) {
      // `v/<absolute path>`: the tree's own text is that path, read from disk.
      const tree = fs.readFileSync(path.sep + path.relative('v', key), 'utf8');
      const shadow: string = fs.readFileSync(path.join(dir, key), 'utf8');
      let rebuilt = '';
      let at = 0;
      for (const edit of edits[key]) {
        assert.ok(edit.orig_start >= at, `${key}: edits overlap or are not ascending`);
        rebuilt += tree.slice(at, edit.orig_start) + edit.new_text;
        at = edit.orig_end;
      }
      assert.strictEqual(rebuilt + tree.slice(at), shadow, `${key}: the tree text with its edits is not the shadow's text`);
      if (edits[key].length === 0) continue;
      edited += 1;
      // A span just after the last edit maps by the edits' total delta and lands on the same text.
      const last = edits[key][edits[key].length - 1];
      const end = Math.min(tree.length, last.orig_end + 8);
      if (end > last.orig_end) {
        const mapped = mapFileSpan(edits, key, last.orig_end, end);
        assert.ok(typeof mapped !== 'string', `${key}: ${String(mapped)}`);
        assert.strictEqual(shadow.slice(mapped.start, mapped.end), tree.slice(last.orig_end, end));
      }
      assert.strictEqual(mapFileSpan(edits, key, last.orig_start, last.orig_end), 'span_unmapped');
    }
    assert.ok(edited > 0, 'no vendored file has an edit: the pinned specifiers are not exercised');

    await client.stop();
    assert.ok(!fs.existsSync(dir), 'the shadow directory is deleted when the process exits');
  });

  it('removes the shadow of a process that was killed before it started its own', async () => {
    const gone = spawnSync(process.execPath, ['-e', '0']).pid;
    const stale = path.join(tmp, `carrick-tsrs-shadow-${gone}-left`);
    fs.mkdirSync(stale);
    const running = path.join(tmp, `carrick-tsrs-shadow-${process.pid}-running`);
    fs.mkdirSync(running);
    await start();
    await infer();
    assert.ok(!fs.existsSync(stale), 'a dead process\'s shadow is removed');
    assert.ok(fs.existsSync(running), 'a running process\'s shadow stays');
  });
});
