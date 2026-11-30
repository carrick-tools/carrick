// Runs inside the extension host (see run.ts). The surface fed by the
// check answer's `uses`: the callers lens and its switch. Fixture:
// lens/check-uses-cross-service.json. It has no diagnostics, so the wait is on
// the lens list. carrick#5226.

import * as assert from "node:assert";
import * as vscode from "vscode";

const CALLERS = "carrick.showCounterparts";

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

async function allLenses(uri: vscode.Uri): Promise<vscode.CodeLens[]> {
  const all = await vscode.commands.executeCommand<vscode.CodeLens[]>("vscode.executeCodeLensProvider", uri);
  return all ?? [];
}

const callers = (lenses: vscode.CodeLens[]) => lenses.filter((l) => l.command?.command === CALLERS);

/** Waits on the lens list; a timeout names the lenses it last saw. */
async function waitFor(uri: vscode.Uri, what: string, want: (l: vscode.CodeLens[]) => boolean): Promise<vscode.CodeLens[]> {
  let seen: vscode.CodeLens[] = [];
  try {
    return await until(what, async () => {
      seen = await allLenses(uri);
      return want(seen) ? seen : undefined;
    });
  } catch (error) {
    const list = JSON.stringify(seen.map((l) => [l.range.start.line, l.command?.title]));
    throw new Error(`${(error as Error).message}; last lens list: ${list}`);
  }
}

export async function run(): Promise<void> {
  const file = process.env.CARRICK_EDITOR_TEST_FILE;
  assert.ok(file, "CARRICK_EDITOR_TEST_FILE is not set");
  const uri = vscode.Uri.file(file);
  await vscode.window.showTextDocument(await vscode.workspace.openTextDocument(uri));
  const settings = vscode.workspace.getConfiguration("carrick");
  const set = (key: string, value: boolean) => settings.update(key, value, vscode.ConfigurationTarget.Workspace);

  // 1. A callers lens with its title on the fixture's line.
  const first = await waitFor(uri, "the callers lens", (l) => callers(l).length > 0);
  const onLine = callers(first).find((l) => l.range.start.line === 11);
  assert.ok(onLine, `no callers lens on line 12: ${JSON.stringify(callers(first).map((l) => l.range.start.line))}`);
  assert.match(onLine.command?.title ?? "", /^2 callers in 2 other services$/);

  // 2. carrick.callersLens off removes the callers lens.
  await set("callersLens", false);
  await waitFor(uri, "the callers lens to go", (l) => callers(l).length === 0);
  await set("callersLens", true);
  await waitFor(uri, "the callers lens to come back", (l) => callers(l).length > 0);
}
