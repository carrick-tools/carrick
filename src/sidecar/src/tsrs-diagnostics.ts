/**
 * What the tsrs engine tells the log about one session (READY-tsrs-infer T3
 * follow-up): the bridge calls per method with their time, the re-anchorings,
 * and, when a request fell back to TypeScript 6, the response it had to give
 * saved to a file so a lossy fall-back can be compared with a clean run.
 * Nothing here changes an answer.
 */

import * as path from 'node:path';
import { WriteGuard } from './capture/index.js';

/** The engine's counters (crates/tsrs-bridge `Engine::stats_json`). */
export interface BridgeStats {
  methods: Array<{ m: string; count: number; us: number }>;
  calls: number;
  engine_us: number;
  wrapper_us: number;
  reanchors: number;
  reanchor_hits: number;
  reanchor_failed: number;
  handles_new: number;
  handles_reused: number;
  builds: number;
  /** The library files the engine reads as TypeScript 6's text, not the bundled one (`lib_overlay`, engine.rs). */
  lib_overlay: string[];
  /** The sidecar's own clock around each native call (JSON in, the crossing, JSON out), by raw method name. */
  js?: { calls: number; us: number; methods: Array<{ m: string; count: number; us: number }> };
}

/** The log lines for one session's counters: a summary, then the busiest methods. */
export function bridgeStatsLines(stats: BridgeStats, top = 10): string[] {
  const lines = [
    `tsrs bridge: ${stats.calls} call(s), ${Math.round(stats.engine_us / 1000)}ms in the engine, ` +
      `${Math.round(stats.wrapper_us / 1000)}ms across the addon boundary, ${stats.builds} build(s); ` +
      `re-anchored ${stats.reanchors} handle(s) (${stats.reanchor_hits} from the table, ${stats.reanchor_failed} failed)`,
  ];
  lines.push(
    `tsrs bridge handles: ${stats.handles_new} new, ${stats.handles_reused} reused (${(stats.calls / Math.max(1, stats.handles_new)).toFixed(1)} call(s) per new handle)`
  );
  lines.push(`tsrs bridge libs read as TypeScript 6's: ${stats.lib_overlay.join(' ') || 'none'}`);
  if (stats.js) {
    lines.push(`tsrs bridge js: ${stats.js.calls} call(s), ${Math.round(stats.js.us / 1000)}ms from the sidecar's side of the boundary`);
    for (const row of stats.js.methods.slice(0, top)) lines.push(`tsrs bridge js method: ${row.m} count=${row.count} us=${row.us}`);
  }
  for (const row of stats.methods.slice(0, top)) lines.push(`tsrs bridge method: ${row.m} count=${row.count} us=${row.us}`);
  return lines;
}

/** Set to `1` to keep the saved responses (for comparing a lossy fall-back with a clean run): nothing then deletes them. */
export const KEEP_FALLBACK_ENV = 'CARRICK_TSRS_KEEP_FALLBACK';

export function keepFallbackResponses(env: NodeJS.ProcessEnv = process.env): boolean {
  return env[KEEP_FALLBACK_ENV] === '1';
}

/** The saved response's name starts with this and ends with the writing process's id and `.json`. */
export const FALLBACK_PREFIX = 'carrick-tsrs-fallback-';

/**
 * Write the response a fall-back answered with to `<dir>/carrick-tsrs-fallback-<pid>.json` and return the
 * path, or undefined when it cannot be written (a log aid never fails a request). The file holds the repo's
 * type text, so the writing process deletes it when it exits, and the next process removes one a kill left
 * (`sweepDeadShadows`), unless `CARRICK_TSRS_KEEP_FALLBACK=1` asks to keep them.
 */
export function saveFallbackResponse(response: unknown, signal: string, dir: string, pid = process.pid): string | undefined {
  try {
    const file = path.join(dir, `${FALLBACK_PREFIX}${pid}.json`);
    // The one file this log aid writes is the only root the guard allows.
    const guard = WriteGuard.of({ files: [file] });
    guard.writeFile(file, JSON.stringify({ signal, response }));
    if (pid === process.pid && !keepFallbackResponses() && !removeOnExit.has(file)) {
      removeOnExit.add(file);
      // Sync: `exit` listeners may not do async work. A missing file is already what we want, and a
      // delete the guard or the disk refuses must not throw out of an exit listener.
      process.once('exit', () => {
        try {
          guard.remove(file);
        } catch {
          // left for the next process's sweep
        }
      });
    }
    return file;
  } catch {
    return undefined;
  }
}

const removeOnExit = new Set<string>();
