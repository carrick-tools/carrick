/**
 * How the compiler layer (`src/ts7`) makes one program from the one before it:
 * ts-morph's program and its language service share one, an edit tells the
 * compiler of that file alone, and a program another takes the place of lets
 * the compiler's copy go. The answers are held beside a program built whole.
 */

import { after, describe, it } from 'node:test';
import * as assert from 'node:assert';
import * as fs from 'node:fs';
import * as os from 'node:os';
import * as path from 'node:path';
import six from 'typescript';
import ours from '../src/ts7/index.js';
import { programsBuilt, snapshotsHeld } from '../src/ts7/program.js';
import { asked } from '../src/ts7/session.js';

type Compiler = typeof six;
const layer = ours as unknown as Compiler;

const homes: string[] = [];
after(() => {
  for (const home of homes) fs.rmSync(home, { recursive: true, force: true });
});
function tree(files: Record<string, unknown>): string {
  const root = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), 'ts7-program-')));
  homes.push(root);
  for (const [name, content] of Object.entries(files)) {
    fs.mkdirSync(path.dirname(path.join(root, name)), { recursive: true });
    fs.writeFileSync(path.join(root, name), typeof content === 'string' ? content : JSON.stringify(content));
  }
  return root;
}
const OPTIONS = { strict: true, target: 99, module: 99, moduleResolution: 100, types: [], skipLibCheck: true } as six.CompilerOptions;

type Resolve = (name: string, from: string) => string | undefined;
/** A project as ts-morph holds one: the two hosts have the same functions, and every file read is a root from then on. */
function project(ts: Compiler, files: Record<string, unknown>, { roots = ['a.ts'], resolve, linked, options = {} }: { roots?: string[]; resolve?: (root: string) => Resolve; linked?: (file: string) => string; options?: six.CompilerOptions } = {}) {
  const compilerOptions = { ...OPTIONS, ...options };
  const root = tree(files);
  const at = (name: string) => path.join(root, name);
  const own = ts.createCompilerHost(compilerOptions);
  const held = new Map<string, six.SourceFile>();
  const named = new Set(roots.map(at));
  const parse = (name: string, text: string) => {
    const file = ts.createSourceFile(name, text, 99, true);
    held.set(name, file);
    return file;
  };
  const getSourceFile = (name: string) => {
    const text = held.has(name) ? undefined : own.readFile(name);
    if (text !== undefined) parse(name, text);
    if (held.has(name)) named.add(name);
    return held.get(name);
  };
  const place = resolve?.(root);
  const shared = {
    fileExists: (name: string) => held.has(name) || own.fileExists(name),
    readFile: (name: string) => held.get(name)?.text ?? own.readFile(name),
    realpath: (name: string) => name,
    resolveModuleNames: (names: string[], from: string): (six.ResolvedModule | undefined)[] =>
      names.map((name) => {
        const placed = place?.(name, from);
        return placed ? { resolvedFileName: placed, ...(linked ? { originalPath: linked(placed), isExternalLibraryImport: true } : {}) } : ts.resolveModuleName(name, from, compilerOptions, { ...own, fileExists: shared.fileExists }).resolvedModule;
      }),
    ...(place ? { resolveTypeReferenceDirectives: (names: (string | six.FileReference)[], from: string) => names.map((each) => ({ primary: true, resolvedFileName: place(typeof each === 'string' ? each : each.fileName, from) })) } : {}),
  };
  const host = { ...own, ...shared, getSourceFile } as six.CompilerHost;
  let state = 0;
  const service = ts.createLanguageService(
    {
      ...shared,
      getProjectVersion: () => String(state),
      getCompilationSettings: () => compilerOptions,
      getScriptFileNames: () => [...named],
      getScriptVersion: () => String(state),
      getScriptSnapshot: (name: string) => ts.ScriptSnapshot.fromString(getSourceFile(name)?.text ?? ''),
      getCurrentDirectory: () => root,
      getDefaultLibFileName: () => own.getDefaultLibFileName(compilerOptions),
    } as unknown as six.LanguageServiceHost,
    // ts-morph's own registry gives the trees its project holds.
    ts === layer ? ({ acquireDocument: (name: string) => getSourceFile(name) } as unknown as six.DocumentRegistry) : undefined
  );
  let program: six.Program | undefined;
  let stale = true;
  return {
    at,
    service,
    host,
    /** Back to a tree the project had before, as ts-morph goes back after a trial edit. */
    back(file: six.SourceFile) {
      held.set(file.fileName, file);
      state += 1;
      stale = true;
    },
    /** A file the project has and the disk does not. */
    put(name: string, text: string) {
      parse(at(name), text);
      named.add(at(name));
    },
    edit(...edits: [string, (text: string) => string][]) {
      for (const [name, change] of edits) parse(at(name), change(getSourceFile(at(name))!.text));
      state += 1;
      stale = true;
    },
    program(): six.Program {
      if (stale) program = ts.createProgram([...named], compilerOptions, host, program);
      stale = false;
      return program!;
    },
  };
}
const typesIn = (ts: Compiler, program: six.Program, file: string): string[] => {
  const checker = program.getTypeChecker();
  return program
    .getSourceFile(file)!
    .statements.filter(ts.isVariableStatement)
    .flatMap((each) => each.declarationList.declarations.map((d) => `${d.name.getText()}: ${checker.typeToString(checker.getTypeAtLocation(d.name))}`));
};
const definitions = ({ service, at, program }: ReturnType<typeof project>, file: string, text: string) => {
  const source = program().getSourceFile(at(file))!;
  return service.getDefinitionAtPosition(at(file), source.text.lastIndexOf(text))?.map((found) => [path.basename(found.fileName), found.name, found.textSpan.start]);
};
/** What was built while `act` ran. */
const built = (act: () => void) => {
  const before = { ...programsBuilt };
  act();
  return { whole: programsBuilt.whole - before.whole, moved: programsBuilt.moved - before.moved };
};
const FILES = { 'a.ts': "import { b } from './b';\nexport const a = b;\n", 'b.ts': "import { c } from './c';\nexport const b = { c };\n", 'c.ts': 'export const c = 1 as number;\n' };

describe('the compiler layer and a service that is edited', () => {
  it('builds the files once for ts-morph and its language service, and moves both on with an edit', () => {
    const p = project(layer, FILES);
    const ask = () => {
      typesIn(layer, p.program(), p.at('a.ts'));
      definitions(p, 'a.ts', 'b;');
      typesIn(layer, p.program(), p.at('a.ts'));
    };
    assert.deepStrictEqual(built(ask), { whole: 1, moved: 1 });
    p.edit(['a.ts', (text) => `${text}export const more = [b];\n`]);
    assert.deepStrictEqual(built(ask), { whole: 0, moved: 2 });
    assert.deepStrictEqual(typesIn(layer, p.program(), p.at('a.ts')), ['a: { c: number; }', 'more: { c: number; }[]']);
    assert.deepStrictEqual(built(ask), { whole: 0, moved: 0 });
  });

  it('whichever of the two asks first', () => {
    const p = project(layer, FILES);
    assert.deepStrictEqual(built(() => void p.service.getProgram()), { whole: 1, moved: 0 });
    assert.deepStrictEqual(built(() => void p.program()), { whole: 0, moved: 1 });
    p.edit(['c.ts', () => 'export const c = "" as string;\n']);
    assert.deepStrictEqual(built(() => void p.service.getProgram()), { whole: 0, moved: 1 });
    assert.deepStrictEqual(built(() => void p.program()), { whole: 0, moved: 1 });
    assert.deepStrictEqual(typesIn(layer, p.program(), p.at('a.ts')), ['a: { c: string; }']);
  });

  it('gives each of the two a checker that the other\'s questions do not reach', () => {
    const FRESH = { 'a.ts': Array.from({ length: 9 }, (_, i) => `export const v${i} = { m${i}: ${i} };\n`).join('') };
    // A checker numbers its types as it makes them, so a number says what it was asked before.
    const numbers = [false, true].map((asksFirst) => {
      const p = project(layer, FRESH);
      if (asksFirst) typesIn(layer, p.service.getProgram()!, p.at('a.ts'));
      const last = p.program().getSourceFile(p.at('a.ts'))!.statements.filter(layer.isVariableStatement).at(-1)!;
      return (p.program().getTypeChecker().getTypeAtLocation(last.declarationList.declarations[0].name) as unknown as { id: number }).id;
    });
    assert.strictEqual(numbers[1], numbers[0]);
  });

  it('moves on over several files, and over an import that comes and goes', () => {
    const p = project(layer, FILES);
    p.program();
    const wrapped = (text: string) => text.replace(/= (.*);/, '= [$1];');
    p.edit(['a.ts', wrapped], ['b.ts', wrapped], ['c.ts', wrapped]);
    assert.deepStrictEqual(built(() => void p.program()), { whole: 0, moved: 1 });
    assert.deepStrictEqual(typesIn(layer, p.program(), p.at('a.ts')), ['a: { c: number[]; }[][]']);
    p.edit(['a.ts', (text) => `import { c } from './c';\n${text}export const own = c;\n`]);
    assert.deepStrictEqual(built(() => void p.program()), { whole: 0, moved: 1 });
    assert.deepStrictEqual(typesIn(layer, p.program(), p.at('a.ts')), ['a: { c: number[]; }[][]', 'own: number[]']);
    p.edit(['a.ts', () => 'export const a = 1 as number;\n']);
    assert.deepStrictEqual(built(() => void p.program()), { whole: 0, moved: 1 });
    assert.deepStrictEqual(typesIn(layer, p.program(), p.at('a.ts')), ['a: number']);
  });

  it('tells the compiler of many files at once', () => {
    const names = Array.from({ length: 120 }, (_, i) => `f${i}.ts`);
    const p = project(layer, { ...Object.fromEntries(names.map((name, i) => [name, `export const v${i} = ${i} as number;\n`])), 'a.ts': names.map((_, i) => `export { v${i} } from './f${i}';\n`).join('') });
    p.program();
    p.edit(...names.map((name): [string, (text: string) => string] => [name, (text) => text.replace('as number', 'as unknown as string')]));
    const before = asked.requests;
    assert.deepStrictEqual(built(() => void p.program()), { whole: 0, moved: 1 });
    assert.ok(asked.requests - before < names.length, `${asked.requests - before} requests for ${names.length} files`);
    assert.deepStrictEqual(names.map((name) => typesIn(layer, p.program(), p.at(name))[0]), names.map((_, i) => `v${i}: string`));
  });

  it('reads a file whose text starts with a byte order mark, with its places where TypeScript 6 has them', () => {
    const text = '\ufeffexport const c = [1 as number];\nexport const d = c;\n';
    const [expected, actual] = [six, layer].map((ts) => {
      const p = project(ts, FILES);
      p.edit(['c.ts', () => text]);
      const file = p.program().getSourceFile(p.at('c.ts'))!;
      const places = file.statements.map((each) => [each.pos, each.getStart(), each.end, file.getLineAndCharacterOfPosition(each.getStart())]);
      const parsed = ts.createSourceFile('c.ts', text, 99, true);
      return [typesIn(ts, p.program(), p.at('a.ts')), typesIn(ts, p.program(), p.at('c.ts')), places, parsed.statements.map((each) => [each.pos, each.getStart(), each.end]), parsed.text === text];
    });
    assert.deepStrictEqual(actual, expected);
  });

  it('asks ahead about the next part of a large file, and not all of it', () => {
    // How many types the checker had made when it was asked of another file says how much it was asked of this one.
    const [small, large] = [2000, 8000].map((count) => {
      const p = project(layer, { 'a.ts': Array.from({ length: count }, (_, i) => `export const v${i} = { m${i}: ${i} };\n`).join(''), 'b.ts': 'export const b = { last: 1 };\n' }, { roots: ['a.ts', 'b.ts'] });
      const checker = p.program().getTypeChecker();
      const nameIn = (file: string, at: number) => (p.program().getSourceFile(p.at(file))!.statements[at] as six.VariableStatement).declarationList.declarations[0].name;
      for (let i = 0; i < 20; i++) checker.getTypeAtLocation(nameIn('a.ts', i));
      return (checker.getTypeAtLocation(nameIn('b.ts', 0)) as unknown as { id: number }).id;
    });
    assert.strictEqual(large, small);
  });

  it('shares nothing between two hosts that place a name differently', () => {
    const files = { 'a.ts': "import { v } from 'dep';\nexport const a = v;\n", 'one.ts': 'export const v = 1 as number;\n', 'two.ts': 'export const v = "" as string;\n' };
    const p = project(layer, files, { resolve: (root) => () => path.join(root, 'one.ts') });
    const first = p.program();
    const host = { ...p.host, resolveModuleNames: (names: string[]) => names.map(() => ({ resolvedFileName: p.at('two.ts') })) } as six.CompilerHost;
    const other = layer.createProgram([p.at('a.ts')], OPTIONS, host);
    assert.deepStrictEqual([first, other].map((program) => typesIn(layer, program, p.at('a.ts'))), [['a: number'], ['a: string']]);
  });

  it('holds at most three snapshots after ten edits in one request', () => {
    const p = project(layer, FILES);
    const base = snapshotsHeld();
    for (let i = 0; i < 10; i++) {
      typesIn(layer, p.program(), p.at('a.ts'));
      definitions(p, 'a.ts', 'b;');
      p.edit(['a.ts', (text) => `${text}export const m${i} = b;\n`]);
    }
    assert.strictEqual(typesIn(layer, p.program(), p.at('a.ts')).length, 11);
    assert.ok(snapshotsHeld() - base <= 3, `${snapshotsHeld() - base} held`);
  });

  it('answers for a tree the project is back at after an edit, before a program is made of it', () => {
    const p = project(layer, FILES);
    const file = p.program().getSourceFile(p.at('a.ts'))!;
    const name = file.statements.filter(layer.isVariableStatement)[0].declarationList.declarations[0];
    const symbol = () => (name as unknown as { symbol: six.Symbol }).symbol;
    assert.strictEqual(symbol().name, 'a');
    p.edit(['a.ts', (text) => `export const before = 1;\n${text}`]);
    p.program();
    assert.throws(symbol);
    p.back(file);
    assert.strictEqual(symbol().name, 'a');
    assert.deepStrictEqual(typesIn(layer, p.program(), p.at('a.ts')), ['a: { c: number; }']);
  });

  it('answers a symbol asked of a program another took the place of, and nothing about the file as it was', () => {
    const p = project(layer, FILES);
    const first = p.program();
    const early = first.getTypeChecker().getSymbolAtLocation((first.getSourceFile(p.at('b.ts'))!.statements[1] as six.VariableStatement).declarationList.declarations[0].name)!;
    const edited = first.getTypeChecker().getSymbolAtLocation((first.getSourceFile(p.at('a.ts'))!.statements[1] as six.VariableStatement).declarationList.declarations[0].name)!;
    p.edit(['a.ts', (text) => `${text}export const more = 1;\n`]);
    const second = p.program();
    const c = second.getSourceFile(p.at('c.ts'))!;
    const name = (c.statements[0] as six.VariableStatement).declarationList.declarations[0].name;
    assert.strictEqual(first.getSourceFile(p.at('c.ts')), c);
    assert.strictEqual(first.getTypeChecker().getSymbolAtLocation(name)?.name, 'c');
    assert.strictEqual((name.parent as unknown as { symbol: six.Symbol }).symbol.name, 'c');
    assert.deepStrictEqual(first.getSemanticDiagnostics(), []);
    assert.strictEqual(early.declarations?.[0].getSourceFile(), second.getSourceFile(p.at('b.ts')));
    assert.throws(() => edited.declarations, /as it was before an edit/);
    assert.strictEqual(second.getTypeChecker().getSymbolAtLocation((early.declarations![0] as six.VariableDeclaration).name)?.name, 'b');
  });
});

describe('a program that moved on says what one built whole says', () => {
  const copy = (of: string) => ({ [`${of}/node_modules/twin/package.json`]: { name: 'twin', version: '1.0.0', types: './index.d.ts' }, [`${of}/node_modules/twin/index.d.ts`]: 'export declare class Twin { private own: 1; }\n' });
  const SHAPES: Record<string, { files: Record<string, unknown>; resolve?: (root: string) => Resolve; options?: six.CompilerOptions }> = {
    'two JavaScript files that do so, which are read only when the compiler asks': {
      files: { 'a.ts': "import { one } from './remote/one.js';\nimport { two } from './remote/two.js';\nexport const a = one;\nexport const b = two;\n", 'remote/one.js': "import { v } from 'dep';\nexport const one = v;\n", 'remote/two.js': "import { v } from 'dep';\nexport const two = { v };\n", 'd1.ts': 'export const v = 1 as number;\n', 'd2.ts': 'export const v = "" as string;\n' },
      resolve: (root) => (name, from) => (name === 'dep' ? path.join(root, from.endsWith('one.js') ? 'd1.ts' : 'd2.ts') : undefined),
      options: { allowJs: true },
    },
    'two files of one folder that mean different files by one name': {
      files: { 'a.ts': "import { one } from './remote/one';\nimport { two } from './remote/two';\nexport const a = one;\nexport const b = two;\n", 'remote/one.ts': "import { v } from 'dep';\nexport const one = v;\n", 'remote/two.ts': "import { v } from 'dep';\nexport const two = { v };\n", 'd1.ts': 'export const v = 1 as number;\n', 'd2.ts': 'export const v = "" as string;\n' },
      resolve: (root) => (name, from) => (name === 'dep' ? path.join(root, from.endsWith('one.ts') ? 'd1.ts' : 'd2.ts') : undefined),
    },
    'one copy of a package installed twice': {
      files: { 'a.ts': "import { x } from './one/x';\nimport { y } from './two/y';\nexport const a = [x, y];\nexport const b: typeof x = y;\n", 'one/x.ts': "import { Twin } from 'twin';\nexport const x = new Twin();\n", 'two/y.ts': "import { Twin } from 'twin';\nexport const y = new Twin();\n", ...copy('one'), ...copy('two') },
    },
    'a file with an error, and an import that leads nowhere': {
      files: { 'a.ts': "import { none } from './none';\nimport { b } from './b';\nexport const a: string = b;\nexport const n = none;\n", 'b.ts': 'export const b = 1 as number;\n' },
    },
  };
  for (const [name, { files, resolve, options }] of Object.entries(SHAPES)) {
    it(name, () => {
      const [expected, actual] = [six, layer].map((ts) => {
        const p = project(ts, files, { resolve, options });
        const root = p.at('');
        const say = (program: six.Program) => ({
          files: program.getSourceFiles().map((file) => file.fileName).filter((file) => file.startsWith(root)).map((file) => file.slice(root.length)).sort(),
          types: typesIn(ts, program, p.at('a.ts')),
          errors: program.getSemanticDiagnostics().map((d) => d.code),
        });
        const steps = [say(p.program())];
        for (const file of Object.keys(files).filter((each) => /^[^.]*\.ts$/.test(each) && !each.includes('node_modules'))) {
          const { whole, moved } = built(() => {
            p.edit([file, (text) => `${text}export const made_${path.basename(file, '.ts')} = 1 as number;\n`]);
            steps.push(say(p.program()));
          });
          if (ts === layer) assert.deepStrictEqual([whole, moved], [0, 1], `${file} moves the program on`);
        }
        return steps;
      });
      assert.deepStrictEqual(actual, expected);
    });
  }

  it('where an import comes, means another file than its neighbour\'s, brings types by reference, and goes', () => {
    const files = {
      'a.ts': "import { one } from './remote/one';\nimport { two } from './remote/two';\nexport const a = one;\nexport const b = two;\n",
      'remote/one.ts': "import { v } from 'dep';\nexport const one = v;\n",
      'remote/two.ts': 'export const two = 1 as number;\n',
      'new.ts': "/// <reference types=\"far\" />\nimport { far } from './other';\nexport const fresh = far as Far;\n",
      'other.ts': 'export const far: unknown = 1;\n',
      'kept/far.d.ts': 'interface Far { far: 1 }\n',
      'd1.ts': 'export const v = 1 as number;\n',
      'd2.ts': 'export const v = "" as string;\n',
    };
    const edits: [string, (text: string) => string, object][] = [
      ['remote/two.ts', () => "import { v } from 'dep';\nexport const two = { v };\n", { whole: 0, moved: 1 }],
      ['a.ts', (text) => `import { fresh } from './new';\n${text}export const c = fresh;\n`, { whole: 0, moved: 1 }],
      ['a.ts', (text) => text.replace('= one', '= [one]'), { whole: 0, moved: 1 }],
      ['a.ts', (text) => text.replace("import { fresh } from './new';\n", '').replace('= fresh', '= 1 as number'), { whole: 0, moved: 1 }],
      ['a.ts', (text) => `import { far } from './other';\n${text}export const d = far;\n`, { whole: 0, moved: 1 }],
    ];
    const [expected, actual] = [six, layer].map((ts) => {
      const p = project(ts, files, { resolve: (root) => (name, from) => (name === 'dep' ? path.join(root, from.endsWith('one.ts') ? 'd1.ts' : 'd2.ts') : name === 'far' ? path.join(root, 'kept/far.d.ts') : undefined) });
      const say = () => [...typesIn(ts, p.program(), p.at('a.ts')), ...p.program().getSemanticDiagnostics().map((d) => String(d.code))];
      return [say(), ...edits.map(([file, change, made]) => {
        p.edit([file, change]);
        const counts = built(() => void p.program());
        if (ts === layer) assert.deepStrictEqual(counts, made, String(change));
        return say();
      })];
    });
    assert.deepStrictEqual(actual, expected);
  });
});

describe('a definition', () => {
  it('of `{ body }` is the value the property is given', () => {
    const [expected, actual] = [six, layer].map((ts) => {
      const p = project(ts, { 'a.ts': 'const body = JSON.stringify({ a: 1 });\nexport const sent = { body };\nexport const named = { text: body };\n' });
      return [definitions(p, 'a.ts', 'body };\nexport const named'), definitions(p, 'a.ts', 'body };')].map((found) => found?.map(([file, , start]) => [file, start]));
    });
    assert.deepStrictEqual(actual, expected);
  });
});

describe('a printed type', () => {
  /** The type of `name` as the engine prints it, each module as the file that declares it (`print-type.ts`). */
  const asDeclared = (ts: Compiler, program: six.Program, file: string, name: string): string => {
    const checker = program.getTypeChecker();
    const at = (program.getSourceFile(file)!.statements.filter(ts.isVariableStatement).flatMap((each) => [...each.declarationList.declarations]) as six.VariableDeclaration[]).find((d) => d.name.getText() === name)!;
    const node = (checker as any).typeToTypeNode(checker.getTypeAtLocation(at.name), at, ts.NodeBuilderFlags.NoTruncation | ts.NodeBuilderFlags.IgnoreErrors, 0, { moduleResolverHost: false });
    return ts.createPrinter({ removeComments: true }).printNode(ts.EmitHint.Unspecified, node, at.getSourceFile()).replace(/\s+/g, ' ');
  };

  it('names the declaring file from a file the layer keeps apart', () => {
    const files = {
      'a.ts': "import { one } from './remote/one';\nimport { two } from './remote/two';\nexport const a = one;\nexport const b = two;\n",
      'remote/one.ts': "import { v } from 'dep';\nimport { make } from '../made/make';\nexport const one = { v, made: make() };\n",
      'remote/two.ts': "import { v } from 'dep';\nimport { make } from '../made/make';\nexport const two = { v, made: make(), all: [make()] };\n",
      'made/make.ts': "import type { Model } from './model';\nexport declare function make(): { one: Model; two: import('./model').Deep.Inner };\n",
      'd1.ts': 'export const v = 1 as number;\n',
      'd2.ts': 'export const v = "" as string;\n',
    };
    const [expected, actual] = [six, layer].map((ts) => {
      const p = project(ts, files, { resolve: (root) => (name, from) => (name === 'dep' ? path.join(root, from.endsWith('one.ts') ? 'd1.ts' : 'd2.ts') : undefined) });
      p.put('made/model.ts', 'export interface Model { id: string }\nexport namespace Deep { export interface Inner { on: boolean } }\n');
      return ['one', 'two'].map((name) => asDeclared(ts, p.program(), p.at(`remote/${name}.ts`), name).replaceAll(p.at(''), ''));
    });
    assert.ok(expected.every((text) => text.includes('made/model')), expected.join('\n'));
    assert.deepStrictEqual(actual, expected);
  });

  it('names the declaring file of an install the host says is linked from a folder no disk has', () => {
    const files = {
      'a.ts': "import { make } from 'maker';\nexport const a = make();\n",
      'store/maker/1.0.0/index.d.ts': "import type { Deep } from 'deep';\nexport declare function make(): { get deep(): Deep; set deep(given: Deep | string) };\n",
      'store/deep/1.0.0/dist/index.d.ts': 'export interface Deep { id: string }\n',
    };
    const [expected, actual] = [six, layer].map((ts) => {
      const p = project(ts, files, {
        resolve: (root) => (name) => (name === 'maker' || name === 'deep' ? path.join(root, `store/${name}/1.0.0/${name === 'deep' ? 'dist/' : ''}index.d.ts`) : undefined),
        linked: (file) => file.replace(/store\/(\w+)\/1\.0\.0/, 'virtual/node_modules/$1'),
      });
      return asDeclared(ts, p.program(), p.at('a.ts'), 'a').replaceAll(p.at(''), '');
    });
    assert.ok(expected.includes('import("/store/deep/1.0.0/dist/index")'), expected);
    assert.strictEqual(actual, expected);
  });

  it('names the declaring file of a package whose other copy of its declarations the program holds', () => {
    const inStore = 'node_modules/.store/deep@1/node_modules/deep';
    const files = {
      'a.ts': "import { make } from './maker';\nexport const a = make();\n",
      'maker.ts': "import type { Deep } from 'deep';\nexport declare function make(): { get deep(): Deep; set deep(given: Deep | string) };\n",
      [`${inStore}/package.json`]: { name: 'deep', version: '1.0.0', types: './dist/index.d.ts', exports: { '.': { import: { types: './dist/index.d.mts' } } } },
      [`${inStore}/dist/index.d.ts`]: 'export interface Deep { id: string }\n',
      [`${inStore}/dist/index.d.mts`]: 'export interface Deep { id: string }\n',
    };
    const [expected, actual] = [six, layer].map((ts) => {
      const p = project(ts, files, { resolve: (root) => (name) => (name === 'deep' ? path.join(root, `${inStore}/dist/index.d.mts`) : undefined) });
      return asDeclared(ts, p.program(), p.at('a.ts'), 'a').replaceAll(p.at(''), '');
    });
    assert.ok(expected.includes(`import("/${inStore}/dist/index")`), expected);
    assert.strictEqual(actual, expected);
  });

  const APART: Record<string, (branch: number) => string[]> = {
    'a literal': (branch) => [...Array.from({ length: 8 }, (_, i) => `m${i}: ${i % 2 ? 'string' : 'number'}`), `tag: "${branch}"`],
    "a member's type": (branch) => Array.from({ length: 10 }, (_, i) => `m${i}: ${i === branch ? 'boolean' : 'string'}`),
  };
  for (const [by, members] of Object.entries(APART)) {
    it(`that is a union of large objects told apart by ${by}, which hold unions of the same, is read in good time`, () => {
      const union = (depth: number): string =>
        Array.from({ length: 10 }, (_, branch) => `{ next: ${depth > 0 ? union(depth - 1) : 'Named'}; ${members(branch).join('; ')} }`).join(' | ');
      const root = tree({ 'a.ts': `export interface Named { id: string }\nexport const u = null! as ${union(2)};\n` });
      const program = layer.createProgram([path.join(root, 'a.ts')], OPTIONS);
      const checker = program.getTypeChecker() as any;
      const at = (program.getSourceFile(path.join(root, 'a.ts'))!.statements[1] as six.VariableStatement).declarationList.declarations[0];
      const node = checker.typeToTypeNode(checker.getTypeAtLocation(at.name), at, six.NodeBuilderFlags.NoTruncation) as six.Node;
      let name: any;
      const visit = (each: six.Node): void => {
        if (!name && layer.isIdentifier(each) && each.text === 'Named') name = each;
        layer.forEachChild(each, visit);
      };
      visit(node);
      const start = performance.now();
      assert.strictEqual(name.symbol?.name, 'Named');
      // Read beside every type at every depth, this takes over 20 s.
      assert.ok(performance.now() - start < 5000, `${Math.round(performance.now() - start)} ms`);
    });
  }
});
