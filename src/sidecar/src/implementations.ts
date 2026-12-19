/**
 * The implementations of a bodyless declaration, asked where discovery stops
 * at one (carrick#2432 slice B): a call through an interface's method, a
 * function-typed property or an abstract member, whose receiver the scanner
 * cannot follow to a value.
 *
 * Each question is the span of a `call` (or `member`) position row, in the
 * rows' numbering (UTF-16 code units from the start of the file, as the
 * scanner's `sidecar_position` gives). The call's symbol and declaration are
 * read exactly as the row read them ({@link PositionWalker.symbolOf}), and
 * go-to-implementation is asked once per declaration, at its name, over the
 * language service's program of the project that owns the file. That is the
 * analysis program: nothing here releases it.
 *
 * Each answer:
 * - holds none of the declaration's own signatures: asked at an overloaded
 *   interface or abstract method, go-to-implementation names only the bodies
 *   that implement it (TypeScript 6.0, pinned in implementations.test.ts).
 *   The walk's filter for them (`implementationRows`, removed in #2561) is
 *   not carried over: no bodyless declaration reaches it;
 * - names each implementation as a row names a declaration
 *   ({@link PositionWalker.located}), at the implementation's declaration's
 *   start, so it joins to a definition as a `call` row at it would;
 * - is sorted by file, then position;
 * - holds at most {@link IMPLEMENTATIONS_CAP}; past it, none, and `too_many`.
 *
 * Under the tsrs engine the same questions are read through the facade, and
 * tsrs's own language service names the implementations
 * (`TsrsFacade.implementations`).
 *
 * The position rows carry no implementations (version 4, carrick#2561): this
 * action is the only place they are asked.
 */

import * as path from 'node:path';
import { ts } from 'ts-morph';
import { attributedDeclaration } from './declaration-attribution.js';
import { PathNames, PositionWalker, compareNames, kindOf } from './position-rows.js';
import type { ProjectLoader } from './project-loader.js';
import type { TsrsFacade } from './tsrs/facade.js';
import type { ImplementationsAnswer, ImplementationsQuery, ImplementationsReason, NamedDeclaration } from './types.js';

/** The most implementations one answer lists. */
export const IMPLEMENTATIONS_CAP = 16;

/** Counts of the searches one walk makes; counts only. */
export interface WalkStats {
  /** Reference searches run (`getReferenceEntriesForNode` calls). */
  searches: number;
  /** Searches answered from the memo instead. */
  saved: number;
}

/** What `entriesAt` answered for a node, by node id and search position. */
export type WalkMemo = Map<string, ImplementationEntry[] | undefined>;

/** What a service's ask did, for one info line (carrick#3374). */
interface AskCounts extends WalkStats {
  questions: number;
  declarations: number;
  overCap: number;
}

export interface ImplementationsOptions {
  loader: ProjectLoader;
  /** Every name in an answer is relative to it, as in the position rows. */
  scanRoot: string;
  queries: ImplementationsQuery[];
  /** Called after each question is answered. */
  onAnswer?: () => void;
  /**
   * The tsrs engine's facade, when it answers the request: every question is then in the default program, the
   * checker is the facade's and go-to-implementation is asked of the bridge. Anything thrown then leaves here, so
   * that the request is read again on TypeScript 6 and no `checker_threw` of tsrs's own is kept.
   */
  facade?: TsrsFacade;
}

/** What go-to-implementation names at a declaration's name, as file and span start. */
type Locate = (name: ts.Node) => Array<{ fileName: string; textSpan: { start: number } }>;

/** One answer per question, in request order. */
export function findImplementations(options: ImplementationsOptions): ImplementationsAnswer[] {
  const { loader, scanRoot, queries, facade } = options;
  const paths = new PathNames(scanRoot);
  const answers = new Array<ImplementationsAnswer>(queries.length);

  const groups = new Map<string, number[]>();
  queries.forEach((query, index) => {
    const key = loader.projectKeyFor(path.resolve(query.file));
    groups.set(key, [...(groups.get(key) ?? []), index]);
  });

  for (const [key, indexes] of groups) {
    const service = facade ? { getProgram: () => facade.programView() } : loader.getProjectFor(key).getLanguageService().compilerObject;
    const builtAt = performance.now();
    const program = service.getProgram();
    if (!program) throw new Error('the language service built no program');
    const programMs = Math.round(performance.now() - builtAt);
    const checkerAt = performance.now();
    program.getTypeChecker();
    const checkerMs = Math.round(performance.now() - checkerAt);
    const finder = new ImplementationFinder(program, new PositionWalker(program, paths, loader), facade);
    const counts = finder.counts;
    const askedAt = performance.now();
    for (const index of indexes) {
      answers[index] = finder.answer(queries[index]);
      options.onAnswer?.();
    }
    loader.logImplementationsProgram(
      { programMs, checkerMs, files: program.getSourceFiles().length },
      Math.round(performance.now() - askedAt),
      key
    );
    loader.logImplementationsCounts(counts, key);
  }
  return answers;
}

/** An answer with nothing found, and why. */
function none(reason: ImplementationsReason, declaration: NamedDeclaration | null = null): ImplementationsAnswer {
  return { declaration, implementations: [], too_many: false, reason };
}

class ImplementationFinder {
  private readonly checker: ts.TypeChecker;
  /** Answers by declaration: a declaration is searched once, however many calls reach it. */
  private readonly searched = new Map<ts.Declaration, Pick<ImplementationsAnswer, 'implementations' | 'too_many'>>();
  /** Searches by node, across declarations: within one program a search is a pure function of its node. */
  private readonly memo: WalkMemo = new Map();
  readonly counts: AskCounts = { questions: 0, declarations: 0, overCap: 0, searches: 0, saved: 0 };
  private readonly locate: Locate;

  constructor(
    private readonly program: ts.Program,
    private readonly walker: PositionWalker,
    private readonly facade: TsrsFacade | undefined
  ) {
    this.checker = program.getTypeChecker();
    this.locate = facade
      ? (name) => {
          this.counts.searches++;
          return facade.implementations(name).map((node) => locationOf({ kind: NODE_ENTRY, node }));
        }
      : (name) => {
          const file = name.getSourceFile();
          return implementationLocations(program, file, name.getStart(file), { cap: IMPLEMENTATIONS_CAP, memo: this.memo, stats: this.counts });
        };
  }

  answer(query: ImplementationsQuery): ImplementationsAnswer {
    this.counts.questions++;
    const sourceFile = this.program.getSourceFile(path.resolve(query.file));
    if (!sourceFile) return none('not_in_program');
    const found = positionAt(sourceFile, query.start, query.end);
    if (!found) return none('no_call');
    let declaration: ts.Declaration | undefined;
    let named: NamedDeclaration | null = null;
    try {
      const symbol = this.walker.symbolOf(found.kind, found.node);
      if (!symbol) return none('no_symbol');
      declaration = attributedDeclaration(() => this.program, symbol.declarations ?? []);
      if (!declaration) return none('no_declaration');
      named = this.named(declaration, ts.symbolName(symbol));
      if (!isBodyless(declaration, this.checker)) return none('has_body', named);
    } catch (err) {
      if (this.facade) throw err;
      return none('checker_threw', named);
    }
    let searched = this.searched.get(declaration);
    if (!searched) {
      try {
        searched = this.implementationsOf(declaration);
      } catch (err) {
        if (this.facade) throw err;
        return none('checker_threw', named);
      }
      this.searched.set(declaration, searched);
      this.counts.declarations++;
      if (searched.too_many) this.counts.overCap++;
    }
    return { declaration: named, ...searched };
  }

  /** A declaration as a row names it: its symbol, file and line. */
  private named(declaration: ts.Declaration, symbol: string): NamedDeclaration {
    const file = declaration.getSourceFile();
    const { declFile, declLine, declPackage } = this.walker.located(file, declaration.getStart(file));
    return { symbol, decl_file: declFile, decl_line: declLine, decl_package: declPackage };
  }

  /**
   * What go-to-implementation names for `declaration`, asked at its name,
   * in file and position order.
   */
  private implementationsOf(declaration: ts.Declaration): Pick<ImplementationsAnswer, 'implementations' | 'too_many'> {
    const name = ts.getNameOfDeclaration(declaration) ?? declaration;
    const found = new Map<string, { file: ts.SourceFile; start: number }>();
    for (const location of this.locate(name)) {
      const file = this.program.getSourceFile(location.fileName);
      if (!file) continue;
      const start = location.textSpan.start;
      found.set(`${location.fileName}\u0000${start}`, { file, start });
    }
    if (found.size > IMPLEMENTATIONS_CAP) return { implementations: [], too_many: true };
    const implementations = [...found.values()].map(({ file, start }) => {
      const at = nodeStartingAt(file, start);
      const symbol = at ? this.checker.getSymbolAtLocation(at) : undefined;
      // The declaration the answer points into, so its line is the one a
      // `call` row at the implementation names: the declaration's start,
      // decorators and modifiers included, not its name's.
      const holder =
        symbol?.declarations?.find((d) => d.getSourceFile() === file && d.getStart(file) <= start && start < d.end) ??
        (at ? enclosingDeclaration(at) : undefined);
      const placed = holder ? holder.getStart(file) : start;
      const { declFile, declLine, declPackage } = this.walker.located(file, placed);
      return {
        file: declFile,
        start: placed,
        named: { symbol: symbol ? ts.symbolName(symbol) : null, decl_file: declFile, decl_line: declLine, decl_package: declPackage },
      };
    });
    implementations.sort((a, b) => compareNames(a.file, b.file) || a.start - b.start);
    return { implementations: implementations.map(({ named }) => named), too_many: false };
  }
}

/**
 * What `LanguageService.getImplementationAtPosition` names at `position`, as
 * file and span start, without the display text it builds for each entry
 * (TypeScript's own `toImplementationLocation`: a symbol lookup and a type
 * print per entry, which this action never reads). The entries and the walk
 * over them are TypeScript's `getImplementationsAtPosition`, step for step;
 * the internals it calls are those of the pinned TypeScript, and
 * implementations.test.ts holds the answers equal to the language service's.
 *
 * With a `cap`, the walk stops as soon as more than `cap` distinct locations
 * are certain (every entry reached or queued will be reached, so the final
 * set can only grow) and returns what it has, which names more than `cap`.
 * `memo` keeps a node's search across calls; `stats` counts searches.
 */
export function implementationLocations(
  program: ts.Program,
  sourceFile: ts.SourceFile,
  position: number,
  options: { cap?: number; memo?: WalkMemo; stats?: WalkStats } = {}
): Array<{ fileName: string; textSpan: { start: number } }> {
  const { cap, memo, stats } = options;
  const internal = ts as unknown as TypeScriptInternals;
  const references = internal.FindAllReferences;
  const sourceFiles = program.getSourceFiles();
  const node = internal.getTouchingPropertyName(sourceFile, position);
  const entriesAt = (at: ts.Node, atPosition: number): ImplementationEntry[] | undefined => {
    if (at.kind === ts.SyntaxKind.SourceFile) return undefined;
    const parent = at.parent;
    if (parent.kind === ts.SyntaxKind.ShorthandPropertyAssignment) {
      const result: ImplementationEntry[] = [];
      references.Core.getReferenceEntriesForShorthandPropertyAssignment(at, program.getTypeChecker(), (found) =>
        result.push(nodeEntry(found))
      );
      return result;
    }
    if (at.kind === ts.SyntaxKind.SuperKeyword || internal.isSuperProperty(parent)) {
      const symbol = program.getTypeChecker().getSymbolAtLocation(at);
      return symbol?.valueDeclaration && [nodeEntry(symbol.valueDeclaration)];
    }
    const memoKey = `${internal.getNodeId(at)}@${atPosition}`;
    if (memo?.has(memoKey)) {
      if (stats) stats.saved++;
      return memo.get(memoKey);
    }
    if (stats) stats.searches++;
    const found = references.getReferenceEntriesForNode(atPosition, at, program, sourceFiles, NEVER_CANCELLED, {
      implementations: true,
      use: REFERENCES_USE,
    });
    memo?.set(memoKey, found);
    return found;
  };

  const entries = entriesAt(node, position);
  let reached: ImplementationEntry[] | undefined;
  let pastCap: Array<{ fileName: string; textSpan: { start: number } }> | undefined;
  if (
    node.parent.kind === ts.SyntaxKind.PropertyAccessExpression ||
    node.parent.kind === ts.SyntaxKind.BindingElement ||
    node.parent.kind === ts.SyntaxKind.ElementAccessExpression ||
    node.kind === ts.SyntaxKind.SuperKeyword
  ) {
    reached = entries && [...entries];
  } else if (entries) {
    const queue = internal.createQueue(entries);
    const seen = new Set<number>();
    // Locations certain to be named: each reached or queued entry is.
    const certain = new Map<string, { fileName: string; textSpan: { start: number } }>();
    const certainly = (more: ImplementationEntry[]): boolean => {
      for (const entry of more) {
        const location = locationOf(entry);
        if (program.getSourceFile(location.fileName)) certain.set(`${location.fileName}\u0000${location.textSpan.start}`, location);
      }
      return cap !== undefined && certain.size > cap;
    };
    let over = certainly(entries);
    while (!over && !queue.isEmpty()) {
      const entry = queue.dequeue();
      if (!internal.addToSeen(seen, internal.getNodeId(entry.node as ts.Node))) continue;
      (reached ??= []).push(entry);
      const more = entriesAt(entry.node as ts.Node, (entry.node as ts.Node).pos);
      if (more) {
        queue.enqueue(...more);
        over = certainly(more);
      }
    }
    if (over) pastCap = [...certain.values()];
  }
  return pastCap ?? (reached ?? []).map(locationOf);
}

/** An entry's file and span start, as TypeScript's `toImplementationLocation` names them. */
function locationOf(entry: ImplementationEntry): { fileName: string; textSpan: { start: number } } {
  if (entry.kind === SPAN_ENTRY) return { fileName: entry.fileName as string, textSpan: entry.textSpan as { start: number } };
  const at = entry.node as ts.Node;
  const file = at.getSourceFile();
  // TypeScript's `getTextSpan`: a string literal's span is inside its quotes.
  const start = at.getStart(file);
  return { fileName: file.fileName, textSpan: { start: ts.isStringLiteralLike(at) && at.getEnd() - start > 2 ? start + 1 : start } };
}

/** TypeScript's `nodeEntry`: a declaration is named by its name. */
function nodeEntry(node: ts.Node): ImplementationEntry {
  return { kind: NODE_ENTRY, node: (node as ts.Node & { name?: ts.Node }).name ?? node };
}

/** `FindAllReferences.EntryKind.Span` and `.Node` in the pinned TypeScript. */
const SPAN_ENTRY = 0;
const NODE_ENTRY = 1;
/** `FindAllReferences.FindReferencesUse.References`. */
const REFERENCES_USE = 1;
const NEVER_CANCELLED: ts.CancellationToken = { isCancellationRequested: () => false, throwIfCancellationRequested: () => {} };

export interface ImplementationEntry {
  kind: number;
  node?: ts.Node;
  fileName?: string;
  textSpan?: { start: number };
}

/** The parts of the pinned TypeScript's unexported surface this file reads. */
interface TypeScriptInternals {
  getTouchingPropertyName(sourceFile: ts.SourceFile, position: number): ts.Node;
  getNodeId(node: ts.Node): number;
  addToSeen(seen: Set<number>, key: number): boolean;
  isSuperProperty(node: ts.Node): boolean;
  createQueue<T>(items: T[]): { isEmpty(): boolean; dequeue(): T; enqueue(...items: T[]): void };
  FindAllReferences: {
    getReferenceEntriesForNode(
      position: number,
      node: ts.Node,
      program: ts.Program,
      sourceFiles: readonly ts.SourceFile[],
      cancellationToken: ts.CancellationToken,
      options: { implementations: boolean; use: number }
    ): ImplementationEntry[] | undefined;
    Core: {
      getReferenceEntriesForShorthandPropertyAssignment(
        node: ts.Node,
        checker: ts.TypeChecker,
        add: (node: ts.Node) => void
      ): void;
    };
  };
}

/**
 * The `call` or `member` position whose span is exactly `start..end`: the
 * node a row of that kind was written at. A call is preferred where both
 * kinds share the span.
 */
function positionAt(
  file: ts.SourceFile,
  start: number,
  end: number
): { kind: 'call' | 'member'; node: ts.Node } | undefined {
  let member: ts.Node | undefined;
  let call: ts.Node | undefined;
  const visit = (node: ts.Node): void => {
    const nodeStart = node.getStart(file);
    if (end <= nodeStart || node.getEnd() < start) return;
    if (nodeStart === start && node.getEnd() === end) {
      const kind = kindOf(node);
      if (kind === 'call') call ??= node;
      if (kind === 'member') member ??= node;
    }
    ts.forEachChild(node, visit);
  };
  ts.forEachChild(file, visit);
  if (call) return { kind: 'call', node: call };
  if (member) return { kind: 'member', node: member };
  return undefined;
}

/**
 * Whether a declaration has no body for a call to run: an interface's or type
 * literal's method, a function-typed property signature, an abstract method or
 * property, or a function-typed class property or parameter with no
 * initializer. Its implementations are what go-to-implementation names.
 */
function isBodyless(declaration: ts.Declaration, checker: ts.TypeChecker): boolean {
  const functionTyped = (): boolean =>
    checker.getTypeAtLocation(declaration).getNonNullableType().getCallSignatures().length > 0;
  if (ts.isMethodSignature(declaration)) return true;
  if (ts.isPropertySignature(declaration)) return functionTyped();
  if (ts.isMethodDeclaration(declaration) || ts.isPropertyDeclaration(declaration)) {
    if (ts.getCombinedModifierFlags(declaration) & ts.ModifierFlags.Abstract) return true;
    return ts.isPropertyDeclaration(declaration) && !declaration.initializer && functionTyped();
  }
  if (ts.isParameter(declaration)) return !declaration.initializer && functionTyped();
  return false;
}

/** The innermost node of `file` that starts at `position` (an implementation's name). */
function nodeStartingAt(file: ts.SourceFile, position: number): ts.Node | undefined {
  let found: ts.Node | undefined;
  const visit = (node: ts.Node): void => {
    if (position < node.getStart(file) || position >= node.getEnd()) return;
    if (node.getStart(file) === position) found = node;
    ts.forEachChild(node, visit);
  };
  ts.forEachChild(file, visit);
  return found;
}

/** The nearest declaration holding `node`: what an answer with no symbol points into. */
function enclosingDeclaration(node: ts.Node): ts.Declaration | undefined {
  for (let at: ts.Node | undefined = node; at && !ts.isSourceFile(at); at = at.parent) {
    if (ts.isFunctionLike(at) || ts.isClassLike(at) || ts.isPropertyAssignment(at) || ts.isVariableDeclaration(at)) {
      return at as ts.Declaration;
    }
  }
  return undefined;
}
