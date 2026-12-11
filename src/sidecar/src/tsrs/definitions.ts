/**
 * ts-morph's `getDefinitionNodes` under the tsrs engine, without TypeScript 6's
 * language service (READY-tsrs-infer T6).
 *
 * TypeScript 6 answers go-to-definition from its language service, which
 * synchronises its own program on the first lookup after every rebuild: on an
 * eval repo's Deno service that was 2.8 s of 2.9 s, three lookups of 342. Under
 * the engine the bridge answers instead (`definitions`, crates/tsrs-bridge
 * `definitions.rs`, a port of TypeScript 6's `getDefinitionAtPosition`), on
 * the same tsrs program as the checker's other calls, and the language service
 * is never asked.
 *
 * The bridge hands back declarations. Each becomes the node ts-morph would hand
 * out for it, by ts-morph's own rule (`DefinitionInfo.getDeclarationNode`): the
 * identifier at the start of the declaration's name (or of the declaration,
 * when it has none) and then its parent, or the whole file for a module that
 * spans it; nothing otherwise. A constructor's span starts at its keyword, so
 * it is dropped here as it is there.
 */

import { LanguageService as MorphLanguageService, Node, SourceFile, SyntaxKind, ts } from 'ts-morph';
import type { TsrsFacade } from './facade.js';

/** The part of ts-morph's project context this file reads (ts-morph's own internals, as its `DocumentSpan` does). */
interface MorphContext {
  typeChecker: { compilerObject: ts.TypeChecker };
  fileSystemWrapper: { getStandardizedAbsolutePath(fileName: string): string };
  compilerFactory: {
    addOrGetSourceFileFromFilePath(path: string, options: { markInProject: boolean; scriptKind: undefined }): SourceFile | undefined;
  };
}

/** ts-morph's `getDeclarationNode` for a definition spanning `[start, start + length)` of `file`. */
function declarationNode(file: SourceFile, start: number, length: number, isModule: boolean): Node | undefined {
  if (isModule && length === file.getFullWidth()) return file;
  const find = (node: Node): Node | undefined => {
    if (node.getKind() === SyntaxKind.Identifier && node.getStart() === start) return node;
    for (const child of (node as unknown as { _getChildrenIterator(): Iterable<Node> })._getChildrenIterator()) {
      if (child.getPos() <= start && child.getEnd() > start) return find(child);
    }
    return undefined;
  };
  return find(file)?.getParentOrThrow();
}

/** The nodes ts-morph's `getDefinitionNodes` gives for `node`, answered on tsrs. */
export function definitionNodes(facade: TsrsFacade, node: Node): Node[] {
  const context = (node as unknown as { _context: MorphContext })._context;
  // The checker getter builds the tsrs generation of the program now in use: a lookup that is the first call
  // after a rewrite must not read the older generation's text.
  void context.typeChecker.compilerObject;
  const out: Node[] = [];
  for (const decl of facade.definitions(node.compilerNode)) {
    const sf = decl.kind === ts.SyntaxKind.SourceFile ? (decl as ts.SourceFile) : decl.getSourceFile();
    const name = ts.getNameOfDeclaration(decl) ?? decl;
    const start = name.getStart(sf);
    const file = context.compilerFactory.addOrGetSourceFileFromFilePath(context.fileSystemWrapper.getStandardizedAbsolutePath(sf.fileName), {
      markInProject: false,
      scriptKind: undefined,
    });
    // A file declaration's symbol is the module's: TypeScript 6 names its kind `module`.
    const found = file && declarationNode(file, start, name.end - start, decl.kind === ts.SyntaxKind.SourceFile);
    if (found !== undefined) out.push(found);
  }
  return out;
}

let installed = false;

/**
 * Answer ts-morph's `LanguageService.getDefinitions` on tsrs while `current()`
 * names a facade. Its one caller in the compiler engine is `getDefinitionNodes`,
 * which reads `getDeclarationNode` only; any other read of the answer is a
 * named signal.
 */
export function installDefinitions(current: () => TsrsFacade | undefined, raise: (signal: string) => never): void {
  if (installed) return;
  const proto = MorphLanguageService.prototype as unknown as { getDefinitions(node: Node): unknown[] };
  const original = proto.getDefinitions;
  proto.getDefinitions = function (this: MorphLanguageService, node: Node) {
    const facade = current();
    if (facade === undefined) return original.call(this, node);
    return definitionNodes(facade, node).map(
      (found) =>
        new Proxy(
          { getDeclarationNode: () => found },
          {
            get(target, prop, receiver) {
              if (typeof prop === 'symbol' || prop in target) return Reflect.get(target, prop, receiver);
              return raise(`definition_info:${prop}`);
            },
          }
        )
    );
  };
  installed = true;
}
