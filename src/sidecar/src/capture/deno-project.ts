/** Deno owns module resolution; both compiler frontends consume its graph. */
import ts from 'typescript';
import * as fs from 'node:fs';
import { realpathSync } from 'node:fs';
import * as path from 'node:path';
import { pathToFileURL, fileURLToPath } from 'node:url';
import { createHash, randomBytes } from 'node:crypto';
import { execFileSync } from 'node:child_process';
import { sidecarCompilerOptions } from './compiler-options.js';
import { rewriteSpecifiers } from './specifiers.js';
import { WriteGuard } from './guarded-fs.js';
import { toolEnv } from './tool-env.js';
import { realOf, sidecarInstallDir, untrustedTree, type ReadBound } from './checkout.js';

interface Config {
  workspace?: string[];
  compilerOptions?: Record<string, unknown>;
  exclude?: string[];
}
interface Resolution { specifier?: string; error?: string }
interface Dependency { specifier: string; code?: Resolution; type?: Resolution }
interface Module {
  specifier: string;
  local?: string;
  mediaType?: string;
  kind?: string;
  npmPackage?: string;
  error?: string;
  dependencies?: Dependency[];
  typesDependency?: { dependency: Resolution };
}
interface NpmPackage {
  name: string;
  version: string;
  dependencies: string[];
  localPath?: string;
}
interface Graph {
  version: number;
  modules: Module[];
  npmPackages?: Record<string, NpmPackage>;
  redirects?: Record<string, string>;
}
export interface DenoConfig {
  configPath: string;
  workspaceRoot: string;
  compilerOptions: Record<string, unknown>;
  exclude: string[];
}

function readConfig(file: string): Config {
  const parsed = ts.parseConfigFileTextToJson(file, fs.readFileSync(file, 'utf8'));
  if (parsed.error) throw new Error(ts.flattenDiagnosticMessageText(parsed.error.messageText, '\n'));
  return parsed.config as Config;
}

/** The package a JSR module specifier names, in the form the registry uses
 * (`@scope/name`). Both the specifier Deno records after resolution
 * (`https://jsr.io/@scope/name/1.2.3/mod.ts`) and the one an import map writes
 * (`jsr:@scope/name@1`) name it in their first two segments. Anything else —
 * a `file:` module, an `https://` module from a host that is not a package
 * registry — names no package. */
function jsrPackageName(specifier: string): string | undefined {
  const tail = /^jsr:\/{0,2}(.*)$/.exec(specifier)?.[1]
    ?? /^https:\/\/jsr\.io\/(.*)$/.exec(specifier)?.[1];
  if (!tail) return undefined;
  const [scope, name] = tail.split('/');
  if (!scope?.startsWith('@') || !name) return undefined;
  return `${scope}/${name.split('@')[0]}`;
}

/**
 * Each bare name in `compilerOptions.types` as Deno resolves it from the
 * service folder: its import map and the workspace's, a root `scopes` entry for
 * the folder, its package.json, the longest `prefix/` key. Deno is asked once,
 * from the service folder with its config, and nothing is written there. A
 * name Deno cannot resolve is kept as written, so the graph reports it.
 */
export function resolveTypeRoots(types: string[], configPath: string, serviceRoot: string): string[] {
  const bare = types.filter(spec => !/^[a-z][a-z0-9+.-]*:/i.test(spec));
  if (!bare.length) return types;
  let resolved: Record<string, string | null> = {};
  try {
    // Deno runs from the folder's real path, so the config is named by its
    // real path too, or a tree reached through a link finds no import map; the
    // answer is put back under the path the engine was given.
    const out = runDeno(['eval', '--config', realpathSync(configPath), '--node-modules-dir=none',
      'const r = {}; for (const s of JSON.parse(Deno.args[0])) { try { r[s] = import.meta.resolve(s); } catch { r[s] = null; } } console.log(JSON.stringify(r));',
      '--', JSON.stringify(bare)], realpathSync(serviceRoot));
    resolved = JSON.parse(out.trim().split('\n').pop() ?? '{}') as Record<string, string | null>;
  } catch { /* each name stays as written */ }
  const link = linkPrefix(serviceRoot);
  return types.map(spec => {
    const url = resolved[spec];
    if (!url) return spec;
    if (!link || !url.startsWith('file:')) return url;
    const file = fileURLToPath(url);
    return file.startsWith(link.real + path.sep) ? pathToFileURL(link.given + file.slice(link.real.length)).href : url;
  });
}

/** Where a folder reached through a link differs from its real path: the leading parts that differ, as given and as real. */
function linkPrefix(folder: string): { given: string; real: string } | undefined {
  const given = path.resolve(folder).split(path.sep);
  const real = realpathSync(folder).split(path.sep);
  let tail = 0;
  while (tail < given.length && tail < real.length && given[given.length - 1 - tail] === real[real.length - 1 - tail]) tail++;
  const base = (parts: string[]) => parts.slice(0, parts.length - tail).join(path.sep);
  return base(given) === base(real) ? undefined : { given: base(given), real: base(real) };
}

/** Explicit TS configs keep their existing behaviour, including mixed repos. */
export function findDenoConfig(repoRoot: string, explicit?: string): DenoConfig | undefined {
  if (explicit && !/^deno\.jsonc?$/.test(path.basename(explicit))) return undefined;
  let dir = path.resolve(repoRoot);
  const configs: { file: string; config: Config }[] = [];
  while (true) {
    const file = ['deno.json', 'deno.jsonc'].map(n => path.join(dir, n)).find(f => fs.existsSync(f));
    if (file) configs.push({ file, config: readConfig(file) });
    if (fs.existsSync(path.join(dir, '.git')) || path.dirname(dir) === dir) break;
    dir = path.dirname(dir);
  }
  if (!configs.length) return undefined;
  const nearest = configs[0];
  if (explicit && path.resolve(repoRoot, explicit) !== nearest.file) {
    throw new Error('Explicit Deno config must be the nearest deno.json or deno.jsonc for the service directory.');
  }
  const declaredWorkspace = configs.find(c => c.config.workspace?.some(member => {
    const memberRoot = path.resolve(path.dirname(c.file), member);
    const relative = path.relative(memberRoot, path.resolve(repoRoot));
    return relative === '' || (!relative.startsWith('..') && !path.isAbsolute(relative));
  }));
  if (!explicit && path.dirname(nearest.file) !== path.resolve(repoRoot) &&
      fs.existsSync(path.join(repoRoot, 'package.json')) && !declaredWorkspace) return undefined;
  const workspace = declaredWorkspace ?? nearest;
  const opts = { ...workspace.config.compilerOptions, ...nearest.config.compilerOptions };
  const typesOwner = nearest.config.compilerOptions?.types !== undefined ? nearest.file : workspace.file;
  if (Array.isArray(opts.types)) {
    opts.types = opts.types.map((spec: unknown) => typeof spec === 'string' && (spec.startsWith('.') || path.isAbsolute(spec))
      ? pathToFileURL(path.resolve(path.dirname(typesOwner), spec)).href : spec);
  }
  return {
    configPath: explicit ? path.resolve(repoRoot, explicit) : nearest.file,
    workspaceRoot: path.dirname(workspace.file),
    compilerOptions: opts,
    exclude: [...(workspace.config.exclude ?? []).map(p => path.resolve(path.dirname(workspace.file), p)),
      ...(nearest.config.exclude ?? []).map(p => path.resolve(path.dirname(nearest.file), p))],
  };
}

/**
 * `--frozen` when a `deno.lock` covers the project (the workspace root's, which
 * members share, or the service folder's own): the scan reads it and never
 * rewrites it. With none, `--frozen` refuses to create one and `deno info`
 * fails on any `npm:` import, so the graph is read with `--no-lock`: no
 * lockfile is read or written. The install step makes the same choice
 * (scripts/install-scanned-deps.sh, deno_has_lockfile).
 */
export function denoLockFlag(workspaceRoot: string, serviceRoot: string): '--frozen' | '--no-lock' {
  for (const dir of [workspaceRoot, serviceRoot]) {
    if (fs.existsSync(path.join(dir, 'deno.lock'))) return '--frozen';
  }
  return '--no-lock';
}

function runDeno(args: string[], cwd: string): string {
  try {
    return execFileSync('deno', args, {
      cwd, encoding: 'utf8', timeout: 120_000, maxBuffer: 64 * 1024 * 1024,
      stdio: ['ignore', 'pipe', 'pipe'], env: toolEnv({ DENO_NO_UPDATE_CHECK: '1' }),
    });
  } catch (err) {
    const detail = err as { stderr?: string; message?: string };
    throw new Error(`Deno type preparation failed. Install Deno on PATH and prepare the project's dependencies without lifecycle scripts before scanning. ${detail.stderr || detail.message}`);
  }
}

/**
 * The npm package directories an untrusted scan may read (carrick#4076): the
 * real path of each package's `localPath`, kept only when strictly beneath the
 * real npm cache. No cache, no roots; a package that resolves anywhere else
 * (the cache itself, a link out of it) is dropped.
 */
export function npmReadRoots(packages: Record<string, { localPath?: string }>, npmCache: string | undefined): string[] {
  if (!npmCache) return [];
  const cache = realOf(npmCache);
  const prefix = cache.endsWith(path.sep) ? cache : cache + path.sep;
  const roots = Object.values(packages).flatMap(pkg => pkg.localPath ? [realOf(pkg.localPath)] : []);
  return [...new Set(roots.filter(root => root.startsWith(prefix) && root !== cache))];
}

/** The npm cache Deno itself uses, asked from the engine's install directory
 * with no configuration, so nothing in the scanned tree can move it. */
function denoNpmCache(): string | undefined {
  try {
    const info = JSON.parse(runDeno(['info', '--json', '--no-config'], sidecarInstallDir())) as { npmCache?: unknown };
    return typeof info.npmCache === 'string' && info.npmCache !== '' ? info.npmCache : undefined;
  } catch {
    return undefined;
  }
}

/** One request's immutable graph, shared by analysis, emit and relocation. */
export class DenoProject {
  readonly cacheDir: string;
  readonly parsed: ts.ParsedCommandLine;
  readonly globals: string[];
  readonly diagnostics: string[] = [];
  readonly pinned: Record<string, string> = {};
  private readonly modules = new Map<string, Module>();
  private readonly localPaths = new Map<string, string>();
  private readonly specifiersByPath = new Map<string, string>();
  private readonly edges = new Map<string, Map<string, Resolution>>();
  private readonly redirects: Record<string, string>;
  private readonly npmPackages: Record<string, NpmPackage>;
  /** The package table indexed once (it never changes after construction), in
   * `Object.values` order: every package, those of one name, and the first
   * package at each cache directory with its place in that order. Host calls
   * run per file lookup of every program build, so none scans the table. */
  private readonly allPackages: NpmPackage[];
  private readonly packagesByName = new Map<string, NpmPackage[]>();
  private readonly packagesByDirectory = new Map<string, { pkg: NpmPackage; order: number }>();
  private readonly externalNames = new Map<string, string>();
  /** Under CARRICK_UNTRUSTED_TREE, the npm package directories this graph
   * resolved (`npmReadRoots`); empty otherwise. */
  readonly readRoots: string[];
  private bound: ReadBound | undefined;
  /** Positive answers of the recorded-edge and npm branches, kept for the
   * project's life (resolver-cache): every program rebuild asks again for each
   * import of each file, and the answers depend only on the key. Misses are
   * not kept, so a file added later still resolves, and the read bound is
   * applied after the lookup, so it is never cached. */
  private readonly answers = new Map<string, ts.ResolvedModule>();
  private readonly optionKeys = new WeakMap<ts.CompilerOptions, string>();

  constructor(readonly config: DenoConfig, readonly repoRoot: string) {
    // Named from where the service sits in its workspace, never from the
    // checkout's absolute path: the name reaches the relocated declarations,
    // so the same tree at two paths must name its folder alike (cloud#2928).
    const place = path.relative(config.workspaceRoot, path.resolve(repoRoot)).split(path.sep).join('/') || '.';
    const cache = path.join(config.workspaceRoot, '.carrick', 'deno', createHash('sha256').update(place).digest('hex').slice(0, 16));
    this.cacheDir = cache;
    // The graph root sits in the cache, beside the files Deno reads and the
    // workspace's own `.carrick/`, never inside the service: a file there
    // shows in `git status` while it exists, and the folder it leaves makes
    // the checkout look like a workspace of its own. It is written, read by
    // `deno info` and removed.
    // Each construction names its own root. Processes reading one service at
    // once share this folder; with one shared `graph.ts`, one process removed
    // it while another's `deno info` was about to read it, and that one got a
    // graph of the root alone (one module, its error), resolved most imports
    // by name and silently lost types (carrick#5441).
    const entry = path.join(cache, `graph.${process.pid}.${randomBytes(6).toString('hex')}.ts`);
    // A `.carrick/` that Carrick makes here, in a checkout it has not indexed
    // (a git worktree under another checkout, say), ignores itself the way an
    // indexed one does, so git sees nothing of it.
    const selfIgnore = path.join(config.workspaceRoot, '.carrick', '.gitignore');
    // Its cache and its graph root are the only places a Deno project writes,
    // both inside `.carrick/deno` (carrick#1748).
    const guard = WriteGuard.of({ dirs: [cache], files: [selfIgnore], protect: [repoRoot, config.workspaceRoot] });
    guard.mkdir(cache);
    if (!fs.existsSync(selfIgnore)) guard.writeFile(selfIgnore, '# Written by Carrick. Everything here is derived from your source.\n*\n');
    const raw = { ...config.compilerOptions };
    const libs = Array.isArray(raw.lib) ? raw.lib as string[] : ['deno.window'];
    const denoLibs = libs.filter(l => l.startsWith('deno.'));
    if (denoLibs.some(l => !['deno.window', 'deno.ns', 'deno.unstable'].includes(l))) {
      throw new Error(`Unsupported Deno type libraries: ${denoLibs.join(', ')}. Supported runtime scopes are deno.window and deno.ns.`);
    }
    delete raw.types;
    delete raw.jsxImportSourceTypes;
    const runtime = denoLibs.includes('deno.window');
    this.parsed = ts.parseJsonConfigFileContent({
      compilerOptions: {
        target: 'ESNext', module: 'ESNext', moduleResolution: 'Bundler', strict: true,
        allowJs: true, checkJs: false, skipLibCheck: true, resolveJsonModule: true,
        ...raw, lib: ['esnext', ...libs.filter(l => !l.startsWith('deno.'))],
        allowImportingTsExtensions: true, noEmit: true,
      },
      include: ['**/*.ts', '**/*.tsx', '**/*.mts', '**/*.cts', '**/*.js', '**/*.jsx'],
      exclude: ['**/node_modules/**', '**/.git/**', '**/.carrick/**', '**/dist/**', '**/.vite/**', ...config.exclude],
    }, ts.sys, repoRoot);
    this.parsed.options.rootDir = config.workspaceRoot;
    this.globals = [];
    if (denoLibs.length) {
      const declarations = runDeno(['types'], repoRoot);
      // deno types concatenates its libs, leaving references to Deno-only lib
      // names that stock TypeScript cannot load. The declarations themselves
      // come unchanged from the installed compiler; no ambient stand-ins.
      let text = declarations.replace(/^\/\/\/\s*<reference\s+(?:no-default-lib="true"|lib="deno\.[^"]+")\s*\/>\s*$/gm, '');
      if (!runtime) {
        const source = ts.createSourceFile('runtime.d.ts', text, ts.ScriptTarget.Latest, true);
        text = source.statements.filter(s =>
          (ts.isModuleDeclaration(s) && (s.name.text === 'Deno' || denoLibs.includes('deno.unstable'))) ||
          (ts.isInterfaceDeclaration(s) && s.name.text === 'ImportMeta')
        ).map(s => s.getFullText(source)).join('\n');
      }
      const globalPath = path.join(cache, 'runtime.d.ts');
      guard.replaceFile(globalPath, text);
      this.globals.push(globalPath);
    }
    const roots = this.parsed.fileNames.map(f => pathToFileURL(f).href);
    // The graph root sits outside the service, so a bare name is resolved
    // here by Deno from the service folder, not by the entry's own scope.
    const declared = config.compilerOptions.types;
    const extraTypes = Array.isArray(declared)
      ? resolveTypeRoots(declared.filter((t): t is string => typeof t === 'string'), config.configPath, repoRoot)
      : undefined;
    if (extraTypes) roots.push(...extraTypes);
    guard.writeFile(entry, roots.map(s => `import ${JSON.stringify(s)};`).join('\n'));
    let graph: Graph;
    try {
      graph = JSON.parse(runDeno(['info', '--json', denoLockFlag(config.workspaceRoot, repoRoot), '--allow-import', '--node-modules-dir=none', '--config', config.configPath, entry], repoRoot)) as Graph;
    } finally { guard.remove(entry); }
    if (!Array.isArray(graph.modules)) throw new Error('Unsupported deno info JSON: missing modules array');
    this.redirects = graph.redirects ?? {};
    this.npmPackages = graph.npmPackages ?? {};
    for (const [id, pkg] of Object.entries(this.npmPackages)) {
      if (!pkg.localPath) {
        throw new Error(`Deno npm graph lacks localPath for ${id}. Use Deno 2.9.4 and run deno install --frozen --node-modules-dir=none before scanning.`);
      }
    }
    this.allPackages = Object.values(this.npmPackages);
    this.allPackages.forEach((pkg, order) => {
      const named = this.packagesByName.get(pkg.name);
      if (named) named.push(pkg); else this.packagesByName.set(pkg.name, [pkg]);
      if (pkg.localPath && !this.packagesByDirectory.has(pkg.localPath)) this.packagesByDirectory.set(pkg.localPath, { pkg, order });
    });
    this.readRoots = untrustedTree() ? npmReadRoots(this.npmPackages, denoNpmCache()) : [];
    for (const module of graph.modules) {
      this.modules.set(module.specifier, module);
      if (module.error) this.diagnostics.push(`${module.specifier}: ${module.error}`);
      if (!module.local) continue;
      let local = module.local;
      if (!module.specifier.startsWith('file:')) {
        const extensions: Record<string, string> = { TypeScript: '.ts', Tsx: '.tsx', JavaScript: '.js', Mjs: '.js', Jsx: '.jsx', Dts: '.d.ts', Json: '.json', Mts: '.mts', Cts: '.cts' };
        const extension = extensions[module.mediaType ?? ''];
        if (!extension) { this.diagnostics.push(`${module.specifier}: unsupported media type ${module.mediaType}`); continue; }
        local = path.join(cache, 'remote', createHash('sha256').update(module.specifier).digest('hex') + extension);
        guard.mkdir(path.dirname(local));
        guard.replaceWithCopy(module.local, local);
      }
      this.localPaths.set(module.specifier, path.resolve(local));
      this.specifiersByPath.set(path.resolve(local), module.specifier);
    }
    for (const module of graph.modules) {
      const local = this.localPaths.get(module.specifier);
      if (!local) continue;
      const edges = new Map<string, Resolution>();
      for (const dep of module.dependencies ?? []) {
        const target = dep.type ?? dep.code;
        if (target) edges.set(dep.specifier, target);
        if (target?.error) this.diagnostics.push(`${module.specifier}: ${dep.specifier}: ${target.error}`);
      }
      this.edges.set(local, edges);
    }
    // Deno's extra type roots must participate in both compiler programs.
    const entryModule = this.modules.get(pathToFileURL(entry).href);
    for (const dep of entryModule?.dependencies ?? []) {
      if (extraTypes?.includes(dep.specifier)) {
        const local = this.targetPath(dep.type ?? dep.code);
        if (local) this.globals.push(local);
      }
    }
    guard.replaceFile(path.join(cache, 'resolution-diagnostics.json'), JSON.stringify(this.diagnostics, null, 2));
    this.parsed.fileNames.push(...this.globals);
  }

  private targetPath(resolution?: Resolution, from = this.repoRoot): string | undefined {
    if (!resolution?.specifier || resolution.error) return undefined;
    let spec = resolution.specifier;
    const seen = new Set<string>();
    while (!seen.has(spec)) {
      seen.add(spec);
      const next = this.redirects[spec] ?? this.modules.get(spec)?.typesDependency?.dependency.specifier;
      if (!next) break;
      spec = next;
    }
    const npm = this.modules.get(spec)?.npmPackage;
    if (npm) {
      const pkg = this.npmPackages[npm];
      const suffix = /^npm:\/?(?:@[^/]+\/[^/@]+|[^/@]+)@[^/]+(.*)$/.exec(spec)?.[1] ?? '';
      if (pkg?.localPath && !fs.existsSync(path.join(pkg.localPath, 'package.json'))) {
        const diagnostic = `Deno npm dependency ${npm} is not cached; run deno install --frozen --node-modules-dir=none.`;
        if (!this.diagnostics.includes(diagnostic)) this.diagnostics.push(diagnostic);
        return undefined;
      }
      return pkg && this.resolveNpm(pkg.name + suffix, from, this.parsed.options, pkg)?.resolvedFileName;
    }
    return this.localPaths.get(spec) ?? (spec.startsWith('file:') ? fileURLToPath(spec) : undefined);
  }

  /** The read bound of whoever owns the compiler this graph resolves for (the
   * loader's, or a capture's with its stub dirs), so `resolve` never hands it
   * a file it would refuse (carrick#4076). */
  bindReadBound(bound: ReadBound | undefined): void {
    this.bound = bound;
  }

  get readBound(): ReadBound | undefined {
    return this.bound;
  }

  /** A file the bound refuses resolves to nothing, so the import reads as
   * missing (`any`) instead of failing the whole program. */
  resolve(spec: string, from: string, options: ts.CompilerOptions, host: ts.ModuleResolutionHost = ts.sys): ts.ResolvedModule | undefined {
    const resolved = this.resolveUnbounded(spec, from, options, host);
    return resolved && this.bound && !this.bound.allows(resolved.resolvedFileName) ? undefined : resolved;
  }

  private resolveUnbounded(spec: string, from: string, options: ts.CompilerOptions, host: ts.ModuleResolutionHost): ts.ResolvedModule | undefined {
    const key = `${this.optionsKey(options)}\0${from}\0${spec}`;
    const kept = this.answers.get(key);
    if (kept) return kept;
    const edge = this.edges.get(path.resolve(from))?.get(spec);
    if (edge) {
      const target = this.targetPath(edge, from);
      if (!target || !fs.existsSync(target)) return undefined;
      if (!/\.(?:[cm]?tsx?|jsx?|json)$/i.test(target)) return undefined;
      const answer = { resolvedFileName: target, isExternalLibraryImport: this.isNpmFile(target) };
      this.answers.set(key, answer);
      return answer;
    }
    // Generated capture imports and the internals of installed npm packages
    // use TypeScript resolution. Recorded failed Deno edges never fall back.
    const npm = this.resolveNpm(spec, from, options);
    if (npm) {
      this.answers.set(key, npm);
      return npm;
    }
    return ts.resolveModuleName(spec, from, options, host).resolvedModule;
  }

  /** Each rebuild passes a new options object, so the key is the options'
   * resolution-relevant values (TypeScript's own key for its resolution
   * caches), read once per object. Both names are exported but untyped. */
  private optionsKey(options: ts.CompilerOptions): string {
    let key = this.optionKeys.get(options);
    if (key === undefined) {
      const api = ts as unknown as { getKeyForCompilerOptions(o: ts.CompilerOptions, d: readonly unknown[]): string; moduleResolutionOptionDeclarations: readonly unknown[] };
      key = api.getKeyForCompilerOptions(options, api.moduleResolutionOptionDeclarations);
      this.optionKeys.set(options, key);
    }
    return key;
  }

  private npmOwner(file: string): NpmPackage | undefined {
    const target = path.normalize(file);
    // The first package in table order whose directory is the file or one of
    // its ancestors; directories nest only in odd graphs, but the order rule
    // is kept.
    let best = this.packagesByDirectory.get(target);
    for (let dir = path.dirname(target); ; dir = path.dirname(dir)) {
      const hit = this.packagesByDirectory.get(dir);
      if (hit && (!best || hit.order < best.order)) best = hit;
      if (path.dirname(dir) === dir) break;
    }
    return best?.pkg;
  }

  /** Which registry package a resolved file belongs to (carrick#1260).
   *
   * The inverse of resolution, and the only answer available for a Deno
   * project: nothing it resolves sits under `node_modules`, so reading a
   * package name off the path cannot work. An npm dependency is owned by the
   * graph entry whose cache directory contains the file; a JSR one is named by
   * its own specifier, since its cached copy is content-addressed and carries
   * no identity. A file the workspace itself owns belongs to no package and
   * answers nothing, exactly as a workspace-declared type does under Node. */
  packageOf(file: string): string | undefined {
    const resolved = path.resolve(file);
    const owner = this.npmOwner(resolved);
    if (owner) return owner.name;
    const specifier = this.specifiersByPath.get(resolved);
    return specifier ? jsrPackageName(specifier) : undefined;
  }

  /** The npm package directory a resolved file lies in, and the package's
   * name: its cache directory, which carries no `node_modules` segment, so
   * only the graph can say where the package starts (carrick#2599). */
  packageDirectoryOf(file: string): { directory: string; name: string } | undefined {
    const owner = this.npmOwner(path.resolve(file));
    return owner?.localPath ? { directory: owner.localPath, name: owner.name } : undefined;
  }

  private isNpmFile(file: string): boolean {
    return !!this.npmOwner(file) || file.split(path.sep).includes('node_modules');
  }

  /** Let TypeScript interpret real package exports/types using Deno's exact
   * dependency graph. Only the resolution host sees virtual node_modules;
   * every returned source path points at the existing Deno cache. */
  private resolveNpm(spec: string, from: string, options: ts.CompilerOptions, exact?: NpmPackage): ts.ResolvedModuleFull | undefined {
    if (spec.startsWith('.') || path.isAbsolute(spec)) return undefined;
    const name = spec.startsWith('@') ? spec.split('/').slice(0, 2).join('/') : spec.split('/')[0];
    const owner = this.npmOwner(from);
    const candidates = exact ? [exact] : owner
      ? [owner, ...owner.dependencies.map(id => this.npmPackages[id]).filter((pkg): pkg is NpmPackage => !!pkg)]
      : this.allPackages;
    const matches = candidates === this.allPackages ? this.packagesByName.get(name) ?? [] : candidates.filter(pkg => pkg.name === name);
    // Never select an arbitrary version outside a recorded graph edge.
    const pkg = matches.length === 1 ? matches[0] : matches.find(p => p.version === this.pinned[name]);
    if (!pkg?.localPath) return undefined;
    const virtualRoot = path.join(this.cacheDir, 'npm-resolution');
    const scopedTypes = [...(this.edges.get(path.resolve(from))?.values() ?? [])].flatMap(edge => {
      let specifier = edge.specifier;
      const seen = new Set<string>();
      while (specifier && this.redirects[specifier] && !seen.has(specifier)) {
        seen.add(specifier);
        specifier = this.redirects[specifier];
      }
      const id = specifier && this.modules.get(specifier)?.npmPackage;
      return id && this.npmPackages[id] ? [this.npmPackages[id]] : [];
    });
    const virtualModules = path.join(virtualRoot, 'node_modules');
    const actual = (file: string): string => {
      if (!file.startsWith(virtualModules + path.sep)) return file;
      const relative = file.slice(virtualModules.length + 1).split(path.sep);
      const packageName = relative.slice(0, relative[0].startsWith('@') ? 2 : 1).join('/');
      const alternatives = this.packagesByName.get(packageName) ?? [];
      const selected = packageName === name ? pkg : scopedTypes.find(p => p.name === packageName)
        ?? (owner ? candidates.find(p => p.name === packageName) : undefined)
        ?? alternatives.find(p => p.version === this.pinned[packageName])
        ?? (alternatives.length === 1 ? alternatives[0] : undefined);
      return selected?.localPath ? path.join(selected.localPath, ...relative.slice(packageName.startsWith('@') ? 2 : 1)) : file;
    };
    const host: ts.ModuleResolutionHost = {
      fileExists: file => ts.sys.fileExists(actual(file)),
      readFile: file => ts.sys.readFile(actual(file)),
      directoryExists: dir => dir === virtualRoot || dir === virtualModules || dir === path.join(virtualModules, '@types') || ts.sys.directoryExists(actual(dir)),
      realpath: file => actual(file),
      getCurrentDirectory: () => virtualRoot,
    };
    const result = ts.resolveModuleName(spec, path.join(virtualRoot, 'entry.ts'), options, host).resolvedModule;
    return result && { ...result, resolvedFileName: actual(result.resolvedFileName), isExternalLibraryImport: true };
  }

  host(options: ts.CompilerOptions): ts.CompilerHost {
    const host = ts.createCompilerHost(options);
    host.resolveModuleNames = (names, from) => names.map(name => this.resolve(name, from, options, host));
    host.resolveTypeReferenceDirectives = (names, from) => names.map(name =>
      this.resolveTypeReference(typeof name === 'string' ? name : name.fileName, from, options, host));
    return host;
  }

  resolveTypeReference(spec: string, from: string, options: ts.CompilerOptions, host: ts.ModuleResolutionHost = ts.sys): ts.ResolvedTypeReferenceDirective | undefined {
    if (this.edges.get(path.resolve(from))?.has(spec)) {
      const resolved = this.resolve(spec, from, options, host);
      return resolved ? { resolvedFileName: resolved.resolvedFileName, primary: true } : undefined;
    }
    return ts.resolveTypeReferenceDirective(spec, from, options, host).resolvedTypeReferenceDirective;
  }

  /** Turn a Deno npm alias into its real package export, with the exact pin. */
  private externalName(spec: string, target: string, from: string): string | undefined {
    const key = `${spec}\0${target}`;
    if (this.externalNames.has(key)) return this.externalNames.get(key);
    let dir = path.dirname(target);
    while (this.isNpmFile(dir)) {
      const file = path.join(dir, 'package.json');
      if (fs.existsSync(file)) {
        const pkg = JSON.parse(fs.readFileSync(file, 'utf8')) as { name?: string; version?: string; exports?: unknown };
        if (pkg.name && pkg.version) {
          if (this.pinned[pkg.name] && this.pinned[pkg.name] !== pkg.version) {
            throw new Error(`Deno capture references multiple versions of ${pkg.name}; a single stub dependency cannot preserve both ${this.pinned[pkg.name]} and ${pkg.version}.`);
          }
          this.pinned[pkg.name] = pkg.version;
          // DefinitelyTyped declarations keep their public runtime specifier;
          // importing @types/foo directly is rejected by TypeScript (TS6137).
          if (pkg.name.startsWith('@types/')) {
            const publicName = pkg.name.slice('@types/'.length).replace(/^([^_]+)__/, '@$1/');
            let code = this.edges.get(path.resolve(from))?.get(spec)?.specifier;
            const seen = new Set<string>();
            while (code && this.redirects[code] && !seen.has(code)) {
              seen.add(code);
              code = this.redirects[code];
            }
            const id = code && this.modules.get(code)?.npmPackage;
            const runtimePackage = id && this.npmPackages[id];
            if (runtimePackage && runtimePackage.name === publicName) {
              if (this.pinned[publicName] && this.pinned[publicName] !== runtimePackage.version) {
                throw new Error(`Deno capture references multiple versions of ${publicName}.`);
              }
              this.pinned[publicName] = runtimePackage.version;
            }
            const suffix = (code && /^npm:\/?(?:@[^/]+\/[^/@]+|[^/@]+)@[^/]+(.*)$/.exec(code)?.[1])
              || (spec.startsWith(publicName + '/') ? spec.slice(publicName.length) : '');
            return publicName + suffix;
          }
          const plain = spec.replace(/^npm:/, '').replace(/(@[^/]+\/[^/@]+|^[^/@]+)@[^/]+/, '$1');
          let result: string | undefined;
          if (plain === pkg.name || plain.startsWith(`${pkg.name}/`)) result = plain;
          else {
            const relative = './' + path.relative(dir, target).split(path.sep).join('/');
            const contains = (value: unknown): boolean => typeof value === 'string' ? value === relative : !!value && typeof value === 'object' && Object.values(value).some(contains);
            if (pkg.exports && typeof pkg.exports === 'object') {
              for (const [entry, value] of Object.entries(pkg.exports)) {
                if (entry.startsWith('.') && contains(value)) result = pkg.name + (entry === '.' ? '' : entry.slice(1));
              }
            }
            if (!result && contains(pkg.exports)) result = pkg.name;
          }
          if (result) this.externalNames.set(key, result);
          return result;
        }
      }
      dir = path.dirname(dir);
    }
    return undefined;
  }

  /** Relocate Deno's per-file resolutions into the portable declaration tree. */
  rewrite(guard: WriteGuard, typesDir: string, files: string[], sourceByEmitted: Map<string, string>): number {
    let count = 0;
    const emittedBySource = new Map([...sourceByEmitted].map(([rel, source]) => [path.resolve(source), rel]));
    for (const rel of files) {
      const from = sourceByEmitted.get(rel);
      if (!from) continue;
      const file = path.join(typesDir, rel);
      const result = rewriteSpecifiers(fs.readFileSync(file, 'utf8'), spec => {
        const target = this.resolve(spec, from, this.parsed.options)?.resolvedFileName;
        if (!target) return undefined;
        if (this.isNpmFile(target)) return this.externalName(spec, target, from);
        const dest = emittedBySource.get(path.resolve(target));
        if (!dest) return undefined;
        let relative = path.posix.relative(path.posix.dirname(rel), dest).replace(/\.d\.(ts|mts|cts)$/, '');
        if (!relative.startsWith('.')) relative = './' + relative;
        return relative;
      });
      if (result.rewrites) guard.writeFile(file, result.text);
      count += result.rewrites;
    }
    const runtime = this.globals.find(file => path.basename(file) === 'runtime.d.ts');
    const runtimeRel = runtime && emittedBySource.get(path.resolve(runtime));
    if (runtimeRel) isolateRuntime(guard, typesDir, files, runtimeRel);
    const references = this.globals.filter(file => file !== runtime)
      .map(file => emittedBySource.get(path.resolve(file)))
      .filter((file): file is string => file !== undefined)
      .map(file => `/// <reference path=${JSON.stringify('./' + file)} />`);
    if (references.length) {
      const surface = path.join(typesDir, 'surface.d.ts');
      guard.writeFile(surface, references.join('\n') + '\n' + fs.readFileSync(surface, 'utf8'));
    }
    return count;
  }
}

/** Runtime declarations belong to their producer, not the checker's globals. */
function isolateRuntime(guard: WriteGuard, typesDir: string, files: string[], runtimeRel: string): void {
  const runtimePath = path.join(typesDir, runtimeRel);
  const program = ts.createProgram(files.map(file => path.join(typesDir, file)), sidecarCompilerOptions({
    strict: true, skipLibCheck: true, target: ts.ScriptTarget.ESNext,
    module: ts.ModuleKind.ESNext, moduleResolution: ts.ModuleResolutionKind.Bundler,
    types: [],
  }));
  const checker = program.getTypeChecker();
  const runtime = program.getSourceFile(runtimePath)!;
  const retained = new Set<ts.Statement>();
  const pending: ts.Statement[] = [];
  const retainSymbol = (node: ts.Node): void => {
    if (ts.isIdentifier(node) && ts.isQualifiedName(node.parent) && node.parent.left === node) return;
    const symbol = checker.getSymbolAtLocation(node);
    // Runtime additions to standard library interfaces retain the compiler's
    // merged standard type; they cannot become a standalone shadow interface.
    if (symbol?.declarations?.some(d => program.isSourceFileDefaultLibrary(d.getSourceFile()))) return;
    for (const declaration of symbol?.declarations ?? []) {
      if (declaration.getSourceFile() !== runtime) continue;
      let statement: ts.Node = declaration;
      while (statement.parent && !ts.isSourceFile(statement.parent) && !ts.isModuleBlock(statement.parent)) statement = statement.parent;
      if (ts.isStatement(statement) && !retained.has(statement)) {
        retained.add(statement);
        pending.push(statement);
      }
    }
  };
  for (const rel of files) {
    if (rel === runtimeRel) continue;
    const file = path.join(typesDir, rel);
    const source = program.getSourceFile(file);
    if (!source) continue;
    let specifier = path.posix.relative(path.posix.dirname(rel), runtimeRel).replace(/\.d\.ts$/, '');
    if (!specifier.startsWith('.')) specifier = './' + specifier;
    const edits: { start: number; end: number; text: string }[] = [];
    const visit = (node: ts.Node): void => {
      if (ts.isIdentifier(node) || ts.isQualifiedName(node)) retainSymbol(node);
      if (ts.isIdentifier(node)) {
        const symbol = checker.getSymbolAtLocation(node);
        const declarations = symbol?.declarations;
        if (declarations?.some(d => d.getSourceFile() === runtime) &&
            !declarations.some(d => program.isSourceFileDefaultLibrary(d.getSourceFile())) &&
            // Only a type's root identifier, never a property or a declaration.
            ((ts.isTypeReferenceNode(node.parent) && node.parent.typeName === node) ||
             (ts.isQualifiedName(node.parent) && node.parent.left === node) ||
             (ts.isTypeQueryNode(node.parent) && node.parent.exprName === node))) {
          edits.push({ start: node.getStart(source), end: node.getEnd(), text: `import(${JSON.stringify(specifier)}).${node.text}` });
        }
      }
      ts.forEachChild(node, visit);
    };
    visit(source);
    let text = source.text;
    for (const edit of edits.sort((a, b) => b.start - a.start)) text = text.slice(0, edit.start) + edit.text + text.slice(edit.end);
    if (edits.length) guard.writeFile(file, text);
  }
  while (pending.length) {
    const visit = (node: ts.Node): void => {
      if (ts.isIdentifier(node) || ts.isQualifiedName(node)) retainSymbol(node);
      ts.forEachChild(node, visit);
    };
    visit(pending.pop()!);
  }
  const prune = (statement: ts.Statement): ts.Statement | undefined => {
    if (ts.isModuleDeclaration(statement) && statement.body && ts.isModuleBlock(statement.body)) {
      const children = statement.body.statements.map(prune).filter((s): s is ts.Statement => s !== undefined);
      if (!children.length && !retained.has(statement)) return undefined;
      return ts.factory.updateModuleDeclaration(statement, statement.modifiers, statement.name,
        ts.factory.updateModuleBlock(statement.body, children));
    }
    return retained.has(statement) ? statement : undefined;
  };
  const statements = runtime.statements.map(prune).filter((s): s is ts.Statement => s !== undefined);
  const names = new Set<string>();
  for (const statement of statements) {
    if (ts.isVariableStatement(statement)) {
      for (const declaration of statement.declarationList.declarations) {
        if (ts.isIdentifier(declaration.name)) names.add(declaration.name.text);
      }
    } else if ((ts.isInterfaceDeclaration(statement) || ts.isTypeAliasDeclaration(statement) ||
                ts.isModuleDeclaration(statement) || ts.isClassDeclaration(statement) ||
                ts.isFunctionDeclaration(statement) || ts.isEnumDeclaration(statement)) && statement.name && ts.isIdentifier(statement.name)) {
      names.add(statement.name.text);
    }
  }
  const text = ts.createPrinter().printFile(ts.factory.updateSourceFile(runtime, statements));
  guard.writeFile(runtimePath, '// Runtime declarations from deno types. Copyright the Deno authors. MIT license.\n/// <reference lib="esnext" />\n' + text + `\nexport { ${[...names].sort().join(', ')} };\n`);
}
