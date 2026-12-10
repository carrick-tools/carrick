/**
 * The tsrs engine's shadow: under `CARRICK_TYPE_ENGINE=tsrs`, the first
 * `infer` of a process writes the shadow of its program (held-shadow.ts) in
 * process, into a directory under the temp folder that the process deletes when
 * it exits, then opens the bridge on it. The shadow carries `edits.json`
 * (shadow-edits.ts), the map the bridge reads positions through.
 *
 * Fail closed: a shadow that cannot be written, or a bridge that cannot be
 * opened, leaves the request on the TypeScript 6 path, with the signal logged.
 * With the variable unset nothing here runs.
 *
 * The shadow is the loader's default program. A request whose items belong to
 * another project's program (a monorepo's per-package program) is not covered
 * by it; the bridge's span mapping fails closed on such a request.
 */

import * as fs from 'node:fs';
import * as os from 'node:os';
import * as path from 'node:path';
import { writeShadow } from './held-shadow.js';
import type { ProjectLoader } from './project-loader.js';
import { openTsrsBridge, type TsrsBridge } from './tsrs-bridge.js';

/** The variable that selects the engine. Anything but `tsrs` is the TypeScript 6 path. */
export const TYPE_ENGINE_ENV = 'CARRICK_TYPE_ENGINE';

export function tsrsEngineSelected(): boolean {
  return process.env[TYPE_ENGINE_ENV] === 'tsrs';
}

type Engine = { dir: string; bridge: TsrsBridge } | { signal: string };

let engine: Engine | undefined;

/**
 * The engine for this process, started on the first call: the shadow, then the
 * bridge. Later calls answer the same. A `signal` means "stay on TypeScript 6".
 */
export function tsrsEngine(loader: ProjectLoader, log: (message: string) => void): Engine {
  if (engine) return engine;
  const dir = fs.mkdtempSync(path.join(fs.realpathSync(os.tmpdir()), 'carrick-tsrs-shadow-'));
  // Sync and idempotent: `exit` listeners may not do async work, and a second removal is harmless.
  process.once('exit', () => fs.rmSync(dir, { recursive: true, force: true }));
  try {
    const started = performance.now();
    const shadow = writeShadow(loader, dir);
    log(`tsrs shadow written: ${dir} (${shadow.own_files.length} own file(s), ${Math.round(performance.now() - started)}ms)`);
  } catch (err) {
    fs.rmSync(dir, { recursive: true, force: true });
    engine = { signal: 'shadow_failed' };
    log(`tsrs shadow failed: ${err instanceof Error ? err.message : String(err)}`);
    return engine;
  }
  // T3: the bridge. Stubbed in tsrs-bridge.ts; it answers a signal until the addon exists.
  const opened = openTsrsBridge(dir);
  engine = 'bridge' in opened ? { dir, bridge: opened.bridge } : { signal: opened.signal };
  if ('signal' in engine) log(`tsrs engine: not used (${engine.signal})`);
  return engine;
}
