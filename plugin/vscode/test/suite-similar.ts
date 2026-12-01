// Runs inside the extension host (see run.ts). `carrick.findSimilar`
// (carrick#5273): contributed and registered, the picker's rows, and the
// command end to end over the real server with the fake binary answering the
// `--recheck --no-rescan` call with check-new-functions-similar.json
// (`slugify` on line 12 with two candidates, `titleCase` on line 31 with none).
//
// The picker cannot be clicked from here, so the window's `showQuickPick` and
// `showInformationMessage` are replaced for the length of the test and record
// what the command asked them to show. The row-building function is also
// tested directly, from `out/similar.js`, the module the command renders from.

import * as assert from "node:assert";
import * as path from "node:path";
import * as vscode from "vscode";

type Row = { name: string; repo: string; file: string; line: number; signature?: string; intent?: string; path?: string };
type Item = { label: string; description: string; detail?: string; row: Row };
type SimilarModule = {
  WORDS: Record<string, string>;
  messageFor(answer: { function: unknown; similar: Row[]; reason?: string }): string | null;
  similarRows(rows: Row[], inWorkspace: (absolute: string) => string | null): Item[];
};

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

function pure(): SimilarModule {
  // eslint-disable-next-line @typescript-eslint/no-require-imports
  const similar = require(path.join(__dirname, "..", "similar.js")) as SimilarModule;
  const rows: Row[] = [
    { name: "toSlug", repo: "user-service", file: "src/text/slug.ts", line: 4, signature: "(title: string) => string", intent: "Turns a title into a segment.", path: "/w/user-service/src/text/slug.ts" },
    { name: "urlSegment", repo: "other-repo", file: "src/segment.ts", line: 11 },
  ];
  const items = similar.similarRows(rows, (absolute) => (absolute.startsWith("/w/") ? absolute.slice(3) : null));
  assert.deepEqual(
    items.map(({ label, description, detail }) => ({ label, description, detail })),
    [
      { label: "toSlug(title: string) => string", description: "user-service/src/text/slug.ts:4", detail: "Turns a title into a segment." },
      { label: "urlSegment", description: "other-repo/src/segment.ts:11", detail: undefined },
    ],
  );
  // One message per case, and none when there are rows to show.
  const none = { function: null, similar: [] as Row[] };
  assert.equal(similar.messageFor({ ...none, reason: "not_new" }), similar.WORDS.alreadyIndexed);
  assert.equal(similar.messageFor({ ...none, reason: "none" }), similar.WORDS.noneFound);
  assert.equal(similar.messageFor({ ...none, reason: "unsaved" }), similar.WORDS.unsaved);
  assert.equal(similar.messageFor({ ...none, reason: "unavailable" }), similar.WORDS.olderServer);
  assert.equal(similar.messageFor({ function: { name: "f", line: 1 }, similar: rows }), null);
  return similar;
}

export async function run(): Promise<void> {
  const file = process.env.CARRICK_EDITOR_TEST_FILE;
  assert.ok(file, "CARRICK_EDITOR_TEST_FILE is not set");
  const words = pure().WORDS;

  // Contributed in package.json, titled as the words block says, and registered.
  const extension = vscode.extensions.all.find((one) => one.id.toLowerCase() === "carrick-tools.carrick");
  assert.ok(extension, "the Carrick extension is not loaded");
  const contributed = (extension.packageJSON.contributes.commands as Array<{ command: string; title: string; enablement?: string }>).find(
    (one) => one.command === "carrick.findSimilar",
  );
  assert.ok(contributed, "carrick.findSimilar is not contributed");
  assert.equal(contributed.title, words.commandTitle);
  assert.match(contributed.enablement ?? "", /typescript/);

  const uri = vscode.Uri.file(file);
  const editor = await vscode.window.showTextDocument(await vscode.workspace.openTextDocument(uri));
  // Registered on activation, which a TypeScript editor starts.
  await until("carrick.findSimilar to be registered", async () =>
    (await vscode.commands.getCommands(true)).includes("carrick.findSimilar") ? true : undefined,
  );
  // The server has the file open once a check of it has been published.
  await until("the server to see the file", () => (vscode.languages.getDiagnostics(uri).length > 0 ? true : undefined));

  const window = vscode.window as unknown as {
    showQuickPick: (items: Item[], options?: { placeHolder?: string }) => Promise<Item | undefined>;
    showInformationMessage: (message: string) => Promise<undefined>;
  };
  const original = { pick: window.showQuickPick, info: window.showInformationMessage };
  const shown: { items: Item[]; placeHolder?: string }[] = [];
  const messages: string[] = [];
  try {
    window.showQuickPick = async (items, options) => {
      shown.push({ items, placeHolder: options?.placeHolder });
      return items[0];
    };
    window.showInformationMessage = async (message) => {
      messages.push(message);
      return undefined;
    };

    // In `slugify` (line 12): two rows, the first opened at its line.
    editor.selection = new vscode.Selection(13, 2, 13, 2);
    await vscode.commands.executeCommand("carrick.findSimilar");
    assert.deepEqual(messages, []);
    assert.equal(shown.length, 1, "the picker was not shown");
    assert.equal(shown[0]!.placeHolder, words.pickerPlaceholder);
    assert.deepEqual(
      shown[0]!.items.map((item) => item.label),
      ["toSlug(title: string) => string", "urlSegment"],
    );
    assert.equal(shown[0]!.items[0]!.description, `user-service${path.sep}src${path.sep}text${path.sep}slug.ts:4`);
    assert.equal(shown[0]!.items[0]!.detail, "Turns a title into a lowercase, dash-joined URL segment.");
    await until("the picked candidate to open", () =>
      vscode.window.activeTextEditor?.document.uri.fsPath.endsWith(path.join("src", "text", "slug.ts")) ? true : undefined,
    );
    assert.equal(vscode.window.activeTextEditor?.selection.active.line, 3, "opened at the candidate's line (4, 0-based 3)");

    // Above every new function: the function is not new, one message and no picker.
    const back = await vscode.window.showTextDocument(await vscode.workspace.openTextDocument(uri));
    back.selection = new vscode.Selection(3, 0, 3, 0);
    await vscode.commands.executeCommand("carrick.findSimilar");
    assert.deepEqual(messages, [words.alreadyIndexed]);
    assert.equal(shown.length, 1, "no picker for a function that is not new");

    // In `titleCase` (line 31): new, no candidate.
    back.selection = new vscode.Selection(33, 0, 33, 0);
    await vscode.commands.executeCommand("carrick.findSimilar");
    assert.deepEqual(messages, [words.alreadyIndexed, words.noneFound]);
  } finally {
    window.showQuickPick = original.pick;
    window.showInformationMessage = original.info;
  }
}
