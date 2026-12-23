/**
 * Where the executables the engine runs are installed, and the native compiler
 * among them: the one lookup the compat judge and the compiler layer
 * (`ts7/`) share, so they can never run two compilers.
 *
 * Node builtins only. The compiler layer stands in for the `typescript`
 * package, so nothing it starts from may import that package.
 */

import * as fs from 'node:fs';
import * as path from 'node:path';
import { fileURLToPath } from 'node:url';

/** The folder the built engine sits in, where the vendored pnpm and compilers are looked up from. */
export function sidecarRoot(): string {
  // dist/src/native-compiler.js -> up three -> sidecar root.
  return path.resolve(fileURLToPath(import.meta.url), '..', '..', '..');
}

/**
 * Locate a vendored executable the way node locates a package: walk up from
 * the bundle and take the first `node_modules/.bin/<name>` that exists.
 *
 * Where the bins sit depends on how the sidecar arrived. A checkout and the
 * release tarball both keep them in the sidecar's own `node_modules`, so the
 * first candidate hits and nothing changes. An npm install never can: npm
 * strips nested `node_modules` from a published tarball, so the sidecar ships
 * as a plain directory inside the package and its dependencies are installed
 * by the package that carries it — hoisted to the install root, or nested one
 * level up when a version conflict forces it. Assuming one shape is what made
 * an installed `carrick` degrade every pair to unverifiable (carrick#833).
 *
 * `from` is injectable so the layouts can be pinned by test; production always
 * starts at the bundle. Returns the sidecar-local path when nothing exists,
 * which is the caller's "not found" signal and the most useful thing to name.
 */
export function resolveVendoredBin(name: string, from: string = sidecarRoot()): string {
  return resolveVendored(path.join('.bin', name), from);
}

/**
 * The first `node_modules/<rel>` at or above `from`, the same walk as
 * {@link resolveVendoredBin}; the sidecar-local path when none exists.
 */
export function resolveVendored(rel: string, from: string = sidecarRoot()): string {
  const local = path.join(from, 'node_modules', rel);
  for (let dir = from; ; dir = path.dirname(dir)) {
    const candidate = path.join(dir, 'node_modules', rel);
    if (fs.existsSync(candidate)) return candidate;
    if (path.dirname(dir) === dir) return local;
  }
}

/**
 * The package that brings the judge's compiler, under one name the engine
 * looks up. The customer package installs TypeScript 7 as that alias; the
 * cloud package installs tsrs 7.1.0, the Rust port of the same compiler, as
 * it. Both packages declare a `tsc` bin or a `tsrs` bin, so `node_modules/
 * .bin` may hold either, and the judge never reads it.
 */
export const JUDGE_COMPILER_PACKAGE = 'typescript-native';

/**
 * What the engine says when no native compiler is installed for this machine,
 * the one cause: an install that left out optional dependencies, where the
 * compiler's platform package is one. The compiler layer refuses to start with
 * it and the judge throws it; nothing falls back to another compiler.
 */
export const NO_NATIVE_COMPILER =
  'The TypeScript compiler for this platform is not installed. Reinstall carrick without omitting optional dependencies (no --omit=optional).';

/**
 * The compiler that judges a check, whole: the one answer the executable, the
 * API the walk reads, the name in the log and the version in the result all
 * come from, so they cannot name different compilers.
 */
export interface JudgeCompiler {
  /** `typescript`: TypeScript 7. `tsrs`: its Rust port. `stand-in`: a test's own executable. */
  name: 'typescript' | 'tsrs' | 'stand-in';
  /** The executable the judge runs. */
  executable: string;
  /** The package folder whose API the walk reads, or null when the walk runs in this process (a stand-in). */
  api: string | null;
  /** The version of the package that holds the executable. */
  version: string;
}

/** The name and version in the package.json in `dir`, or null. */
export function manifestIn(dir: string): { name?: string; version?: string } | null {
  try {
    return JSON.parse(fs.readFileSync(path.join(dir, 'package.json'), 'utf8')) as { name?: string; version?: string };
  } catch {
    return null;
  }
}

/**
 * The native compiler the alias installs, found from that package's own
 * manifest name and looked up as node would, so the executable and the API are
 * one version. `typescript` names TypeScript 7, whose platform package
 * `@typescript/typescript-<platform>-<arch>` holds `lib/tsc`; `tsrs` names its
 * Rust port, whose `@tsrs/<platform>-<arch>[-gnu]` holds `tsrs`. On linux only
 * the glibc build is looked for, so a musl host finds none. Null where either
 * the API package or the executable is not installed (an install that omits
 * optional dependencies, a pnpm store the walk does not reach, a platform with
 * no build).
 */
export function nativeCompiler(
  from: string = sidecarRoot(),
  platform: string = process.platform,
  arch: string = process.arch
): JudgeCompiler | null {
  return nativeCompilerAt(resolveVendored(JUDGE_COMPILER_PACKAGE, from), platform, arch);
}

/** The same lookup for the API package in `api` (a `typescript` or `tsrs` folder): what `nativeCompiler` finds under its alias. */
function nativeCompilerAt(
  api: string,
  platform: string = process.platform,
  arch: string = process.arch
): JudgeCompiler | null {
  const name = manifestIn(api)?.name;
  if (name !== 'typescript' && name !== 'tsrs') return null;
  const exe = platform === 'win32' ? '.exe' : '';
  const rel =
    name === 'typescript'
      ? path.join('@typescript', `typescript-${platform}-${arch}`, 'lib', `tsc${exe}`)
      : path.join('@tsrs', `${platform}-${arch}${platform === 'linux' ? '-gnu' : ''}`, `tsrs${exe}`);
  const executable = resolveVendored(rel, api);
  if (!fs.existsSync(executable)) return null;
  const version = executableVersion(executable);
  return version === null ? null : { name, executable, api, version };
}

/** The version of the package a native executable sits in (TypeScript 7's `lib/tsc`, tsrs's root `tsrs`). */
export function executableVersion(executable: string): string | null {
  const dir = path.dirname(executable);
  return (manifestIn(dir)?.name?.startsWith('@tsrs/') ? manifestIn(dir) : manifestIn(path.join(dir, '..')))
    ?.version ?? null;
}
