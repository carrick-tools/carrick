/**
 * How a program built from one owner config reads the projects that config
 * references (carrick#2418): as an editor reads them.
 *
 * A workspace package a service references is usually not built on a scanned
 * checkout: its `package.json` points `types` at `dist/index.d.ts`, which
 * does not exist, so the import read as the error type. The compiler's editor
 * mode (`projectReferences` with `useSourceOfProjectReferenceRedirect`) reads
 * the package's source instead, under the package's own options. The
 * sidecar's programs cannot be handed references (ts-morph never passes them,
 * and the capture's emit would then skip the sources), so this module does
 * what the compiler's `updateHostForUseSourceOfProjectReferenceRedirect` does,
 * in the resolver:
 *
 *  1. Every project in the owner's reference closure is parsed through the
 *     read bound (`ProjectGraph`), its options through
 *     `sidecarCompilerOptions`.
 *  2. Each of its inputs maps to its declaration output, by the compiler's
 *     own `getOutputFileNames` with declarations on (a project with `outFile`
 *     has no per-file map and is skipped). A project that leaves `rootDir`
 *     unset is laid out as TypeScript 5 lays it out: under the config's
 *     directory when `composite`, else under the common directory of its
 *     inputs. TypeScript 6 puts every such project under the config's
 *     directory (`src/index.ts` to `dist/src/index.d.ts`), where a package
 *     written against 5 points its `types` at `dist/index.d.ts`.
 *  3. The resolver's host answers that an output exists while its source
 *     does, and that the directories outputs sit in exist. An output is
 *     looked up by the real path of its deepest existing ancestor: a package
 *     reached through a `node_modules` link has no `dist/`, so the real path
 *     of the output itself is the link path and would miss the map.
 *  4. An import made from a referenced project's own file resolves under that
 *     project's options (`redirectedReference`), and an answer that lands on
 *     an output becomes its source. A source inside the checkout and under no
 *     `node_modules` is not an external-library import, so the origin gates
 *     read it as the user's code.
 *
 * A package the owner does not reference stays unresolved, as in the editor,
 * except in the position rows' process (`workspaceSourceRedirectOf`,
 * carrick#1910), which also reads each linked workspace package's manifest
 * for an entry no tsconfig writes (`manifestSource`, carrick#5554).
 * Nothing here writes; the host it wraps does the resolver's reads.
 */

import * as fs from 'node:fs';
import * as path from 'node:path';
import ts from 'typescript';
import { boundedSys, checkoutRootOf, isInsideCheckout, realOf, untrustedReadBound } from './checkout.js';
import { sidecarCompilerOptions } from './compiler-options.js';
import { exportTargets } from './installed-package.js';
import { ProjectGraph, type ServiceProject } from './project-references.js';

/** The part of a resolved module this module reads and rewrites. */
interface ResolvedModuleLike {
  resolvedFileName: string;
  extension?: string;
  isExternalLibraryImport?: boolean;
  resolvedUsingTsExtension?: boolean;
}

/** The part of a module resolution host this module wraps. */
interface ResolutionHostLike {
  fileExists(fileName: string): boolean;
  directoryExists?(directoryName: string): boolean;
}

export interface ReferenceRedirect {
  /**
   * The referenced project that lists `containingFile`, for
   * `ts.resolveModuleName`'s `redirectedReference`; `undefined` for a file
   * of the owner itself.
   */
  referenceFor(containingFile: string): ts.ResolvedProjectReference | undefined;
  /** `host` answering for the outputs of referenced projects (step 3). */
  resolutionHost<H extends ResolutionHostLike>(host: H): H;
  /** `answer`, or the source behind it when it is a referenced output (step 4). */
  sourceAnswer<R extends ResolvedModuleLike | undefined>(answer: R): R;
}

const DECLARATION = /\.d\.[cm]?ts$/;

/** `realOf`, cached per directory: the resolver asks about many files in few directories. */
function realPaths(): (p: string) => string {
  const dirs = new Map<string, string>();
  return (p) => {
    const abs = path.resolve(p);
    const dir = path.dirname(abs);
    let real = dirs.get(dir);
    if (real === undefined) {
      real = realOf(dir);
      dirs.set(dir, real);
    }
    return path.join(real, path.basename(abs));
  };
}

/** The directory every input sits under, as TypeScript computes it. */
function commonDirectory(files: readonly string[], ignoreCase: boolean): string | undefined {
  let common: string[] | undefined;
  const key = (part: string): string => (ignoreCase ? part.toLowerCase() : part);
  for (const file of files) {
    const parts = path.dirname(path.resolve(file)).split(path.sep);
    if (!common) {
      common = parts;
      continue;
    }
    let n = 0;
    while (n < common.length && n < parts.length && key(common[n]) === key(parts[n])) n += 1;
    common = common.slice(0, n);
  }
  return common && common.length > 0 ? common.join(path.sep) || path.sep : undefined;
}

/**
 * `parsed` with declarations on and, when it leaves `rootDir` unset,
 * TypeScript 5's root (see the header, step 2).
 */
function declarationLayout(parsed: ts.ParsedCommandLine, ignoreCase: boolean): ts.ParsedCommandLine {
  const options: ts.CompilerOptions = { ...parsed.options, declaration: true, emitDeclarationOnly: true };
  if (!options.rootDir) {
    const rootDir = options.composite
      ? path.dirname(path.resolve(String(options.configFilePath)))
      : commonDirectory(
          parsed.fileNames.filter((file) => !DECLARATION.test(file) && !file.endsWith('.json')),
          ignoreCase
        );
    if (rootDir) options.rootDir = rootDir;
  }
  return { ...parsed, options };
}

/** A TypeScript source file, not a declaration. */
const TS_SOURCE = /\.(?:[cm]?ts|tsx)$/;

/** The declaration a manifest target stands for: itself, or the one its compiled JavaScript has. */
function declarationOfTarget(target: string): string | undefined {
  if (DECLARATION.test(target)) return target;
  const js = /\.([cm]?)js$/.exec(target);
  return js ? `${target.slice(0, js.index)}.d.${js[1]}ts` : undefined;
}

/** Each `exports` entry's leaf targets: one list per subpath (or one for a bare condition map). */
function exportEntries(exportsField: unknown): string[][] {
  if (typeof exportsField === 'string' || Array.isArray(exportsField)) return [exportTargets(exportsField)];
  if (!exportsField || typeof exportsField !== 'object') return [];
  const keys = Object.keys(exportsField);
  const record = exportsField as Record<string, unknown>;
  return keys.every((key) => key.startsWith('.'))
    ? keys.map((key) => exportTargets(record[key]))
    : [exportTargets(exportsField)];
}

/** A manifest target as a path relative to its package, or `undefined` when it leaves the package. */
function insidePackage(target: string): string | undefined {
  const rel = path.normalize(target);
  return rel === '..' || rel.startsWith(`..${path.sep}`) || path.isAbsolute(rel) ? undefined : rel;
}

/** The declaration `target` stands for, relative to its package. */
function declarationRel(target: string): string | undefined {
  const declaration = declarationOfTarget(target);
  return declaration === undefined ? undefined : insidePackage(declaration);
}

/** What a workspace package's manifest names (`manifestSource`). */
interface Manifest {
  /** Each `exports` entry's leaf targets. */
  entries: string[][];
  /** The declarations its entry fields and `exports` leaves stand for, relative to the package. */
  named: Set<string>;
  /** The directories those sit in, relative to the package, up to it. */
  namedDirs: Set<string>;
}

function readEntryManifest(dir: string): Manifest {
  const manifest: Manifest = { entries: [], named: new Set(), namedDirs: new Set() };
  let raw: Record<string, unknown>;
  try {
    raw = JSON.parse(fs.readFileSync(path.join(dir, 'package.json'), 'utf8')) as Record<string, unknown>;
  } catch {
    return manifest;
  }
  manifest.entries = exportEntries(raw.exports);
  const fields = ['types', 'typings', 'main', 'module'].map((field) => raw[field]);
  for (const target of [...fields, ...manifest.entries.flat()]) {
    if (typeof target !== 'string') continue;
    const rel = declarationRel(target);
    if (rel === undefined) continue;
    manifest.named.add(rel);
    for (let parent = path.dirname(rel); parent !== '.'; parent = path.dirname(parent)) manifest.namedDirs.add(parent);
  }
  return manifest;
}

/** The source files `src/<rest>` can be, for a missing declaration `<build>/<rest>`, in the order tried. */
function sourceCandidates(rest: string): string[] {
  const kind = /\.d\.([cm]?)ts$/.exec(rest);
  if (!kind) return [];
  const base = rest.slice(0, kind.index);
  return kind[1] ? [`${base}.${kind[1]}ts`, `${base}.ts`] : [`${base}.ts`, `${base}.tsx`];
}

interface ManifestSource {
  /**
   * The source behind `real`, a declaration a workspace package names that
   * does not exist: an `exports` condition's source file, else `mapped()`
   * (the projects' output map), else `src/` beside its build folder. A
   * declaration outside the packages, or one that exists, gets `mapped()`.
   */
  sourceOf(real: string, mapped: () => string | undefined): string | undefined;
  /** Whether `real` is a missing directory inside a workspace package (its build folder). */
  isMissingDir(real: string): boolean;
}

/**
 * How a workspace package's manifest names its source when its build output
 * is absent (carrick#5554). A bundler writes the entry the manifest names
 * (`dist/index.d.ts`) where no tsconfig of the package writes it, so the
 * projects' output map misses it; the manifest and the tree say where the
 * source is. Only `packageDirs` are read (the workspace packages an install
 * links into the checkout), only for a declaration that does not exist, and
 * only to a source file that does: a built package and a package with no
 * source read as before.
 */
function manifestSource(packageDirs: readonly string[]): ManifestSource | undefined {
  if (packageDirs.length === 0) return undefined;
  const dirs = [...packageDirs].sort((a, b) => b.length - a.length);
  const manifests = new Map<string, Manifest>();
  const answers = new Map<string, string | undefined>();
  const isFile = (file: string): boolean => {
    try {
      return fs.statSync(file).isFile();
    } catch {
      return false;
    }
  };
  const packageOf = (real: string): string | undefined =>
    dirs.find((dir) => real.startsWith(dir + path.sep) && !path.relative(dir, real).split(path.sep).includes('node_modules'));
  const manifestOf = (dir: string): Manifest => {
    let manifest = manifests.get(dir);
    if (!manifest) {
      manifest = readEntryManifest(dir);
      manifests.set(dir, manifest);
    }
    return manifest;
  };
  /** Rule 1: an `exports` entry naming `rel` that also names a source file inside the package. */
  const conditionSource = (dir: string, rel: string): string | undefined => {
    for (const targets of manifestOf(dir).entries) {
      if (!targets.some((target) => declarationRel(target) === rel)) continue;
      for (const target of targets) {
        if (!TS_SOURCE.test(target) || DECLARATION.test(target)) continue;
        const source = insidePackage(target);
        if (source !== undefined && isFile(path.join(dir, source))) return path.join(dir, source);
      }
    }
    return undefined;
  };
  /** Rule 3: `src/<rest>` for `<build>/<rest>`. */
  const besideSource = (dir: string, rel: string): string | undefined => {
    const [build, ...rest] = rel.split(path.sep);
    if (rest.length === 0 || build === 'src') return undefined;
    return sourceCandidates(rest.join(path.sep))
      .map((candidate) => path.join(dir, 'src', candidate))
      .find(isFile);
  };
  return {
    sourceOf: (real, mapped) => {
      const dir = packageOf(real);
      if (!dir || isFile(real)) return mapped();
      const rel = path.relative(dir, real);
      // Only an entry the manifest names: any other missing file of the
      // package (an import of generated code) reads as before.
      if (!manifestOf(dir).named.has(rel)) return mapped();
      if (answers.has(real)) return answers.get(real);
      const source = conditionSource(dir, rel) ?? mapped() ?? besideSource(dir, rel);
      answers.set(real, source);
      return source;
    },
    isMissingDir: (real) => {
      const dir = packageOf(real);
      if (dir === undefined || !manifestOf(dir).namedDirs.has(path.relative(dir, real))) return false;
      try {
        fs.statSync(real);
        return false;
      } catch {
        return true;
      }
    },
  };
}

/**
 * The redirect for a program whose owner reaches `references` (its reference
 * closure, from `ProjectGraph.closureOf`), or `undefined` when there are none.
 * An output two of the projects write from different sources goes to the
 * first one, or, with `ambiguousUnresolved`, to neither: nothing says which
 * the entry is, so the import stays unresolved (carrick#1910).
 *
 * `workspacePackages` (real package directories) are also read through their
 * manifests (`manifestSource`, carrick#5554): a declaration one of them names
 * that does not exist maps to the source its `exports` condition names, else
 * to the projects' output map, else to `src/` beside its missing build folder.
 */
export function referenceRedirect(
  references: readonly ServiceProject[],
  repoRoot: string,
  {
    ambiguousUnresolved = false,
    workspacePackages = [],
  }: { ambiguousUnresolved?: boolean; workspacePackages?: readonly string[] } = {}
): ReferenceRedirect | undefined {
  if (references.length === 0 && workspacePackages.length === 0) return undefined;
  const realOf = realPaths();
  const ignoreCase = !ts.sys.useCaseSensitiveFileNames;
  /** Real path of an output -> its source. */
  const outputs = new Map<string, string>();
  /** Outputs two projects write from different sources (`ambiguousUnresolved`). */
  const ambiguous = new Set<string>();
  /** Real paths of the directories outputs sit in, up to their project's. */
  const outputDirs = new Set<string>();
  /** Base names of outputs and of their directories: the cheap test first. */
  const names = new Set<string>();
  const byFile = new Map<string, ts.ResolvedProjectReference>();
  for (const project of references) {
    const configFile = project.parsed.options.configFile as ts.TsConfigSourceFile | undefined;
    if (!configFile) continue;
    // Its own imports resolve under its options with TypeScript 5's defaults.
    const commandLine: ts.ParsedCommandLine = { ...project.parsed, options: sidecarCompilerOptions(project.parsed.options) };
    const reference: ts.ResolvedProjectReference = { commandLine, sourceFile: configFile };
    const projectDir = realOf(path.dirname(project.configPath));
    const layout = project.parsed.options.outFile ? undefined : declarationLayout(project.parsed, ignoreCase);
    for (const file of project.parsed.fileNames) {
      const key = path.resolve(file);
      if (!byFile.has(key)) byFile.set(key, reference);
      if (!layout || file.endsWith('.json') || DECLARATION.test(file)) continue;
      const declaration = ts.getOutputFileNames(layout, file, ignoreCase).find((out) => DECLARATION.test(out));
      if (!declaration) continue;
      const output = realOf(declaration);
      const known = outputs.get(output);
      if (known !== undefined) {
        if (ambiguousUnresolved && known !== key) ambiguous.add(output);
        continue;
      }
      outputs.set(output, key);
      names.add(path.basename(output));
      for (let dir = path.dirname(output); !outputDirs.has(dir); dir = path.dirname(dir)) {
        outputDirs.add(dir);
        names.add(path.basename(dir));
        if (dir === projectDir || path.dirname(dir) === dir) break;
      }
    }
  }
  for (const output of ambiguous) outputs.delete(output);
  const manifest = manifestSource(workspacePackages);
  const sourceOf = (file: string): string | undefined => {
    if (!DECLARATION.test(file)) return undefined;
    const mapped = (): string | undefined => (names.has(path.basename(file)) ? outputs.get(realOf(file)) : undefined);
    if (!manifest) return mapped();
    // Two projects writing this output from different sources say nothing
    // about which is the entry; the manifest's guess does not settle it.
    const real = realOf(file);
    return ambiguous.has(real) ? undefined : manifest.sourceOf(real, mapped);
  };
  const isOutputDir = (dir: string): boolean =>
    (names.has(path.basename(dir)) && outputDirs.has(realOf(dir))) || (manifest?.isMissingDir(realOf(dir)) ?? false);
  return {
    referenceFor: (containingFile) => byFile.get(path.resolve(containingFile)),
    resolutionHost: <H extends ResolutionHostLike>(host: H): H => {
      const wrapped = Object.create(host) as H;
      wrapped.fileExists = (file: string): boolean => {
        if (host.fileExists(file)) return true;
        const source = sourceOf(file);
        return source !== undefined && host.fileExists(source);
      };
      if (host.directoryExists) {
        const directoryExists = host.directoryExists.bind(host);
        wrapped.directoryExists = (dir: string): boolean => directoryExists(dir) || isOutputDir(dir);
      }
      return wrapped;
    },
    sourceAnswer: <R extends ResolvedModuleLike | undefined>(answer: R): R => {
      if (!answer) return answer;
      const source = sourceOf(answer.resolvedFileName);
      if (!source) return answer;
      const own =
        isInsideCheckout(source.replace(/\\/g, '/'), repoRoot) &&
        !source.includes(`${path.sep}node_modules${path.sep}`);
      return {
        ...answer,
        resolvedFileName: source,
        extension: path.extname(source),
        resolvedUsingTsExtension: false,
        isExternalLibraryImport: own ? false : answer.isExternalLibraryImport,
      };
    },
  };
}

/**
 * For the loader, which builds a program from one config path: the redirect
 * for that config's reference closure. A config that references nothing is
 * not parsed (`references` is never inherited through `extends`).
 */
export function referenceRedirectOf(configPath: string, repoRoot: string): ReferenceRedirect | undefined {
  const sys = boundedSys(untrustedReadBound(path.dirname(configPath)));
  const raw = ts.readConfigFile(configPath, (file) => sys.readFile(file)).config as
    | { references?: unknown }
    | undefined;
  if (!Array.isArray(raw?.references) || raw.references.length === 0) return undefined;
  let graph: ProjectGraph;
  try {
    graph = new ProjectGraph(configPath);
  } catch {
    return undefined;
  }
  return referenceRedirect(graph.closureOf(graph.named), repoRoot);
}

/**
 * The directories of the packages an install links into the checkout, as
 * seen from `fromDir`: every `node_modules/<name>` and
 * `node_modules/@scope/<name>` from `fromDir` up to the checkout root whose
 * real path is inside the checkout, under no `node_modules`, and holds a
 * `package.json`. A link that resolves to `fromDir` or above it is the
 * service itself and is left out.
 */
function linkedWorkspacePackages(fromDir: string, checkoutRoot: string): string[] {
  const root = realOf(checkoutRoot);
  const from = realOf(fromDir);
  const found = new Set<string>();
  const consider = (link: string): void => {
    let real: string;
    try {
      if (!fs.lstatSync(link).isSymbolicLink()) return;
      real = fs.realpathSync(link);
    } catch {
      return;
    }
    const rel = path.relative(root, real);
    if (rel === '' || rel.startsWith('..') || path.isAbsolute(rel)) return;
    if (rel.split(path.sep).includes('node_modules')) return;
    const toFrom = path.relative(real, from);
    if (toFrom === '' || (!toFrom.startsWith('..') && !path.isAbsolute(toFrom))) return;
    if (fs.existsSync(path.join(real, 'package.json'))) found.add(real);
  };
  const entries = (dir: string): fs.Dirent[] => {
    try {
      return fs.readdirSync(dir, { withFileTypes: true });
    } catch {
      return [];
    }
  };
  for (let dir = path.resolve(fromDir); ; dir = path.dirname(dir)) {
    const modules = path.join(dir, 'node_modules');
    for (const entry of entries(modules)) {
      if (entry.name.startsWith('.')) continue;
      const link = path.join(modules, entry.name);
      if (entry.name.startsWith('@')) {
        for (const scoped of entries(link)) consider(path.join(link, scoped.name));
      } else {
        consider(link);
      }
    }
    if (realOf(dir) === root || path.dirname(dir) === dir) break;
  }
  return [...found].sort();
}

const TSCONFIG_NAME = /^tsconfig(\..+)?\.json$/;

const projectsByPackage = new Map<string, ServiceProject[]>();

/** Every `tsconfig*.json` in `packageDir`, parsed, with the projects each references. */
function packageProjects(packageDir: string): ServiceProject[] {
  const cached = projectsByPackage.get(packageDir);
  if (cached) return cached;
  const projects = readPackageProjects(packageDir);
  projectsByPackage.set(packageDir, projects);
  return projects;
}

function readPackageProjects(packageDir: string): ServiceProject[] {
  let names: string[];
  try {
    names = fs.readdirSync(packageDir).filter((name) => TSCONFIG_NAME.test(name)).sort();
  } catch {
    return [];
  }
  const projects: ServiceProject[] = [];
  for (const name of names) {
    try {
      const graph = new ProjectGraph(path.join(packageDir, name));
      projects.push(graph.named, ...graph.closureOf(graph.named));
    } catch {
      // A config that cannot be read writes nothing anyone can follow.
    }
  }
  return projects;
}

/**
 * For the position rows' process only (carrick#1910): `referenceRedirectOf`,
 * with the projects of every workspace package the install links into the
 * checkout added to the reference closure, whether or not the config
 * references them. A package's projects are every `tsconfig*.json` in its
 * root. An output two of them write from different sources is followed to
 * neither. The same packages' manifests name the source of an entry no
 * tsconfig writes (`manifestSource`, carrick#5554). Every other program keeps `referenceRedirectOf`: infer's text is
 * the compat judge's anchor, so widening it would move verdicts.
 */
export function workspaceSourceRedirectOf(configPath: string, repoRoot: string): ReferenceRedirect | undefined {
  let references: ServiceProject[] = [];
  try {
    const graph = new ProjectGraph(configPath);
    references = graph.closureOf(graph.named);
  } catch {
    // An unreadable owner config references nothing.
  }
  const seen = new Set<string>([path.resolve(configPath), ...references.map((p) => path.resolve(p.configPath))]);
  const projects = [...references];
  const workspacePackages = linkedWorkspacePackages(path.dirname(configPath), checkoutRootOf(repoRoot));
  for (const packageDir of workspacePackages) {
    for (const project of packageProjects(packageDir)) {
      const key = path.resolve(project.configPath);
      if (seen.has(key)) continue;
      seen.add(key);
      projects.push(project);
    }
  }
  return referenceRedirect(projects, repoRoot, { ambiguousUnresolved: true, workspacePackages });
}

/**
 * For the capture's anchor program: `host` resolving every import through
 * `redirect`, with the module resolution cache it uses handed to the program.
 * A host with its own resolver and no cache makes declaration emit name a
 * transitive package through another (TS2742).
 */
export function redirectingCompilerHost(
  host: ts.CompilerHost,
  options: ts.CompilerOptions,
  redirect: ReferenceRedirect
): ts.CompilerHost {
  const resolutionHost = redirect.resolutionHost(host);
  const cache = ts.createModuleResolutionCache(
    host.getCurrentDirectory(),
    (fileName) => host.getCanonicalFileName(fileName),
    options
  );
  host.getModuleResolutionCache = () => cache;
  host.resolveModuleNameLiterals = (literals, containingFile, redirectedReference, compilerOptions, containingSourceFile) =>
    literals.map((literal) => {
      const answer = ts.resolveModuleName(
        literal.text,
        containingFile,
        compilerOptions,
        resolutionHost,
        cache,
        redirectedReference ?? redirect.referenceFor(containingFile),
        ts.getModeForUsageLocation(containingSourceFile, literal, compilerOptions)
      );
      return { ...answer, resolvedModule: redirect.sourceAnswer(answer.resolvedModule) };
    });
  return host;
}
