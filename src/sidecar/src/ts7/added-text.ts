/**
 * A type the compiler is asked to make, by a line of text.
 *
 * TypeScript 6's checker instantiates a type with a call's type arguments, and
 * joins types into a union, when it is asked to. TypeScript 7 does both only
 * for what a file says. So the question is written into one file, the program
 * is built again with it, and the compiler's own answer is read there:
 *
 *   function send<T>(body: T)                      // the call is send(user)
 *   function send<T, __R = { body: T }>(body: T)   // and the last type argument of it is { body: User }
 *
 * What is written is a print of the type, and a print can say something else
 * than its type: a name that means another thing where it is written, or an
 * `any` in the place of what could not be. Each name is looked up where it was
 * written and must be the symbol it was printed for, and the compiler must find
 * nothing wrong in the text. Otherwise the question is not answered
 * (`NotAnswered`).
 */

import { apiModule } from './session.js';
import { printedFrom } from './nodes.js';
import { referencesIn } from './printed-symbols.js';
import { print } from './printer.js';
import { NotAnswered, ts } from './syntax.js';
import { LayerSignature, LayerSymbol, LayerType, nativeOf, type Values } from './values.js';

const { SyntaxKind, SymbolFlags, TypeFlags } = ts;
const { NODE_LEN, NODE_OFFSET_KIND, NODE_OFFSET_POS, NODE_OFFSET_END } = apiModule('api/node/protocol.js');

/** Text put into one file, and where its nodes are among the file's own. */
export class AddedText {
  /** The file with the text in it. */
  readonly tree: any;
  readonly #first: number;
  readonly #count: number;
  /** The nodes a written member stands for, by the place it is written at. */
  readonly stands = new Map<number, any>();

  constructor(readonly file: any, readonly at: number, readonly text: string) {
    const whole = file.text.slice(0, at) + text + file.text.slice(at);
    this.tree = ts.createSourceFile(file.fileName, whole, { impliedNodeFormat: file.impliedNodeFormat }, true, file.scriptKind);
    this.#count = this.tree.nodes.length - file.nodes.length;
    const same = (index: number, moved: number): boolean => {
      const own = place(file, index);
      const now = place(this.tree, moved);
      return own.kind === now.kind && this.#moved(own.pos, now.pos) && this.#moved(own.end, now.end);
    };
    const { length } = file.nodes;
    let first = 1;
    while (first < length && same(first, first)) first += 1;
    for (let index = first; index < length; index += 1) {
      if (this.#count <= 0 || !same(index, index + this.#count)) throw new NotAnswered(`the compiler layer cannot add a type to ${file.fileName}: its other nodes change`);
    }
    this.#first = first;
  }
  /** What starts or ends where the text was put can lie on either side of it. */
  #moved = (own: number, now: number): boolean => (own <= this.at && now === own) || (own >= this.at && now === own + this.text.length);

  toAdded = (index: number): number => (index < this.#first ? index : index + this.#count);
  /** Absent for a node of the text itself. */
  fromAdded(index: number): number | undefined {
    if (index < this.#first) return index;
    return index < this.#first + this.#count ? undefined : index - this.#count;
  }
}
function place(file: any, index: number): { kind: number; pos: number; end: number } {
  const from = file._offsetNodes + index * NODE_LEN;
  return {
    kind: file.view.getUint32(from + NODE_OFFSET_KIND, true),
    pos: file.view.getInt32(from + NODE_OFFSET_POS, true),
    end: file.view.getInt32(from + NODE_OFFSET_END, true),
  };
}

/** The program a value belongs to. */
export function ownerOf(value: any): Values | undefined {
  if (value instanceof LayerType) return LayerType.owner(value);
  if (value instanceof LayerSymbol) return LayerSymbol.owner(value);
  return value instanceof LayerSignature ? LayerSignature.owner(value) : undefined;
}

/**
 * The layer's own value for one of a program with added text, where it has
 * one: what a file declares is the same in both. The engine compares symbols
 * by identity, and a type of one program cannot be asked about beside a type of
 * the other.
 */
export function homeOf(value: any, home: Values, wrap: (value: any) => any): any {
  if (value instanceof LayerSymbol) {
    const [declaration] = value.checkFlags === 0 ? value.declarations ?? [] : [];
    const own = declaration && home.checker.getSymbolOfNode(declaration);
    return own?.name === value.name && own.flags === value.flags ? own : undefined;
  }
  if (!(value instanceof LayerType)) return undefined;
  const plain = INTRINSIC[value.intrinsicName];
  if (plain) return home.wrap(home.nativeChecker[plain]());
  if (value.aliasSymbol || value.isThisType) return undefined;
  const declares = value.isTypeParameter() || (value.isClassOrInterface() && !(value.objectFlags & ts.ObjectFlags.Tuple));
  const symbol = declares ? wrap(nativeOf(value).getSymbol()) : undefined;
  return symbol && ownerOf(symbol) === home ? home.checker.getDeclaredTypeOfSymbol(symbol) : undefined;
}
const INTRINSIC: Record<string, string> = {
  string: 'getStringType',
  number: 'getNumberType',
  bigint: 'getBigIntType',
  symbol: 'getESSymbolType',
  void: 'getVoidType',
  never: 'getNeverType',
  unknown: 'getUnknownType',
};

/** A symbol the engine makes to ask for a type by (`instantiatedAtCall`): TypeScript 6's `createSymbol`. */
export class MadeSymbol {
  readonly links: { type?: any; target?: MadeSymbol; mapper?: CallMapper } = {};
  readonly declarations = undefined;
  constructor(readonly flags: number, readonly escapedName: string, readonly checkFlags = 0) {}
  get name() {
    return this.escapedName;
  }
  getName() {
    return this.escapedName;
  }
}
/** TypeScript 6's `signature.mapper`, as the engine uses one: the call whose type arguments are put in. */
export interface CallMapper {
  signature: LayerSignature;
  call: any;
}

/**
 * The engine reads an error from this question as "the call leaves the
 * parameter open", which it would then write down. So an answer the layer does
 * not have is given as a type that throws when it is read.
 */
const unanswered = (error: NotAnswered): any =>
  new Proxy(Object.create(null), {
    get() {
      throw error;
    },
  });

/** A program with added text. */
export interface TextProgram extends Values {
  /** The compiler's own tree of a file. */
  native(file: any): any;
  /** What the compiler finds wrong between two places of a file. */
  errorsIn(file: any, from: number, to: number): string[];
}

export interface TypeMaker {
  /** The type of a made symbol. */
  typeOf(symbol: MadeSymbol): any;
  /** The union of types, for a caller that last asked about `near`. */
  union(types: readonly any[], near: any): any;
}

export function typeMaker(within: Values, withText: (added: AddedText) => TextProgram): TypeMaker {
  const programs = new Map<string, { added: AddedText; program: TextProgram }>();
  const no = (why: string): NotAnswered => new NotAnswered(`the compiler layer cannot make this type: ${why}`);

  const programWith = (file: any, at: number, text: string) => {
    if (/\.[cm]?jsx?$/.test(file.fileName)) throw no(`${file.fileName} is JavaScript`);
    const key = `${file.fileName}\0${at}\0${text}`;
    let made = programs.get(key);
    if (!made) {
      const added = new AddedText(file, at, text);
      const program = withText(added);
      const [error] = program.errorsIn(file, at, at + text.length);
      if (error) throw no(`${text.trim()} is an error where it is written: ${error}`);
      programs.set(key, (made = { added, program }));
    }
    return made;
  };
  const meant = (checker: any, symbol: any): any => (symbol?.flags & SymbolFlags.Alias ? checker.getAliasedSymbol(symbol) : symbol);
  const declaredAt = (symbol: any): string => (symbol?.declarations ?? []).map((d: any) => `${d.getSourceFile().fileName} ${d.pos} ${d.kind}`).sort().join('\n');

  /** A print of each type to write down, with what its names must mean. */
  const written = (type: any, at: any) => {
    const { NoTruncation, UseAliasDefinedOutsideCurrentScope } = ts.NodeBuilderFlags;
    const as = (flags: number) => {
      const node = within.checker.typeToTypeNode(type, at, flags);
      return { node, printed: node && printedFrom.get(node)?.() };
    };
    // By its alias where that can be named there, so that the type made of it has it too.
    const named = as(NoTruncation | UseAliasDefinedOutsideCurrentScope);
    const { node, printed } = named.printed?.loose ? as(NoTruncation) : named;
    if (!printed || printed.cut) throw no('a part of it has no name to print');
    const uses = referencesIn(node).map((id) => ({ text: id.text, symbol: printed.known.get(id) }));
    const unknown = uses.find((use) => !use.symbol);
    if (unknown) throw no(`the print of it names '${unknown.text}', and not which`);
    return { node, text: print(node), uses, members: printed.members };
  };
  /** Holds the text to what its print was of, and gives its members the declarations of the ones they were printed from. */
  const checked = (prints: ReturnType<typeof written>[], nodes: any[], at: any, { added, program }: { added: AddedText; program: TextProgram }) => {
    prints.forEach(({ node, uses, members }, i) => {
      const ids = referencesIn(nodes[i]);
      const wrong = uses.findIndex((use, n) => {
        const found = meant(program.checker, program.wrap(program.nativeChecker.getSymbolAtLocation(inProgram(program, added, ids[n]))));
        const own = meant(within.checker, use.symbol);
        if (ids[n]?.text !== use.text || !found) return true;
        // The type's own parameters (`infer I`, `<U>`) are declared again in the text, and nothing else is.
        if (!found.declarations) return !(own.flags & SymbolFlags.TypeParameter) || surrounds(own, at);
        return found !== own && declaredAt(found) !== declaredAt(own);
      });
      if (wrong >= 0 || ids.length !== uses.length) throw no(`'${uses[wrong]?.text}' means something else where it is written`);
      const pair = (one: any, other: any): void => {
        const property = members.get(one.name);
        if (property?.valueDeclaration) added.stands.set(other.index, property.valueDeclaration);
        const [ones, others] = [childrenOf(one), childrenOf(other)];
        if (ones.length === others.length) ones.forEach((child, n) => pair(child, others[n]));
      };
      pair(node, nodes[i]);
    });
  };
  const inProgram = (program: TextProgram, added: AddedText, node: any): any => node && program.native(added.file).getOrCreateNodeAtIndex(node.index);
  /** The node of the text that starts at `pos` and is written as `text`. */
  const nodeAt = (tree: any, pos: number, text: string): any => {
    const find = (node: any): any => {
      if (node.getStart(tree) === pos && node.end === pos + text.length && node.kind !== SyntaxKind.SyntaxList) return node;
      return node.forEachChild((child: any) => (child.pos <= pos && child.end >= pos + text.length ? find(child) : undefined));
    };
    return find(tree);
  };
  const freeName = (file: any): string => {
    let name = '__R';
    while (file.text.includes(name)) name += '_';
    return name;
  };

  /** Where a type parameter can be added to what a call reaches: its last place, as `<…>` of its own where there is none. */
  const listOf = (declaration: any): { at: number; open: string; close: string } => {
    const holder = declaration.kind === SyntaxKind.Constructor ? declaration.parent : declaration;
    const file = holder.getSourceFile();
    if (holder.typeParameters?.length > 0) {
      const last = holder.typeParameters.at(-1);
      return { at: last.end, open: ', ', close: '' };
    }
    const open = { open: '<', close: '>' };
    if (ts.isClassDeclaration(holder) || ts.isClassExpression(holder)) {
      if (holder.name) return { at: holder.name.end, ...open };
      throw no('the class it is for has no name');
    }
    const from = holder.name?.end ?? holder.getStart(file);
    const paren = file.text.indexOf('(', from);
    const between = file.text.slice(from, paren);
    if (paren < 0 || paren > (holder.parameters[0]?.pos ?? holder.body.pos) || /[/`'"=]/.test(between)) throw no('the function it is for has no list of parameters');
    return { at: paren, ...open };
  };

  const instantiate = (type: any, { signature, call }: CallMapper): any => {
    const native = nativeOf(signature);
    const own = native.getTypeArguments().map((each: any) => within.wrap(each));
    const declared = signature.target?.typeParameters ?? [];
    const nth = declared.indexOf(type);
    if (nth >= 0 && nth < own.length) return own[nth];
    const declaration = signature.getDeclaration();
    const file = declaration.getSourceFile();
    const print = written(type, declaration);
    const list = listOf(declaration);
    const head = `${list.open}${freeName(file)} = `;
    const made = programWith(file, list.at, head + print.text + list.close);
    checked([print], [nodeAt(made.added.tree, list.at + head.length, print.text)], declaration, made);
    const { program } = made;
    const resolved = program.nativeChecker.getResolvedSignature(program.unwrap(call));
    const given = resolved?.getTypeArguments() ?? [];
    // The call must be read as it was: the same arguments, and the one that was added.
    const said = (checker: any, types: any[]) => types.map((each) => checker.typeToString(each, undefined, ts.TypeFormatFlags.NoTruncation)).join('\n');
    if (given.length === 0 || said(program.nativeChecker, given.slice(0, -1)) !== said(within.nativeChecker, native.getTypeArguments())) {
      throw no('the call is read another way with a type parameter added');
    }
    return program.wrap(given.at(-1));
  };

  return {
    typeOf(symbol) {
      const { type, target, mapper } = symbol.links;
      if (!target) return type;
      try {
        return instantiate(target.links.type, mapper!);
      } catch (error) {
        if (error instanceof NotAnswered) return unanswered(error);
        throw error;
      }
    },
    union(types, near) {
      const parts = [...new Set(types.flatMap((type) => (type.isUnion() ? [type, ...type.types] : [type])))].filter((type) => !(type.flags & TypeFlags.Never));
      const has = (type: any, part: any) => type === part || !!type.types?.includes(part);
      const held = parts.find((type) => (type.isUnion() || parts.length === 1) && parts.every((part) => has(type, part) || (part.isUnion() && part.types.every((each: any) => has(type, each)))));
      if (held) return held;
      const empty = parts.filter((type) => type.flags & (TypeFlags.Null | TypeFlags.Undefined));
      const rest = types.filter((type) => !(type.flags & (TypeFlags.Null | TypeFlags.Undefined | TypeFlags.Never)));
      // `undefined | T`, also where T holds a null or undefined of its own: those it was given are asked for.
      const given = empty.filter((type) => types.includes(type));
      if (new Set(rest).size === 1 && given.length > 0) {
        return within.wrap(within.nativeChecker.getNullableType(within.unwrap(rest[0]), given.reduce((flags, type) => flags | type.flags, 0)));
      }
      if (!near) throw no('a union of it is asked for at no place');
      const file = near.getSourceFile();
      let statement = near;
      while (statement.parent && !(statement.parent.statements && ts.isStatement(statement))) statement = statement.parent;
      if (!statement.parent) throw no('the place it is asked for is in no statement');
      const prints = types.map((type) => written(type, statement));
      // On a line of its own, so that a statement before it with no semicolon still ends there.
      const at = statement.pos;
      const head = `\nlet ${freeName(file)}: `;
      const texts = prints.map((each) => `(${each.text})`);
      const made = programWith(file, at, `${head}${texts.join(' | ')};`);
      const starts = texts.map((_, i) => at + head.length + texts.slice(0, i).join(' | ').length + (i > 0 ? 3 : 0) + 1);
      const { tree } = made.added;
      checked(prints, prints.map((each, i) => nodeAt(tree, starts[i], each.text)), statement, made);
      const whole = nodeAt(tree, at + head.length, texts.join(' | '));
      return made.program.wrap(made.program.nativeChecker.getTypeFromTypeNode(inProgram(made.program, made.added, whole)));
    },
  };
}
/** Whether a type parameter is one of a declaration `node` is, or is in. */
function surrounds(parameter: any, node: any): boolean {
  const holders = new Set((parameter.declarations ?? []).map((d: any) => d.parent));
  for (let at = node; at; at = at.parent) if (holders.has(at)) return true;
  return false;
}
function childrenOf(node: any): any[] {
  const children: any[] = [];
  node.forEachChild((child: any) => void children.push(child));
  return children;
}
