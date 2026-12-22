/**
 * A type the capture prints through the node builder that names an interface
 * of a sibling workspace package, reached through the install's link, is
 * written as the path to the file that declares it, as TypeScript 6 writes it,
 * never as the package's own specifier.
 *
 * The stub holds no workspace package (it is never pinned), so a specifier
 * such as `import("@acme/shapes/lib")` leads nowhere: the alias decays and the
 * stored type reads `unknown`. The path brings the file into the emit. Under
 * Node16 or NodeNext an ES module's path needs its ending, or the emit loads
 * nothing and the reference is written `unknown`. An installed package keeps
 * its specifier and its pin; a workspace package whose types are a
 * declaration file keeps its specifier, which the self-check reports.
 */

import { describe, it, before, after } from 'node:test';
import * as assert from 'node:assert';
import * as fs from 'node:fs';
import * as os from 'node:os';
import * as path from 'node:path';
import six from 'typescript';
import ours from '../src/ts7/index.js';
import { captureStub } from '../src/capture/index.js';
import type { CaptureAnchorRequest, CaptureStubResult } from '../src/capture/api.js';

const walkFiles = (dir: string): string[] =>
  fs.readdirSync(dir, { withFileTypes: true }).flatMap((e) => (e.isDirectory() ? walkFiles(path.join(dir, e.name)) : [path.join(dir, e.name)]));

function write(root: string, rel: string, text: string): void {
  const file = path.join(root, rel);
  fs.mkdirSync(path.dirname(file), { recursive: true });
  fs.writeFileSync(file, text);
}

const HOOK = [
  'import type { SessionInput } from "@acme/shapes/lib";',
  'import type { Zeta } from "zeta-kit";',
  'import type { Stored } from "pnpmkit";',
  '',
  'export function body(): Pick<SessionInput, "owner" | "tags"> & { preview?: boolean } {',
  '  return { owner: "a", tags: [] };',
  '}',
  '',
  'export function zeta(): Pick<Zeta, "level"> & { extra?: boolean } {',
  '  return { level: 1 };',
  '}',
  '',
  'export const linked = body();',
  'export function stored(): Pick<Stored, "depth"> & { more?: boolean } {',
  '  return { depth: 1 };',
  '}',
  '',
  'export const installed = zeta();',
  'export const storedValue = stored();',
  '',
].join('\n');

const lineOf = (needle: string): number => {
  const index = HOOK.split('\n').findIndex((line) => line.includes(needle));
  assert.ok(index >= 0, `fixture line not found: ${needle}`);
  return index + 1;
};

const anchor = (alias: string, expression: string): CaptureAnchorRequest => ({
  kind: 'infer',
  alias,
  source_file: 'packages/app/src/hook.ts',
  anchor_origin: 'deterministic-infer',
  expression_text: expression,
  line_number: lineOf(`= ${expression};`),
});

// Plain TypeScript 6 prints the dangling package specifier on this fixture too (ruled 22 Dec,
// carrick#5803): it leaves at L9, so the fix and its test are the compiler layer's only.
const onLayer = (six as unknown) === (ours as unknown);

describe('a linked workspace package is printed as its declaring file', { skip: !onLayer && 'plain TypeScript 6 dangles here too; layer-only fix (carrick#5803, ruled 22 Dec)' }, () => {
  let outer: string;
  let scratch: string;
  let result: CaptureStubResult;
  let surface: string;

  before(() => {
    outer = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), 'carrick-linked-print-')));
    scratch = path.join(outer, 'repo');
    const shapes = path.join(scratch, 'packages/shapes');
    const app = path.join(scratch, 'packages/app');
    write(shapes, 'package.json', JSON.stringify({ name: '@acme/shapes', version: '1.0.0', main: 'dist/index.js', types: 'dist/index.d.ts' }));
    write(shapes, 'lib/session.ts', 'export interface SessionInput { owner: string; tags: string[]; note?: string }\n');
    write(shapes, 'lib/index.ts', 'export * from "./session.js";\n');

    write(app, 'tsconfig.json', JSON.stringify({
      compilerOptions: { target: 'ES2022', module: 'ESNext', moduleResolution: 'Bundler', strict: true, skipLibCheck: true, rootDir: 'src' },
      include: ['src'],
    }));
    write(app, 'package.json', JSON.stringify({ name: 'app', version: '0.0.0', dependencies: { '@acme/shapes': 'workspace:*', 'zeta-kit': '2.1.0', pnpmkit: '1.0.0' } }));
    fs.mkdirSync(path.join(app, 'node_modules/@acme'), { recursive: true });
    fs.symlinkSync(path.join('..', '..', '..', 'shapes'), path.join(app, 'node_modules/@acme/shapes'), 'dir');
    write(scratch, 'node_modules/zeta-kit/package.json', JSON.stringify({ name: 'zeta-kit', version: '2.1.0', types: 'index.d.ts' }));
    write(scratch, 'node_modules/zeta-kit/index.d.ts', 'export interface Zeta { level: number; label: string }\n');
    write(app, 'src/hook.ts', HOOK);

    // A pnpm-shaped install: the link leads into the store, which is under node_modules.
    write(scratch, 'node_modules/.pnpm/pnpmkit@1.0.0/node_modules/pnpmkit/package.json', JSON.stringify({ name: 'pnpmkit', version: '1.0.0', types: 'index.d.ts' }));
    write(scratch, 'node_modules/.pnpm/pnpmkit@1.0.0/node_modules/pnpmkit/index.d.ts', 'export interface Stored { depth: number; label: string }\n');
    fs.symlinkSync(path.join('.pnpm', 'pnpmkit@1.0.0', 'node_modules', 'pnpmkit'), path.join(scratch, 'node_modules/pnpmkit'), 'dir');

    result = captureStub({
      repoRoot: scratch,
      tsconfigPath: 'packages/app/tsconfig.json',
      serviceName: 'linked-print',
      outDir: path.join(outer, 'stub'),
      anchors: [anchor('A_linked', 'body()'), anchor('A_installed', 'zeta()'), anchor('A_stored', 'stored()')],
    });
    assert.ok(result.success, `capture failed: ${JSON.stringify(result.errors)}`);
    surface = fs.readFileSync(path.join(result.stub_dir, 'types/surface.d.ts'), 'utf8');
  });

  after(() => {
    fs.rmSync(outer, { recursive: true, force: true });
  });

  const aliasLine = (alias: string): string => {
    const line = surface.split('\n').find((l) => l.includes(`type ${alias} `) || l.includes(`${alias} =`));
    assert.ok(line, `${alias} not in the surface:\n${surface}`);
    return line;
  };

  it('writes the linked package as a file of the stub, not as its package specifier', () => {
    const line = aliasLine('A_linked');
    assert.match(line, /__outside__\//, line);
    assert.ok(!line.includes('@acme/shapes'), line);
  });

  it('leaves the alias with no dangling specifier and no decay', () => {
    const record = result.aliases.find((a) => a.alias === 'A_linked');
    assert.ok(record, 'A_linked has no record');
    assert.strictEqual(record.dangling_specifiers, undefined, JSON.stringify(record));
    assert.notStrictEqual(record.self_check, 'decayed_internal', JSON.stringify(record));
  });

  it('keeps an installed package by its own specifier and pins it', () => {
    assert.match(aliasLine('A_installed'), /import\("zeta-kit"\)/);
    assert.strictEqual(result.pinned_dependencies['zeta-kit'], '2.1.0');
  });

  it('keeps a package the install links into its own store by its specifier and pin', () => {
    assert.match(aliasLine('A_stored'), /import\("pnpmkit"\)/);
    assert.strictEqual(result.pinned_dependencies.pnpmkit, '1.0.0');
  });
});

const MODULE_INDEX = [
  'import type { SessionInput } from "@acme/shapes";',
  'import type { Built } from "@acme/built";',
  'export function body(): SessionInput | (Omit<SessionInput, "tags"> & { tags: NonNullable<SessionInput["tags"]> }) {',
  '  return { owner: "a", tags: [] };',
  '}',
  'export function built(): Pick<Built, "size"> & { more?: boolean } {',
  '  return { size: 1 };',
  '}',
  'export const linked = body();',
  'export const declared = built();',
  '',
].join('\n');

// TypeScript 6 writes this path too, so both compilers run it.
describe('a linked workspace package an ES module reads under NodeNext is written as a path with its ending', () => {
  let outer: string;
  let result: CaptureStubResult;
  let surface: string;

  before(() => {
    outer = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), 'carrick-linked-esm-')));
    const repo = path.join(outer, 'repo');
    write(repo, 'package.json', JSON.stringify({ name: 'root', private: true, workspaces: ['packages/*'] }));
    write(repo, 'tsconfig.json', JSON.stringify({
      compilerOptions: { target: 'ES2022', module: 'NodeNext', moduleResolution: 'NodeNext', strict: true, skipLibCheck: true, composite: true, declaration: true },
    }));
    // Types read from source through the project reference: `dist` is not built.
    write(repo, 'packages/shapes/package.json', JSON.stringify({ name: '@acme/shapes', version: '1.0.0', type: 'module', typings: 'dist/index.d.ts' }));
    write(repo, 'packages/shapes/tsconfig.json', JSON.stringify({ extends: '../../tsconfig.json', compilerOptions: { rootDir: 'lib', outDir: 'dist' }, include: ['lib/**/*'] }));
    write(repo, 'packages/shapes/lib/session.ts', 'export interface SessionInput { owner: string; tags?: string[]; note?: string }\n');
    write(repo, 'packages/shapes/lib/index.ts', 'export * from "./session.js";\n');
    // A workspace package whose types are a declaration file it ships.
    write(repo, 'packages/built/package.json', JSON.stringify({ name: '@acme/built', version: '1.0.0', type: 'module', types: 'dist/index.d.ts' }));
    write(repo, 'packages/built/dist/index.d.ts', 'export interface Built { size: number; label: string }\n');
    write(repo, 'packages/app/package.json', JSON.stringify({ name: '@acme/app', version: '1.0.0', type: 'module', dependencies: { '@acme/shapes': '1.0.0', '@acme/built': '1.0.0' } }));
    write(repo, 'packages/app/tsconfig.json', JSON.stringify({ extends: '../../tsconfig.json', compilerOptions: { rootDir: 'lib', outDir: 'dist' }, references: [{ path: '../shapes' }], include: ['lib/**/*'] }));
    write(repo, 'packages/app/lib/index.ts', MODULE_INDEX);
    fs.mkdirSync(path.join(repo, 'node_modules/@acme'), { recursive: true });
    fs.symlinkSync(path.join('..', '..', 'packages', 'shapes'), path.join(repo, 'node_modules/@acme/shapes'), 'dir');
    fs.symlinkSync(path.join('..', '..', 'packages', 'built'), path.join(repo, 'node_modules/@acme/built'), 'dir');
    const line = (needle: string) => MODULE_INDEX.split('\n').findIndex((l) => l.includes(needle)) + 1;
    const infer = (alias: string, expression: string): CaptureAnchorRequest => ({
      kind: 'infer',
      alias,
      source_file: 'packages/app/lib/index.ts',
      anchor_origin: 'deterministic-infer',
      expression_text: expression,
      line_number: line(`= ${expression};`),
    });
    result = captureStub({
      repoRoot: repo,
      tsconfigPath: 'packages/app/tsconfig.json',
      serviceName: 'linked-esm',
      outDir: path.join(outer, 'stub'),
      anchors: [infer('E_linked', 'body()'), infer('E_declared', 'built()')],
    });
    assert.ok(result.success, `capture failed: ${JSON.stringify(result.errors)}`);
    surface = fs.readFileSync(path.join(result.stub_dir, 'types/surface.d.ts'), 'utf8');
  });

  after(() => {
    fs.rmSync(outer, { recursive: true, force: true });
  });

  const aliasText = (alias: string): string => {
    const start = surface.indexOf(`type ${alias} =`);
    assert.ok(start >= 0, `${alias} not in the surface:\n${surface}`);
    const next = surface.indexOf('\nexport ', start + 1);
    return surface.slice(start, next < 0 ? undefined : next);
  };

  it('names the declaring file in the stub, with its ending, and never the package', () => {
    const text = aliasText('E_linked');
    assert.match(text, /import\("\.\/__outside__\/shapes\/lib\/session\.js"\)\.SessionInput/, text);
    assert.ok(!text.includes('@acme/shapes'), text);
    const tree = walkFiles(path.join(result.stub_dir, 'types')).map((f) => path.relative(result.stub_dir, f));
    assert.ok(tree.includes(path.join('types', '__outside__', 'shapes', 'lib', 'session.d.ts')), tree.join('\n'));
  });

  it('never writes a reference it printed as unknown', () => {
    const text = aliasText('E_linked');
    assert.ok(!/unknown/.test(text), text);
    const record = result.aliases.find((a) => a.alias === 'E_linked');
    assert.ok(record, 'E_linked has no record');
    assert.strictEqual(record.self_check, 'ok', JSON.stringify(record));
    assert.strictEqual(record.dangling_specifiers, undefined, JSON.stringify(record));
  });

  it('keeps the specifier of a workspace package whose types are a declaration file, so the self-check reports it', () => {
    const text = aliasText('E_declared');
    assert.ok(!/unknown/.test(text), text);
    assert.match(text, /import\("@acme\/built"\)\.Built/, text);
  });
});
