/**
 * The compiler layer (src/ts7): the `typescript` package answered by the
 * native compiler. What it says is compared with TypeScript 6 over one small
 * program, and what it asks is counted.
 *
 * In the `tsrs-judge` shard the same tests run on tsrs. In the `ts7-layer`
 * shards `typescript` is the layer itself, so the comparison is of the layer
 * with itself there and proves nothing; the other shards hold it.
 */

import { describe, it, before, after } from 'node:test';
import * as assert from 'node:assert';
import * as fs from 'node:fs';
import * as os from 'node:os';
import * as path from 'node:path';
import { createRequire } from 'node:module';
import six from 'typescript';
import layer from '../src/ts7/index.js';
import { asked } from '../src/ts7/session.js';
import { nativeOf } from '../src/ts7/values.js';
import { SIDECAR_PATH } from './helpers.js';

const FILES: Record<string, string> = {
  'tsconfig.json': JSON.stringify({
    compilerOptions: { target: 'ES2022', module: 'commonjs', moduleResolution: 'node', strict: true, skipLibCheck: true, types: ['host'] },
    include: ['src'],
  }),
  'package.json': JSON.stringify({ name: 'probe', version: '1.0.0', dependencies: { paged: '1.0.0' } }),
  // Under `exports` a resolver that reads the map finds another file than one that does not.
  'node_modules/paged/package.json': JSON.stringify({
    name: 'paged',
    version: '1.0.0',
    types: './index.d.ts',
    exports: { '.': { types: './other.d.ts' } },
  }),
  'node_modules/paged/index.d.ts': 'export interface Page<T> { items: T[]; next?: string }\n',
  'node_modules/paged/other.d.ts': 'export interface Page<T> { wrong: T }\n',
  'node_modules/@types/host/index.d.ts': 'declare const hostName: string;\n',
  'src/model.ts': `import type { Page } from 'paged';
export interface Person { id: number; name: string; email?: string }
export type Shape = { kind: 'circle'; r: number } | { kind: 'square'; side: number };
export type Unwrap<T> = T extends Promise<infer U> ? U : T;
export type Flags = { [K in keyof Person]: boolean };
export type Pair = readonly [first: string, second?: number];
export enum Level { Low, High = 5 }
export class Store<T extends { id: number }> {
  private readonly all: T[] = [];
  find(id: number): T | undefined { return this.all.find((one) => one.id === id); }
  page(): Page<T> { return { items: this.all }; }
}
export function area(shape: Shape): number { return shape.kind === 'circle' ? shape.r : shape.side; }
`,
  'src/use.ts': `import { area, Level, Store, type Flags, type Pair, type Person, type Unwrap } from './model';
declare global { interface ProbeHost { carrick: string } }
namespace Local { export const inner = { deep: [1, 2, 3] as const }; }
const store = new Store<Person>();
const found = store.find(1);
const { items, next } = store.page();
const names = items.map(({ name, ...rest }) => ({ name, rest }));
const later = async () => ({ found, level: Level.High });
const value: Unwrap<ReturnType<typeof later>> = { found, level: Level.High };
const flags: Flags = { id: true, name: false };
const pair: Pair = ['a', 1];
const size = area({ kind: 'circle', r: 2 });
const picked = found?.email ?? hostName;
const text = \`\${picked}:\${size}\`;
const keyed = { [text]: value, flags, pair, names, next, inner: Local.inner };
export const all = Object.entries(keyed);
export const loose: any = JSON.parse(text);
`,
};

let root: string;
before(() => {
  root = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), 'carrick-ts7-layer-')));
  for (const [rel, text] of Object.entries(FILES)) {
    fs.mkdirSync(path.dirname(path.join(root, rel)), { recursive: true });
    fs.writeFileSync(path.join(root, rel), text);
  }
});
after(() => fs.rmSync(root, { recursive: true, force: true }));

type Compiler = typeof six;
const program = (ts: Compiler) => {
  const read = ts.readConfigFile(path.join(root, 'tsconfig.json'), ts.sys.readFile);
  const { options } = ts.parseJsonConfigFileContent({ ...read.config, files: ['src/use.ts'], include: undefined }, ts.sys, root, undefined, path.join(root, 'tsconfig.json'));
  // Two things TypeScript 7 always does: a union's members are in one order
  // whatever was read first, and `node` resolution is said to be old.
  return ts.createProgram([path.join(root, 'src/use.ts')], { ...options, stableTypeOrdering: true, ignoreDeprecations: '6.0' });
};
const nodesOf = (ts: Compiler, file: six.SourceFile): six.Node[] => {
  const nodes: six.Node[] = [];
  const visit = (node: six.Node) => {
    nodes.push(node);
    ts.forEachChild(node, visit);
  };
  ts.forEachChild(file, visit);
  return nodes;
};

/** What a compiler says of every node of both files: its kind and place, its type's print, its symbol and where that is declared. */
function read(ts: Compiler): string[] {
  const built = program(ts);
  const checker = built.getTypeChecker();
  const printer = ts.createPrinter({ removeComments: true });
  const flags = ts.NodeBuilderFlags.NoTruncation | ts.NodeBuilderFlags.IgnoreErrors;
  // The default library is each compiler's own, so a place in it is its file.
  const placeOf = (d: six.Node) => {
    const name = path.basename(d.getSourceFile().fileName);
    return name.startsWith('lib.') ? name : `${name}:${d.getStart()}`;
  };
  return ['src/model.ts', 'src/use.ts'].flatMap((rel) => {
    const file = built.getSourceFile(path.join(root, rel))!;
    return nodesOf(ts, file).map((node) => {
      const at = `${rel}:${node.getStart(file)}-${node.end} ${ts.SyntaxKind[node.kind]}`;
      const symbol = ts.isIdentifier(node) ? checker.getSymbolAtLocation(node) : undefined;
      const declared = symbol?.declarations?.map(placeOf).join(',');
      const type = ts.isExpression(node) || ts.isTypeNode(node) ? checker.getTypeAtLocation(node) : undefined;
      const print = type && printer.printNode(ts.EmitHint.Unspecified, checker.typeToTypeNode(type, undefined, flags)!, file);
      const shape = type && [type.isUnion(), type.isLiteral(), type.getProperties().length, type.getCallSignatures().length];
      return `${at} | ${symbol?.name ?? '-'} @ ${declared ?? '-'} | ${print ?? '-'} | ${shape ?? '-'}`;
    });
  });
}

describe('the compiler layer says what TypeScript 6 says', () => {
  it('of every node of a program: place, symbol, declaration, type and print', () => {
    const want = read(six);
    const got = read(layer as Compiler);
    assert.ok(want.length > 400 && want.some((line) => line.includes('Page<Person>')), `the program is read: ${want.length} nodes`);
    assert.deepStrictEqual(got, want);
  });

  it('of the tree of every file of the engine: kinds, places, children and the members that hold nodes', () => {
    const engineSource = path.join(path.dirname(SIDECAR_PATH), '..', '..', 'src');
    const files = fs.readdirSync(engineSource, { recursive: true, encoding: 'utf8' }).filter((file) => file.endsWith('.ts'));
    // Forms the engine's own source has none of.
    const forms = `interface A extends N.B<string>, C { m?(): void; readonly p?: 1 }
      const [, second] = list; class D<T = string> extends E<T> { q!: T; r?: T }
      declare global { var g: number } @deco() abstract class F { accessor a = 1 }`;
    const texts = [...files.map((file) => fs.readFileSync(path.join(engineSource, file), 'utf8')), forms];
    // By TypeScript 6's name: it has two for some kinds.
    const kind = (ts: Compiler, node: six.Node) => six.SyntaxKind[(six.SyntaxKind as any)[ts.SyntaxKind[node.kind]]];
    const held = (ts: Compiler, node: any) =>
      ['name', 'expression', 'questionToken', 'exclamationToken', 'default', 'initializer', 'type', 'body', 'constraint']
        .filter((member) => node[member]?.kind !== undefined && node[member].parent !== undefined)
        .map((member) => `${member} ${kind(ts, node[member])}`);
    const tree = (ts: Compiler, text: string) => {
      const file = ts.createSourceFile('/a.ts', text, ts.ScriptTarget.ESNext, true);
      return nodesOf(ts, file).map((node) => `${kind(ts, node)} ${node.getStart(file)}-${node.end} ${held(ts, node)}`);
    };
    let nodes = 0;
    for (const text of texts) {
      const want = tree(six, text);
      nodes += want.length;
      // Compared as text first: a file's whole list is a long thing to print.
      const got = tree(layer as Compiler, text);
      const at = want.findIndex((line, i) => line !== got[i]);
      assert.deepStrictEqual([got[at], got.length], [want[at], want.length]);
    }
    assert.ok(nodes > 100_000, `${nodes} nodes`);
  });

  it('of the arguments of a scanner and of the nodes TypeScript 7 makes another way', () => {
    const read = (ts: Compiler) => {
      const scanner = ts.createScanner(ts.ScriptTarget.Latest, true, ts.LanguageVariant.Standard, "type A = 'x' | `a${1}` /* gone */ ;");
      const tokens: unknown[] = [];
      for (let token = scanner.scan(); token !== ts.SyntaxKind.EndOfFileToken; token = scanner.scan()) {
        tokens.push([ts.SyntaxKind[token], scanner.getTokenStart(), scanner.getTokenEnd(), scanner.getTokenValue()]);
        if (tokens.length === 20) break;
      }
      const file = ts.createSourceFile('m.d.ts', 'declare module "m" { const a: 1; }', ts.ScriptTarget.Latest, true);
      const declared = file.statements[0] as six.ModuleDeclaration;
      const updated = ts.factory.updateModuleDeclaration(declared, declared.modifiers, ts.factory.createStringLiteral('n', true), declared.body);
      const print = (node: six.Node) => ts.createPrinter({ removeComments: true }).printNode(ts.EmitHint.Unspecified, node, file).replace(/\s+/g, ' ');
      return { tokens, printed: [print(updated), print(ts.factory.createStringLiteral("a'b", false)), print(ts.factory.createIdentifier('a'))] };
    };
    const expected = read(six);
    assert.deepStrictEqual([expected.tokens.length, expected.printed[0]], [9, "declare module 'n' { const a: 1; }"]);
    assert.deepStrictEqual(read(layer as Compiler), expected);
    const file = layer.createSourceFile('a.ts', 'let a; let b;', layer.ScriptTarget.Latest, true);
    assert.throws(() => layer.factory.updateSourceFile(file, []), /does not answer ts.factory.updateSourceFile yet/);
  });

  it('marks `declare global` and a namespace, which TypeScript 7 does not', () => {
    const flagsOf = (ts: any) =>
      program(ts)
        .getSourceFile(path.join(root, 'src/use.ts'))!
        .statements.filter((s) => ts.isModuleDeclaration(s))
        .map((s) => [(s.flags & ts.NodeFlags.GlobalAugmentation) !== 0, (s.flags & ts.NodeFlags.Namespace) !== 0]);
    assert.deepStrictEqual(flagsOf(layer), [[true, false], [false, true]]);
  });
});

describe('the compiler layer asks little', () => {
  it('reads a file that is walked in a few requests, and the same question never twice', () => {
    const built = program(layer as Compiler);
    const file = built.getSourceFile(path.join(root, 'src/use.ts'))!;
    const own = built.getTypeChecker();
    const names = nodesOf(layer as Compiler, file).filter((node) => layer.isIdentifier(node));
    assert.ok(names.length > 60, `${names.length} names`);
    const start = asked.requests;
    for (const name of names) own.getSymbolAtLocation(name);
    // Eight single questions say that the file is walked; the rest is one request.
    assert.ok(asked.requests - start <= 10, `${asked.requests - start} requests for ${names.length} names`);
    const askAll = () => {
      for (const name of names) {
        const type = own.getTypeAtLocation(name);
        own.getSymbolAtLocation(name);
        own.getApparentType(type);
        own.getSignaturesOfType(type, layer.SignatureKind.Call);
        own.typeToString(type);
        own.getIndexInfoOfType(type, layer.IndexKind.String);
        (own as any).getPromisedTypeOfPromise(type);
      }
      return asked.requests;
    };
    const asking = askAll();
    assert.ok(asking > start);
    assert.strictEqual(askAll(), asking);
  });
});

describe('a question the compiler refuses', () => {
  it('is put once more, then fails alone', () => {
    const built: any = program(layer as Compiler);
    const checker = built.getTypeChecker();
    const file = built.getSourceFile(path.join(root, 'src/use.ts'));
    const size = file.statements.find((s: any) => s.declarationList?.declarations[0].name.text === 'size').declarationList.declarations[0];
    const type = checker.getTypeAtLocation(size.name);
    const before = { ...asked };
    // The compiler fails on the type arguments of a type that has none; the layer's own checker does not put that question.
    assert.throws(() => built.nativeChecker.getTypeArguments(nativeOf(type)));
    assert.deepStrictEqual([asked.refused - before.refused, asked.starts - before.starts], [2, 0]);
    assert.deepStrictEqual(checker.getTypeArguments(type), []);
    assert.strictEqual(checker.typeToString(checker.getTypeAtLocation(size.initializer)), 'number');
  });
});

/** Names this PR leaves unanswered, each with the job whose PR brings it. A call of one throws. */
const LATER = [
  'getEmitModuleResolutionKind', // modules
  'getFileMatcherPatterns', // config files
  'getOutputFileNames', // capture
  'matchFiles', // config files
  'resolveTypeReferenceDirective', // modules
  'transform', // capture
];

describe('the compiler layer answers every name the engine uses', () => {
  const engine = path.dirname(SIDECAR_PATH);
  const sources = (dir: string): string[] =>
    fs.readdirSync(dir, { withFileTypes: true }).flatMap((entry) => {
      const at = path.join(dir, entry.name);
      if (entry.isDirectory()) return entry.name === 'ts7' ? [] : sources(at);
      return entry.name.endsWith('.js') ? [fs.readFileSync(at, 'utf8')] : [];
    });
  const require = createRequire(import.meta.url);
  const text = [...sources(engine), fs.readFileSync(require.resolve('ts-morph'), 'utf8'), fs.readFileSync(require.resolve('@ts-morph/common'), 'utf8')].join('\n');
  const inSix = six as unknown as Record<string, any>;

  it('and fails loudly at the ones still to come', () => {
    const used = new Set([...text.matchAll(/\bts\.([A-Za-z]\w*)/g)].map((match) => match[1]).filter((name) => name in inSix));
    assert.ok(used.size > 150, `${used.size} names`);
    assert.deepStrictEqual([...used].filter((name) => layer[name] === undefined).sort(), []);
    for (const name of LATER) assert.throws(() => layer[name](), /does not answer/, name);
  });

  it('and every enum member, each with a number of its own', () => {
    const missing = [...text.matchAll(/\bts\.([A-Z]\w*)\.([A-Z]\w*)\b/g)]
      .filter(([, name, member]) => typeof inSix[name]?.[member] === 'number' && typeof layer[name]?.[member] !== 'number')
      .map(([, name, member]) => `${name}.${member}`);
    assert.deepStrictEqual([...new Set(missing)].sort(), []);
    const kinds = ['CommaListExpression', 'JSDocMemberName', 'JSDocTag', 'JSDocUnknownType'].map((name) => layer.SyntaxKind[name]);
    assert.strictEqual(new Set(kinds).size, kinds.length);
  });
});
