// Runs inside the extension host (see run.ts). What the status bar says about
// the last check of each file (carrick#5247): one notice per file, the active
// editor's shown, icons and numbers after the base text, and a click command.
//
// The compiler engine is off in this run (CARRICK_COMPILER_LINES=0), so each
// opened file gets the server's real "switched off" notice: enough to prove the
// per-file map and the switch on an active-editor change. The numbers, the
// suffix of each state and the route rows are read from `out/notice.js`, the
// module the extension renders from.

import * as assert from "node:assert";
import * as path from "node:path";
import * as vscode from "vscode";

type Notice = { file: string; state: string; line: string; breaks?: number; checked?: number; total?: number; routes?: Array<{ label: string; checked: boolean; why?: string; broken?: boolean }> };
type NoticeModule = {
  suffixOf(notice: Notice | undefined): string;
  routeRows(notice: Notice | undefined, sentence: string): Array<{ label: string; description?: string; detail?: string }>;
  remember(map: Map<string, Notice>, notice: Notice): void;
  noticeFor(map: Map<string, Notice>, relative: string): Notice | undefined;
  MAX_NOTICE_FILES: number;
};
type ExtensionApi = { status(): { text: string; tooltip: string; command: string; error: boolean } | null };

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

function pure(): void {
  // eslint-disable-next-line @typescript-eslint/no-require-imports
  const notice = require(path.join(__dirname, "..", "notice.js")) as NoticeModule;
  const at = (fields: Partial<Notice>): Notice => ({ file: "a.ts", state: "ready", line: "x", breaks: 0, ...fields });
  // The suffix of each state: icons and numbers only.
  assert.equal(notice.suffixOf(at({ breaks: 2, checked: 1, total: 3 })), " $(error) 2");
  assert.equal(notice.suffixOf(at({ checked: 1, total: 3 })), " $(circle-slash) 1/3");
  assert.equal(notice.suffixOf(at({ checked: 3, total: 3 })), " $(check) 3/3");
  assert.equal(notice.suffixOf(at({ state: "cold" })), " $(sync~spin)");
  assert.equal(notice.suffixOf(at({ state: "off" })), " $(warning)");
  assert.equal(notice.suffixOf(at({ state: "capped" })), " $(warning)");
  assert.equal(notice.suffixOf(at({ total: 0, checked: 0 })), "", "total 0 adds nothing");
  assert.equal(notice.suffixOf(at({})), "", "total absent adds nothing");
  assert.equal(notice.suffixOf(undefined), "", "a file with no notice shows the base text only");
  // Wire compatibility: a notice from a server that sends none of the new fields renders as before.
  assert.equal(notice.suffixOf({ file: "a.ts", state: "off", line: "x" }), "");
  assert.equal(notice.suffixOf({ file: "a.ts", state: "ready", line: "x" }), "");
  // The click lists routes with reasons; with none it lists the sentence.
  const rows = notice.routeRows(at({ routes: [{ label: "GET /a", checked: true }, { label: "GET /b", checked: false, why: "with no stored send position" }] }), "tip");
  assert.deepEqual(rows, [{ label: "$(check) GET /a" }, { label: "$(circle-slash) GET /b", detail: "with no stored send position" }]);
  // A broken route has its own mark; the server sends it first (carrick#5293).
  const broke = notice.routeRows(at({ routes: [{ label: "GET /b", checked: true, broken: true, why: "without mode" }, { label: "GET /a", checked: true }] }), "tip");
  assert.deepEqual(broke, [{ label: "$(error) GET /b", detail: "without mode" }, { label: "$(check) GET /a" }]);
  // A route listed twice with the same label and reason is one row with a count.
  const twice = notice.routeRows(at({ routes: [{ label: "GET /a", checked: false, why: "r" }, { label: "GET /a", checked: false, why: "r" }, { label: "GET /a", checked: false, why: "other" }] }), "tip");
  assert.deepEqual(twice, [{ label: "$(circle-slash) GET /a", description: "2 places", detail: "r" }, { label: "$(circle-slash) GET /a", detail: "other" }]);
  assert.deepEqual(notice.routeRows(at({}), "the sentence"), [{ label: "the sentence" }]);
  // At most 64 files are kept, the oldest going first.
  const map = new Map<string, Notice>();
  for (let n = 0; n < notice.MAX_NOTICE_FILES + 5; n += 1) notice.remember(map, at({ file: `f${n}.ts` }));
  assert.equal(map.size, notice.MAX_NOTICE_FILES);
  assert.equal(notice.noticeFor(map, "f0.ts"), undefined);
  assert.ok(notice.noticeFor(map, `f${notice.MAX_NOTICE_FILES + 4}.ts`));
}

export async function run(): Promise<void> {
  pure();

  const file = process.env.CARRICK_EDITOR_TEST_FILE;
  assert.ok(file, "CARRICK_EDITOR_TEST_FILE is not set");
  const root = path.resolve(file, "..", "..", "..", "..");
  const other = path.join(root, "order-service", "src", "clients", "users.ts");

  const extension = vscode.extensions.getExtension<ExtensionApi>("carrick-tools.carrick");
  assert.ok(extension, "the extension is not loaded");
  const first = await vscode.workspace.openTextDocument(vscode.Uri.file(file));
  await vscode.window.showTextDocument(first);
  const api = await extension.activate();

  // The click command exists, and the item runs it.
  assert.ok((await vscode.commands.getCommands(true)).includes("carrick.showLastCheck"));

  // 1. The first file's own notice (the engine is switched off here): a warning icon, and the file named in the tooltip.
  const one = await until("the first file's notice", () => {
    const now = api.status();
    return now && now.tooltip.includes("user-service/src/routes/users.ts") ? now : undefined;
  });
  assert.match(one.text, / \$\(warning\)$/);
  assert.equal(one.command, "carrick.showLastCheck");

  // 2. A second file has its own notice, and showing it switches the item to that file's.
  const second = await vscode.workspace.openTextDocument(vscode.Uri.file(other));
  await vscode.window.showTextDocument(second);
  const two = await until("the second file's notice", () => {
    const now = api.status();
    return now && now.tooltip.includes("order-service/src/clients/users.ts") ? now : undefined;
  });
  assert.doesNotMatch(two.tooltip, /user-service\/src\/routes\/users\.ts/, "the first file's sentence is not shown for the second");

  // 3. Back to the first: its notice again, with no new check.
  await vscode.window.showTextDocument(first);
  const back = await until("the first file's notice again", () => {
    const now = api.status();
    return now && now.tooltip.includes("user-service/src/routes/users.ts") && !now.tooltip.includes("order-service/src/clients/users.ts") ? now : undefined;
  });
  assert.ok(back);

  // 4. A file nothing has been said about shows the base text only.
  const blank = await vscode.workspace.openTextDocument({ language: "typescript", content: "const a = 1;\n" });
  await vscode.window.showTextDocument(blank);
  const bare = await until("the base text alone", () => {
    const now = api.status();
    return now && !/ \$\(/.test(now.text) ? now : undefined;
  });
  assert.doesNotMatch(bare.tooltip, /Break check/);
}
