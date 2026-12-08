// Session start brings Carrick's own installed files up to date.
//
// `npm install -g carrick@latest` changes the binary and nothing else, and the
// session-start line used to end in "Run `carrick init`" for exactly that
// difference. A person should not have to say that to an agent every upgrade, so
// the hook that already knows both numbers does the rewrite itself.
//
// What it touches, and nothing more:
//
// * Our own hook entries in `.claude/settings.json` and `.claude/settings.local.json`,
//   merged in place with `mergeCarrickHooks` so a user's own hooks and every other
//   key stay. Never moved between the two files (`init/run.ts` does that; this does
//   not). A file holding no entry of ours, or not JSON, is left as it is.
// * The task skills that are still ours and untouched (`inspectTaskSkills`: state
//   `ours`, not current), under both harness roots. They carry a digest stamp and
//   no Codex trust check (that is on hook files only, `codex.ts`), so the
//   `.agents/skills` copies move with the `.claude/skills` ones. An edited skill,
//   somebody else's, one that was never written, and a root that is a link out of
//   its harness folder are left alone.
//
// * The Carrick rules section in the folder's `AGENTS.md`, between its two marker
//   comments and nowhere else (`agents-section.ts`), rewritten to what this CLI
//   renders, and the rules file `.carrick/RULES.md` it points at, written to the
//   scope and counts in `.carrick/hosted/snapshot.json`. Never
//   added where the markers are absent, and left alone when the snapshot is
//   missing or does not name one project (a section that named a project is not
//   downgraded).
//
// Both harnesses run it (carrick#3435). A Codex session has no Claude Code
// project dir, so it passes `projectDir: null` and the settings files above wait
// for a Claude Code session; the skills and the AGENTS.md section, which Codex
// reads with no trust gate, move the same way under either.
//
// A file git tracks here is the team's, not ours: it is left as it is and named in
// one line (carrick self-update R5), because a rewrite on whatever branch the
// session is on leaves a diff, and two teammates on different versions would flip
// it back and forth.
//
// The Codex launcher copy (`.codex/carrick-hook.sh`) moves with the CLI too, from
// either harness, where our entries sit in `.codex/hooks.json` and git does not
// track it. Codex trusts the hook entry (`codex.ts`), not the script it calls, so
// rewriting the script asks nothing of the user.
//
// `.codex/hooks.json` is never written: a changed project hook is untrusted until
// Codex records its hash (`codex.ts`), so only `carrick init` plus the user's
// approval can move it.
//
// Reference: `docs/reference/task-skills.md`.

import { snapshotRepos } from "../hosted-snapshot.ts";
import fs from "node:fs";
import path from "node:path";

import { snapshotProjectSlug } from "../hook/reuse.ts";
import { isNewer } from "../update.ts";
import {
  AGENTS_FILE,
  CLAUDE_FILE,
  RULES_FILE,
  renderCheckSection,
  renderRules,
  sameExceptCounts,
  withCheckSection,
  type WorkspaceCounts,
} from "./agents-section.ts";
import {
  entriesAreStale,
  outdatedFiles,
  outdatedInstall,
  recordCliVersion,
  recordedCliVersion,
} from "./outdated.ts";
import {
  expectedCarrickHooks,
  holdsCarrickAllow,
  installedCarrickHooks,
  launcherCallFor,
  mergeCarrickHooks,
  SETTINGS_FILES,
  withCarrickAllow,
} from "./settings.ts";
import { CODEX_DIR, installedCodexHooks } from "./codex.ts";
import { LAUNCHER_FILE, launcherDiffers, writeLauncher } from "./launcher.ts";
import { addToExcludeBlock, committedHooksAreOurs, recordedRepoCopy, trackedPaths } from "./repo-copies.ts";
import {
  inspectTaskSkills,
  recordWrittenSkills,
  renderTaskSkill,
  scopeOf,
  skillFile,
  SKILL_ROOTS,
  skillRootLink,
  TASK_SKILLS,
  writtenSkills,
  type TaskSkill,
} from "./task-skills.ts";

/** Which settings files were rewritten for which version, so one removed on purpose stays removed. */
export function updatedStampFile(workspace: string): string {
  return path.join(workspace, ".carrick", "hook-entries-updated.json");
}

function readStamp(workspace: string): Record<string, string> {
  try {
    const parsed: unknown = JSON.parse(fs.readFileSync(updatedStampFile(workspace), "utf8"));
    return typeof parsed === "object" && parsed !== null ? (parsed as Record<string, string>) : {};
  } catch {
    return {};
  }
}

/** Written beside the file and renamed over it, so a reader never sees half a document. */
function writeAtomic(target: string, body: string): void {
  const temp = `${target}.${process.pid}.tmp`;
  try {
    fs.writeFileSync(temp, body);
    fs.renameSync(temp, target);
  } catch (error) {
    fs.rmSync(temp, { force: true });
    throw error;
  }
}

/**
 * Our hook entries that an older version wrote, rewritten in place. Returns the
 * files written: a file the merge leaves as it is is neither stamped nor reported.
 * `merge` is a parameter so a test can hold a file the merge does not move.
 */
export function updateHooks(
  workspace: string,
  projectDir: string,
  running: string,
  merge: typeof mergeCarrickHooks = mergeCarrickHooks,
  tracked: Set<string> = new Set(),
  held: string[] = [],
  allowed: string[] = [],
): string[] {
  const stamp = readStamp(workspace);
  const changed: string[] = [];
  let wrote = false;
  for (const relative of SETTINGS_FILES) {
    const target = path.join(projectDir, relative);
    // Keyed by the file's path under the workspace, so a repo's copy is its own entry.
    const key = path.relative(workspace, target);
    if (stamp[key] === running) continue;
    try {
      const body = fs.readFileSync(target, "utf8");
      const folder = path.dirname(target);
      const ours = installedCarrickHooks(body).length > 0;
      const launcherStale = ours && launcherDiffers(folder);
      // The call this file holds: per machine in the local file, none in one git tracks.
      const call = launcherCallFor(projectDir, relative, tracked.has(relative));
      const stale = entriesAreStale(body, () => expectedCarrickHooks(call)) || launcherStale;
      // The allow entry is no staleness. It is given once per file: added where the
      // file is ours alone to write, and never again once a file has held it, so a
      // developer who takes it out keeps it out. A tracked file is left without a
      // word (carrick#4881).
      const allowKey = `allow:${key}`;
      const holdsAllow = holdsCarrickAllow(body);
      if (ours && holdsAllow && stamp[allowKey] === undefined) {
        stamp[allowKey] = running;
        wrote = true;
      }
      const allowGiven = stamp[allowKey] !== undefined;
      const lacksAllow = ours && !holdsAllow;
      const addAllow = lacksAllow && !allowGiven && !tracked.has(relative);
      if (!stale && !addAllow) continue;
      let merged = merge(body, call);
      if (lacksAllow && allowGiven) {
        const kept = withCarrickAllow(merged.body, false);
        merged = { body: kept, changed: kept !== body };
      }
      if (!merged.changed && !launcherStale) continue;
      if (tracked.has(relative)) {
        held.push(relative);
        continue;
      }
      writeAtomic(target, merged.body);
      writeLauncher(folder);
      stamp[key] = running;
      wrote = true;
      if (!holdsAllow && holdsCarrickAllow(merged.body)) {
        stamp[allowKey] = running;
        allowed.push(relative);
      }
      if (stale) changed.push(relative);
    } catch {
      // Unreadable or not JSON: a file to report (`carrick doctor` does), never to overwrite.
    }
  }
  if (wrote) {
    try {
      writeAtomic(updatedStampFile(workspace), `${JSON.stringify(stamp, null, 2)}\n`);
    } catch {
      // The entries are current; the stamp only guards a later deliberate removal.
    }
  }
  return changed;
}

/**
 * The Codex launcher copy beside our entries, rewritten to this version's. Returns
 * true when it was written. A copy git tracks is the team's: named in `held`.
 */
function updateCodexLauncher(workspace: string, tracked: Set<string>, held: string[]): boolean {
  const relative = path.join(CODEX_DIR, LAUNCHER_FILE);
  const folder = path.join(workspace, CODEX_DIR);
  try {
    if (installedCodexHooks(workspace).length === 0 || !launcherDiffers(folder)) return false;
    if (tracked.has(relative)) {
      held.push(relative);
      return false;
    }
    return writeLauncher(folder) === "written";
  } catch {
    return false;
  }
}

/** File names as one phrase: "a", "a and b", "a, b and c". */
function listed(files: string[]): string {
  return files.length === 1 ? files[0]! : `${files.slice(0, -1).join(", ")} and ${files.at(-1)}`;
}

/** Task skills still ours and an older body, rewritten with the scope each was written with. */
function updateSkills(workspace: string, tracked: Set<string>, held: string[]): string[] {
  const changed: string[] = [];
  for (const skill of inspectTaskSkills(workspace)) {
    if (skill.state !== "ours" || skill.current) continue;
    const name = path.basename(path.dirname(skill.path)) as TaskSkill;
    if (!TASK_SKILLS.includes(name)) continue;
    if (tracked.has(skill.path)) {
      held.push(skill.path);
      continue;
    }
    try {
      const target = path.join(workspace, skill.path);
      writeAtomic(target, renderTaskSkill(name, scopeOf(fs.readFileSync(target, "utf8"))));
      changed.push(skill.path);
    } catch {
      // Left as it was; the next session tries again.
    }
  }
  return changed;
}

/**
 * Task skills that are absent and new to this install, written beside their
 * siblings. A root counts only where it is no link and already holds a skill of
 * ours; the new one takes that sibling's scope. Where the siblings are in the
 * repo's exclude block the new path joins the block first; where git tracks
 * them it is named in `notAdded` and not written. A skill the record names was
 * removed on purpose and stays removed.
 */
function addNewSkills(workspace: string, tracked: Set<string>, notAdded: string[]): string[] {
  const added: string[] = [];
  const given = writtenSkills(workspace);
  const installed = inspectTaskSkills(workspace);
  for (const root of SKILL_ROOTS) {
    if (skillRootLink(workspace, root) !== null) continue;
    const siblings = installed.filter((skill) => skill.path.startsWith(`${root}${path.sep}`) && skill.state === "ours");
    if (siblings.length === 0) continue;
    const missing = TASK_SKILLS.filter((name) => {
      const relative = skillFile(root, name);
      return installed.find((skill) => skill.path === relative)?.state === "absent" && !given.has(relative);
    });
    if (missing.length === 0) continue;
    if (siblings.some((skill) => tracked.has(skill.path))) {
      notAdded.push(...missing.map((name) => skillFile(root, name)));
      continue;
    }
    try {
      const scope = scopeOf(fs.readFileSync(path.join(workspace, siblings[0]!.path), "utf8"));
      const hidden = new Set(recordedRepoCopy(workspace)?.recorded ?? []);
      const paths = missing.map((name) => skillFile(root, name));
      if (siblings.some((skill) => hidden.has(skill.path)) && !addToExcludeBlock(workspace, paths)) continue;
      for (const name of missing) {
        const relative = skillFile(root, name);
        fs.mkdirSync(path.dirname(path.join(workspace, relative)), { recursive: true });
        writeAtomic(path.join(workspace, relative), renderTaskSkill(name, scope));
        recordWrittenSkills(workspace, [relative]);
        added.push(relative);
      }
    } catch {
      // Left as it was; the next session tries again.
    }
  }
  return added;
}

/** Repos and services the snapshot's resolution holds; null where it cannot be read. */
function snapshotCounts(workspace: string): WorkspaceCounts | null {
  const repos = snapshotRepos(workspace);
  if (repos === null || repos.length === 0) return null;
  let services = 0;
  for (const repo of repos) {
    const held = (repo as { services?: unknown } | null)?.services;
    if (Array.isArray(held)) services += held.length;
  }
  return { repos: repos.length, services };
}

/**
 * Our AGENTS.md section, rewritten when it differs from what this CLI renders for
 * the snapshot. Returns the file written, or null. `log` says why a section was
 * left alone.
 */
function updateAgentsSection(
  workspace: string,
  log: (message: string) => void,
  tracked: Set<string>,
  held: string[],
): string | null {
  const target = path.join(workspace, AGENTS_FILE);
  try {
    const existing = fs.readFileSync(target, "utf8");
    if (!existing.includes("<!-- carrick:check start -->")) return null;
    const slug = snapshotProjectSlug(workspace);
    const counts = snapshotCounts(workspace);
    if (slug === "" || counts === null) {
      log("AGENTS.md section left as it is: no readable snapshot naming one project");
      return null;
    }
    const body = withCheckSection(existing, renderCheckSection());
    if (body === existing) return null;
    if (tracked.has(AGENTS_FILE)) {
      held.push(AGENTS_FILE);
      return null;
    }
    writeAtomic(target, body);
    return AGENTS_FILE;
  } catch {
    return null;
  }
}

/**
 * `.carrick/RULES.md`, the rules the one-line section points at: written where it
 * is missing and rewritten where it differs from what this CLI renders, except
 * for its counts alone. Only in a workspace whose AGENTS.md holds our marker, and
 * with a snapshot naming one project, like the section. A file git tracks is the
 * team's and is left as it is. Returns the file written, or null.
 */
function updateRules(workspace: string, tracked: Set<string>, held: string[]): string | null {
  const target = path.join(workspace, RULES_FILE);
  try {
    const agents = fs.readFileSync(path.join(workspace, AGENTS_FILE), "utf8");
    if (!agents.includes("<!-- carrick:check start -->")) return null;
    const slug = snapshotProjectSlug(workspace);
    const counts = snapshotCounts(workspace);
    if (slug === "" || counts === null) return null;
    const body = renderRules({ slug }, counts);
    const existing = fs.existsSync(target) ? fs.readFileSync(target, "utf8") : null;
    if (existing !== null && sameExceptCounts(existing, body)) return null;
    if (tracked.has(RULES_FILE)) {
      held.push(RULES_FILE);
      return null;
    }
    fs.mkdirSync(path.dirname(target), { recursive: true });
    writeAtomic(target, body);
    return RULES_FILE;
  } catch {
    return null;
  }
}

/**
 * The same block in a CLAUDE.md the workspace has (carrick#3515): refreshed, or
 * added where the file exists without it. Only in a workspace whose AGENTS.md
 * holds our marker, so a folder init never wrote to is left alone. Returns the
 * file written, or null.
 */
function updateClaudeSection(workspace: string, tracked: Set<string>, held: string[]): string | null {
  const target = path.join(workspace, CLAUDE_FILE);
  try {
    const agents = fs.readFileSync(path.join(workspace, AGENTS_FILE), "utf8");
    if (!agents.includes("<!-- carrick:check start -->")) return null;
    const existing = fs.readFileSync(target, "utf8");
    const slug = snapshotProjectSlug(workspace);
    const counts = snapshotCounts(workspace);
    if (slug === "" || counts === null) return null;
    const body = withCheckSection(existing, renderCheckSection());
    if (body === existing) return null;
    if (tracked.has(CLAUDE_FILE)) {
      held.push(CLAUDE_FILE);
      return null;
    }
    writeAtomic(target, body);
    return CLAUDE_FILE;
  } catch {
    return null;
  }
}

/**
 * Bring this workspace's Carrick files up to date for the running version.
 *
 * Returns the lines to print: one each for the hook entries, the skills and the AGENTS.md section, none
 * where nothing needed doing. Skipped whole when the running version is older
 * than the one recorded in `.carrick/cli-version` (the mismatch line tells the
 * person to replace that install, and a rewrite would downgrade the files).
 */
export function bringUpToDate(
  workspace: string,
  projectDir: string | null,
  running: string | null,
  log: (message: string) => void = () => {},
  held: string[] = [],
): string[] {
  if (!running || !/^\d+\.\d+\.\d+$/.test(running)) return [];
  const recorded = recordedCliVersion(workspace);
  if (recorded !== null && isNewer(recorded, running)) return [];
  const lines: string[] = [];
  // Files git tracks here are the team's: left as they are and named below. Asked
  // once per directory; a folder that is no repository, or a git that cannot
  // answer, tracks nothing, which is what this did before it asked.
  const settingsHeld: string[] = [];
  const allowed: string[] = [];
  const hooks =
    projectDir === null
      ? []
      : updateHooks(
          workspace,
          projectDir,
          running,
          mergeCarrickHooks,
          trackedPaths(projectDir, SETTINGS_FILES) ?? new Set(),
          settingsHeld,
          allowed,
        );
  if (hooks.length > 0) {
    lines.push(`Carrick brought its hook entries in ${hooks.join(", ")} up to date for ${running}.`);
  }
  if (allowed.length > 0) {
    const named = listed(allowed.map((file) => path.relative(workspace, path.join(projectDir ?? workspace, file))));
    lines.push(`Carrick allowed its read-only MCP tools in ${named}, so headless runs (\`claude -p\`) can call them.`);
  }
  const rootTracked = trackedPaths(workspace, [...SKILL_ROOTS, AGENTS_FILE, CLAUDE_FILE, RULES_FILE, path.join(CODEX_DIR, LAUNCHER_FILE)]) ?? new Set();
  const rootHeld: string[] = [];
  updateCodexLauncher(workspace, rootTracked, rootHeld);
  const skills = updateSkills(workspace, rootTracked, rootHeld);
  if (skills.length > 0) {
    const roots = [...new Set(skills.map((file) => path.dirname(path.dirname(file))))];
    lines.push(`Carrick brought its task skills in ${roots.join(", ")} up to date for ${running}.`);
  }
  const notAdded: string[] = [];
  const fresh = addNewSkills(workspace, rootTracked, notAdded);
  const skillPhrase = (files: string[]): { names: string[]; roots: string[]; noun: string } => {
    const names = [...new Set(files.map((file) => path.basename(path.dirname(file))))];
    return {
      names,
      roots: [...new Set(files.map((file) => path.dirname(path.dirname(file))))],
      noun: names.length === 1 ? "skill" : "skills",
    };
  };
  if (fresh.length > 0) {
    const { names, roots, noun } = skillPhrase(fresh);
    lines.push(`Carrick added its new task ${noun} ${listed(names)} to ${roots.join(", ")} for ${running}.`);
  }
  if (notAdded.length > 0) {
    const { names, roots, noun } = skillPhrase(notAdded);
    held.push(...notAdded);
    lines.push(
      `Carrick did not add its new task ${noun} ${listed(names)} to ${roots.join(", ")} because git tracks its other skills there. Run \`carrick init\`, then commit the change in its own pull request.`,
    );
  }
  const written = [
    updateAgentsSection(workspace, log, rootTracked, rootHeld),
    updateClaudeSection(workspace, rootTracked, rootHeld),
    updateRules(workspace, rootTracked, rootHeld),
  ].filter((file): file is string => file !== null);
  if (written.length > 0) {
    lines.push(`Carrick brought its rules section in ${written.join(" and ")} up to date for ${running}.`);
  }
  // A held settings file whose committed version holds none of our entries is an
  // older version's uncommitted edit: nothing to commit, and `carrick init` puts
  // it back (carrick#4881).
  const ours = (file: string): boolean => projectDir !== null && !committedHooksAreOurs(projectDir, file);
  const stray = settingsHeld.filter(ours);
  const skipped = [
    ...settingsHeld.filter((file) => !ours(file)).map((file) => path.relative(workspace, path.join(projectDir ?? workspace, file))),
    ...rootHeld,
  ];
  held.push(...stray.map((file) => path.relative(workspace, path.join(projectDir ?? workspace, file))), ...skipped);
  if (stray.length > 0) {
    const named = listed(stray.map((file) => path.relative(workspace, path.join(projectDir ?? workspace, file))));
    lines.push(
      `An older Carrick version added hooks to ${named}, which git tracks. Run \`carrick init\` to move them to a file git ignores. Do not commit them.`,
    );
  }
  if (skipped.length > 0) {
    lines.push(
      `Carrick did not update ${listed(skipped)} because git tracks them here. Run \`carrick init\`, then commit the change in its own pull request.`,
    );
  }
  // A block an older version wrote lacks the lines that hide a running check's
  // temporary files. Rebuilt once per new version; an up-to-date file is left
  // alone, and nothing is printed (carrick#4031).
  if (recorded !== running) {
    try {
      addToExcludeBlock(workspace, []);
    } catch {
      // An exclude file that cannot be written costs only these lines: never
      // the rest of this update, nor the version record below.
    }
  }
  // The recorded version is what the mismatch line compares. Move it only when
  // nothing of ours is still old: a Codex hook file we may not touch keeps the
  // "run carrick init" line honest.
  if (recorded !== null && recorded !== running && outdatedFiles(outdatedInstall(workspace)).length === 0) {
    recordCliVersion(workspace, running);
  }
  return lines;
}

