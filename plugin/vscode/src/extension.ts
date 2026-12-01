// The VS Code wrapper: a LanguageClient on `carrick lsp --stdio`, and one
// status bar item.
//
// Nearly everything the user sees is a diagnostic in the Problems panel, which
// is what an editor-hosted agent (Copilot agent mode, Cursor, Windsurf, Cline,
// Roo) reads after its own edits. An editor accepts any number of diagnostic
// providers per file, so this one sits beside TypeScript's rather than
// replacing it.
//
// The exception is the boundary, and it is the reason this file has any UI at
// all (carrick#879). The boundary says what the scan could not classify, so an
// empty Problems panel has an explanation; but it is one sentence about a
// service, not a finding about a file, and as a row on every TypeScript file a
// person opens it is the thing they would mute. So this extension tells the
// server it has somewhere else to put it (`boundarySurface`), and puts it
// there: a status bar item whose tooltip is the boundary. The server keeps
// stating the boundary in the agent's own channel either way.
//
// The other surface is the code lens (carrick#880), on the rows the index holds
// a counterpart or a mismatch for and on no others. Clicking one lists the
// other side and opens it, which is the one jump nothing else in the editor can
// make. The lens carries the boundary in its arguments rather than in a
// tooltip, because `vscode-languageclient` copies a command's title, name and
// arguments and drops the rest.
//
// Beyond those two the extension holds no code of its own: the server, the hook
// and the scanner are all the `carrick` npm package (carrick#710). That is the
// whole reason the extension has no version of the server to fall out of date
// with.

import * as vscode from "vscode";
import {
  LanguageClient,
  TransportKind,
  type LanguageClientOptions,
  type ServerOptions,
} from "vscode-languageclient/node";
import { forget, noticeFor, remember, routeRows, suffixOf, type FileNotice } from "./notice";
import { messageFor, similarRows, WORDS, type SimilarAnswer } from "./similar";

let client: LanguageClient | undefined;
let status: vscode.StatusBarItem | undefined;

/** One service's boundary: what `carrick/boundary` carries after a check. */
type BoundaryEntry = {
  service: string | null;
  indexCommit: string | null;
  lines: string[];
  /**
   * What the compiler engine checked at the last save of a file of this
   * service (carrick#878): the server's own sentence. Absent from an older
   * server and from a check's notification, which keeps the last one.
   */
  breakOnSave?: FileNotice;
};

/** The workspace's services at start-up (`carrick/workspace`): no lines yet. */
type WorkspaceNotice = { services: Array<{ service: string | null; indexCommit: string | null }> };

/** Most services named in the tooltip; the rest are counted. */
const TOOLTIP_SERVICES = 20;

/** The workspace's services by name, and the one a check last spoke about. */
const known = new Map<string, BoundaryEntry>();
let lastChecked: string | undefined;

function nameOf(entry: BoundaryEntry): string {
  return entry.service ?? "this workspace";
}

function short(commit: string | null): string {
  return commit ? commit.slice(0, 7) : "";
}

/** A check spoke about one service: its entry is replaced, and it is the last checked. */
function takeCheck(entry: BoundaryEntry): void {
  const name = nameOf(entry);
  known.set(name, { ...entry, lines: entry.lines ?? [] });
  if (entry.breakOnSave) takeNotice(entry.breakOnSave);
  lastChecked = name;
}

/**
 * What the compiler engine checked at the last save or open of each file
 * (carrick#878, #5247), from a service's boundary notice or, for a file the
 * check names no service for, from `carrick/breakOnSave`: never a service
 * entry. The status bar shows the active editor's.
 */
const notices = new Map<string, FileNotice>();
/** The newest notice, shown while no text editor is active. */
let latest: FileNotice | undefined;

function takeNotice(notice: FileNotice): void {
  remember(notices, notice);
  latest = notice;
}

/** The notice of the file in the active editor. */
function activeNotice(): FileNotice | undefined {
  const document = vscode.window.activeTextEditor?.document;
  if (!document) return latest;
  return noticeFor(notices, vscode.workspace.asRelativePath(document.uri, false));
}

/**
 * The start-up list. It can land after a first check's notification, so a
 * service already held keeps its lines. An older server never sends it, and
 * the map then fills one check at a time.
 */
function takeWorkspace(notice: WorkspaceNotice): void {
  for (const one of notice.services ?? []) {
    const name = nameOf({ ...one, lines: [] });
    known.set(name, { ...one, lines: known.get(name)?.lines ?? [] });
  }
}

/**
 * The switches, read from settings, in the shape the server reads.
 *
 * `boundarySurface` is not a setting: it is this extension stating that it owns
 * a status bar, which is what moves the boundary off the Problems list.
 */
function surfaces(): Record<string, boolean> {
  const settings = vscode.workspace.getConfiguration("carrick");
  return {
    diagnostics: settings.get<boolean>("diagnostics") ?? true,
    definition: settings.get<boolean>("definition") ?? true,
    boundary: settings.get<boolean>("boundary") ?? true,
    codeLens: settings.get<boolean>("codeLens") ?? true,
    breakOnSave: settings.get<boolean>("breakOnSave") ?? true,
    callersLens: settings.get<boolean>("callersLens") ?? true,
    boundarySurface: true,
  };
}

/** One site on the other side of a row, as the lens command hands it over. */
type CounterpartSite = {
  role: string;
  service: string | null;
  /** Absolute, and already checked to exist; null when it is not on this disk. */
  path: string | null;
  line: number | null;
};

type CounterpartList = {
  operation: string;
  /** The clicked lens's title; absent from an older server. */
  title?: string;
  sites: CounterpartSite[];
  boundary: string[];
};

/**
 * What a lens does when it is clicked: list the other side, and open one.
 *
 * A site the server could not point at on this disk is shown and not opened:
 * saying "order-service, not on this machine" is the true answer, and a guessed
 * path would be a worse one. The placeholder is the lens's own title; the
 * boundary stays in the status bar tooltip.
 */
async function showCounterparts(list: CounterpartList): Promise<void> {
  const items = list.sites.map((site) => ({
    label: site.service ? `${site.role} in ${site.service}` : site.role,
    description: site.path
      ? `${vscode.workspace.asRelativePath(site.path, false)}${site.line ? `:${site.line}` : ""}`
      : "not on this machine",
    site,
  }));
  const picked = await vscode.window.showQuickPick(items, {
    title: list.operation,
    placeHolder: list.title ?? "The other side of this operation",
  });
  const site = picked?.site;
  if (!site?.path) return;
  const document = await vscode.workspace.openTextDocument(site.path);
  const line = Math.max(0, (site.line ?? 1) - 1);
  await vscode.window.showTextDocument(document, {
    selection: new vscode.Range(line, 0, line, 0),
  });
}

/**
 * `carrick.findSimilar` (carrick#5273): ask the server which existing
 * functions the new function under the cursor may already be, and list them.
 * It does nothing until run. A server that does not know the request answers
 * "method not handled", which reads as the older-server message.
 */
async function findSimilar(): Promise<void> {
  const editor = vscode.window.activeTextEditor;
  if (!editor || !client) return;
  let answer: SimilarAnswer;
  try {
    answer = await client.sendRequest<SimilarAnswer>("carrick/similar", {
      textDocument: { uri: editor.document.uri.toString() },
      position: { line: editor.selection.active.line, character: editor.selection.active.character },
    });
  } catch {
    // The server does not know the request: an older carrick package.
    await vscode.window.showInformationMessage(WORDS.olderServer);
    return;
  }
  const message = messageFor(answer);
  if (message !== null) {
    await vscode.window.showInformationMessage(message);
    return;
  }
  const items = similarRows(answer.similar, (absolute) => {
    const within = vscode.workspace.asRelativePath(absolute, false);
    return within === absolute ? null : within;
  });
  const picked = await vscode.window.showQuickPick(items, {
    title: answer.function?.name,
    placeHolder: WORDS.pickerPlaceholder,
    matchOnDescription: true,
    matchOnDetail: true,
  });
  // A candidate with no path on this disk is listed and not opened.
  if (!picked?.row.path) return;
  const document = await vscode.workspace.openTextDocument(picked.row.path);
  const line = Math.max(0, picked.row.line - 1);
  await vscode.window.showTextDocument(document, { selection: new vscode.Range(line, 0, line, 0) });
}

function boundaryWanted(): boolean {
  return vscode.workspace.getConfiguration("carrick").get<boolean>("boundary") ?? true;
}

function renderStatus(): void {
  if (!status) return;
  // The active file's break check, one line, as the server worded it (carrick#878).
  const notice = activeNotice();
  const saved = notice?.line;
  // The break line follows its own switch: with the boundary off it still shows, alone.
  const entries = boundaryWanted() ? [...known.values()] : [];
  if (entries.length === 0 && !saved) {
    status.hide();
    return;
  }
  let base: string;
  if (entries.length === 0) {
    base = "$(link) Carrick";
    status.tooltip = saved ?? "";
  } else if (entries.length === 1) {
    const only = entries[0]!;
    const commit = short(only.indexCommit);
    base = `$(link) ${nameOf(only)}${commit ? ` ${commit}` : ""}`;
    // The CLI's own sentences, as they arrived. Nothing is reworded here.
    status.tooltip = [...only.lines, ...(saved ? [saved] : [])].join("\n");
  } else {
    const commits = new Set(entries.map((entry) => entry.indexCommit));
    const shared = commits.size === 1 ? short(entries[0]!.indexCommit) : "";
    base = `$(link) ${entries.length} services${shared ? ` ${shared}` : ""}`;
    const own = [...(lastChecked ? (known.get(lastChecked)?.lines ?? []) : []), ...(saved ? [saved] : [])];
    const rows = entries.slice(0, TOOLTIP_SERVICES).map((entry) => {
      const commit = short(entry.indexCommit);
      return commit ? `${nameOf(entry)} ${commit}` : nameOf(entry);
    });
    if (entries.length > TOOLTIP_SERVICES) rows.push(`and ${entries.length - TOOLTIP_SERVICES} more`);
    status.tooltip = [...own, ...(own.length ? [""] : []), ...rows].join("\n");
  }
  // Icons and numbers only (carrick#5247); a break turns the item red.
  status.text = `${base}${suffixOf(notice)}`;
  status.backgroundColor = (notice?.breaks ?? 0) > 0 ? new vscode.ThemeColor("statusBarItem.errorBackground") : undefined;
  status.command = "carrick.showLastCheck";
  status.show();
}

/** A click on the status item: the active file's routes, each checked or not and why. */
async function showLastCheck(): Promise<void> {
  const notice = activeNotice();
  await vscode.window.showQuickPick(routeRows(notice, String(status?.tooltip ?? notice?.line ?? "")), {
    title: notice?.file ?? "Carrick",
  });
}

/** What the extension shows, for a test to read: null while the item is hidden. */
export type ExtensionApi = {
  status(): { text: string; tooltip: string; command: string; error: boolean } | null;
};

export function activate(context: vscode.ExtensionContext): ExtensionApi {
  const output = vscode.window.createOutputChannel("Carrick");
  context.subscriptions.push(output);

  status = vscode.window.createStatusBarItem(vscode.StatusBarAlignment.Right, 100);
  status.name = "Carrick";
  context.subscriptions.push(status);

  context.subscriptions.push(
    vscode.commands.registerCommand("carrick.showCounterparts", showCounterparts),
    vscode.commands.registerCommand("carrick.showLastCheck", showLastCheck),
    vscode.commands.registerCommand("carrick.findSimilar", findSimilar),
    // The file in the active editor changed: its own notice shows.
    vscode.window.onDidChangeActiveTextEditor(() => renderStatus()),
  );

  const settings = vscode.workspace.getConfiguration("carrick");
  const command = settings.get<string>("binary") || "carrick";
  const run = {
    command,
    args: ["lsp", "--stdio"],
    transport: TransportKind.stdio,
  };
  const serverOptions: ServerOptions = { run, debug: run };
  const clientOptions: LanguageClientOptions = {
    documentSelector: [
      { scheme: "file", language: "typescript" },
      { scheme: "file", language: "typescriptreact" },
    ],
    outputChannel: output,
    initializationOptions: surfaces(),
  };

  output.appendLine(
    `Starting ${command} lsp --stdio. If that command is not on PATH, install it with 'npm install -g carrick' or set carrick.binary to its full path.`,
  );
  client = new LanguageClient("carrick", "Carrick", serverOptions, clientOptions);
  context.subscriptions.push({ dispose: () => void client?.stop() });

  void client.start().then(() => {
    const listener = client?.onNotification("carrick/boundary", (entry: BoundaryEntry) => {
      takeCheck(entry);
      renderStatus();
    });
    if (listener) context.subscriptions.push(listener);
    const workspace = client?.onNotification("carrick/workspace", (notice: WorkspaceNotice) => {
      takeWorkspace(notice);
      renderStatus();
    });
    if (workspace) context.subscriptions.push(workspace);
    // A notice with no line clears: one file's when it names the file (its break is fixed and nothing is left to
    // say), every file's when it names none (the server sends that when `carrick.breakOnSave` is turned off).
    const saved = client?.onNotification("carrick/breakOnSave", (notice: FileNotice | { file?: string; line: null }) => {
      if (notice.line === null && typeof notice.file === "string") {
        forget(notices, notice.file);
        if (latest?.file === notice.file) latest = undefined;
      } else if (notice.line === null) {
        notices.clear();
        latest = undefined;
      } else takeNotice(notice as FileNotice);
      renderStatus();
    });
    if (saved) context.subscriptions.push(saved);
  });

  // A setting changed is forwarded straight through, so a surface turned off
  // loses its rows on the next publish rather than at the next window reload.
  context.subscriptions.push(
    vscode.workspace.onDidChangeConfiguration((event) => {
      if (!event.affectsConfiguration("carrick")) return;
      renderStatus();
      void client?.sendNotification("workspace/didChangeConfiguration", {
        settings: { carrick: surfaces() },
      });
    }),
  );

  return {
    status: () =>
      status && ((known.size > 0 && boundaryWanted()) || activeNotice() !== undefined)
        ? {
            text: status.text,
            tooltip: String(status.tooltip ?? ""),
            command: typeof status.command === "string" ? status.command : String(status.command?.command ?? ""),
            error: status.backgroundColor !== undefined,
          }
        : null,
  };
}

export function deactivate(): Thenable<void> | undefined {
  return client?.stop();
}
