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
import { createChecker } from './checker.js';
import { optionsFor } from './modules.js';
import { boundBy } from './nodes.js';
import { LIBRARY, ProgramFiles } from './program-files.js';
import { defaultModeOf } from './resolution.js';
import { compiler, CompilerStopped, libraryFolder, readingThrough } from './session.js';
import { NotAnswered, ts } from './syntax.js';
import { isNode, LayerSignature, LayerSymbol, LayerType, nativeOf, type Values } from './values.js';

const onDisk = (file: string): string => (file.startsWith(`${LIBRARY}/`) ? path.join(libraryFolder, file.slice(LIBRARY.length)) : file);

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

/** What a diagnostic says, with what follows from it: TypeScript 6's chain. */
const partOf = (d: any): any => ({ messageText: d.text, category: d.category, code: d.code, next: d.messageChain?.length > 0 ? d.messageChain.map(partOf) : undefined });
/** One that stands alone is plain text in TypeScript 6. */
const messageOf = (d: any): any => (d.messageChain?.length > 0 ? partOf(d) : d.text);

/** A file named by no path (a probe text) still needs one to be parsed. */
const NOWHERE = '/__carrick';

ts.createSourceFile = (name: string, text: string, target?: { impliedNodeFormat?: number } | number, _parents?: boolean, scriptKind?: number) => {
  const parsed = compiler().createSourceFile(path.isAbsolute(name) ? name : path.join(NOWHERE, name), text, scriptKind ? { scriptKind } : {});
  const file = parsed.sourceFile as any;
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

/**
 * The native snapshots the compiler still holds for a program of this layer.
 *
 * A snapshot is the compiler's own copy of the program, and it keeps it until it is let go or the
 * compiler ends. Capture builds several programs for one service, so a program nothing uses must
 * not keep its snapshot: it is let go when the program is collected. It is not let go when a
 * program takes its place: the engine still asks the old one (a retype reads the program the
 * project built before an edit), and the compiler refuses a question about a snapshot let go.
 */
const held = new Set<object>();
/** How many snapshots are held now: what a test counts. */
export const snapshotsHeld = (): number => held.size;
const collected = new FinalizationRegistry<object>((snapshot) => {
  held.delete(snapshot);
  try {
    (snapshot as any).dispose();
  } catch (error) {
    // It went with the compiler that held it. No request asked this, so an error here would end the process.
    if (!(error instanceof CompilerStopped)) console.error(`[sidecar] compiler layer: a snapshot was not let go: ${error}`);
  }
});

/** A host that gives the file with the text in it, and everything else as it was. */
const withFile = (host: any, added: AddedText): any =>
  new Proxy(host, {
    get(_, name) {
      if (name === 'getSourceFile') return (file: string, ...rest: unknown[]) => (file === added.file.fileName ? added.tree : host.getSourceFile(file, ...rest));
      const member = host[name];
      return typeof member === 'function' ? member.bind(host) : member;
    },
  });

/** The program as the compiler holds it, built of what the host gives (`program-files.ts`). */
function nativeProgram(files: ProgramFiles): { program: any; snapshot: any } {
  const { roots, options } = files;
  files.readAhead();
  const added = new Set<string>();
  for (;;) {
    const rootFiles = [...roots.filter((root) => !root.startsWith(`${LIBRARY}/`)), ...added].map(files.toDisk);
    const compilerOptions = optionsFor(options, roots);
    const moduleResolver = compiler().createModuleResolver(compilerOptions, { resolveModuleName: files.resolve });
    const snapshot = readingThrough(files, () => compiler().createSnapshot({ createPrograms: [{ rootFiles, compilerOptions, options: { moduleResolver } }] } as any));
    moduleResolver.dispose();
    files.check();
    const program = (snapshot.operation as any).createdPrograms[0];
    const apart = files.separate();
    const held = new Set<string>(program.getSourceFileNames());
    const missing = files.typeFiles().filter((name) => !held.has(files.toDisk(name)) && !added.has(name));
    if (!apart && missing.length === 0) return { program, snapshot };
    for (const name of missing) added.add(name);
    snapshot.dispose();
  }
}

export class LayerProgram implements Values {
  readonly checker: any;
  readonly nativeChecker: any;
  readonly #program: any;
  readonly #options: any;
  readonly #roots: readonly string[];
  readonly #host: any;
  readonly #given: ProgramFiles;
  readonly #snapshot: object;
  readonly #files = new Map<string, any>();
  readonly #types = new Map<number, LayerType>();
  readonly #symbols = new Map<number, LayerSymbol>();
  readonly #signatures = new Map<number, LayerSignature>();
  #all: any[] | undefined;
  #redirected: Map<string, any> | undefined;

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
    this.#given = new ProgramFiles(roots, options, host, before && before.#given);
    const { program, snapshot } = nativeProgram(this.#given);
    this.#program = program;
    this.#snapshot = snapshot;
    held.add(snapshot);
    collected.register(this, snapshot);
    this.structureIsReused = this.#given.built();
    this.nativeChecker = this.#program.getProject().checker;
    this.checker = createChecker(this.nativeChecker, this, {
      roots,
      fileId: (file) => this.#given.toDisk(file.fileName),
      declaringFile: (specifier, from, name) => this.#declaringFile(specifier, from, name),
      withText: (added) => new LayerProgram(roots, options, withFile(host, added), this, added),
    });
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
   * module, whose own name is all there is.
   */
  #declaringFile(specifier: string, from: any, name: string | undefined): string | undefined {
    const resolved = this.#given.answer(from.fileName, specifier, undefined)?.resolvedFileName;
    const module = resolved && this.getSourceFile(resolved);
    if (!module) return undefined;
    const exported = this.checker.getSymbolAtLocation(module);
    const named = exported && this.checker.getExportsOfModule(exported).find((each: any) => each.name === name);
    const symbol = named && named.flags & ts.SymbolFlags.Alias ? this.checker.getAliasedSymbol(named) : named;
    const file = symbol?.declarations?.[0]?.getSourceFile() ?? module;
    return file.fileName.replace(/(\.d)?\.[cm]?tsx?$/, '');
  }

  // ---- the two trees of one file

  /** The layer's tree of a file of the program: the host's own where its text is the one the program read. */
  #file(diskName: string): any {
    const name = this.#given.fromDisk(diskName);
    if (this.#of) return this.#of.getSourceFile(name);
    if (this.#files.has(name)) return this.#files.get(name);
    const inProgram = this.#program.getSourceFile(diskName);
    let file = inProgram && this.#given.tree(name);
    if (inProgram && file?.text !== inProgram.text) file = ts.createSourceFile(name, inProgram.text);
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
    if (!this.#of && boundBy.get(file) !== this) boundBy.set(file, this);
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
    const node = handle.resolve ? handle.resolve(this.#program.getProject()) : handle;
    const inProgram = node?.getSourceFile?.();
    if (typeof inProgram?.text !== 'string') return handle.resolve ? undefined : node;
    const file = this.#file(inProgram.fileName);
    if (node === inProgram) return file;
    const index = this.#added && file === this.#added.file ? this.#added.fromAdded(node.index) : node.index;
    return index === undefined ? this.#added!.stands.get(node.index) : file?.getOrCreateNodeAtIndex(index);
  }
  symbolOf(node: any): any {
    return this.checker.getSymbolOfNode(node);
  }
  /** Every symbol the name at `node` can mean, with its declaration and the places that name it. */
  references(node: any): { symbol: any; definition: any; references: any[] }[] {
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
  getCurrentDirectory = () => this.#host?.getCurrentDirectory?.() ?? process.cwd();
  getSourceFile = (name: string) => this.#redirects().get(name) ?? this.#file(this.#given.toDisk(name));
  getSourceFiles = () => (this.#all ??= [...this.#program.getSourceFileNames().map((name: string) => this.#file(name)).filter(Boolean), ...this.#redirects().values()]);
  /** The second installs of a package, each a file that stands for the one that was read, as TypeScript 6 has them. */
  #redirects(): Map<string, any> {
    if (!this.#redirected) {
      const held = new Set<string>(this.#program.getSourceFileNames().map(this.#given.fromDisk));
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
  isSourceFileDefaultLibrary = (file: any) => this.#program.isSourceFileDefaultLibrary(this.toNative(file));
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
  emit = (target: any, write: any) => {
    const result = this.#program.getDeclarationEmit(target ? [this.#given.toDisk(target.fileName)] : undefined);
    const failed = new Set<string>();
    for (const d of result.diagnostics) if (d.category === ts.DiagnosticCategory.Error && d.fileName) failed.add(d.fileName);
    const written: string[] = [];
    for (const [name, output] of result.outputFiles) {
      if (output.sourceFileName && failed.has(output.sourceFileName)) continue;
      written.push(name);
      write(this.#given.fromDisk(name), output.text, false, undefined, output.sourceFileName ? [this.#file(output.sourceFileName)] : []);
    }
    return {
      emitSkipped: result.emitSkipped || written.length < result.outputFiles.size,
      diagnostics: this.#diagnostics(result.diagnostics),
      emittedFiles: written,
    };
  };
}

ts.createProgram = (first: any, options: any, host: any, before?: LayerProgram) => {
  if (first.projectReferences?.length > 0) throw new NotAnswered('the compiler layer does not answer ts.createProgram with project references');
  const asked = Array.isArray(first) ? { rootNames: first, options, host, oldProgram: before } : first;
  return new LayerProgram(asked.rootNames, asked.options, asked.host ?? ts.createCompilerHost(asked.options), asked.oldProgram);
};
ts.getPreEmitDiagnostics = (program: any, file?: any) => program.getSemanticDiagnostics(file);

ts.getDefaultLibFilePath = () => path.join(libraryFolder, 'lib.d.ts');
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
