/**
 * `layLibrary` (scripts/lay-library.mjs): the engine's own library folder,
 * which every native compiler reads through the compiler layer, and the walk
 * identity it gives. No compiler is laid: the executable is the one npm
 * installed (carrick#5777).
 */
import { describe, it, before, after } from 'node:test';
import * as assert from 'node:assert';
import * as fs from 'node:fs';
import * as os from 'node:os';
import * as path from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';
import { nativeCompiler } from '../src/native-compiler.js';

const SIDECAR = path.join(path.dirname(fileURLToPath(import.meta.url)), '..', '..');
const FROM = path.join(SIDECAR, 'node_modules');
// @ts-ignore plain .mjs beside the package, no declaration file
const lib = await import(pathToFileURL(path.join(SIDECAR, 'scripts', 'lay-library.mjs')).href);

// The layer's shards replace `typescript` with the layer's own folder, which has no library files to lay.
const hasTypescriptSix = fs.existsSync(path.join(FROM, 'typescript', 'lib', 'lib.d.ts'));
const read = (...parts: string[]) => fs.readFileSync(path.join(...parts), 'utf8');

describe('layLibrary lays TypeScript 6 library files for the engine', { skip: !hasTypescriptSix && 'TypeScript 6 is not installed in this layout' }, () => {
  let to: string;
  before(() => {
    to = path.join(fs.mkdtempSync(path.join(os.tmpdir(), 'carrick-lay-library-')), 'lib');
    fs.mkdirSync(to);
    fs.writeFileSync(path.join(to, 'lib.stale.d.ts'), 'declare const stale: 1;\n');
  });
  after(() => {
    fs.rmSync(path.dirname(to), { recursive: true, force: true });
  });

  it('lays 6.0.2\'s own files, names their version, and gives the layer\'s walk identity', async () => {
    const identity = await lib.layLibrary(FROM, to);
    assert.deepStrictEqual(identity, { engine: 'layer', lang: '7.1', lib: '6.0.2' });
    assert.deepStrictEqual(JSON.parse(read(to, 'package.json')), { name: 'carrick-library', version: '6.0.2' });
    for (const name of ['lib.d.ts', 'lib.es5.d.ts', 'lib.esnext.array.d.ts', 'lib.dom.d.ts']) {
      assert.strictEqual(read(to, name), read(FROM, 'typescript', 'lib', name), `${name} is TypeScript 6.0.2's`);
    }
    assert.ok(!fs.existsSync(path.join(to, 'lib.stale.d.ts')), 'what was there before goes');
  });

  it('adds the native compiler\'s files for the names TypeScript 6 files elsewhere, and no other of its files', () => {
    const native = path.dirname(nativeCompiler(SIDECAR)!.executable);
    const six = fs.readdirSync(path.join(FROM, 'typescript', 'lib'));
    // `esnext.array` is lib.es2026.array.d.ts to the native compiler.
    assert.strictEqual(read(to, 'lib.es2026.array.d.ts'), read(native, 'lib.es2026.array.d.ts'));
    for (const name of fs.readdirSync(to).filter((n) => n.endsWith('.d.ts'))) {
      assert.ok(six.includes(name) || fs.existsSync(path.join(native, name)), `${name} comes from one of the two`);
    }
  });

  it('refuses a folder with no native compiler installed', async () => {
    const empty = fs.mkdtempSync(path.join(os.tmpdir(), 'carrick-lay-library-none-'));
    try {
      fs.mkdirSync(path.join(empty, 'node_modules'));
      await assert.rejects(lib.layLibrary(path.join(empty, 'node_modules'), path.join(empty, 'lib')), /no native compiler is installed/);
    } finally {
      fs.rmSync(empty, { recursive: true, force: true });
    }
  });
});
