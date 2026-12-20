// carrick#5242: a value an edit crossed is placed again by its holder, never by a guess.
//
// `place.ts` places a value by arithmetic on its bounds and cannot parse. An edit that touches a value's bound
// (a replaced value, a spread added, a wrapped call) has no arithmetic end, so `mapValue` says "crossed". This file
// answers that case, pure and with no engine: the value sits in a slot of a holder (the argument of a call or `new`,
// a `return`'s expression, an arrow function's body). The holder starts at a place no edit region touches, so its
// start moves by arithmetic; the new text has a holder of the same kind starting exactly there; the holder reads the
// same outside the slot; and the new text parses without an error inside the holder. The new value is that holder's
// slot. One candidate or none, never a search: a nearest-node search once put a check on a logger's argument.

import { NodeFlags, SyntaxKind, isArrowFunction, isBinaryExpression, isBindingElement, isBlock, isCallExpression, isNewExpression, isParameterDeclaration, isParenthesizedExpression, isPropertyAssignment, isReturnStatement, isShorthandPropertyAssignment, isSpreadElement, isVariableDeclaration } from "typescript-native/ast";
import type { Expression, Node } from "typescript-native/ast";
import type { Parser, SourceFile } from "./parser.ts";
import { delta, type Region, type Value } from "./place.ts";

/** Why a crossed value was not placed again. The reason is for the log only: the placed file keeps `value_edited`. */
export type Refused =
  | "value_not_a_node"
  | "holder_not_a_slot"
  | "holder_start_edited"
  | "holder_gone"
  | "holder_changed_outside_slot"
  | "slot_not_an_expression"
  | "parse_error_in_holder"
  /** The compiler that parses is gone (or gave no session): the value is not placed, and no guess is made. */
  | "compiler_gone";

const BOM = 0xfeff;

/** `file`'s text parsed by the running compiler, a leading BOM dropped (a value's offsets never count it). The language kind comes from the file's extension; null when the compiler is gone. */
const parse = (parser: Parser, file: string, text: string): Promise<SourceFile | null> => (anchorParses.count += 1, parser.parse(file, text.charCodeAt(0) === BOM ? text.slice(1) : text));

/** How many texts this file has parsed: a test reads it to pin that a text is parsed once and kept. */
export const anchorParses = { count: 0 };

/** The outermost node whose `[getStart, end)` is exactly `value`. */
function nodeAt(sf: SourceFile, value: Value): Node | null {
  let found: Node | null = null;
  const visit = (n: Node): void => {
    if (found !== null || n.pos > value.start || n.end < value.end) return;
    if (n.getStart(sf) === value.start && n.end === value.end) {
      found = n;
      return;
    }
    n.forEachChild(visit);
  };
  sf.forEachChild(visit);
  return found;
}

type Slot = { index: number };

/** Where `node` sits in its holder: an argument of a call or `new`, a `return`'s expression or an arrow function's body. */
function slotOf(node: Node): Slot | null {
  const p = node.parent;
  if (p === undefined) return null;
  if ((isCallExpression(p) || isNewExpression(p)) && p.arguments !== undefined) {
    const index = p.arguments.indexOf(node as Expression);
    return index < 0 ? null : { index };
  }
  if (isReturnStatement(p) && p.expression === node) return { index: 0 };
  if (isArrowFunction(p) && p.body === node) return { index: 0 };
  return null;
}

/** The holder's text outside its slot, whitespace and comments aside: what must read the same. */
function outside(holder: Node, slot: Slot, sf: SourceFile): string[] {
  const t = (n: Node | undefined): string => (n === undefined ? "" : n.getText(sf).replace(/\s+/g, ""));
  if (isCallExpression(holder) || isNewExpression(holder)) {
    const args = holder.arguments ?? [];
    return [t(holder.expression), (holder.typeArguments ?? []).map(t).join(","), String(args.length), ...args.map((a, i) => (i === slot.index ? "<slot>" : t(a)))];
  }
  if (isArrowFunction(holder)) return [(holder.typeParameters ?? []).map(t).join(","), holder.parameters.map(t).join(","), t(holder.type), (holder.modifiers ?? []).map(t).join(",")];
  return [];
}

function slotNode(holder: Node, slot: Slot): Node | undefined {
  if (isCallExpression(holder) || isNewExpression(holder)) return holder.arguments?.[slot.index];
  if (isReturnStatement(holder)) return holder.expression;
  if (isArrowFunction(holder)) return holder.body;
  return undefined;
}

/**
 * Whether the node or any node under it carries a syntax error of its own. A TypeScript 7 source file has no list of
 * parse diagnostics: the parser marks the nodes it could not read (`ThisNodeHasError`), the same nodes TypeScript 6 marks.
 */
function hasError(node: Node): boolean {
  if ((node.flags & NodeFlags.ThisNodeHasError) !== 0) return true;
  return node.forEachChild((child) => hasError(child) || undefined) === true;
}

/** The node of `kind` that starts exactly at `start`. */
function holderAt(sf: SourceFile, start: number, kind: SyntaxKind): Node | null {
  let found: Node | null = null;
  const visit = (n: Node): void => {
    if (found !== null || n.pos > start || n.end <= start) return;
    if (n.kind === kind && n.getStart(sf) === start) {
      found = n;
      return;
    }
    n.forEachChild(visit);
  };
  sf.forEachChild(visit);
  return found;
}

/**
 * The re-anchor of crossed values between two texts of one file. Each text is parsed at most once, when the first
 * value asks, however many values crossed. `kept` holds the old text's parse for a caller that asks again with the
 * same old text (the index commit's text): it is parsed once there, whatever the new text.
 */
export function anchorsBetween(parser: Parser, file: string, oldText: string, newText: string, kept: { old?: SourceFile } = {}): (value: Value, regions: Region[]) => Promise<Value | Refused> {
  let a: SourceFile | null = kept.old ?? null;
  let b: SourceFile | null = null;
  return async (value, regions) => {
    if (a === null) {
      a = await parse(parser, file, oldText);
      if (a === null) return "compiler_gone";
      kept.old = a;
    }
    const node = nodeAt(a, value);
    if (node === null) return "value_not_a_node";
    let held: Node = node;
    while (held.parent !== undefined && isParenthesizedExpression(held.parent)) held = held.parent;
    const slot = slotOf(held);
    if (slot === null) return "holder_not_a_slot";
    const holder = held.parent;
    const start = holder.getStart(a);
    if (regions.some((r) => r.oldStart <= start && r.oldEnd >= start)) return "holder_start_edited";
    const moved = start + regions.filter((r) => r.oldEnd < start).reduce((sum, r) => sum + delta(r), 0);
    if (b === null) {
      b = await parse(parser, file, newText);
      if (b === null) return "compiler_gone";
    }
    const next = holderAt(b, moved, holder.kind);
    if (next === null) return "holder_gone";
    const was = outside(holder, slot, a);
    const now = outside(next, slot, b);
    if (was.length !== now.length || was.some((x, i) => x !== now[i])) return "holder_changed_outside_slot";
    if (hasError(next)) return "parse_error_in_holder";
    let sent = slotNode(next, slot);
    if (sent === undefined) return "holder_gone";
    while (isParenthesizedExpression(sent)) sent = sent.expression;
    // Only an expression is a value: a block body, a spread that was not one, or a comma list would be wrapped as a different value.
    if (isBlock(sent) || (isSpreadElement(sent) && !isSpreadElement(node)) || (isBinaryExpression(sent) && sent.operatorToken.kind === SyntaxKind.CommaToken)) return "slot_not_an_expression";
    return { file: value.file, start: sent.getStart(b), end: sent.end };
  };
}

/** The declarations whose `name` is a binding, never a value read (carrick#5284 M5). */
const nameOwners = (n: Node): boolean =>
  isVariableDeclaration(n) || isParameterDeclaration(n) || isBindingElement(n) || isPropertyAssignment(n) || isShorthandPropertyAssignment(n);

/**
 * Whether each stored value of `text` is an expression: the node whose `[getStart, end)` is exactly the value, and not
 * the name of a declaration (a variable, parameter, binding element or property). A name wrapped in a check would turn
 * the declaration into a call, and a neighbouring check of the same file failed clean (carrick#5284 M5). The text is
 * parsed once, when the first value asks, however many values follow; a span that is no node is not an expression.
 * `null` when the compiler that parses is gone.
 */
export function valueIsExpression(parser: Parser, file: string, text: string): (value: Value) => Promise<boolean | null> {
  let sf: SourceFile | null = null;
  return async (value) => {
    sf ??= await parse(parser, file, text);
    // No parse (the compiler is gone): neither yes nor no, and the caller says so.
    if (sf === null) return null;
    const node = nodeAt(sf, value);
    if (node === null) return false;
    // A shorthand property or a bare parameter spans exactly its own name: the outermost node is the declaration itself.
    if (isShorthandPropertyAssignment(node) || isParameterDeclaration(node) || isBindingElement(node) || isVariableDeclaration(node)) return false;
    const owner = node.parent;
    return !(owner !== undefined && nameOwners(owner) && (owner as Node & { name?: Node }).name === node);
  };
}

/** `value` of `oldText` on `newText`, or why not: `anchorsBetween` for one value. */
export function reanchor(parser: Parser, oldText: string, value: Value, newText: string, regions: Region[]): Promise<Value | Refused> {
  return anchorsBetween(parser, value.file, oldText, newText)(value, regions);
}
