// Whether the peer files an op or fn line names (its `others`) still read as
// they did at the index commit (plan section 33, R33.1 and R33.2). The line
// states where things sit in those files from the index; it prints only when
// every such file is in a repo checked out here and byte-identical to its
// blob at that repo's index commit. A peer in a repo with no checkout here
// makes the line silent (R40.2).
//
// Each file's git blob id is hashed in process and compared with one
// `git ls-tree <commit> -- <files>` per repo, run by `diff.ts`'s git runner
// under its budget (`CARRICK_FACTS_DIFF_BUDGET_MS`). The answer is false (the
// line is silent) when: the fact file has no commit for the repo, the commit
// is not a full object id, git fails or runs past its budget (an overrun makes
// every later proof in the same call false too), the checkout is a partial
// clone (`gitFacts` runs nothing there), the commit is not in the clone, a file
// is missing, over `MAX_FACT_FILE_BYTES`, or differs. Never throws.

import crypto from "node:crypto";
import fs from "node:fs";
import path from "node:path";
import { performance } from "node:perf_hooks";
import { diffAgainst, factsGitBudgetMs, gitFacts, hunksOf, MAX_DIFF_LINES } from "./diff.ts";
import type { Hunk } from "./diff.ts";
import type { FileMemo } from "./files.ts";
import { checkoutOf } from "../hook/worktree.ts";

/** A full object id: SHA-1 (40 hex) or SHA-256 (64 hex). Anything else (a branch, `HEAD`, a short id) proves nothing. */
const OBJECT_ID = /^(?:[0-9a-f]{40}|[0-9a-f]{64})$/;

/**
 * Where a row's repo is, for every kind of line: its checkout here (`top`;
 * the edited file's own repo is read in the edited file's checkout), or null
 * when the store mapped it to none (the line is silent, R40.2).
 */
export type Place = { top: string } | null;

export type LocalCheckouts = { place: (repo: string, at: { repo: string; top: string }) => Place };

/** The one answer to "where is this repo checked out here", from the store's repo mapping. */
export function localCheckouts(where: ReadonlyMap<string, string>): LocalCheckouts {
  return {
    place: (repo, at) => {
      if (repo === at.repo) return { top: at.top };
      const top = where.get(repo);
      return top === undefined ? null : { top };
    },
  };
}

/** `repo`'s full index commit from the fact file's header, or null when it holds none (a short or missing id proves nothing). */
export function indexedCommit(commits: Readonly<Record<string, string>> | null, repo: string): string | null {
  const commit = commits?.[repo];
  return typeof commit === "string" && OBJECT_ID.test(commit) ? commit : null;
}

/**
 * Why a peer proof drops a line (carrick#4052, counted as `facts_stops`):
 * a peer file differs from, or cannot be proven against, the index commit
 * (`peer_changed`); its repo has no checkout here (`peer_not_checked_out`);
 * the fact file holds no full commit for its repo (`peer_no_index_commit`);
 * git ran out of time or the clone lacks the commit (`peer_git_failed`).
 */
export type PeerStop = "peer_changed" | "peer_not_checked_out" | "peer_no_index_commit" | "peer_git_failed";

/** What one `factLines` call proves against. */
export type PeerContext = {
  /** The edited file's repo and the checkout it sits in. */
  at: { repo: string; top: string };
  checkouts: LocalCheckouts;
  /** Each repo's index commit, from the fact file's `meta`; null when the file holds none. */
  commits: Readonly<Record<string, string>> | null;
  memo: FileMemo;
  env?: NodeJS.ProcessEnv;
  /** Answers already given in this call, by repo top, commit and files: each file's proof, or why none. */
  proofs: Map<string, ReadonlyMap<string, boolean> | PeerStop>;
  /** Commits a clone answered it lacks in this call, by repo top and commit: not asked again (R36.3). */
  missing: Set<string>;
  /** Hunks already read in this call, by repo top, commit and file: null when the diff could not be read or is too large to place by. Each file is diffed at most once. */
  hunks: Map<string, Hunk[] | null>;
  /** A git call ran out of time in this call: no further git call, every proof false. */
  gitFailed: boolean;
};

/** The git blob id of `bytes`, in the hash the commit's length names. */
function blobId(bytes: Buffer, sha256: boolean): string {
  const hash = crypto.createHash(sha256 ? "sha256" : "sha1");
  hash.update(`blob ${bytes.length}\0`);
  hash.update(bytes);
  return hash.digest("hex");
}

/** A repo-relative path that stays inside the repo, in git's spelling; null otherwise. */
export function inRepo(file: string): string | null {
  if (file === "" || path.isAbsolute(file) || file.includes("\0")) return null;
  const parts = file.split(/[\\/]/);
  if (parts.some((part) => part === ".." || part === "")) return null;
  return parts.join("/");
}

/**
 * For each of `files` under `top`: whether it is its blob at `commit` (a file
 * missing here is not). One `ls-tree` answers them all. Else why no file can
 * be proven (git, or a repo folder that is no checkout's top).
 */
function sameAsCommit(ctx: PeerContext, top: string, commit: string, files: readonly string[]): ReadonlyMap<string, boolean> | PeerStop {
  const key = `${top}\0${commit}\0${files.join("\0")}`;
  const known = ctx.proofs.get(key);
  if (known !== undefined) return known;
  const answer = ((): ReadonlyMap<string, boolean> | PeerStop => {
    const wanted = new Map<string, string>();
    for (const file of files) {
      const bytes = ctx.memo.bytes(path.join(top, file));
      if (bytes !== null) wanted.set(file, blobId(bytes, commit.length === 64));
    }
    const clone = `${top}\0${commit}`;
    if (ctx.gitFailed || ctx.missing.has(clone)) return "peer_git_failed";
    // A repo folder that is not itself a checkout's top would be answered by
    // the checkout around it: no proof.
    if (checkoutOf(top)?.top !== fs.realpathSync(top)) return "peer_not_checked_out";
    // In a partial clone `gitFacts` runs nothing and answers null (R40.4).
    const started = performance.now();
    const out = gitFacts(top, ["--literal-pathspecs", "ls-tree", "-z", "--full-tree", commit, "--", ...files], ctx.env);
    if (out === null) {
      // A git that ran out of time will again: no further call this action.
      // A quick failure (a commit this clone lacks) is this clone's alone,
      // and is not asked again in this action.
      if (performance.now() - started >= factsGitBudgetMs(ctx.env)) ctx.gitFailed = true;
      else ctx.missing.add(clone);
      return "peer_git_failed";
    }
    const found = new Map<string, string>();
    for (const entry of out.split("\0")) {
      const match = /^\d+ blob ([0-9a-f]+)\t(.+)$/s.exec(entry);
      if (match) found.set(match[2]!, match[1]!);
    }
    return new Map(files.map((file) => [file, wanted.has(file) && found.get(file) === wanted.get(file)]));
  })();
  ctx.proofs.set(key, answer);
  return answer;
}

/**
 * For each of `others`, in order, whether its file reads here as it did at
 * the index commit. Else the stop word that silences the whole line: a repo
 * not checked out here, no index commit, git, or a path outside its repo. Only
 * a file that differs is per caller (the caller says `peer_changed`); a proof
 * that throws is `rule_failed`.
 */
export function peersProven(others: ReadonlyArray<{ repo: string; file: string }>, ctx: PeerContext): { proven: boolean[] } | PeerStop | "rule_failed" {
  try {
    const byRepo = new Map<string, Set<string>>();
    for (const other of others) {
      const files = byRepo.get(other.repo) ?? new Set<string>();
      byRepo.set(other.repo, files);
      const file = inRepo(other.file);
      if (file === null) return "peer_changed";
      files.add(file);
    }
    const same = new Map<string, ReadonlyMap<string, boolean>>();
    for (const [repo, files] of byRepo) {
      const place = ctx.checkouts.place(repo, ctx.at);
      if (place === null) return "peer_not_checked_out";
      const commit = indexedCommit(ctx.commits, repo);
      if (commit === null) return "peer_no_index_commit";
      const answer = sameAsCommit(ctx, place.top, commit, [...files].sort());
      if (typeof answer === "string") return answer;
      same.set(repo, answer);
    }
    return { proven: others.map((other) => same.get(other.repo)!.get(inRepo(other.file)!) === true) };
  } catch {
    return "rule_failed";
  }
}

/** Each repo's index commit from the fact file's `meta` (`commits`, written at build), or null. */
export function commitsOf(meta: Readonly<Record<string, string>>): Record<string, string> | null {
  try {
    const value = JSON.parse(meta["commits"] ?? "null") as unknown;
    if (value === null || typeof value !== "object" || Array.isArray(value)) return null;
    const out: Record<string, string> = {};
    for (const [repo, commit] of Object.entries(value)) if (typeof commit === "string") out[repo] = commit;
    return out;
  } catch {
    return null;
  }
}

/** At most this many changed caller files are diffed for one fn or op candidate (carrick#5191). */
export const MAX_PLACE_DIFFS = 3;

/**
 * `line` of the index commit's file as it reads after `hunks`: shifted by the
 * hunks wholly before it, or null when a hunk covers it. A hunk with no old
 * line is an insertion after `oldStart`.
 */
export function movedLine(hunks: readonly Hunk[], line: number): number | null {
  let shift = 0;
  for (const { oldStart, oldCount, newCount } of hunks) {
    if (oldCount > 0 && oldStart <= line && line < oldStart + oldCount) return null;
    if (oldCount === 0 ? oldStart < line : oldStart + oldCount - 1 < line) shift += newCount - oldCount;
  }
  return line + shift;
}

/**
 * Where `other`'s call, at `other.line` of the index commit's file, sits in the
 * file now: `other.loc` with its trailing `:<line>` swapped, or null when a
 * diff hunk meets the line, `loc` does not end in it, or the diff cannot be
 * read (git, the budget, over `MAX_DIFF_LINES`). Call it only for a file
 * `peersProven` found to differ; a diff that says nothing then places nothing.
 */
export function placedAt(other: { repo: string; file: string; line?: number; loc?: string }, ctx: PeerContext): string | null {
  try {
    const { line, loc } = other;
    const file = inRepo(other.file);
    const top = ctx.checkouts.place(other.repo, ctx.at)?.top;
    const commit = indexedCommit(ctx.commits, other.repo);
    if (file === null || top === undefined || commit === null || typeof loc !== "string" || line === undefined || !loc.endsWith(`:${line}`)) return null;
    const key = `${top}\0${commit}\0${file}`;
    if (!ctx.hunks.has(key)) {
      let hunks: Hunk[] | null = null;
      if (!ctx.gitFailed) {
        const started = performance.now();
        const out = diffAgainst(path.join(top, file), commit, ctx.env);
        if (out === null) {
          if (performance.now() - started >= factsGitBudgetMs(ctx.env)) ctx.gitFailed = true;
        } else {
          const read = hunksOf(out);
          const size = read.reduce((sum, hunk) => sum + hunk.oldCount + hunk.newCount, 0);
          if (read.length > 0 && size <= MAX_DIFF_LINES) hunks = read;
        }
      }
      ctx.hunks.set(key, hunks);
    }
    const hunks = ctx.hunks.get(key);
    const moved = hunks === null || hunks === undefined ? null : movedLine(hunks, line);
    return moved === null ? null : `${loc.slice(0, loc.length - String(line).length)}${moved}`;
  } catch {
    return null;
  }
}
