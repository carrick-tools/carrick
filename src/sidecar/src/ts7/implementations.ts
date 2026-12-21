/**
 * Go-to-implementation, for the engine's own walk (`implementations.ts`).
 *
 * TypeScript 7 gives every reference to a name and what is related to it, its
 * base members included. TypeScript 6's implementing search takes fewer: it
 * never reaches one implementer through a base it shares with another. So each
 * reference that could name an implementation is put to TypeScript 6's rule
 * (`findAllReferences.ts`), written out here over the compiler's answers:
 * - is it related to the name asked about without climbing to a base of that
 *   name (`related`);
 * - and what does it implement, if anything (`implementedAt`).
 *
 * Nothing here searches: a reference TypeScript 7 does not give is not found.
 * One is known, a literal expected to be a type parameter that may be
 * undefined or null (`R extends Port | undefined`). tsrs's go-to-implementation,
 * whose answers the index holds, leaves it out too (carrick#5735).
 */

import { namesCommonJsModule } from './names.js';
import type { LayerProgram } from './program.js';
import { NotAnswered, ts } from './syntax.js';

const { SyntaxKind, SymbolFlags, NodeFlags } = ts;

/** `FindAllReferences.EntryKind.Node`: the one kind the engine is given. */
const NODE = 1;
interface Entry {
  kind: number;
  node: any;
}
/** A declaration is named by its name. */
const entryOf = (node: any): Entry => ({ kind: NODE, node: node.name ?? node });

const oneOf = (...kinds: string[]) => {
  const set = new Set(kinds.map((kind) => SyntaxKind[kind]));
  return (node: any): boolean => !!node && set.has(node.kind);
};

// ---- what a place in the source is

const isDeclaration = oneOf(
  'ArrowFunction', 'BindingElement', 'ClassDeclaration', 'ClassExpression', 'ClassStaticBlockDeclaration', 'Constructor', 'EnumDeclaration',
  'EnumMember', 'ExportSpecifier', 'FunctionDeclaration', 'FunctionExpression', 'GetAccessor', 'ImportClause', 'ImportEqualsDeclaration',
  'ImportSpecifier', 'InterfaceDeclaration', 'JsxAttribute', 'MethodDeclaration', 'MethodSignature', 'ModuleDeclaration', 'NamespaceExportDeclaration',
  'NamespaceImport', 'NamespaceExport', 'Parameter', 'PropertyAssignment', 'PropertyDeclaration', 'PropertySignature', 'SetAccessor',
  'ShorthandPropertyAssignment', 'TypeAliasDeclaration', 'TypeParameter', 'VariableDeclaration', 'JSDocTypedefTag', 'JSDocCallbackTag',
  'JSDocPropertyTag', 'NamedTupleMember'
);
// TypeScript 7's function of this name asks only whether a node is of a kind a name can have.
ts.isDeclarationName = (node: any): boolean => isDeclaration(node.parent) && node.parent.name === node && !isPattern(node);

const isPattern = oneOf('ObjectBindingPattern', 'ArrayBindingPattern');
const isVariableLike = oneOf(
  'BindingElement', 'EnumMember', 'Parameter', 'PropertyAssignment', 'PropertyDeclaration', 'PropertySignature', 'ShorthandPropertyAssignment', 'VariableDeclaration'
);
const isModuleOrEnum = oneOf('ModuleDeclaration', 'EnumDeclaration');
const isClassOrInterface = oneOf('ClassDeclaration', 'ClassExpression', 'InterfaceDeclaration');
const isValueWithMembers = oneOf('ParenthesizedExpression', 'ArrowFunction', 'FunctionExpression', 'ObjectLiteralExpression', 'ClassExpression', 'ArrayLiteralExpression');

/** A declaration that is more than a type's: it has a body or a value, or it states one that is elsewhere. */
function isImplementation(node: any): boolean {
  if (node.flags & NodeFlags.Ambient) return !ts.isInterfaceDeclaration(node) && !ts.isTypeAliasDeclaration(node);
  if (isVariableLike(node)) return !!node.initializer;
  if (ts.isFunctionLikeDeclaration(node)) return !!node.body;
  return ts.isClassLike(node) || isModuleOrEnum(node);
}
/** The object, function or class an expression writes out. Parentheses stand for what they hold. */
function isWrittenOut(expression: any): boolean {
  return isValueWithMembers(expression) && (!ts.isParenthesizedExpression(expression) || isWrittenOut(expression.expression));
}
/** The class or interface whose heritage clause names `node`. */
function heirNaming(node: any): any {
  if (ts.isIdentifier(node) || ts.isPropertyAccessExpression(node)) return heirNaming(node.parent);
  const heir = ts.isExpressionWithTypeArguments(node) ? node.parent.parent : undefined;
  return isClassOrInterface(heir) ? heir : undefined;
}
const inTypeText = (node: any): boolean => ts.isQualifiedName(node) || ts.isTypeNode(node) || ts.isExpressionWithTypeArguments(node) || ts.isTypeElement(node);

/** Statements that hold the returns of the function they are in. */
const mayHoldReturn = oneOf(
  'CaseBlock', 'Block', 'IfStatement', 'DoStatement', 'WhileStatement', 'ForStatement', 'ForInStatement', 'ForOfStatement', 'WithStatement',
  'SwitchStatement', 'CaseClause', 'DefaultClause', 'LabeledStatement', 'TryStatement', 'CatchClause'
);
function returned(body: any): any[] {
  if (ts.isReturnStatement(body)) return body.expression ? [body.expression] : [];
  const found: any[] = [];
  if (mayHoldReturn(body)) body.forEachChild((child: any) => void found.push(...returned(child)));
  return found;
}
/** What `typed`, a declaration or an assertion that states a type, gives for it. */
function givenFor(typed: any): any[] {
  if (typed.initializer) return [typed.initializer];
  if (ts.isFunctionLike(typed) && typed.body) return ts.isBlock(typed.body) ? returned(typed.body) : [typed.body];
  return ts.isAssertionExpression(typed) || ts.isSatisfiesExpression(typed) ? [typed.expression] : [];
}

/** Whether a declaration is one of a value: a namespace is when a statement in it is. */
function declaresValue(node: any): boolean {
  if (oneOf('InterfaceDeclaration', 'TypeAliasDeclaration', 'TypeParameter', 'TypeLiteral', 'JSDocTypedefTag')(node)) return false;
  return !ts.isModuleDeclaration(node) || !node.body || holdsValue(node.body);
}
function holdsValue(node: any): boolean {
  if (ts.isModuleBlock(node)) return node.statements.some(holdsValue);
  if (ts.isEnumDeclaration(node)) return !(ts.getCombinedModifierFlags(node) & ts.ModifierFlags.Const);
  if (ts.isImportDeclaration(node) || ts.isImportEqualsDeclaration(node)) return !!(node.modifierFlags & ts.ModifierFlags.Export);
  if (ts.isExportDeclaration(node) && !node.moduleSpecifier && node.exportClause && ts.isNamedExports(node.exportClause)) {
    throw new NotAnswered('the compiler layer does not answer whether a namespace that only exports names is a value');
  }
  return declaresValue(node);
}
/** The declarations of the value a shorthand property (`{ send }`) takes. */
function shorthandValues(node: any, checker: any): any[] {
  const value = checker.getShorthandAssignmentValueSymbol(checker.getSymbolAtLocation(node)?.valueDeclaration);
  return (value?.declarations ?? []).filter(declaresValue);
}

/**
 * `A` in `import { A as B } from`, `export { A as B } from` and `import('…').A`,
 * and the path in an `import('…')` of a module that is one exported value:
 * TypeScript 6 takes the name itself, and puts it to no rule.
 */
function isNamedFromModule(reference: any): boolean {
  const { parent } = reference;
  if (ts.isImportSpecifier(parent)) return parent.propertyName === reference;
  if (ts.isExportSpecifier(parent)) return parent.propertyName === reference && !!parent.parent.parent.moduleSpecifier;
  if (ts.isStringLiteral(reference)) return ts.isLiteralTypeNode(parent) && ts.isImportTypeNode(parent.parent) && !parent.parent.qualifier;
  return isFromImportType(reference);
}
function isFromImportType(reference: any): boolean {
  let name = reference;
  while (ts.isQualifiedName(name.parent) && name.parent.left === name) name = name.parent;
  return ts.isImportTypeNode(name.parent) && name.parent.qualifier === name;
}

/** What a reference implements, and the node whose stated type it is, where it is one. */
function implementedAt(reference: any, checker: any): { nodes: any[]; typed?: any } {
  if (ts.isDeclarationName(reference) && isImplementation(reference.parent)) return { nodes: [reference] };
  if (reference.kind !== SyntaxKind.Identifier) return { nodes: [] };
  const nodes = ts.isShorthandPropertyAssignment(reference.parent) ? shorthandValues(reference, checker) : [];
  const heir = heirNaming(reference);
  if (heir) return { nodes: [...nodes, heir] };
  let type = reference;
  while (inTypeText(type.parent)) type = type.parent;
  const typed = type.parent;
  return typed.type === type ? { nodes: [...nodes, ...givenFor(typed).filter(isWrittenOut)], typed } : { nodes };
}

// ---- which symbols a place in the source stands for

const MEMBERS_OF = SymbolFlags.Class | SymbolFlags.Interface;

/** The types a class or interface says it extends or implements. */
const heritageOf = (declaration: any): any[] =>
  isClassOrInterface(declaration) ? (declaration.heritageClauses ?? []).flatMap((clause: any) => [...clause.types]) : [];
const supertypes = (symbol: any, checker: any): any[] =>
  (symbol.declarations ?? []).flatMap(heritageOf).map((type: any) => checker.getTypeAtLocation(type)).filter((type: any) => type?.symbol);

/** The members `name` of everything the class or interface `owner` extends or implements, however far up. */
function baseMembers(owner: any, name: string, checker: any): any[] {
  const found: any[] = [];
  const seen = new Set<any>();
  const climb = (symbol: any) => {
    if (!(symbol.flags & MEMBERS_OF) || seen.has(symbol)) return;
    seen.add(symbol);
    for (const type of supertypes(symbol, checker)) {
      const member = checker.getPropertyOfType(type, name);
      if (member) found.push(...checker.getRootSymbols(member));
      climb(type.symbol);
    }
  };
  climb(owner);
  return found;
}

const isLiteralText = (node: any): boolean => ts.isStringLiteralLike(node) || ts.isNumericLiteral(node);
/** The member of an object literal, or the attribute of an element, that `node` names. */
function literalMember(node: any): any {
  const member = isLiteralText(node) && ts.isComputedPropertyName(node.parent) ? node.parent.parent : node.parent?.name === node ? node.parent : undefined;
  const named = isLiteralText(node) || ts.isIdentifier(node) || ts.isJsxNamespacedName(node);
  return named && member && ts.isObjectLiteralElement(member) && oneOf('ObjectLiteralExpression', 'JsxAttributes')(member.parent) ? member : undefined;
}
function propertyName(name: any): string | undefined {
  if (ts.isComputedPropertyName(name)) return isLiteralText(name.expression) ? name.expression.text : undefined;
  return ts.isJsxNamespacedName(name) ? `${name.namespace.text}:${name.name.text}` : name.text;
}
const isLiteralType = (type: any): boolean =>
  !!(type.flags & (ts.TypeFlags.Boolean | ts.TypeFlags.Unit)) || (type.isUnion() && (!!(type.flags & ts.TypeFlags.EnumLiteral) || type.types.every((each: any) => each.flags & ts.TypeFlags.Unit)));
/** Whether a literal's own `kind: 'a'` says it is not the `type` of a union. */
const ruledOut = (type: any, literal: any, checker: any): boolean =>
  literal.properties.some((property: any) => {
    const name = property.name && propertyName(property.name);
    const expected = name !== undefined && checker.getTypeOfPropertyOfType(type, name);
    return !!expected && isLiteralType(expected) && !checker.isTypeAssignableTo(checker.getTypeAtLocation(property), expected);
  });
/** The members of the type expected of an object literal that its own `member` is written for. */
function expectedMembers(member: any, checker: any): any[] {
  const expected = checker.getContextualType(member.parent)?.getNonNullableType();
  const name = expected && propertyName(member.name);
  if (!name) return [];
  const of = (types: any[]) => types.map((type) => type.getProperty(name)).filter(Boolean);
  if (!expected.isUnion()) return of([expected]);
  const possible = expected.types.filter((type: any) => !ruledOut(type, member.parent, checker));
  return of(possible.length === 0 ? expected.types : possible);
}

interface Related {
  symbol: any;
  /** The class or interface whose base it is a member of, where that is how it is related. */
  through?: any;
}
/**
 * The symbols `symbol`, read at `node`, can stand for, by what TypeScript 6
 * asks of a member. Only a member has bases, so the rest of its rule (what an
 * alias or a shorthand property's value is) could turn no reference away.
 */
function related(checker: any, symbol: any, node: any): Related[] {
  const found: Related[] = [];
  const withRoots = (from: any) => {
    for (const root of checker.getRootSymbols(from)) {
      found.push({ symbol: root });
      const owner = root.parent;
      if (!owner || !(owner.flags & MEMBERS_OF)) continue;
      for (const base of baseMembers(owner, root.name, checker)) found.push({ symbol: base, through: owner });
    }
  };
  const member = literalMember(node);
  if (member) expectedMembers(member, checker).forEach(withRoots);
  withRoots(symbol);
  const { parent } = node;
  // `const { send } = port` names the member too.
  if (parent && ts.isBindingElement(parent) && ts.isObjectBindingPattern(parent.parent) && ts.isIdentifier(parent.name) && !parent.propertyName) {
    const taken = checker.getPropertyOfType(checker.getTypeAtLocation(parent.parent), parent.name.text);
    if (taken) withRoots(taken);
  }
  return found;
}

/** The classes and interfaces `a` can be in `a.send`, where they do not declare `send` themselves. */
function receivers(node: any, symbol: any, checker: any): any[] {
  if (!ts.isPropertyAccessExpression(node.parent) || node.parent.name !== node) return [];
  const type = checker.getTypeAtLocation(node.parent.expression);
  const types = type.isUnionOrIntersection() ? type.types : type.symbol === symbol.parent ? [] : [type];
  return types.map((each: any) => each.symbol).filter((each: any) => each && each.flags & MEMBERS_OF);
}

// ---- the search

const unanswered = (what: string) => new NotAnswered(`the compiler layer does not answer the implementations of ${what}`);

/** The entries of TypeScript 6's implementing search at `node`; undefined where it is asked of nothing. */
function implementationsAt(node: any, program: LayerProgram): Entry[] | undefined {
  const { checker } = program;
  const isThis = node.kind === SyntaxKind.ThisKeyword;
  if (!isThis && ts.isKeywordKind(node.kind)) throw unanswered(`the keyword ${SyntaxKind[node.kind]}`);
  const symbol = checker.getSymbolAtLocation(node);
  if (!symbol) return undefined;
  if (ts.isNamespaceExportDeclaration(node.parent)) throw unanswered('a global namespace export');
  const file = symbol.declarations?.find(ts.isSourceFile);
  if (namesCommonJsModule(node) || symbol.escapedName === 'export=' || (file && (file.commonJsModuleIndicator || symbol.exports.has('export=') || symbol.flags & SymbolFlags.Transient))) {
    throw unanswered('a CommonJS module, or of several modules in one');
  }
  // A module is implemented wherever it is named.
  if (file) return program.namedAt(node).map(entryOf);

  // `this`, in a static member, is searched for as its class is, which TypeScript 7 does not do from the keyword.
  const from = isThis ? symbol.declarations?.find(ts.isClassLike)?.name : node;
  if (!from || (ts.isIdentifier(node) && node.text === 'this')) throw unanswered('`this` outside a named class');
  const searchedFor = related(checker, symbol, node);
  const own = new Set(searchedFor.filter((each) => !each.through).map((each) => each.symbol));
  const withBases = new Set(searchedFor.map((each) => each.symbol));
  const through = receivers(node, symbol, checker);
  const inherits = inheritance(checker);
  /**
   * Whether TypeScript 6 takes the reference. It does when the reference
   * stands for what is searched for; when TypeScript 7 gave it for neither
   * that nor a base of it, it was found by following an import or an export,
   * which both do alike.
   */
  const isTaken = (reference: any): boolean => {
    const at = checker.getSymbolAtLocation(reference);
    if (!at) return false;
    const stands = related(checker, at, reference);
    const mayClimb = (owner: any) => through.length === 0 || through.some((receiver) => inherits(owner, receiver));
    return stands.some((each) => own.has(each.symbol) && (!each.through || mayClimb(each.through))) || !stands.some((each) => withBases.has(each.symbol));
  };
  const entries: Entry[] = [];
  const seen = new Set<any>();
  const named = new Set<any>();
  for (const reference of program.namedAt(from)) {
    // Once: a second time, the file it is in was searched for the name as well.
    if (isNamedFromModule(reference) && !named.has(reference)) {
      named.add(reference);
      entries.push(entryOf(reference));
      continue;
    }
    if (reference.kind === SyntaxKind.ThisKeyword) {
      if (!isThis) entries.push(entryOf(reference));
      continue;
    }
    const { nodes, typed } = implementedAt(reference, checker);
    if (nodes.length === 0 || (typed && seen.has(typed)) || !isTaken(reference)) continue;
    // `A & (A | B)` names one type twice and is implemented once.
    if (typed) seen.add(typed);
    entries.push(...nodes.map(entryOf));
  }
  return entries;
}

/** Whether a class or interface is another, or comes from it. */
function inheritance(checker: any): (symbol: any, from: any) => boolean {
  const known = new Map<any, Map<any, boolean>>();
  const inherits = (symbol: any, from: any): boolean => {
    if (symbol === from) return true;
    const answers = known.get(from) ?? new Map<any, boolean>();
    known.set(from, answers);
    if (!answers.has(symbol)) {
      // False while it is worked out, so a circle ends.
      answers.set(symbol, false);
      answers.set(symbol, supertypes(symbol, checker).some((type) => inherits(type.symbol, from)));
    }
    return answers.get(symbol)!;
  };
  return inherits;
}

// ---- under the names the engine calls

const ids = new WeakMap<object, number>();
let lastId = 0;
ts.getNodeId = (node: object): number => {
  if (!ids.has(node)) ids.set(node, (lastId += 1));
  return ids.get(node)!;
};
ts.addToSeen = <T>(seen: Set<T>, key: T): boolean => !seen.has(key) && !!seen.add(key);
ts.createQueue = <T>(items: readonly T[]) => {
  const waiting = [...items];
  return {
    isEmpty: () => waiting.length === 0,
    enqueue: (...more: T[]) => void waiting.push(...more),
    dequeue: () => waiting.shift(),
  };
};
ts.isSuperProperty = (node: any): boolean => ts.isAccessExpression(node) && node.expression.kind === SyntaxKind.SuperKeyword;
ts.FindAllReferences = {
  getReferenceEntriesForNode: (_position: number, node: any, program: LayerProgram, files: readonly any[], _cancel: unknown, options?: { implementations?: boolean }) => {
    if (!options?.implementations) throw new NotAnswered('the compiler layer answers getReferenceEntriesForNode for implementations only');
    if (files.length !== program.getSourceFiles().length) throw new NotAnswered('the compiler layer searches every file of a program');
    return implementationsAt(node, program);
  },
  Core: {
    getReferenceEntriesForShorthandPropertyAssignment: (node: any, checker: any, add: (node: any) => void) => shorthandValues(node, checker).forEach(add),
  },
};
