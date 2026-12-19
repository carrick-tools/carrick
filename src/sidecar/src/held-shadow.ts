/**
 * The shadow tree a held-open compiler reads: a copy of one service's program
 * that lives outside the checkout and loads on TypeScript 7.
 *
 * The scan's loader builds the program on TypeScript 6 (repo tsconfig, Deno
 * graph, workspace links). TypeScript 7's command line refuses options the
 * repo may set (`baseUrl`, `moduleResolution: node`, `target: es5`,
 * `esModuleInterop: false`), and a config outside the repo cannot govern files
 * inside it, so the held compiler never reads the repo's own config or files.
 * It reads this tree instead:
 *
 * - `w/<repo-relative path>`: byte copies of the service's own files;
 * - `v/<absolute path>`: every other program file (installed packages,
 *   runtime types), with each import, export, import type, augmentation and
 *   `types` reference pinned to the copy of the file TypeScript 6 resolved it
 *   to, so one package name that resolves to two versions stays two files;
 * - `w/tsconfig.json`: generated, `moduleResolution: bundler`, exact `paths`
 *   for the bare specifiers the own files use, every non-library program file
 *   named in `files` (so `@types` the loader included on its own are
 *   explicit), and the library files TypeScript 6 loaded named in `lib`.
 *
 * Own = under the scanned repo, not under a `node_modules` segment, not under
 * `.carrick/`. A bare import added later is not in `paths` (it needs a new
 * shadow).
 */

import * as fs from 'node:fs';
import * as path from 'node:path';
import { ts } from 'ts-morph';
import type { ProjectLoader } from './project-loader.js';
import {
  WriteGuard,
  absentBodyApplies,
  absentBodyRule,
  graphqlComparandLeafRule,
  graphqlComparandRule,
  graphqlExpectedRule,
  graphqlDeclaredDeclarations,
  graphqlDeclaredRule,
  byteBodyDeclaration,
  formBodyDeclaration,
  graphqlGenericDeclarations,
  graphqlLeafWalkDeclarations,
  graphqlReachableFields,
  graphqlRootLeaf,
  graphqlScalarWireRule,
  judgeTscPath,
  jsonWireDeclarations,
  jsonWireRule,
  judgeTolerances,
  topTypeDeclarations,
  fitOptionsOf,
  judgeFitOptions,
  wireFormFor,
  type FitOptions,
  type GraphqlLeaf,
  type GraphqlRoot,
  type GraphqlTypes,
  type JudgeTolerances,
} from './capture/index.js';
import { EDITS_FILE, type ShadowEdit, type ShadowEdits } from './shadow-edits.js';

/** What `write_shadow` answers. */
export interface ShadowResult {
  /** Absolute path of the generated `w/tsconfig.json`. */
  tsconfig: string;
  /** The service's own files, repo-relative (to the scan root), sorted. */
  own_files: string[];
  /** Program files copied to `v/`. */
  vendored: number;
  /** Specifiers and references rewritten inside those copies. */
  rewritten: number;
  /** Specifiers TypeScript 6 left unresolved or resolved outside the program. */
  unresolved: number;
  /** A bare specifier two own files resolve to different files and `paths` pins to one: reported, not solved. */
  path_conflicts: Array<{ spec: string; a: string; b: string; from: string }>;
  /** The bare specifiers the own files use, as written to `paths`. */
  bare_specifiers: string[];
  /**
   * The judge's JSON wire form as declarations a caller appends to a file:
   * `jsonWireDeclarations('__carrick_')` and `type __carrick_Wire<S, E>`, the
   * judge's own rule (`jsonWireRule`). One writer, so a held check and the
   * scan's judge answer "what travels" the same way.
   */
  wire: string[];
  /** The judge's message rules for a socket payload, as declarations to append beside `tolerances` (`heldMessageWire`). */
  message: string[];
  /** The judge's request-body rules for an HTTP route's body schema, as declarations to append after `message` (`heldRequestWire`). */
  request: string[];
  /** The judge's three tolerances, read from its own code (`judgeTolerances('__carrick_')`): declarations to append beside `wire`. */
  tolerances: JudgeTolerances;
  /**
   * Present when the request carried the service's GraphQL table: the judge's
   * GraphQL rules as declarations (`lines`), the one table declaration they
   * read (`types_decl`, null when no root is read in the scalar form), and the
   * leaf of each root the judge reads in the scalar form, by `Type.field`
   * (`wireFormFor`). A root with no leaf is checked in the JSON form.
   */
  graphql?: HeldGraphql;
  /** The fit options this shadow program was written with, and the judge's: a held check is armed only when they agree. */
  options: { service: FitOptions; judge: FitOptions };
  /** The native TypeScript 7 executable, or null when only TypeScript 6's tsc is installed. */
  native_tsc: string | null;
}

/** The platform package's executable, `@typescript/typescript-<platform>-<arch>/lib/tsc`. */
const NATIVE_TSC = /[\\/]@typescript[\\/]typescript-[^\\/]+[\\/]lib[\\/]tsc(\.exe)?$/;

/** `judgeTscPath()` when it is the native executable, else null (no held compiler). */
export function nativeTscPath(tscPath: string = judgeTscPath()): string | null {
  return NATIVE_TSC.test(tscPath) ? tscPath : null;
}

/**
 * The compiler's internal members the loader's program carries and its public
 * typings omit (the spike read them the same way): a file's import literals and
 * module augmentations, and the program's per-usage resolution.
 */
interface InternalProgram {
  getResolvedModule(
    sf: ts.SourceFile,
    name: string,
    mode: ts.ResolutionMode
  ): { resolvedModule?: { resolvedFileName: string; packageId?: { name: string } } } | undefined;
  getDefaultResolutionModeForFile(sf: ts.SourceFile): ts.ResolutionMode;
  getResolvedTypeReferenceDirective?(
    sf: ts.SourceFile,
    name: string,
    mode: ts.ResolutionMode
  ): { resolvedTypeReferenceDirective?: { resolvedFileName?: string } } | undefined;
}
interface InternalSourceFile {
  imports?: ts.StringLiteralLike[];
  moduleAugmentations?: ts.StringLiteralLike[];
  redirectInfo?: { redirectTarget: ts.SourceFile };
}

const MISSING = (spec: string): string => `__held_unresolved__/${spec.replace(/[^A-Za-z0-9@/._-]/g, '_')}`;

/** The file TypeScript 6 reads in place of `file`: the first install of the same package version, when `file` is a later one. */
function redirectTarget(program: ts.Program, file: string): string | undefined {
  const sf = program.getSourceFile(file) as (ts.SourceFile & InternalSourceFile) | undefined;
  return sf?.redirectInfo?.redirectTarget.fileName;
}

/** A `/// <reference types>` or import target written for a vendored file: relative, JS-spelled for declaration files. */
function relativeSpecifier(fromFile: string, toFile: string): string {
  let rel = path.relative(path.dirname(fromFile), toFile).split(path.sep).join('/');
  if (!rel.startsWith('.')) rel = `./${rel}`;
  return rel.replace(/\.d\.ts$/, '.js').replace(/\.d\.mts$/, '.mjs').replace(/\.d\.cts$/, '.cjs');
}

function isLibraryFile(program: ts.Program, fileName: string): boolean {
  const sf = program.getSourceFile(fileName);
  if (sf && program.isSourceFileDefaultLibrary(sf)) return true;
  return (
    /[\\/]typescript[\\/]lib[\\/]lib\.[^/\\]*\.d\.ts$/.test(fileName) ||
    /[\\/]@ts-morph[\\/]common[\\/].*lib\.[^/\\]*\.d\.ts$/.test(fileName)
  );
}

/**
 * Write the shadow tree of the loader's default program under `outDir` (which
 * must be outside the scan root). Reads the program; changes nothing in the
 * checkout.
 */
/**
 * Where a shadow written to `outDir` puts each program file: a service's own
 * file (under the scan root, not in `node_modules` or `.carrick`) at
 * `w/<repo-relative path>`, every other file at `v/<absolute path>`. The tsrs
 * bridge reads positions through the same layout.
 */
export function shadowLayout(
  scanRoot: string,
  outDir: string
): { isOwn(file: string): boolean; ownRelative(file: string): string; shadowPath(file: string): string } {
  const roots = [scanRoot, safeRealpath(scanRoot)].filter((r, i, all) => all.indexOf(r) === i);
  const underRoot = (file: string): string | undefined => roots.find((r) => file.startsWith(r + path.sep));
  const isOwn = (file: string): boolean => {
    const root = underRoot(file);
    if (root === undefined) return false;
    const segments = file.slice(root.length + 1).split(path.sep);
    return !segments.includes('node_modules') && segments[0] !== '.carrick';
  };
  const ownRelative = (file: string): string => path.relative(underRoot(file) ?? scanRoot, file);
  const shadowPath = (file: string): string =>
    isOwn(file) ? path.join(outDir, 'w', ownRelative(file)) : path.join(outDir, 'v', file);
  return { isOwn, ownRelative, shadowPath };
}

type ModuleLiteral = { node: ts.StringLiteralLike; text: string; to?: string; augmentation: boolean; synthesized: boolean };

/** Every module specifier `sf` names, with the file TypeScript 6 resolved it to. */
function moduleLiterals(program: ts.Program, sf: ts.SourceFile): ModuleLiteral[] {
  const literals: ModuleLiteral[] = [];
  const internal = program as unknown as InternalProgram;
  const { imports = [], moduleAugmentations = [] } = sf as unknown as InternalSourceFile;
  for (const node of [...imports, ...moduleAugmentations]) {
    if (!ts.isStringLiteralLike(node)) continue;
    const augmentation = moduleAugmentations.includes(node);
    if (augmentation && !ts.isExternalModule(sf)) continue; // an ambient declaration, not a resolution
    const mode = program.getModeForUsageLocation(sf, node);
    const resolved = internal.getResolvedModule(sf, node.text, mode)?.resolvedModule;
    literals.push({
      node,
      text: node.text,
      to: resolved?.resolvedFileName,
      augmentation,
      synthesized: node.pos < 0 || node.end < 0 || !node.parent,
    });
  }
  return literals;
}

/**
 * `declare module "node:fs"` and the like: TypeScript 6 resolves these names to no file, and the
 * declaration in the shadow's copy answers them, so a specifier naming one is never rewritten.
 */
export function ambientModuleNames(program: ts.Program): Set<string> {
  return new Set(program.getTypeChecker().getAmbientModules().map((m) => m.getName().replace(/^(["'])(.*)\1$/, '$2')));
}

/**
 * The shadow's text for a vendored file: every specifier pinned to the copy
 * TypeScript 6 chose, types references made path references, `lib`
 * references blanked; with the edits that made it, in the file's order.
 * The compiler engine calls it again for a vendored file a reading rewrote.
 */
export function vendoredCopy(
  program: ts.Program,
  sf: ts.SourceFile,
  shadowPath: (file: string) => string,
  inProgram: ReadonlySet<string>,
  ambientModules: ReadonlySet<string>,
  literals: ModuleLiteral[] = moduleLiterals(program, sf)
): { text: string; edits: ShadowEdit[]; unresolved: number } {
  const internal = program as unknown as InternalProgram;
  const file = sf.fileName;
  let unresolved = 0;
  let text = sf.text;
  const edits: Array<{ start: number; end: number; text: string }> = [];
  for (const lit of literals) {
    if (lit.synthesized) continue;
    if (!lit.to && ambientModules.has(lit.text)) continue;
    let spec: string;
    if (lit.to && inProgram.has(lit.to)) spec = relativeSpecifier(shadowPath(file), shadowPath(lit.to));
    else {
      spec = MISSING(lit.text);
      unresolved++;
    }
    edits.push({ start: lit.node.getStart(sf) + 1, end: lit.node.end - 1, text: spec });
  }
  for (const ref of sf.typeReferenceDirectives ?? []) {
    const mode = ref.resolutionMode ?? internal.getDefaultResolutionModeForFile(sf);
    const target = internal.getResolvedTypeReferenceDirective?.(sf, ref.fileName, mode)?.resolvedTypeReferenceDirective?.resolvedFileName;
    // The whole `/// <reference types="..." />` line becomes a path reference to the copy.
    const lineStart = text.lastIndexOf('\n', ref.pos) + 1;
    const newline = text.indexOf('\n', ref.end);
    const lineEnd = newline === -1 ? text.length : newline;
    const replacement =
      target && inProgram.has(target)
        ? `/// <reference path="${relativeSpecifier(shadowPath(file), shadowPath(target)).replace(/\.js$/, '.d.ts').replace(/\.mjs$/, '.d.mts').replace(/\.cjs$/, '.d.cts')}" />`
        : `// held: unresolved types reference ${ref.fileName}`;
    edits.push({ start: lineStart, end: lineEnd, text: replacement });
  }
  // A `/// <reference lib="esnext" />` (as `@types/node` writes) names more files on TypeScript 7 than
  // TypeScript 6 loaded; `lib` already names each one TypeScript 6 did, so the directive is blanked.
  for (const ref of sf.libReferenceDirectives ?? []) {
    const start = text.lastIndexOf('///', ref.pos);
    const newline = text.indexOf('\n', ref.end);
    const end = newline === -1 ? text.length : newline;
    edits.push({ start, end, text: ' '.repeat(end - start) });
  }
  edits.sort((a, b) => b.start - a.start);
  for (const edit of edits) text = text.slice(0, edit.start) + edit.text + text.slice(edit.end);
  return {
    text,
    edits: [...edits].reverse().map((e) => ({ orig_start: e.start, orig_end: e.end, new_text: e.text })),
    unresolved,
  };
}

/** How a shadow is written. */
export interface ShadowOptions {
  /**
   * A bare specifier that own files in different folders resolve to different files (two installed copies of one
   * package) goes to each folder's own file, through a package of links in a `node_modules` beside the importer, and
   * not to the one file `paths` can name. And two installs of one package version are one file, as TypeScript 6 reads them
   * (`redirectInfo`): it resolves nothing from the second, so a name that led there would lose that copy's imports.
   * And a name some file declares (`declare module "events"`) is that declaration, whatever file it resolves to.
   * And under Node's module kinds each file keeps its format (its package's `type`), which says what a default import
   * of a CommonJS file is.
   */
  importsAsRead?: boolean;
}

export function writeShadow(
  loader: ProjectLoader,
  outDir: string,
  graphql?: { types: GraphqlTypes; roots: GraphqlRoot[] },
  { importsAsRead = false }: ShadowOptions = {}
): ShadowResult {
  const scanRoot = loader.getScanRoot();
  const program = loader.getProject().getProgram().compilerObject;
  const internal = program as unknown as InternalProgram;
  const { isOwn, ownRelative, shadowPath } = shadowLayout(scanRoot, outDir);
  const guard = WriteGuard.of({ dirs: [outDir], protect: [scanRoot, loader.getRepoRoot()] });
  const own = path.join(outDir, 'w');
  const inProgram = new Set(program.getSourceFiles().map((sf) => sf.fileName));
  const ambientModules = ambientModuleNames(program);

  const paths: Record<string, string[]> = {};
  let pathConflicts: ShadowResult['path_conflicts'] = [];
  /** By specifier and the shadow folder importing it: the shadow files it resolves to. */
  const pins = new Map<string, Map<string, Set<string>>>();
  const ownFiles: string[] = [];
  const editMap: ShadowEdits = {};
  let vendored = 0;
  let rewritten = 0;
  let unresolved = 0;

  for (const sf of program.getSourceFiles()) {
    const file = sf.fileName;
    if (isLibraryFile(program, file)) continue;
    const literals = moduleLiterals(program, sf);
    if (importsAsRead) {
      for (const lit of literals) {
        // The checker takes a declared `declare module "events"` before any file the name resolves to.
        if (ambientModules.has(lit.text)) lit.to = undefined;
        else if (lit.to) lit.to = redirectTarget(program, lit.to) ?? lit.to;
      }
    }
    if (isOwn(file)) {
      ownFiles.push(ownRelative(file));
      const out = shadowPath(file);
      guard.mkdir(path.dirname(out));
      guard.copyFile(file, out);
      for (const lit of literals) {
        if (lit.text.startsWith('.') || path.isAbsolute(lit.text)) continue;
        if (!lit.to || !inProgram.has(lit.to)) continue; // unresolved stays unresolved: no `paths` entry
        const target = shadowPath(lit.to);
        const folders = pins.get(lit.text) ?? new Map<string, Set<string>>();
        pins.set(lit.text, folders.set(path.dirname(out), (folders.get(path.dirname(out)) ?? new Set()).add(target)));
        const known = paths[lit.text];
        if (known && known[0] !== target) pathConflicts.push({ spec: lit.text, a: known[0], b: target, from: ownRelative(file) });
        else paths[lit.text] = [target];
      }
      continue;
    }
    // A vendored copy: every specifier pinned to the copy TypeScript 6 chose.
    const copy = vendoredCopy(program, sf, shadowPath, inProgram, ambientModules, literals);
    const text = copy.text;
    rewritten += copy.edits.length;
    unresolved += copy.unresolved;
    const out = shadowPath(file);
    // An entry for every vendored file, empty when nothing was edited: a file with no entry is not in the shadow.
    editMap[path.relative(outDir, out)] = copy.edits;
    guard.mkdir(path.dirname(out));
    guard.writeFile(out, text);
    vendored++;
  }

  if (importsAsRead) {
    const linked = new Map<string, Record<string, string>>();
    for (const spec of new Set(pathConflicts.map((c) => c.spec))) {
      const folders = [...pins.get(spec)!];
      // Two files for one specifier in one folder (an `import` and a `require` condition) is no folder's to tell.
      if (folders.some(([, targets]) => targets.size > 1)) continue;
      // A package beside the importer whose `exports` names a link to the file: what every resolution kind reads.
      const name = spec.split('/').slice(0, spec.startsWith('@') ? 2 : 1).join('/');
      for (const [folder, [target]] of folders) {
        const home = path.join(folder, 'node_modules', name);
        const entries = linked.get(home) ?? {};
        linked.set(home, entries);
        const link = `./${Object.keys(entries).length}${/\.d\.[cm]?ts$/.exec(target)?.[0] ?? path.extname(target)}`;
        entries[`.${spec.slice(name.length)}`] = link;
        guard.mkdir(home);
        guard.symlink(target, path.join(home, link));
      }
      delete paths[spec];
      pathConflicts = pathConflicts.filter((c) => c.spec !== spec);
    }
    for (const [home, exports] of linked) guard.writeFile(path.join(home, 'package.json'), JSON.stringify({ exports }));
  }

  const options = program.getCompilerOptions();
  const nodeFormats = importsAsRead && options.module !== undefined && options.module >= ts.ModuleKind.Node16 && options.module <= ts.ModuleKind.NodeNext;
  if (nodeFormats) {
    const packages = ts.createModuleResolutionCache(scanRoot, (name) => name, options).getPackageJsonInfoCache();
    const types = new Map<string, string>();
    for (const sf of program.getSourceFiles()) {
      // A `.mts` or `.cts` file's own name says its format.
      const folder = path.dirname(shadowPath(sf.fileName));
      if (types.has(folder) || /\.[cm][jt]s$/.test(sf.fileName) || isLibraryFile(program, sf.fileName)) continue;
      // Asked of the compiler's rule: ts-morph leaves the format off a file that imports nothing.
      const format = ts.getImpliedNodeFormatForFile(sf.fileName, packages, ts.sys, options);
      types.set(folder, format === ts.ModuleKind.ESNext ? 'module' : 'commonjs');
    }
    for (const [folder, type] of types) guard.writeFile(path.join(folder, 'package.json'), JSON.stringify({ type }));
  }
  // The library files TypeScript 6 loaded, named one by one, whatever `lib` says: a name like `esnext` stands
  // for more files on TypeScript 7 (a newer year's), whose declarations TypeScript 6 never saw (golden-a,
  // 10 Dec: `Uint8Array.toBase64`). So the files that only reference others are left out, and their parts
  // are listed instead. `*.full` is such a file, and TypeScript 7 refuses it as a `--lib` name.
  const lib = program
    .getSourceFiles()
    .filter((sf) => isLibraryFile(program, sf.fileName) && sf.statements.length > 0)
    .map((sf) => path.basename(sf.fileName).replace(/^lib\./, '').replace(/\.d\.ts$/, ''))
    .filter((name) => !name.endsWith('.full'));
  // Every non-library program file is a root, so `@types` the loader included on its own and the
  // synthesised JSX runtime import's target stay in the program.
  const files = program
    .getSourceFiles()
    .filter((sf) => !isLibraryFile(program, sf.fileName) && !(importsAsRead && redirectTarget(program, sf.fileName)))
    .map((sf) => shadowPath(sf.fileName));
  const jsx = ({ 1: 'preserve', 2: 'react', 3: 'react-native', 4: 'react-jsx', 5: 'react-jsxdev' } as Record<number, string>)[options.jsx ?? 0];
  const passed = [
    'noImplicitAny', 'strictNullChecks', 'noUnusedLocals', 'noUnusedParameters', 'exactOptionalPropertyTypes',
    'noImplicitOverride', 'noImplicitReturns', 'noFallthroughCasesInSwitch', 'noUncheckedIndexedAccess',
    'useUnknownInCatchVariables', 'verbatimModuleSyntax', 'isolatedModules', 'experimentalDecorators',
    'emitDecoratorMetadata', 'useDefineForClassFields', 'strictFunctionTypes', 'noPropertyAccessFromIndexSignature',
  ] as const;
  const compilerOptions = {
    // Options TypeScript 7 removed (baseUrl, node10 resolution, es5, esModuleInterop: false) are never carried.
    target: 'esnext', module: nodeFormats ? 'nodenext' : 'esnext', moduleResolution: nodeFormats ? 'nodenext' : 'bundler', strict: options.strict ?? false,
    allowJs: !!options.allowJs, checkJs: !!options.checkJs, skipLibCheck: !!options.skipLibCheck,
    resolveJsonModule: !!options.resolveJsonModule,
    ...(jsx ? { jsx } : {}), ...(options.jsxImportSource ? { jsxImportSource: options.jsxImportSource } : {}),
    lib, allowImportingTsExtensions: true, noEmit: true,
    // `false` (the loader's reading of `esModuleInterop: false`) is refused by TypeScript 7 (TS5108); the default is true.
    ...(options.allowSyntheticDefaultImports === false ? {} : { allowSyntheticDefaultImports: true }),
    // Every `@types` file the program loaded is already in `files`; a `types` name would be looked up
    // from `w/`, where no `node_modules` exists (TS2688, and tsc then skips every semantic check).
    types: [], noUncheckedSideEffectImports: options.noUncheckedSideEffectImports ?? false,
    ...Object.fromEntries(
      passed.filter((k) => (options as Record<string, unknown>)[k] !== undefined).map((k) => [k, (options as Record<string, unknown>)[k]])
    ),
    paths,
  };
  const tsconfig = path.join(own, 'tsconfig.json');
  guard.mkdir(own);
  guard.writeFile(tsconfig, JSON.stringify({ compilerOptions, files, include: [] }, null, 1));
  guard.writeFile(path.join(outDir, EDITS_FILE), JSON.stringify(editMap));

  return {
    tsconfig,
    own_files: ownFiles.sort(),
    vendored,
    rewritten,
    unresolved,
    path_conflicts: pathConflicts,
    bare_specifiers: Object.keys(paths).sort(),
    wire: heldWire(),
    ...(graphql === undefined ? {} : { graphql: heldGraphql(graphql.types, graphql.roots) }),
    tolerances: judgeTolerances('__carrick_'),
    message: heldMessageWire(),
    request: heldRequestWire(),
    options: { service: fitOptionsOf(compilerOptions), judge: judgeFitOptions() },
    native_tsc: nativeTscPath(),
  };
}

/** The wire declarations and the one rule type a held check appends (prefix `__carrick_`). */
export function heldWire(): string[] {
  return [
    ...jsonWireDeclarations('__carrick_'),
    `type __carrick_Wire<S, E> = ${jsonWireRule('S', 'E', '__carrick_')};`,
  ];
}

/** What a held GraphQL check appends (see `ShadowResult.graphql`). */
export interface HeldGraphql {
  lines: string[];
  types_decl: string | null;
  leaves: Record<string, GraphqlLeaf>;
}

/**
 * The judge's GraphQL rules as declarations a held check appends beside `wire`
 * and `tolerances` (prefix `__carrick_`). Every rule is the judge's own text
 * (`check-probe.ts`), so a held check and the probe answer from one writer:
 *
 *  - `__carrick_GqlSent<S, E>`: the JSON form, `S` the resolver's value and
 *    `E` the caller's expected type;
 *  - `__carrick_GqlSentS<S, E, R>`: the scalar form, `R` the root's leaf
 *    (`leaves`); it reads `__carrick_GqlTypes` (`types_decl`). A
 *    declared-void caller states no contract, and is kept; where the wire
 *    form does not assign, the judge's declared line decides (carrick#4726).
 *
 * `scalar` adds the scalar form's lines; they name `__carrick_GqlTypes`, so
 * they are written only when the table is declared.
 */
export function heldGraphqlWire(scalar: boolean): string[] {
  const p = '__carrick_';
  const relaxed = `${p}GqlExpected<E>`;
  const comparand = `${p}GqlComparand<S, E>`;
  const lines = [
    ...graphqlGenericDeclarations(p),
    `type ${p}GqlExpected<E> = ${graphqlExpectedRule('E', p)};`,
    `type ${p}GqlComparand<S, E> = ${graphqlComparandRule('S', 'E', relaxed, p)};`,
    `type ${p}GqlSent<S, E> = ${p}IsVoid<E> extends true ? E : ${p}Wire<${comparand}, ${relaxed}>;`,
  ];
  if (!scalar) return lines;
  const leaf = `${p}GqlComparandLeaf<S, E, R>`;
  const form = `${p}GqlWireForm<S, E, R>`;
  return [
    ...lines,
    ...graphqlLeafWalkDeclarations(p),
    `type ${p}GqlComparandLeaf<S, E, R> = ${graphqlComparandLeafRule('S', 'E', relaxed, 'R', p)};`,
    `type ${p}GqlWireForm<S, E, R> = ${graphqlScalarWireRule(comparand, relaxed, leaf, p)};`,
    `type ${p}GqlWire<S, E, R> = ${form};`,
    // carrick#4726: the judge's declared line. Where the wire form does not
    // assign, the held form sends what the judge's decisive line sends: the
    // wire type with the fields the root record lacks or converts in the type
    // the served schema declares.
    ...graphqlDeclaredDeclarations(p),
    `type ${p}GqlSentS<S, E, R> = ${p}IsVoid<E> extends true ? E : ${graphqlDeclaredRule(`${p}GqlWire<S, E, R>`, relaxed, leaf, p)};`,
  ];
}

/**
 * The GraphQL answer for a service's table and roots: a leaf only for a root
 * whose form the judge reads as `graphql_scalars` (`wireFormFor`), the table
 * every such leaf reaches, and the declarations.
 */
export function heldGraphql(types: GraphqlTypes, roots: GraphqlRoot[]): HeldGraphql {
  const leaves: Record<string, GraphqlLeaf> = {};
  const reachable: Record<string, Record<string, unknown>> = {};
  for (const root of roots) {
    if (wireFormFor('graphql', 'response', 'producer', { graphql: { types, root } }) !== 'graphql_scalars') continue;
    const leaf = graphqlRootLeaf(types, root)!;
    leaves[`${root.type}.${root.field}`] = leaf;
    Object.assign(reachable, graphqlReachableFields(types, leaf));
  }
  const scalar = Object.keys(leaves).length > 0;
  const table = Object.fromEntries(Object.keys(reachable).sort().map((name) => [name, reachable[name]]));
  return {
    lines: heldGraphqlWire(scalar),
    types_decl: scalar ? `type __carrick_GqlTypes = ${JSON.stringify(table)};` : null,
    leaves,
  };
}

/**
 * The judge's message rules (a socket payload: the emitter is `sent`, the
 * listener `expected`) as declarations a held check appends beside `tolerances`
 * (prefix `__carrick_`). Every rule is the judge's own text (`check-probe.ts`):
 *
 *  - `__carrick_IsAny`, `__carrick_IsUnknown`, `__carrick_IsNever`
 *    (`topTypeDeclarations`);
 *  - `__carrick_MsgSent<S, E>`, `S` the emitter's payload and `E` the
 *    listener's parameter. Where the judge reads a gate unverifiable (a top,
 *    bottom or void type on either side) the answer is `E`, so the check is
 *    silent; otherwise it is the sent type with the absent body dropped where
 *    the listener requires none (`absentBodyRule`, tolerant form, because the
 *    listener's `absent_body_tolerated` mark is not stored: silent where the
 *    judge without the mark would speak). A socket payload travels as
 *    declared (`wireFormFor`), so no wire transform is applied.
 *
 * It reads `__carrick_IsVoid` (`tolerances.declarations`).
 */
export function heldMessageWire(): string[] {
  const p = '__carrick_';
  if (!absentBodyApplies('socket', 'response')) throw new Error('the absent-body rule no longer reads a socket payload');
  const wire = wireFormFor('socket', 'response', 'consumer');
  const sent = wire === 'json' ? `${p}Wire<S, E>` : 'S';
  const body = absentBodyRule(sent, 'E', true);
  const top = (t: string): string => `${p}IsAny<${t}> extends true ? true : ${p}IsUnknown<${t}> extends true ? true : ${p}IsNever<${t}> extends true ? true : ${p}IsVoid<${t}>`;
  return [
    ...topTypeDeclarations(p),
    `type ${p}MsgSilent<T> = ${top('T')};`,
    `type ${p}MsgSent<S, E> = ${p}MsgSilent<E> extends true ? E : ${p}MsgSilent<S> extends true ? E : ${body};`,
  ];
}

/**
 * What an HTTP route ACCEPTS, as declarations a held check appends after
 * `wire`, `tolerances` and `message` (prefix `__carrick_`; it reads
 * `__carrick_Wire`, `__carrick_AbsentBodyByHandler` and `__carrick_MsgSilent`
 * and must not redeclare them). Each caller's sent type is held fixed and must
 * be accepted by `__carrick_ReqRead<V>`, the type the route reads from the
 * schema value `V` at its stored position:
 *
 *  - the schema's input, the rule the engine uses to publish a route's request
 *    type (`schemaInputType`, `schemaOutputType`, `standardSchemaType`,
 *    type-inferrer.ts:12528-12612): Standard Schema `types.input`, else
 *    `_input`, else the output (`parse` return, `_output`, Standard Schema
 *    `types.output`). A value with none of those members reads `unknown`
 *    (silent), as the engine abstains on it.
 *  - Wider than the engine in three places, where the held check speaks less,
 *    never more: a member the schema coerces (input `unknown`, concrete
 *    output) reads its input, `unknown`, where the engine publishes the
 *    output; the `never` member below reads `unknown`; and a zod 4 schema
 *    that catches reads `unknown`.
 *  - at every level of the input (`__carrick_ReqDeep`: object properties,
 *    union and intersection members, array and tuple elements, optional and
 *    readonly kept; functions, primitives and objects with methods such as
 *    Date, Map, Set and the byte types left as they are; past 10 levels the
 *    type is left as it is):
 *    - an object schema with no keys reads `{}`, not `Record<string, never>`
 *      (a stripping schema ignores unknown keys);
 *    - a member typed `never` reads `unknown`: zod 4's empty object joined by
 *      `.and()` adds a `never` index that would reject every other key;
 *    - the read is never weak (`__carrick_NotWeakR`): a caller sharing no
 *      name with an all-optional object is not a break;
 *  - a zod 4 schema holding a member that catches (a fallback value on
 *    failure) anywhere reads `unknown` (silent, `__carrick_ZodCatch`): zod 4.6
 *    types a catching member's input as its inner input, required, so the
 *    input type cannot say the member may be missing or wrong; only the
 *    schema's definition (`_zod.def.type`) says it catches. The walk follows
 *    the definition's schema slots; a node whose kind its type does not name
 *    (a `ZodType<...>` annotation) or a schema deeper than 10 nodes also reads
 *    silent. zod 3 types a catching member's input `unknown`, already optional.
 *  - a form body, a byte body and an absent body are not compared, as the
 *    judge's `sent:form` and `sent:bytes` gates and its absent-body tolerance
 *    (the tolerant form, because the handler's mark is not stored).
 */
export function heldRequestWire(): string[] {
  const p = '__carrick_';
  if (wireFormFor('http', 'request', 'consumer') !== 'json') throw new Error('an HTTP request body no longer travels as JSON');
  return [
    formBodyDeclaration(p),
    byteBodyDeclaration(p),
    `type ${p}SchemaOut<V> = V extends { parse(...a: any[]): infer O } ? O : V extends { readonly _output: infer O } ? O : V extends { readonly "~standard": { readonly types?: infer T } } ? (NonNullable<T> extends { readonly output: infer O } ? O : never) : never;`,
    `type ${p}IsSchema<V> = V extends { readonly "~standard": object } ? true : V extends { readonly _input: unknown } ? true : V extends { readonly _output: unknown } ? true : false;`,
    `type ${p}SchemaIn<V> = V extends { readonly "~standard": { readonly types?: infer T } } ? ([NonNullable<T>] extends [{ readonly input: infer I }] ? I : ${p}SchemaOut<V>) : V extends { readonly _input: infer I } ? I : ${p}SchemaOut<V>;`,
    `type ${p}NoKeys<R> = [R] extends [Record<string, never>] ? ([Record<string, never>] extends [R] ? {} : R) : R;`,
    `type ${p}NotWeakR<R> = R extends readonly unknown[] ? R : R extends (...a: any[]) => any ? R : R extends object ? R & { [${p}k: string]: any } : R;`,
    `type ${p}ReqDepth = [never, 0, 1, 2, 3, 4, 5, 6, 7, 8, 9];`,
    `type ${p}HasMethod<R> = [{ [K in keyof R]-?: 0 extends 1 & R[K] ? never : [R[K]] extends [never] ? never : R[K] extends (...a: any[]) => any ? K : never }[keyof R]] extends [never] ? false : true;`,
    `type ${p}ReqDeep<R, D extends number = 9> = [D] extends [never] ? R : 0 extends 1 & R ? R : [R] extends [never] ? unknown : R extends string | number | boolean | bigint | symbol | null | undefined ? R : R extends readonly unknown[] ? { [K in keyof R]: ${p}ReqDeep<R[K], ${p}ReqDepth[D]> } : R extends (...a: any[]) => any ? R : R extends object ? (${p}HasMethod<R> extends true ? R : [keyof ${p}NoKeys<R>] extends [never] ? ${p}NoKeys<R> : ${p}NotWeakR<{ [K in keyof ${p}NoKeys<R>]: ${p}ReqDeep<${p}NoKeys<R>[K], ${p}ReqDepth[D]> }>) : R;`,
    `type ${p}ZodKids<F> = (F extends { readonly shape: infer S } ? S[keyof S] : never) | (F extends { readonly options: readonly (infer O)[] } ? O : never) | (F extends { readonly items: readonly (infer I)[] } ? I : never) | (F extends { readonly getter: () => infer G } ? G : never) | F[Extract<keyof F, "element" | "left" | "right" | "rest" | "keyType" | "valueType" | "innerType" | "in" | "out">];`,
    `type ${p}ZodCatch<X, D extends number = 9> = [D] extends [never] ? true : X extends { readonly _zod: { readonly def: infer F } } ? (F extends { readonly type: infer T } ? ("catch" extends T ? true : true extends ${p}ZodCatch<${p}ZodKids<F>, ${p}ReqDepth[D]> ? true : false) : true) : false;`,
    `type ${p}ReqRead<V> = 0 extends 1 & V ? V : ${p}IsSchema<V> extends true ? (${p}ZodCatch<V> extends true ? unknown : ${p}ReqDeep<${p}SchemaIn<V>>) : unknown;`,
    `type ${p}ReqSilent<R> = ${p}MsgSilent<R> extends true ? true : ${p}IsByteBody<R>;`,
    `type ${p}ReqExpected<V, T> = ${p}ReqSilent<${p}ReqRead<V>> extends true ? ${p}ReqRead<V> : ${p}ReqRead<V> & T;`,
    `type ${p}ReqSent<S, E> = ${p}MsgSilent<S> extends true ? E : ${p}IsFormBody<S> extends true ? E : ${p}IsByteBody<S> extends true ? E : ${p}AbsentBodyByHandler<${p}Wire<S, E>, E>;`,
  ];
}

function safeRealpath(p: string): string {
  try {
    return fs.realpathSync(p);
  } catch {
    return p;
  }
}
