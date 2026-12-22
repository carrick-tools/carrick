/**
 * `layLibrary` (scripts/lay-library.mjs): the engine's own library folder,
 * which every native compiler reads through the compiler layer, and the walk
 * identity it gives. No compiler is laid: the executable is the one npm
 * installed (carrick#5777).
 */
import { describe, it, before, after } from 'node:test';
import * as assert from 'node:assert';
import { createHash } from 'node:crypto';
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

/**
 * The files the native compiler adds to the engine's library (the names
 * TypeScript 6 files elsewhere), by the label `lib/package.json` gives the
 * whole folder. The library store keys its answers by that label, so a new
 * text under an old label would serve answers read from other declarations.
 * A `typescript-native` (or tsrs) upgrade that changes one of these files, or
 * adds one, fails here until the label changes and the pin is written for it.
 */
const NATIVE_LIBRARY_FILES: Record<string, Record<string, string>> = {
  '6.0.2': {
    'lib.es2026.array.d.ts': '24b75bde9a261f239190d49321c05648cf2cebac1d261f6d699e7b29d90e9780',
    'lib.es2026.collection.d.ts': 'd64a7f55581a516bf0bb3598ba9e50c35fc17ce02809d253ef7ab12dc007f6b8',
    'lib.es2026.d.ts': '6cb65d5f3f3bdf63886523cc893cc31843e4d93f4ac53c05ec75d51146d2d5c5',
    'lib.es2026.error.d.ts': 'cb6eaaf6db9b74163c9e7cd088a756f6a4ef2a92e0bbbd438f607f692a6b3b26',
    'lib.es2026.full.d.ts': '5938f0c3e86d88ef4eca1e4d6b94c890cb1f59e1d74f043fc239d76be59bee93',
    'lib.es2026.iterator.d.ts': 'b0878e4b24a759170a51da4e0460dc59e821f9bcc8df6f614d0ea258383a94de',
    'lib.es2026.json.d.ts': '7d82524f5a750728e5fdf5849441b9dd1da106d123331c0d74f71299e18f0589',
    'lib.es2026.math.d.ts': '9dcc01872283806367098c0ad14c610e0be22db5172f38a0dadba7582773665b',
    'lib.es2026.typedarrays.d.ts': 'fa95dc7b55cc8e85c289eea1fbdfe23d24da54b47975f72c72c44d21945bea92',
    'lib.esnext.iterator.d.ts': '01dd66951b8ae5c4866e3a68b4457b85e6dd6af97cd469112bbfc71f52d0e2e6',
    'lib.esnext.modulesource.d.ts': 'f1ea2cd6c8780073cf01a8fba1f7f2719ef204d110d18f067379d1ec8b486b6b',
    'lib.esnext.promise.d.ts': '097db42d21b73a30493a17467b0b8a04be91b412da0fae1895e484504c652845',
  },
};
/** How many library files TypeScript 6 has under each label. */
const SIX_LIBRARY_COUNT: Record<string, number> = { '6.0.2': 108 };

describe("the native compiler's library files are pinned to the library label", () => {
  const own = path.join(SIDECAR, 'lib');
  const sha256 = (file: string) => createHash('sha256').update(fs.readFileSync(file)).digest('hex');

  it("holds exactly the pinned files beyond TypeScript 6's, with the pinned text, in the engine and in the compiler that runs", () => {
    const label = JSON.parse(read(own, 'package.json')).version;
    const pinned = NATIVE_LIBRARY_FILES[label];
    assert.ok(pinned && SIX_LIBRARY_COUNT[label], `no pin for the library label ${label}: write one for its files`);
    const files = fs.readdirSync(own).filter((n) => n.endsWith('.d.ts'));
    assert.strictEqual(files.length, SIX_LIBRARY_COUNT[label] + Object.keys(pinned).length, 'a library file was added or removed');
    const native = path.dirname(nativeCompiler(SIDECAR)!.executable);
    for (const [name, hash] of Object.entries(pinned)) {
      assert.strictEqual(sha256(path.join(own, name)), hash, `${name} in the engine's library changed under the label ${label}`);
      assert.strictEqual(sha256(path.join(native, name)), hash, `${name} of the compiler that runs changed under the label ${label}`);
    }
  });
});
