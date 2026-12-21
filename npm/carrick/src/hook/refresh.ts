// The background jobs a hook starts, their claim files and cooldowns.
//
// The one job that touches the index is `carrick refresh` (`forwardInBackground`
// below): it puts the hosted index on this machine and scans nothing. Nothing a
// hook starts scans the workspace on this machine (carrick#5321).
//
// Two sessions opening in one workspace would otherwise both see the same
// stale marker and both start the same job over the same `.carrick` directory,
// so the marker is claimed by a link that only one of them can win.

import fs from "node:fs";
import path from "node:path";
import { spawn } from "node:child_process";
import { fileURLToPath } from "node:url";
import { askJob } from "./rechecks.ts";

/**
 * A claim file, inside the ignored directory the index already owns. Each
 * background job has its own, so one never holds the other back.
 */
export function markerPath(root: string, name: string): string {
  return path.join(root, ".carrick", name);
}

/** A job's cooldown: `variable` from the environment, or `fallback`. */
export function cooldownMs(env: NodeJS.ProcessEnv, variable: string, fallback: number): number {
  const raw = env[variable];
  const parsed = raw ? Number.parseInt(raw, 10) : Number.NaN;
  return Number.isFinite(parsed) && parsed >= 0 ? parsed : fallback;
}

/** When the marker last recorded a claim, or null when there is none. */
export function claimedAt(marker: string): number | null {
  try {
    const stamp = Date.parse(fs.readFileSync(marker, "utf8").trim());
    return Number.isFinite(stamp) ? stamp : null;
  } catch {
    return null;
  }
}

/**
 * Take the right to refresh this workspace, or decline it.
 *
 * The claim is a hard link onto the marker path, which is the one file
 * operation two processes cannot both win: whoever links first holds it, and
 * the loser sees EEXIST. A marker older than the cooldown is replaced, and
 * replacing it is where the race is — so the timestamp it held is re-read
 * before it is removed, and a marker that changed under us belongs to the
 * session that changed it.
 */
export function claimRefresh(marker: string, now: number, cooldown: number): boolean {
  const held = claimedAt(marker);
  if (held !== null && now - held < cooldown) return false;
  const temporary = `${marker}.${process.pid}`;
  try {
    fs.mkdirSync(path.dirname(marker), { recursive: true });
    fs.writeFileSync(temporary, `${new Date(now).toISOString()}\n`, { flag: "wx" });
  } catch {
    return false;
  }
  try {
    for (let attempt = 0; attempt < 2; attempt += 1) {
      try {
        fs.linkSync(temporary, marker);
        return true;
      } catch (error) {
        if ((error as NodeJS.ErrnoException).code !== "EEXIST") return false;
      }
      const current = claimedAt(marker);
      if (current === null || current !== held) return false;
      if (now - current < cooldown) return false;
      try {
        fs.unlinkSync(marker);
      } catch {
        // Another session removed it first; the retry decides between us.
      }
    }
    return false;
  } finally {
    try {
      fs.unlinkSync(temporary);
    } catch {
      // Already gone, which is not ours to report.
    }
  }
}

export type RefreshOptions = {
  env?: NodeJS.ProcessEnv;
  now?: number;
  /** Injected in tests; the real one detaches a child and forgets it. */
  start?: (command: string, args: string[], env: NodeJS.ProcessEnv, cwd?: string) => void;
};

/**
 * The command that runs the script `name` beside the module at `moduleUrl`
 * for a workspace: `.js` in the package, `.ts` when a hook runs from source,
 * so it does not depend on which script started this process.
 */
export function scriptBeside(moduleUrl: string, name: string, root: string): { command: string; args: string[] } {
  const here = fileURLToPath(moduleUrl);
  return { command: process.execPath, args: [path.join(path.dirname(here), `${name}${path.extname(here)}`), root] };
}

/**
 * Detach `command` and forget it. `cwd` is where the child runs: always pass one that cannot be removed
 * (a checkout root the child works on, the held dir, the home dir), because a child that outlives the hook
 * otherwise keeps the hook's own directory, which may be a worktree that is deleted later (carrick#5038).
 */
export function startDetached(command: string, args: string[], env: NodeJS.ProcessEnv, cwd?: string): void {
  const child = spawn(command, args, { detached: true, stdio: "ignore", env, ...(cwd === undefined ? {} : { cwd }) });
  child.unref();
}

// Moving the hosted index forward.
//
// `carrick check --changed` re-reads every service a change since the hosted
// index's commit can reach, and a manifest or lockfile reaches all of them. On
// a busy main branch that commit falls behind within hours, so a branch's
// one-line edit re-read the whole repository.
// `carrick refresh` moves this machine's copy of the hosted index to the cloud's newer one when
// that commit is in HEAD's history: one metadata request, a download only when
// it moves, and a rebuild of the local read model from the moved copy, no scan.
// With no copy to move, or a repo missing from it, it reads the hosted index in
// whole, so this is also how a workspace gets its first index and picks up a
// repo whose first hosted index has just landed (carrick#5321).
// The re-check runner runs it in the background under its lock, and silent:
// nothing is waiting on it, and the next check simply starts from the newer base.
// The cloud's position rows (what lets `check --changed` skip walking a carried
// service, carrick#3245) are a second, hidden `carrick refresh --rows-only` the
// runner starts after it has released its lock, so a check waiting on the lock
// never waits on rows (`rechecks.ts`).

/**
 * Default gap between two background refreshes of one workspace: main moves
 * many times a day, and one that finds nothing new costs one metadata request.
 */
export const FORWARD_COOLDOWN_MS = 15 * 60_000;

/** The refresh's claim file. */
export const FORWARD_MARKER = "last-hook-forward";

/**
 * Ask the re-check runner for a background `carrick refresh` when this
 * workspace has not asked within the cooldown, whatever its index holds: the
 * refresh is what brings a first index, or a repo still waiting for its
 * hosted index, onto this machine. Prints nothing: returns whether it asked.
 */
export function forwardInBackground(root: string, options: RefreshOptions = {}): boolean {
  const env = options.env ?? process.env;
  const now = options.now ?? Date.now();
  const cooldown = cooldownMs(env, "CARRICK_FORWARD_COOLDOWN_MS", FORWARD_COOLDOWN_MS);
  if (!claimRefresh(markerPath(root, FORWARD_MARKER), now, cooldown)) return false;
  // The move rebuilds the read model every re-check reads, so the re-check
  // runner runs it under its own lock (READY-A2 P11).
  askJob(root, "forward", { env, now, ...(options.start ? { start: options.start } : {}) });
  return true;
}
