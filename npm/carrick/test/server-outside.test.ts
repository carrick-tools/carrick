// carrick#5243: the "not under any repo" row belongs to a file inside the
// workspace that no repo covers, and to no other file.

import test from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { LspClient } from "./lsp-client.ts";
import { fakeEnv, makeWorkspace, sourceText } from "./helpers.ts";

const NOT_COVERED = {
  schema: "carrick.check/0",
  error: "not_in_workspace",
  message: "this file is not under any repo this workspace covers.",
};

type Row = { code?: string };

async function indexRowsFor(
  place: (workspace: { root: string }) => { file: string; cleanup?: () => void },
): Promise<Row[]> {
  const workspace = makeWorkspace();
  const answer = path.join(workspace.root, "not-covered.json");
  fs.writeFileSync(answer, JSON.stringify(NOT_COVERED));
  const client = new LspClient({ env: fakeEnv({ CARRICK_FAKE_FIXTURE: answer }) });
  const placed = place(workspace);
  try {
    await client.initialize(workspace.root);
    client.open(placed.file, sourceText(5));
    await client.settle(1200);
    const state = new Map<string, Row[]>();
    for (const publish of client.publishes) state.set(publish.uri, publish.diagnostics as Row[]);
    return [...state.values()].flat().filter((row) => row.code === "index");
  } finally {
    client.stop();
    placed.cleanup?.();
    workspace.cleanup();
  }
}

test("no index row for a file outside the workspace root", async () => {
  const rows = await indexRowsFor(() => {
    const outside = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), "carrick-outside-")));
    const file = path.join(outside, "lib.es5.d.ts");
    fs.writeFileSync(file, sourceText(5));
    return { file, cleanup: () => fs.rmSync(outside, { recursive: true, force: true }) };
  });
  assert.equal(rows.length, 0);
});

test("no index row for a file under node_modules", async () => {
  const rows = await indexRowsFor((workspace) => {
    const file = path.join(workspace.root, "user-service", "node_modules", "dep", "index.ts");
    fs.mkdirSync(path.dirname(file), { recursive: true });
    fs.writeFileSync(file, sourceText(5));
    return { file };
  });
  assert.equal(rows.length, 0);
});

test("the index row stays for a file inside the root that no repo covers", async () => {
  const rows = await indexRowsFor((workspace) => {
    const file = path.join(workspace.root, "stray", "thing.ts");
    fs.mkdirSync(path.dirname(file), { recursive: true });
    fs.writeFileSync(file, sourceText(5));
    return { file };
  });
  assert.equal(rows.length, 1);
});
