// The hook entries in `.claude/settings.local.json` run from wherever a session
// starts (carrick#5035). Claude Code loads only the main checkout's local
// settings file when a session starts in a subfolder or a linked worktree, and
// sets CLAUDE_PROJECT_DIR to the START folder, so `$CLAUDE_PROJECT_DIR/.claude/…`
// names a launcher that is not there. The local file gets a per-machine call;
// the shared, committed file keeps the one with no machine path in it.

import assert from "node:assert/strict";
import { execFileSync, spawnSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import test from "node:test";

import { CLAUDE_LAUNCHER_CALL, CODEX_LAUNCHER_CALL, PLUGIN_LAUNCHER_CALL, writeLauncher } from "../src/init/launcher.ts";
import { LOCAL_SETTINGS, writeRepoCopy } from "../src/init/repo-copies.ts";
import { checkHooks, type HookMachine } from "../src/init/doctor.ts";
import { outdatedInstall } from "../src/init/outdated.ts";
import { bringUpToDate, updateHooks } from "../src/init/self-update.ts";
// A namespace, so a name the source lacks fails its own tests, not the file's load.
import * as settings from "../src/init/settings.ts";
import { currentVersion } from "../src/update.ts";

const posix = { skip: process.platform === "win32" ? "sh, git and POSIX paths" : false };
const running = currentVersion()!;
const SHARED = settings.SHARED_SETTINGS;
const LOCAL = LOCAL_SETTINGS;

const GIT_ENV = {
  ...process.env,
  GIT_AUTHOR_NAME: "t",
  GIT_AUTHOR_EMAIL: "t@t",
  GIT_COMMITTER_NAME: "t",
  GIT_COMMITTER_EMAIL: "t@t",
};

function git(dir: string, ...args: string[]): void {
  execFileSync("git", ["-c", "commit.gpgsign=false", ...args], { cwd: dir, stdio: "ignore", env: GIT_ENV });
}

/** The call a settings file at `root` holds, from the one function that gives it. */
function callFor(root: string, relative: string): string {
  return settings.launcherCallFor(root, relative);
}

/** The root names the entry has to survive: a plain one, and the ones a shell would split or end. */
const ROOT_NAMES = ["shop", "my repo", "o'brien", "x hook y"];

type Repo = { base: string; root: string; sub: string; inRepoWorktree: string; outsideWorktree: string };

/** A committed repo with a subfolder and a linked worktree inside it and one outside. */
function repoNamed(t: test.TestContext, name: string): Repo {
  const base = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), "carrick-local-call-")));
  t.after(() => fs.rmSync(base, { recursive: true, force: true }));
  const root = path.join(base, name);
  fs.mkdirSync(path.join(root, "src", "deep"), { recursive: true });
  fs.writeFileSync(path.join(root, "package.json"), "{}\n");
  git(root, "init", "-q", "-b", "main");
  git(root, "add", "package.json");
  git(root, "commit", "-q", "-m", "init");
  const inRepoWorktree = path.join(root, ".claude", "worktrees", "wt");
  const outsideWorktree = path.join(base, "outside wt");
  git(root, "worktree", "add", "-q", inRepoWorktree, "-b", "wt");
  git(root, "worktree", "add", "-q", outsideWorktree, "-b", "wt2");
  return { base, root, sub: path.join(root, "src", "deep"), inRepoWorktree, outsideWorktree };
}

/** A `carrick` that says what it was asked, and a PATH and HOME that hold nothing else of ours. */
function machine(base: string): { home: string; bin: string } {
  const home = path.join(base, "home");
  const bin = path.join(base, "bin");
  fs.mkdirSync(home, { recursive: true });
  fs.mkdirSync(bin, { recursive: true });
  fs.writeFileSync(path.join(bin, "carrick"), '#!/bin/sh\necho "stub $*"\n', { mode: 0o755 });
  return { home, bin };
}

/** Run one settings command the way Claude Code does: through sh, started in `cwd`, with CLAUDE_PROJECT_DIR set to it. */
function runEntry(command: string, cwd: string, m: { home: string; bin: string }, projectDir = cwd) {
  return spawnSync("sh", ["-c", command], {
    cwd,
    env: { HOME: m.home, PATH: `${m.bin}:/usr/bin:/bin`, CLAUDE_PROJECT_DIR: projectDir },
    encoding: "utf8",
    input: "",
  });
}

function localEntries(root: string) {
  return settings.installedCarrickHooks(fs.readFileSync(path.join(root, LOCAL), "utf8"));
}

for (const name of ROOT_NAMES) {
  test(`every entry init writes to settings.local.json runs from the root, a subfolder and both linked worktrees (root "${name}")`, posix, (t) => {
    const repo = repoNamed(t, name);
    const m = machine(repo.base);
    assert.ok(writeRepoCopy(repo.root, { slug: "shop" }));
    const entries = localEntries(repo.root);
    assert.equal(entries.length, settings.expectedCarrickHooks().length);
    const events = new Set<string>();
    for (const start of [repo.root, repo.sub, repo.inRepoWorktree, repo.outsideWorktree]) {
      for (const entry of entries) {
        const run = runEntry(entry.command, start, m);
        const word = entry.command.split(" ").at(-1)!;
        events.add(word);
        assert.equal(run.status, 0, `${word} from ${start}: ${run.stderr}`);
        assert.equal(run.stdout.trim(), `stub hook ${word}`, `${word} from ${start}`);
      }
    }
    assert.equal(events.size, entries.length, "every entry was run");
  });
}

test("an entry still finds the launcher in the folder Claude Code names when the repo moved", posix, (t) => {
  const repo = repoNamed(t, "shop");
  const m = machine(repo.base);
  writeRepoCopy(repo.root, { slug: "shop" });
  const entries = localEntries(repo.root);
  const moved = path.join(repo.base, "moved");
  fs.renameSync(repo.root, moved);
  for (const entry of entries) {
    const run = runEntry(entry.command, moved, m);
    assert.equal(run.status, 0, run.stderr);
    assert.equal(run.stdout.trim(), `stub hook ${entry.command.split(" ").at(-1)}`);
  }
});

test("the shared file keeps the one call with no machine path, and the local file's differs from it", () => {
  const root = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), "carrick-local-call-fn-")));
  try {
    assert.equal(callFor(root, SHARED), CLAUDE_LAUNCHER_CALL);
    const local = callFor(root, LOCAL);
    assert.notEqual(local, CLAUDE_LAUNCHER_CALL);
    assert.ok(local.includes(root));
    assert.ok(local.includes('"$CLAUDE_PROJECT_DIR/.claude/carrick-hook.sh"'));
    assert.ok(!CLAUDE_LAUNCHER_CALL.includes(root));
  } finally {
    fs.rmSync(root, { recursive: true, force: true });
  }
});

/** A settings.local.json an older version wrote: the shared call, and a former timeout on post-edit. */
function oldLocal(): string {
  const document = JSON.parse(settings.mergeCarrickHooks(null, CLAUDE_LAUNCHER_CALL).body);
  document.permissions = { allow: ["Read"] };
  return `${JSON.stringify(document, null, 2)}\n`;
}

function root(t: test.TestContext): string {
  const dir = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), "carrick-local-su-")));
  t.after(() => fs.rmSync(dir, { recursive: true, force: true }));
  fs.mkdirSync(path.join(dir, ".carrick"), { recursive: true });
  fs.writeFileSync(path.join(dir, ".carrick", "index.json"), "{}");
  return dir;
}

function put(dir: string, relative: string, body: string): string {
  const target = path.join(dir, relative);
  fs.mkdirSync(path.dirname(target), { recursive: true });
  fs.writeFileSync(target, body);
  return target;
}

test("a session at the root moves an old-form settings.local.json to the per-machine form", (t) => {
  const dir = root(t);
  const file = put(dir, LOCAL, oldLocal());
  assert.deepEqual(updateHooks(dir, dir, running), [LOCAL]);
  assert.deepEqual(
    settings.installedCarrickHooks(fs.readFileSync(file, "utf8")),
    settings.expectedCarrickHooks(callFor(dir, LOCAL)),
  );
});

test("a settings.local.json already in the per-machine form is byte for byte unchanged on a version bump", (t) => {
  const dir = root(t);
  const body = settings.mergeCarrickHooks(null, callFor(dir, LOCAL)).body;
  const file = put(dir, LOCAL, body);
  writeLauncher(path.dirname(file));
  const mtime = fs.statSync(file).mtimeMs;
  assert.deepEqual(updateHooks(dir, dir, "9.9.9"), []);
  assert.deepEqual(updateHooks(dir, dir, "9.9.10"), []);
  assert.equal(fs.readFileSync(file, "utf8"), body);
  assert.equal(fs.statSync(file).mtimeMs, mtime);
});

test("a shared settings.json is never given an absolute path", (t) => {
  const dir = root(t);
  const older = JSON.parse(settings.mergeCarrickHooks(null, "carrick").body);
  const file = put(dir, SHARED, `${JSON.stringify(older, null, 2)}\n`);
  assert.deepEqual(updateHooks(dir, dir, running), [SHARED]);
  const after = fs.readFileSync(file, "utf8");
  assert.ok(!after.includes(dir), after);
  assert.deepEqual(settings.installedCarrickHooks(after), settings.expectedCarrickHooks(CLAUDE_LAUNCHER_CALL));
});

test("a linked worktree that holds its own settings.local.json gets that folder's own call", posix, (t) => {
  const repo = repoNamed(t, "shop");
  const file = put(repo.outsideWorktree, LOCAL, oldLocal());
  assert.deepEqual(updateHooks(repo.root, repo.outsideWorktree, running), [LOCAL]);
  assert.deepEqual(
    settings.installedCarrickHooks(fs.readFileSync(file, "utf8")),
    settings.expectedCarrickHooks(callFor(repo.outsideWorktree, LOCAL)),
  );
  assert.ok(fs.readFileSync(file, "utf8").includes("outside wt"));
});

test("a session started in a subfolder or a linked worktree writes nothing there and leaves the root's file alone", posix, (t) => {
  const repo = repoNamed(t, "shop");
  fs.mkdirSync(path.join(repo.root, ".carrick"), { recursive: true });
  fs.writeFileSync(path.join(repo.root, ".carrick", "index.json"), "{}");
  const file = put(repo.root, LOCAL, oldLocal());
  const before = fs.readFileSync(file, "utf8");
  for (const start of [repo.sub, repo.inRepoWorktree, repo.outsideWorktree]) {
    bringUpToDate(repo.root, start, running);
    assert.equal(fs.existsSync(path.join(start, ".claude", "settings.local.json")), false, start);
    assert.equal(fs.existsSync(path.join(start, ".claude", "settings.json")), false, start);
    assert.equal(fs.existsSync(path.join(start, ".claude", "carrick-hook.sh")), false, start);
  }
  assert.equal(fs.readFileSync(file, "utf8"), before);
});

// outdated and doctor.

function hookMachine(): HookMachine {
  return { onPath: () => "/usr/bin/carrick", where: () => "/usr/bin/carrick", node: "26.0.0" };
}

test("outdated: the per-machine and shared forms are current in the local file, a bare call is stale there, the shared form is current in the shared file", (t) => {
  const dir = root(t);
  put(dir, LOCAL, settings.mergeCarrickHooks(null, callFor(dir, LOCAL)).body);
  writeLauncher(path.join(dir, ".claude"));
  assert.deepEqual(outdatedInstall(dir).hooks, []);

  // Either call is current there: a tracked local file keeps the shared one, and
  // outdated runs no git to tell. An older version's bare entries are stale.
  fs.writeFileSync(path.join(dir, LOCAL), settings.mergeCarrickHooks(null, CLAUDE_LAUNCHER_CALL).body);
  assert.deepEqual(outdatedInstall(dir).hooks, []);
  fs.writeFileSync(path.join(dir, LOCAL), settings.mergeCarrickHooks(null, "carrick").body);
  assert.deepEqual(outdatedInstall(dir).hooks, [LOCAL]);

  fs.rmSync(path.join(dir, LOCAL));
  put(dir, SHARED, settings.mergeCarrickHooks(null, CLAUDE_LAUNCHER_CALL).body);
  assert.deepEqual(outdatedInstall(dir).hooks, []);
});

test("doctor: the per-machine form in the local file is current, the old form there is not, and the shared form in the shared file is", (t) => {
  const dir = root(t);
  put(dir, LOCAL, settings.mergeCarrickHooks(null, callFor(dir, LOCAL)).body);
  writeLauncher(path.join(dir, ".claude"));
  const current = checkHooks(dir, hookMachine());
  assert.equal(current[0]!.level, "done", current.map((line) => line.text).join("\n"));

  fs.writeFileSync(path.join(dir, LOCAL), settings.mergeCarrickHooks(null, CLAUDE_LAUNCHER_CALL).body);
  const stale = checkHooks(dir, hookMachine());
  assert.equal(stale[0]!.level, "warn");
  assert.match(stale[0]!.text, /not the ones this version installs.*Re-run `carrick init`/);

  fs.rmSync(path.join(dir, LOCAL));
  put(dir, SHARED, settings.mergeCarrickHooks(null, CLAUDE_LAUNCHER_CALL).body);
  assert.equal(checkHooks(dir, hookMachine())[0]!.level, "done");
});

test("a settings.local.json git tracks keeps the shared call: no machine path, nothing held, nothing for doctor or outdated to say", posix, (t) => {
  const repo = repoNamed(t, "shop");
  const body = settings.mergeCarrickHooks(null, CLAUDE_LAUNCHER_CALL).body;
  const file = put(repo.root, LOCAL, body);
  writeLauncher(path.dirname(file));
  git(repo.root, "add", "-f", LOCAL);
  git(repo.root, "commit", "-q", "-m", "tracked");
  const held: string[] = [];
  for (const version of [running, "9.9.9"]) {
    assert.deepEqual(updateHooks(repo.root, repo.root, version, settings.mergeCarrickHooks, new Set([LOCAL]), held), []);
  }
  assert.deepEqual(held, []);
  assert.equal(fs.readFileSync(file, "utf8"), body);
  assert.deepEqual(outdatedInstall(repo.root).hooks, []);
  assert.equal(checkHooks(repo.root, hookMachine())[0]!.level, "done");
});

// isOurs, remove, and init twice.

const NEW_FORM_ROOTS = ["/work/shop", "/work/my repo", "/work/o'brien", "/work/x hook y", "/work/a hook b hook c"];

test("isOurs takes every form of ours and nothing a user wrote", () => {
  const ours = [
    "carrick hook post-edit",
    '"/opt/my tools/carrick/bin/carrick.mjs" hook stop',
    "/usr/local/bin/carrick hook session-start",
    `${CLAUDE_LAUNCHER_CALL} hook post-bash`,
    `${CODEX_LAUNCHER_CALL} hook post-read`,
    `${PLUGIN_LAUNCHER_CALL} hook user-prompt`,
    ...NEW_FORM_ROOTS.map((r) => `${settings.launcherCallFor(r, LOCAL)} hook post-search`),
  ];
  for (const command of ours) assert.equal(settings.isOurs({ type: "command", command }), true, command);
  const theirs = [
    "echo hook x",
    "eslint --fix",
    "sh ./scripts/lint.sh hook post-edit",
    'sh "$CLAUDE_PROJECT_DIR/.claude/session-start.sh"',
    "node ./my-hook.js hook stop",
  ];
  for (const command of theirs) assert.equal(settings.isOurs({ type: "command", command }), false, command);
});

test("remove takes the per-machine form out on every awkward root, and a second init leaves one set of entries", () => {
  for (const r of NEW_FORM_ROOTS) {
    const call = settings.launcherCallFor(r, LOCAL);
    const mine = JSON.stringify({ hooks: { PostToolUse: [{ matcher: "Bash", hooks: [{ type: "command", command: "echo mine" }] }] } }, null, 2);
    const once = settings.mergeCarrickHooks(mine, call);
    assert.equal(settings.installedCarrickHooks(once.body).length, settings.expectedCarrickHooks(call).length, r);
    const twice = settings.mergeCarrickHooks(once.body, call);
    assert.equal(twice.changed, false, r);
    assert.equal(twice.body, once.body, r);
    // An older call in the same file is replaced, not added to.
    const swapped = settings.mergeCarrickHooks(settings.mergeCarrickHooks(mine, CLAUDE_LAUNCHER_CALL).body, call);
    assert.equal(settings.installedCarrickHooks(swapped.body).length, settings.expectedCarrickHooks(call).length, r);
    const removed = settings.removeCarrickHooks(twice.body);
    assert.equal(removed.changed, true, r);
    assert.deepEqual(settings.installedCarrickHooks(removed.body), [], r);
    assert.ok(removed.body.includes("echo mine"), r);
  }
});

test("init twice writes one set of entries and leaves the file's bytes alone", posix, (t) => {
  const repo = repoNamed(t, "x hook y");
  writeRepoCopy(repo.root, { slug: "shop" });
  const file = path.join(repo.root, LOCAL);
  const first = fs.readFileSync(file, "utf8");
  const mtime = fs.statSync(file).mtimeMs;
  writeRepoCopy(repo.root, { slug: "shop" });
  assert.equal(fs.readFileSync(file, "utf8"), first);
  assert.equal(fs.statSync(file).mtimeMs, mtime);
  assert.equal(localEntries(repo.root).length, settings.expectedCarrickHooks().length);
});

test("a root reached through a symlink gives the same call, and a second run does not rewrite", posix, (t) => {
  const repo = repoNamed(t, "shop");
  const link = path.join(repo.base, "link");
  fs.symlinkSync(repo.root, link);
  assert.equal(callFor(link, LOCAL), callFor(repo.root, LOCAL));
  writeRepoCopy(link, { slug: "shop" });
  const file = path.join(repo.root, LOCAL);
  const first = fs.readFileSync(file, "utf8");
  const mtime = fs.statSync(file).mtimeMs;
  writeRepoCopy(repo.root, { slug: "shop" });
  writeRepoCopy(link, { slug: "shop" });
  assert.equal(fs.readFileSync(file, "utf8"), first);
  assert.equal(fs.statSync(file).mtimeMs, mtime);
});
