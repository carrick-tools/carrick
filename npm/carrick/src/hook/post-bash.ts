#!/usr/bin/env node
// PostToolUse hook for a shell command, on Claude Code.
//
// Most reads and writes of a source file in an agent session go through the
// shell, where the Read and Edit hooks cannot fire. This decides in one process
// what the command touched. A read of a TypeScript file gets the Read hook's
// answer (who depends on it). A write of one (a redirect, `tee`, `sed -i`, a
// script that rewrites it, an `apply_patch`) goes through the post-edit flow
// (`edit-flow.ts`): the same answer an Edit gives, a finding or nothing.
//
// A write is a path the command names in a write shape whose mtime moved since
// this session last saw it. A path with no record counts when it was modified
// in the last two minutes (a file the command created, or rewrote just now).
// Commands that move the tree in bulk (`git checkout`, `npm ci`) start nothing.
//
// It runs on every shell command, so the work before a target is found is a
// node start, a stdin read and one regex. A command that names no source file
// starts nothing and prints only the background re-check answers that landed
// since the last hook spoke (`late.ts`): the Stop hook never waits for them,
// so this is often the first hook after one lands (hook-wording audit T2).
// Every run writes one `post-bash` timing row through `timed`, as the other
// hooks do (carrick#4415). Whatever happens it exits 0 and prints at most the
// one JSON object.

import { readStdin } from "./stdin.ts";
import { sessionKey } from "./session-key.ts";
import { factsEnabled } from "../facts/enabled.ts";
import path from "node:path";
import fs from "node:fs";
import { timed, type Timing } from "./timings.ts";
import { bashTargets, MENTIONS_FACT_SOURCE, movesTreeInBulk, searchedNames } from "./bash-targets.ts";

/** At most this many files are asked about for one command. */
const MAX_FILES = 2;
/** At most this many written files go through the edit flow for one command. */
const MAX_WRITES = 5;
/** A written file with no record counts when modified this recently. */
const FRESH_MS = 120_000;
/** A command that may search the tree. */
const SEARCH_WORD = /\b(grep|rg|egrep|fgrep)\b/;

type Payload = {
  cwd?: string;
  /** How long the command ran; the window a written file's mtime falls in. */
  duration_ms?: number;
  session_id?: string;
  agent_id?: string;
  tool_input?: { command?: string };
  /** What the command printed: a string, or an object carrying `stdout`. */
  tool_response?: string | { stdout?: string };
};

/** The late answers alone, through the shared printer (`late.ts`). */
async function lateOnly(session: string | undefined): Promise<void> {
  const { printLateOnly } = await import("./late.ts");
  await printLateOnly(session);
}

async function main(timing: Timing): Promise<void> {
  let payload: Payload;
  try {
    payload = JSON.parse((await readStdin()) || "{}") as Payload;
  } catch {
    return;
  }
  const command = payload.tool_input?.command;
  if (!command || !(MENTIONS_FACT_SOURCE.test(command) || SEARCH_WORD.test(command))) return lateOnly(sessionKey(payload));
  // Devin sends no `cwd`; it sets CLAUDE_PROJECT_DIR for the hook.
  const cwd = payload.cwd ?? process.env["CLAUDE_PROJECT_DIR"] ?? process.cwd();
  const { reads, writes, factWrites } = bashTargets(command, path.resolve(cwd), { durationMs: payload.duration_ms });
  const candidates = writes.length + factWrites.length > 0 && !movesTreeInBulk(command, path.resolve(cwd)) ? [...writes, ...factWrites] : [];
  // A search for a function's name: the index sites its output did not print.
  const searched = SEARCH_WORD.test(command) ? searchedNames(command, path.resolve(cwd)) : { names: [], operands: [] };
  if (reads.length === 0 && candidates.length === 0 && searched.names.length === 0) return lateOnly(sessionKey(payload));

  const session = sessionKey(payload);
  const { markInvoker } = await import("./invoker.ts");
  const { resolveChannel } = await import("../channel.ts");
  const channel = resolveChannel({ hooksInstalled: true });
  const reuse = await import("./reuse.ts");

  // Written: the mtime moved since the session last saw the file.
  const written: string[] = [];
  // Written files the session had no record of: a new file, for the fact path.
  const unseen = new Set<string>();
  if (candidates.length > 0 && channel.channel !== "off") {
    const mtimes: Record<string, number> = {};
    for (const file of candidates) {
      let mtime: number;
      try {
        mtime = fs.statSync(file).mtimeMs;
      } catch {
        continue;
      }
      mtimes[file] = mtime;
      const seen = session ? reuse.writtenMtime(session, file) : undefined;
      if (seen === undefined) unseen.add(file);
      if (seen === undefined ? Date.now() - mtime < FRESH_MS : mtime !== seen) written.push(file);
    }
    if (session && Object.keys(mtimes).length > 0) reuse.markWritten(session, mtimes);
  }
  const capped = written.slice(0, MAX_WRITES);
  const toEdit = capped.filter((file) => !factWrites.includes(file));
  const factOnly = capped.filter((file) => factWrites.includes(file));

  // The answer is the Read hook's (or the edit hook's), so the cloud's log tells it the same way.
  markInvoker(capped.length > 0 ? "post-edit" : "post-read");
  if (capped.length === 0 && channel.channel !== "hook") return;
  const { wasRead } = reuse;
  const fresh =
    channel.channel === "hook" ? reads.filter((file) => !(session && wasRead(session, file))).slice(0, MAX_FILES) : [];
  const { answerReads } = await import("./read-answer.ts");
  // A command that also writes keeps the binary's read answer (the edit flow's
  // own fact lines share no cap with it).
  const waitStarted = Date.now();
  const read = await answerReads(fresh, payload.cwd, session, { facts: capped.length === 0 });
  timing.waitedMs = Date.now() - waitStarted;
  if (read.factsMs !== undefined) timing.factsMs = read.factsMs;
  const answers = [...read.contexts];

  const response = payload.tool_response;
  const output = typeof response === "string" ? response : response?.stdout;
  if (channel.channel === "hook" && searched.names.length > 0 && typeof output === "string") {
    const { resolveRoot } = await import("../root.ts");
    const root = resolveRoot({
      clientRoot: payload.cwd ?? null,
      projectDir: process.env["CLAUDE_PROJECT_DIR"] ?? null,
      filePath: path.resolve(cwd),
    }).root;
    const { missedSites } = await import("./grep-missed.ts");
    const line = missedSites(searched.names, searched.operands, output, root, path.resolve(cwd), session);
    if (line !== null) answers.push(line);
  }

  if (capped.length > 0) {
    const { editFlow } = await import("./edit-flow.ts");
    // A shell write names no changed lines: the file's diff against HEAD does
    // (`facts/diff.ts`); a file the session never saw, untracked, counts whole.
    const changes = new Map<string, { lines?: number[]; removed?: number[]; whole?: boolean }>();
    // With the fact lines off, no changed lines are computed and git is never
    // asked (R36.5); the files still take the flow they took before.
    if (channel.channel === "hook" && factsEnabled()) {
      const { changesAgainstHead } = await import("../facts/diff.ts");
      for (const file of capped) {
        const found = changesAgainstHead(file, unseen.has(file));
        if (found) changes.set(file, found);
      }
    }
    // The row names the first written file, as the edit hook's does.
    timing.file = capped[0]!;
    await editFlow(
      { cwd: payload.cwd ?? null, session, subAgent: Boolean(payload.agent_id), channel: channel.channel, shell: true, timing, changes, factOnly },
      toEdit,
      answers,
    );
    return;
  }
  const { deliverLateFirst, emitPostToolUse } = await import("./late.ts");
  emitPostToolUse([...(await deliverLateFirst(session)), ...answers]);
  // Claimed only now that the lines are printed.
  if (session) reuse.markFacts(session, read.claims);
}

await timed("post-bash", main);
process.exit(0);
