// carrick#4721: the pure half of the narrowed check: which properties a stated type names, and the text of the two
// checks (the split per property and the narrowed whole). Every name is invented.

import test, { after } from "node:test";
import assert from "node:assert/strict";
import { NARROW_HELPERS, narrowedType, onlyType, topKeys as keysOf } from "../src/held/narrow.ts";
import { startParser } from "./held-parser-rig.ts";

const rig = startParser();
after(() => rig.close());
const topKeys = (type: string): Promise<string[] | null> => keysOf(rig.parser, type);

test("topKeys: the top-level names of a type literal, a union with null, an array, an intersection, quoted keys", async () => {
  assert.deepEqual(await topKeys("{ id: string; name?: string }"), ["id", "name"]);
  assert.deepEqual(await topKeys("{ id: string } | null"), ["id"]);
  assert.deepEqual(await topKeys("({ id: string } | { error: string }) | undefined"), ["id", "error"]);
  assert.deepEqual(await topKeys("{ id: string; tags: string[] }[]"), ["id", "tags"]);
  assert.deepEqual(await topKeys("{ a: string } & { b: number }"), ["a", "b"]);
  assert.deepEqual(await topKeys('{ "x-total": number; plain: 1 }'), ["x-total", "plain"]);
  // A nested literal names only its top level.
  assert.deepEqual(await topKeys("{ user: { id: string } }"), ["user"]);
});

test("topKeys: null when a part is not a type literal, or no name is found", async () => {
  assert.equal(await topKeys("Blob"), null);
  assert.equal(await topKeys("string"), null);
  assert.equal(await topKeys("{ id: string } | Blob"), null);
  assert.equal(await topKeys("{ run(): void }"), null);
  assert.equal(await topKeys("{ [key: string]: number }"), null);
  assert.equal(await topKeys("{ id: string }; type Y = 1"), null, "one alias only");
});

test("topKeys: an index signature is skipped, the named properties beside it are kept", async () => {
  assert.deepEqual(await topKeys("{ [key: string]: number; total: number }"), ["total"]);
});

test("narrowedType and onlyType: the text the runtime states", () => {
  assert.equal(narrowedType("{ a: string; b: number }", ["a"]), '__carrick_Omit<({ a: string; b: number }), "a">');
  assert.equal(narrowedType("{ a: string; b: number }", ["a", "b"]), '__carrick_Omit<({ a: string; b: number }), "a" | "b">');
  assert.equal(onlyType("{ a: string; b: number }", "b"), '__carrick_Only<({ a: string; b: number }), "b">');
});

test("NARROW_HELPERS: three declarations, every object intersected with an index signature so it is never weak", () => {
  assert.equal(NARROW_HELPERS.length, 3);
  assert.ok(NARROW_HELPERS[0]!.startsWith("type __carrick_NotWeak = "));
  assert.ok(NARROW_HELPERS[1]!.includes("& __carrick_NotWeak"));
  assert.ok(NARROW_HELPERS[2]!.includes("& __carrick_NotWeak"));
});
