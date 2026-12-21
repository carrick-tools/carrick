/**
 * The native compiler with TypeScript 6's library files (`lib.*.d.ts`) beside
 * its executable, laid into a `node_modules`.
 *
 * A row names a library declaration by its line, the library check returns
 * that line, and the library store keys its answers by the version of the
 * files. The three move to the native compiler's own files together, in one
 * release; until then every engine reads one set. The compiler reads the files
 * beside its executable, which is therefore copied, not linked.
 * `lib/package.json` names the version of the files, which the compiler layer
 * (src/ts7) states as `ts.version`.
 *
 * It also holds the one writer of `walk-compiler.json`, the identity file every
 * package build puts at its sidecar root (carrick#3245).
 */
import { constants, copyFileSync, mkdirSync, readFileSync, readdirSync, symlinkSync, writeFileSync } from "node:fs";
import { basename, dirname, join } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

/** The file at a sidecar's root that names the compiler its rows walk with. */
export const WALK_COMPILER_FILE = "walk-compiler.json";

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

const built = join(dirname(fileURLToPath(import.meta.url)), "..", "dist", "src", "native-compiler.js");

/**
 * Lay the compiler the engine finds from `from` (a `node_modules`) into `to`.
 * TypeScript 7 only: tsrs's package has its own shape. Returns the identity
 * the rows walk on the layer has (`writeWalkCompiler`), which the caller
 * writes at its sidecar root.
 */
export async function layCompiler(from, to) {
  const { nativeCompiler } = await import(pathToFileURL(built).href);
  const installed = nativeCompiler(dirname(from));
  if (installed?.name !== "typescript") throw new Error(`lay-compiler: no TypeScript 7 is installed at ${from}`);
  const own = dirname(dirname(installed.executable));
  const lib = join(to, "@typescript", basename(own), "lib");
  mkdirSync(lib, { recursive: true });
  copyFileSync(join(own, "package.json"), join(lib, "..", "package.json"));
  const six = join(from, "typescript");
  const isLibrary = (name) => /^lib(\..+)?\.d\.ts$/.test(name);
  for (const [folder, kept] of [[join(own, "lib"), () => true], [join(six, "lib"), isLibrary]]) {
    for (const name of readdirSync(folder).filter(kept)) copyFileSync(join(folder, name), join(lib, name), constants.COPYFILE_FICLONE);
  }
  const { version } = JSON.parse(readFileSync(join(six, "package.json"), "utf8"));
  writeFileSync(join(lib, "package.json"), JSON.stringify({ name: "typescript", version }));
  symlinkSync(installed.api, join(to, "typescript-native"));
  return { engine: "layer", lang: majorMinor(installed.version), lib: version };
}
