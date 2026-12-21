/**
 * The half of the `typescript` package that needs no compiler process: its
 * enums, node tests, node factory, scanner and file system.
 *
 * Most of it is the native compiler's own JavaScript (`dist/ast`), under the
 * names TypeScript 6 gives it. What TypeScript 7 renamed or dropped is
 * written here, and nothing else.
 */

// The default export: the object a caller's own `mock.method(fs, ...)` patches.
import fs from 'node:fs';
import * as path from 'node:path';
import { fileURLToPath } from 'node:url';
import { apiModule, libraryVersion, version as nativeVersion } from './session.js';

const ast = apiModule('ast/index.js');

/** The `typescript` namespace the layer fills. Untyped: it stands in for a package whose types the engine compiles against. */
export const ts: Record<string, any> = {};

// Later ones do not replace earlier ones: an enum is read from the API that uses it.
for (const module of [
  apiModule('api/sync/api.js'),
  ast,
  apiModule('ast/is.js'),
  apiModule('ast/scanner.js'),
  apiModule('ast/factory.generated.js'),
  apiModule('ast/visitor.js'),
]) {
  for (const [name, value] of Object.entries(module)) if (!(name in ts)) ts[name] = value;
}

/** A call whose answer is another job's to bring: it fails instead of answering something else. */
export class NotAnswered extends Error {}

const enumOf = (names: string[]): Record<string, string | number> =>
  Object.fromEntries(names.flatMap((name, i) => [[name, i], [String(i), name]]));

/** `SyntaxKind`, `NodeFlags` and the rest are closed objects; the layer's own copies take the members below. */
function extend(name: string, members: Record<string, number>): any {
  const copy = { ...ts[name] };
  for (const [member, value] of Object.entries(members)) copy[member] ??= value;
  return (ts[name] = copy);
}

/** Bits no flag of TypeScript 7 uses, so a test of one is never true by accident. */
const GLOBAL_AUGMENTATION = 1 << 30;
const NAMESPACE = 1 << 29;

ts.version = libraryVersion;
/** The native compiler's own version (7.1.x for TypeScript 7 and for tsrs): which compiler answers, as `version` states which library files it reads. */
ts.nativeVersion = nativeVersion;
ts.versionMajorMinor = libraryVersion.split('.').slice(0, 2).join('.');
ts.EmitHint = enumOf(['SourceFile', 'Expression', 'IdentifierName', 'MappedTypeParameter', 'Unspecified', 'EmbeddedStatement', 'JsxAttributeValue']);
ts.IndentStyle = enumOf(['None', 'Block', 'Smart']);
ts.ScriptElementKind = { alias: 'alias' };
ts.Extension = {
  Ts: '.ts', Tsx: '.tsx', Dts: '.d.ts', Js: '.js', Jsx: '.jsx', Json: '.json', TsBuildInfo: '.tsbuildinfo',
  Mjs: '.mjs', Mts: '.mts', Dmts: '.d.mts', Cjs: '.cjs', Cts: '.cts', Dcts: '.d.cts',
};
extend('NodeFlags', { GlobalAugmentation: GLOBAL_AUGMENTATION, Namespace: NAMESPACE });
extend('NewLineKind', { CarriageReturnLineFeed: 0, LineFeed: 1 });
// TypeScript 7 reads no file for ES3 and says ES5 is gone, but still takes its number. The engine names both as defaults.
extend('ScriptTarget', { ES3: 0, ES5: 1, LatestStandard: 12 });
extend('ModuleResolutionKind', { Classic: 1, Node: 2, Node10: 2, NodeJs: 2 });

// Kinds TypeScript 7's parser never makes. ts-morph keys tables by them, so
// each needs a number of its own.
const GONE = ['CommaListExpression', 'JSDocAuthorTag', 'JSDocClassTag', 'JSDocEnumTag', 'JSDocFunctionType', 'JSDocMemberName', 'JSDocNamepathType', 'JSDocTag', 'JSDocUnknownType'];
const SyntaxKind = extend('SyntaxKind', {
  EndOfFileToken: ts.SyntaxKind.EndOfFile,
  ...Object.fromEntries(GONE.map((name, i) => [name, -2 - i])),
});

// The name of the kind, for whoever prints one.
SyntaxKind[SyntaxKind.EndOfFile] = 'EndOfFileToken';

/** A diagnostic's message with the ones that follow from it, each on a line of its own and one step further in. */
function flatten(message: any, newLine: string, depth = 0): string {
  if (message === undefined || typeof message === 'string') return message ?? '';
  const before = depth > 0 ? newLine + '  '.repeat(depth) : '';
  return before + message.messageText + (message.next ?? []).map((next: any) => flatten(next, newLine, depth + 1)).join('');
}

const kindTest = (...kinds: number[]) => (node: any): boolean => !!node && kinds.includes(node.kind);
Object.assign(ts, {
  isPropertySignature: ts.isPropertySignatureDeclaration,
  isParameter: ts.isParameterDeclaration,
  isMethodSignature: ts.isMethodSignatureDeclaration,
  isClassLike: kindTest(SyntaxKind.ClassDeclaration, SyntaxKind.ClassExpression),
  isStringLiteralLike: kindTest(SyntaxKind.StringLiteral, SyntaxKind.NoSubstitutionTemplateLiteral),
  isTypeAssertionExpression: ts.isTypeAssertion ?? kindTest(SyntaxKind.TypeAssertionExpression),
  isJSDocCommentContainingNode: (node: any) => kindTest(SyntaxKind.JSDoc)(node) || /^JSDoc.*Tag$|^JSDoc(TypeLiteral|Signature)$/.test(SyntaxKind[node?.kind] ?? ''),
  isExternalOrCommonJsModule: (file: any) => !!(file.externalModuleIndicator || file.commonJsModuleIndicator),
  forEachChild: (node: any, one: any, list?: any) => node.forEachChild(one, list),
  idText: (node: any) => node.text,
  getModifiers: (node: any) => node.modifiers?.filter((m: any) => m.kind !== SyntaxKind.Decorator),
  getDecorators: (node: any) => {
    const decorators = node.modifiers?.filter((m: any) => m.kind === SyntaxKind.Decorator);
    return decorators?.length ? decorators : undefined;
  },
  getLineAndCharacterOfPosition: (file: any, pos: number) => file.getLineAndCharacterOfPosition(pos),
  getPositionOfLineAndCharacter: (file: any, line: number, char: number) => file.getPositionOfLineAndCharacter(line, char),
  flattenDiagnosticMessageText: flatten,
  escapeString: (text: string, quote: number) => {
    const escaped = JSON.stringify(text).slice(1, -1);
    return quote === ts.CharacterCodes.singleQuote ? escaped.replace(/\\"/g, '"').replace(/'/g, "\\'") : escaped;
  },
  // Both write onto a node TypeScript 6 is about to print. The layer's printer decides those itself.
  setTextRange: (node: any) => node,
  setEmitFlags: (node: any) => node,
  ScriptSnapshot: {
    fromString: (text: string) => ({
      getText: (from: number, to: number) => text.substring(from, to),
      getLength: () => text.length,
      getChangeRange: () => undefined,
    }),
  },
});
/** Files whose statements are no longer the ones their text has. */
export const rewritten = new WeakSet<object>();
// The same functions with their arguments in another order in TypeScript 7.
const { createScanner } = ts;
ts.createScanner = (_target: number, skipTrivia: boolean, variant?: number, text?: string, _onError?: unknown, start?: number, length?: number) =>
  createScanner(skipTrivia, variant, text, start, length);
const { createIdentifier, createImportTypeNode, createQualifiedName, createStringLiteral, updateModuleDeclaration } = ts.factory;
ts.factory = {
  ...ts.factory,
  // TypeScript 6 takes the right-hand name as text; TypeScript 7 takes only a node, and the compiler cannot print a text there.
  createQualifiedName: (left: any, right: string | any) => createQualifiedName(left, typeof right === 'string' ? createIdentifier(right) : right),
  createStringLiteral: (text: string, single?: boolean) => createStringLiteral(text, single ? ts.TokenFlags.SingleQuote : ts.TokenFlags.None),
  updateModuleDeclaration: (node: any, modifiers: any, name: any, body: any) =>
    updateModuleDeclaration(node, modifiers, name, node.attributes, body),
  // TypeScript 7's keeps the text of the file it was given, which a print would then return.
  updateSourceFile: (file: any, statements: readonly any[]) => {
    const updated = Object.create(file, { statements: { value: statements } });
    rewritten.add(updated);
    return updated;
  },
  createImportTypeNode: (argument: any, attributes: any, qualifier: any, typeArguments: any, isTypeOf?: boolean) =>
    createImportTypeNode(!!isTypeOf, argument, attributes, qualifier, typeArguments),
};

// As TypeScript 6 finds it: the file system ignores case when this file answers to its name in the other case.
const otherCase = (p: string) => p.replace(/\w/g, (c) => (c === c.toUpperCase() ? c.toLowerCase() : c.toUpperCase()));
const useCaseSensitiveFileNames = process.platform !== 'win32' && !fs.existsSync(otherCase(fileURLToPath(import.meta.url)));
const isFile = (p: string): boolean => fs.statSync(p, { throwIfNoEntry: false })?.isFile() ?? false;
const isDirectory = (p: string): boolean => fs.statSync(p, { throwIfNoEntry: false })?.isDirectory() ?? false;
const orElse = <T>(ask: () => T, other: T): T => {
  try {
    return ask();
  } catch {
    return other;
  }
};
ts.sys = {
  args: [],
  newLine: '\n',
  useCaseSensitiveFileNames,
  fileExists: (p: string) => orElse(() => isFile(p), false),
  directoryExists: (p: string) => orElse(() => isDirectory(p), false),
  readFile: (p: string) => orElse<string | undefined>(() => fs.readFileSync(p, 'utf8'), undefined),
  // The engine writes through its own guard (`capture/guarded-fs.ts`), and so does what it hands an emit.
  writeFile: (p: string) => {
    throw new Error(`the compiler layer writes no file: ${p}`);
  },
  // As TypeScript 6's: the file system's own name for the file, which on Windows spells `RUNNER~1` as the folder it is.
  realpath: (p: string) => orElse(() => fs.realpathSync.native(p), p),
  getDirectories: (p: string) =>
    orElse(() => fs.readdirSync(p, { withFileTypes: true }).filter((e) => e.isDirectory()).map((e) => e.name), []),
  getCurrentDirectory: () => process.cwd(),
  getExecutingFilePath: () => path.join(ts.getDefaultLibFilePath(), '..', 'typescript.js'),
  resolvePath: (p: string) => path.resolve(p),
};
