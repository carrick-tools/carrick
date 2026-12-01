// carrick#5242: a value an edit crossed is placed again by its holder, never by a guess.
//
// `place.ts` places a value by arithmetic on its bounds and cannot parse. An edit that touches a value's bound
// (a replaced value, a spread added, a wrapped call) has no arithmetic end, so `mapValue` says "crossed". This file
// answers that case, pure and with no engine: the value sits in a slot of a holder (the argument of a call or `new`,
// a `return`'s expression, an arrow function's body). The holder starts at a place no edit region touches, so its
// start moves by arithmetic; the new text has a holder of the same kind starting exactly there; the holder reads the
// same outside the slot; and the new text parses without an error inside the holder. The new value is that holder's
// slot. One candidate or none, never a search: a nearest-node search once put a check on a logger's argument.

import ts from "typescript";
import { delta, type Region, type Value } from "./place.ts";

/** Why a crossed value was not placed again. The reason is for the log only: the placed file keeps `value_edited`. */
export type Refused =
  | "value_not_a_node"
  | "holder_not_a_slot"
  | "holder_start_edited"
  | "holder_gone"
  | "holder_changed_outside_slot"
  | "slot_not_an_expression"
  | "parse_error_in_holder";

const BOM = 0xfeff;

/** `file`'s text parsed once, a leading BOM dropped (a value's offsets never count it). The language kind comes from the file's extension. */
const parse = (file: string, text: string): ts.SourceFile => (anchorParses.count += 1, ts.createSourceFile(file, text.charCodeAt(0) === BOM ? text.slice(1) : text, ts.ScriptTarget.Latest, true));

/** How many texts this file has parsed: a test reads it to pin that a text is parsed once and kept. */
export const anchorParses = { count: 0 };

/** The outermost node whose `[getStart, end)` is exactly `value`. */
function nodeAt(sf: ts.SourceFile, value: Value): ts.Node | null {
  let found: ts.Node | null = null;
  const visit = (n: ts.Node): void => {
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
function slotOf(node: ts.Node): Slot | null {
  const p = node.parent;
  if (p === undefined) return null;
  if ((ts.isCallExpression(p) || ts.isNewExpression(p)) && p.arguments !== undefined) {
    const index = p.arguments.indexOf(node as ts.Expression);
    return index < 0 ? null : { index };
  }
  if (ts.isReturnStatement(p) && p.expression === node) return { index: 0 };
  if (ts.isArrowFunction(p) && p.body === node) return { index: 0 };
  return null;
}

/** The holder's text outside its slot, whitespace and comments aside: what must read the same. */
function outside(holder: ts.Node, slot: Slot, sf: ts.SourceFile): string[] {
  const t = (n: ts.Node | undefined): string => (n === undefined ? "" : n.getText(sf).replace(/\s+/g, ""));
  if (ts.isCallExpression(holder) || ts.isNewExpression(holder)) {
    const args = holder.arguments ?? [];
    return [t(holder.expression), (holder.typeArguments ?? []).map(t).join(","), String(args.length), ...args.map((a, i) => (i === slot.index ? "<slot>" : t(a)))];
  }
  if (ts.isArrowFunction(holder)) return [(holder.typeParameters ?? []).map(t).join(","), holder.parameters.map(t).join(","), t(holder.type), (holder.modifiers ?? []).map(t).join(",")];
  return [];
}

function slotNode(holder: ts.Node, slot: Slot): ts.Node | undefined {
  if (ts.isCallExpression(holder) || ts.isNewExpression(holder)) return holder.arguments?.[slot.index];
  if (ts.isReturnStatement(holder)) return holder.expression;
  if (ts.isArrowFunction(holder)) return holder.body;
  return undefined;
}

/** The node of `kind` that starts exactly at `start`. */
function holderAt(sf: ts.SourceFile, start: number, kind: ts.SyntaxKind): ts.Node | null {
  let found: ts.Node | null = null;
  const visit = (n: ts.Node): void => {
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
export function anchorsBetween(file: string, oldText: string, newText: string, kept: { old?: ts.SourceFile } = {}): (value: Value, regions: Region[]) => Value | Refused {
  let a: ts.SourceFile | null = kept.old ?? null;
  let b: ts.SourceFile | null = null;
  return (value, regions) => {
    a ??= kept.old = parse(file, oldText);
    const node = nodeAt(a, value);
    if (node === null) return "value_not_a_node";
    let held: ts.Node = node;
    while (held.parent !== undefined && ts.isParenthesizedExpression(held.parent)) held = held.parent;
    const slot = slotOf(held);
    if (slot === null) return "holder_not_a_slot";
    const holder = held.parent;
    const start = holder.getStart(a);
    if (regions.some((r) => r.oldStart <= start && r.oldEnd >= start)) return "holder_start_edited";
    const moved = start + regions.filter((r) => r.oldEnd < start).reduce((sum, r) => sum + delta(r), 0);
    b ??= parse(file, newText);
    const next = holderAt(b, moved, holder.kind);
    if (next === null) return "holder_gone";
    const was = outside(holder, slot, a);
    const now = outside(next, slot, b);
    if (was.length !== now.length || was.some((x, i) => x !== now[i])) return "holder_changed_outside_slot";
    const errors = (b as unknown as { parseDiagnostics?: ts.Diagnostic[] }).parseDiagnostics ?? [];
    if (errors.some((d) => d.start !== undefined && d.start >= moved && d.start <= next.end)) return "parse_error_in_holder";
    let sent = slotNode(next, slot);
    if (sent === undefined) return "holder_gone";
    while (ts.isParenthesizedExpression(sent)) sent = sent.expression;
    // Only an expression is a value: a block body, a spread that was not one, or a comma list would be wrapped as a different value.
    if (ts.isBlock(sent) || (ts.isSpreadElement(sent) && !ts.isSpreadElement(node)) || (ts.isBinaryExpression(sent) && sent.operatorToken.kind === ts.SyntaxKind.CommaToken)) return "slot_not_an_expression";
    return { file: value.file, start: sent.getStart(b), end: sent.end };
  };
}

/** The declarations whose `name` is a binding, never a value read (carrick#5284 M5). */
const nameOwners = (n: ts.Node): boolean =>
  ts.isVariableDeclaration(n) || ts.isParameter(n) || ts.isBindingElement(n) || ts.isPropertyAssignment(n) || ts.isShorthandPropertyAssignment(n);

/**
 * Whether each stored value of `text` is an expression: the node whose `[getStart, end)` is exactly the value, and not
 * the name of a declaration (a variable, parameter, binding element or property). A name wrapped in a check would turn
 * the declaration into a call, and a neighbouring check of the same file failed clean (carrick#5284 M5). The text is
 * parsed once, when the first value asks, however many values follow; a span that is no node is not an expression.
 */
export function valueIsExpression(file: string, text: string): (value: Value) => boolean {
  let sf: ts.SourceFile | null = null;
  return (value) => {
    sf ??= parse(file, text);
    const node = nodeAt(sf, value);
    if (node === null) return false;
    // A shorthand property or a bare parameter spans exactly its own name: the outermost node is the declaration itself.
    if (ts.isShorthandPropertyAssignment(node) || ts.isParameter(node) || ts.isBindingElement(node) || ts.isVariableDeclaration(node)) return false;
    const owner = node.parent;
    return !(owner !== undefined && nameOwners(owner) && (owner as ts.Node & { name?: ts.Node }).name === node);
  };
}

/** `value` of `oldText` on `newText`, or why not: `anchorsBetween` for one value. */
export function reanchor(oldText: string, value: Value, newText: string, regions: Region[]): Value | Refused {
  return anchorsBetween(value.file, oldText, newText)(value, regions);
}
