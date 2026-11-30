// The hook's side of the held-compiler daemon: make sure one runs for the
// checkout (`ensureHeld`), and ask it within a hard wait (`askHeld`). Both do
// nothing unless the switch is on (`compilerLinesEnabled`).

import fs from "node:fs";
import net from "node:net";
import path from "node:path";
import { compilerLinesEnabled } from "../facts/enabled.ts";
import { createLogger } from "../log.ts";
import { lockHeld, readJson, releaseLock, takeLock, type Lock } from "../hook/lock.ts";
import { probeTimeoutMs } from "../hook/probe.ts";
import { scriptBeside, startDetached } from "../hook/refresh.ts";
import { backedOff } from "./backoff.ts";
import { heldBuildId } from "./build.ts";
import type { HeldAnswer, HeldHello, HeldRequest } from "./daemon.ts";
import type { NotChecked } from "./state.ts";
import { heldDir, helloPath, lockPath, LOCK_CAP_MS, socketPath } from "./paths.ts";

const log = createLogger("carrick-held-client");

/** How long a daemon has to answer the hello; one that does not is another build, and is replaced. */
export const HELLO_WAIT_MS = 200;

let ownBuildId: string | null = null;
/** This client's build id, hashed once per process unless a test names one. */
function clientBuildId(given: string | undefined): string {
  if (given !== undefined) return given;
  ownBuildId ??= heldBuildId();
  return ownBuildId;
}

export type EnsureOptions = {
  env?: NodeJS.ProcessEnv;
  home?: string;
  now?: number;
  /** Injected in tests; the real one detaches a child and forgets it. */
  start?: (command: string, args: string[], env: NodeJS.ProcessEnv, cwd?: string) => void;
  /** This client's build id; the hash of the package's own files by default. */
  buildId?: string;
};

/**
 * Make sure one daemon is alive for this checkout. True when this call
 * started one; false when the switch is off or a live daemon holds the lock.
 * The lock names this hook until the daemon takes it over, so a second hook in
 * that window starts nothing. A build that crashed twice within an hour is not
 * started again for a day (`backoff.ts`).
 */
export function ensureHeld(root: string, options: EnsureOptions = {}): boolean {
  const env = options.env ?? process.env;
  if (!compilerLinesEnabled(env)) return false;
  const now = options.now ?? Date.now();
  const lock = lockPath(root, options.home);
  if (lockHeld(readJson<Lock>(lock), now, LOCK_CAP_MS)) return false;
  if (backedOff(root, clientBuildId(options.buildId), now, options.home)) return false;
  if (!takeLock(lock, process.pid, now, LOCK_CAP_MS)) return false;
  const { command, args } = scriptBeside(import.meta.url, "run", root);
  const daemonEnv = { ...env, CARRICK_NO_KEEP_AWAKE: "1", CARRICK_HELD_SPAWNER: String(process.pid) };
  try {
    // The daemon outlives this hook, so it never starts in the hook's directory: that may be a worktree
    // removed later (carrick#5038). It runs from its own state folder, which no checkout owns.
    const cwd = heldDir(options.home);
    fs.mkdirSync(cwd, { recursive: true, mode: 0o700 });
    (options.start ?? startDetached)(command, args, daemonEnv, cwd);
  } catch (error) {
    releaseLock(lock, process.pid);
    log("could not start the held-compiler daemon", String(error));
    return false;
  }
  return true;
}

export type AskOptions = {
  env?: NodeJS.ProcessEnv;
  home?: string;
  session: string;
  kind: "read" | "edit";
  editedAt?: number;
  waitMs?: number;
  /** Part 2's queue entry for this edit: the daemon files its early answer under it. */
  seq?: string;
  /** This client's build id; the hash of the package's own files by default. */
  buildId?: string;
  /** Injected in tests, as `EnsureOptions.start`. */
  start?: EnsureOptions["start"];
  /** An editor's ask (`HeldRequest.guest`): never costs an agent its engine (carrick#878). */
  guest?: true;
  /**
   * Never replace or end the daemon found, whatever its build, one with no hello included: the ask is then
   * answered `unavailable` with `other_build`. The editor sets it; the hooks keep replacing (carrick#878, G12).
   */
  keepOtherBuild?: true;
};

/**
 * What the asker got: the daemon's states, or why it got none. `off` is the
 * switch, `unavailable` is no daemon (or one that failed), `late` is an answer
 * that did not come within the wait.
 */
export type AskAnswer = Omit<HeldAnswer, "state"> & {
  state: HeldAnswer["state"] | "off" | "unavailable" | "late";
  /** `unavailable` because the daemon found is another build (or said no hello), and `keepOtherBuild` kept it. */
  other_build?: true;
};

const none = (state: AskAnswer["state"], started: number): AskAnswer => ({ state, lines: [], ms: Date.now() - started });

export function askHeld(root: string, files: string[], options: AskOptions): Promise<AskAnswer> {
  const started = Date.now();
  const env = options.env ?? process.env;
  if (!compilerLinesEnabled(env)) return Promise.resolve(none("off", started));
  // At most the probe's budget (`probeTimeoutMs`); the edit hook passes what is
  // left of it since the edit. An answer ready within it prints in this action;
  // a slower one is filed by the daemon as the entry's early answer, which the
  // next carrier prints (`hook/late.ts`).
  const waitMs = options.waitMs ?? probeTimeoutMs();
  const request: HeldRequest = {
    session: options.session,
    files,
    kind: options.kind,
    wait_ms: waitMs,
    ...(options.editedAt === undefined ? {} : { edited_at: options.editedAt }),
    ...(options.seq === undefined ? {} : { seq: options.seq }),
    ...(options.guest === true ? { guest: true as const } : {}),
  };
  const buildId = clientBuildId(options.buildId);
  return new Promise((resolve) => {
    let buffer = "";
    let settled = false;
    let greeted = false;
    let replacing = false;
    const finish = (answer: AskAnswer): void => {
      if (settled) return;
      settled = true;
      clearTimeout(timer);
      resolve(answer);
      if (options.seq === undefined) {
        clearTimeout(helloTimer);
        conn.destroy();
        return;
      }
      // An ask the daemon files an answer for outlives its wait (T5, #5038): it was written with the hello, so the
      // connection is ended gracefully and let go once the bytes are out. A daemon busy past the wait reads it when
      // its loop is free and files the early answer, which the next carrier prints.
      if (!replacing) {
        conn.end();
        conn.once("finish", () => conn.unref());
      }
    };
    const conn = net.createConnection(socketPath(root, options.home));
    const timer = setTimeout(() => finish(none("late", started)), waitMs);
    /**
     * A daemon of another build, or one that says nothing a hello says, is never
     * asked: it is replaced and this ask answers cold. One that knows the
     * protocol is told to exit over the socket; one that does not is ended
     * through the lock's pid.
     */
    const replace = (viaSocket: boolean, reason: string): void => {
      if (replacing) return;
      replacing = true;
      clearTimeout(helloTimer);
      if (options.keepOtherBuild === true) {
        // Not this asker's daemon to end: it may be an agent's of another build (G12).
        log(`kept the held-compiler daemon of another build: ${reason}`);
        finish({ ...none("unavailable", started), other_build: true });
        return;
      }
      log(`replacing the held-compiler daemon (pid ${readJson<Lock>(lockPath(root, options.home))?.pid ?? "unknown"}): ${reason}`);
      const startNew = (): void => {
        ensureHeld(root, { env, buildId, ...(options.home === undefined ? {} : { home: options.home }), ...(options.start === undefined ? {} : { start: options.start }) });
        finish(none("cold", started));
      };
      if (viaSocket) {
        conn.write(`${JSON.stringify({ exit: true })}\n`);
        // The reply `bye` (below) starts the new daemon; a daemon that does not reply is ended instead.
        byeTimer = setTimeout(() => {
          endStale(root, options.home);
          startNew();
        }, HELLO_WAIT_MS);
        startNewAfterBye = startNew;
      } else {
        endStale(root, options.home);
        startNew();
      }
    };
    let byeTimer: NodeJS.Timeout | undefined;
    let startNewAfterBye: (() => void) | undefined;
    // The hello comes first and the request only after it matched: a daemon of
    // another build is never asked, so its rules never reach an agent. One that
    // does not answer it within a short fixed wait is another build by definition.
    // A daemon of this build that is only busy is kept: its hello may still come before the ask's own wait ends.
    const helloTimer = setTimeout(() => {
      if (!busyOfThisBuild(root, options.home, buildId)) replace(false, `no hello within ${HELLO_WAIT_MS} ms and no live daemon of this build`);
    }, HELLO_WAIT_MS);
    helloTimer.unref();
    conn.write(`${JSON.stringify({ hello: true })}\n`);
    // The ask goes with the hello, stamped with this build: a daemon of another build never answers it (T5).
    conn.write(`${JSON.stringify({ ask: request, build_id: buildId })}\n`);
    conn.on("data", (chunk) => {
      buffer += chunk.toString("utf8");
      // The hello and the answer can arrive in one chunk now that the ask goes with the hello (T5): read every line.
      for (let end = buffer.indexOf("\n"); end >= 0; end = buffer.indexOf("\n")) {
        const line = buffer.slice(0, end);
        buffer = buffer.slice(end + 1);
        onLine(line);
      }
    });
    const onLine = (line: string): void => {
      let parsed: { hello?: Partial<HeldHello>; bye?: boolean } & Partial<AskAnswer>;
      try {
        parsed = JSON.parse(line) as typeof parsed;
      } catch {
        replace(false, "not a hello");
        return;
      }
      if (parsed.bye === true) {
        clearTimeout(byeTimer);
        startNewAfterBye?.();
        return;
      }
      if (greeted) {
        finish(parsed as AskAnswer);
        return;
      }
      const theirs = parsed.hello?.build_id;
      if (typeof theirs !== "string") replace(false, "not a hello");
      else if (theirs !== buildId) replace(true, `build ${theirs}`);
      else {
        greeted = true;
        clearTimeout(helloTimer);
      }
    };
    /**
     * No daemon said hello: none listens (it left after its idle time,
     * `daemon.ts` `wantsExit`, or it crashed), or one closed before its hello.
     * One is started for the checkout (`ensureHeld`; the lock keeps it to one),
     * so the check comes back at the next ask, not the next session (#4939).
     * When this ask started it, the answer is `cold` with a note for the edit's
     * line, naming the edited file because no daemon is there to name its
     * service; otherwise (a daemon is starting or backed off) `unavailable`.
     * An ask whose wait ran out first (`late`) still starts it.
     */
    // An ask no daemon took is told, never silent (T5): the service is not known here, so the file is named.
    const busy = (): AskAnswer => ({ ...none("unavailable", started), not_checked: files.map((file) => ({ service: path.relative(root, file), state: "busy" as const })) });
    const noDaemon = (): void => {
      if (greeted || replacing) {
        finish(busy());
        return;
      }
      // Nothing is there to say hello, so the hello timeout must not take this
      // for a silent daemon of another build and end the one started here.
      replacing = true;
      clearTimeout(helloTimer);
      const startedOne = ensureHeld(root, { env, buildId, ...(options.home === undefined ? {} : { home: options.home }), ...(options.start === undefined ? {} : { start: options.start }) });
      if (!startedOne) {
        finish(busy());
        return;
      }
      const notes: NotChecked[] = files.map((file) => ({ service: path.relative(root, file), state: "cold" }));
      finish({ ...none("cold", started), not_checked: notes });
    };
    conn.on("error", noDaemon);
    conn.on("close", noDaemon);
  });
}

/**
 * A live daemon of this build that has not said hello yet: the lock is held
 * and the hello file the daemon wrote once it listened names the lock's pid and
 * this build. Such a daemon is busy (an after-pass, a loaded machine), not
 * another build, and is never ended for a late hello.
 */
function busyOfThisBuild(root: string, home: string | undefined, buildId: string): boolean {
  const held = readJson<Lock>(lockPath(root, home));
  if (held === null || !lockHeld(held, Date.now(), LOCK_CAP_MS)) return false;
  const file = readJson<{ pid?: number; build_id?: string }>(helloPath(root, home));
  return file !== null && file.pid === held.pid && file.build_id === buildId;
}

/**
 * End the daemon behind this checkout's socket when it cannot be told over it:
 * the lock's own pid, when the lock is live and is not this process (a daemon
 * holds the lock once its socket exists). Never a pattern kill. Its lock and
 * socket go with it, so the replacement can take them.
 */
function endStale(root: string, home: string | undefined): void {
  const lock = lockPath(root, home);
  const held = readJson<Lock>(lock);
  if (held === null || held.pid === process.pid || !lockHeld(held, Date.now(), LOCK_CAP_MS)) return;
  try {
    process.kill(held.pid, "SIGTERM");
  } catch {
    // Already gone.
  }
  releaseLock(lock, held.pid);
  fs.rmSync(socketPath(root, home), { force: true });
}
