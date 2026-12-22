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
 * A tracker is not told of half the names: there, one left out is not answered.
 */

import { NotAnswered, ts } from './syntax.js';
import { nativeOf, type Values } from './values.js';

const { SyntaxKind, TypeFlags, ObjectFlags, SymbolFlags } = ts;

/** The symbol of each name, by the printed identifier. */
export type Names = Map<any, any>;
export interface Printed {
  /** As TypeScript 6 has them on its nodes. The first name of a chain is the import that brings it, where one does. */
  names: Names;
  /** What every name that refers to something stands for: undefined where the program has no such thing. An `import("…")` with no name after it is here itself, for its module. */
  known: Names;
  /** The property each written member is, by its name. No part of `names`: TypeScript 6 gives these no symbol. */
  members: Names;
  /** Some name means another thing where it is written. */
  loose: boolean;
  /** Some part is written as `any` and is not one. */
  cut: boolean;
}
/** `fits`: the tree can be a print of the type. The names hold where it is known to be one. */
interface Fit {
  fits: boolean;
  /** Some name in it is written as the type's, but means something else where it is written: the type is out of reach there. */
  loose: boolean;
  names: Names;
}
const fit = (fits: boolean, names: Names = new Map(), loose = false): Fit => ({ fits, names, loose });
const all = (parts: Fit[], fits = true): Fit =>
  fit(fits && parts.every((part) => part.fits), new Map(parts.flatMap((part) => [...part.names])), parts.some((part) => part.loose));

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

/** A module brought in as a namespace has a symbol of its own beside the module's. */
const isSame = (one: any, other: any): boolean => one === other || (one.name === other.name && !!one.valueDeclaration && one.valueDeclaration === other.valueDeclaration);
const isWritten = (symbol: any, name: string): boolean => symbol.name === name || writtenName(symbol) === name;

/** The symbol of that name in a list the checker gave. It gives the same list each time, and a module can export thousands. */
const byName = new WeakMap<readonly any[], Map<string, any>>();
export function named(symbols: readonly any[], name: string): any {
  let known = byName.get(symbols);
  // The first of a name, as a search of the list finds it.
  if (!known) byName.set(symbols, (known = new Map([...symbols].reverse().map((each) => [each.name, each]))));
  return known.get(name);
}

export function namesIn(node: any, type: any, at: any, within: Values, flags = 0): Printed {
  const root = node;
  const members: Names = new Map();
  let cut = false;
  const { checker, wrap } = within;
  const typeOf = (symbol: any): any => checker.getTypeOfSymbol(symbol);
  const first: Names = new Map();
  const native = (of: any, question: string): any => wrap(nativeOf(of)[question]?.());

  /** What the first name of a chain means where the type was printed for. */
  const inScope = (name: string): { named: any; symbol: any }[] | undefined => {
    if (!at) return undefined;
    const meanings = [SymbolFlags.Type, SymbolFlags.Namespace, SymbolFlags.Value].map((meaning) => checker.resolveName(name, at, meaning | SymbolFlags.Alias, false));
    return [...new Set(meanings)].filter(Boolean).map((named) => ({ named, symbol: named.flags & SymbolFlags.Alias ? checker.getAliasedSymbol(named) : named }));
  };

  /**
   * A type written as the file that declares it wrote it: `type Id = string`
   * leaves no trace on the type itself. The alias the names reach must be of
   * this very type.
   */
  const byAnnotation = (chain: any[], type: any): Fit => {
    for (const { symbol: start } of inScope(chain[0].text) ?? []) {
      const path = [start];
      for (const id of chain.slice(1)) path.push(path.at(-1) && named(checker.getExportsOfModule(path.at(-1)), id.text));
      const alias = path.at(-1);
      if (!alias || !(alias.flags & SymbolFlags.TypeAlias)) continue;
      if (checker.getDeclaredTypeOfSymbol(alias) === type) return fit(true, new Map(chain.map((id, i) => [id, path[i]])));
    }
    return fit(false);
  };
  /** What a name of the program's own text stands for: undefined where it resolves to nothing. */
  const meaningAt = (id: any): any => {
    const symbol = checker.getSymbolAtLocation(id);
    const meant = symbol && symbol.flags & SymbolFlags.Alias ? checker.getAliasedSymbol(symbol) : symbol;
    return meant?.declarations?.length ? meant : undefined;
  };
  /**
   * A part the compiler printed by copying the annotation its declaration
   * writes, where the type has no part to read it beside: `unknown | null` is
   * `unknown`, a union with a name that resolves to nothing is `any`,
   * `x?: never` is `undefined`, an alias of a type made before it leaves no
   * trace on that type, and `keyof Map` is the keys it has. Each name then
   * stands for what it means where the declaration wrote it.
   */
  const copied = (node: any, annotations: readonly any[]): Fit | undefined => {
    for (const annotation of annotations) {
      const pairs: [any, any][] = [];
      if (!annotation || !alike(node, annotation, pairs)) continue;
      const referring = new Set(referencesIn(node));
      return fit(true, new Map(pairs.filter(([id]) => referring.has(id)).map(([id, at]) => [id, meaningAt(at)])));
    }
    return undefined;
  };
  /** What a member's declarations write as its type: `{ key: value as T }` writes it in the assertion. */
  const declaredOf = (property: any): any[] => (property.declarations ?? []).map((declaration: any) => declaration.type ?? asserted(declaration.initializer));
  /**
   * `written` read beside `type`, or, where that leaves a name it writes
   * unread, as the copy of one of `annotations`: a type parameter's constraint
   * and default are copied as a member's type is, and `http.Server` copied
   * from a file that brings the module in as `http` names nothing the type has.
   */
  const readOrCopied = (written: any, type: any, annotations: readonly any[]): Fit => orCopied(written, read(written, type), annotations);
  const orCopied = (written: any, direct: Fit, annotations: readonly any[]): Fit =>
    direct.fits && referencesIn(written).every((id) => direct.names.has(id)) ? direct : (copied(written, annotations) ?? direct);
  /** The tree says what `declared` says: a name written as `import("…").Name` is its `Name`. Pairs each written identifier with the one it copies. */
  const alike = (written: any, declared: any, pairs: [any, any][]): boolean => {
    if (written.kind === SyntaxKind.ParenthesizedType) return alike(written.type, declared, pairs);
    if (declared.kind === SyntaxKind.ParenthesizedType) return alike(written, declared.type, pairs);
    if (written.kind === SyntaxKind.ImportType && declared.kind === SyntaxKind.TypeReference) {
      if (!written.qualifier || written.isTypeOf) return false;
      const [ours, theirs] = [chainOf(written.qualifier), chainOf(declared.typeName)];
      if (ours.length !== theirs.length || ours.some((id, i) => id.text !== theirs[i].text)) return false;
      ours.forEach((id, i) => pairs.push([id, theirs[i]]));
      return listsAlike(written.typeArguments ?? [], declared.typeArguments ?? [], pairs);
    }
    if (written.kind !== declared.kind || written.text !== declared.text || written.operator !== declared.operator) return false;
    if (written.kind === SyntaxKind.Identifier) pairs.push([written, declared]);
    return listsAlike(childrenOf(written), childrenOf(declared), pairs);
  };
  const listsAlike = (written: readonly any[], declared: readonly any[], pairs: [any, any][]): boolean =>
    written.length === declared.length && written.every((each, i) => alike(each, declared[i], pairs));
  /**
   * Of an alias and the type it names, written alike (`type Config = core.Config`):
   * the one the compiler writes. It writes the alias, but not for the type it
   * was asked to print as an alias's own (`InTypeAlias`), nor where the alias
   * is out of reach and it was not told to use one from outside.
   */
  const writtenOf = (meant: { symbol: any; types: readonly any[] }[], type: any, node: any): { symbol: any; types: readonly any[] } | undefined => {
    const [alias, own] = [meant.filter((each) => each.symbol === type.aliasSymbol), meant.filter((each) => each.symbol !== type.aliasSymbol)];
    if (alias.length !== 1 || new Set(own.map((each) => each.symbol)).size !== 1) return undefined;
    if (node === root && flags & ts.NodeBuilderFlags.InTypeAlias) return own[0];
    const inReach = !at || flags & ts.NodeBuilderFlags.UseAliasDefinedOutsideCurrentScope || inScope(alias[0].symbol.name)?.some((each) => isSame(each.symbol, alias[0].symbol));
    return inReach ? alias[0] : undefined;
  };
  const reference = (chain: any[], args: readonly any[] = [], type: any, isQuery = false, node?: any): Fit => {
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
    const scoped = inScope(chain[0].text);
    const reached = (symbol: any) => scoped?.find((each) => isSame(each.symbol, symbol));
    const able = candidates.filter((each) => args.length <= each.types.length);
    const alone = chain.length === 1 ? able.filter((each) => reached(each.symbol)) : [];
    const meant = alone.length > 0 ? alone : able.filter((each) => isWritten(each.symbol, name));
    if (meant.length === 0) return args.length === 0 ? byAnnotation(chain, type) : fit(false);
    const chosen = meant.every((each) => each.symbol === meant[0].symbol) ? meant[0] : writtenOf(meant, type, node);
    if (!chosen) return fit(true);
    const { symbol, types } = chosen;
    // A name nothing was found for is the alias of an error type, and is written with no symbol.
    if (type.flags & TypeFlags.Any) return all([fit(true, new Map(chain.map((id) => [id, undefined]))), ...args.map((arg, i) => read(arg, types[i]))]);
    const names: Names = new Map([[chain.at(-1), symbol]]);
    for (let i = chain.length - 2, outer = symbol.parent; i >= 0 && outer; i -= 1, outer = outer.parent) {
      if (!isWritten(outer, chain[i].text) && !(i === 0 && reached(outer))) break;
      names.set(chain[i], outer);
    }
    // `typeof Symbol.iterator`: the value's type has the member, and is no namespace it is in.
    const holder = isQuery && chain.length === 2 && !names.has(chain[0]) ? scoped?.find((each) => checker.getPropertyOfType(typeOf(each.symbol), name) === symbol) : undefined;
    if (holder) names.set(chain[0], holder.symbol);
    // `Space.Stream` is no print of a `Stream` that no `Space` holds.
    if (trying > 0 && !names.has(chain[0])) return fit(false);
    const start = names.get(chain[0]);
    const brings = start && reached(start);
    if (brings) first.set(chain[0], brings.named);
    return all([fit(true, names, chain.length === 1 && !!at && !brings), ...args.map((arg, i) => read(arg, types[i]))]);
  };

  /** What the declarations of a type parameter write as its `constraint` or `default`. */
  const declaredAs = (parameter: any, part: 'constraint' | 'default'): any[] =>
    (parameter.symbol?.declarations ?? []).filter((each: any) => each.kind === SyntaxKind.TypeParameter).map((each: any) => each[part]);
  const parameters = (written: readonly any[] = [], declared: readonly any[] = []): Fit[] =>
    written.length !== declared.length
      ? []
      : written.flatMap((each, i) => [
          fit(true, each.name.text === declared[i].symbol?.name ? new Map([[each.name, declared[i].symbol]]) : undefined),
          ...(each.constraint && checker.getConstraintOfTypeParameter(declared[i]) ? [readOrCopied(each.constraint, checker.getConstraintOfTypeParameter(declared[i]), declaredAs(declared[i], 'constraint'))] : []),
          ...(each.default && declared[i].getDefault() ? [readOrCopied(each.default, declared[i].getDefault(), declaredAs(declared[i], 'default'))] : []),
        ]);
  const signature = (written: any, of: any): Fit => {
    if (!of) return fit(false);
    const params = written.parameters.filter((each: any) => each.name?.text !== 'this');
    const receiver = written.parameters.find((each: any) => each.name?.text === 'this');
    const received = receiver && wrap(nativeOf(of).getThisParameter());
    // A rest parameter of a tuple is written as one for each element.
    let given = of.parameters.map(typeOf);
    const rest = given.at(-1);
    if (params.length !== given.length && rest?.objectFlags & ObjectFlags.Reference && rest.target.objectFlags & ObjectFlags.Tuple) given = [...given.slice(0, -1), ...checker.getTypeArguments(rest)];
    // A function of other parameters is no print of this one.
    if (trying > 0 && params.length !== given.length) return fit(false);
    const returned = written.type;
    const says = returned?.kind === SyntaxKind.TypePredicate ? checker.getTypePredicateOfSignature(of)?.type : of.getReturnType();
    const result = returned?.kind === SyntaxKind.TypePredicate ? returned.type : returned;
    return all([
      ...parameters(written.typeParameters, of.typeParameters),
      ...(params.length === given.length ? params.flatMap((each: any, i: number) => (each.type ? [read(each.type, given[i])] : [])) : []),
      ...(receiver?.type && received ? [read(receiver.type, typeOf(received))] : []),
      ...(result && says ? [read(result, says)] : []),
    ]);
  };

  /**
   * How many unions deep a written part is being tried against each of several types. Nothing is
   * kept of a try that does not fit, so there the first member that does not ends it, and those
   * with nothing to read further are tried first: a union of large objects that hold unions
   * otherwise has every part of it read beside every type, at every depth.
   */
  let trying = 0;
  /** Each type's properties by name, and what each written object says, read once: a large one is tried beside many of the other. */
  const owned = new Map<any, Map<string, any>>();
  const propertiesOf = (type: any): Map<string, any> => {
    let own = owned.get(type);
    if (!own) owned.set(type, (own = new Map(type.getProperties().map((each: any) => [each.name, each]))));
    return own;
  };
  const objects = new Map<any, { names: string[]; ordered: any[] }>();
  const writtenIn = (node: any) => {
    let found = objects.get(node);
    if (!found) {
      const members = [...node.members];
      const isPlain = (member: any): boolean => member.kind === SyntaxKind.PropertySignature && (member.type?.kind in KEYWORDS || member.type?.kind === SyntaxKind.LiteralType);
      found = {
        names: members.map((member) => member.name?.text).filter((name) => typeof name === 'string'),
        ordered: [...members.filter(isPlain), ...members.filter((each) => !isPlain(each))],
      };
      objects.set(node, found);
    }
    return found;
  };
  const membersOf = (node: any, type: any): Fit => {
    const { names, ordered } = writtenIn(node);
    if (trying > 0 && names.some((name) => !propertiesOf(type).has(name))) return fit(false);
    const seen = new Map<string, number>();
    const nth = (key: string) => {
      const n = seen.get(key) ?? 0;
      seen.set(key, n + 1);
      return n;
    };
    const named = new Set<string>();
    const keys: Names = new Map();
    /** The member `[Symbol.iterator]` writes: one's own name for it has a number after the symbol's. */
    const keyed = (key: any): any => {
      const found = type.getProperties().filter((each: any) => each.name.startsWith(`__@${(key.name ?? key).text}@`));
      // A key of the program's own is the one in reach whose type is that very symbol.
      const own = found.length === 1 && key.kind === SyntaxKind.Identifier ? inScope(key.text)?.find((each) => nativeOf(typeOf(each.symbol)).escapedName === found[0].escapedName) : undefined;
      if (own) keys.set(key, own.symbol);
      // Out of reach, it is the one the member's declaration writes there.
      else if (found.length === 1 && key.kind === SyntaxKind.Identifier) {
        const written = found[0].declarations?.map((each: any) => each.name?.expression).find((each: any) => each?.kind === SyntaxKind.Identifier && each.text === key.text);
        if (written) keys.set(key, meaningAt(written));
      }
      return found.length === 1 ? found[0] : undefined;
    };
    const partOf = (member: any): Fit => {
      if (member.kind === SyntaxKind.CallSignature) return signature(member, type.getCallSignatures()[nth('()')]);
      if (member.kind === SyntaxKind.ConstructSignature) return signature(member, type.getConstructSignatures()[nth('new')]);
      if (member.kind === SyntaxKind.IndexSignature) {
        const key = member.parameters[0].type;
        const info = checker.getIndexInfosOfType(type).find((each: any) => read(key, each.keyType).fits);
        return info ? all([read(key, info.keyType), read(member.type, info.type)]) : fit(false);
      }
      const key = member.name.text === undefined ? keyed(member.name.expression) : undefined;
      const name = member.name.text ?? key?.name;
      if (name === undefined) return fit(true);
      named.add(name);
      const property = propertiesOf(type).get(name) ?? checker.getPropertyOfType(type, name);
      if (!property) return fit(false);
      members.set(member.name, property);
      if (member.kind === SyntaxKind.MethodSignature) {
        const of = typeOf(property).getNonNullableType();
        return signature(member, of.getCallSignatures()[nth(name)]);
      }
      if (!member.type) return fit(true);
      return orCopied(member.type, read(member.type, typeOf(property)), declaredOf(property));
    };
    const parts: Fit[] = [];
    for (const member of trying > 0 ? ordered : node.members) {
      const part = partOf(member);
      if (trying > 0 && !part.fits) return part;
      parts.push(part);
    }
    return all([...parts, fit(true, keys)], named.size === propertiesOf(type).size);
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
        return reference(chainOf(node.typeName), node.typeArguments, type, false, node);
      case SyntaxKind.ImportType:
        return node.qualifier ? reference(chainOf(node.qualifier), node.typeArguments, type, false, node) : fit(true, new Map([[node, type.symbol]]));
      case SyntaxKind.TypeQuery:
        return node.exprName.kind === SyntaxKind.ImportType ? one(node.exprName, type) : reference(chainOf(node.exprName), node.typeArguments, type, true);
      case SyntaxKind.LiteralType:
        return fit(literal(node.literal, type));
      case SyntaxKind.TypeLiteral:
        return type.flags & (TypeFlags.Object | TypeFlags.Intersection) ? membersOf(node, type) : fit(false);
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
      case SyntaxKind.UnionType:
      case SyntaxKind.IntersectionType: {
        if (!(type.flags & (node.kind === SyntaxKind.UnionType ? TypeFlags.Union : TypeFlags.Intersection))) return fit(false);
        const parts = partsOf(type);
        const written = node.types.map((part: any) => (part.kind === SyntaxKind.ParenthesizedType ? part.type : part));
        let said: string[] | undefined;
        const twice = (i: number): boolean => {
          const all = (said ??= written.map(spelled) as string[]);
          return all.indexOf(all[i]) !== all.lastIndexOf(all[i]);
        };
        return all(written.map((part: any, i: number) => among(part, parts, () => twice(i))));
      }
      default:
        // `any` also stands for what a print leaves out.
        cut ||= node.kind !== SyntaxKind.AnyKeyword || !(type.flags & TypeFlags.Any);
        return fit(true);
    }
  };

  /** The types a union or an intersection is written as: its own, and the named groups it was put together from. */
  const partsOf = (type: any): any[] => [
    ...(type.types ?? []).flatMap((each: any) => (each.isUnion() ? [each, ...partsOf(each)] : [each])),
    ...(type.origin ? [type.origin, ...partsOf(type.origin)] : []),
  ];
  /** A tree that is the print of one of `types`: what every one it fits says of its names. */
  const among = (node: any, types: any[], twice = () => false): Fit => {
    trying += 1;
    const fitting = types.map((type) => direct(node, type)).filter((each) => each.fits);
    trying -= 1;
    // Two parts written alike cannot be told apart by what their names mean here.
    const close = fitting.filter((each) => !each.loose);
    const exact = close.length > 0 && close.length < fitting.length && twice() ? [] : close;
    const found = exact.length > 0 ? exact : fitting;
    if (found.length === 0) return fit(false);
    const agreed = [...found[0].names].filter(([id, symbol]) => found.every((each) => each.names.get(id) === symbol));
    return fit(true, new Map(agreed), found[0].loose);
  };
  const read = (node: any, type: any): Fit => {
    if (!type) return fit(false);
    if (node.kind === SyntaxKind.ParenthesizedType) return read(node.type, type);
    if (type.flags & TypeFlags.Substitution) return substituted(node, type, read);
    const written = one(node, type);
    // `x?: T` is written without the `undefined` its type has.
    return written.fits || !type.isUnion() ? written : among(node, partsOf(type));
  };
  /** One type beside one tree, as a part of a union is: with no look inside a union of its own. */
  const direct = (node: any, type: any): Fit => (type.flags & TypeFlags.Substitution ? substituted(node, type, direct) : one(node, type));
  /**
   * What a conditional type's branch is known to be besides is written as the
   * type alone. `NoInfer<T>` is one too, of nothing besides, and is written as
   * the global `NoInfer` around the type.
   */
  const substituted = (node: any, type: any, then: (node: any, type: any) => Fit): Fit => {
    const base = native(type, 'getBaseType');
    const isNoInfer = native(type, 'getConstraint')?.flags & TypeFlags.Unknown;
    const name = node.kind === SyntaxKind.TypeReference && node.typeName.kind === SyntaxKind.Identifier && node.typeArguments?.length === 1 ? node.typeName : undefined;
    if (!isNoInfer || name?.text !== 'NoInfer') return then(node, base);
    const global = checker.resolveName('NoInfer', undefined, SymbolFlags.Type, false);
    return global ? all([fit(true, new Map([[name, global]])), read(node.typeArguments[0], base)]) : fit(false);
  };
  const { names: known, loose } = read(node, type);
  const names = new Map([...known].flatMap(([id, symbol]) => (symbol && id.kind !== SyntaxKind.ImportType && !isEnumMember(id, symbol) ? [[id, first.get(id) ?? symbol]] : [])));
  return { names, known, members, loose, cut };
}
/** `Level.Low` is written as the enum, with the member's name after it and no symbol on that. */
const isEnumMember = (id: any, symbol: any): boolean => !!(symbol.flags & SymbolFlags.EnumMember) && id.parent?.kind === SyntaxKind.QualifiedName;
/** What a tree says, whitespace apart. */
const spelled = (node: any): string => {
  const said: string[] = [];
  const visit = (at: any) => {
    said.push(`${at.kind} ${at.text ?? ''} ${at.operator ?? ''}`);
    at.forEachChild(visit);
  };
  visit(node);
  return said.join('\n');
};

/** The type `value as T` and `<T>value` state. */
const asserted = (value: any): any => {
  if (value?.kind === SyntaxKind.ParenthesizedExpression) return asserted(value.expression);
  return value?.kind === SyntaxKind.AsExpression || value?.kind === SyntaxKind.TypeAssertionExpression ? value.type : undefined;
};
export const childrenOf = (node: any): any[] => {
  const children: any[] = [];
  node.forEachChild((child: any) => void children.push(child));
  return children;
};

/** Each chain of names in a tree that refers to something, in the order they are written. */
function chainsIn(node: any): any[][] {
  const found: any[][] = [];
  const visit = (at: any) => {
    const key = at.name?.kind === SyntaxKind.ComputedPropertyName && at.name.expression;
    // `[Symbol.iterator]` is in reach everywhere.
    if (key && key.expression?.text !== 'Symbol') found.push([key]);
    const name = at.kind === SyntaxKind.TypeReference ? at.typeName : at.kind === SyntaxKind.ImportType ? at.qualifier : at.kind === SyntaxKind.TypeQuery ? at.exprName : undefined;
    if (name && name.kind !== SyntaxKind.ImportType) found.push(chainOf(name));
    at.forEachChild(visit);
  };
  visit(node);
  return found;
}
export const referencesIn = (node: any): any[] => chainsIn(node).flat();

/**
 * What a tracker hears of: what each chain of names ends in, not the namespaces
 * it is reached through, and a name `infer` declares, which no scope holds.
 */
export function trackedIn(node: any, { names, known }: Printed): { symbol: any; meaning: number }[] {
  const chains = chainsIn(node);
  const missed = chains.flat().find((id) => !known.has(id));
  if (missed) throw new NotAnswered(`the compiler layer does not answer which '${missed.text}' a printed type names`);
  const ends = chains.flatMap((chain) => chain.filter((id) => names.has(id)).slice(-1));
  const inferred: any[] = [];
  const visit = (at: any) => {
    if (at.kind === SyntaxKind.InferType && known.has(at.typeParameter.name)) inferred.push(at.typeParameter.name);
    at.forEachChild(visit);
  };
  visit(node);
  const isValue = (id: any): boolean => (id.parent?.kind === SyntaxKind.QualifiedName ? isValue(id.parent) : id.parent?.kind === SyntaxKind.TypeQuery || id.parent?.kind === SyntaxKind.ComputedPropertyName);
  return [...ends, ...inferred].map((id) => ({ symbol: known.get(id), meaning: isValue(id) ? SymbolFlags.Value : SymbolFlags.Type }));
}
