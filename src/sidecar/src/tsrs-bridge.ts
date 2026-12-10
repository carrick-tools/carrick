/**
 * The bridge to the native checker the tsrs engine asks its types of.
 *
 * NOT BUILT YET. This file is the one call site `tsrs-shadow.ts` opens the
 * bridge through, so the ticket that adds the napi addon (T3 of the tsrs infer
 * plan) replaces `openTsrsBridge`'s body and the `TsrsBridge` type, and nothing
 * else here. Until then the engine has no checker: every `infer` stays on the
 * TypeScript 6 path.
 */

/** What the engine asks the native checker through. T3 defines it. */
export type TsrsBridge = never;

/**
 * Open the bridge on the shadow at `shadowDir`, or `undefined` (with the
 * signal that says why) when it cannot be opened.
 */
export function openTsrsBridge(_shadowDir: string): { bridge: TsrsBridge } | { signal: string } {
  return { signal: 'bridge_not_built' };
}
