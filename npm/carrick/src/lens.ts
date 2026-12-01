// Code lenses: the one place a person sees what Carrick knows without asking.
//
// carrick#880, and the design record of 2026-09-09, candidate 1. Humans only:
// an agent cannot invoke a lens, so nothing here reaches the agent channel and
// the whole of it is judged as an editor surface.
//
// ZERO SUPPRESSION is the rule the rest of this file exists to keep. A laptop
// index holds facts only, so a route with no indexed consumer is the ordinary
// state and not a finding: a lens reading "0 consumers" would say "nobody calls
// this" where it means "not indexed here". So a lens is rendered only where the
// index holds at least one counterpart or one non-compatible verdict for that
// row, and the boundary answers the question of why the others are bare. The
// general form of the rule, from the same record: nothing states a number it
// cannot attribute.
//
// A candidate row produces no lens at all. Candidates are the model's reading
// and cannot reach a laptop index today; when they can, they are counted in a
// clause of their own and never inside the mismatch count, because the mismatch
// count is the number a person acts on.
//
// The lens command carries the boundary in its arguments rather than in a
// tooltip: `vscode-languageclient`'s `asCommand` copies title, command and
// arguments and drops everything else, so a tooltip set here would never reach
// a VS Code user. The extension shows those lines when the lens is clicked, and
// the status bar item from carrick#879 is where the boundary lives for a person
// the rest of the time.

import {
  isCandidate,
  type CheckItem,
  type CheckResult,
  type Counterpart,
  type UseCaller,
} from "./contract.ts";
import { boundaryFor } from "./render.ts";
import {
  isMismatch,
  lineSpan,
  MAX_PER_FILE,
  resolveCounterpart,
  type LineText,
} from "./diagnostics.ts";
import { DEFAULT_SURFACES, type Surfaces } from "./surfaces.ts";

/** The command a client invokes when a lens is clicked. */
export const SHOW_COUNTERPARTS = "carrick.showCounterparts";

export type LensCommand = {
  title: string;
  command: string;
  arguments?: unknown[];
};

export type CodeLens = {
  range: ReturnType<typeof lineSpan>;
  command?: LensCommand;
};

/** What the command is handed: enough to list the other side and open it. */
export type CounterpartList = {
  /** The row's own operation, e.g. `GET /api/users/:id`. */
  operation: string;
  /**
   * The clicked lens's own title, which the picker shows as its placeholder.
   * Optional on the wire: a client reads it when present and keeps its own
   * fallback when an older server sends none (carrick#5243).
   */
  title?: string;
  /** Absolute paths, already checked to exist, one per site. */
  sites: Array<{
    role: string;
    service: string | null;
    /** Absolute; null when the counterpart is not on this disk. */
    path: string | null;
    line: number | null;
  }>;
  /** The service's boundary lines, so an empty list reads correctly. */
  boundary: string[];
};

export type LensOptions = {
  /** Injectable for tests. */
  exists?: (target: string) => boolean;
  surfaces?: Surfaces;
  /** The client's workspace root; counterpart paths come back in its spelling (carrick#925). */
  root?: string;
  /** The checked file (absolute) and a reader of its text: the lens spans the row's line (carrick#922). */
  file?: string;
  lineText?: LineText;
};

/**
 * How many of the other side there are, in the word for what they are.
 *
 * One role gets its own noun; a mixed row gets the neutral one. Nothing here
 * can render a zero: the caller has already decided there is something to say.
 */
function counterpartClause(counterparts: Counterpart[]): string {
  const roles = new Set(counterparts.map((counterpart) => counterpart.role));
  const count = counterparts.length;
  const plural = count === 1 ? "" : "s";
  if (roles.size === 1 && roles.has("consumer")) return `${count} consumer${plural}`;
  if (roles.size === 1 && roles.has("producer")) return `${count} producer${plural}`;
  if (roles.size === 1 && roles.has("peer")) return `${count} service${plural} on the same contract`;
  return `${count} counterpart${plural}`;
}

function operationOf(item: CheckItem): string {
  return [item.method, item.path].filter(Boolean).join(" ") || item.kind;
}

function count(total: number, noun: string): string {
  return `${total} ${noun}${total === 1 ? "" : "s"}`;
}

function otherServices(services: string[]): string {
  return count(new Set(services).size, "other service");
}

/**
 * The lenses the `uses` block earns: a function or a type that code in ANOTHER
 * service depends on. It is the answer the hook renders from, so nothing is
 * re-derived here. Same-service callers are left to the editor's own
 * references, and a lens that would say zero is never built.
 *
 * At most `MAX_PER_FILE` of them (the diagnostics budget, carrick#878): a file
 * that more than that depend on keeps the ones with the most other-service
 * callers, ties by line, so the lens a person would act on first survives.
 */
function usesLenses(
  result: CheckResult,
  boundary: string[],
  options: LensOptions,
): CodeLens[] {
  const uses = result.uses;
  if (!uses) return [];
  const { exists, root } = options;
  const span = (line: number) =>
    lineSpan(options.file ?? "", line, undefined, options.file ? options.lineText : undefined);
  const lenses: Array<{ weight: number; line: number; lens: CodeLens }> = [];
  const site = (role: string, service: string, file: string, line: number) => ({
    role,
    service,
    path: resolveCounterpart({ role, file, repo: result.repo }, exists, root),
    line: line || null,
  });
  for (const fn of uses.functions ?? []) {
    if (!fn.line) continue;
    const others: UseCaller[] = (fn.callers ?? []).filter((caller) => caller.service !== result.service);
    if (others.length === 0) continue;
    // `callers` lists at most 20, so a longer total may hide more other-service
    // callers: the count is then a floor.
    const clipped = (fn.callers ?? []).length < fn.callers_total;
    const title = clipped
      ? `at least ${count(others.length, "caller")} in other services`
      : `${count(others.length, "caller")} in ${otherServices(others.map((c) => c.service))}`;
    const list: CounterpartList = {
      operation: fn.name,
      title,
      sites: others.map((c) => site("caller", c.service, c.file, c.line)),
      boundary,
    };
    lenses.push({
      weight: others.length,
      line: fn.line,
      lens: { range: span(fn.line), command: { title, command: SHOW_COUNTERPARTS, arguments: [list] } },
    });
  }
  for (const type of uses.types ?? []) {
    if (!type.line) continue;
    const others = (type.operations ?? []).filter((operation) => operation.service !== result.service);
    if (others.length === 0) continue;
    const title = `${others.length === 1 ? "1 route or call" : `${others.length} routes or calls`} in ${otherServices(others.map((o) => o.service))}`;
    const list: CounterpartList = {
      operation: type.symbol,
      title,
      sites: others.map((o) => site(o.kind, o.service, o.file, o.line)),
      boundary,
    };
    lenses.push({
      weight: others.length,
      line: type.line,
      lens: {
        range: span(type.line),
        command: {
          title,
          command: SHOW_COUNTERPARTS,
          arguments: [list],
        },
      },
    });
  }
  return lenses
    .sort((a, b) => b.weight - a.weight || a.line - b.line)
    .slice(0, MAX_PER_FILE)
    .map((one) => one.lens);
}

/**
 * One lens per row that the index knows something actionable about.
 *
 * Never one per line of a handler, never one for a row whose line the payload
 * did not state, and never one that would have to say zero.
 */
export function toCodeLenses(
  result: CheckResult,
  options: LensOptions = {},
): CodeLens[] {
  const surfaces = options.surfaces ?? DEFAULT_SURFACES;
  if (!surfaces.codeLens) return [];
  if (result.error) return [];

  const exists = options.exists;
  // `carrick.boundary` off takes the boundary off this surface too, or the
  // switch would only half work.
  const boundary = surfaces.boundary ? boundaryFor(result) : [];
  const lenses: CodeLens[] = [];
  for (const item of result.items ?? []) {
    // A row the model alone states informs a pull surface and asserts nothing
    // on a pushed one. A lens is rendered without being asked for, so no.
    if (isCandidate(item)) continue;
    if (typeof item.line !== "number") continue;
    const counterparts = item.counterparts ?? [];
    const mismatch = isMismatch(item);
    if (counterparts.length === 0 && !mismatch) continue;

    const clauses: string[] = [];
    if (counterparts.length > 0) clauses.push(counterpartClause(counterparts));
    // One row carries one verdict, so the count is one or none. It is stated as
    // a count anyway, because it is the number a person acts on and the clause
    // has to stay countable when candidates gain one of their own.
    if (mismatch) clauses.push("1 mismatch");

    const title = clauses.join(", ");
    const payload: CounterpartList = {
      operation: operationOf(item),
      title,
      sites: counterparts.map((counterpart) => ({
        role: counterpart.role,
        service: counterpart.service ?? null,
        path: resolveCounterpart(counterpart, exists, options.root),
        line: counterpart.line ?? null,
      })),
      boundary,
    };
    lenses.push({
      range: lineSpan(options.file ?? "", item.line, item.col, options.file ? options.lineText : undefined),
      command: {
        title,
        command: SHOW_COUNTERPARTS,
        arguments: [payload],
      },
    });
  }
  if (surfaces.callersLens) lenses.push(...usesLenses(result, boundary, options));
  return lenses;
}
