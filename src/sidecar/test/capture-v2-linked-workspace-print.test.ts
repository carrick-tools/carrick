/**
 * A type the capture prints through the node builder that names an interface
 * of a sibling workspace package, reached through the install's link, is
 * written as the file that declares it, never as the package's own specifier.
 *
 * The stub holds no workspace package (it is never pinned), so a specifier
 * such as `import("@acme/shapes/lib")` leads nowhere: the alias decays and the
 * stored type reads `unknown`. An installed package keeps its specifier and
 * its pin.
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
