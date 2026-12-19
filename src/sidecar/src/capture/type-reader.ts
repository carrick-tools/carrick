/**
 * What the judge's walks ask a compiler about the probes' types, and the two
 * compilers that answer.
 *
 * The judge's type errors come from `tsc`, which is TypeScript 7 wherever its
 * native executable is installed. The walks that run after it (fact-ness, the
 * field report, the dispatch union, foreign declarations) read the same probes,
 * and two of them set verdicts, so they read them through the same compiler
 * and the same default library (`readNativeProbes`). A native compiler that
 * fails or stops answering leaves the pairs unchecked (`WalkFailure`); no other
 * compiler is asked instead. TypeScript 6 answers (`openProbeProgram`) only on
 * a host where it is also the judge, because no native compiler is installed,
 * and for the capture, which reads its own programs through `typescriptReader`.
 *
 * Each compiler numbers its own flags and node kinds, and TypeScript 7 hands a
 * declaration over as a handle, so a walk never reads one of those itself.
 *
 * Seam: node builtins + `typescript` + this bundle. TypeScript 7's API is
 * imported for its types only, and loaded at run time from the package beside
 * the executable: the surface lister is one file bundled from this code, and
 * an install may carry neither.
 */

import * as fs from 'node:fs';
import type { ChildProcess } from 'node:child_process';
import * as path from 'node:path';
import { pathToFileURL } from 'node:url';
import { Worker } from 'node:worker_threads';
import ts from 'typescript';
import type { Node as NativeNode } from 'typescript-native/ast';
import type * as native from 'typescript-native/sync';
import { sidecarCompilerOptions } from './compiler-options.js';

/** A type, as a walk holds one. One type is one object, so `===` tells two apart. */
export interface ReadType {
  readonly flags: number;
}

export interface ReadSymbol {
  readonly name: string;
}

/** A node the walk reads a member's type at. */
export interface ReadNode {
  readonly kind: number;
}

/** One declaration of a symbol. */
export interface ReadDeclaration {
  readonly fileName: string;
  /** Its source text. */
  text(): string;
  /** Whether it is, or is written inside, an interface or class that merges
   * into a symbol the default library declares: the augmentation itself, a
   * member it adds, or a type literal written in that member. */
  mergesIntoDefaultLibrary(): boolean;
}

/** The `TypeFlags` a walk tests, in the reader's own numbers. */
export type ReadFlags = Readonly<
  Record<
    | 'Any'
    | 'Unknown'
    | 'Never'
    | 'Undefined'
    | 'Null'
    | 'String'
    | 'Number'
    | 'Boolean'
    | 'StringLiteral'
    | 'NumberLiteral'
    | 'BooleanLiteral'
    | 'Object'
    | 'Union'
    | 'Intersection',
    number
  >
>;

export interface TypeReader<
  T extends ReadType = ReadType,
  S extends ReadSymbol = ReadSymbol,
  N extends ReadNode = ReadNode,
> {
  readonly flags: ReadFlags;
  /** TypeScript's unresolved-reference placeholder, which carries the `Any`
   * flag but is nobody's `any`. */
  isErrorPlaceholder(type: T): boolean;
  /** The members of a union or an intersection. */
  partsOf(type: T): readonly T[];
  /** What each call signature, then each construct signature, returns. */
  returnTypes(type: T): readonly T[];
  typeArguments(type: T): readonly T[];
  indexInfos(type: T): readonly { readonly key: T; readonly value: T }[];
  properties(type: T): readonly S[];
  aliasSymbol(type: T): S | undefined;
  symbol(type: T): S | undefined;
  /** The type of a member, read at `at`. */
  typeOf(member: S, at: N): T;
  isOptional(member: S): boolean;
  /** The printed key of a member keyed by a unique symbol, `[Symbol.iterator]`. */
  symbolKey(member: S): string | undefined;
  declaredInDefaultLibrary(symbol: S): boolean;
  declarations(symbol: S): readonly ReadDeclaration[];
  nonNullable(type: T): T;
  isArrayLike(type: T): boolean;
  isTuple(type: T): boolean;
  isTrueLiteral(type: T): boolean;
  numberIndexType(type: T): T | undefined;
  /** The compiler's assignability relation, the one `tsc` checks the probe's
   * own assignment with. */
  isAssignableTo(source: T, target: T): boolean;
  print(type: T): string;
}

/** A type and the node of the probe it was read at. */
export interface TypeAt {
  type: ReadType;
  at: ReadNode;
}

/** The assembled probes, opened by one compiler for every walk. */
export interface ProbeProgram {
  types: TypeReader;
  /** The declared type of one of a probe's imported surface aliases. */
  importedAlias(fileName: string, localName: string): TypeAt | undefined;
  /** The type of one of a probe's declared consts. */
  declaredConst(fileName: string, name: string): TypeAt | undefined;
  /** The files `wanted` names, parsed. */
  sourceFiles(wanted: (fileName: string) => boolean): ts.SourceFile[];
}

// ---- Shared by the two -----------------------------------------------------

/** The node tests the probe reads below need; TypeScript 7 has its own. */
type NodeTests = Pick<
  typeof ts,
  | 'isImportDeclaration'
  | 'isNamedImports'
  | 'isVariableStatement'
  | 'isIdentifier'
  | 'isInterfaceDeclaration'
  | 'isClassDeclaration'
  | 'isSourceFile'
>;

function importName(file: ts.SourceFile, is: NodeTests, localName: string): ts.Identifier | undefined {
  for (const statement of file.statements) {
    if (!is.isImportDeclaration(statement)) continue;
    const bindings = statement.importClause?.namedBindings;
    if (!bindings || !is.isNamedImports(bindings)) continue;
    for (const element of bindings.elements) {
      if (element.name.text === localName) return element.name;
    }
  }
  return undefined;
}

function constName(file: ts.SourceFile, is: NodeTests, name: string): ts.Identifier | undefined {
  for (const statement of file.statements) {
    if (!is.isVariableStatement(statement)) continue;
    for (const declaration of statement.declarationList.declarations) {
      if (is.isIdentifier(declaration.name) && declaration.name.text === name) return declaration.name;
    }
  }
  return undefined;
}

/** `ReadDeclaration.mergesIntoDefaultLibrary`, given whether the symbol a
 * name declares has a declaration in the default library. */
function mergesIntoDefaultLibrary(
  declaration: ts.Node,
  is: NodeTests,
  nameIsLibrary: (name: ts.Identifier) => boolean
): boolean {
  for (let n: ts.Node | undefined = declaration; n && !is.isSourceFile(n); n = n.parent) {
    if (!is.isInterfaceDeclaration(n) && !is.isClassDeclaration(n)) continue;
    return n.name !== undefined && nameIsLibrary(n.name);
  }
  return false;
}

// ---- TypeScript 6 ----------------------------------------------------------

/** Not in the public `TypeChecker` surface, with the same standing as the
 * `intrinsicName` read below. */
type CheckerWithRelation = ts.TypeChecker & {
  isTypeAssignableTo(source: ts.Type, target: ts.Type): boolean;
};

export function typescriptReader(
  program: ts.Program,
  checker: ts.TypeChecker
): TypeReader<ts.Type, ts.Symbol, ts.Node> {
  const inLibrary = (d: ts.Declaration): boolean =>
    program.isSourceFileDefaultLibrary(d.getSourceFile());
  return {
    flags: ts.TypeFlags,
    // `intrinsicName` is internal, stable since TS 1.x.
    isErrorPlaceholder: (t) =>
      (t.flags & ts.TypeFlags.Any) !== 0 &&
      (t as unknown as { intrinsicName?: string }).intrinsicName === 'error',
    partsOf: (t) => (t as ts.UnionOrIntersectionType).types,
    returnTypes: (t) =>
      [...t.getCallSignatures(), ...t.getConstructSignatures()].map((s) => s.getReturnType()),
    typeArguments: (t) =>
      (t as ts.ObjectType).objectFlags & ts.ObjectFlags.Reference
        ? checker.getTypeArguments(t as ts.TypeReference)
        : [],
    indexInfos: (t) =>
      checker.getIndexInfosOfType(t).map((info) => ({ key: info.keyType, value: info.type })),
    properties: (t) => t.getProperties(),
    aliasSymbol: (t) => t.aliasSymbol,
    symbol: (t) => t.getSymbol(),
    typeOf: (member, at) => checker.getTypeOfSymbolAtLocation(member, at),
    isOptional: (member) => (member.flags & ts.SymbolFlags.Optional) !== 0,
    symbolKey: (member) =>
      (member.escapedName as string).startsWith('__@') ? checker.symbolToString(member) : undefined,
    declaredInDefaultLibrary: (symbol) => {
      const declaration = symbol.valueDeclaration ?? symbol.declarations?.[0];
      return declaration !== undefined && inLibrary(declaration);
    },
    declarations: (symbol) =>
      (symbol.declarations ?? []).map((d) => ({
        fileName: d.getSourceFile().fileName,
        text: () => d.getText(),
        mergesIntoDefaultLibrary: () =>
          mergesIntoDefaultLibrary(d, ts, (name) =>
            (checker.getSymbolAtLocation(name)?.declarations ?? []).some(inLibrary)
          ),
      })),
    nonNullable: (t) => checker.getNonNullableType(t),
    isArrayLike: (t) => checker.isArrayLikeType(t),
    isTuple: (t) => checker.isTupleType(t),
    isTrueLiteral: (t) => t === checker.getTrueType(),
    numberIndexType: (t) => checker.getIndexTypeOfType(t, ts.IndexKind.Number),
    isAssignableTo: (source, target) =>
      (checker as CheckerWithRelation).isTypeAssignableTo(source, target),
    print: (t) =>
      checker.typeToString(
        t,
        undefined,
        ts.TypeFormatFlags.NoTruncation | ts.TypeFormatFlags.InTypeAlias
      ),
  };
}

/** Open the planned probes on TypeScript 6; `undefined` when no program can be
 * built. */
export function openProbeProgram(
  probesDir: string,
  plans: readonly { readonly fileName: string }[]
): ProbeProgram | undefined {
  const configPath = path.join(probesDir, 'tsconfig.json');
  const probes = plans
    .map((plan) => path.join(probesDir, 'probes', plan.fileName))
    .filter((f) => fs.existsSync(f));
  if (probes.length === 0 || !fs.existsSync(configPath)) return undefined;
  try {
    const raw = ts.readConfigFile(configPath, (f) => fs.readFileSync(f, 'utf8'));
    if (raw.error) return undefined;
    const parsed = ts.parseJsonConfigFileContent(raw.config, ts.sys, probesDir);
    const program = ts.createProgram(
      probes,
      sidecarCompilerOptions({ ...parsed.options, noEmit: true })
    );
    const checker = program.getTypeChecker();
    const probe = (name: string) => program.getSourceFile(path.join(probesDir, 'probes', name));
    return {
      types: typescriptReader(program, checker),
      importedAlias: (fileName, localName) => {
        const file = probe(fileName);
        const at = file && importName(file, ts, localName);
        const local = at && checker.getSymbolAtLocation(at);
        if (!local) return undefined;
        const target =
          local.flags & ts.SymbolFlags.Alias ? checker.getAliasedSymbol(local) : local;
        return { type: checker.getDeclaredTypeOfSymbol(target), at };
      },
      declaredConst: (fileName, name) => {
        const file = probe(fileName);
        const at = file && constName(file, ts, name);
        return at && { type: checker.getTypeAtLocation(at), at };
      },
      sourceFiles: (wanted) => program.getSourceFiles().filter((sf) => wanted(sf.fileName)),
    };
  } catch {
    return undefined;
  }
}

// ---- TypeScript 7 ----------------------------------------------------------

type NativeApi = typeof native;

/** How long one answer may take before the compiler counts as hung. The
 * slowest answer measured, opening 944 probes, took 0.4 s. */
export const DEFAULT_WALK_ANSWER_LIMIT_MS = 60_000;

/** The native compiler did not finish the walks, so they say nothing. */
export class WalkFailure extends Error {
  constructor(
    readonly kind: 'timeout' | 'failed',
    message: string,
    /** How its process ended. */
    readonly end: { exitCode: number | null; signal: NodeJS.Signals | null }
  ) {
    super(message);
  }
}

/**
 * Run `read` over the assembled probes opened on TypeScript 7: the API of the
 * package at `packageDir`, driving the native compiler at `tscPath` in a child
 * process that ends before this returns. Rejects with a `WalkFailure` on any
 * error, which a missing package, two versions (the protocol between the two
 * halves carries none) and an answer that takes longer than `answerLimitMs` are.
 */
export async function readNativeProbes<R>(
  probesDir: string,
  tscPath: string,
  packageDir: string,
  answerLimitMs: number,
  read: (opened: ProbeProgram) => R
): Promise<R> {
  let session: native.API | undefined;
  let child: ChildProcess | undefined;
  let watch: AnswerWatch | undefined;
  try {
    const versionOf = (dir: string): string =>
      JSON.parse(fs.readFileSync(path.join(dir, 'package.json'), 'utf8')).version;
    const [api, executable] = [packageDir, path.join(path.dirname(tscPath), '..')].map(versionOf);
    if (api !== executable) {
      throw new Error(`its API is ${api} and its executable is ${executable}`);
    }
    const load = (rel: string) => import(pathToFileURL(path.join(packageDir, 'dist', rel)).href);
    const compiler = (await load('api/sync/api.js')) as NativeApi;
    const is = (await load('ast/is.js')) as NodeTests;
    session = new compiler.API({ cwd: probesDir, tsserverPath: tscPath });
    const { channel } = (session as unknown as { client: { channel: NativeChannel } }).client;
    child = channel.child;
    watch = watchAnswers(channel, answerLimitMs);
    const snapshot = session.createSnapshot({
      openProjects: [path.join(probesDir, 'tsconfig.json')],
      ensurePrograms: true,
    });
    const [project] = snapshot.getProjects();
    if (!project) throw new Error('the probes opened as no project');
    return read(nativeProbes(compiler, is, project, probesDir));
  } catch (e) {
    const hung = watch?.timedOut() === true;
    throw new WalkFailure(
      hung ? 'timeout' : 'failed',
      hung
        ? `the type checker did not answer within ${answerLimitMs / 1000} s`
        : `the type checker failed: ${(e instanceof Error ? e.message : String(e)).split('\n')[0]}`,
      await endOf(child)
    );
  } finally {
    watch?.stop();
    try {
      session?.close();
    } catch {
      // A dead child cannot answer the goodbye, and the API throws that after
      // it has closed the child's pipes.
    }
  }
}

/** The pipe to the native compiler. Not in the API's typings; a release that
 * moves it fails here at the first call, not at the first hang. */
interface NativeChannel {
  child: ChildProcess;
  requestSync(method: string, payload: string): string;
  requestBinarySync(method: string, payload: Uint8Array): Uint8Array;
}

interface AnswerWatch {
  timedOut(): boolean;
  stop(): void;
}

/** The slots of the memory the watch shares with its thread. */
const ANSWERS = 0;
const STOPPED = 1;
const TIMED_OUT = 2;

/**
 * Kill the compiler when no answer has come for `limitMs` (and less than twice
 * that). A request blocks this thread in a read of the pipe, where no timer of
 * its own can fire, so another thread watches the count of answers; the kill
 * closes the pipe and the blocked request throws.
 */
function watchAnswers(channel: NativeChannel, limitMs: number): AnswerWatch {
  const shared = new Int32Array(new SharedArrayBuffer(3 * Int32Array.BYTES_PER_ELEMENT));
  for (const name of ['requestSync', 'requestBinarySync'] as const) {
    const ask = channel[name].bind(channel) as (...args: unknown[]) => never;
    channel[name] = (...args: unknown[]) => {
      const answer = ask(...args);
      Atomics.add(shared, ANSWERS, 1);
      return answer;
    };
  }
  const thread = new Worker(
    `const { workerData: { shared, pid, limitMs } } = process.getBuiltinModule('node:worker_threads');
    let seen;
    do {
      seen = Atomics.load(shared, ${ANSWERS});
      if (Atomics.wait(shared, ${STOPPED}, 0, limitMs) !== 'timed-out') process.exit();
    } while (Atomics.load(shared, ${ANSWERS}) !== seen);
    Atomics.store(shared, ${TIMED_OUT}, 1);
    process.kill(pid, 'SIGKILL');`,
    { eval: true, workerData: { shared, pid: channel.child.pid, limitMs } }
  );
  thread.unref();
  return {
    timedOut: () => Atomics.load(shared, TIMED_OUT) === 1,
    stop: () => {
      Atomics.store(shared, STOPPED, 1);
      Atomics.notify(shared, STOPPED);
    },
  };
}

/** How a child that failed ended, killing it when it still runs. */
async function endOf(child: ChildProcess | undefined): Promise<WalkFailure['end']> {
  if (child?.pid === undefined) return { exitCode: null, signal: null };
  if (child.exitCode === null && child.signalCode === null) {
    const exited = new Promise<void>((resolve) => child.once('exit', () => resolve()));
    // Already dead is the usual case: the exit waits for this thread's loop.
    const grace = setTimeout(() => child.kill('SIGKILL'), 1_000);
    await exited;
    clearTimeout(grace);
  }
  return { exitCode: child.exitCode, signal: child.signalCode };
}

function nativeProbes(
  compiler: NativeApi,
  is: NodeTests,
  project: native.Project,
  probesDir: string
): ProbeProgram {
  const { program, checker } = project;
  const { TypeFlags, ObjectFlags, SymbolFlags, TypeFormatFlags, IndexKind } = compiler;
  // The syntax readers above are written over TypeScript 6's node types; a
  // node of 7's has the same members under its own kind numbers.
  const asSyntax = (node: unknown) => node as ts.Node;
  const asNative = (node: ts.Node) => node as unknown as NativeNode;

  type Handle = native.Symbol['declarations'][number];
  const libraryFile = new Map<string, boolean>();
  const inLibrary = (d: Handle): boolean => {
    let known = libraryFile.get(d.path);
    if (known === undefined) {
      known = program.getSourceFileMetadataByPath(d.path)?.isDefaultLibrary === true;
      libraryFile.set(d.path, known);
    }
    return known;
  };
  // A handle carries its file's canonical path, lower-cased where the file
  // system ignores case, so the name is looked up rather than read off it.
  let names: Map<string, string> | undefined;
  const fileNameOf = (d: Handle): string => {
    names ??= new Map(
      program.getSourceFileNames().map((name) => [program.getCanonicalFileName(name), name])
    );
    return names.get(d.path) ?? d.path;
  };
  const nodeOf = (d: Handle): ts.Node => {
    const node = d.resolve(project);
    if (!node) throw new Error('a declaration did not resolve to its node');
    return asSyntax(node);
  };

  const types: TypeReader<native.Type, native.Symbol, NativeNode> = {
    flags: TypeFlags,
    isErrorPlaceholder: (t) => t.isErrorType(),
    partsOf: (t) => (t as native.UnionType).getTypes(),
    returnTypes: (t) =>
      [...t.getCallSignatures(), ...t.getConstructSignatures()].map((s) =>
        checker.getReturnTypeOfSignature(s)
      ),
    typeArguments: (t) =>
      t.isTypeReference() ? checker.getTypeArguments(t) : [],
    indexInfos: (t) =>
      t.getIndexInfos().map((info) => ({ key: info.keyType, value: info.valueType })),
    properties: (t) => t.getProperties(),
    aliasSymbol: (t) => t.getAliasSymbol(),
    symbol: (t) => t.getSymbol(),
    typeOf: (member, at) => checker.getTypeOfSymbolAtLocation(member, at),
    isOptional: (member) => (member.flags & SymbolFlags.Optional) !== 0,
    symbolKey: (member) =>
      member.escapedName.startsWith('__@') ? checker.symbolToString(member) : undefined,
    declaredInDefaultLibrary: (symbol) => {
      const declaration = symbol.valueDeclaration ?? symbol.declarations[0];
      return declaration !== undefined && inLibrary(declaration);
    },
    declarations: (symbol) =>
      symbol.declarations.map((d) => ({
        fileName: fileNameOf(d),
        text: () => nodeOf(d).getText(),
        mergesIntoDefaultLibrary: () =>
          mergesIntoDefaultLibrary(nodeOf(d), is, (name) =>
            (checker.getSymbolAtLocation(asNative(name))?.declarations ?? []).some(inLibrary)
          ),
      })),
    nonNullable: (t) => t.getNonNullableType(),
    isArrayLike: (t) => checker.isArrayLikeType(t),
    isTuple: (t) => checker.isTupleType(t),
    isTrueLiteral: (t) => t === checker.getTrueType(),
    numberIndexType: (t) => checker.getIndexTypeOfType(t, IndexKind.Number),
    isAssignableTo: (source, target) => checker.isTypeAssignableTo(source, target),
    print: (t) =>
      checker.typeToString(
        t,
        undefined,
        TypeFormatFlags.NoTruncation | TypeFormatFlags.InTypeAlias
      ),
  };

  // A probe the program does not hold would read as a pair with no finding.
  const probe = (name: string): ts.SourceFile => {
    const file = program.getSourceFile(path.join(probesDir, 'probes', name));
    if (!file) throw new Error(`the program does not hold the probe ${name}`);
    return asSyntax(file) as ts.SourceFile;
  };
  return {
    types,
    importedAlias: (fileName, localName) => {
      const name = importName(probe(fileName), is, localName);
      const at = name && asNative(name);
      const local = at && checker.getSymbolAtLocation(at);
      if (!local) return undefined;
      const target = local.flags & SymbolFlags.Alias ? checker.getAliasedSymbol(local) : local;
      return { type: checker.getDeclaredTypeOfSymbol(target), at };
    },
    declaredConst: (fileName, name) => {
      const found = constName(probe(fileName), is, name);
      const at = found && asNative(found);
      return at && { type: checker.getTypeAtLocation(at), at };
    },
    // Syntax only, so TypeScript 6's parser reads the text.
    sourceFiles: (wanted) =>
      program
        .getSourceFileNames()
        .filter(wanted)
        .map((f) => ts.createSourceFile(f, fs.readFileSync(f, 'utf8'), ts.ScriptTarget.Latest)),
  };
}
