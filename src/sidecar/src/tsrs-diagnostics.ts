/**
 * What the tsrs engine tells the log about one session (READY-tsrs-infer T3
 * follow-up): the bridge calls per method with their time, the re-anchorings,
 * and, when a request fell back to TypeScript 6, the response it had to give
 * saved to a file so a lossy fall-back can be compared with a clean run.
 * Nothing here changes an answer.
 */

import * as fs from 'node:fs';
import * as path from 'node:path';

/** The engine's counters (crates/tsrs-bridge `Engine::stats_json`). */
export interface BridgeStats {
  methods: Array<{ m: string; count: number; us: number }>;
  calls: number;
  engine_us: number;
  wrapper_us: number;
  reanchors: number;
  reanchor_hits: number;
  reanchor_failed: number;
  builds: number;
}

/** The log lines for one session's counters: a summary, then the busiest methods. */
export function bridgeStatsLines(stats: BridgeStats, top = 10): string[] {
  const lines = [
    `tsrs bridge: ${stats.calls} call(s), ${Math.round(stats.engine_us / 1000)}ms in the engine, ` +
      `${Math.round(stats.wrapper_us / 1000)}ms across the addon boundary, ${stats.builds} build(s); ` +
      `re-anchored ${stats.reanchors} handle(s) (${stats.reanchor_hits} from the table, ${stats.reanchor_failed} failed)`,
  ];
  for (const row of stats.methods.slice(0, top)) lines.push(`tsrs bridge method: ${row.m} count=${row.count} us=${row.us}`);
  return lines;
}

/**
 * Write the response a fall-back answered with to `<dir>/carrick-tsrs-fallback-<pid>.json` and return the
 * path, or undefined when it cannot be written (a log aid never fails a request).
 */
export function saveFallbackResponse(response: unknown, signal: string, dir: string, pid = process.pid): string | undefined {
  try {
    const file = path.join(dir, `carrick-tsrs-fallback-${pid}.json`);
    fs.writeFileSync(file, JSON.stringify({ signal, response }));
    return file;
  } catch {
    return undefined;
  }
}
