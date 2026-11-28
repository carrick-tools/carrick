// An edit that changes only comment or blank lines touches no named thing and
// no call (carrick#5173): no fact line prints and none is marked said. Rows
// are hand-written in the wire's shape.
import test from "node:test";
import assert from "node:assert/strict";
import { scanSource, touched, rangesOfLines } from "../src/facts/match.ts";
import { context, patchEdit, workspace } from "./facts-helpers.ts";

const SOURCE = ["export function alpha() {", "  // the answer", "  return 1; // trailing", "}", ""].join("\n");
const TEXT = "alpha is called from web/src/alpha.ts:2";
const ROW = {
  k: "fn",
  repo: "api",
  file: "src/orders.ts",
  line: 1,
  name: "alpha",
  others: [{ repo: "web", file: "src/alpha.ts", line: 2, name: "usealpha" }],
  total: 1,
  text: TEXT,
};
const FILES = { "api/src/orders.ts": SOURCE, "web/src/alpha.ts": "export function usealpha() {\n  return alpha();\n}\n" };

test("a comment-only Edit inside a function with callers prints nothing and marks nothing; a later code Edit prints once", async (t) => {
  const ws = await workspace(t, FILES, [ROW]);
  const file = ws.at("api/src/orders.ts");
  const comment = await patchEdit(ws, file, [{ newStart: 2, lines: ["+  // the answer"] }], { session: "comment-only" });
  assert.equal(context(comment.stdout), "");
  const code = await patchEdit(ws, file, [{ newStart: 3, lines: ["+  return 1; // trailing"] }], { session: "comment-only" });
  assert.equal(context(code.stdout), TEXT);
});

test("a comment line and a code line in one Edit print as before", async (t) => {
  const ws = await workspace(t, FILES, [ROW]);
  const run = await patchEdit(ws, ws.at("api/src/orders.ts"), [{ newStart: 2, lines: ["+  // the answer", "+  return 1; // trailing"] }], { session: "mixed" });
  assert.equal(context(run.stdout), TEXT);
});

test("a removed comment line inside a function prints nothing; a removed code line still does", async (t) => {
  const ws = await workspace(t, { ...FILES, "api/src/orders.ts": "export function alpha() {\n  return 1;\n}\n" }, [ROW]);
  const file = ws.at("api/src/orders.ts");
  const comment = await patchEdit(ws, file, [{ newStart: 2, lines: ["-  // the answer", "   return 1;"] }], { session: "removed" });
  assert.equal(context(comment.stdout), "");
  const code = await patchEdit(ws, file, [{ newStart: 2, lines: ["-  const x = 2;", "   return 1;"] }], { session: "removed" });
  assert.equal(context(code.stdout), TEXT);
});

test("touched: a changed comment line reaches no name and no call; a code line with a trailing comment does", () => {
  const text = "export function alpha() {\n  // note\n  go(); // trailing\n}\nrun();\n// top note\n";
  const scan = scanSource(text);
  const lineRange = (n: number) => rangesOfLines(text, [n]);
  assert.deepEqual(touched(text, scan, lineRange(2)).names, []);
  assert.equal(touched(text, scan, lineRange(6)).calls.length, 0);
  assert.deepEqual(touched(text, scan, lineRange(3)).names, ["alpha"]);
  assert.equal(touched(text, scan, lineRange(5)).calls.length, 1);
});
