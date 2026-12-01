// carrick#4721: a route whose reply already differs from its caller's type is checked on the properties that do not
// differ. The row's stated type is split per top-level property (one `__carrick_Only` check each, one pull); the
// properties whose check speaks are the row's "dropped" list, and the row is armed as ONE check whose stated type is
// the expected type without them (`__carrick_Omit`). Pure text: the runtime holds the state and asks the compiler.
// place.ts stays parse-free; this file parses a stated type with the `typescript` package, as anchor.ts does.

import ts from "typescript";

/**
 * The top-level property names of a stated type's text: type literals, their unions (`null` and `undefined` members
 * are fine), arrays, intersections and parentheses. Null when any other node appears (a named type, a primitive, a
 * method signature, a computed name) or when no name is found: such a row is never split.
 */
export function topKeys(type: string): string[] | null {
  const sf = ts.createSourceFile("narrow.ts", `type __X = ${type};`, ts.ScriptTarget.Latest, true);
  const alias = sf.statements[0];
  if (alias === undefined || !ts.isTypeAliasDeclaration(alias) || sf.statements.length !== 1) return null;
  const names = new Set<string>();
  const walk = (node: ts.TypeNode): boolean => {
    if (ts.isParenthesizedTypeNode(node)) return walk(node.type);
    if (ts.isUnionTypeNode(node) || ts.isIntersectionTypeNode(node)) return node.types.every(walk);
    if (ts.isArrayTypeNode(node)) return walk(node.elementType);
    if (ts.isLiteralTypeNode(node) && node.literal.kind === ts.SyntaxKind.NullKeyword) return true;
    if (node.kind === ts.SyntaxKind.UndefinedKeyword) return true;
    if (!ts.isTypeLiteralNode(node)) return false;
    for (const member of node.members) {
      if (ts.isIndexSignatureDeclaration(member)) continue;
      if (!ts.isPropertySignature(member) || !(ts.isIdentifier(member.name) || ts.isStringLiteral(member.name))) return false;
      names.add(member.name.text);
    }
    return true;
  };
  return walk(alias.type) && names.size > 0 ? [...names] : null;
}

/**
 * The helpers a narrowed or split check appends to the check namespace. Every object is intersected with an index
 * signature so it is never a weak type: dropping the only required property would leave an all-optional type, and the
 * compiler's weak-type rule would speak on a value that shares none of its properties.
 */
export const NARROW_HELPERS: string[] = [
  "type __carrick_NotWeak = { [__carrick_k: string]: any };",
  "type __carrick_Omit<T, K extends PropertyKey> = T extends readonly (infer E)[] ? readonly __carrick_Omit<E, K>[] : T extends (...a: any[]) => any ? T : T extends object ? { [P in keyof T as P extends K ? never : P]: T[P] } & __carrick_NotWeak : T;",
  "type __carrick_Only<T, K extends PropertyKey> = T extends readonly (infer E)[] ? readonly __carrick_Only<E, K>[] : T extends (...a: any[]) => any ? T : T extends object ? { [P in keyof T as P extends K ? P : never]: T[P] } & __carrick_NotWeak : T;",
];

/** The stated type without the dropped properties (`never` for an empty list keeps the text valid; the runtime never states one). */
export const narrowedType = (type: string, dropped: readonly string[]): string => `__carrick_Omit<(${type}), ${dropped.length === 0 ? "never" : dropped.map((k) => JSON.stringify(k)).join(" | ")}>`;

/** The stated type reduced to one property: the split check of that property. */
export const onlyType = (type: string, key: string): string => `__carrick_Only<(${type}), ${JSON.stringify(key)}>`;
