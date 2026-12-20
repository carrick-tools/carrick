// carrick#5745 (L7): customers get TypeScript 7 only. No file the package ships may load the `typescript` 6 package or
// `ts-morph` (which carries its own copy): a parse is a question to the compiler process (`src/held/parser.ts`).
// The packages stay in package.json until the engine stops needing them.

import test from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { testDir } from "./helpers.ts";

const SRC = path.join(path.dirname(testDir), "src");
/** A static import or export from, a dynamic import, or a require, of either package or a subpath of it. */
const LOADS = /(?:\bfrom\s*|\bimport\s*\(\s*|\brequire\s*\(\s*|\bimport\s+)["'`](?:typescript|ts-morph|@ts-morph\/[^"'`]*)(?:\/[^"'`]*)?["'`]/;

function filesUnder(dir: string): string[] {
  return fs.readdirSync(dir, { withFileTypes: true }).flatMap((entry) => {
    const full = path.join(dir, entry.name);
    return entry.isDirectory() ? filesUnder(full) : /\.(ts|mts|cts|js|mjs|cjs)$/.test(entry.name) ? [full] : [];
  });
}

test("no file under npm/carrick/src loads typescript or ts-morph", () => {
  const files = filesUnder(SRC);
  assert.ok(files.length > 50, `found the sources: ${files.length}`);
  const loading = files.filter((file) => LOADS.test(fs.readFileSync(file, "utf8"))).map((file) => path.relative(SRC, file));
  assert.deepEqual(loading, []);
});

test("the pattern sees each way of loading either package", () => {
  for (const line of ['import ts from "typescript";', 'import type { Node } from "typescript";', 'const ts = (await import("typescript")).default;', 'import { Project } from "ts-morph";', 'const t = require("typescript");', 'import "typescript/lib/tsc.js";', 'export * from "ts-morph";']) {
    assert.ok(LOADS.test(line), line);
  }
  for (const line of ['import ts from "typescript-native/ast";', 'import { API } from "typescript-native/async";', "// the typescript package"]) {
    assert.equal(LOADS.test(line), false, line);
  }
});
