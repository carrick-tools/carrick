/**
 * What the core needs of module resolution and tsconfig files: enough to open
 * a project as TypeScript 6 opens it.
 *
 * Not the whole of it. `paths` and project references, a Deno module graph and
 * `sys.readDirectory` are still to come; what is missing throws
 * (`NotAnswered`) instead of resolving to something else.
 */

import * as fs from 'node:fs';
import * as path from 'node:path';
import { perCompiler } from './session.js';
import { NotAnswered, ts } from './syntax.js';


/** Options that name this process's own state, and not how a program is compiled. */
const NOT_OPTIONS = new Set(['configFilePath', 'configFile', 'pathsBasePath', 'suppressOutputPathCheck']);

/** TypeScript 7 does not look for `@types` above the project when the options come without their tsconfig. */
function typeRootsFrom(folder: string): string[] {
  const found: string[] = [];
  for (let at = folder; ; at = path.dirname(at)) {
    const types = path.join(at, 'node_modules', '@types');
    if (fs.existsSync(types)) found.push(types);
    if (at === path.dirname(at)) return found;
  }
}
const isInstalled = (file: string) => file.includes('/node_modules/');
const projectFolder = (options: any, roots: readonly string[]): string =>
  options.configFilePath ? path.dirname(options.configFilePath) : path.dirname(roots.find((root) => !isInstalled(root)) ?? roots[0] ?? `${process.cwd()}/.`);

const plain = (options: any): any =>
  Object.fromEntries(Object.entries(options ?? {}).filter(([name, value]) => value !== undefined && !NOT_OPTIONS.has(name)));

/** The engine's compiler options in the words TypeScript 7 takes. */
export function optionsFor(options: any, roots: readonly string[]): any {
  const given = plain(options);
  if (!given.typeRoots) {
    const typeRoots = typeRootsFrom(projectFolder(options, roots));
    if (typeRoots.length > 0) given.typeRoots = typeRoots;
  }
  if (Array.isArray(given.lib)) given.lib = given.lib.map((lib: string) => path.basename(lib));
  return given;
}

// ---- moduleResolution `node` (node10), which TypeScript 7 no longer has

const isNode10 = (options: any): boolean =>
  options.moduleResolution === ts.ModuleResolutionKind.Node10 ||
  options.moduleResolution === ts.ModuleResolutionKind.Classic ||
  (options.moduleResolution === undefined && options.module === ts.ModuleKind.CommonJS);

const readJson = (file: string): any => {
  try {
    return JSON.parse(fs.readFileSync(file, 'utf8'));
  } catch {
    return undefined;
  }
};
const DECLARED = ['.ts', '.tsx', '.d.ts', '/index.ts', '/index.tsx', '/index.d.ts'];
function declarationsAt(target: string): string | undefined {
  const beside = target.replace(/\.(js|jsx|mjs|cjs)$/, '');
  const tries = [...DECLARED.map((end) => target + end), ...(beside === target ? [] : DECLARED.slice(0, 3).map((end) => beside + end))];
  return [...tries, ...(/\.tsx?$/.test(target) ? [target] : [])].find(ts.sys.fileExists);
}

/** The file node10 reads for `name` imported in `folder`: `types`, `typings`, `main` or the index, and never `exports`. */
function node10(name: string, folder: string): any {
  const scoped = name.startsWith('@');
  const pkg = name.split('/').slice(0, scoped ? 2 : 1).join('/');
  const inside = name.slice(pkg.length + 1);
  for (let at = folder; ; at = path.dirname(at)) {
    for (const root of [path.join(at, 'node_modules', pkg), path.join(at, 'node_modules/@types', pkg.replace(/^@/, '').replace('/', '__'))]) {
      const manifest = readJson(path.join(root, 'package.json'));
      if (!manifest) continue;
      const versioned = manifest.typesVersions?.['*']?.[inside || '.']?.[0];
      const entries = inside ? [inside, versioned] : [versioned, manifest.types, manifest.typings, manifest.main, 'index'];
      const found = entries.filter(Boolean).map((entry) => declarationsAt(path.join(root, entry))).find(Boolean);
      if (!found) continue;
      const real = ts.sys.realpath(found);
      return {
        resolvedFileName: real,
        ...(real === found ? {} : { originalPath: found }),
        packageId: { name: manifest.name, subModuleName: path.relative(root, found), version: manifest.version ?? '', peerDependencies: '' },
      };
    }
    if (at === path.dirname(at)) return undefined;
  }
}

/**
 * The packages `folder`'s manifest names that have an `exports` map, each with
 * the file node10 reads. TypeScript 7 resolves everything else the same way,
 * and takes fixed answers for these.
 */
function node10Entries(folder: string): any[] {
  let at = folder;
  while (!fs.existsSync(path.join(at, 'package.json')) && at !== path.dirname(at)) at = path.dirname(at);
  const manifest = readJson(path.join(at, 'package.json'));
  return Object.keys({ ...manifest?.dependencies, ...manifest?.devDependencies }).flatMap((moduleName) => {
    if (!readJson(path.join(at, 'node_modules', moduleName, 'package.json'))?.exports) return [];
    const found = node10(moduleName, at);
    return found ? [{ moduleName, result: { resolvedFileName: found.resolvedFileName, packageId: found.packageId } }] : [];
  });
}

const resolvers = perCompiler((api) => ({ api, made: new Map<string, any>() }));

/** The compiler's module resolver for a program of these options and roots. */
export function resolverFor(options: any, roots: readonly string[]): any {
  const { api, made } = resolvers();
  const given = optionsFor(options, roots);
  const folder = projectFolder(options, roots);
  const key = JSON.stringify([given, folder]);
  if (!made.has(key)) {
    // TypeScript 7 fails on a resolver callback that answers nothing, so the answers are given beforehand.
    const fixed = isNode10(options) ? { moduleResolutions: { fallback: 'resolve', entries: node10Entries(folder) } } : undefined;
    made.set(key, api.createModuleResolver(given, fixed as any));
  }
  return made.get(key);
}

ts.resolveModuleName = (name: string, from: string, options: any, _host?: unknown, _cache?: unknown, _redirect?: unknown, mode?: unknown) => {
  const found = resolverFor(options, [from]).resolveModuleName(name, path.dirname(from), mode);
  return { resolvedModule: found?.resolvedModule ?? (found?.resolvedFileName ? found : undefined), failedLookupLocations: [] };
};
ts.createModuleResolutionCache = () => ({ getPackageJsonInfoCache: () => ({}) });
ts.createModuleSpecifierResolutionHost = () => ({});
// A file's format is the program's to say (`Program.getModeForUsageLocation`).
ts.getImpliedNodeFormatForFile = () => undefined;
ts.getModeForUsageLocation = () => undefined;
// What a resolution cache is keyed by (`capture/deno-project.ts`).
ts.getKeyForCompilerOptions = (options: any) => JSON.stringify(plain(options));
ts.moduleResolutionOptionDeclarations = [];

// ---- tsconfig files

const parsed = (result: any) => ({ ...result, errors: result.errors ?? [], fileNames: result.fileNames, options: result.options });
const config = perCompiler((api) => api);
ts.parseConfigFileTextToJson = (file: string, text: string) => {
  const result = config().parseConfigFileTextToJson(file, text) as any;
  return { config: result.config ?? result, error: result.error };
};
ts.readConfigFile = (file: string, read: (file: string) => string | undefined) => {
  const text = read(file);
  return text === undefined ? { error: { messageText: `Cannot read file '${file}'.` } } : ts.parseConfigFileTextToJson(file, text);
};
ts.parseJsonConfigFileContent = (json: unknown, _host: unknown, folder: string, _options?: unknown, file?: string) =>
  parsed(file && fs.existsSync(file) ? config().parseConfigFile(file) : config().parseJsonConfigFileContent(json, { configDirectory: folder }));
ts.getParsedCommandLineOfConfigFile = (file: string) => parsed(config().parseConfigFile(file));
ts.resolveProjectReferencePath = (reference: { path: string }) =>
  reference.path.endsWith('.json') ? reference.path : path.join(reference.path, 'tsconfig.json');

ts.preProcessFile = (text: string) => {
  const file = ts.createSourceFile('imports.ts', text);
  return {
    importedFiles: file.imports.map((name: any) => ({ fileName: name.text, pos: name.pos, end: name.end })),
    referencedFiles: file.referencedFiles,
    typeReferenceDirectives: file.typeReferenceDirectives,
    libReferenceDirectives: file.libReferenceDirectives,
    ambientExternalModules: [...(file.ambientModuleNames ?? [])],
  };
};

// ---- still to come

for (const name of ['transform', 'resolveTypeReferenceDirective', 'getOutputFileNames', 'getFileMatcherPatterns', 'matchFiles', 'getEmitModuleResolutionKind']) {
  ts[name] = () => {
    throw new NotAnswered(`the compiler layer does not answer ts.${name} yet`);
  };
}
ts.sys.readDirectory = () => {
  throw new NotAnswered('the compiler layer does not answer ts.sys.readDirectory yet');
};
