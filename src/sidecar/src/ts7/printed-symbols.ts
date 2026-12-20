/**
 * The symbols behind the names of a printed type.
 *
 * TypeScript 6 puts on each name it writes the symbol it wrote it for, and
 * tells its tracker. TypeScript 7 sends the printed tree without them. They
 * are found again by reading the tree beside the type it was printed from: a
 * member of the tree is the type's member of that name, an argument the
 * argument at that place, and a name stands for the alias or the symbol of the
 * type at its own place. Two types of one name are therefore told apart by
 * where they are written.
 *
 * A name is given a symbol only when its place allows one. The parts of a union
 * are written in another order than the type lists them, so a part is read
 * beside each one it can be the print of, and a name those disagree about is
 * left without a symbol. So is everything under a form that is not read here.
 */

import { ts } from './syntax.js';
import { nativeOf, type Values } from './values.js';

const { SyntaxKind, TypeFlags, ObjectFlags, SymbolFlags } = ts;

/** The symbol of each name, by the printed identifier. */
export type Names = Map<any, any>;
export interface Printed {
  names: Names;
  /** The property each written member is, by its name. No part of `names`: TypeScript 6 gives these no symbol. */
  members: Names;
  /** Some part is written as `any` and is not one. */
  cut: boolean;
}
/** `fits`: the tree can be a print of the type. The names hold where it is known to be one. */
interface Fit {
  fits: boolean;
  names: Names;
}
const fit = (fits: boolean, names: Names = new Map()): Fit => ({ fits, names });
const all = (parts: Fit[], fits = true): Fit => fit(fits && parts.every((part) => part.fits), new Map(parts.flatMap((part) => [...part.names])));

const KEYWORDS: Record<number, number> = {
  [SyntaxKind.StringKeyword]: TypeFlags.String,
  [SyntaxKind.NumberKeyword]: TypeFlags.Number,
  [SyntaxKind.BigIntKeyword]: TypeFlags.BigInt,
  [SyntaxKind.BooleanKeyword]: TypeFlags.BooleanLike,
  [SyntaxKind.SymbolKeyword]: TypeFlags.ESSymbolLike,
  [SyntaxKind.UndefinedKeyword]: TypeFlags.Undefined,
  [SyntaxKind.VoidKeyword]: TypeFlags.Void,
  [SyntaxKind.NeverKeyword]: TypeFlags.Never,
  [SyntaxKind.ObjectKeyword]: TypeFlags.NonPrimitive,
  [SyntaxKind.UnknownKeyword]: TypeFlags.Unknown,
};

/** The identifiers of `a.b.c`, left to right. */
const chainOf = (name: any): any[] => (name.kind === SyntaxKind.QualifiedName ? [...chainOf(name.left), name.right] : [name]);
/** A symbol's name as it is written: a default export's is its declaration's. */
export const writtenName = (symbol: any): string => (symbol.name === 'default' ? symbol.declarations?.find((d: any) => d.name)?.name.text ?? symbol.name : symbol.name);

export function namesIn(node: any, type: any, at: any, within: Values): Printed {
  const members: Names = new Map();
  let cut = false;
  const { checker, wrap } = within;
  const typeOf = (symbol: any): any => checker.getTypeOfSymbol(symbol);
  const native = (of: any, question: string): any => wrap(nativeOf(of)[question]?.());

  /** What the first name of a chain means where the type was printed for. */
  const inScope = (name: string): any => {
    const found = at && checker.resolveName(name, at, SymbolFlags.Type | SymbolFlags.Namespace | SymbolFlags.Alias | SymbolFlags.Value, false);
    return found && found.flags & SymbolFlags.Alias ? checker.getAliasedSymbol(found) : found;
  };

  const reference = (chain: any[], args: readonly any[] = [], type: any): Fit => {
    const own = type.symbol;
    const candidates: { symbol: any; types: readonly any[] }[] = [];
    if (type.aliasSymbol) candidates.push({ symbol: type.aliasSymbol, types: type.aliasTypeArguments ?? [] });
    if (own) {
      const types = type.objectFlags & ObjectFlags.Reference ? checker.getTypeArguments(type) : type.flags & TypeFlags.StringMapping ? [type.type] : [];
      candidates.push({ symbol: own, types });
      // All members of an enum are written as the enum.
      if (type.flags & TypeFlags.EnumLiteral && own.parent) candidates.push({ symbol: own.parent, types: [] });
    }
    const name = chain.at(-1).text;
    const takes = ({ types }: { types: readonly any[] }) => args.length <= types.length;
    let meant = candidates.filter((each) => writtenName(each.symbol) === name && takes(each));
    if (meant.length === 0 && chain.length === 1) {
      const scoped = inScope(name);
      meant = candidates.filter((each) => each.symbol === scoped && takes(each));
    }
    if (meant.length === 0) return fit(false);
    if (meant.some((each) => each.symbol !== meant[0].symbol)) return fit(true);
    const [{ symbol, types }] = meant;
    // A name nothing was found for is the alias of an error type, and is written with no symbol.
    if (type.flags & TypeFlags.Any) return all(args.map((arg, i) => read(arg, types[i])));
    const names: Names = new Map([[chain.at(-1), symbol]]);
    for (let i = chain.length - 2, outer = symbol.parent; i >= 0 && outer; i -= 1, outer = outer.parent) {
      if (writtenName(outer) !== chain[i].text && !(i === 0 && inScope(chain[0].text) === outer)) break;
      names.set(chain[i], outer);
    }
    return all([fit(true, names), ...args.map((arg, i) => read(arg, types[i]))]);
  };

  const parameters = (written: readonly any[] = [], declared: readonly any[] = []): Fit[] =>
    written.length !== declared.length
      ? []
      : written.flatMap((each, i) => [
          fit(true, each.name.text === declared[i].symbol?.name ? new Map([[each.name, declared[i].symbol]]) : undefined),
          ...(each.constraint && checker.getConstraintOfTypeParameter(declared[i]) ? [read(each.constraint, checker.getConstraintOfTypeParameter(declared[i]))] : []),
          ...(each.default && declared[i].getDefault() ? [read(each.default, declared[i].getDefault())] : []),
        ]);
  const signature = (written: any, of: any): Fit => {
    if (!of) return fit(false);
    const params = written.parameters.filter((each: any) => each.name?.text !== 'this');
    // A rest parameter of a tuple is written as one for each element.
    const paired = params.length === of.parameters.length;
    const returned = written.type;
    const says = returned?.kind === SyntaxKind.TypePredicate ? checker.getTypePredicateOfSignature(of)?.type : of.getReturnType();
    const result = returned?.kind === SyntaxKind.TypePredicate ? returned.type : returned;
    return all([
      ...parameters(written.typeParameters, of.typeParameters),
      ...(paired ? params.flatMap((each: any, i: number) => (each.type ? [read(each.type, typeOf(of.parameters[i]))] : [])) : []),
      ...(result && says ? [read(result, says)] : []),
    ]);
  };

  const membersOf = (written: readonly any[], type: any): Fit => {
    const seen = new Map<string, number>();
    const nth = (key: string) => {
      const n = seen.get(key) ?? 0;
      seen.set(key, n + 1);
      return n;
    };
    const named = new Set<string>();
    const parts = written.map((member): Fit => {
      if (member.kind === SyntaxKind.CallSignature) return signature(member, type.getCallSignatures()[nth('()')]);
      if (member.kind === SyntaxKind.ConstructSignature) return signature(member, type.getConstructSignatures()[nth('new')]);
      if (member.kind === SyntaxKind.IndexSignature) {
        const key = member.parameters[0].type;
        const info = checker.getIndexInfosOfType(type).find((each: any) => read(key, each.keyType).fits);
        return info ? all([read(key, info.keyType), read(member.type, info.type)]) : fit(false);
      }
      const name = member.name?.text;
      // A name that is a unique symbol is not looked for.
      if (name === undefined) return fit(true);
      named.add(name);
      const property = checker.getPropertyOfType(type, name);
      if (!property) return fit(false);
      members.set(member.name, property);
      if (member.kind === SyntaxKind.MethodSignature) {
        const of = typeOf(property).getNonNullableType();
        return signature(member, of.getCallSignatures()[nth(name)]);
      }
      return member.type ? read(member.type, typeOf(property)) : fit(true);
    });
    const unnamed = written.some((member) => member.name && member.name.text === undefined);
    return all(parts, unnamed || named.size === type.getProperties().length);
  };

  const tuple = (elements: readonly any[], type: any): Fit => {
    const flags = type.objectFlags & ObjectFlags.Reference && type.target.objectFlags & ObjectFlags.Tuple ? type.target.elementFlags : undefined;
    if (flags?.length !== elements.length) return fit(false);
    const types = checker.getTypeArguments(type);
    return all(
      elements.map((element, i) => {
        const inner = element.kind === SyntaxKind.NamedTupleMember || element.kind === SyntaxKind.RestType || element.kind === SyntaxKind.OptionalType ? element.type : element;
        const written = flags[i] & ts.ElementFlags.Rest && inner.kind === SyntaxKind.ArrayType ? inner.elementType : inner;
        return read(written, types[i]);
      })
    );
  };

  const literal = (written: any, type: any): boolean => {
    if (written.kind === SyntaxKind.NullKeyword) return (type.flags & TypeFlags.Null) !== 0;
    if (written.kind === SyntaxKind.TrueKeyword || written.kind === SyntaxKind.FalseKeyword) return (type.flags & TypeFlags.BooleanLiteral) !== 0 && String(type.value) === String(written.kind === SyntaxKind.TrueKeyword);
    if (!type.isLiteral()) return false;
    return written.text === undefined || String(type.value) === written.text;
  };

  /** One type beside one tree, with no look inside a union. */
  const one = (node: any, type: any): Fit => {
    if (node.kind in KEYWORDS) return fit((type.flags & KEYWORDS[node.kind]) !== 0);
    switch (node.kind) {
      case SyntaxKind.TypeReference:
        return reference(chainOf(node.typeName), node.typeArguments, type);
      case SyntaxKind.ImportType:
        return node.qualifier ? reference(chainOf(node.qualifier), node.typeArguments, type) : fit(true);
      case SyntaxKind.TypeQuery:
        return node.exprName.kind === SyntaxKind.ImportType ? one(node.exprName, type) : reference(chainOf(node.exprName), node.typeArguments, type);
      case SyntaxKind.LiteralType:
        return fit(literal(node.literal, type));
      case SyntaxKind.TypeLiteral:
        return type.flags & (TypeFlags.Object | TypeFlags.Intersection) ? membersOf(node.members, type) : fit(false);
      case SyntaxKind.FunctionType:
      case SyntaxKind.ConstructorType: {
        const signatures = node.kind === SyntaxKind.FunctionType ? type.getCallSignatures() : type.getConstructSignatures();
        return signatures.length === 1 ? signature(node, signatures[0]) : fit(false);
      }
      case SyntaxKind.ArrayType:
        return type.objectFlags & ObjectFlags.Reference && /^(Readonly)?Array$/.test(type.symbol?.name) ? read(node.elementType, checker.getTypeArguments(type)[0]) : fit(false);
      case SyntaxKind.TupleType:
        return tuple(node.elements, type);
      case SyntaxKind.TypeOperator:
        if (node.operator === SyntaxKind.KeyOfKeyword) return type.flags & TypeFlags.Index ? read(node.type, type.type) : fit(false);
        return node.operator === SyntaxKind.ReadonlyKeyword ? read(node.type, type) : fit((type.flags & TypeFlags.UniqueESSymbol) !== 0);
      case SyntaxKind.IndexedAccessType:
        return type.flags & TypeFlags.IndexedAccess ? all([read(node.objectType, type.objectType), read(node.indexType, type.indexType)]) : fit(false);
      case SyntaxKind.ConditionalType:
        if (!(type.flags & TypeFlags.Conditional)) return fit(false);
        return all([
          read(node.checkType, type.checkType),
          read(node.extendsType, type.extendsType),
          read(node.trueType, native(type, 'getTrueType')),
          read(node.falseType, native(type, 'getFalseType')),
        ]);
      case SyntaxKind.InferType:
        return type.isTypeParameter() ? all(parameters([node.typeParameter], [type])) : fit(false);
      case SyntaxKind.MappedType:
        if (!(type.objectFlags & ObjectFlags.Mapped)) return fit(false);
        return all([
          fit(true, new Map([[node.typeParameter.name, native(type, 'getTypeParameter').symbol]])),
          read(node.typeParameter.constraint, native(type, 'getConstraintType')),
          ...(node.nameType ? [read(node.nameType, native(type, 'getNameType'))] : []),
          ...(node.type ? [read(node.type, native(type, 'getTemplateType'))] : []),
        ]);
      case SyntaxKind.TemplateLiteralType:
        return type.flags & TypeFlags.TemplateLiteral ? all(node.templateSpans.map((span: any, i: number) => read(span.type, type.types[i]))) : fit(false);
      case SyntaxKind.ThisType:
        return fit(!!type.isThisType);
      default:
        // `any` also stands for what a print leaves out.
        cut ||= node.kind !== SyntaxKind.AnyKeyword || !(type.flags & TypeFlags.Any);
        return fit(true);
    }
  };

  /** The types a union or an intersection is written as: its own, and the named groups it was put together from. */
  const partsOf = (type: any): any[] => [...(type.types ?? []), ...(type.origin ? [type.origin, ...partsOf(type.origin)] : [])];
  /** A tree that is the print of one of `types`: what every one it fits says of its names. */
  const among = (node: any, types: any[]): Fit => {
    const found = types.map((type) => one(node, type)).filter((each) => each.fits);
    if (found.length === 0) return fit(false);
    return fit(true, new Map([...found[0].names].filter(([id, symbol]) => found.every((each) => each.names.get(id) === symbol))));
  };
  const read = (node: any, type: any): Fit => {
    if (!type) return fit(false);
    if (node.kind === SyntaxKind.ParenthesizedType) return read(node.type, type);
    if (node.kind === SyntaxKind.UnionType || node.kind === SyntaxKind.IntersectionType) {
      const parts = partsOf(type);
      return all(node.types.map((part: any) => (part.kind === SyntaxKind.ParenthesizedType ? among(part.type, parts) : among(part, parts))));
    }
    const direct = one(node, type);
    // `x?: T` is written without the `undefined` its type has.
    return direct.fits || !type.isUnion() ? direct : among(node, partsOf(type));
  };
  const { names } = read(node, type);
  return { names, members, cut };
}

/** The names in a tree that refer to something, in the order they are written. */
export function referencesIn(node: any): any[] {
  const found: any[] = [];
  const visit = (at: any) => {
    if (at.kind === SyntaxKind.TypeReference) found.push(...chainOf(at.typeName));
    else if (at.kind === SyntaxKind.ImportType && at.qualifier) found.push(...chainOf(at.qualifier));
    else if (at.kind === SyntaxKind.TypeQuery && at.exprName.kind !== SyntaxKind.ImportType) found.push(...chainOf(at.exprName));
    at.forEachChild(visit);
  };
  visit(node);
  return found;
}

/** The names a tracker hears of: the last of each chain, and not the namespaces it is reached through. */
export function trackedIn(names: Names): { symbol: any; meaning: number }[] {
  return [...names].flatMap(([id, symbol]) => {
    let at = id;
    for (; at.parent?.kind === SyntaxKind.QualifiedName; at = at.parent) if (at.parent.right !== at) return [];
    return [{ symbol, meaning: at.parent?.kind === SyntaxKind.TypeQuery ? SymbolFlags.Value : SymbolFlags.Type }];
  });
}
