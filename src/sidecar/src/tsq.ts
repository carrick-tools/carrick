/**
 * The compiler tools a model reads source with: go to definition, find
 * references and the type at a quoted expression (`carrick __tsq`).
 *
 * The tools share the engine's own project loader, so a name resolves exactly
 * as it does when the engine reads types; nothing here re-implements module
 * resolution. A name the loader cannot resolve is never answered from a guess:
 * every tool says `not_resolved`, and the caller reads the files instead.
 */

import * as path from 'node:path';
import { Node, ts, type Project, type SourceFile } from 'ts-morph';
import { ProjectLoader } from './project-loader.js';
import { typeToStringAsDeclared } from './print-type.js';

export type TsqOp = 'def' | 'refs' | 'type';

export interface TsqRequest {
  op: TsqOp;
  /** Path from the repository root (or absolute) */
  file: string;
  /** Exact text of the expression, as written in the file */
  quote: string;
  /** Which occurrence of the quote, from 1 */
  occurrence?: number;
  /** A name inside the quote to anchor on, when the quote holds several */
  symbol?: string;
}

export type TsqAnswer =
  | { ok: true; op: TsqOp; text: string }
  | { ok: false; op: TsqOp | null; status: 'not_resolved'; reason: string }
  | { ok: false; op: TsqOp | null; status: 'error'; reason: string };

export const NOT_RESOLVED_REASON = "import not resolved by the project's compiler configuration";

const MAX_BODY_LINES = 40;
const MAX_REFS = 80;
const MAX_TYPE_CHARS = 3000;

const OPS = new Set<string>(['def', 'refs', 'type']);

function locate(sf: SourceFile, quote: string, occurrence: number): [number, number] {
  const text = sf.getFullText();
  let at = -1;
  let from = 0;
  for (let i = 0; i < occurrence; i++) {
    at = text.indexOf(quote, from);
    if (at < 0) break;
    from = at + 1;
  }
  if (at >= 0) return [at, at + quote.length];
  const words = quote.trim().split(/\s+/).filter((w) => w.length > 0);
  if (words.length > 0) {
    const re = new RegExp(words.map((w) => w.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')).join('\\s+'), 'g');
    let m: RegExpExecArray | null;
    let n = 0;
    while ((m = re.exec(text))) {
      if (++n === occurrence) return [m.index, m.index + m[0].length];
    }
  }
  throw new Error(`quote not found in ${sf.getBaseName()} (occurrence ${occurrence})`);
}

function covering(sf: SourceFile, start: number, end: number): Node {
  let best: Node = sf;
  sf.forEachDescendant((n) => {
    if (n.getStart() <= start && n.getEnd() >= end && (best === sf || n.getWidth() <= best.getWidth())) best = n;
  });
  return best;
}

/** The name a go-to-definition or references question is about. */
function nameNodeOf(sf: SourceFile, start: number, end: number, symbol?: string): Node {
  if (symbol) {
    let hit: Node | undefined;
    sf.forEachDescendant((n) => {
      if (!hit && Node.isIdentifier(n) && n.getText() === symbol && n.getStart() >= start && n.getEnd() <= end) hit = n;
    });
    if (hit) return hit;
  }
  let n = covering(sf, start, end);
  if (Node.isExpressionStatement(n)) n = n.getExpression();
  if (Node.isAwaitExpression(n)) n = n.getExpression();
  if (Node.isCallExpression(n) || Node.isNewExpression(n)) n = n.getExpression();
  if (Node.isPropertyAccessExpression(n)) return n.getNameNode();
  if (Node.isIdentifier(n)) return n;
  const named = (n as Node & { getNameNode?: () => Node | undefined }).getNameNode?.();
  if (named) return named;
  let id: Node | undefined;
  n.forEachDescendant((d) => {
    if (!id && Node.isIdentifier(d) && d.getStart() >= start) id = d;
  });
  return id ?? n;
}

/** The identifiers an expression reads through, outermost chain root first. */
function rootIdentifiers(node: Node): Node[] {
  const out: Node[] = [];
  if (Node.isIdentifier(node)) out.push(node);
  let cur: Node = node;
  while (
    Node.isPropertyAccessExpression(cur) || Node.isCallExpression(cur) || Node.isAwaitExpression(cur)
    || Node.isElementAccessExpression(cur) || Node.isNonNullExpression(cur) || Node.isParenthesizedExpression(cur)
  ) {
    cur = Node.isParenthesizedExpression(cur) || Node.isAwaitExpression(cur) || Node.isNonNullExpression(cur)
      ? cur.getExpression()
      : Node.isCallExpression(cur) || Node.isPropertyAccessExpression(cur) || Node.isElementAccessExpression(cur)
        ? cur.getExpression()
        : cur;
  }
  if (Node.isIdentifier(cur) && !out.includes(cur)) out.push(cur);
  return out;
}

function isImportBinding(node: Node): boolean {
  if (Node.isImportSpecifier(node) || Node.isImportClause(node) || Node.isNamespaceImport(node)) return true;
  const p = node.getParent();
  return p !== undefined && (Node.isImportSpecifier(p) || Node.isImportClause(p) || Node.isNamespaceImport(p));
}

export class TsqSession {
  private readonly loader: ProjectLoader;
  private readonly root: string;
  private ready: string | null = null;

  constructor(repoRoot: string) {
    this.root = path.resolve(repoRoot);
    this.loader = new ProjectLoader({ repoRoot: this.root, scanRoot: this.root });
    const loaded = this.loader.load();
    if (!loaded.success) this.ready = loaded.error ?? 'project did not load';
  }

  answer(raw: unknown): TsqAnswer {
    const q = raw as Partial<TsqRequest> | null;
    if (!q || typeof q !== 'object' || typeof q.op !== 'string' || !OPS.has(q.op)) {
      return { ok: false, op: null, status: 'error', reason: 'op must be one of def, refs, type' };
    }
    const op = q.op as TsqOp;
    if (typeof q.file !== 'string' || typeof q.quote !== 'string' || q.quote.length === 0) {
      return { ok: false, op, status: 'error', reason: 'file and quote are required' };
    }
    if (this.ready !== null) return { ok: false, op, status: 'error', reason: this.ready };
    try {
      return this.run(op, q as TsqRequest);
    } catch (e) {
      return { ok: false, op, status: 'error', reason: e instanceof Error ? e.message : String(e) };
    }
  }

  private sourceOf(file: string): { project: Project; sf: SourceFile } {
    const abs = path.resolve(this.root, file);
    if (abs !== this.root && !abs.startsWith(this.root + path.sep)) {
      throw new Error('file must be inside the repository');
    }
    const project = this.loader.getProjectFor(this.loader.projectKeyFor(abs));
    const sf = project.getSourceFile(abs) ?? project.addSourceFileAtPathIfExists(abs);
    if (!sf) throw new Error(`not a TypeScript or JavaScript file the compiler loaded: ${file}`);
    return { project, sf };
  }

  private rel(file: string): string {
    const r = path.relative(this.root, file);
    return r.startsWith('..') ? file.replace(/^.*\/node_modules\//, 'node_modules/') : r;
  }

  /** Whether the name is an import the project's configuration cannot resolve. */
  private unresolved(project: Project, sf: SourceFile, id: Node): boolean {
    if (!Node.isIdentifier(id) || !isImportBinding(id)) {
      // A use of an imported name: follow it to its binding and ask there.
      const sym = id.getSymbol();
      const decl = sym?.getDeclarations().find((d) => Node.isImportSpecifier(d) || Node.isImportClause(d) || Node.isNamespaceImport(d));
      if (!decl || decl.getSourceFile() !== sf) return false;
      const bound = Node.isImportSpecifier(decl) ? decl.getAliasNode() ?? decl.getNameNode() : Node.isImportClause(decl) ? decl.getDefaultImport() : (decl as Node & { getNameNode(): Node }).getNameNode();
      if (!bound) return false;
      return this.unresolved(project, sf, bound);
    }
    const defs = project.getLanguageService().getDefinitionsAtPosition(sf, id.getStart());
    if (defs.length === 0) return true;
    // Resolved definitions live somewhere else; a definition that is the
    // binding itself means the module behind it was never found.
    return defs.every((d) => d.getSourceFile() === sf && isImportBinding(d.getDeclarationNode() ?? id));
  }

  private checkResolved(project: Project, sf: SourceFile, start: number, end: number, name: Node): boolean {
    const candidates = [name, ...rootIdentifiers(covering(sf, start, end))];
    return candidates.some((c) => this.unresolved(project, sf, c));
  }

  private run(op: TsqOp, q: TsqRequest): TsqAnswer {
    const { project, sf } = this.sourceOf(q.file);
    const [start, end] = locate(sf, q.quote, q.occurrence && q.occurrence > 0 ? q.occurrence : 1);
    const name = nameNodeOf(sf, start, end, q.symbol);
    if (this.checkResolved(project, sf, start, end, name)) {
      return { ok: false, op, status: 'not_resolved', reason: NOT_RESOLVED_REASON };
    }
    const text = op === 'def' ? this.def(project, sf, name)
      : op === 'refs' ? this.refs(name)
        : this.typeAt(project, sf, start, end);
    return { ok: true, op, text };
  }

  private lineText(sf: SourceFile, line: number): string {
    return sf.getFullText().split('\n')[line - 1]?.trim().slice(0, 160) ?? '';
  }

  private def(project: Project, sf: SourceFile, name: Node): string {
    const defs = project.getLanguageService().getDefinitionsAtPosition(sf, name.getStart());
    if (defs.length === 0) return `No definition found for \`${name.getText()}\`.`;
    const rows = defs.slice(0, 6).map((d) => {
      const f = d.getSourceFile();
      const dn = d.getDeclarationNode();
      const start = dn ? dn.getStartLineNumber() : f.getLineAndColumnAtPos(d.getTextSpan().getStart()).line;
      let body = dn ? dn.getText() : this.lineText(f, start);
      const lines = body.split('\n');
      if (lines.length > MAX_BODY_LINES) body = `${lines.slice(0, MAX_BODY_LINES).join('\n')}\n... (${lines.length - MAX_BODY_LINES} more lines)`;
      return `- ${this.rel(f.getFilePath())}:${start}${dn ? `-${dn.getEndLineNumber()}` : ''}\n${body}`;
    });
    return `Definitions of \`${name.getText()}\`:\n${rows.join('\n')}`;
  }

  private refs(name: Node): string {
    const out: string[] = [];
    let total = 0;
    const finder = name as Node & { findReferences?: () => { getReferences(): { getNode(): Node; isDefinition(): boolean | undefined }[] }[] };
    for (const rs of finder.findReferences?.() ?? []) {
      for (const r of rs.getReferences()) {
        total++;
        if (out.length >= MAX_REFS) continue;
        const n = r.getNode();
        const f = n.getSourceFile();
        const p = n.getParent();
        let kind = r.isDefinition() ? 'definition' : 'use';
        if (p && (Node.isImportSpecifier(p) || Node.isImportClause(p) || Node.isExportSpecifier(p))) kind = 'import/export';
        else if (p && ((Node.isCallExpression(p) && p.getExpression() === n)
          || (Node.isPropertyAccessExpression(p) && Node.isCallExpression(p.getParent()) && (p.getParent() as Node & { getExpression(): Node }).getExpression() === p))) kind = 'call';
        else if (p && Node.isNewExpression(p)) kind = 'new';
        else if (p && (Node.isJsxOpeningElement(p) || Node.isJsxSelfClosingElement(p))) kind = 'jsx';
        out.push(`- ${this.rel(f.getFilePath())}:${n.getStartLineNumber()} [${kind}] ${this.lineText(f, n.getStartLineNumber())}`);
      }
    }
    return `References to \`${name.getText()}\`: ${total}${total > MAX_REFS ? ` (first ${MAX_REFS} shown)` : ''}\n${out.join('\n')}`;
  }

  private typeAt(project: Project, sf: SourceFile, start: number, end: number): string {
    let n = covering(sf, start, end);
    if (Node.isExpressionStatement(n)) n = n.getExpression();
    const t = n.getType();
    let txt = typeToStringAsDeclared(
      project.getTypeChecker().compilerObject, t.compilerType, n.compilerNode,
      ts.TypeFormatFlags.NoTruncation | ts.TypeFormatFlags.InTypeAlias,
    );
    if (txt.length > MAX_TYPE_CHARS) txt = `${txt.slice(0, MAX_TYPE_CHARS)} ...(cut)`;
    const members = t.getApparentProperties().slice(0, 40).map((p) => p.getName());
    return `Type at \`${n.getText().replace(/\s+/g, ' ').slice(0, 80)}\` (${n.getKindName()}, ${this.rel(sf.getFilePath())}:${n.getStartLineNumber()}):\n${txt}\nMembers: ${members.join(', ')}`;
  }
}
