// `carrick/similar` (carrick#5273): the on-demand "find similar functions" request.
//
// Fixture check-new-functions-similar.json holds two new functions: `slugify`
// (line 12, two candidates) and `titleCase` (line 31, none). The probe answer
// (the call that carries `--no-rescan`) is that fixture; the plain check
// answers with the mismatch fixture, so a request that left the flags off would
// read no new function at all.

import test from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { pathToFileURL } from "node:url";
import { endLines, functionAt, similarAt } from "../src/similar.ts";
import { LspClient } from "./lsp-client.ts";
import { fakeEnv, fixture, fixturePath, makeWorkspace, sourceText, type Workspace } from "./helpers.ts";

const withNew = fixture("check-new-functions-similar.json");

/** Where the request lands, 0-based: `slugify` starts on line 12, `titleCase` on 31. */
const IN_SLUGIFY = 14;
const IN_TITLE_CASE = 33;
const ABOVE_BOTH = 3;

type Answer = {
  function: { name: string; line: number } | null;
  similar: Array<{ name: string; path?: string; file: string }>;
  reason?: string;
};

/** The checked file as real code: `slugify` on lines 12-29, `titleCase` on 31-38, then a function the index already holds (40-42). */
function newFunctionsText(): string {
  const lines: string[] = [];
  for (let n = 1; n <= 11; n += 1) lines.push(`// line ${n}`);
  lines.push("export function slugify(input: string): string {");
  for (let n = 13; n <= 27; n += 1) lines.push("  // step");
  lines.push("  return input;", "}", "");
  lines.push("export function titleCase(input: string): string {");
  for (let n = 32; n <= 36; n += 1) lines.push("  // step");
  lines.push("  return input;", "}", "", "export function older(): number {", "  return 1;", "}");
  return `${lines.join("\n")}\n`;
}
const IN_OLDER = 40;

function workspaceWithCandidates(): Workspace {
  const workspace = makeWorkspace();
  fs.writeFileSync(workspace.file, newFunctionsText());
  // The fixture's repo `/workspace/user-service` is rebased to the workspace's `user-service` folder.
  fs.mkdirSync(path.join(workspace.service, "src", "text"), { recursive: true });
  fs.writeFileSync(path.join(workspace.service, "src", "text", "slug.ts"), sourceText(20));
  return workspace;
}

function similarEnv(extra: Record<string, string> = {}): NodeJS.ProcessEnv {
  return fakeEnv({ CARRICK_FAKE_PROBE_FIXTURE: fixturePath("check-new-functions-similar.json"), ...extra });
}

async function ask(client: LspClient, file: string, line: number): Promise<Answer> {
  const id = client.request("carrick/similar", {
    textDocument: { uri: pathToFileURL(file).toString() },
    position: { line, character: 2 },
  });
  await client.waitFor(() => client.responses.has(id), "a carrick/similar response");
  return client.responses.get(id) as Answer;
}

// ------------------------------------------------------------ the position rule

test("position rule: the nearest new function that starts at or above the position holds it", () => {
  assert.equal(functionAt(withNew, IN_SLUGIFY)?.name, "slugify");
  assert.equal(functionAt(withNew, 11)?.name, "slugify", "line 12 (1-based) is the function's own first line");
  assert.equal(functionAt(withNew, IN_TITLE_CASE)?.name, "titleCase", "past the next start, the next function holds it");
  assert.equal(functionAt(withNew, 29)?.name, "slugify", "the line above the next start is still the first function's");
  assert.equal(functionAt(withNew, ABOVE_BOTH), null);
});

test("a position below a new function's end is in no new function, when the file's syntax gives the end", async () => {
  const text = ["// head", "export function made(a: number): number {", "  return a + 1;", "}", "", "export function older(): void {", "  return;", "}", "", "class Box {", "  size(): number {", "    return 1;", "  }", "}", ""].join("\n");
  const ends = await endLines("x.ts", text, [2, 11, 40]);
  assert.deepEqual([...ends], [[2, 4], [11, 13]], "a top-level function and a class member; a start nothing begins on is left out");
  const result = { recheck: { ran: "none", new_functions: [{ name: "made", line: 2 }, { name: "Box.size", line: 11 }] } } as never;
  assert.equal(functionAt(result, 2, ends)?.name, "made", "inside it");
  assert.equal(functionAt(result, 6, ends), null, "in the older function below it");
  assert.equal(functionAt(result, 6)?.name, "made", "without ends the old rule holds");
  assert.equal(functionAt(result, 11, ends)?.name, "Box.size");
  assert.equal(functionAt(result, 13, ends), null, "the class's closing line is past the member's end");
});

test("an answer carries the function and its candidates, a path only where the file is on this disk", () => {
  const onDisk = (target: string) => target.endsWith(path.join("src", "text", "slug.ts"));
  const answer = similarAt(withNew, IN_SLUGIFY, { exists: onDisk });
  assert.deepEqual(answer.function, { name: "slugify", line: 12 });
  assert.equal(answer.reason, undefined);
  assert.deepEqual(
    answer.similar.map((row) => [row.name, row.path ? path.basename(row.path) : null]),
    [
      ["toSlug", "slug.ts"],
      ["urlSegment", null],
    ],
  );
});

test("the real answer's shape: a call asked not to scan is `deferred` and still carries the new functions", () => {
  // What `check --recheck --no-rescan` prints for an edited file: nothing ran, the re-scan was deferred, the list is there.
  const real = {
    ...withNew,
    recheck: {
      ...withNew.recheck!,
      ran: "none" as const,
      deferred: true,
      reason: "this edit needs a re-scan, which this call was asked not to start",
    },
  };
  const answer = similarAt(real, IN_SLUGIFY);
  assert.equal(answer.reason, undefined);
  assert.equal(answer.function?.name, "slugify");
  // An unchanged file carries no list and is not deferred: its functions are all in the index.
  const unchanged = { ...withNew, recheck: { ran: "none" as const, elapsed_ms: 0, reason: "the file has not changed since the index" } };
  assert.equal(similarAt(unchanged, IN_SLUGIFY).reason, "not_new");
});

test("an answer holds at most six candidates", () => {
  const row = { name: "a", repo: "user-service", file: "a.ts", line: 1, end_line: 2, score: 0.5, exported: true, called_from: 0 };
  const many = { ...withNew, recheck: { ...withNew.recheck!, new_functions: [{ name: "f", line: 1, similar: Array.from({ length: 9 }, () => row) }] } };
  assert.equal(similarAt(many, 0).similar.length, 6);
});

test("a probe that did not look is unavailable, not not_new", () => {
  const outOfTime = { ...withNew, recheck: { ran: "none" as const, elapsed_ms: 0, deadline: true } };
  assert.equal(similarAt(outOfTime, IN_SLUGIFY).reason, "unavailable");
  const rebuilding = { ...withNew, recheck: { ran: "none" as const, elapsed_ms: 0, rebuilding: true } };
  assert.equal(similarAt(rebuilding, IN_SLUGIFY).reason, "unavailable");
  assert.equal(similarAt(null, 0).reason, "unavailable");
  const older = { ...withNew, recheck: undefined };
  assert.equal(similarAt(older, 0).reason, "unavailable");
});

// ------------------------------------------------------------ over the wire

test("the server answers the function holding the position and its candidates, and runs the call without a scan", async (t) => {
  const workspace = workspaceWithCandidates();
  const argvLog = path.join(workspace.root, "argv.log");
  const client = new LspClient({ env: similarEnv({ CARRICK_FAKE_ARGV_LOG: argvLog }) });
  t.after(() => {
    client.stop();
    workspace.cleanup();
  });
  await client.initialize(workspace.root);

  const answer = await ask(client, workspace.file, IN_SLUGIFY);
  assert.deepEqual(answer.function, { name: "slugify", line: 12 });
  assert.equal(answer.reason, undefined);
  assert.deepEqual(answer.similar.map((row) => row.name), ["toSlug", "urlSegment"]);
  const found = answer.similar[0]!;
  assert.equal(found.path, path.join(workspace.service, "src", "text", "slug.ts"));
  assert.equal(answer.similar[1]!.path, undefined, "a file that is not on this disk has no path");

  const calls = fs.readFileSync(argvLog, "utf8").trim().split("\n").map((line) => JSON.parse(line) as { argv: string[] });
  assert.ok(calls.length >= 1);
  for (const call of calls) {
    assert.ok(call.argv.includes("--recheck"), `--recheck missing: ${call.argv.join(" ")}`);
    assert.ok(call.argv.includes("--no-rescan"), `--no-rescan missing: ${call.argv.join(" ")}`);
  }
});

test("a position in no new function answers not_new", async (t) => {
  const workspace = workspaceWithCandidates();
  const client = new LspClient({ env: similarEnv() });
  t.after(() => {
    client.stop();
    workspace.cleanup();
  });
  await client.initialize(workspace.root);
  assert.deepEqual(await ask(client, workspace.file, ABOVE_BOTH), { function: null, similar: [], reason: "not_new" });
});

test("a position in an older function below the last new one answers not_new", async (t) => {
  const workspace = workspaceWithCandidates();
  const client = new LspClient({ env: similarEnv() });
  t.after(() => {
    client.stop();
    workspace.cleanup();
  });
  await client.initialize(workspace.root);
  assert.equal(newFunctionsText().split("\n")[IN_OLDER], "  return 1;", "the position is inside `older`");
  assert.deepEqual(await ask(client, workspace.file, IN_OLDER), { function: null, similar: [], reason: "not_new" });
});

test("a new function with an empty list answers none", async (t) => {
  const workspace = workspaceWithCandidates();
  const client = new LspClient({ env: similarEnv() });
  t.after(() => {
    client.stop();
    workspace.cleanup();
  });
  await client.initialize(workspace.root);
  assert.deepEqual(await ask(client, workspace.file, IN_TITLE_CASE), {
    function: { name: "titleCase", line: 31 },
    similar: [],
    reason: "none",
  });
});

test("a file whose open text differs from the disk answers unsaved and runs nothing", async (t) => {
  const workspace = workspaceWithCandidates();
  const argvLog = path.join(workspace.root, "argv.log");
  const client = new LspClient({ env: similarEnv({ CARRICK_FAKE_ARGV_LOG: argvLog, CARRICK_CHANNEL: "hook" }) });
  t.after(() => {
    client.stop();
    workspace.cleanup();
  });
  await client.initialize(workspace.root);
  client.open(workspace.file, `${sourceText(130)}// typed, not saved\n`);
  await client.settle(300);
  const before = fs.existsSync(argvLog) ? fs.readFileSync(argvLog, "utf8") : "";
  assert.deepEqual(await ask(client, workspace.file, IN_SLUGIFY), { function: null, similar: [], reason: "unsaved" });
  const after = fs.existsSync(argvLog) ? fs.readFileSync(argvLog, "utf8") : "";
  assert.equal(after, before, "the unsaved answer must not start the binary");
  // Saved to disk, the same position answers.
  client.open(workspace.file, fs.readFileSync(workspace.file, "utf8"));
  assert.equal((await ask(client, workspace.file, IN_SLUGIFY)).function?.name, "slugify");
});

test("channel rule: the hook channel answers as definition does, and off answers unavailable", async (t) => {
  const workspace = workspaceWithCandidates();
  const hook = new LspClient({ args: ["--hooks-installed"], env: similarEnv() });
  const off = new LspClient({ env: similarEnv({ CARRICK_CHANNEL: "off" }) });
  t.after(() => {
    hook.stop();
    off.stop();
    workspace.cleanup();
  });
  await hook.initialize(workspace.root);
  assert.equal((await ask(hook, workspace.file, IN_SLUGIFY)).function?.name, "slugify");
  await off.initialize(workspace.root);
  assert.deepEqual(await ask(off, workspace.file, IN_SLUGIFY), { function: null, similar: [], reason: "unavailable" });
});
