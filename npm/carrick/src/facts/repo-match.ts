// Which local checkout a hosted repo is. The fact file names a repo as the
// cloud does (the bare repo name, `api`, or `owner/name`); locally a repo is
// named after its folder (`.carrick/index.json`). The two agree only when the
// folder is called what the repo is. This is the one place that decides the
// join: `fetch.ts` builds the fact store's repo table from `matchRepos`, and
// the held daemon reads that table through `localNames` to key its rows by the
// local name (`held/runtime.ts`), so the edit lines and the compiler engine
// find the same checkout.

import fs from "node:fs";
import path from "node:path";
import { splitRemote } from "../git-remote.ts";
import type { FactsProject } from "../hosted-snapshot.ts";
import type { LocalRepo } from "./store.ts";

export type LocalEntry = { name: string; path: string; remote: string | null };

/** Each repo of the local index and where it is checked out (`.carrick/index.json`). */
export function localRepos(root: string): LocalEntry[] {
  try {
    const index = JSON.parse(fs.readFileSync(path.join(root, ".carrick", "index.json"), "utf8")) as {
      repos?: Array<{ name?: unknown; path?: unknown; services?: Array<{ enrichment?: { remote?: unknown } }> }>;
    };
    return (index.repos ?? [])
      .filter((repo) => typeof repo.name === "string" && typeof repo.path === "string")
      .map((repo) => {
        const remote = (repo.services ?? []).map((service) => service.enrichment?.remote).find((value) => typeof value === "string");
        return { name: repo.name as string, path: repo.path as string, remote: (remote as string | undefined) ?? null };
      });
  } catch {
    return [];
  }
}

/**
 * The checkouts here that can be the fact file's repos: `localRepos` less each
 * one whose origin the snapshot lists under another project. The origin
 * fallback of `matchRepos` reads a bare repo name without its owner, so a
 * fork in another project would otherwise be taken for the file's repo.
 */
export function ownRepos(root: string, choice: Extract<FactsProject, { project: string }>): LocalEntry[] {
  const foreign = new Set(choice.others.flatMap((entry) => entry.repos).map((repo) => repo.toLowerCase()));
  return localRepos(root).filter((entry) => entry.remote === null || !foreign.has(ownerName(entry.remote).toLowerCase()));
}

/** The `owner/name` an origin names, in either spelling git accepts, or the text itself. */
function ownerName(remote: string): string {
  return splitRemote(remote)?.name ?? remote;
}

/** The repo name an origin names (`acme/api-server` -> `api-server`), lower case as GitHub compares it; null when it names none. */
function originRepoName(remote: string | null): string | null {
  if (remote === null) return null;
  // The index stores a GitHub repo as `owner/name`, which is no URL: ownerName reads that spelling as it is.
  const full = ownerName(remote);
  return /^[A-Za-z0-9_.-]+\/[A-Za-z0-9_.-]+$/.test(full) ? full.slice(full.lastIndexOf("/") + 1).toLowerCase() : null;
}

/**
 * The fact file's repos matched to their checkouts here. A header repo that
 * is a remote (`owner/name`, as the index stores a GitHub repo) maps only to
 * the one checkout whose origin names exactly that. A bare name maps to the
 * one checkout of exactly that name; with none of that name, to the one
 * checkout whose origin's repo name is it (a clone in a folder called
 * something else). No match, or more than one, leaves the repo unmapped: its
 * rows are never read, so two clones of one repo in one index are neither
 * read. Two header repos that map to one checkout (`api` and `owner/api`) are
 * both left unmapped.
 */
export function matchRepos(repos: readonly string[], local: readonly LocalEntry[]): LocalRepo[] {
  const out: LocalRepo[] = [];
  for (const repo of repos) {
    let found: readonly LocalEntry[];
    if (repo.includes("/")) {
      found = local.filter((entry) => entry.remote !== null && ownerName(entry.remote) === repo);
    } else {
      found = local.filter((entry) => entry.name === repo);
      // A folder that is itself a header repo's name is that repo's checkout, never another one's.
      if (found.length === 0) found = local.filter((entry) => !repos.includes(entry.name) && originRepoName(entry.remote) === repo.toLowerCase());
    }
    if (found.length === 1) out.push({ repo, path: found[0]!.path });
  }
  return out.filter((entry) => out.filter((other) => other.path === entry.path).length === 1);
}

/**
 * The local name of each stored repo whose checkout is called something else:
 * hosted name to local name, read off the store's repo table and the index.
 * A repo whose folder is named as it is, or whose checkout the index no longer
 * lists, is absent (its rows keep the name they have). A local name that is
 * also a hosted repo's name (a stored one, or one of `known`) is never used.
 */
export function localNames(stored: readonly LocalRepo[], local: readonly LocalEntry[], known: Iterable<string> = []): Map<string, string> {
  const out = new Map<string, string>();
  const taken = new Set([...known, ...stored.map((entry) => entry.repo)]);
  for (const entry of stored) {
    const at = local.filter((l) => l.path === entry.path);
    const name = at.length === 1 ? at[0]!.name : null;
    if (name !== null && name !== entry.repo && !taken.has(name)) out.set(entry.repo, name);
  }
  return out;
}
