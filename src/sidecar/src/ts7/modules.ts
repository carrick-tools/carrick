/**
 * The compiler options as the native compiler takes them, and the imports a
 * text names. What a name means is `resolution.ts`; tsconfig files are
 * `tsconfig.ts`.
 */

import * as fs from 'node:fs';
import * as path from 'node:path';
import { pathsBase } from './resolution.js';
import { NotAnswered, ts } from './syntax.js';
import './tsconfig.js';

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

/**
 * Whether a project puts a library of its own (`@typescript/lib-dom`) in place
 * of the compiler's. With the option on, TypeScript 7.1.2 fails at its first
 * diagnostics where its caller's resolver finds no replacement, so it never gets the
 * option, and a project that has such a library is refused.
 */
function replacesLibrary(options: any, folder: string): boolean {
  if (!options.libReplacement) return false;
  for (let at = folder; ; at = path.dirname(at)) {
    if (ts.sys.getDirectories(path.join(at, 'node_modules', '@typescript')).some((name: string) => name.startsWith('lib-'))) return true;
    if (at === path.dirname(at)) return false;
  }
}

/** The engine's compiler options in the words TypeScript 7 takes. */
export function optionsFor(options: any, roots: readonly string[]): any {
  const given = plain(options);
  if (replacesLibrary(options, projectFolder(options, roots))) {
    throw new NotAnswered('the compiler layer does not answer for a project with its own @typescript/lib-* package');
  }
  delete given.libReplacement;
  // TypeScript 7 dropped `baseUrl`. The resolver answers it (`resolution.ts`), and `paths` is then read only to print a name.
  if (given.paths) {
    const base = pathsBase(options);
    given.paths = Object.fromEntries(Object.entries<string[]>(given.paths).map(([name, places]) => [name, places.map((place) => path.resolve(base, place))]));
  }
  delete given.baseUrl;
  if (!given.typeRoots) {
    const typeRoots = typeRootsFrom(projectFolder(options, roots));
    if (typeRoots.length > 0) given.typeRoots = typeRoots;
  }
  if (Array.isArray(given.lib)) given.lib = given.lib.map((lib: string) => path.basename(lib));
  return given;
}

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

ts.createModuleSpecifierResolutionHost = () => ({});
// What a resolution cache is keyed by (`capture/deno-project.ts`).
ts.getKeyForCompilerOptions = (options: any) => JSON.stringify(plain(options));
ts.moduleResolutionOptionDeclarations = [];
