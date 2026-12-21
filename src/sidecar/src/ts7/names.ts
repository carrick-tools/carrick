/**
 * Names TypeScript 7 reads another way than TypeScript 6, read as TypeScript
 * 6 does. The engine's rows hold a name, the place it is declared and whether
 * its module publishes it, and what the engine asks about next follows from
 * them. The checker (`checker.ts`) puts every symbol it gives for a place
 * through here.
 */

import { ts } from './syntax.js';

const { SyntaxKind, ObjectFlags, TypeFlags } = ts;

const isJavaScript = (node: any): boolean => /\.[cm]?jsx?$/.test(node.getSourceFile()?.fileName ?? '');
/** In an ES module, `module` and `exports` are names like any other. */
const isCommonJs = (node: any): boolean => isJavaScript(node) && !!node.getSourceFile().commonJsModuleIndicator;
const isAccess = (node: any): boolean => node?.kind === SyntaxKind.PropertyAccessExpression;
const isAssignment = (node: any): boolean => node?.kind === SyntaxKind.BinaryExpression && node.operatorToken.kind === SyntaxKind.EqualsToken;
/** The assignment `node` is the target of. */
const assignedIn = (node: any): any => (isAssignment(node.parent) && node.parent.left === node ? node.parent : undefined);

/** `module.exports` */
const isModuleExports = (node: any): boolean =>
  isAccess(node) && node.expression.kind === SyntaxKind.Identifier && node.expression.text === 'module' && node.name.text === 'exports';

/** `{ one, two }`, and `{}`: TypeScript 6 makes such an object's names the module's own exports, and no symbol for the object. */
const isListOfNames = (node: any): boolean =>
  node.kind === SyntaxKind.ObjectLiteralExpression && node.properties.every((each: any) => each.kind === SyntaxKind.ShorthandPropertyAssignment);

/** What `a = b = value` assigns in the end. */
const valueOf = (assignment: any): any => {
  let value = assignment.right;
  while (isAssignment(value)) value = value.right;
  return value;
};

/** Whether a name is the `module` or the `exports` of a CommonJS file's own exports. */
export function namesCommonJsModule(node: any): boolean {
  return namesModuleExports(node) || (node.kind === SyntaxKind.Identifier && node.text === 'exports' && isAccess(node.parent) && node.parent.expression === node && isCommonJs(node));
}

/** The assignment `module.exports = value` whose `module` or `exports` a name is, where the value is an export of its own. */
export function exportsWhole(node: any): any {
  const assignment = namesModuleExports(node) && assignedIn(node.parent);
  return assignment && !isListOfNames(valueOf(assignment)) ? assignment : undefined;
}
const namesModuleExports = (node: any): boolean =>
  node.kind === SyntaxKind.Identifier && (node.text === 'module' || node.text === 'exports') && isModuleExports(node.parent) && isCommonJs(node);

/**
 * The first `module` of a CommonJS file's `module.exports`, for the file's own
 * `module` anywhere in it (`require.main === module`): TypeScript 6 declares
 * the name there, and TypeScript 7 at the top of the file.
 */
const firsts = new WeakMap<object, any>();
export function firstModule(node: any, symbol: any): any {
  if (node.kind !== SyntaxKind.Identifier || node.text !== 'module' || !isCommonJs(node)) return undefined;
  const file = node.getSourceFile();
  // A variable of that name is its own.
  if (symbol.valueDeclaration !== file) return undefined;
  if (!firsts.has(file)) {
    const first = (at: any): any => (isModuleExports(at) ? at.expression : at.forEachChild(first));
    firsts.set(file, first(file));
  }
  return firsts.get(file);
}

/** The `name` that `exports.name = value` assigns, for its `exports`: the two have one symbol in TypeScript 6. */
export function assignedExport(node: any): any {
  if (node.kind !== SyntaxKind.Identifier || node.text !== 'exports' || !isAccess(node.parent)) return undefined;
  const access = node.parent;
  return access.expression === node && assignedIn(access) && isCommonJs(node) ? access.name : undefined;
}

/**
 * Whether a declaration is the `one` of `module.exports = { one }`, which
 * stands for the variable it names in TypeScript 6 and is a property of its
 * own in TypeScript 7.
 */
export function standsForValue(declaration: any): boolean {
  if (declaration?.kind !== SyntaxKind.ShorthandPropertyAssignment || !isListOfNames(declaration.parent) || !isJavaScript(declaration)) return false;
  let assignment = declaration.parent;
  while (isAssignment(assignment.parent) && assignment.parent.right === assignment) assignment = assignment.parent;
  return isAssignment(assignment) && isModuleExports(assignment.left);
}

const TAG_OF = new Set<number>([SyntaxKind.JsxOpeningElement, SyntaxKind.JsxSelfClosingElement, SyntaxKind.JsxClosingElement]);
/**
 * Whether an index signature is the symbol of a name read through it
 * (`env.HOME`). TypeScript 6 says so only where the type that is read declares
 * the signature itself: not one it inherits, and not a class, a generic type,
 * or a type that names `this`, whose members it makes anew without it. A JSX
 * tag is read on `JSX.IntrinsicElements`.
 */
export function isOwnIndex(index: any, node: any, typeAt: (node: any) => any): boolean {
  if (TAG_OF.has(node.parent?.kind)) return !!index.declarations?.some((each: any) => each.parent.name?.text === 'IntrinsicElements');
  const access = isAccess(node) || node.kind === SyntaxKind.QualifiedName ? node : node.parent;
  if (!isAccess(access) && access?.kind !== SyntaxKind.QualifiedName) return false;
  const read = typeAt(access.expression ?? access.left);
  if (!(read.flags & TypeFlags.Object) || read.objectFlags & (ObjectFlags.Reference | ObjectFlags.Instantiated)) return false;
  const declared = read.symbol?.declarations ?? [];
  return !!index.declarations?.some((each: any) => declared.includes(each.parent));
}

/**
 * Whether a name is the `a` of `interface X extends a.b.C` or
 * `class X implements a.b.C`: an expression in TypeScript 6, whose type is the
 * namespace's, and part of a type's name in TypeScript 7, which gives it none.
 */
export function isNamespaceOfHeritage(node: any): boolean {
  if (node.kind !== SyntaxKind.Identifier && !isAccess(node)) return false;
  let top = node.parent?.name === node ? node.parent : node;
  if (!isAccess(top.parent) || top.parent.expression !== top) return false;
  while (isAccess(top.parent) && top.parent.expression === top) top = top.parent;
  const clause = top.parent?.kind === SyntaxKind.ExpressionWithTypeArguments ? top.parent.parent : undefined;
  if (clause?.kind !== SyntaxKind.HeritageClause) return false;
  return clause.token === SyntaxKind.ImplementsKeyword || clause.parent.kind === SyntaxKind.InterfaceDeclaration;
}
