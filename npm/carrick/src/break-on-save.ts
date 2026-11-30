// The editor's break line (carrick#878): what the held compiler engine states
// about the routes of a saved file, as diagnostics, and one sentence for the
// status bar saying how much of the file it checked.
//
// The engine is the one the hooks ask (`held/client.ts`); this module only
// shapes its answer. The sentence of each break is the one the hook's early
// answer is built from (`earlyResult`, then `messageOf`), so the editor and the
// agent read the same words. A diagnostic is the state of the file now: the
// engine can state a mismatch that was already on main (carrick#4720), so no
// wording here says the save caused it.
//
// What the editor asks must never change what an agent's hook prints. The
// daemon commits an answer (what the next answer marks `standing` against)
// only when it files it as an early answer, and it files only an ask that
// carries a queue entry's `seq` (`held/daemon.ts` `handle`, `file`). The
// editor's asks never carry one, and use their own session.

import path from "node:path";
import { pathToFileURL } from "node:url";
import type { Counterpart } from "./contract.ts";
import {
  counterpartPhrase,
  lineSpan,
  MAX_PER_FILE,
  messageOf,
  resolveCounterpart,
  SEVERITY,
  SOURCE,
  type Diagnostic,
  type LineText,
} from "./diagnostics.ts";
import { realPath } from "./fs-util.ts";
import { heldBuildId } from "./held/build.ts";
import type { AskAnswer, AskOptions } from "./held/client.ts";
import { fileCoverage } from "./held/coverage.ts";
import type { HeldLine } from "./held/daemon.ts";
import { earlyResult } from "./held/early.ts";
import { helloPath, lockPath, LOCK_CAP_MS } from "./held/paths.ts";
import { ADMISSION_MB, admits, isWorktreeEntry, liveEntries, memoryBudgetMb, worktreeSlotsMax } from "./held/registry.ts";
import { readState, type NotChecked } from "./held/state.ts";
import { lockHeld, readJson, type Lock } from "./hook/lock.ts";
import { why } from "./hook/not-checked.ts";
import { linkedCheckoutTop } from "./hook/worktree.ts";

/** The code every engine diagnostic carries. */
export const BREAK_CODE = "break";
/** How long a save waits for the engine; its answer is usually back in well under a second. */
export const EDIT_WAIT_MS = 5_000;
/** How long an open waits: it only starts the engine and reads nothing back. */
export const READ_WAIT_MS = 2_000;

/** One session per server process, never an agent's: the daemon keys nothing it commits by it. */
export const editorSession = (pid: number = process.pid): string => `editor-${pid}`;

/**
 * The ask for an opened (`read`) or saved (`edit`) file. No `seq`, ever: an ask
 * with no queue entry is never filed, so it is never committed (G3).
 */
export function editorAsk(kind: "read" | "edit", editedAt: number, env: NodeJS.ProcessEnv, home?: string): AskOptions {
  return {
    env,
    ...(home === undefined ? {} : { home }),
    session: editorSession(),
    kind,
    waitMs: kind === "edit" ? EDIT_WAIT_MS : READ_WAIT_MS,
    ...(kind === "edit" ? { editedAt } : {}),
  };
}

let ownBuild: string | null = null;

/**
 * A live daemon of another Carrick build holds this checkout. `askHeld` would
 * end it and start one of this build, and the agent's next edit would then be
 * answered "starting": the editor never does that to the agent's engine.
 */
export function otherBuildHolds(root: string, home?: string, buildId?: string): boolean {
  const held = readJson<Lock>(lockPath(root, home));
  if (held === null || !lockHeld(held, Date.now(), LOCK_CAP_MS)) return false;
  const hello = readJson<{ pid?: number; build_id?: string }>(helloPath(root, home));
  if (hello === null || hello.pid !== held.pid || typeof hello.build_id !== "string") return false;
  return hello.build_id !== (buildId ?? (ownBuild ??= heldBuildId()));
}

/**
 * Whether the editor may ask the engine about `absFile` (ruling of 30 Nov on carrick#878: an editor ask
 * never costs an agent its engine). Yes when the service's engine is already live, or when the daemon
 * can admit the engines the ask would start without evicting or capping anything: the same registry,
 * budget and admission size the daemon counts (`held/daemon.ts` `makeRoom`, `admissionMb`). Otherwise
 * no, with the note the hook would print for a capped engine. A file the check names no service for is
 * asked only when one more engine fits.
 */
export function editorMayAsk(
  root: string,
  absFile: string,
  service: string | null,
  env: NodeJS.ProcessEnv,
  home?: string,
  totalBytes?: number,
): { ask: true } | { ask: false; note: NotChecked } {
  const main = realPath(root);
  const top = linkedCheckoutTop(absFile);
  const own = top !== null && !within(main, realPath(top)) ? realPath(top) : main;
  const entries = liveEntries(home);
  const live = (at: string): boolean => service !== null && entries.some((entry) => entry.root === at && entry.service === service);
  if (live(own)) return { ask: true };
  const settled = (at: string): number | undefined => (service === null ? undefined : readState(at, service, home)?.settled_mb);
  // A worktree engine is counted at its own last size, else main's (`admissionMb`); it is cloned from main's, which starts first when it is not live.
  let need = settled(own) ?? (own === main ? undefined : settled(main)) ?? ADMISSION_MB;
  if (own !== main && !live(main)) need += settled(main) ?? ADMISSION_MB;
  const budget = memoryBudgetMb(env, totalBytes);
  const slotsFull = own !== main && entries.filter(isWorktreeEntry).length >= worktreeSlotsMax(env);
  if (!slotsFull && admits(entries, budget, need)) return { ask: true };
  return { ask: false, note: { service: service ?? path.relative(root, absFile), state: "capped", budget_mb: budget, holders: entries.length } };
}

const within = (dir: string, top: string): boolean => dir === top || dir.startsWith(top + path.sep);

export type BreakOptions = {
  root: string;
  lineText?: LineText;
  exists?: (target: string) => boolean;
};

/** A place's file, absolute, from the line's `named_files`; null when none names it. */
function placeTarget(line: HeldLine, file: string): string | null {
  const suffix = path.sep + file.split("/").join(path.sep);
  return line.named_files.find((named) => named.endsWith(suffix)) ?? null;
}

/**
 * The engine's lines as diagnostics, keyed by the absolute file of the route
 * (or, on a consumer-side line, the call) in the client's spelling.
 */
export function breakDiagnostics(lines: readonly HeldLine[], options: BreakOptions): Map<string, Diagnostic[]> {
  const byRow = new Map<string, HeldLine[]>();
  for (const line of lines) {
    const real = realPath(line.row_path);
    byRow.set(real, [...(byRow.get(real) ?? []), line]);
  }
  const out = new Map<string, Diagnostic[]>();
  for (const [real, mine] of byRow) {
    const file = resolveCounterpart({ role: "producer", file: real }, options.exists, options.root) ?? real;
    const result = earlyResult({ file: real, root: options.root }, mine);
    const rows: Diagnostic[] = [];
    for (const item of result.items ?? []) {
      const consumerSide = item.kind === "call";
      const own = mine.filter(
        (line) => line.label === [item.method, item.path].filter(Boolean).join(" ") + (item.dispatch_label ?? "") && (consumerSide ? line.call_line === item.line : line.side !== "consumer"),
      );
      const related = own.flatMap((line) =>
        line.places.flatMap((place) => {
          const target = placeTarget(line, place.file);
          const site: Counterpart = { role: consumerSide ? "producer" : "consumer", service: place.service, ...(target === null ? {} : { file: target }) };
          const at = target === null ? null : resolveCounterpart(site, options.exists, options.root);
          return at === null
            ? []
            : [{ location: { uri: pathToFileURL(at).toString(), range: lineSpan(at, place.line ?? undefined, 1, options.lineText) }, message: counterpartPhrase(site) }];
        }),
      );
      const diagnostic: Diagnostic = {
        range: lineSpan(file, item.line, 1, options.lineText),
        severity: SEVERITY.error,
        code: BREAK_CODE,
        source: SOURCE,
        message: messageOf(item),
      };
      if (related.length > 0) diagnostic.relatedInformation = related;
      rows.push(diagnostic);
    }
    if (rows.length === 0) continue;
    rows.sort((a, b) => a.range.start.line - b.range.start.line);
    out.set(file, rows.slice(0, MAX_PER_FILE));
  }
  return out;
}

/** What the extension's status bar says about the last save the engine was asked about. */
export type BreakNotice = { file: string; state: AskAnswer["state"] | "other_build"; line: string };

/**
 * One sentence on what the engine checked at a save of `absFile`. A ready
 * answer counts the file's rows from the daemon's placed file in the doctor's
 * words; any other answer names why nothing was checked.
 */
export function breakNotice(
  root: string,
  absFile: string,
  service: string | null,
  answer: Pick<AskAnswer, "not_checked"> & { state: BreakNotice["state"] },
  home?: string,
  /** The engine's mismatches this save put in Problems, in whatever file their route is. */
  mismatches = 0,
): BreakNotice {
  const rel = path.relative(root, absFile);
  const head = `Break check at the last save of ${rel}:`;
  const notice = (line: string): BreakNotice => ({ file: rel, state: answer.state, line: `${head} ${line}` });
  const note = answer.not_checked?.[0];
  if (answer.state === "ready" || answer.state === "none") {
    // A mismatch can sit on a route in another file than the one saved: said first, so the rest never reads as "nothing".
    const lead = mismatches === 0 ? "" : `${mismatches === 1 ? "1 mismatch" : `${mismatches} mismatches`} listed in Problems (possibly in another file); `;
    const real = realPath(absFile);
    const isFile = (file: string): boolean => real === file || real.endsWith(path.sep + file.split("/").join(path.sep));
    const counted = service === null ? null : fileCoverage(root, service, isFile, home);
    if (counted === null || counted.total === 0) return notice(`${lead}no route in this file has a reply type the compiler engine can check.`);
    const rest = counted.total - counted.checked;
    // The singular takes a colon: one doctor phrase ("that would not fail the check on a deliberately wrong value") is no clause after a comma.
    const more = rest === 0 || counted.firstReason === null ? "" : rest === 1 ? ` 1 route not checked: ${counted.firstReason}.` : ` ${rest} routes not checked, the first ${counted.firstReason}.`;
    return notice(`${lead}${counted.checked} of ${counted.total} routes checked.${more}`);
  }
  if (note !== undefined) return notice(`not checked because ${why(note)}.`);
  switch (answer.state) {
    case "other_build":
      return notice("not checked because the compiler engine is from a different Carrick version.");
    case "late":
      return notice("not checked because the compiler engine timed out.");
    case "error":
      // No note: the daemon could not read the workspace's services, so no engine was started.
      return notice(`not checked because ${why({ service: "", state: "error" })}.`);
    default:
      return notice("not checked because the compiler engine is not running.");
  }
}
