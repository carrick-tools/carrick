#!/usr/bin/env node
// The Carrick language server: stdio, client-agnostic, read-only.
//
// It answers one question for every file a client opens or changes: what does
// the workspace index say about the routes and calls in this file, and does
// anything on the other side of them disagree. The answer comes from
// `carrick check <file> --json`; nothing is computed here.
//
// Client differences it is built for (verified on the 2026-09-05 spike, and on
// Claude Code 2.1.265 on 2026-09-09; see plugin/SMOKE.md section 1):
//
// * Claude Code sends `didOpen` only, with the post-edit text, and delivers
//   diagnostics into the model one turn later. Editors send `didChange` too, so
//   both are handled and `didChange` is debounced.
// * Claude Code starts this server lazily, and only when the Edit or Write tool
//   touches a file whose extension the manifest claims. An edit the model makes
//   through Bash starts nothing, on either channel, because the PostToolUse
//   hook matches the same three tools. Editors open every file they show.
// * Claude Code runs one server per file extension: with another plugin's
//   server already claiming `.ts`, this one is not used for it. Editors accept
//   any number of diagnostic providers per file.
// * Claude Code drops `relatedInformation`; editors render it. Counterpart
//   sites go in both places (see diagnostics.ts).
//
// stdout is protocol only. Every log line goes to stderr.

import fs from "node:fs";
import path from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import { breakDiagnostics, breakNotice, editorAsk, type BreakNotice } from "./break-on-save.ts";
import { check, status } from "./cli.ts";
import { inSpellingOf } from "./fs-util.ts";
import { askHeld, ensureHeld, type AskAnswer } from "./held/client.ts";
import { resolveChannel, type ChannelChoice } from "./channel.ts";
import type { CheckResult } from "./contract.ts";
import { definitionsAt, positionOf } from "./definition.ts";
import { SEVERITY, toDiagnostics, type Diagnostic, type LineText } from "./diagnostics.ts";
import { toCodeLenses } from "./lens.ts";
import { answerWith, endLines, similarAt, type SimilarAnswer } from "./similar.ts";
import { createLogger } from "./log.ts";
import { Framer, frame, type LspMessage } from "./lsp-frame.ts";
import { resolveRoot, rootNote, type RootChoice } from "./root.ts";
import { boundaryFor } from "./render.ts";
import { DEFAULT_SURFACES, readSurfaces, type Surfaces } from "./surfaces.ts";

const NAME = "carrick";
const VERSION = "0.0.1";
/** Editors fire `didChange` on every keystroke; one check per pause is enough. */
const DEBOUNCE_MS = 400;
/** How many files' check answers are kept. Enough for the ones in front of you. */
const CACHE_FILES = 64;

const log = createLogger("carrick-lsp");

type Message = LspMessage;

function send(message: Record<string, unknown>): void {
  process.stdout.write(frame(message));
}

// ------------------------------------------------------------------ state

let root = process.cwd();
let rootChoice: RootChoice | null = null;
let channel: ChannelChoice = resolveChannel({ hooksInstalled: false });
let clientName = "an unnamed client";
/** Whether the client will re-request lenses when asked to (LSP 3.16). */
let clientRefreshesLenses = false;
/** One off switch per surface (carrick#879), as the client stated them. */
let surfaces: Surfaces = DEFAULT_SURFACES;

/**
 * What each check pass contributed, per pass, per file it landed rows in
 * (carrick#923).
 *
 * A check of one file publishes rows on that file AND on its counterparts, so
 * two open files on either side of one contract are two passes with an opinion
 * about the same URI, and neither is the whole answer: the producer's pass
 * knows every route in the producer, the consumer's pass knows only the one
 * route it calls. `publishDiagnostics` replaces per URI, so whichever pass ran
 * last used to erase the other's rows. What is published for a URI is the merge
 * of every pass that has an opinion about it, computed here, and a pass is
 * replaced whole when it re-runs.
 *
 * Uncapped on purpose. Evicting a pass would clear rows on a file that is still
 * open and still wrong, and an entry is a handful of diagnostics.
 */
const contributions = new Map<string, Map<string, Diagnostic[]>>();
/** The last diagnostics sent per URI, so an unchanged merge is not re-sent. */
const published = new Map<string, string>();
/** The text of every document the client has open, by absolute path. */
const openDocuments = new Map<string, string>();
const debounces = new Map<string, NodeJS.Timeout>();
/** Ids for the requests this server makes of the client. */
let nextServerId = 1;
/**
 * The last check answer per absolute file, so a pull surface answers from what
 * the push path already ran rather than running the CLI again. Dropped on every
 * edit, because the payload's line numbers are about the text that was checked.
 */
const lastCheck = new Map<string, CheckResult>();
/** One check at a time: a burst of edits must not interleave two runs. */
let queue: Promise<void> = Promise.resolve();
/**
 * The held compiler engine's breaks (carrick#878), per service, per file they
 * land in. Kept apart from `contributions` because they are not a check pass
 * of one file: the engine answers for its whole service.
 */
const engineRows = new Map<string, Map<string, Diagnostic[]>>();
/** Per saved file, the engine-rows key (the services the daemon answered for) its last answer filled. */
const engineOfFile = new Map<string, string>();
/** Engine asks, one at a time, apart from the check queue: a save's ask may wait seconds and a lens must not. */
let engineQueue: Promise<void> = Promise.resolve();

function enqueue(work: () => Promise<void>): Promise<void> {
  queue = queue.then(work).catch((error) => log("queue error", String(error)));
  return queue;
}

function relative(file: string): string {
  return path.isAbsolute(file) ? path.relative(root, file) : file;
}

function publish(uriPath: string, diagnostics: Diagnostic[]): void {
  send({
    method: "textDocument/publishDiagnostics",
    params: { uri: pathToFileURL(uriPath).toString(), diagnostics },
  });
}

/**
 * One row's identity within a file: what it says and the line it says it on.
 *
 * Used only to drop a row a second pass would repeat. A finding that is a
 * file's own is also mirrored onto that file by the counterpart's pass, at the
 * same line and under the same code, and the two sentences differ only in the
 * "producer in X of Y." the mirrored one leads with. The code and the line are
 * what a reader would call the same row.
 */
function rowKey(diagnostic: Diagnostic): string {
  return `${diagnostic.code ?? ""}|${diagnostic.range.start.line}`;
}

/**
 * Every pass's rows for one file, the file's own pass first.
 *
 * Own-pass rows go in unconditionally: two findings on one line are two rows
 * and only the passes DISAGREE about a file, never a pass with itself. Another
 * pass's mirrored row is added only when nothing already said the same thing
 * there, which is what stops the same finding rendering twice.
 */
function mergedFor(uriPath: string): Diagnostic[] {
  const rows: Diagnostic[] = [];
  const seen = new Set<string>();
  const own = contributions.get(uriPath)?.get(uriPath);
  if (own) {
    rows.push(...own);
    for (const row of own) seen.add(rowKey(row));
  }
  for (const [checked, byFile] of contributions) {
    if (checked === uriPath) continue;
    for (const row of byFile.get(uriPath) ?? []) {
      const key = rowKey(row);
      if (seen.has(key)) continue;
      seen.add(key);
      rows.push(row);
    }
  }
  return withEngineRows(uriPath, rows);
}

/**
 * The engine's breaks for a file, first, and the stored rows after them
 * (carrick#878, G6, G16). The engine judges a route's reply, so a stored
 * response type-mismatch on the same line gives way to its reply break (a request break leaves it); a stored
 * request-side or routing finding there is another fact and stays, as do the
 * boundary, a refusal and an overflow row. Two different breaks on one line
 * both show. With `carrick.diagnostics` off no engine row is shown (G14).
 */
function withEngineRows(uriPath: string, stored: Diagnostic[]): Diagnostic[] {
  if (!surfaces.diagnostics) return stored;
  const rows: Diagnostic[] = [];
  const seen = new Set<string>();
  for (const byFile of engineRows.values()) {
    for (const row of byFile.get(uriPath) ?? []) {
      const key = `${rowKey(row)}|${row.message}`;
      if (seen.has(key)) continue;
      seen.add(key);
      rows.push(row);
    }
  }
  // A cause row sits on the line that caused the break, not on a route: it hides no stored row (carrick#5246).
  // An engine row hides the stored row of its own side only (carrick#5284): a request break leaves the route's stored reply mismatch.
  const sided = (line: number, direction: string): string => `${line}\0${direction}`;
  // A route that moved since the index is stored at its index line (carrick#5292): the row says which.
  const at = (row: Diagnostic): number => (typeof row.data?.indexLine === "number" ? row.data.indexLine : row.range.start.line);
  const lines = new Set(rows.filter((row) => row.data?.cause !== true).map((row) => sided(at(row), row.data?.direction ?? "response")));
  const replaced = (row: Diagnostic): boolean => row.code === "type_mismatch" && row.data?.direction === "response" && lines.has(sided(row.range.start.line, "response"));
  return [...rows, ...stored.filter((row) => !replaced(row))];
}

/**
 * Replace one pass's rows and re-publish every file the change can reach.
 *
 * That is the files this pass touched now plus the ones it touched before: a
 * file it has dropped needs the merge without it, which is often empty and
 * clears the file. A URI whose merged set is what the client already has is not
 * sent again, so opening the second file of a pair is silent where its rows
 * agree with the first pass's.
 */
function republish(checkedAbs: string, byFile: Map<string, Diagnostic[]>): void {
  const touched = new Set<string>([
    ...(contributions.get(checkedAbs)?.keys() ?? []),
    ...byFile.keys(),
  ]);
  contributions.set(checkedAbs, byFile);
  sendMerged(touched);
}

/**
 * Replace the engine's rows for one service and re-publish every file they
 * reach, as `republish` does for a check pass. The engine answers for the whole
 * service (every file whose routes it holds), so its rows are kept per
 * service: a break fixed by saving another file of the service clears here.
 */
function republishEngine(service: string, byFile: Map<string, Diagnostic[]>): void {
  const touched = new Set<string>([...(engineRows.get(service)?.keys() ?? []), ...byFile.keys()]);
  if (byFile.size === 0) engineRows.delete(service);
  else engineRows.set(service, byFile);
  sendMerged(touched);
}

function sendMerged(touched: Iterable<string>): void {
  for (const file of touched) {
    const rows = mergedFor(file);
    const body = JSON.stringify(rows);
    if (published.get(file) === body) continue;
    published.set(file, body);
    publish(file, rows);
  }
}

/**
 * The text of one 1-based line, for the span a diagnostic underlines (#922).
 *
 * The open document first, because that is the text in front of the user and
 * an editor with unsaved changes has no other source for it, and the file on
 * disk second, because a finding is mirrored onto counterpart files nobody has
 * opened. A client that sends an empty `text` on `didOpen` has told us nothing,
 * so that reads as "not open" rather than as an empty file.
 *
 * Fresh per check: within one check the same file is read once, and between two
 * checks the text may have moved.
 */
function lineTextReader(): LineText {
  const cache = new Map<string, string[] | null>();
  return (file: string, line: number): string | null => {
    const key = path.resolve(file);
    if (!cache.has(key)) {
      let text = openDocuments.get(key);
      if (!text) {
        try {
          text = fs.readFileSync(key, "utf8");
        } catch {
          text = undefined;
        }
      }
      cache.set(key, text === undefined ? null : text.split(/\r?\n/));
    }
    const lines = cache.get(key);
    if (!lines) return null;
    return lines[line - 1] ?? null;
  };
}

/**
 * The check answer for a file: the cached one, or one run now and cached.
 *
 * Every surface reads the file's answer through here, so a hover, a jump and a
 * diagnostic on the same unchanged file cost one CLI call between them. A
 * `check` reads `.carrick/` and never scans, but it does spawn a process, and
 * an on-demand request is expected back in a fraction of a second.
 */
async function resultFor(absFile: string): Promise<CheckResult | null> {
  const key = path.resolve(absFile);
  const cached = lastCheck.get(key);
  if (cached) return cached;
  const outcome = await check(relative(absFile), { cwd: root, workspace: root });
  if (!outcome.result) {
    log("no answer for", relative(absFile), outcome.failure ?? "");
    return null;
  }
  // A "no" is never cached. `not_indexed` is the answer that changes under the
  // user's feet: they run `carrick index` in a terminal and the next request
  // has to ask again rather than repeat what was true before they did.
  if (outcome.result.error) return outcome.result;
  // An editor session opens files all day and this server runs as long as it
  // does, so the oldest entry goes when the cache is full. A Map iterates in
  // insertion order, which makes the first key the oldest.
  if (lastCheck.size >= CACHE_FILES) {
    const oldest = lastCheck.keys().next();
    if (!oldest.done) lastCheck.delete(oldest.value);
  }
  lastCheck.set(key, outcome.result);
  return outcome.result;
}

/**
 * Whether a file is one this workspace's index could speak for. A file outside
 * the root (the editor's own `lib.es5.d.ts`, followed from a symbol) or under
 * `node_modules` is nobody's code here, and the "not under any repo" advice
 * would land on it as a row in Problems (carrick#5243). Compared in the root's
 * own spelling, so a symlinked or differently-cased root still matches.
 */
function inWorkspaceCode(absFile: string): boolean {
  const within = path.relative(path.resolve(root), inSpellingOf(absFile, root));
  if (within === ".." || within.startsWith(`..${path.sep}`) || path.isAbsolute(within)) return false;
  return !within.split(path.sep).includes("node_modules");
}

async function checkAndPublish(absFile: string): Promise<void> {
  if (!inWorkspaceCode(absFile)) return;
  const relFile = relative(absFile);
  const started = Date.now();
  const result = await resultFor(absFile);
  if (!result) return;
  if (result.error) log("check", relFile, "->", result.error);
  // A refusal goes through the same publish path as an answer: it is one
  // Information row on line 1 saying why there is nothing, and it has to CLEAR
  // the moment a later check succeeds, which only the merge can do
  // (carrick#1009).
  const byFile = toDiagnostics(result, root, relFile, { surfaces, lineText: lineTextReader() });
  log(
    `check ${relFile} -> ${[...byFile.values()].reduce((n, list) => n + list.length, 0)} diagnostic(s) across ${byFile.size} file(s) in ${Date.now() - started}ms`,
  );

  // This pass's whole opinion, replacing the one it had before. What a file
  // ends up with is the merge of every pass that has an opinion about it, so a
  // check that returns nothing for a file clears only its own rows there.
  republish(path.resolve(absFile), byFile);
  publishBoundary(result);
}

/**
 * The boundary, for a client that has somewhere workspace-shaped to put it.
 *
 * carrick#879 moved it off the per-file Problems list for those clients, and
 * this is where it moved TO: one notification per check carrying the same lines
 * the diagnostic used to, which the VS Code extension keeps by service and
 * renders as one status bar item (carrick#911). Its shape does not change: the
 * extension and this package are installed separately, so an older extension
 * must keep reading it. A client that declared no such surface gets the
 * Information diagnostic instead and this notification as well, which costs it
 * nothing: an unknown notification is ignored by definition.
 */
function publishBoundary(result: CheckResult): void {
  if (!surfaces.boundary) return;
  const lines = boundaryFor(result);
  if (!lines.length) return;
  send({
    method: "carrick/boundary",
    params: {
      service: result.service ?? null,
      indexCommit: result.index_commit ?? null,
      lines,
    },
  });
}

/** Whether this server asks the held compiler engine at all: an editor's channel, with the switch on. */
function engineWanted(): boolean {
  // A folder with no index has no fact rows to check, so no daemon is started for it.
  return channel.channel === "lsp" && surfaces.breakOnSave && rootChoice?.markerFound === true;
}

/** How often, and how far apart, a save answered "starting" is asked again, so the status bar does not stay at "starting". */
const COLD_RETRIES = 6;
const COLD_RETRY_MS = 5_000;
/** How long after a ready answer the file's count is read again (the daemon's after-pass rewrites it). */
const RECOUNT_MS = 1_000;

/**
 * Ask the held compiler engine about an opened (`read`) or saved (`edit`) file
 * (carrick#878). A read only starts the engine for the file's service, so a
 * later save is judged as an edit against the text the engine started on; a
 * break already on disk when the engine starts is never armed. A save's answer
 * replaces the service's engine rows and the status bar's line.
 */
function askHeldEngine(absFile: string, kind: "read" | "edit", retries = COLD_RETRIES): void {
  if (!engineWanted()) return;
  engineQueue = engineQueue
    .then(async () => {
      if (!engineWanted()) return;
      const started = Date.now();
      // The file's check, queued first, has its answer cached by then: one CLI call between them.
      await queue;
      if (!engineWanted()) return;
      const result = await resultFor(absFile);
      if (!engineWanted()) return;
      const service = result?.service ?? null;
      // A guest ask: the daemon never lets it cost an agent its engine (G11), and a daemon of another build is
      // kept, never replaced (G12). The switch is read again after every wait (G13).
      const answer = await askHeld(root, [absFile], editorAsk(kind, started, process.env));
      if (!engineWanted()) return;
      const state: BreakNotice["state"] = answer.other_build ? "other_build" : answer.state;
      log(`engine ${relative(absFile)} (${kind}) -> ${state}, ${answer.lines.length} line(s) in ${Date.now() - started}ms`);
      // An open starts the engine and says where the file stands; it states no break rows (a save does).
      // An open keeps the count of the breaks its last save left in Problems, so reopening a file does not hide them.
      const mismatches = kind === "read" ? heldBreaks(path.resolve(absFile)) : takeEngineAnswer(path.resolve(absFile), answer);
      const told = { state, ...(answer.not_checked ? { not_checked: answer.not_checked } : {}) };
      const first = breakNotice(root, absFile, service, told, undefined, mismatches, kind, brokenRoutes(absFile));
      if (first !== null) publishBreakNotice(result, first);
      // Nothing to say now: a notice said earlier for this file (a break since fixed) is taken back, not left standing.
      else clearBreakNotice(absFile);
      // The count is read from the daemon's placed file, which it rewrites after the answer is sent: read it once
      // more a moment later, and say it again if it moved.
      if (state === "ready" && kind === "edit") {
        setTimeout(() => {
          if (!engineWanted()) return;
          const again = breakNotice(root, absFile, service, told, undefined, mismatches, kind, brokenRoutes(absFile));
          if (again !== null && again.line !== first?.line) publishBreakNotice(result, again);
        }, RECOUNT_MS);
      }
      if (answer.state === "cold" && retries > 0) setTimeout(() => askHeldEngine(absFile, kind, retries - 1), COLD_RETRY_MS);
    })
    .catch((error) => log("engine ask error", String(error)));
}

/**
 * A save's answer, into the engine rows (G15). Rows are kept per service the
 * daemon answered for. A `ready` or `none` answer replaces them; any other
 * answer (starting, timed out, capped, failed, no daemon) clears the rows of the
 * services it names and of the service this file's last answer came from, so
 * no row outlives an engine that is gone, and the notice says why. Returns how
 * many breaks this answer shows.
 */
/** The breaks the last save of `absFile` left in Problems: the rows of the services that answered it. */
function heldBreaks(absFile: string): number {
  return brokenRows(absFile).length;
}

/** The break rows of `heldBreaks`: a cause row is the same break shown where it was written, so it is left out. */
function brokenRows(absFile: string): Diagnostic[] {
  const key = engineOfFile.get(absFile);
  const rows = key === undefined ? undefined : engineRows.get(key);
  return rows === undefined ? [] : [...rows.values()].flat().filter((row) => row.data?.cause !== true);
}

/** The routes those rows sit on: what the last-check list marks (carrick#5293). */
function brokenRoutes(absFile: string): Set<string> {
  return new Set(brokenRows(path.resolve(absFile)).flatMap((row) => (row.data?.route === undefined ? [] : [row.data.route])));
}

/** Files a break notice was sent for and not taken back. */
const noticed = new Set<string>();

/** Takes back the notice of one file: `line: null` with the file named (without a file it clears every notice). */
function clearBreakNotice(absFile: string): void {
  const file = path.relative(root, absFile);
  if (!noticed.delete(file)) return;
  send({ method: "carrick/breakOnSave", params: { file, line: null } });
}

function takeEngineAnswer(absFile: string, answer: AskAnswer): number {
  const before = engineOfFile.get(absFile);
  if (answer.state === "ready" || answer.state === "none") {
    const key = [...(answer.answered ?? [])].sort().join(", ");
    if (before !== undefined && before !== key) republishEngine(before, new Map());
    if (key === "") {
      engineOfFile.delete(absFile);
      return 0;
    }
    const rows = surfaces.diagnostics ? breakDiagnostics(answer.lines, { root, lineText: lineTextReader() }) : new Map<string, Diagnostic[]>();
    engineOfFile.set(absFile, key);
    republishEngine(key, rows);
    // A break is counted once, on its route: its cause row is the same break shown where it was written.
    return [...rows.values()].reduce((n, list) => n + list.filter((row) => row.data?.cause !== true).length, 0);
  }
  const named = new Set((answer.not_checked ?? []).map((note) => note.service));
  for (const key of [...engineRows.keys()]) {
    if (key === before || key.split(", ").some((one) => named.has(one))) republishEngine(key, new Map());
  }
  engineOfFile.delete(absFile);
  return 0;
}

/**
 * The status bar's line for the last save, in the per-check `carrick/boundary`
 * notification as an added field (carrick#878, G7): the extension and this
 * package are installed separately, so the existing fields are sent as a
 * check would send them and an older extension ignores the new one.
 */
function publishBreakNotice(result: CheckResult | null, notice: BreakNotice): void {
  noticed.add(notice.file);
  // The break line follows its own switch (`engineWanted` reads `breakOnSave`), not the boundary's: with the
  // boundary off it goes on the notification of its own.
  // A check that names no service: the extension files a boundary notice by
  // service, and one with none would show as a service of its own, so this
  // notice goes on a notification of its own. Silence never reads as checked.
  if (!surfaces.boundary || !result?.service || result.error) {
    send({ method: "carrick/breakOnSave", params: notice });
    return;
  }
  send({
    method: "carrick/boundary",
    params: {
      service: result.service,
      indexCommit: result.index_commit ?? null,
      lines: boundaryFor(result),
      breakOnSave: notice,
    },
  });
}

/** A switch turned off: the engine's rows go at once (G14). */
function dropEngineRows(): void {
  for (const service of [...engineRows.keys()]) republishEngine(service, new Map());
  engineOfFile.clear();
}

/**
 * Every service the workspace index holds, at `initialized`, for a client that
 * owns a boundary surface: the status bar names the workspace from the first
 * moment and not the last file's service (carrick#911). Asked of
 * `carrick status --json`, the command that answers for a workspace, and sent
 * once as `carrick/workspace`: a notification of its own, so an extension that
 * predates it ignores it and keeps reading the per-check one unchanged. It
 * carries no lines: a service's boundary sentences arrive with its first
 * check. A status call that fails or
 * is refused sends nothing, and the per-check notifications are then all there
 * is, as before.
 */
async function publishWorkspaceBoundary(): Promise<void> {
  if (channel.channel !== "lsp" || !surfaces.boundary || !surfaces.boundarySurface) return;
  const started = Date.now();
  const outcome = await status({ cwd: root, workspace: root });
  const result = outcome.result;
  if (!result || result.error || !result.services.length) {
    log("no workspace status for the boundary", outcome.failure ?? result?.error ?? "no services");
    return;
  }
  log(`workspace status ${result.services.length} service(s) in ${Date.now() - started}ms`);
  send({
    method: "carrick/workspace",
    params: {
      services: result.services.map((one) => ({
        service: one.service,
        indexCommit: one.index_commit,
      })),
    },
  });
}

function scheduleCheck(absFile: string, debounceMs: number): void {
  const existing = debounces.get(absFile);
  if (existing) clearTimeout(existing);
  if (debounceMs === 0) {
    void enqueue(() => checkAndPublish(absFile));
    return;
  }
  debounces.set(
    absFile,
    setTimeout(() => {
      debounces.delete(absFile);
      void enqueue(() => checkAndPublish(absFile));
    }, debounceMs),
  );
}

/** How long the on-demand re-check may run: it is a person's request, not an edit, and answers in about a third of a second. */
const SIMILAR_LIMIT_MS = 3000;

/** Whether the client's open text of a file is not what is on disk, which is all the lookup reads. */
function unsavedText(absFile: string): boolean {
  const open = openDocuments.get(path.resolve(absFile));
  // An empty text on didOpen tells us nothing (see lineTextReader), so it reads as not open.
  if (!open) return false;
  try {
    return fs.readFileSync(absFile, "utf8") !== open;
  } catch {
    return true;
  }
}

/**
 * `carrick/similar` (carrick#5273): the existing functions the new function at
 * the cursor may already be. The edit hook's own answer, `check --recheck
 * --no-rescan`, run now and never cached: it reads the index and the file on
 * disk and starts no scan.
 */
async function similarFor(absFile: string, line: number): Promise<SimilarAnswer> {
  if (unsavedText(absFile)) return answerWith("unsaved");
  const outcome = await check(relative(absFile), {
    cwd: root,
    workspace: root,
    recheck: true,
    noRescan: true,
    limitMs: SIMILAR_LIMIT_MS,
    killSignal: "SIGKILL",
  });
  if (!outcome.result) log("no similar answer for", relative(absFile), outcome.failure ?? "");
  // Where each new function ends, from the file's syntax: a cursor below a new function is not in it.
  let ends: Map<number, number> | undefined;
  try {
    const starts = (outcome.result?.recheck?.new_functions ?? []).map((made) => made.line);
    ends = await endLines(absFile, fs.readFileSync(absFile, "utf8"), starts);
  } catch (error) {
    log("no function ends for", relative(absFile), String(error));
  }
  return similarAt(outcome.result, line, ends === undefined ? {} : { ends });
}

function pathOf(params: Record<string, unknown> | undefined): string | null {
  const document = params?.["textDocument"] as { uri?: string } | undefined;
  if (!document?.uri) return null;
  try {
    return fileURLToPath(document.uri);
  } catch {
    return null;
  }
}

/**
 * The document's text as this notification states it, or null when it does not.
 *
 * `didOpen` carries the whole document. `didChange` carries whole documents too
 * here, because the sync kind this server declares is Full, and an incremental
 * change (one carrying a `range`) is ignored rather than applied to the wrong
 * text. `didSave` carries none: `includeText` is false, and what is on disk is
 * then the same text anyway.
 */
function textOf(params: Record<string, unknown> | undefined): string | null {
  const document = params?.["textDocument"] as { text?: unknown } | undefined;
  if (typeof document?.text === "string") return document.text;
  const changes = params?.["contentChanges"];
  if (!Array.isArray(changes)) return null;
  for (const change of [...changes].reverse()) {
    const entry = change as { text?: unknown; range?: unknown };
    if (entry.range === undefined && typeof entry.text === "string") return entry.text;
  }
  return null;
}

// ------------------------------------------------------------------ protocol

function onInitialize(id: number | string | undefined, params: Record<string, unknown>): void {
  const folders = params["workspaceFolders"] as Array<{ uri?: string }> | undefined;
  const folderUri = folders?.[0]?.uri ?? (params["rootUri"] as string | undefined);
  let clientRoot: string | null = null;
  if (folderUri) {
    try {
      clientRoot = fileURLToPath(folderUri);
    } catch {
      clientRoot = null;
    }
  }
  if (!clientRoot && typeof params["rootPath"] === "string") {
    clientRoot = params["rootPath"] as string;
  }
  const info = params["clientInfo"] as { name?: string } | undefined;
  if (info?.name) clientName = info.name;
  const capabilities = params["capabilities"] as
    | { workspace?: { codeLens?: { refreshSupport?: boolean } }; textDocument?: { publishDiagnostics?: unknown } }
    | undefined;
  // One channel per client (carrick#5268): a client that shows pushed diagnostics
  // would also show a pull answer as a second, separately cleared copy.
  const clientTakesPushes =
    typeof capabilities?.textDocument?.publishDiagnostics === "object" &&
    capabilities.textDocument.publishDiagnostics !== null;
  clientRefreshesLenses = capabilities?.workspace?.codeLens?.refreshSupport === true;
  surfaces = readSurfaces(params["initializationOptions"]);

  rootChoice = resolveRoot({
    clientRoot,
    projectDir: process.env["CLAUDE_PROJECT_DIR"] ?? null,
    filePath: clientRoot,
  });
  root = rootChoice.root;
  const note = rootNote(rootChoice);
  if (note) log(note);

  channel = resolveChannel({
    hooksInstalled: process.argv.includes("--hooks-installed"),
  });
  if (channel.ignoredValue) {
    log(`CARRICK_CHANNEL=${channel.ignoredValue} is not a channel; using ${channel.channel}`);
  }
  if (channel.channel !== "lsp") {
    log(
      `the ${channel.channel} channel owns delivery in this install (${channel.source}), so this server publishes nothing`,
    );
  }
  log(`initialized by ${clientName}, root ${root} (${rootChoice.source})`);

  send({
    id,
    result: {
      capabilities: {
        textDocumentSync: { openClose: true, change: 1, save: { includeText: false } },
        ...(clientTakesPushes
          ? {}
          : {
              diagnosticProvider: {
                identifier: NAME,
                interFileDependencies: true,
                workspaceDiagnostics: false,
              },
            }),
        // Declared whatever `carrick.codeLens` says, so a client that cached
        // the capability still gets an answer when the switch is flipped: the
        // answer is an empty list.
        codeLensProvider: { resolveProvider: true },
        // Declared whatever `carrick.definition` says, for the same reason:
        // off means an empty answer, which is the fall-through every position
        // outside a row already gets, and never a method the server refuses.
        definitionProvider: true,
      },
      serverInfo: { name: NAME, version: VERSION },
    },
  });
}

function handle(message: Message): void {
  const { id, method, params } = message;
  if (!method) return;
  switch (method) {
    case "initialize":
      onInitialize(id, params ?? {});
      return;
    case "initialized":
      void publishWorkspaceBoundary().catch((error) => log("workspace status error", String(error)));
      // One daemon per checkout, the one the hooks start for the same root:
      // `ensureHeld` starts none while a live one holds the lock.
      if (engineWanted()) {
        try {
          ensureHeld(root);
        } catch (error) {
          log("held-compiler daemon not ensured", String(error));
        }
      }
      return;
    case "shutdown":
      send({ id, result: null });
      return;
    case "exit":
      process.exit(0);
      return;
    case "textDocument/didOpen":
    case "textDocument/didSave":
    case "textDocument/didChange": {
      const file = pathOf(params);
      if (!file) return;
      // The text the client has, kept for the span every row underlines: the
      // buffer is what the user is looking at, and an unsaved one is on no disk.
      const text = textOf(params);
      if (text !== null) openDocuments.set(path.resolve(file), text);
      // The text moved, so the lines in the cached answer are about text that
      // is gone. Dropped on every channel: in the hook channel nothing
      // re-checks the file, and a jump off a stale line is the worst answer
      // this surface can give.
      lastCheck.delete(path.resolve(file));
      if (channel.channel !== "lsp") return;
      scheduleCheck(file, method === "textDocument/didChange" ? DEBOUNCE_MS : 0);
      // The engine reads the disk, so it is asked on open and on save only.
      if (method === "textDocument/didOpen") askHeldEngine(file, "read");
      if (method === "textDocument/didSave") askHeldEngine(file, "edit");
      return;
    }
    case "textDocument/didClose": {
      // The buffer is gone, so the file on disk is the text from here on. The
      // rows stay: an editor keeps a closed file's diagnostics in the Problems
      // list, and this server has not stopped believing them.
      const file = pathOf(params);
      if (file) openDocuments.delete(path.resolve(file));
      return;
    }
    case "workspace/didChangeConfiguration": {
      // A switch turned off takes its rows away on the next publish, not at the
      // next restart, so every file this server has flagged is re-checked here.
      surfaces = readSurfaces(params, surfaces);
      log(`surfaces: ${JSON.stringify(surfaces)}`);
      if (!surfaces.breakOnSave || !surfaces.diagnostics) dropEngineRows();
      // The switch off also takes the status bar's last-save line away (G14).
      if (!surfaces.breakOnSave) send({ method: "carrick/breakOnSave", params: { line: null } });
      for (const checked of contributions.keys()) scheduleCheck(checked, 0);
      // A lens is pulled, not pushed, so `carrick.codeLens` off only clears the
      // screen once the client asks again. It is asked to.
      if (clientRefreshesLenses) send({ id: `carrick-refresh-${nextServerId++}`, method: "workspace/codeLens/refresh", params: {} });
      return;
    }
    case "textDocument/codeLens": {
      // A REQUEST, not a push: it is answered in an install where the hook owns
      // delivery, because the channel decides who speaks unasked and a lens is
      // only ever rendered because a client asked for it.
      const file = pathOf(params);
      if (!file) {
        send({ id, result: [] });
        return;
      }
      void enqueue(async () => {
        // The same cached answer every other surface reads (carrick#910): a
        // lens and a jump on one unchanged file cost one CLI call between them.
        const result = await resultFor(file);
        send({ id, result: result ? toCodeLenses(result, { surfaces, root, file, lineText: lineTextReader() }) : [] });
      });
      return;
    }
    case "codeLens/resolve":
      // Everything a lens carries comes from the one check the list was built
      // from, so there is nothing left to fill in.
      send({ id, result: params ?? null });
      return;
    case "textDocument/definition": {
      // Not gated on which channel owns delivery: an install where the hook
      // owns it publishes nothing, and a person in that editor still asks for
      // a jump. `off` is the exception, because it is the blunt instrument
      // that means Carrick says nothing at all.
      const file = pathOf(params);
      const position = positionOf(params);
      if (!file || !position || !surfaces.definition || channel.channel === "off") {
        send({ id, result: [] });
        return;
      }
      void enqueue(async () => {
        const result = await resultFor(file);
        send({ id, result: result ? definitionsAt(result, position, { root, lineText: lineTextReader() }) : [] });
      });
      return;
    }
    case "carrick/similar": {
      // A request, answered on the hook channel as `textDocument/definition` is: the channel decides who
      // speaks unasked, and a person asked. Only `off` (Carrick says nothing at all) answers `unavailable`.
      const file = pathOf(params);
      const position = positionOf(params);
      if (!file || !position || channel.channel === "off") {
        send({ id, result: answerWith("unavailable") });
        return;
      }
      void enqueue(async () => {
        send({ id, result: await similarFor(file, position.line) });
      });
      return;
    }
    case "textDocument/diagnostic": {
      // A pull-only client still gets an answer, and the same one.
      const file = pathOf(params);
      if (!file || channel.channel !== "lsp") {
        send({ id, result: { kind: "full", items: [] } });
        return;
      }
      void enqueue(async () => {
        const result = await resultFor(file);
        // This file's own pass and no other: a request answers what a check of
        // this file says, and a pull must not rewrite what the push path has
        // published to other files.
        const items = withEngineRows(
          path.resolve(file),
          result
            ? (toDiagnostics(result, root, relative(file), {
                surfaces,
                lineText: lineTextReader(),
              }).get(path.resolve(file)) ?? [])
            : [],
        );
        send({ id, result: { kind: "full", items } });
      });
      return;
    }
    default:
      if (id !== undefined) {
        send({ id, error: { code: -32601, message: `method not handled: ${method}` } });
      }
      return;
  }
}

// ------------------------------------------------------------------ framing

const framer = new Framer((what) => log(what));

export function feed(chunk: Buffer): void {
  for (const message of framer.push(chunk)) {
    try {
      handle(message);
    } catch (error) {
      log("handler error", String(error));
    }
  }
}

process.stdin.on("data", (chunk: Buffer) => feed(chunk));
process.on("uncaughtException", (error) => log("uncaught", String(error)));
process.on("unhandledRejection", (error) => log("unhandled rejection", String(error)));
log(`start pid ${process.pid} node ${process.version}`);
