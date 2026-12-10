/**
 * The bridge to the native checker the tsrs engine asks its types of: the
 * addon's `open` / `rebuild` / `call` (crates/tsrs-bridge `engine.rs`), one
 * program over the shadow, one generation alive at a time.
 *
 * Every call answers or names a signal. A signal is thrown as
 * `TypeEngineFallback`, which `handleInfer` catches to answer the whole
 * request on the TypeScript 6 path (READY-tsrs-infer D5): never per item.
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

  constructor(
    private readonly native: Native,
    readonly shadowDir: string
  ) {
    this.flags = JSON.parse(native.flagTable()) as FlagTable;
    this.gen = answer<number>(native.open(shadowDir));
  }

  /** The current program generation. */
  generation(): number {
    return this.gen;
  }

  /** A new generation: the shadow with `overlay` (shadow path to text) in place of those files. */
  rebuild(overlay: Record<string, string>): number {
    this.gen = answer<number>(this.native.rebuild(JSON.stringify(overlay)));
    return this.gen;
  }

  /** One checker call; arguments and answer are the engine's JSON shapes. */
  call<T>(method: string, args: unknown[]): T {
    return answer<T>(this.native.call(method, JSON.stringify(args)));
  }

  /** The session's counters, or undefined from an addon that does not count. */
  stats(): BridgeStats | undefined {
    const json = this.native.stats?.();
    const parsed = json === undefined ? null : (JSON.parse(json) as BridgeStats | null);
    return parsed ?? undefined;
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
  status = tsrsAddonStatus()
): { bridge: TsrsBridge } | { signal: string } {
  if (!status.available) return { signal: status.signal };
  const a = status.addon;
  if (!a.flagTable || !a.open || !a.rebuild || !a.call || !a.close) return { signal: 'addon_without_bridge' };
  try {
    return { bridge: new TsrsBridge(a as Native, shadowDir) };
  } catch (err) {
    return { signal: err instanceof TypeEngineFallback ? err.signal : 'bridge_open_failed' };
  }
}
