// The one list of sidecar test files: `npm test` and CI's sidecar shards both
// read it (carrick#4310). A shell glob in package.json missed every top-level
// file, so the list lives here, expanded by node, not by sh.
//
//   node scripts/test-files.mjs [all|heavy|rest-1|rest-2|rest-3]   print files
//   node scripts/test-files.mjs run [shard] [-- node --test args]  run them
//
// `run` gives every file its own `node --test` process and a time limit, so a
// file that never finishes is killed and named instead of stalling the job
// silently (carrick#4752: one CI shard printed nothing for 42 minutes).
import { cpSync, existsSync, mkdirSync, mkdtempSync, readdirSync, rmSync, symlinkSync } from "node:fs";
import { tmpdir } from "node:os";
import { spawn } from "node:child_process";
import { availableParallelism } from "node:os";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const root = join(dirname(fileURLToPath(import.meta.url)), "..");
// Real package managers, Deno and tsc over fixture projects: slow, own shard.
const HEAVY = /^(deno-project|check-v2-corpus|capture-v2-installed-pin|sidecar\.test\.js)/;

// Per-file limit. The slowest rest-shard file takes about 12 s locally and the
// slowest heavy file (real package managers, Deno, tsc) a few minutes on CI,
// so 10 minutes is wide headroom: only a hang reaches it. Tests override it
// through SIDECAR_TEST_FILE_TIMEOUT_MS.
export const FILE_TIMEOUT_MS = Number(process.env.SIDECAR_TEST_FILE_TIMEOUT_MS) || 10 * 60 * 1000;

export function allTestFiles(dir = join(root, "dist", "test")) {
  return readdirSync(dir)
    .filter((f) => f.endsWith(".test.js"))
    .sort()
    .map((f) => `dist/test/${f}`);
}

// The judge's test files that run the compiler end to end (the six that walk),
// run a second time with `typescript-native` pointing at tsrs, the compiler the
// cloud package installs (carrick#5701). The rest shards run them on TypeScript 7.
export const TSRS_JUDGE_FILES = [
  "check-v2",
  "check-v2-abnormal-tsc",
  "check-v2-fact-ness",
  "check-v2-foreign-declaration",
  "check-v2-sent-wider",
  "check-v2-walk-ts7",
].map((n) => `dist/test/${n}.test.js`);

/**
 * A copy of the built engine whose `node_modules` is the real one, except that
 * `typescript-native` is tsrs, with its platform package beside it. The engine
 * finds its compiler from its own place, so a copy elsewhere judges on tsrs.
 * Returns the folder; the caller removes it.
 */
export function tsrsLayout() {
  const nm = join(root, "node_modules");
  if (!existsSync(join(nm, "tsrs", "package.json")) || !existsSync(join(nm, "@tsrs"))) {
    throw new Error("tsrs is not installed in src/sidecar/node_modules (devDependencies.tsrs)");
  }
  const dir = mkdtempSync(join(tmpdir(), "carrick-tsrs-judge-"));
  cpSync(join(root, "dist"), join(dir, "dist"), { recursive: true });
  cpSync(join(root, "package.json"), join(dir, "package.json"));
  // Fixtures the compiled tests read by their place beside `dist`.
  symlinkSync(join(root, "test"), join(dir, "test"));
  mkdirSync(join(dir, "node_modules"));
  for (const entry of readdirSync(nm)) {
    if (entry === "typescript-native") continue;
    symlinkSync(join(nm, entry), join(dir, "node_modules", entry));
  }
  symlinkSync(join(nm, "tsrs"), join(dir, "node_modules", "typescript-native"));
  return dir;
}

export function shardFiles(shard, files = allTestFiles()) {
  const name = (f) => f.slice("dist/test/".length);
  if (shard === "all") return files;
  if (shard === "tsrs-judge") return TSRS_JUDGE_FILES;
  if (shard === "heavy") return files.filter((f) => HEAVY.test(name(f)));
  const m = /^rest-([123])$/.exec(shard);
  if (!m) throw new Error(`unknown shard: ${shard}`);
  const n = Number(m[1]);
  // Every third file by position, so a new file lands in a shard with no edit.
  return files.filter((f) => !HEAVY.test(name(f))).filter((_, i) => (i + 1) % 3 === n % 3);
}

// Runs each file in its own process, up to `jobs` at once (node's own default
// for several files), and prints a file's output when it ends. Resolves to the
// files that failed or timed out.
export async function runFiles(files, { extra = [], timeoutMs = FILE_TIMEOUT_MS, cwd = root, jobs = Math.max(1, availableParallelism() - 1) } = {}) {
  const failed = [];
  const queue = [...files];
  const runOne = (file) =>
    new Promise((resolve) => {
      const out = [];
      // Own process group, so the kill reaches grandchildren holding the pipe.
      // NODE_TEST_CONTEXT is dropped so a run started from inside a test (the
      // runner's own test) is a real run, not a reporter-less child.
      const { NODE_TEST_CONTEXT, ...env } = process.env;
      const child = spawn(process.execPath, ["--test", ...extra, file], { cwd, env, detached: true, stdio: ["ignore", "pipe", "pipe"] });
      child.stdout.on("data", (d) => out.push(d));
      child.stderr.on("data", (d) => out.push(d));
      let timedOut = false;
      const timer = setTimeout(() => {
        timedOut = true;
        try { process.kill(-child.pid, "SIGKILL"); } catch { child.kill("SIGKILL"); }
      }, timeoutMs);
      child.on("close", (code) => {
        clearTimeout(timer);
        const ok = !timedOut && code === 0;
        process.stdout.write(`\n=== ${file}: ${ok ? "ok" : "FAILED"}\n${Buffer.concat(out)}`);
        if (timedOut) console.error(`TIMED OUT: ${file} ran longer than ${Math.round(timeoutMs / 1000)}s and was killed`);
        if (!ok) failed.push(file);
        resolve();
      });
    });
  await Promise.all(Array.from({ length: Math.min(jobs, queue.length) }, async () => {
    for (let f = queue.shift(); f; f = queue.shift()) await runOne(f);
  }));
  return failed;
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  const args = process.argv.slice(2);
  const run = args[0] === "run";
  if (run) args.shift();
  const sep = args.indexOf("--");
  const extra = sep >= 0 ? args.slice(sep + 1) : [];
  const shard = (sep >= 0 ? args.slice(0, sep) : args)[0] ?? "all";
  const files = shardFiles(shard);
  if (!run) {
    console.log(files.join("\n"));
  } else {
    console.error(`${shard}: ${files.length} files`);
    const layout = shard === "tsrs-judge" ? tsrsLayout() : undefined;
    let failed;
    try {
      failed = await runFiles(files, { extra, ...(layout ? { cwd: layout } : {}) });
    } finally {
      if (layout) rmSync(layout, { recursive: true, force: true });
    }
    if (failed.length) console.error(`${failed.length} file(s) failed: ${failed.join(", ")}`);
    process.exit(failed.length ? 1 : 0);
  }
}
