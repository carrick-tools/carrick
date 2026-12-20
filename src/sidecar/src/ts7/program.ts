/**
 * Source files and programs.
 *
 * A file's syntax tree is read in this process; its types are in the
 * compiler's. The engine and ts-morph hold the tree they parsed, and the
 * compiler parses the same text again for its program, so a node passes from
 * one to the other by its place in the tree (`toNative`, `toLayer`).
 */

import * as path from 'node:path';
import { createChecker } from './checker.js';
import { optionsFor, resolverFor } from './modules.js';
import { compiler, libraryFolder } from './session.js';
import { boundBy } from './nodes.js';
import { ts } from './syntax.js';
import { isNode, LayerSignature, LayerSymbol, LayerType, nativeOf, type Values } from './values.js';

/**
 * Where the engine reads the default library (`default-library.ts`): a folder
 * on no disk. The compiler reads the same files beside its executable.
 */
const LIBRARY = '/node_modules/typescript/lib';
const toDisk = (p: string) => (p.startsWith(`${LIBRARY}/`) ? path.join(libraryFolder, p.slice(LIBRARY.length)) : p);
const fromDisk = (p: string) => (p.startsWith(`${libraryFolder}/`) ? LIBRARY + p.slice(libraryFolder.length) : p);

/** A file named by no path (a probe text) still needs one to be parsed. */
const NOWHERE = '/__carrick';

ts.createSourceFile = (name: string, text: string, _target?: unknown, _parents?: boolean, scriptKind?: number) => {
  const parsed = compiler().createSourceFile(path.isAbsolute(name) ? name : path.join(NOWHERE, name), text, scriptKind ? { scriptKind } : {});
  const file = parsed.sourceFile as any;
  // The tree is read from this process's copy, so the compiler need not hold its own.
  parsed.dispose();
  for (const member of ['fileName', 'resolvedPath']) {
    Object.defineProperty(file, member, { value: name, writable: true, configurable: true });
  }
  file.version = undefined;
  file.languageVersion = ts.ScriptTarget.ESNext;
  file.parseDiagnostics = [];
  file.hasNoDefaultLib = /^\/\/\/\s*<reference\s+no-default-lib\s*=\s*["']true["']/m.test(text);
  return file;
};
ts.createLanguageServiceSourceFile = (name: string, snapshot: any, target: unknown, version: string, parents: boolean, kind?: number) => {
  const file = ts.createSourceFile(name, snapshot.getText(0, snapshot.getLength()), target, parents, kind);
  file.version = version;
  return file;
};

const readDisk = (p: string): string | undefined => ts.sys.readFile(p);
const isPackageFile = (p: string) => p.includes('/node_modules/') || p.startsWith(`${libraryFolder}/`);

/** The program as the compiler holds it. Where the host's text of a file is not the disk's, the host's is read. */
function nativeProgram(roots: readonly string[], options: any, host: any): any {
  const files = roots.filter((root) => !root.startsWith(`${LIBRARY}/`)).map(toDisk);
  const texts: Record<string, string> = {};
  const read = new Set<string>();
  const readHost = (names: readonly string[]): boolean => {
    let found = false;
    for (const name of names) {
      if (read.has(name)) continue;
      read.add(name);
      const text = host?.getSourceFile?.(fromDisk(name), options.target)?.text;
      if (text === undefined || text === readDisk(name)) continue;
      texts[name] = text;
      found = true;
    }
    return found;
  };
  const program = () => {
    const snapshot = compiler().createSnapshot({
      createPrograms: [
        {
          rootFiles: files,
          compilerOptions: optionsFor(options, files),
          options: { moduleResolver: resolverFor(options, files) },
        },
      ],
      ...(Object.keys(texts).length > 0 ? { fileSystem: { kind: 'layer', files: texts } } : {}),
    } as any);
    return (snapshot.operation as any).createdPrograms[0];
  };
  readHost(files);
  let built = program();
  // A file only an import reaches can be edited in the host too, and its new text can reach others.
  while (readHost(built.getSourceFileNames().filter((name: string) => !isPackageFile(name)))) built = program();
  return built;
}

export class LayerProgram implements Values {
  readonly checker: any;
  readonly nativeChecker: any;
  readonly #program: any;
  readonly #options: any;
  readonly #roots: readonly string[];
  readonly #host: any;
  readonly #files = new Map<string, any>();
  readonly #types = new Map<number, LayerType>();
  readonly #symbols = new Map<number, LayerSymbol>();
  readonly #signatures = new Map<number, LayerSignature>();
  #all: any[] | undefined;

  constructor(roots: readonly string[], options: any, host: any) {
    this.#roots = roots;
    this.#options = options;
    this.#host = host;
    this.#program = nativeProgram(roots, options, host);
    this.nativeChecker = this.#program.getProject().checker;
    this.checker = createChecker(this.nativeChecker, this, {
      roots,
      fileId: (file) => toDisk(file.fileName),
      declaringFile: (specifier, from, name) => this.#declaringFile(specifier, from, name),
    });
  }

  /**
   * The file that declares `name` of the module `from` imports as `specifier`,
   * as the compiler names it: without its extension. Absent for an ambient
   * module, whose own name is all there is.
   */
  #declaringFile(specifier: string, from: any, name: string | undefined): string | undefined {
    const resolved = ts.resolveModuleName(specifier, toDisk(from.fileName), this.#options).resolvedModule?.resolvedFileName;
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
    const name = fromDisk(diskName);
    if (this.#files.has(name)) return this.#files.get(name);
    const inProgram = this.#program.getSourceFile(diskName);
    let file = inProgram && this.#host?.getSourceFile?.(name, this.#options.target);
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
    const inProgram = this.#program.getSourceFile(toDisk(file.fileName));
    if (!inProgram) throw new Error(`${file.fileName} is not in the program`);
    if (boundBy.get(file) !== this) boundBy.set(file, this);
    if (node === file) return inProgram;
    const found = inProgram.getOrCreateNodeAtIndex(node.index);
    if (found.kind !== node.kind || found.pos !== node.pos || found.end !== node.end) {
      throw new Error(`the program holds another text of ${file.fileName}`);
    }
    return found;
  }
  /** The layer's node for one of the compiler's, or for its handle to one. */
  toLayer(handle: any): any {
    const node = handle.resolve ? handle.resolve(this.#program.getProject()) : handle;
    const inProgram = node?.getSourceFile?.();
    if (typeof inProgram?.text !== 'string') return handle.resolve ? undefined : node;
    const file = this.#file(inProgram.fileName);
    return node === inProgram ? file : file?.getOrCreateNodeAtIndex(node.index);
  }
  symbolOf(node: any): any {
    return this.checker.getSymbolOfNode(node);
  }
  /** Every symbol the name at `node` can mean, with its declaration and the places that name it. */
  references(node: any): { symbol: any; definition: any; references: any[] }[] {
    return this.#program
      .getProject()
      .languageService.getReferencedSymbolsForNode(this.toNative(node), node.getStart())
      .map((found: any) => ({
        symbol: this.wrap(found.symbol),
        definition: this.toLayer(found.definition),
        references: found.references.map((reference: any) => this.toLayer(reference)),
      }));
  }

  // ---- values

  #once(kept: Map<number, any>, Made: new (value: any, within: Values) => any, value: any): any {
    let made = kept.get(value.id);
    if (!made) kept.set(value.id, (made = new Made(value, this)));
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
  getSourceFile = (name: string) => this.#file(toDisk(name));
  getSourceFiles = () => (this.#all ??= this.#program.getSourceFileNames().map((name: string) => this.#file(name)).filter(Boolean));
  isSourceFileFromExternalLibrary = (file: any) => this.#program.isSourceFileFromExternalLibrary(this.toNative(file));
  isSourceFileDefaultLibrary = (file: any) => this.#program.isSourceFileDefaultLibrary(this.toNative(file));
  getModeForUsageLocation = (file: any, usage: any) => this.#program.getModeForUsageLocation(toDisk(file.fileName), this.toNative(usage));
  getResolvedModule = (file: any, name: string, mode: unknown) => {
    const found = this.#program.getResolvedModule(toDisk(file.fileName), name, mode);
    return found && { resolvedModule: found.resolvedFileName ? found : found.resolvedModule };
  };
  #diagnostics(list: readonly any[]): any[] {
    return list.map((d) => ({
      file: d.fileName ? this.#file(d.fileName) : undefined,
      start: d.pos,
      length: d.end - d.pos,
      code: d.code,
      category: d.category,
      messageText: d.text,
    }));
  }
  #reported(question: string, file?: any): any[] {
    return this.#diagnostics(this.#program[question](...(file ? [toDisk(file.fileName)] : [])));
  }
  getSemanticDiagnostics = (file?: any) => this.#reported('getSemanticDiagnostics', file);
  getSyntacticDiagnostics = (file?: any) => this.#reported('getSyntacticDiagnostics', file);
  getDeclarationDiagnostics = (file?: any) => this.#reported('getDeclarationDiagnostics', file);
  getGlobalDiagnostics = () => this.#reported('getGlobalDiagnostics');
  getOptionsDiagnostics = () => this.#reported('getProgramDiagnostics');
  getConfigFileParsingDiagnostics = () => [];
  /** Declarations only: nothing in the engine emits JavaScript. */
  emit = (target: any, write: any) => {
    const result = this.#program.getDeclarationEmit(target ? [toDisk(target.fileName)] : undefined);
    for (const [name, output] of result.outputFiles) {
      write(fromDisk(name), output.text, false, undefined, output.sourceFileName ? [this.#file(output.sourceFileName)] : []);
    }
    return {
      emitSkipped: result.emitSkipped,
      diagnostics: this.#diagnostics(result.diagnostics),
      emittedFiles: [...result.outputFiles.keys()],
    };
  };
}

ts.createProgram = (first: any, options: any, host: any) => {
  const asked = Array.isArray(first) ? { rootNames: first, options, host } : first;
  return new LayerProgram(asked.rootNames, asked.options, asked.host ?? ts.createCompilerHost(asked.options));
};
ts.getPreEmitDiagnostics = (program: any, file?: any) => program.getSemanticDiagnostics(file);

ts.getDefaultLibFilePath = () => path.join(libraryFolder, 'lib.d.ts');
ts.getDefaultLibFileName = () => 'lib.d.ts';
ts.createCompilerHost = () => ({
  getSourceFile: (name: string, target: unknown) => {
    const text = readDisk(toDisk(name));
    return text === undefined ? undefined : ts.createSourceFile(name, text, target);
  },
  getDefaultLibFileName: () => `${LIBRARY}/lib.d.ts`,
  getDefaultLibLocation: () => LIBRARY,
  getCurrentDirectory: ts.sys.getCurrentDirectory,
  getDirectories: ts.sys.getDirectories,
  fileExists: (p: string) => ts.sys.fileExists(toDisk(p)),
  readFile: (p: string) => readDisk(toDisk(p)),
  directoryExists: ts.sys.directoryExists,
  realpath: ts.sys.realpath,
  getCanonicalFileName: (p: string) => (ts.sys.useCaseSensitiveFileNames ? p : p.toLowerCase()),
  useCaseSensitiveFileNames: () => ts.sys.useCaseSensitiveFileNames,
  getNewLine: () => ts.sys.newLine,
});
