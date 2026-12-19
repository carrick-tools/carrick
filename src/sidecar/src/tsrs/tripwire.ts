/**
 * The done test of every compiler-engine action that moves onto tsrs: with
 * `CARRICK_TS6_TRIPWIRE=1`, asking TypeScript 6 for a checker or for a
 * language-service answer throws while the tsrs engine answers a request. A
 * hand-back to TypeScript 6 gives the same answers as tsrs, so equal answers
 * alone do not show that an action moved.
 *
 * It covers the part of a request the facade answers (`answerOnTsrs`). What
 * starts the engine runs before that and still reads TypeScript 6: the shadow's
 * ambient module names come from its checker. So do a question and a request
 * handed back, which the engine's log line counts.
 *
 * With the variable unset nothing is wrapped.
 */

import type { Project, ts } from 'ts-morph';

export const TRIPWIRE_ENV = 'CARRICK_TS6_TRIPWIRE';

/** Thrown where a moved action asked TypeScript 6. Never a hand-back: the request fails with it. */
export class Ts6Tripwire extends Error {
  constructor(what: string) {
    super(`TypeScript 6 was asked in an action the tsrs engine answers: ${what}`);
    this.name = 'Ts6Tripwire';
  }
}

export function tripwireSet(): boolean {
  return process.env[TRIPWIRE_ENV] === '1';
}

/** The program methods that make TypeScript 6's checker. */
const CHECKER_METHODS = ['getTypeChecker', 'getSemanticDiagnostics', 'getDeclarationDiagnostics', 'getGlobalDiagnostics', 'emit'] as const;

/** The language-service methods that read one file's syntax and build no program (ts-morph formats text through them). */
const SYNTAX_ONLY = new Set([
  'getFormattingEditsForDocument',
  'getFormattingEditsForRange',
  'getFormattingEditsAfterKeystroke',
  'getIndentationAtPosition',
  'getSyntacticDiagnostics',
  'cleanupSemanticCache',
  'dispose',
]);

const guarded = new WeakSet<object>();

/** Wrap `methods` of `target` so that each throws while `answering()`, and hand the error to `tripped`. */
function guard(target: object, methods: readonly string[], label: string, answering: () => boolean, tripped: (err: Ts6Tripwire) => void): void {
  if (guarded.has(target)) return;
  guarded.add(target);
  const table = target as Record<string, unknown>;
  for (const name of methods) {
    const original = table[name];
    if (typeof original !== 'function') continue;
    table[name] = (...args: unknown[]) => {
      if (!answering()) return original.apply(target, args);
      const err = new Ts6Tripwire(`${label}.${name}`);
      tripped(err);
      throw err;
    };
  }
}

export function guardProgram(program: ts.Program, answering: () => boolean, tripped: (err: Ts6Tripwire) => void): void {
  guard(program, CHECKER_METHODS, 'program', answering, tripped);
}

export function guardLanguageService(project: Project, answering: () => boolean, tripped: (err: Ts6Tripwire) => void): void {
  const service = project.getLanguageService().compilerObject;
  guard(service, Object.keys(service).filter((name) => !SYNTAX_ONLY.has(name)), 'languageService', answering, tripped);
}
