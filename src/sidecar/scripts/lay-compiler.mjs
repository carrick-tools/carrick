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
 */
import { constants, copyFileSync, mkdirSync, readFileSync, readdirSync, symlinkSync, writeFileSync } from "node:fs";
import { basename, dirname, join } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

const built = join(dirname(fileURLToPath(import.meta.url)), "..", "dist", "src", "native-compiler.js");

/** Lay the compiler the engine finds from `from` (a `node_modules`) into `to`. TypeScript 7 only: tsrs's package has its own shape. */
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
}
