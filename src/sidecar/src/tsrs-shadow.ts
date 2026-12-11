/**
 * The tsrs engine's shadow: under `CARRICK_TYPE_ENGINE=tsrs`, the first
 * `infer` of a process writes the shadow of its program (held-shadow.ts) in
 * process, into a directory under the temp folder that the process deletes when
 * it exits, then opens the bridge on it. The scanner ends an engine process by
 * killing it as often as by `shutdown`, and a kill runs no exit handler, so a
 * process that starts a shadow first removes the shadows of processes that are
 * gone (`sweepDeadShadows`): a kill leaves at most one shadow until the next
 * one starts. The shadow carries `edits.json`
 * (shadow-edits.ts), the map the bridge reads positions through.
 *
 * Deno projects only. Non-Deno parity was measured on a pnpm workspace
 * service's recorded requests (both checkers over the same shadow): the
 * unwidened pass's reads differ in content (`any` where TypeScript 6 has a
 * Node built-in type, default type arguments printed another way) and tsrs
 * reports diagnostics TypeScript 6 does not, so a project that does not
 * resolve through the Deno module graph answers `not_deno` and stays on
 * TypeScript 6 until those are fixed.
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
import { WriteGuard, processIsRunning } from './capture/index.js';
import { writeShadow } from './held-shadow.js';
import type { ProjectLoader } from './project-loader.js';
import { FALLBACK_PREFIX, keepFallbackResponses } from './tsrs-diagnostics.js';
import { defaultLibraryTexts } from './default-library.js';
import { openTsrsBridge, TypeEngineFallback, type TsrsBridge } from './tsrs-bridge.js';
import { TsrsFacade } from './tsrs/facade.js';

/** The variable that selects the engine. Anything but `tsrs` is the TypeScript 6 path. */
export const TYPE_ENGINE_ENV = 'CARRICK_TYPE_ENGINE';

export function tsrsEngineSelected(): boolean {
  return process.env[TYPE_ENGINE_ENV] === 'tsrs';
}

const SHADOW_PREFIX = 'carrick-tsrs-shadow-';

/** Remove the shadows `carrick-tsrs-shadow-<pid>-*` and saved fall-back responses under `tmp` whose process is gone. */
export function sweepDeadShadows(tmp: string): void {
  for (const name of fs.readdirSync(tmp)) {
    const pid = Number(new RegExp(`^${SHADOW_PREFIX}(\\d+)-`).exec(name)?.[1]);
    if (Number.isInteger(pid) && pid !== process.pid && !processIsRunning(pid)) {
      const left = path.join(tmp, name);
      WriteGuard.of({ dirs: [left] }).remove(left);
    }
    // A saved fall-back response (holds type text) whose process was killed before its exit handler ran.
    const saved = Number(new RegExp(`^${FALLBACK_PREFIX}(\\d+)\\.json$`).exec(name)?.[1]);
    if (Number.isInteger(saved) && saved !== process.pid && !keepFallbackResponses() && !processIsRunning(saved)) {
      const left = path.join(tmp, name);
      WriteGuard.of({ files: [left] }).remove(left);
    }
  }
}

export type Engine = { dir: string; bridge: TsrsBridge; facade: TsrsFacade } | { signal: string };

let engine: Engine | undefined;

/**
 * The engine for this process, started on the first call: the shadow, then the
 * bridge. Later calls answer the same. A `signal` means "stay on TypeScript 6".
 */
export function tsrsEngine(loader: ProjectLoader, log: (message: string) => void): Engine {
  if (engine) {
    if ('facade' in engine) {
      try {
        if (engine.facade.restartAtCap()) log('tsrs engine restarted at its build cap');
      } catch (err) {
        engine = { signal: err instanceof TypeEngineFallback ? err.signal : 'engine_restart_failed' };
      }
    }
    return engine;
  }
  if (!loader.isDenoProject()) return (engine = { signal: 'not_deno' });
  const tmp = fs.realpathSync(os.tmpdir());
  try {
    sweepDeadShadows(tmp);
  } catch {
    // A temp folder that cannot be listed leaves the old shadows; this process's own is still written.
  }
  const { dir, guard } = WriteGuard.scratch(`${SHADOW_PREFIX}${process.pid}-`, tmp);
  // Sync and idempotent: `exit` listeners may not do async work, and a second removal is harmless.
  process.once('exit', () => guard.remove(dir));
  try {
    const started = performance.now();
    const shadow = writeShadow(loader, dir);
    log(`tsrs shadow written: ${dir} (${shadow.own_files.length} own file(s), ${Math.round(performance.now() - started)}ms)`);
  } catch (err) {
    guard.remove(dir);
    engine = { signal: 'shadow_failed' };
    log(`tsrs shadow failed: ${err instanceof Error ? err.message : String(err)}`);
    return engine;
  }
  const opened = openTsrsBridge(dir, defaultLibraryTexts());
  if ('signal' in opened) return (engine = { signal: opened.signal });
  try {
    // The facade remembers the program the shadow was written from: a file whose text a reading replaces is
    // laid over the shadow as a new generation.
    const facade = new TsrsFacade(opened.bridge, loader.getScanRoot(), loader.getProject().getProgram().compilerObject, loader.getProject());
    engine = { dir, bridge: opened.bridge, facade };
  } catch (err) {
    engine = { signal: err instanceof TypeEngineFallback ? err.signal : 'facade_failed' };
  }
  return engine;
}
