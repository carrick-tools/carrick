/**
 * Which project types a file of a service whose tsconfig references others
 * (carrick#1604).
 *
 * A "solution" tsconfig (`"files": []` plus `references`) carries no compiler
 * options: they live in the projects it references. Parsing the named file
 * alone typed every file with none, so `customConditions`, `paths` and the
 * module resolution mode never applied and workspace imports fell through to
 * unbuilt output.
 *
 * TypeScript's editor answers "which project types this file" by searching
 * the named config, then its references depth-first in declared order, for
 * the first project that lists the file and is not a project one of whose
 * own references lists it too (tsserver's default-project rule, carrick#2418:
 * a file a referenced project lists is that project's source, so a solution
 * config whose default include lists every file owns none of them). That
 * project is the file's owner here too, and a file is only ever typed under
 * its owner's options: the loader builds one program per owner it is asked
 * about, and the capture types each anchor in its owner's program. A file no
 * reachable project owns is owned by the named config, which is how it was
 * typed before references were read.
 */

import * as path from 'node:path';
import ts from 'typescript';
import { boundedSys, realOf, untrustedReadBound } from './checkout.js';

/** One parsed tsconfig. */
export interface ServiceProject {
  /** Absolute path of the config file the options came from. */
  configPath: string;
  parsed: ts.ParsedCommandLine;
}

/** Parse one config; throws on a file that cannot be read or parsed. */
function parseConfig(
  configPath: string,
  extendedConfigCache: Map<string, ts.ExtendedConfigCacheEntry>
): ServiceProject {
  const host: ts.ParseConfigFileHost = {
    ...boundedSys(untrustedReadBound(path.dirname(configPath))),
    onUnRecoverableConfigFileDiagnostic: (d) => {
      throw new Error(ts.flattenDiagnosticMessageText(d.messageText, '\n'));
    },
  };
  const parsed = ts.getParsedCommandLineOfConfigFile(configPath, {}, host, extendedConfigCache);
  if (!parsed) throw new Error(`failed to parse ${configPath}`);
  return { configPath: path.resolve(configPath), parsed };
}

const fileKey = (file: string): string => path.resolve(file);

/** A project reached from the named config, with the files it lists. */
interface Reached {
  project: ServiceProject;
  files: Set<string>;
}

/**
 * The projects a named config reaches and the owner of each file among them.
 * References are read on the first question about a file, and never for a
 * named config that references nothing, which costs one parse, as before.
 */
export class ProjectGraph {
  readonly named: ServiceProject;
  /** References that could not be read, one line each. */
  readonly diagnostics: string[] = [];
  private readonly extendedConfigCache = new Map<string, ts.ExtendedConfigCacheEntry>();
  private walked: Reached[] | undefined;
  private readonly namedFiles: Set<string>;
  private readonly closures = new Map<ServiceProject, Reached[]>();
  private readonly importClosures = new Map<ServiceProject, Set<string>>();

  /** Throws when the named config cannot be read, as a bare parse would. */
  constructor(configPath: string) {
    this.named = parseConfig(configPath, this.extendedConfigCache);
    this.namedFiles = new Set(this.named.parsed.fileNames.map(fileKey));
  }

  /** Whether the named config references other projects at all. */
  get hasReferences(): boolean {
    return (this.named.parsed.projectReferences?.length ?? 0) > 0;
  }

  /**
   * The project that owns `file`: the first in search order (the named
   * config, then its references depth-first in declared order; a config
   * reached twice is visited once) that lists it while no project in its own
   * reference closure lists it. A file outside the named config's directory
   * that no project lists is the first project's whose sources reach it by
   * import (`importingOwnerOf`, carrick#5610). The named config otherwise.
   */
  ownerOf(file: string): ServiceProject {
    if (!this.hasReferences) return this.named;
    return this.listingOwnerOf(file) ?? this.importingOwnerOf(file) ?? this.named;
  }

  /**
   * The project a file outside the named config's directory (a sibling
   * package's) is typed under when no project lists it (carrick#5610): the
   * first in search order whose listed files import it, directly or through
   * other unlisted files, as the repo's own build types it. A file a
   * project's references list is that reference's, so the walk does not
   * cross into it. Undefined for a file inside the directory (the per-file
   * rule, `GoverningConfigs`, decides those) and for one nothing reaches.
   *
   * Without this, such a file was typed under the named config, which for a
   * solution config states no options at all: a schema type read there under
   * no `strictNullChecks` printed every member optional.
   */
  importingOwnerOf(file: string): ServiceProject | undefined {
    if (!this.hasReferences) return undefined;
    const key = fileKey(file);
    const from = path.relative(path.dirname(this.named.configPath), key);
    if (!from.startsWith('..') && !path.isAbsolute(from)) return undefined;
    const real = realOf(key);
    return this.projects().find((entry) => entry.files.size > 0 && this.importClosure(entry).has(real))?.project;
  }

  /**
   * The real paths of the files `entry`'s listed files reach by import,
   * without crossing into a referenced project's. Real paths, because the
   * compiler resolves a linked package to its real path.
   */
  private importClosure(entry: Reached): Set<string> {
    let reached = this.importClosures.get(entry.project);
    if (reached) return reached;
    const referenced = new Set<string>();
    for (const reference of this.closure(entry.project)) for (const f of reference.files) referenced.add(realOf(f));
    const options = entry.project.parsed.options;
    const host = boundedSys(untrustedReadBound(path.dirname(entry.project.configPath)));
    const cache = ts.createModuleResolutionCache(path.dirname(entry.project.configPath), (f) => f, options);
    reached = new Set<string>();
    const queue = [...entry.files].map(realOf);
    while (queue.length > 0) {
      const current = queue.pop()!;
      if (reached.has(current)) continue;
      reached.add(current);
      const text = host.readFile(current);
      if (text === undefined) continue;
      const mode = ts.getImpliedNodeFormatForFile(current, cache.getPackageJsonInfoCache(), host, options);
      for (const imported of ts.preProcessFile(text, true, true).importedFiles) {
        const resolved = ts.resolveModuleName(imported.fileName, current, options, host, cache, undefined, mode)
          .resolvedModule;
        // A workspace package linked into `node_modules` resolves to its real
        // source path and is walked; an installed package's file is not. The
        // compiler marks both as external libraries, so the path decides.
        if (!resolved || resolved.resolvedFileName.includes('/node_modules/')) continue;
        const target = realOf(resolved.resolvedFileName);
        if (!reached.has(target) && !referenced.has(target)) queue.push(target);
      }
    }
    this.importClosures.set(entry.project, reached);
    return reached;
  }

  /**
   * `ownerOf` when some project in the graph lists `file`, the named config
   * included; undefined when none does (carrick#3497: a config that lists a
   * file nowhere is passed over for one further up).
   */
  listingOwnerOf(file: string): ServiceProject | undefined {
    const key = fileKey(file);
    if (!this.hasReferences) return this.namedFiles.has(key) ? this.named : undefined;
    const owner = this.projects().find(
      (entry) => entry.files.has(key) && !this.closure(entry.project).some((reached) => reached.files.has(key))
    );
    return owner?.project;
  }

  /**
   * Every project `project` reaches through its references, transitively,
   * depth-first in declared order, without itself. Only projects this graph
   * reached from the named config are known, which is every one a project
   * the graph holds can reach.
   */
  closureOf(project: ServiceProject): ServiceProject[] {
    return this.hasReferences ? this.closure(project).map((reached) => reached.project) : [];
  }

  private closure(project: ServiceProject): Reached[] {
    let found = this.closures.get(project);
    if (found) return found;
    const byPath = new Map(this.projects().map((entry) => [entry.project.configPath, entry]));
    const seen = new Set<string>([project.configPath]);
    found = [];
    const visit = (from: ServiceProject): void => {
      for (const reference of from.parsed.projectReferences ?? []) {
        const referencePath = path.resolve(ts.resolveProjectReferencePath(reference));
        if (seen.has(referencePath)) continue;
        seen.add(referencePath);
        const entry = byPath.get(referencePath);
        if (!entry) continue;
        found!.push(entry);
        visit(entry.project);
      }
    };
    visit(project);
    this.closures.set(project, found);
    return found;
  }

  /**
   * The projects that own at least one file (`ownerOf`), in search order,
   * less any whose options are alike to an earlier one's (`emitsAlike`): one
   * per way the service's files are typed. The named config alone where no
   * project owns a file, and for a config that references nothing.
   */
  owners(): ServiceProject[] {
    if (!this.hasReferences) return [this.named];
    const owning = new Set<ServiceProject>();
    for (const entry of this.projects()) {
      for (const file of entry.files) {
        const owner = this.listingOwnerOf(file);
        if (owner) owning.add(owner);
      }
    }
    const kept: ServiceProject[] = [];
    for (const { project } of this.projects()) {
      if (owning.has(project) && !kept.some((earlier) => emitsAlike(earlier, project))) kept.push(project);
    }
    return kept.length > 0 ? kept : [this.named];
  }

  /** Position in search order, 0 for the named config. */
  rank(project: ServiceProject): number {
    if (project === this.named) return 0;
    const index = this.projects().findIndex((entry) => entry.project === project);
    return index === -1 ? Number.MAX_SAFE_INTEGER : index;
  }

  private projects(): Reached[] {
    if (this.walked) return this.walked;
    const visited = new Set<string>([this.named.configPath]);
    const order: Reached[] = [];
    const visit = (project: ServiceProject, files: Set<string>): void => {
      order.push({ project, files });
      for (const reference of project.parsed.projectReferences ?? []) {
        const referencePath = path.resolve(ts.resolveProjectReferencePath(reference));
        if (visited.has(referencePath)) continue;
        visited.add(referencePath);
        let child: ServiceProject;
        try {
          child = parseConfig(referencePath, this.extendedConfigCache);
        } catch (err) {
          this.diagnostics.push(
            `referenced tsconfig ${referencePath} (from ${project.configPath}) could not be read and was skipped: ` +
              (err instanceof Error ? err.message : String(err))
          );
          continue;
        }
        visit(child, new Set(child.parsed.fileNames.map(fileKey)));
      }
    };
    visit(this.named, this.namedFiles);
    this.walked = order;
    return order;
  }
}

/**
 * For the loader: the config each file of the service is typed under. The
 * returned function gives the owner's config path for a file, and the named
 * config for no file; a reference that cannot be read goes to `report`. A named config that references nothing is not parsed
 * here (`references` is never inherited through `extends`), so the function
 * answers the named path for every file and the common case costs nothing.
 */
export function serviceConfigPath(
  configPath: string,
  report: (diagnostic: string) => void = () => {}
): (file?: string) => string {
  const raw = ts.readConfigFile(configPath, ts.sys.readFile).config as
    | { references?: unknown }
    | undefined;
  if (!Array.isArray(raw?.references) || raw.references.length === 0) {
    return () => configPath;
  }
  let graph: ProjectGraph | undefined;
  return (file) => {
    if (file === undefined) return configPath;
    graph ??= new ProjectGraph(configPath);
    const reported = graph.diagnostics.length;
    const owner = graph.ownerOf(file);
    graph.diagnostics.slice(reported).forEach(report);
    return owner === graph.named ? configPath : owner.configPath;
  };
}

/** Compiler options that only place output, so two projects differing only in these emit the same declarations. */
const OUTPUT_ONLY_OPTIONS = new Set([
  'rootDir',
  'outDir',
  'declarationDir',
  'outFile',
  'composite',
  'declaration',
  'declarationMap',
  'emitDeclarationOnly',
  'incremental',
  'tsBuildInfoFile',
  'configFilePath',
  'noEmit',
  'sourceMap',
  'inlineSourceMap',
  'inlineSources',
]);

/**
 * Whether two projects' options would emit a declaration the same way, so a
 * type one of them names can be emitted by the other.
 */
export function emitsAlike(a: ServiceProject, b: ServiceProject): boolean {
  const relevant = (options: ts.CompilerOptions): string =>
    JSON.stringify(
      Object.keys(options)
        .filter((key) => !OUTPUT_ONLY_OPTIONS.has(key))
        .sort()
        .map((key) => [key, options[key]])
    );
  return relevant(a.parsed.options) === relevant(b.parsed.options);
}
