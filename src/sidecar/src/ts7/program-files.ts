/**
 * The files and imports of one program, as its host gives them.
 *
 * The compiler reads a program's files through this process, and asks here
 * what each import means, so a program is built of what the engine's host
 * says: files only the host has, files it hides, a name its resolver answers.
 *
 * Two things the compiler does not say are worked out here. It names the
 * folder an import is in, and not the file: the files of that folder that were
 * read and have the import are asked for. Where two of them mean different
 * files by one name (a Deno graph's remote modules all lie in one folder), each
 * is given a folder of its own, under a name only the compiler sees. And it
 * asks nothing for `/// <reference types>`: a file the host names there and
 * the program lacks is added to the roots.
 */

import * as path from 'node:path';
import { packageIn, readsJs, statedMode } from './resolution.js';
import { normalized } from './paths.js';
import { apiModule, libraryFolder, type FileCallbacks } from './session.js';
import { NotAnswered, ts } from './syntax.js';

const { serverFS } = apiModule('api/fs.js');

/**
 * Where the engine reads the default library (`default-library.ts`): a folder
 * on no disk. The compiler names the same files beside its executable, and
 * reads them from the engine's own folder (`libraryLink`, `session.ts`): no
 * question about them reaches a program's host.
 */
export const LIBRARY = '/node_modules/typescript/lib';
/** The folder of a file that shares an import's name with its neighbour and not its meaning. */
const OWN_FOLDER = '.carrick-own';

/**
 * Where a declaration file of the layer's own is, one in every program, which
 * declares nothing. With another text of it the compiler makes another program
 * of the same files, with a checker of its own. With another name, it asks for
 * every import again.
 */
const ASIDE = `/${OWN_FOLDER}/aside`;
export const isAside = (file: string): boolean => file.startsWith(ASIDE);

/**
 * The text the compiler is given for `text`. It drops a byte order mark from a
 * file's text and still counts it in places. TypeScript 6 keeps the mark and
 * counts it, which a space in its place does in both.
 */
export const asGiven = (text: string): string => (text.charCodeAt(0) === 0xfeff ? ` ${text.slice(1)}` : text);

const isLibrary = (file: string): boolean => file.startsWith(`${libraryFolder}/`);
const isInstalled = (file: string): boolean => file.includes('/node_modules/') || isLibrary(file);

/** An import's answer. Undefined: the host says the name means no file. */
export interface Answer {
  resolvedFileName: string;
  isExternalLibraryImport?: boolean;
  originalPath?: string;
  packageId?: any;
}
interface Import {
  name: string;
  mode: number | undefined;
  answer: Answer | undefined;
}

/** What of a file's text decides which other files a program has. */
const meanings = new WeakMap<object, string>();
function meant(file: any): string {
  let text = meanings.get(file);
  if (text === undefined) {
    const named = (each: any) => [each.text ?? each.fileName, each.parent?.kind, each.resolutionMode, ts.SyntaxKind[each.parent?.parent?.kind]];
    const lists = [file.imports, file.moduleAugmentations, file.referencedFiles, file.typeReferenceDirectives, file.libReferenceDirectives];
    meanings.set(file, (text = JSON.stringify([...lists.map((list) => (list ?? []).map(named)), [...(file.ambientModuleNames ?? [])], file.impliedNodeFormat])));
  }
  return text;
}
const sameOptions = (a: any, b: any): boolean => {
  const names = Object.keys({ ...a, ...b });
  return names.every((name) => a[name] === b[name] || JSON.stringify(a[name]) === JSON.stringify(b[name]));
};

/**
 * What of a host answers for an import. ts-morph puts the same functions on the
 * host of its program and on its language service's.
 */
const ANSWERS = ['fileExists', 'readFile', 'realpath', 'resolveModuleNames', 'resolveModuleNameLiterals', 'resolveTypeReferenceDirectives', 'resolveTypeReferenceDirectiveReferences'];
export const sameHost = (a: any, b: any): boolean => ANSWERS.every((name) => a[name] === b[name]);
const sameFile = (a: Answer | undefined, b: Answer | undefined): boolean => a?.resolvedFileName === b?.resolvedFileName;

export class ProgramFiles implements FileCallbacks {
  /** The files that were read through the host, with what their imports mean. */
  readonly #read = new Map<string, { file: any; imports: Import[]; types: (Answer | undefined)[] } | undefined>();
  /** The files read in each folder that import each name. */
  readonly #importers = new Map<string, string[]>();
  /** What was asked for a file that is not read here: an installed one. */
  #asked = new Map<string, Answer | undefined>();
  #lastIn = new Map<string, string>();
  #own = new Map<string, string>();
  #byOwn = new Map<string, string>();
  readonly #packages: Map<string, any>;
  readonly #cache: any;
  /** The files the program was named, or an import's answer names. */
  #named: Set<string>;
  /** The files found for each package, version and path in it: one install's, or more. */
  #installs = new Map<string, Set<string>>();
  /** The folders installs are linked in, by where the host says it found a file and where that is. */
  #links = new Map<string, string>();
  /** The imports whose answer is JavaScript the options do not read. */
  #untyped = new Map<string, string>();
  #automatic: (Answer | undefined)[] | undefined;
  #internal: Set<string> | undefined;
  /** A host's own failure. The compiler would report it as its own. */
  #failed: { error: unknown } | undefined;

  /** The program this one takes the place of, where an import of it still means what it did. Let go of once this one is built. */
  #before: ProgramFiles | undefined;
  #changed = false;
  /** The name of the layer's own file (`ASIDE`), and which text it has. */
  aside: string;
  #turns: number;

  /** `instead`: a tree to read in the place of the host's own of that file. */
  constructor(readonly roots: readonly string[], readonly options: any, readonly host: any, before?: ProgramFiles, readonly instead?: any) {
    this.#named = new Set(roots);
    this.aside = before?.aside ?? `${ASIDE}0.d.ts`;
    this.#turns = before ? before.#turns : 0;
    this.#before = before && sameOptions(before.options, options) ? before : undefined;
    // What an installed file's import found stays found, as it does for a file of the project (`read`).
    if (this.#before && sameHost(this.#before.host, host)) for (const [key, answer] of this.#before.#asked) if (answer) this.#asked.set(key, answer);
    const kept = host.getModuleResolutionCache?.()?.packages;
    this.#packages = kept instanceof Map ? kept : new Map();
    this.#cache = ts.createModuleResolutionCache(undefined, undefined, options, this.#packages);
  }

  // ---- names

  /** The compiler's name for a file of the engine's. */
  toDisk = (file: string): string => this.#own.get(file) ?? (file.startsWith(`${LIBRARY}/`) ? libraryFolder + file.slice(LIBRARY.length) : file);
  fromDisk = (given: string): string => {
    const file = normalized(given);
    return this.#byOwn.get(file) ?? (isLibrary(file) ? LIBRARY + file.slice(libraryFolder.length) : file);
  };

  // ---- what the compiler reads

  #ask<T>(ask: () => T, otherwise: T): T {
    if (this.#failed) return otherwise;
    try {
      return ask();
    } catch (error) {
      this.#failed = { error };
      return otherwise;
    }
  }
  readFile = (given: string): any =>
    this.#ask(() => {
      const name = normalized(given);
      if (isAside(name)) return `export {};\n// ${this.#turns}\n`;
      const file = this.fromDisk(name);
      if (path.basename(name) === 'package.json') return packageIn(path.dirname(name), this.host, this.#packages)?.text;
      this.#lastIn.set(path.dirname(name), file);
      if (!isInstalled(name)) {
        const text = this.read(file)?.file.text;
        return text === undefined ? undefined : asGiven(text);
      }
      if (this.host.fileExists && !this.host.fileExists(file)) return undefined;
      return ts.sys.fileExists(name) ? serverFS.useOS : this.host.readFile?.(file);
    }, undefined);
  fileExists = (given: string): any =>
    this.#ask(() => {
      const name = normalized(given);
      if (isAside(name)) return name === this.aside;
      if (!this.host.fileExists) return serverFS.useOS;
      if (path.basename(name) === 'package.json') return packageIn(path.dirname(name), this.host, this.#packages) !== undefined;
      // TypeScript 6 does not ask for a file it was named: a host may have its text and not say it exists.
      const file = this.fromDisk(name);
      return this.host.fileExists(file) || (this.#named.has(file) && this.read(file) !== undefined);
    }, false);
  directoryExists = (given: string): any =>
    this.#ask(() => {
      const name = normalized(given);
      return this.host.directoryExists && !libraryFolder.startsWith(name) ? this.host.directoryExists(name) : serverFS.useOS;
    }, false);
  realpath = (given: string): any =>
    this.#ask(() => {
      const name = normalized(given);
      if (isAside(name) || this.#byOwn.has(name)) return name;
      return !this.host.realpath ? serverFS.useOS : normalized(this.host.realpath(name));
    }, given);

  /** The layer's own file gets a text it did not have. */
  turnAside(): void {
    this.#turns += 1;
  }
  /** It gets a name it did not have. */
  renameAside(): void {
    this.turnAside();
    this.aside = `${ASIDE}${this.#turns}.d.ts`;
  }

  /** Throws what the host threw while the compiler was asking. */
  check(): void {
    if (this.#failed) throw this.#failed.error;
  }

  /** The host's file, asked for with the module format TypeScript 6's program says it has. A host of its own may leave that out. */
  #given(name: string): any {
    if (name === this.instead?.fileName) return this.instead;
    const languageVersion = this.options.target ?? ts.ScriptTarget.Latest;
    return this.host.getSourceFile(name, { languageVersion, impliedNodeFormat: ts.getImpliedNodeFormatForFile(name, this.#packages, this.host, this.options) });
  }
  /** A file of the project as the host gives it, its imports asked for as TypeScript 6 asks: all of a file's at once. */
  read(name: string): { file: any; imports: Import[]; types: (Answer | undefined)[] } | undefined {
    if (this.#read.has(name)) return this.#read.get(name);
    const file = this.#given(name);
    if (!file) {
      this.#read.set(name, undefined);
      return undefined;
    }
    const before = this.#before?.known(name);
    if (before?.file !== file) this.#changed ||= !before || meant(before.file) !== meant(file);
    const literals = [...(file.imports ?? []), ...(file.moduleAugmentations ?? []).filter((each: any) => ts.isStringLiteral(each))];
    // As TypeScript 6 rebuilds: what an untouched file's imports found stays found, and what they did not is asked again.
    const kept = before && before.file === file && before.imports.every((each) => each.answer) ? before : undefined;
    const answers = kept ? kept.imports.map((each) => each.answer) : literals.length === 0 ? [] : this.#modules(literals, name, file);
    const imports = literals.map((literal, i) => ({ name: literal.text, mode: ts.getModeForUsageLocation(file, literal, this.options), answer: answers[i] }));
    if (before && !kept) this.#changed ||= imports.some((each, i) => !sameFile(each.answer, before.imports[i]?.answer));
    const known = { file, imports, types: this.#types(file.typeReferenceDirectives ?? [], name, file) };
    if (before) this.#changed ||= known.types.some((each, i) => !sameFile(each, before.types[i]));
    this.#read.set(name, known);
    for (const each of new Set(imports.map((one) => one.name))) {
      const key = `${path.dirname(name)}\0${each}`;
      this.#importers.set(key, [...(this.#importers.get(key) ?? []), name]);
    }
    return known;
  }

  known(name: string) {
    return this.#read.get(name);
  }
  /**
   * Reads the project's files before the compiler asks for them, in TypeScript
   * 6's order. A file read while the compiler waits for it is parsed by a
   * question inside that one, and the compiler asks for the next meanwhile: a
   * project of some hundred files ran this process out of stack. A file left
   * out here is read when it is asked for, so only what the program is sure to
   * have is named: a host keeps what it was asked for.
   */
  readAhead(): void {
    const { options } = this;
    const isRead = (file: string) => !isInstalled(this.toDisk(file)) && (/\.[cm]?ts$/.test(file) || (/\.tsx$/.test(file) && !!options.jsx));
    const next = [...this.roots].reverse();
    const seen = new Set<string>();
    for (let name = next.pop(); name !== undefined; name = next.pop()) {
      if (seen.has(name) || isInstalled(this.toDisk(name))) continue;
      seen.add(name);
      const known = this.read(name);
      if (!known || options.noResolve) continue;
      const referenced = (known.file.referencedFiles ?? []).map((each: any) => normalized(path.resolve(path.dirname(name!), each.fileName)));
      const imported = known.imports.slice(0, known.file.imports?.length ?? 0).map((each) => each.answer?.resolvedFileName);
      next.push(...[...referenced, ...imported].filter((file) => file && isRead(file)).reverse());
    }
  }
  /** Whether the host still says what it said when these files were read. */
  stand(options: any, host: any): boolean {
    return sameOptions(this.options, options) && sameHost(this.host, host) && [...this.#read].every(([name, known]) => host.getSourceFile(name) === known?.file);
  }
  /**
   * What differs from the program this one takes the place of: the files with
   * another text, and whether an import or a file does too (`asks`). Where none
   * does, the compiler asks nothing about the rest, so what it asked about then
   * is taken over here. Undefined: a file is gone or the host is another one,
   * and the program is built anew.
   */
  moved(): { texts: string[]; asks: boolean } | undefined {
    const before = this.#before;
    if (!before || !sameHost(before.host, this.host)) return undefined;
    const texts: string[] = [];
    for (const [name, known] of before.#read) {
      // A file the compiler asked for by itself is not in `readAhead`.
      const now = this.read(name)?.file;
      if (!now !== !known) return undefined;
      if (now && now.text !== known!.file.text) texts.push(name);
    }
    for (const [key, script] of this.#untyped) before.#untyped.set(key, script);
    for (const name of this.#named) before.#named.add(name);
    this.#untyped = before.#untyped;
    this.#named = before.#named;
    this.#asked = before.#asked;
    this.#lastIn = before.#lastIn;
    this.#own = new Map(before.#own);
    this.#byOwn = new Map(before.#byOwn);
    this.#installs = before.#installs;
    this.#links = before.#links;
    return { texts, asks: this.#changed };
  }
  /** The program is built. Returns TypeScript 6's word for how much of the one before still holds: 2 all of its files and imports, 1 some, 0 none. */
  built(): number {
    const before = this.#before;
    this.#before = undefined;
    if (!before) return 0;
    const same = !this.#changed && before.roots.length === this.roots.length && this.roots.every((root, i) => root === before.roots[i]);
    return same ? 2 : 1;
  }

  // ---- what the host says a name means

  #modules(literals: any[], from: string, file: any): (Answer | undefined)[] {
    const { host, options } = this;
    const names = literals.map((literal) => literal.text);
    const answers: (Answer | undefined)[] = host.resolveModuleNameLiterals
      ? host.resolveModuleNameLiterals(literals, from, undefined, options, file, undefined).map((each: any) => each.resolvedModule)
      : host.resolveModuleNames
        ? host.resolveModuleNames(names, from, undefined, undefined, options, file)
        : literals.map((literal) => ts.resolveModuleName(literal.text, from, options, host, this.#cache, undefined, ts.getModeForUsageLocation(file, literal, options)).resolvedModule);
    return answers.map((answer, i) => {
      if (!answer || this.#takes(answer)) return answer;
      this.#untyped.set(`${from}\0${names[i]}`, answer.resolvedFileName);
      return undefined;
    });
  }
  /** JavaScript of a library is read only as deep as the options say. The compiler knows a library by its folder alone. */
  #takes(answer: Answer): boolean {
    const isJs = /\.[cm]?jsx?$/.test(answer.resolvedFileName);
    return !(isJs && answer.isExternalLibraryImport && !isInstalled(answer.resolvedFileName) && !(readsJs(this.options) && this.options.maxNodeModuleJsDepth > 0));
  }
  #types(references: readonly any[], from: string, file: any): (Answer | undefined)[] {
    if (references.length === 0) return [];
    const { host, options } = this;
    const names = references.map((each) => (typeof each === 'string' ? each : each.fileName));
    if (host.resolveTypeReferenceDirectiveReferences) {
      return host.resolveTypeReferenceDirectiveReferences(references, from, undefined, options, file, undefined).map((each: any) => each.resolvedTypeReferenceDirective);
    }
    if (host.resolveTypeReferenceDirectives) return host.resolveTypeReferenceDirectives(references, from, undefined, options, file?.impliedNodeFormat);
    return names.map((name, i) => ts.resolveTypeReferenceDirective(name, from, options, host, undefined, this.#cache, references[i].resolutionMode ?? file?.impliedNodeFormat).resolvedTypeReferenceDirective);
  }

  /** One import of a file that was not read here, or that has no such import of its own (the JSX runtime). */
  #one(name: string, from: string, mode: number | undefined): Answer | undefined {
    const key = `${from}\0${name}\0${mode ?? ''}`;
    if (!this.#asked.has(key)) {
      const literal = { kind: ts.SyntaxKind.StringLiteral, text: name };
      statedMode.set(literal, mode);
      this.#asked.set(key, this.#modules([literal], from, { fileName: from, imports: [literal], moduleAugmentations: [], impliedNodeFormat: undefined })[0]);
    }
    return this.#asked.get(key);
  }
  /** What `name` means in `file`. */
  answer(file: string, name: string, mode: number | undefined): Answer | undefined {
    const own = this.#read.get(file)?.imports.filter((each) => each.name === name) ?? [];
    if (own.length === 0) return this.#one(name, file, mode);
    return (own.find((each) => each.mode === mode) ?? own[0]).answer;
  }

  /** What `/// <reference types="name" />` means in `file`. */
  typeAnswer(file: string, name: string, mode: number | undefined): Answer | undefined {
    const known = this.#read.get(file);
    const at = known?.file.typeReferenceDirectives?.findIndex((each: any) => each.fileName === name) ?? -1;
    return at >= 0 ? known!.types[at] : this.#types([{ fileName: name, resolutionMode: mode }], file, undefined)[0];
  }

  /** The compiler's question: what `name` means to the files of `folder`. */
  resolve = (name: string, folder: string, mode: number | undefined): any =>
    this.#ask(() => {
      const importers = this.#byFolder(folder, name);
      const from = importers[0] ?? this.#lastIn.get(folder) ?? `${folder}/index.ts`;
      const answer = importers.length > 0 ? this.answer(from, name, mode) : this.#one(name, from, mode);
      if (!answer) return {};
      const { resolvedFileName, originalPath, packageId } = answer;
      this.#named.add(resolvedFileName);
      if (originalPath) this.#link(originalPath.split('/'), resolvedFileName.split('/'));
      if (packageId) {
        const id = JSON.stringify([packageId.name, packageId.subModuleName, packageId.version, packageId.peerDependencies]);
        this.#installs.set(id, (this.#installs.get(id) ?? new Set()).add(resolvedFileName));
      }
      return {
        resolvedFileName: this.toDisk(resolvedFileName),
        ...(originalPath ? { originalPath } : {}),
        ...(packageId ? { packageId: { ...packageId, peerDependencies: packageId.peerDependencies ?? '' } } : {}),
      };
    }, {});
  #link(linked: string[], real: string[]): void {
    while (linked.length > 1 && linked.at(-1) === real.at(-1)) {
      linked.pop();
      real.pop();
    }
    this.#links.set(linked.join('/'), real.join('/'));
  }
  /** Where a path the compiler wrote leads. It writes one through the folder an install is linked in, which can be on no disk. */
  behindLinks(file: string): string {
    for (let at = file; at !== path.dirname(at); at = path.dirname(at)) {
      const real = this.#links.get(at);
      if (real !== undefined) return real + file.slice(at.length);
    }
    return file;
  }
  #byFolder(folder: string, name: string): string[] {
    const alone = folder.includes(OWN_FOLDER) ? [...this.#own].find(([, own]) => path.dirname(own) === folder)?.[0] : undefined;
    if (alone) return this.#read.get(alone)?.imports.some((each) => each.name === name) ? [alone] : [];
    return (this.#importers.get(`${folder}\0${name}`) ?? []).filter((file) => !this.#own.has(file));
  }

  // ---- what a build shows to be missing

  /** Gives a folder of its own to each file whose import means another file than its neighbour's. True: some were. */
  separate(): boolean {
    const before = this.#own.size;
    for (const [key, files] of this.#importers) {
      const name = key.slice(key.indexOf('\0') + 1);
      const meaning = (file: string) =>
        JSON.stringify([...new Set(this.#read.get(file)!.imports.filter((each) => each.name === name).map((each) => JSON.stringify([each.mode, each.answer?.resolvedFileName])))].sort());
      const together = files.filter((file) => !this.#own.has(file));
      for (const file of together.slice(1)) {
        // Two modes of one name in one file are the compiler's to tell apart.
        if (meaning(file) === meaning(together[0])) continue;
        if (this.#read.get(file)!.file.referencedFiles?.length > 0) {
          throw new NotAnswered(`the compiler layer cannot give ${file} a folder of its own: it references files by path`);
        }
        const own = normalized(path.join(path.dirname(file), OWN_FOLDER, String(this.#own.size), path.basename(file)));
        this.#own.set(file, own);
        this.#byOwn.set(own, file);
      }
    }
    return this.#own.size > before;
  }
  /**
   * Where a declaration file the compiler wrote for `source` belongs: the folder
   * of its own the layer gave `source` is the compiler's to see, not the
   * program's, and the file beside its neighbours is the one its importers name.
   */
  outputOf(written: string, source: string | undefined): string {
    const apart = source !== undefined && this.#byOwn.has(normalized(source));
    return apart ? normalized(written).replace(new RegExp(`/${OWN_FOLDER}/\\d+/`), '/') : this.fromDisk(written);
  }
  /** The files the host names for `types` and `/// <reference types>`. */
  typeFiles(): string[] {
    return [...this.#automaticTypes(), ...[...this.#read.values()].flatMap((each) => each?.types ?? [])].flatMap((each) => (each?.resolvedFileName ? [each.resolvedFileName] : []));
  }
  #automaticNames = (): string[] => (this.options.types ?? []).filter((each: string) => each !== '*');
  #automaticTypes(): (Answer | undefined)[] {
    const folder = this.options.configFilePath ? path.dirname(this.options.configFilePath) : this.host.getCurrentDirectory?.() ?? process.cwd();
    return (this.#automatic ??= this.#types(this.#automaticNames(), normalized(path.join(folder, '__inferred type names__.ts')), undefined));
  }
  /** The files that are second installs of one `isIn` the program, with that one: the compiler reads one copy. */
  duplicates(isIn: (file: string) => boolean): Map<string, string> {
    const found = new Map<string, string>();
    for (const installs of this.#installs.values()) {
      const read = installs.size > 1 ? [...installs].find(isIn) : undefined;
      if (read) for (const file of installs) if (!isIn(file)) found.set(file, read);
    }
    return found;
  }
  /** The JavaScript a library's import was left at. */
  untyped = (file: string, name: string): string | undefined => this.#untyped.get(`${file}\0${name}`);
  /** Whether the host has the types the compiler says it cannot find: it looks for them on the disk only. */
  hasTypes(name: string, file: string | undefined): boolean {
    if (file !== undefined) return !!this.typeAnswer(file, name, undefined)?.resolvedFileName;
    return !!this.#automaticTypes()[this.#automaticNames().indexOf(name)]?.resolvedFileName;
  }

  /** Whether the program reached `file` only through a library, as TypeScript 6 marks it. */
  isExternal(file: string): boolean {
    if (!this.#internal) {
      const reached = new Set<string>();
      const next = [...this.roots];
      for (let name = next.pop(); name !== undefined; name = next.pop()) {
        if (reached.has(name)) continue;
        reached.add(name);
        const known = this.#read.get(name);
        if (!known) continue;
        for (const answer of [...known.imports.map((each) => each.answer), ...known.types]) {
          if (answer?.resolvedFileName && !answer.isExternalLibraryImport) next.push(answer.resolvedFileName);
        }
        for (const reference of known.file.referencedFiles ?? []) next.push(normalized(path.resolve(path.dirname(name), reference.fileName)));
      }
      for (const answer of this.#automatic ?? []) if (answer && !answer.isExternalLibraryImport) reached.add(answer.resolvedFileName);
      this.#internal = reached;
    }
    return !this.#internal.has(file);
  }

  /** The tree the host gave, where it was asked for one. */
  tree(name: string): any {
    return this.#read.get(name)?.file ?? this.#given(name);
  }
}
