/**
 * `layCompiler` (scripts/lay-compiler.mjs): the one function that lays either
 * native compiler, with TypeScript 6's library files, into a `node_modules`
 * (carrick#5777). Every compiler's layout is read back the way the engine finds
 * it, and the tsrs one runs its own executable.
 */
import { describe, it, before, after } from 'node:test';
import * as assert from 'node:assert';
import { execFileSync } from 'node:child_process';
import * as fs from 'node:fs';
import * as os from 'node:os';
import * as path from 'node:path';
import { fileURLToPath } from 'node:url';

const SIDECAR = path.join(path.dirname(fileURLToPath(import.meta.url)), '..', '..');
const FROM = path.join(SIDECAR, 'node_modules');
// @ts-ignore plain .mjs beside the package, no declaration file
const lib = await import(path.join(SIDECAR, 'scripts', 'lay-compiler.mjs'));

/** The platform folder of tsrs's executable package, as `nativeCompiler` names it. */
const tsrsFolder = `${process.platform}-${process.arch}${process.platform === 'linux' ? '-gnu' : ''}`;
const exe = process.platform === 'win32' ? 'tsrs.exe' : 'tsrs';

// The layer's shards replace `typescript` with the layer's own folder, which has no library files to lay.
const hasTypescriptSix = fs.existsSync(path.join(FROM, 'typescript', 'lib', 'lib.d.ts'));

describe('layCompiler lays the native compiler beside TypeScript 6 library files', { skip: !hasTypescriptSix && 'TypeScript 6 is not installed in this layout' }, () => {
  let to: string;
  before(() => {
    to = fs.mkdtempSync(path.join(os.tmpdir(), 'carrick-lay-compiler-'));
  });
  after(() => {
    fs.rmSync(to, { recursive: true, force: true });
  });

  it('lays tsrs as @tsrs/<platform> with its executable and the 6.0.2 library files', async () => {
    const at = path.join(to, 'tsrs');
    const identity = await lib.layCompiler(FROM, at, 'tsrs');
    const folder = path.join(at, '@tsrs', tsrsFolder);
    for (const file of [exe, 'package.json', 'LICENSE', 'NOTICE.txt', 'lib.d.ts', 'lib.es5.d.ts']) {
      assert.ok(fs.existsSync(path.join(folder, file)), `${file} is laid in ${folder}`);
    }
    assert.ok(!fs.existsSync(path.join(at, '@typescript')), 'TypeScript 7 is not laid with tsrs');
    const manifest = JSON.parse(fs.readFileSync(path.join(folder, 'package.json'), 'utf8'));
    assert.strictEqual(manifest.name, `@tsrs/${tsrsFolder}`);
    assert.strictEqual(manifest.version, '7.1.0');
    assert.strictEqual(manifest.libraryVersion, '6.0.2');
    assert.strictEqual(
      fs.readFileSync(path.join(folder, 'lib.d.ts'), 'utf8'),
      fs.readFileSync(path.join(FROM, 'typescript', 'lib', 'lib.d.ts'), 'utf8'),
      'the library files are TypeScript 6.0.2\'s own'
    );
    assert.deepStrictEqual(identity, { engine: 'layer', lang: '7.1', lib: '6.0.2' });
    // The real executable, run: a copy keeps it runnable.
    assert.match(execFileSync(path.join(folder, exe), ['--version'], { encoding: 'utf8' }), /tsrs 7\.1\.0/);
  });

  it('lays TypeScript 7 as before, and does not take tsrs for it', async () => {
    const at = path.join(to, 'typescript');
    const identity = await lib.layCompiler(FROM, at, 'typescript');
    const [platform] = fs.readdirSync(path.join(at, '@typescript'));
    assert.ok(fs.existsSync(path.join(at, '@typescript', platform, 'lib', 'lib.d.ts')));
    assert.ok(!fs.existsSync(path.join(at, '@tsrs')));
    assert.deepStrictEqual(identity, { engine: 'layer', lang: '7.1', lib: '6.0.2' });
  });

  it('names a compiler it does not know', async () => {
    await assert.rejects(lib.layCompiler(FROM, path.join(to, 'other'), 'tsc'), /unknown compiler "tsc"/);
  });
});
