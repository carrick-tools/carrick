// The hook entries `carrick init` writes into a project's `.claude/settings.json`.
//
// Merged entry by entry, never wholesale. Two things already write to that
// file: a user's own hooks, and the MCP hook pack the cloud's `scaffold` tool
// installs for the hosted index. Replacing the `hooks` key would silently
// uninstall either of them, so this only ever touches entries whose command is
// this CLI, and leaves the rest of the file — keys, order and formatting of
// what it does not own — as it found it.
//
// The command it writes calls the launcher beside the settings file
// (`launcher.ts`), never a bare `carrick`: a bare name stops resolving when the
// default Node changes, and the hook is built never to fail an edit, so nothing
// would say why (carrick#4759).

import path from "node:path";

import { sameText } from "./files.ts";
import { CLAUDE_LAUNCHER_CALL, LAUNCHER_FILE, localLauncherCall } from "./launcher.ts";
import { STOP_TIMEOUT_S } from "../hook/rechecks.ts";

/**
 * The settings files a workspace can hold our hook entries in.
 *
 * Beside the writer, with the readers that audit it: `carrick init` writes one
 * of them, `carrick remove` clears both, and `carrick doctor` and the refresh
 * notice read both (carrick#1333).
 */
export const SHARED_SETTINGS = path.join(".claude", "settings.json");
export const SETTINGS_FILES = [SHARED_SETTINGS, path.join(".claude", "settings.local.json")];

/**
 * The launcher call a settings file holds, whichever file it is: the one source
 * for the writer and every reader (carrick#5035). `root` is the folder holding
 * the file's `.claude`, `relative` the file's path under it. The shared file is
 * committed, so its call has no machine path in it; the local one is per machine,
 * unless git tracks it (`tracked`): then it is committed too and keeps the shared call.
 */
export function launcherCallFor(root: string, relative: string, tracked = false): string {
  return tracked || relative === SHARED_SETTINGS ? CLAUDE_LAUNCHER_CALL : localLauncherCall(root);
}

export type HookEntry = {
  type: "command";
  command: string;
  timeout?: number;
  /** What Claude Code shows while the hook runs. */
  statusMessage?: string;
};
export type HookGroup = { matcher?: string; hooks: HookEntry[] };

/** What this package registers, and the only entries it will ever remove. */
export function carrickHooks(command = CLAUDE_LAUNCHER_CALL): Record<string, HookGroup[]> {
  return {
    // Attached to the tool result, so the verdicts arrive in the same turn as
    // the edit rather than the turn after it.
    PostToolUse: [
      {
        // Claude Code's names, then Devin's, which reads this same file
        // (carrick#5240). Codex's `hooks.json` has its own (`codex.ts`).
        matcher: "Write|Edit|MultiEdit|write|edit|apply_patch",
        hooks: [{ type: "command", command: `${command} hook post-edit`, timeout: 15 }],
      },
      // Who depends on a file, delivered when the agent opens it rather than
      // after it has edited (carrick#2069).
      {
        matcher: "Read|read",
        hooks: [{ type: "command", command: `${command} hook post-read`, timeout: 5 }],
      },
      // The same answer for a file a shell command reads (`sed -n`, `cat`,
      // `git show ref:path`), where the Read tool never fires.
      {
        matcher: "Bash|exec",
        hooks: [{ type: "command", command: `${command} hook post-bash`, timeout: 15 }],
      },
      // Searches and MCP calls read no file we answer for; they only carry a
      // background re-check that landed since the last hook spoke (`late.ts`).
      {
        matcher: "Grep|Glob|grep|glob|mcp__.*",
        hooks: [{ type: "command", command: `${command} hook post-search`, timeout: 5 }],
      },
    ],
    // No matcher: a resumed, cleared or compacted session has lost the map and
    // re-orients for one read of the index.
    SessionStart: [
      {
        hooks: [{ type: "command", command: `${command} hook session-start`, timeout: 30 }],
      },
    ],
    // The end of a task: delivers what the background re-checks of this
    // session's edits answered and names the ones still running, without
    // waiting for them (hook-wording audit T2). It names no function the task
    // added (carrick#3436).
    Stop: [
      {
        hooks: [{ type: "command", command: `${command} hook stop`, timeout: STOP_TIMEOUT_S }],
      },
    ],
    // A sub-agent's end: marks it, so what its re-checks answer after it has
    // ended reaches the main session (`rechecks.ts` `owedFor`). Prints nothing.
    SubagentStop: [
      {
        hooks: [{ type: "command", command: `${command} hook subagent-stop`, timeout: 5 }],
      },
    ],
    // A re-check that answered after Stop returned reaches the model with the
    // next prompt, when no tool hook has carried it first (`late.ts`).
    UserPromptSubmit: [
      {
        hooks: [{ type: "command", command: `${command} hook user-prompt`, timeout: 5 }],
      },
    ],
  };
}

/**
 * Whether a settings entry is one of ours, whatever it names us by.
 *
 * An entry written on a machine with no `carrick` on PATH holds an absolute
 * path, so the test is the file it runs and the `hook` subcommand, not a fixed
 * prefix: otherwise re-running init on such a machine would leave the old entry
 * behind and add a second one.
 */
// Split at the LAST ` hook <event>`, greedy, since a folder may be named `x hook y`.
// What the greedy capture ends with is the launcher's own closing quote, dropped below.
const HOOK_CALL = /^"?(.*)\s+hook\s+[\w-]+(?:\s.*)?$/;

export function isOurs(entry: unknown): boolean {
  if (typeof entry !== "object" || entry === null) return false;
  const command = (entry as HookEntry).command;
  if (typeof command !== "string") return false;
  const match = HOOK_CALL.exec(command.trim());
  if (!match?.[1]) return false;
  const name = path.basename(match[1].replace(/"$/, ""));
  // `carrick` and `carrick.mjs` are the bare and absolute-path entries older
  // versions wrote: still ours to replace and to remove.
  return name === "carrick" || name === "carrick.mjs" || name === LAUNCHER_FILE;
}

/** One hook entry of ours, as a settings file holds it. */
export type InstalledHook = {
  /** `PostToolUse`, `SessionStart`. */
  event: string;
  /** The group's matcher, absent where the group has none. */
  matcher?: string;
  command: string;
  timeout?: number;
};

/**
 * Our entries in a settings document, in the order the file holds them.
 *
 * The read half of the pair, for a command that audits an install rather than
 * changing one (`carrick doctor`, carrick#1035). It exists because the merge
 * cannot answer this question: `mergeCarrickHooks(...).changed` is false for a
 * file that already holds the current entries AND for one that holds an entry
 * this version no longer writes, and comparing a rewritten document to the
 * original says nothing about which entries are there (carrick#1034).
 *
 * Throws on a document that is not JSON, like the merge, so a hand-edited file
 * is reported rather than read as empty.
 */
export function installedCarrickHooks(existing: string): InstalledHook[] {
  const base: unknown = existing.trim() === "" ? {} : JSON.parse(existing);
  if (typeof base !== "object" || base === null) return [];
  const hooks = (base as Record<string, unknown>)["hooks"];
  if (typeof hooks !== "object" || hooks === null) return [];
  const found: InstalledHook[] = [];
  for (const [event, groups] of Object.entries(hooks as Record<string, unknown>)) {
    if (!Array.isArray(groups)) continue;
    for (const group of groups) {
      const entries = (group as HookGroup | null)?.hooks;
      if (!Array.isArray(entries)) continue;
      const matcher = (group as HookGroup).matcher;
      for (const entry of entries) {
        if (!isOurs(entry)) continue;
        const installed: InstalledHook = { event, command: (entry as HookEntry).command };
        if (typeof matcher === "string") installed.matcher = matcher;
        if (typeof (entry as HookEntry).timeout === "number") {
          installed.timeout = (entry as HookEntry).timeout;
        }
        found.push(installed);
      }
    }
  }
  return found;
}

/** What `carrickHooks` writes, flattened the way `installedCarrickHooks` reads. */
export function expectedCarrickHooks(command = CLAUDE_LAUNCHER_CALL): InstalledHook[] {
  return flattenHooks(carrickHooks(command));
}

/** One hook set, flattened the way `installedCarrickHooks` reads a document. */
export function flattenHooks(set: Record<string, HookGroup[]>): InstalledHook[] {
  const expected: InstalledHook[] = [];
  for (const [event, groups] of Object.entries(set)) {
    for (const group of groups) {
      for (const entry of group.hooks) {
        const one: InstalledHook = { event, command: entry.command };
        if (group.matcher !== undefined) one.matcher = group.matcher;
        if (entry.timeout !== undefined) one.timeout = entry.timeout;
        expected.push(one);
      }
    }
  }
  return expected;
}

/**
 * Whether a settings entry is the hosted scaffold hook pack's session start.
 *
 * The pack wires its session-start script by exactly this command
 * (carrick-cloud `lambdas/mcp-server/src/tools/scaffold.ts`,
 * `buildHookSettings`). The test is the whole command, so a user's own script
 * in the same directory, or the same script run with arguments, is never taken
 * for the pack's. That script prints the message `carrick hook session-start`
 * prints, so a repo holding both sent every session two of them
 * (carrick#2854). The pack's prompt reminder and search nudge stay: init has
 * nothing in their place, and they are what sends an agent to Carrick before
 * it greps.
 */
const SCAFFOLD_HOOK = /^"?\$CLAUDE_PROJECT_DIR\/\.claude\/session-start\.sh"?$/;

export function isScaffoldHook(entry: unknown): boolean {
  if (typeof entry !== "object" || entry === null) return false;
  const command = (entry as HookEntry).command;
  return typeof command === "string" && SCAFFOLD_HOOK.test(command.trim());
}

/**
 * Strip our entries from one event's groups, keeping everyone else's.
 *
 * With `scaffold`, the hook pack's entries go too: that is init replacing them
 * with its own. `carrick remove` leaves them for their owner.
 */
function withoutOurs(groups: unknown, scaffold: boolean): HookGroup[] {
  if (!Array.isArray(groups)) return [];
  const kept: HookGroup[] = [];
  for (const group of groups) {
    if (typeof group !== "object" || group === null) {
      kept.push(group as HookGroup);
      continue;
    }
    const hooks = (group as HookGroup).hooks;
    if (!Array.isArray(hooks)) {
      kept.push(group as HookGroup);
      continue;
    }
    const others = hooks.filter((entry) => !isOurs(entry) && !(scaffold && isScaffoldHook(entry)));
    // A group that held only our entry goes with it; one that held a mix keeps
    // the rest of its entries and its matcher.
    if (others.length > 0) kept.push({ ...(group as HookGroup), hooks: others });
  }
  return kept;
}

export type MergeResult = {
  /** The file body to write. */
  body: string;
  /** True when it differs from what was there. */
  changed: boolean;
};

/**
 * Merge this package's hooks into a settings file, or produce one.
 *
 * Throws when the existing file is not JSON: a settings file a user has hand
 * edited into invalid JSON is a thing to report, never a thing to overwrite.
 */
export function mergeCarrickHooks(existing: string | null, command: string | null = CLAUDE_LAUNCHER_CALL): MergeResult {
  // Adding ours replaces the scaffold's hook pack; removing ours leaves it.
  const hooks = mergeHookSet(existing, command === null ? null : carrickHooks(command), command !== null);
  // The permission rides with the hooks: wherever init writes ours, a headless
  // run can call Carrick's tools. `mergeHookSet` is shared with Codex and stays
  // as it is (carrick#4881).
  const body = withCarrickAllow(hooks.body, command !== null);
  return { body, changed: !sameText(existing, body) };
}

/** The one rule that lets Claude Code call every tool of the `carrick` MCP server. */
export const CARRICK_ALLOW = "mcp__carrick";

/** Whether a settings document lists `CARRICK_ALLOW`; false for one that is not JSON. */
export function holdsCarrickAllow(body: string | null): boolean {
  if (body === null) return false;
  try {
    const permissions = (JSON.parse(body) as Record<string, unknown> | null)?.["permissions"] as
      | { allow?: unknown }
      | undefined;
    return Array.isArray(permissions?.allow) && permissions.allow.includes(CARRICK_ALLOW);
  } catch {
    return false;
  }
}

/**
 * A settings document with `CARRICK_ALLOW` in `permissions.allow` (`add`) or
 * out of it. Every other key and entry stays; an `allow` or `permissions` the
 * removal leaves empty goes too. Already in the wanted state: returned as it was.
 */
export function withCarrickAllow(body: string, add: boolean): string {
  const doc = JSON.parse(body) as Record<string, unknown>;
  const permissions = (typeof doc["permissions"] === "object" && doc["permissions"] !== null
    ? doc["permissions"]
    : {}) as Record<string, unknown>;
  const allow = Array.isArray(permissions["allow"]) ? (permissions["allow"] as unknown[]) : [];
  if (add) {
    if (allow.includes(CARRICK_ALLOW)) return body;
    doc["permissions"] = { ...permissions, allow: [...allow, CARRICK_ALLOW] };
  } else {
    if (!allow.includes(CARRICK_ALLOW)) return body;
    const rest = allow.filter((entry) => entry !== CARRICK_ALLOW);
    // Rebuilt key by key so `allow` keeps its place among its siblings.
    const left = Object.fromEntries(
      Object.entries(permissions).flatMap(([key, value]) =>
        key !== "allow" ? [[key, value]] : rest.length > 0 ? [[key, rest]] : [],
      ),
    );
    if (Object.keys(left).length > 0) doc["permissions"] = left;
    else delete doc["permissions"];
  }
  return `${JSON.stringify(doc, null, 2)}\n`;
}

/**
 * The same merge over any hook set, for the second host (carrick#1335).
 *
 * Codex's `hooks.json` nests its groups under a `hooks` key exactly as a
 * `.claude` settings file does (`codex-rs/config/src/hook_config.rs`,
 * `HooksFile`), so the documents differ only in which entries belong there and
 * in what else the file holds. `null` removes ours and adds nothing.
 */
export function mergeHookSet(
  existing: string | null,
  set: Record<string, HookGroup[]> | null,
  replaceScaffold = false,
): MergeResult {
  const base: Record<string, unknown> =
    existing == null || existing.trim() === ""
      ? {}
      : (JSON.parse(existing) as Record<string, unknown>);

  const hooksBefore = (base["hooks"] ?? {}) as Record<string, unknown>;
  const hooks: Record<string, unknown> = {};
  for (const [event, groups] of Object.entries(hooksBefore)) {
    hooks[event] = withoutOurs(groups, replaceScaffold);
  }
  for (const [event, groups] of Object.entries(set ?? {})) {
    hooks[event] = [...((hooks[event] as HookGroup[]) ?? []), ...groups];
  }
  // An event that only ever held our entry, and no longer does, leaves no
  // empty array behind to puzzle over.
  for (const [event, groups] of Object.entries(hooks)) {
    if (Array.isArray(groups) && groups.length === 0) delete hooks[event];
  }

  const merged: Record<string, unknown> = {};
  for (const [key, value] of Object.entries(base)) {
    merged[key] = key === "hooks" ? hooks : value;
  }
  if (!("hooks" in merged)) merged["hooks"] = hooks;

  const body = `${JSON.stringify(merged, null, 2)}\n`;
  // Compared the way `writeIfChanged` compares, so a CRLF checkout does not
  // report every settings file as changed on every run (carrick#1331).
  return { body, changed: !sameText(existing, body) };
}

/** Whether a settings document holds an entry of ours at all. */
function holdsCarrickHooks(base: unknown): boolean {
  if (typeof base !== "object" || base === null) return false;
  const hooks = (base as Record<string, unknown>)["hooks"];
  if (typeof hooks !== "object" || hooks === null) return false;
  for (const groups of Object.values(hooks as Record<string, unknown>)) {
    if (!Array.isArray(groups)) continue;
    for (const group of groups) {
      const entries = (group as HookGroup | null)?.hooks;
      if (Array.isArray(entries) && entries.some(isOurs)) return true;
    }
  }
  return false;
}

/**
 * The inverse of `mergeCarrickHooks`: our entries out, everything else kept.
 *
 * `carrick remove` runs this over both settings files a workspace can hold
 * (carrick#1034). It is the merge with nothing to add: whatever `isOurs`
 * recognises is what init wrote, and nothing else in the file moves. The file
 * itself stays — a settings file holds a user's own hooks and permissions, and
 * init was never the reason it exists.
 *
 * A file holding no entry of ours is returned byte for byte, and reported as
 * unchanged. The merge would otherwise reformat it and add an empty `hooks`
 * key, which is a rewrite of somebody else's file and a `◇ removed` line about
 * nothing — and that file is often committed.
 */
export function removeCarrickHooks(existing: string): MergeResult {
  const base: unknown = existing.trim() === "" ? {} : JSON.parse(existing);
  if (!holdsCarrickHooks(base)) return { body: existing, changed: false };
  return mergeCarrickHooks(existing, null);
}
