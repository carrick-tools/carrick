// carrick#4310: `npm test` and CI's sidecar shards must run the same files.
import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync, readdirSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const root = join(dirname(fileURLToPath(import.meta.url)), "..", "..");
// @ts-ignore plain .mjs beside the package, no declaration file
const lib = await import(join(root, "scripts", "test-files.mjs"));

test("every compiled top-level test file is in exactly one CI shard", () => {
  const onDisk = readdirSync(join(root, "dist", "test"))
    .filter((f) => f.endsWith(".test.js"))
    .map((f) => `dist/test/${f}`)
    .sort();
  const all: string[] = lib.shardFiles("all");
  assert.deepEqual(all, onDisk);
  const shards = ["heavy", "rest-1", "rest-2", "rest-3"].flatMap((s) => lib.shardFiles(s) as string[]);
  assert.equal(new Set(shards).size, shards.length, "a file is in two shards");
  assert.deepEqual([...shards].sort(), onDisk);
});

test("the compiler layer's shards run every file, against a list that only shrinks", () => {
  const all: string[] = lib.shardFiles("all");
  const layer = ["ts7-layer-1", "ts7-layer-2", "ts7-layer-3"].flatMap((s) => lib.shardFiles(s) as string[]);
  assert.deepEqual([...layer].sort(), all);
  const listed: string[] = lib.listedFailing();
  assert.deepEqual(listed.filter((f) => !all.includes(f)), [], "a listed file is gone");
  assert.equal(new Set(listed).size, listed.length, "a file is listed twice");

  const files = ["a", "b", "c", "d"];
  assert.deepEqual(lib.againstList(files, ["b"], ["b"]), []);
  assert.deepEqual(lib.againstList(files, ["a", "b"], ["b"]), ["a fails on the compiler layer and is not on the list"]);
  assert.deepEqual(lib.againstList(files, [], ["b", "in another shard"]), ["b passes on the compiler layer: take it off the list"]);
});

test("npm test and the CI sidecar job both read scripts/test-files.mjs", () => {
  const pkg = JSON.parse(readFileSync(join(root, "package.json"), "utf8"));
  assert.match(pkg.scripts.test, /scripts\/test-files\.mjs run all/);
  assert.doesNotMatch(pkg.scripts.test, /\*\*/);
  const ci = readFileSync(join(root, "..", "..", ".github", "workflows", "ci.yml"), "utf8");
  for (const shard of Object.keys(lib.LAYOUTS)) assert.match(ci, new RegExp(`shard: \\[.*\\b${shard}\\b`));
  assert.match(ci, /node scripts\/test-files\.mjs run "\$\{\{ matrix\.shard \}\}"/);
});
