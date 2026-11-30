// Runs inside the extension host (see run.ts). Four checks through the `vscode`
// API on the mismatch fixture: a diagnostic, a lens, the codeLens setting
// reaching the server, and go to definition. carrick#5220.

import * as assert from "node:assert";
import * as path from "node:path";
import * as vscode from "vscode";

/** Polls until `read` returns a value, never a fixed sleep. */
async function until<T>(what: string, read: () => Promise<T | undefined> | T | undefined): Promise<T> {
  const deadline = Date.now() + 60_000;
  for (;;) {
    const value = await read();
    if (value !== undefined) return value;
    if (Date.now() > deadline) assert.fail(`timed out waiting for ${what}`);
    await new Promise((resolve) => setTimeout(resolve, 250));
  }
}

async function lenses(uri: vscode.Uri): Promise<vscode.CodeLens[]> {
  const all = await vscode.commands.executeCommand<vscode.CodeLens[]>("vscode.executeCodeLensProvider", uri);
  return (all ?? []).filter((lens) => lens.command?.command === "carrick.showCounterparts");
}

export async function run(): Promise<void> {
  const file = process.env.CARRICK_EDITOR_TEST_FILE;
  assert.ok(file, "CARRICK_EDITOR_TEST_FILE is not set");
  const uri = vscode.Uri.file(file);
  const document = await vscode.workspace.openTextDocument(uri);
  await vscode.window.showTextDocument(document);

  // 1. A Carrick diagnostic from the mismatch fixture.
  const diagnostics = await until("a Carrick diagnostic", () => {
    const found = vscode.languages.getDiagnostics(uri).filter((d) => d.source?.toLowerCase().includes("carrick"));
    return found.length > 0 ? found : undefined;
  });
  assert.ok(
    diagnostics.some((d) => /email/.test(d.message)),
    `no mismatch diagnostic: ${JSON.stringify(diagnostics.map((d) => d.message))}`,
  );

  // 2. The route's lens, with its title.
  const first = await until("a Carrick lens", async () => {
    const found = await lenses(uri);
    return found.length > 0 ? found : undefined;
  });
  const lens = first.find((l) => l.range.start.line === 41);
  assert.ok(lens, `no lens on line 42: ${JSON.stringify(first.map((l) => l.range.start.line))}`);
  assert.match(lens.command?.title ?? "", /1 mismatch/);

  // 3. The codeLens setting reaches the server: off empties the list, on restores it.
  const settings = vscode.workspace.getConfiguration("carrick");
  await settings.update("codeLens", false, vscode.ConfigurationTarget.Workspace);
  await until("the lens list to empty", async () => ((await lenses(uri)).length === 0 ? true : undefined));
  await settings.update("codeLens", true, vscode.ConfigurationTarget.Workspace);
  await until("the lens to come back", async () => ((await lenses(uri)).length > 0 ? true : undefined));

  // 4. Go to definition on the route reaches its consumer in the other service.
  const places = await until("a definition", async () => {
    const found = await vscode.commands.executeCommand<Array<vscode.Location | vscode.LocationLink>>(
      "vscode.executeDefinitionProvider",
      uri,
      new vscode.Position(41, 4),
    );
    return found && found.length > 0 ? found : undefined;
  });
  const targets = places.map((place) => ("targetUri" in place ? place.targetUri : place.uri).fsPath);
  const consumer = path.join("order-service", "src", "clients", "users.ts");
  assert.ok(
    targets.some((target) => target.endsWith(consumer)),
    `definition did not reach the consumer: ${targets.join(", ")}`,
  );
}
