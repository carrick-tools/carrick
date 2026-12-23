/**
 * The compiler's types, symbols and signatures, as the objects TypeScript 6
 * hands out.
 *
 * Each belongs to one program and is made once for it (`Values`), so two
 * questions about the same type give the same object, as the engine compares
 * them. A member that is a question to the compiler is asked when it is first
 * read and kept: a program never changes, so neither does its answer.
 */

import type * as native from 'typescript-native/sync';
import { apiModule } from './session.js';
import { NotAnswered, ts } from './syntax.js';

const { TypeFlags, ObjectFlags } = ts;
const { RemoteNode } = apiModule('api/node/node.generated.js');

/** A program's way between its own values and the layer's. */
export interface Values {
  /** The layer's value for one of the compiler's: a type, a symbol, a signature, a node, or a list of them. */
  wrap(value: any): any;
  /** The compiler's value for one of the layer's. */
  unwrap(value: any): any;
  checker: any;
  /** The compiler's own checker, which its symbols read their comments through. */
  nativeChecker: any;
  /** Added to the number of each type, which the compiler counts anew in every program. */
  firstId: number;
}

/** Answers kept by question, on the object they are about. */
class Asked {
  readonly #answers = new Map<string, unknown>();
  protected ask<T>(question: string, put: () => T): T {
    if (!this.#answers.has(question)) this.#answers.set(question, put());
    return this.#answers.get(question) as T;
  }
}

/** TypeScript 6 says "none" with undefined where TypeScript 7 says it with an empty list. */
const orNone = <T>(list: T[] | undefined): T[] | undefined => (list?.length ? list : undefined);
/** The name both compilers give the symbol of an instantiation expression's type. */
const INSTANTIATION_EXPRESSION = '__instantiationExpression';

export class LayerType extends Asked {
  readonly id: number;
  readonly flags: number;
  /** Not listed among the object's own members: a reader that walks or prints a type must not enter the compiler's. */
  readonly #type: any;
  readonly #in: Values;
  constructor(type: native.Type, within: Values) {
    super();
    this.#type = type;
    this.#in = within;
    this.id = within.firstId + type.id;
    this.flags = type.flags;
  }
  static native(type: LayerType): any {
    return type.#type;
  }
  static owner(type: LayerType): Values {
    return type.#in;
  }
  /** The answer to one of the native type's own questions, kept. */
  #get(method: string, ...args: unknown[]): any {
    return this.ask([method, ...args].join(' '), () => this.#in.wrap(this.#type[method]?.(...args)));
  }
  #has(flags: number): boolean {
    return (this.flags & flags) !== 0;
  }
  #is(objectFlags: number): boolean {
    return (this.objectFlags & objectFlags) !== 0;
  }
  get checker() {
    return this.#in.checker;
  }
  get objectFlags(): number {
    return this.#type.objectFlags ?? 0;
  }
  get symbol() {
    return this.#get('getSymbol');
  }
  get aliasSymbol() {
    return this.#get('getAliasSymbol');
  }
  get aliasTypeArguments() {
    return orNone(this.#get('getAliasTypeArguments'));
  }
  get types() {
    return this.#has(TypeFlags.UnionOrIntersection | TypeFlags.TemplateLiteral) ? this.#get('getTypes') : undefined;
  }
  get origin() {
    return this.isUnion() ? this.#get('getOrigin') : undefined;
  }
  get value() {
    return this.#type.value;
  }
  get intrinsicName() {
    return this.#type.intrinsicName;
  }
  get texts() {
    return this.#type.texts;
  }
  get isThisType() {
    return this.#type.isThisType;
  }
  get target() {
    return this.#is(ObjectFlags.Reference) ? this.#get('getTarget') : undefined;
  }
  /** What a `keyof T` or a string mapping is of. */
  get type() {
    return this.#has(TypeFlags.Index | TypeFlags.StringMapping) ? this.#get('getTarget') : undefined;
  }
  /**
   * What a class or interface declares: its outer and its own type parameters,
   * and its `this` type. TypeScript 7 gives none for a tuple, whose target
   * declares one for each element in TypeScript 6, so that is not answered.
   */
  get typeParameters() {
    return this.#declares() ? orNone(this.#get('getTypeParameters')) : undefined;
  }
  get outerTypeParameters() {
    return this.#declares() ? orNone(this.#get('getOuterTypeParameters')) : undefined;
  }
  get localTypeParameters() {
    return this.#declares() ? orNone(this.#get('getLocalTypeParameters')) : undefined;
  }
  get thisType() {
    return this.#declares() ? this.#get('getThisType') : undefined;
  }
  #declares(): boolean {
    if (this.#is(ObjectFlags.Tuple)) throw new NotAnswered("the compiler layer does not answer a tuple's type parameters");
    return this.#is(ObjectFlags.ClassOrInterface);
  }
  get typeArguments() {
    return this.#in.checker.getTypeArguments(this);
  }
  get resolvedTypeArguments() {
    return this.typeArguments;
  }
  get elementFlags() {
    return this.#type.elementFlags;
  }
  get fixedLength() {
    return this.#type.fixedLength;
  }
  get labeledElementDeclarations() {
    return this.ask('labels', () => this.#in.wrap(this.#type.labeledElementDeclarations));
  }
  get objectType() {
    return this.#get('getObjectType');
  }
  get indexType() {
    return this.#get('getIndexType');
  }
  get checkType() {
    return this.#get('getCheckType');
  }
  get extendsType() {
    return this.#get('getExtendsType');
  }
  /** A conditional type's own declaration, which every instantiation of it shares. */
  get root() {
    if (!this.#has(TypeFlags.Conditional)) return undefined;
    return this.ask('root', () => {
      const root = this.#type.getRoot();
      const within = this.#in;
      return {
        node: within.wrap(root.node),
        checkType: within.wrap(root.checkType),
        extendsType: within.wrap(root.extendsType),
        isDistributive: root.isDistributive,
        inferTypeParameters: orNone(within.wrap(root.inferTypeParameters)),
        outerTypeParameters: orNone(within.wrap(root.outerTypeParameters)),
      };
    });
  }
  getFlags() {
    return this.flags;
  }
  getSymbol() {
    return this.symbol;
  }
  getProperties() {
    return this.#get('getProperties');
  }
  getProperty(name: string) {
    return this.#get('getProperty', name);
  }
  getApparentProperties() {
    return this.#get('getApparentProperties');
  }
  getCallSignatures() {
    return this.#get('getCallSignatures');
  }
  getConstructSignatures() {
    return this.#get('getConstructSignatures');
  }
  getStringIndexType() {
    return this.#get('getStringIndexType');
  }
  getNumberIndexType() {
    return this.#get('getNumberIndexType');
  }
  getBaseTypes() {
    return this.isClassOrInterface() ? this.#get('getBaseTypes') : undefined;
  }
  getNonNullableType() {
    return this.#get('getNonNullableType');
  }
  getConstraint() {
    return this.#in.checker.getBaseConstraintOfType(this);
  }
  getDefault() {
    return this.#get('getDefault');
  }
  isUnion() {
    return this.#has(TypeFlags.Union);
  }
  isIntersection() {
    return this.#has(TypeFlags.Intersection);
  }
  isUnionOrIntersection() {
    return this.#has(TypeFlags.UnionOrIntersection);
  }
  isLiteral() {
    return this.#has(TypeFlags.StringLiteral | TypeFlags.NumberLiteral | TypeFlags.BigIntLiteral);
  }
  isStringLiteral() {
    return this.#has(TypeFlags.StringLiteral);
  }
  isNumberLiteral() {
    return this.#has(TypeFlags.NumberLiteral);
  }
  isTypeParameter() {
    return this.#has(TypeFlags.TypeParameter);
  }
  isIndexType() {
    return this.#has(TypeFlags.Index);
  }
  isClassOrInterface() {
    return this.#is(ObjectFlags.ClassOrInterface);
  }
  isClass() {
    return this.#is(ObjectFlags.Class);
  }
}

export class LayerSymbol extends Asked {
  readonly id: number;
  readonly flags: number;
  readonly escapedName: string;
  readonly name: string;
  readonly checkFlags: number;
  readonly #symbol: any;
  readonly #in: Values;
  constructor(symbol: native.Symbol, within: Values) {
    super();
    this.#symbol = symbol;
    this.#in = within;
    this.id = symbol.id;
    this.flags = symbol.flags;
    this.escapedName = symbol.escapedName;
    this.name = symbol.name;
    this.checkFlags = symbol.checkFlags;
  }
  static native(symbol: LayerSymbol): any {
    return symbol.#symbol;
  }
  static owner(symbol: LayerSymbol): Values {
    return symbol.#in;
  }
  /** A symbol with its declaration at another place: made once for each place. */
  static declaredAt(symbol: LayerSymbol, node: any): LayerSymbol {
    return symbol.ask(`at ${node.index}`, () => {
      const moved = new LayerSymbol(symbol.#symbol, symbol.#in);
      moved.ask('declarations', () => [node]);
      moved.ask('valueDeclaration', () => node);
      return moved;
    });
  }
  #table(method: 'getMembers' | 'getExports'): Map<string, any> {
    return this.ask(method, () => {
      const entries: Iterable<[string, unknown]> = this.#symbol[method]() ?? [];
      return new Map([...entries].map(([name, symbol]) => [name, this.#in.wrap(symbol)]));
    });
  }
  /**
   * TypeScript 7 gives the symbol of an instantiation expression's type
   * (`typeof Base<E>`) the class's declaration; TypeScript 6 makes it with
   * none, and the library lister reads that as a type no library wrote
   * (carrick#5836).
   */
  get declarations(): any[] | undefined {
    if (this.name === INSTANTIATION_EXPRESSION) return undefined;
    return this.ask('declarations', () => orNone(this.#in.wrap(this.#symbol.declarations)?.filter(Boolean)));
  }
  get valueDeclaration() {
    if (this.name === INSTANTIATION_EXPRESSION) return undefined;
    return this.ask('valueDeclaration', () => this.#in.wrap(this.#symbol.valueDeclaration));
  }
  get parent() {
    return this.ask('parent', () => this.#in.wrap(this.#symbol.getParent()));
  }
  get members() {
    return this.#table('getMembers');
  }
  get exports() {
    return this.#table('getExports');
  }
  getName() {
    return this.name;
  }
  getEscapedName() {
    return this.escapedName;
  }
  getFlags() {
    return this.flags;
  }
  getDeclarations() {
    return this.declarations;
  }
  getJsDocTags() {
    return this.ask('tags', () => this.#symbol.getJsDocTags(this.#in.nativeChecker));
  }
  getDocumentationComment() {
    return this.ask('docs', () => this.#symbol.getDocumentationComment(this.#in.nativeChecker));
  }
}

export class LayerSignature extends Asked {
  readonly #signature: any;
  readonly #in: Values;
  constructor(signature: native.Signature, within: Values) {
    super();
    this.#signature = signature;
    this.#in = within;
  }
  static native(signature: LayerSignature): any {
    return signature.#signature;
  }
  static owner(signature: LayerSignature): Values {
    return signature.#in;
  }
  /** The call it was resolved for, and absent where that puts in no type arguments. Set by the checker. */
  mapper: { signature: LayerSignature; call: any } | undefined;
  #get(method: string, ...args: unknown[]): any {
    return this.ask([method, ...args].join(' '), () => this.#in.wrap(this.#signature[method](...args)));
  }
  get declaration() {
    return this.ask('declaration', () => this.#in.wrap(this.#signature.declaration));
  }
  get parameters() {
    return this.#get('getParameters');
  }
  get typeParameters() {
    return orNone(this.#get('getTypeParameters'));
  }
  get target() {
    return this.#get('getTarget');
  }
  getDeclaration() {
    return this.declaration;
  }
  getParameters() {
    return this.parameters;
  }
  getTypeParameters() {
    return this.typeParameters;
  }
  getReturnType() {
    return this.#get('getReturnType');
  }
  getTypeParameterAtPosition(at: number) {
    return this.#get('getTypeParameterAtPosition', at);
  }
  getJsDocTags() {
    return [];
  }
  getDocumentationComment() {
    return [];
  }
}

/** The compiler's value under one of the layer's, or the value itself when it is none of them. */
export function nativeOf(value: any): any {
  if (value instanceof LayerType) return LayerType.native(value);
  if (value instanceof LayerSymbol) return LayerSymbol.native(value);
  if (value instanceof LayerSignature) return LayerSignature.native(value);
  return value;
}

export const isNode = (value: unknown): boolean => value instanceof RemoteNode;
