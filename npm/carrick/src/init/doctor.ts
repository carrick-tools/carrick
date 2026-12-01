// Re-checking, on demand, what `carrick init` set up on this machine.
//
// The config the index is built under is Carrick's, held for each project and
// derived in the cloud, and Carrick re-scans every push itself (carrick#3361).
// What can still go wrong here is local: hooks that name a carrick that is
// gone, skills an older version wrote, an MCP entry pointing elsewhere, an
// index this machine has not read in, and the paths a committed carrick.json
// still declares (carrick#1035). `carrick doctor` is that read.
//
// Three rules hold the whole command together:
//
//  1. **Read-only.** Every check opens files, runs `carrick status`, or asks
//     git a question. None of them writes, and none of them spends money. A
//     command people run when they are already suspicious must not change the
//     thing they are inspecting.
//  2. **A finding is something that is wrong**, not something that is unusual.
//     Exit is non-zero on any finding, so a check that fires on a healthy repo
//     costs the whole command its meaning: a workspace with no committed
//     config is the ordinary one, and a
//     local index behind the working tree is a note, because that is what an
//     index looks like while someone is working.
//  3. **Each check lives with what it checks.** The hook and MCP readers are
//     in the same files as the writers whose work they audit, so the audit and
//     the install cannot drift.
//
// What is NOT here, and where it is: the scaffold's hook-pack scripts
// (`.claude/*.sh`) are the cloud's bytes and are compared by its own
// `hook_pack` drift tool, not offline; scan coverage and env-var declarations
// need the scanner's file walk and its extraction pass, and are carrick#1053.

import fs from "node:fs";
import path from "node:path";
import { spawnSync } from "node:child_process";

import { status as runStatus } from "../cli.ts";
import { compilerLinesEnabled, factsEnabled } from "../facts/enabled.ts";
import { factsProject } from "../hosted-snapshot.ts";
import { factsScopeSentence } from "../render.ts";
import { compilerCoverage } from "../held/coverage.ts";
import { servicesWithRows } from "../held/runtime.ts";
import { nativeEnv, resolveNativeBinary } from "../native.ts";
import {
  BOTH_HARNESSES,
  CODEX_ADD_LINE,
  harnessesHere,
  inspectMcpClients,
  mcpLine,
  type Harnesses,
  type McpInspection,
} from "./mcp.ts";
import { readInstallId } from "./install-id.ts";
import { createOutput, DOCS_INIT_FILES, type InitOutput } from "./output.ts";
import {
  currentVersion,
  fetchLatest,
  installShape,
  isNewer,
  isStale,
  readUpdateState,
  suppressed,
  writeUpdateState,
} from "../update.ts";
import { LAUNCHER_FILE, installNode, launcherDiffers, launcherWhere } from "./launcher.ts";
import { findCarrick, globalCommand, installedVersion, type GlobalCarrick } from "../global-install.ts";
import { recordedCliVersion } from "./outdated.ts";
import { repoRoots } from "./repos.ts";
import { trackedPaths } from "./repo-copies.ts";
import { excludedRepos } from "./workspace-file.ts";
import {
  expectedCarrickHooks,
  installedCarrickHooks,
  launcherCallFor,
  SETTINGS_FILES,
  type InstalledHook,
} from "./settings.ts";
import { CODEX_DIR, CODEX_HOOKS_FILE, codexInUse, expectedCodexHooks, readHooksFile } from "./codex.ts";
import { inspectTaskSkills, SKILL_ROOTS, skillRootsFor, TASK_SKILLS, type InstalledSkill } from "./task-skills.ts";
import type { StatusResult } from "../contract.ts";

export type DoctorOptions = { workspace: string };

export function parseArgs(argv: string[], cwd = process.cwd()): DoctorOptions | string {
  const options: DoctorOptions = { workspace: cwd };
  for (let index = 0; index < argv.length; index += 1) {
    const argument = argv[index];
    switch (argument) {
      case "--workspace":
      case "-w": {
        const value = argv[index + 1];
        if (!value) return "--workspace needs a directory";
        options.workspace = path.resolve(cwd, value);
        index += 1;
        break;
      }
      case "--help":
      case "-h":
        return help();
      default:
        if (argument?.startsWith("-")) return `unknown option for \`carrick doctor\`: ${argument}`;
        options.workspace = path.resolve(cwd, argument ?? ".");
    }
  }
  return options;
}

function help(): string {
  return [
    "carrick doctor [DIRECTORY]",
    "",
    "Re-check what carrick init set up here: the agent hooks, the task skills and",
    "the MCP connection on this machine, and how far the index is behind. It also",
    "checks the paths a committed carrick.json declares. It writes nothing, runs no",
    "scan, and exits non-zero when it finds something.",
    "",
    "    -w, --workspace DIR  The folder init was run in (default: this one)",
    "",
    `What each of those things is, and what it does: ${DOCS_INIT_FILES}`,
  ].join("\n");
}

/** One line of the report. `warn` and `refuse` are findings; the rest are not. */
export type Line = { level: "done" | "warn" | "refuse" | "say"; text: string };

export function findingCount(lines: Line[]): number {
  return lines.filter((line) => line.level === "warn" || line.level === "refuse").length;
}

const done = (text: string): Line => ({ level: "done", text });
const warn = (text: string): Line => ({ level: "warn", text });
const refuse = (text: string): Line => ({ level: "refuse", text });
const say = (text: string): Line => ({ level: "say", text });

/** A repo of the workspace, with the configuration it declares. */
export type ConfiguredRepo = {
  /** Absolute. */
  root: string;
  /** Workspace-relative, or the basename when the workspace IS the repo. */
  label: string;
  /** Parsed `carrick.json`, null when there is none. */
  config: Record<string, unknown> | null;
  /** Why there is no config, when the file exists and could not be read. */
  problem: string | null;
};

/**
 * The repos this workspace is made of, as every other command counts them.
 *
 * Two of `repoRoots`' answers are not repos of this workspace, and reporting
 * on either is reporting on something nobody asked to be indexed
 * (carrick#1365):
 *
 * 1. **A repo the workspace file excludes.** `Workspace::load` never derives
 *    one, the scans never walk one, and the read path refuses to answer from
 *    one — so a doctor that audited it was the one surface still talking about
 *    a repo the reader had taken out.
 * 2. **The container, when the container is not a repo.** `repoRoots` always
 *    includes the root, because in a single-repo workspace the root IS the
 *    repo. In a folder of repos it is the folder: it holds no `.git` and no
 *    `carrick.json`, and it was reported as a repo with no configuration —
 *    under its own basename, which in a folder named after one of its repos
 *    reads as a false statement about that repo. Both tests, not just the
 *    first: a root holding a config is a root somebody configured, whether or
 *    not this checkout has its `.git`.
 */
export function workspaceRepos(workspace: string): string[] {
  const excluded = new Set(excludedRepos(workspace).map((name) => name.toLowerCase()));
  const roots = repoRoots(workspace).filter((root) => !excluded.has(path.basename(root).toLowerCase()));
  const container =
    !fs.existsSync(path.join(workspace, ".git")) && !fs.existsSync(path.join(workspace, "carrick.json"));
  if (roots.length > 1 && container) return roots.filter((root) => root !== workspace);
  return roots;
}

export function configuredRepos(workspace: string): ConfiguredRepo[] {
  return workspaceRepos(workspace).map((root) => {
    const label = path.relative(workspace, root) || path.basename(root);
    const file = path.join(root, "carrick.json");
    if (!fs.existsSync(file)) return { root, label, config: null, problem: null };
    try {
      const parsed: unknown = JSON.parse(fs.readFileSync(file, "utf8"));
      if (typeof parsed !== "object" || parsed === null || Array.isArray(parsed)) {
        return { root, label, config: null, problem: "carrick.json is not a JSON object" };
      }
      return { root, label, config: parsed as Record<string, unknown>, problem: null };
    } catch (error) {
      return { root, label, config: null, problem: `carrick.json is not valid JSON: ${(error as Error).message}` };
    }
  });
}

/** One service entry of a `carrick.json`, as this command reads it. */
type DeclaredService = {
  name: string;
  directory?: string;
  tsconfig?: string;
  include: string[];
  /** Printed GraphQL SDL files (paths or globs) the service serves (carrick#1099). */
  graphqlSchemas: string[];
};

/**
 * The services a config declares: the `services` array, or the file itself.
 *
 * The same resolution as `Config::load_services` in src/config.rs, for the
 * four fields that name a path. When `services` is present its sibling flat
 * fields are ignored, which is the rule the scanner applies too.
 */
export function declaredServices(config: Record<string, unknown>): DeclaredService[] {
  const entries = Array.isArray(config["services"]) && config["services"].length > 0
    ? (config["services"] as unknown[])
    : [config];
  const services: DeclaredService[] = [];
  for (const [index, raw] of entries.entries()) {
    if (typeof raw !== "object" || raw === null) continue;
    const entry = raw as Record<string, unknown>;
    const named = entry["serviceName"] ?? entry["name"];
    const directory = typeof entry["directory"] === "string" ? entry["directory"] : undefined;
    const service: DeclaredService = {
      name: typeof named === "string" && named !== "" ? named : (directory ?? `service ${index + 1}`),
      include: strings(entry["include"]),
      graphqlSchemas: strings(entry["graphqlSchemas"]),
    };
    if (directory !== undefined) service.directory = directory;
    if (typeof entry["tsconfig"] === "string") service.tsconfig = entry["tsconfig"];
    services.push(service);
  }
  return services;
}

function strings(value: unknown): string[] {
  return Array.isArray(value) ? value.filter((item): item is string => typeof item === "string") : [];
}

/**
 * Every path a `carrick.json` declares, and whether it is there.
 *
 * The bases are the scanner's, read off the code that joins them rather than
 * off the field names: `directory` and every `include` are relative to the
 * repository root, which is where `carrick.json` sits (`find_service_files`),
 * and `tsconfig` is relative to the SERVICE directory, because that is the
 * root the type sidecar is initialised at (`scope_sidecar_to_service`). A
 * doctor that resolved `tsconfig` from the repo root would report a missing
 * file on every monorepo that has one.
 */
export function checkDeclaredPaths(repos: ConfiguredRepo[]): Line[] {
  const lines: Line[] = [];
  // A file that exists and will not parse is not an absent one: the two states
  // have different sentences, and printing both would be printing a false one.
  let files = 0;
  let configs = 0;
  let checked = 0;
  for (const repo of repos) {
    if (repo.problem !== null) {
      files += 1;
      lines.push(refuse(`${repo.label}: ${repo.problem}`));
      continue;
    }
    // The ordinary repo: its config is the one Carrick holds (carrick#3361).
    if (repo.config === null) continue;
    files += 1;
    configs += 1;
    for (const service of declaredServices(repo.config)) {
      const serviceRoot = service.directory === undefined
        ? repo.root
        : path.resolve(repo.root, service.directory);
      if (service.directory !== undefined) {
        checked += 1;
        if (!isDirectory(serviceRoot)) {
          lines.push(
            refuse(
              `${repo.label}: service "${service.name}" declares directory "${service.directory}", which is not a directory in this repo. Nothing under it is scanned.`,
            ),
          );
        }
      }
      for (const include of service.include) {
        checked += 1;
        if (!isDirectory(path.resolve(repo.root, include))) {
          lines.push(
            refuse(
              `${repo.label}: service "${service.name}" includes "${include}", which is not a directory in this repo.`,
            ),
          );
        }
      }
      // Relative to the repository root like `include`, and globs allowed:
      // the scanner's `graphql::resolve_declared_schemas` reads the same way.
      for (const schema of service.graphqlSchemas) {
        checked += 1;
        if (!matchesAFile(repo.root, schema)) {
          lines.push(
            refuse(
              `${repo.label}: service "${service.name}" declares graphqlSchemas "${schema}", which matches no file in this repo. None of the GraphQL operations it declares are indexed.`,
            ),
          );
        }
      }
      if (service.tsconfig !== undefined) {
        checked += 1;
        const tsconfig = path.resolve(serviceRoot, service.tsconfig);
        if (!isFile(tsconfig)) {
          lines.push(
            refuse(
              `${repo.label}: service "${service.name}" declares tsconfig "${service.tsconfig}", which is not a file at ${path.relative(repo.root, tsconfig) || service.tsconfig}. Its types resolve from whatever the sidecar finds instead.`,
            ),
          );
        }
      }
    }
  }
  // Carrick holds each project's config and derives it in the cloud, so a
  // workspace with no committed one is the ordinary state, and the line says
  // where the config is rather than sending anyone to write one
  // (carrick#3361).
  if (files === 0) {
    lines.push(done("Service config: Carrick holds it for this project, so no repo here needs a carrick.json."));
    return lines;
  }
  if (findingCount(lines) === 0) {
    lines.push(done(`Declared paths exist: ${checked} in ${configs} carrick.json file(s).`));
  }
  return lines;
}

/**
 * Which project's fact lines this folder gets (carrick#5171). A tie is a
 * finding, because config fixes it; a project picked beside another's repos is
 * only said, since a folder may hold them on purpose. Nothing with fact lines
 * off by the switch, or on and whole.
 */
export function checkFacts(workspace: string, env: NodeJS.ProcessEnv = process.env): Line[] {
  if (!factsEnabled(env)) return [];
  const choice = factsProject(workspace);
  const sentence = factsScopeSentence(choice, workspace);
  if (sentence === null) return [];
  return [choice.project === null ? warn(sentence) : say(sentence)];
}

/**
 * What the compiler check does not check, per service (T7, #4654). Never a
 * finding: the check is quiet by design, and the doctor says what it covers.
 */
export function checkCompilerCoverage(
  workspace: string,
  repos: ConfiguredRepo[],
  home?: string,
  env: NodeJS.ProcessEnv = process.env,
  typed: ReadonlySet<string> | null = null,
): Line[] {
  // The daemon files its records under the checkout root it was started with, the workspace.
  const declared = repos.map((repo) => ({
    name: path.basename(repo.root),
    label: repo.label,
    services: repo.config === null ? [] : declaredServices(repo.config).map((service) => service.name),
  }));
  return compilerCoverage({ root: workspace, label: path.basename(workspace), repos: declared }, compilerLinesEnabled(env), home, typed).map(say);
}

function isDirectory(target: string): boolean {
  try {
    return fs.statSync(target).isDirectory();
  } catch {
    return false;
  }
}

function isFile(target: string): boolean {
  try {
    return fs.statSync(target).isFile();
  } catch {
    return false;
  }
}

/** Whether a repository-relative path or glob names at least one file. */
function matchesAFile(root: string, pattern: string): boolean {
  const entry = pattern.trim().replace(/^\.\//, "");
  if (entry === "" || path.isAbsolute(entry) || entry.split(/[\\/]/).includes("..")) return false;
  try {
    return fs.globSync(entry, { cwd: root }).some((match) => isFile(path.join(root, match)));
  } catch {
    return false;
  }
}

/** What the hook check needs to know about this machine. */
export type HookMachine = {
  /** The `carrick` this shell finds on PATH, or null. */
  onPath: () => string | null;
  /** The carrick the launcher would run from this shell, or null (`launcherWhere`). */
  where: () => string | null;
  /** The Node this shell runs. */
  node: string;
};

export function realMachine(): HookMachine {
  return {
    onPath: () => findCarrick()?.binary ?? null,
    where: () => launcherWhere(),
    node: process.versions.node,
  };
}

/**
 * The hook entries in this workspace's `.claude` settings.
 *
 * Three separate questions, and a hook fails silently on all three, because
 * the hook is built never to fail an edit (carrick#837): are the entries
 * there, are they the ones this version writes, and does the launcher they
 * call still find Carrick on this machine (carrick#4759)? The last is asked of
 * the launcher itself, so the answer is the one a hook gets; an install under
 * another Node than this shell's is named as that, not as a failure.
 *
 * Asked where Claude Code is used on this machine, or where a settings file
 * here holds our entries; otherwise there is nothing of Claude Code's to check.
 */
export function checkHooks(workspace: string, machine: HookMachine, claudeCode = true): Line[] {
  const lines: Line[] = [];
  const installed: InstalledHook[] = [];
  // What each file holds, with the call that file is expected to hold (carrick#5035).
  const perFile: { installed: InstalledHook[]; call: string }[] = [];
  const tracked = trackedPaths(workspace, SETTINGS_FILES) ?? new Set<string>();
  let files = 0;
  for (const relative of SETTINGS_FILES) {
    const file = path.join(workspace, relative);
    let body: string;
    try {
      body = fs.readFileSync(file, "utf8");
    } catch {
      continue;
    }
    files += 1;
    try {
      const here = installedCarrickHooks(body);
      installed.push(...here);
      if (here.length > 0) perFile.push({ installed: here, call: launcherCallFor(workspace, relative, tracked.has(relative)) });
    } catch (error) {
      lines.push(refuse(`${relative} is not valid JSON (${(error as Error).message}), so no hook in it runs.`));
    }
  }
  if (installed.length === 0) {
    if (!claudeCode) return [];
    if (findingCount(lines) > 0) return lines;
    lines.push(
      warn(
        files === 0
          ? `No .claude settings in this folder, so no Carrick hook runs here. \`carrick init\` writes them.`
          : `No Carrick hook entries in ${SETTINGS_FILES.join(" or ")}, so nothing re-checks a file when your agent edits it. \`carrick init\` writes them.`,
      ),
    );
    return lines;
  }

  const missing = perFile.flatMap((file) =>
    expectedCarrickHooks(file.call).filter(
      (want) =>
        !file.installed.some(
          (have) =>
            have.event === want.event &&
            have.command === want.command &&
            have.matcher === want.matcher &&
            have.timeout === want.timeout,
        ),
    ),
  );
  if (missing.length > 0) {
    lines.push(
      warn(
        `The hook entries here are not the ones this version installs: ${missing
          .map((entry) => `${entry.event} \`${entry.command}\`${entry.matcher ? ` (matcher ${entry.matcher})` : ""}`)
          .join(", ")} ${missing.length === 1 ? "is" : "are"} not in ${SETTINGS_FILES.join(" or ")}. Re-run \`carrick init\`.`,
      ),
    );
    return lines;
  }
  if (launcherDiffers(path.join(workspace, ".claude"))) {
    lines.push(
      warn(`.claude/${LAUNCHER_FILE} is missing or not this version's, and the hook entries here call it. Re-run \`carrick init\`.`),
    );
    return lines;
  }

  const found = machine.where();
  if (found === null) {
    lines.push(
      refuse(
        `Carrick is not installed for this shell or under any Node version manager here, so agent hooks do nothing. Run \`npm install -g carrick\`.`,
      ),
    );
    return lines;
  }
  if (machine.onPath() !== null) {
    lines.push(done(`Agent hooks are installed here and run \`carrick\` on PATH (${found}).`));
    return lines;
  }
  const under = installNode(found);
  lines.push(
    warn(
      `Carrick is installed under ${under === null ? "another Node" : `Node ${under}`} (${found}), but this shell runs Node ${machine.node}. Agent hooks still work. Run \`npm install -g carrick\` under this Node to fix the shell.`,
    ),
  );
  return lines;
}

/**
 * The hook entries in this workspace's Codex config (carrick#1335).
 *
 * Asked where Codex is used on this machine, or where `.codex/hooks.json` here
 * holds our entries. A `.codex/` without our entries on a machine with no Codex
 * is a team's Codex folder, not this developer's, and says nothing. Where Codex
 * was found (not guessed) and this workspace has no `.codex/`, Carrick's hooks
 * do not run under it, which is the one line said about a missing folder.
 *
 * What it does NOT re-ask is whether the command still resolves. That is one
 * machine-wide question about one install, `checkHooks` above asks it of the
 * same command string, and asking twice would print the same finding twice.
 */
export function checkCodexHooks(workspace: string, harnesses: Harnesses): Line[] {
  const body = readHooksFile(workspace);
  let ours = false;
  try {
    ours = body !== null && installedCarrickHooks(body).length > 0;
  } catch {
    // Not JSON: not a file of ours to check unless Codex is used here.
  }
  if (!harnesses.codex && !ours) return [];
  if (!codexInUse(workspace)) {
    if (harnesses.guessed) return [];
    return [
      warn(
        `Codex is installed on this machine, but ${CODEX_HOOKS_FILE} is missing, so Carrick's hooks do not run under Codex here. \`carrick init\` adds them.`,
      ),
    ];
  }
  if (body === null) {
    return [
      warn(
        `Codex is set up in this folder and ${CODEX_HOOKS_FILE} is not there, so nothing records or names what a task adds under Codex. \`carrick init\` writes it.`,
      ),
    ];
  }
  let installed: InstalledHook[];
  try {
    installed = installedCarrickHooks(body);
  } catch (error) {
    return [
      refuse(`${CODEX_HOOKS_FILE} is not valid JSON (${(error as Error).message}), so no hook in it runs.`),
    ];
  }
  if (installed.length === 0) {
    return [
      warn(
        `No Carrick hook entries in ${CODEX_HOOKS_FILE}, so nothing records or names what a task adds under Codex. \`carrick init\` writes them.`,
      ),
    ];
  }
  const missing = expectedCodexHooks().filter(
    (want) =>
      !installed.some(
        (have) =>
          have.event === want.event &&
          have.command === want.command &&
          have.matcher === want.matcher &&
          have.timeout === want.timeout,
      ),
  );
  if (missing.length === 0 && launcherDiffers(path.join(workspace, CODEX_DIR))) {
    return [
      warn(`${CODEX_DIR}/${LAUNCHER_FILE} is missing or not this version's, and the Codex hook entries call it. Re-run \`carrick init\`.`),
    ];
  }
  if (missing.length === 0) {
    return [done(`Codex hook entries are installed here, in ${CODEX_HOOKS_FILE}.`)];
  }
  return [
    warn(
      `The Codex hook entries here are not the ones this version installs: ${missing
        .map((entry) => `${entry.event} \`${entry.command}\`${entry.matcher ? ` (matcher ${entry.matcher})` : ""}`)
        .join(", ")} ${missing.length === 1 ? "is" : "are"} not in ${CODEX_HOOKS_FILE}. Re-run \`carrick init\`.`,
    ),
  ];
}

/**
 * The task skills, which no check could see until now (carrick#1331).
 *
 * Three different things, and they are not the same finding:
 *
 * * **Missing** is a workspace where the bodies an agent is meant to read are
 *   not there at all — a repo set up before this package shipped them, or one
 *   somebody deleted them from. `carrick init` writes them.
 * * **Written by an older version** is the upgrade nobody is told about
 *   (carrick#1333): the file is still ours, byte for byte as it was written,
 *   and the body this version renders has moved on. `carrick init` refreshes
 *   exactly these.
 * * **Edited here** is somebody's own work, and it is reported as a note
 *   rather than a fault: a skill a team has changed is a skill they meant to
 *   change, and `carrick init` leaves it alone. Saying it matters because it
 *   is also the file that stops receiving what later versions ship.
 *
 * A file nobody here wrote — a skill of the same name from somewhere else — is
 * not reported at all. It is not ours, and doctor has nothing to say about it.
 *
 * A root's missing skills count only where its agent is used on this machine or
 * the root holds a skill of ours, and the total counts only those roots: a
 * Claude Code-only install is not told about `.agents/skills`.
 */
export function checkTaskSkills(
  installed: InstalledSkill[],
  agents: { claudeCode: boolean; codex: boolean } = BOTH_HARNESSES,
): Line[] {
  const lines: Line[] = [];
  const used = skillRootsFor(agents);
  const rootOf = (skill: InstalledSkill): string | undefined => SKILL_ROOTS.find((root) => skill.path.startsWith(`${root}${path.sep}`));
  const counted = installed.filter((skill) => {
    const root = rootOf(skill);
    return root === undefined || used.includes(root) || installed.some((other) => rootOf(other) === root && other.state === "ours");
  });
  const missing = counted.filter((skill) => skill.state === "absent");
  const stale = installed.filter((skill) => skill.state === "ours" && !skill.current);
  const edited = installed.filter((skill) => skill.state === "edited");
  const linked = installed.filter((skill) => skill.state === "linked");
  // "and others" only when there are others: one missing file was named as the
  // first of several (carrick#1574).
  const named = (skills: InstalledSkill[]): string => `${skills[0]!.path}${skills.length > 1 ? " and others" : ""}`;
  if (missing.length > 0) {
    lines.push(
      warn(
        `${missing.length} of the ${counted.length} task skill file(s) are missing here (${named(missing)}), so your agent has no Carrick task to follow. \`carrick init\` writes them.`,
      ),
    );
  }
  if (stale.length > 0) {
    lines.push(
      warn(
        `${stale.length} task skill file(s) here were written by an older version of carrick (${named(stale)}). Re-run \`carrick init\`: it rewrites the ones still untouched and leaves the rest.`,
      ),
    );
  }
  if (linked.length > 0) {
    lines.push(
      say(
        `${linked.length} task skill file(s) were not installed (${named(linked)}) because their folder is a link out of its harness folder, and a write would land in the folder it points to. This is not a fault.`,
      ),
    );
  }
  for (const skill of edited) {
    lines.push(
      say(
        `${skill.path} has been edited here, so \`carrick init\` leaves it as it is and it stays at the version you changed.`,
      ),
    );
  }
  if (findingCount(lines) === 0 && installed.some((skill) => skill.state === "ours")) {
    lines.push(done(`Task skills installed here and current: ${TASK_SKILLS.join(", ")}.`));
  }
  return lines;
}

/** The MCP server entry in each agent client this machine has. */
export function checkMcp(inspections: McpInspection[]): Line[] {
  if (inspections.length === 0) {
    return [say("No agent client on this machine holds an MCP configuration, so there is none to check.")];
  }
  const lines: Line[] = [];
  const connected: string[] = [];
  // Read, never created: this command writes nothing, so a machine that has
  // never run `carrick init` is told the line without an id rather than given
  // one as a side effect of being inspected.
  const byHand = mcpLine(readInstallId());
  for (const client of inspections) {
    if (client.state === "connected") {
      connected.push(client.client);
      continue;
    }
    if (client.state === "absent") {
      lines.push(
        warn(
          `${client.client} is on this machine and is not connected to Carrick (${client.detail}), so it answers nothing across your repos. \`carrick init\` connects it; by hand it is \`${client.client === "Codex" ? CODEX_ADD_LINE : byHand}\`.`,
        ),
      );
      continue;
    }
    lines.push(warn(`${client.client}: ${client.detail}.`));
  }
  // An entry whose host is somebody else's, or a file that will not parse, is
  // a finding. An entry that works is not, and there is nothing else this
  // command has to say about one: the install id it used to report missing is
  // a log field, and the repair it printed cost the reader their sign-in
  // (`mcp.ts`, carrick#1365).
  if (connected.length > 0 && findingCount(lines) === 0) {
    lines.push(done(`MCP server connected for ${connected.join(", ")}.`));
  }
  return lines;
}

/** Read-only git, for how far a commit is behind the branch CI indexes. */
export type GitReader = {
  /** `origin/<default>`, or null when this clone does not say. */
  defaultRemoteBranch: (repo: string) => string | null;
  /** Commits in `<from>..<to>`, or null when either end is unknown here. */
  commitsBetween: (repo: string, from: string, to: string) => number | null;
};

export function realGit(): GitReader {
  const git = (repo: string, args: string[]): string | null => {
    const result = spawnSync("git", ["-C", repo, ...args], { encoding: "utf8", timeout: 5000 });
    if (result.error || result.status !== 0 || typeof result.stdout !== "string") return null;
    return result.stdout.trim();
  };
  return {
    defaultRemoteBranch: (repo) => git(repo, ["rev-parse", "--abbrev-ref", "origin/HEAD"]),
    commitsBetween: (repo, from, to) => {
      const count = git(repo, ["rev-list", "--count", `${from}..${to}`]);
      if (count === null) return null;
      const parsed = Number.parseInt(count, 10);
      return Number.isFinite(parsed) ? parsed : null;
    },
  };
}

/**
 * The states a hosted index can be in that a reader can do something about.
 *
 * `enriched` is the healthy one. Every other state means this machine is
 * answering from less than the index holds, and the CLI's own sentence for it
 * (`boundary_note`) already names the next move, so it is printed rather than
 * re-worded here.
 */
const HEALTHY_HOSTED_STATE = "enriched";

/**
 * How far the index is behind, and whether the hosted half arrived at all.
 *
 * Two different questions, and only one of them is a finding. A hosted state
 * that is not `enriched` is plumbing: not connected, not signed in, no index
 * yet, a cache version this build cannot replay. Files changed since the index
 * are not: that is what a repository looks like while someone is working in
 * it, and CI re-indexes the default branch on every push. So the first is a
 * finding and the second is a note with the numbers in it.
 */
export function checkIndex(
  result: StatusResult | null,
  failure: string | null,
  git: GitReader,
): Line[] {
  if (result === null) {
    return [refuse(`Could not read the local index: ${failure ?? "the scanner gave no answer"}.`)];
  }
  if (result.error) {
    return [refuse(result.message ?? `The local index could not be read: ${result.error}.`)];
  }
  const lines: Line[] = [];
  for (const service of result.services) {
    const state = service.hosted_state;
    if (state === undefined || state === HEALTHY_HOSTED_STATE) continue;
    // The CLI's own sentence leads, because it is the one that names the next
    // move; the state itself is the word to quote in a bug report, so it goes
    // at the end rather than in front of the explanation.
    const sentence =
      service.boundary_note ??
      "This machine is answering from less than the index holds. `carrick init` connects a repo, `carrick login` signs this machine in.";
    lines.push(warn(`${service.service}: ${sentence} (hosted state: ${state})`));
  }
  if (findingCount(lines) === 0 && result.services.length > 0) {
    lines.push(done(`The hosted index answers for all ${result.services.length} indexed service(s).`));
  }

  for (const repo of result.repos ?? []) {
    if (repo.changed_since_index > 0) {
      lines.push(
        say(
          `${repo.name}: ${repo.changed_since_index} file(s) have changed since this index was built, and are answered from the tree, not the index.`,
        ),
      );
    }
    // The path the CLI reported, not one this command resolved: two spellings
    // of one directory are two directories to git as much as to anything else.
    const commit = result.services.find((entry) => entry.repo === repo.repo)?.index_commit;
    if (!commit) continue;
    const branch = git.defaultRemoteBranch(repo.repo);
    if (branch === null) continue;
    const behind = git.commitsBetween(repo.repo, commit, branch);
    if (behind === null) {
      lines.push(say(`${repo.name}: indexed at ${short(commit)}, a commit this clone does not hold.`));
    } else if (behind > 0) {
      lines.push(
        say(`${repo.name}: indexed at ${short(commit)}, ${behind} commit(s) behind ${branch}.`),
      );
    }
  }
  return lines;
}

function short(commit: string): string {
  return commit.slice(0, 7);
}

/**
 * The version this machine is running, against the version that is published.
 *
 * The one check here that is allowed to touch the network, and the one place in
 * the CLI where the version check is synchronous: `doctor` is the command a
 * person runs when they are already suspicious, so an answer worth two seconds
 * is an answer worth waiting for, and a cached one that is hours old is not
 * what they came for. It still fails open — a registry that says nothing leaves
 * a note, never a finding.
 *
 * Being behind IS a finding, against the instinct that a check must only fire
 * on something broken. Running a build with defects already fixed is the
 * documented cause of a failed scan on a customer's machine, and the fix is one
 * command that this line names.
 */
export async function checkVersion(
  env: NodeJS.ProcessEnv = process.env,
  fetchImpl: typeof fetch = fetch,
  now: number = Date.now(),
): Promise<Line[]> {
  if (suppressed(env)) return [];
  const current = currentVersion();
  if (!current) return [];
  const cached = readUpdateState(env);
  let latest = cached?.latest ?? null;
  if (isStale(cached, now)) {
    const fetched = await fetchLatest(fetchImpl);
    if (fetched) {
      latest = fetched;
      writeUpdateState({ checked_at: new Date(now).toISOString(), latest }, env);
    }
  }
  if (!latest) {
    return [say(`Running carrick ${current}. The npm registry did not answer, so nothing here says whether it is the current one.`)];
  }
  if (!isNewer(latest, current)) {
    return [done(`Running carrick ${current}, which is the published version.`)];
  }
  const shape = installShape(undefined, env);
  const where = shape.manifest ? ` It is pinned in ${shape.manifest}.` : "";
  return [
    warn(
      `Running carrick ${current}; ${latest} is published.${where} A scan on an older build can fail on defects that are already fixed — update with \`${shape.command}\`.`,
    ),
  ];
}

/**
 * The carrick a hook here will actually run, against the one that wrote its
 * files (carrick#1372).
 *
 * Different from `checkVersion` above, which asks the registry what is
 * published. This asks the machine: an agent hook is `carrick hook post-edit`,
 * resolved on PATH, so what answers it can be an install from three releases
 * ago that an `npx carrick@latest` run never replaced. The two numbers only
 * exist together here and in the hooks themselves.
 *
 * `findCarrick` rather than `which`, for the reason in `src/global-install.ts`:
 * a `which` inside an npx run answers with the npx cache's own shim.
 */
export function checkPathVersion(workspace: string, found: GlobalCarrick | null): Line[] {
  const recorded = recordedCliVersion(workspace);
  if (recorded === null) return [];
  if (found === null) {
    return [
      warn(
        `carrick ${recorded} set this workspace up, and nothing answers to \`carrick\` on PATH, so the agent hooks here run whatever their command names. \`${installShape().command}\` puts it there.`,
      ),
    ];
  }
  if (found.version === null) {
    return [
      say(
        `\`carrick\` on PATH is ${found.binary}, which does not say which version it is; ${recorded} set this workspace up.`,
      ),
    ];
  }
  if (found.version === recorded) {
    return [done(`\`carrick\` on PATH is ${found.version}, the version that set this workspace up.`)];
  }
  // Which way round it is decides the fix, and one of them is not an upgrade:
  // a `carrick` NEWER than the files is a machine somebody already upgraded, so
  // naming an install command there would name a downgrade.
  const command = globalCommand(installShape(found.real).kind, recorded);
  const fix = isNewer(recorded, found.version)
    ? command
      ? `Run \`${command.join(" ")}\`, or \`carrick init\` if ${found.version} is the one you want here.`
      : `Update ${found.binary} where it is pinned, or run \`carrick init\` if ${found.version} is the one you want here.`
    : "Run `carrick init` to bring the hooks and skills here up to date with it.";
  return [
    warn(
      `\`carrick\` on PATH is ${found.version} and ${recorded} set this workspace up, so every agent hook here runs ${found.version}. ${fix}`,
    ),
  ];
}

/** The global carrick this machine has, with its version read. */
function pathCarrick(): GlobalCarrick | null {
  const found = findCarrick();
  return found === null ? null : { ...found, version: installedVersion(found) };
}

/** Print one check's lines through the shared renderer. */
function print(out: InitOutput, lines: Line[]): void {
  for (const line of lines) {
    if (line.level === "done") out.done(line.text);
    else if (line.level === "warn") out.warn(line.text);
    else if (line.level === "refuse") out.refuse(line.text);
    else out.say(line.text);
  }
}

/** The services with a response row in the fact file; null when it cannot be read. Opens no engine. */
async function typedServices(workspace: string): Promise<Set<string> | null> {
  try {
    return await servicesWithRows(workspace);
  } catch {
    return null;
  }
}

export async function doctor(
  argv: string[],
  out: InitOutput = createOutput(),
  harnesses: Harnesses = harnessesHere(),
): Promise<number> {
  const parsed = parseArgs(argv);
  if (typeof parsed === "string") {
    process.stdout.write(`${parsed}\n`);
    return parsed.startsWith("carrick doctor") ? 0 : 2;
  }
  const { workspace } = parsed;
  if (!fs.existsSync(workspace)) {
    process.stderr.write(`carrick doctor: ${workspace} is not a directory on this machine\n`);
    return 1;
  }

  const repos = configuredRepos(workspace);
  const lines: Line[] = [
    ...(await checkVersion()),
    ...checkPathVersion(workspace, pathCarrick()),
    ...checkDeclaredPaths(repos),
    ...checkCompilerCoverage(workspace, repos, undefined, process.env, await typedServices(workspace)),
    ...checkFacts(workspace),
    ...checkHooks(workspace, realMachine(), harnesses.claudeCode),
    ...checkCodexHooks(workspace, harnesses),
    ...checkTaskSkills(inspectTaskSkills(workspace), harnesses),
    ...checkMcp(inspectMcpClients()),
    ...(await readIndex(workspace)),
  ];
  print(out, lines);

  const findings = findingCount(lines);
  if (findings === 0) {
    out.say("");
    out.say("Nothing to fix.");
    return 0;
  }
  out.say("");
  out.say(
    `${findings} finding(s) above, marked ▲ or ■. Nothing here was changed; ` +
      `\`carrick doctor\` exits non-zero while any of them stand.`,
  );
  return 1;
}

/**
 * `carrick status --json`, with a limit long enough for a cold read.
 *
 * The shared runner's default is five seconds, which is the editor's budget,
 * not a person's: a status killed by it prints nothing at all and the check
 * above would report a healthy index as unreadable (carrick#1036).
 */
async function readIndex(workspace: string): Promise<Line[]> {
  const lookup = resolveNativeBinary();
  if (!lookup.binary) {
    return [refuse(lookup.problem ?? "The Carrick scanner is not installed, so the index cannot be read.")];
  }
  const outcome = await runStatus({
    cwd: workspace,
    workspace,
    bin: lookup.binary,
    env: { ...nativeEnv(), CARRICK_TIMEOUT_MS: "30000" },
  });
  return checkIndex(outcome.result, outcome.failure, realGit());
}
