/**
 * The bridge to the native checker the tsrs engine asks its types of: the
 * addon's `open` / `rebuild` / `call` (crates/tsrs-bridge `engine.rs`), one
 * program over the shadow, one generation alive at a time.
 *
 * Every call answers or names a signal. A signal is thrown as
 * `TypeEngineFallback`: the question it was raised in is read again on
 * TypeScript 6 (`answerQuestion`), or, when it leaves the engine unusable, the
 * whole request is (`answerOnTsrs`).
 */

import { tsrsAddonStatus, type TsrsAddon } from './tsrs-addon.js';
import type { BridgeStats } from './tsrs-diagnostics.js';

/** A named reason to leave the request on TypeScript 6. */
export class TypeEngineFallback extends Error {
  constructor(readonly signal: string) {
    super(`tsrs engine fell back: ${signal}`);
    this.name = 'TypeEngineFallback';
  }
}

type Native = Required<Pick<TsrsAddon, 'flagTable' | 'open' | 'rebuild' | 'call' | 'close'>> & Pick<TsrsAddon, 'stats'>;

/**
 * Programs one engine builds before the sidecar closes it and opens a fresh one, at the next request
 * (`TsrsFacade.restartAtCap`); `CARRICK_TSRS_BUILD_CAP` overrides it (tests). Measured on a golden-a service's
 * infer, 50 requests in one process (carrick#5442): after the engine freed its recipes and the facade its
 * objects, the process grows 15 MB per request (4 programs each, about 3.8 MB per program), against 9.4 GB
 * after 35 requests before. A cap of 40 programs (restarts every 10 requests) gave the same slope, so that
 * growth is not in the engine and a restart gives no memory back. The cap is therefore a bound on the
 * engine's own per-program tables (not a memory valve): 500 programs is about 125 such requests, and a scan
 * sends one infer per process.
 */
export const DEFAULT_BUILD_CAP = 500;

export function buildCap(env: NodeJS.ProcessEnv = process.env): number {
  const set = Number(env.CARRICK_TSRS_BUILD_CAP);
  return Number.isInteger(set) && set > 0 ? set : DEFAULT_BUILD_CAP;
}

/** Single-bit flag names and values per flag enum, as tsrs numbers them. */
export type FlagTable = Record<'TypeFlags' | 'ObjectFlags' | 'SymbolFlags' | 'TypeFormatFlags' | 'NodeBuilderFlags', Record<string, number>>;

function answer<T>(json: string): T {
  const parsed = JSON.parse(json) as { ok?: T; signal?: string };
  if (parsed.signal !== undefined) throw new TypeEngineFallback(parsed.signal);
  return parsed.ok as T;
}

/** The open bridge: the shadow's program on the tsrs crates. */
export class TsrsBridge {
  readonly flags: FlagTable;
  private gen: number;
  private built = 1;
  /** The sidecar's clock around each native call, by raw method name. */
  private readonly clock = new Map<string, { count: number; ns: bigint }>();

  constructor(
    private readonly native: Native,
    readonly shadowDir: string,
    /** TypeScript 6's default library as JSON (file name to text): the engine reads it where it differs from tsrs's own. */
    private readonly libs: string
  ) {
    this.flags = JSON.parse(native.flagTable()) as FlagTable;
    this.gen = answer<number>(native.open(shadowDir, libs));
  }

  /** The current program generation. */
  generation(): number {
    return this.gen;
  }

  /** Programs the engine open now has built (the first one counts). */
  builds(): number {
    return this.built;
  }

  /** Close the engine and open a fresh one over the same shadow: its first generation, no handle kept. */
  reopen(): number {
    this.gen = answer<number>(this.native.open(this.shadowDir, this.libs));
    this.built = 1;
    return this.gen;
  }

  /** A new generation: the shadow with `overlay` (shadow path to text) in place of those files. */
  rebuild(overlay: Record<string, string>): number {
    this.gen = answer<number>(this.native.rebuild(JSON.stringify(overlay)));
    this.built += 1;
    return this.gen;
  }

  /** One checker call; arguments and answer are the engine's JSON shapes. */
  call<T>(method: string, args: unknown[]): T {
    const started = process.hrtime.bigint();
    try {
      return answer<T>(this.native.call(method, JSON.stringify(args)));
    } finally {
      const row = this.clock.get(method) ?? { count: 0, ns: 0n };
      row.count += 1;
      row.ns += process.hrtime.bigint() - started;
      this.clock.set(method, row);
    }
  }

  /** The session's counters, or undefined from an addon that does not count. */
  stats(): BridgeStats | undefined {
    const json = this.native.stats?.();
    const parsed = json === undefined ? null : (JSON.parse(json) as BridgeStats | null);
    if (parsed === null) return undefined;
    const methods = [...this.clock].map(([m, r]) => ({ m, count: r.count, us: Number(r.ns / 1000n) })).sort((a, b) => b.us - a.us);
    return { ...parsed, js: { calls: methods.reduce((n, r) => n + r.count, 0), us: methods.reduce((n, r) => n + r.us, 0), methods } };
  }

  close(): void {
    this.native.close();
  }
}

/**
 * Open the bridge on the shadow at `shadowDir`, or the signal that says why it
 * cannot be opened.
 */
export function openTsrsBridge(
  shadowDir: string,
  libs: ReadonlyMap<string, string>,
  status = tsrsAddonStatus()
): { bridge: TsrsBridge } | { signal: string } {
  if (!status.available) return { signal: status.signal };
  const a = status.addon;
  if (!a.flagTable || !a.open || !a.rebuild || !a.call || !a.close) return { signal: 'addon_without_bridge' };
  try {
    return { bridge: new TsrsBridge(a as Native, shadowDir, JSON.stringify(Object.fromEntries(libs))) };
  } catch (err) {
    return { signal: err instanceof TypeEngineFallback ? err.signal : 'bridge_open_failed' };
  }
}
