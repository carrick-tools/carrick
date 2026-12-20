// The package customers install names the five platform packages, and the
// checked-in manifest does not (carrick#5116).
//
// release-please bumps the package's own version in a commit made before that
// version is on npm, so a checked-in pin to `@carrick-tools/cli-*@<next>` could
// never resolve and the lockfile was red on every release commit. The names are
// now written into the file that is packed, by
// npm/platform/stamp-optional-dependencies.mjs. What can only go wrong at the
// next release is the published manifest drifting from what 0.3.229 shipped, so
// this packs the package and compares it with that release's own package.json
// (the fixture, taken from the published tarball). It runs in ci.yml on every
// pull request as well as in the package's own tests.

import assert from "node:assert/strict";
import { execFileSync, spawn } from "node:child_process";
import fs from "node:fs";
import http from "node:http";
import os from "node:os";
import path from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";
import { PLATFORMS, platformPackage } from "../src/native.ts";
import { PLATFORM_PACKAGES, stamp } from "../../platform/stamp-optional-dependencies.mjs";

const packageRoot = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const script = path.resolve(packageRoot, "..", "platform", "stamp-optional-dependencies.mjs");
const checkedIn = fs.readFileSync(path.join(packageRoot, "package.json"), "utf8");
const published = fs.readFileSync(path.join(packageRoot, "test", "published", "published-0.3.229.package.json"), "utf8");
const PUBLISHED_VERSION = "0.3.229";
const version: string = JSON.parse(checkedIn).version;

/** The `"optionalDependencies": { ... },` lines of a manifest, as written. */
function block(text: string): string {
  const found = /^  "optionalDependencies": \{\n(?:    .*\n)+?  \},\n/m.exec(text);
  assert.ok(found, "no optionalDependencies block");
  return found[0];
}

function scratch(t: { after(fn: () => void): void }): string {
  const dir = fs.mkdtempSync(path.join(fs.realpathSync(os.tmpdir()), "carrick-stamp-"));
  t.after(() => fs.rmSync(dir, { recursive: true, force: true }));
  return dir;
}

/** `npm pack` of a copy of the package with the step applied; its package.json as packed. */
function packed(dir: string, args: string[] = []): string {
  fs.copyFileSync(path.join(packageRoot, "package.json"), path.join(dir, "package.json"));
  execFileSync(process.execPath, [script, path.join(dir, "package.json"), ...args], { encoding: "utf8" });
  const out = path.join(dir, "out");
  fs.mkdirSync(out);
  execFileSync("npm", ["pack", "--ignore-scripts", "--pack-destination", out], { cwd: dir, encoding: "utf8", stdio: ["ignore", "pipe", "pipe"] });
  const [tarball] = fs.readdirSync(out);
  return execFileSync("tar", ["-xzOf", path.join(out, tarball as string), "package/package.json"], { encoding: "utf8" });
}

test("the checked-in manifest and lockfile name no platform package", () => {
  const manifest = JSON.parse(checkedIn);
  assert.equal(manifest.optionalDependencies, undefined);
  const lock = fs.readFileSync(path.join(packageRoot, "package-lock.json"), "utf8");
  assert.doesNotMatch(lock, /@carrick-tools\/cli-/);
});

test("the published manifest names the packages of the one platform list, at its own version", () => {
  assert.deepEqual(
    PLATFORM_PACKAGES,
    PLATFORMS.map(({ platform, arch }) => platformPackage(platform, arch)).sort(),
  );
  assert.deepEqual(Object.keys(JSON.parse(published).optionalDependencies), PLATFORM_PACKAGES, "0.3.229 named these five, in this order");
});

test("a packed package carries 0.3.229's optionalDependencies, byte for byte apart from the version", (t) => {
  const manifest = packed(scratch(t));
  const expected = block(published).replaceAll(PUBLISHED_VERSION, version);
  assert.equal(block(manifest), expected);
  // Same place in the file: straight after `dependencies`, as it was published.
  const keys = (text: string) => Object.keys(JSON.parse(text));
  assert.equal(keys(manifest).indexOf("optionalDependencies"), keys(manifest).indexOf("dependencies") + 1);
  assert.equal(
    keys(manifest).indexOf("optionalDependencies") - keys(manifest).indexOf("dependencies"),
    keys(published).indexOf("optionalDependencies") - keys(published).indexOf("dependencies"),
  );
});

test("everything else in the packed manifest is the checked-in file, untouched", (t) => {
  const manifest = packed(scratch(t));
  assert.equal(manifest.replace(block(manifest), ""), checkedIn);
});

test("a manifest that already names a platform package is refused, not overwritten", () => {
  const withPin = JSON.stringify({ ...JSON.parse(checkedIn), optionalDependencies: { [PLATFORM_PACKAGES[0] as string]: version } });
  assert.throws(() => stamp(withPin), /already names/);
  assert.throws(() => stamp(checkedIn, { expectVersion: "0.0.1" }), /not 0\.0\.1/);
});

/** A registry that serves every platform package at `version` except those in `missing`. */
async function registry(version: string, missing: string[]): Promise<{ url: string; close(): void }> {
  const server = http.createServer((request, response) => {
    const served = PLATFORM_PACKAGES.some(
      (name) => request.url === `/${name.replace("/", "%2F")}/${version}` && !missing.includes(name),
    );
    response.statusCode = served ? 200 : 404;
    response.end("{}");
  });
  await new Promise<void>((resolve) => server.listen(0, "127.0.0.1", resolve));
  const { port } = server.address() as { port: number };
  return { url: `http://127.0.0.1:${port}`, close: () => server.close() };
}

// Async, because the registry above lives in this process.
function run(file: string, args: string[]) {
  return new Promise<{ status: number | null; stderr: string }>((resolve) => {
    const proc = spawn(process.execPath, [script, file, ...args]);
    let stderr = "";
    proc.stderr.on("data", (chunk) => (stderr += chunk));
    proc.on("close", (status) => resolve({ status, stderr }));
  });
}

test("publishing is refused when one of the five is not on the registry, and the file is left alone", async (t) => {
  const dir = scratch(t);
  const file = path.join(dir, "package.json");
  fs.writeFileSync(file, checkedIn);
  const missing = "@carrick-tools/cli-win32-x64";
  const empty = await registry(version, [missing]);
  t.after(() => empty.close());
  const refused = await run(file, ["--expect-version", version, "--registry", empty.url]);
  assert.equal(refused.status, 1);
  assert.match(refused.stderr, /cli-win32-x64@/);
  assert.equal(fs.readFileSync(file, "utf8"), checkedIn);

  const full = await registry(version, []);
  t.after(() => full.close());
  const accepted = await run(file, ["--expect-version", version, "--registry", full.url]);
  assert.equal(accepted.status, 0, accepted.stderr);
  assert.equal(block(fs.readFileSync(file, "utf8")), block(published).replaceAll(PUBLISHED_VERSION, version));
});
