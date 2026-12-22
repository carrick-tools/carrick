#!/usr/bin/env node
/**
 * The engine's own library files (`lib.*.d.ts`), laid into its `lib/`.
 *
 *   node scripts/lay-library.mjs [<sidecar root>]   (`npm run build` runs it)
 *
 * A row names a library declaration by its line, the library check returns
 * that line, and the library store keys its answers by the version of the
 * files. The three move to the native compiler's own files together, in one
 * release; until then every compiler the engine runs reads TypeScript 6's.
 * The compiler layer (src/ts7) gives the compiler these files under the names
 * it looks for beside its executable (`ts7/session.ts`), so no package lays or
 * copies a compiler. `lib/package.json` names the files' version, which the
 * layer states as `ts.version`.
 *
 * It also holds the one writer of `walk-compiler.json`, the identity file every
 * package build puts at its sidecar root (carrick#3245).
 */
import { constants, copyFileSync, mkdirSync, readFileSync, readdirSync, rmSync, writeFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

/** The file at a sidecar's root that names the compiler its rows walk with. */
export const WALK_COMPILER_FILE = "walk-compiler.json";

/** The engine's library folder, beside its `dist/`. */
export const LIBRARY_FOLDER = "lib";

const majorMinor = (version) => version.split(".").slice(0, 2).join(".");

/**
 * Write `walk-compiler.json` into the sidecar root `root`: what decides a rows
 * walk's answer beyond the walk's own code. The scanner reads it before any
 * walk, because a service it reuses is never walked, and the walk's reply
 * states the same three values from the live process (`walked_with`); where
 * they differ the scanner records nothing for that walk.
 *
 * - `engine`: `typescript-6`, or `layer` (src/ts7).
 * - `lang`: the answering compiler's major.minor (`6.0`; `7.1` for TypeScript
 *   7.1.x and tsrs 7.1.x alike).
 * - `lib`: the version of the library files it reads (`6.0.2` on both engines).
 */
export function writeWalkCompiler(root, { engine, lang, lib }) {
  for (const [name, value] of Object.entries({ engine, lang, lib })) {
    // The stamp is one line of printable ASCII with spaces between its words.
    if (!/^[\x21-\x7e]+$/.test(value ?? "")) throw new Error(`walk-compiler: ${name} ${JSON.stringify(value)} is not one printable word`);
  }
  mkdirSync(root, { recursive: true });
  writeFileSync(join(root, WALK_COMPILER_FILE), `${JSON.stringify({ engine, lang, lib })}\n`);
}

/** The identity of a package that walks on TypeScript 6 at `version`, the one its `dependencies` pin. */
export function typescriptSix(version) {
  if (!/^6\.\d+\.\d+$/.test(version ?? "")) throw new Error(`walk-compiler: typescript is ${JSON.stringify(version)}, not an exact 6.x.y`);
  return { engine: "typescript-6", lang: majorMinor(version), lib: version };
}

const versionIn = (folder) => JSON.parse(readFileSync(join(folder, "package.json"), "utf8")).version;
const isLibrary = (name) => /^lib(\..+)?\.d\.ts$/.test(name);

const built = join(dirname(fileURLToPath(import.meta.url)), "..", "dist", "src", "native-compiler.js");

/**
 * Lay the library files into the library folder `to`, from a `node_modules`
 * `from`: TypeScript 6's (its `typescript` package), and, for a name only the
 * native compiler (`typescript-native`) has, the compiler's own file. The
 * native compiler puts some of TypeScript 6's names in other files
 * (`esnext.array` is `lib.es2026.array.d.ts` to it, `esnext.iterator` is
 * `lib.esnext.iterator.d.ts`), so with TypeScript 6's files alone a program
 * of `esnext` would lose them. `package.json` names TypeScript 6's version.
 * Whatever was in `to` goes. Returns the identity the rows walk on the layer
 * has (`writeWalkCompiler`). Needs the engine built (`dist/src`).
 */
export async function layLibrary(from, to) {
  const { nativeCompiler } = await import(pathToFileURL(built).href);
  const installed = nativeCompiler(dirname(from));
  if (!installed) throw new Error(`lay-library: no native compiler is installed in ${from}`);
  const six = join(from, "typescript", "lib");
  const own = readdirSync(six).filter(isLibrary);
  const native = dirname(installed.executable);
  rmSync(to, { recursive: true, force: true });
  mkdirSync(to, { recursive: true });
  const copy = (folder, name) => copyFileSync(join(folder, name), join(to, name), constants.COPYFILE_FICLONE);
  for (const name of readdirSync(native).filter((n) => isLibrary(n) && !own.includes(n))) copy(native, name);
  for (const name of own) copy(six, name);
  const lib = versionIn(join(from, "typescript"));
  writeFileSync(join(to, "package.json"), `${JSON.stringify({ name: "carrick-library", version: lib })}\n`);
  return { engine: "layer", lang: majorMinor(installed.version), lib };
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const root = resolve(process.argv[2] ?? join(dirname(fileURLToPath(import.meta.url)), ".."));
  await layLibrary(join(root, "node_modules"), join(root, LIBRARY_FOLDER));
}
