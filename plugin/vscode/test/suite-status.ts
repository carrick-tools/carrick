// Runs inside the extension host (see run.ts), on a workspace whose status
// answer names two services: the status bar item names the workspace, and
// opening a file does not turn it into that file's service. carrick#911.

import * as assert from "node:assert";
import * as path from "node:path";
import * as vscode from "vscode";

/** What `activate` returns in src/extension.ts; the test tsconfig cannot import across its rootDir. */
type ExtensionApi = { status(): { text: string; tooltip: string } | null };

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

export async function run(): Promise<void> {
  const file = process.env.CARRICK_EDITOR_TEST_FILE;
  assert.ok(file, "CARRICK_EDITOR_TEST_FILE is not set");
  // <root>/user-service/src/routes/users.ts, so the workspace root is four up.
  const root = path.resolve(file, "..", "..", "..", "..");

  const extension = vscode.extensions.getExtension<ExtensionApi>("carrick-tools.carrick");
  assert.ok(extension, "the extension is not loaded");
  // Opening a TypeScript file activates it.
  const document = await vscode.workspace.openTextDocument(vscode.Uri.file(file));
  await vscode.window.showTextDocument(document);
  const api = await extension.activate();

  // 1. Before any check has landed the status bar already names the workspace.
  const shown = await until("the status bar item", () => api.status() ?? undefined);
  const named = await until("the workspace's services", () => {
    const now = api.status();
    return now && /^\$\(link\) 2 services 6a1b2c3$/.test(now.text) ? now : undefined;
  });
  assert.ok(shown.text.length > 0);

  // 2. The first file's check lands: the tooltip gains its boundary, the text
  // does not become that file's service.
  const withBoundary = await until("the checked service's boundary in the tooltip", () => {
    const now = api.status();
    return now && /A local index holds what the deterministic passes state/.test(now.tooltip) ? now : undefined;
  });
  assert.equal(withBoundary.text, named.text, "a check changed the text");
  assert.match(withBoundary.tooltip, /user-service 6a1b2c3/);
  assert.match(withBoundary.tooltip, /order-service 6a1b2c3/);

  // 3. Opening a file in the other service leaves the text as it was.
  const other = await vscode.workspace.openTextDocument(
    vscode.Uri.file(path.join(root, "order-service", "src", "clients", "users.ts")),
  );
  await vscode.window.showTextDocument(other);
  await until("a diagnostic on the second file", () =>
    vscode.languages.getDiagnostics(other.uri).some((d) => d.source?.toLowerCase().includes("carrick"))
      ? true
      : undefined,
  );
  assert.equal(api.status()?.text, named.text, "opening a second service's file changed the text");

  // 4. With the setting off nothing shows.
  await vscode.workspace.getConfiguration("carrick").update("boundary", false, vscode.ConfigurationTarget.Workspace);
  await until("the item to hide", () => (api.status() === null ? true : undefined));
}
