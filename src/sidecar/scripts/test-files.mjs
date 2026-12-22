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
import { cpSync, existsSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, rmSync, symlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { spawn } from "node:child_process";
import { availableParallelism } from "node:os";
import { dirname, join } from "node:path";
import { layCompiler } from "./lay-compiler.mjs";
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

// The judge's test files that run the compiler end to end (the seven `check-v2`
// files) and the compiler layer's own, run a second time with `typescript-native`
// pointing at tsrs, the compiler the cloud package installs (carrick#5701). The
// rest shards run them on TypeScript 7. The walk-version guard is not here: the
// judge's engine does not walk rows, so it would walk on TypeScript 6; it runs on
// tsrs in the `tsrs-layer` shard.
export const TSRS_JUDGE_FILES = [
  "check-v2",
  "check-v2-abnormal-tsc",
  "check-v2-built-receiver",
  "check-v2-fact-ness",
  "check-v2-foreign-declaration",
  "check-v2-sent-wider",
  "check-v2-walk-ts7",
  "ts7-layer",
  "ts7-layer-transform",
  "ts7-layer-type-reads",
  "ts7-layer-modules",
  "ts7-layer-capture",
  "ts7-layer-implementations",
  "ts7-layer-infer",
  "ts7-layer-program",
  "ts7-layer-js-let",
  "ts7-layer-rows",
].map((n) => `dist/test/${n}.test.js`);

/** What runs on the layer over tsrs: the walk-version guard, which states what compiler walked. */
export const TSRS_LAYER_FILES = ["walk-version"].map((n) => `dist/test/${n}.test.js`);

/** The compiler a shard's files must run on: `<name> <version>`, as the layer logs it. A test reads it from `CARRICK_EXPECT_LAYER_COMPILER`. */
export const EXPECTED_LAYER_COMPILER = { "tsrs-layer": "tsrs 7.1.0" };

/**
 * A copy of the built engine whose `node_modules` is the real one, except for
 * the packages `replace` names: each is a folder made by its function, or left
 * out. The engine finds its packages and its compiler from its own place, so a
 * copy elsewhere runs on the replacements. Everything else of the repo is
 * linked around the copy, where the tests read fixtures and sources by their
 * place. Returns the engine's folder and `remove`.
 */
export async function engineLayout(prefix, replace) {
  const nm = join(root, "node_modules");
  const top = mkdtempSync(join(tmpdir(), prefix));
  const dir = join(top, "src", "sidecar");
  mkdirSync(dir, { recursive: true });
  const linkBeside = (from, to, except) => {
    for (const entry of readdirSync(from)) if (!except.includes(entry)) symlinkSync(join(from, entry), join(to, entry));
  };
  linkBeside(join(root, "..", ".."), top, ["src", ".git", "node_modules"]);
  linkBeside(join(root, ".."), join(top, "src"), ["sidecar"]);
  linkBeside(root, dir, ["dist", "package.json", "node_modules"]);
  cpSync(join(root, "dist"), join(dir, "dist"), { recursive: true });
  cpSync(join(root, "package.json"), join(dir, "package.json"));
  mkdirSync(join(dir, "node_modules"));
  for (const entry of readdirSync(nm)) {
    if (!(entry in replace)) symlinkSync(join(nm, entry), join(dir, "node_modules", entry));
  }
  for (const [name, make] of Object.entries(replace)) await make(join(dir, "node_modules", name), nm);
  return { dir, remove: () => rmSync(top, { recursive: true, force: true }) };
}

/** The engine with tsrs under `typescript-native`, as the cloud package installs it. */
const onTsrs = {
  "typescript-native": (at, nm) => {
    if (!existsSync(join(nm, "tsrs", "package.json")) || !existsSync(join(nm, "@tsrs"))) {
      throw new Error("tsrs is not installed in src/sidecar/node_modules (devDependencies.tsrs)");
    }
    symlinkSync(join(nm, "tsrs"), at);
  },
};

/**
 * The engine with the compiler layer (src/ts7) as its `typescript`, and as the
 * copy inside `@ts-morph/common`: what the customer bundle does, over the
 * files the tests run. TypeScript 6 is in no folder the engine looks in.
 */
const onLayer = {
  // Laid with the typescript-native beside it, over the library files the engine reads today.
  "@typescript": (at, nm) => layCompiler(nm, dirname(at)),
  "typescript-native": () => {},
  typescript: (at) => {
    mkdirSync(at);
    writeFileSync(join(at, "package.json"), JSON.stringify({ name: "typescript", version: "0.0.0-layer", main: "index.cjs" }));
    writeFileSync(join(at, "index.cjs"), 'module.exports = require("../../dist/src/ts7/index.js").default;\n');
  },
  // Copied, not linked: a linked package resolves its own imports beside the real one.
  "ts-morph": (at, nm) => cpSync(join(nm, "ts-morph"), at, { recursive: true }),
  "@ts-morph": (at, nm) => {
    cpSync(join(nm, "@ts-morph"), at, { recursive: true });
    writeFileSync(join(at, "common", "dist", "typescript.js"), 'module.exports = require("typescript");\n');
  },
};

/**
 * The engine with the compiler layer (src/ts7) over tsrs: the same layout as
 * `onLayer`, with tsrs under `typescript-native`, laid under `@tsrs` by the
 * function a package build lays it with (over TypeScript 6's library files), and
 * `@typescript` left empty so TypeScript 7 cannot be reached. Every entry the
 * layout does not name is linked, so `@tsrs` is replaced, never written through
 * into the real `node_modules`.
 */
const onLayerTsrs = {
  ...onLayer,
  "typescript-native": onTsrs["typescript-native"],
  "@tsrs": (at, nm) => layCompiler(nm, dirname(at), "tsrs"),
  "@typescript": (at) => mkdirSync(at),
};

/** The packages each shard's run replaces; a shard not named runs in place. */
export const LAYOUTS = {
  "tsrs-judge": onTsrs,
  "tsrs-layer": onLayerTsrs,
  "ts7-layer-1": onLayer,
  "ts7-layer-2": onLayer,
  "ts7-layer-3": onLayer,
};

/**
 * The test files that still fail on the compiler layer, by what each waits
 * for. The list only shrinks: a file that fails and is not on it fails the
 * run, and so does a file on it that passes, until its line is taken out.
 */
export const LAYER_FAILING = join(root, "scripts", "ts7-layer-failing.json");
/**
 * Files that fail on one platform only sit in `ts7-layer-failing-<platform>.json`
 * (`process.platform`: darwin, win32), same shape and same rule; the list above
 * is for every platform.
 */
export const platformFailing = (platform = process.platform) => join(root, "scripts", `ts7-layer-failing-${platform}.json`);
/**
 * A reason starting `unsteady` names files whose result varies from run to run
 * on that platform (carrick#5789): they may fail or pass, and neither fails the
 * run. Every other reason's files must fail.
 */
const UNSTEADY = /^unsteady\b/;
const namesIn = (file, unsteady = false) =>
  existsSync(file)
    ? Object.entries(JSON.parse(readFileSync(file, "utf8")))
        .filter(([reason]) => UNSTEADY.test(reason) === unsteady)
        .flatMap(([, names]) => names)
    : [];
const asFiles = (names) => names.map((n) => `dist/test/${n}.test.js`);
export const listedFailing = (platform = process.platform) => asFiles([...namesIn(LAYER_FAILING), ...namesIn(platformFailing(platform))]);
export const listedUnsteady = (platform = process.platform) =>
  asFiles([...namesIn(LAYER_FAILING, true), ...namesIn(platformFailing(platform), true)]);

/** What is wrong with a run of `files` in which `failed` failed, where `listed` may and `unsteady` may either way: one line for each file. */
export function againstList(files, failed, listed, unsteady = []) {
  return [
    ...failed
      .filter((f) => !listed.includes(f) && !unsteady.includes(f))
      .map((f) => `${f} fails on the compiler layer and is not on the list`),
    ...listed.filter((f) => files.includes(f) && !failed.includes(f)).map((f) => `${f} passes on the compiler layer: take it off the list`),
  ].sort();
}

export function shardFiles(shard, files = allTestFiles()) {
  const name = (f) => f.slice("dist/test/".length);
  if (shard === "all") return files;
  if (shard === "tsrs-judge") return TSRS_JUDGE_FILES;
  if (shard === "tsrs-layer") return TSRS_LAYER_FILES;
  // Every file again on the compiler layer (src/ts7), in three parts.
  const layer = /^ts7-layer-([123])$/.exec(shard);
  if (layer) return files.filter((_, i) => i % 3 === Number(layer[1]) - 1);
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
    if (EXPECTED_LAYER_COMPILER[shard]) process.env.CARRICK_EXPECT_LAYER_COMPILER = EXPECTED_LAYER_COMPILER[shard];
    const layout = LAYOUTS[shard] && (await engineLayout(`carrick-${shard}-`, LAYOUTS[shard]));
    let failed;
    try {
      failed = await runFiles(files, { extra, ...(layout ? { cwd: layout.dir } : {}) });
    } finally {
      layout?.remove();
    }
    if (failed.length) console.error(`${failed.length} file(s) failed: ${failed.join(", ")}`);
    if (shard.startsWith("ts7-layer")) {
      const wrong = againstList(files, failed, listedFailing(), listedUnsteady());
      for (const line of wrong) console.error(line);
      process.exit(wrong.length ? 1 : 0);
    }
    process.exit(failed.length ? 1 : 0);
  }
}
