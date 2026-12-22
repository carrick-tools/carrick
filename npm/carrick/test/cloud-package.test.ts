// The package Carrick's cloud runner installs (npm/cloud/build.mjs,
// carrick#5701), beside the customer package it shares a commit with.
// npm/cloud/prove.sh installs a real one and scans with it.

import assert from "node:assert/strict";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";
import { CLOUD_PACKAGE, build, manifest } from "../../cloud/build.mjs";
import { copySidecar } from "../scripts/copy-sidecar.mjs";

const repoRoot = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..", "..", "..");
const readJson = (...parts: string[]): Record<string, any> =>
  JSON.parse(fs.readFileSync(path.join(repoRoot, ...parts), "utf8"));
const customer = readJson("npm", "carrick", "package.json");
const sha = "0123456789abcdef0123456789abcdef01234567";

/**
 * A sidecar root with a built engine bundle in `dist/engine`, as `npm run build`
 * leaves it: its manifest names what the engine needs installed beside it, and
 * `imports` is a package a bundle file imports by name (none, in a real one).
 */
function scratch(t: { after(fn: () => void): void }, imports?: string) {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), "carrick-cloud-"));
  t.after(() => fs.rmSync(root, { recursive: true, force: true }));
  const binary = path.join(root, "built");
  fs.writeFileSync(binary, "binary", { mode: 0o644 });
  const sidecar = path.join(root, "engine");
  fs.mkdirSync(sidecar, { recursive: true });
  fs.copyFileSync(path.join(repoRoot, "src", "sidecar", "package.json"), path.join(sidecar, "package.json"));
  const engine = path.join(sidecar, "dist", "engine");
  fs.mkdirSync(path.join(engine, "dist", "src"), { recursive: true });
  fs.mkdirSync(path.join(engine, "lib"), { recursive: true });
  fs.writeFileSync(path.join(engine, "dist", "src", "index.js"), imports ? `import { z } from "${imports}";\n` : "export {};\n");
  fs.writeFileSync(path.join(engine, "dist", "src", "tsq-main.js"), "export {};\n");
  fs.writeFileSync(path.join(engine, "lib", "package.json"), JSON.stringify({ name: "carrick-library", version: "6.0.2" }));
  fs.writeFileSync(path.join(engine, "lib", "lib.d.ts"), "");
  return { binary, sidecar, sha, out: path.join(root, "out") };
}

test("both packages of a release carry one version, cache pair and input rule", () => {
  const cloud = manifest({ sha });
  for (const field of ["version", "carrickCache", "carrickInputs", "engines", "license"] as const) {
    assert.deepEqual(cloud[field], customer[field], field);
  }
  assert.equal(cloud.gitHead, sha, "npm states no gitHead for a tarball, and the cloud's pin checks it");
  assert.throws(() => manifest({ sha: "abc1234" }), /full commit id/);
});

test("its dependencies are the compiler engine's, at the customer package's versions, but for the judge's compiler", () => {
  const engine = readJson("src", "sidecar", "package.json");
  const cloud = manifest({ sha });
  const tsrs = engine["devDependencies"]["tsrs"];
  assert.match(tsrs, /^\d+\.\d+\.\d+$/, "the one home of the tsrs version is an exact version");
  assert.deepEqual(
    Object.keys(cloud.dependencies).sort(),
    [...Object.keys(engine["dependencies"]), "@tsrs/linux-arm64-gnu"].sort(),
  );
  assert.deepEqual(Object.keys(engine["dependencies"]).sort(), ["pnpm", "typescript-native"], "the bundle needs only the compiler and pnpm installed beside it");
  for (const [name, version] of Object.entries(cloud.dependencies)) {
    if (name === "typescript-native" || name === "@tsrs/linux-arm64-gnu") continue;
    assert.equal(version, customer["dependencies"][name], name);
  }
});

test("the judge's compiler is tsrs: the alias, and its platform package as a plain dependency", () => {
  const tsrs = readJson("src", "sidecar", "package.json")["devDependencies"]["tsrs"];
  const cloud = manifest({ sha });
  assert.equal(cloud.dependencies["typescript-native"], `npm:tsrs@${tsrs}`);
  assert.equal(cloud.dependencies["@tsrs/linux-arm64-gnu"], tsrs, "the runner installs without optional dependencies");
  assert.ok(!("optionalDependencies" in cloud));
  for (const name of ["typescript", "ts-morph", "@ts-morph/common"]) assert.ok(!(name in cloud.dependencies), `${name}: no TypeScript 6 ships`);
  assert.ok(!Object.keys(cloud.dependencies).some((n) => n.startsWith("@typescript/")), "no TypeScript 7 platform package");
});

test("the customer package keeps TypeScript 7 and names no tsrs, and installs no TypeScript 6", () => {
  assert.match(customer["dependencies"]["typescript-native"], /^npm:typescript@7\./);
  for (const name of ["typescript", "ts-morph", "@ts-morph/common"]) {
    assert.ok(!(name in customer["dependencies"]), `${name} is not installed with the package`);
  }
  const everything = JSON.stringify([customer["dependencies"], customer["optionalDependencies"] ?? {}, customer["devDependencies"] ?? {}]);
  assert.ok(!/tsrs/.test(everything), "no tsrs in the customer manifest");
});

test("it is for linux-arm64 alone, and no customer package names it", () => {
  const cloud = manifest({ sha });
  assert.deepEqual([cloud.os, cloud.cpu], [["linux"], ["arm64"]]);
  for (const field of ["dependencies", "optionalDependencies"]) assert.ok(!(CLOUD_PACKAGE in (customer[field] ?? {})), field);
});

test("the engine sits where the scanner looks from its own path, and the binary alone beside the scanner", (t) => {
  const out = build(scratch(t));
  const bin = path.join(out, manifest({ sha }).bin.carrick);
  assert.ok(fs.statSync(bin).mode & 0o111, "an uploaded binary arrives without its executable bit");
  assert.deepEqual(fs.readdirSync(path.dirname(bin)), ["carrick"], "no addon: the bridge is gone (L9)");
  for (const file of ["dist/src/index.js", "dist/src/tsq-main.js", "lib/package.json", "lib/lib.d.ts"]) {
    assert.ok(fs.existsSync(path.join(path.dirname(bin), "..", "sidecar", file)), file);
  }
  assert.ok(fs.statSync(path.join(out, "scripts", "install-scanned-deps.sh")).mode & 0o111);
  const shipped = JSON.parse(fs.readFileSync(path.join(out, "package.json"), "utf8"));
  const left = fs.readdirSync(out).filter((name) => name !== "package.json" && !shipped.files.includes(name));
  assert.deepEqual(left, [], "every folder built is in `files`");
});

// carrick#3245: the scanner stamps a rows file with the compiler its package walks with,
// read from this file before any walk. Every package that carries the engine writes it:
// the layer, over the native compiler that package installs, reading the engine's library.
test("both packages that carry the engine name the compiler their rows walk with", (t) => {
  const named = (sidecar: string) => JSON.parse(fs.readFileSync(path.join(sidecar, "walk-compiler.json"), "utf8"));
  const out = build(scratch(t));
  assert.deepEqual(named(path.join(out, "sidecar")), { engine: "layer", lang: "7.1", lib: "6.0.2" }, "the cloud package (tsrs 7.1)");
  const options = scratch(t);
  const target = path.join(path.dirname(options.out), "customer-sidecar");
  copySidecar({ source: options.sidecar, target, dependencies: customer["dependencies"], declaredIn: "npm/carrick/package.json" });
  const lang = /@(\d+\.\d+)\.\d+$/.exec(customer["dependencies"]["typescript-native"])![1];
  assert.deepEqual(named(target), { engine: "layer", lang, lib: "6.0.2" }, "the customer package");
  // A package that cannot say which native compiler it installs writes no file, and stops the build.
  assert.throws(
    () => copySidecar({ source: options.sidecar, target, dependencies: { pnpm: "1.0.0", "typescript-native": "^7.1.2" }, declaredIn: "x" }),
    /not npm:typescript@x\.y\.z/,
  );
});

test("a package that does not install the native compiler or pnpm cannot carry the engine", (t) => {
  const options = scratch(t);
  const target = path.join(path.dirname(options.out), "customer-sidecar");
  for (const left of ["typescript-native", "pnpm"]) {
    const dependencies = { ...customer["dependencies"] };
    delete dependencies[left];
    assert.throws(() => copySidecar({ source: options.sidecar, target, dependencies, declaredIn: "x" }), new RegExp(`needs ${left}`));
  }
});

test("a missing binary, an unbuilt engine or an undeclared import stops the build", (t) => {
  const options = scratch(t);
  assert.throws(() => build({ ...options, binary: `${options.binary}.absent` }), /no binary at/);
  assert.throws(() => build(scratch(t, "left-pad")), /needs left-pad/);
  fs.rmSync(path.join(options.sidecar, "dist", "engine", "dist", "src", "tsq-main.js"));
  assert.throws(() => build(options), /engine is not built: .*tsq-main\.js/);
});
