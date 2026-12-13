import assert from "node:assert/strict";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { test } from "node:test";
import { readTextOrNull } from "../src/fs-util.ts";

test("readTextOrNull returns the text of a file, null for a missing path, null for a directory", () => {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "carrick-fs-util-"));
  try {
    const file = path.join(dir, "a.txt");
    fs.writeFileSync(file, "hello\n");
    assert.equal(readTextOrNull(file), "hello\n");
    assert.equal(readTextOrNull(path.join(dir, "missing.txt")), null);
    assert.equal(readTextOrNull(dir), null);
  } finally {
    fs.rmSync(dir, { recursive: true, force: true });
  }
});
