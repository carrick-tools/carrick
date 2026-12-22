// Copy the built compiler engine into a package that carries it. Two packages
// do: `carrick` (bundle-sidecar.mjs) and the cloud package (npm/cloud/build.mjs).
//
// What is copied is the engine bundle (`src/sidecar/dist/engine`, which
// `npm run build` makes with `lister/ts7-bundle.mjs`): two entries and their
// shared chunk in `dist/src`, the library files in `lib/`, its stamp and its
// licences. It holds no TypeScript 6: the compiler layer (src/ts7) stands in for
// `typescript`, and the native compiler is the one the carrying package
// installs as `typescript-native`.

import fs from "node:fs";
import path from "node:path";
import { writeWalkCompiler } from "../../../src/sidecar/scripts/lay-library.mjs";

/** The bundle's folder below the sidecar root (`lister/ts7-bundle.mjs` ENGINE_FOLDER). */
const ENGINE = path.join("dist", "engine");

/** What a package must hold for the scanner to start the engine and `carrick __tsq`. */
const REQUIRED = [
  path.join("dist", "src", "index.js"),
  path.join("dist", "src", "tsq-main.js"),
  path.join("lib", "package.json"),
];

// Every package a file of the bundle imports by name. The bundle carries its
// code, so a real one names none; a name here is a package nothing installs
// inside sidecar/, which is a crash on a user's machine unless the carrier
// declares it.
function importedPackages(dir) {
  const names = new Set();
  for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
    const target = path.join(dir, entry.name);
    if (entry.isDirectory()) {
      for (const name of importedPackages(target)) names.add(name);
      continue;
    }
    if (!entry.name.endsWith(".js")) continue;
    const body = fs.readFileSync(target, "utf8");
    for (const match of body.matchAll(/^\s*(?:import|export)[^;\n]*?from\s*["']([^"'$]+)["']/gm)) {
      const specifier = match[1];
      if (specifier.startsWith(".") || specifier.startsWith("node:")) continue;
      const parts = specifier.split("/");
      names.add(specifier.startsWith("@") ? `${parts[0]}/${parts[1]}` : parts[0]);
    }
  }
  return names;
}

/**
 * The major.minor of the native compiler a package installs as
 * `typescript-native` (`npm:typescript@7.1.2`, `npm:tsrs@7.1.0`): the `lang`
 * of the walk identity. A range could install a compiler the file does not
 * name, so it stops the build.
 */
function nativeLang(spec) {
  const match = /^npm:(?:typescript|tsrs)@(\d+\.\d+)\.\d+$/.exec(spec ?? "");
  if (!match) throw new Error(`typescript-native is ${JSON.stringify(spec)}, not npm:typescript@x.y.z or npm:tsrs@x.y.z`);
  return match[1];
}

/**
 * Throws when the engine bundle is not built, or when the carrying package
 * does not declare a package the engine needs installed beside it: those the
 * engine's own manifest lists in `dependencies` (the native compiler, and
 * pnpm, which the judge runs), and any the bundle imports by name.
 *
 * @param {{ source: string, target: string, dependencies?: Record<string, string>, declaredIn: string }} options
 *   `source` is the sidecar root (`src/sidecar`); `declaredIn` names the
 *   manifest `dependencies` came from, for the message.
 */
export function copySidecar({ source, target, dependencies = {}, declaredIn }) {
  const engine = path.join(source, ENGINE);
  const unbuilt = REQUIRED.map((file) => path.join(engine, file)).filter((file) => !fs.existsSync(file));
  if (unbuilt.length > 0) {
    throw new Error(
      `The compiler engine is not built: ${unbuilt.join(", ")} does not exist.\n` +
        `Build it first:\n\n    cd src/sidecar && npm ci && npm run build\n`,
    );
  }
  const needs = JSON.parse(fs.readFileSync(path.join(source, "package.json"), "utf8")).dependencies ?? {};
  const missing = [...new Set([...Object.keys(needs), ...importedPackages(path.join(engine, "dist", "src"))])].filter(
    (name) => !(name in dependencies),
  );
  if (missing.length > 0) {
    throw new Error(
      `The compiler engine needs ${missing.sort().join(", ")}, which ${declaredIn} does not declare as a dependency. ` +
        `Add them: nothing installs inside sidecar/, so an undeclared package is missing at run time.`,
    );
  }
  const lang = nativeLang(dependencies["typescript-native"]);
  fs.rmSync(target, { recursive: true, force: true });
  fs.cpSync(engine, target, { recursive: true });
  // The compiler the rows walk with, named once for the scanner (carrick#3245):
  // the layer, over the native compiler this package installs, reading the
  // engine's own library files.
  const lib = JSON.parse(fs.readFileSync(path.join(target, "lib", "package.json"), "utf8")).version;
  writeWalkCompiler(target, { engine: "layer", lang, lib });
}
