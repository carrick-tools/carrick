/**
 * Go-to-implementation on the compiler layer (`src/ts7/implementations.ts`).
 *
 * Each case asks at a member's name and walks from implementer to implementer,
 * as the engine does (`implementations.ts`). The answers are written out: they
 * are what TypeScript 6 named, which the layer is held to. In the `tsrs` shard
 * the layer runs on tsrs.
 */

import { after, describe, it } from 'node:test';
import * as assert from 'node:assert';
import * as fs from 'node:fs';
import * as os from 'node:os';
import * as path from 'node:path';
import six from 'typescript';
import ours from '../src/ts7/index.js';

type Compiler = typeof six;
const layer = ours as unknown as Compiler;

interface Case {
  what: string;
  /** Put in a folder of their own; the first is asked. */
  files: Record<string, string>;
  /** The name asked at is the first thing after this text. */
  after: string;
  /** What TypeScript 6 names: `file:line`, and the name. */
  named: string[];
}

const PORT = 'export interface Port {\n  send(to: string): void;\n}\n';
const CASES: Case[] = [
  {
    what: 'a class, in another file',
    files: { 'port.ts': PORT, 'http.ts': "import type { Port } from './port';\nexport class Http implements Port {\n  send(to: string) {}\n}\n" },
    after: '{\n  ',
    named: ['http.ts:3 send'],
  },
  {
    what: 'an abstract class and its subclasses, the subclass of one included',
    files: {
      'job.ts':
        'export abstract class Job {\n  abstract run(): void;\n}\nexport class Mail extends Job {\n  run() {}\n}\nexport class Loud extends Mail {\n  override run() { super.run(); }\n}\nexport abstract class Later extends Job {\n  abstract run(): void;\n}\nexport class Last extends Later {\n  run() {}\n}\n',
    },
    after: 'Job {\n  abstract ',
    named: ['job.ts:14 run', 'job.ts:5 run', 'job.ts:8 run'],
  },
  {
    what: 'object literals the interface is the type of, wherever it is stated',
    files: {
      'literal.ts': `${PORT}export const one: Port = {
  send() {} };
export const two: Port = {
  send: (to) => {} };
export const three = {
  send() {} } satisfies Port;
export const four = {
  'send'() {} } as Port;
export const five = (): Port => ({
  send() {} });
export const six: Port[] = [{
  send() {} }];
export function take(port: Port) { port.send('a'); }
take({
  send() {} });
export function wrap<T extends Port>(inner: T): T { return { ...inner,
  send() {} }; }
`,
    },
    after: '{\n  ',
    named: ["literal.ts:11 'send'", 'literal.ts:13 send', 'literal.ts:15 send', 'literal.ts:18 send', 'literal.ts:20 send', 'literal.ts:5 send', 'literal.ts:7 send', 'literal.ts:9 send'],
  },
  {
    what: 'a shorthand property, by the function it takes and the import that brings it',
    files: {
      'short.ts': `${PORT}function send(to: string) {}\nexport const port: Port = { send };\n`,
      'other.ts': "import type { Port } from './short';\nimport { send } from './send';\nexport const port: Port = { send };\n",
      'send.ts': 'export function send(to: string) {}\n',
    },
    after: '{\n  ',
    named: ['other.ts:2 send', 'send.ts:1 send', 'short.ts:4 send'],
  },
  {
    what: 'a function-typed property',
    files: {
      'typed.ts':
        'export interface Hooks {\n  done: (id: number) => void;\n  open?: () => void;\n}\nexport const a: Hooks = {\n  done: (id) => {} };\nexport class Own implements Hooks {\n  done = (id: number) => {};\n}\nexport class Given implements Hooks {\n  constructor(\n    public done: (id: number) => void) {}\n}\n',
    },
    after: '{\n  ',
    named: ['typed.ts:6 done', 'typed.ts:8 done'],
  },
  {
    what: 'an overloaded method, without its other signature',
    files: {
      'over.ts':
        'export interface Many {\n  put(a: string): void;\n  put(a: number): void;\n}\nexport class One implements Many {\n  put(a: string): void;\n  put(a: number): void;\n  put(a: unknown): void {}\n}\n',
    },
    after: '{\n  ',
    named: ['over.ts:8 put'],
  },
  {
    what: 'a generic interface, at one type and at any',
    files: {
      'store.ts':
        "export interface Store<T> {\n  get(id: string): T;\n}\nexport class Numbers implements Store<number> {\n  get(id: string) { return 1; }\n}\nexport class Any<T> implements Store<T> {\n  constructor(private readonly one: T) {}\n  get(id: string) { return this.one; }\n}\nexport const texts: Store<string> = {\n  get: (id) => id };\n",
    },
    after: '{\n  ',
    named: ['store.ts:12 get', 'store.ts:5 get', 'store.ts:9 get'],
  },
  {
    what: 'an interface that extends another, whichever of them is implemented',
    files: {
      'wide.ts': `${PORT}export interface Wide extends Port {
  more(): void;
}
export interface Again extends Port {
  send(to: string): void;
}
export class A implements Wide {
  more() {}
  send() {}
}
export class B implements Again {
  send() {}
}
`,
    },
    after: '{\n  ',
    named: ['wide.ts:12 send', 'wide.ts:15 send'],
  },
  {
    what: 'a member of a declaration file, whose classes are implemented elsewhere',
    files: {
      'lib.d.ts': 'export interface Plugin {\n  apply(): void;\n}\nexport declare class Base implements Plugin {\n  apply(): void;\n}\n',
      'own.ts': "import { Base, type Plugin } from './lib';\nexport class Own extends Base {\n  apply() {}\n}\nexport const plugin: Plugin = {\n  apply() {} };\n",
    },
    after: '{\n  ',
    named: ['lib.d.ts:2 apply', 'lib.d.ts:5 apply', 'own.ts:3 apply', 'own.ts:6 apply'],
  },
  {
    what: "no implementer of another interface that one of its own implements too",
    files: {
      'two.ts':
        'export interface A {\n  m(): void;\n}\nexport interface B {\n  m(): void;\n}\nexport class Both implements A, B {\n  m() {}\n}\nexport class OnlyB implements B {\n  m() {}\n}\n',
    },
    after: 'interface A {\n  ',
    named: ['two.ts:8 m'],
  },
  {
    what: 'in a call, only what the receiver can be',
    files: {
      'call.ts':
        'export interface P {\n  m(): void;\n}\nexport class X implements P {\n  m() {}\n}\nexport class Y implements P {\n  m() {}\n}\nexport class Z extends X {\n}\nexport class Z2 extends X {\n  m() {}\n}\nexport const asked = (z: Z) => z.m();\n',
    },
    after: '=> z.',
    named: ['call.ts:5 m'],
  },
  {
    what: 'every part of a union that writes the member out, from the name in one of them',
    files: {
      'union.ts':
        "export type Event =\n  | { kind: 'open';\n      go(): void }\n  | { kind: 'close';\n      go(): void };\nexport const open: Event = { kind: 'open',\n  go() {} };\nexport const close: Event = { kind: 'close',\n  go() {} };\n",
    },
    after: "{ kind: 'open';\n      ",
    named: ['union.ts:7 go', 'union.ts:9 go'],
  },
  {
    what: "of two interfaces in a union, the one the literal's own `kind` says it is",
    files: {
      'kind.ts':
        "export interface Open {\n  kind: 'open';\n  go(): void;\n}\nexport interface Close {\n  kind: 'close';\n  go(): void;\n}\nexport const open: Open | Close = { kind: 'open',\n  go() {} };\nexport const close: Open | Close = { kind: 'close',\n  go() {} };\n",
    },
    after: "'open';\n  ",
    named: ['kind.ts:10 go'],
  },
  {
    what: 'what an exported function is named as in the files that import it',
    files: {
      'fn.ts': 'export function send() {}\n',
      'use.ts': "import { send as renamed } from './fn';\nexport { send as again } from './fn';\nexport const table = { renamed };\n",
      'type.ts': "export type Send = typeof import('./fn').send;\n",
    },
    after: 'function ',
    named: ['fn.ts:1 send', 'type.ts:1 send', 'use.ts:1 renamed', 'use.ts:1 send', 'use.ts:2 send'],
  },
  {
    what: "a class, by its heirs, what its type is given, and `this` in its static members",
    files: {
      'klass.ts':
        "export class Base {\n  static make() {\n    return this.name; }\n}\nexport class Heir extends Base {}\nexport const base: Base =\n  {};\nexport function made(): Base {\n  if (Heir) { return (\n    {}); }\n  return new Heir();\n}\n",
    },
    after: 'class ',
    named: ['klass.ts:1 Base', 'klass.ts:3 this', 'klass.ts:5 Heir', 'klass.ts:7 {}', 'klass.ts:9 ('],
  },
  {
    what: 'a class that states its interface in a comment of a JavaScript file',
    files: {
      'worker.js':
        '/** @typedef {{ work(x: number): void }} Worker */\n/** @type {Worker} */\nexport const literal = {\n  work(x) {} };\n/** @implements {Worker} */\nexport class Own {\n  work(x) {}\n}\n',
    },
    after: 'typedef {{ ',
    named: ['worker.js:4 work', 'worker.js:7 work'],
  },
];

const OPTIONS = (ts: Compiler): six.CompilerOptions => ({
  strict: true,
  target: ts.ScriptTarget.ES2022,
  module: ts.ModuleKind.ESNext,
  moduleResolution: ts.ModuleResolutionKind.Bundler,
  allowJs: true,
  skipLibCheck: true,
  types: [],
});

interface Entry {
  node: six.Node;
}
type Search = (position: number, node: six.Node, program: six.Program, files: readonly six.SourceFile[], cancel: unknown, options?: object) => Entry[] | undefined;
const NEVER = { isCancellationRequested: () => false, throwIfCancellationRequested: () => {} };
/** One implementing search, as the engine puts it. */
function search(ts: Compiler, program: six.Program, node: six.Node): Entry[] {
  const { FindAllReferences } = ts as unknown as { FindAllReferences: { getReferenceEntriesForNode: Search } };
  return FindAllReferences.getReferenceEntriesForNode(node.getStart(), node, program, program.getSourceFiles(), NEVER, { implementations: true, use: 1 }) ?? [];
}
const touching = (ts: Compiler, file: six.SourceFile, position: number): six.Node =>
  (ts as unknown as { getTouchingPropertyName(file: six.SourceFile, position: number): six.Node }).getTouchingPropertyName(file, position);

/** Everything named from `node` on, each place once: the engine's walk, with no cap. */
function implementations(ts: Compiler, program: six.Program, node: six.Node): string[] {
  const places = new Map<six.Node, string>();
  const inCall = ts.isPropertyAccessExpression(node.parent);
  const reach = (from: six.Node) => {
    const value = ts.isShorthandPropertyAssignment(from.parent);
    const core = (ts as unknown as { FindAllReferences: { Core: { getReferenceEntriesForShorthandPropertyAssignment(node: six.Node, checker: six.TypeChecker, add: (node: six.Node) => void): void } } }).FindAllReferences.Core;
    const next: six.Node[] = [];
    if (value) core.getReferenceEntriesForShorthandPropertyAssignment(from, program.getTypeChecker(), (found) => next.push((found as six.NamedDeclaration).name ?? found));
    else next.push(...search(ts, program, from).map((entry) => entry.node));
    for (const found of next) {
      if (places.has(found)) continue;
      places.set(found, placeOf(found));
      if (!inCall) reach(found);
    }
  };
  reach(node);
  return [...places.values()].sort();
}
function placeOf(node: six.Node): string {
  const file = node.getSourceFile();
  const text = node.getText(file).split('\n')[0];
  return `${path.basename(file.fileName)}:${file.getLineAndCharacterOfPosition(node.getStart(file)).line + 1} ${text}`;
}

const folders: string[] = [];
function folder(files: Record<string, string>): string[] {
  const root = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), 'carrick-ts7-implementations-')));
  folders.push(root);
  return Object.entries(files).map(([name, text]) => {
    const file = path.join(root, name);
    fs.mkdirSync(path.dirname(file), { recursive: true });
    fs.writeFileSync(file, text);
    return file;
  });
}
after(() => {
  for (const root of folders) fs.rmSync(root, { recursive: true, force: true });
});
const compilers: [string, Compiler][] = [['the layer', layer]];

/** What each compiler names for `asked`. */
function ask(files: Record<string, string>, after: string): Record<string, string[]> {
  const names = folder(files);
  return Object.fromEntries(
    compilers.map(([name, ts]) => {
      const program = ts.createProgram(names, OPTIONS(ts));
      program.getTypeChecker();
      const file = program.getSourceFile(names[0])!;
      const at = file.text.indexOf(after);
      assert.ok(at >= 0, `${after} is in ${names[0]}`);
      return [name, implementations(ts, program, touching(ts, file, at + after.length))];
    })
  );
}

describe('the compiler layer names the implementations TypeScript 6 names', () => {
  for (const each of CASES) {
    it(each.what, () => {
      for (const [name, named] of Object.entries(ask(each.files, each.after))) assert.deepStrictEqual(named, each.named, name);
    });
  }

  it('seventeen implementers, one past the cap: each of them, so the engine can say there are too many', () => {
    const files: Record<string, string> = { 'port.ts': PORT };
    for (let i = 0; i < 17; i++) files[`impl${i}.ts`] = `import type { Port } from './port';\nexport class Impl${i} implements Port {\n  send() {}\n}\n`;
    const every = Array.from({ length: 17 }, (_, i) => `impl${i}.ts:3 send`).sort();
    for (const [name, named] of Object.entries(ask(files, '{\n  '))) assert.deepStrictEqual(named, every, name);
  });

  /**
   * A known difference (carrick#5735). TypeScript 7 does not look past the
   * `undefined` in the constraint, so its references leave the literal out,
   * and so does tsrs's own go-to-implementation, whose answers the index has.
   * The layer names what the compiler names, and adds no search of its own.
   */
  it('but not a literal expected to be a type parameter that may be undefined or null', () => {
    const answers = ask(
      { 'open.ts': `${PORT}export function open<R extends Port | undefined>(): R { return {\n  send() {} }; }\nexport function none<R extends Port | null>(): R { return {\n  send() {} }; }\nexport const plain: Port = {\n  send() {} };\n` },
      '{\n  '
    );
    assert.deepStrictEqual(answers['the layer'], ['open.ts:9 send']);
  });

  it('an implementer in a file the host added after the program was built', () => {
    const [port, late] = folder({ 'port.ts': PORT, 'late.ts': "import type { Port } from './port';\nexport class Late implements Port {\n  send() {}\n}\n" });
    for (const [name, ts] of compilers) {
      const names = [port];
      const service = ts.createLanguageService({
        getCompilationSettings: () => OPTIONS(ts),
        getScriptFileNames: () => names,
        getScriptVersion: () => '1',
        getScriptSnapshot: (file) => (fs.existsSync(file) ? ts.ScriptSnapshot.fromString(fs.readFileSync(file, 'utf8')) : undefined),
        getCurrentDirectory: () => path.dirname(port),
        getDefaultLibFileName: (options) => ts.getDefaultLibFilePath(options),
        fileExists: ts.sys.fileExists,
        readFile: ts.sys.readFile,
      });
      const named = () => {
        const program = service.getProgram()!;
        return implementations(ts, program, touching(ts, program.getSourceFile(port)!, PORT.indexOf('send')));
      };
      assert.deepStrictEqual(named(), [], name);
      names.push(late);
      assert.deepStrictEqual(named(), ['late.ts:3 send'], name);
    }
  });
});

describe('what the layer does not answer about implementations, it says', () => {
  const at = (text: string, word: string, options: object = { implementations: true, use: 1 }, name = 'a.ts') => {
    const [file] = folder({ [name]: text });
    const program = layer.createProgram([file], OPTIONS(layer));
    const source = program.getSourceFile(file)!;
    const { getReferenceEntriesForNode } = (layer as unknown as { FindAllReferences: { getReferenceEntriesForNode: Search } }).FindAllReferences;
    return (files = program.getSourceFiles()) => getReferenceEntriesForNode(0, touching(layer, source, text.indexOf(word)), program, files, NEVER, options);
  };
  it('plain references, some of the files, a keyword, and a CommonJS module', () => {
    const text = 'export const send = () => {};\n';
    assert.strictEqual(at(text, 'send')()?.length, 1);
    assert.throws(at(text, 'send', {}), /for implementations only/);
    assert.throws(() => at(text, 'send')([]), /every file/);
    assert.throws(at(text, 'const'), /ConstKeyword/);
    assert.throws(at('class A {}\nmodule.exports = { A };\n', 'module', undefined, 'a.js'), /CommonJS/);
    assert.throws(at('exports.one = () => {};\n', 'exports', undefined, 'a.js'), /CommonJS/);
  });
});
