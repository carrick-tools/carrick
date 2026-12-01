// Runs inside the extension host (see run.ts). One channel per client
// (carrick#5268): after an edit and an undo, no two Carrick rows on the file
// may share a code, a range and a message (push and pull both answering).

import * as assert from "node:assert";
import * as vscode from "vscode";

const sleep = (ms: number): Promise<void> => new Promise((resolve) => setTimeout(resolve, ms));

function carrickRows(uri: vscode.Uri): vscode.Diagnostic[] {
  return vscode.languages.getDiagnostics(uri).filter((d) => d.source?.toLowerCase().includes("carrick"));
}

/** Polls until the row count has been the same, and above zero, for `quietMs`. */
async function settled(uri: vscode.Uri, quietMs: number): Promise<number> {
  const deadline = Date.now() + 60_000;
  let last = -1;
  let since = Date.now();
  while (Date.now() < deadline) {
    const count = carrickRows(uri).length;
    if (count !== last) {
      last = count;
      since = Date.now();
    } else if (count > 0 && Date.now() - since >= quietMs) {
      return count;
    }
    await sleep(250);
  }
  assert.fail(`Carrick rows never settled (last count ${last})`);
}

export async function run(): Promise<void> {
  const file = process.env.CARRICK_EDITOR_TEST_FILE;
  assert.ok(file, "CARRICK_EDITOR_TEST_FILE is not set");
  const uri = vscode.Uri.file(file);
  const document = await vscode.workspace.openTextDocument(uri);
  const editor = await vscode.window.showTextDocument(document);

  await settled(uri, 2000);

  // A trivial edit and its undo, so the editor has a reason to pull.
  await editor.edit((builder) => builder.insert(new vscode.Position(0, 0), " "));
  await sleep(500);
  await vscode.commands.executeCommand("undo");
  const count = await settled(uri, 2000);

  const seen = new Map<string, number>();
  for (const d of carrickRows(uri)) {
    const key = JSON.stringify([
      d.code && typeof d.code === "object" ? d.code.value : d.code,
      [d.range.start.line, d.range.start.character, d.range.end.line, d.range.end.character],
      d.message,
    ]);
    seen.set(key, (seen.get(key) ?? 0) + 1);
  }
  const doubled = [...seen.entries()].filter(([, n]) => n > 1);
  assert.deepStrictEqual(
    doubled,
    [],
    `${doubled.length} of ${seen.size} distinct Carrick rows show more than once (${count} rows in all)`,
  );
}
