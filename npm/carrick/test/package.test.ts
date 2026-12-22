// What the published package promises, asserted against the manifest.
//
// Every one of these has a failure mode that only shows up on a user's machine
// after a publish: a platform package pinned to the wrong version 404s, a
// missing `sidecar` in `files` ships a scanner that types nothing, a `bin` on a
// platform package races the main one for the command name.

import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { spawnSync } from "node:child_process";
import test from "node:test";
import { fileURLToPath } from "node:url";
import { PLUGIN_LAUNCHER_CALL } from "../src/init/launcher.ts";
import { carrickHooks, flattenHooks } from "../src/init/settings.ts";
import { PLATFORMS, binaryName, platformPackage } from "../src/native.ts";
import { build, manifest } from "../../platform/build.mjs";
import { PLATFORM_PACKAGES, stamp } from "../../platform/stamp-optional-dependencies.mjs";

const packageRoot = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const repoRoot = path.resolve(packageRoot, "..", "..");

function readJson(target: string): Record<string, any> {
  return JSON.parse(fs.readFileSync(target, "utf8"));
}

const pkg = readJson(path.join(packageRoot, "package.json"));

test("the package is named carrick and its command is the shim", () => {
  assert.equal(pkg["name"], "carrick");
  assert.deepEqual(pkg["bin"], { carrick: "bin/carrick.mjs" });
  const entry = fs.readFileSync(path.join(packageRoot, "bin", "carrick.mjs"), "utf8");
  assert.ok(entry.startsWith("#!/usr/bin/env node\n"));
});

test("the checked-in manifest names no platform package; the published one names every platform it can resolve", () => {
  // The five `@carrick-tools/cli-*` packages are written into the package when
  // it is packed (npm/platform/stamp-optional-dependencies.mjs, carrick#5116),
  // at the version being published. Checked in, a pin to a version that is not
  // on npm yet could not resolve, and the lockfile was red on every release
  // commit. test/published-manifest.test.ts packs the package and compares it
  // with what 0.3.229 shipped.
  assert.equal(pkg["optionalDependencies"], undefined);
  const expected = PLATFORMS.map(({ platform, arch }) => platformPackage(platform, arch)).sort();
  assert.deepEqual(PLATFORM_PACKAGES, expected);
  const stamped = JSON.parse(stamp(fs.readFileSync(path.join(packageRoot, "package.json"), "utf8")));
  assert.deepEqual(Object.keys(stamped["optionalDependencies"]), expected);
  for (const [name, range] of Object.entries(stamped["optionalDependencies"])) {
    assert.equal(range, pkg["version"], `${name} is pinned to ${range}, not ${pkg["version"]}: a release publishes them together`);
  }
});

test("the lockfile agrees with the manifest about the version", () => {
  // release-please bumps both, through `extra-files`. When it stops doing so
  // — a renamed field, a jsonpath that no longer matches — the release
  // publishes a package whose lockfile describes a different version.
  const lock = readJson(path.join(packageRoot, "package-lock.json"));
  assert.equal(lock["version"], pkg["version"], "package-lock.json version");
  assert.equal(lock["packages"][""]["version"], pkg["version"], "lock root package version");
  assert.equal(lock["packages"][""]["optionalDependencies"], undefined);
});

test("the version tracks the scanner's, because the Action installs it by that number", () => {
  const cargo = fs.readFileSync(path.join(repoRoot, "Cargo.toml"), "utf8");
  const version = /^version\s*=\s*"([^"]+)"/m.exec(cargo)?.[1];
  assert.equal(
    pkg["version"],
    version,
    "npm/carrick/package.json and Cargo.toml must carry the same version — release-please bumps both, and action.yml installs carrick@<the Cargo version>",
  );
});

test("the Claude Code plugin and its marketplace entry carry this package's version", () => {
  // Claude Code caches a marketplace install by version, and plugin.json's
  // version wins over the marketplace entry's. A manifest release-please stops
  // bumping leaves every install on the hooks it first installed.
  const plugin = readJson(path.join(repoRoot, "plugin", ".claude-plugin", "plugin.json"));
  assert.equal(plugin["version"], pkg["version"], "plugin/.claude-plugin/plugin.json version");
  const marketplace = readJson(path.join(repoRoot, ".claude-plugin", "marketplace.json"));
  // release-please addresses the entry as `$.plugins[0]`.
  const [entry] = marketplace["plugins"];
  assert.equal(entry["name"], plugin["name"], "the first marketplace entry is this plugin");
  assert.equal(entry["source"], "./plugin");
  assert.equal(entry["version"], pkg["version"], ".claude-plugin/marketplace.json plugins[0].version");
});

test("what ships: the entry point, the emit, the sidecar and the templates", () => {
  for (const entry of ["bin", "dist", "sidecar", "templates"]) {
    assert.ok((pkg["files"] as string[]).includes(entry), `files is missing ${entry}`);
  }
});

test("the entry point can be run as a command, because a hook may name it", () => {
  // `carrick init` writes this path into a settings file when `carrick` does
  // not resolve on PATH (#837), and a settings hook is a line a shell runs.
  const entry = path.join(packageRoot, "bin", "carrick.mjs");
  assert.match(fs.readFileSync(entry, "utf8"), /^#!\/usr\/bin\/env node\n/);
  assert.ok(fs.statSync(entry).mode & 0o111, "bin/carrick.mjs is not executable");
});

test("the entry point imports the emit, never the TypeScript", () => {
  // Node refuses to strip types for any file under node_modules, so a `.ts`
  // import here works in this checkout and throws on every installed copy.
  const entry = fs.readFileSync(path.join(packageRoot, "bin", "carrick.mjs"), "utf8");
  const imports = [...entry.matchAll(/import\("([^"]+)"\)/g)].map((match) => match[1]);
  const relative = imports.filter((specifier) => specifier?.startsWith("."));
  assert.ok(relative.length > 0, "the entry point imports nothing of its own");
  for (const specifier of relative) {
    assert.match(specifier ?? "", /^\.\.\/dist\//, `${specifier} is not in the published emit`);
  }
  const hookTable = /const HOOKS = \{([^}]+)\}/.exec(entry)?.[1] ?? "";
  assert.doesNotMatch(hookTable, /\.ts"/);
});

test("the old build path is gone: no templates command, no workflow file", () => {
  // Carrick's runners build the index, so the package neither prints a CI
  // workflow nor ships one.
  const entry = fs.readFileSync(path.join(packageRoot, "bin", "carrick.mjs"), "utf8");
  assert.doesNotMatch(entry, /templates workflow|case "templates"/);
  assert.equal(fs.existsSync(path.join(packageRoot, "templates", "carrick.yml")), false);
  assert.equal(pkg["exports"]["./templates"], undefined);
});

test("the host manifests name this CLI's commands, and travel with the package", () => {
  // `--plugin-dir` has to name a directory an npm install actually has, so the
  // manifests are copied in at prepack; the repo's copy is the source.
  assert.ok((pkg["files"] as string[]).includes("plugin"));
  const hooks = readJson(path.join(repoRoot, "plugin", "hooks", "hooks.json"));
  // One list: the plugin registers exactly what `carrick init` writes, event,
  // matcher, command and timeout (carrick#4084).
  assert.deepEqual(flattenHooks(hooks["hooks"]), flattenHooks(carrickHooks(PLUGIN_LAUNCHER_CALL)));
  const lsp = readJson(path.join(repoRoot, "plugin", ".lsp.json"));
  assert.equal(lsp["carrick"]["command"], "carrick");
  assert.deepEqual(lsp["carrick"]["args"], ["lsp", "--stdio", "--hooks-installed"]);
});

test("the node floor is the sidecar's floor", () => {
  assert.equal(pkg["engines"]["node"], ">=24");
  const sidecar = readJson(path.join(repoRoot, "src", "sidecar", "package.json"));
  assert.match(sidecar["engines"]["node"], /24/);
});

test("the sidecar's dependencies are declared here, since nothing installs inside it", () => {
  const sidecar = readJson(path.join(repoRoot, "src", "sidecar", "package.json"));
  for (const [name, version] of Object.entries(sidecar["dependencies"] ?? {})) {
    assert.ok(
      name in (pkg["dependencies"] ?? {}),
      `${name} is a sidecar dependency and is not declared by npm/carrick/package.json`,
    );
    // The same range: a looser one here would install a compiler or a pnpm the
    // engine was not built and tested with.
    assert.equal(pkg["dependencies"][name], version, `${name} is pinned differently from the sidecar's own package.json`);
  }
});

test("the engine needs only the native compiler and pnpm installed beside it, and no TypeScript 6 is installed", () => {
  // The engine ships as one bundle with the compiler layer as its `typescript`
  // (L9): ts-morph's wrappers are inside it, and TypeScript 6 is a build tool.
  // `pnpm` and the native compiler are run as processes, so they stay real
  // dependencies, in the sidecar's manifest and here.
  const sidecar = readJson(path.join(repoRoot, "src", "sidecar", "package.json"));
  assert.deepEqual(Object.keys(sidecar["dependencies"]).sort(), ["pnpm", "typescript-native"]);
  for (const name of ["typescript", "ts-morph", "@ts-morph/common"]) {
    assert.ok(!(name in pkg["dependencies"]), `${name} is installed with carrick`);
    assert.ok(!(name in sidecar["dependencies"]), `${name} is a runtime dependency of the engine`);
  }
  assert.equal(pkg["devDependencies"]["typescript"], sidecar["devDependencies"]["typescript"], "the CLI builds with the engine's TypeScript 6");
});

test("a platform package declares no command of its own", () => {
  for (const { platform, arch } of PLATFORMS) {
    const built = manifest({ platform, arch, version: pkg["version"] });
    assert.equal(built.name, platformPackage(platform, arch));
    assert.ok(!("bin" in built), `${built.name} declares bin, which would race carrick for the name`);
    assert.deepEqual(built.os, [platform]);
    assert.deepEqual(built.cpu, [arch]);
  }
});

test("no lifecycle script runs on install, so --ignore-scripts changes nothing", () => {
  const scripts = (pkg["scripts"] ?? {}) as Record<string, string>;
  for (const name of ["preinstall", "install", "postinstall"]) {
    assert.ok(!(name in scripts), `${name} would not run under --ignore-scripts`);
  }
});

test("the platform builder writes a package when run as a command", async () => {
  // Imported, `build()` is covered by the manifest test above. Run as a
  // command it goes through the entry guard, and a guard that is false writes
  // nothing and still exits 0 — which is how a release leg passed this step
  // with no package to show for it.
  const { execFileSync } = await import("node:child_process");
  const os = await import("node:os");
  const root = fs.mkdtempSync(path.join(os.tmpdir(), "carrick-platform-"));
  const binary = path.join(root, "carrick");
  fs.writeFileSync(binary, "#!/bin/sh\n");
  execFileSync(
    process.execPath,
    [
      path.join(repoRoot, "npm", "platform", "build.mjs"),
      "--platform", "linux",
      "--arch", "x64",
      "--version", "9.9.9",
      "--binary", binary,
      "--out", path.join(root, "out"),
    ],
    { encoding: "utf8" },
  );
  const built = path.join(root, "out", "linux-x64");
  assert.ok(fs.existsSync(path.join(built, "package.json")), "no package.json was written");
  assert.ok(fs.existsSync(path.join(built, "bin", "carrick")), "no binary was written");
  assert.equal(readJson(path.join(built, "package.json"))["version"], "9.9.9");
});

test("the tarball carries the dependency-install script, executable (carrick#2211)", () => {
  // A machine that installs this package needs scripts/install-scanned-deps.sh
  // at the binary's version. `prepack` copies it in, so a pack that skips
  // scripts (the only one that works without a built sidecar) runs the copy
  // by hand, then asks npm what it would put in the tarball.
  const bundle = spawnSync(process.execPath, ["scripts/bundle-install-script.mjs"], {
    cwd: packageRoot,
    encoding: "utf8",
  });
  assert.equal(bundle.status, 0, bundle.stderr);
  const packed = spawnSync("npm", ["pack", "--dry-run", "--json", "--ignore-scripts"], {
    cwd: packageRoot,
    encoding: "utf8",
  });
  assert.equal(packed.status, 0, packed.stderr);
  const files: { path: string; mode: number }[] = JSON.parse(packed.stdout)[0].files;
  const script = files.find((file) => file.path === "scripts/install-scanned-deps.sh");
  assert.ok(script, "scripts/install-scanned-deps.sh is not in the tarball");
  assert.ok(script.mode & 0o111, "scripts/install-scanned-deps.sh is not executable");
  assert.ok(
    !files.some((file) => file.path.startsWith("scripts/") && file.path !== script.path),
    "the other scripts here are build tooling and do not ship",
  );
});

test("a customer platform package holds the scanner and no tsrs addon (carrick#5701)", () => {
  // Nothing on a customer's machine loads the addon, and it is 17 MB. An addon
  // beside the binary it was built with, or named to the builder, stays out.
  const dir = fs.mkdtempSync(path.join(fs.realpathSync(process.env["TMPDIR"] ?? "/tmp"), "platform-"));
  try {
    const binary = path.join(dir, "carrick");
    const addon = path.join(dir, "carrick-tsrs.node");
    fs.writeFileSync(binary, "binary");
    fs.writeFileSync(addon, "addon");
    for (const { platform, arch } of PLATFORMS) {
      const options = { platform, arch, version: "0.0.0", binary, addon, out: path.join(dir, "out") };
      assert.deepEqual(fs.readdirSync(path.join(build(options), "bin")), [binaryName(platform)], `${platform}-${arch}`);
    }
  } finally {
    fs.rmSync(dir, { recursive: true, force: true });
  }
});

test("no workflow builds or ships the tsrs addon (L9)", () => {
  for (const workflow of ["release.yml", "build.yml", "release-build.yml"]) {
    const body = fs.readFileSync(path.join(repoRoot, ".github", "workflows", workflow), "utf8");
    assert.ok(!/addon|carrick-tsrs/i.test(body), `${workflow} names the addon`);
  }
});
