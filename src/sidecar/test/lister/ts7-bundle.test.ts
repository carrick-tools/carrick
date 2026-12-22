/**
 * The engine bundle for a customer's machine (`lister/ts7-bundle.mjs`): one
 * file with no TypeScript 6 in it, that answers as the engine does. Outside
 * the shards' glob, because the bundler has an install of its own.
 */

import { describe, it, before, after } from 'node:test';
import * as assert from 'node:assert';
import * as fs from 'node:fs';
import * as os from 'node:os';
import * as path from 'node:path';
import { fileURLToPath } from 'node:url';
import { SidecarClient } from '../helpers.js';

const sidecar = path.join(path.dirname(fileURLToPath(import.meta.url)), '..', '..', '..');
const { buildTs7Bundle, ownPlace } = await import(path.join(sidecar, 'lister', 'ts7-bundle.mjs'));

/** TypeScript 6's compiler: its package, and the whole copy of it inside ts-morph. */
const SIX_FILES = /node_modules\/typescript\/|@ts-morph\/common\/dist\/typescript\.js$/;
/** Functions only the compiler itself declares: its checker, binder, program and emitter. */
const SIX_CODE = /\bfunction (createTypeChecker|createBinder|createEmitHelperFactory|getScriptTransformers)\b/g;

describe('the engine bundle on the native compiler', () => {
  let out: string;
  const entry = () => path.join(out, 'dist', 'src', 'index.js');
  /** The bundle's code: its two entries and the chunk they share. */
  const code = () => {
    const dir = path.join(out, 'dist', 'src');
    return fs.readdirSync(dir).filter((name) => name.endsWith('.js')).map((name) => fs.readFileSync(path.join(dir, name), 'utf8')).join('\n');
  };
  before(() => {
    out = fs.mkdtempSync(path.join(os.tmpdir(), 'carrick-ts7-bundle-'));
    // Installed beside the engine by the package that carries it.
    fs.symlinkSync(path.join(sidecar, 'node_modules'), path.join(out, 'node_modules'));
  });
  after(() => fs.rmSync(out, { recursive: true, force: true }));

  it('is found to hold TypeScript 6 when the layer is not put in its place', async () => {
    const inputs: string[] = await buildTs7Bundle({ outDir: out, plugins: [ownPlace] });
    assert.ok(inputs.some((file) => SIX_FILES.test(file)));
    assert.strictEqual(new Set(code().match(SIX_CODE)).size, 4);
  });

  it('holds none of it, by its files or its code', async () => {
    const inputs: string[] = await buildTs7Bundle({ outDir: out });
    assert.deepStrictEqual(inputs.filter((file) => SIX_FILES.test(file)), []);
    assert.deepStrictEqual(code().match(SIX_CODE), null);
    assert.ok(inputs.some((file) => file.endsWith('src/ts7/index.js')));
    // `carrick __tsq` starts the second entry beside the engine's (src/tsq.rs).
    assert.ok(fs.existsSync(path.join(out, 'dist', 'src', 'tsq-main.js')));
    assert.ok(fs.existsSync(path.join(out, 'LICENSE-ts-morph')));
    // The library files the compiler reads, and the walk identity they give, beside the engine; no compiler is laid.
    assert.strictEqual(JSON.parse(fs.readFileSync(path.join(out, 'lib', 'package.json'), 'utf8')).version, '6.0.2');
    assert.ok(fs.existsSync(path.join(out, 'lib', 'lib.es5.d.ts')));
    assert.deepStrictEqual(JSON.parse(fs.readFileSync(path.join(out, 'walk-compiler.json'), 'utf8')), { engine: 'layer', lang: '7.1', lib: '6.0.2' });
  });

  it('answers from its one file as the engine does', async () => {
    const root = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), 'carrick-ts7-bundle-repo-')));
    fs.writeFileSync(path.join(root, 'tsconfig.json'), JSON.stringify({ compilerOptions: { strict: true, types: [] }, include: ['*.ts'] }));
    fs.writeFileSync(path.join(root, 'a.ts'), 'export function total(rows: { n: number }[]) {\n  return rows.map((row) => ({ ...row, text: String(row.n) }));\n}\n');
    const ask = async (engine: string) => {
      const client = new SidecarClient(engine);
      await client.start();
      try {
        await client.send({ action: 'init', request_id: 'init', repo_root: root } as any);
        const requests = [{ file_path: path.join(root, 'a.ts'), line_number: 1, infer_kind: 'signature_return', alias: 'Total' }];
        const { inferred_types } = await client.send<any>({ action: 'infer', request_id: 'infer', requests } as any, 60_000);
        return { inferred_types, onLayer: client.stderr().includes('compiler layer: typescript 7.') };
      } finally {
        await client.stop();
      }
    };
    try {
      const today = await ask(path.join(sidecar, 'dist', 'src', 'index.js'));
      assert.match(today.inferred_types[0].type_string, /text: string/);
      assert.deepStrictEqual(await ask(entry()), { inferred_types: today.inferred_types, onLayer: true });
      assert.strictEqual(today.onLayer, false);
    } finally {
      fs.rmSync(root, { recursive: true, force: true });
    }
  });
});
