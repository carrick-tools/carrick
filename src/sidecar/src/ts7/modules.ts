/**
 * The compiler options as the native compiler takes them, and the imports a
 * text names. What a name means is `resolution.ts`; tsconfig files are
 * `tsconfig.ts`.
 */

import * as fs from 'node:fs';
import * as path from 'node:path';
import { normalized } from './paths.js';
import { moduleOf, moduleResolutionOf, pathsBase, readsExports, readsJson, targetOf } from './resolution.js';
import { NotAnswered, ts } from './syntax.js';
import './tsconfig.js';

/** Options that name this process's own state, and not how a program is compiled. */
const NOT_OPTIONS = new Set(['configFilePath', 'configFile', 'pathsBasePath', 'suppressOutputPathCheck']);

/** TypeScript 7 does not look for `@types` above the project when the options come without their tsconfig. */
function typeRootsFrom(folder: string): string[] {
  const found: string[] = [];
  for (let at = folder; ; at = path.dirname(at)) {
    const types = normalized(path.join(at, 'node_modules', '@types'));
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

/**
 * The options TypeScript 7 removed: all of one, or the values listed. The
 * engine fills some in itself (TypeScript 5's defaults), and projects still set
 * them, so none is an error. What each did:
 * - where a name leads is the layer's to say (`resolution.ts`);
 * - `downlevelIteration`, `outFile` and `alwaysStrict` say what is emitted.
 *   Without the first, TypeScript 6 reads an iterable spread under ES5 as
 *   `any[]`; TypeScript 7 always reads what it holds;
 * - the two interop options read as true (L-11).
 * A module kind it removed is compiled as CommonJS, the nearest that still
 * takes `import = require`. `target: ES5` stays: the compiler complains
 * (`program.ts` leaves that out) and still reads ES5's own library for it.
 */
const REMOVED: Record<string, (value: any) => boolean> = {
  downlevelIteration: () => true,
  outFile: () => true,
  alwaysStrict: (value) => !value,
  esModuleInterop: (value) => !value,
  allowSyntheticDefaultImports: (value) => !value,
  moduleResolution: (value) => value === ts.ModuleResolutionKind.Classic || value === ts.ModuleResolutionKind.Node10,
};
const isRemovedModule = (kind: number): boolean => kind === ts.ModuleKind.AMD || kind === ts.ModuleKind.UMD || kind === ts.ModuleKind.System;

/** The engine's compiler options in the words TypeScript 7 takes. */
export function optionsFor(options: any, roots: readonly string[]): any {
  const given = plain(options);
  if (replacesLibrary(options, projectFolder(options, roots))) {
    throw new NotAnswered('the compiler layer does not answer for a project with its own @typescript/lib-* package');
  }
  delete given.libReplacement;
  for (const [name, removed] of Object.entries(REMOVED)) if (name in given && removed(given[name])) delete given[name];
  if (isRemovedModule(given.module)) given.module = ts.ModuleKind.CommonJS;
  // TypeScript 7 dropped `baseUrl`. The resolver answers it (`resolution.ts`), and `paths` is then read only to print a name.
  if (given.paths) {
    const base = pathsBase(options);
    given.paths = Object.fromEntries(Object.entries<string[]>(given.paths).map(([name, places]) => [name, places.map((place) => normalized(path.resolve(base, place)))]));
  }
  delete given.baseUrl;
  // TypeScript 6 types a JavaScript `let x;` from its assignments whatever the options say; TypeScript 7 only under `noImplicitAny`.
  // It is on for the compiler and the errors it brings are dropped where the project's options leave it off (`program.ts`).
  given.noImplicitAny = true;
  // Said where there is none too: the compiler would look above the folder this process runs in.
  given.typeRoots ??= typeRootsFrom(projectFolder(options, roots));
  if (Array.isArray(given.lib)) given.lib = given.lib.map((lib: string) => path.basename(lib));
  return given;
}

/** Each option's value where the options leave it out, by TypeScript 6's defaults. */
const strict = (name: string) => (options: any) => (options[name] === undefined ? options.strict !== false : !!options[name]);
const unlessSet = (name: string, otherwise: (options: any) => unknown) => (options: any) => options[name] ?? otherwise(options);
ts.computedOptions = Object.fromEntries(
  Object.entries<(options: any) => unknown>({
    target: targetOf,
    module: moduleOf,
    moduleResolution: moduleResolutionOf,
    esModuleInterop: unlessSet('esModuleInterop', () => true),
    allowSyntheticDefaultImports: unlessSet('allowSyntheticDefaultImports', () => true),
    resolveJsonModule: readsJson,
    resolvePackageJsonExports: readsExports,
    useDefineForClassFields: unlessSet('useDefineForClassFields', (options) => targetOf(options) >= ts.ScriptTarget.ES2022),
    strictNullChecks: strict('strictNullChecks'),
    noImplicitAny: strict('noImplicitAny'),
    strictFunctionTypes: strict('strictFunctionTypes'),
    useUnknownInCatchVariables: strict('useUnknownInCatchVariables'),
    alwaysStrict: (options) => options.alwaysStrict !== false,
  }).map(([name, computeValue]) => [name, { computeValue }])
);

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
