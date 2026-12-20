/**
 * The language service ts-morph and the engine ask for definitions and
 * references, over the host's current files.
 */

import { compiler } from './session.js';
import { type LayerProgram, programFor } from './program.js';
import { ts } from './syntax.js';

/** Where a declaration is named, as the language service points at it. */
const spanOf = (node: any) => {
  const named = ts.getNameOfDeclaration(node) ?? node;
  return { fileName: named.getSourceFile().fileName, textSpan: { start: named.getStart(), length: named.end - named.getStart() } };
};

ts.createLanguageService = (host: any, documents?: any) => {
  let built: { of: string; by: unknown; program: LayerProgram } | undefined;
  /** The host's program as it stands: built again when a file was added, dropped or edited, or the compiler was started again. */
  const program = (): LayerProgram => {
    // As TypeScript 6 has it: a host that numbers its states is believed. Its files are asked one by one where it does not.
    const of = host.getProjectVersion?.() ?? host.getScriptFileNames().map((name: string) => `${name}:${host.getScriptVersion(name)}`).join('|');
    if (!built || built.of !== of || built.by !== compiler()) {
      const options = host.getCompilationSettings();
      const getSourceFile = (name: string) => {
        const snapshot = host.getScriptSnapshot(name);
        if (!snapshot) return undefined;
        // The trees the caller already holds, so a node it is handed back is one of its own.
        const version = host.getScriptVersion(name);
        return documents
          ? documents.acquireDocument(name, options, snapshot, version, host.getScriptKind?.(name))
          : ts.createLanguageServiceSourceFile(name, snapshot, options, version, true, host.getScriptKind?.(name));
      };
      const names: string[] = host.getScriptFileNames();
      const next = programFor(names, options, Object.assign(Object.create(host), { getSourceFile }), built?.program);
      // ts-morph keeps each file TypeScript 6 asks it for, and names it as a
      // root from then on. The compiler here reads installed files itself, so
      // those a walk of other files would miss are named with the roots.
      next.getRootFileNames = () => [...names, ...next.globalDeclarations()];
      built = { of, by: compiler(), program: next };
    }
    return built.program;
  };
  const nameAt = (file: string, pos: number) => {
    const source = program().getSourceFile(file);
    return source && ts.getTouchingPropertyName(source, pos);
  };
  return {
    getProgram: program,
    getDefinitionAtPosition(file: string, pos: number) {
      const at = nameAt(file, pos);
      const { checker } = program();
      // `{ body }` names a property and the value it is given. TypeScript 6 goes to the value.
      const value = at?.parent?.kind === ts.SyntaxKind.ShorthandPropertyAssignment ? checker.getShorthandAssignmentValueSymbol(at.parent) : undefined;
      const named = value ?? (at && checker.getSymbolAtLocation(at));
      if (!named) return undefined;
      const target = named.flags & ts.SymbolFlags.Alias ? checker.getAliasedSymbol(named) : undefined;
      const symbol = target?.declarations ? target : named;
      return (symbol.declarations ?? []).map((declaration: any) => ({
        ...spanOf(declaration),
        name: symbol.name,
        // ts-morph takes a whole file for a definition only where it is called a module.
        kind: symbol.flags & ts.SymbolFlags.Module ? 'module' : '',
      }));
    },
    findReferences(file: string, pos: number) {
      const at = nameAt(file, pos);
      return at && program().references(at).map(({ symbol, definition, references }) => {
        const names = new Set((symbol?.declarations ?? []).map((node: any) => ts.getNameOfDeclaration(node) ?? node));
        const spans = references.filter(Boolean).map((node) => ({ ...spanOf(node), isWriteAccess: false, isDefinition: names.has(node) }));
        return {
          definition: { ...(definition ? spanOf(definition) : spans[0]), kind: symbol && symbol.flags & ts.SymbolFlags.Alias ? ts.ScriptElementKind.alias : '', name: symbol?.name ?? '', displayParts: [] },
          references: spans,
        };
      });
    },
    getIndentationAtPosition: () => 0,
    dispose() {},
  };
};
