/**
 * What the engine's infer and print steps ask of the compiler layer
 * (`src/ts7`), beside TypeScript 6 on the same files: a type with a call's
 * type arguments put in, a union of types, the symbols behind a printed
 * type's names, the chain of a diagnostic, and options TypeScript 7 removed.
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
import { programsBuilt } from '../src/ts7/program.js';

type Compiler = typeof six;
const layer = ours as unknown as Compiler;

const homes: string[] = [];
after(() => {
  for (const home of homes) fs.rmSync(home, { recursive: true, force: true });
});
function folder(files: Record<string, string>): string {
  const home = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), 'ts7-infer-')));
  homes.push(home);
  for (const [name, text] of Object.entries(files)) {
    fs.mkdirSync(path.dirname(path.join(home, name)), { recursive: true });
    fs.writeFileSync(path.join(home, name), text);
  }
  return home;
}
// TypeScript 7 keeps members in its own stable order, which TypeScript 6 takes by this option.
const OPTIONS = { strict: true, target: 99, module: 99, moduleResolution: 100, types: [], skipLibCheck: true, stableTypeOrdering: true, jsx: 1 };
function open(ts: Compiler, home: string, file = 'main.ts', options: object = {}) {
  const program = ts.createProgram([path.join(home, file)], { ...OPTIONS, ...options } as six.CompilerOptions);
  const source = program.getSourceFile(path.join(home, file))!;
  const all: six.Node[] = [];
  const visit = (node: six.Node): void => {
    all.push(node);
    ts.forEachChild(node, visit);
  };
  visit(source);
  const checker = program.getTypeChecker() as any;
  return { ts, program, source, checker, find: (text: string) => all.filter((node) => node.getText(source) === text).at(-1)!, all };
}
type Opened = ReturnType<typeof open>;
const show = ({ ts, checker }: Opened, type: six.Type): string => checker.typeToString(type, undefined, ts.TypeFormatFlags.NoTruncation);

// ---- a type at a call

/** `type` with the type arguments of `call`, asked as the engine asks it (`instantiatedAtCall`). */
function atCall({ ts, checker }: Opened, type: six.Type, call: six.Node): any {
  const { mapper } = checker.getResolvedSignature(call);
  if (!mapper) return undefined;
  const carrier = checker.createSymbol(ts.SymbolFlags.Property, '__read');
  carrier.links.type = type;
  const symbol = checker.createSymbol(ts.SymbolFlags.Property, '__instantiated', 1);
  symbol.links.target = carrier;
  symbol.links.mapper = mapper;
  return checker.getTypeOfSymbol(symbol);
}
const DECLARED = `declare function sink(value: unknown): void;
interface User { id: string; born: Date }
declare const user: User;
`;
/** The value is what \`sink\` is given; the call is what \`result\` is. */
const CALLS: Record<string, string> = {
  'the parameter itself': 'function send<T>(body: T) { const held = body; sink(held) } const result = send(user);',
  'inside an object': 'function send<T>(body: T) { const held = { data: body, at: 1 }; sink(held) } const result = send(user);',
  'several parameters': 'function send<A, B extends object>(a: A, b: B) { const held = { a, list: [b], both: [a, b] as [A, B] }; sink(held) } const result = send(1 as number, user);',
  'a stated type argument': 'function send<T>(body: T) { const held = [body]; sink(held) } const result = send<User | null>(user);',
  'an arrow function': 'const send = <T,>(body: T) => { const held = { body }; sink(held) }; const result = send(user);',
  'a function expression': 'const send = function named<T>(body: T) { const held = { body }; sink(held) }; const result = send(user);',
  'a method': 'const api = { send<T>(body: T) { const held = { body }; sink(held) } }; const result = api.send(user);',
  'a method of a generic class': 'class Api<T> { constructor(readonly seed: T) {} send(id: string) { const held = { id, seed: this.seed }; sink(held) } } const result = new Api(user).send("a");',
  'a constructor': 'class Api<T> { constructor(body: T) { const held = { body }; sink(held) } } const result = new Api(user);',
  'a mapped and a conditional type': 'function send<T>(body: T) { const held = null! as { some: Partial<T>; what: T extends { id: infer I } ? I : never; key: keyof T; one: T[keyof T] }; sink(held) } const result = send(user);',
  'functions in it': 'function send<T>(body: T) { const held = { get: () => body, set(next: T) {}, map: <U>(to: (value: T) => U) => to(body) }; sink(held) } const result = send(user);',
  'a key that is a symbol of the function': 'function send<T>(body: T) { const key = Symbol(); const held = { [key]: body, body }; sink(held) } const result = send(user);',
  'a call that leaves it open': 'function send<T>(body: T) { const held = { body }; sink(held) } const result = send(null! as unknown);',
};

describe('the compiler layer instantiates a type at a call', () => {
  const read = (opened: Opened) => {
    const held = opened.find('held');
    const declaration = opened.all.find((node) => opened.ts.isVariableDeclaration(node) && node.name.getText(opened.source) === 'result') as six.VariableDeclaration;
    const type = atCall(opened, opened.checker.getTypeAtLocation(held), declaration.initializer!);
    const own = type.symbol?.name === 'Array' ? [] : type.getProperties();
    const members = own.map((property: six.Symbol) => {
      const of = opened.checker.getTypeOfSymbolAtLocation(property, declaration);
      return [property.name.replace(/@\d+$/, '@'), show(opened, of), opened.checker.typeToString(opened.checker.getAwaitedType(of) ?? of), property.declarations?.map((d) => d.getSourceFile().fileName)];
    });
    return { type: show(opened, type), members, arguments: opened.checker.getTypeArguments(type).map((each: six.Type) => show(opened, each)) };
  };
  for (const [name, source] of Object.entries(CALLS)) {
    it(name, () => {
      const home = folder({ 'main.ts': `${DECLARED}${source}\nexport {};\n` });
      assert.deepStrictEqual(read(open(layer, home)), read(open(six, home)));
    });
  }
  it('in a .tsx file, and across files', () => {
    const home = folder({
      'send.tsx': `${DECLARED}import type { Kept } from './kept';\nexport const send = <T,>(body: T, kept: Kept) => { const held = { body, kept }; sink(held); return held };\n`,
      'kept.ts': 'export interface Kept { on: Date }\n',
      'main.ts': `import { send } from './send';\nimport type { Kept } from './kept';\ndeclare const kept: Kept;\nexport const result = send({ here: kept }, kept);\n`,
    });
    const across = (opened: Opened) => {
      const at = opened.program.getSourceFile(path.join(home, 'send.tsx'))!;
      let held: six.Node | undefined;
      const visit = (node: six.Node): void => {
        if (opened.ts.isIdentifier(node) && node.text === 'held') held ??= node;
        opened.ts.forEachChild(node, visit);
      };
      visit(at);
      const type = atCall(opened, opened.checker.getTypeAtLocation(held!), opened.find("send({ here: kept }, kept)"));
      const kept = opened.checker.getTypeOfSymbol(type.getProperty('kept'));
      return [show(opened, type), kept === opened.checker.getTypeAtLocation(opened.find('kept'))];
    };
    const opened = across(open(layer, home));
    assert.deepStrictEqual(opened, across(open(six, home)));
    // The type a file declares is the program's own, as the engine compares them.
    assert.strictEqual(opened[1], true);
  });

  it('gives the argument itself for the parameter itself', () => {
    const opened = open(layer, folder({ 'main.ts': `${DECLARED}declare const some: User | null;\nfunction send<T>(body: T) { const held = body; sink(held) }\nconst result = send(some);\nexport {};\n` }));
    const { checker, find } = opened;
    assert.strictEqual(atCall(opened, checker.getTypeAtLocation(find('held')), find('send(some)')), checker.getTypeAtLocation(find('some')));
  });
  it('in an arrow function of a generic class, in a .tsx file', () => {
    const home = folder({ 'main.tsx': `${DECLARED}class Api<T> { constructor(readonly seed: T) {} send = (id: string) => { const held = { id, seed: this.seed }; sink(held) } }\nconst result = new Api(user).send('a');\nexport {};\n` });
    assert.deepStrictEqual(read(open(layer, home, 'main.tsx')), read(open(six, home, 'main.tsx')));
  });

  it('where a name nobody uses is an error', () => {
    const home = folder({ 'main.ts': `${DECLARED}${CALLS['inside an object']}\nexport {};\n` });
    const unused = { noUnusedLocals: true, noUnusedParameters: true };
    const opened = open(layer, home, 'main.ts', unused);
    assert.deepStrictEqual(read(opened), read(open(six, home, 'main.ts', unused)));
    assert.ok(opened.checker.getUnionType([opened.checker.getTypeAtLocation(opened.find('user')), opened.checker.getTypeAtLocation(opened.find('held'))]).isUnion());
  });
  const refused = (source: string, file = 'main.ts', options: object = {}) => {
    const home = folder({ [file]: `${source}\nexport {};\n` });
    const opened = open(layer, home, file, options);
    const declaration = opened.all.find((node) => opened.ts.isVariableDeclaration(node) && node.name.getText(opened.source) === 'result') as six.VariableDeclaration;
    const type = atCall(opened, opened.checker.getTypeAtLocation(opened.find('held')), declaration.initializer!);
    // The question itself does not throw: the engine reads that as a parameter left open.
    assert.throws(() => type.flags, /the compiler layer cannot make this type/);
  };
  it('refuses a type only the body of the function can name', () => refused(`${DECLARED}function send<T>(body: T) { interface Own { a: T } const held = { body, own: null! as Own }; sink(held) } const result = send(user);`));
  it('refuses a name the function has for something else', () => refused(`${DECLARED}function send<User>(body: User) { const held = { body, own: user }; sink(held) } const result = send(1 as number);`));
  it('refuses a type whose print leaves a part out', () => refused(`${DECLARED}function send<T>(body: T) { const held = { body, self: () => held }; sink(held) } const result = send(user);`, 'main.ts', { noImplicitAny: false }));
  it('refuses `this` of the class a constructor makes', () => refused(`${DECLARED}class Api<T> { constructor(body: T) { const held = null! as { self: this; body: T }; sink(held) } } const result = new Api(user);`));
  it('refuses a JavaScript file', () =>
    refused('/** @template T\n @param {T} body */\nfunction send(body) { const held = { body }; globalThis.sink(held) }\nconst result = send(new Date());', 'main.js', { allowJs: true, checkJs: true }));
  it('has no arguments to put in for a call that binds none', () => {
    const opened = open(layer, folder({ 'main.ts': 'function send(body: string) {}\nsend("a");\nexport {};\n' }));
    assert.strictEqual(opened.checker.getResolvedSignature(opened.find('send("a")')).mapper, undefined);
  });
});

// ---- a union

describe('the compiler layer joins types', () => {
  const home = folder({
    'main.ts': `interface A { a: Date } interface B { b: string }
declare const a: A, b: B, none: null, maybe: A | undefined, both: A | B, word: 'x', text: string, made: { a: A; list: B[] }, absent: undefined;
export function inside<T>(of: T) {
  type Own = { own: T };
  const own: Own = { own: of };
  return [own, of]
}
export {};
`,
  });
  const join = (opened: Opened, names: string[]) => {
    const types = names.map((name) => opened.checker.getTypeAtLocation(opened.find(name)));
    const union = opened.checker.getUnionType(types, 1);
    return [show(opened, union).split(' | ').sort(), union.isUnion(), union.aliasSymbol?.name, (union.types ?? []).includes(types[0]) || union === types[0]];
  };
  const here = open(layer, home);
  const there = open(six, home);
  for (const names of [['a', 'none'], ['a', 'b'], ['a', 'a'], ['a', 'both'], ['both', 'none'], ['maybe', 'none', 'b'], ['word', 'text'], ['made', 'b', 'absent'], ['none', 'absent'], ['maybe', 'none'], ['own', 'of']]) {
    it(names.join(', '), () => assert.deepStrictEqual(join(here, names).slice(0, 3), join(there, names).slice(0, 3)));
  }
  it('makes a nullable type without building a program, also of one that holds an undefined of its own', () => {
    const fresh = open(layer, home);
    const before = { ...programsBuilt };
    assert.deepStrictEqual(join(fresh, ['maybe', 'none']).slice(0, 3), join(there, ['maybe', 'none']).slice(0, 3));
    join(fresh, ['a', 'none', 'absent']);
    assert.deepStrictEqual(programsBuilt, before);
  });
  it('gives back what a type is made of', () => {
    for (const names of [['a', 'none'], ['a', 'b'], ['a', 'both']]) assert.strictEqual(join(here, names)[3], true, names.join());
  });
  it('numbers the types it makes apart from the program\'s, and from each other', () => {
    const of = (names: string[]) => here.checker.getUnionType(names.map((name) => here.checker.getTypeAtLocation(here.find(name))));
    const made = [of(['made', 'b']), of(['made', 'a'])];
    const numbers = made.flatMap((type) => [type.id, ...type.types.map((each: any) => each.id)]);
    const own = new Set(here.all.map((node) => here.checker.getTypeAtLocation(node)?.id));
    assert.deepStrictEqual(made.filter((type) => own.has(type.id)), []);
    assert.strictEqual(new Set(made.map((type) => type.id)).size, 2);
    assert.ok(numbers.length >= 6);
  });
  it('makes a type or none of it in the program itself', () => {
    const of = (name: string) => here.checker.getTypeAtLocation(here.find(name));
    const union = here.checker.getUnionType([of('a'), of('none')]);
    assert.strictEqual(here.checker.isTypeAssignableTo(of('a'), union), true);
    assert.strictEqual(here.checker.isTypeAssignableTo(union, of('a')), false);
  });
  it('refuses to relate a type it made to one of the program', () => {
    const union = here.checker.getUnionType([here.checker.getTypeAtLocation(here.find('made')), here.checker.getTypeAtLocation(here.find('b'))]);
    assert.throws(() => here.checker.isTypeAssignableTo(union, here.checker.getTypeAtLocation(here.find('both'))), /does not answer checker.isTypeAssignableTo/);
  });
});

// ---- the names in a printed type

describe('the compiler layer says which symbol a printed name is', () => {
  const home = folder({
    'one.ts': 'export interface Item { one: number }\nexport enum Level { Low, High }\nexport namespace Outer { export interface Inner { deep: Date } }\nexport default class Kind { k = 1 }\nexport class Open { o = 1 }\n',
    'two.ts': 'export interface Item { two: string }\n',
    'main.ts': `import type { Item } from './one';
import type { Item as Second } from './two';
import type { Gone } from './gone';
type Pair<X> = { left: X; right: X };
export interface Held {
  plain: Item;
  renamed: Second;
  alias: Pair<Item>;
  listed: Array<Second>;
  mixed: Item | Second | null;
  nested: { in: Second; out?: Item };
  call: (item: Item, ...rest: Second[]) => Promise<Item>;
  method<G extends Item>(of: G): G;
  tuple: [first: Item, second?: Second];
  mapped: { [K in keyof Item]: Second };
  when: <T>() => T extends Item ? Second : T;
  gone: Gone;
  index: { [key: string]: Item };
  receiver(this: Second, of: Item): void;
  iterated: { [Symbol.iterator](): Iterator<Item> };
  keyed: { [key]: Item };
  keys?: keyof Item;
  joined?: Item & Second;
  id: () => Id;
  ids: (of: Ids | null) => void;
  symbol: typeof Symbol.iterator;
  spread: Later<[Item, Second]>;
}
declare const key: unique symbol;
type Id = string;
type Later<A extends unknown[]> = { run: (id: Id, ...args: A) => void }['run'];
type Ids = string | number;
export declare const held: Held;
`,
    'space.ts': `import * as one from './one';
export interface Held {
  inner: one.Outer.Inner;
  level: one.Level;
  low: one.Level.Low;
  kind: one.default;
  asked: typeof one.Open;
}
export declare const held: Held;
`,
  });
  type Say = [string, string];
  const said = (opened: Opened, name: string, flags: number) => {
    const { ts, checker, source } = opened;
    const type = checker.getTypeOfSymbolAtLocation(checker.getPropertyOfType(checker.getTypeAtLocation(opened.find('held')), name), source);
    const where = (symbol: six.Symbol | undefined) => (symbol ? `${symbol.name} in ${(symbol.declarations ?? []).map((d) => path.basename(d.getSourceFile().fileName)).join()}` : 'none');
    // TypeScript 6 keeps a print made with no tracker, and tells the next one nothing of it.
    const heard: string[] = [];
    checker.typeToTypeNode(type, source, flags, undefined, {
      trackSymbol(symbol: six.Symbol) {
        // A part it reads from an annotation, TypeScript 6 tells of by the import.
        heard.push(where(symbol.flags & ts.SymbolFlags.Alias ? checker.getAliasedSymbol(symbol) : symbol));
        return false;
      },
    });
    const names: Say[] = [];
    const node = checker.typeToTypeNode(type, source, flags);
    const visit = (at: any): void => {
      if (ts.isIdentifier(at)) names.push([at.text, where((at as any).symbol)]);
      ts.forEachChild(at, visit);
    };
    visit(node);
    return { names, heard: [...new Set(heard)].sort() };
  };
  const opened = new Map(['main.ts', 'space.ts'].map((file) => [file, [open(layer, home, file), open(six, home, file)] as const]));
  for (const name of ['plain', 'renamed', 'alias', 'listed', 'mixed', 'nested', 'call', 'method', 'inner', 'level', 'low', 'kind', 'asked', 'tuple', 'mapped', 'when', 'gone', 'index', 'receiver', 'iterated', 'keyed', 'keys', 'joined', 'id', 'ids', 'symbol', 'spread']) {
    it(name, () => {
      const flags = six.NodeBuilderFlags.NoTruncation | six.NodeBuilderFlags.UseStructuralFallback;
      const [here, there] = opened.get(['inner', 'level', 'low', 'kind', 'asked'].includes(name) ? 'space.ts' : 'main.ts')!;
      const ours = said(here, name, flags);
      const theirs = said(there, name, flags);
      // The layer leaves out the `Symbol.iterator` of a key: it is in reach everywhere.
      const told = (said: { names: Say[]; heard: string[] }) =>
        name === 'iterated' ? [said.heard.filter((each) => !/^(Symbol|iterator) in/.test(each)), said.names.filter(([text]) => text !== 'Symbol' && text !== 'iterator')] : [said.heard, said.names];
      assert.deepStrictEqual(told(ours), told(theirs));
    });
  }
  it('for every declaration of the standard library', () => {
    const empty = folder({ 'main.ts': 'export {};\n' });
    const sweep = (opened: Opened) => {
      const { ts, checker, program, source } = opened;
      const flags = ts.NodeBuilderFlags.NoTruncation | ts.NodeBuilderFlags.UseStructuralFallback;
      const heard = new Map<string, string[]>();
      for (const file of program.getSourceFiles().filter((each) => /lib\.(es5|es2015\.\w+|es2020\.intl)\.d\.ts$/.test(each.fileName))) {
        const visit = (node: six.Node, within: string): void => {
          const name = (node as six.NamedDeclaration).name?.getText(file);
          const here = name ? `${within} ${name}` : within;
          // A type met again, TypeScript 6 takes from its earlier print.
          if (name && !heard.has(here) && (ts.isTypeElement(node) || ts.isVariableDeclaration(node) || ts.isFunctionDeclaration(node))) {
            const type = checker.getTypeOfSymbol(checker.getSymbolAtLocation((node as six.NamedDeclaration).name!));
            const names = new Set<string>();
            checker.typeToTypeNode(type, source, flags, undefined, {
              trackSymbol(symbol: six.Symbol) {
                const { flags, name } = symbol.flags & ts.SymbolFlags.Alias ? checker.getAliasedSymbol(symbol) : symbol;
                // Of a name it copies from an annotation, TypeScript 6 tells only of the namespace it starts with.
                if (!(flags & ts.SymbolFlags.TypeParameter) && !['Intl', 'Symbol'].includes(name)) names.add(name);
                return false;
              },
            });
            heard.set(here, [...names].sort());
          }
          ts.forEachChild(node, (child) => visit(child, here));
        };
        visit(file, path.basename(file.fileName));
      }
      return heard;
    };
    const ours = sweep(open(layer, empty));
    const theirs = sweep(open(six, empty));
    const common = [...ours].filter(([name]) => theirs.has(name));
    assert.ok(common.length > 1000, String(common.length));
    assert.deepStrictEqual(common.filter(([name, heard]) => !theirs.get(name)!.every((each) => heard.includes(each))).map(([name, heard]) => [name, heard, theirs.get(name)]), []);
  });
  it('does not say which of two types written alike a tracker is told of', () => {
    const alike = folder({ 'main.ts': 'interface Same { a: 1 }\nfunction make() { interface Same { b: 1 } return null! as Same }\nexport const held = null! as Same | ReturnType<typeof make>;\n' });
    const { checker, source, find, ts } = open(layer, alike);
    const type = checker.getTypeAtLocation(find('held'));
    const { NoTruncation } = ts.NodeBuilderFlags;
    assert.strictEqual(checker.typeToString(type, source), 'Same | Same');
    assert.throws(() => checker.typeToTypeNode(type, source, NoTruncation, undefined, { trackSymbol: () => false }), /does not answer which 'Same'/);
  });
  it('leaves out a name that two parts of a union disagree about', () => {
    const ambiguous = folder({
      'a.ts': 'export interface Same { a: 1 }\n',
      'b.ts': 'export interface Same { b: 1 }\n',
      'main.ts': "export declare const held: import('./a').Same | import('./b').Same;\n",
    });
    const opened = open(layer, ambiguous);
    const node = opened.checker.typeToTypeNode(opened.checker.getTypeAtLocation(opened.find('held')), opened.source, opened.ts.NodeBuilderFlags.NoTruncation);
    const named = node.types.map((part: any) => [part.argument.literal.text, part.qualifier.symbol?.declarations[0].getSourceFile().fileName]);
    for (const [specifier, file] of named) assert.ok(file === undefined || path.basename(file, '.ts') === path.basename(specifier), JSON.stringify(named));
  });
  describe('a member printed as its declaration wrote it', () => {
    // The compiler copies a member's annotation, or the type its value is asserted as, where the type has no part to read it beside:
    // `unknown | null` is `unknown`, a union with a name that resolves to nothing is `any`,
    // `x?: never` is `undefined`, and `State` and `NonNullable<…>` leave no alias on their types.
    // Printed in `main.ts`, which imports none of these names, and the key's symbol is out of reach.
    const copied = folder({
      'shapes.ts': `const states = ['open', 'shut'] as const;
export type State = (typeof states)[number];
export type Shade = 'light' | 'dark';
export const brand: unique symbol = Symbol();
export interface Settings { labels?: Record<string, string> | null }
import type { Missing } from 'not-installed';
export type Query = { card?: { shade?: Shade | null; note?: unknown | null; state: State; never?: never; labels: NonNullable<Settings['labels']>; gone: Missing | null } | null };
export declare function tagged(): { key: string[] & { [brand]: true } };
export type Pair = { one: State } | { two: { labels: NonNullable<Settings['labels']> } };
type Infer<T> = T extends { out: infer O } ? O : never;
declare const schema: { out: 'queued' | 'done' };
export type Step = Infer<typeof schema>;
export const stepped = { step: null! as Step | undefined };
export function made() { return { step: 'done' as Step }; }
`,
      'main.ts': `import type { Query, Pair } from './shapes';
import { made, stepped, tagged } from './shapes';
declare const query: Query;
declare const pair: Pair;
export const held = query.card;
export const listed = [query.card!];
export const both = pair;
export const tag = tagged();
export const stated = stepped;
export const named = made();
`,
    });
    const heard = (opened: Opened, name: string) => {
      const { ts, checker, source } = opened;
      const type = checker.getTypeAtLocation(opened.find(name));
      const told: string[] = [];
      checker.typeToTypeNode(type, source, ts.NodeBuilderFlags.NoTruncation | ts.NodeBuilderFlags.UseStructuralFallback | ts.NodeBuilderFlags.InTypeAlias, undefined, {
        trackSymbol(symbol: six.Symbol) {
          const meant = symbol.flags & ts.SymbolFlags.Alias ? checker.getAliasedSymbol(symbol) : symbol;
          told.push(`${meant.name} in ${(meant.declarations ?? []).map((d: six.Node) => path.basename(d.getSourceFile().fileName)).join()}`);
          return false;
        },
      });
      return [...new Set(told)].sort();
    };
    const all = ['NonNullable in lib.es5.d.ts', 'Settings in shapes.ts', 'Shade in shapes.ts', 'State in shapes.ts'];
    // The name nothing declares is told of to no one.
    const cases: [string, string[]][] = [
      ['held', all],
      ['listed', all],
      ['both', all.filter((each) => !each.startsWith('Shade'))],
      ['tag', ['brand in shapes.ts']],
      // `Step` names a type made before it; the compiler copies it from the assertion.
      ['stated', ['Step in shapes.ts']],
      ['named', ['Step in shapes.ts']],
    ];
    for (const [name, expected] of cases) {
      it(name, () => {
        const ours = heard(open(layer, copied), name);
        assert.deepStrictEqual(ours, heard(open(six, copied), name));
        assert.deepStrictEqual(ours, expected);
      });
    }
  });
  describe('a type printed with no place to print it for, as the library lister prints it', () => {
    // Each member's names, as a tracker hears them from TypeScript 6 (measured on 6.0.2, 22 Dec 2026, carrick#5836).
    // Printed with no enclosing node, so no name is read from a scope: each comes from the type, or from the annotation the compiler copied.
    const lister = folder({
      'mod.ts': 'export interface Server { s: 1 }\nexport interface Core<R = string> { r: R }\nexport interface Writable<W = any> { w: W }\nexport interface Transform<I = any, O = any> { i: I; o: O }\n',
      'main.ts': `import * as http from './mod';
import * as core from './mod';
declare global { namespace NodeLike { interface Stream { n: 1 } interface Writable { n: 1 } } interface Stream<T = any> { g: T } }
interface Client { c: 1 }
interface Fields { f: 1 }
type Single = { abort: Event };
interface Empty {}
type Ident = keyof Empty;
export type Core = core.Core;
export interface Held {
  make<Mos extends [Ident, unknown][] = []>(m: Mos): Mos;
  same<P>(value: unknown): value is NoInfer<P>;
  cond<T>(x: T): [T] extends [object] ? T & Fields : T;
  callback(done: ((err: Error) => void) | ((err: null, c: Client) => void)): void;
  pipe(stream: NodeLike.Stream | Stream<any>): void;
  single<K extends keyof Single>(type: K): void;
  listen<K extends keyof AbortSignalEventMap>(type: K): void;
  config: Core[];
  serve<S extends http.Server = http.Server>(s?: S): S;
  compose(stream: NodeLike.Writable | core.Writable | core.Transform | ((source: any) => void)): void;
}
export declare const held: Held;
`,
    });
    // The lister's flags (library-claims.ts PRINT_FLAGS).
    const told = (opened: Opened, name: string) => {
      const { ts, checker, source } = opened;
      const type = checker.getTypeOfSymbol(checker.getPropertyOfType(checker.getTypeAtLocation(opened.find('held')), name));
      const { AllowUniqueESSymbolType, UseAliasDefinedOutsideCurrentScope, IgnoreErrors, NoTruncation } = ts.NodeBuilderFlags;
      const heard: string[] = [];
      checker.typeToTypeNode(type, undefined, AllowUniqueESSymbolType | UseAliasDefinedOutsideCurrentScope | IgnoreErrors | NoTruncation, undefined, {
        trackSymbol(symbol: six.Symbol) {
          const meant = symbol.flags & ts.SymbolFlags.Alias ? checker.getAliasedSymbol(symbol) : symbol;
          const file = meant.declarations?.[0]?.getSourceFile();
          heard.push(`${meant.flags & ts.SymbolFlags.ValueModule ? 'module' : meant.name} in ${file ? path.basename(file.fileName) : 'none'}`);
          return false;
        },
      });
      void source;
      return [...new Set(heard)].sort();
    };
    const cases: [string, string[], string][] = [
      // An alias of `never` leaves nothing of itself on the type: the constraint is copied.
      ['make', ['Ident in main.ts', 'Mos in main.ts'], 'a constraint copied from its declaration'],
      ['same', ['NoInfer in lib.es5.d.ts', 'P in main.ts'], 'the global NoInfer'],
      ['cond', ['Fields in main.ts', 'T in main.ts'], 'a type parameter in a conditional branch'],
      ['callback', ['Client in main.ts', 'Error in lib.es5.d.ts'], 'functions of other parameter counts in a union'],
      ['pipe', ['Stream in main.ts'], 'a namespace and a global of one name'],
      ['single', ['K in main.ts', 'Single in main.ts'], 'keyof a type of one key, copied'],
      ['listen', ['AbortSignalEventMap in lib.dom.d.ts', 'K in main.ts'], 'keyof a library global, copied'],
      ['config', ['Core in main.ts'], 'an alias and the interface it names, written alike'],
      // TypeScript 6 tells of a copied `http.Server` by the module it starts with; the layer of the name it ends in. The count is the same.
      ['serve', ['S in main.ts', 'Server in mod.ts'], 'a module brought in under a name of its own'],
      // `NodeLike.Writable` is no print of the module's `Writable`: no `NodeLike` holds that one.
      ['compose', ['Transform in mod.ts', 'Writable in main.ts', 'Writable in mod.ts'], 'a namespace and a module of one name'],
    ];
    for (const [name, expected, what] of cases) {
      it(`${name}: ${what}`, () => {
        const ours = told(open(layer, lister), name);
        if (name !== 'serve') assert.deepStrictEqual(ours, told(open(six, lister), name));
        assert.deepStrictEqual(ours, expected);
      });
    }
  });
});

describe('the compiler layer says whether a symbol can be reached', () => {
  const home = folder({
    'other.ts': `export interface Shown { a: 1 }
interface Hidden { b: 1 }
interface Later { c: 1 }
export { Later as Renamed };
export default class Main { d = 1 }
export namespace Space { export interface Member { e: 1 } interface Secret { f: 1 } export declare const secret: Secret }
namespace Closed { export interface In { l: 1 } }
export declare const closed: Closed.In;
export declare const hidden: Hidden;
`,
    'ambient.d.ts': "declare module 'ambient' { export interface Inside { g: 1 } interface Kept { h: 1 } export const kept: Kept }\ninterface Everywhere { i: 1 }\n",
    'main.ts': `/// <reference path="./ambient.d.ts" />
import type { Shown } from './other';
import { closed, hidden, Space } from './other';
import { kept } from 'ambient';
export declare const shown: Shown;
export declare const later: import('./other').Renamed;
export declare const main: import('./other').default;
export declare const member: Space.Member;
export declare const inside: import('ambient').Inside;
export declare const everywhere: Everywhere;
export declare const date: Date;
interface Own { j: 1 }
export declare const own: Own;
function make() { interface Local { k: 1 } return null! as Local }
export const local = make();
export const secret = Space.secret;
export const unexported = hidden;
export const shut = closed;
export const ambient = kept;
`,
  });
  const read = (opened: Opened) =>
    ['shown', 'later', 'main', 'member', 'inside', 'everywhere', 'date', 'own', 'local', 'secret', 'unexported', 'shut', 'ambient'].map((name) => {
      const at = opened.all.find((node) => opened.ts.isVariableDeclaration(node) && node.name.getText(opened.source) === name) as six.VariableDeclaration;
      const { symbol } = opened.checker.getTypeAtLocation(at.name);
      return [name, symbol.name, opened.checker.isSymbolAccessible(symbol, opened.source, opened.ts.SymbolFlags.Type, false).accessibility === 0];
    });
  it('as TypeScript 6 does', () => {
    const said = read(open(layer, home));
    assert.deepStrictEqual(said, read(open(six, home)));
    assert.deepStrictEqual([...new Set(said.map((each) => each[2]))].sort(), [false, true]);
  });
});

// ---- errors and options

describe('the compiler layer reports as TypeScript 6 does', () => {
  it('gives the chain of a message, and the text of it', () => {
    const home = folder({ 'main.ts': "interface Want { a: { b: string } }\nexport const x: Want = { a: { b: 1 } } as { a: { b: number } };\nexport const y: string = 1;\n" });
    const read = (opened: Opened) =>
      opened.program.getSemanticDiagnostics(opened.source).map((each) => [JSON.parse(JSON.stringify(each.messageText, (key, value) => (key === 'canonicalHead' ? undefined : value))), opened.ts.flattenDiagnosticMessageText(each.messageText, '\n')]);
    const said = read(open(layer, home));
    assert.deepStrictEqual(said, read(open(six, home)));
    assert.strictEqual(typeof said[1][0], 'string');
    assert.ok(said[0][0].next.length > 0);
  });

  const { ScriptTarget: Target, ModuleKind: Module, ModuleResolutionKind: Resolution } = six;
  const GRID: Record<string, six.CompilerOptions> = {
    'ES5 and its library': { target: Target.ES5 },
    AMD: { module: Module.AMD },
    System: { module: Module.System },
    UMD: { module: Module.UMD },
    'Node10 resolution': { module: Module.CommonJS, moduleResolution: Resolution.Node10 },
    'Classic resolution': { module: Module.AMD, moduleResolution: Resolution.Classic },
    downlevelIteration: { target: Target.ES5, downlevelIteration: true },
    'alwaysStrict off': { alwaysStrict: false },
    outFile: { module: Module.AMD, outFile: 'all.js' },
    'interop off': { esModuleInterop: false, allowSyntheticDefaultImports: false },
  };
  for (const [name, set] of Object.entries(GRID)) {
    it(`has no error for a removed option: ${name}`, () => {
      const home = folder({ 'main.ts': "import { a } from './a';\nexport const kept = a;\nexport const list = [1, 2].map((each) => each);\nexport const late = [1].at(0);\n", 'a.ts': 'export const a = { one: 1 };\n' });
      const read = (opened: Opened) => ({
        types: ['kept', 'list', 'late'].map((each) => show(opened, opened.checker.getTypeAtLocation(opened.find(each)))),
        errors: opened.program.getSemanticDiagnostics(opened.source).map((each) => each.code),
      });
      const options = { module: undefined, moduleResolution: undefined, target: undefined, ignoreDeprecations: '6.0', ...set };
      const opened = open(layer, home, 'main.ts', options);
      assert.deepStrictEqual(opened.program.getOptionsDiagnostics().map((each) => each.messageText), []);
      assert.deepStrictEqual(read(opened), read(open(six, home, 'main.ts', options)));
    });
  }
  it('derives each unset option as TypeScript 6 does', () => {
    const computed = (ts: Compiler) => (ts as any).computedOptions;
    const names = Object.keys(computed(layer));
    assert.ok(names.includes('target') && names.includes('strictNullChecks'));
    const sets: six.CompilerOptions[] = [{}, { strict: false }, { strict: true, noImplicitAny: false }, { alwaysStrict: false }, { esModuleInterop: false }, { resolveJsonModule: true }];
    for (const target of [undefined, Target.ES5, Target.ES2015, Target.ES2021, Target.ES2022, Target.ESNext]) sets.push({ target });
    for (const module of [Module.CommonJS, Module.ES2015, Module.ESNext, Module.Node16, Module.NodeNext, Module.Preserve, Module.AMD]) {
      sets.push({ module });
      for (const moduleResolution of [Resolution.Node10, Resolution.Node16, Resolution.NodeNext, Resolution.Bundler]) sets.push({ module, moduleResolution });
    }
    for (const options of sets) {
      const values = (ts: Compiler) => names.map((each) => [each, computed(ts)[each].computeValue(options)]);
      assert.deepStrictEqual(values(layer), values(six), JSON.stringify(options));
    }
  });
  it('numbers the options as TypeScript 6 does', () => {
    for (const name of ['ScriptTarget', 'ModuleKind', 'ModuleResolutionKind', 'JsxEmit', 'NewLineKind'] as const) {
      for (const [key, value] of Object.entries(six[name])) if (Number.isNaN(Number(key))) assert.strictEqual((layer[name] as any)[key], value, `${name}.${key}`);
    }
  });
  it('reads the members of a computed type', () => {
    const home = folder({ 'main.ts': "type Column = 'id' | 'name' | 'createdAt';\ntype ValueOf<K extends Column> = K extends 'createdAt' ? Date : string;\nexport declare const held: { [K in Column]: ValueOf<K> };\n" });
    const read = (opened: Opened) => {
      const properties = opened.checker.getTypeAtLocation(opened.find('held')).getProperties();
      return properties.map((each: six.Symbol) => [each.name, show(opened, opened.checker.getTypeOfSymbol(each))]);
    };
    const said = read(open(layer, home));
    assert.deepStrictEqual(said, read(open(six, home)));
    // In the order of the union it maps, which TypeScript 7 sorts and TypeScript 6 sorts only by option.
    assert.deepStrictEqual(said, [['createdAt', 'Date'], ['id', 'string'], ['name', 'string']]);
  });
  it('resolves a conditional over an open parameter to unknown where nothing can be named', () => {
    const home = folder({ 'main.ts': 'declare function parse<J = any>(): Promise<J>;\nexport const held = parse;\n' });
    const read = (opened: Opened) => {
      const { checker, ts, source } = opened;
      const awaited = checker.getAwaitedType(checker.getTypeAtLocation(opened.find('held')).getCallSignatures()[0].getReturnType());
      const heard: string[] = [];
      checker.typeToTypeNode(awaited, source, ts.NodeBuilderFlags.NoTruncation | ts.NodeBuilderFlags.InTypeAlias, undefined, {
        trackSymbol(symbol: six.Symbol, at: six.Node, meaning: number) {
          if (checker.isSymbolAccessible(symbol, at, meaning, false).accessibility !== 0) heard.push(symbol.name);
          return false;
        },
      });
      return [...new Set(heard)].sort();
    };
    // The engine writes `unknown` for a type that names what its reader cannot.
    const unreachable = read(open(layer, home));
    assert.deepStrictEqual(unreachable, read(open(six, home)));
    assert.ok(unreachable.includes('J'));
  });
});
