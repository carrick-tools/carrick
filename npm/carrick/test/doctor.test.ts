// What `carrick doctor` reports, and — more importantly — what it does not.
//
// Exit is non-zero on any finding, so every check here has a pair: the shape a
// healthy repo has, which must produce no finding, and the shape that is
// actually broken, which must. The healthy half is the half that matters. A
// doctor that fires on a workflow someone added a deploy step to, or on a
// monorepo whose tsconfig sits inside its service directory, is a command
// people turn off.
//
// Every test states its own workspace, and the executable one states its own
// HOME, so nothing here can read or write the machine it runs on.

import assert from "node:assert/strict";
import test from "node:test";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { CLAUDE_LAUNCHER_CALL, writeLauncher } from "../src/init/launcher.ts";
import { spawnSync } from "node:child_process";
import { fileURLToPath } from "node:url";

import {
  checkCompilerCoverage,
  checkDeclaredPaths,
  checkHooks,
  checkIndex,
  checkMcp,
  checkPathVersion,
  checkTaskSkills,
  configuredRepos,
  declaredServices,
  findingCount,
  parseArgs,
  type GitReader,
  type HookMachine,
  type Line,
} from "../src/init/doctor.ts";
import { expectedCarrickHooks, installedCarrickHooks, mergeCarrickHooks } from "../src/init/settings.ts";
import {
  inspectTaskSkills,
  skillFile,
  SKILL_ROOTS,
  stamped,
  writeTaskSkills,
} from "../src/init/task-skills.ts";
import { recordCliVersion } from "../src/init/outdated.ts";
import { statusFixture } from "./helpers.ts";
import { placedPath } from "../src/held/paths.ts";
import { writeState } from "../src/held/state.ts";
import type { StatusResult } from "../src/contract.ts";

const packageRoot = path.dirname(path.dirname(fileURLToPath(import.meta.url)));
// A Carrick workflow left in a repo: doctor says nothing about it.
const workflowPath = ".github/workflows/carrick.yml";
const leftoverWorkflow = "name: Carrick\n";

/** A throwaway workspace, one repo, with whatever files a test names. */
function workspace(files: Record<string, string>): string {
  const root = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), "carrick-doctor-")));
  for (const [relative, body] of Object.entries(files)) {
    const target = path.join(root, relative);
    fs.mkdirSync(path.dirname(target), { recursive: true });
    fs.writeFileSync(target, body);
  }
  return root;
}

function texts(lines: Line[]): string[] {
  return lines.map((line) => `${line.level}: ${line.text}`);
}

test("doctor reads its arguments", () => {
  assert.deepEqual(parseArgs([], "/work"), { workspace: "/work" });
  assert.deepEqual(parseArgs(["repo"], "/work"), { workspace: "/work/repo" });
  assert.deepEqual(parseArgs(["-w", "/elsewhere"], "/work"), { workspace: "/elsewhere" });
  assert.match(parseArgs(["--workspace"], "/work") as string, /needs a directory/);
  assert.match(parseArgs(["--nonsense"], "/work") as string, /unknown option/);
  assert.match(parseArgs(["--help"], "/work") as string, /^carrick doctor/);
});

test("a config whose paths are all there is one line and no finding", () => {
  // The tsconfig is INSIDE the service directory, which is where the scanner
  // resolves it from: a doctor that joined it to the repo root would report a
  // missing file on every monorepo that declares one.
  const root = workspace({
    "carrick.json": JSON.stringify({
      services: [
        { serviceName: "api", directory: "api", tsconfig: "tsconfig.json", include: ["packages/shared"] },
        { serviceName: "web", directory: "web" },
      ],
    }),
    "api/tsconfig.json": "{}",
    "api/src/index.ts": "export {};\n",
    "web/index.ts": "export {};\n",
    "packages/shared/index.ts": "export {};\n",
  });
  const lines = checkDeclaredPaths(configuredRepos(root));
  assert.equal(findingCount(lines), 0, texts(lines).join("\n"));
  assert.deepEqual(texts(lines), ["done: Declared paths exist: 4 in 1 carrick.json file(s)."]);
  fs.rmSync(root, { recursive: true, force: true });
});

test("every kind of path a config can declare and not have is named", () => {
  const root = workspace({
    "carrick.json": JSON.stringify({
      serviceName: "api",
      directory: "api",
      tsconfig: "tsconfig.json",
      include: ["packages/shared"],
    }),
    "api/src/index.ts": "export {};\n",
  });
  const lines = checkDeclaredPaths(configuredRepos(root));
  assert.equal(findingCount(lines), 2, texts(lines).join("\n"));
  assert.ok(lines.some((line) => line.text.includes('includes "packages/shared"')));
  assert.ok(lines.some((line) => line.text.includes('declares tsconfig "tsconfig.json"')));
  // The directory itself is there, so it is not among them.
  assert.ok(!lines.some((line) => line.text.includes("declares directory")));
  fs.rmSync(root, { recursive: true, force: true });
});

test("a declared GraphQL schema is found through its glob, even under a build folder, and a missing one is named", () => {
  const root = workspace({
    "carrick.json": JSON.stringify({
      services: [
        {
          serviceName: "api",
          directory: "api",
          graphqlSchemas: ["web/dist/**/*.graphql", "api/schema.graphql"],
        },
        { serviceName: "web", directory: "web" },
      ],
    }),
    "api/src/index.ts": "export {};\n",
    "web/index.ts": "export {};\n",
    "web/dist/graphql/schema.graphql": "type Query { widgets: [String!]! }\n",
  });
  const lines = checkDeclaredPaths(configuredRepos(root));
  assert.equal(findingCount(lines), 1, texts(lines).join("\n"));
  assert.ok(
    lines.some((line) => line.text.includes('declares graphqlSchemas "api/schema.graphql", which matches no file')),
    texts(lines).join("\n"),
  );
  assert.ok(!lines.some((line) => line.text.includes("web/dist/**/*.graphql")));
  fs.rmSync(root, { recursive: true, force: true });
});

test("a missing service directory, and a config that is not JSON", () => {
  const gone = workspace({ "carrick.json": JSON.stringify({ serviceName: "api", directory: "api" }) });
  assert.match(checkDeclaredPaths(configuredRepos(gone))[0]!.text, /declares directory "api"/);

  // A file that will not parse is not an absent one: one sentence, not two.
  const broken = workspace({ "carrick.json": "{ oops" });
  const brokenLines = checkDeclaredPaths(configuredRepos(broken));
  assert.equal(brokenLines.length, 1, texts(brokenLines).join("\n"));
  assert.equal(brokenLines[0]!.level, "refuse");
  assert.match(brokenLines[0]!.text, /not valid JSON/);

  for (const root of [gone, broken]) fs.rmSync(root, { recursive: true, force: true });
});

// carrick#3361: the config comes from Carrick, so a workspace with no
// carrick.json is the ordinary one, and doctor says where the config is
// rather than sending anyone to write one.
test("a workspace with no carrick.json is no finding, and the line names the config Carrick holds", () => {
  const root = workspace({ ".git/HEAD": "ref: refs/heads/main\n", "src/index.ts": "export {};\n" });
  const lines = checkDeclaredPaths(configuredRepos(root));
  assert.equal(findingCount(lines), 0, texts(lines).join("\n"));
  assert.deepEqual(texts(lines), ["done: Service config: Carrick holds it for this project, so no repo here needs a carrick.json."]);
  fs.rmSync(root, { recursive: true, force: true });
});

test("doctor's help names no template to match and no config to write", () => {
  const help = parseArgs(["--help"]);
  assert.equal(typeof help, "string");
  assert.doesNotMatch(String(help), /current template|derives one|for your agent to write|workflow/);
});

test("a sibling repo with no carrick.json is no line at all: its config is Carrick's", () => {
  const root = workspace({
    "carrick.json": JSON.stringify({ serviceName: "api" }),
    "notes/.git": "gitdir: elsewhere\n",
    "notes/README.md": "not a Carrick repo\n",
  });
  const lines = checkDeclaredPaths(configuredRepos(root));
  assert.equal(findingCount(lines), 0, texts(lines).join("\n"));
  assert.ok(!texts(lines).some((line) => line.includes("notes")), texts(lines).join("\n"));
  fs.rmSync(root, { recursive: true, force: true });
});

// The folder that HOLDS the repos is not one of them. `repoRoots` always
// includes the root, because in a single-repo workspace the root is the repo;
// in a folder of repos it has no `.git` and no config of its own, and it was
// reported under its basename as a repo with nothing indexed — which in a
// folder named after one of its repos reads as a statement about that repo
// (carrick#1365).
test("the folder holding the repos is not reported as a repo", () => {
  const root = workspace({
    "api/.git": "gitdir: elsewhere\n",
    "api/carrick.json": JSON.stringify({ serviceName: "api" }),
    "web/.git": "gitdir: elsewhere\n",
    "web/carrick.json": JSON.stringify({ serviceName: "web" }),
  });
  const labels = configuredRepos(root).map((repo) => repo.label);
  assert.deepEqual(labels, ["api", "web"]);
  assert.equal(findingCount(checkDeclaredPaths(configuredRepos(root))), 0);
  fs.rmSync(root, { recursive: true, force: true });
});

// A repo the workspace file excludes is a repo nothing else looks at: the
// derivation drops it, the scans never walk it, and the read path refuses to
// answer from it. Doctor was the one surface still auditing it (carrick#1365).
test("a repo the workspace file excludes is not audited", () => {
  const root = workspace({
    "api/.git": "gitdir: elsewhere\n",
    "api/carrick.json": JSON.stringify({ serviceName: "api" }),
    "notes/.git": "gitdir: elsewhere\n",
    "notes/README.md": "not a Carrick repo\n",
    "carrick-workspace.json": JSON.stringify({ exclude: ["notes"] }),
  });
  const lines = checkDeclaredPaths(configuredRepos(root));
  assert.deepEqual(
    configuredRepos(root).map((repo) => repo.label),
    ["api"],
  );
  assert.ok(!texts(lines).some((line) => line.includes("notes")), texts(lines).join("\n"));
  fs.rmSync(root, { recursive: true, force: true });
});

test("the services a config declares, flat and as an array", () => {
  assert.deepEqual(declaredServices({ serviceName: "api", directory: "src", include: ["shared"] }), [
    { name: "api", include: ["shared"], graphqlSchemas: [], directory: "src" },
  ]);
  // `services` wins over its sibling flat fields, as `Config::load_services` does.
  assert.deepEqual(
    declaredServices({ serviceName: "ignored", services: [{ name: "api", directory: "api" }] }),
    [{ name: "api", include: [], graphqlSchemas: [], directory: "api" }],
  );
  // A service with nothing to place is one service at the repo root.
  assert.deepEqual(declaredServices({ internalEnvVars: ["API_URL"] }), [{ name: "service 1", include: [], graphqlSchemas: [] }]);
});


/** A machine where `carrick` is wherever the test says it is. */
function hookMachine(overrides: Partial<HookMachine> = {}): HookMachine {
  return {
    onPath: () => null,
    where: () => null,
    node: "26.0.0",
    ...overrides,
  };
}

/** A workspace holding the entries this version writes, and the launcher they call. */
function withHooks(command: string | null, launcher = true): string {
  const root = workspace({});
  if (command !== null) {
    fs.mkdirSync(path.join(root, ".claude"), { recursive: true });
    fs.writeFileSync(path.join(root, ".claude", "settings.json"), mergeCarrickHooks(null, command).body);
    if (launcher) writeLauncher(path.join(root, ".claude"));
  }
  return root;
}

test("hooks that are installed and current, with carrick on PATH", () => {
  const root = withHooks(CLAUDE_LAUNCHER_CALL);
  const lines = checkHooks(
    root,
    hookMachine({ onPath: () => "/usr/bin/carrick", where: () => "/usr/bin/carrick" }),
  );
  assert.equal(findingCount(lines), 0, texts(lines).join("\n"));
  assert.match(lines[0]!.text, /^Agent hooks are installed here and run `carrick` on PATH/);
  fs.rmSync(root, { recursive: true, force: true });
});

test("an install under another Node than this shell's is named, and the hooks still run it", () => {
  const root = withHooks(CLAUDE_LAUNCHER_CALL);
  const lines = checkHooks(
    root,
    hookMachine({ where: () => "/home/dev/.nvm/versions/node/v24.9.0/bin/carrick", node: "26.1.0" }),
  );
  assert.equal(lines[0]!.level, "warn");
  assert.match(lines[0]!.text, /installed under Node 24\.9\.0 .*this shell runs Node 26\.1\.0/);
  assert.match(lines[0]!.text, /Agent hooks still work/);
  fs.rmSync(root, { recursive: true, force: true });
});

test("the ways a hook entry stops working, each named", () => {
  const missing = workspace({});
  assert.match(checkHooks(missing, hookMachine())[0]!.text, /No \.claude settings in this folder/);

  const empty = workspace({ ".claude/settings.json": '{ "permissions": { "allow": [] } }' });
  assert.match(checkHooks(empty, hookMachine())[0]!.text, /No Carrick hook entries/);

  // Installed nowhere: the launcher finds nothing.
  const gone = withHooks(CLAUDE_LAUNCHER_CALL);
  const goneLines = checkHooks(gone, hookMachine());
  assert.equal(goneLines[0]!.level, "refuse");
  assert.match(goneLines[0]!.text, /not installed for this shell or under any Node version manager/);

  // Entries an older version wrote: a bare command, and an absolute path.
  for (const old of ["carrick", "/opt/old/carrick/bin/carrick.mjs"]) {
    const stale = withHooks(old);
    const staleLines = checkHooks(stale, hookMachine({ onPath: () => "/usr/bin/carrick" }));
    assert.equal(staleLines[0]!.level, "warn");
    assert.match(staleLines[0]!.text, /not the ones this version installs.*Re-run `carrick init`/);
    fs.rmSync(stale, { recursive: true, force: true });
  }

  // The entries are current and the file they call is gone.
  const noLauncher = withHooks(CLAUDE_LAUNCHER_CALL, false);
  const noLauncherLines = checkHooks(noLauncher, hookMachine({ where: () => "/usr/bin/carrick" }));
  assert.equal(noLauncherLines[0]!.level, "warn");
  assert.match(noLauncherLines[0]!.text, /carrick-hook\.sh is missing/);

  const broken = workspace({ ".claude/settings.json": "{ oops" });
  assert.equal(checkHooks(broken, hookMachine())[0]!.level, "refuse");

  for (const root of [missing, empty, gone, noLauncher, broken]) {
    fs.rmSync(root, { recursive: true, force: true });
  }
});

test("a settings file holding last version's entries is a finding, not a pass", () => {
  // The entries are ours by every test `isOurs` applies, and the SessionStart
  // one this version writes is not there: "present" is not "current".
  const settings = (matcher: string): string =>
    JSON.stringify(
      {
        hooks: {
          PostToolUse: [
            { matcher, hooks: [{ type: "command", command: "carrick hook post-edit", timeout: 15 }] },
          ],
        },
      },
      null,
      2,
    );
  const onPath = hookMachine({ onPath: () => "/usr/bin/carrick", where: () => "/usr/bin/carrick" });

  const noSessionStart = workspace({ ".claude/settings.json": settings("Write|Edit|MultiEdit") });
  const lines = checkHooks(noSessionStart, onPath);
  assert.equal(findingCount(lines), 1, texts(lines).join("\n"));
  // Both of the entries that settings file lacks are named, so a check that
  // learns a new entry (the Stop hook, carrick#1330) reports it without a
  // line of its own here.
  // The Read hook (carrick#2069) is missing from this file too, and named first.
  assert.match(lines[0]!.text, /not the ones this version installs: PostToolUse `.*hook post-read`/);
  assert.match(lines[0]!.text, /SessionStart `.*hook session-start`/);
  assert.match(lines[0]!.text, /Stop `.*hook stop`/);

  // A matcher that no longer covers every editing tool is the same failure:
  // the entry is ours, it runs, and it never fires on a MultiEdit.
  const oldMatcher = workspace({ ".claude/settings.json": settings("Write|Edit") });
  const matcherLines = checkHooks(oldMatcher, onPath);
  assert.equal(findingCount(matcherLines), 1);
  assert.match(matcherLines[0]!.text, /PostToolUse .+ \(matcher Write\|Edit\|MultiEdit\|write\|edit\|apply_patch\)/);

  for (const root of [noSessionStart, oldMatcher]) fs.rmSync(root, { recursive: true, force: true });
});

// carrick#1331 item 1, and carrick#1333: doctor could not see the eight skill
// files at all, and an upgrade leaves them behind silently. Three different
// things with three different answers, so a reader knows which of their files
// `carrick init` will rewrite and which it will not touch.
test("missing skills, skills an older version wrote, and skills edited here", () => {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "carrick-doctor-skills-"));
  try {
    writeTaskSkills(dir, { slug: "acme-index" });
    // Current and untouched: no finding, and one line saying so.
    const healthy = checkTaskSkills(inspectTaskSkills(dir));
    assert.equal(findingCount(healthy), 0, texts(healthy).join("\n"));
    assert.match(healthy[0]!.text, /Task skills installed here and current/);

    // One body an older release rendered, stamped as that release stamped it.
    const stale = path.join(dir, skillFile(SKILL_ROOTS[0]!, "carrick-drift"));
    const body = fs.readFileSync(stale, "utf8").split("\n<!-- carrick:skill")[0]!;
    fs.writeFileSync(stale, stamped(`${body}\nA step an older version had.\n`));
    // One somebody here has changed.
    fs.appendFileSync(path.join(dir, skillFile(SKILL_ROOTS[1]!, "carrick-reuse")), "\nOurs.\n");
    // And one deleted.
    fs.rmSync(path.join(dir, skillFile(SKILL_ROOTS[0]!, "carrick-census")));

    const lines = checkTaskSkills(inspectTaskSkills(dir));
    const all = texts(lines).join("\n");
    // Missing and outdated are faults; an edited file is a note, because a
    // team that changed a skill meant to and doctor exits non-zero on faults.
    assert.equal(findingCount(lines), 2, all);
    assert.match(all, /1 of the 10 task skill file\(s\) are missing here/);
    assert.match(all, /1 task skill file\(s\) here were written by an older version of carrick/);
    // One file is named as one, not as the first of several (carrick#1574).
    assert.match(all, /carrick-census\/SKILL\.md\), so your agent/);
    assert.match(all, /carrick-drift\/SKILL\.md\)\. Re-run/);
    assert.doesNotMatch(all, /and others/);
    assert.match(all, /carrick-reuse\/SKILL\.md has been edited here/);
    assert.equal(lines.find((line) => line.text.includes("edited here"))?.level, "say");
  } finally {
    fs.rmSync(dir, { recursive: true, force: true });
  }
});

test("doctor reports the carrick a hook here will actually run", () => {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "carrick-doctor-version-"));
  const found = (version: string | null) => ({
    binary: "/usr/local/bin/carrick",
    real: "/usr/local/lib/node_modules/carrick/bin/carrick.mjs",
    version,
  });
  try {
    fs.mkdirSync(path.join(dir, ".carrick"), { recursive: true });
    // A workspace init has never run in says nothing: there are no hooks here
    // for a version to be wrong for.
    assert.deepEqual(checkPathVersion(dir, found("0.3.81")), []);

    recordCliVersion(dir, "0.3.84");
    const healthy = checkPathVersion(dir, found("0.3.84"));
    assert.equal(findingCount(healthy), 0, texts(healthy).join("\n"));

    const stale = checkPathVersion(dir, found("0.3.81"));
    assert.equal(findingCount(stale), 1, texts(stale).join("\n"));
    assert.match(stale[0]!.text, /on PATH is 0\.3\.81 and 0\.3\.84 set this workspace up/);
    assert.match(stale[0]!.text, /npm install -g carrick@0\.3\.84/);

    // The other way round is a machine somebody already upgraded, so the fix is
    // the files, not the install: naming a command there names a DOWNGRADE.
    const ahead = checkPathVersion(dir, found("0.4.0"));
    assert.equal(findingCount(ahead), 1, texts(ahead).join("\n"));
    assert.match(ahead[0]!.text, /carrick init/);
    assert.doesNotMatch(ahead[0]!.text, /install -g/);

    // Nothing on PATH at all is the same fault with a different fix: the hooks
    // here name a command this machine cannot resolve.
    const missing = checkPathVersion(dir, null);
    assert.equal(findingCount(missing), 1, texts(missing).join("\n"));
    assert.match(missing[0]!.text, /nothing answers to `carrick` on PATH/);

    // A shim that will not say which version it is is a note, not a fault.
    const unknown = checkPathVersion(dir, found(null));
    assert.equal(findingCount(unknown), 0, texts(unknown).join("\n"));
  } finally {
    fs.rmSync(dir, { recursive: true, force: true });
  }
});

test(
  "a real doctor run reports the carrick on PATH against the one that set the workspace up",
  { skip: process.platform === "win32" ? "the fake carrick needs a POSIX shebang" : false },
  () => {
    // The check above proves what the function answers; this proves the command
    // asks it. `carrick` is put on PATH here rather than trusted to be on the
    // machine's, so the line is the same on a laptop and on a runner.
    const root = workspace({ "carrick.json": JSON.stringify({ serviceName: "api" }) });
    const home = fs.mkdtempSync(path.join(os.tmpdir(), "carrick-doctor-home-"));
    const bin = path.join(home, "bin");
    fs.mkdirSync(bin, { recursive: true });
    fs.writeFileSync(path.join(bin, "carrick"), "#!/bin/sh\necho 0.3.81\n", { mode: 0o755 });
    fs.mkdirSync(path.join(root, ".carrick"), { recursive: true });
    recordCliVersion(root, "0.3.84");
    try {
      const run = spawnSync(
        process.execPath,
        [path.join(packageRoot, "bin", "carrick.mjs"), "doctor", root],
        {
          encoding: "utf8",
          env: {
            ...process.env,
            PATH: [bin, process.env["PATH"] ?? ""].join(path.delimiter),
            HOME: home,
            USERPROFILE: home,
            XDG_CONFIG_HOME: path.join(home, ".config"),
            CLAUDE_CONFIG_DIR: path.join(home, ".claude-config"),
            APPDATA: path.join(home, "AppData"),
            CARRICK_BIN: path.join(packageRoot, "test", "fake-carrick.mjs"),
            CARRICK_NO_UPDATE_CHECK: "1",
          },
        },
      );
      assert.match(
        run.stdout,
        /on PATH is 0\.3\.81 and 0\.3\.84 set this workspace up/,
        `${run.stdout}\n${run.stderr}`,
      );
    } finally {
      for (const target of [root, home]) fs.rmSync(target, { recursive: true, force: true });
    }
  },
);

test("the hook reader sees exactly what the writer wrote", () => {
  for (const command of ["carrick", '"/opt/my tools/carrick/bin/carrick.mjs"']) {
    const body = mergeCarrickHooks(null, command).body;
    assert.deepEqual(installedCarrickHooks(body), expectedCarrickHooks(command));
  }
  // Somebody else's hooks are not ours, whatever they run.
  const others = JSON.stringify({
    hooks: { PostToolUse: [{ hooks: [{ type: "command", command: "eslint --fix" }] }] },
  });
  assert.deepEqual(installedCarrickHooks(others), []);
});

test("an MCP client that is connected, one that is not, and one pointing elsewhere", () => {
  assert.equal(findingCount(checkMcp([{ client: "Cursor", state: "connected", detail: "url" }])), 0);
  assert.deepEqual(texts(checkMcp([])), [
    "say: No agent client on this machine holds an MCP configuration, so there is none to check.",
  ]);
  const mixed = checkMcp([
    { client: "Claude Code", state: "connected", detail: "https://api.carrick.tools/mcp" },
    { client: "Cursor", state: "absent", detail: "no \"carrick\" server in /home/dev/.cursor/mcp.json" },
    { client: "VS Code", state: "elsewhere", detail: '"carrick" in /x/mcp.json points at http://localhost:9000' },
  ]);
  assert.equal(findingCount(mixed), 2);
  assert.match(mixed[0]!.text, /Cursor is on this machine and is not connected/);
  assert.match(mixed[1]!.text, /points at http:\/\/localhost:9000/);
});

// An entry that answers is not a finding, whatever headers it does or does
// not carry. The install id is a field on the server's log line, and the
// repair this used to print — remove the server and add it again — costs the
// reader the sign-in it is keyed under (`mcp.ts`, carrick#1365). A healthy
// install must exit zero, and this was the one thing standing between the
// owner's install and that.
test("a connected entry is not a finding, whatever it carries", () => {
  const lines = checkMcp([
    { client: "Claude Code", state: "connected", detail: "https://api.carrick.tools/mcp" },
    { client: "Cursor", state: "connected", detail: "https://api.carrick.tools/mcp" },
  ]);
  assert.equal(findingCount(lines), 0);
  assert.deepEqual(texts(lines), ["done: MCP server connected for Claude Code, Cursor."]);
});

const noGit: GitReader = { defaultRemoteBranch: () => null, commitsBetween: () => null };

test("an index that answers for every service, with the working tree as a note", () => {
  const status = statusFixture("status-workspace.json");
  const enriched: StatusResult = {
    ...status,
    services: status.services.map((service) => ({ ...service, hosted_state: "enriched" as const })),
    repos: [
      { repo: "/workspace/user-service", name: "user-service", changed_since_index: 7, outside_every_service: 0 },
    ],
  };
  const lines = checkIndex(enriched, null, noGit);
  assert.equal(findingCount(lines), 0, texts(lines).join("\n"));
  assert.match(lines[0]!.text, /answers for all 3 indexed service\(s\)/);
  assert.ok(lines.some((line) => line.level === "say" && line.text.includes("7 file(s) have changed")));
});

test("a hosted state that is not enriched is a finding, and says the CLI's own sentence", () => {
  const status = statusFixture("status-workspace.json");
  const broken: StatusResult = {
    ...status,
    services: [
      { ...status.services[0]!, hosted_state: "not_connected", boundary_note: "user-service is not connected to a Carrick project." },
      { ...status.services[1]!, hosted_state: "enriched" },
      { ...status.services[2]!, hosted_state: "enriched" },
    ],
  };
  const lines = checkIndex(broken, null, noGit);
  assert.equal(findingCount(lines), 1);
  assert.equal(
    lines[0]!.text,
    "user-service: user-service is not connected to a Carrick project. (hosted state: not_connected)",
  );
});

test("no index, and a scanner that did not answer", () => {
  assert.match(checkIndex(statusFixture("status-not-indexed.json"), null, noGit)[0]!.text, /not_indexed/);
  const failed = checkIndex(null, "carrick status --json failed: timed out", noGit);
  assert.equal(failed[0]!.level, "refuse");
  assert.match(failed[0]!.text, /Could not read the local index: carrick status --json failed/);
});

test("how far the index is behind the branch CI indexes is a note with the numbers in it", () => {
  const status = statusFixture("status-workspace.json");
  const behind: StatusResult = {
    ...status,
    services: status.services.map((service) => ({ ...service, hosted_state: "enriched" as const })),
    repos: [
      { repo: "/workspace/user-service", name: "user-service", changed_since_index: 0, outside_every_service: 0 },
    ],
  };
  const git: GitReader = { defaultRemoteBranch: () => "origin/main", commitsBetween: () => 4 };
  const lines = checkIndex(behind, null, git);
  assert.equal(findingCount(lines), 0, texts(lines).join("\n"));
  assert.ok(lines.some((line) => line.text.includes("4 commit(s) behind origin/main")));

  const unknown: GitReader = { defaultRemoteBranch: () => "origin/main", commitsBetween: () => null };
  assert.ok(
    checkIndex(behind, null, unknown).some((line) => line.text.includes("a commit this clone does not hold")),
  );
});

test("the whole command, on a workspace with exactly three findings", () => {
  // One repo: an include that is not there, a workflow that matches the
  // template, hooks that run this package, the task skills never written, a
  // Claude Code already connected, and an index whose hosted half never arrived. Three
  // findings, exit 1, and everything else a line that costs nothing.
  const home = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), "carrick-doctor-home-")));
  const root = workspace({
    "carrick.json": JSON.stringify(
      { serviceName: "api", directory: "api", include: ["packages/shared"] },
      null,
      2,
    ),
    "api/index.ts": "export {};\n",
    [workflowPath]: leftoverWorkflow,
    ".claude/settings.json": mergeCarrickHooks(null).body,
  });
  writeLauncher(path.join(root, ".claude"));
  const fixture = path.join(root, "status.json");
  fs.writeFileSync(
    fixture,
    JSON.stringify({
      schema: "carrick.status/0",
      workspace: root,
      services: [
        {
          service: "api",
          repo: root,
          index_commit: "6a1b2c3d4e5f60718293a4b5c6d7e8f900112233",
          routes: 3,
          calls: 1,
          changed_since_index: 0,
          hosted_state: "no_index_yet",
          boundary_note: "api is connected and has no hosted index yet. Carrick builds it in the cloud, and `carrick refresh` downloads it once it is ready.",
        },
      ],
    }),
  );

  // Claude Code is found by its command alone (carrick#1489), so the machine
  // this runs on would decide a line: a `claude` of the test's own goes first
  // on PATH, one that already holds the Carrick server.
  const bin = path.join(home, "bin");
  fs.mkdirSync(bin);
  fs.writeFileSync(
    path.join(bin, "claude"),
    `#!/bin/sh\nif [ "$1 $2 $3" = "mcp get carrick" ]; then echo "carrick:"; echo "  URL: https://api.carrick.tools/mcp"; exit 0; fi\nexit 1\n`,
  );
  fs.chmodSync(path.join(bin, "claude"), 0o755);
  // A `carrick` of the test's own on PATH, so what the hooks find does not depend on this machine.
  fs.writeFileSync(path.join(bin, "carrick"), "#!/bin/sh\nexit 0\n");
  fs.chmodSync(path.join(bin, "carrick"), 0o755);
  // The fake scanner's interpreter, by itself: no other command of this
  // machine's is on PATH, so a `codex` here does not make this a Codex machine.
  fs.symlinkSync(process.execPath, path.join(bin, "node"));
  const run = spawnSync(process.execPath, [path.join(packageRoot, "bin", "carrick.mjs"), "doctor", root], {
    encoding: "utf8",
    env: {
      ...process.env,
      PATH: [bin, "/usr/bin", "/bin"].join(path.delimiter),
      HOME: home,
      USERPROFILE: home,
      XDG_CONFIG_HOME: path.join(home, ".config"),
      CLAUDE_CONFIG_DIR: path.join(home, ".claude-config"),
      // No Codex settings folder either: this machine uses Claude Code only.
      CODEX_HOME: path.join(home, ".codex"),
      APPDATA: path.join(home, "AppData"),
      CARRICK_BIN: path.join(packageRoot, "test", "fake-carrick.mjs"),
      CARRICK_FAKE_FIXTURE: fixture,
      // The version check is the one check allowed to reach the registry, and
      // this test asserts the exact set of lines. Its own coverage is in
      // test/update.test.ts, with an injected fetch.
      CARRICK_NO_UPDATE_CHECK: "1",
      // The compiler check is the one switch that changes this exact set of lines (T7): off here.
      CARRICK_COMPILER_LINES: "0",
    },
  });

  assert.equal(run.status, 1, `${run.stdout}\n${run.stderr}`);
  const lines = run.stdout.trimEnd().split("\n");
  assert.deepEqual(lines, [
    `■ ${path.basename(root)}: service "api" includes "packages/shared", which is not a directory in this repo.`,
    `◇ Agent hooks are installed here and run \`carrick\` on PATH (${path.join(bin, "carrick")}).`,
    // Claude Code only: `.agents/skills` is Codex's, and holds nothing of ours.
    "▲ 5 of the 5 task skill file(s) are missing here (.claude/skills/carrick-impact/SKILL.md and others), so your agent has no Carrick task to follow. `carrick init` writes them.",
    // Found with no ~/.claude at all: the command is the detection.
    "◇ MCP server connected for Claude Code.",
    "▲ api: api is connected and has no hosted index yet. Carrick builds it in the cloud, and `carrick refresh` downloads it once it is ready. (hosted state: no_index_yet)",
    "",
    "3 finding(s) above, marked ▲ or ■. Nothing here was changed; `carrick doctor` exits non-zero while any of them stand.",
  ]);
  // Read-only: the workspace holds what the test put there and nothing else.
  assert.deepEqual(fs.readdirSync(root).sort(), [".claude", ".github", "api", "carrick.json", "status.json"]);

  for (const target of [root, home]) fs.rmSync(target, { recursive: true, force: true });
});

// T7 (#4654): what the compiler check does not check, per service, from the
// records the daemon keeps beside each service's placed file.

function heldFixture(): { root: string; home: string; repos: ReturnType<typeof configuredRepos> } {
  const root = workspace({
    "carrick.json": JSON.stringify({ services: [{ name: "api" }, { name: "web" }, { name: "empty" }, { name: "worker" }] }),
  });
  const home = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), "carrick-doctor-home-")));
  const row = (label: string) => ({ label, protocol: "http", file: "src/a.ts", group: 0, position: 0 });
  const placed = (service: string, armed: number, unarmed: Array<[string, number]>) => {
    const file = placedPath(root, service, home);
    fs.mkdirSync(path.dirname(file), { recursive: true });
    fs.writeFileSync(
      file,
      JSON.stringify({
        at: "2026-11-19T10:00:00Z",
        service,
        armed: Array.from({ length: armed }, (_, i) => row(`GET /a${i}`)),
        unarmed: unarmed.flatMap(([reason, n]) => Array.from({ length: n }, (_, i) => ({ ...row(`GET /u${i}`), reason }))),
      }),
    );
  };
  placed("api", 4, [["no_values", 2], ["clean_check_fails:TS2322", 1], ["field_resolver_unread", 1]]);
  placed("empty", 0, []);
  writeState(root, "api", { at: "2026-11-19T10:00:00Z", service: "api", state: "ready", start_ms: 41_000 }, home);
  writeState(root, "web", { at: "2026-11-19T10:01:00Z", service: "web", state: "capped", budget_mb: 4096, holders: 2 }, home);
  return { root, home, repos: configuredRepos(root) };
}

test("doctor lists, per service, the rows checked at edit time and the rest by reason; the counts add up", () => {
  const { root, home, repos } = heldFixture();
  const lines = checkCompilerCoverage(root, repos, home, { CARRICK_COMPILER_LINES: "1", CARRICK_CONTRACT_LINES: "1" }).map((l) => l.text);
  const api = lines.find((l) => l.includes('service "api"')) ?? "";
  assert.match(api, /4 of 8 rows are checked after an edit/, api);
  assert.match(api, /2 rows with no stored send position/, api);
  assert.match(api, /1 row already reporting TS2322/, api);
  assert.ok(api.includes("1 row whose edited value reaches the caller through a field resolver, which Carrick does not read"), api);
  assert.match(api, /The compiler engine is ready \(started in 41 s\)/, api);
  assert.equal(4 + 2 + 1 + 1, 8);
});

test("doctor says why an engine holds no check: capped, no placed file, no route with a stored send position", () => {
  const { root, home, repos } = heldFixture();
  const lines = checkCompilerCoverage(root, repos, home, { CARRICK_COMPILER_LINES: "1", CARRICK_CONTRACT_LINES: "1" }).map((l) => l.text);
  assert.match(lines.find((l) => l.includes('service "web"')) ?? "", /4096 MB memory budget is held by 2 other engines/);
  assert.match(lines.find((l) => l.includes('service "empty"')) ?? "", /no route with a stored send position/);
  assert.match(lines.find((l) => l.includes('service "worker"')) ?? "", /not started yet/);
  assert.ok(lines.every((l) => !/sidecar/i.test(l)), lines.join("\n"));
  // None of it is a finding: the check is quiet by design.
  assert.equal(findingCount(checkCompilerCoverage(root, repos, home, { CARRICK_COMPILER_LINES: "1", CARRICK_CONTRACT_LINES: "1" })), 0);
});

const ON = { CARRICK_COMPILER_LINES: "1", CARRICK_CONTRACT_LINES: "1" };

test("doctor tells the three 'nothing checked' cases apart: starts on first edit, no typed route, options differ", () => {
  const { root, home, repos } = heldFixture();
  const file = placedPath(root, "web", home);
  fs.mkdirSync(path.dirname(file), { recursive: true });
  const off = { strictNullChecks: false, strictFunctionTypes: false, exactOptionalPropertyTypes: false };
  fs.writeFileSync(
    file,
    JSON.stringify({
      service: "web",
      armed: [],
      unarmed: [{ label: "GET /a", protocol: "http", file: "a.ts", group: 0, position: null, reason: "options_differ" }],
      options: { service: off, judge: { ...off, strictNullChecks: true, strictFunctionTypes: true } },
      tsconfig: "web/tsconfig.json",
    }),
  );
  // "worker" holds a typed row and has not started; "empty" holds none.
  const lines = checkCompilerCoverage(root, repos, home, ON, new Set(["api", "web", "worker"])).map((l) => l.text);
  const of = (name: string) => lines.find((l) => l.includes(`service "${name}"`)) ?? "";
  assert.match(of("worker"), /not started yet/);
  assert.match(of("web"), /0 of 1 rows are checked/);
  assert.match(of("web"), /strictNullChecks is off in this service and on in Carrick's check/);
  assert.match(of("web"), /strictFunctionTypes is off in this service and on in Carrick's check/);
  assert.ok(!of("web").includes("exactOptionalPropertyTypes"), of("web"));
  assert.match(of("web"), /values come from web\/tsconfig\.json/);
  // "empty" has a placed file with no rows (existing line); a never-started service with no row is the new line.
  const lone = checkCompilerCoverage(root, repos, home, ON, new Set(["api", "web"])).map((l) => l.text);
  assert.match(lone.find((l) => l.includes('service "worker"')) ?? "", /no route here has a known reply type, so nothing will be checked\./);
  assert.ok(!lone.some((l) => l.includes('service "worker"') && l.includes("not started yet")), lone.join("\n"));
  // None of the three is a finding.
  assert.equal(findingCount(checkCompilerCoverage(root, repos, home, ON, new Set(["api"]))), 0);
  // The fact file unreadable: nothing is said about "no typed route".
  const unknown = checkCompilerCoverage(root, repos, home, ON, null).map((l) => l.text);
  assert.ok(!unknown.some((l) => l.includes("known reply type")), unknown.join("\n"));
});

test("doctor rolls up more than five services with no typed route into one line with a count", () => {
  const names = ["s1", "s2", "s3", "s4", "s5", "s6", "s7"];
  const root = workspace({ "carrick.json": JSON.stringify({ services: names.map((name) => ({ name })) }) });
  const home = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), "carrick-doctor-home-")));
  const few = checkCompilerCoverage(root, configuredRepos(root), home, ON, new Set(["s6", "s7"])).map((l) => l.text);
  assert.equal(few.filter((l) => l.includes("no route here has a known reply type")).length, 5, few.join("\n"));
  assert.ok(!few.some((l) => l.includes("services (")), few.join("\n"));
  const lines = checkCompilerCoverage(root, configuredRepos(root), home, ON, new Set(["s7"])).map((l) => l.text);
  assert.equal(lines.length, 2, lines.join("\n"));
  const roll = lines.find((l) => l.includes("6 services")) ?? "";
  assert.match(roll, /6 services have no route with a known reply type \(s1, s2, s3 and 3 more\), so nothing will be checked there\./);
  assert.match(lines.find((l) => l.includes('service "s7"')) ?? "", /not started yet/);
});

test("doctor prints nothing about the compiler check when it is off and has never run", () => {
  const root = workspace({ "carrick.json": JSON.stringify({ services: [{ name: "api" }] }) });
  const home = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), "carrick-doctor-home-")));
  assert.deepEqual(checkCompilerCoverage(root, configuredRepos(root), home, { CARRICK_COMPILER_LINES: "0" }), []);
});

test("a workspace of two repos: the records sit under the workspace root and each service reads under its own repo", () => {
  const root = workspace({
    "shop/.git/HEAD": "ref: refs/heads/main\n",
    "shop/carrick.json": JSON.stringify({ services: [{ name: "orders" }] }),
    "ledger/.git/HEAD": "ref: refs/heads/main\n",
    "ledger/carrick.json": JSON.stringify({ services: [{ name: "books" }] }),
  });
  const home = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), "carrick-doctor-home-")));
  const row = (reason?: string) => ({ label: "GET /a", protocol: "http", file: "a.ts", group: 0, position: 0, ...(reason ? { reason } : {}) });
  for (const [service, repo, armed, unarmed] of [["orders", "shop", 3, 1], ["books", "ledger", 1, 0]] as const) {
    const file = placedPath(root, service, home);
    fs.mkdirSync(path.dirname(file), { recursive: true });
    fs.writeFileSync(file, JSON.stringify({ service, armed: Array.from({ length: armed }, () => row()), unarmed: Array.from({ length: unarmed }, () => row("no_values")) }));
    writeState(root, service, { at: "2026-11-19T10:00:00Z", service, repo, state: "ready", start_ms: 9_000 }, home);
  }
  // A record with no repo is the workspace's own.
  writeState(root, "loose", { at: "2026-11-19T10:00:00Z", service: "loose", state: "starting" }, home);
  const lines = checkCompilerCoverage(root, configuredRepos(root), home, { CARRICK_COMPILER_LINES: "1", CARRICK_CONTRACT_LINES: "1" }).map((l) => l.text);
  assert.match(lines.find((l) => l.startsWith("shop:")) ?? "", /service "orders": 3 of 4 rows are checked after an edit/);
  assert.match(lines.find((l) => l.startsWith("ledger:")) ?? "", /service "books": 1 of 1 rows are checked after an edit/);
  assert.ok(lines.every((l) => !l.includes("not started yet")), lines.join("\n"));
  assert.match(lines.find((l) => l.includes('service "loose"')) ?? "", new RegExp(`^${path.basename(root)}: .*starting`));
});

// T2a H6: doctor checks an agent's files where the agent is used on this
// machine, or where its files of ours are here. The machine is stated.

const CLAUDE_MACHINE = { claudeCode: true, codex: false, guessed: false };
const CODEX_MACHINE = { claudeCode: false, codex: true, guessed: false };

test("doctor says nothing about an agent this developer does not use, and names Codex's missing hooks where it is used", async () => {
  const { checkCodexHooks } = await import("../src/init/doctor.ts");
  const { writeCodexHooks, CODEX_HOOKS_FILE } = await import("../src/init/codex.ts");

  // Claude Code only: no Codex line, and `.agents/skills` is not counted as missing.
  const claude = workspace({ ".claude/settings.local.json": mergeCarrickHooks(null).body });
  writeLauncher(path.join(claude, ".claude"));
  writeTaskSkills(claude, { slug: "shop" }, [SKILL_ROOTS[0]!]);
  assert.deepEqual(checkCodexHooks(claude, CLAUDE_MACHINE), []);
  const skills = checkTaskSkills(inspectTaskSkills(claude), CLAUDE_MACHINE);
  assert.equal(findingCount(skills), 0, texts(skills).join("\n"));
  assert.doesNotMatch(texts(skills).join("\n"), /missing/);

  // Codex only: no line about .claude settings.
  const codex = workspace({});
  writeCodexHooks(codex);
  writeTaskSkills(codex, { slug: "shop" }, [SKILL_ROOTS[1]!]);
  assert.deepEqual(checkHooks(codex, hookMachine(), false), []);
  assert.equal(findingCount(checkTaskSkills(inspectTaskSkills(codex), CODEX_MACHINE)), 0);

  // Codex used here, and no .codex/ in this workspace.
  assert.deepEqual(texts(checkCodexHooks(claude, { claudeCode: true, codex: true, guessed: false })), [
    `warn: Codex is installed on this machine, but ${CODEX_HOOKS_FILE} is missing, so Carrick's hooks do not run under Codex here. \`carrick init\` adds them.`,
  ]);
  // Neither found, so both guessed: no machine said Codex is installed.
  assert.deepEqual(checkCodexHooks(claude, { claudeCode: true, codex: true, guessed: true }), []);

  // A team's .codex/ without our entries, on a machine with no Codex: theirs, not this developer's.
  const team = workspace({ [CODEX_HOOKS_FILE]: `${JSON.stringify({ hooks: { PostToolUse: [{ hooks: [{ type: "command", command: "npm run lint" }] }] } })}\n` });
  assert.deepEqual(checkCodexHooks(team, CLAUDE_MACHINE), []);

  for (const dir of [claude, codex, team]) fs.rmSync(dir, { recursive: true, force: true });
});

test("checkFacts: a tie is one warn, a picked project beside another's repo one say, one project nothing", async () => {
  const { checkFacts } = await import("../src/init/doctor.ts");
  const make = (repos: Array<[string, string]>) => {
    const dir = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), "carrick-doctor-facts-")));
    fs.mkdirSync(path.join(dir, ".carrick", "hosted"), { recursive: true });
    const rows = repos.map(([full_name, project_slug]) => ({ full_name, connected: true, project_slug }));
    fs.writeFileSync(path.join(dir, ".carrick", "hosted", "snapshot.json"), JSON.stringify({ resolution: { repos: rows } }));
    return dir;
  };
  const tie = make([["o/a", "x"], ["o/b", "y"]]);
  const partial = make([["o/a", "x"], ["o/c", "x"], ["o/b", "y"]]);
  const whole = make([["o/a", "x"], ["o/c", "x"]]);
  try {
    assert.deepEqual(checkFacts(tie, {}).map((line) => line.level), ["warn"]);
    assert.deepEqual(checkFacts(partial, {}).map((line) => line.level), ["say"]);
    assert.deepEqual(checkFacts(whole, {}), []);
    assert.deepEqual(checkFacts(tie, { CARRICK_FACT_LINES: "0" }), []);
  } finally {
    for (const dir of [tie, partial, whole]) fs.rmSync(dir, { recursive: true, force: true });
  }
});

test("carrick#4721: the doctor adds one clause when armed rows leave properties out, and none when no row does", () => {
  const { root, home, repos } = heldFixture();
  const env = { CARRICK_COMPILER_LINES: "1", CARRICK_CONTRACT_LINES: "1" };
  const api = (): string => checkCompilerCoverage(root, repos, home, env).map((l) => l.text).find((l) => l.includes('service "api"')) ?? "";
  assert.doesNotMatch(api(), /already differ/);
  const file = placedPath(root, "api", home);
  const placed = JSON.parse(fs.readFileSync(file, "utf8")) as { armed: Array<Record<string, unknown>> };
  placed.armed[0]!.narrowed = ["id"];
  placed.armed[1]!.narrowed = ["name"];
  fs.writeFileSync(file, JSON.stringify(placed));
  assert.match(api(), /4 of 8 rows are checked after an edit\. 2 of them are checked without the properties that already differ from the caller's type\. Not checked: /, api());
});
