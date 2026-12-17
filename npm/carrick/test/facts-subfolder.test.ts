// Fact lines for a file in a subfolder, through the real post-edit
// entry point (carrick#5218). Rows hold forward-slash paths; a checkout-relative
// path built with the host's separator (`tools\x.cjs` on Windows) must still find
// them. The `plugin.yml` job "Hook paths" runs this file on Linux and on Windows.

import test from "node:test";
import assert from "node:assert/strict";
import path from "node:path";
import { context, fnRow, lineOf, patchEdit, workspace } from "./facts-helpers.ts";

const TS = "export function loadOrder(id: string) {\n  return id;\n}\n";
const CJS = "function runJob(id) {\n  return id;\n}\nmodule.exports = { runJob };\n";
const TS_LINE = "loadOrder is called from web/src/page.ts:4";
const CJS_LINE = "runJob is called from web/src/job.ts:2";
const FILES = { "api/src/tools/orders.ts": TS, "api/src/tools/job.cjs": CJS, "web/src/page.ts": "export const p = 1;\n" };
const ROWS = [fnRow("loadOrder", TS_LINE, "src/tools/orders.ts"), fnRow("runJob", CJS_LINE, "src/tools/job.cjs")];

for (const [rel, line, needle] of [
  ["api/src/tools/orders.ts", TS_LINE, "return id"],
  ["api/src/tools/job.cjs", CJS_LINE, "return id"],
] as const) {
  test(`an Edit of ${path.basename(rel)} in a subfolder prints its callers line`, async (t) => {
    const ws = await workspace(t, FILES, ROWS);
    const file = ws.at(rel);
    const run = await patchEdit(ws, file, [{ newStart: lineOf(file, needle), lines: ["+  return id;"] }], { session: `sub-edit-${path.basename(rel)}` });
    assert.equal(context(run.stdout), line, `stdout=${run.stdout} stderr=${run.stderr}`);
  });
}
