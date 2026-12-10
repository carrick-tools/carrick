/**
 * TypeScript 7's native compiler for two capture steps that ask the compiler
 * no question but "what does this program say" (carrick#3133, #3141): the
 * declaration emit of the surface entry and the self-check's diagnostics over
 * the stub. Everything that asks the checker a question (the anchors, the deep
 * walk) stays on TypeScript 6 through ts-morph.
 *
 * The TypeScript 6 program of the step is built first, through the capture's
 * own compiler host (a Deno graph, packages installed at other paths, the
 * read bound, declarations emitted from outside rootDir). A command line takes
 * no host, so the native run is told what that program resolved and is then
 * held to it:
 * - every bare specifier that resolves to one file from every file that
 *   imports it is pinned to that file by an exact `paths` entry;
 * - the native run lists why it read each file (`--explainFiles`), and its
 *   files, library files, import edges and `types` edges must equal the
 *   TypeScript 6 program's, or its answer is dropped;
 * - an option the native compiler refuses is reported against the tsconfig;
 *   a diagnostic line the parser cannot read, an out-of-memory end or a
 *   signal is never read as "no diagnostics" (the #2951 lesson); every file
 *   the run read must sit inside the untrusted-tree read bound (#2230).
 * Any doubt hands the step back to TypeScript 6, which then runs exactly as
 * before, and the run log says why.
 *
 * The engine is one choice, `CARRICK_CAPTURE_ENGINE`: `tsgo` (TypeScript 7's
 * own native compiler, the default where its platform package is installed),
 * `tsrs` (the Rust port, at `CARRICK_TSRS_PATH`; an arm for measurement, its
 * output is TypeScript 7.1's) or `typescript6` (no native step).
 */

import { spawnSync } from 'node:child_process';
import * as fs from 'node:fs';
import * as path from 'node:path';
import ts from 'typescript';
import { parseTscOutput, type RawDiagnostic } from './check-classify.js';
import { abnormalCause, compilerVersion, nativeMemoryLimit, nativeTscPath } from './check.js';
import { realOf, realPathReader, type ReadBound } from './checkout.js';

/** Which native compiler a capture runs. */
export type NativeEngine = 'tsgo' | 'tsrs';

/** The native compiler a capture may run, and what it must keep to. */
export interface NativeCompiler {
  engine: NativeEngine;
  /** The compiler executable. Its default library files sit beside it. */
  tscPath: string;
  /** The untrusted-tree read bound, or undefined. */
  bound: ReadBound | undefined;
}

/**
 * The native compiler `env` asks for, or undefined when the capture stays on
 * TypeScript 6: `CARRICK_CAPTURE_ENGINE=typescript6`, or the engine's
 * executable is not installed (logged).
 */
export function captureCompiler(
  bound: ReadBound | undefined,
  env: NodeJS.ProcessEnv = process.env,
  tsgoPath: () => string | null = nativeTscPath
): NativeCompiler | undefined {
  const engine = env.CARRICK_CAPTURE_ENGINE ?? 'tsgo';
  if (engine === 'typescript6') return undefined;
  if (engine === 'tsrs') {
    const tscPath = env.CARRICK_TSRS_PATH;
    if (tscPath && fs.existsSync(tscPath)) return { engine, tscPath, bound };
    console.error('[sidecar] capture engine tsrs: CARRICK_TSRS_PATH names no executable; staying on TypeScript 6');
    return undefined;
  }
  if (engine !== 'tsgo') {
    console.error(`[sidecar] capture engine '${engine}' is not one of tsgo, tsrs, typescript6; staying on TypeScript 6`);
    return undefined;
  }
  const tscPath = tsgoPath();
  return tscPath ? { engine, tscPath, bound } : undefined;
}

/** What one native run printed, when it can be read. */
export type NativeRun =
  | {
      ok: true;
      /** Every diagnostic, with its file absolute. */
      diagnostics: Array<RawDiagnostic & { abs: string }>;
      /** The program the run read (`--explainFiles`). */
      program: NativeProgram;
    }
  | { ok: false; reason: string };

/** In-process option keys with no tsconfig spelling; read, not written. */
const INTERNAL_OPTIONS = new Set(['configFilePath', 'pathsBasePath', 'configFile']);

interface OptionDeclaration {
  name: string;
  type: string | Map<string, unknown>;
  element?: { type: string | Map<string, unknown> };
}

function declarations(): Map<string, OptionDeclaration> {
  const list = (ts as unknown as { optionDeclarations: OptionDeclaration[] }).optionDeclarations;
  return new Map(list.map((d) => [d.name, d]));
}

/** The tsconfig spelling of an enum option's value (`ScriptTarget.ES2022` ->
 * `"es2022"`), or undefined when the value has none. */
function spellingOf(map: Map<string, unknown>, value: unknown): string | undefined {
  for (const [key, mapped] of map) if (mapped === value) return key;
  return undefined;
}

/**
 * `options` as a tsconfig's `compilerOptions`: enum values by name, `lib`
 * entries by their short name, and `paths` substitutions made absolute
 * against the directory they were relative to, so the file may sit anywhere
 * and needs no `baseUrl` (which TypeScript 7 removed; what it resolved is
 * pinned by the caller). `unconverted` names every option that could not be
 * written; a caller that gets any must not run the native compiler on the
 * result.
 */
export function tsconfigCompilerOptions(options: ts.CompilerOptions): {
  compilerOptions: Record<string, unknown>;
  unconverted: string[];
} {
  const decls = declarations();
  const compilerOptions: Record<string, unknown> = {};
  const unconverted: string[] = [];
  for (const [name, value] of Object.entries(options)) {
    if (value === undefined || INTERNAL_OPTIONS.has(name) || name === 'baseUrl') continue;
    const decl = decls.get(name);
    if (!decl) {
      unconverted.push(name);
      continue;
    }
    if (decl.type instanceof Map) {
      const spelled = spellingOf(decl.type, value);
      if (spelled === undefined) unconverted.push(name);
      else compilerOptions[name] = spelled;
      continue;
    }
    if (decl.type === 'list' && decl.element?.type instanceof Map && Array.isArray(value)) {
      const map = decl.element.type;
      const spelled = value.map((v) => spellingOf(map, v));
      if (spelled.some((v) => v === undefined)) unconverted.push(name);
      else compilerOptions[name] = spelled;
      continue;
    }
    compilerOptions[name] = value;
  }
  if (options.paths) {
    const base = options.baseUrl ?? options.pathsBasePath;
    if (typeof base !== 'string') {
      unconverted.push('paths');
    } else {
      compilerOptions.paths = Object.fromEntries(
        Object.entries(options.paths).map(([pattern, targets]) => [
          pattern,
          targets.map((target) => path.resolve(base, target)),
        ])
      );
    }
  }
  return { compilerOptions, unconverted };
}

/**
 * Run the native compiler on `configPath` from `cwd` with `--explainFiles`
 * and `extra` flags. Synchronous, as the capture is: the in-process
 * TypeScript 6 step it stands in for blocks the same way.
 */
export function runNativeTsc(
  compiler: NativeCompiler,
  configPath: string,
  cwd: string,
  extra: string[] = []
): NativeRun {
  // GOMEMLIMIT is the Go runtime's; tsrs is not Go and has no such limit.
  const memoryLimit =
    compiler.engine === 'tsgo'
      ? nativeMemoryLimit(process.execArgv, process.memoryUsage().rss / (1024 * 1024))
      : undefined;
  const run = spawnSync(compiler.tscPath, ['-p', configPath, '--pretty', 'false', '--explainFiles', ...extra], {
    cwd,
    encoding: 'utf8',
    maxBuffer: 1024 * 1024 * 1024,
    env: memoryLimit ? { ...process.env, GOMEMLIMIT: memoryLimit } : process.env,
  });
  if (run.error) return { ok: false, reason: `the native compiler did not run: ${run.error.message}` };
  if (run.signal) return { ok: false, reason: `the native compiler ended on ${run.signal}` };
  const output = `${run.stdout}\n${run.stderr}`;
  const abnormal = abnormalCause(output);
  if (abnormal) return { ok: false, reason: abnormal };
  const parsed = parseTscOutput(output);
  // A diagnostic with no (line,col) prefix (a global one, such as TS18003 or
  // a `types` entry not found) is not parsed: counted here so that it can
  // never read as a clean program.
  const errorLines = output.split('\n').filter((line) => /\berror TS\d+:/.test(line));
  if (errorLines.length !== parsed.length) {
    const fileless = errorLines.find((line) => !/\(\d+,\d+\): error TS\d+:/.test(line)) ?? '';
    return { ok: false, reason: `the native compiler printed a diagnostic with no file: ${fileless.trim()}` };
  }
  const configAbs = path.resolve(cwd, configPath);
  const diagnostics = parsed.map((d) => ({ ...d, abs: path.resolve(cwd, d.file) }));
  const config = diagnostics.find((d) => d.abs === configAbs);
  if (config) return { ok: false, reason: `the native compiler refused the options: TS${config.code} ${config.message}` };
  const program = explainedProgram(run.stdout, cwd, compiler);
  if (program.files.length === 0) return { ok: false, reason: 'the native compiler listed no files' };
  if (compiler.bound) {
    const bound = compiler.bound;
    const outside = program.files.find((file) => !bound.allows(file));
    if (outside) return { ok: false, reason: `the program read ${outside}, outside the read bound` };
  }
  return { ok: true, diagnostics, program };
}

/** Which native compiler this is, for the run log. */
export function nativeLabel(compiler: NativeCompiler): string {
  if (compiler.engine === 'tsrs') {
    try {
      const manifest = JSON.parse(fs.readFileSync(path.join(path.dirname(compiler.tscPath), 'package.json'), 'utf8')) as {
        version?: string;
      };
      return `tsrs ${manifest.version ?? 'unknown'}`;
    } catch {
      return 'tsrs (no package beside it)';
    }
  }
  return `TypeScript ${compilerVersion(compiler.tscPath)} (native)`;
}

/** A tsconfig's text: these options over exactly these files. */
export function tsconfigText(compilerOptions: Record<string, unknown>, files: string[]): string {
  return JSON.stringify({ compilerOptions, files, include: [] }, null, 2) + '\n';
}

// ---------------------------------------------------------------------------
// The program both compilers read, and whether they read the same one
// ---------------------------------------------------------------------------

/**
 * One program as the comparison reads it. Files are real paths. The default
 * library files are kept apart, by base name, without the umbrella files
 * (`lib.d.ts`, `lib.<target>.full.d.ts`) that only reference the others: a
 * native run told `lib` by name loads the parts without the umbrella.
 */
export interface ComparedProgram {
  /** Every file but the default library files, sorted. */
  files: string[];
  /** Default library files by base name, umbrellas left out, sorted. */
  libs: string[];
  /** `importer\0specifier` -> the file it resolved to, for every import,
   * export, `import()` and module augmentation that resolved to a program
   * file; `importer\0types:name` for a `/// <reference types>`. */
  edges: Map<string, string>;
}

/** The native run's program, read from `--explainFiles`. */
export interface NativeProgram extends ComparedProgram {}

const UMBRELLA_LIB = /^lib(\.[a-z0-9]+)?\.full\.d\.ts$|^lib\.d\.ts$/;

function edgeKey(importer: string, spec: string): string {
  return `${importer}\0${spec}`;
}

/**
 * The program a native run read, from its `--explainFiles` listing: each
 * file at the start of a line, then one indented line per reason it was
 * read. Diagnostic lines and their elaborations are skipped.
 */
export function explainedProgram(stdout: string, cwd: string, compiler: NativeCompiler): NativeProgram {
  // The compiler prints paths relative to its real working directory.
  cwd = realOf(cwd);
  const libDir = realOf(path.dirname(compiler.tscPath));
  const real = realPathReader();
  const files = new Set<string>();
  const libs = new Set<string>();
  const edges = new Map<string, string>();
  let current: string | undefined;
  for (const raw of stdout.split('\n')) {
    const line = raw.replace(/\r$/, '');
    if (line.trim() === '') continue;
    if (!/^\s/.test(line)) {
      if (/\(\d+,\d+\): error TS\d+:/.test(line) || /\berror TS\d+:/.test(line) || /^Found \d+ error/.test(line)) {
        current = undefined;
        continue;
      }
      const abs = real(path.resolve(cwd, line));
      if (path.dirname(abs) === libDir) {
        current = undefined;
        if (!UMBRELLA_LIB.test(path.basename(abs))) libs.add(path.basename(abs));
        continue;
      }
      current = abs;
      files.add(abs);
      continue;
    }
    if (!current) continue;
    const imported = /^\s+Imported via (["'])(.*?)\1 from file '([^']*)'/.exec(line);
    if (imported) {
      edges.set(edgeKey(real(path.resolve(cwd, imported[3])), imported[2]), current);
      continue;
    }
    const typesRef = /^\s+Type library referenced via '([^']*)' from file '([^']*)'/.exec(line);
    if (typesRef) edges.set(edgeKey(real(path.resolve(cwd, typesRef[2])), `types:${typesRef[1]}`), current);
  }
  return { files: [...files].sort(), libs: [...libs].sort(), edges };
}

/** The compiler's internal members a program carries and its public typings
 * omit: a file's import literals and module augmentations, and the program's
 * per-usage resolution. */
interface InternalProgram {
  getResolvedModule(
    sf: ts.SourceFile,
    name: string,
    mode: ts.ResolutionMode
  ): { resolvedModule?: { resolvedFileName: string } } | undefined;
  getDefaultResolutionModeForFile(sf: ts.SourceFile): ts.ResolutionMode;
  getResolvedTypeReferenceDirective?(
    sf: ts.SourceFile,
    name: string,
    mode: ts.ResolutionMode
  ): { resolvedTypeReferenceDirective?: { resolvedFileName?: string } } | undefined;
}
interface InternalSourceFile {
  imports?: ts.StringLiteralLike[];
  moduleAugmentations?: Array<ts.StringLiteral | ts.Identifier>;
}

/**
 * What a TypeScript 6 program read, in the form the comparison reads, and the
 * `paths` that pin each bare specifier it resolved to one file from every
 * importer. A specifier two importers resolve to different files (two
 * installed versions of one package), or that one resolves and another does
 * not, is left to the native compiler's own resolution; the comparison then
 * says whether it agreed.
 */
export function typescript6Program(program: ts.Program): ComparedProgram & {
  pins: Record<string, string[]>;
  unpinned: UnpinnedSite[];
} {
  const internal = program as unknown as InternalProgram;
  const real = realPathReader();
  const files = new Set<string>();
  const libs = new Set<string>();
  const inProgram = new Set<string>();
  for (const sf of program.getSourceFiles()) {
    const abs = real(path.resolve(sf.fileName));
    if (program.isSourceFileDefaultLibrary(sf)) {
      if (!UMBRELLA_LIB.test(path.basename(abs))) libs.add(path.basename(abs));
      continue;
    }
    files.add(abs);
    inProgram.add(path.resolve(sf.fileName));
  }
  const target = (resolved: string | undefined): string | undefined => {
    if (!resolved) return undefined;
    const sf = program.getSourceFile(resolved);
    if (!sf || program.isSourceFileDefaultLibrary(sf)) return undefined;
    return real(path.resolve(sf.fileName));
  };
  const edges = new Map<string, string>();
  // Bare specifier -> every file it resolved to ('' for unresolved), and
  // every site that names it.
  const bare = new Map<string, Set<string>>();
  const sites = new Map<string, UnpinnedSite[]>();
  for (const sf of program.getSourceFiles()) {
    if (program.isSourceFileDefaultLibrary(sf)) continue;
    const importer = real(path.resolve(sf.fileName));
    const { imports = [], moduleAugmentations = [] } = sf as unknown as InternalSourceFile;
    const literals: ts.StringLiteralLike[] = [...imports];
    if (ts.isExternalModule(sf)) {
      for (const node of moduleAugmentations) if (ts.isStringLiteralLike(node)) literals.push(node);
    }
    for (const node of literals) {
      const mode = program.getModeForUsageLocation(sf, node);
      const to = target(internal.getResolvedModule(sf, node.text, mode)?.resolvedModule?.resolvedFileName);
      if (to) edges.set(edgeKey(importer, node.text), to);
      if (!node.text.startsWith('.') && !path.isAbsolute(node.text)) {
        const seen = bare.get(node.text) ?? new Set<string>();
        seen.add(to ?? '');
        bare.set(node.text, seen);
        const named = sites.get(node.text) ?? [];
        named.push({ importer: path.resolve(sf.fileName), realImporter: importer, spec: node.text, mode, to });
        sites.set(node.text, named);
      }
    }
    for (const ref of sf.typeReferenceDirectives) {
      const mode = ref.resolutionMode ?? internal.getDefaultResolutionModeForFile(sf);
      const to = target(
        internal.getResolvedTypeReferenceDirective?.(sf, ref.fileName, mode)?.resolvedTypeReferenceDirective
          ?.resolvedFileName
      );
      if (to) edges.set(edgeKey(importer, `types:${ref.fileName}`), to);
    }
  }
  const pins: Record<string, string[]> = {};
  const unpinned: UnpinnedSite[] = [];
  for (const [spec, targets] of bare) {
    if (targets.size !== 1) {
      unpinned.push(...(sites.get(spec) ?? []));
      continue;
    }
    const [only] = targets;
    if (only) pins[spec] = [only];
  }
  return { files: [...files].sort(), libs: [...libs].sort(), edges, pins, unpinned };
}

/** One site of a bare specifier no `paths` pin can serve: TypeScript 6
 * resolved it to different files from different importers, or from some
 * importers to nothing. */
export interface UnpinnedSite {
  /** The importer as the program named it, and its real path. */
  importer: string;
  realImporter: string;
  spec: string;
  mode: ts.ResolutionMode;
  /** The real path TypeScript 6 resolved it to, or undefined. */
  to: string | undefined;
}

/**
 * The first site of `unpinned` whose native resolution would differ from
 * TypeScript 6's, as `why` text, or undefined when every one would agree.
 * The native compiler resolves such a site by its own lookup (a Deno graph's
 * per-package dependencies, read through a host, are not on disk where a
 * `node_modules` walk finds them), which TypeScript 6's resolver predicts
 * without a host. A prediction only: the program comparison after the run
 * stays the test. It spares the native run a program it would be refused
 * for (carrick#5433).
 */
export function unpinnableSite(
  unpinned: readonly UnpinnedSite[],
  options: ts.CompilerOptions
): string | undefined {
  const real = realPathReader();
  const cache = ts.createModuleResolutionCache(ts.sys.getCurrentDirectory(), (f) => f, options);
  for (const site of unpinned) {
    const resolved = ts.resolveModuleName(site.spec, site.importer, options, ts.sys, cache, undefined, site.mode)
      .resolvedModule?.resolvedFileName;
    const native = resolved ? real(path.resolve(resolved)) : undefined;
    if (native !== site.to) {
      return `'${site.spec}' from ${site.realImporter} resolved to ${site.to ?? 'nothing'} on TypeScript 6, and no pin can say it: the native compiler would resolve it to ${native ?? 'nothing'}`;
    }
  }
  return undefined;
}

/** Why the native run's program is not the TypeScript 6 program, or undefined
 * when the two read the same files, libraries and edges. */
export function programDifference(ts6: ComparedProgram, native: ComparedProgram): string | undefined {
  const firstMissing = (a: readonly string[], b: readonly string[]) => {
    const set = new Set(b);
    return a.find((x) => !set.has(x));
  };
  const onlyNative = firstMissing(native.files, ts6.files);
  if (onlyNative) return `the native program read ${onlyNative}, which TypeScript 6 did not`;
  const onlyTs6 = firstMissing(ts6.files, native.files);
  if (onlyTs6) return `the native program did not read ${onlyTs6}`;
  const libNative = firstMissing(native.libs, ts6.libs);
  if (libNative) return `the native program loaded library ${libNative}, which TypeScript 6 did not`;
  const libTs6 = firstMissing(ts6.libs, native.libs);
  if (libTs6) return `the native program did not load library ${libTs6}`;
  for (const [key, to] of ts6.edges) {
    const got = native.edges.get(key);
    if (got !== to) {
      const [importer, spec] = key.split('\0');
      return `'${spec}' from ${importer} resolved to ${got ?? 'nothing'} natively, to ${to} on TypeScript 6`;
    }
  }
  for (const [key, to] of native.edges) {
    if (!ts6.edges.has(key)) {
      const [importer, spec] = key.split('\0');
      return `'${spec}' from ${importer} resolved to ${to} natively and to nothing on TypeScript 6`;
    }
  }
  return undefined;
}

/**
 * Library names (`lib` entries) for the default library files a TypeScript 6
 * program loaded, umbrellas left out. Written into the native tsconfig so
 * that both compilers load the same library files whatever their defaults.
 */
export function libNames(libs: readonly string[]): string[] {
  return libs.map((file) => file.replace(/^lib\./, '').replace(/\.d\.ts$/, ''));
}

/**
 * Run the native compiler over the program `program` holds, with `options`
 * and `extra` flags, pinned to what `program` resolved; the run's answer,
 * or why it cannot stand in for `program`. The tsconfig is written in
 * `configDir` and removed after. `pins` names the specifiers this run pinned
 * beyond the project's own `paths`: a declaration emit that prints one of
 * them where its source does not chose it because of the pin, which
 * TypeScript 6 could not have done.
 */
export function runPinnedNativeTsc(args: {
  compiler: NativeCompiler;
  program: ts.Program;
  /** The options as a tsconfig's (`tsconfigCompilerOptions`). */
  compilerOptions: Record<string, unknown>;
  rootNames: readonly string[];
  configDir: string;
  writeFile: (file: string, text: string) => void;
  unlink: (file: string) => void;
  extra?: string[];
}): NativeRun | (Extract<NativeRun, { ok: true }> & { pins: string[] }) {
  const ts6 = typescript6Program(args.program);
  const programOptions = args.program.getCompilerOptions();
  // The type roots TypeScript 6 looked in (`types`, `/// <reference
  // types>`), stated: the default is relative to the tsconfig, and this one
  // sits elsewhere (a stub carries a `node_modules` link, carrick#5433).
  const typeRoots =
    args.compilerOptions.typeRoots ??
    ts.getEffectiveTypeRoots(programOptions, { getCurrentDirectory: () => args.program.getCurrentDirectory() }) ??
    [];
  const unpinnable = unpinnableSite(ts6.unpinned, { ...programOptions, typeRoots: typeRoots as string[] });
  if (unpinnable) return { ok: false, reason: unpinnable };
  const userPaths = (args.compilerOptions.paths as Record<string, string[]> | undefined) ?? {};
  // Exact keys win over patterns in `paths`, so a pin overrides a user
  // pattern for that one specifier only.
  const compilerOptions = {
    ...args.compilerOptions,
    typeRoots,
    lib: libNames(ts6.libs),
    paths: { ...userPaths, ...ts6.pins },
  };
  const configPath = path.join(args.configDir, `tsconfig.carrick-native-${process.pid}.json`);
  args.writeFile(configPath, tsconfigText(compilerOptions, [...args.rootNames]));
  let run: NativeRun;
  try {
    run = runNativeTsc(args.compiler, configPath, args.configDir, args.extra);
  } finally {
    args.unlink(configPath);
  }
  if (!run.ok) return run;
  const difference = programDifference(ts6, run.program);
  if (difference) return { ok: false, reason: difference };
  return { ...run, pins: Object.keys(ts6.pins).filter((spec) => !Object.hasOwn(userPaths, spec)) };
}

/**
 * The two TypeScript 6 calls the native compiler stands in for, called
 * through this object so that a test can count them (carrick#3133): a
 * capture the native compiler served makes neither.
 */
export const typescript6Steps = {
  treeDiagnostics: (program: ts.Program, files: readonly string[], read: (p: ts.Program, f: readonly string[]) => ts.Diagnostic[]): ts.Diagnostic[] =>
    read(program, files),
  emit: (program: ts.Program, writeFile: ts.WriteFileCallback): ts.EmitResult =>
    program.emit(
      undefined,
      (fileName, text, bom, onError, sources, data) => writeFile(fileName, text, bom, onError, sources, data),
      undefined,
      /* emitOnlyDtsFiles */ true
    ),
};
