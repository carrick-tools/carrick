// What an edit gets when a function it added may already exist in the index
// (carrick-cloud#3490). The binary decides (`recheck.new_functions[].similar`,
// `docs/local-mode-output.md`); this renders it, once per function per session.
// The wording is frozen with the measured block, so a change to it is a change
// to what an agent was measured on.

import path from "node:path";
import type { CheckResult, SimilarFunction } from "../contract.ts";
import { fileOf, isAdded } from "./added.ts";
import type { Added } from "./added.ts";

/**
 * One new function's block: its text, the session key to claim on delivery,
 * its name, and the edited file as the agent's `cwd` sees it (for the
 * left-out sentence). `sameName`: the `name` lines this block's same-named
 * rows say in its place (`same-name-gate.ts`), printed only when the size
 * cap leaves the block out.
 */
export type SimilarBlock = { text: string; key: string; name: string; file: string; sameName?: string[] };

/** What one answer's similar blocks need to print. */
export type SimilarLines = { blocks: SimilarBlock[] };

/** A part of one hook result: a line of words, or a similar block that may be left out. */
export type HookPart = string | SimilarBlock;

/**
 * The most UTF-8 bytes one hook result may hold (carrick#5172). Measured over
 * 3,173 Carrick results in saved transcripts: the largest delivered whole was
 * 9,881 characters; the smallest one swapped for a "<persisted-output>" stub
 * was 10,076. Bytes are never fewer than characters, so the cap holds in either
 * unit, and the margin covers the JSON escaping.
 */
export const HOOK_TEXT_CAP_BYTES = 9_000;

/** Names the left-out sentence lists before "and N more". */
const LEFT_OUT_NAMES = 5;

const bytes = (text: string): number => Buffer.byteLength(text, "utf8");

/** The sentence that stands for whole blocks left out; its bytes count against the cap. */
function leftOutSentence(left: readonly SimilarBlock[]): string {
  const files = [...new Set(left.map((block) => block.file))];
  const names = left.slice(0, LEFT_OUT_NAMES).map((block) => `\`${block.name}\``).join(", ");
  const more = left.length > LEFT_OUT_NAMES ? ` and ${left.length - LEFT_OUT_NAMES} more` : "";
  const commands = files.map((file) => `\`carrick check ${file} --recheck --no-rescan --json\``).join(", ");
  const one = left.length === 1;
  return (
    `Carrick: ${left.length} more new ${one ? "function" : "functions"} in ${files.join(", ")} may already exist: ${names}${more}. ` +
    `${one ? "Its list was" : "Their lists were"} left out to keep this message under the hook size limit; ${commands} lists ${one ? "it" : "them"} under \`recheck.new_functions[].similar\`.`
  );
}

/**
 * The one join of a hook result's parts. Every string part comes first, in
 * order and never cut; the similar blocks follow; when the whole is over
 * `HOOK_TEXT_CAP_BYTES`, the last blocks are left out whole (never trimmed:
 * their wording is frozen) and one sentence names them. A block left out stays
 * claimed: that sentence is its delivery.
 */
export function fitHookText(parts: readonly HookPart[], log: (...parts: string[]) => void = () => {}): string {
  const words = parts.filter((part): part is string => typeof part === "string");
  const blocks = parts.filter((part): part is SimilarBlock => typeof part !== "string");
  const join = (kept: readonly SimilarBlock[], left: readonly SimilarBlock[]): string =>
    [
      ...words,
      ...kept.map((block) => block.text),
      // A block left out takes its same-name rows with it: their `name` lines stand in.
      ...left.flatMap((block) => block.sameName ?? []),
      ...(left.length > 0 ? [leftOutSentence(left)] : []),
    ].join("\n\n");
  let text = join(blocks, []);
  if (blocks.length === 0 || bytes(text) <= HOOK_TEXT_CAP_BYTES) return text;
  for (let kept = blocks.length - 1; kept >= 0; kept--) {
    text = join(blocks.slice(0, kept), blocks.slice(kept));
    if (bytes(text) <= HOOK_TEXT_CAP_BYTES) return text;
  }
  log(`hook text over cap: ${bytes(text)}`);
  return text;
}

/** Longest signature and intent a row prints. */
const SIGNATURE_CAP = 160;
export const INTENT_CAP = 200;

/** The session key of a new function: the edited file and its name. */
export function similarKey(result: CheckResult, relative: string, name: string): string {
  return `lead::${result.repo ?? ""}::${result.file ?? relative}::${name}`;
}

/**
 * Where a row is, read from the agent's folder `cwd`. `row.repo` is a checkout
 * folder name or an indexed repo name, never a path; `ownRoot` is the edited
 * repo's root. A row in another repo is named, and one whose repo has no
 * checkout here says so. Without a `cwd` the text is the older repo-relative one.
 */
function where(row: SimilarFunction, ownRepo: string | null, ownRoot: string | null, cwd: string | null): string {
  const other = ownRepo !== null && row.repo !== ownRepo;
  if (cwd === null || ownRoot === null) return other ? `${row.repo}/${row.file}:${row.line}` : `${row.file}:${row.line}`;
  if (!other) return `${path.relative(cwd, path.join(ownRoot, row.file))}:${row.line}`;
  if (row.checkout === undefined) {
    return `${row.file}:${row.line} in repo ${row.repo}, which is not checked out on this machine`;
  }
  return `${path.relative(cwd, path.join(row.checkout, row.file))}:${row.line} in repo ${row.repo}`;
}

/**
 * One line: every run of whitespace (newlines included) becomes one space, then
 * the first `cap` characters, never splitting a surrogate pair; a cut text ends
 * in "...".
 */
export function cut(text: string, cap: number): string {
  const chars = [...text.replace(/\s+/g, " ").trim()];
  return chars.length <= cap ? chars.join("") : `${chars.slice(0, cap).join("")}...`;
}

/** One row; `sameName` marks a row named exactly as the new function (it stands for the `name` line). */
function row(position: number, found: SimilarFunction, place: string, sameName: boolean): string {
  const signature = found.signature ? cut(found.signature, SIGNATURE_CAP) : "";
  const first =
    `${position}. \`${found.name}${signature}\` at ${place} ` +
    `(${found.exported ? "exported" : "not exported"}; called from ${found.called_from} other files${sameName ? "; same name" : ""})`;
  return found.intent ? `${first}\n   ${cut(found.intent, INTENT_CAP)}` : first;
}

/**
 * One block for each function this edit added (`added`, `isAdded`: the
 * binary's list also holds functions the index is merely behind on) that has
 * similar rows and has not been shown (`isNew`). The score goes to the log,
 * never into the text.
 */
export function similarLines(
  result: CheckResult,
  relative: string,
  cwd: string | null,
  isNew: (key: string) => boolean,
  log: (...parts: string[]) => void = () => {},
  added?: Added,
  edited?: string,
): SimilarLines {
  const out: SimilarLines = { blocks: [] };
  if (result.error) return out;
  const ownRepo = result.repo ? path.basename(result.repo) : null;
  const ownRoot = result.repo ?? null;
  for (const made of result.recheck?.new_functions ?? []) {
    const rows = made.similar ?? [];
    if (rows.length === 0) continue;
    if (added === undefined && ownRoot === null) continue;
    if (!isAdded(added, fileOf(ownRoot ?? "", result.file ?? relative), made.name, made.line)) continue;
    const key = similarKey(result, relative, made.name);
    if (out.blocks.some((block) => block.key === key) || !isNew(key)) continue;
    // The edited file as the agent's `cwd` sees it. `result.repo` is the main checkout; in a linked
    // worktree the file is under the worktree, so the absolute path of the edit wins when the caller has it.
    const file =
      cwd !== null && edited !== undefined
        ? path.relative(cwd, edited)
        : cwd === null || ownRoot === null
          ? relative
          : path.relative(cwd, path.join(ownRoot, result.file ?? relative));
    const text = (
      [
        `Carrick: \`${made.name}\` may already exist. Existing functions that could do this job:`,
        ...rows.map((found, at) => row(at + 1, found, where(found, ownRepo, ownRoot, cwd), found.name === made.name)),
        "If one does the job, call it (export or move it if needed) and delete yours. If none does, keep yours.",
      ].join("\n")
    );
    out.blocks.push({ text, key, name: made.name, file });
    log(
      `similar ${relative}::${made.name} -> ${rows.map((found) => `${found.file}:${found.line}=${found.score}`).join(" ")}`,
    );
  }
  return out;
}
