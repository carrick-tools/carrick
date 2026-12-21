// Copy the built compiler engine into a package that carries it. Two packages
// do: `carrick` (bundle-sidecar.mjs) and the cloud package (npm/cloud/build.mjs).

import fs from "node:fs";
import path from "node:path";
import { typescriptSix, writeWalkCompiler } from "../../../src/sidecar/scripts/lay-compiler.mjs";

const ENTRY = path.join("dist", "src", "index.js");

// What the built sidecar actually imports, which is the only list that
// matters. Its own package.json is not it: `typescript` once sat in the
// sidecar's devDependencies and was imported at run time, and the release
// tarball only ever worked because the `npm ci` it ran installed dev
// dependencies too. Nothing installs inside sidecar/ here, so an undeclared
// import is a crash on a user's machine with no types and no explanation.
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
 * Throws when the engine is not built, or imports a package `dependencies`
 * does not declare.
 *
 * @param {{ source: string, target: string, dependencies?: Record<string, string>, declaredIn: string }} options
 *   `declaredIn` names the manifest `dependencies` came from, for the message.
 */
export function copySidecar({ source, target, dependencies = {}, declaredIn }) {
  if (!fs.existsSync(path.join(source, ENTRY))) {
    throw new Error(
      `The type sidecar is not built: ${path.join(source, ENTRY)} does not exist.\n` +
        `Build it first:\n\n    cd src/sidecar && npm ci && npm run build\n`,
    );
  }
  // The sidecar's own package.json carries its dependencies and its dev
  // toolchain. Neither belongs in the copy: the dependencies are declared by
  // the package that holds it, and an install must never run in here.
  // `type: module` is the one thing the copy needs, because dist/ is ESM.
  fs.rmSync(target, { recursive: true, force: true });
  fs.mkdirSync(target, { recursive: true });
  // dist/src only: the sidecar's emit also holds its own test build, which is
  // megabytes of fixtures nobody installs it for.
  fs.cpSync(path.join(source, "dist", "src"), path.join(target, "dist", "src"), { recursive: true });
  fs.writeFileSync(
    path.join(target, "package.json"),
    `${JSON.stringify(
      {
        name: "@carrick/type-sidecar-bundled",
        private: true,
        type: "module",
        main: "dist/src/index.js",
      },
      null,
      2,
    )}\n`,
  );
  // The compiler the rows walk with, named once for the scanner (carrick#3245):
  // both packages that carry the engine walk on the TypeScript 6 they declare.
  writeWalkCompiler(target, typescriptSix(dependencies.typescript));
  const missing = [...importedPackages(path.join(target, "dist", "src"))].filter(
    (name) => !(name in dependencies),
  );
  if (missing.length > 0) {
    throw new Error(
      `The built sidecar imports ${missing.sort().join(", ")}, which ${declaredIn} does not declare as a dependency. ` +
        `Add them: nothing installs inside sidecar/, so an undeclared import is missing at run time.`,
    );
  }
}
