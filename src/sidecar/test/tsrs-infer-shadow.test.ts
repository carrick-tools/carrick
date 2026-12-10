/**
 * Under the tsrs engine (`CARRICK_TYPE_ENGINE=tsrs`) the first `infer` of a
 * process writes the shadow of its program in process, beside the edit map the
 * bridge reads, and the process deletes it on exit. With the variable unset
 * nothing is written.
 *
 * Pinned over stdio, as a scan's process is asked:
 * - the shadow exists while the request is answered, and `edits.json` maps a
 *   vendored file's pinned specifier exactly (the shadow's text is the tree's
 *   text with the edits applied, and a span after an edit maps by its delta);
 * - a span that falls inside an edit does not map (`span_unmapped`);
 * - the directory is gone after shutdown;
 * - with the variable unset, no shadow is written.
 */

import { describe, it, beforeEach, afterEach } from 'node:test';
import * as assert from 'node:assert';
import * as fs from 'node:fs';
import * as os from 'node:os';
import * as path from 'node:path';
import { spawnSync } from 'node:child_process';
import { TYPE_ENGINE_ENV } from '../src/tsrs-shadow.js';
import { mapFileSpan, mapSpanToShadow, type ShadowEdits } from '../src/shadow-edits.js';
import { ENGINE_WAIT_MS, SidecarClient } from './helpers.js';

interface Frame {
  status: string;
  inferred_types?: Array<{ alias: string; type_string: string }>;
  errors?: string[];
}

const TSCONFIG = JSON.stringify({
  compilerOptions: { target: 'es2020', module: 'commonjs', strict: true, skipLibCheck: true, types: [] },
  include: ['src/**/*.ts'],
});

describe('the tsrs engine writes the shadow in process (infer)', () => {
  let root: string;
  let client: SidecarClient;
  /** The engine's temp folder: its own, so the sweep of dead shadows never touches the machine's. */
  let tmp: string;

  beforeEach(() => {
    tmp = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), 'carrick-engine-tmp-')));
    root = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), 'carrick-engine-tree-')));
    fs.mkdirSync(path.join(root, 'src'));
    fs.writeFileSync(path.join(root, 'tsconfig.json'), TSCONFIG);
    fs.writeFileSync(
      path.join(root, 'src', 'orders.ts'),
      `import { makeShape } from 'pkg';\nexport function label() {\n  return makeShape();\n}\n`
    );
    const pkg = path.join(root, 'node_modules', 'pkg');
    fs.mkdirSync(pkg, { recursive: true });
    fs.writeFileSync(path.join(pkg, 'package.json'), JSON.stringify({ name: 'pkg', version: '1.0.0', types: 'index.d.ts' }));
    // A relative specifier written without an extension: the shadow pins it to the copy it resolved to.
    fs.writeFileSync(path.join(pkg, 'index.d.ts'), `import type { Shape } from './shape';\nexport declare function makeShape(): Shape;\n`);
    fs.writeFileSync(path.join(pkg, 'shape.d.ts'), `export interface Shape { title: string }\n`);
    client = new SidecarClient();
  });

  afterEach(async () => {
    await client.stop();
    fs.rmSync(root, { recursive: true, force: true });
    fs.rmSync(tmp, { recursive: true, force: true });
  });

  const infer = async (): Promise<Frame> => {
    await client.send({ action: 'init', request_id: 'init', repo_root: root }, ENGINE_WAIT_MS);
    return client.send<Frame>(
      {
        action: 'infer',
        request_id: 'infer',
        requests: [{ file_path: path.join(root, 'src', 'orders.ts'), line_number: 2, infer_kind: 'signature_return', alias: 'label_return' }],
      },
      ENGINE_WAIT_MS
    );
  };

  const shadowDir = (): string | undefined => /tsrs shadow written: (\S+)/.exec(client.stderr())?.[1];

  it('writes the shadow and its edit map while the request is answered, and deletes them on exit', async () => {
    await client.start({ ...process.env, [TYPE_ENGINE_ENV]: 'tsrs', TMPDIR: tmp });
    const answer = await infer();
    assert.strictEqual(answer.status, 'success', JSON.stringify(answer.errors));
    assert.match(answer.inferred_types?.[0]?.type_string ?? '', /Shape/);

    const dir = shadowDir();
    assert.ok(dir, `no shadow line in:\n${client.stderr()}`);
    assert.ok(fs.existsSync(path.join(dir, 'w', 'tsconfig.json')), 'the shadow is there during the request');
    const edits = JSON.parse(fs.readFileSync(path.join(dir, 'edits.json'), 'utf8')) as ShadowEdits;
    const index = path.join(root, 'node_modules', 'pkg', 'index.d.ts');
    const key = path.join('v', index);
    const list = edits[key];
    // Every vendored file has an entry, the unedited ones empty; a file with none is not in the shadow.
    assert.deepStrictEqual(edits[path.join('v', root, 'node_modules', 'pkg', 'shape.d.ts')], []);
    assert.strictEqual(mapFileSpan(edits, path.join('v', root, 'node_modules', 'pkg', 'absent.d.ts'), 0, 1), 'span_unmapped');
    assert.ok(list && list.length === 1, `edits for ${key}: ${JSON.stringify(Object.keys(edits))}`);

    // The shadow's copy is the tree's text with exactly those edits applied.
    const tree = fs.readFileSync(index, 'utf8');
    const shadow = fs.readFileSync(path.join(dir, key), 'utf8');
    const [edit] = list;
    assert.strictEqual(tree.slice(edit.orig_start, edit.orig_end), './shape');
    assert.strictEqual(edit.new_text, './shape.js');
    assert.strictEqual(tree.slice(0, edit.orig_start) + edit.new_text + tree.slice(edit.orig_end), shadow);

    // A span after the edit maps by the edit's delta, and lands on the same text.
    const at = tree.indexOf('makeShape');
    const mapped = mapSpanToShadow(list, at, at + 'makeShape'.length);
    assert.ok(typeof mapped !== 'string', String(mapped));
    assert.strictEqual(shadow.slice(mapped.start, mapped.end), 'makeShape');
    // A span before it is unchanged; one inside it does not map.
    assert.deepStrictEqual(mapSpanToShadow(list, 0, 6), { start: 0, end: 6 });
    assert.strictEqual(mapSpanToShadow(list, edit.orig_start + 1, edit.orig_start + 3), 'span_unmapped');

    // The log names the signal once per request: the bridge is not built, the request reads on TypeScript 6.
    assert.match(client.stderr(), /infer engine: ts6 \(bridge_not_built\)/);

    await client.stop();
    assert.ok(!fs.existsSync(dir), 'the shadow directory is deleted when the process exits');
  });

  it('removes the shadow of a process that was killed before it started its own', async () => {
    const gone = spawnSync(process.execPath, ['-e', '0']).pid;
    const stale = path.join(tmp, `carrick-tsrs-shadow-${gone}-left`);
    fs.mkdirSync(stale);
    const live = path.join(tmp, `carrick-tsrs-shadow-${process.pid}-running`);
    fs.mkdirSync(live);
    await client.start({ ...process.env, [TYPE_ENGINE_ENV]: 'tsrs', TMPDIR: tmp });
    await infer();
    assert.ok(!fs.existsSync(stale), 'a dead process\'s shadow is removed');
    assert.ok(fs.existsSync(live), 'a running process\'s shadow stays');
  });

  it('writes nothing with the variable unset', async () => {
    const env: NodeJS.ProcessEnv = { ...process.env, TMPDIR: tmp };
    delete env[TYPE_ENGINE_ENV];
    await client.start(env);
    const answer = await infer();
    assert.strictEqual(answer.status, 'success', JSON.stringify(answer.errors));
    assert.strictEqual(shadowDir(), undefined);
    assert.ok(!/tsrs shadow|infer engine/.test(client.stderr()), client.stderr());
    assert.deepStrictEqual(fs.readdirSync(tmp), [], 'nothing written to the temp folder');
  });
});
