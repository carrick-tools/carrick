// carrick#5242 (K1, K5): the re-anchor of a value an edit crossed (`held/anchor.ts`). Pure: no engine, no disk. The texts
// are invented; each case states one rule of the holder test, and each refusal reason is named once.

import test, { after } from "node:test";
import assert from "node:assert/strict";
import { reanchor, valueIsExpression, type Refused } from "../src/held/anchor.ts";
import { regionsBetween, type Value } from "../src/held/place.ts";
import { startParser } from "./held-parser-rig.ts";

const rig = startParser();
after(() => rig.close());

const FILE = "src/sends.ts";

/** The value `snippet` (its `nth` occurrence) of `text`, as the index stores it. */
function valueOf(text: string, snippet: string, nth = 0): Value {
  let at = -1;
  for (let i = 0; i <= nth; i += 1) at = text.indexOf(snippet, at + 1);
  assert.ok(at >= 0, snippet);
  return { file: FILE, start: at, end: at + snippet.length };
}

/** `snippet` of `before`, placed again on `after`: the text it reads there, or the reason it was refused. */
async function moved(before: string, snippet: string, after: string, nth = 0): Promise<string | Refused> {
  const placed = await reanchor(rig.parser, before, valueOf(before, snippet, nth), after, regionsBetween(before, after));
  return typeof placed === "string" ? placed : after.slice(placed.start, placed.end);
}

const CALL = "export function read(): void {\n  res.json(order);\n}\n";

test("a call's argument: the value replaced, a spread added, a wrap", async () => {
  assert.equal(await moved(CALL, "order", CALL.replace("res.json(order)", "res.json({ ...order, n: 1 })")), "{ ...order, n: 1 }");
  assert.equal(await moved(CALL, "order", CALL.replace("res.json(order)", "res.json(wrap(order))")), "wrap(order)");
  assert.equal(await moved(CALL, "order", CALL.replace("res.json(order)", "res.json(other)")), "other");
});

test("a comment or whitespace inside the holder does not refuse it", async () => {
  assert.equal(await moved(CALL, "order", CALL.replace("res.json(order)", "res.json( /* sent */ order )")), "order");
  assert.equal(await moved(CALL, "order", CALL.replace("res.json(order)", "res .json(\n    order,\n  )")), "order");
});

test("a new expression's argument", async () => {
  const before = "export const make = (order: { id: string }) => new Reply(order);\n";
  assert.equal(await moved(before, "order", before.replace("new Reply(order)", "new Reply({ ...order })"), 1), "{ ...order }");
});

test("a return's expression", async () => {
  const before = "export function read(): unknown {\n  const value = load();\n  return value;\n}\n";
  assert.equal(await moved(before, "value", before.replace("return value;", "return { ...value };"), 1), "{ ...value }");
});

test("an arrow function's body, with the parentheses of an object body stripped", async () => {
  const before = "export const read = () => ({ id: 1 });\n";
  assert.equal(await moved(before, "{ id: 1 }", before.replace("({ id: 1 })", "(make({ id: 1 }))")), "make({ id: 1 })");
  const bare = "export const read = (amount: number) => amount;\n";
  assert.equal(await moved(bare, "amount", bare.replace("=> amount;", "=> amount + 1;"), 1), "amount + 1");
});

test("a socket emit with an ack callback re-anchors on the payload, the event name held", async () => {
  const before = 'export function tell(socket: Socket, data: Order): void {\n  socket.emit("order:update", data, (ack: boolean) => ack);\n}\n';
  assert.equal(await moved(before, "data", before.replace('"order:update", data,', '"order:update", { ...data, seen: true },'), 1), "{ ...data, seen: true }");
});

test("a leading BOM in either text does not move the value (offsets never count it)", async () => {
  const after = CALL.replace("res.json(order)", "res.json({ ...order })");
  const placed = await reanchor(rig.parser, `﻿${CALL}`, valueOf(CALL, "order"), `﻿${after}`, regionsBetween(`﻿${CALL}`, `﻿${after}`));
  assert.ok(typeof placed !== "string", String(placed));
  assert.equal(after.slice(placed.start, placed.end), "{ ...order }");
});

test("value_not_a_node: the span is not one expression of the old text", async () => {
  assert.equal(await moved(CALL, "rde", CALL.replace("res.json(order)", "res.json(other)")), "value_not_a_node");
});

test("holder_not_a_slot: the value is held by a declaration, not a call, a return or an arrow body", async () => {
  const before = "export function read(): void {\n  const body = { id: 1 };\n  res.json(body);\n}\n";
  assert.equal(await moved(before, "{ id: 1 }", before.replace("{ id: 1 }", "{ id: 2 }")), "holder_not_a_slot");
});

test("holder_start_edited: an edit run that covers the holder's start is refused (a log line and the value in one run)", async () => {
  const trap = CALL.replace("  res.json(order);", "  log(1);\n  res.json({ ...order });");
  assert.equal(await moved(CALL, "order", trap), "holder_start_edited");
  // The same two edits made apart leave the start alone: the holder moved by arithmetic and re-anchors.
  const apart = CALL.replace("  res.json(order);", "  log(1);\n\n  res.json(order);").replace("res.json(order)", "res.json({ ...order })");
  assert.equal(await moved(CALL, "order", apart), "holder_start_edited");
  const above = `// a note\n${CALL.replace("res.json(order)", "res.json({ ...order })")}`;
  assert.equal(await moved(CALL, "order", above), "{ ...order }");
});

test("holder_gone: no holder of that kind starts where the old one moved to", async () => {
  assert.equal(await moved(CALL, "order", CALL.replace("res.json(order);", "res.json + order;")), "holder_gone");
});

test("holder_changed_outside_slot: another argument, the callee and the event name are never re-found", async () => {
  const status = "export function read(order: Order): void {\n  reply(201, order);\n}\n";
  assert.equal(await moved(status, "order", status.replace("reply(201, order)", "reply(409, other)"), 1), "holder_changed_outside_slot");
  assert.equal(await moved(CALL, "order", CALL.replace("res.json(order)", "res.text(order)")), "holder_changed_outside_slot");
  const emit = 'export function tell(socket: Socket, data: Order): void {\n  socket.emit("order:update", data);\n}\n';
  assert.equal(await moved(emit, "data", emit.replace('"order:update", data', '"order:removed", data'), 1), "holder_changed_outside_slot");
  const arrow = "export const read = (amount: number) => amount;\n";
  assert.equal(await moved(arrow, "amount", arrow.replace("(amount: number)", "(amount: string)"), 1), "holder_changed_outside_slot");
});

test("parse_error_in_holder: the new text does not parse inside the holder", async () => {
  assert.equal(await moved(CALL, "order", CALL.replace("res.json(order)", "res.json({ a: )")), "parse_error_in_holder");
});

test("slot_not_an_expression: an arrow's expression body that becomes a block body is never re-anchored as a value", async () => {
  const before = "export const read = (id: string) => load(id);\n";
  assert.equal(await moved(before, "load(id)", before.replace("=> load(id);", "=> {\n  return load(id);\n};")), "slot_not_an_expression");
});

test("slot_not_an_expression: a spread that replaces a value is no value; a spread kept as a spread is", async () => {
  assert.equal(await moved(CALL, "order", CALL.replace("res.json(order)", "res.json(...order)")), "slot_not_an_expression");
  const spread = "export function read(): void {\n  send(...order);\n}\n";
  assert.equal(await moved(spread, "...order", spread.replace("send(...order)", "send(...other)")), "...other");
});

test("slot_not_an_expression: an arrow body that becomes a comma expression is refused (parenthesised or not)", async () => {
  const before = "export const read = (id: string) => load(id);\n";
  assert.equal(await moved(before, "load(id)", before.replace("=> load(id);", "=> (audit(), load(id));")), "slot_not_an_expression");
  assert.equal(await moved(CALL, "order", CALL.replace("res.json(order)", "res.json((audit(), order))")), "slot_not_an_expression");
});

test("an arrow's type parameters are held outside the slot", async () => {
  const before = "export const read = <T,>(x: T) => wrap(x);\n";
  assert.equal(await moved(before, "wrap(x)", before.replace("<T,>", "<T extends object>").replace("wrap(x)", "wrap2(x)")), "holder_changed_outside_slot");
});

// carrick#5284 M5: a stored request position must be an expression, not the name of a declaration. A name wrapped in
// a check turns the declaration into a call, and that failed a neighbouring check of the same file clean.
test("valueIsExpression: an argument is an expression; the name of a variable, parameter, binding or property is not", async () => {
  const text = [
    "const schema = build();",
    "validator(\"json\", schema);",
    "const body = await read();",
    "const { part } = await read();",
    "export const handler = (input: string) => input;",
    "const obj = { key: 1, short };",
    "",
  ].join("\n");
  const isExpression = valueIsExpression(rig.parser, FILE, text);
  assert.equal(await isExpression(valueOf(text, "schema", 1)), true, "the argument of a call");
  assert.equal(await isExpression(valueOf(text, "schema", 0)), false, "a variable's name");
  assert.equal(await isExpression(valueOf(text, "body")), false, "a variable's name");
  assert.equal(await isExpression(valueOf(text, "part")), false, "a binding element's name");
  assert.equal(await isExpression(valueOf(text, "input")), false, "a parameter's name");
  assert.equal(await isExpression(valueOf(text, "key")), false, "a property assignment's name");
  assert.equal(await isExpression(valueOf(text, "short")), false, "a shorthand property's name");
  assert.equal(await isExpression(valueOf(text, "input", 1)), true, "the identifier a body returns");
  assert.equal(await isExpression({ file: FILE, start: 1, end: 3 }), false, "a span that is no node");
});
