#!/usr/bin/env node
// Name the five platform packages in the `carrick` package, at the moment it is
// packed or published and not before (carrick#5116).
//
// The checked-in `npm/carrick/package.json` and its lockfile name no
// `@carrick-tools/cli-*` package. They pin the package's own version, which
// release-please bumps in a commit made before that version is on npm, so no
// committed lockfile could ever resolve them: `npm lockfile` went red on every
// release commit, and a refresh PR opened per release to chase it. Only the
// published package needs the names, so this step writes them into the file
// that is about to be packed. The list is `PLATFORMS` in
// `npm/carrick/src/native.ts`, the one the binary lookup already uses.
//
// Usage:
//   node npm/platform/stamp-optional-dependencies.mjs npm/carrick/package.json \
//     [--expect-version 0.3.230] [--registry https://registry.npmjs.org]
//
// `--expect-version` refuses a manifest at another version. `--registry` is the
// publish job's mode: it refuses when any of the five is not on that registry
// at the version, because `carrick` published without one resolves no binary on
// that platform. The pack jobs run without it, since the version of a release
// branch is not published yet.

import fs from "node:fs";
import { pathToFileURL } from "node:url";
import { PLATFORMS, platformPackage } from "../carrick/src/native.ts";

/** The five package names, in the order npm stores them (sorted). */
export const PLATFORM_PACKAGES = PLATFORMS.map(({ platform, arch }) => platformPackage(platform, arch)).sort();

/**
 * The manifest text with `optionalDependencies` added: the five packages at the
 * manifest's own version, keys sorted, placed straight after `dependencies`.
 * Throws when the manifest already names one of them, so the checked-in file
 * cannot drift back into carrying them.
 */
export function stamp(text, { expectVersion } = {}) {
  const manifest = JSON.parse(text);
  const version = manifest.version;
  if (typeof version !== "string" || !version) throw new Error("the manifest has no version");
  if (expectVersion !== undefined && expectVersion !== version) {
    throw new Error(`the manifest is at ${version}, not ${expectVersion}`);
  }
  const present = Object.keys(manifest.optionalDependencies ?? {}).filter((name) => PLATFORM_PACKAGES.includes(name));
  if (present.length > 0) {
    throw new Error(`the manifest already names ${present.join(", ")}; they are written when the package is packed, never checked in`);
  }
  const optional = { ...(manifest.optionalDependencies ?? {}) };
  for (const name of PLATFORM_PACKAGES) optional[name] = version;
  const sorted = Object.fromEntries(Object.entries(optional).sort(([a], [b]) => (a < b ? -1 : a > b ? 1 : 0)));
  const out = {};
  for (const [key, value] of Object.entries(manifest)) {
    if (key === "optionalDependencies") continue;
    out[key] = value;
    if (key === "dependencies") out.optionalDependencies = sorted;
  }
  if (!("optionalDependencies" in out)) out.optionalDependencies = sorted;
  return `${JSON.stringify(out, null, 2)}\n`;
}

/** The platform packages the registry does not serve at `version`. */
export async function missingFromRegistry(registry, version) {
  const missing = [];
  for (const name of PLATFORM_PACKAGES) {
    const response = await fetch(`${registry.replace(/\/$/, "")}/${name.replace("/", "%2F")}/${version}`);
    if (response.status !== 200) missing.push(`${name}@${version} (HTTP ${response.status})`);
  }
  return missing;
}

async function main(argv) {
  const [file, ...rest] = argv;
  const flags = {};
  for (let index = 0; index < rest.length; index += 2) {
    if (!rest[index]?.startsWith("--") || rest[index + 1] === undefined) throw new Error(`expected --name value pairs, found ${rest.slice(index).join(" ")}`);
    flags[rest[index].slice(2)] = rest[index + 1];
  }
  if (!file) throw new Error("usage: stamp-optional-dependencies.mjs <package.json> [--expect-version V] [--registry URL]");
  const text = fs.readFileSync(file, "utf8");
  const stamped = stamp(text, { expectVersion: flags["expect-version"] });
  if (flags["registry"]) {
    const missing = await missingFromRegistry(flags["registry"], JSON.parse(text).version);
    if (missing.length > 0) {
      throw new Error(`not on the registry, so carrick would publish naming a package nobody can install: ${missing.join(", ")}`);
    }
  }
  fs.writeFileSync(file, stamped);
  console.log(`named ${PLATFORM_PACKAGES.length} platform packages in ${file} at ${JSON.parse(text).version}`);
}

if (import.meta.url === pathToFileURL(process.argv[1] ?? "").href) {
  main(process.argv.slice(2)).catch((error) => {
    console.error(`::error::${error.message}`);
    process.exit(1);
  });
}
