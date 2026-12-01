// Devin reads `.claude/settings*.json` and calls the same hooks under its own
// tool names (`edit`, `read`, `exec`, `grep`, lower case). These tests pin the
// matchers and what each hook does with a Devin payload.
//
// Measured Devin payloads: `edit`, `read`, `exec` and `grep` (a result of
// `{success, output, error}`, no `cwd`, no `structuredPatch`, no `type`).
// The `write` and `apply_patch` input shapes are NOT measured, so the tests for
// them only assert what is safe whatever the shape: silence on a missing field.

import test from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { isWriteTool } from "../src/hook/tool-names.ts";
import { updateHooks } from "../src/init/self-update.ts";
import { LOCAL_SETTINGS } from "../src/init/repo-copies.ts";
import { expectedCarrickHooks, installedCarrickHooks, carrickHooks, launcherCallFor } from "../src/init/settings.ts";
import { expectedCodexHooks } from "../src/init/codex.ts";
import { fakeEnv, fixturePath, makeWorkspace, runHook } from "./helpers.ts";

/** Whether Claude Code's matcher (a regex over the whole tool name) selects `name`. */
function selects(matcher: string, name: string): boolean {
  return new RegExp(`^(?:${matcher})$`).test(name);
}

function matcherOf(hook: string): string {
  const group = carrickHooks().PostToolUse!.find((g) => g.hooks.some((h) => h.command.endsWith(`hook ${hook}`)));
  assert.ok(group?.matcher, hook);
  return group.matcher;
}

test("each PostToolUse matcher selects the Claude Code and the Devin tool names, as whole names", () => {
  const cases: Array<[string, string[], string[]]> = [
    ["post-edit", ["Write", "Edit", "MultiEdit", "write", "edit", "apply_patch"], ["Read", "exec", "editor", "overwrite"]],
    ["post-read", ["Read", "read"], ["Reader", "readme", "Write"]],
    ["post-bash", ["Bash", "exec"], ["execute", "Edit"]],
    ["post-search", ["Grep", "Glob", "grep", "glob", "mcp__carrick__get_operation"], ["Read", "exec"]],
  ];
  for (const [hook, yes, no] of cases) {
    const matcher = matcherOf(hook);
    for (const name of yes) assert.ok(selects(matcher, name), `${hook} should select ${name}`);
    for (const name of no) assert.ok(!selects(matcher, name), `${hook} should not select ${name}`);
  }
});

test("an install with the old matchers upgrades to one group per hook, and doctor and outdated agree", (t) => {
  const base = fs.mkdtempSync(path.join(os.tmpdir(), "carrick-devin-su-"));
  t.after(() => fs.rmSync(base, { recursive: true, force: true }));
  fs.mkdirSync(path.join(base, ".claude"), { recursive: true });
  const old = carrickHooks();
  const oldMatchers: Record<string, string> = {
    "post-edit": "Write|Edit|MultiEdit",
    "post-read": "Read",
    "post-bash": "Bash",
    "post-search": "Grep|Glob|mcp__.*",
  };
  for (const group of old.PostToolUse!) {
    for (const [hook, matcher] of Object.entries(oldMatchers)) {
      if (group.hooks[0]!.command.endsWith(`hook ${hook}`)) group.matcher = matcher;
    }
  }
  // A user's own entry on the same event stays.
  old.PostToolUse!.push({ matcher: "Task", hooks: [{ type: "command", command: "echo mine" }] });
  const target = path.join(base, ".claude", "settings.local.json");
  fs.writeFileSync(target, JSON.stringify({ hooks: old }, null, 2));

  assert.ok(updateHooks(base, base, "9.9.9").length > 0);
  const body = fs.readFileSync(target, "utf8");
  const installed = installedCarrickHooks(body);
  // What `doctor` and `outdated` compare against.
  assert.deepEqual(installed, expectedCarrickHooks(launcherCallFor(base, LOCAL_SETTINGS)));
  for (const hook of ["post-edit", "post-read", "post-bash", "post-search"]) {
    assert.equal(installed.filter((e) => e.command.endsWith(`hook ${hook}`)).length, 1, hook);
  }
  assert.ok(body.includes("echo mine"));
  // A second session start changes nothing.
  assert.deepEqual(updateHooks(base, base, "9.9.10"), []);
});

test("the Codex hook file keeps its own matcher", () => {
  const matchers = expectedCodexHooks().map((hook) => hook.matcher);
  assert.ok(matchers.includes("apply_patch"), String(matchers));
  assert.ok(!matchers.some((matcher) => matcher?.includes("edit")), String(matchers));
});

test("isWriteTool takes Claude Code's Write and Devin's write, nothing else", () => {
  assert.equal(isWriteTool("Write"), true);
  assert.equal(isWriteTool("write"), true);
  for (const other of ["Edit", "edit", "WRITE", undefined, ""]) assert.equal(isWriteTool(other), false);
});

function devinEnv(root: string) {
  return fakeEnv({ HOME: path.join(root, ".home"), CLAUDE_PROJECT_DIR: root, CARRICK_FAKE_FIXTURE: fixturePath("check-uses.json") });
}

const RESULT = { success: true, output: "ok", error: null };

test("post-edit speaks on a Devin edit payload", async (t) => {
  const ws = makeWorkspace();
  t.after(() => ws.cleanup());
  const run = await runHook("post-edit.ts", {
    payload: {
      hook_event_name: "PostToolUse",
      tool_name: "edit",
      tool_input: { file_path: ws.file, old_string: "  const value5 = thing(xxxxx);", new_string: "  const value5 = thing(yy);" },
      tool_response: RESULT,
      tool_use_id: "t1",
      session_id: "devin-edit",
      prompt_id: "p1",
    },
    env: devinEnv(ws.root),
  });
  assert.equal(run.code, 0);
  assert.match(run.stdout, /additionalContext/, `stderr: ${run.stderr}`);
});

test("post-read speaks on a Devin read payload", async (t) => {
  const ws = makeWorkspace();
  t.after(() => ws.cleanup());
  const run = await runHook("post-read.ts", {
    payload: { hook_event_name: "PostToolUse", tool_name: "read", tool_input: { file_path: ws.file }, tool_response: RESULT, session_id: "devin-read" },
    env: devinEnv(ws.root),
  });
  assert.equal(run.code, 0);
  assert.match(run.stdout, /additionalContext/, `stderr: ${run.stderr}`);
});

test("post-bash speaks on a Devin exec payload, resolving the command from CLAUDE_PROJECT_DIR", async (t) => {
  const ws = makeWorkspace();
  t.after(() => ws.cleanup());
  const run = await runHook("post-bash.ts", {
    payload: {
      hook_event_name: "PostToolUse",
      tool_name: "exec",
      tool_input: { command: "cat user-service/src/routes/users.ts" },
      tool_response: RESULT,
      session_id: "devin-exec",
    },
    env: devinEnv(ws.root),
  });
  assert.equal(run.code, 0);
  assert.match(run.stdout, /additionalContext/, `stderr: ${run.stderr}`);
});

test("a write payload with no file named stays quiet", async (t) => {
  const ws = makeWorkspace();
  t.after(() => ws.cleanup());
  for (const tool_input of [{}, { content: "export const a = 1;" }]) {
    const run = await runHook("post-edit.ts", {
      payload: { hook_event_name: "PostToolUse", tool_name: "write", tool_input, tool_response: RESULT, session_id: "devin-write" },
      env: devinEnv(ws.root),
    });
    assert.equal(run.code, 0);
    assert.equal(run.stdout, "");
  }
});
