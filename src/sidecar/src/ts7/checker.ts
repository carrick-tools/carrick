/**
 * The type checker of one program.
 *
 * Asking it is a round trip to the compiler's process, so (L-5):
 * - each question is put once: a program never changes, so its answer is kept
 *   for as long as the program;
 * - a walk over a file is seen by its questions, and the rest of that file is
 *   then asked for in one request. Nothing in it depends on an earlier answer.
 */

import { MadeSymbol, ownerOf, typeMaker, type AddedText } from './added-text.js';
import { compiler, CompilerStopped } from './session.js';
import { printAll } from './printer.js';
import { namesIn, trackedIn, writtenName } from './printed-symbols.js';
import { printedFrom } from './nodes.js';
import { NotAnswered, ts } from './syntax.js';
import { LayerType, type Values } from './values.js';

const { SyntaxKind, TypeFlags, ObjectFlags } = ts;

/** How many single questions about one file say that it is being walked. */
const WALK = 8;
/** The most questions one request carries. */
const IN_ONE = 512;

/** Members the engine looked for and the layer does not have. Each is an answer it did without. */
export const lacking = new Set<string>();

/** A name for a question's argument: an object by identity, anything else by value. */
const ids = new WeakMap<object, number>();
let lastId = 0;
function idOf(argument: unknown): string {
  if ((typeof argument !== 'object' && typeof argument !== 'function') || argument === null) {
    return `${typeof argument} ${String(argument)}`;
  }
  let id = ids.get(argument);
  if (id === undefined) ids.set(argument, (id = ++lastId));
  return `#${id}`;
}

/** What a walk asks of a name, a member access or a call. */
const READ: Record<string, (node: any) => boolean> = {
  getSymbolAtLocation: (node) => node.kind === SyntaxKind.Identifier,
  getTypeAtLocation: (node) =>
    node.kind === SyntaxKind.Identifier ||
    node.kind === SyntaxKind.PropertyAccessExpression ||
    node.kind === SyntaxKind.CallExpression,
};

/**
 * `question` about a node, kept by node. Once `WALK` nodes of a file have been
 * asked about, every node of it the question is usually put to goes in one
 * request. A request the compiler refuses is put again node by node, so one
 * place it fails at costs that place and not the file.
 */
function aboutNodes(native: any, within: Values, question: string, one: (node: any) => any, onBatch: (answers: any[]) => void) {
  const answers = new Map<any, any>();
  const singles = new Map<any, number>();
  const askFile = (file: any) => {
    const nodes: any[] = [];
    const visit = (node: any) => {
      if (READ[question](node) && !answers.has(node)) nodes.push(node);
      node.forEachChild(visit);
    };
    visit(file);
    const given: any[] = [];
    for (let from = 0; from < nodes.length; from += IN_ONE) {
      const part = nodes.slice(from, from + IN_ONE);
      try {
        native[question](within.unwrap(part)).forEach((answer: any, i: number) => {
          const wrapped = within.wrap(answer);
          answers.set(part[i], wrapped);
          given.push(wrapped);
        });
      } catch (error) {
        if (error instanceof CompilerStopped) throw error;
        // Left for the single question each place puts when it is reached.
      }
    }
    onBatch(given);
  };
  return (node: any) => {
    if (answers.has(node)) return answers.get(node);
    const file = READ[question](node) ? node.getSourceFile() : undefined;
    if (file) {
      const put = (singles.get(file) ?? 0) + 1;
      singles.set(file, put);
      if (put === WALK) askFile(file);
      if (answers.has(node)) return answers.get(node);
    }
    const answer = one(node);
    answers.set(node, answer);
    return answer;
  };
}

/**
 * A built type's text literals in double quotes, as TypeScript 6 writes them.
 * Its 7 keeps the quotes of the source the literal was read from. A member's
 * name keeps its own in both.
 */
function inDoubleQuotes(node: any): any {
  const visit = (at: any) => {
    if (at.kind === SyntaxKind.LiteralType && at.literal.kind === SyntaxKind.StringLiteral) {
      Object.defineProperty(at.literal, 'tokenFlags', { value: at.literal.tokenFlags & ~ts.TokenFlags.SingleQuote });
    }
    at.forEachChild?.(visit);
  };
  if (node) visit(node);
  return node;
}
/**
 * The same for a type already printed: a quoted name follows what opens or
 * parts members, and a `}` that ends a template literal type's `${` is read on
 * as the template.
 */
function textInDoubleQuotes(text: string): string {
  if (!text.includes("'")) return text;
  const scanner = ts.createScanner(ts.ScriptTarget.Latest, false, ts.LanguageVariant.Standard, text);
  const beforeName = new Set([SyntaxKind.OpenBraceToken, SyntaxKind.SemicolonToken, SyntaxKind.ReadonlyKeyword, SyntaxKind.GetKeyword, SyntaxKind.SetKeyword]);
  /** What each open brace opened. */
  const open: ('template' | 'members')[] = [];
  let written = '';
  let last: number | undefined;
  for (let token = scanner.scan(); token !== SyntaxKind.EndOfFile; token = scanner.scan()) {
    const opened = token === SyntaxKind.CloseBraceToken ? open.pop() : undefined;
    if (opened === 'template') token = scanner.reScanTemplateToken(false);
    if (token === SyntaxKind.TemplateHead || token === SyntaxKind.TemplateMiddle) open.push('template');
    else if (token === SyntaxKind.OpenBraceToken) open.push('members');
    const part = scanner.getTokenText();
    const turns = token === SyntaxKind.StringLiteral && part.startsWith("'") && !beforeName.has(last);
    // The text is escaped already, but for the quote.
    written += turns ? `"${part.slice(1, -1).replace(/\\'/g, "'").replace(/"/g, '\\"')}"` : part;
    if (token !== SyntaxKind.WhitespaceTrivia && token !== SyntaxKind.NewLineTrivia) last = token;
  }
  return written;
}

/** TypeScript 6's `SymbolTracker`, as far as the engine fills one in. */
interface Tracker {
  moduleResolverHost?: unknown;
  trackSymbol?(symbol: any, at: any, meaning: number): boolean;
}

const leftmost = (name: any): string | undefined => (name?.left ? leftmost(name.left) : name?.text);

export function createChecker(native: any, within: Values, program: { fileId(file: any): string; roots: readonly string[]; declaringFile(specifier: string, from: any, name: string | undefined): string | undefined; withText(added: AddedText): any }): any {
  const { wrap, unwrap } = within;
  /** Types a walk was just given and has not printed: the next print asks for all of them. */
  let unprinted: LayerType[] = [];
  let prints = 0;
  const printed = new Map<string, any>();
  const printKey = (type: LayerType, flags: unknown, at: unknown) => `${type.id} ${flags} ${at ? idOf(at) : ''}`;
  /** What a tree says of its names is worked out when one is first asked for. */
  const keepPrint = (type: LayerType, at: any, node: any): any => {
    let names: ReturnType<typeof namesIn> | undefined;
    if (node) printedFrom.set(node, () => (names ??= namesIn(node, type, at, within)));
    return node;
  };
  const toNodes = (types: LayerType[], flags: number | undefined) => {
    for (let from = 0; from < types.length; from += IN_ONE) {
      const part = types.slice(from, from + IN_ONE);
      try {
        const nodes = compiler().batch(...part.map((type) => native.typeToTypeNode.gen(unwrap(type), undefined, flags))) as any[];
        nodes.forEach((node, i) => printed.set(printKey(part[i], flags, undefined), keepPrint(part[i], undefined, node)));
        printAll(nodes.filter(Boolean));
      } catch (error) {
        if (error instanceof CompilerStopped) throw error;
      }
    }
  };

  /**
   * A built node with each module it names written as the file that declares
   * it. TypeScript 7 takes no tracker to say so, and writes a specifier that
   * `from` would import the module by; resolving it there gives the file back.
   */
  const byDeclaringFile = (node: any, from: any): any => {
    const visit = (at: any): any => {
      const visited = ts.visitEachChild(at, visit);
      const specifier = visited.kind === SyntaxKind.ImportType && visited.argument?.literal?.text;
      const file = specifier && program.declaringFile(specifier, from, leftmost(visited.qualifier));
      if (!file) return visited;
      const argument = ts.factory.createLiteralTypeNode(ts.factory.createStringLiteral(file));
      return ts.factory.updateImportTypeNode(visited, argument, visited.attributes, visited.qualifier, visited.typeArguments);
    };
    return node && visit(node);
  };

  const answered: Record<string, (...args: any[]) => any> = {
    getRootFileNames: () => program.roots,
    getSymbolAtLocation: aboutNodes(
      native,
      within,
      'getSymbolAtLocation',
      (node) =>
        wrap(node.kind === SyntaxKind.SourceFile ? native.getSymbolOfSourceFile(program.fileId(node)) : native.getSymbolAtLocation(unwrap(node))),
      () => {}
    ),
    getTypeAtLocation: aboutNodes(native, within, 'getTypeAtLocation', (node) => wrap(native.getTypeAtLocation(unwrap(node))), (types) => {
      unprinted = [...new Set([...unprinted, ...types.filter((type) => type instanceof LayerType)])];
    }),
    typeToTypeNode: (type: LayerType, at?: any, flags?: number, internal?: number, tracker?: Tracker) => {
      if (tracker?.trackSymbol) {
        const { moduleResolverHost } = tracker;
        const node = answered.typeToTypeNode(type, at, flags, internal, { moduleResolverHost });
        const names = printedFrom.get(answered.typeToTypeNode(type, at, flags))?.().names ?? new Map();
        for (const { symbol, meaning } of trackedIn(names)) tracker.trackSymbol(symbol, at, meaning);
        return node;
      }
      // The engine's way to ask for modules by their declaring file (`print-type.ts`).
      if (at && tracker?.moduleResolverHost === false) {
        const asked = `${printKey(type, flags, at)} declared`;
        if (!printed.has(asked)) printed.set(asked, byDeclaringFile(answered.typeToTypeNode(type, at, flags), at.getSourceFile()));
        return printed.get(asked);
      }
      const key = printKey(type, flags, at);
      if (printed.has(key)) return printed.get(key);
      if (!at && (prints += 1) > WALK && unprinted.length > 0) {
        const wanted = unprinted.filter((other) => !printed.has(printKey(other, flags, undefined)));
        unprinted = [];
        toNodes([...new Set([type, ...wanted])], flags);
        if (printed.has(key)) return printed.get(key);
      }
      const node = keepPrint(type, at, inDoubleQuotes(native.typeToTypeNode(unwrap(type), unwrap(at), flags)));
      printed.set(key, node);
      return node;
    },
    typeToString: (type: LayerType, at?: any, flags?: number) => textInDoubleQuotes(native.typeToString(unwrap(type), unwrap(at), flags)),
    // The compiler fails on a type that is no reference.
    getTypeArguments: (type: LayerType) =>
      type.objectFlags & ObjectFlags.Reference ? wrap(native.getTypeArguments(unwrap(type))) : [],
    getIndexInfoOfType: (type: LayerType, kind: number) => {
      const key = kind === ts.IndexKind.Number ? TypeFlags.Number : TypeFlags.String;
      return wrap(unwrap(type).getIndexInfos().find((info: any) => info.keyType.flags & key));
    },
    getAugmentedPropertiesOfType: (type: LayerType) => type.getApparentProperties(),
    getPropertyOfType: (type: LayerType, name: string) => type.getProperty(name),
    getPromisedTypeOfPromise: (type: LayerType) => {
      const awaited = wrap(native.getAwaitedType(unwrap(type)));
      return awaited === type ? undefined : awaited;
    },
    /** Whether some name or `import()` type at `at` reaches the symbol: 0 for yes, as TypeScript 6 says it. */
    isSymbolAccessible: (symbol: any, at: any, meaning: number) => ({ accessibility: !at || isReached(symbol, at, meaning) ? 0 : 1 }),
    resolveName: (name: string, at: any, meaning: number, excludeGlobals: boolean) => {
      const from = at?.kind === SyntaxKind.SourceFile ? { document: program.fileId(at), position: at.end } : unwrap(at);
      return wrap(native.resolveName(name, meaning, from, excludeGlobals));
    },
  };
  const aliased = (symbol: any): any => (symbol.flags & ts.SymbolFlags.Alias ? answered.getAliasedSymbol(symbol) : symbol);
  answered.getAliasedSymbol = (symbol: any) => wrap(native.getAliasedSymbol(unwrap(symbol)));
  const exportsOf = (module: any): any[] => wrap(native.getExportsOfModule(unwrap(module)));
  const isModule = (symbol: any): boolean => !!symbol.declarations?.some((d: any) => d.kind === SyntaxKind.SourceFile || (d.kind === SyntaxKind.ModuleDeclaration && d.name.kind === SyntaxKind.StringLiteral));
  const isReached = (symbol: any, at: any, meaning: number): boolean => {
    const named = answered.resolveName(writtenName(symbol), at, meaning | ts.SymbolFlags.Alias, false);
    if (named && aliased(named) === aliased(symbol)) return true;
    if (isModule(symbol)) return true;
    if (symbol.flags & ts.SymbolFlags.TypeParameter) return false;
    const { parent } = symbol;
    if (parent) return exportsOf(parent).some((each) => each === symbol) && isReached(parent, at, ts.SymbolFlags.Namespace);
    // Declared without `export`, and exported by a line of its own.
    return !!symbol.declarations?.some((d: any) => {
      const module = d.parent?.kind === SyntaxKind.SourceFile && answered.getSymbolAtLocation(d.parent);
      return module && exportsOf(module).some((each) => aliased(each) === symbol);
    });
  };
  /** Answered above with an order or a batch of their own, so not kept a second time. */
  const keepsItsOwn = new Set(['getSymbolAtLocation', 'getTypeAtLocation', 'typeToTypeNode', 'getPropertyOfType', 'getAugmentedPropertiesOfType']);
  const once = (put: (...args: any[]) => any) => {
    const kept = new Map<string, any>();
    return (...args: any[]) => {
      const key = args.map(idOf).join(' ');
      if (!kept.has(key)) kept.set(key, put(...args));
      return kept.get(key);
    };
  };
  for (const name of Object.keys(answered)) if (!keepsItsOwn.has(name)) answered[name] = once(answered[name]);

  // ---- types the compiler has no question for

  answered.getResolvedSignature = once((call: any, ...rest: unknown[]) => {
    const signature = wrap(native.getResolvedSignature(unwrap(call), ...rest.map(unwrap)));
    if (signature && !signature.mapper && signature.target) signature.mapper = { signature, call };
    return signature;
  });
  /** The place last asked about: where a type that is made of those answers is written. */
  let near: any;
  const maker = typeMaker(within, program.withText);
  answered.createSymbol = (flags: number, name: string, checkFlags?: number) => new MadeSymbol(flags, name, checkFlags);
  answered.getUnionType = (types: LayerType[]) => maker.union(types, near);
  for (const name of ['getTypeOfSymbol', 'getTypeOfSymbolAtLocation']) {
    const ofDeclared = once((...args) => wrap(native[name](...args.map(unwrap))));
    answered[name] = (symbol: any, at?: any) => {
      if (symbol instanceof MadeSymbol) return maker.typeOf(symbol);
      near = at ?? near;
      return at ? ofDeclared(symbol, at) : ofDeclared(symbol);
    };
  }
  const { getTypeAtLocation } = answered;
  answered.getTypeAtLocation = (node: any) => getTypeAtLocation((near = node));
  /** A type made in another program is asked about there. */
  const whereItIs = (name: string, put: (...args: any[]) => any) => (...args: any[]) => {
    const owners = new Set(args.flat().map(ownerOf).filter(Boolean));
    if (owners.size > 1) throw new NotAnswered(`the compiler layer does not answer checker.${name} about a type it made and one of the program`);
    const [owner] = owners;
    return owner && owner !== within ? owner.checker[name](...args) : put(...args);
  };
  for (const name of Object.keys(answered)) answered[name] = whereItIs(name, answered[name]);

  return new Proxy(answered, {
    get(known, name) {
      if (typeof name !== 'string' || name in known) return known[name as string];
      if (typeof native[name] !== 'function') {
        lacking.add(`checker.${name}`);
        return undefined;
      }
      return (known[name] = whereItIs(name, once((...args) => wrap(native[name](...args.map(unwrap))))));
    },
  });
}

