/**
 * carrick#1660, L11b: the surface lister as a released artifact. One tarball,
 * `carrick-lister-linux-arm64.tar.gz`: the engine bundle (the compiler layer as
 * its `typescript`) with tsrs installed beside it, run by the cloud's library
 * store on its `nodejs24.x` arm64 runtime with a bare environment, against a
 * directory holding one package and its installed type closure.
 *
 * By default the test builds the artifact itself from the engine bundle
 * (`dist/engine`, which `npm run build` makes, or the folder
 * CARRICK_LISTER_ENGINE names), on linux-arm64 only. The release workflow sets
 * CARRICK_LISTER_ARTIFACT to the folder holding the tarball and
 * its manifest it is about to attach, so the bytes tested are the bytes
 * released. The test extracts the tarball itself, as the store does, and starts
 * the extracted entry. It sits outside `dist/test/*.test.js` so the sidecar
 * suite does not run it.
 */

import { describe, it, before, after } from 'node:test';
import * as assert from 'node:assert';
import { execFileSync, spawn, spawnSync } from 'node:child_process';
import * as crypto from 'node:crypto';
import * as fs from 'node:fs';
import * as os from 'node:os';
import * as path from 'node:path';
import * as readline from 'node:readline';
import { fileURLToPath, pathToFileURL } from 'node:url';
import { writeDeepPrintProject } from '../deep-print-fixture.js';
import { writeSchemaValuesProject } from '../schema-values-fixture.js';

const here = path.dirname(fileURLToPath(import.meta.url));
// dist/test/lister/ -> the sidecar root.
const SIDECAR_ROOT = path.join(here, '..', '..', '..');
const BUILD_SCRIPT = path.join(SIDECAR_ROOT, 'lister', 'build.mjs');
// The release names the engine folder the tarball was built from; a checkout's own build is the default.
const ENGINE_DIR = process.env.CARRICK_LISTER_ENGINE ?? path.join(SIDECAR_ROOT, 'dist', 'engine');
const INSTALLED_TREE = path.join(SIDECAR_ROOT, '..', '..', 'scripts', 'installed-tree.mjs');

/**
 * The `surface_sha256` of the fixture package below (with `node:events` and
 * `lib:lib.es5.d.ts`) as the lister lists it on tsrs. It moves only when the
 * listing's content does: the compiler, the library files or the lister's own
 * rules. A move is a decision the library store re-asks models for, not noise.
 */
const FIXTURE_SURFACE_SHA256 = 'f614f6cd3f956763801ffae7bb0bf860e290a6515cc93c95dace40851766a053';

interface Manifest {
  tag: string;
  source_sha: string;
  entry: string;
  layout: string;
  node_floor: string;
  protocol: string;
  compiler: { name: string; version: string };
  files: Record<string, string>;
}

interface BuildLister {
  buildLister(options: { tag: string; sourceSha: string; engineDir: string; outDir: string }): Manifest;
  TARBALL: string;
  MANIFEST: string;
}

const sha256 = (file: string) => crypto.createHash('sha256').update(fs.readFileSync(file)).digest('hex');

// A package whose declarations only read right with the default library:
// `NonNullable` and `Promise` are declared there, not by the package.
const QUEUE = `export interface Message {
  id: string;
}
export interface Queue {
  publish(topic: NonNullable<string | null>, body: unknown): Promise<Message>;
  subscribe(topic: string, handler: (message: Message) => void): void;
}
export declare function connect(options: { url: string; name?: string }): Queue;
`;

/** The directory the store hands the lister: one package installed, a probe tsconfig. */
function packageDirectory(): string {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'carrick-lister-pkg-'));
  const files: Record<string, string> = {
    'package.json': JSON.stringify({ name: 'probe', private: true, type: 'module', dependencies: { 'fixture-queue': '1.0.0' } }),
    'tsconfig.json': JSON.stringify({
      compilerOptions: { target: 'ES2022', module: 'NodeNext', moduleResolution: 'NodeNext', strict: true, skipLibCheck: true, noEmit: true },
      include: ['src'],
    }),
    'src/index.ts': 'export {};\n',
    'node_modules/fixture-queue/package.json': JSON.stringify({ name: 'fixture-queue', version: '1.0.0', types: 'index.d.ts' }),
    'node_modules/fixture-queue/index.d.ts': QUEUE,
  };
  for (const [rel, text] of Object.entries(files)) {
    fs.mkdirSync(path.dirname(path.join(dir, rel)), { recursive: true });
    fs.writeFileSync(path.join(dir, rel), text);
  }
  return dir;
}

interface Run {
  init: { status: string };
  listed: {
    status: string;
    surfaces: Array<{
      package: string;
      reason?: string;
      exports: Array<{
        export: string;
        receivers: Array<{ receiver: string; members: Array<{ name: string; signatures: Array<{ params: Array<{ name: string; accepts_string: boolean }>; returns: string }> }> }>;
      }>;
    }>;
    surface_sha256: string;
  };
  stderr: string;
}

/**
 * Speak the protocol the way the store's adapter does: a child with only
 * PATH, LANG and TZ, `cwd` the package directory, `init` then
 * `list_library_surface`, progress frames skipped; then `shutdown`, so an
 * exit hook can run.
 */
async function runLister(
  entry: string,
  dir: string,
  nodeArgs: string[] = [],
  extraEnv: Record<string, string> = {},
  packages: string[] = ['fixture-queue', 'node:events', 'lib:lib.es5.d.ts']
): Promise<Run> {
  const env: Record<string, string> = { ...extraEnv };
  for (const key of ['PATH', 'LANG', 'TZ']) if (process.env[key]) env[key] = process.env[key]!;
  const child = spawn(process.execPath, [...nodeArgs, entry], { cwd: dir, env, stdio: ['pipe', 'pipe', 'pipe'] });
  let stderr = '';
  child.stderr.on('data', (data: Buffer) => (stderr += data.toString()));
  const waiting = new Map<string, { resolve: (message: unknown) => void; reject: (err: Error) => void }>();
  readline.createInterface({ input: child.stdout }).on('line', line => {
    const message = JSON.parse(line) as { status?: string; request_id?: string };
    if (message.status === 'progress') return;
    waiting.get(message.request_id ?? '')?.resolve(message);
  });
  // A lister that dies (or is killed below) fails what it has not answered, with its log.
  const exited = new Promise<number | null>(resolve =>
    child.on('exit', code => {
      for (const { reject } of waiting.values()) reject(new Error(`the lister exited (${code}) before answering:\n${stderr.slice(-2000)}`));
      waiting.clear();
      resolve(code);
    })
  );
  const send = <T>(body: Record<string, unknown>) =>
    new Promise<T>((resolve, reject) => {
      waiting.set(body.request_id as string, { resolve: resolve as (message: unknown) => void, reject });
      child.stdin.write(`${JSON.stringify(body)}\n`);
    });
  const timer = setTimeout(() => child.kill('SIGKILL'), 60_000);
  try {
    const init = await send<Run['init']>({ request_id: 'init', action: 'init', repo_root: dir });
    const listed = await send<Run['listed']>({
      request_id: 'list',
      action: 'list_library_surface',
      from_dir: dir,
      packages,
      max_entries: 1_000_000,
    });
    child.stdin.write(`${JSON.stringify({ request_id: 'bye', action: 'shutdown' })}\n`);
    await exited;
    return { init, listed, stderr };
  } finally {
    clearTimeout(timer);
    child.kill('SIGKILL');
  }
}

describe('the surface lister artifact (carrick#1660, L11b)', () => {
  const scratch: string[] = [];
  const temp = (prefix: string) => {
    const dir = fs.mkdtempSync(path.join(os.tmpdir(), prefix));
    scratch.push(dir);
    return dir;
  };
  let builder: BuildLister;
  let manifest: Manifest;
  let artifactDir: string;
  /** The tarball extracted as the store extracts it: the folder the entry sits in. */
  let extracted: string;
  let entry: string;
  let pkgDir: string;

  before(async () => {
    try {
      builder = (await import(pathToFileURL(BUILD_SCRIPT).href)) as BuildLister;
    } catch (err) {
      throw new Error(`cannot load ${BUILD_SCRIPT}: ${String(err)}`);
    }
    const released = process.env.CARRICK_LISTER_ARTIFACT;
    if (released) {
      artifactDir = path.resolve(released);
      manifest = JSON.parse(fs.readFileSync(path.join(artifactDir, builder.MANIFEST), 'utf8')) as Manifest;
    } else {
      artifactDir = temp('carrick-lister-build-');
      manifest = builder.buildLister({ tag: 'carrick-v0.0.0-test', sourceSha: 'test-sha', engineDir: ENGINE_DIR, outDir: artifactDir });
    }
    extracted = temp('carrick-lister-extracted-');
    execFileSync('tar', ['-xzf', path.join(artifactDir, builder.TARBALL), '-C', extracted]);
    entry = path.join(extracted, manifest.entry);
    pkgDir = packageDirectory();
    scratch.push(pkgDir);
  });

  after(() => {
    for (const dir of scratch) fs.rmSync(dir, { recursive: true, force: true });
  });

  it('writes a manifest naming the tarball, its source, its compiler and its entry inside the folder', () => {
    assert.deepStrictEqual(Object.keys(manifest).sort(), ['compiler', 'entry', 'files', 'layout', 'node_floor', 'protocol', 'source_sha', 'tag']);
    assert.strictEqual(manifest.entry, 'dist/src/index.js');
    assert.strictEqual(manifest.layout, 'tarball');
    assert.strictEqual(manifest.node_floor, '24');
    assert.strictEqual(manifest.protocol, 'sidecar-stdio');
    assert.ok(manifest.tag.length > 0 && manifest.source_sha.length > 0);
    if (!process.env.CARRICK_LISTER_ARTIFACT) {
      assert.strictEqual(manifest.tag, 'carrick-v0.0.0-test');
      assert.strictEqual(manifest.source_sha, 'test-sha');
    }
    // The compiler is the version this sidecar's lockfile pins, read from it.
    const lock = JSON.parse(fs.readFileSync(path.join(SIDECAR_ROOT, 'package-lock.json'), 'utf8')) as { packages: Record<string, { version: string }> };
    assert.deepStrictEqual(manifest.compiler, { name: 'tsrs', version: lock.packages['node_modules/tsrs'].version });
    // One file, the tarball, hashed as the release serves it.
    assert.deepStrictEqual(Object.keys(manifest.files), [builder.TARBALL]);
    assert.strictEqual(manifest.files[builder.TARBALL], sha256(path.join(artifactDir, builder.TARBALL)));
  });

  it('builds the same bytes again, from any working directory', () => {
    // The release builds in a fresh checkout; the command line, run from elsewhere, must agree.
    const outDir = temp('carrick-lister-again-');
    const cli = spawnSync(
      process.execPath,
      [BUILD_SCRIPT, '--tag', manifest.tag, '--source-sha', manifest.source_sha, '--engine', ENGINE_DIR, '--out', outDir],
      { cwd: os.tmpdir(), encoding: 'utf8' }
    );
    assert.strictEqual(cli.status, 0, cli.stdout + cli.stderr);
    const again = JSON.parse(fs.readFileSync(path.join(outDir, builder.MANIFEST), 'utf8')) as Manifest;
    assert.deepStrictEqual(again, manifest);
  });

  it('holds the layer on tsrs and no TypeScript 6, ts-morph or TypeScript 7', () => {
    const walk = JSON.parse(fs.readFileSync(path.join(extracted, 'walk-compiler.json'), 'utf8')) as { engine: string };
    assert.strictEqual(walk.engine, 'layer');
    const tsrs = JSON.parse(fs.readFileSync(path.join(extracted, 'node_modules', 'typescript-native', 'package.json'), 'utf8')) as { name: string; version: string };
    assert.deepStrictEqual({ name: tsrs.name, version: tsrs.version }, manifest.compiler);
    const checked = spawnSync(process.execPath, [INSTALLED_TREE, path.join(extracted, 'node_modules'), '--no-typescript-7'], { encoding: 'utf8' });
    assert.strictEqual(checked.status, 0, checked.stdout + checked.stderr);
    // The compiler's executable keeps its mode through the tarball.
    fs.accessSync(path.join(extracted, 'node_modules', '@tsrs', 'linux-arm64-gnu', 'tsrs'), fs.constants.X_OK);
    for (const name of ['typescript', 'ts-morph', '@ts-morph']) {
      assert.ok(!fs.existsSync(path.join(extracted, 'node_modules', name)), `${name} is in the tarball`);
    }
  });

  it('answers init with ready and lists a package with the default library, with a bare environment', async () => {
    const run = await runLister(entry, pkgDir);
    assert.strictEqual(run.init.status, 'ready', run.stderr);
    assert.strictEqual(run.listed.status, 'success', run.stderr);
    const queue = run.listed.surfaces[0];
    assert.strictEqual(queue.reason, undefined);
    const connect = queue.exports.find(e => e.export === 'connect')!;
    const instance = connect.receivers.find(r => r.receiver === 'instance:()')!;
    const publish = instance.members.find(m => m.name === 'publish')!;
    // `NonNullable` resolves only through the default library.
    assert.strictEqual(publish.signatures[0].params[0].accepts_string, true);
    assert.strictEqual(publish.signatures[0].returns, 'Promise<Message>');
    // No runtime types package is installed, so the runtime module lists nothing.
    assert.strictEqual(run.listed.surfaces[1].reason, 'module_unresolved');
    // The default library's globals, from the library files the engine carries (carrick#2445).
    const language = run.listed.surfaces[2];
    assert.strictEqual(language.reason, undefined);
    assert.ok(language.exports.some(e => e.export === 'parseInt'));
    assert.strictEqual(run.listed.surface_sha256, FIXTURE_SURFACE_SHA256);
  });

  it('lists a print that doubles at every level as not printed, at the builder heap (carrick#3744)', async () => {
    const deepDir = temp('carrick-lister-deep-');
    writeDeepPrintProject(deepDir);
    const run = await runLister(entry, deepDir, ['--max-old-space-size=1630'], {}, ['fixture-deep-print']);
    assert.strictEqual(run.listed.status, 'success', run.stderr);
    const flat = run.listed.surfaces[0].exports.find(e => e.export === 'flat')!;
    const call = (flat.receivers.find(r => r.receiver === 'export') as unknown as { call: Array<{ returns: string }> }).call;
    assert.strictEqual(call[0].returns, '<not printed: too large>');
  });

  it('lists values typed by another package past the estimate by their export receiver, at the builder heap (carrick#3745)', async () => {
    const valuesDir = temp('carrick-lister-values-');
    writeSchemaValuesProject(valuesDir, 200, 40);
    const run = await runLister(entry, valuesDir, ['--max-old-space-size=1630'], {}, ['fixture-schema-values']);
    assert.strictEqual(run.listed.status, 'success', run.stderr);
    const value = run.listed.surfaces[0].exports.find(e => e.export === 'Value0')!;
    assert.deepStrictEqual(
      value.receivers.map(r => r.receiver),
      ['export']
    );
  });

  it('reads no file outside its own folder and the package directory', async () => {
    const traceDir = temp('carrick-lister-trace-');
    const tracer = path.join(traceDir, 'trace.mjs');
    const out = path.join(traceDir, 'reads.json');
    // Every content read that succeeded: files read and directories listed.
    fs.writeFileSync(
      tracer,
      `import fs from 'node:fs';
import { syncBuiltinESMExports } from 'node:module';
const reads = [];
const record = (target) => { if (typeof target === 'string') reads.push(target); else if (target instanceof URL) reads.push(target.pathname); };
for (const name of ['readFileSync', 'readdirSync', 'openSync', 'opendirSync']) {
  const original = fs[name];
  fs[name] = function (target, ...rest) { const result = original.call(this, target, ...rest); record(target); return result; };
}
for (const name of ['readFile', 'readdir', 'open', 'opendir']) {
  const original = fs.promises[name];
  fs.promises[name] = async function (target, ...rest) { const result = await original.call(this, target, ...rest); record(target); return result; };
}
syncBuiltinESMExports();
process.on('exit', () => fs.writeFileSync(${JSON.stringify(out)}, JSON.stringify(reads)));
`
    );
    const run = await runLister(entry, pkgDir, ['--import', pathToFileURL(tracer).href]);
    assert.strictEqual(run.listed.status, 'success', run.stderr);
    const reads = JSON.parse(fs.readFileSync(out, 'utf8')) as string[];
    assert.ok(reads.some(read => read.endsWith(path.join('fixture-queue', 'index.d.ts'))), 'the trace saw no read');
    // Its own folder (the engine, its library files, the compiler it installs) and the package directory.
    const roots = [pkgDir, fs.realpathSync(pkgDir), extracted, fs.realpathSync(extracted)];
    const outside = reads
      .map(read => path.resolve(read))
      .filter(read => !roots.some(root => read === root || read.startsWith(root + path.sep)));
    assert.deepStrictEqual(outside, []);
  });
});
