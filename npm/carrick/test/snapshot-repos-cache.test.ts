import assert from "node:assert/strict";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { test } from "node:test";
import { snapshotRepos } from "../src/hosted-snapshot.ts";

// carrick#5196: the repos array is kept in a small file beside the snapshot.
function workspace(repos: unknown[]): { root: string; snapshot: string; kept: string } {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), "snapshot-repos-"));
  const dir = path.join(root, ".carrick", "hosted");
  fs.mkdirSync(dir, { recursive: true });
  const snapshot = path.join(dir, "snapshot.json");
  fs.writeFileSync(snapshot, JSON.stringify({ resolution: { repos }, filler: "x".repeat(200) }));
  // Whole seconds, so a Date round trip keeps the modified time exact.
  fs.utimesSync(snapshot, 1_700_000_000, 1_700_000_000);
  return { root, snapshot, kept: path.join(dir, "snapshot-repos.json") };
}

test("a second call answers without reading snapshot.json", () => {
  const { root, snapshot } = workspace([{ project_slug: "a" }]);
  assert.deepEqual(snapshotRepos(root), [{ project_slug: "a" }]);
  const stat = fs.statSync(snapshot);
  // Same size and modified time, different content: only the small file can answer.
  const forged = JSON.stringify({ resolution: { repos: [{ project_slug: "z" }] }, filler: "x".repeat(200) });
  fs.writeFileSync(snapshot, forged.padEnd(stat.size, " "));
  fs.utimesSync(snapshot, stat.atime, stat.mtime);
  assert.equal(fs.statSync(snapshot).size, stat.size);
  assert.deepEqual(snapshotRepos(root), [{ project_slug: "a" }]);
});

test("a changed snapshot is read again", () => {
  const { root, snapshot } = workspace([{ project_slug: "a" }]);
  snapshotRepos(root);
  fs.writeFileSync(snapshot, JSON.stringify({ resolution: { repos: [{ project_slug: "b" }, { project_slug: "c" }] } }));
  assert.deepEqual(snapshotRepos(root), [{ project_slug: "b" }, { project_slug: "c" }]);
  // Same size, newer modified time.
  const stat = fs.statSync(snapshot);
  fs.writeFileSync(snapshot, JSON.stringify({ resolution: { repos: [{ project_slug: "d" }, { project_slug: "e" }] } }));
  assert.equal(fs.statSync(snapshot).size, stat.size);
  fs.utimesSync(snapshot, stat.atime, new Date(stat.mtimeMs + 5000));
  assert.deepEqual(snapshotRepos(root), [{ project_slug: "d" }, { project_slug: "e" }]);
});

test("a corrupt small file falls back and is rewritten", () => {
  const { root, kept } = workspace([{ project_slug: "a" }]);
  snapshotRepos(root);
  fs.writeFileSync(kept, "{not json");
  assert.deepEqual(snapshotRepos(root), [{ project_slug: "a" }]);
  assert.deepEqual((JSON.parse(fs.readFileSync(kept, "utf8")) as { repos: unknown }).repos, [{ project_slug: "a" }]);
});

test("a missing snapshot answers null, even with a small file left behind", () => {
  const { root, snapshot } = workspace([{ project_slug: "a" }]);
  snapshotRepos(root);
  fs.rmSync(snapshot);
  assert.equal(snapshotRepos(root), null);
});

test("a read-only folder still answers", { skip: process.getuid?.() === 0 }, () => {
  const { root } = workspace([{ project_slug: "a" }]);
  const dir = path.join(root, ".carrick", "hosted");
  fs.chmodSync(dir, 0o500);
  try {
    assert.deepEqual(snapshotRepos(root), [{ project_slug: "a" }]);
  } finally {
    fs.chmodSync(dir, 0o700);
  }
});
