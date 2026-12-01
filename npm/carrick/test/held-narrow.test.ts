// carrick#4721: the pure half of the narrowed check: which properties a stated type names, and the text of the two
// checks (the split per property and the narrowed whole). Every name is invented.

import test from "node:test";
import assert from "node:assert/strict";
import { NARROW_HELPERS, narrowedType, onlyType, topKeys } from "../src/held/narrow.ts";

test("topKeys: the top-level names of a type literal, a union with null, an array, an intersection, quoted keys", () => {
  assert.deepEqual(topKeys("{ id: string; name?: string }"), ["id", "name"]);
  assert.deepEqual(topKeys("{ id: string } | null"), ["id"]);
  assert.deepEqual(topKeys("({ id: string } | { error: string }) | undefined"), ["id", "error"]);
  assert.deepEqual(topKeys("{ id: string; tags: string[] }[]"), ["id", "tags"]);
  assert.deepEqual(topKeys("{ a: string } & { b: number }"), ["a", "b"]);
  assert.deepEqual(topKeys('{ "x-total": number; plain: 1 }'), ["x-total", "plain"]);
  // A nested literal names only its top level.
  assert.deepEqual(topKeys("{ user: { id: string } }"), ["user"]);
});

test("topKeys: null when a part is not a type literal, or no name is found", () => {
  assert.equal(topKeys("Blob"), null);
  assert.equal(topKeys("string"), null);
  assert.equal(topKeys("{ id: string } | Blob"), null);
  assert.equal(topKeys("{ run(): void }"), null);
  assert.equal(topKeys("{ [key: string]: number }"), null);
  assert.equal(topKeys("{ id: string }; type Y = 1"), null, "one alias only");
});

test("topKeys: an index signature is skipped, the named properties beside it are kept", () => {
  assert.deepEqual(topKeys("{ [key: string]: number; total: number }"), ["total"]);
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
