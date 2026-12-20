/**
 * `ts.transform` on the compiler layer (src/ts7/transform.ts): the engine
 * orders the members of a union by running it over a type node the checker
 * built. What it returns is compared with TypeScript 6's, as printed text,
 * over the same types: a node the layer builds is stored in the library store
 * by its print.
 *
 * In the `ts7-layer` shards `typescript` is the layer itself, so the
 * comparison is of the layer with itself there and proves nothing; the other
 * shards hold it.
 */

import { describe, it, before, after } from 'node:test';
import * as assert from 'node:assert';
import * as fs from 'node:fs';
import * as os from 'node:os';
import * as path from 'node:path';
import six from 'typescript';
import layer from '../src/ts7/index.js';
import { NotAnswered } from '../src/ts7/syntax.js';

type Compiler = typeof six;

// Variables, not aliases: the checker prints a type that has an alias by its name.
const SOURCE = `export declare const Shape: { kind: 'square' | 'circle' | 'blob'; tags: ('b' | 'a')[]; make: (input: 'y' | 'x') => 'q' | 'p'; maybe?: string | undefined };
export declare const Plain: { id: number; name: string };
export declare const Pair: [first: 'b' | 'a', second: number];
export declare const Cond: <T>(input: T) => T extends string ? 'b' | 'a' : 'd' | 'c';
export declare const Ref: Array<'two' | 'one'> | { id: number; name: string };
`;
const NAMES = ['Shape', 'Plain', 'Pair', 'Ref', 'Cond'];

let root: string;
before(() => {
  root = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), 'carrick-ts7-transform-')));
  fs.writeFileSync(path.join(root, 'types.ts'), SOURCE);
});
after(() => fs.rmSync(root, { recursive: true, force: true }));

/** The type node the checker builds for each alias of the source, by name. */
function built(ts: Compiler): Record<string, six.TypeNode> {
  const file = path.join(root, 'types.ts');
  const program = ts.createProgram([file], {
    target: ts.ScriptTarget.ES2022,
    module: ts.ModuleKind.ESNext,
    moduleResolution: ts.ModuleResolutionKind.Bundler,
    strict: true,
    skipLibCheck: true,
    types: [],
    // What TypeScript 7 always does: a union's members are in one order, whatever was read first.
    stableTypeOrdering: true,
  } as six.CompilerOptions);
  const checker = program.getTypeChecker();
  const source = program.getSourceFile(file)!;
  const flags = ts.NodeBuilderFlags.NoTruncation | ts.NodeBuilderFlags.IgnoreErrors;
  return Object.fromEntries(
    NAMES.map((name) => {
      const statement = source.statements.find((s) => ts.isVariableStatement(s) && (s.declarationList.declarations[0].name as six.Identifier).text === name) as six.VariableStatement;
      return [name, checker.typeToTypeNode(checker.getTypeAtLocation(statement.declarationList.declarations[0].name), undefined, flags)!];
    })
  );
}

const print = (ts: Compiler, node: six.Node | undefined): string =>
  node === undefined ? '<none>' : ts.createPrinter({ removeComments: true }).printNode(ts.EmitHint.Unspecified, node, undefined as unknown as six.SourceFile);

/** The union orderer of `library-claims.ts`, by the print of each member. */
const orderUnions = (ts: Compiler) => (context: six.TransformationContext) => (top: six.Node) => {
  const visit = (child: six.Node): six.Node => {
    const next = ts.visitEachChild(child, visit, context);
    if (!ts.isUnionTypeNode(next)) return next;
    const keyed = next.types.map((member) => ({ member, key: print(ts, member) }));
    keyed.sort((a, b) => (a.key < b.key ? -1 : a.key > b.key ? 1 : 0));
    return ts.factory.updateUnionTypeNode(next, ts.factory.createNodeArray(keyed.map(({ member }) => member)));
  };
  return ts.visitNode(top, visit) as six.Node;
};

/** What `ts.transform` gives for each alias with these transformers: the print of each transformed node. */
const run = (ts: Compiler, transformers: (ts: Compiler) => ((context: six.TransformationContext) => (node: six.Node) => six.Node)[]) =>
  Object.fromEntries(
    Object.entries(built(ts)).map(([name, node]) => {
      const result = ts.transform(node, transformers(ts));
      const printed = result.transformed.map((one) => print(ts, one));
      result.dispose();
      return [name, printed];
    })
  );

describe('ts.transform on the compiler layer says what TypeScript 6 says', () => {
  it('for the union orderer the engine runs: every union sorted, at every depth', () => {
    const want = run(six, (ts) => [orderUnions(ts)]);
    assert.deepStrictEqual(want.Shape, ['{ kind: "blob" | "circle" | "square"; tags: ("a" | "b")[]; make: (input: "x" | "y") => "p" | "q"; maybe?: string | undefined; }']);
    // A union inside a conditional type is ordered too.
    assert.ok(want.Cond[0].includes('"a" | "b"') && want.Cond[0].includes('"c" | "d"'), want.Cond[0]);
    assert.deepStrictEqual(run(layer as Compiler, (ts) => [orderUnions(ts)]), want);
  });

  it('for a replaced node and a dropped one, a root that is replaced, and two transformers in a chain', () => {
    const replaceKeywords = (ts: Compiler) => (context: six.TransformationContext) => (top: six.Node) => {
      const visit = (node: six.Node): six.Node => {
        if (node.kind === ts.SyntaxKind.StringKeyword) return ts.factory.createKeywordTypeNode(ts.SyntaxKind.NumberKeyword);
        return ts.visitEachChild(node, visit, context);
      };
      return visit(top);
    };
    const dropLiterals = (ts: Compiler) => (context: six.TransformationContext) => (top: six.Node) => {
      const visit = (node: six.Node): six.Node | undefined => {
        if (ts.isLiteralTypeNode(node) && ts.isStringLiteral(node.literal) && node.literal.text === 'b') return undefined;
        return ts.visitEachChild(node, visit as any, context);
      };
      return visit(top)!;
    };
    const wrapRoot = (ts: Compiler) => () => (top: six.Node) => ts.factory.createArrayTypeNode(top as six.TypeNode);
    for (const transformers of [[replaceKeywords], [dropLiterals], [wrapRoot], [replaceKeywords, dropLiterals, wrapRoot]]) {
      const want = run(six, (ts) => transformers.map((make) => make(ts)));
      const got = run(layer as Compiler, (ts) => transformers.map((make) => make(ts)));
      assert.deepStrictEqual(got, want);
    }
    const dropped = run(six, (ts) => [dropLiterals(ts)]);
    assert.ok(!dropped.Pair[0].includes('"b"') && dropped.Pair[0].includes('"a"'), dropped.Pair[0]);
    assert.ok(run(six, (ts) => [replaceKeywords(ts)]).Plain[0].includes('name: number'));
  });

  it('for a node nothing changes, which is the same node, and for a source that is a list', () => {
    const same = (ts: Compiler) => {
      const nodes = built(ts);
      const identity = () => (top: six.Node) => ts.visitEachChild(top, (child) => child, undefined as any);
      const one = ts.transform(nodes.Plain, [identity]);
      const many = ts.transform([nodes.Plain, nodes.Pair], [orderUnions(ts)]);
      return [one.transformed[0] === nodes.Plain, many.transformed.map((node) => print(ts, node)), one.diagnostics, many.transformed.length];
    };
    assert.deepStrictEqual(same(layer as Compiler), same(six));
    assert.strictEqual(same(six)[0], true);
  });

  it('for the context a transformer is given, the result it hands back and what a disposed one says', () => {
    const read = (ts: Compiler) => {
      const nodes = built(ts);
      let seen: unknown[] = [];
      const options = { strict: true };
      const result = ts.transform(
        nodes.Plain,
        [
          (context) => {
            (context as any).addDiagnostic({ messageText: 'noted' });
            seen = [context.factory === ts.factory, context.getCompilerOptions()];
            return (node) => node;
          },
        ],
        options
      );
      const before = [result.diagnostics?.length, result.isEmitNotificationEnabled!(nodes.Plain), result.substituteNode!(ts.EmitHint.Unspecified, nodes.Plain) === nodes.Plain];
      const emitted: unknown[] = [];
      result.emitNodeWithNotification!(ts.EmitHint.Unspecified, nodes.Plain, (hint, node) => emitted.push([hint, node === nodes.Plain]));
      result.dispose();
      result.dispose();
      const after = result.transformed.length;
      let late: unknown;
      try {
        result.substituteNode!(ts.EmitHint.Unspecified, nodes.Plain);
      } catch (error) {
        late = (error as Error).constructor.name;
      }
      return { seen, before, emitted, after, late };
    };
    const want = read(six);
    assert.deepStrictEqual(want.seen, [true, { strict: true }]);
    assert.deepStrictEqual(read(layer as Compiler), want);
  });

  it('for a kind a visitor is asked to keep: TypeScript 6 checks it in a debug build only', () => {
    const check = (ts: Compiler) => print(ts, ts.visitNode(built(ts).Plain, (node) => node, ts.isIdentifier));
    assert.deepStrictEqual(check(layer as Compiler), check(six));
  });
});

describe('what the compiler layer does not answer of ts.transform keeps throwing', () => {
  const nodes = () => built(layer as Compiler);
  const transformWith = (use: (context: any) => unknown) => layer.transform(nodes().Plain, [(context: any) => (node: any) => (use(context), node)]);

  it('the parts of the context that serve an emit', () => {
    for (const name of ['startLexicalEnvironment', 'endLexicalEnvironment', 'hoistVariableDeclaration', 'requestEmitHelper', 'enableSubstitution', 'getEmitResolver']) {
      assert.throws(() => transformWith((context) => context[name]()), NotAnswered, name);
    }
    assert.throws(() => transformWith((context) => (context.onSubstituteNode = () => 1)), NotAnswered);
    assert.throws(() => transformWith((context) => context.onEmitNode), NotAnswered);
  });

  it('a visitor that hands back a list, and each argument TypeScript 7 does not take', () => {
    const node: any = nodes().Ref;
    assert.throws(() => layer.visitEachChild(node, () => [] as any), NotAnswered);
    assert.throws(() => layer.visitNode(node, () => [node] as any), NotAnswered);
    assert.throws(() => layer.visitNode(node, (n: any) => n, undefined, () => node), NotAnswered);
    assert.throws(() => layer.visitEachChild(node, (n: any) => n, undefined, () => undefined), NotAnswered);
    assert.throws(() => layer.visitNodes(node.types, (n: any) => n, undefined, 1), NotAnswered);
  });
});
