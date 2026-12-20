import { describe, it } from 'node:test';
import assert from 'node:assert/strict';
import * as fs from 'node:fs';
import * as os from 'node:os';
import * as path from 'node:path';
import { fileURLToPath } from 'node:url';
import { loaderErrors, nativeErrors, nativeTsc, scratch, writeShadow, type Shadow } from './held-shadow-support.js';

const here = path.dirname(fileURLToPath(import.meta.url));
// Where the files really are: a test layout links `test/`, and the program names real paths.
const FIXTURE = fs.realpathSync(path.resolve(here, '..', '..', 'test', 'fixtures', 'held-node'));

describe('write_shadow (held compiler program)', () => {
  it('(a) vendors a node_modules file and never counts it as own', () => {
    const out = scratch('held-shadow-a-');
    const shadow = writeShadow(FIXTURE, out);
    assert.deepEqual(shadow.own_files, ['src/express-orders.ts', 'src/helper.ts', 'src/lambda.ts', 'src/libuse.ts', 'src/orders.ts', 'src/shared-send.ts']);
    assert.ok(shadow.vendored > 0);
    assert.ok(fs.existsSync(path.join(out, 'w', 'src', 'orders.ts')));
    assert.ok(!fs.existsSync(path.join(out, 'w', 'node_modules')));
    const vendoredHono = path.join(out, 'v', FIXTURE, 'node_modules', 'hono', 'index.d.ts');
    assert.ok(fs.existsSync(vendoredHono), vendoredHono);
    assert.deepEqual(shadow.path_conflicts, []);
    assert.ok(shadow.bare_specifiers.includes('hono'));
  });

  it('(b) names @types/node in files when the repo sets no types', () => {
    const out = scratch('held-shadow-b-');
    const shadow = writeShadow(FIXTURE, out);
    const config = JSON.parse(fs.readFileSync(shadow.tsconfig, 'utf8')) as { files: string[]; compilerOptions: { lib: string[] } };
    assert.ok(config.files.some((f) => f.endsWith(path.join('@types', 'node', 'index.d.ts'))), config.files.join('\n'));
    // The default library files are named, so DOM and es2022 members still resolve.
    assert.ok(config.compilerOptions.lib.includes('dom'));
    assert.ok(config.compilerOptions.lib.every((n) => !n.endsWith('.full')));
  });

  it('(c) the native compiler reports the loader program\'s own-file errors, none extra', () => {
    const out = scratch('held-shadow-c-');
    const shadow = writeShadow(FIXTURE, out);
    const expected = loaderErrors(FIXTURE);
    assert.deepEqual(expected, ['src/orders.ts:8:TS2322', 'src/orders.ts:9:TS2322'], 'the fixture\'s two deliberate errors');
    assert.deepEqual(nativeErrors(shadow.tsconfig, path.join(out, 'w')), expected);
  });

  it('(d) carries none of the options the native compiler refuses', () => {
    const repo = scratch('held-shadow-d-repo-');
    fs.mkdirSync(path.join(repo, 'src'));
    fs.writeFileSync(
      path.join(repo, 'tsconfig.json'),
      JSON.stringify({
        compilerOptions: { baseUrl: '.', moduleResolution: 'node', module: 'commonjs', target: 'es5', esModuleInterop: false, lib: ['es2015'], strict: true, noEmit: true },
        include: ['src'],
      })
    );
    fs.writeFileSync(path.join(repo, 'src', 'a.ts'), "import type { B } from 'withlib';\nexport const a: number = 1;\nexport type C = B;\n");
    const pkg = path.join(repo, 'node_modules', 'withlib');
    fs.mkdirSync(pkg, { recursive: true });
    fs.writeFileSync(path.join(pkg, 'package.json'), JSON.stringify({ name: 'withlib', types: 'index.d.ts' }));
    const declared = '/// <reference lib="es2016" />\nexport type B = string;\n';
    fs.writeFileSync(path.join(pkg, 'index.d.ts'), declared);
    const out = scratch('held-shadow-d-out-');
    const shadow = writeShadow(repo, out);
    const options = (JSON.parse(fs.readFileSync(shadow.tsconfig, 'utf8')) as { compilerOptions: Record<string, unknown> }).compilerOptions;
    assert.equal('baseUrl' in options, false);
    assert.equal('esModuleInterop' in options, false);
    assert.equal(options.moduleResolution, 'bundler');
    assert.notEqual(String(options.target).toLowerCase(), 'es5');
    // `es2015` is a file of references: its parts are named instead, so a newer compiler's wider `es2015`
    // (or `esnext`) cannot bring in declarations TypeScript 6 never loaded.
    const lib = options.lib as string[];
    assert.equal(lib.includes('es2015'), false, lib.join());
    assert.ok(lib.includes('es2015.core') && lib.includes('es5'), lib.join());
    // A vendored `/// <reference lib>` is blanked to the same length: the newer compiler's `es2016` may hold more.
    const copy = fs.readFileSync(path.join(out, 'v', fs.realpathSync(pkg), 'index.d.ts'), 'utf8');
    assert.equal(copy.includes('reference lib'), false, copy);
    assert.equal(copy.length, declared.length);
    assert.deepEqual(nativeErrors(shadow.tsconfig, path.join(out, 'w')), []);
  });

  it('(e) keeps a vendored import of an ambient module, and the repo\'s `types` names, checkable', () => {
    // `@types/node` declares `node:events` as an ambient module: TypeScript 6 resolves the name to no
    // file. A vendored package importing it must still read the declared type, not `any` (#5435).
    const repo = scratch('held-shadow-e-repo-');
    const write = (rel: string, text: string): void => {
      fs.mkdirSync(path.dirname(path.join(repo, rel)), { recursive: true });
      fs.writeFileSync(path.join(repo, rel), text);
    };
    write('tsconfig.json', JSON.stringify({ compilerOptions: { module: 'NodeNext', moduleResolution: 'NodeNext', target: 'ES2022', strict: true, noEmit: true, skipLibCheck: true, types: ['node'] }, include: ['src'] }));
    write('node_modules/@types/node/package.json', JSON.stringify({ name: '@types/node', version: '0.0.0', types: 'index.d.ts' }));
    write('node_modules/@types/node/index.d.ts', 'declare module "node:events" { export class EventEmitter { count: string; } }\n');
    write('node_modules/emitting/package.json', JSON.stringify({ name: 'emitting', version: '0.0.0', types: 'index.d.ts' }));
    write('node_modules/emitting/index.d.ts', 'import { EventEmitter } from "node:events";\nexport declare function make(): EventEmitter;\n');
    write('src/a.ts', 'import { make } from "emitting";\nexport const n: number = make().count;\n');
    const out = scratch('held-shadow-e-out-');
    const shadow = writeShadow(repo, out);
    const vendored = fs.readFileSync(path.join(out, 'v', repo, 'node_modules', 'emitting', 'index.d.ts'), 'utf8');
    assert.match(vendored, /from "node:events"/);
    assert.equal(shadow.unresolved, 0);
    const expected = loaderErrors(repo);
    assert.deepEqual(expected, ['src/a.ts:2:TS2322'], 'the string member read as a number');
    // nativeErrors also fails on a config-level error such as TS2688 for an unfindable `types` name.
    assert.deepEqual(nativeErrors(shadow.tsconfig, path.join(out, 'w')), expected);
  });

  it('(f) answers the same files from two working directories', () => {
    // One neutral directory, and the sidecar's own, which has real `@types` above it.
    const first = writeShadow(FIXTURE, scratch('held-shadow-f1-'), os.tmpdir());
    const second = writeShadow(FIXTURE, scratch('held-shadow-f2-'), process.cwd());
    const filesOf = (s: Shadow): string[] => {
      const out = path.dirname(path.dirname(s.tsconfig));
      return (JSON.parse(fs.readFileSync(s.tsconfig, 'utf8')) as { files: string[] }).files.map((f) => path.relative(out, f)).sort();
    };
    assert.equal(filesOf(first).length > 3, true);
    assert.deepEqual(first.own_files, second.own_files);
    assert.equal(first.vendored, second.vendored);
    assert.deepEqual(filesOf(first), filesOf(second));
  });

  it('reports the native compiler path, or null where it is not installed', () => {
    const shadow = writeShadow(FIXTURE, scratch('held-shadow-g-'));
    assert.equal(shadow.native_tsc, nativeTsc());
  });
});
