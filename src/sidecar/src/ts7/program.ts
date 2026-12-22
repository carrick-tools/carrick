/**
 * Source files and programs.
 *
 * A file's syntax tree is read in this process; its types are in the
 * compiler's. The engine and ts-morph hold the tree they parsed, and the
 * compiler parses the same text again for its program, so a node passes from
 * one to the other by its place in the tree (`toNative`, `toLayer`).
 */

import * as path from 'node:path';
import { AddedText, homeOf } from './added-text.js';
import { asModule, createChecker } from './checker.js';
import { optionsFor } from './modules.js';
import { boundBy } from './nodes.js';
import { normalized } from './paths.js';
import { asGiven, isAside, LIBRARY, ProgramFiles, sameHost } from './program-files.js';
import { defaultModeOf, isNodeNative } from './resolution.js';
import { compiler, CompilerStopped, libraryLink, ownLibrary, readingThrough } from './session.js';
import { named } from './printed-symbols.js';
import { NotAnswered, ts } from './syntax.js';
import { isNode, LayerSignature, LayerSymbol, LayerType, nativeOf, type Values } from './values.js';

/** Where this process reads a file the engine names: the library files are the engine's own (`session.ts`). */
const onDisk = (file: string): string => (file.startsWith(`${LIBRARY}/`) ? ownLibrary + file.slice(LIBRARY.length) : file);

/** "Cannot find type definition file for '{0}'." */
const NO_TYPES = 2688;
/** "Cannot find module '{0}' or its corresponding type declarations." */
const NO_MODULE = 2307;
/** "Could not find a declaration file for module '{0}'. '{1}' implicitly has an 'any' type." */
const UNTYPED_MODULE = 7016;

/** "Option '{0}={1}' has been removed." Only `target=ES5` still reaches the compiler (`modules.ts`). */
const REMOVED_VALUE = 5108;

/** "'{0}' is declared but its value is never read", and the same of a type, a type parameter or a whole statement. */
const UNUSED = new Set([6133, 6192, 6196, 6198, 6199, 6205]);

/** The errors `noImplicitAny` brings ("... implicitly has an 'any' type", and the ones that offer a better type). Not 7027 to 7030, 7041: those are other options'. */
const IMPLICIT_ANY = (code: number): boolean => code >= 7005 && code <= 7057 && !(code >= 7027 && code <= 7030) && code !== 7035 && code !== 7036 && code !== 7037 && code !== 7038 && code !== 7040 && code !== 7041 && code !== 7042 && code !== 7056;

/** What a diagnostic says, with what follows from it: TypeScript 6's chain. */
const partOf = (d: any): any => ({ messageText: d.text, category: d.category, code: d.code, next: d.messageChain?.length > 0 ? d.messageChain.map(partOf) : undefined });
/** One that stands alone is plain text in TypeScript 6. */
const messageOf = (d: any): any => (d.messageChain?.length > 0 ? partOf(d) : d.text);

/** A file named by no path (a probe text) still needs one to be parsed. */
const NOWHERE = '/__carrick';

ts.createSourceFile = (name: string, text: string, target?: { impliedNodeFormat?: number } | number, _parents?: boolean, scriptKind?: number) => {
  const parsed = compiler().createSourceFile(path.isAbsolute(name) ? name : path.join(NOWHERE, name), asGiven(text), scriptKind ? { scriptKind } : {});
  const file = parsed.sourceFile as any;
  if (file.text !== text) Object.defineProperty(file, 'text', { value: text, writable: true, configurable: true });
  // The tree is read from this process's copy, so the compiler need not hold its own.
  parsed.dispose();
  for (const member of ['fileName', 'resolvedPath']) {
    Object.defineProperty(file, member, { value: name, writable: true, configurable: true });
  }
  file.version = undefined;
  file.languageVersion = ts.ScriptTarget.ESNext;
  file.impliedNodeFormat = typeof target === 'object' ? target.impliedNodeFormat : undefined;
  file.parseDiagnostics = [];
  file.hasNoDefaultLib = /^\/\/\/\s*<reference\s+no-default-lib\s*=\s*["']true["']/m.test(text);
  return file;
};
ts.createLanguageServiceSourceFile = (name: string, snapshot: any, target: unknown, version: string, parents: boolean, kind?: number) => {
  const file = ts.createSourceFile(name, snapshot.getText(0, snapshot.getLength()), target, parents, kind);
  file.version = version;
  return file;
};

/** The programs that are made from one another, by what the compiler asks them all: the meaning of an import. */
interface Line {
  /** The files of the one being built, and of none after: they would keep the host, and so the program, from being collected. */
  files: ProgramFiles | undefined;
  resolver: any;
  /** How many of them the compiler holds. The resolver goes with the last. */
  held: number;
}
/** A program as the compiler holds it. */
interface Built {
  program: any;
  snapshot: any;
  line: Line;
  by: object;
  /** The roots it was given, and every file it has. */
  roots: ReadonlySet<string>;
  names: ReadonlySet<string>;
  /** The files it was given as roots besides, for `typeFiles`. */
  added: ReadonlySet<string>;
}

/**
 * The native snapshots the compiler still holds for a program of this layer.
 *
 * A snapshot is the compiler's own copy of the program, and it keeps it until it is let go or the
 * compiler ends. It is let go when another program takes the place of this one (`programFor`), and
 * for one nothing takes the place of, when it is collected. Collecting alone is not enough: nothing
 * is collected inside one synchronous request, and a request can edit a service ten times.
 */
const held = new Set<Built>();
/** How many snapshots are held now: what a test counts. */
export const snapshotsHeld = (): number => held.size;
/** How the programs were made: whole, or moved on from another. What a test counts. */
export const programsBuilt = { whole: 0, moved: 0 };
function letGo(built: Built): void {
  if (!held.delete(built)) return;
  try {
    built.snapshot.dispose();
    if ((built.line.held -= 1) === 0) built.line.resolver.dispose();
  } catch (error) {
    // It went with the compiler that held it. No request asked this, so an error here would end the process.
    if (!(error instanceof CompilerStopped)) console.error(`[sidecar] compiler layer: a snapshot was not let go: ${error}`);
  }
}
const collected = new FinalizationRegistry<Built>(letGo);

const isLibrary = (file: string): boolean => file.startsWith(`${LIBRARY}/`);

/** Throws what the host threw while the compiler built this, which is then not kept. */
function check(files: ProgramFiles, snapshot: any): void {
  try {
    files.check();
  } catch (error) {
    snapshot.dispose();
    throw error;
  }
}

/** How many texts are told one by one. Above it, asking for every import once costs less than a snapshot for each. */
const ONE_BY_ONE = 100;

const namesOf = (program: any, files: ProgramFiles): ReadonlySet<string> => new Set<string>(program.getSourceFileNames().filter((name: string) => !isAside(name)).map(files.fromDisk));
/** The roots and options of a program, and who answers for its imports. */
const given = (files: ProgramFiles, line: Line, added: ReadonlySet<string>) => ({
  rootFiles: [...[...files.roots.filter((root) => !isLibrary(root)), ...added].map(files.toDisk), files.aside],
  compilerOptions: optionsFor(files.options, files.roots),
  options: { moduleResolver: line.resolver },
});

/**
 * Asks the compiler for `snapshot` with `change`, and again until it shows
 * nothing missing: a file that needs a folder of its own, or one the host names
 * for a reference to types, which the compiler does not ask for. Each update
 * asks for every import again and reads no file twice. `first` is the caller's
 * to let go, any other goes here.
 */
function settled(files: ProgramFiles, line: Line, first: any, id: any, added: ReadonlySet<string>, texts?: string[]): Pick<Built, 'program' | 'snapshot' | 'names' | 'added'> {
  let snapshot = first;
  let changed = texts;
  for (;;) {
    if (changed) {
      // The same roots, options and texts would be the same program to the compiler, whatever the imports mean now.
      files.renameAside();
      const change = { ensurePrograms: true, fileNotifications: { changed }, reconfigurePrograms: [{ id, ...given(files, line, added) }] };
      const next = readingThrough(files, () => snapshot.update(change));
      if (snapshot !== first) snapshot.dispose();
      snapshot = next;
      check(files, snapshot);
    }
    const { program } = snapshot.getProject(id);
    const names = namesOf(program, files);
    const missing = files.typeFiles().filter((name) => !names.has(name) && !added.has(name));
    if (!files.separate() && missing.length === 0) return { program, snapshot, names, added };
    added = new Set([...added, ...missing]);
    changed = [];
  }
}

/**
 * `before` with the files, texts and imports of `files`. Told of one text, the
 * compiler keeps the rest of the program as it is. Told of more, or of an import
 * or a root, it asks for every import again. Where nothing differs, it is told
 * of a file of the layer's own: what a checker says of a type can depend on what it was asked
 * before, so ts-morph's program and its language service each have their own.
 */
function movedOn(files: ProgramFiles, before: Built): Built | undefined {
  if (before.by !== compiler() || !held.has(before)) return undefined;
  const moved = files.moved();
  if (!moved) return undefined;
  const { line, names, added } = before;
  const { id } = before.program.getProject();
  const roots = new Set(files.roots.filter((root) => !isLibrary(root)));
  const texts = moved.texts.map(files.toDisk);
  // ts-morph names as a root every file it has seen, so those the program found by itself are named from then on.
  const isSame = !moved.asks && [...roots].every((root) => before.roots.has(root) || names.has(root)) && [...before.roots].every((root) => roots.has(root));
  programsBuilt.moved += 1;
  line.files = files;
  try {
    if (!isSame || texts.length > ONE_BY_ONE) {
      files.separate();
      return { ...before, roots, ...settled(files, line, before.snapshot, id, added, texts) };
    }
    let { snapshot } = before;
    if (texts.length === 0) {
      files.turnAside();
      texts.push(files.aside);
    }
    for (const text of texts) {
      const next = readingThrough(files, () => snapshot.update({ ensurePrograms: true, fileNotifications: { changed: [text] } }));
      if (snapshot !== before.snapshot) snapshot.dispose();
      snapshot = next;
      check(files, snapshot);
    }
    return { ...before, roots, snapshot, program: snapshot.getProject(id).program };
  } finally {
    line.files = undefined;
  }
}

/** The program as the compiler holds it, built of what the host gives (`program-files.ts`). */
function nativeProgram(files: ProgramFiles, before: Built | undefined): Built {
  files.readAhead();
  const moved = before && movedOn(files, before);
  if (moved) return moved;
  const line: Line = { files, resolver: undefined, held: 0 };
  const added: ReadonlySet<string> = new Set<string>();
  // The files of one folder that were read already are told apart before the first build.
  files.separate();
  const { compilerOptions } = given(files, line, added);
  line.resolver = compiler().createModuleResolver(compilerOptions, { resolveModuleName: (name, folder, mode) => line.files!.resolve(name, folder, mode as number) });
  const first: any = readingThrough(files, () => compiler().createSnapshot({ createPrograms: [given(files, line, added)], fileSystem: libraryLink } as any));
  check(files, first);
  programsBuilt.whole += 1;
  let built: ReturnType<typeof settled> | undefined;
  try {
    built = settled(files, line, first, first.operation.createdPrograms[0].getProject().id, added);
  } finally {
    if (built?.snapshot !== first) first.dispose();
    line.files = undefined;
  }
  return { ...built, line, by: compiler(), roots: new Set(files.roots.filter((root) => !isLibrary(root))) };
}

export class LayerProgram implements Values {
  readonly checker: any;
  readonly nativeChecker: any;
  readonly #program: any;
  readonly #options: any;
  readonly #roots: readonly string[];
  readonly #host: any;
  readonly #given: ProgramFiles;
  readonly #built: Built;
  /** The program that took the place of this one, once its snapshot is let go. */
  #next: LayerProgram | undefined;
  readonly #files = new Map<string, any>();
  readonly #types = new Map<number, LayerType>();
  readonly #symbols = new Map<number, LayerSymbol>();
  readonly #signatures = new Map<number, LayerSignature>();
  #all: any[] | undefined;
  #redirected: Map<string, any> | undefined;
  #globals: string[] | undefined;

  /** The program this one is, but for a line of text (`added-text.ts`). Its trees are that one's. */
  readonly #of: LayerProgram | undefined;
  readonly #added: AddedText | undefined;
  readonly firstId: number;
  static #withText = 0;

  /** TypeScript 6's `StructureIsReused`. */
  readonly structureIsReused: number;

  constructor(roots: readonly string[], options: any, host: any, before?: LayerProgram, added?: AddedText) {
    this.#of = added && before;
    this.#added = added;
    this.firstId = added ? (LayerProgram.#withText += 1) * 2 ** 32 : 0;
    this.#roots = roots;
    this.#options = options;
    this.#host = host;
    this.#given = new ProgramFiles(roots, options, host, before && before.#given, added?.tree);
    this.#built = nativeProgram(this.#given, before && before.#built);
    this.#program = this.#built.program;
    this.#built.line.held += 1;
    held.add(this.#built);
    collected.register(this, this.#built);
    this.structureIsReused = this.#given.built();
    this.nativeChecker = this.#program.getProject().checker;
    this.checker = createChecker(this.nativeChecker, this, {
      roots,
      fileId: (file) => this.#given.toDisk(file.fileName),
      declaringFile: (specifier, from, name) => {
        const file = this.#declaringSource(specifier, from, name);
        return file && asModule(file);
      },
      fileSpecifier: (specifier, from, name, declared) => this.#fileSpecifier(specifier, from, name, declared),
      successor: () => (this.#next ? this.#now : undefined),
      withText: (added) => new LayerProgram(roots, options, host, this, added),
    });
  }
  /** Whether this one's imports were answered as `host` answers them. */
  reads = (host: any): boolean => sameHost(this.#host, host);
  /** Whether this is the program of these roots, options and the files as the host has them now. */
  stands(roots: readonly string[], options: any, host: any): boolean {
    const { by, roots: own, names } = this.#built;
    if (by !== compiler() || !held.has(this.#built)) return false;
    const isRoot = new Set(roots);
    return roots.every((root) => isLibrary(root) || own.has(root) || names.has(root)) && [...own].every((root) => isRoot.has(root)) && this.#given.stand(options, host);
  }
  /**
   * This program takes the place of `replaced`, whose snapshot is let go. Who
   * may still hold that one: a node, which asks the program that last read its
   * file for its symbol, and an engine step that kept the program, its checker or
   * a symbol over an edit. What they ask goes to the program that stands now
   * (`#now`), and is not answered about a file that was edited since. A type of
   * the old program is gone with it.
   */
  replace(replaced: LayerProgram): void {
    replaced.#next = this;
    letGo(replaced.#built);
  }
  /** This program, or the one that stands in its place. */
  standing = (): LayerProgram => this.#now;
  get #now(): LayerProgram {
    let at: LayerProgram = this;
    while (at.#next) at = at.#next;
    return at;
  }
  /** The compiler's own tree of one of the layer's files. */
  native(file: any): any {
    const inProgram = this.#program.getSourceFile(this.#given.toDisk(file.fileName));
    if (!inProgram) throw new Error(`${file.fileName} is not in the program`);
    return inProgram;
  }

  /**
   * The file that declares `name` of the module `from` imports as `specifier`,
   * as the compiler names it: without its extension. Absent for an ambient
   * module, whose own name is all there is. A path the compiler worked out
   * itself can go where the project's resolver does not: through the folder an
   * install is linked in. That is followed here, from the file's place there.
   */
  #declaringSource(specifier: string, from: any, name: string | undefined): string | undefined {
    const behindLinks = () => {
      const file = this.#given.behindLinks(normalized(path.resolve(path.dirname(this.#given.toDisk(from.fileName)), specifier)));
      return ts.resolveModuleName(file, from.fileName, this.#options, ts.sys).resolvedModule?.resolvedFileName;
    };
    const resolved = this.#given.answer(from.fileName, specifier, undefined)?.resolvedFileName ?? (/^\.\.?\//.test(specifier) ? behindLinks() : undefined);
    // A package can have its declarations twice, one for each module format: the program holds the one that is imported.
    const module = resolved && (this.getSourceFile(resolved) ?? ['ts', 'mts', 'cts'].map((format) => this.getSourceFile(resolved.replace(/\.d\.[cm]?ts$/, `.d.${format}`))).find(Boolean));
    if (!module) return undefined;
    const exported = this.symbolOf(module);
    const found = exported && name && named(this.checker.getExportsOfModule(exported), name);
    const symbol = found && found.flags & ts.SymbolFlags.Alias ? this.checker.getAliasedSymbol(found) : found;
    const file = symbol?.declarations?.[0]?.getSourceFile() ?? module;
    return file.fileName;
  }

  /**
   * The specifier TypeScript 6 writes for a module of the project's own source
   * that `from` reaches through a link: the path from `from`'s folder, with the
   * ending `from`'s format needs (an ES module under Node16 or NodeNext loads
   * nothing without one). Absent where that module is a declaration file: the
   * emit carries no declaration from outside the project, so a path to one
   * would lead nowhere. `declared` is the file the printed name's symbol is
   * declared in, for a specifier the project's resolver does not take.
   */
  #fileSpecifier(specifier: string, from: any, name: string | undefined, declared: string | undefined): string | undefined {
    const file = this.#declaringSource(specifier, from, name) ?? declared;
    if (!file || /\.d\.([^/]+\.)?[cm]?ts$/.test(file) || !/\.[cm]?tsx?$/.test(file)) return undefined;
    const needsEnding = isNodeNative(this.#options) && defaultModeOf(from, this.#options) === ts.ModuleKind.ESNext;
    const ending = needsEnding ? (/\.mts$/.test(file) ? '.mjs' : /\.cts$/.test(file) ? '.cjs' : '.js') : '';
    const written = path.posix.relative(path.posix.dirname(normalized(from.fileName)), asModule(normalized(file))) + ending;
    return written.startsWith('.') ? written : `./${written}`;
  }

  // ---- the two trees of one file

  /** The layer's tree of a file of the program: the host's own where its text is the one the program read. */
  #file(diskName: string): any {
    const name = this.#given.fromDisk(diskName);
    if (this.#of) return this.#of.getSourceFile(name);
    if (this.#files.has(name)) return this.#files.get(name);
    if (this.#next) return this.#given.known(name)?.file ?? this.#now.#file(diskName);
    // A file the host gave is the one whose text the compiler was given.
    let file = this.#built.names.has(name) ? this.#given.known(name)?.file : undefined;
    if (!file) {
      const inProgram = this.#program.getSourceFile(diskName);
      file = inProgram && this.#given.tree(name);
      if (inProgram && asGiven(file?.text ?? '') !== inProgram.text) file = ts.createSourceFile(name, inProgram.text);
    }
    this.#files.set(name, file);
    if (file) boundBy.set(file, this);
    return file;
  }
  /** The compiler's node for one of the layer's trees. */
  toNative(node: any): any {
    const file = node.getSourceFile?.();
    // A node the checker built is in no file.
    if (typeof file?.text !== 'string') return node;
    const inProgram = this.native(file);
    // A tree of another text is not this program's to speak for.
    const isOwn = this.#files.get(file.fileName) === file || inProgram.text === asGiven(file.text);
    if (isOwn && !this.#of && boundBy.get(file) !== this) boundBy.set(file, this);
    if (node === file) return inProgram;
    // The places were held together when the text was added.
    if (this.#added && file === this.#added.file) return inProgram.getOrCreateNodeAtIndex(this.#added.toAdded(node.index));
    const found = inProgram.getOrCreateNodeAtIndex(node.index);
    if (found.kind !== node.kind || found.pos !== node.pos || found.end !== node.end) {
      throw new Error(`the program holds another text of ${file.fileName}`);
    }
    return found;
  }
  /** What the compiler finds wrong between two places of its own text of a file. A name nobody uses is not wrong. */
  errorsIn(file: any, from: number, to: number): string[] {
    const name = this.#given.toDisk(file.fileName);
    return [...this.#program.getSyntacticDiagnostics(name), ...this.#program.getSemanticDiagnostics(name)]
      .filter((d: any) => d.pos < to && d.end > from && !UNUSED.has(d.code))
      .map((d: any) => d.text);
  }
  /** The layer's node for one of the compiler's, or for its handle to one. */
  toLayer(handle: any): any {
    const now = this.#now;
    const node = handle.resolve ? handle.resolve(now.#program.getProject()) : handle;
    const inProgram = node?.getSourceFile?.();
    if (typeof inProgram?.text !== 'string') return handle.resolve ? undefined : node;
    const name = this.#given.fromDisk(inProgram.fileName);
    if (now.#given.known(name)?.file !== this.#given.known(name)?.file) throw new NotAnswered(`the compiler layer does not answer for ${name} as it was before an edit`);
    const file = now.#file(inProgram.fileName);
    if (node === inProgram) return file;
    const index = this.#added && file === this.#added.file ? this.#added.fromAdded(node.index) : node.index;
    return index === undefined ? this.#added!.stands.get(node.index) : file?.getOrCreateNodeAtIndex(index);
  }
  /** A symbol by its node. A caller can be back at a tree it had before an edit, with no program made of it since: one is made. */
  symbolOf(node: any): any {
    const file = node.getSourceFile();
    const now = this.#now;
    const isBack = this.#next && now.#given.known(file.fileName)?.file !== file && now.#host?.getSourceFile?.(file.fileName) === file;
    return (isBack ? programFor(now.#roots, now.#options, now.#host, now) : now).checker.getSymbolOfNode(node);
  }
  /** Every symbol the name at `node` can mean, with its declaration and the places that name it. */
  references(node: any): { symbol: any; definition: any; references: any[] }[] {
    if (this.#next) return this.#now.references(node);
    return this.#referenced(node).map((found: any) => ({
      symbol: this.wrap(found.symbol),
      definition: this.toLayer(found.definition),
      references: found.references.map((reference: any) => this.toLayer(reference)),
    }));
  }
  #referenced(node: any): any[] {
    return this.#program.getProject().languageService.getReferencedSymbolsForNode(this.toNative(node), node.getStart());
  }
  /** Every place of `references`, but for the word `default`: no tree of TypeScript 7 has a node for it, and it implements nothing. */
  namedAt(node: any): any[] {
    if (this.#next) return this.#now.namedAt(node);
    return this.#referenced(node)
      .flatMap((found: any) => found.references)
      .filter((reference: any) => reference.kind !== ts.SyntaxKind.DefaultKeyword)
      .map((reference: any) => this.toLayer(reference))
      .filter(Boolean);
  }

  // ---- values

  #once(kept: Map<number, any>, Made: new (value: any, within: Values) => any, value: any): any {
    let made = kept.get(value.id);
    if (!made) {
      made = new Made(value, this);
      // What this program has in common with the one it was made from is that one's.
      made = (this.#of && homeOf(made, this.#of, this.wrap)) ?? made;
      kept.set(value.id, made);
    }
    return made;
  }
  wrap = (value: any): any => {
    if (value === null || typeof value !== 'object') return value;
    if (Array.isArray(value)) return value.map(this.wrap);
    if (isNode(value) || value instanceof ts.NodeHandle) return this.toLayer(value);
    if (value instanceof ts.Symbol) return this.#once(this.#symbols, LayerSymbol, value);
    if (value instanceof ts.Signature) return this.#once(this.#signatures, LayerSignature, value);
    if (typeof value.isUnionType === 'function') return this.#once(this.#types, LayerType, value);
    if ('keyType' in value) {
      return {
        keyType: this.wrap(value.keyType),
        type: this.wrap(value.valueType),
        isReadonly: value.isReadonly,
        declaration: this.wrap(value.declaration),
      };
    }
    // A type predicate.
    return 'type' in value ? { ...value, type: this.wrap(value.type) } : value;
  };
  unwrap = (value: any): any => {
    if (Array.isArray(value)) return value.map(this.unwrap);
    return isNode(value) ? this.toNative(value) : nativeOf(value);
  };

  // ---- ts.Program

  getTypeChecker = () => this.checker;
  getCompilerOptions = () => this.#options;
  getRootFileNames = () => this.#roots;
  /**
   * The installed files that declare something no import names: a script, or one
   * with a `declare global` or a `declare module`. Told by the text, and where
   * that leaves a doubt, named: one too many declares nothing new.
   */
  globalDeclarations(): string[] {
    return (this.#globals ??= this.#findGlobalDeclarations());
  }
  #findGlobalDeclarations(): string[] {
    const declares = (text = '') => /\bdeclare\s+(global|module)\b/.test(text) || !/^\s*(import|export)\b/m.test(text.replace(/\/\*[^]*?\*\//g, ''));
    const roots = new Set(this.#roots);
    return this.#program
      .getSourceFileNames()
      .map(this.#given.fromDisk)
      .filter((name: string) => /\.d\.([^/]+\.)?[cm]?ts$/.test(name) && !isAside(name) && !roots.has(name) && !name.startsWith(`${LIBRARY}/`) && declares(this.#host.readFile?.(name) ?? ts.sys.readFile(name)));
  }
  getCurrentDirectory = () => this.#host?.getCurrentDirectory?.() ?? process.cwd();
  getSourceFile = (given: string) => {
    const name = normalized(given);
    return this.#redirects().get(name) ?? this.#file(this.#given.toDisk(name));
  };
  getSourceFiles = () => (this.#all ??= [...[...this.#built.names].map((name) => this.#file(this.#given.toDisk(name))).filter(Boolean), ...this.#redirects().values()]);
  /** The second installs of a package, each a file that stands for the one that was read, as TypeScript 6 has them. */
  #redirects(): Map<string, any> {
    if (!this.#redirected) {
      const held = this.#built.names;
      this.#redirected = new Map(
        [...this.#given.duplicates((file) => held.has(file))].map(([fileName, read]) => {
          const redirectTarget = this.#file(this.#given.toDisk(read));
          return [fileName, Object.create(redirectTarget, { fileName: { value: fileName }, redirectInfo: { value: { redirectTarget } } })];
        })
      );
    }
    return this.#redirected;
  }
  isSourceFileFromExternalLibrary = (file: any) => !this.isSourceFileDefaultLibrary(file) && this.#given.isExternal(file.fileName);
  isSourceFileDefaultLibrary = (file: any): boolean => (this.#next ? this.#now.isSourceFileDefaultLibrary(file) : this.#program.isSourceFileDefaultLibrary(this.toNative(file)));
  getModeForUsageLocation = (file: any, usage: any) => ts.getModeForUsageLocation(file, usage, this.#options);
  getResolvedModule = (file: any, name: string, mode: number | undefined) => ({ resolvedModule: this.#given.answer(file.fileName, name, mode) });
  getResolvedTypeReferenceDirective = (file: any, name: string, mode: number | undefined) => ({
    resolvedTypeReferenceDirective: this.#given.typeAnswer(file.fileName, name, mode),
  });
  getDefaultResolutionModeForFile = (file: any) => defaultModeOf(file, this.#options);
  getResolvedModuleFromModuleSpecifier = (literal: any, file: any = literal.getSourceFile()) =>
    this.getResolvedModule(file, literal.text, ts.getModeForUsageLocation(file, literal, this.#options));
  #diagnostics(list: readonly any[]): any[] {
    return list.flatMap((d) => {
      const file = d.fileName && this.#given.fromDisk(d.fileName);
      const name = /'([^']*)'/.exec(d.text)?.[1] ?? '';
      // A `types` name the host found and the disk does not have.
      if (d.code === NO_TYPES && this.#given.hasTypes(name, file)) return [];
      const script = file && d.code === NO_MODULE ? this.#given.untyped(file, name) : undefined;
      // An import the host found, and found to be JavaScript: an error only where an implicit `any` is one.
      if (d.code === REMOVED_VALUE) return [];
      // The compiler runs with `noImplicitAny` on (`modules.ts`); where the project's options leave it off, so do its errors.
      if (IMPLICIT_ANY(d.code) && !(this.#options.noImplicitAny ?? this.#options.strict ?? true)) return [];
      if (script !== undefined && !(this.#options.noImplicitAny ?? this.#options.strict ?? true)) return [];
      return [
        {
          file: file ? this.getSourceFile(file) : undefined,
          start: d.pos,
          length: d.end - d.pos,
          code: script === undefined ? d.code : UNTYPED_MODULE,
          category: d.category,
          messageText: script === undefined ? messageOf(d) : `Could not find a declaration file for module '${name}'. '${script}' implicitly has an 'any' type.`,
        },
      ];
    });
  }
  #reported(question: string, file?: any): any[] {
    if (this.#next) return this.#now.#reported(question, file);
    return this.#diagnostics(this.#program[question](...(file ? [this.#given.toDisk(file.fileName)] : [])));
  }
  getSemanticDiagnostics = (file?: any) => this.#reported('getSemanticDiagnostics', file);
  getSyntacticDiagnostics = (file?: any) => this.#reported('getSyntacticDiagnostics', file);
  getDeclarationDiagnostics = (file?: any) => this.#reported('getDeclarationDiagnostics', file);
  getGlobalDiagnostics = () => this.#reported('getGlobalDiagnostics');
  getOptionsDiagnostics = () => this.#reported('getProgramDiagnostics');
  getConfigFileParsingDiagnostics = () => [];
  /**
   * Declarations only: nothing in the engine emits JavaScript.
   *
   * TypeScript 6 writes nothing for a file whose declaration has an error (a
   * name it "cannot be named") and reports `emitSkipped` for the program; every
   * other file is written. The compiler here writes the file and reports the
   * error beside it, so the file is dropped in this process.
   */
  emit = (target: any, write: any): any => this.#now.#declarations(target, write);
  #declarations(target: any, write: any): any {
    const result = this.#program.getDeclarationEmit(target ? [this.#given.toDisk(target.fileName)] : undefined);
    const failed = new Set<string>();
    for (const d of result.diagnostics) if (d.category === ts.DiagnosticCategory.Error && d.fileName) failed.add(d.fileName);
    const written: string[] = [];
    for (const [name, output] of result.outputFiles) {
      if (output.sourceFileName && failed.has(output.sourceFileName)) continue;
      written.push(name);
      write(this.#given.outputOf(name, output.sourceFileName), output.text, false, undefined, output.sourceFileName ? [this.#file(output.sourceFileName)] : []);
    }
    return {
      emitSkipped: result.emitSkipped || written.length < result.outputFiles.size,
      diagnostics: this.#diagnostics(result.diagnostics),
      emittedFiles: written,
    };
  }
}

/** The last program made of each host, by the one function ts-morph's two hosts have in common. */
const lastOf = new WeakMap<object, WeakRef<LayerProgram>>();
/**
 * The program of these roots, options and files, for a caller that had
 * `replaced`. ts-morph's program and its language service each ask for one of
 * the same files after every edit: the second is moved on from the first.
 */
export function programFor(given: readonly string[], options: any, host: any, replaced?: LayerProgram): LayerProgram {
  const roots = given.map(normalized);
  const standing = replaced?.standing();
  if (standing?.stands(roots, options, host)) return standing;
  const last = host.fileExists && lastOf.get(host.fileExists)?.deref();
  const program = new LayerProgram(roots, options, host, last?.reads(host) ? last : standing);
  if (host.fileExists) lastOf.set(host.fileExists, new WeakRef(program));
  if (standing) program.replace(standing);
  return program;
}

ts.createProgram = (first: any, options: any, host: any, before?: LayerProgram) => {
  if (first.projectReferences?.length > 0) throw new NotAnswered('the compiler layer does not answer ts.createProgram with project references');
  const asked = Array.isArray(first) ? { rootNames: first, options, host, oldProgram: before } : first;
  return programFor(asked.rootNames, asked.options, asked.host ?? ts.createCompilerHost(asked.options), asked.oldProgram);
};
ts.getPreEmitDiagnostics = (program: any, file?: any) => program.getSemanticDiagnostics(file);

ts.getDefaultLibFilePath = () => `${ownLibrary}/lib.d.ts`;
ts.getDefaultLibFileName = () => 'lib.d.ts';
ts.createCompilerHost = () => {
  const host = {
    getSourceFile: (name: string, target: unknown) => {
      // Through the host, so that a caller who puts a reader of its own there is read by it.
      const text = host.readFile(name);
      return text === undefined ? undefined : ts.createSourceFile(name, text, target);
    },
    getDefaultLibFileName: () => `${LIBRARY}/lib.d.ts`,
    getDefaultLibLocation: () => LIBRARY,
    getCurrentDirectory: ts.sys.getCurrentDirectory,
    getDirectories: ts.sys.getDirectories,
    fileExists: (p: string) => ts.sys.fileExists(onDisk(p)),
    readFile: (p: string) => ts.sys.readFile(onDisk(p)),
    directoryExists: ts.sys.directoryExists,
    realpath: ts.sys.realpath,
    getCanonicalFileName: (p: string) => (ts.sys.useCaseSensitiveFileNames ? p : p.toLowerCase()),
    useCaseSensitiveFileNames: () => ts.sys.useCaseSensitiveFileNames,
    getNewLine: () => ts.sys.newLine,
  };
  return host;
};
