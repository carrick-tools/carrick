/**
 * The type checker of one program.
 *
 * Asking it is a round trip to the compiler's process, so (L-5):
 * - each question is put once: a program never changes, so its answer is kept
 *   for as long as the program;
 * - a walk over a file is seen by its questions, and the rest of that file is
 *   then asked for in one request. Nothing in it depends on an earlier answer.
 */

import * as fs from 'node:fs';
import * as path from 'node:path';
import { MadeSymbol, ownerOf, typeMaker, type AddedText } from './added-text.js';
import { compiler, CompilerStopped } from './session.js';
import { printAll } from './printer.js';
import { assignedExport, exportsWhole, firstModule, isNamespaceOfHeritage, isOwnIndex, standsForValue } from './names.js';
import { namesIn, trackedIn, writtenName } from './printed-symbols.js';
import { commaAfter, printedFrom } from './nodes.js';
import { NotAnswered, ts } from './syntax.js';
import { LayerSymbol, LayerType, type Values } from './values.js';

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
 * asked about, the next nodes the question is usually put to go in the same
 * request: as many as one carries, and no more, for a generated file holds a
 * hundred thousand and a walk may want one function of it. Where the compiler
 * refuses a request, each place in it is asked about by itself when it is
 * reached, so a place it fails at costs that place and not the others.
 */
function aboutNodes(native: any, within: Values, question: string, one: (node: any) => any, onBatch: (answers: any[]) => void) {
  const answers = new Map<any, any>();
  const singles = new Map<any, number>();
  const refused = new Set<any>();
  /** The nodes of a walked file the question is put to, in their order, and where each is in it. */
  const walked = new Map<any, { nodes: any[]; at: Map<any, number> }>();
  const nodesOf = (file: any) => {
    let found = walked.get(file);
    if (!found) {
      const nodes: any[] = [];
      const visit = (node: any) => {
        if (READ[question](node)) nodes.push(node);
        node.forEachChild(visit);
      };
      visit(file);
      walked.set(file, (found = { nodes, at: new Map(nodes.map((node, i) => [node, i])) }));
    }
    return found;
  };
  const askFrom = (node: any, file: any) => {
    const { nodes, at } = nodesOf(file);
    const part: any[] = [];
    for (let i = at.get(node) ?? nodes.length; i < nodes.length && part.length < IN_ONE; i += 1) {
      if (!answers.has(nodes[i]) && !refused.has(nodes[i])) part.push(nodes[i]);
    }
    if (part.length === 0) return;
    try {
      const given = native[question](within.unwrap(part)).map(within.wrap);
      part.forEach((each, i) => answers.set(each, given[i]));
      onBatch(given);
    } catch (error) {
      if (error instanceof CompilerStopped) throw error;
      for (const each of part) refused.add(each);
    }
  };
  return (node: any) => {
    if (answers.has(node)) return answers.get(node);
    const file = READ[question](node) ? node.getSourceFile() : undefined;
    if (file) {
      const put = (singles.get(file) ?? 0) + 1;
      singles.set(file, put);
      if (put >= WALK && !refused.has(node)) askFrom(node, file);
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
/** The binding patterns in a tree, in the order it prints them. */
function patternsIn(node: any): any[] {
  const found: any[] = [];
  const visit = (at: any) => {
    if (at.kind === SyntaxKind.ObjectBindingPattern || at.kind === SyntaxKind.ArrayBindingPattern) found.push(at);
    at.forEachChild?.(visit);
  };
  if (node) visit(node);
  return found;
}
/** The names a pattern binds, as one text to compare two patterns by. */
const namesOfPattern = (pattern: any): string => pattern.elements.map((each: any) => (each.name?.kind === SyntaxKind.Identifier ? each.name.text : '')).join(',');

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

const leftmost = (name: any): any => (name?.left ? leftmost(name.left) : name);
/** A file as a printed type names it: without its extension. */
export const asModule = (file: string): string => file.replace(/(\.d)?\.[cm]?tsx?$/, '');
/**
 * Whether a bare specifier names a workspace package: the nearest `node_modules/<name>` above `from`
 * is a link whose real folder lies outside every `node_modules` folder. An installed package is not
 * one, even where the install links it (pnpm links each into its store under `node_modules/.pnpm`).
 * `known` keeps the answer for each package and starting folder.
 */
const isLinkedPackage = (specifier: string, from: string, known: Map<string, boolean>): boolean => {
  if (/^(\.|\/|[A-Za-z]:)/.test(specifier)) return false;
  const parts = specifier.split('/');
  const name = specifier.startsWith('@') ? parts.slice(0, 2).join('/') : parts[0];
  const start = path.dirname(from);
  const key = `${name}\0${start}`;
  const kept = known.get(key);
  if (kept !== undefined) return kept;
  let answer = false;
  for (let dir = start; ; dir = path.dirname(dir)) {
    const place = path.join(dir, 'node_modules', name);
    const found = fs.lstatSync(place, { throwIfNoEntry: false });
    if (found) {
      try {
        answer = found.isSymbolicLink() && !/(^|[\\/])node_modules[\\/]/.test(fs.realpathSync(place));
      } catch {
        // A link that leads nowhere is no package.
      }
      break;
    }
    if (path.dirname(dir) === dir) break;
  }
  known.set(key, answer);
  return answer;
};

/** The file a symbol is declared in, as a module. Absent for what an ambient module declares. */
const fileOf = (symbol: any): string | undefined => {
  const file = symbol?.declarations?.[0]?.getSourceFile();
  return file?.externalModuleIndicator ? asModule(file.fileName) : undefined;
};

export function createChecker(native: any, within: Values, program: { fileId(file: any): string; roots: readonly string[]; declaringFile(specifier: string, from: any, name: string | undefined): string | undefined; fileSpecifier(specifier: string, from: any, name: string | undefined, declared: string | undefined): string | undefined; withText(added: AddedText): any; successor(): Values | undefined }): any {
  const { wrap, unwrap } = within;
  /** Types a walk was just given and has not printed: the next print asks for all of them. */
  let unprinted: LayerType[] = [];
  let prints = 0;
  const printed = new Map<string, any>();
  const linkedKnown = new Map<string, boolean>();
  const printKey = (type: LayerType, flags: unknown, at: unknown) => `${type.id} ${flags} ${at ? idOf(at) : ''}`;
  /** What a tree says of its names is worked out when one is first asked for. */
  const keepPrint = (type: LayerType, at: any, node: any): any => {
    let names: ReturnType<typeof namesIn> | undefined;
    if (node) printedFrom.set(node, () => (names ??= namesIn(node, type, at, within)));
    return node;
  };
  /**
   * `node`, the build of `type`, with each pattern its declaration ends with a
   * comma marked to print with it (`commaAfter`). The built nodes carry no
   * sign of the comma; TypeScript 7's own print of the type does, and its
   * patterns, parsed, are the tree's in the same order. Left unmarked unless
   * the two lists name the same names.
   */
  const commas = (type: LayerType, at: any, flags: number | undefined, node: any): any => {
    const built = patternsIn(node);
    if (built.length === 0) return node;
    const text = native.typeToString(unwrap(type), unwrap(at), ((flags ?? 0) & ts.TypeFormatFlags.NodeBuilderFlagsMask) | ts.TypeFormatFlags.NoTruncation);
    const parsed = patternsIn(ts.createSourceFile('pattern.ts', `type Printed = ${text};`).statements[0]);
    if (parsed.length !== built.length || parsed.some((each, i) => namesOfPattern(each) !== namesOfPattern(built[i]))) return node;
    parsed.forEach((each, i) => each.elements.hasTrailingComma && commaAfter.add(built[i]));
    return node;
  };
  const toNodes = (types: LayerType[], flags: number | undefined) => {
    for (let from = 0; from < types.length; from += IN_ONE) {
      const part = types.slice(from, from + IN_ONE);
      try {
        const nodes = compiler().batch(...part.map((type) => native.typeToTypeNode.gen(unwrap(type), undefined, flags))) as any[];
        nodes.forEach((node, i) => printed.set(printKey(part[i], flags, undefined), keepPrint(part[i], undefined, commas(part[i], undefined, flags, node))));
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
   * A specifier made for a place no file of the project is in (`program-files.ts`
   * gives some files a folder of their own), or that the project's own resolver
   * does not take, leads nowhere. The name after it still says what it is of.
   */
  const byDeclaringFile = (node: any, from: any): any => {
    const visit = (at: any): any => {
      const visited = ts.visitEachChild(at, visit);
      const specifier = visited.kind === SyntaxKind.ImportType && visited.argument?.literal?.text;
      const file = specifier && (program.declaringFile(specifier, from, leftmost(visited.qualifier)?.text) ?? fileOf(printedFrom.get(node)?.().known.get(leftmost(at.qualifier) ?? at)));
      if (!file) return visited;
      const argument = ts.factory.createLiteralTypeNode(ts.factory.createStringLiteral(file));
      return ts.factory.updateImportTypeNode(visited, argument, visited.attributes, visited.qualifier, visited.typeArguments);
    };
    return node && visit(node);
  };
  /**
   * A built node with each workspace package it names through an install's link
   * written as TypeScript 6 writes it: the path from `from` to the file that
   * declares it. The stub pins installed packages only, so the package's own
   * specifier would dangle there; the path brings that file into the emit. A
   * module with no such path keeps the compiler's specifier, which the
   * capture's self-check then reports.
   */
  const linkedByPath = (node: any, from: any): any => {
    const visit = (at: any): any => {
      const visited = ts.visitEachChild(at, visit);
      const specifier = visited.kind === SyntaxKind.ImportType && visited.argument?.literal?.text;
      if (!specifier || !isLinkedPackage(specifier, program.fileId(from), linkedKnown)) return visited;
      const declared = printedFrom.get(node)?.().known.get(leftmost(at.qualifier) ?? at)?.declarations?.[0]?.getSourceFile();
      const written = program.fileSpecifier(specifier, from, leftmost(visited.qualifier)?.text, declared?.externalModuleIndicator ? declared.fileName : undefined);
      if (!written) return visited;
      const argument = ts.factory.createLiteralTypeNode(ts.factory.createStringLiteral(written));
      return ts.factory.updateImportTypeNode(visited, argument, visited.attributes, visited.qualifier, visited.typeArguments);
    };
    return node && visit(node);
  };

  /** What TypeScript 7 itself says of a place: `names.ts` says where TypeScript 6 says another thing. */
  const symbolAt = aboutNodes(native, within, 'getSymbolAtLocation', (node) => wrap(native.getSymbolAtLocation(unwrap(node))), () => {});
  const typeAt = aboutNodes(native, within, 'getTypeAtLocation', (node) => wrap(native.getTypeAtLocation(unwrap(node))), (types) => {
    unprinted = [...new Set([...unprinted, ...types.filter((type) => type instanceof LayerType)])];
  });
  /** A file's own symbol, whatever kind of module it is. */
  const moduleOf = (file: any): any => wrap(native.getSymbolOfSourceFile(program.fileId(file)));
  /** A symbol, or the value a name of `module.exports = { name }` stands for, read from anywhere but `at` that name. */
  const valueNamed = (symbol: any, at?: any): any => {
    // Its kind is known without reading the file it is declared in.
    if (!(symbol instanceof LayerSymbol) || LayerSymbol.native(symbol).valueDeclaration?.kind !== SyntaxKind.ShorthandPropertyAssignment) return symbol;
    const declaration = symbol.valueDeclaration;
    if (!standsForValue(declaration) || (at && at === declaration.name)) return symbol;
    const value = wrap(native.getShorthandAssignmentValueSymbol(unwrap(declaration)));
    return value ? aliased(value) : symbol;
  };

  const answered: Record<string, (...args: any[]) => any> = {
    getRootFileNames: () => program.roots,
    getSymbolAtLocation: (node: any) => {
      // A script has none, and a CommonJS file is one to TypeScript 6.
      if (node.kind === SyntaxKind.SourceFile) return ts.isExternalModule(node) ? moduleOf(node) : undefined;
      const whole = exportsWhole(node);
      if (whole) return answered.getSymbolOfNode(whole);
      const exported = assignedExport(node);
      const symbol = valueNamed((exported && symbolAt(exported)) ?? symbolAt(node), node);
      if (symbol?.escapedName === ts.InternalSymbolName.Index && !isOwnIndex(symbol, node, answered.getTypeAtLocation)) return undefined;
      const first = symbol && firstModule(node, symbol);
      return first ? LayerSymbol.declaredAt(symbol, first) : symbol;
    },
    getTypeAtLocation: (node: any) => {
      const namespace = isNamespaceOfHeritage(node) && answered.getSymbolAtLocation(node);
      return namespace ? answered.getTypeOfSymbol(aliased(namespace)) : typeAt(node);
    },
    getSymbolOfNode: (node: any) => wrap(native.getSymbolOfNode(unwrap(node))),
    typeToTypeNode: (type: LayerType, at?: any, flags?: number, internal?: number, tracker?: Tracker) => {
      if (tracker?.trackSymbol) {
        const { moduleResolverHost } = tracker;
        const printed = answered.typeToTypeNode(type, at, flags, internal, { moduleResolverHost });
        const node = at?.getSourceFile && printed ? linkedByPath(printed, at.getSourceFile()) : printed;
        const own = answered.typeToTypeNode(type, at, flags);
        for (const { symbol, meaning } of own ? trackedIn(own, printedFrom.get(own)!()) : []) tracker.trackSymbol(symbol, at, meaning);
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
      const node = keepPrint(type, at, commas(type, at, flags, inDoubleQuotes(native.typeToTypeNode(unwrap(type), unwrap(at), flags))));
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
    /**
     * A union's properties as TypeScript 6 lists them
     * (`getPropertiesOfUnionOrIntersectionType`): each name a member has,
     * kept when the union has it, an object member counting what it has from
     * `Object`. TypeScript 7 leaves out what a member has only from
     * `Object`, so `string | Key` had no `toString` (carrick#5836).
     */
    getPropertiesOfType: (type: LayerType) => {
      if (!(type.flags & TypeFlags.Union)) return wrap(native.getPropertiesOfType(unwrap(type)));
      const found = new Map<string, any>();
      for (const member of type.types) {
        for (const property of answered.getPropertiesOfType(member)) {
          if (found.has(property.name)) continue;
          const combined = type.getProperty(property.name);
          if (combined) found.set(property.name, combined);
        }
        if (unwrap(member).getIndexInfos().length === 0) break;
      }
      return [...found.values()];
    },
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
  answered.getAliasedSymbol = (symbol: any) => valueNamed(wrap(native.getAliasedSymbol(unwrap(symbol))));
  answered.getExportsOfModule = (module: any) => wrap(native.getExportsOfModule(unwrap(module))).map((each: any) => valueNamed(each));
  const isModule = (symbol: any): boolean => !!symbol.declarations?.some((d: any) => d.kind === SyntaxKind.SourceFile || (d.kind === SyntaxKind.ModuleDeclaration && d.name.kind === SyntaxKind.StringLiteral));
  const isReached = (symbol: any, at: any, meaning: number): boolean => {
    const named = answered.resolveName(writtenName(symbol), at, meaning | ts.SymbolFlags.Alias, false);
    if (named && aliased(named) === aliased(symbol)) return true;
    if (isModule(symbol)) return true;
    // Only what is exported has a parent.
    if (symbol.parent) return isReached(symbol.parent, at, ts.SymbolFlags.Namespace);
    // Declared without `export`, and exported by a line of its own.
    return !!symbol.declarations?.some((d: any) => {
      const module = d.parent?.kind === SyntaxKind.SourceFile && moduleOf(d.parent);
      return module && answered.getExportsOfModule(module).some((each: any) => aliased(each) === symbol);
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
  /** A type made in another program is asked about there, and what is of no program at the one that stands. */
  const whereItIs = (name: string, put: (...args: any[]) => any) => (...args: any[]) => {
    const owners = new Set(args.flat().map(ownerOf).filter(Boolean));
    if (owners.size > 1) throw new NotAnswered(`the compiler layer does not answer checker.${name} about a type it made and one of the program`);
    const owner = [...owners][0] ?? program.successor();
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

