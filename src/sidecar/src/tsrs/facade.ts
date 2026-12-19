/**
 * The tsrs engine's facade: a `ts.TypeChecker`-shaped object, and Type, Symbol,
 * Signature and IndexInfo objects with the fields and methods the compiler
 * engine reads, all answered by the tsrs bridge (READY-tsrs-infer D2, T3).
 *
 * The facade is handed out where ts-morph hands out its checker (the
 * `TypeChecker.compilerObject` getter), and only while an `infer` or
 * `implementations` request runs under the engine (`withFacade`): every other
 * action keeps TypeScript 6.
 *
 * What it covers was measured, not read: a census of one infer of an eval
 * repo's Deno service (T3 step 0) saw 29 checker methods, 21 fields and 14
 * prototype methods read on compiler objects, and no TypeScript 6 function
 * other than the checker taking one. Anything else (a method, a field, an
 * argument the facade cannot place) throws `TypeEngineFallback` with its name.
 * A signal raised while one question is read (`answerQuestion`) hands back
 * that question alone: it is read again on TypeScript 6 and the others keep
 * their tsrs answers. A signal that leaves the engine unusable (`engineSignal`),
 * or one raised outside any question, hands back the whole request at once.
 *
 * Program generations: a file whose text a reading rewrites (and then restores)
 * is laid over the shadow as a new tsrs generation, built from the rewritten
 * text itself (`replaceFileText` tells the facade): an own file's text is the
 * shadow's, a vendored file's insertions are carried through its edit map
 * (READY-tsrs-infer D8). TypeScript 6 builds no program for the rewrite; its
 * nodes, which ts-morph reparses, are only where positions are read from.
 * Objects from an older generation stay usable: the bridge re-anchors them
 * when their file is unchanged. The generation is built when the next
 * question needs it, so a restore followed by another rewrite builds once.
 *
 * Positions: a TypeScript 6 node is sent as its file's shadow path and its
 * UTF-16 span in the shadow's text (an own file's text is the tree's; a
 * vendored file's is mapped through the shadow's edit map). Declarations come
 * back the same way and are found again among TypeScript 6's own nodes, so
 * `declarations` and `valueDeclaration` are nodes ts-morph knows.
 */

import * as fs from 'node:fs';
import * as path from 'node:path';
import { ts, Program as MorphProgram, TypeChecker as MorphTypeChecker, type Project, type SourceFile } from 'ts-morph';
import { shadowLayout } from '../held-shadow.js';
import { onFileTextReplaced } from '../program-files.js';
import { EDITS_FILE, insertIntoShadowCopy, mapNodeSpan, shadowToTreePosition, type ShadowEdits } from '../shadow-edits.js';
import { PROGRAM_ASSEMBLY_CODES, type FileDiagnostic, type Insertion } from '../unwidened.js';
import { printForm, unshadowPaths, type Unshadow } from './print-form.js';
import { buildCap, TypeEngineFallback, type FlagTable, type TsrsBridge } from '../tsrs-bridge.js';
import { installDefinitions } from './definitions.js';
import { guardLanguageService, guardProgram, tripwireSet, type Ts6Tripwire } from './tripwire.js';

/**
 * Where a declaration is: file, UTF-16 start and end, kind, and in a default library file the nearest named
 * declaration at or above it (name, ordinal) with, when that is an ancestor, its kind and the node's index among
 * its descendants of the node's kind.
 */
type Loc = [string, number, number, string, string | null, number | null, string | null, number | null];
type Handle = number;
/** A default library node (`TsrsFacade.libraryNodeArg`). */
type LibraryNodeArg = { l: [string, string, string, number] | [string, string, string, number, true] | [string, string, string, number, string, number] };

/** A handle carries its generation above its 24-bit index (engine.rs `handle_of`). */
const GENERATION_STEP = 2 ** 24;

/** TypeScript 6's name for a syntax kind (its first, not a `First*`/`Last*` alias). */
const KIND_NAMES: Record<number, string> = (() => {
  const out: Record<number, string> = {};
  for (const [name, value] of Object.entries(ts.SyntaxKind)) {
    if (typeof value === 'number' && !(value in out) && !/^(First|Last)/.test(name)) out[value] = name;
  }
  return out;
})();

/**
 * Tests only: the bridge call at which the facade raises a signal (`CARRICK_TSRS_FALLBACK_AT`), so a test
 * can prove that a request falling back mid-way answers exactly as TypeScript 6 alone does.
 */
const FALLBACK_AT = Number(process.env.CARRICK_TSRS_FALLBACK_AT ?? 0) || undefined;
/** Tests only: the bridge call at which the facade raises a signal that leaves the engine unusable. */
const FALLBACK_ENGINE_AT = Number(process.env.CARRICK_TSRS_FALLBACK_ENGINE_AT ?? 0) || undefined;
/**
 * Tests only: the alias of a question every bridge call of which signals, in every phase that reads it (the
 * request loop, a loop row, the unwidened re-read), as a case tsrs does not cover would.
 */
const FALLBACK_ALIAS = process.env.CARRICK_TSRS_FALLBACK_ALIAS || undefined;

/**
 * Signals that leave the engine unusable for the rest of the request: the program, the bridge or the shadow
 * is gone or out of step. They hand back the whole request at once; reading question after question on to
 * hit the same wall would only cost time.
 */
const ENGINE_SIGNALS =
  /^(program_files_changed|rewrite_outside_program|vendored_rewrite_unmapped|ts_morph_seam_missing|bridge_not_open|no_program|no_options|no_checker|program_failed|shadow_config|panic|forced_engine_at_call)(:| at |$)/;

/** Whether `signal` leaves the engine unusable (see `ENGINE_SIGNALS`). */
export function engineSignal(signal: string): boolean {
  return ENGINE_SIGNALS.test(signal);
}

/**
 * A signal's name for the engine line: what raised it (` at <file>`), an error's message, a panic's source
 * line and a library file or declaration name are left out.
 */
export function signalName(signal: string): string {
  const name = signal.split(' at ')[0];
  const [head, kind] = name.split(':');
  if (head === 'error' || head === 'panic' || head === 'library_file_not_in_program') return head;
  if (head === 'library_node_not_found') return kind === undefined ? head : `${head}:${kind}`;
  return name;
}

/** The first signal that hands back the request running now: kept even when the code it was thrown into catches it. */
let signalled: string | undefined;
/** Where `signalled` was raised (`raisedWhere`), for the engine's log line. */
let signalledWhere: string | undefined;

/** Where a whole-request signal was raised: in a question, in the unwidened pass, or outside both. */
export function raisedWhere(questionOpen: boolean, inPass: boolean): 'in a question' | 'in the unwidened pass' | 'outside a question' {
  if (questionOpen) return 'in a question';
  return inPass ? 'in the unwidened pass' : 'outside a question';
}

/** The question read on the facade now (`answerQuestion`): its first signal, and whether a test forces one. */
let question: { signal?: string; forced: boolean } | undefined;

/** What the request running now handed back, for the engine line (`answerOnTsrs`). */
export interface HandBacks {
  /** The questions read again on TypeScript 6, each once whatever the phases it was handed back in. */
  questions: Set<object>;
  /** Unwidened re-reads read again on TypeScript 6. */
  readings: number;
  /** Every hand-back's signal, as raised (with what raised it), in order. */
  signals: string[];
}

let handBacks: HandBacks | undefined;

/** A signal was raised: the question's when one is read and the engine can go on, else the request's. */
function record(named: string, engine: boolean): void {
  if (!engine && question !== undefined) question.signal ??= named;
  else if (signalled === undefined) {
    signalled = named;
    signalledWhere = raisedWhere(question !== undefined, active?.inPass ?? false);
  }
}

/** `signal`, with what raised it (a file, a name) for the saved response, when that helps find the gap. */
function fallback(signal: string, detail?: string, engine = engineSignal(signal)): never {
  const named = detail === undefined ? signal : `${signal} at ${detail}`;
  record(named, engine);
  throw new TypeEngineFallback(named);
}

/**
 * A declaration's name as both engines write it, for matching a default library declaration by name: an
 * identifier or literal's text, or `[Symbol.iterator]` for a well-known symbol's computed name.
 */
function declarationName(name: ts.DeclarationName): string | undefined {
  if (ts.isIdentifier(name) || ts.isPrivateIdentifier(name) || ts.isStringLiteral(name) || ts.isNumericLiteral(name)) return name.text;
  if (ts.isComputedPropertyName(name) && ts.isPropertyAccessExpression(name.expression) && ts.isIdentifier(name.expression.expression) && ts.isIdentifier(name.expression.name)) {
    return `[${name.expression.expression.text}.${name.expression.name.text}]`;
  }
  return undefined;
}

/** `root`'s descendants whose kind is named `kind`, in source order. */
function descendantsOfKind(root: ts.Node, kind: string): ts.Node[] {
  const out: ts.Node[] = [];
  const visit = (n: ts.Node): void => {
    if (KIND_NAMES[n.kind] === kind) out.push(n);
    ts.forEachChild(n, visit);
  };
  ts.forEachChild(root, visit);
  return out;
}

/** Translates one flag enum's numbers between TypeScript 6 and tsrs, bit by bit, by flag name. */
class FlagMap {
  private readonly to = new Map<number, number>();
  private readonly from = new Map<number, number>();
  private readonly toCache = new Map<number, number>();
  private readonly fromCache = new Map<number, number>();

  constructor(
    readonly name: string,
    ts6: object,
    tsrs: Record<string, number>
  ) {
    for (const [flag, value] of Object.entries(ts6)) {
      if (typeof value !== 'number' || value <= 0 || (value & (value - 1)) !== 0) continue;
      const other = tsrs[flag];
      if (other !== undefined) {
        this.to.set(value, other);
        this.from.set(other, value);
      }
    }
  }

  /** TypeScript 6's number as tsrs numbers it; a bit tsrs has no flag for is a signal. */
  toTsrs(value: number): number {
    const hit = this.toCache.get(value);
    if (hit !== undefined) return hit;
    let out = 0;
    for (let bit = 1; bit !== 0 && bit <= value; bit = (bit << 1) >>> 0) {
      if ((value & bit) === 0) continue;
      const mapped = this.to.get(bit);
      if (mapped === undefined) fallback(`flag:${this.name}:${bit}`);
      out |= mapped;
    }
    out >>>= 0;
    this.toCache.set(value, out);
    return out;
  }

  /** tsrs's number as TypeScript 6 numbers it; a bit TypeScript 6 has no flag for is left out. */
  fromTsrs(value: number): number {
    const hit = this.fromCache.get(value);
    if (hit !== undefined) return hit;
    let out = 0;
    for (let i = 0; i < 32; i++) {
      const bit = (1 << i) >>> 0;
      if ((value & bit) !== 0) out |= this.from.get(bit) ?? 0;
    }
    this.fromCache.set(value, out);
    return out;
  }
}

/** A facade object reads only what it knows; any other field is a named signal. */
const STRICT: ProxyHandler<FacadeObject> = {
  get(target, prop, receiver) {
    if (typeof prop === 'symbol' || prop in target) return Reflect.get(target, prop, receiver);
    return fallback(`prop:${target.kindName}.${prop}`);
  },
  has(target, prop) {
    return typeof prop === 'string' ? target.holds(prop) : Reflect.has(target, prop);
  },
};

abstract class FacadeObject {
  abstract readonly kindName: string;
  constructor(
    protected readonly f: TsrsFacade,
    readonly handle: Handle
  ) {}
  /** `prop in object`, as TypeScript 6 would answer it for this object. */
  holds(prop: string): boolean {
    return prop in this;
  }
  get checker(): ts.TypeChecker {
    return this.f.checker;
  }
}

interface TypeInfo {
  k: 'T';
  flags: number;
  objectFlags: number;
  id: number;
  intrinsicName?: string;
  value?: string | number | boolean | { negative: boolean; base10Value: string } | null;
  isThisType?: boolean;
}

/** Fields of a type that TypeScript 6 only sets on some types: `in` answers whether this one has it. */
const TYPE_OPTIONAL = new Set(['intrinsicName', 'value', 'isThisType', 'symbol', 'aliasSymbol', 'aliasTypeArguments', 'types', 'target', 'typeParameters', 'checkType', 'root']);

class FacadeType extends FacadeObject {
  readonly kindName = 'Type';
  private infoCache: TypeInfo | undefined;
  private readonly props = new Map<string, unknown>();

  private get info(): TypeInfo {
    return (this.infoCache ??= this.f.call<TypeInfo>('@info', [{ h: this.handle }]));
  }
  private prop<T>(name: string, wrap: (v: unknown) => T): T {
    if (!this.props.has(name)) this.props.set(name, wrap(this.f.call('@prop', [{ h: this.handle }, name])));
    return this.props.get(name) as T;
  }
  override holds(prop: string): boolean {
    if (TYPE_OPTIONAL.has(prop)) return (this as unknown as Record<string, unknown>)[prop] !== undefined;
    return prop in this;
  }

  get flags(): number {
    return this.f.typeFlags.fromTsrs(this.info.flags);
  }
  get objectFlags(): number {
    return this.f.objectFlags.fromTsrs(this.info.objectFlags);
  }
  get id(): number {
    return this.info.id;
  }
  get intrinsicName(): string | undefined {
    return this.info.intrinsicName;
  }
  get value(): unknown {
    return this.info.value ?? undefined;
  }
  get isThisType(): boolean | undefined {
    return this.info.isThisType;
  }
  get symbol(): ts.Symbol | undefined {
    return this.prop('symbol', (v) => this.f.symbolOrUndefined(v));
  }
  get aliasSymbol(): ts.Symbol | undefined {
    return this.prop('aliasSymbol', (v) => this.f.symbolOrUndefined(v));
  }
  get aliasTypeArguments(): readonly ts.Type[] | undefined {
    return this.prop('aliasTypeArguments', (v) => (v === null ? undefined : this.f.types(v)));
  }
  get types(): ts.Type[] | undefined {
    return this.prop('types', (v) => (v === null ? undefined : this.f.types(v)));
  }
  get target(): ts.Type | undefined {
    return this.prop('target', (v) => (v === null ? undefined : this.f.type(v as Handle)));
  }
  get typeParameters(): ts.TypeParameter[] | undefined {
    return this.prop('typeParameters', (v) => (v === null ? undefined : (this.f.types(v) as ts.TypeParameter[])));
  }
  get checkType(): ts.Type | undefined {
    return this.prop('checkType', (v) => this.f.typeOrUndefined(v));
  }
  /** A conditional type's root, of which only the node it was written as is read. */
  get root(): { readonly node: ts.Node } | undefined {
    return this.prop('root.node', (v) => (v === null ? undefined : { node: this.f.declaration(v as Loc) }));
  }

  // TypeScript 6's `TypeObject` methods (services), over the facade checker.
  getFlags(): ts.TypeFlags {
    return this.flags;
  }
  getSymbol(): ts.Symbol | undefined {
    return this.symbol;
  }
  getProperties(): ts.Symbol[] {
    return this.f.checker.getPropertiesOfType(this as unknown as ts.Type);
  }
  getProperty(name: string): ts.Symbol | undefined {
    return this.f.checker.getPropertyOfType(this as unknown as ts.Type, name);
  }
  getApparentProperties(): ts.Symbol[] {
    return this.f.checker.getAugmentedPropertiesOfType(this as unknown as ts.Type);
  }
  getCallSignatures(): readonly ts.Signature[] {
    return this.f.checker.getSignaturesOfType(this as unknown as ts.Type, ts.SignatureKind.Call);
  }
  getConstructSignatures(): readonly ts.Signature[] {
    return this.f.checker.getSignaturesOfType(this as unknown as ts.Type, ts.SignatureKind.Construct);
  }
  getStringIndexType(): ts.Type | undefined {
    return this.f.checker.getIndexTypeOfType(this as unknown as ts.Type, ts.IndexKind.String);
  }
  getNumberIndexType(): ts.Type | undefined {
    return this.f.checker.getIndexTypeOfType(this as unknown as ts.Type, ts.IndexKind.Number);
  }
  getNonNullableType(): ts.Type {
    return this.f.checker.getNonNullableType(this as unknown as ts.Type);
  }
  isUnion(): boolean {
    return (this.flags & ts.TypeFlags.Union) !== 0;
  }
  isIntersection(): boolean {
    return (this.flags & ts.TypeFlags.Intersection) !== 0;
  }
  isUnionOrIntersection(): boolean {
    return (this.flags & ts.TypeFlags.UnionOrIntersection) !== 0;
  }
  isLiteral(): boolean {
    return (this.flags & (ts.TypeFlags.StringLiteral | ts.TypeFlags.NumberLiteral | ts.TypeFlags.BigIntLiteral)) !== 0;
  }
  isStringLiteral(): boolean {
    return (this.flags & ts.TypeFlags.StringLiteral) !== 0;
  }
  isNumberLiteral(): boolean {
    return (this.flags & ts.TypeFlags.NumberLiteral) !== 0;
  }
  isTypeParameter(): boolean {
    return (this.flags & ts.TypeFlags.TypeParameter) !== 0;
  }
}

interface SymbolInfo {
  k: 'S';
  name: string;
  escapedName: string;
  flags: number;
  declarations: Array<Loc | null>;
  valueDeclaration: Loc | null;
}

class FacadeSymbol extends FacadeObject {
  readonly kindName = 'Symbol';
  private infoCache: SymbolInfo | undefined;
  private declarationsCache: ts.Declaration[] | undefined | null = null;
  private valueDeclarationCache: ts.Declaration | undefined | null = null;

  private get info(): SymbolInfo {
    return (this.infoCache ??= this.f.call<SymbolInfo>('@info', [{ h: this.handle }]));
  }
  override holds(prop: string): boolean {
    if (prop === 'declarations' || prop === 'valueDeclaration') return (this as unknown as Record<string, unknown>)[prop] !== undefined;
    return prop in this;
  }

  get flags(): number {
    return this.f.symbolFlags.fromTsrs(this.info.flags);
  }
  get name(): string {
    return this.f.unshadowed(this.info.name);
  }
  get escapedName(): ts.__String {
    return this.f.unshadowed(this.info.escapedName) as ts.__String;
  }
  get declarations(): ts.Declaration[] | undefined {
    if (this.declarationsCache === null) {
      // tsrs bundles default library files TypeScript 6 does not have (a newer year's): their declarations
      // merged into a library symbol are not in TypeScript 6's list of that symbol's declarations either.
      const list = this.info.declarations.filter((loc) => !this.f.isLibraryOnlyOnTsrs(loc)).map((loc) => this.f.declaration(loc));
      this.declarationsCache = list.length === 0 ? undefined : list;
    }
    return this.declarationsCache;
  }
  get valueDeclaration(): ts.Declaration | undefined {
    if (this.valueDeclarationCache === null) {
      const loc = this.info.valueDeclaration;
      this.valueDeclarationCache = loc === null ? undefined : this.f.declaration(loc);
    }
    return this.valueDeclarationCache;
  }

  /** The symbol's own `exports` table, of which only a lookup by name is read; any other read is a signal. */
  get exports(): ts.SymbolTable {
    const get = (name: ts.__String) => this.f.symbolOrUndefined(this.f.call('@export', [{ h: this.handle }, name]));
    return new Proxy({ get } as ts.SymbolTable, {
      get: (table, prop) => (prop === 'get' ? table.get : fallback(`prop:SymbolTable.${String(prop)}`)),
    });
  }

  getName(): string {
    return this.name;
  }
  getEscapedName(): ts.__String {
    return this.escapedName;
  }
  getFlags(): ts.SymbolFlags {
    return this.flags;
  }
  getDeclarations(): ts.Declaration[] | undefined {
    return this.declarations;
  }
}

interface SignatureInfo {
  k: 'G';
  declaration: Loc | null;
}

class FacadeSignature extends FacadeObject {
  readonly kindName = 'Signature';
  private infoCache: SignatureInfo | undefined;
  private declarationCache: ts.SignatureDeclaration | undefined | null = null;
  private parametersCache: ts.Symbol[] | undefined;

  private get info(): SignatureInfo {
    return (this.infoCache ??= this.f.call<SignatureInfo>('@info', [{ h: this.handle }]));
  }
  get declaration(): ts.SignatureDeclaration | undefined {
    if (this.declarationCache === null) {
      const loc = this.info.declaration;
      this.declarationCache = loc === null ? undefined : (this.f.declaration(loc) as ts.SignatureDeclaration);
    }
    return this.declarationCache;
  }
  get parameters(): ts.Symbol[] {
    return (this.parametersCache ??= this.f.symbols(this.f.call('@prop', [{ h: this.handle }, 'parameters'])));
  }
  getDeclaration(): ts.SignatureDeclaration | undefined {
    return this.declaration;
  }
  getParameters(): ts.Symbol[] {
    return this.parameters;
  }
  getTypeParameters(): ts.TypeParameter[] | undefined {
    const own = this.f.types(this.f.call('@prop', [{ h: this.handle }, 'typeParameters'])) as ts.TypeParameter[];
    return own.length === 0 ? undefined : own;
  }
  getReturnType(): ts.Type {
    return this.f.checker.getReturnTypeOfSignature(this as unknown as ts.Signature);
  }
}

interface IndexInfoInfo {
  k: 'I';
  isReadonly: boolean;
  declaration: Loc | null;
}

class FacadeIndexInfo extends FacadeObject {
  readonly kindName = 'IndexInfo';
  private infoCache: IndexInfoInfo | undefined;
  private get info(): IndexInfoInfo {
    return (this.infoCache ??= this.f.call<IndexInfoInfo>('@info', [{ h: this.handle }]));
  }
  get keyType(): ts.Type {
    return this.f.type(this.f.call<Handle>('@prop', [{ h: this.handle }, 'keyType']));
  }
  get type(): ts.Type {
    return this.f.type(this.f.call<Handle>('@prop', [{ h: this.handle }, 'type']));
  }
  get isReadonly(): boolean {
    return this.info.isReadonly;
  }
  get declaration(): ts.IndexSignatureDeclaration | undefined {
    const loc = this.info.declaration;
    return loc === null ? undefined : (this.f.declaration(loc) as ts.IndexSignatureDeclaration);
  }
}

/** The default flags of TypeScript 6's `typeToString`. */
const DEFAULT_TYPE_FORMAT = ts.TypeFormatFlags.AllowUniqueESSymbolType | ts.TypeFormatFlags.UseAliasDefinedOutsideCurrentScope;

/**
 * One engine's facade: the bridge, the TypeScript 6 program the shadow was
 * written from, and the facade objects handed out so far (one per handle).
 */
export class TsrsFacade {
  readonly typeFlags: FlagMap;
  readonly objectFlags: FlagMap;
  readonly symbolFlags: FlagMap;
  readonly typeFormatFlags: FlagMap;
  readonly nodeBuilderFlags: FlagMap;
  readonly checker: ts.TypeChecker;
  private readonly layout: ReturnType<typeof shadowLayout>;
  private readonly unshadow: Unshadow;
  /** The shadow's edits for the program the facade answers now: the base's, with a rewritten vendored file's own. */
  private edits: ShadowEdits;
  private readonly baseEdits: ShadowEdits;
  /** The program the shadow was written from: its default library files, and every file's first text. */
  private readonly program: ts.Program;
  /** That program, to answer where a file comes from (a rewrite changes no file's origin). */
  get originProgram(): ts.Program {
    return this.program;
  }
  private readonly base: Map<string, ts.SourceFile>;
  private readonly objects = new Map<Handle, FacadeObject>();
  /** Files whose text a reading replaced (ts-morph reparsed them): their live compiler node is the one to read. */
  private readonly touched = new Map<string, SourceFile>();
  /** Files whose text now differs from the program's, with the insertions that made it when a reading's. */
  private readonly rewrites = new Map<string, { text: string; insertions?: readonly Insertion[] }>();
  /** The rewrites differ from the generation the bridge holds. */
  private dirty = false;
  /** The generation's checker was read by a request whose reading must not reach the next (`dropChecker`). */
  private checkerRead = false;
  /** The overlay of the bridge's generation (shadow path to text). */
  private overlay: Record<string, string> = {};
  private nodeIndex = new WeakMap<ts.SourceFile, Map<string, ts.Node>>();
  private libIndex = new WeakMap<ts.SourceFile, Map<string, ts.Node[]>>();
  /** Calls to the bridge, for the engine's log line. */
  calls = 0;
  /** TypeScript 6 programs ts-morph built while an unwidened pass ran (the pass should need none on tsrs). */
  programBuildsInPass = 0;
  private passDepth = 0;

  /** An unwidened pass is running on this facade. */
  get inPass(): boolean {
    return this.passDepth > 0;
  }

  /**
   * How many files the ts-morph project holds that the shadow was not written from: a file the inferrer
   * loaded after the shadow was written (or one added to the project since). Their types are not in the bridge's program.
   */
  lacks(project: Project): number {
    return project.getSourceFiles().filter((sf) => !this.base.has(sf.compilerNode.fileName) && !refusedFile(project, sf)).length;
  }

  constructor(
    private readonly bridge: TsrsBridge,
    private readonly scanRoot: string,
    program: ts.Program,
    private readonly project: Project
  ) {
    const flags: FlagTable = bridge.flags;
    this.typeFlags = new FlagMap('TypeFlags', ts.TypeFlags, flags.TypeFlags);
    this.objectFlags = new FlagMap('ObjectFlags', ts.ObjectFlags, flags.ObjectFlags);
    this.symbolFlags = new FlagMap('SymbolFlags', ts.SymbolFlags, flags.SymbolFlags);
    this.typeFormatFlags = new FlagMap('TypeFormatFlags', ts.TypeFormatFlags, flags.TypeFormatFlags);
    this.nodeBuilderFlags = new FlagMap('NodeBuilderFlags', ts.NodeBuilderFlags, flags.NodeBuilderFlags);
    this.layout = shadowLayout(scanRoot, bridge.shadowDir);
    this.realScanRoot = fs.realpathSync(scanRoot);
    this.unshadow = unshadowPaths(bridge.shadowDir, scanRoot);
    this.baseEdits = JSON.parse(fs.readFileSync(path.join(bridge.shadowDir, EDITS_FILE), 'utf8')) as ShadowEdits;
    this.edits = this.baseEdits;
    this.program = program;
    programsSeen.add(program);
    this.base = new Map(program.getSourceFiles().map((sf) => [sf.fileName, sf]));
    this.checker = makeChecker(this);
  }

  /** An unwidened pass starts (+1) or ends (-1). */
  enterPass(by: 1 | -1): void {
    this.passDepth += by;
  }

  /** ts-morph built a TypeScript 6 program. */
  programBuilt(): void {
    if (this.passDepth === 0) return;
    this.programBuildsInPass += 1;
    // Tests and the box: where the build was asked for, so the next site to move onto `originProgram` is named.
    if (process.env.CARRICK_TSRS_TRACE_BUILDS) console.error('TS6 program build in the unwidened pass', new Error().stack);
  }

  call<T>(method: string, args: unknown[]): T {
    this.built();
    this.calls += 1;
    if (this.calls === FALLBACK_AT) fallback('forced_at_call', String(FALLBACK_AT));
    if (this.calls === FALLBACK_ENGINE_AT) fallback('forced_engine_at_call', String(FALLBACK_ENGINE_AT), true);
    if (question?.forced) fallback('forced_for_question');
    try {
      return this.bridge.call<T>(method, args);
    } catch (err) {
      if (err instanceof TypeEngineFallback) record(err.signal, engineSignal(err.signal));
      throw err;
    }
  }

  /**
   * A request starts: the files ts-morph holds a new text for since the facade last looked (an edit between
   * requests, a rewrite a fall-back run left) are laid over the shadow, and the counters start again. A
   * vendored file whose text changed this way has no insertions to carry through its edit map: it signals.
   */
  beginRequest(): void {
    this.calls = 0;
    this.programBuildsInPass = 0;
    for (const sf of this.project.getSourceFiles()) {
      const node = sf.compilerNode;
      const base = this.base.get(node.fileName);
      // A file the shadow was not written from (one added since): its types are not in the bridge's program.
      if (base === undefined) {
        if (refusedFile(this.project, sf)) continue;
        fallback('program_files_changed', node.fileName);
      }
      if (base === node && !this.touched.has(node.fileName)) continue;
      this.touched.set(node.fileName, sf);
      if (node.text === base.text) this.rewrites.delete(node.fileName);
      else if (this.rewrites.get(node.fileName)?.text !== node.text) this.rewrites.set(node.fileName, { text: node.text });
    }
    this.dirty = true;
  }

  /**
   * A file's text was replaced (`replaceFileText`): a reading's rewrite, or its restore. `insertions` are the
   * rewrite's, in the file's original text, when it is one: how a vendored file's shadow copy is made.
   */
  fileTextReplaced(file: SourceFile, text: string, insertions?: readonly Insertion[]): void {
    const name = file.compilerNode.fileName;
    const base = this.base.get(name);
    if (base === undefined) fallback('rewrite_outside_program', name);
    this.touched.set(name, file);
    if (text === base.text) this.rewrites.delete(name);
    else this.rewrites.set(name, { text, insertions });
    this.dirty = true;
  }

  /**
   * The next request starts on a checker of its own. A checker keeps the types it inferred, and a few depend on
   * what was asked first (a callback's return type read before or after the call it is passed to), so an action
   * that asks in an order of its own would change another's answers. The generation is built again, when asked.
   */
  dropChecker(): void {
    if (this.calls === 0) return;
    this.checkerRead = true;
    this.dirty = true;
  }

  /** The compiler node a name stands for now: a rewritten file's live one, else the program's. */
  private live(name: string): ts.SourceFile | undefined {
    return this.touched.get(name)?.compilerNode ?? this.base.get(name);
  }

  /** The bridge's generation matches the rewrites: built now when it does not. */
  private built(): void {
    if (!this.dirty) return;
    try {
      this.build();
    } catch (err) {
      // A generation that cannot be built stays unbuilt (`dirty`), so every later call would raise it again.
      if (err instanceof TypeEngineFallback) record(err.signal, true);
      throw err;
    }
  }

  private build(): void {
    const overlay: Record<string, string> = {};
    const edits: ShadowEdits = { ...this.baseEdits };
    for (const [name, { text, insertions }] of this.rewrites) {
      const shadowPath = this.layout.shadowPath(name);
      if (this.layout.isOwn(name)) {
        overlay[shadowPath] = text;
        continue;
      }
      // A vendored file a reading rewrote: the shadow's copy with the same insertions, through its edit map.
      const key = path.relative(this.bridge.shadowDir, shadowPath);
      const baseList = this.baseEdits[key];
      if (insertions === undefined || baseList === undefined) fallback('vendored_rewrite_unmapped', name);
      const copy = insertIntoShadowCopy(fs.readFileSync(shadowPath, 'utf8'), baseList, insertions);
      if (copy === 'span_unmapped') fallback('span_unmapped', name);
      overlay[shadowPath] = copy.text;
      edits[key] = copy.edits;
    }
    this.edits = edits;
    const same =
      Object.keys(overlay).length === Object.keys(this.overlay).length &&
      Object.entries(overlay).every(([k, v]) => this.overlay[k] === v);
    if (!same || this.checkerRead) {
      this.bridge.rebuild(overlay);
      this.checkerRead = false;
      this.overlay = overlay;
      this.dropOldObjects();
    }
    this.dirty = false;
  }

  /**
   * The syntactic and semantic diagnostics tsrs reports in `file`, as `fileDiagnostics` reports them on
   * TypeScript 6: starts in the file's current text, assembly diagnostics left out.
   */
  diagnostics(file: SourceFile): FileDiagnostic[] {
    const name = file.compilerNode.fileName;
    if (this.live(name) !== file.compilerNode) fallback('node_outside_program', name);
    this.built();
    const shadowPath = this.layout.shadowPath(name);
    const found = this.call<Array<[number, number]>>('@diagnostics', [shadowPath]);
    const edits = this.layout.isOwn(name) ? undefined : this.edits[path.relative(this.bridge.shadowDir, shadowPath)];
    if (!this.layout.isOwn(name) && edits === undefined) fallback('span_unmapped', name);
    return found
      .filter(([, code]) => !PROGRAM_ASSEMBLY_CODES.has(code))
      .map(([start, code]) => ({ start: edits === undefined ? start : shadowToTreePosition(edits, start), code, message: '' }));
  }

  /**
   * Forget the facade objects of generations the engine no longer keeps recipes for: the engine keeps the
   * generation before the current one (see `Engine::build`), and the map held one object per handle of every
   * generation the process built.
   */
  private dropOldObjects(): void {
    const oldest = this.bridge.generation() - 1;
    for (const h of this.objects.keys()) if (Math.floor(h / GENERATION_STEP) < oldest) this.objects.delete(h);
  }

  /** The number of facade objects held (a test reads it). */
  objectCount(): number {
    return this.objects.size;
  }

  /**
   * At a request boundary (no handle is in flight): when the engine has built `cap` programs, close it and
   * open a fresh one over the same shadow, and start the facade from that engine's first generation. The
   * next request's program is laid over it as an overlay again, so the answers are unchanged.
   */
  restartAtCap(cap = buildCap()): boolean {
    if (this.bridge.builds() < cap) return false;
    this.bridge.reopen();
    this.objects.clear();
    this.checkerRead = false;
    this.overlay = {};
    this.edits = this.baseEdits;
    // The fresh engine holds the shadow as written: the rewrites standing now are laid over it again.
    this.dirty = true;
    return true;
  }

  // ---- objects ----

  private object<T extends FacadeObject>(h: Handle, make: () => T): T {
    let o = this.objects.get(h);
    if (o === undefined) {
      o = new Proxy(make(), STRICT);
      this.objects.set(h, o);
    }
    return o as T;
  }
  type(h: Handle): ts.Type {
    return this.object(h, () => new FacadeType(this, h)) as unknown as ts.Type;
  }
  symbol(h: Handle): ts.Symbol {
    return this.object(h, () => new FacadeSymbol(this, h)) as unknown as ts.Symbol;
  }
  signature(h: Handle): ts.Signature {
    return this.object(h, () => new FacadeSignature(this, h)) as unknown as ts.Signature;
  }
  indexInfo(h: Handle): ts.IndexInfo {
    return this.object(h, () => new FacadeIndexInfo(this, h)) as unknown as ts.IndexInfo;
  }
  typeOrUndefined(v: unknown): ts.Type | undefined {
    return v === null || v === undefined ? undefined : this.type(v as Handle);
  }
  symbolOrUndefined(v: unknown): ts.Symbol | undefined {
    return v === null || v === undefined ? undefined : this.symbol(v as Handle);
  }
  types(v: unknown): ts.Type[] {
    return (v as Handle[]).map((h) => this.type(h));
  }
  symbols(v: unknown): ts.Symbol[] {
    return (v as Handle[]).map((h) => this.symbol(h));
  }

  // ---- arguments ----

  /** One argument as the bridge reads it. */
  arg(x: unknown): unknown {
    if (x === undefined || x === null) return null;
    if (typeof x !== 'object') return x;
    if (Array.isArray(x)) return x.map((v) => this.arg(v));
    if (x instanceof FacadeObject) return { h: x.handle };
    const o = x as { kind?: unknown; pos?: unknown; flags?: unknown; escapedName?: unknown; declarations?: ts.Declaration[] };
    if (typeof o.kind === 'number' && typeof o.pos === 'number') return this.nodeArg(x as ts.Node);
    // A symbol TypeScript 6's binder made (a node's `symbol`): the declaration's own symbol on tsrs.
    if (o.escapedName !== undefined && o.declarations?.[0] !== undefined) {
      return { h: this.call<Handle>('@declSymbol', [this.nodeArg(o.declarations[0])]) };
    }
    return fallback('raw_compiler_object');
  }

  /**
   * A default library node as `{l: [file name, kind, name, ordinal, part...]}`: a named declaration, the name of
   * one (`true`), or a node inside one (its kind and place among the declaration's descendants of that kind). The
   * two engines may bundle different texts of these files, so a position does not cross.
   */
  private libraryNodeArg(sf: ts.SourceFile, node: ts.Node): LibraryNodeArg {
    const index = this.libDeclarations(sf);
    const placed = (decl: ts.Node): [string, string, string, number] | undefined => {
      const name = ts.getNameOfDeclaration(decl as ts.Declaration);
      const text = name === undefined ? undefined : declarationName(name);
      if (text === undefined) return undefined;
      const ordinal = index.get(`${KIND_NAMES[decl.kind]}\0${text}`)?.indexOf(decl) ?? -1;
      return ordinal < 0 ? undefined : [path.basename(sf.fileName), KIND_NAMES[decl.kind], text, ordinal];
    };
    if (node.parent !== undefined && ts.getNameOfDeclaration(node.parent as ts.Declaration) === node) {
      const named = placed(node.parent);
      if (named) return { l: [...named, true] };
    }
    const own = placed(node);
    if (own) return { l: own };
    const kind = KIND_NAMES[node.kind];
    for (let at = node.parent; at !== undefined; at = at.parent) {
      const around = placed(at);
      if (around) return { l: [...around, kind, descendantsOfKind(at, kind).indexOf(node)] };
    }
    return fallback('library_node', `${path.basename(sf.fileName)} ${kind}`);
  }

  /** Where a file's nodes are sent to: read for every node, and fixed for a file name. */
  private readonly places = new Map<string, { library: boolean; own: boolean; shadowPath: string }>();
  private placeOf(sf: ts.SourceFile): { library: boolean; own: boolean; shadowPath: string } {
    let place = this.places.get(sf.fileName);
    if (place === undefined) {
      place = {
        library: this.program.isSourceFileDefaultLibrary(sf),
        own: this.layout.isOwn(sf.fileName),
        shadowPath: this.layout.shadowPath(sf.fileName),
      };
      this.places.set(sf.fileName, place);
    }
    return place;
  }

  /** A TypeScript 6 node as `{n: [shadow path, start, end, kind]}`, UTF-16 in the shadow's text. */
  nodeArg(node: ts.Node): { n: [string, number, number, string] } | LibraryNodeArg {
    if (node.pos < 0 || node.end < 0) fallback('synthetic_node');
    const sf = node.kind === ts.SyntaxKind.SourceFile ? (node as ts.SourceFile) : node.getSourceFile();
    if (sf === undefined) fallback('detached_node');
    if (this.live(sf.fileName) !== sf) fallback('node_outside_program');
    this.built();
    const { library, own, shadowPath } = this.placeOf(sf);
    if (library) return this.libraryNodeArg(sf, node);
    const kind = KIND_NAMES[node.kind];
    if (own) return { n: [shadowPath, node.pos, node.end, kind] };
    const edits = this.edits[path.relative(this.bridge.shadowDir, shadowPath)];
    const at = `${sf.fileName}:${node.pos}-${node.end} ${KIND_NAMES[node.kind]}`;
    if (edits === undefined) fallback('span_unmapped', at);
    // A whole file spans its edits: it is the shadow's whole file.
    if (node.kind === ts.SyntaxKind.SourceFile) {
      const grown = edits.reduce((d, e) => d + e.new_text.length - (e.orig_end - e.orig_start), 0);
      return { n: [shadowPath, node.pos, node.end + grown, KIND_NAMES[node.kind]] };
    }
    const mapped = mapNodeSpan(edits, node.pos, node.end, 'to');
    if (mapped === 'span_unmapped') fallback('span_unmapped', at);
    return { n: [shadowPath, mapped.start, mapped.end, kind] };
  }

  /** The declarations go-to-definition answers for `node` (T6, `definitions.ts`), as TypeScript 6 nodes. */
  definitions(node: ts.Node): ts.Declaration[] {
    return this.call<Array<Loc | null>>('definitions', [this.nodeArg(node)]).map((loc) => this.declaration(loc));
  }

  /**
   * The nodes go-to-implementation reaches from a declaration's name, as TypeScript 6 nodes: tsrs's own
   * language service over the bridge's program. One in a default library file TypeScript 6's program does not
   * have is left out, as its declarations are.
   */
  implementations(name: ts.Node): ts.Node[] {
    return this.call<Array<Loc | null>>('implementations', [this.nodeArg(name)])
      .filter((loc) => !this.isLibraryOnlyOnTsrs(loc))
      .map((loc) => this.declaration(loc));
  }

  /**
   * The program as this facade answers it, for code that reads a `ts.Program` and not ts-morph's project: the
   * checker is the facade's, a file is the node its text stands at now, and the rest is the origin program's.
   */
  programView(): ts.Program {
    const own: Partial<ts.Program> = {
      getTypeChecker: () => this.checker,
      getSourceFile: (name) => this.live(name),
      getSourceFiles: () => this.program.getSourceFiles().map((sf) => this.live(sf.fileName) ?? sf),
    };
    return new Proxy(this.program, { get: (target, prop) => Reflect.get(prop in own ? own : target, prop) });
  }

  /** The tripwire on this facade's program and language service (`CARRICK_TS6_TRIPWIRE`, tests). */
  guardTs6(): void {
    guardProgram(this.program, answering, tripped);
    guardLanguageService(this.project, answering, tripped);
  }

  // ---- declarations back to TypeScript 6 nodes ----

  /** True when `loc` is in a default library file TypeScript 6's program does not have. */
  isLibraryOnlyOnTsrs(loc: Loc | null): boolean {
    if (loc === null || !loc[0].startsWith('bundled:')) return false;
    return this.libraryFile(path.basename(loc[0])) === undefined;
  }

  private readonly realScanRoot: string;
  private libFiles: Map<string, ts.SourceFile> | undefined;
  private libAliases: Record<string, string[]> | undefined;

  /**
   * TypeScript 6's default library file for a tsrs one, by the `lib` names that load it: tsrs files
   * `esnext.typedarrays` under `lib.es2026.typedarrays.d.ts`, TypeScript 6 under `lib.esnext.typedarrays.d.ts`.
   */
  private libraryFile(tsrsBase: string): ts.SourceFile | undefined {
    this.libFiles ??= new Map(this.program.getSourceFiles().filter((f) => this.program.isSourceFileDefaultLibrary(f)).map((f) => [path.basename(f.fileName), f]));
    this.libAliases ??= this.call<Record<string, string[]>>('@libAliases', []);
    const own = this.libFiles.get(tsrsBase);
    if (own !== undefined) return own;
    for (const name of this.libAliases[tsrsBase] ?? []) {
      const found = this.libFiles.get(`lib.${name}.d.ts`);
      if (found !== undefined) return found;
    }
    return undefined;
  }

  /** A symbol's name; a module's is its file's path in quotes, which is the program's, not the shadow's. */
  unshadowed(name: string): string {
    return name.startsWith('"') ? `"${this.unshadow(name.slice(1))}` : name;
  }

  /** The TypeScript 6 node a declaration location names. */
  declaration(loc: Loc | null): ts.Declaration {
    if (loc === null) fallback('declaration_unplaced');
    this.built();
    const [file, start, end, kind, name, ordinal, anchorKind, sub] = loc;
    const dir = this.bridge.shadowDir;
    const own = path.join(dir, 'w') + path.sep;
    const vendored = path.join(dir, 'v');
    if (file.startsWith(own)) {
      const rel = file.slice(own.length);
      const sf = this.sourceFile([path.join(this.scanRoot, rel), path.join(this.realScanRoot, rel)]);
      return this.nodeAt(sf, start, end, kind);
    }
    if (file.startsWith(vendored + path.sep)) {
      const original = file.slice(vendored.length);
      const sf = this.sourceFile([original]);
      const edits = this.edits[path.relative(dir, file)];
      const at = `${original}:${start}-${end} ${kind}`;
      if (edits === undefined) fallback('declaration_unmapped', at);
      // A whole file spans its edits: it is TypeScript 6's whole file.
      if (kind === 'SourceFile') return sf as unknown as ts.Declaration;
      const back = mapNodeSpan(edits, start, end, 'from');
      if (back === 'span_unmapped') fallback('declaration_unmapped', at);
      return this.nodeAt(sf, back.start, back.end, kind);
    }
    // A default library file: TypeScript 6 and tsrs ship different texts, so it is found by kind, name and place.
    const base = path.basename(file);
    const sf = this.libraryFile(base);
    if (sf === undefined || name === null || ordinal === null) return fallback('declaration_outside_program', `${file} ${kind} ${name}`);
    const anchor = this.libDeclarations(sf).get(`${anchorKind ?? kind}\0${name}`)?.[ordinal];
    const found = anchor === undefined || anchorKind === null || sub === null ? anchor : descendantsOfKind(anchor, kind)[sub];
    return found === undefined ? fallback('declaration_not_found', `${base} ${kind} ${name}#${ordinal}`) : (found as ts.Declaration);
  }

  private sourceFile(candidates: string[]): ts.SourceFile {
    for (const name of candidates) {
      const sf = this.live(name);
      if (sf !== undefined) return sf;
    }
    return fallback('declaration_outside_program', candidates[0]);
  }

  private nodeAt(sf: ts.SourceFile, start: number, end: number, kind: string): ts.Declaration {
    let index = this.nodeIndex.get(sf);
    if (index === undefined) {
      index = new Map();
      const add = (n: ts.Node): void => {
        const key = `${n.pos}:${n.end}:${KIND_NAMES[n.kind]}`;
        if (!index!.has(key)) index!.set(key, n);
        // A JavaScript file's types are declared in its doc comments, which `forEachChild` leaves out.
        if (n.flags & ts.NodeFlags.JavaScriptFile) (n as ts.Node & { jsDoc?: ts.JSDoc[] }).jsDoc?.forEach(add);
        ts.forEachChild(n, add);
      };
      add(sf);
      this.nodeIndex.set(sf, index);
    }
    return (index.get(`${start}:${end}:${kind}`) as ts.Declaration | undefined) ?? fallback(`declaration_not_found:${kind}`);
  }

  private libDeclarations(sf: ts.SourceFile): Map<string, ts.Node[]> {
    let index = this.libIndex.get(sf);
    if (index === undefined) {
      index = new Map();
      const add = (n: ts.Node): void => {
        const name = (n as { symbol?: unknown }).symbol !== undefined ? ts.getNameOfDeclaration(n as ts.Declaration) : undefined;
        const text = name === undefined ? undefined : declarationName(name);
        if (text !== undefined) {
          const key = `${KIND_NAMES[n.kind]}\0${text}`;
          index!.set(key, [...(index!.get(key) ?? []), n]);
        }
        ts.forEachChild(n, add);
      };
      add(sf);
      this.libIndex.set(sf, index);
    }
    return index;
  }

  // ---- type nodes ----

  /**
   * `typeToTypeNode` as TypeScript 6 nodes: the bridge's print parsed back,
   * marked synthesized and single-line like the node builder's own, with the
   * symbol the node builder wrote on each identifier.
   */
  typeNode(text: string, ids: Array<[string, Handle | null]>): ts.TypeNode {
    const file = ts.createSourceFile('__carrick_type.ts', `type __T = ${this.inTreeForm(text)};`, ts.ScriptTarget.Latest, false, ts.ScriptKind.TS);
    const parseErrors = (file as unknown as { parseDiagnostics?: unknown[] }).parseDiagnostics ?? [];
    const alias = file.statements[0];
    if (parseErrors.length > 0 || alias === undefined || !ts.isTypeAliasDeclaration(alias)) fallback('type_node_parse');
    const node = alias.type;
    let at = 0;
    const mark = (n: ts.Node): void => {
      if (ts.isIdentifier(n)) {
        while (at < ids.length && ids[at][0] !== n.text) at++;
        if (at < ids.length) {
          const h = ids[at][1];
          if (h !== null) (n as ts.Identifier & { symbol?: ts.Symbol }).symbol = this.symbol(h);
          at++;
        }
      }
      ts.forEachChild(n, mark);
      (n as { flags: ts.NodeFlags }).flags |= ts.NodeFlags.Synthesized;
      ts.setEmitFlags(n, ts.EmitFlags.SingleLine);
      ts.setTextRange(n, { pos: -1, end: -1 });
    };
    mark(node);
    (node as { parent?: ts.Node }).parent = undefined;
    return node;
  }

  /** A print in TypeScript 6's form: the tree's paths in `import("...")`, double-quoted literals (print-form.ts). */
  inTreeForm(text: string): string {
    return printForm(text, this.unshadow);
  }

  /**
   * What `typeToStringAsDeclared(type)` prints before its length cut. The text is tsrs's own: a print the node
   * builder cuts short (`... 5 more ...`) is not a type to parse back.
   */
  printedAsDeclared(t: ts.Type): string {
    return this.inTreeForm(this.call<string>('typeText', [this.arg(t), this.formatFlags(undefined), this.scanRoot.length]));
  }

  /** The TypeScript 6 type format flags as tsrs numbers them. */
  formatFlags(flags: ts.TypeFormatFlags | undefined): number {
    return this.typeFormatFlags.toTsrs(flags ?? DEFAULT_TYPE_FORMAT);
  }
}

/** Whether `sf` is a JavaScript file that the project's options keep out of its program, though ts-morph holds it. */
function refusedFile(project: Project, sf: SourceFile): boolean {
  const { allowJs, checkJs } = project.getCompilerOptions();
  return !(allowJs ?? checkJs) && /\.[cm]?jsx?$/.test(sf.compilerNode.fileName);
}

/** The `name` a CommonJS file's `exports.name = ...` assigns, for its `exports`: TypeScript 6 gives the two one symbol. */
function assignedExport(node: ts.Node): ts.Node | undefined {
  if (!ts.isIdentifier(node) || node.text !== 'exports' || !(node.flags & ts.NodeFlags.JavaScriptFile)) return undefined;
  const access = node.parent;
  if (!ts.isPropertyAccessExpression(access) || access.expression !== node || !ts.isBinaryExpression(access.parent)) return undefined;
  const { left, operatorToken } = access.parent;
  return left === access && operatorToken.kind === ts.SyntaxKind.EqualsToken ? access.name : undefined;
}

/**
 * Whether the type `node` is read on declares the index signature `symbol` itself: not one it inherits, and not a
 * generic type with its arguments filled in (TypeScript 6 carries only named members over to either).
 */
function declaresIndex(checker: ts.TypeChecker, node: ts.Node, symbol: ts.Symbol): boolean {
  const access = ts.isPropertyAccessExpression(node) || ts.isQualifiedName(node) ? node : node.parent;
  if (!ts.isPropertyAccessExpression(access) && !ts.isQualifiedName(access)) return false;
  const receiver = checker.getTypeAtLocation(ts.isQualifiedName(access) ? access.left : access.expression);
  const { objectFlags } = receiver as ts.ObjectType;
  if (objectFlags & ts.ObjectFlags.Instantiated) return false;
  if (objectFlags & ts.ObjectFlags.Reference && (receiver as ts.TypeReference).target !== receiver) return false;
  const declared = receiver.symbol?.declarations ?? [];
  return (symbol.declarations ?? []).some((index) => declared.includes(index.parent as ts.Declaration));
}

/**
 * Whether `node` is the `a` of `interface X extends a.b.C` or `class X implements a.b.C`: an expression to
 * TypeScript 6, whose type is the namespace's, and part of a type's name to TypeScript 7, which gives it none.
 */
function namesNamespaceOfHeritage(node: ts.Node): boolean {
  if (!ts.isIdentifier(node) || !node.parent || !ts.isPropertyAccessExpression(node.parent)) return false;
  let top: ts.Node = node;
  while (ts.isPropertyAccessExpression(top.parent) && top.parent.expression === top) top = top.parent;
  const clause = top.parent.parent;
  if (top === node || !ts.isExpressionWithTypeArguments(top.parent) || !clause || !ts.isHeritageClause(clause)) return false;
  return clause.token === ts.SyntaxKind.ImplementsKeyword || ts.isInterfaceDeclaration(clause.parent);
}

/** The facade checker: the methods the census saw, and a signal for any other. */
function makeChecker(f: TsrsFacade): ts.TypeChecker {
  const a = (...xs: unknown[]): unknown[] => xs.map((x) => f.arg(x));
  const T = (h: unknown) => f.typeOrUndefined(h);
  const methods: Record<string, (...args: never[]) => unknown> = {
    getTypeAtLocation: (node: ts.Node) => {
      const namespace = namesNamespaceOfHeritage(node) ? checker.getSymbolAtLocation(node) : undefined;
      if (namespace === undefined) return f.type(f.call('getTypeAtLocation', a(node)));
      return checker.getTypeOfSymbol(namespace.flags & ts.SymbolFlags.Alias ? checker.getAliasedSymbol(namespace) : namespace);
    },
    getTypeOfSymbolAtLocation: (s: ts.Symbol, node: ts.Node) => T(f.call('getTypeOfSymbolAtLocation', a(s, node))),
    getTypeOfSymbol: (s: ts.Symbol) => f.type(f.call('getTypeOfSymbol', a(s))),
    getDeclaredTypeOfSymbol: (s: ts.Symbol) => f.type(f.call('getDeclaredTypeOfSymbol', a(s))),
    getPropertiesOfType: (t: ts.Type) => f.symbols(f.call('getPropertiesOfType', a(t))),
    getAugmentedPropertiesOfType: (t: ts.Type) => f.symbols(f.call('getAugmentedPropertiesOfType', a(t))),
    getPropertyOfType: (t: ts.Type, name: string) => f.symbolOrUndefined(f.call('getPropertyOfType', a(t, name))),
    getSignaturesOfType: (t: ts.Type, kind: ts.SignatureKind) =>
      f.call<Handle[]>('getSignaturesOfType', a(t, kind)).map((h) => f.signature(h)),
    getTypeArguments: (t: ts.TypeReference) => f.types(f.call('getTypeArguments', a(t))),
    getNonNullableType: (t: ts.Type) => f.type(f.call('getNonNullableType', a(t))),
    getResolvedSignature: (node: ts.CallLikeExpression, candidates?: unknown, argumentCount?: unknown) => {
      if (candidates !== undefined || argumentCount !== undefined) fallback('getResolvedSignature:candidates');
      return f.signature(f.call('getResolvedSignature', a(node)));
    },
    getAwaitedType: (t: ts.Type) => T(f.call('getAwaitedType', a(t))),
    getReturnTypeOfSignature: (s: ts.Signature) => f.type(f.call('getReturnTypeOfSignature', a(s))),
    // A script has no module symbol, whatever file it is: TypeScript 6 answers `undefined`.
    // A name an index signature answers (`process.env.HOME`) has the signature as its symbol, where the type itself
    // declares it: TypeScript 7 also names one the type inherits.
    getSymbolAtLocation: (asked: ts.Node) => {
      const node = assignedExport(asked) ?? asked;
      if (ts.isSourceFile(node) && !ts.isExternalModule(node)) return undefined;
      const symbol = f.symbolOrUndefined(f.call('getSymbolAtLocation', a(node)));
      return symbol?.escapedName === ts.InternalSymbolName.Index && !declaresIndex(checker, node, symbol) ? undefined : symbol;
    },
    getContextualType: (node: ts.Expression, contextFlags?: unknown) => {
      if (contextFlags !== undefined) fallback('getContextualType:contextFlags');
      return T(f.call('getContextualType', a(node)));
    },
    getBaseConstraintOfType: (t: ts.Type) => T(f.call('getBaseConstraintOfType', a(t))),
    getAliasedSymbol: (s: ts.Symbol) => f.symbol(f.call('getAliasedSymbol', a(s))),
    resolveName: (name: string, location: ts.Node | undefined, meaning: ts.SymbolFlags, excludeGlobals: boolean) =>
      f.symbolOrUndefined(f.call('resolveName', [name, f.arg(location), f.symbolFlags.toTsrs(meaning), !!excludeGlobals])),
    getExportsOfModule: (s: ts.Symbol) => f.symbols(f.call('getExportsOfModule', a(s))),
    getIndexTypeOfType: (t: ts.Type, kind: ts.IndexKind) => T(f.call('getIndexTypeOfType', a(t, kind))),
    getIndexInfosOfType: (t: ts.Type) => f.call<Handle[]>('getIndexInfosOfType', a(t)).map((h) => f.indexInfo(h)),
    getSignatureFromDeclaration: (d: ts.SignatureDeclaration) => f.signature(f.call('getSignatureFromDeclaration', a(d))),
    getShorthandAssignmentValueSymbol: (node: ts.Node | undefined) =>
      f.symbolOrUndefined(f.call('getShorthandAssignmentValueSymbol', a(node))),
    isTypeAssignableTo: (s: ts.Type, t: ts.Type) => f.call<boolean>('isTypeAssignableTo', a(s, t)),
    isArrayType: (t: ts.Type) => f.call<boolean>('isArrayType', a(t)),
    isTupleType: (t: ts.Type) => f.call<boolean>('isTupleType', a(t)),
    getUnionType: (types: ts.Type[], reduction?: number) => f.type(f.call('getUnionType', [a(...types), reduction ?? null])),
    getFullyQualifiedName: (s: ts.Symbol) => f.call<string>('getFullyQualifiedName', a(s)),
    typeToString: (t: ts.Type, enclosing?: ts.Node, flags?: ts.TypeFormatFlags) =>
      f.inTreeForm(f.call<string>('typeToString', [f.arg(t), f.arg(enclosing), f.formatFlags(flags)])),
    typeToTypeNode: (t: ts.Type, enclosing: ts.Node | undefined, flags: ts.NodeBuilderFlags | undefined, internalFlags?: number, tracker?: object) => {
      if (internalFlags) fallback('typeToTypeNode:internalFlags');
      // A tracker that only withholds the module-specifier host (print-type.ts) is passed on as a flag (the
      // patched node builder writes each module as its declaring file); a tracker with callbacks of its own
      // would expect to be called.
      if (tracker !== undefined && Object.values(tracker).some((v) => typeof v === 'function')) fallback('typeToTypeNode:tracker');
      const out = f.call<{ text: string; ids: Array<[string, Handle | null]> }>('typeToTypeNode', [
        f.arg(t),
        f.arg(enclosing),
        f.nodeBuilderFlags.toTsrs(flags ?? 0),
        // print-type.ts's tracker withholds the module-specifier host: the print names each module as its
        // declaring file, which the patched node builder does when told.
        (tracker as { moduleResolverHost?: unknown } | undefined)?.moduleResolverHost === false,
      ]);
      return f.typeNode(out.text, out.ids);
    },
  };
  const checker = new Proxy(methods, {
    get(target, prop) {
      if (typeof prop === 'symbol') return undefined;
      const m = target[prop];
      return m ?? fallback(`method:${prop}`);
    },
  }) as unknown as ts.TypeChecker;
  return checker;
}

// ---- where the facade is handed out ----

let active: TsrsFacade | undefined;
/** The facade a handed-back question set aside while it reads on TypeScript 6 (`answerQuestion`). */
let setAside: TsrsFacade | undefined;
let installed = false;

/** The TypeScript 6 programs ts-morph has handed out so far: one not in it is a build. */
const programsSeen = new WeakSet<ts.Program>();

/** The facade handed out now, if any. */
export function activeFacade(): TsrsFacade | undefined {
  return active;
}

/** The tripwire's error in the request running now: it fails the request even when the code it was thrown into catches it. */
let trip: Ts6Tripwire | undefined;
const answering = (): boolean => active !== undefined;
const tripped = (err: Ts6Tripwire): void => void (trip ??= err);

/** `run` as an unwidened pass: a TypeScript 6 program built meanwhile is counted (the engine's log line). */
export function inUnwidenedPass<T>(run: () => T): T {
  const facade = active;
  if (facade === undefined) return run();
  facade.enterPass(1);
  try {
    return run();
  } finally {
    facade.enterPass(-1);
  }
}

/**
 * Hand out `facade` in place of TypeScript 6's checker while `run` runs. The
 * ts-morph getter is wrapped once; outside `run` it answers TypeScript 6's
 * checker as before.
 */
export function withFacade<T>(facade: TsrsFacade, run: () => T): T {
  if (!installed) {
    const getter = Object.getOwnPropertyDescriptor(MorphTypeChecker.prototype, 'compilerObject')?.get;
    if (getter === undefined) fallback('ts_morph_seam_missing');
    const programGetter = Object.getOwnPropertyDescriptor(MorphProgram.prototype, 'compilerObject')?.get;
    if (programGetter === undefined) fallback('ts_morph_seam_missing');
    Object.defineProperty(MorphProgram.prototype, 'compilerObject', {
      configurable: true,
      get(this: MorphProgram) {
        const program = programGetter.call(this) as ts.Program;
        if (!programsSeen.has(program)) {
          programsSeen.add(program);
          (active ?? setAside)?.programBuilt();
        }
        if (tripwireSet()) guardProgram(program, answering, tripped);
        return program;
      },
    });
    Object.defineProperty(MorphTypeChecker.prototype, 'compilerObject', {
      configurable: true,
      get(this: MorphTypeChecker) {
        // While the facade is out, TypeScript 6's checker is never asked for: it would build a program.
        return active === undefined ? (getter.call(this) as ts.TypeChecker) : active.checker;
      },
    });
    installDefinitions(() => active, fallback);
    installed = true;
  }
  if (tripwireSet()) facade.guardTs6();
  const outer = active;
  active = facade;
  const stopListening = onFileTextReplaced((file, text, insertions) => facade.fileTextReplaced(file, text, insertions));
  try {
    facade.beginRequest();
    return run();
  } finally {
    stopListening();
    active = outer;
  }
}

/**
 * One question of the request, read by `run` on the facade. When a signal is raised while it reads (even one
 * the inference caught and carried on from), `run` reads it again with the facade set aside, on TypeScript 6,
 * so no answer that touched a signal is kept and the other questions keep their tsrs answers. `run` must keep
 * its outputs to itself until it returns: a second run replaces the first. `question` names it for the count
 * (the request item: once however many phases hand it back) or is `'reading'` for an unwidened re-read;
 * `alias` is for the test seam.
 *
 * A signal that leaves the engine unusable, raised now or before, throws it out of here: the whole request
 * answers on TypeScript 6 (`answerOnTsrs`), with no question read again on its own.
 *
 * With no facade handed out (TypeScript 6, or a question read again) it is `run`.
 */
export function answerQuestion<T>(item: object | 'reading', alias: string | undefined, run: () => T): T {
  const facade = active;
  if (facade === undefined || question !== undefined || handBacks === undefined) return run();
  const scope: { signal?: string; forced: boolean } = { forced: alias !== undefined && alias === FALLBACK_ALIAS };
  question = scope;
  let value: { ok: T } | { thrown: unknown };
  try {
    value = { ok: run() };
  } catch (err) {
    value = { thrown: err };
  } finally {
    question = undefined;
  }
  if (signalled !== undefined) throw new TypeEngineFallback(signalled);
  if (scope.signal === undefined) {
    if ('ok' in value) return value.ok;
    throw value.thrown;
  }
  if (item === 'reading') handBacks.readings += 1;
  else handBacks.questions.add(item);
  handBacks.signals.push(scope.signal);
  active = undefined;
  setAside = facade;
  try {
    return run();
  } finally {
    active = facade;
    setAside = undefined;
  }
}

/**
 * `run` with the facade handed out: its results and what it handed back question by question, or the first
 * signal that hands back the whole request. That signal wins even when the inference caught the throw and
 * carried on (a per-item `catch` would otherwise turn it into a missing answer), so no answer read on an
 * unusable engine is kept.
 */
export function answerOnTsrs<T>(
  facade: TsrsFacade,
  run: () => T
): { results: T; handedBack: HandBacks } | { signal: string; where?: string } {
  const outer = { signalled, signalledWhere, handBacks };
  trip = undefined;
  signalled = undefined;
  signalledWhere = undefined;
  const handedBack: HandBacks = { questions: new Set(), readings: 0, signals: [] };
  handBacks = handedBack;
  try {
    const results = withFacade(facade, run);
    if (trip !== undefined) throw trip;
    return signalled === undefined ? { results, handedBack } : { signal: signalled, where: signalledWhere };
  } catch (err) {
    if (trip !== undefined) throw trip;
    if (err instanceof TypeEngineFallback) return { signal: signalled ?? err.signal, where: signalledWhere };
    return { signal: `error:${err instanceof Error ? err.message.slice(0, 80) : String(err)}` };
  } finally {
    signalled = outer.signalled;
    signalledWhere = outer.signalledWhere;
    handBacks = outer.handBacks;
  }
}
