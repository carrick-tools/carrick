/**
 * What the compiler layer's types say of the declarations that make them: the
 * type parameters of a generic class or interface (`target.typeParameters`,
 * which a verifier reads to count a reference's arguments) and the root of a
 * conditional type (`root.inferTypeParameters`, which says whether it infers).
 * Compared with TypeScript 6 over one small program.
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

type Compiler = typeof six;

const SOURCE = `export interface Box<T, U = string> { value: T; other: U }
export declare class Holder<A> { held: A; make<B>(input: B): Box<A, B> }
export interface Flat { id: number }
export type Infers<C> = C extends { ctx: infer X } ? X : { strict: string };
export type Plain<C> = C extends string ? 1 : 2;
export declare const kept: string | number;
export declare const box: Box<number>;
export declare const holder: Holder<string>;
export declare const flat: Flat;
export declare const tuple: [first: string, second: number];
export declare const list: Array<string>;
export declare function infers<C>(options: { id: C } & Infers<C>): void;
export declare function plain<C>(options: { id: C } & Plain<C>): void;
`;

let root: string;
before(() => {
  root = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), 'carrick-ts7-type-reads-')));
  fs.writeFileSync(path.join(root, 'types.ts'), SOURCE);
});
after(() => fs.rmSync(root, { recursive: true, force: true }));

function read(ts: Compiler) {
  const file = path.join(root, 'types.ts');
  const program = ts.createProgram([file], {
    target: ts.ScriptTarget.ES2022,
    module: ts.ModuleKind.ESNext,
    moduleResolution: ts.ModuleResolutionKind.Bundler,
    strict: true,
    skipLibCheck: true,
    types: [],
  });
  const checker = program.getTypeChecker();
  const source = program.getSourceFile(file)!;
  const exported = (name: string) => checker.getExportsOfModule(checker.getSymbolAtLocation(source)!).find((symbol) => symbol.name === name)!;
  const names = (types: readonly six.Type[] | undefined) => types?.map((type) => checker.typeToString(type));
  const declared = (name: string) => {
    const type = checker.getTypeOfSymbol(exported(name)) as six.TypeReference;
    const target = type.target as six.GenericType | undefined;
    return {
      arguments: names(checker.getTypeArguments(type)),
      typeParameters: names(target?.typeParameters),
      outer: names(target?.outerTypeParameters),
      local: names(target?.localTypeParameters),
      thisType: target?.thisType === undefined ? undefined : checker.typeToString(target.thisType),
    };
  };
  const conditional = (name: string) => {
    const signature = checker.getTypeOfSymbol(exported(name)).getCallSignatures()[0];
    const parameter = checker.getTypeOfSymbol(signature.getParameters()[0]);
    const part = (parameter as six.IntersectionType).types.find((one) => one.flags & ts.TypeFlags.Conditional) as six.ConditionalType;
    const found = part.root;
    return {
      node: ts.SyntaxKind[found.node.kind],
      checkType: checker.typeToString(found.checkType),
      extendsType: checker.typeToString(found.extendsType),
      isDistributive: found.isDistributive,
      infers: names(found.inferTypeParameters),
      outer: names(found.outerTypeParameters),
    };
  };
  return {
    tuple: () => declared('tuple'),
    box: declared('box'),
    holder: declared('holder'),
    flat: declared('flat'),
    list: declared('list'),
    infers: conditional('infers'),
    plain: conditional('plain'),
  };
}

describe('the compiler layer reads the declarations of a type as TypeScript 6 does', () => {
  it('the type parameters of a generic class or interface, and none for one that is not generic', () => {
    const want = read(six);
    assert.deepStrictEqual(want.box.typeParameters, ['T', 'U']);
    assert.deepStrictEqual(want.holder.typeParameters, ['A']);
    assert.strictEqual(want.flat.typeParameters, undefined);
    // A library class declares its own.
    assert.deepStrictEqual(want.list.typeParameters, ['T']);
    const got = read(layer as Compiler);
    assert.deepStrictEqual([got.box, got.holder, got.flat, got.list], [want.box, want.holder, want.flat, want.list]);
  });

  it('and does not answer a tuple, whose target declares one for each element in TypeScript 6 and none in TypeScript 7', { skip: (six as unknown) === layer && 'the layer is the typescript here' }, () => {
    assert.strictEqual(read(six).tuple().typeParameters?.length, 2);
    assert.throws(() => read(layer as Compiler).tuple(), /does not answer a tuple's type parameters/);
  });

  it('the root of a conditional type: what it infers, what it checks, and where it is declared', () => {
    const want = read(six);
    assert.deepStrictEqual(want.infers.infers, ['X']);
    assert.strictEqual(want.plain.infers, undefined);
    const got = read(layer as Compiler);
    assert.deepStrictEqual([got.infers, got.plain], [want.infers, want.plain]);
  });
});
