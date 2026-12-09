// Whether a `name` line is said (dogfood fix F1, 2026-12-09). The fact file
// knows only that another file declares a function of the same name; whether
// the two do the same job is the re-check's similar-function answer
// (`recheck.new_functions[].similar`, carrick-match's ranker), the one answer
// the "may already exist" block prints. No second likeness is built here and
// nothing is fetched: the answer is the probe's, already in hand.
//
// A pending line whose declaration the answer does not list is silent: the
// job differs. One it lists is said by the block when the block for that
// function prints in the same result (the row is marked there as same-named),
// and as a line, with what the function does, only when it does not: the
// block was said earlier in this session, or the hook's size cap leaves it out
// (`fitHookText` then prints the line in its place). When there is no answer
// for the function (no probe answer, or the binary does not list the function
// as new: a test file, a file no service reads), nothing was compared, and the
// line is kept with a label saying so: of 30 such lines read from our
// transcripts (9 Nov to 9 Dec), one named a real twin (carrick#5367).

import path from "node:path";
import type { CheckResult, SimilarFunction } from "../contract.ts";
import type { FactOutcome } from "../facts/lines.ts";
import { MAX_NAME_FAILURES } from "../facts/lines.ts";
import type { NameCandidate } from "../facts/rules/same-name.ts";
import { cut, INTENT_CAP } from "./similar.ts";
import type { SimilarBlock } from "./similar.ts";

/** The stop word for a same-named declaration the similar answer does not list. */
export const OTHER_JOB = "other_job";

/**
 * What `result`'s similar answer says of the declaration `candidate` names:
 * `listed` with its row (same name, same repo-relative file, and the same
 * repo by the fact file's name for it or its checkout folder's), `other`
 * when the answer for the added function leaves it out, `unanswered` when
 * there is no answer for that function at all.
 */
export function sameJobRow(
  result: CheckResult | null,
  candidate: NameCandidate,
): { kind: "listed"; row: SimilarFunction } | { kind: "other" } | { kind: "unanswered" } {
  if (!result || result.error) return { kind: "unanswered" };
  const made = (result.recheck?.new_functions ?? []).find((found) => found.name === candidate.name);
  if (made === undefined) return { kind: "unanswered" };
  const repo = candidate.repo.toLowerCase();
  const folder = path.basename(candidate.top).toLowerCase();
  const row = (made.similar ?? []).find(
    (found) => found.name === candidate.name && found.file === candidate.file && (found.repo.toLowerCase() === repo || found.repo.toLowerCase() === folder),
  );
  return row === undefined ? { kind: "other" } : { kind: "listed", row };
}

/** The `name` line when nothing compared the two functions. */
export function uncomparedLine(candidate: NameCandidate): string {
  return `${candidate.text} (same name; what the two do was not compared)`;
}

/** The `name` line with what the declaration does, when the index says. */
export function sameJobLine(candidate: NameCandidate, row: SimilarFunction): string {
  return row.intent ? `${candidate.text}; it may do the same job: ${cut(row.intent, INTENT_CAP)}` : `${candidate.text}; it may do the same job`;
}

/**
 * The `name` lines to print now from `pending` (`FactOutcome.sameName`), at
 * most `limit`, one per key, each claimed in `claims` once said. `resultOf`
 * gives the probe answer for an edited file (as `factLines` was given it);
 * `blockOf` the similar block printed in this result for that file and
 * function name, if any: a line its block holds is not printed, and is set
 * as the block's `sameName` for when the size cap leaves the block out.
 * A candidate whose check fails counts in `stops`; after
 * `MAX_NAME_FAILURES` failures no more checks run.
 */
export function sameNameGate(
  pending: readonly NameCandidate[],
  options: {
    resultOf: (edited: string) => CheckResult | null;
    blockOf: (edited: string, name: string) => SimilarBlock | null;
    limit: number;
    now: number;
    claims: FactOutcome["claims"];
    stops?: Record<string, number>;
  },
): { lines: string[]; used: string[] } {
  const lines: string[] = [];
  const used: string[] = [];
  const done = new Set<string>();
  const stop = (word: string): void => {
    if (options.stops) options.stops[word] = (options.stops[word] ?? 0) + 1;
  };
  let failed = 0;
  for (const candidate of pending) {
    if (done.has(candidate.key) || candidate.key in options.claims) continue;
    const answer = sameJobRow(options.resultOf(candidate.edited), candidate);
    if (answer.kind === "other") {
      stop(OTHER_JOB);
      continue;
    }
    if (failed >= MAX_NAME_FAILURES) break;
    const held = candidate.holds?.() ?? null;
    if (held !== null) {
      failed += 1;
      stop(typeof held === "string" ? held : "peer_changed");
      continue;
    }
    done.add(candidate.key);
    const text = answer.kind === "listed" ? sameJobLine(candidate, answer.row) : uncomparedLine(candidate);
    const block = answer.kind === "listed" ? options.blockOf(candidate.edited, candidate.name) : null;
    if (block !== null) {
      // The block says it, its row marked; the line stands in only if the cap leaves the block out.
      block.sameName = [...(block.sameName ?? []), text];
      continue;
    }
    if (lines.length >= options.limit) continue;
    lines.push(text);
    used.push(candidate.key);
    options.claims[candidate.key] = { at: options.now, named: candidate.named };
  }
  return { lines, used };
}
