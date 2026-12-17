/**
 * Where a site is, and whether its type is framework machinery: one answer for
 * the inferrer and the capture (carrick#3500).
 *
 * Both find the node a locator's text names near its line, then refuse to
 * publish a type that is HTTP transport machinery. Each used to keep its own
 * copy, and the copies disagreed (string quotes in the locator, which shapes
 * of machinery were refused), so a wrong node or a transport type could be
 * published by one path and refused by the other. They share the text rule
 * here: the inferrer runs `nodeByLocatorText`, the capture an exact match
 * alone (`firstExactLocatorMatch`). The module lives inside `capture/`
 * because that bundle may import only itself and `typescript`; the inferrer
 * reaches it through `capture/index.js` and hands it compiler nodes.
 */

import ts from 'typescript';
import { isDroppedReplyStatus, replyStatus } from './reply-status.js';
import { joinTypes } from './result-label.js';

// ===========================================================================
// Call-result locators
// ===========================================================================

/**
 * The call a `call_result` locator's node names, or undefined when it names
 * none (carrick#2056, carrick#4232): one rule for the inferrer and the capture.
 *
 * A call's result is read off the call. The node may wrap the call in what
 * leaves its value as it is (`await`, parentheses, `as`, `<T>`, `!`,
 * `satisfies`) or be the variable the call initialises. Anything else, a JSX
 * element whose attribute holds a call included, is not the call's result.
 */
export function callNamedBy(node: ts.Node | undefined): ts.CallExpression | undefined {
  let current = node;
  if (current && ts.isVariableDeclaration(current)) current = current.initializer;
  while (current && wrapsValueTransparently(current)) current = current.expression;
  return current && ts.isCallExpression(current) ? current : undefined;
}

/**
 * A wrapper that leaves its operand's value as it is: `await`, parentheses,
 * `!`, a cast, `satisfies`.
 */
export function wrapsValueTransparently(
  node: ts.Node
): node is
  | ts.AwaitExpression
  | ts.ParenthesizedExpression
  | ts.NonNullExpression
  | ts.AsExpression
  | ts.TypeAssertion
  | ts.SatisfiesExpression {
  return (
    ts.isAwaitExpression(node) ||
    ts.isParenthesizedExpression(node) ||
    ts.isNonNullExpression(node) ||
    ts.isAsExpression(node) ||
    ts.isTypeAssertionExpression(node) ||
    ts.isSatisfiesExpression(node)
  );
}

/** Why a call-result locator is refused, worded once for both readers. */
export function callResultNamesNoCall(where: string): string {
  return `the call-result locator at ${where} names no call; a call's result is read off the call, so the anchor abstains`;
}

// ===========================================================================
// Framework machinery
// ===========================================================================

/**
 * Strongly-discriminating member names of HTTP transport machinery: a
 * fetch/DOM `Response` & `Request`, a Node `http.ServerResponse`, a framework
 * reply object. A type declared in a lib or installed-dependency origin that
 * carries a subset of these is framework machinery, never a user contract: the
 * PRODUCER-side structural mirror of the consumer `machineryIndicators`
 * (ExtractionConfig), used to reject a wrapper envelope whose response field is
 * a raw `Response` (carrick#371) instead of emitting it as a comparable type.
 *
 * Framework-agnostic by construction: no framework NAME appears here, only the
 * shared HTTP-message surface. The names are deliberately the ones no
 * JSON payload ever carries (`ok`, `redirected`, `bodyUsed`, `arrayBuffer`,
 * `writeHead`, ...), so the origin gate + `MACHINERY_INDICATOR_THRESHOLD` never
 * fire on real data.
 */
export const MACHINERY_MEMBER_INDICATORS = new Set<string>([
  // fetch / DOM Response & Request body-consumer surface
  'ok',
  'redirected',
  'bodyUsed',
  'arrayBuffer',
  'blob',
  'formData',
  'clone',
  'json',
  'statusText',
  // FROZEN (old path, 2026-10-21): the reply-object half below only (the
  // fetch half above and the threshold stay). Deletions and safety fixes
  // only. Fixes for wrong or missing types go in labelled reply objects
  // (carrick#2472 C4) and the language library rows (carrick#2445). Delete
  // when a delete-and-replay on the four repos moves no row wrongly, after
  // carrick-cloud#2379 and carrick#2445 (carrick#2472, C6).
  // Node http ServerResponse / reply-object surface
  'statusCode',
  'statusMessage',
  'setHeader',
  'getHeader',
  'removeHeader',
  'writeHead',
  'flushHeaders',
]);

/** Machinery needs at least this many indicator members to be recognized. */
const MACHINERY_INDICATOR_THRESHOLD = 3;

/**
 * Whether a declaration's file is the runtime's or an installed package's
 * rather than the user's. The caller answers it: the inferrer reads the
 * resolver's record beside the program (`origin.ts`), the capture reads the
 * program alone (`machinery.ts`).
 */
export type DeclaredOutside = (sourceFile: ts.SourceFile) => boolean;

/**
 * True when `type` itself is an HTTP-machinery type: it structurally carries
 * at least `MACHINERY_INDICATOR_THRESHOLD` DISTINCT indicator members (own and
 * apparent), AND its symbol is declared in a lib or installed-dependency
 * origin. Both gates are required: the indicator subset alone essentially
 * never matches a JSON payload, and the origin gate keeps a user's own type
 * that shares those member names from reading as machinery.
 */
export function isFrameworkMachinery(
  checker: ts.TypeChecker,
  type: ts.Type,
  declaredOutside: DeclaredOutside
): boolean {
  if (!hasMachineryIndicatorThreshold(type)) {
    return false;
  }
  return symbolDeclaredOutside(checker, type.getSymbol() ?? type.aliasSymbol, declaredOutside);
}

function hasMachineryIndicatorThreshold(type: ts.Type): boolean {
  const matched = new Set<string>();
  const consider = (name: string): boolean => {
    if (MACHINERY_MEMBER_INDICATORS.has(name)) {
      matched.add(name);
    }
    return matched.size >= MACHINERY_INDICATOR_THRESHOLD;
  };
  for (const prop of type.getProperties()) {
    if (consider(prop.getName())) return true;
  }
  for (const prop of type.getApparentProperties()) {
    if (consider(prop.getName())) return true;
  }
  return false;
}

/**
 * True when one of the symbol's declarations is outside the user's source, or
 * the declaration an import alias stands for is. Works on a bare checkout:
 * the DOM `Response`/`Request` resolve from the bundled `lib.dom.d.ts` even
 * with no installed dependencies.
 */
export function symbolDeclaredOutside(
  checker: ts.TypeChecker,
  symbol: ts.Symbol | undefined,
  declaredOutside: DeclaredOutside
): boolean {
  if (!symbol) {
    return false;
  }
  for (const decl of symbol.getDeclarations() ?? []) {
    if (declaredOutside(decl.getSourceFile())) {
      return true;
    }
  }
  if (symbol.flags & ts.SymbolFlags.Alias) {
    try {
      const aliased = checker.getAliasedSymbol(symbol);
      if (aliased && aliased !== symbol) {
        return symbolDeclaredOutside(checker, aliased, declaredOutside);
      }
    } catch {
      // Ignore errors when resolving the aliased symbol.
    }
  }
  return false;
}

/**
 * True when `type` IS or CONTAINS framework machinery: a type that resolves
 * here is never a comparable contract, so a path that reads it abstains
 * (honest `unknown`) rather than publish a concrete-but-false type.
 *
 * DETECTS, exactly:
 *   1. the type itself is machinery (`isFrameworkMachinery`);
 *   2. a union/intersection member is machinery (the envelope union
 *      `{ response: Response; error?: undefined } | { ...; error: Error }`);
 *   3. a DIRECT property whose type is machinery (`{ response: Response }`),
 *      ONE level of descent only, including a property no declaration states
 *      (a mapped `Record<'response', Response>`);
 *   4. a CALL SIGNATURE whose AWAITED return type is machinery: the wrapper
 *      function `(req) => Promise<Response>`.
 *
 * DELIBERATELY NOT DETECTED (carrick#447), stated so this comment never
 * overstates the guarantee. Each leaves the pre-existing verdict in place:
 *   - machinery nested deeper than one level;
 *   - a PROPERTY typed `Promise<Response>` (only call-signature returns are
 *     awaited);
 *   - an array element type: `Response[]` is not descended to its element;
 *   - `interface X extends Response` declared in USER source: the origin gate
 *     is lib/installed-dependency only.
 *
 * The depth cap + origin gate keep a legitimate payload that merely references
 * a machinery type far inside from over-abstaining.
 */
export function typeIsOrContainsMachinery(
  checker: ts.TypeChecker,
  type: ts.Type,
  declaredOutside: DeclaredOutside
): boolean {
  return isOrContains(checker, type, declaredOutside, 0);
}

function isOrContains(
  checker: ts.TypeChecker,
  type: ts.Type,
  declaredOutside: DeclaredOutside,
  depth: number
): boolean {
  if (isFrameworkMachinery(checker, type, declaredOutside)) {
    return true;
  }
  if (type.isUnion() || type.isIntersection()) {
    return type.types.some((part) => isOrContains(checker, part, declaredOutside, depth));
  }
  if (depth >= 1) {
    return false;
  }
  for (const sig of checker.getSignaturesOfType(type, ts.SignatureKind.Call)) {
    const returnType = sig.getReturnType();
    const awaited = checker.getAwaitedType(returnType) ?? returnType;
    if (isOrContains(checker, awaited, declaredOutside, depth + 1)) {
      return true;
    }
  }
  for (const prop of checker.getPropertiesOfType(type)) {
    if (isOrContains(checker, checker.getTypeOfSymbol(prop), declaredOutside, depth + 1)) {
      return true;
    }
  }
  return false;
}

// ===========================================================================
// Node locator
// ===========================================================================

/**
 * Source text with every plain string literal written in double quotes:
 * `'/a'`, `"/a"` and an interpolation-free `` `/a` `` are one value, so text
 * that differs only in its quotes compares equal (carrick#2056).
 *
 * The text is read left to right, pairing quotes the way the scanner does,
 * so a template's closing backtick never pairs with the next template's
 * opening one. A literal holding a quote, a backslash or an interpolation is
 * copied as it is, and so is an unterminated one with everything after it.
 */
export function canonicalStringQuotes(text: string): string {
  const isQuote = (ch: string): boolean => ch === "'" || ch === '"' || ch === '`';
  // The index just past the literal opening at `start`, or -1.
  const literalEnd = (start: number): number => {
    const quote = text[start];
    let j = start + 1;
    while (j < text.length) {
      const ch = text[j];
      if (ch === '\\') {
        j += 2;
      } else if (ch === quote) {
        return j + 1;
      } else if (quote === '`' && ch === '$' && text[j + 1] === '{') {
        const close = codeEnd(j + 2);
        if (close < 0) return -1;
        j = close + 1;
      } else {
        j++;
      }
    }
    return -1;
  };
  // The index of the `}` that closes an interpolation whose code starts at `start`, or -1.
  const codeEnd = (start: number): number => {
    let depth = 0;
    let j = start;
    while (j < text.length) {
      const ch = text[j];
      if (isQuote(ch)) {
        const end = literalEnd(j);
        if (end < 0) return -1;
        j = end;
        continue;
      }
      if (ch === '{') depth++;
      if (ch === '}') {
        if (depth === 0) return j;
        depth--;
      }
      j++;
    }
    return -1;
  };

  let out = '';
  let i = 0;
  while (i < text.length) {
    if (!isQuote(text[i])) {
      out += text[i];
      i++;
      continue;
    }
    const end = literalEnd(i);
    if (end < 0) return out + text.slice(i);
    const body = text.slice(i + 1, end - 1);
    out += /['"`\\]|\$\{/.test(body) ? text.slice(i, end) : `"${body}"`;
    i = end;
  }
  return out;
}

/**
 * Runs of whitespace collapse to one space, and a member chain broken before
 * its dot (`client\n  .list(…)`) reads the same as `client.list(…)`: a space
 * around `.` / `?.` means nothing (carrick#1162). Not trimmed.
 */
function collapseLocatorWhitespace(text: string): string {
  return text.replace(/\s+/g, ' ').replace(/\s*(\?\.|\.)\s*/g, '$1');
}

/**
 * The text the capture's exact match compares: whitespace collapsed
 * (`collapseLocatorWhitespace`), trimmed, and every plain string literal in
 * double quotes (carrick#2056). Unlike `normalizeLocatorText` it keeps
 * trailing commas and the space after an opening bracket, so a payload written
 * over several lines is not matched by a compact print of it (see
 * `firstExactLocatorMatch`).
 */
export function exactLocatorText(text: string): string {
  return canonicalStringQuotes(collapseLocatorWhitespace(text).trim());
}

/**
 * Normalize whitespace for text comparison, the inferrer's rule:
 * `collapseLocatorWhitespace`, then trim.
 *
 * Also strips trailing commas before `}` `)` `]`: multi-line source
 * literals carry them but the LLM's single-line locator print does not,
 * and that one comma used to defeat exact AND containment matching for
 * the payload and every enclosing node (#335). Applied symmetrically to
 * node text and target, so both sides compare equal.
 *
 * Also strips the space left AFTER `(` `[` `{` by the collapse: a
 * multi-line call whose arguments start on the next line normalizes to
 * `f( x)` while the LLM's compact print is `f(x)`, and that one space
 * defeated exact matching for the call and every enclosing node — the
 * opening-delimiter mirror of the #335 trailing comma (#336). Symmetric
 * for the same reason.
 *
 * A string literal reads the same in any quotes (carrick#2056).
 */
export function normalizeLocatorText(text: string): string {
  const collapsed = collapseLocatorWhitespace(text)
    .replace(/\s*,?\s*([}\)\]])/g, '$1')
    .replace(/([\(\[{])\s+/g, '$1')
    .trim();
  return canonicalStringQuotes(collapsed);
}

/** The default number of lines either side of a locator's line it may match. */
const LOCATOR_SEARCH_RADIUS = 5;

function startLine(sourceFile: ts.SourceFile, node: ts.Node): number {
  return sourceFile.getLineAndCharacterOfPosition(node.getStart(sourceFile)).line + 1;
}

// ===========================================================================
// Anchors outside the row's own handler (stale-position T2)
// ===========================================================================

/** The 1-based, inclusive lines of the handler a route request is for. */
export interface HandlerLines {
  start_line: number;
  end_line: number;
}

export type FunctionNode =
  | ts.ArrowFunction
  | ts.FunctionExpression
  | ts.FunctionDeclaration
  | ts.MethodDeclaration;

export function isFunctionNode(node: ts.Node): node is FunctionNode {
  return (
    ts.isArrowFunction(node) ||
    ts.isFunctionExpression(node) ||
    ts.isFunctionDeclaration(node) ||
    ts.isMethodDeclaration(node)
  );
}

/** `node` itself or its nearest enclosing function. */
function functionAtOrAbove(node: ts.Node): FunctionNode | undefined {
  let current: ts.Node | undefined = node;
  while (current && !isFunctionNode(current)) current = current.parent;
  return current;
}

/** The 1-based lines `node` starts and ends on. */
function linesOf(sourceFile: ts.SourceFile, node: ts.Node): HandlerLines {
  return {
    start_line: startLine(sourceFile, node),
    end_line: sourceFile.getLineAndCharacterOfPosition(node.getEnd()).line + 1,
  };
}

/**
 * Whether `fn` is handed to a call the way a registration hands in its
 * handler: the last of at least two arguments (a path or a middleware, then
 * the handler). A loop callback that registers (`kinds.forEach((k) =>
 * app.get(...))`) or a transaction callback is a call's only argument.
 */
function handedInLast(fn: FunctionNode): boolean {
  const call = fn.parent;
  return (
    !!call &&
    ts.isCallExpression(call) &&
    call.arguments.length >= 2 &&
    call.arguments[call.arguments.length - 1] === fn
  );
}

/** Every function in `sourceFile`, by the lines it starts and ends on. */
const functionsByLines = new WeakMap<ts.SourceFile, Map<string, FunctionNode[]>>();

function linesKey(lines: HandlerLines): string {
  return `${lines.start_line}:${lines.end_line}`;
}

/**
 * The function the scanner stamped `lines` for, among the functions in
 * `sourceFile` that start and end on exactly those lines: the outermost one
 * handed in last to a call of two or more arguments, as the registration
 * hands in its handler, else the outermost of them. Several literals can
 * share one line: a callback inside its handler, or a handler inside the
 * loop callback that registers it. The file is walked once per source file.
 */
function handlerOnLines(sourceFile: ts.SourceFile, lines: HandlerLines): FunctionNode | undefined {
  let index = functionsByLines.get(sourceFile);
  if (!index) {
    const built = new Map<string, FunctionNode[]>();
    const visit = (node: ts.Node): void => {
      if (isFunctionNode(node)) {
        const key = linesKey(linesOf(sourceFile, node));
        const held = built.get(key);
        if (held) held.push(node);
        else built.set(key, [node]);
      }
      ts.forEachChild(node, visit);
    };
    ts.forEachChild(sourceFile, visit);
    functionsByLines.set(sourceFile, built);
    index = built;
  }
  const onLines = index.get(linesKey(lines)) ?? [];
  return onLines.find(handedInLast) ?? onLines[0];
}

/** The expressions `fn` returns: its expression body, or its own `return`s. */
export function returnedExpressions(fn: FunctionNode): ts.Expression[] {
  const body = fn.body;
  if (!body) return [];
  if (!ts.isBlock(body)) return [body];
  const returned: ts.Expression[] = [];
  const visit = (node: ts.Node): void => {
    if (ts.isFunctionLike(node) || ts.isClassLike(node)) return;
    if (ts.isReturnStatement(node) && node.expression) returned.push(node.expression);
    ts.forEachChild(node, visit);
  };
  ts.forEachChild(body, visit);
  return returned;
}

function unwrapTransparent(expression: ts.Expression): ts.Expression {
  let current = expression;
  while (wrapsValueTransparently(current)) current = current.expression;
  return current;
}

/** A type every type relates to both ways: no evidence two types are one. */
const VACUOUS = ts.TypeFlags.Any | ts.TypeFlags.Unknown | ts.TypeFlags.Never | ts.TypeFlags.TypeParameter;

/** Whether the checker holds `a` and `b` for one type (each assignable to the other). */
function sameAnswer(checker: ts.TypeChecker, a: ts.Type | undefined, b: ts.Type | undefined): boolean {
  if (!a || !b || a.flags & VACUOUS || b.flags & VACUOUS) return false;
  return checker.isTypeAssignableTo(a, b) && checker.isTypeAssignableTo(b, a);
}

function awaitedReturn(checker: ts.TypeChecker, fn: FunctionNode): ts.Type | undefined {
  const returned = checker.getSignatureFromDeclaration(fn)?.getReturnType();
  return returned && (checker.getAwaitedType(returned) ?? returned);
}

/** Hops a handler's return is followed through calls (helper, wrapper, callback). */
const RETURN_REACH_HOPS = 3;

/**
 * The functions whose return is `handler`'s own answer: the handler, and
 * every function its return reaches. A function returns (directly, awaited or
 * through a transparent wrapper) a call; that call reaches the declaration it
 * resolves to, and each function literal passed to it, on any callee form,
 * whose awaited return is the call's awaited type (the checker decides: each
 * assignable to the other, neither `any`, `unknown`, `never` nor a type
 * parameter). So `db.transaction(cb)` reaches `cb`, whose return is the
 * call's result, and `items.map(cb)` does not, its result being a list of
 * `cb`'s return.
 */
function functionsAnsweringFor(checker: ts.TypeChecker, handler: FunctionNode): Set<FunctionNode> {
  const held = reachSets.get(handler);
  if (held && held.checker === checker) return held.reached;
  const reached = new Set<FunctionNode>([handler]);
  let frontier: FunctionNode[] = [handler];
  for (let hop = 0; hop < RETURN_REACH_HOPS && frontier.length > 0; hop += 1) {
    const next: FunctionNode[] = [];
    const reach = (fn: ts.Node | undefined): void => {
      if (!fn || !isFunctionNode(fn) || !fn.body || reached.has(fn)) return;
      reached.add(fn);
      next.push(fn);
    };
    for (const fn of frontier) {
      for (const returned of returnedExpressions(fn)) {
        const call = unwrapTransparent(returned);
        if (!ts.isCallExpression(call)) continue;
        reach(checker.getResolvedSignature(call)?.getDeclaration());
        const result = checker.getTypeAtLocation(call);
        const answered = checker.getAwaitedType(result) ?? result;
        for (const argument of call.arguments.map(unwrapTransparent)) {
          if (
            (ts.isArrowFunction(argument) || ts.isFunctionExpression(argument)) &&
            sameAnswer(checker, awaitedReturn(checker, argument), answered)
          ) {
            reach(argument);
          }
        }
      }
    }
    frontier = next;
  }
  reachSets.set(handler, { checker, reached });
  return reached;
}

/** Each handler's reach set, per checker (the inferrer and the capture hold two programs). */
const reachSets = new WeakMap<FunctionNode, { checker: ts.TypeChecker; reached: Set<FunctionNode> }>();

function awaitedAt(checker: ts.TypeChecker, node: ts.Node): ts.Type {
  const type = checker.getTypeAtLocation(node);
  return checker.getAwaitedType(type) ?? type;
}

/** One type, or two the checker holds for one (a top type is one only with itself). */
export function sameType(checker: ts.TypeChecker, a: ts.Type, b: ts.Type): boolean {
  return a === b || sameAnswer(checker, a, b);
}

/**
 * The node of `other` that `located` stands for in `own`'s return (see
 * `ReturnRead.member`), or none.
 */
function memberOf(
  checker: ts.TypeChecker,
  located: ts.Node,
  inReturn: ts.Expression,
  other: ts.Expression
): ts.Node | undefined {
  const mine = unwrapTransparent(inReturn);
  const theirs = unwrapTransparent(other);
  if (mine === unwrapTransparent(located as ts.Expression)) return theirs;
  if (!ts.isCallExpression(mine) || !ts.isCallExpression(theirs)) return undefined;
  const index = mine.arguments.findIndex((a) => unwrapTransparent(a) === unwrapTransparent(located as ts.Expression));
  if (index < 0 || index >= theirs.arguments.length) return undefined;
  return sameCallee(checker, mine, theirs) ? unwrapTransparent(theirs.arguments[index]) : undefined;
}

/** Two calls of one callee: one declaration, or none and one written callee. */
function sameCallee(
  checker: ts.TypeChecker,
  a: ts.CallExpression | ts.NewExpression,
  b: ts.CallExpression | ts.NewExpression
): boolean {
  const sent = checker.getResolvedSignature(a)?.getDeclaration();
  const there = checker.getResolvedSignature(b)?.getDeclaration();
  return sent ? sent === there : !there && a.expression.getText() === b.expression.getText();
}

type SendCall = ts.CallExpression | ts.NewExpression;
const isSendCall = (n: ts.Node): n is SendCall => ts.isCallExpression(n) || ts.isNewExpression(n);

/**
 * The send the located node is: the located call itself, or the call it is
 * an argument of (`c.json(<located>)`). None for any other node.
 */
function locatedSend(located: ts.Node): SendCall | undefined {
  let node: ts.Node = located;
  while (ts.isExpression(node) && node.parent && wrapsValueTransparently(node.parent as ts.Expression)) {
    node = node.parent;
  }
  const inner = ts.isExpression(located) ? unwrapTransparent(located) : located;
  if (isSendCall(inner)) return inner;
  const parent = node.parent;
  return parent && isSendCall(parent) && (parent.arguments ?? []).some((a) => a === node) ? parent : undefined;
}

/**
 * Whether a return is a reply that sends no success body (carrick#4778): a
 * call of the located send's own callee, which makes it a reply by the
 * locator's word, whose status the reader calls error or redirect. A return
 * that calls anything else (a helper, `rows.slice(0, 500)`) is kept, as is
 * a reply whose status is success, variable or undecided.
 */
function leavesAnswer(checker: ts.TypeChecker, send: SendCall | undefined, returned: ts.Expression): boolean {
  if (!send) return false;
  const call = unwrapTransparent(returned);
  return (
    isSendCall(call) &&
    sameCallee(checker, send, call) &&
    isDroppedReplyStatus(replyStatus(checker, call, { readChain: true }))
  );
}

/**
 * carrick#4778: whether `fn` has several returns whose answers differ. Each
 * return answers with the node `located` stands for in it where it has one
 * (so `c.json(a)` beside `c.json(b)` differ by `a` and `b`, not by the one
 * reply type both calls give); a return with no such node answers with its
 * whole expression. `located` outside every return of `fn` (a send in a
 * statement) leaves the function alone.
 */
function severalReturnsOf(
  checker: ts.TypeChecker,
  fn: FunctionNode,
  located: ts.Node,
  within: boolean
): SeveralReturns | undefined {
  const expressions = returnedExpressions(fn);
  if (expressions.length < 2) return undefined;
  const inReturn = within
    ? expressions.find((e) => e.getStart() <= located.getStart() && located.getEnd() <= e.getEnd())
    : undefined;
  if (within && !inReturn) return undefined;
  const all: ReturnRead[] = expressions.map((expression) => {
    const member = inReturn ? memberOf(checker, located, inReturn, expression) : undefined;
    return member ? { expression, member } : { expression };
  });
  // Each return is asked on its own merits, whichever function the others
  // call: an error or redirect reply is no part of the route's answer.
  const send = locatedSend(located);
  const returns = all.filter((r) => !leavesAnswer(checker, send, r.expression));
  if (returns.length === 0) return undefined;
  const dropped = returns.length < all.length;
  // The located return left the answer: what stays is the answer, however
  // many returns stay and whatever their types.
  if (inReturn && !returns.some((r) => r.expression === inReturn)) return { fn, returns, dropped };
  if (returns.length === 1) return undefined;
  const answers = returns.map((r) => awaitedAt(checker, r.member ?? r.expression));
  const mirrored = returns.every((r) => r.member);
  const first = answers[0];
  if (mirrored && answers.every((a) => sameType(checker, first, a))) return undefined;
  if (!mirrored && !inReturn) {
    // The located node is in a helper: only the handler's own returns decide.
    if (answers.every((a) => sameType(checker, first, a))) return undefined;
  }
  return { fn, returns, dropped };
}

/**
 * carrick#4778: the type of a function with several differing returns, as
 * the union of what each answers with (`ReturnRead.member`). A return with no
 * such node that is framework machinery (a reply that carries no body) states
 * no payload and is left out; any other is unread, and so is the whole.
 * One reader for the capture and the inferrer's `response_body` rows, so
 * each return is read as a lone return is: at the node the located one
 * stands for in it.
 */
export function typeOfSeveralReturns(
  checker: ts.TypeChecker,
  several: SeveralReturns,
  isMachinery: (type: ts.Type) => boolean
): { type: ts.Type } | { reason: string } {
  const read: ts.Type[] = [];
  for (const { expression, member } of several.returns) {
    const type = checker.getTypeAtLocation(member ?? expression);
    if (!member) {
      const awaited = checker.getAwaitedType(type) ?? type;
      if (isMachinery(awaited)) continue;
      return {
        reason:
          'several_returns: the function that answers has several returns of different types ' +
          'and one of them has no payload this anchor reads, so no single return is its type',
      };
    }
    if (!read.some((r) => sameType(checker, r, type))) read.push(type);
  }
  if (read.length === 0) {
    return { reason: 'several_returns: no return of the function that answers states a payload' };
  }
  if (read.length === 1) return { type: read[0] };
  const joined = joinTypes(checker, read);
  if (!joined) {
    return { reason: 'several_returns: the returns of the function that answers cannot be joined' };
  }
  return { type: joined };
}

/** The nodes a value type can be read at: the capture's own target rule. */
export function isPreferredTarget(node: ts.Node): boolean {
  return (
    ts.isExpression(node) ||
    ts.isVariableDeclaration(node) ||
    ts.isParameter(node) ||
    ts.isPropertyAssignment(node)
  );
}

/**
 * Whether `node` is a member or key name, not the value its text names:
 * `payload` in `reply.payload`, `{ payload: true }` or a class or function
 * member's name. A variable's or parameter's own name stays: it names the
 * value the text does, and it is where the source states its type.
 */
function isMemberName(node: ts.Node): boolean {
  const parent = node.parent;
  if (!parent) return false;
  return (
    (ts.isPropertyAccessExpression(parent) ||
      ts.isPropertyAssignment(parent) ||
      ts.isPropertyDeclaration(parent) ||
      ts.isMethodDeclaration(parent) ||
      ts.isFunctionDeclaration(parent)) &&
    parent.name === node
  );
}

/**
 * One return of a function that answers for a route (carrick#4778). `member`
 * is the node of that return the located node stands for: the located node
 * itself or, where the located node is the argument of the call the function
 * returns (`c.json(<located>)`), the same argument of this return's call.
 * Absent where this return has no such node (a framework reply that carries
 * no body, a return of another shape).
 */
export interface ReturnRead {
  expression: ts.Expression;
  member?: ts.Node;
}

/**
 * The function that answers for a route has several returns that do not all
 * answer with one type, so no one return is its answer.
 */
export interface SeveralReturns {
  fn: FunctionNode;
  /** The returns that answer: an error or redirect reply is left out. */
  returns: ReturnRead[];
  /** Some return of `fn` left the answer by its status. */
  dropped: boolean;
}

/** A located node is the row's own, or why none is. */
export type HandlerAnchor = { node: ts.Node; severalReturns?: SeveralReturns } | { reason: string };

/**
 * The node a route row reads, given the node a text or line locator found
 * (stale-position T2). One rule for the inferrer and the capture; a span
 * locator is the scanner's own and is not checked.
 *
 * The row's own functions are the handler (the function on its stamped
 * lines) and every function its return reaches (`functionsAnsweringFor`). A
 * request or response body is the row's own anywhere inside one of them; a
 * `function_return`, whose answer is the return of the function around the
 * node, only when that function is one of them (so a `.map` callback's
 * return is not).
 *
 * A node found elsewhere is looked for again by the locator's text (or its
 * own) inside those functions, the handler first, then by hop: where every
 * match gives one answer (one function's return; one type for a body), the
 * first match is read, else the row abstains. Never the stale node, the
 * registration or a function outside the reach set. With no function on the
 * stamped lines a body keeps the line bound and a return abstains. The
 * reason carries lines only, never a path.
 */
export function anchorInHandler(
  checker: ts.TypeChecker,
  sourceFile: ts.SourceFile,
  node: ts.Node,
  lines: HandlerLines,
  inferKind: string | undefined,
  expressionText: string | undefined
): HandlerAnchor {
  const line = startLine(sourceFile, node);
  const where = `the route's handler (lines ${lines.start_line}-${lines.end_line})`;
  const returns = inferKind === 'function_return';
  const handler = handlerOnLines(sourceFile, lines);
  if (!handler) {
    if (returns) return { reason: `anchor_outside_handler: no function starts and ends on ${where}` };
    return line >= lines.start_line && line <= lines.end_line
      ? { node }
      : { reason: `anchor_outside_handler: the located node starts at line ${line}, outside ${where}` };
  }
  const reached = functionsAnsweringFor(checker, handler);
  const ownFunction = (candidate: ts.Node): FunctionNode | undefined => {
    if (returns) {
      const around = functionAtOrAbove(candidate);
      return around && reached.has(around) ? around : undefined;
    }
    for (let current: ts.Node | undefined = candidate; current; current = current.parent) {
      if (isFunctionNode(current) && reached.has(current)) return current;
    }
    return undefined;
  };
  const done = (answer: ts.Node): HandlerAnchor => {
    // carrick#4778: the handler's own several returns answer first (the
    // located node may sit in a helper it returns); else the function around
    // the node.
    const own = ownFunction(answer);
    const several =
      severalReturnsOf(checker, handler, answer, own === handler) ??
      (own && own !== handler ? severalReturnsOf(checker, own, answer, true) : undefined);
    return several ? { node: answer, severalReturns: several } : { node: answer };
  };
  if (ownFunction(node)) return done(node);

  const outside =
    `anchor_outside_handler: the located node (line ${line}) is outside ${where} and ` +
    'every function its return reaches';
  const wanted = normalizeLocatorText(expressionText ?? node.getText(sourceFile));
  if (!wanted) return { reason: outside };
  const matches: ts.Node[] = [];
  const seen = new Set<ts.Node>();
  for (const fn of reached) {
    const visit = (candidate: ts.Node): void => {
      if (
        !seen.has(candidate) &&
        isPreferredTarget(candidate) &&
        !isMemberName(candidate) &&
        normalizeLocatorText(candidate.getText(sourceFile)) === wanted &&
        ownFunction(candidate)
      ) {
        matches.push(candidate);
      }
      seen.add(candidate);
      ts.forEachChild(candidate, visit);
    };
    if (fn.body) ts.forEachChild(fn.body, visit);
  }
  if (matches.length === 0) {
    return { reason: `${outside}, and its text is not inside them` };
  }
  // One answer: a return is its function's, a body is its node's type.
  const answers = new Set<unknown>(
    matches.map((match) => (returns ? ownFunction(match) : checker.getTypeAtLocation(match)))
  );
  if (answers.size > 1) {
    return {
      reason: `${outside}, and its text names ${answers.size} different answers inside them`,
    };
  }
  return done(matches[0]);
}

/**
 * The capture's locator: the first node in pre-order that `accept`s, whose
 * text equals the locator's (`exactLocatorText`), and that ends on or after
 * `fromLine` (a chain broken before its dot starts a line above the line the
 * analyzer reports for the call), anywhere in the file.
 *
 * Exact only, with no line window: the capture publishes the type of the node
 * it binds, and each of `nodeByLocatorText`'s further tiers moved published
 * answers when the capture ran them (carrick#3500): a body read stated at a
 * handler's opening line bound the whole handler, and a compact print of a
 * multi-line payload bound the payload where the call on its line was asked.
 * A text with no exact match leaves the caller its line fallback.
 */
export function firstExactLocatorMatch(
  sourceFile: ts.SourceFile,
  expressionText: string,
  fromLine: number | undefined,
  accept: (node: ts.Node) => boolean
): ts.Node | undefined {
  const wanted = exactLocatorText(expressionText);
  if (!wanted) return undefined;
  let best: ts.Node | undefined;
  const visit = (node: ts.Node): void => {
    if (best) return;
    if (accept(node) && exactLocatorText(node.getText(sourceFile)) === wanted) {
      const endLine = sourceFile.getLineAndCharacterOfPosition(node.getEnd()).line + 1;
      if (fromLine === undefined || endLine >= fromLine) {
        best = node;
        return;
      }
    }
    node.forEachChild(visit);
  };
  visit(sourceFile);
  return best;
}

/**
 * The node a locator's text names, among `nodes`, near `lineNumber`.
 *
 * Normalizes whitespace once per candidate, then tries an exact match, then a
 * locator that elides members, then a node containing the text (preferring
 * the nodes the text opens), then a node the text contains. Among several,
 * the smallest node wins, then the one nearest the line. The caller chooses
 * the candidates (every node, or only calls). The inferrer's locator; the
 * capture runs `firstExactLocatorMatch`.
 */
export function nodeByLocatorText<T extends ts.Node>(
  sourceFile: ts.SourceFile,
  nodes: readonly T[],
  expressionText: string,
  lineNumber?: number,
  searchRadius: number = LOCATOR_SEARCH_RADIUS
): T | undefined {
  const normalizedTarget = normalizeLocatorText(expressionText);
  if (!normalizedTarget) return undefined;
  const lineOf = (node: ts.Node): number => startLine(sourceFile, node);

  // Filter to nodes within the search window and pre-compute normalized text
  const candidates = (
    lineNumber
      ? nodes.filter((node) => {
          const nodeLine = lineOf(node);
          return nodeLine >= lineNumber - searchRadius && nodeLine <= lineNumber + searchRadius;
        })
      : nodes
  ).map((node) => ({ node, text: normalizeLocatorText(node.getText(sourceFile)) }));

  if (candidates.length === 0) return undefined;
  const best = (found: T[]): T => pickBestMatch(sourceFile, found, lineNumber);

  // Try exact match (normalized whitespace)
  const exactMatches = candidates.filter((c) => c.text === normalizedTarget);
  if (exactMatches.length > 0) {
    return best(exactMatches.map((c) => c.node));
  }

  // A bare identifier target must match a node exactly: substring matching
  // would bind `users` to `usersCsv` (or to any enclosing node that merely
  // contains the identifier somewhere) and report a confidently wrong type.
  // Failing here is correct — the caller records an error and the alias
  // pads to `unknown` downstream.
  if (/^[A-Za-z_$][A-Za-z0-9_$]*$/.test(normalizedTarget)) {
    return undefined;
  }

  // A locator that elides members (`body: { a: x, ... }`) stands for the
  // whole node it opens: the text before the elision is where the source
  // opens. Never a node the text merely contains, which is one member of the
  // payload it names.
  // An opening shorter than this (`{`) names no node in particular.
  const MIN_ELIDED_OPENING_LEN = 8;
  const elidedOpening = elidedLocatorOpening(normalizedTarget);
  if (elidedOpening !== undefined) {
    if (elidedOpening.length < MIN_ELIDED_OPENING_LEN) return undefined;
    const opened = candidates.filter((c) => c.text.startsWith(elidedOpening));
    if (opened.length === 0) return undefined;
    if (lineNumber !== undefined) {
      const distance = (c: { node: T }) => Math.abs(lineOf(c.node) - lineNumber);
      const nearest = Math.min(...opened.map(distance));
      return best(opened.filter((c) => distance(c) === nearest).map((c) => c.node));
    }
    return best(opened.map((c) => c.node));
  }

  // Fall back to substring match
  // For the reverse direction (target contains node text), require a minimum node text
  // length to avoid matching tiny identifiers like "res" or "body" too broadly.
  // Also require the node to cover at least half of the target: the reverse
  // branch exists for a locator with minor syntactic drift around the true
  // node, not for binding to a fragment. Without the floor, a 100+ char
  // locator whose exact match failed would bind to the smallest embedded
  // sub-expression (pickBestMatch prefers small nodes), e.g. the 8-char
  // literal "active" inside a res.json object payload (#335).
  //
  // A node the text itself places strictly inside what it names is a
  // fragment, however much of the text it covers (carrick#2056): the
  // `new URLSearchParams(…)` inside a call's URL argument, or the object a
  // callback nested in the named object returns. Only the node the text
  // names, or a wrapper the text adds around it, may be bound this way. A
  // fragment still points at what the text names where the source agrees
  // with the text up to it: the enclosing node of the named kind whose text
  // opens with the text's own opening up to the fragment (`new Response(`
  // before a payload, when the text dropped the call's second argument).
  const MIN_REVERSE_MATCH_LEN = 8;
  const MIN_REVERSE_MATCH_COVERAGE = 0.5;
  const containingMatches = candidates.filter((c) => c.text.includes(normalizedTarget));
  if (containingMatches.length > 0) {
    // A text that is only a wrapped call's first line (`load({`) is held by
    // every sibling that opens alike, and the smallest of them is not the
    // one the locator names (carrick#2114). The nodes whose own text OPENS
    // with the text are the ones a first line names: among those the stated
    // line decides, then size. A fragment from the middle of a node opens
    // nothing, and stays on the smallest node holding it.
    const opening =
      lineNumber === undefined
        ? []
        : containingMatches.filter((c) => c.text.startsWith(normalizedTarget));
    if (lineNumber !== undefined && opening.length > 0) {
      const distance = (c: { node: T }) => Math.abs(lineOf(c.node) - lineNumber);
      const nearest = Math.min(...opening.map(distance));
      return best(opening.filter((c) => distance(c) === nearest).map((c) => c.node));
    }
    return best(containingMatches.map((c) => c.node));
  }
  const reverseMatches = candidates.filter(
    (c) =>
      c.text.length >= MIN_REVERSE_MATCH_LEN &&
      c.text.length >= normalizedTarget.length * MIN_REVERSE_MATCH_COVERAGE &&
      normalizedTarget.includes(c.text)
  );
  if (reverseMatches.length === 0) return undefined;

  const named = locatorNames(normalizedTarget);
  if (!named) {
    return best(reverseMatches.map((c) => c.node));
  }
  const textOf = new Map<ts.Node, string>(candidates.map((c) => [c.node, c.text]));
  const bound = new Set<T>();
  for (const c of reverseMatches) {
    if (named.texts.has(c.text)) {
      bound.add(c.node);
      continue;
    }
    const at = normalizedTarget.indexOf(c.text, named.rootStart + 1);
    if (at < 0) continue;
    const opening = normalizedTarget.slice(named.rootStart, at);
    let enclosing: ts.Node | undefined = c.node.parent;
    while (
      enclosing &&
      !(enclosing.kind === named.rootKind && textOf.get(enclosing)?.startsWith(opening) === true)
    ) {
      enclosing = enclosing.parent;
    }
    if (enclosing) bound.add(enclosing as T);
  }
  return bound.size > 0 ? best([...bound]) : undefined;
}

/**
 * The text a locator opens with before an elision, or `undefined` when the
 * locator has none. An elision is `...` followed only by closing brackets
 * (`{ a: x, ... }`); `...rest` is a spread and source text. An opening too
 * short to tell nodes apart is judged by the caller.
 */
function elidedLocatorOpening(normalizedTarget: string): string | undefined {
  const match = /^(.*?)[\s,]*\.\.\.[\s,)}\]]*$/s.exec(normalizedTarget);
  if (!match) return undefined;
  return match[1];
}

/**
 * What a locator's text names, read off its own parse (carrick#2056):
 *
 *  - `texts`: the normalized text of the expression it names and of each
 *    wrapper it carries around it (`return`, a `const x =` binding, a label,
 *    `await`, parentheses, a cast, `satisfies`, `!`). A node strictly inside
 *    that expression is not among them;
 *  - `rootKind` and `rootStart`: the innermost of those, its kind, and where
 *    its text starts in the locator.
 *
 * `null` when the text does not parse as one expression or one statement:
 * there is no structure to read, and the caller keeps its text rule.
 * Exported for the reference walk in `infer-line-index.test.ts`.
 */
export function locatorNames(
  normalizedTarget: string
): { texts: Set<string>; rootKind: ts.SyntaxKind; rootStart: number } | null {
  const parsed = (source: string): ts.SourceFile | null => {
    const file = ts.createSourceFile('locator.ts', source, ts.ScriptTarget.Latest, true);
    const diagnostics = (file as unknown as { parseDiagnostics?: readonly unknown[] })
      .parseDiagnostics;
    return diagnostics && diagnostics.length === 0 && file.statements.length === 1 ? file : null;
  };

  // An object literal is a block as a statement, so try the text as an
  // expression first.
  const EXPRESSION_OPENING = '(\n';
  const asExpression = parsed(`${EXPRESSION_OPENING}${normalizedTarget}\n);`);
  let node: ts.Node | undefined;
  let file: ts.SourceFile | null = asExpression;
  let offset = 0;
  if (asExpression) {
    const statement = asExpression.statements[0];
    if (ts.isExpressionStatement(statement) && ts.isParenthesizedExpression(statement.expression)) {
      node = statement.expression.expression;
      offset = EXPRESSION_OPENING.length;
    }
  } else {
    file = parsed(normalizedTarget);
    node = file?.statements[0];
  }
  if (!file || !node) return null;

  const texts = new Set<string>();
  let root: ts.Node | undefined;
  while (node) {
    if (ts.isLabeledStatement(node)) {
      node = node.statement;
    } else if (ts.isExpressionStatement(node) || ts.isReturnStatement(node)) {
      node = node.expression;
    } else if (ts.isVariableStatement(node)) {
      const declarations = node.declarationList.declarations;
      node = declarations.length === 1 ? declarations[0].initializer : undefined;
    } else {
      texts.add(normalizeLocatorText(node.getText(file)));
      root = node;
      node =
        ts.isParenthesizedExpression(node) ||
        ts.isAwaitExpression(node) ||
        ts.isAsExpression(node) ||
        ts.isSatisfiesExpression(node) ||
        ts.isNonNullExpression(node) ||
        ts.isTypeAssertionExpression(node)
          ? node.expression
          : undefined;
    }
  }
  if (!root) return null;
  return { texts, rootKind: root.kind, rootStart: root.getStart(file) - offset };
}

/**
 * Pick the best match from a set of candidate nodes:
 * smallest range, then closest to target line.
 */
function pickBestMatch<T extends ts.Node>(
  sourceFile: ts.SourceFile,
  nodes: T[],
  targetLine?: number
): T {
  return nodes.reduce((best, current) => {
    const bestRange = best.getEnd() - best.getStart(sourceFile);
    const currentRange = current.getEnd() - current.getStart(sourceFile);

    // Prefer smaller nodes
    if (currentRange !== bestRange) {
      return currentRange < bestRange ? current : best;
    }

    // Tie-break by proximity to target line
    if (targetLine !== undefined) {
      const bestDist = Math.abs(startLine(sourceFile, best) - targetLine);
      const currentDist = Math.abs(startLine(sourceFile, current) - targetLine);
      return currentDist < bestDist ? current : best;
    }

    return best;
  });
}
