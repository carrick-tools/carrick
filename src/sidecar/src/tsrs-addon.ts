/**
 * The tsrs addon: the compiler engine's route to the tsrs crates
 * (`carrick-tsrs.node`, built from crates/tsrs-bridge).
 *
 * The scanner puts the addon's path in `CARRICK_TSRS_ADDON` when a
 * `carrick-tsrs.node` sits beside its own binary. This module loads it only
 * when that variable names a readable file; otherwise it answers with a named
 * signal, never an exception, so a missing or broken addon is a fall-back to
 * the TypeScript path and nothing else (READY-tsrs-infer D5). The checker
 * surface it exports is driven by `tsrs-bridge.ts`.
 */

import * as fs from 'node:fs';

/** The environment variable the scanner sets. */
export const TSRS_ADDON_ENV = 'CARRICK_TSRS_ADDON';

/** Why the addon is not in use. A closed list: the scan summary counts them. */
export type TsrsAddonSignal = 'addon_missing' | 'addon_load_failed';

export type TsrsAddonStatus =
  | { available: true; version: string; addon: TsrsAddon }
  | { available: false; signal: TsrsAddonSignal };

/**
 * What a loaded addon exports. `version()` is the identity every build has;
 * the rest is the bridge (crates/tsrs-bridge `engine.rs`): each returns JSON,
 * `{"ok": ...}` or `{"signal": "<why>"}`.
 */
export interface TsrsAddon {
  version(): string;
  flagTable?(): string;
  open?(shadowDir: string, libs: string): string;
  rebuild?(overlay: string): string;
  call?(method: string, args: string): string;
  close?(): void;
  stats?(): string;
}

/** How the loader reaches the file system and `process.dlopen`; tests replace it. */
export interface TsrsAddonHost {
  isReadableFile(path: string): boolean;
  dlopen(path: string): unknown;
}

const nodeHost: TsrsAddonHost = {
  isReadableFile(path) {
    try {
      fs.accessSync(path, fs.constants.R_OK);
      return fs.statSync(path).isFile();
    } catch {
      return false;
    }
  },
  dlopen(path) {
    const module: { exports: unknown } = { exports: {} };
    process.dlopen(module, path);
    return module.exports;
  },
};

/** The addon `addonPath` names, or the signal saying why there is none. */
export function loadTsrsAddon(
  addonPath: string | undefined,
  host: TsrsAddonHost = nodeHost
): TsrsAddonStatus {
  if (!addonPath || !host.isReadableFile(addonPath)) {
    return { available: false, signal: 'addon_missing' };
  }
  try {
    const exports = host.dlopen(addonPath) as Partial<TsrsAddon> | null;
    const version = typeof exports?.version === 'function' ? exports.version() : undefined;
    if (typeof version !== 'string' || version === '') {
      return { available: false, signal: 'addon_load_failed' };
    }
    return { available: true, version, addon: exports as TsrsAddon };
  } catch {
    return { available: false, signal: 'addon_load_failed' };
  }
}

/** What `init` reports: whether the addon file is there. Never loads it. */
export type TsrsAddonPresence = { available: true } | { available: false; signal: 'addon_missing' };

/**
 * The init answer: only whether `CARRICK_TSRS_ADDON` names a readable file,
 * so a scan on the default engine never maps native code. The load happens in
 * `tsrsAddonStatus`, called by the first infer that selects tsrs.
 */
export function tsrsAddonPresence(
  env: NodeJS.ProcessEnv = process.env,
  host: TsrsAddonHost = nodeHost
): TsrsAddonPresence {
  const addonPath = env[TSRS_ADDON_ENV];
  return addonPath && host.isReadableFile(addonPath)
    ? { available: true }
    : { available: false, signal: 'addon_missing' };
}

let loaded: TsrsAddonStatus | undefined;

/**
 * The status for this process, loaded (dlopen) on the first call and once
 * from the environment: only the infer that selects tsrs calls it. A native
 * module cannot be unloaded, so a second `init` reports the same answer.
 */
export function tsrsAddonStatus(env: NodeJS.ProcessEnv = process.env): TsrsAddonStatus {
  loaded ??= loadTsrsAddon(env[TSRS_ADDON_ENV]);
  return loaded;
}
