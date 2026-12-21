/**
 * Printing nodes as TypeScript 6's printer is asked to.
 *
 * A node that was parsed prints as its own source text. A node the checker
 * built (a type on its way to text) goes to the compiler, with the object
 * types it is to keep on one line and its literal types marked, as TypeScript 6
 * marks them when it builds them.
 */

import { compiler } from './session.js';
import { NotAnswered, rewritten, ts } from './syntax.js';

const { SyntaxKind } = ts;
const ON_ONE_LINE = new Set<number>([
  SyntaxKind.TypeLiteral,
  SyntaxKind.MappedType,
  SyntaxKind.TupleType,
  SyntaxKind.ObjectBindingPattern,
  SyntaxKind.ArrayBindingPattern,
]);

/** Printed text by node: a node built by the checker is printed the same way every time. */
const texts = new WeakMap<object, string>();

function marks(root: any): any {
  const context = compiler().printer.createEmitContext();
  const visit = (node: any) => {
    // The compiler stops the whole process on a name that is not a node, so it is never asked for one.
    if (node === null || typeof node !== 'object' || typeof node.kind !== 'number') {
      throw new NotAnswered(`the compiler layer cannot print a built node that holds ${typeof node} where a node belongs`);
    }
    if (ON_ONE_LINE.has(node.kind)) context.setEmitFlags(node, ts.EmitFlags.SingleLine);
    // A literal type's letters as they are, and not as escapes. A member's quoted name has escapes in both.
    if (node.kind === SyntaxKind.LiteralType && node.literal.kind === SyntaxKind.StringLiteral) context.setEmitFlags(node.literal, ts.EmitFlags.NoAsciiEscaping);
    node.forEachChild?.(visit);
  };
  visit(root);
  return context;
}

/** Print many built nodes in one request, for `print` to find. */
export function printAll(nodes: any[]): void {
  const api = compiler();
  const printed = api.batch(...nodes.map((node) => api.printer.printNode.gen(node, { emitContext: marks(node) }))) as string[];
  printed.forEach((text, i) => texts.set(nodes[i], text));
}

export function print(node: any): string {
  const file = node.getSourceFile?.();
  // A built name is the top of its own tree, and has a `text` too.
  if (file?.kind === SyntaxKind.SourceFile) return node.getText(file);
  let text = texts.get(node);
  if (text === undefined) texts.set(node, (text = compiler().printer.printNode(node, { emitContext: marks(node) })));
  return text;
}

ts.createPrinter = () => ({
  printNode: (_hint: number, node: any) => print(node),
  writeNode: (_hint: number, node: any, _file: any, writer: { write(text: string): void }) => writer.write(print(node)),
  // A file put together anew is printed by statement, and without the comments between them.
  printFile: (file: any) => (rewritten.has(file) ? file.statements.map((statement: any) => `${print(statement)}\n`).join('') : file.text),
});
ts.createTextWriter = () => {
  let text = '';
  return {
    write: (more: string) => void (text += more),
    getText: () => text,
    clear: () => void (text = ''),
  };
};
