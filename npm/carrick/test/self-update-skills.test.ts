// A task skill that is new in a release reaches an install made before it
// (`src/init/self-update.ts`, carrick#1333). Every case runs in a git repo the
// way a team's checkout looks, and reads `git status` with no user git config,
// so a laptop that ignores `.claude/settings.local.json` reads the same as CI.

import assert from "node:assert/strict";
import test from "node:test";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { execFileSync } from "node:child_process";

import { makeWorkspace } from "./helpers.ts";
import { currentVersion } from "../src/update.ts";
import { bringUpToDate } from "../src/init/self-update.ts";
import { excludeFile, writeFolderCopy } from "../src/init/repo-copies.ts";
import { recordCliVersion } from "../src/init/outdated.ts";
import { CODEX_HOOKS_FILE, writeCodexHooks } from "../src/init/codex.ts";
import { launcherSource } from "../src/init/launcher.ts";
import { skillFile, SKILL_ROOTS, TASK_SKILLS, writeTaskSkills } from "../src/init/task-skills.ts";

const running = currentVersion()!;
const NEW_SKILL = "carrick-audit";
const NEW_PATHS = SKILL_ROOTS.map((root) => skillFile(root, NEW_SKILL));
const RECORD = path.join(".carrick", "task-skills-written.json");

const HERMETIC_GIT: NodeJS.ProcessEnv = {
  GIT_CONFIG_GLOBAL: "/dev/null",
  GIT_CONFIG_NOSYSTEM: "1",
  XDG_CONFIG_HOME: fs.mkdtempSync(path.join(os.tmpdir(), "carrick-no-git-config-")),
};

function git(repo: string, ...args: string[]): string {
  return execFileSync("git", ["-C", repo, "-c", "user.email=t@example.com", "-c", "user.name=t", ...args], {
    encoding: "utf8",
    env: { ...process.env, ...HERMETIC_GIT },
  });
}

/** What git shows, less `.carrick/`, which a real install keeps out of git and this bare fixture does not. */
function porcelain(repo: string): string {
  return git(repo, "status", "--porcelain", "--untracked-files=all")
    .split("\n")
    .filter((line) => !line.includes(".carrick/"))
    .join("\n");
}

function exists(root: string, relative: string): boolean {
  return fs.existsSync(path.join(root, relative));
}

/** A workspace that is a git repository holding every skill but the new one, with no record. */
function installBeforeTheSkill(): ReturnType<typeof makeWorkspace> {
  const workspace = makeWorkspace();
  git(workspace.root, "init", "-q");
  writeTaskSkills(workspace.root, { slug: "demo" });
  for (const relative of NEW_PATHS) fs.rmSync(path.join(workspace.root, relative));
  fs.rmSync(path.join(workspace.root, RECORD), { force: true });
  return workspace;
}

test("an untracked install without the new skill gets it under both roots, said in one line and recorded", (t) => {
  const workspace = installBeforeTheSkill();
  t.after(() => workspace.cleanup());

  const lines = bringUpToDate(workspace.root, null, running);

  for (const relative of NEW_PATHS) assert.ok(exists(workspace.root, relative), `${relative} written`);
  // Written with its siblings' scope.
  assert.match(fs.readFileSync(path.join(workspace.root, NEW_PATHS[0]!), "utf8"), /project: "demo"/);
  assert.deepEqual(lines, [`Carrick added its new task skill ${NEW_SKILL} to ${SKILL_ROOTS.join(", ")} for ${running}.`]);
  const record = JSON.parse(fs.readFileSync(path.join(workspace.root, RECORD), "utf8")) as Record<string, string[]>;
  for (const root of SKILL_ROOTS) assert.ok(record[root.split(path.sep).join("/")]?.includes(NEW_SKILL));

  assert.deepEqual(bringUpToDate(workspace.root, null, running), []);
});

test("a hidden install gets the new paths in its exclude block, and git shows nothing new", (t) => {
  const workspace = makeWorkspace();
  t.after(() => workspace.cleanup());
  git(workspace.root, "init", "-q");
  writeFolderCopy(workspace.root, { slug: "demo" });
  const exclude = path.join(workspace.root, ".git", "info", "exclude");
  const hidden = fs
    .readFileSync(exclude, "utf8")
    .split("\n")
    .filter((line) => !NEW_PATHS.some((relative) => line === `/${relative.split(path.sep).join("/")}`))
    .join("\n");
  fs.writeFileSync(exclude, hidden);
  for (const relative of NEW_PATHS) fs.rmSync(path.join(workspace.root, relative));
  fs.rmSync(path.join(workspace.root, RECORD), { force: true });
  const before = porcelain(workspace.root);

  bringUpToDate(workspace.root, null, running);

  const lines = fs.readFileSync(exclude, "utf8").split("\n");
  for (const relative of NEW_PATHS) {
    assert.ok(lines.includes(`/${relative.split(path.sep).join("/")}`), `${relative} is in the block`);
    assert.ok(exists(workspace.root, relative), `${relative} written`);
  }
  assert.equal(porcelain(workspace.root), before);
});

test("tracked siblings: nothing is written, and one line says so without claiming git tracks the missing skill", (t) => {
  const workspace = installBeforeTheSkill();
  t.after(() => workspace.cleanup());
  git(workspace.root, "add", "-f", ".claude", ".agents");
  git(workspace.root, "commit", "-q", "-m", "team");
  const held: string[] = [];

  const lines = bringUpToDate(workspace.root, null, running, () => {}, held);

  for (const relative of NEW_PATHS) assert.equal(exists(workspace.root, relative), false);
  assert.deepEqual(lines, [
    `Carrick did not add its new task skill ${NEW_SKILL} to ${SKILL_ROOTS.join(", ")} because git tracks its other skills there. Run \`carrick init\`, then commit the change in its own pull request.`,
  ]);
  assert.ok(lines.every((line) => !/did not update/.test(line)));
  assert.deepEqual(held, NEW_PATHS);
});

test("a skill the record names that is gone from disk stays gone", (t) => {
  const workspace = makeWorkspace();
  t.after(() => workspace.cleanup());
  git(workspace.root, "init", "-q");
  writeTaskSkills(workspace.root, { slug: "demo" });
  for (const relative of NEW_PATHS) fs.rmSync(path.join(workspace.root, relative));

  const lines = bringUpToDate(workspace.root, null, running);

  for (const relative of NEW_PATHS) assert.equal(exists(workspace.root, relative), false);
  assert.deepEqual(lines, []);
});

test("a root with no skill of ours gets nothing", (t) => {
  const workspace = makeWorkspace();
  t.after(() => workspace.cleanup());
  git(workspace.root, "init", "-q");
  fs.mkdirSync(path.join(workspace.root, SKILL_ROOTS[0]!, "team-skill"), { recursive: true });
  fs.writeFileSync(path.join(workspace.root, SKILL_ROOTS[0]!, "team-skill", "SKILL.md"), "The team's own skill.\n");

  const lines = bringUpToDate(workspace.root, null, running);

  for (const name of TASK_SKILLS) {
    for (const root of SKILL_ROOTS) assert.equal(exists(workspace.root, skillFile(root, name)), false);
  }
  assert.deepEqual(lines, []);
});

test("a block an older version wrote gets the surface pattern once, silently", (t) => {
  const workspace = makeWorkspace();
  t.after(() => workspace.cleanup());
  git(workspace.root, "init", "-q");
  writeFolderCopy(workspace.root, { slug: "demo" });
  const exclude = excludeFile(workspace.root)!;
  const older = fs.readFileSync(exclude, "utf8").replace("__carrick_surface_*\n", "");
  assert.notEqual(older, fs.readFileSync(exclude, "utf8"));
  fs.writeFileSync(exclude, older);
  recordCliVersion(workspace.root, "0.0.1");

  const lines = bringUpToDate(workspace.root, null, running);

  assert.ok(fs.readFileSync(exclude, "utf8").split("\n").includes("__carrick_surface_*"));
  assert.ok(lines.every((line) => !/surface|exclude/i.test(line)), lines.join("\n"));

  // Recorded equals running: the file is left alone.
  recordCliVersion(workspace.root, running);
  fs.writeFileSync(exclude, older);
  const past = new Date(Date.now() - 60_000);
  fs.utimesSync(exclude, past, past);
  bringUpToDate(workspace.root, null, running);
  assert.equal(fs.readFileSync(exclude, "utf8"), older);
  assert.equal(fs.statSync(exclude).mtimeMs, past.getTime());
});

// The launcher beside the Codex hook entries moves with the CLI, as the Claude Code copy does.

const CODEX_LAUNCHER = path.join(".codex", "carrick-hook.sh");
const OLD_LAUNCHER = "#!/bin/sh\n# an older launcher\nexit 0\n";

/** A git repo holding our Codex entries and an older launcher beside them. */
function codexInstallWithOldLauncher(): ReturnType<typeof makeWorkspace> {
  const workspace = makeWorkspace();
  git(workspace.root, "init", "-q");
  writeCodexHooks(workspace.root);
  fs.writeFileSync(path.join(workspace.root, CODEX_LAUNCHER), OLD_LAUNCHER);
  return workspace;
}

for (const [session, projectDir] of [
  ["Claude Code", (root: string) => root],
  ["Codex", () => null],
] as const) {
  test(`an old Codex launcher is rewritten from a ${session} session and hooks.json is not touched`, (t) => {
    const workspace = codexInstallWithOldLauncher();
    t.after(() => workspace.cleanup());
    const hooksBefore = fs.readFileSync(path.join(workspace.root, CODEX_HOOKS_FILE));

    bringUpToDate(workspace.root, projectDir(workspace.root), running);

    assert.equal(fs.readFileSync(path.join(workspace.root, CODEX_LAUNCHER), "utf8"), launcherSource());
    assert.ok(hooksBefore.equals(fs.readFileSync(path.join(workspace.root, CODEX_HOOKS_FILE))));
  });
}

test("a Codex launcher git tracks is held and named, not rewritten", (t) => {
  const workspace = codexInstallWithOldLauncher();
  t.after(() => workspace.cleanup());
  git(workspace.root, "add", "-f", CODEX_LAUNCHER);
  git(workspace.root, "commit", "-q", "-m", "tracked");
  const held: string[] = [];

  const lines = bringUpToDate(workspace.root, null, running, () => {}, held);

  assert.equal(fs.readFileSync(path.join(workspace.root, CODEX_LAUNCHER), "utf8"), OLD_LAUNCHER);
  assert.ok(held.includes(CODEX_LAUNCHER));
  assert.ok(lines.some((line) => line.includes(CODEX_LAUNCHER) && line.includes("git tracks")));
});

test("a Codex launcher with no hook entries of ours beside it is left alone", (t) => {
  const workspace = makeWorkspace();
  t.after(() => workspace.cleanup());
  git(workspace.root, "init", "-q");
  fs.mkdirSync(path.join(workspace.root, ".codex"));
  fs.writeFileSync(path.join(workspace.root, CODEX_LAUNCHER), OLD_LAUNCHER);

  bringUpToDate(workspace.root, null, running);

  assert.equal(fs.readFileSync(path.join(workspace.root, CODEX_LAUNCHER), "utf8"), OLD_LAUNCHER);
});
