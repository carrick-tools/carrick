// CI entry for the plugin's tests (.github/workflows/plugin.yml, "Typecheck and
// unit tests"). `npm test` stays strict for local runs; this runs the same
// typecheck, build and test glob, then re-runs each test FILE that failed once,
// by itself, and fails only if a file fails twice (carrick#4981: timing flakes
// dropped a release PR from the merge queue). A typecheck or build failure is
// never retried, and more than MAX_FAILED_FILES failing files is a real break,
// so nothing is retried then.
//
// How failed files are found: the first run uses node's test runner with the
// spec reporter on stdout plus scripts/test-ci-reporter.mjs writing one JSON
// line per failed test to a temp file. A non-zero exit with no line there (the
// runner itself broke) fails without a retry.
//
// Flags (for the script's own test): --cwd <dir> --glob <pattern> --no-build.
import { spawnSync } from "node:child_process";
import { appendFileSync, mkdtempSync, readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const MAX_FAILED_FILES = 5;
const pkg = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const args = process.argv.slice(2);
const flag = (name) => {
  const i = args.indexOf(name);
  return i < 0 ? undefined : args[i + 1];
};
const cwd = resolve(flag("--cwd") ?? pkg);
const glob = flag("--glob") ?? "test/**/*.test.ts";
const build = !args.includes("--no-build");
const importArg = `--import=${join(pkg, "test", "no-update-check.mjs")}`;
const reporter = join(pkg, "scripts", "test-ci-reporter.mjs");

// A test run from inside a test must be a real run, not a reporter-less child.
const { NODE_TEST_CONTEXT, ...env } = process.env;
const run = (argv) => spawnSync(process.execPath, argv, { cwd, env, stdio: "inherit" }).status ?? 1;

if (build) {
  const tsc = join(pkg, "node_modules", "typescript", "bin", "tsc");
  for (const argv of [[tsc, "--noEmit"], [tsc, "-p", "tsconfig.build.json"]]) {
    if (run(argv) !== 0) process.exit(1);
  }
}

const dir = mkdtempSync(join(tmpdir(), "carrick-test-ci-"));
const failuresFile = join(dir, "failures.jsonl");
appendFileSync(failuresFile, "");
const first = run([
  "--test", importArg,
  "--test-reporter=spec", "--test-reporter-destination=stdout",
  `--test-reporter=${reporter}`, `--test-reporter-destination=${failuresFile}`,
  glob,
]);
const lines = readFileSync(failuresFile, "utf8").split("\n").filter(Boolean).map((l) => JSON.parse(l));
rmSync(dir, { recursive: true, force: true });
if (first === 0) process.exit(0);

const byFile = new Map();
for (const { file, name } of lines) byFile.set(file, [...(byFile.get(file) ?? []), name]);
if (byFile.size === 0) {
  console.error("Tests failed and no failed file could be read from the runner; not retrying.");
  process.exit(1);
}
if (byFile.size > MAX_FAILED_FILES) {
  console.error(`${byFile.size} test files failed (more than ${MAX_FAILED_FILES}): a real break, not retried.`);
  process.exit(1);
}

const oneLine = (s) => String(s).replace(/%/g, "%25").replace(/\r/g, "%0D").replace(/\n/g, "%0A");
const unsteady = [];
const broken = [];
for (const [file, names] of byFile) {
  console.log(`\n=== Re-running ${file} once (failed: ${names.join("; ")})`);
  if (run(["--test", importArg, file]) === 0) {
    for (const name of names) {
      console.log(`::warning title=Unsteady plugin test::${oneLine(`${file}: ${name}`)}`);
      unsteady.push(`${file}: ${name}`);
    }
  } else {
    broken.push(file);
  }
}

const summary = process.env["GITHUB_STEP_SUMMARY"];
if (summary && unsteady.length > 0) {
  appendFileSync(summary, `### Unsteady plugin tests (${unsteady.length}, passed on re-run)\n\n${unsteady.map((u) => `- ${u}`).join("\n")}\n`);
}
if (broken.length > 0) {
  console.error(`\nFailed twice: ${broken.join(", ")}`);
  process.exit(1);
}
