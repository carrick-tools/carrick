#!/usr/bin/env node
// SessionStart hook: one orientation line about the index this workspace has.
//
// `carrick status --json` is the read that answers for a workspace: `check` and
// `touch` each take exactly one file. It carries, per service, what the index
// holds, the commit it was taken at, how far that repo has moved since, and the
// boundary. Claude Code adds a SessionStart hook's stdout to the session on
// exit 0, so a plain print is the whole mechanism.
//
// This is not a verdict channel. `status` states what is indexed and what each
// service could not classify, and nothing about whether a contract holds, so
// the line cannot be confused with the hook or LSP delivery of a verdict.
// `CARRICK_CHANNEL=off` silences it along with everything else.
//
// Codex runs the same entry (`codexHooks`, carrick#2848). Its parser reads a
// SessionStart hook's context from `hookSpecificOutput.additionalContext`
// (`codex-rs/hooks/src/engine/output_parser.rs`, `parse_session_start`), so
// there the lines go out as that JSON. Claude Code keeps the plain print.

import { readStdin } from "./stdin.ts";
import { status } from "../cli.ts";
import { resolveChannel } from "../channel.ts";
import { createLogger } from "../log.ts";
import { factsScopeSentence, hostedLine, renderSessionStart } from "../render.ts";
import { factsProject, keptLines, lastSync } from "../hosted-snapshot.ts";
import { factsEnabled } from "../facts/enabled.ts";
import { resolveRoot, rootNote } from "../root.ts";
import { currentVersion } from "../update.ts";
import { upgradeLines } from "./upgrade.ts";
import {
  claimRefresh,
  cooldownMs,
  forwardInBackground,
  markerPath,
  refreshInBackground,
} from "./refresh.ts";
import { outdatedFiles, outdatedInstall, versionMismatch } from "../init/outdated.ts";
import { bringUpToDate } from "../init/self-update.ts";
import { markInvoker } from "./invoker.ts";
import { slowHookLines, timed } from "./timings.ts";
import { startFactsRefresh } from "../facts/fetch.ts";
import { ensureHeld } from "../held/client.ts";
import { sessionGenerationSentence } from "./generation.ts";
import { sessionKey } from "./session-key.ts";
import { worktreeRulesLine } from "./worktree-rules.ts";
import { clearFacts, markTold } from "./reuse.ts";
import { markNoticed, startUsageSend, USAGE_NOTICE, usageGate } from "./usage.ts";

const log = createLogger("carrick-session");

/**
 * "Start of session, not mid session" — the moment a version notice is worth
 * anything, because it is the moment before the agent does any work.
 *
 * Read from the cache only: a hook has a 300 ms budget and no business dialling
 * a registry. The cache is refreshed by a detached child the shim starts, so
 * what this prints is at most one run behind. A global install that is behind
 * is upgraded by a detached child (`./upgrade.ts`); everything else gets the
 * notice. On stdout, unlike the shim's
 * stderr line, because stdout is what Claude Code adds to the session — the
 * agent is the one that can act on it, and an agent that forgets to upgrade is
 * the failure this exists for.
 */
function versionLines(): string[] {
  return upgradeLines();
}

async function readStdinUnlessTty(): Promise<string> {
  return process.stdin.isTTY ? "" : readStdin();
}

/**
 * Whether Codex, not Claude Code, is running this hook.
 *
 * Claude Code sets `CLAUDE_PROJECT_DIR` for every hook and Codex does not (its
 * hook environment is the plugin variables only). A by-hand run has no payload
 * on stdin, so it reads as neither and keeps the plain print.
 */
export function runByCodex(env: NodeJS.ProcessEnv, stdin: string): boolean {
  if (env["CLAUDE_PROJECT_DIR"]) return false;
  try {
    const payload = JSON.parse(stdin) as { hook_event_name?: unknown };
    return payload.hook_event_name === "SessionStart";
  } catch {
    return false;
  }
}

/** The shape Codex's `parse_session_start` takes the model context from. */
export function codexEmission(context: string): string {
  return JSON.stringify({
    hookSpecificOutput: { hookEventName: "SessionStart", additionalContext: context },
  });
}

async function main(): Promise<void> {
  markInvoker("session-start");
  if (resolveChannel({ hooksInstalled: true }).channel === "off") {
    log("CARRICK_CHANNEL=off; printing nothing");
    return;
  }
  const lines: string[] = [];
  const stdin = await readStdinUnlessTty();
  const codex = runByCodex(process.env, stdin);
  const choice = resolveRoot({
    clientRoot: process.cwd(),
    projectDir: process.env["CLAUDE_PROJECT_DIR"] ?? null,
    filePath: process.cwd(),
  });
  const note = rootNote(choice);
  if (note) log(note);

  // Counts of hook runs are sent only after the person has been told once.
  // Claude Code shows the notice to them here; Codex has no such message, so
  // it is told by `carrick init` or `carrick telemetry on`.
  const notice = !codex && choice.markerFound && usageGate().reason === "never_noticed" ? USAGE_NOTICE : null;

  // Printed whatever the index turns out to say, and before the read that may
  // have nothing to report: a machine with no index yet is a machine about to
  // run its first scan, which is the worst moment to be on a stale build.
  lines.push(...versionLines());
  // A whole session that starts inside a linked worktree: where the rules are (#5134).
  try {
    const session = sessionKey(JSON.parse(stdin || "{}") as { session_id?: string });
    const rules = worktreeRulesLine(session, process.cwd());
    if (rules && session) {
      lines.push(rules.line);
      markTold(session, [rules.key]);
    }
  } catch {
    // An unreadable payload carries no session: nothing is said.
  }
  // After a context compaction the agent no longer holds the fact lines it was
  // given, and the session id is unchanged: let each be said once more (#5174).
  // Only `compact`: on `startup` and `resume` the context still holds them.
  try {
    const payload = JSON.parse(stdin || "{}") as { session_id?: string; agent_id?: string; source?: string };
    const main = payload.agent_id === undefined || payload.agent_id === "";
    const session = sessionKey(payload);
    if (payload.source === "compact" && main && session) clearFacts(session);
  } catch {
    // An unreadable payload carries no session: nothing is cleared.
  }
  if (choice.markerFound) lines.push(...slowHookLines(choice.root));

  // And the other mismatch: not "a newer one is published" but "the one
  // answering this hook is not the one that wrote these files". Unthrottled,
  // because this runs once per session and the agent about to work here is the
  // reader who can act on it (carrick#1372).
  if (choice.markerFound) {
    // Both harnesses: Codex gets the AGENTS.md section and the skills, which it
    // reads with no trust gate (carrick#3435). It has no `CLAUDE_PROJECT_DIR`, so
    // the Claude Code settings files are left to a Claude Code session, and
    // `.codex/hooks.json` is never written (`init/self-update.ts`).
    // A by-hand run (neither harness) writes nothing.
    const projectDir = codex ? null : process.env["CLAUDE_PROJECT_DIR"] || null;
    const held: string[] = [];
    if (codex || projectDir) {
      try {
        lines.push(...bringUpToDate(choice.root, projectDir, currentVersion(), (message) => log(message), held));
      } catch (error) {
        log("self-update failed", String(error));
      }
    }
    // When every outdated file is one git tracks, the held line has said it.
    const outdated = outdatedFiles(outdatedInstall(choice.root));
    const allHeld = held.length > 0 && outdated.every((file) => held.includes(file));
    const mismatch = versionMismatch(choice.root, currentVersion());
    if (mismatch && !allHeld) lines.push(mismatch);
  }

  // Detached and unwaited, and above the status read, whose failure returns early.
  if (choice.markerFound) startUsageSend(choice.root);
  // Which project's fact lines this folder gets, said before the status read
  // (it needs only the snapshot): off in a tie, partial beside another project.
  if (choice.markerFound && factsEnabled()) {
    const scope = factsScopeSentence(factsProject(choice.root), choice.root);
    if (scope) lines.push(scope);
  }

  const outcome = await status({ cwd: choice.root, workspace: choice.markerFound ? choice.root : null });
  if (!outcome.result) {
    log("no answer", outcome.failure ?? "");
    flush(lines, codex, notice);
    return;
  }
  // What the MCP answers from, and the copy the hooks compare against, ahead
  // of this machine's own scan: that scan's date alone was read as the age of
  // every answer (carrick#3432). From the last background move's record; the
  // move itself runs after this read, so the line is at most one run behind.
  const generation = outcome.result.error ? null : await sessionGenerationSentence(choice.root, outcome.result.services, Date.now());
  const hosted = outcome.result.error ? null : hostedSync(choice.root, Date.now(), process.env, generation);
  if (hosted) lines.push(...hosted);
  // Empty for a healthy, fresh index.
  const rendered = renderSessionStart(outcome.result);
  if (rendered) lines.push(rendered);

  // The hosted index the first CI scan writes is picked up here rather than by
  // a command the developer has to remember (carrick#955). Detached and
  // unwaited: a refresh is minutes of work and a hook is not.
  let started: string | null = null;
  try {
    started = refreshInBackground(choice.root, outcome.result);
  } catch (error) {
    log("background refresh not started", String(error));
  }
  if (started) lines.push(started);
  // Otherwise move the hosted index forward along this checkout's history, so
  // the next `check --changed` judges the branch and not every merge
  // since. Silent and unwaited.
  else {
    try {
      forwardInBackground(choice.root, outcome.result);
    } catch (error) {
      log("background hosted move not started", String(error));
    }
  }
  // The fact file the edit hooks read (`facts/fetch.ts`): detached, silent,
  // at most once per cooldown; it asks the cloud and costs one read when the
  // project has not changed.
  startFactsRefresh(choice.root);
  // Part 3: one small daemon per checkout, cheap to start; no compiler runs
  // until a file is read or edited. Nothing happens with the switch off.
  try {
    ensureHeld(choice.root);
  } catch (error) {
    log("held-compiler daemon not ensured", String(error));
  }
  flush(lines, codex, notice);
}

/** Default gap between two statements that HEAD keeps the copy back. */
export const HELD_NOTICE_COOLDOWN_MS = 24 * 60 * 60_000;

/**
 * The hosted line, and, at most once per cooldown, the line saying HEAD keeps
 * this machine's copy back (carrick#3433). Null where no record exists yet,
 * which keeps the session start as it was. The claim is taken only when there
 * is a held line to print, so a day of current copies does not use it up.
 */
export function hostedSync(
  root: string,
  now: number,
  env: NodeJS.ProcessEnv = process.env,
  generation: string | null = null,
): string[] | null {
  const sync = lastSync(root);
  // A fact file and a local copy at different commits are stated first, from
  // the fact file's own commits (`generation.ts`); that sentence says what the
  // record's line would.
  const factsOn = factsEnabled(env) && factsProject(root).project !== null;
  const hosted = generation ?? (sync ? hostedLine(sync, now, factsOn) : null);
  const lines = hosted ? [hosted] : [];
  // Every kept repo's own sentence, from the record, whether or not the
  // hosted line has anything to say: a copy kept back for a reason other than
  // being older than the hosted commit has no hosted line to ride on.
  const kept = sync ? keptLines(sync) : [];
  const cooldown = cooldownMs(env, "CARRICK_HELD_NOTICE_COOLDOWN_MS", HELD_NOTICE_COOLDOWN_MS);
  if (kept.length > 0 && claimRefresh(markerPath(root, "last-held-notice"), now, cooldown)) {
    lines.push(...kept);
  }
  return lines.length > 0 ? lines : null;
}

/**
 * What session start writes. With `notice`, the Claude Code form that shows the
 * person a message (`systemMessage`) and still hands the agent the lines.
 */
function sessionOutput(lines: string[], codex: boolean, notice: string | null): string | null {
  if (notice !== null) {
    return JSON.stringify({
      systemMessage: notice,
      hookSpecificOutput: { hookEventName: "SessionStart", additionalContext: lines.join("\n") },
    });
  }
  if (lines.length === 0) return null;
  return codex ? codexEmission(lines.join("\n")) : `${lines.join("\n")}\n`;
}

/** One write at the end, so the Codex form is a single JSON document. */
function flush(lines: string[], codex: boolean, notice: string | null = null): void {
  // Told only when the message is about to be written; a Codex session shows none.
  if (notice !== null) markNoticed();
  const output = sessionOutput(lines, codex, notice);
  if (output !== null) process.stdout.write(output);
}

await timed("session-start", () => main());
process.exit(0);
