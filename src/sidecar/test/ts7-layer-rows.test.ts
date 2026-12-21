/**
 * What a position row reads of a place, asked of the compiler layer
 * (`src/ts7`) beside TypeScript 6 on the same files: the name, where it is
 * declared, whether its module publishes it, and its type's text. Each shape
 * here is one TypeScript 7 reads another way.
 *
 * In the layer's own runs `typescript` is the layer, so the comparisons say
 * something only in the runs where it is TypeScript 6.
 */

import { after, describe, it } from 'node:test';
import * as assert from 'node:assert';
import * as fs from 'node:fs';
import * as os from 'node:os';
import * as path from 'node:path';
import six from 'typescript';
import ours from '../src/ts7/index.js';
import { onCompilerLayer } from './helpers.js';

type Compiler = typeof six;
const layer = ours as unknown as Compiler;

const homes: string[] = [];
after(() => {
  for (const home of homes) fs.rmSync(home, { recursive: true, force: true });
});
function folder(files: Record<string, string>, under = ''): string {
  const top = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), 'ts7-rows-')));
  homes.push(top);
  const home = path.join(top, under);
  for (const [name, text] of Object.entries(files)) {
    fs.mkdirSync(path.dirname(path.join(home, name)), { recursive: true });
    fs.writeFileSync(path.join(home, name), text);
  }
  return home;
}

const OPTIONS = { strict: true, allowJs: true, target: 99, module: 99, moduleResolution: 100, types: [], skipLibCheck: true, stableTypeOrdering: true, lib: ['lib.es2022.d.ts'] };
function open(ts: Compiler, home: string, options: object = {}) {
  const roots = fs.readdirSync(home).filter((name) => /\.[cm]?[jt]sx?$/.test(name)).map((name) => path.join(home, name));
  const program = ts.createProgram(roots, { ...OPTIONS, ...options } as six.CompilerOptions);
  return { ts, home, program, checker: program.getTypeChecker() };
}
type Opened = ReturnType<typeof open>;

/** Each name of a file, and how often it was met before. */
function names({ ts, home, program }: Opened, file: string): [string, six.Identifier][] {
  const source = program.getSourceFile(path.join(home, file))!;
  const found: [string, six.Identifier][] = [];
  const visit = (node: six.Node): void => {
    if (ts.isIdentifier(node)) {
      const around = node.parent.getText(source).replace(/\s+/g, ' ').slice(0, 40);
      found.push([`${node.text} at ${source.getLineAndCharacterOfPosition(node.getStart(source)).line + 1}:${node.getStart(source)} in ${around}`, node]);
    }
    ts.forEachChild(node, visit);
  };
  visit(source);
  return found;
}
/** A symbol as a row names it: what it stands for, the file and line it is declared at first, and whether it is its module's own export. */
function named({ ts, home, checker }: Opened, given: six.Symbol | undefined): string {
  if (!given) return 'no name';
  const reached = given.flags & ts.SymbolFlags.Alias ? checker.getAliasedSymbol(given) : given;
  const symbol = reached.declarations?.length ? reached : given;
  const [declaration] = symbol.declarations ?? [];
  if (!declaration) return symbol.name;
  const source = declaration.getSourceFile();
  const { line } = source.getLineAndCharacterOfPosition(declaration.getStart(source));
  const module = checker.getSymbolAtLocation(source);
  const published = module && checker.getExportsOfModule(module).some((each) => (each.flags & ts.SymbolFlags.Alias ? checker.getAliasedSymbol(each) : each) === symbol);
  const place = `${path.relative(home, source.fileName)}:${line + 1}`;
  return `${declaration.kind === ts.SyntaxKind.SourceFile && symbol.name.startsWith('"') ? 'the module' : symbol.name} of ${place}, ${module ? `published ${published}` : 'no module'}`;
}
const namesIn = (opened: Opened, file: string) => names(opened, file).map(([place, node]) => [place, named(opened, opened.checker.getSymbolAtLocation(node))]);
const typesIn = (opened: Opened, file: string) =>
  names(opened, file).map(([place, node]) => [place, opened.checker.typeToString(opened.checker.getTypeAtLocation(node)).replaceAll(opened.home, '')]);

/** Both read the same, and what TypeScript 6 reads holds each of `holds`, so that two empty answers do not pass. */
function same(files: Record<string, string>, read: (opened: Opened) => unknown[], holds: string[], options: object = {}): void {
  const home = folder(files);
  const expected = read(open(six, home, options));
  for (const part of holds) assert.ok(JSON.stringify(expected).includes(part), `${part} is not in ${JSON.stringify(expected, null, 1)}`);
  assert.deepStrictEqual(read(open(layer, home, options)), expected);
}

describe('the compiler layer names what a row names', () => {
  it("a namespace in a type's heritage has the namespace's type", () => {
    const files = {
      'ns.ts': 'export interface Base { id: string }\nexport class Real { a = 1 }\nexport namespace Deep { export interface In { x: 1 } export class Cls {} }\n',
      'main.ts': `import * as NS from './ns';
import { Deep } from './ns';
import type * as Types from './ns';
namespace Own { export interface I { y: 2 } export const v = 1 }
interface A extends NS.Base {}
interface B extends NS.Deep.In, Own.I {}
class C implements NS.Base, Types.Base { id = '' }
class D extends NS.Deep.Cls implements Deep.In { x = 1 as const }
class E extends NS.Real {}
`,
    };
    same(files, (opened) => [...typesIn(opened, 'main.ts'), ...namesIn(opened, 'main.ts')], ['typeof Deep', 'typeof import(\\"/ns\\")', 'typeof Own']);
  });

  it('a name read through an index signature has it as its symbol only where the type declares it', () => {
    const files = {
      'main.ts': `interface Own { [k: string]: number }
interface Again extends Own { [k: string]: number; own: 1 }
interface Inherits extends Own { own: 1 }
interface Generic<T> { [k: string]: T }
interface Fluent { [k: string]: Fluent | number; me(): this }
interface Named { __index: string }
class Bag { [k: string]: unknown; known = 1; read() { return this.other } }
type Wrap<T> = { [k: string]: T };
declare const own: Own, again: Again, inherits: Inherits, generic: Generic<1>, fluent: Fluent, bag: Bag, wrap: Wrap<1>, both: Own & { z: 1 };
declare const literal: { [k: string]: { [j: string]: 2 } }, named: Named, maybe: Own | undefined, either: Own | Again, spread: { a: 1 };
own.a; own['a']; again.a; again.own; inherits.a; inherits.own; generic.a; fluent.a; bag.a; bag.known; wrap.a; both.a; both.z;
literal.a; literal.a.b; literal.a?.b; named.__index; maybe?.a; maybe!.a; either.a; own.a = 1; ({ ...own }).a;
export function read<T extends Own>(given: T) { return given.a }
`,
      'jsx.d.ts': 'declare namespace JSX { interface Element { el: 1 } interface IntrinsicElements { [tag: string]: { id?: string }; known: { on: 1 } } }\n',
      'view.tsx': 'export const view = <div id="a"><known on={1} /></div>;\n',
    };
    same(files, (opened) => [...namesIn(opened, 'main.ts'), ...namesIn(opened, 'view.tsx')], ['"__index of main.ts:1', '"__index of jsx.d.ts:1', '"no name"'], { jsx: 1 });
  });

  const NAMES = {
    'list.js': `const one = () => 1;
function two(given) { return given }
const { three } = require('./object');
module.exports = { one, two, three };
`,
    'object.js': 'const three = 3;\nconst size = three + 1;\nmodule.exports = { three, size: size, five() {} };\n',
    'whole.js': 'class Kept { run() {} }\n\nmodule.exports = Kept;\n',
    'chained.js': 'const held = 1;\nexports.before = 2;\n\nmodule.exports.after = held;\nmodule.exports.after;\n',
    'nested.js': 'const both = 1;\nlet other;\nother = module.exports = { both };\n',
    'empty.js': '\nmodule.exports = {};\n',
    'made.js': 'function make() { return 1 }\nmodule.exports = make();\n',
    'asks.js': "const { one } = require('./list');\nif (require.main === module) one();\nmodule.exports = { one };\nmodule.children;\n",
    'shadows.js': 'exports.a = 1;\nfunction run(module) {\n  return module.exports;\n}\nrun({});\n',
    'reads.js': `const list = require('./list');
const object = require('./object');
const Kept = require('./whole');
const chained = require('./chained');
const { one, two } = require('./list');
list.one(); list.two(1); list.three; object.three; object.size; object.five();
new Kept().run(); chained.before; chained.after; one(); two(1);
`,
  };
  for (const file of Object.keys(NAMES)) {
    it(`the names of a CommonJS module: ${file}`, () => {
      // What `module.exports` names besides, and not where it is declared: a whole object's own name is the file in TypeScript 6.
      const read = (opened: Opened) => namesIn(opened, file).filter(([place]) => !(file === 'reads.js' && /^list at/.test(place)));
      same(NAMES, read, ['no module'], { module: 1, moduleResolution: 100, esModuleInterop: true });
    });
  }
  it('a variable called `module` in an ES module is a variable', () => {
    same(
      { 'esm.mjs': "const module = { exports: {} };\nexport const held = module;\nmodule.exports;\nconst exports = { a: 1 };\nexports.a = 2;\nmodule.exports = exports;\n" },
      (opened) => namesIn(opened, 'esm.mjs'),
      ['module of esm.mjs:1', 'exports of esm.mjs:4']
    );
  });
  it('the names a TypeScript file imports from one', () => {
    const files = { ...NAMES, 'main.ts': "import list, { one, two as second } from './list';\nimport Kept = require('./whole');\nimport { before } from './chained';\nlist.one(); one(); second(1); new Kept().run(); before;\n" };
    const read = (opened: Opened) => namesIn(opened, 'main.ts').filter(([place]) => !/^list at/.test(place));
    same(files, read, ['one of list.js:1', 'two of list.js:2', 'Kept of whole.js:1'], { module: 1, esModuleInterop: true });
  });

  it('a script and a CommonJS file have no module, and their names are global or their own', () => {
    const files = {
      'script.ts': 'declare const held: number;\nfunction helper() { return held }\nhelper();\n',
      'plain.js': 'function other() {}\nother();\n',
      'common.js': 'exports.a = 1;\n',
      'module.ts': 'export const a = 1;\na; helper();\n',
      'ambient.d.ts': "declare module 'amb' { export const q: 1 }\ndeclare namespace N { const v: 1 }\n",
    };
    const modules = (opened: Opened) =>
      Object.keys(files).map((file) => [file, opened.checker.getSymbolAtLocation(opened.program.getSourceFile(path.join(opened.home, file))!) !== undefined]);
    same(files, (opened) => [...modules(opened), ...namesIn(opened, 'script.ts'), ...namesIn(opened, 'module.ts')], ['["script.ts",false]', '["common.js",false]', '["module.ts",true]', 'published true']);
  });
});

describe('the compiler layer prints what a row holds', () => {
  const FLAGS = six.NodeBuilderFlags.AllowUniqueESSymbolType | six.NodeBuilderFlags.UseAliasDefinedOutsideCurrentScope | six.NodeBuilderFlags.IgnoreErrors;
  /** The type of `name`, as `print-type.ts` prints it: by no place, so a module is the file that declares it. */
  const printed = ({ ts, checker, ...opened }: Opened, name: string): string => {
    const [, node] = names({ ts, checker, ...opened }, 'main.ts').find(([, each]) => each.text === name)!;
    const built = checker.typeToTypeNode(checker.getTypeAtLocation(node), undefined, FLAGS)!;
    return ts.createPrinter({ removeComments: true }).printNode(ts.EmitHint.Unspecified, built, undefined as unknown as six.SourceFile);
  };

  it('the letters of a literal type, and not their escapes', () => {
    const home = folder({ 'main.ts': "export const label = 'naïve 🍰';\nexport const held = { 'ü-x': label as 'naïve 🍰' | '日本' };\n" });
    const [expected, got] = [six, layer].map((ts) => ['label', 'held'].map((name) => printed(open(ts, home), name)));
    assert.deepStrictEqual(expected, ['"naïve 🍰"', '{ \'\\u00FC-x\': "naïve 🍰" | "日本"; }']);
    assert.deepStrictEqual(got, expected);
  });

  // TypeScript 6 writes `import("<file>", { with: ... })` here, which `scrubType` leaves as it is (carrick#5724).
  // Types whose print is whole: where a longer one is cut counts the letters of the path, in both compilers.
  it('a module by its path alone, at whatever place the project is', () => {
    const files = {
      'package.json': '{ "type": "module" }',
      'parts/kit.ts': "import { rest } from './rest.js';\nexport const one = rest;\nexport interface Kit { a: number }\n",
      'parts/rest.ts': 'export const rest = 1;\n',
      'main.ts': "import * as kit from './parts/kit.js';\nimport * as rest from './parts/rest.js';\nexport const whole = kit;\nexport declare const pair: { a: typeof kit; b: kit.Kit };\nrest;\n",
    };
    const far = path.join('a-folder-with-a-name-much-longer-than-the-other', 'and-another-below-it-that-is-long-as-well');
    const read = (home: string) => {
      const opened = open(layer, home, { module: 199, moduleResolution: 99 });
      return ['whole', 'pair'].map((name) => printed(opened, name).replaceAll(`import("${home}/`, 'import("'));
    };
    const near = read(folder(files));
    assert.deepStrictEqual(near, ['typeof import("parts/kit")', '{ a: typeof import("parts/kit"); b: Kit; }']);
    assert.deepStrictEqual(read(folder(files, far)), near);
  });
});

/** The program of a language service over `main.ts`. */
function serviceProgram(ts: Compiler, home: string, options: object, readFile: (name: string) => string | undefined = ts.sys.readFile) {
  const main = path.join(home, 'main.ts');
  const host = {
    getScriptFileNames: () => [main],
    getScriptVersion: () => '1',
    getScriptSnapshot: (name: string) => (fs.existsSync(name) ? ts.ScriptSnapshot.fromString(fs.readFileSync(name, 'utf8')) : undefined),
    getCompilationSettings: () => options,
    getCurrentDirectory: () => home,
    getDefaultLibFileName: () => (ts === layer ? '/node_modules/typescript/lib/lib.d.ts' : ts.getDefaultLibFilePath({})),
    fileExists: ts.sys.fileExists,
    readFile,
    directoryExists: ts.sys.directoryExists,
  };
  return ts.createLanguageService(host as unknown as six.LanguageServiceHost).getProgram()!;
}

describe('the compiler layer reads the files a row names', () => {
  it('the type packages of the project, and not those of the folder this process runs in', () => {
    const installed = { 'node_modules/@types/held/index.d.ts': 'declare const held: 1;\n' };
    const main = { 'main.ts': 'export const size = 1;\n', 'tsconfig.json': '{}' };
    assert.ok(fs.existsSync(path.join(process.cwd(), 'node_modules', '@types', 'node')), 'this process runs where no type package is');
    for (const [files, expected] of [[main, []], [{ ...main, ...installed }, ['node_modules/@types/held/index.d.ts']]] as const) {
      const home = folder(files);
      const { program } = open(layer, home, { types: ['*'], configFilePath: path.join(home, 'tsconfig.json') });
      assert.deepStrictEqual(program.getSourceFiles().map((file) => path.relative(home, file.fileName)).filter((name) => name.includes('@types')), expected);
    }
  });

  it('the installed files that declare a global, named with the roots of a service', () => {
    const home = folder({
      'main.ts': "/// <reference types=\"script\" />\n/// <reference types=\"widens\" />\nimport { one } from 'plain';\nexport const size = held + one;\n",
      'node_modules/script/index.d.ts': '/*\nexport in a comment\n*/\ndeclare const held: 1;\n',
      'node_modules/widens/index.d.ts': 'export {};\ndeclare global { const wide: 1 }\n',
      'node_modules/plain/index.d.ts': 'export declare const one: 1;\n',
    });
    const program = serviceProgram(layer, home, OPTIONS);
    assert.deepStrictEqual(program.getRootFileNames().map((name) => path.relative(home, name)).sort(), ['main.ts', 'node_modules/script/index.d.ts', 'node_modules/widens/index.d.ts']);
  });

  it('the installed files that declare a global are read once per program, however often the roots are asked for', () => {
    const home = folder({
      'main.ts': '/// <reference types="script" />\nexport const size = held;\n',
      'node_modules/script/index.d.ts': 'declare const held: 1;\n',
      'node_modules/other/index.d.ts': 'declare const other: 1;\n',
    });
    const reads = new Map<string, number>();
    const program = serviceProgram(layer, home, OPTIONS, (name) => {
      reads.set(name, (reads.get(name) ?? 0) + 1);
      return layer.sys.readFile(name);
    });
    reads.clear();
    const first = program.getRootFileNames();
    assert.deepStrictEqual(program.getRootFileNames(), first);
    const again = [...reads].filter(([name, count]) => name.includes('node_modules') && count > 1);
    assert.deepStrictEqual(again, []);
    assert.ok(first.some((name) => name.endsWith('script/index.d.ts')));
  });

  it("the library's files by the one name the engine has for them, where the compiler is linked to as well", () => {
    const { program } = open(layer, folder({ 'main.ts': 'export const size = [1].length;\n' }));
    const library = program.getSourceFiles().filter((file) => /^lib\..*\.d\.ts$/.test(path.basename(file.fileName)));
    assert.ok(library.length > 10, `${library.length} library file(s)`);
    assert.deepStrictEqual([...new Set(library.map((file) => path.dirname(file.fileName)))], ['/node_modules/typescript/lib']);
    assert.ok(library.every((file) => program.isSourceFileDefaultLibrary(file)));
  });

  it('says which compiler this run compares with', () => {
    assert.strictEqual(onCompilerLayer, (six as unknown) === ours);
  });
});
