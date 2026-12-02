// Runs inside the extension host (see run.ts): plays the scenes of scenes.ts
// against the opened workspace and asks the driver to capture each shot.
//
// The driver (outside the host) takes the screenshots through the DevTools
// protocol. This side writes `req.<name>`, waits for `done.<name>`, and
// appends one line per scene to `results.jsonl`.
//
// Waits poll for a state with a timeout; the only fixed sleeps are the short
// settle before a capture, so the picture holds what was just drawn.

import * as fs from "node:fs";
import * as path from "node:path";
import * as vscode from "vscode";
import { SCENES, type Scene } from "./scenes.ts";

type ExtensionApi = { status(): { text: string; tooltip: string; command: string; error: boolean } | null };

const dir = process.env.CARRICK_SHOTS_DIR ?? "";
const root = process.env.CARRICK_SHOTS_ROOT ?? "";
const wanted = (process.env.CARRICK_SHOTS_IDS ?? "").split(",").filter((id) => id.length > 0);
const all: Scene[] = [...SCENES, ...(JSON.parse(process.env.CARRICK_SHOTS_SCENES_JSON ?? "[]") as Scene[])];
const sleep = (ms: number): Promise<void> => new Promise((resolve) => setTimeout(resolve, ms));
const log = (message: string): void => fs.appendFileSync(path.join(dir, "suite.log"), `${new Date().toISOString()} ${message}\n`);

/** Polls until `read` is truthy or the timeout; null on a timeout, never a throw. */
async function until<T>(what: string, read: () => Promise<T | undefined | false> | T | undefined | false, ms = 60_000, step = 50): Promise<T | null> {
  const end = Date.now() + ms;
  for (;;) {
    const value = await read();
    if (value) return value;
    if (Date.now() > end) {
      log(`timed out waiting for ${what}`);
      return null;
    }
    await sleep(step);
  }
}

async function shoot(name: string, keepToasts = false): Promise<void> {
  // Let the last paint land, and drop toasts the scene did not ask for.
  if (!keepToasts) await vscode.commands.executeCommand("notifications.clearAll");
  await sleep(900);
  fs.writeFileSync(path.join(dir, `req.${name}`), "");
  await until(`the driver to capture ${name}`, () => fs.existsSync(path.join(dir, `done.${name}`)), 60_000, 100);
}

const isCarrick = (d: vscode.Diagnostic): boolean => String(d.source ?? "").toLowerCase().includes("carrick") || String(typeof d.code === "object" ? d.code?.value : d.code) === "break";

/** Every Carrick row in the workspace, as `file:line:code`, sorted. */
function rows(): string[] {
  return vscode.languages
    .getDiagnostics()
    .flatMap(([uri, list]) => list.filter(isCarrick).map((d) => `${path.relative(root, uri.fsPath)}:${d.range.start.line + 1}:${typeof d.code === "object" ? d.code?.value : (d.code ?? "")}`))
    .sort();
}

const abs = (rel: string): string => path.join(root, rel);

async function show(rel: string, column?: vscode.ViewColumn, preserveFocus = false): Promise<vscode.TextEditor> {
  const doc = await vscode.workspace.openTextDocument(vscode.Uri.file(abs(rel)));
  return vscode.window.showTextDocument(doc, { preview: false, viewColumn: column, preserveFocus });
}

function replaceOnce(doc: vscode.TextDocument, from: string, to: string): Thenable<boolean> {
  const text = doc.getText();
  const at = text.indexOf(from);
  if (at < 0 || text.indexOf(from, at + 1) >= 0) throw new Error(`the edit text must occur once in ${doc.fileName}: ${JSON.stringify(from.slice(0, 40))}`);
  const edit = new vscode.WorkspaceEdit();
  edit.replace(doc.uri, new vscode.Range(doc.positionAt(at), doc.positionAt(at + from.length)), to);
  return vscode.workspace.applyEdit(edit);
}

type Result = { id: string; status: string; ms: number | null; msClear: number | null; rows: string[]; note: string; shots: string[] };

/** Replaces the whole text of a document in the buffer (not saved). */
async function setText(doc: vscode.TextDocument, text: string): Promise<void> {
  const edit = new vscode.WorkspaceEdit();
  edit.replace(doc.uri, new vscode.Range(doc.positionAt(0), doc.positionAt(doc.getText().length)), text);
  await vscode.workspace.applyEdit(edit);
}

/**
 * The engine starts on the first edit that is saved, answers cold until it is ready, and the status item counts the
 * file's routes after that. A comment appended and saved is that first edit; it is taken out again before the scene.
 */
async function waitReady(api: ExtensionApi): Promise<boolean> {
  const ready = /\$\((check|circle-slash|error)\)/;
  const doc = vscode.window.activeTextEditor?.document;
  if (doc === undefined) return false;
  const original = doc.getText();
  const end = Date.now() + 240_000;
  let found = ready.test(api.status()?.text ?? "");
  for (let round = 0; !found && Date.now() < end; round += 1) {
    await setText(doc, `${original}\n// shots ${round}\n`);
    await doc.save();
    found = (await until("the engine to be ready", () => ready.test(api.status()?.text ?? ""), 10_000, 250)) !== null;
    log(`ready round ${round}: ${JSON.stringify(api.status())}`);
  }
  if (doc.getText() !== original) {
    await setText(doc, original);
    await doc.save();
    await until("the status item to settle", () => !/\$\(error\)/.test(api.status()?.text ?? ""), 20_000, 250);
  }
  return found;
}

async function settleBaseline(): Promise<string[]> {
  await sleep(1500);
  return rows();
}

const same = (a: string[], b: string[]): boolean => a.length === b.length && a.every((row, i) => row === b[i]);

/** Edit, save, wait for a row that was not in the baseline. Returns the ms and the new rows. */
async function breakAndWait(scene: Scene, baseline: string[]): Promise<{ ms: number | null; fresh: string[]; editor: vscode.TextEditor }> {
  const edit = scene.edit!;
  const editor = await show(edit.file, vscode.ViewColumn.One);
  await replaceOnce(editor.document, edit.from, edit.to);
  const started = Date.now();
  await editor.document.save();
  const found = await until(`a new row after the save in ${scene.id}`, () => {
    const fresh = rows().filter((row) => !baseline.includes(row));
    return fresh.length > 0 ? fresh : false;
  });
  return { ms: found === null ? null : Date.now() - started, fresh: found ?? [], editor };
}

async function undoAndSave(scene: Scene, baseline: string[], editor: vscode.TextEditor): Promise<number | null> {
  await show(scene.edit!.file, vscode.ViewColumn.One);
  await vscode.commands.executeCommand("undo");
  const started = Date.now();
  await editor.document.save();
  const cleared = await until(`rows back to the baseline in ${scene.id}`, () => same(rows(), baseline), 60_000, 50);
  return cleared === null ? null : Date.now() - started;
}

async function runBreak(scene: Scene, api: ExtensionApi): Promise<Result> {
  const result: Result = { id: scene.id, status: "ok", ms: null, msClear: null, rows: [], note: "", shots: [] };
  await show(scene.open!, vscode.ViewColumn.One);
  if (!(await waitReady(api))) result.note = "the engine was not ready in 180 s; ";
  const baseline = await settleBaseline();
  const { ms, fresh, editor } = await breakAndWait(scene, baseline);
  result.ms = ms;
  result.rows = fresh;
  if (ms === null) result.status = "no-row";
  // Put the row's file in view, with the hover on the row; side files beside it.
  const rowFile = scene.rowsIn ?? scene.edit!.file;
  const first = vscode.languages.getDiagnostics(vscode.Uri.file(abs(rowFile))).filter(isCarrick)[0];
  if (scene.alongside !== undefined) {
    let column = vscode.ViewColumn.Two;
    for (const rel of scene.alongside) {
      const side = await show(rel, column, true);
      const own = vscode.languages.getDiagnostics(side.document.uri).filter(isCarrick)[0];
      if (own) side.revealRange(own.range, vscode.TextEditorRevealType.InCenter);
      column = (column + 1) as vscode.ViewColumn;
    }
  }
  // Opens the Problems panel (never toggles it shut), then puts the cursor back in the editor for the hover.
  await vscode.commands.executeCommand("workbench.panel.markers.view.focus");
  await vscode.commands.executeCommand("workbench.action.focusActiveEditorGroup");
  const target = scene.alongside !== undefined ? await show(rowFile, vscode.ViewColumn.Two) : editor;
  if (first) {
    target.selection = new vscode.Selection(first.range.start, first.range.start);
    target.revealRange(first.range, vscode.TextEditorRevealType.InCenter);
    await vscode.commands.executeCommand("editor.action.showHover");
    await sleep(1800);
  }
  await shoot(scene.id);
  result.shots.push(scene.id);
  await vscode.commands.executeCommand("editor.action.hideHover").then(undefined, () => undefined);
  result.msClear = await undoAndSave(scene, baseline, editor);
  if (result.msClear === null) result.status = result.status === "ok" ? "no-clear" : result.status;
  await shoot(`${scene.id}-undo`);
  result.shots.push(`${scene.id}-undo`);
  return result;
}

async function runLastCheck(scene: Scene, api: ExtensionApi): Promise<Result> {
  const result: Result = { id: scene.id, status: "ok", ms: null, msClear: null, rows: [], note: "", shots: [] };
  const editor = await show(scene.open!, vscode.ViewColumn.One);
  if (!(await waitReady(api))) result.note = "the engine was not ready in 180 s; ";
  const baseline = await settleBaseline();
  let fresh: { ms: number | null; fresh: string[]; editor: vscode.TextEditor } | null = null;
  if (scene.edit !== undefined) {
    fresh = await breakAndWait(scene, baseline);
    result.ms = fresh.ms;
    result.rows = fresh.fresh;
    if (fresh.ms === null) result.status = "no-row";
    await sleep(1200);
  }
  void vscode.commands.executeCommand("carrick.showLastCheck");
  await sleep(1500);
  result.note += `status: ${api.status()?.text ?? "hidden"}`;
  await shoot(scene.id);
  result.shots.push(scene.id);
  await vscode.commands.executeCommand("workbench.action.closeQuickOpen");
  if (scene.edit !== undefined) result.msClear = await undoAndSave(scene, baseline, fresh!.editor);
  void editor;
  return result;
}

async function runStatusBar(scene: Scene, api: ExtensionApi): Promise<Result> {
  const result: Result = { id: scene.id, status: "ok", ms: null, msClear: null, rows: [], note: "", shots: [] };
  await show(scene.open!, vscode.ViewColumn.One);
  if (!(await waitReady(api))) result.status = "not-ready";
  await sleep(1500);
  const now = api.status();
  result.note = `status: ${now?.text ?? "hidden"}`;
  await shoot(scene.id);
  result.shots.push(scene.id);
  return result;
}

const CALLERS = "carrick.showCounterparts";

async function runCallers(scene: Scene): Promise<Result> {
  const result: Result = { id: scene.id, status: "ok", ms: null, msClear: null, rows: [], note: "", shots: [] };
  const editor = await show(scene.open!, vscode.ViewColumn.One);
  const lens = await until("the callers lens", async () => {
    const all = (await vscode.commands.executeCommand<vscode.CodeLens[]>("vscode.executeCodeLensProvider", editor.document.uri)) ?? [];
    return all.find((one) => one.command?.command === CALLERS) ?? false;
  });
  if (lens === null) return { ...result, status: "no-lens" };
  editor.revealRange(lens.range, vscode.TextEditorRevealType.InCenter);
  result.note = `lens: ${lens.command?.title ?? ""}`;
  await shoot(scene.id);
  result.shots.push(scene.id);
  void vscode.commands.executeCommand(lens.command!.command, ...(lens.command!.arguments ?? []));
  await sleep(1500);
  await shoot(`${scene.id}-list`);
  result.shots.push(`${scene.id}-list`);
  await vscode.commands.executeCommand("workbench.action.closeQuickOpen");
  return result;
}

async function runSimilar(scene: Scene): Promise<Result> {
  const result: Result = { id: scene.id, status: "ok", ms: null, msClear: null, rows: [], note: "", shots: [] };
  const editor = await show(scene.open!, vscode.ViewColumn.One);
  // The server has the file once a check of it has been published.
  await until("the server to see the file", () => vscode.languages.getDiagnostics(editor.document.uri).length > 0 || false);
  if (scene.dirty) {
    const edit = new vscode.WorkspaceEdit();
    edit.insert(editor.document.uri, new vscode.Position(0, 0), "// unsaved\n");
    await vscode.workspace.applyEdit(edit);
  }
  const line = scene.cursorLine! + (scene.dirty ? 1 : 0);
  editor.selection = new vscode.Selection(line, 2, line, 2);
  editor.revealRange(new vscode.Range(line, 0, line, 0), vscode.TextEditorRevealType.InCenter);
  await vscode.commands.executeCommand("notifications.clearAll");
  void vscode.commands.executeCommand("carrick.findSimilar");
  await sleep(3500);
  await shoot(scene.id, true);
  result.shots.push(scene.id);
  await vscode.commands.executeCommand("workbench.action.closeQuickOpen");
  await vscode.commands.executeCommand("notifications.clearAll");
  if (scene.dirty) await vscode.commands.executeCommand("workbench.action.files.revert");
  return result;
}

export async function run(): Promise<void> {
  const extension = vscode.extensions.getExtension<ExtensionApi>("carrick-tools.carrick");
  if (!extension) throw new Error("the extension is not loaded");
  const results: Result[] = [];
  try {
    const first = all.find((scene) => wanted.includes(scene.id));
    if (first?.open !== undefined) await show(first.open, vscode.ViewColumn.One);
    const api = await extension.activate();
    await vscode.commands.executeCommand("workbench.action.closeSidebar");
    await vscode.commands.executeCommand("workbench.action.closeAuxiliaryBar").then(undefined, () => undefined);
    for (const scene of all.filter((one) => wanted.includes(one.id))) {
      let result: Result;
      try {
        await vscode.commands.executeCommand("notifications.clearAll");
        await vscode.commands.executeCommand("workbench.action.closeAllEditors");
        if (scene.kind === "break") result = await runBreak(scene, api);
        else if (scene.kind === "last-check") result = await runLastCheck(scene, api);
        else if (scene.kind === "status-bar") result = await runStatusBar(scene, api);
        else if (scene.kind === "callers") result = await runCallers(scene);
        else if (scene.kind === "similar") result = await runSimilar(scene);
        else result = { id: scene.id, status: "skipped", ms: null, msClear: null, rows: [], note: "no run", shots: [] };
      } catch (error) {
        result = { id: scene.id, status: "error", ms: null, msClear: null, rows: [], note: String(error), shots: [] };
        log(`scene ${scene.id} failed: ${String(error)}`);
      }
      results.push(result);
      fs.appendFileSync(path.join(dir, "results.jsonl"), `${JSON.stringify(result)}\n`);
    }
  } finally {
    fs.writeFileSync(path.join(dir, "suite.finished"), "");
  }
}
