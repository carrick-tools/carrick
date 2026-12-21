// scripts/test-ci.mjs: the CI entry that re-runs each failed test file once
// (carrick#4981). Each case runs it over tiny fixture test files in a temp dir.
import test from "node:test";
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { mkdtempSync, mkdirSync, readFileSync, rmSync, writeFileSync, existsSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const script = join(dirname(fileURLToPath(import.meta.url)), "..", "scripts", "test-ci.mjs");

const PASSES = `import test from "node:test";\ntest("steady", () => {});\n`;
const ALWAYS_FAILS = `import test from "node:test";\ntest("always broken", () => { throw new Error("always broken"); });\n`;
// Fails on its first run, passes on the second: the marker file survives between processes.
const FLAKY = `import test from "node:test";
import { existsSync, writeFileSync } from "node:fs";
test("flaky once", () => {
  if (existsSync(process.env.MARKER)) return;
  writeFileSync(process.env.MARKER, "x");
  throw new Error("first run fails");
});
`;

type Run = { status: number | null; out: string; summary: string };

const runCi = (files: Record<string, string>): Run => {
  const dir = mkdtempSync(join(tmpdir(), "carrick-test-ci-test-"));
  try {
    for (const [name, body] of Object.entries(files)) {
      mkdirSync(dirname(join(dir, name)), { recursive: true });
      writeFileSync(join(dir, name), body);
    }
    const summaryPath = join(dir, "summary.md");
    const result = spawnSync(process.execPath, [script, "--no-build", "--cwd", dir, "--glob", "*.test.mjs"], {
      encoding: "utf8",
      env: { ...process.env, MARKER: join(dir, "marker"), GITHUB_STEP_SUMMARY: summaryPath },
    });
    return {
      status: result.status,
      out: `${result.stdout}\n${result.stderr}`,
      summary: existsSync(summaryPath) ? readFileSync(summaryPath, "utf8") : "",
    };
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
};

test("a file that fails once and passes on its own re-run passes, with a warning and a summary line", () => {
  const run = runCi({ "a.test.mjs": PASSES, "flaky.test.mjs": FLAKY });
  assert.equal(run.status, 0, run.out);
  assert.match(run.out, /::warning title=Unsteady plugin test::[^\n]*flaky\.test\.mjs: flaky once/);
  assert.match(run.summary, /flaky\.test\.mjs: flaky once/);
});

test("a file that fails twice is not masked, even beside a file that recovers", () => {
  const run = runCi({ "flaky.test.mjs": FLAKY, "broken.test.mjs": ALWAYS_FAILS });
  assert.equal(run.status, 1, run.out);
  assert.match(run.out, /Failed twice: [^\n]*broken\.test\.mjs/);
  assert.doesNotMatch(run.out, /Failed twice: [^\n]*flaky\.test\.mjs/);
});

test("a run with nothing failing exits 0 and prints no warning", () => {
  const run = runCi({ "a.test.mjs": PASSES });
  assert.equal(run.status, 0, run.out);
  assert.doesNotMatch(run.out, /::warning/);
});

test("more than five failed files is a real break: nothing is retried", () => {
  const files: Record<string, string> = {};
  for (let i = 0; i < 6; i += 1) files[`f${i}.test.mjs`] = ALWAYS_FAILS;
  const run = runCi(files);
  assert.equal(run.status, 1, run.out);
  assert.match(run.out, /6 test files failed/);
  assert.doesNotMatch(run.out, /Re-running/);
});
