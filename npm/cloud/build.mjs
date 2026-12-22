#!/usr/bin/env node
// Build `@carrick-tools/cloud-linux-arm64`, the package Carrick's cloud runner
// installs (carrick#5701). Customers install `carrick` and its platform
// packages; nothing in those depends on this one.
//
// It holds what a cloud scan runs and no more:
//   bin/carrick                      the scanner
//   sidecar/                         the compiler engine bundle, found at ../sidecar
//   scripts/install-scanned-deps.sh  prepares the scanned repository
// There is no Node wrapper: `bin` is the scanner itself, which finds the
// engine by its own path (src/engine_stamp.rs `discover_sidecar_path`). So its
// place here is fixed by that code. The engine's compiler is tsrs, installed
// from npm as a dependency of this package (`typescript-native`).
//
// The version, the cache pair, the input rule and the dependency versions are
// read from npm/carrick/package.json, never restated: both packages come from
// one commit and must agree.
//
// Usage (.github/actions/build-cloud-package):
//   node npm/cloud/build.mjs --binary <carrick> --sha <full commit id> --out dist/cloud
// The compiler engine bundle must be in src/sidecar/dist/engine first (`npm run
// build`, or CI's `carrick-engine-<sha>` artifact unpacked there).

import fs from "node:fs";
import path from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import { parseArgs } from "node:util";
import { copySidecar } from "../carrick/scripts/copy-sidecar.mjs";

const repoRoot = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..", "..");
const readJson = (...parts) => JSON.parse(fs.readFileSync(path.join(repoRoot, ...parts), "utf8"));

export const CLOUD_PACKAGE = "@carrick-tools/cloud-linux-arm64";

/** The platform package that holds tsrs's executable on the runner (linux-arm64, glibc). */
export const TSRS_PLATFORM_PACKAGE = "@tsrs/linux-arm64-gnu";

/**
 * What the compiler engine needs installed beside it (its manifest's
 * `dependencies`: the native compiler and `pnpm`, which it runs as processes),
 * at the versions the customer package declares.
 *
 * The one exception is the compiler. The engine looks it up as
 * `typescript-native`; here that name is tsrs (the Rust port of TypeScript 7),
 * at the one version `devDependencies.tsrs` in the engine's manifest holds.
 * The runner installs with `--omit=optional`, so tsrs's platform package, which
 * tsrs would bring as an optional dependency, is named as a plain one. The
 * customer package keeps TypeScript 7 under that name.
 */
function engineDependencies(carrick) {
  const engine = readJson("src", "sidecar", "package.json");
  const tsrs = engine.devDependencies?.tsrs;
  if (!/^\d+\.\d+\.\d+$/.test(tsrs ?? "")) {
    throw new Error(`src/sidecar/package.json devDependencies.tsrs is ${JSON.stringify(tsrs)}, not an exact version`);
  }
  const names = Object.keys(engine.dependencies);
  const dependencies = Object.fromEntries(
    names.sort().map((name) => {
      const version = carrick.dependencies[name];
      if (!version) throw new Error(`npm/carrick/package.json declares no ${name}, which the compiler engine needs`);
      return [name, version];
    }),
  );
  dependencies["typescript-native"] = `npm:tsrs@${tsrs}`;
  dependencies[TSRS_PLATFORM_PACKAGE] = tsrs;
  return Object.fromEntries(Object.entries(dependencies).sort(([a], [b]) => (a < b ? -1 : 1)));
}

export function manifest({ sha }) {
  // npm writes `gitHead` only when it publishes a folder. This package is
  // published as a tarball, and the cloud's pin checks the commit, so it is
  // stated here.
  if (!/^[0-9a-f]{40}$/.test(sha ?? "")) throw new Error(`--sha ${JSON.stringify(sha)} is not a full commit id`);
  const carrick = readJson("npm", "carrick", "package.json");
  return {
    name: CLOUD_PACKAGE,
    version: carrick.version,
    gitHead: sha,
    carrickCache: carrick.carrickCache,
    carrickInputs: carrick.carrickInputs,
    description: "Used only by Carrick's own cloud. To use Carrick, install the carrick package.",
    homepage: carrick.homepage,
    repository: { ...carrick.repository, directory: "npm/cloud" },
    license: carrick.license,
    bin: { carrick: "bin/carrick" },
    os: ["linux"],
    cpu: ["arm64"],
    engines: carrick.engines,
    files: ["bin", "sidecar", "scripts", "LICENSE.md"],
    dependencies: engineDependencies(carrick),
    publishConfig: carrick.publishConfig,
  };
}

/**
 * @param {{ binary: string, sha: string, out: string, sidecar?: string }} options
 *   `sidecar` is the sidecar root whose `dist/engine` is copied; tests pass a stand-in.
 */
export function build({ binary, sha, out, sidecar = path.join(repoRoot, "src", "sidecar") }) {
  if (!binary || !fs.existsSync(binary)) throw new Error(`no binary at ${binary}`);
  const pkg = manifest({ sha });
  fs.rmSync(out, { recursive: true, force: true });
  fs.mkdirSync(path.join(out, "bin"), { recursive: true });
  fs.mkdirSync(path.join(out, "scripts"));
  const place = (from, to, mode) => {
    fs.copyFileSync(from, path.join(out, to));
    // An uploaded artifact loses the executable bit, so it is set here.
    fs.chmodSync(path.join(out, to), mode);
  };
  place(binary, path.join("bin", "carrick"), 0o755);
  place(path.join(repoRoot, "scripts", "install-scanned-deps.sh"), path.join("scripts", "install-scanned-deps.sh"), 0o755);
  place(path.join(repoRoot, "LICENSE.md"), "LICENSE.md", 0o644);
  copySidecar({
    source: sidecar,
    target: path.join(out, "sidecar"),
    dependencies: pkg.dependencies,
    declaredIn: "the cloud package (npm/cloud/build.mjs)",
  });
  fs.writeFileSync(path.join(out, "package.json"), `${JSON.stringify(pkg, null, 2)}\n`);
  return out;
}

if (pathToFileURL(process.argv[1] ?? "").href === import.meta.url) {
  try {
    const { values } = parseArgs({
      options: Object.fromEntries(["binary", "sha", "out"].map((name) => [name, { type: "string" }])),
    });
    if (!values.out) throw new Error("--out is required");
    process.stdout.write(`${CLOUD_PACKAGE} built in ${build(values)}\n`);
  } catch (error) {
    process.stderr.write(`carrick cloud package: ${error.message}\n`);
    process.exit(1);
  }
}
