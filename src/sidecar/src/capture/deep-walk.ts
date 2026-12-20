/**
 * The structural any/unknown walk, shared by the two type surfaces that need it
 * (carrick#448, carrick#707).
 *
 * Capture-time it runs over the emitted stub tree and decides whether an alias
 * carries a member-level decay the check phase must pre-gate. Check-time it
 * runs over the assembled probe workspace, where the pinned externals ARE
 * installed, and decides whether a verdict is a fact about two known types or
 * an artefact of a type nobody could see (`CheckVerdict.resolved`). The
 * whole-type probe gates cannot answer that: `any` three members down passes
 * every one of them.
 *
 * One walk, one budget, one path notation, so a finding means the same thing
 * wherever it is reported.
 */

import ts from 'typescript';
import type { TypeProvenance } from './api.js';
import { memberPath } from './member-name.js';
import { isFunctionNode, returnedExpressions } from './site-node.js';
import {
  finish,
  known,
  typescriptReader,
  type Asks,
  type ReadNode,
  type ReadSymbol,
  type ReadType,
  type TypeReader,
} from './type-reader.js';

/** A disqualifying finding below the root of a captured type: an author-baked
 * `any`/`unknown`, or `budget_exhausted` — a subtree the walk could not finish
 * within its depth/node budget, treated as unverifiable (fail closed) rather
 * than silently clean. */
export type DeepTopType = Pick<TypeProvenance, 'kind' | 'path'>;

/** Cap on findings reported per alias. The FIRST one is what the check phase
 * pre-gates on, so verdicts never depend on this number; the rest are there to
 * tell a reader which fields are `any` (carrick#376), and a type with more
 * than this many is already better described by "this type is not typed".
 * The scanner mirrors it (`CAPTURE_FINDINGS_CAP` in
 * `src/engine/type_compat_v2.rs`): a record this long may have stopped
 * listing, so it cannot vouch for every position (carrick#1752). */
export const MAX_DEEP_FINDINGS = 32;

/**
 * Depth-bounded structural walk for a disqualifying top type at ANY depth:
 * a member, array element, index signature, type argument, or callable RETURN
 * that resolved to `any` (bidirectionally assignable — an arbitrary
 * counterparty shape reads compatible) or `unknown` (a failed-inference bake;
 * carries no shape information). The check phase's probe gates are WHOLE-type
 * only, so this walk owns the depths they cannot see. It is a genuine SUPERSET
 * of v1's text-scan disqualifier (`contains_disqualifying_top_type`) at ALL
 * depths/widths — so removing the `type_state == Unknown` pre-verdict (carrick
 * #448) never turns a shape v1 would have abstained on into a false-compatible.
 * The superset holds unconditionally because budget EXHAUSTION FAILS CLOSED
 * (returns the `budget_exhausted` sentinel, not "clean"): a subtree too deep or
 * wide to finish within budget is unverifiable, never silently compatible. A
 * bigger bound would only relocate the fail-open cliff; failing closed removes
 * it. v1's text scan is itself unbounded, so any disqualifier it would flag
 * that lies past this walk's finite budget is still caught — as
 * `budget_exhausted` rather than its exact kind.
 *
 * Cycle-safe. Two deliberate exceptions to "flag any/unknown anywhere":
 *  - callable PARAMETER types are NOT descended (only return types): a
 *    parameter `any` is contravariant and genuinely permissive (`(x: any) =>
 *    void` safely accepts a stricter counterparty), so it is not a masked
 *    mismatch and demoting it would over-demote a sound shape;
 *  - TypeScript's unresolved-reference `error` placeholder (`intrinsicName ===
 *    'error'`) is excluded (see `disqualifyingFlag`): it heals when the check installs the
 *    pinned external, so it is a healable decay, not an author-baked `any`.
 * A type the walk cannot cheaply finish is NOT flagged — over-demoting a
 * legitimately fully-resolved type is the failure mode this guard must not have.
 */
export function findDisqualifyingTopTypes(
  root: ts.Type,
  program: ts.Program,
  checker: ts.TypeChecker,
  location: ts.Node
): DeepTopType[] {
  return finish(disqualifyingTopTypes(root, typescriptReader(program, checker), location));
}

/** `findDisqualifyingTopTypes` over the types of either compiler. */
export function disqualifyingTopTypes<T extends ReadType, S extends ReadSymbol, N extends ReadNode>(
  root: T,
  types: TypeReader<T, S, N>,
  location: N
): Asks<DeepTopType[]> {
  return walkTopTypes(root, types, location, (t) => known(disqualifyingFlag(t, types)));
}

/**
 * Member paths at which `root` holds TypeScript's unresolved-reference
 * placeholder (the `error` intrinsic) rather than a type (carrick#1164).
 *
 * Run on the SOURCE program, where a member typed through an import that did
 * not resolve still carries the placeholder. Once printed into the stub the
 * placeholder is the keyword `any`, indistinguishable from an author's `any`,
 * so this is the only point at which the two causes can be told apart. Same
 * walk, same budget and the same path notation as the self-check's walk over
 * the emitted text, so a path found here names the member a self-check finding
 * names. A walk that runs out of budget reports what it found before it did.
 *
 * A member whose `any` the placeholder left without carrying it (carrick#5557:
 * a callback parameter of an unresolved call, a spread of an unresolved value;
 * see `traceValueOrigin`) is found too, and so is every `any` in the type of
 * a destructuring parameter `location` that such a call hands its value.
 *
 * `cut` lists the member paths of a plain `any` whose trace stopped at its
 * cap before it reached an origin (`traceValueOrigin`): the author did not
 * necessarily write those either.
 */
export function findUnresolvedPlaceholders(
  root: ts.Type,
  program: ts.Program,
  checker: ts.TypeChecker,
  location: ts.Node
): { paths: string[]; cut: string[] } {
  // A parameter that destructures what an unresolved call hands it has the
  // type its pattern spells, `{ id: any }`, whose members name no declaration:
  // every `any` in it is the call's.
  const pattern: ValueOrigin =
    ts.isParameter(location) &&
    (ts.isObjectBindingPattern(location.name) || ts.isArrayBindingPattern(location.name))
      ? traceValueOrigin(location, checker)
      : 'stated';
  const origins = new Map<ts.Symbol, ValueOrigin>();
  const originOf = (t: ts.Type, member: ts.Symbol | undefined): ValueOrigin => {
    if (isErrorPlaceholder(t)) return 'unresolved';
    if (!(t.flags & ts.TypeFlags.Any)) return 'stated';
    if (pattern === 'unresolved' || member === undefined) return pattern;
    let origin = origins.get(member);
    if (origin === undefined) {
      origin = memberOrigin(member, checker);
      origins.set(member, origin);
    }
    return strongerOrigin(pattern, origin);
  };
  const pathsWhere = (wanted: ValueOrigin): string[] =>
    finish(
      walkTopTypes(root, typescriptReader(program, checker), location, (t, member) =>
        known(originOf(t, member) === wanted ? 'any' : undefined)
      )
    )
      .filter((finding) => finding.kind !== 'budget_exhausted')
      .map((finding) => finding.path);
  return { paths: pathsWhere('unresolved'), cut: pathsWhere('cut') };
}

/**
 * The member paths of `root` whose type is declared in a file `uncarried`
 * names (carrick#2418): a referenced project's source, which the anchor
 * program reads but the surface emit, under the compiler's own resolution,
 * reaches only as an unbuilt output. Where the emitted text then holds a top
 * type, its cause is the import the emit could not follow, as it would be for
 * an unresolved placeholder. The walk stops at the first such position on
 * each path.
 */
export function findUncarriedPositions(
  root: ts.Type,
  program: ts.Program,
  checker: ts.TypeChecker,
  location: ts.Node,
  uncarried: (fileName: string) => boolean
): string[] {
  const declaredThere = (t: ts.Type): boolean =>
    [t.aliasSymbol, t.getSymbol()].some((symbol) =>
      (symbol?.declarations ?? []).some((d) => uncarried(d.getSourceFile().fileName))
    );
  return finish(
    walkTopTypes(root, typescriptReader(program, checker), location, (t) =>
      known(declaredThere(t) ? 'unknown' : undefined)
    )
  )
    .filter((finding) => finding.kind !== 'budget_exhausted')
    .map((finding) => finding.path);
}

/** What {@link findForeignDeclarationPositions} found on one type. */
export interface ForeignWalk {
  /** The first position, in walk order, whose type or member another service
   * declares, and that service. `path` is `''` at the root. */
  hit?: { service: string; path: string };
  /** Where the walk ran out of budget before it found one (`<root>` at the
   * root): nothing is ruled out. */
  exhaustedAt?: string;
}

/**
 * The first position of `root` that reads a declaration another service
 * declares (carrick#1047 J1-1): its type's symbols, or a member symbol of an
 * object type there (a mapped type such as `Partial<T>` keeps the original
 * member declarations). `foreignOf` names the other service for one symbol,
 * or nothing.
 *
 * The same walk and budget as every other deep finding, plus the root, which
 * the walk leaves to its callers: a type that is itself a merged interface is
 * the commonest hit. Unlike `findUncarriedPositions`, a walk that runs out of
 * budget before a hit says so, so the caller can fail closed.
 */
export function* findForeignDeclarationPositions(
  root: ReadType,
  types: TypeReader,
  location: ReadNode,
  foreignOf: (symbol: ReadSymbol) => Asks<string | undefined>
): Asks<ForeignWalk> {
  function* declaredElsewhere(t: ReadType): Asks<string | undefined> {
    const members = t.flags & types.flags.Object ? yield* types.properties(t) : [];
    for (const symbol of [yield* types.aliasSymbol(t), yield* types.symbol(t), ...members]) {
      const service = symbol && (yield* foreignOf(symbol));
      if (service !== undefined) return service;
    }
    return undefined;
  }
  const atRoot = yield* declaredElsewhere(root);
  if (atRoot !== undefined) return { hit: { service: atRoot, path: '' } };
  // The walk's head is its first flagged position, so the first service named
  // here belongs to it.
  let first: string | undefined;
  const [head] = yield* walkTopTypes(root, types, location, function* (t) {
    const service = yield* declaredElsewhere(t);
    if (service === undefined) return undefined;
    first ??= service;
    return 'unknown';
  });
  if (head === undefined) return {};
  if (head.kind === 'budget_exhausted' || first === undefined) return { exhaustedAt: head.path };
  return { hit: { service: first, path: head.path } };
}

/** TypeScript's unresolved-reference placeholder: `TypeFlags.Any` with the
 * internal `intrinsicName === 'error'` (stable since TS 1.x; see `anchors.ts`). */
export function isErrorPlaceholder(t: ts.Type): boolean {
  return (
    (t.flags & ts.TypeFlags.Any) !== 0 &&
    (t as unknown as { intrinsicName?: string }).intrinsicName === 'error'
  );
}

/** How many nodes `traceValueOrigin` follows before it stops. */
const MAX_VALUE_TRACE = 16;

/**
 * Where the trace from a plain `any` back to its origin ended
 * (`traceValueOrigin`): at a value an unresolved import gave (`unresolved`),
 * at the author's own statement or a typed name (`stated`), or `cut`, when
 * the trace stopped at its cap before reaching either, which says nothing
 * about the author's intent.
 */
export type ValueOrigin = 'unresolved' | 'stated' | 'cut';

/** The strongest of two ends: an unresolved origin, then a cut trace. */
function strongerOrigin(a: ValueOrigin, b: ValueOrigin): ValueOrigin {
  if (a === 'unresolved' || b === 'unresolved') return 'unresolved';
  return a === 'cut' || b === 'cut' ? 'cut' : 'stated';
}

/**
 * Where the value `node` names comes from (carrick#5557): `unresolved` when it
 * is TypeScript's unresolved-reference placeholder, or a plain `any` the
 * placeholder left behind without carrying it. The compiler gives the placeholder to a value read
 * through an import that did not resolve, but two reads of such a value come
 * out as a plain `any`, the type an author's `any` has:
 *  - a parameter, with no annotation, of a function handed to a call whose
 *    callee is such a value (`bus.on('e', ({ id }) => ...)`), directly or as a
 *    member of an object literal argument: the call has no signature to type
 *    the callback by;
 *  - an object literal that spreads such a value (`{ ...load() }`).
 * The trace follows what the source writes: a member read, a call, `await`,
 * parentheses or `!` reach their operand, a name reaches its declaration, and
 * a declaration with no annotation reaches its initializer. `a ?? b` and
 * `a || b` reach both operands, `c ? a : b` both branches, an array literal
 * every element, and a call to a function declared in the scanned tree with
 * no return annotation every `return` of it. An annotation (a return
 * annotation included) or a type assertion is the author's own statement and
 * ends it, as does any name the compiler types as something other than
 * `any`. A member read whose object is typed reaches the member's own
 * declaration: a literal's `owner: item.owner` is followed like any
 * initializer, and a member the source annotates is the author's statement.
 * Where the trace ends there it is `stated`. It follows at most
 * `MAX_VALUE_TRACE` nodes; a trace stopped there before it reached either end
 * is `cut`, and a reader must not take it as the author's `any`.
 */
export function traceValueOrigin(node: ts.Node, checker: ts.TypeChecker): ValueOrigin {
  const followed = new Set<ts.Node>();
  // The strongest end any of `nodes` reaches, stopping at the first
  // unresolved one.
  const traceAll = (nodes: readonly ts.Node[]): ValueOrigin => {
    let origin: ValueOrigin = 'stated';
    for (const at of nodes) {
      origin = strongerOrigin(origin, trace(at));
      if (origin === 'unresolved') return origin;
    }
    return origin;
  };
  const placeholderOr = (at: ts.Node, next: () => ValueOrigin): ValueOrigin =>
    isErrorPlaceholder(checker.getTypeAtLocation(at)) ? 'unresolved' : next();
  const trace = (at: ts.Node): ValueOrigin => {
    // A node met again on this trace adds nothing to what its first meeting
    // found.
    if (followed.has(at)) return 'stated';
    // A name or member read the compiler types as something other than `any`
    // is no `any`'s origin, however far the trace has come. Every other form
    // is read on: a call, `await`, parentheses or a choice may hold a
    // `Promise<any>` whose function returns what the trace follows.
    if (
      (ts.isIdentifier(at) || ts.isPropertyAccessExpression(at) || ts.isElementAccessExpression(at)) &&
      !(checker.getTypeAtLocation(at).flags & ts.TypeFlags.Any)
    ) {
      return 'stated';
    }
    if (followed.size >= MAX_VALUE_TRACE) return 'cut';
    followed.add(at);
    if (ts.isCallExpression(at)) {
      return placeholderOr(at, () => traceAll([at.expression, ...returnsOfCallee(at, checker)]));
    }
    if (ts.isPropertyAccessExpression(at) || ts.isElementAccessExpression(at)) {
      return placeholderOr(at, () => traceAll([at.expression, ...memberDeclarationsRead(at, checker)]));
    }
    if (ts.isParenthesizedExpression(at) || ts.isAwaitExpression(at) || ts.isNonNullExpression(at)) {
      return placeholderOr(at, () => trace(at.expression));
    }
    if (
      ts.isBinaryExpression(at) &&
      (at.operatorToken.kind === ts.SyntaxKind.QuestionQuestionToken ||
        at.operatorToken.kind === ts.SyntaxKind.BarBarToken)
    ) {
      return traceAll([at.left, at.right]);
    }
    if (ts.isConditionalExpression(at)) {
      return traceAll([at.whenTrue, at.whenFalse]);
    }
    if (ts.isArrayLiteralExpression(at)) {
      return traceAll(at.elements.map((element) => (ts.isSpreadElement(element) ? element.expression : element)));
    }
    if (ts.isIdentifier(at)) {
      const type = checker.getTypeAtLocation(at);
      if (isErrorPlaceholder(type)) return 'unresolved';
      if (!(type.flags & ts.TypeFlags.Any)) return 'stated';
      const symbol = ts.isShorthandPropertyAssignment(at.parent)
        ? checker.getShorthandAssignmentValueSymbol(at.parent)
        : checker.getSymbolAtLocation(at);
      const declaration = symbol?.valueDeclaration ?? symbol?.declarations?.[0];
      return declaration === undefined ? 'stated' : trace(declaration);
    }
    if (ts.isObjectLiteralExpression(at)) {
      return traceAll(at.properties.filter(ts.isSpreadAssignment).map((p) => p.expression));
    }
    if (ts.isShorthandPropertyAssignment(at)) {
      return trace(at.name);
    }
    if (ts.isVariableDeclaration(at) || ts.isPropertyAssignment(at) || ts.isPropertyDeclaration(at)) {
      // An annotation is the author's statement of the value's type.
      if ((ts.isVariableDeclaration(at) || ts.isPropertyDeclaration(at)) && at.type !== undefined) return 'stated';
      return at.initializer === undefined ? 'stated' : trace(at.initializer);
    }
    if (ts.isBindingElement(at)) {
      // The pattern's owner: a variable or a parameter, through nested patterns.
      let owner: ts.Node = at.parent.parent;
      while (ts.isBindingElement(owner)) owner = owner.parent.parent;
      return trace(owner);
    }
    if (ts.isParameter(at)) {
      if (at.type !== undefined) return 'stated';
      // The argument the function is, or sits in as a member of an object
      // literal argument (`new Worker({ jobs: { send: ({ payload }) => ... } })`).
      let arg: ts.Node = at.parent;
      if (!ts.isArrowFunction(arg) && !ts.isFunctionExpression(arg) && !ts.isMethodDeclaration(arg)) {
        return 'stated';
      }
      for (let hops = 0; hops < MAX_VALUE_TRACE; hops++) {
        while (ts.isParenthesizedExpression(arg.parent)) arg = arg.parent;
        const holder = arg.parent;
        if (ts.isCallExpression(holder) || ts.isNewExpression(holder)) {
          return holder.arguments?.includes(arg as ts.Expression) === true ? trace(holder.expression) : 'stated';
        }
        if (ts.isPropertyAssignment(holder) && holder.initializer === arg) arg = holder.parent;
        else if (ts.isMethodDeclaration(arg) && ts.isObjectLiteralExpression(holder)) arg = holder;
        else return 'stated';
      }
      return 'cut';
    }
    return 'stated';
  };
  return trace(node);
}

/**
 * True when `traceValueOrigin` ends at a value an unresolved import gave.
 * The readers of a type's ROOT ask only this, so a root whose trace was cut
 * still reads `declared`: a cut root is left for a follow-up of carrick#5557.
 */
export function valueFromUnresolved(node: ts.Node, checker: ts.TypeChecker): boolean {
  return traceValueOrigin(node, checker) === 'unresolved';
}

/**
 * The declarations of the member `read` reads, when the value it reads is a
 * plain `any` and its object is not: the member's own declaration is where
 * that `any` comes from (a returned literal's `owner: item.owner`), not the
 * object, which the compiler types. An `any` object hands its `any` to every
 * member read, so the object is where the trace goes then.
 */
function memberDeclarationsRead(
  read: ts.PropertyAccessExpression | ts.ElementAccessExpression,
  checker: ts.TypeChecker
): ts.Declaration[] {
  if (!(checker.getTypeAtLocation(read).flags & ts.TypeFlags.Any)) return [];
  if (checker.getTypeAtLocation(read.expression).flags & ts.TypeFlags.Any) return [];
  const symbol = checker.getSymbolAtLocation(
    ts.isPropertyAccessExpression(read) ? read.name : read.argumentExpression
  );
  return symbol?.declarations ?? [];
}

/**
 * The `return` expressions of the function `call` calls, when that function
 * is declared in the scanned tree with no return annotation; else none. A
 * return annotation is the author's statement of what the call gives.
 */
function returnsOfCallee(call: ts.CallExpression, checker: ts.TypeChecker): ts.Expression[] {
  const callee = checker.getResolvedSignature(call)?.getDeclaration();
  if (callee === undefined || !isFunctionNode(callee) || callee.type !== undefined) return [];
  const file = callee.getSourceFile();
  if (file.isDeclarationFile || /[\\/]node_modules[\\/]/.test(file.fileName)) return [];
  return returnedExpressions(callee);
}

/** `traceValueOrigin` for the value a literal's member holds. */
function memberOrigin(member: ts.Symbol, checker: ts.TypeChecker): ValueOrigin {
  const declaration = member.valueDeclaration;
  if (declaration === undefined) return 'stated';
  if (ts.isShorthandPropertyAssignment(declaration)) {
    return traceValueOrigin(declaration.name, checker);
  }
  return ts.isPropertyAssignment(declaration)
    ? traceValueOrigin(declaration.initializer, checker)
    : 'stated';
}

function* walkTopTypes<T extends ReadType, S extends ReadSymbol, N extends ReadNode>(
  root: T,
  types: TypeReader<T, S, N>,
  location: N,
  flagOf: (t: T, member: S | undefined) => Asks<'any' | 'unknown' | undefined>
): Asks<DeepTopType[]> {
  // Cover v1's inline-expander reach with margin so this structural walk is a
  // genuine superset of v1's text-scan disqualifier AT DEPTH: anything v1 could
  // expand-and-flag as `any`/`unknown`, this walk reaches too. v1's expander
  // (`MAX_EXPANSION_DEPTH` in ../type-structural-expander.ts) reaches 12; 16
  // clears it with margin. That constant is NOT imported: the capture bundle
  // seam (`capture-v2-seam.test.ts`) forbids capture/ from importing across the
  // boundary, so the value is pinned here and kept ">= MAX_EXPANSION_DEPTH" by
  // that contract. The node budget scales with the deeper bound so a real
  // deep-but-narrow type cannot exhaust it before the walk reaches a buried
  // `any` — running out early would fail OPEN (read compatible).
  const MAX_DEPTH = 16;
  const MAX_VISITED = 4096;
  const seen = new Set<T>();
  let visited = 0;


  // Findings accumulate rather than short-circuiting: the FIRST is what the
  // check phase pre-gates on (so the verdict is identical to the
  // stop-at-first walk this replaces), and the rest answer "which fields are
  // `any`, and why" for a reader of the published type (carrick#376). The walk
  // stops early only on budget exhaustion, which is a fail-closed sentinel
  // about the whole type and makes any further finding meaningless.
  const found: DeepTopType[] = [];
  let exhausted = false;
  // One finding per kind and position, under the cap. Two union members that
  // both type `x` reach the same position twice.
  const named = new Set<string>();
  const note = (kind: 'any' | 'unknown', path: string): void => {
    const key = `${kind}\u0000${path}`;
    if (named.has(key) || found.length >= MAX_DEEP_FINDINGS) return;
    named.add(key);
    found.push({ kind, path });
  };

  // `member` is the property symbol whose type `t` is, when the position is a
  // named member (or a union part of one), for a flag that reads where the
  // member's value comes from.
  function* walk(t: T, path: string, depth: number, member?: S): Asks<void> {
    // Genuine cycle handling — NOT fail-open. `t` is already on the walk stack
    // (or was fully explored earlier), so the owning frame completes it;
    // returning "clean" here is sound because a type reaches `seen` ONLY after a
    // visit that fully completed clean. A visit that hit the budget below
    // returns the `budget_exhausted` sentinel, which bubbles up (every frame
    // propagates a truthy child return) and terminates the whole walk before
    // any shallower re-entry — so `seen` never memoizes a truncated visit as
    // clean. And a type fully explored clean at depth d1 is clean at any d2 < d1
    // (the shallower reach is a superset of the deeper), so reusing it is safe.
    if (exhausted) return;
    if (seen.has(t)) {
      // A type met before has nothing left to walk, but a top type is a leaf
      // that sits at every position typed with it, and `any` and `unknown`
      // are intrinsics: the compiler hands out one object for each, however
      // many members hold it. So this position is named too. Without it the
      // record named the first `unknown` and the first `any` and nothing after
      // them, and a member the source declares `unknown` hid a later one that
      // an unresolved import left (carrick#1752). An object type met again is
      // one declaration reached twice, and the first path already named
      // every top type inside it, with its cause. The first finding, which
      // the check phase pre-gates on, does not move: a repeat always follows
      // the first meeting.
      const kind = depth > 0 ? yield* flagOf(t, member) : undefined;
      if (kind) note(kind, path);
      return;
    }
    // Budget exhaustion FAILS CLOSED. Returning "clean" here would let an
    // `any` buried past the depth/node budget read compatible — the fail-open
    // cliff a bigger number only relocates. Instead abstain: the alias demotes
    // to unverifiable, over-abstaining on a legitimately clean type
    // deeper/wider than budget rather than ever false-compatible. The sentinel
    // is placed FIRST so the check phase pre-gates on it whatever else the
    // walk had already collected.
    if (depth > MAX_DEPTH || visited > MAX_VISITED) {
      exhausted = true;
      const sentinel: DeepTopType = {
        kind: 'budget_exhausted',
        path: path === '' ? '<root>' : path,
      };
      // Head position decides the check phase's pre-gate, so it must be
      // whatever the stop-at-first walk would have returned. That walk could
      // only exhaust its budget having found NOTHING — it returned the moment
      // it found something. So the sentinel leads only when nothing was found;
      // otherwise the first real finding keeps the head and the pre-gate is
      // byte-identical to before. (Putting the sentinel first regardless would
      // turn a `gate_caught_baked_any` into an `unverifiable`: same downstream
      // reading, different verdict, and this change moves no verdicts.)
      found.push(sentinel);
      return;
    }
    seen.add(t);
    visited++;

    // Root-level top types are the caller's whole-type check (and the check
    // phase's probe gates catch them); this walk owns depth > 0.
    if (depth > 0) {
      const kind = yield* flagOf(t, member);
      if (kind) {
        note(kind, path);
        return;
      }
    }

    if (t.flags & (types.flags.Union | types.flags.Intersection)) {
      for (const part of yield* types.partsOf(t)) {
        yield* walk(part, path, depth + 1, member);
        if (exhausted) return;
      }
      return;
    }

    if (!(t.flags & types.flags.Object)) return;

    // Callable members: descend the RETURN type of every call/construct
    // signature — a return is a COVARIANT wire position, so `() => any`
    // covariantly widens `() => string` and an `any` there masks a real
    // mismatch exactly as a plain-member `any` does (v1's text scan flags it).
    // PARAMETER types are deliberately NOT descended: a parameter `any` is
    // contravariant and genuinely permissive (`(x: any) => void` safely
    // accepts a stricter counterparty), so demoting it would over-demote a
    // sound shape. Fall through afterwards so a hybrid callable
    // (`{ (): T; data: any }`) still has its own members walked below.
    for (const returned of yield* types.returnTypes(t)) {
      yield* walk(returned, `${path}()`, depth + 1);
      if (exhausted) return;
    }

    // Type arguments: arrays, tuples, Promise<T>, Map<K, V>, ...
    const args = yield* types.typeArguments(t);
    for (let i = 0; i < args.length; i++) {
      yield* walk(args[i], `${path}<${i}>`, depth + 1);
      if (exhausted) return;
    }

    // Index signatures: { [k: string]: T }, Record<string, T>. An array's
    // number index is its element type argument again, the position walked
    // just above under `<0>`: walking it twice would name one element twice.
    for (const info of yield* types.indexInfos(t)) {
      if (args.includes(info.value)) continue;
      yield* walk(info.value, `${path}[index]`, depth + 1);
      if (exhausted) return;
    }

    for (const prop of yield* types.properties(t)) {
      // Skip the built-in method suite (`Array#map`, `Promise#then`, ...): a
      // lib-declared member is machinery, never a wire payload, and descending
      // its return type recurses (map -> U[] -> map -> ...) until it exhausts
      // the budget — which pre-fail-closed silently read "clean" and now would
      // over-abstain on every ordinary `T[]`. The element/value type is still
      // covered via the type-argument branch above; a USER function-typed
      // member (`getData: () => any`) is not lib-declared, so it is still walked.
      if (yield* types.declaredInDefaultLibrary(prop)) continue;
      yield* walk(
        yield* types.typeOf(prop, location),
        yield* memberPath(path, prop, types),
        depth + 1,
        prop
      );
      if (exhausted) return;
    }
  }

  yield* walk(root, '', 0);
  // The HEAD is what the check phase pre-gates on, so it must be exactly what
  // the stop-at-first walk this replaces would have returned: the first
  // finding in walk order. Findings are appended in that order, so `found[0]`
  // already is it — including the budget sentinel, which can only lead when
  // nothing was found before the budget ran out (the old walk returned the
  // moment it found anything, so it could only exhaust having found nothing).
  //
  // The TAIL is provenance for a reader, and is sorted by member path. Walk
  // order is the checker's declaration order and stable per input, but
  // `scan-twice.sh` byte-identity rests on this list, so the order is stated
  // rather than inherited.
  const [head, ...rest] = found;
  if (head === undefined) return [];
  rest.sort((a, b) => a.path.localeCompare(b.path));
  return [head, ...rest];
}

/**
 * True when a deep-walk path passes through a named member (the same rule as
 * `path_names_a_member` in `src/engine/type_compat_v2.rs`). The walk writes a
 * member as its name, an element or type argument as `<n>`, an index signature
 * as `[index]` and a callable return as `()`; a path made of the last three
 * alone sits at the root of the type or inside a container, never in a field.
 */
export function pathNamesAMember(path: string): boolean {
  const rest = path.replaceAll('[index]', '').replaceAll('()', '');
  let inArgument = false;
  for (const c of rest) {
    if (c === '<') inArgument = true;
    else if (c === '>') inArgument = false;
    else if (c !== '.' && !inArgument) return true;
  }
  return false;
}

/**
 * True when the other side declares `unknown` or `any` at exactly `path`
 * (the same member, `[index]` element or nested member named on both sides).
 * Anything is assignable there, so a sent `unknown` cannot mismatch. A list
 * at the walk's cap may have stopped listing, so it vouches for nothing.
 */
function counterpartDeclaresTopAt(counterpart: readonly TypeProvenance[], path: string): boolean {
  return (
    counterpart.length < MAX_DEEP_FINDINGS &&
    counterpart.some(
      (c) => (c.kind === 'any' || c.kind === 'unknown') && c.reason === 'declared' && c.path === path
    )
  );
}

/**
 * True when every finding is a top type the SOURCE declares under a named
 * member: an OPEN member (carrick#2591). The policy: an open member is never
 * a mismatch, and the closed members are judged as for a fully typed pair.
 * `any` accepts and supplies every shape in the assignment the probe makes, so
 * the compiler already judges only the closed members.
 *
 * `unknown` is open only on the side that RECEIVES the payload
 * (`receiving`): any type is assignable to `unknown`, so no mismatch can hide
 * there. On the sending side `unknown` rejects a narrower receiver, so it
 * would read as a mismatch the policy forbids and stays a gate, except where
 * the `counterpart` (the receiving side's findings) declares a top type at the
 * same path: anything is assignable there.
 *
 * Nothing else qualifies. A callable's return (`getData()`) is no data
 * member. A `budget_exhausted` sentinel, a root top type and a top type an
 * unresolved import left say nothing about the author's intent. A list as long
 * as the walk's cap may have stopped listing, so it cannot vouch for every
 * position.
 */
export function onlyDeclaredOpenMembers(
  findings: readonly TypeProvenance[],
  receiving: boolean,
  counterpart: readonly TypeProvenance[] = []
): boolean {
  return (
    findings.length > 0 &&
    findings.length < MAX_DEEP_FINDINGS &&
    findings.every(
      (f) =>
        (f.kind === 'any' ||
          (f.kind === 'unknown' && (receiving || counterpartDeclaresTopAt(counterpart, f.path)))) &&
        f.reason === 'declared' &&
        pathNamesAMember(f.path) &&
        !f.path.includes('()')
    )
  );
}

/** The disqualifier the self-check and the check phase gate on (see
 * `findDisqualifyingTopTypes`). */
function disqualifyingFlag<T extends ReadType>(
  t: T,
  types: TypeReader<T>
): 'any' | 'unknown' | undefined {
  if (t.flags & types.flags.Any) {
    // TypeScript's unresolved-reference placeholder (e.g. `import('ext').Foo`
    // on a bare checkout) carries `TypeFlags.Any` but `intrinsicName ===
    // 'error'` — NOT an author-baked `any`. It resolves to the real type once
    // the check phase installs the pinned external, so it must not count as a
    // disqualifier: treating it as `any` would demote a healable external
    // reference. Genuine author `any` carries `intrinsicName === 'any'`.
    // (`intrinsicName` is internal but stable since TS 1.x — same standing as
    // its use in anchors.ts.)
    //
    // The `error` placeholder also stands in for NON-healable causes (TS2304
    // undefined name, TS2315 wrong-arity generic, a dangling internal
    // specifier). Excluding those here is not a hole: each emits a diagnostic
    // in the alias's own closure, so the closure-failure classification
    // (`internalFailure` -> decayed_internal) or the check-phase POISON rule
    // — NOT this deep walk — is their backstop, and both fail closed.
    return types.isErrorPlaceholder(t) ? undefined : 'any';
  }
  return t.flags & types.flags.Unknown ? 'unknown' : undefined;
}

/** What an anchor's SOURCE program could not resolve (carrick#1164). */
export interface UnresolvedAtAnchor {
  /** Member paths holding the unresolved-reference placeholder. */
  paths: readonly string[];
  /**
   * Module specifiers, as the source wrote them, that did not resolve from the
   * anchor's file or a module it reaches. Internal specifiers first. May be
   * empty: a name the program never declared leaves the same placeholder.
   */
  specifiers: readonly string[];
  /**
   * Member paths (`''` for the root) holding a plain `any` whose trace back
   * to its origin was cut at its cap (`traceValueOrigin`): neither an
   * unresolved import nor the author's statement is known there.
   */
  cut?: readonly string[];
}

/** How many specifiers or names a detail lists before it counts the rest. */
const MAX_NAMED_IN_DETAIL = 3;

/**
 * Turn a deep finding into the published provenance entry (carrick#376).
 *
 * The self-check reads EMITTED declaration text, so a top type it finds is
 * text: an author annotation and an emitter that printed an unresolved value
 * both read `any` there. The anchor's source program can still tell them apart
 * (`findUnresolvedPlaceholders`), and when it recorded the finding's path as a
 * placeholder the cause is `unresolved_import`: a dependency or a generated
 * module was missing on the scanned checkout, which installing or generating
 * it fixes (carrick#1164). Where the trace back to the value's origin was cut
 * (`cut`), the cause is not known and reads `budget_exhausted` (carrick#5557).
 * Anything else at that position is `declared`. The one other cause the walk
 * itself can distinguish is its own budget.
 */
export function provenanceOf(
  finding: DeepTopType,
  unresolved?: UnresolvedAtAnchor
): TypeProvenance {
  if (finding.kind === 'budget_exhausted') {
    return {
      path: finding.path,
      kind: 'budget_exhausted',
      reason: 'budget_exhausted',
      detail:
        'the type is too deep or wide to verify within the capture budget here, so it is reported unverified rather than assumed clean',
    };
  }
  // `unknown` reads here as well as `any` (carrick#1377): a reference nothing
  // declares is rewritten to `unknown` at its own position, and a reader told
  // the author declared it that way stops looking where the fix is.
  if (unresolved?.paths.includes(finding.path)) {
    return {
      path: finding.path,
      kind: finding.kind,
      reason: 'unresolved_import',
      detail: unresolvedDetail(unresolved.specifiers),
    };
  }
  if (unresolved?.cut?.includes(finding.path)) {
    return {
      path: finding.path,
      kind: finding.kind,
      reason: 'budget_exhausted',
      detail: TRACE_CUT_DETAIL,
    };
  }
  return {
    path: finding.path,
    kind: finding.kind,
    reason: 'declared',
    detail: `the captured declaration states '${finding.kind}' at this position, so no counterparty shape can disagree with it`,
  };
}

/** The detail of a position whose trace back to its origin was cut. */
const TRACE_CUT_DETAIL =
  "the value at this position is 'any' and was traced through more steps than the capture follows, so whether the code states it or an unresolved import left it is not known";

function unresolvedDetail(specifiers: readonly string[]): string {
  const lead =
    "the type at this position did not resolve on the scanned checkout, so the compiler printed a placeholder 'any' rather than a declared type";
  if (specifiers.length === 0) return lead;
  return `${lead}; unresolved imports reachable from the anchor: ${quotedList(specifiers)}`;
}

/**
 * The entry for one position at which the emitted tree holds the
 * unresolved-reference placeholder (carrick#1446): `path` is `''` for the
 * alias's own type. `names` are the identifiers the self-check could not find
 * in this alias's statement and the files it reaches.
 *
 * The cause is `unresolved_import`, the word a reader already has for "a
 * reference here did not resolve"; the detail says where it failed to.
 */
export function unresolvedInTreeProvenance(
  path: string,
  names: readonly string[]
): TypeProvenance {
  const where = path === '' ? 'this type' : 'the type at this position';
  const lead =
    `${where} does not resolve in the declarations the capture emitted, so the ` +
    "compiler reads it as 'any' although the printed text shows the name it could not follow";
  return {
    path,
    kind: 'any',
    reason: 'unresolved_import',
    detail:
      names.length === 0
        ? lead
        : `${lead}; names those declarations cannot find: ${quotedList(names)}`,
  };
}

/**
 * The root entry for a literal anchor demoted because its text names a module
 * whose declaration emit was skipped (carrick#1446, carrick#1165): that text is
 * what the index serves for it, and nothing in the emitted tree declares what
 * it imports.
 */
export function unemittedModuleProvenance(): TypeProvenance {
  return {
    path: '',
    kind: 'any',
    reason: 'unresolved_import',
    detail:
      'this type names a module whose declarations the capture could not emit, so it ' +
      "does not resolve in the declarations the capture emitted and the compiler reads it as 'any'",
  };
}

/** `'a', 'b', 'c' and 2 more`. */
function quotedList(items: readonly string[]): string {
  const named = items
    .slice(0, MAX_NAMED_IN_DETAIL)
    .map((item) => `'${item}'`)
    .join(', ');
  const more =
    items.length > MAX_NAMED_IN_DETAIL ? ` and ${items.length - MAX_NAMED_IN_DETAIL} more` : '';
  return `${named}${more}`;
}
