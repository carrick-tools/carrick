/**
 * What the compiler layer (`src/ts7`) does for the capture: the declaration emit of a program, the
 * errors its options raise, the names it prints, what it reads through the file system, and how
 * long it keeps the compiler's copy of a program.
 *
 * Each test states what the layer answers; where TypeScript 6 is the reference its answer is the
 * one asserted, and the test names it.
 */

import { after, describe, it, mock } from 'node:test';
import * as assert from 'node:assert';
import fs from 'node:fs';
import * as os from 'node:os';
import * as path from 'node:path';
import { setFlagsFromString } from 'node:v8';
import { runInNewContext } from 'node:vm';
import ours from '../src/ts7/index.js';
import { channelOf } from '../src/answer-watch.js';
import { answerThroughStops } from '../src/compiler-process.js';
import { snapshotsHeld } from '../src/ts7/program.js';
import { compiler } from '../src/ts7/session.js';
import { NotAnswered } from '../src/ts7/syntax.js';

const ts = ours as any;
const homes: string[] = [];
after(() => {
  for (const home of homes) fs.rmSync(home, { recursive: true, force: true });
});
function tree(files: Record<string, string>): string {
  const root = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), 'ts7-capture-')));
  homes.push(root);
  for (const [name, text] of Object.entries(files)) {
    fs.mkdirSync(path.dirname(path.join(root, name)), { recursive: true });
    fs.writeFileSync(path.join(root, name), text);
  }
  return root;
}
const options = (root: string, more: object = {}) => ({
  target: ts.ScriptTarget.ES2020,
  module: ts.ModuleKind.CommonJS,
  moduleResolution: ts.ModuleResolutionKind.Node10,
  strict: true,
  skipLibCheck: true,
  declaration: true,
  emitDeclarationOnly: true,
  outDir: path.join(root, 'out'),
  rootDir: root,
  types: [],
  ...more,
});

/** An ambient module whose `export =` hides the type a file's inferred declaration needs: that file's declaration cannot be written. */
const FILES = {
  'stubs.d.ts': 'declare module "fastify" {\n  interface FastifyInstance { get(path: string): this }\n  function fastify(): FastifyInstance;\n  export = fastify;\n}\n',
  'routes.ts': 'import fastify from "fastify";\nconst app = fastify();\nexport default app;\n',
  'events.ts': 'export interface Placed { id: string }\n',
};

describe('declaration emit of a program', () => {
  it('writes no file whose declaration has an error, says so, and writes every other file', () => {
    const root = tree({ ...FILES, 'tsconfig.json': '{}' });
    const names = ['stubs.d.ts', 'routes.ts', 'events.ts'].map((name) => path.join(root, name));
    const program = ts.createProgram(names, options(root, { esModuleInterop: true }));
    const written: string[] = [];
    const write = (name: string) => void written.push(path.relative(root, name));

    const bad = program.emit(program.getSourceFile(names[1]), write, undefined, true);
    assert.strictEqual(bad.emitSkipped, true);
    assert.deepStrictEqual(written, [], 'a file whose declaration cannot be written is not written');
    assert.ok(bad.diagnostics.some((d: any) => d.category === ts.DiagnosticCategory.Error && /cannot be named/.test(ts.flattenDiagnosticMessageText(d.messageText, '\n'))), JSON.stringify(bad.diagnostics.map((d: any) => d.messageText)));

    const good = program.emit(program.getSourceFile(names[2]), write, undefined, true);
    assert.strictEqual(good.emitSkipped, false);
    assert.deepStrictEqual(written, [path.join('out', 'events.d.ts')]);
  });
});

describe('options TypeScript 6 only deprecates', () => {
  const program = (more: object) => {
    const root = tree({ 'a.ts': 'export const a = 1;\n' });
    return ts.createProgram([path.join(root, 'a.ts')], options(root, more));
  };
  const all = (p: any) => [...p.getOptionsDiagnostics(), ...p.getGlobalDiagnostics(), ...p.getSyntacticDiagnostics()];

  it('raise no error under ignoreDeprecations 6.0, so noEmitOnError has nothing to stop on', () => {
    const p = program({ noEmitOnError: true, esModuleInterop: false, allowSyntheticDefaultImports: false, alwaysStrict: false, ignoreDeprecations: '6.0' });
    assert.deepStrictEqual(all(p).map((d: any) => d.messageText), []);
  });
  it('are an error where the program does not say it knows them', () => {
    const p = program({ esModuleInterop: false });
    assert.ok(all(p).some((d: any) => d.code === 5108), JSON.stringify(all(p).map((d: any) => d.messageText)));
  });
  it('keep every other option error, with ignoreDeprecations or not', () => {
    const p = program({ ignoreDeprecations: '6.0', moduleResolution: ts.ModuleResolutionKind.Classic });
    assert.ok(all(p).some((d: any) => d.code === 5108), JSON.stringify(all(p).map((d: any) => d.messageText)));
  });
});

describe('a name made by the engine for the compiler to print', () => {
  const { factory } = ts;
  const text = (node: any) => ts.createPrinter().printNode(ts.EmitHint.Unspecified, node, ts.createSourceFile('/x/a.ts', '', 99));

  it('is printed when its right-hand name is given as text, as TypeScript 6 takes it', () => {
    const name = factory.createQualifiedName(factory.createIdentifier('Color'), 'Red');
    assert.strictEqual(text(name), 'Color.Red');
    const imported = factory.createImportTypeNode(factory.createLiteralTypeNode(factory.createStringLiteral('kit')), undefined, name, undefined, false);
    assert.strictEqual(text(imported), 'import("kit").Color.Red');
  });
  it('throws here, and never reaches the compiler, when a name is not a node', () => {
    const bad = factory.createTypeReferenceNode('Plain');
    assert.throws(() => text(bad), (error: unknown) => error instanceof NotAnswered && /holds string/.test(String((error as Error).message)));
    // The process is still answering: the compiler was never asked.
    assert.strictEqual(text(factory.createKeywordTypeNode(ts.SyntaxKind.StringKeyword)), 'string');
  });
});

describe('what a program reads', () => {
  it('goes through the file system object a caller can patch', () => {
    const root = tree({ 'a.ts': 'export const a = 1;\n' });
    const file = path.join(root, 'a.ts');
    const read = mock.method(fs, 'readFileSync');
    try {
      ts.createProgram([file], options(root)).getSourceFile(file);
      assert.ok(read.mock.calls.filter((call) => String(call.arguments[0]) === file).length >= 1, 'the file was read through fs');
    } finally {
      read.mock.restore();
    }
  });
});

describe("the compiler's copy of a program", () => {
  const gc = (): void => {
    setFlagsFromString('--expose-gc');
    runInNewContext('gc')();
  };
  const build = (root: string, before?: any) => ts.createProgram([path.join(root, 'a.ts')], options(root), undefined, before);

  it('is kept while the program that takes its place is built, for the engine still asks the old one', () => {
    const root = tree({ 'a.ts': 'export const a = 1;\n' });
    const first = build(root);
    build(root, first);
    assert.doesNotThrow(() => first.getSemanticDiagnostics());
  });
  const settle = async (until: (held: number) => boolean) => {
    for (let i = 0; i < 40 && !until(snapshotsHeld()); i++) {
      await new Promise((resolve) => setTimeout(resolve, 20));
      gc();
    }
  };
  it('is let go when nothing holds the program', async () => {
    const root = tree({ 'a.ts': 'export const a = 1;\n' });
    // What earlier tests left is collected first, so that the count starts from what is held for good.
    let previous = -1;
    while (previous !== snapshotsHeld()) {
      previous = snapshotsHeld();
      await settle(() => false);
    }
    const base = snapshotsHeld();
    (() => {
      let program = build(root);
      for (let i = 0; i < 9; i++) program = build(root, program);
    })();
    assert.strictEqual(snapshotsHeld() - base, 10, 'ten programs, ten snapshots while they can be reached');
    await settle((held) => held <= base);
    assert.strictEqual(snapshotsHeld() - base, 0);
  });
  it('and ends nothing when the compiler that held it is gone', async () => {
    const root = tree({ 'a.ts': 'export const a = 1;\n' });
    const base = snapshotsHeld();
    (() => {
      for (let i = 0; i < 3; i++) build(root);
    })();
    // The process dies. The API's own `close` would let go of every snapshot first.
    (channelOf(compiler()) as unknown as { close(): void }).close();
    const files = answerThroughStops({ answer: () => build(root).getSourceFiles().length, rebuild: () => {}, failed: () => 0, log: () => {} });
    assert.ok(files > 0, 'the next compiler answers');
    // An error in the clean-up is no request's: it would end this process, and the test with it.
    await settle((held) => held <= base);
    assert.ok(snapshotsHeld() <= base + 1);
  });
});
