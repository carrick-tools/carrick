/**
 * Whether a type parameter's constraint demands a map of argument lists
 * (carrick#5519): an object whose every value is an array or a tuple, the way
 * a typed emitter declares the event map it takes
 * (`E extends { [K in keyof E]: unknown[] }`, `E extends Record<keyof E, any[]>`,
 * or an alias of either).
 *
 * The constraint usually refers to the parameter itself (`ArgsMap<E>`), so
 * the compiler never instantiates it and its value type is not a type the
 * checker can hand back. It is read from the declarations instead: an alias
 * is followed with its arguments bound to its parameters, and a mapped type
 * or an index signature is asked for its value. No name is read; `Record` is
 * a mapped type like any other.
 *
 * A union is a map of argument lists when one member is and no member is an
 * object whose values are something else. A member that is no object map (a
 * tuple a library uses as a sentinel) says nothing either way.
 */

import * as ts from 'typescript';

type Bindings = ReadonlyMap<ts.TypeParameterDeclaration, Bound>;
interface Bound {
  node: ts.TypeNode;
  bindings: Bindings;
}

const MAX_DEPTH = 8;

export function constraintDemandsArgumentLists(
  checker: ts.TypeChecker,
  constraint: ts.TypeNode
): boolean {
  return mapValues(checker, { node: constraint, bindings: new Map() }, 0) === 'lists';
}

type Verdict = 'lists' | 'other' | 'silent';

/** What `bound` says about the values of the map it writes. */
function mapValues(checker: ts.TypeChecker, bound: Bound, depth: number): Verdict {
  if (depth > MAX_DEPTH) return 'other';
  const { node, bindings } = bound;
  if (ts.isParenthesizedTypeNode(node)) {
    return mapValues(checker, { node: node.type, bindings }, depth + 1);
  }
  if (ts.isUnionTypeNode(node)) {
    const verdicts = node.types.map((member) =>
      mapValues(checker, { node: member, bindings }, depth + 1)
    );
    if (verdicts.includes('other')) return 'other';
    return verdicts.includes('lists') ? 'lists' : 'silent';
  }
  if (ts.isMappedTypeNode(node)) {
    return node.type && isList(checker, { node: node.type, bindings }, depth + 1)
      ? 'lists'
      : 'other';
  }
  if (ts.isTypeLiteralNode(node)) {
    const values = node.members.flatMap((member) =>
      ts.isIndexSignatureDeclaration(member) || ts.isPropertySignature(member)
        ? member.type
          ? [member.type]
          : []
        : [undefined]
    );
    if (values.length === 0) return 'other';
    return values.every((value) => value && isList(checker, { node: value, bindings }, depth + 1))
      ? 'lists'
      : 'other';
  }
  if (ts.isTupleTypeNode(node) || ts.isArrayTypeNode(node)) return 'silent';
  if (ts.isTypeReferenceNode(node)) {
    const followed = follow(checker, bound);
    return followed ? mapValues(checker, followed, depth + 1) : 'other';
  }
  return 'other';
}

/** Whether `bound` is an array or tuple type. */
function isList(checker: ts.TypeChecker, bound: Bound, depth: number): boolean {
  if (depth > MAX_DEPTH) return false;
  const { node, bindings } = bound;
  if (ts.isParenthesizedTypeNode(node)) return isList(checker, { node: node.type, bindings }, depth + 1);
  if (ts.isTypeOperatorNode(node) && node.operator === ts.SyntaxKind.ReadonlyKeyword) {
    return isList(checker, { node: node.type, bindings }, depth + 1);
  }
  if (ts.isArrayTypeNode(node) || ts.isTupleTypeNode(node)) return true;
  if (ts.isTypeReferenceNode(node)) {
    const followed = follow(checker, bound);
    if (followed) return isList(checker, followed, depth + 1);
  }
  const type = checker.getTypeFromTypeNode(node);
  return !(type.flags & ts.TypeFlags.TypeParameter) && checker.isArrayLikeType(type);
}

/**
 * The node a type reference stands for: a bound type parameter's argument,
 * or a type alias's body with its arguments bound. `undefined` for anything
 * else (an interface, a class, an unbound parameter).
 */
function follow(checker: ts.TypeChecker, bound: Bound): Bound | undefined {
  const node = bound.node as ts.TypeReferenceNode;
  let symbol = checker.getSymbolAtLocation(node.typeName);
  if (symbol && symbol.flags & ts.SymbolFlags.Alias) symbol = checker.getAliasedSymbol(symbol);
  const declaration = symbol?.declarations?.[0];
  if (!declaration) return undefined;
  if (ts.isTypeParameterDeclaration(declaration)) return bound.bindings.get(declaration);
  if (!ts.isTypeAliasDeclaration(declaration)) return undefined;
  const bindings = new Map<ts.TypeParameterDeclaration, Bound>();
  const parameters = declaration.typeParameters ?? [];
  parameters.forEach((parameter, index) => {
    const argument = node.typeArguments?.[index] ?? parameter.default;
    if (argument) {
      bindings.set(parameter, {
        node: argument,
        bindings: node.typeArguments?.[index] ? bound.bindings : new Map(),
      });
    }
  });
  return { node: declaration.type, bindings };
}
