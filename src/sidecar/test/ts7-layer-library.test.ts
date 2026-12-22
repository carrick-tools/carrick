/**
 * The library files (`lib.*.d.ts`) the compiler layer (`src/ts7`) reads: the
 * engine's own `lib/`, beside its `dist/`, whichever native compiler runs. A
 * row names a library declaration by its line, and the library store keys its
 * answers by the files' version, so TypeScript 7 and tsrs read one set, and
 * never the files each came with. The compiler reads them from disk itself
 * (`libraryLink`); a name in its own folder is an error, not another text.
 */

import { after, describe, it } from 'node:test';
import * as assert from 'node:assert';
import * as fs from 'node:fs';
import * as os from 'node:os';
import * as path from 'node:path';
import { fileURLToPath } from 'node:url';
import type six from 'typescript';
import ours from '../src/ts7/index.js';
import { programsBuilt } from '../src/ts7/program.js';
import { libraryFolder, libraryVersion, ownLibrary } from '../src/ts7/session.js';

type Compiler = typeof six;
const layer = ours as unknown as Compiler;

const SIDECAR = path.join(path.dirname(fileURLToPath(import.meta.url)), '..', '..');
const homes: string[] = [];
after(() => {
  for (const home of homes) fs.rmSync(home, { recursive: true, force: true });
});

const SOURCE = [
  'export const items = [1, 2, 3];',
  'export const fromAsync = Array.fromAsync([1, 2]);',
  'export const isError = Error.isError(new Error("x"));',
].join('\n');

/** A program of one file over `esnext`, whose library reaches the names only the native compiler files under other names. */
function program(text: string, before?: { made: six.Program; file: string }, target = layer.ScriptTarget.ESNext) {
  const root = before ? path.dirname(before.file) : fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), 'ts7-library-')));
  if (!before) homes.push(root);
  const file = path.join(root, 'a.ts');
  fs.writeFileSync(file, text);
  const options = { target, module: layer.ModuleKind.ESNext, strict: true, noEmit: true, types: [] } as six.CompilerOptions;
  const made = layer.createProgram([file], options, layer.createCompilerHost(options), before?.made);
  void made.getTypeChecker();
  return { made, file, source: made.getSourceFile(file)! };
}

/** The line (from 1) of the first line of `text` that starts with `start`. */
const lineOf = (text: string, start: string): number => text.split('\n').findIndex((line) => line.startsWith(start)) + 1;

/** The line the checker puts `Array`'s declaration in `lib.es5.d.ts` on. */
function arrayLine(made: six.Program, source: six.SourceFile): number {
  const checker = made.getTypeChecker();
  const items = (source.statements[0] as six.VariableStatement).declarationList.declarations[0];
  const declaration = checker
    .getTypeAtLocation(items.name)
    .getSymbol()!
    .declarations!.find((d) => d.getSourceFile().fileName.endsWith('/lib.es5.d.ts'))!;
  return declaration.getSourceFile().getLineAndCharacterOfPosition(declaration.getStart()).line + 1;
}

const typeOf = (made: six.Program, source: six.SourceFile, index: number): string => {
  const checker = made.getTypeChecker();
  return checker.typeToString(checker.getTypeAtLocation((source.statements[index] as six.VariableStatement).declarationList.declarations[0].name));
};

describe('the compiler layer reads the engine\'s own library files', () => {
  const own = fs.readFileSync(path.join(ownLibrary, 'lib.es5.d.ts'), 'utf8');
  const compilers = fs.readFileSync(path.join(libraryFolder, 'lib.es5.d.ts'), 'utf8');

  it('finds them in lib/ beside the engine\'s dist/, named 6.0.2, and states that version', () => {
    assert.strictEqual(fs.realpathSync(ownLibrary), fs.realpathSync(path.join(SIDECAR, 'lib')));
    assert.strictEqual(JSON.parse(fs.readFileSync(path.join(ownLibrary, 'package.json'), 'utf8')).version, '6.0.2');
    assert.strictEqual(libraryVersion, '6.0.2');
    assert.strictEqual(layer.version, '6.0.2');
  });

  it('they are not the files the compiler came with', () => {
    // Else nothing below could tell which set was read.
    assert.notStrictEqual(lineOf(own, 'interface Array<T> {'), lineOf(compilers, 'interface Array<T> {'));
  });

  it('the checker puts a library declaration on its line in the engine\'s file', () => {
    const { made, source } = program(SOURCE);
    assert.deepStrictEqual(made.getSemanticDiagnostics(source).map((d) => d.code), []);
    assert.strictEqual(arrayLine(made, source), lineOf(own, 'interface Array<T> {'));
  });

  it('a name TypeScript 6 files where the native compiler does not is still read (esnext.array, esnext.error)', () => {
    const { made, source } = program(SOURCE);
    assert.strictEqual(typeOf(made, source, 1), 'Promise<number[]>');
    assert.strictEqual(typeOf(made, source, 2), 'boolean');
  });

  it('the engine reads the same texts in this process (default-library.ts, a compiler host)', () => {
    assert.strictEqual(path.dirname(layer.getDefaultLibFilePath({})), ownLibrary);
    const host = layer.createCompilerHost({});
    assert.strictEqual(host.readFile('/node_modules/typescript/lib/lib.es5.d.ts'), own);
    assert.strictEqual(host.fileExists('/node_modules/typescript/lib/lib.es2026.array.d.ts'), true);
  });

  it('the program after an edit reads the same files', () => {
    const first = program(SOURCE);
    const next = program(`${SOURCE}\nexport const more = items.length;`, first);
    assert.deepStrictEqual(next.made.getSemanticDiagnostics(next.source).map((d) => d.code), []);
    assert.strictEqual(arrayLine(next.made, next.source), lineOf(own, 'interface Array<T> {'));
  });

  it('an edit that reaches a library file the program did not have reads it from the engine\'s folder too', () => {
    const root = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), 'ts7-library-edit-')));
    homes.push(root);
    const file = path.join(root, 'a.ts');
    const options = { target: layer.ScriptTarget.ES2022, module: layer.ModuleKind.ESNext, strict: true, noEmit: true, types: [] } as six.CompilerOptions;
    // One host whose file the edit changes, as ts-morph's project is.
    let text = 'export const items = [1, 2, 3];';
    const disk = layer.createCompilerHost(options);
    const held = new Map<string, six.SourceFile>();
    // The layer names a file with forward slashes on Windows too.
    const isFile = (name: string) => path.resolve(name) === file;
    const host = {
      ...disk,
      readFile: (name: string) => (isFile(name) ? text : disk.readFile(name)),
      fileExists: (name: string) => isFile(name) || disk.fileExists(name),
      getSourceFile: (name: string, target: any) => {
        if (!isFile(name)) return disk.getSourceFile(name, target);
        if (held.get(name)?.text !== text) held.set(name, layer.createSourceFile(name, text, target, true));
        return held.get(name);
      },
    } as six.CompilerHost;
    const first = layer.createProgram([file], options, host);
    void first.getTypeChecker();
    const { whole, moved } = programsBuilt;
    text = `/// <reference lib="esnext.array" />\n${SOURCE}`;
    const next = layer.createProgram([file], options, host, first);
    const source = next.getSourceFile(file)!;
    // The compiler was told of the edit, and built no program anew.
    assert.deepStrictEqual({ whole: programsBuilt.whole - whole, moved: programsBuilt.moved - moved }, { whole: 0, moved: 1 });
    assert.strictEqual(typeOf(next, source, 1), 'Promise<number[]>');
    assert.strictEqual(arrayLine(next, source), lineOf(own, 'interface Array<T> {'));
  });
});
