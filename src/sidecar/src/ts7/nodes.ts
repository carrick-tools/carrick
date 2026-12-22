/**
 * Syntax nodes as TypeScript 6 shapes them.
 *
 * TypeScript 7's nodes are read out of the bytes its process sends, all with
 * one class (`RemoteNode`). Its syntax tree is TypeScript 6's, but for the few
 * kinds and members written here: `test/ts7-layer.test.ts` reads the engine's
 * own source with both and compares every node.
 */

import { apiModule } from './session.js';
import type { Printed } from './printed-symbols.js';
import { ts } from './syntax.js';

const { RemoteNode, RemoteNodeList } = apiModule('api/node/node.generated.js');
const { childProperties } = apiModule('api/node/protocol.js');
const { SyntaxKind } = ts;

/** Who answers `node.symbol`: the program that last read the node's file. Set by `program.ts`. */
export const boundBy = new WeakMap<object, { symbolOf(node: any): any }>();

/** The symbols of the names in a tree the checker built, by its top node. Set by `checker.ts`. */
export const printedFrom = new WeakMap<object, () => Printed>();
const topOf = (node: any): any => {
  let top = node;
  while (top.parent) top = top.parent;
  return top;
};

/** How TypeScript 7 itself reads `name`, before anything here replaces it. */
const nativeGetter = (prototype: any, name: string): ((this: any) => any) => {
  for (let at = prototype; at; at = Object.getPrototypeOf(at)) {
    const found = Object.getOwnPropertyDescriptor(at, name);
    if (found) return found.get!;
  }
  return () => undefined;
};
const answer = (prototype: any, name: string, get: (this: any) => unknown) =>
  Object.defineProperty(prototype, name, { configurable: true, get });
const onNode = (name: string, get: (this: any) => unknown) => answer(RemoteNode.prototype, name, get);

// ---- kinds

const kindOf = nativeGetter(RemoteNode.prototype, 'kind');
/** A child by TypeScript 7's own name for it. */
const child = (node: any, name: string): any => {
  const order = childProperties[kindOf.call(node)]?.indexOf(name) ?? -1;
  return order < 0 ? undefined : node.getChildAtOrder(order);
};
/** What an interface extends is an expression in TypeScript 6 and a type in TypeScript 7. */
const isHeritage = (node: any): boolean => kindOf.call(node) === SyntaxKind.TypeReference && !!node.parent && kindOf.call(node.parent) === SyntaxKind.HeritageClause;
/** `A.B` in `extends A.B`: a member access in TypeScript 6. */
const isHeritageName = (node: any): boolean => {
  if (kindOf.call(node) !== SyntaxKind.QualifiedName) return false;
  let top = node.parent;
  while (top && kindOf.call(top) === SyntaxKind.QualifiedName) top = top.parent;
  return !!top && isHeritage(top);
};
onNode('kind', function () {
  const kind = kindOf.call(this);
  if (kind === SyntaxKind.TypeReference) return isHeritage(this) ? SyntaxKind.ExpressionWithTypeArguments : kind;
  if (kind === SyntaxKind.QualifiedName) return isHeritageName(this) ? SyntaxKind.PropertyAccessExpression : kind;
  // A hole in an array pattern, `[, second]`.
  if (kind === SyntaxKind.BindingElement) return child(this, 'name') ? kind : SyntaxKind.OmittedExpression;
  return kind;
});
RemoteNode.prototype.getNamedChild = function (name: string) {
  return child(this, name);
};
// How the compiler is told which node is meant: by its own kind.
onNode('id', function () {
  return `${this.index}.${kindOf.call(this)}.${this.sourceFile.path}`;
});

// ---- members under another name

/** `name` is what TypeScript 7 calls it, where it does not know TypeScript 6's. */
const alsoNamed = (name: string, other: (node: any) => any) => {
  const own = nativeGetter(RemoteNode.prototype, name);
  onNode(name, function () {
    return own.call(this) ?? other(this);
  });
};
const postfix = (kind: number) => (node: any) => {
  const token = child(node, 'postfixToken');
  return token?.kind === kind ? token : undefined;
};
alsoNamed('questionToken', postfix(SyntaxKind.QuestionToken));
alsoNamed('exclamationToken', postfix(SyntaxKind.ExclamationToken));
alsoNamed('default', (node) => child(node, 'defaultType'));
alsoNamed('expression', (node) => (isHeritage(node) ? child(node, 'typeName') : isHeritageName(node) ? child(node, 'left') : undefined));
alsoNamed('name', (node) => (isHeritageName(node) ? child(node, 'right') : undefined));
onNode('escapedText', function () {
  return this.text;
});

// ---- what TypeScript 6's binder leaves on a node

const nativeFlags = nativeGetter(RemoteNode.prototype, 'flags');
// TypeScript 7 says both by the module's keyword, and reads `declare global` as `module global`.
onNode('flags', function () {
  const flags = nativeFlags.call(this);
  if (kindOf.call(this) !== SyntaxKind.ModuleDeclaration || this.name?.kind !== SyntaxKind.Identifier) return flags;
  if (this.name.text === 'global') return flags | ts.NodeFlags.GlobalAugmentation;
  return this.keyword === SyntaxKind.NamespaceKeyword ? flags | ts.NodeFlags.Namespace : flags;
});
onNode('symbol', function () {
  const top = topOf(this);
  return printedFrom.has(top) ? printedFrom.get(top)!().names.get(this) : boundBy.get(this.getSourceFile())?.symbolOf(this);
});
onNode('modifierFlagsCache', function () {
  return this.modifierFlags ?? 0;
});
// The compiler's scopes stay in its process. The engine reads none.
onNode('locals', () => undefined);

// ---- places

/**
 * Built patterns whose declaration ends its names with a comma. TypeScript 7
 * prints a parameter's pattern as its declaration writes it, but its built
 * nodes come with no sign of the comma (`commas` in checker.ts finds it).
 */
export const commaAfter = new WeakSet<object>();
// What the checker built has no place: -1. A pattern's elements, or its list,
// come as -2, and a list that ends apart from its last element is printed with
// a comma after it: so only where `commaAfter` holds the pattern.
for (const prototype of [RemoteNode.prototype, RemoteNodeList.prototype]) {
  for (const name of ['pos', 'end']) {
    const own = nativeGetter(prototype, name);
    answer(prototype, name, function () {
      const at = own.call(this);
      return at < -1 && prototype === RemoteNode.prototype && commaAfter.has(this.parent) ? at : Math.max(at, -1);
    });
  }
}
const trailing = nativeGetter(RemoteNodeList.prototype, 'hasTrailingComma');
answer(RemoteNodeList.prototype, 'hasTrailingComma', function () {
  return this.pos >= 0 && trailing.call(this);
});
