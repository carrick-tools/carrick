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
 * it, so it ends where the next one starts. `line` is 0-based, as an editor
 * counts; the binary's lines are 1-based.
 */
export function functionAt(result: CheckResult, line: number): NewFunction | null {
  let found: NewFunction | null = null;
  for (const made of result.recheck?.new_functions ?? []) {
    if (made.line > line + 1) continue;
    if (found === null || made.line > found.line) found = made;
  }
  return found;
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
  options: { exists?: (target: string) => boolean } = {},
): SimilarAnswer {
  const recheck = result?.recheck;
  if (!result || result.error || !recheck) return answerWith("unavailable");
  // A probe that stopped short (deferred, out of time, read model rebuilding) did not look: that is no answer, not "nothing new".
  if (recheck.ran === "none" && (recheck.deferred || recheck.deadline || recheck.rebuilding)) return answerWith("unavailable");
  const made = functionAt(result, line);
  if (made === null) return answerWith("not_new");
  const similar = (made.similar ?? []).slice(0, MAX_SIMILAR).map((row): SimilarRow => {
    const found = candidatePath(result, row, options.exists);
    return found === undefined ? row : { ...row, path: found };
  });
  const place = { name: made.name, line: made.line };
  return similar.length === 0 ? { function: place, similar, reason: "none" } : { function: place, similar };
}
