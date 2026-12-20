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
 * Asking TypeScript 7 is a round trip to its process, about a hundred a pair,
 * so a walk is a generator (`Asks`) that hands each question out and takes the
 * answer back. `ProbeProgram.walkEach` runs the walks of many pairs side by
 * side and sends the next question of each in one request. TypeScript 6 has
 * every answer in this process: the same walks run over it to their end, one
 * after the other, without handing anything out.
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

/** A walk, or one question of a walk: what it hands out on the way is for the
 * compiler's process, and what it returns is the answer. */
export type Asks<R> = Iterable<native.APIRequestGeneratorYield, R, any>;

/** An answer this process already has. The capture walks whole surfaces over
 * TypeScript 6, where a generator for every question doubles the walks' time. */
class Known<R> {
  constructor(private readonly value: R) {}
  [Symbol.iterator](): this {
    return this;
  }
  next(): IteratorReturnResult<R> {
    return { done: true, value: this.value };
  }
}
export const known = <R>(value: R): Asks<R> => new Known(value);

/** Run a walk over TypeScript 6, which hands nothing out, to its end. */
export function finish<R>(walk: Asks<R>): R {
  const step = walk[Symbol.iterator]().next();
  if (!step.done) throw new Error('a walk in this process asked another one');
  return step.value;
}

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
  text(): Asks<string>;
  /** Whether it is, or is written inside, an interface or class that merges
   * into a symbol the default library declares: the augmentation itself, a
   * member it adds, or a type literal written in that member. */
  mergesIntoDefaultLibrary(): Asks<boolean>;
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
  partsOf(type: T): Asks<readonly T[]>;
  /** What each call signature, then each construct signature, returns. */
  returnTypes(type: T): Asks<readonly T[]>;
  typeArguments(type: T): Asks<readonly T[]>;
  indexInfos(type: T): Asks<readonly { readonly key: T; readonly value: T }[]>;
  properties(type: T): Asks<readonly S[]>;
  aliasSymbol(type: T): Asks<S | undefined>;
  symbol(type: T): Asks<S | undefined>;
  /** The type of a member, read at `at`. */
  typeOf(member: S, at: N): Asks<T>;
  isOptional(member: S): boolean;
  /** The printed key of a member keyed by a unique symbol, `[Symbol.iterator]`. */
  symbolKey(member: S): Asks<string | undefined>;
  declaredInDefaultLibrary(symbol: S): Asks<boolean>;
  declarations(symbol: S): Asks<readonly ReadDeclaration[]>;
  nonNullable(type: T): Asks<T>;
  isArrayLike(type: T): Asks<boolean>;
  isTuple(type: T): boolean;
  isTrueLiteral(type: T): Asks<boolean>;
  numberIndexType(type: T): Asks<T | undefined>;
  /** The compiler's assignability relation, the one `tsc` checks the probe's
   * own assignment with. */
  isAssignableTo(source: T, target: T): Asks<boolean>;
  print(type: T): Asks<string>;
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
  importedAlias(fileName: string, localName: string): Asks<TypeAt | undefined>;
  /** The type of one of a probe's declared consts. */
  declaredConst(fileName: string, name: string): Asks<TypeAt | undefined>;
  /** The files `wanted` names, parsed. */
  sourceFiles(wanted: (fileName: string) => boolean): ts.SourceFile[];
  /** What `walk` returns for each of `pairs`, in their order. The walks may run
   * side by side, so one must not read what another leaves behind. */
  walkEach<P, R>(pairs: readonly P[], walk: (pair: P) => native.APIRequestGenerator<R>): R[];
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
function* mergesIntoDefaultLibrary(
  declaration: ts.Node,
  is: NodeTests,
  nameIsLibrary: (name: ts.Identifier) => Asks<boolean>
): Asks<boolean> {
  for (let n: ts.Node | undefined = declaration; n && !is.isSourceFile(n); n = n.parent) {
    if (!is.isInterfaceDeclaration(n) && !is.isClassDeclaration(n)) continue;
    return n.name !== undefined && (yield* nameIsLibrary(n.name));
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
    partsOf: (t) => known((t as ts.UnionOrIntersectionType).types),
    returnTypes: (t) =>
      known(
        [...t.getCallSignatures(), ...t.getConstructSignatures()].map((s) => s.getReturnType())
      ),
    typeArguments: (t) =>
      known(
        (t as ts.ObjectType).objectFlags & ts.ObjectFlags.Reference
          ? checker.getTypeArguments(t as ts.TypeReference)
          : []
      ),
    indexInfos: (t) =>
      known(checker.getIndexInfosOfType(t).map((info) => ({ key: info.keyType, value: info.type }))),
    properties: (t) => known(t.getProperties()),
    aliasSymbol: (t) => known(t.aliasSymbol),
    symbol: (t) => known(t.getSymbol()),
    typeOf: (member, at) => known(checker.getTypeOfSymbolAtLocation(member, at)),
    isOptional: (member) => (member.flags & ts.SymbolFlags.Optional) !== 0,
    symbolKey: (member) =>
      known(
        (member.escapedName as string).startsWith('__@') ? checker.symbolToString(member) : undefined
      ),
    declaredInDefaultLibrary: (symbol) => {
      const declaration = symbol.valueDeclaration ?? symbol.declarations?.[0];
      return known(declaration !== undefined && inLibrary(declaration));
    },
    declarations: (symbol) =>
      known(
        (symbol.declarations ?? []).map((d) => ({
          fileName: d.getSourceFile().fileName,
          text: () => known(d.getText()),
          mergesIntoDefaultLibrary: () =>
            mergesIntoDefaultLibrary(d, ts, (name) =>
              known((checker.getSymbolAtLocation(name)?.declarations ?? []).some(inLibrary))
            ),
        }))
      ),
    nonNullable: (t) => known(checker.getNonNullableType(t)),
    isArrayLike: (t) => known(checker.isArrayLikeType(t)),
    isTuple: (t) => checker.isTupleType(t),
    isTrueLiteral: (t) => known(t === checker.getTrueType()),
    numberIndexType: (t) => known(checker.getIndexTypeOfType(t, ts.IndexKind.Number)),
    isAssignableTo: (source, target) =>
      known((checker as CheckerWithRelation).isTypeAssignableTo(source, target)),
    print: (t) =>
      known(
        checker.typeToString(
          t,
          undefined,
          ts.TypeFormatFlags.NoTruncation | ts.TypeFormatFlags.InTypeAlias
        )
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
      *importedAlias(fileName, localName) {
        const file = probe(fileName);
        const at = file && importName(file, ts, localName);
        const local = at && checker.getSymbolAtLocation(at);
        if (!local) return undefined;
        const target =
          local.flags & ts.SymbolFlags.Alias ? checker.getAliasedSymbol(local) : local;
        return { type: checker.getDeclaredTypeOfSymbol(target), at };
      },
      *declaredConst(fileName, name) {
        const file = probe(fileName);
        const at = file && constName(file, ts, name);
        return at && { type: checker.getTypeAtLocation(at), at };
      },
      sourceFiles: (wanted) => program.getSourceFiles().filter((sf) => wanted(sf.fileName)),
      walkEach: (pairs, walk) => pairs.map((pair) => finish(walk(pair))),
    };
  } catch {
    return undefined;
  }
}

// ---- TypeScript 7 ----------------------------------------------------------

type NativeApi = typeof native;

/** How many pairs are walked side by side. */
const PAIRS_IN_STEP = 100;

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
 * Run `read` over the assembled probes opened on the native compiler: the API
 * of the package at `judge.api`, driving the executable `judge.executable` in a child
 * process that ends before this returns. Rejects with a `WalkFailure` on any
 * error, which a missing package, two versions (the protocol between the two
 * halves carries none) and an answer that takes longer than `answerLimitMs` are.
 */
export async function readNativeProbes<R>(
  probesDir: string,
  judge: { executable: string; api: string | null; version: string },
  answerLimitMs: number,
  read: (opened: ProbeProgram) => R
): Promise<R> {
  let session: native.API | undefined;
  let child: ChildProcess | undefined;
  let watch: AnswerWatch | undefined;
  try {
    const { executable: tscPath, api: packageDir } = judge;
    if (packageDir === null) throw new Error('it has no API package');
    const apiVersion: string = JSON.parse(
      fs.readFileSync(path.join(packageDir, 'package.json'), 'utf8')
    ).version;
    if (apiVersion !== judge.version) {
      throw new Error(`its API is ${apiVersion} and its executable is ${judge.version}`);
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
    return read(nativeProbes(compiler, session, is, project, probesDir));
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

/**
 * `ask`, put to the compiler once for each `about`, whichever walk gets there
 * first; a walk that gets there before the answer does waits for it. Many pairs
 * read the same types, and walks side by side reach one together: without this
 * each would fetch the file that declares it. Only for what does not depend on
 * who asks. `keyOf` tells two of them apart where the object itself does not.
 */
function once<K, R>(
  ask: (about: K) => Asks<R>,
  keyOf: (about: K) => unknown = (about) => about
): (about: K) => Asks<R> {
  const answers = new Map<unknown, { answer: R } | 'asked'>();
  return function* (about) {
    const key = keyOf(about);
    let found = answers.get(key);
    if (found === undefined) {
      answers.set(key, 'asked');
      found = { answer: yield* ask(about) };
      answers.set(key, found);
    }
    while (found === 'asked') {
      // No question of its own: back when the others have their answers.
      yield [];
      found = answers.get(key)!;
    }
    return found.answer;
  };
}

function nativeProbes(
  compiler: NativeApi,
  session: native.API,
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
  const inLibrary = once(
    function* (d: Handle) {
      return (yield* program.getSourceFileMetadataByPath.gen(d.path))?.isDefaultLibrary === true;
    },
    (d) => d.path
  );
  // A handle carries its file's canonical path, lower-cased where the file
  // system ignores case, so the name is looked up rather than read off it.
  const fileNames = once(function* (of: native.Program) {
    const names = yield* of.getSourceFileNames.gen();
    return new Map<string, string>(names.map((name) => [of.getCanonicalFileName(name), name]));
  });
  // Reading one node fetches its whole file, which can be megabytes; the next
  // node of that file is then read without a question.
  const fetchFile = once((d: Handle) => d.resolve.gen(project), (d) => d.path);
  function* nodeOf(d: Handle): Asks<ts.Node> {
    yield* fetchFile(d);
    const node = yield* d.resolve.gen(project);
    if (!node) throw new Error('a declaration did not resolve to its node');
    return asSyntax(node);
  }

  // `at` is the name of a probe's const or import, never an expression, and at
  // a name the compiler gives a member the type it was declared with. So the
  // place does not change the answer, and any one does.
  const memberType = once(
    ({ member, at }: { member: native.Symbol; at: NativeNode }) =>
      checker.getTypeOfSymbolAtLocation.gen(member, at),
    ({ member }) => member
  );

  const assignable = once(
    ([source, target]: readonly [native.Type, native.Type]) =>
      checker.isTypeAssignableTo.gen(source, target),
    ([source, target]) => `${source.id} ${target.id}`
  );

  const types: TypeReader<native.Type, native.Symbol, NativeNode> = {
    flags: TypeFlags,
    isErrorPlaceholder: (t) => t.isErrorType(),
    partsOf: once((t) => (t as native.UnionType).getTypes.gen()),
    returnTypes: once(function* (t) {
      const returned: native.Type[] = [];
      for (const s of [...(yield* t.getCallSignatures.gen()), ...(yield* t.getConstructSignatures.gen())]) {
        returned.push(yield* checker.getReturnTypeOfSignature.gen(s));
      }
      return returned;
    }),
    typeArguments: once(function* (t) {
      return t.isTypeReference() ? yield* checker.getTypeArguments.gen(t) : [];
    }),
    indexInfos: once(function* (t) {
      return (yield* t.getIndexInfos.gen()).map((info) => ({ key: info.keyType, value: info.valueType }));
    }),
    properties: once((t) => t.getProperties.gen()),
    aliasSymbol: once((t) => t.getAliasSymbol.gen()),
    symbol: once((t) => t.getSymbol.gen()),
    typeOf: (member, at) => memberType({ member, at }),
    isOptional: (member) => (member.flags & SymbolFlags.Optional) !== 0,
    *symbolKey(member) {
      return member.escapedName.startsWith('__@') ? yield* checker.symbolToString.gen(member) : undefined;
    },
    *declaredInDefaultLibrary(symbol) {
      const declaration = symbol.valueDeclaration ?? symbol.declarations[0];
      return declaration !== undefined && (yield* inLibrary(declaration));
    },
    *declarations(symbol) {
      const { declarations } = symbol;
      if (declarations.length === 0) return [];
      const nameOf = yield* fileNames(program);
      return declarations.map((d) => ({
        fileName: nameOf.get(d.path) ?? d.path,
        *text() {
          return (yield* nodeOf(d)).getText();
        },
        *mergesIntoDefaultLibrary() {
          return yield* mergesIntoDefaultLibrary(yield* nodeOf(d), is, function* (name) {
            const named = yield* checker.getSymbolAtLocation.gen(asNative(name));
            for (const declaration of named?.declarations ?? []) {
              if (yield* inLibrary(declaration)) return true;
            }
            return false;
          });
        },
      }));
    },
    nonNullable: (t) => t.getNonNullableType.gen(),
    isArrayLike: (t) => checker.isArrayLikeType.gen(t),
    isTuple: (t) => checker.isTupleType(t),
    *isTrueLiteral(t) {
      return t === (yield* checker.getTrueType.gen());
    },
    numberIndexType: (t) => checker.getIndexTypeOfType.gen(t, IndexKind.Number),
    isAssignableTo: (source, target) => assignable([source, target]),
    print: (t) =>
      checker.typeToString.gen(
        t,
        undefined,
        TypeFormatFlags.NoTruncation | TypeFormatFlags.InTypeAlias
      ),
  };

  // A probe the program does not hold would read as a pair with no finding.
  function* probe(name: string): Asks<ts.SourceFile> {
    const file = yield* program.getSourceFile.gen(path.join(probesDir, 'probes', name));
    if (!file) throw new Error(`the program does not hold the probe ${name}`);
    return asSyntax(file) as ts.SourceFile;
  }
  // Two walks read each of these.
  interface ProbeName {
    fileName: string;
    name: string;
  }
  const probeNameKey = ({ fileName, name }: ProbeName): string => `${fileName} ${name}`;
  const importedAlias = once(function* ({ fileName, name }: ProbeName): Asks<TypeAt | undefined> {
    const found = importName(yield* probe(fileName), is, name);
    const at = found && asNative(found);
    const local = at && (yield* checker.getSymbolAtLocation.gen(at));
    if (!local) return undefined;
    const target =
      local.flags & SymbolFlags.Alias ? yield* checker.getAliasedSymbol.gen(local) : local;
    return { type: yield* checker.getDeclaredTypeOfSymbol.gen(target), at };
  }, probeNameKey);
  const declaredConst = once(function* ({ fileName, name }: ProbeName): Asks<TypeAt | undefined> {
    const found = constName(yield* probe(fileName), is, name);
    const at = found && asNative(found);
    return at && { type: yield* checker.getTypeAtLocation.gen(at), at };
  }, probeNameKey);
  return {
    types,
    importedAlias: (fileName, localName) => importedAlias({ fileName, name: localName }),
    declaredConst: (fileName, name) => declaredConst({ fileName, name }),
    walkEach: <P, R>(pairs: readonly P[], walk: (pair: P) => native.APIRequestGenerator<R>): R[] => {
      const results: R[] = [];
      for (let from = 0; from < pairs.length; from += PAIRS_IN_STEP) {
        results.push(...session.batch(...pairs.slice(from, from + PAIRS_IN_STEP).map(walk)));
      }
      return results;
    },
    // Syntax only, so TypeScript 6's parser reads the text.
    sourceFiles: (wanted) =>
      program
        .getSourceFileNames()
        .filter(wanted)
        .map((f) => ts.createSourceFile(f, fs.readFileSync(f, 'utf8'), ts.ScriptTarget.Latest)),
  };
}
