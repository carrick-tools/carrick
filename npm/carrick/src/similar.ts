// `carrick/similar`: the existing functions a new function may already exist as
// (carrick#5273). An editor asks for it on demand, with the cursor in a function
// written since the last index.
//
// The answer is the one the edit hook prints, read from the same field of the
// same call: `check <file> --recheck --no-rescan --json`,
// `recheck.new_functions[].similar`. Nothing is ranked or re-derived here.

import path from "node:path";
import { resolveCounterpart } from "./diagnostics.ts";
import type { CheckResult, NewFunction, SimilarFunction } from "./contract.ts";

/** Most candidates an answer carries; the binary already caps its list at six. */
export const MAX_SIMILAR = 6;

/**
 * Why an answer holds no candidates. `not_new`: the position is in no function
 * written since the index. `none`: it is in one, and nothing in the index looks
 * like it. `unsaved`: the open text is not the file on disk, which is what the
 * lookup reads. `unavailable`: no answer to give (no index, no re-check, the
 * binary did not answer, or this channel does not take the request).
 */
export type SimilarReason = "not_new" | "none" | "unsaved" | "unavailable";

/** A candidate as the binary states it, with where it is on this disk when it is. */
export type SimilarRow = SimilarFunction & { path?: string };

/** The wire answer of `carrick/similar`. */
export type SimilarAnswer = {
  function: { name: string; line: number } | null;
  similar: SimilarRow[];
  reason?: SimilarReason;
};

export const answerWith = (reason: SimilarReason): SimilarAnswer => ({ function: null, similar: [], reason });

/**
 * The new function a position is in: the nearest one that starts at or above
 * it. `ends` gives the last line of the function that starts at a line (both
 * 1-based), read from the file's own syntax: a position past that end is in
 * some other, older function, and is in no new one. Without an end for it, the
 * function runs to where the next new one starts. `line` is 0-based, as an
 * editor counts; the binary's lines are 1-based.
 */
export function functionAt(result: CheckResult, line: number, ends?: ReadonlyMap<number, number>): NewFunction | null {
  let found: NewFunction | null = null;
  for (const made of result.recheck?.new_functions ?? []) {
    if (made.line > line + 1) continue;
    if (found === null || made.line > found.line) found = made;
  }
  if (found === null) return null;
  const end = ends?.get(found.line);
  return end !== undefined && line + 1 > end ? null : found;
}

/**
 * The last line (1-based) of the outermost declaration that starts on each of
 * `starts`, from `text`'s syntax. A start no declaration begins on is left out.
 * The compiler is loaded here, on the first ask: the server does not pay for it
 * at start-up.
 */
export async function endLines(file: string, text: string, starts: readonly number[]): Promise<Map<number, number>> {
  const out = new Map<number, number>();
  if (starts.length === 0) return out;
  const ts = (await import("typescript")).default;
  const source = ts.createSourceFile(file, text, ts.ScriptTarget.Latest, true);
  const wanted = new Set(starts);
  const lineOf = (position: number): number => source.getLineAndCharacterOfPosition(position).line + 1;
  const visit = (node: import("typescript").Node): void => {
    const start = lineOf(node.getStart(source));
    if (wanted.has(start) && !out.has(start)) out.set(start, lineOf(node.end));
    // A class or a namespace starts above its members: look inside for the starts still wanted.
    if (out.size < wanted.size) node.forEachChild(visit);
  };
  source.forEachChild(visit);
  return out;
}

/** The candidate's file on this disk, or undefined when this machine does not hold it. */
function candidatePath(result: CheckResult, row: SimilarFunction, exists: ((target: string) => boolean) | undefined): string | undefined {
  // As the hook reads it: a row in the edited repo sits under that repo's root, any other under its own checkout.
  const own = result.repo ? path.basename(result.repo) === row.repo : false;
  const repo = own ? result.repo : (row.checkout ?? null);
  return resolveCounterpart({ role: "similar", repo, file: row.file }, exists) ?? undefined;
}

/**
 * The answer for a position, from one `--recheck --no-rescan` check answer.
 * `null` is no answer at all (the binary failed or printed nothing).
 */
export function similarAt(
  result: CheckResult | null,
  line: number,
  options: { exists?: (target: string) => boolean; ends?: ReadonlyMap<number, number> } = {},
): SimilarAnswer {
  const recheck = result?.recheck;
  if (!result || result.error || !recheck) return answerWith("unavailable");
  // The list of new functions is read before any re-scan, so a call asked not to scan (`deferred`, which
  // `--no-rescan` always is for an edited file) still carries it. Only a probe that ran out of time or met a read
  // model being rebuilt, and so carries no list, did not look: that is no answer, not "nothing new".
  if (recheck.new_functions === undefined && recheck.ran === "none" && (recheck.deadline || recheck.rebuilding)) return answerWith("unavailable");
  const made = functionAt(result, line, options.ends);
  if (made === null) return answerWith("not_new");
  const similar = (made.similar ?? []).slice(0, MAX_SIMILAR).map((row): SimilarRow => {
    const found = candidatePath(result, row, options.exists);
    return found === undefined ? row : { ...row, path: found };
  });
  const place = { name: made.name, line: made.line };
  return similar.length === 0 ? { function: place, similar, reason: "none" } : { function: place, similar };
}
