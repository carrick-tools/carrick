// A function the edit added whose name is already declared in another file
// (`k: "name"` rows). Lookup only: the same name, never a likeness. Whether
// the two do the same job is not decided here: every line found is pending,
// and the edit hook says it only when the re-check's similar-function answer
// for the new function lists that declaration (`hook/same-name-gate.ts`).
//
// A name is added when the file now declares it exactly once and the file
// before the edit did not declare it at all. The file before is rebuilt from
// the file now and the patch (its added lines dropped, its removed text put
// back); a file the call created had nothing before. With neither, nothing is
// said. A name shorter than 4 characters, or with a row in this very file,
// says nothing; otherwise each row, in (repo, file) order, is a pending line
// whose check passes when its file still scans cleanly and declares exactly
// that name on the stated line. A row in a repo not checked out here is
// silent (R40.2).

import path from "node:path";
import type { Candidate, StopWord } from "../lines.ts";
import { MAX_FACT_FILE_BYTES } from "../files.ts";
import type { FileMemo } from "../files.ts";
import { scanSource } from "../match.ts";
import type { Scan } from "../match.ts";
import type { FactStore, NameRow } from "../store.ts";
import { inRepo } from "../peers.ts";
import type { LocalCheckouts } from "../peers.ts";

/** A name shorter than this (its last dotted part) is too common to say anything about. */
export const MIN_NAME_LENGTH = 4;

/** The edit as `facts/lines.ts` holds it, for this rule. */
type Change = { lines?: number[] | null; removed?: number[] | null; removedText?: string[] | null; whole?: boolean };

/**
 * The text before the edit: `text` (the file now) with the `added` lines
 * dropped and each removed line put back just above the line `removed`
 * names. Null when the removed lines and their text do not pair up, or when
 * the text before would be larger than `MAX_FACT_FILE_BYTES` (R33.5).
 */
export function textBefore(text: string, added: readonly number[], removed: readonly number[], removedText: readonly string[]): string | null {
  if (removed.length !== removedText.length) return null;
  let size = text.length;
  for (const line of removedText) size += line.length + 1;
  if (size > MAX_FACT_FILE_BYTES) return null;
  const now = text.split("\n");
  const drop = new Set(added);
  const before: string[] = [];
  let next = 0;
  for (let line = 1; line <= now.length + 1; line += 1) {
    while (next < removed.length && removed[next] === line) before.push(removedText[next++]!);
    if (line <= now.length && !drop.has(line)) before.push(now[line - 1]!);
  }
  if (next !== removed.length) return null;
  const joined = before.join("\n");
  return Buffer.byteLength(joined, "utf8") > MAX_FACT_FILE_BYTES ? null : joined;
}

/**
 * Whether `word` appears in `text` as a whole identifier: not inside a longer
 * one (Unicode identifier characters, `$`, and the joiners count as part of one).
 */
export function holdsWord(text: string, word: string): boolean {
  const escaped = word.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
  return new RegExp(`(?<![\\p{ID_Continue}$\\u200c\\u200d])${escaped}(?![\\p{ID_Continue}$\\u200c\\u200d])`, "u").test(text);
}

/**
 * The names the edit added: declared once now, and absent before (neither
 * declared nor written anywhere as a whole word: `const f = wrap(...)`,
 * `module.exports = { f() {} }` rewritten as `function f` is no new
 * function); null when the text before cannot be known.
 */
function addedNames(names: readonly string[], text: string, change: Change, jsx: boolean): string[] | null {
  let before: Set<string>;
  let old = "";
  if (change.whole) before = new Set();
  else {
    if (!change.lines || !change.removed || !change.removedText) return null;
    const rebuilt = textBefore(text, change.lines, change.removed, change.removedText);
    if (rebuilt === null) return null;
    const oldScan = scanSource(rebuilt, jsx);
    if (!oldScan.ok) return null;
    before = new Set(oldScan.spans.map((span) => span.name));
    old = rebuilt;
  }
  return names.filter((name) => !before.has(name) && !holdsWord(old, name.slice(name.lastIndexOf(".") + 1)));
}

/**
 * A pending `name` line: the declaration it names (`repo` as the fact file
 * names it, `top` where that repo is checked out here, `file` repo-relative),
 * the added function's `name`, and `edited`, the edited file as the caller
 * gave it.
 */
export type NameCandidate = Candidate & { name: string; repo: string; top: string; file: string; edited: string };

/** The pending `name` lines for one edited file (`edited`, as the caller gave it), every declaration of each added name. */
export function sameNameLines(
  store: FactStore,
  at: { repo: string; rel: string; top: string },
  checkouts: LocalCheckouts,
  text: string,
  scan: Scan,
  change: Change,
  jsx: boolean,
  memo: FileMemo,
  edited: string,
): NameCandidate[] {
  // First the store (R33.5): the names declared once in the file now that
  // another file declares. Only when some remain is the text before the edit
  // rebuilt and scanned.
  const count = new Map<string, number>();
  for (const span of scan.spans) count.set(span.name, (count.get(span.name) ?? 0) + 1);
  const once = [...count].filter(([name, n]) => n === 1 && name.slice(name.lastIndexOf(".") + 1).length >= MIN_NAME_LENGTH).map(([name]) => name);
  if (once.length === 0) return [];
  // One query for the whole file, then the rows of the few names it found. A
  // name with a row in this file was here on main, so it is not a new one.
  const rowsOf = new Map<string, NameRow[]>();
  for (const name of store.declaredOnlyElsewhere(once, at.repo, at.rel)) {
    const rows = store.declarations(name);
    if (rows.length > 0) rowsOf.set(name, rows);
  }
  if (rowsOf.size === 0) return [];
  const names = addedNames([...rowsOf.keys()], text, change, jsx);
  if (names === null) return [];
  const out: NameCandidate[] = [];
  for (const name of names) {
    // Every row in (repo, file) order, under one key: the gate says at most
    // one, the first the similar answer lists whose check passes (R33.7, F8).
    for (const row of rowsOf.get(name)!) {
      // A row path that leaves its repo is never read (R36.6).
      const file = inRepo(row.file);
      if (file === null) continue;
      const place = checkouts.place(row.repo, at);
      // The repo is not checked out here: silent (R40.2).
      if (place === null) continue;
      const other = path.join(place.top, file);
      // The other file must still declare exactly this name, read by the same
      // scanner, its name token on the line the row states (R33.3, R36.6): gone, rewritten,
      // only importing it, moved within the file, or not scanning cleanly, the
      // line would be wrong or the function may have moved into this file.
      // Checked only for a line about to print.
      const holds = (): StopWord | null =>
        memo.scanned(other)?.scan.spans.some((span) => span.name === name && span.nameLine === row.line) ? null : "peer_changed";
      out.push({ key: `name::${name}`, text: row.text, named: [other], holds, name, repo: row.repo, top: place.top, file, edited });
    }
  }
  return out;
}
