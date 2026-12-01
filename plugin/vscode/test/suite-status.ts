// Runs inside the extension host (see run.ts), on a workspace whose status
// answer names three services: the status bar item names the workspace, and
// opening a file does not turn it into that file's service. carrick#911.

import * as assert from "node:assert";
import * as path from "node:path";
import * as vscode from "vscode";

/** What `activate` returns in src/extension.ts; the test tsconfig cannot import across its rootDir. */
type ExtensionApi = { status(): { text: string; tooltip: string; command: string; error: boolean } | null };

/** The text without the icon the last check adds after it (carrick#5247): an open's notice lands at any time. */
const base = (text: string | undefined): string => (text ?? "").replace(/ \$\([^)]*\).*$/, "");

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
    return now && /^\$\(link\) 3 services$/.test(base(now.text)) ? now : undefined;
  });
  assert.ok(shown.text.length > 0);

  // 2. The first file's check lands: the tooltip gains its boundary, the text
  // does not become that file's service.
  const withBoundary = await until("the checked service's boundary in the tooltip", () => {
    const now = api.status();
    return now && /A local index holds what the deterministic passes state/.test(now.tooltip) ? now : undefined;
  });
  assert.equal(base(withBoundary.text), base(named.text), "a check changed the text");
  assert.match(withBoundary.tooltip, /user-service 6a1b2c3/);
  assert.match(withBoundary.tooltip, /order-service 9988776/);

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
  assert.equal(base(api.status()?.text), base(named.text), "opening a second service's file changed the text");

  // 4. With the setting off the boundary is gone, and the break line (its own switch) is all that shows.
  await vscode.workspace.getConfiguration("carrick").update("boundary", false, vscode.ConfigurationTarget.Workspace);
  const alone = await until("the boundary to go", () => {
    const now = api.status();
    return now && base(now.text) === "$(link) Carrick" ? now : undefined;
  });
  assert.doesNotMatch(alone.tooltip, /A local index holds what the deterministic passes state/);
  assert.match(alone.tooltip, /^Break check /, "the break line still shows");
}
