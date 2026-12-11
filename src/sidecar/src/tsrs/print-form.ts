/**
 * A tsrs print in TypeScript 6's form (READY-tsrs-infer T4), so one type has
 * one stored text whichever engine answered.
 *
 * Two things differ after the patched node builder wrote each module as its
 * declaring file (`Checker::no_host_module_specifiers`):
 *
 * - The path in `import("...")` names the shadow's copy of the file
 *   (`<shadow>/w/<repo-relative path>` for a service's own file,
 *   `<shadow>/v/<absolute path>` for any other). It is written back as the
 *   tree path TypeScript 6 names.
 * - A string literal is single-quoted (`'open'`); TypeScript 6 writes
 *   `"open"`.
 *
 * Both are done on the scanner's tokens, not on the text: a quote inside a
 * literal, a template literal type and a quoted property name are all cases a
 * pattern would get wrong.
 */
import { ts } from 'ts-morph';

interface InternalTs {
  escapeString(text: string, quoteChar?: number): string;
}

/** `ts.escapeString` is not in the public typings; the printer calls it for every literal it writes. */
const escapeString = (ts as unknown as InternalTs).escapeString;

/** The tree path of a shadow file, or the path unchanged when it is not under the shadow. */
export type Unshadow = (file: string) => string;

/**
 * Where a shadow file lives in the tree: `<shadow>/w/<relative>` is
 * `<scanRoot>/<relative>`, `<shadow>/v/<absolute>` is `/<absolute>`.
 */
export function unshadowPaths(shadowDir: string, scanRoot: string): Unshadow {
  const own = `${shadowDir}/w/`;
  const other = `${shadowDir}/v/`;
  return (file) => {
    if (file.startsWith(own)) return `${scanRoot}/${file.slice(own.length)}`;
    if (file.startsWith(other)) return `/${file.slice(other.length)}`;
    return file;
  };
}

const DOUBLE_QUOTE = 0x22;

/** `text` (a printed type) with each `import("...")` path unshadowed and each string literal double-quoted. */
export function printForm(text: string, unshadow: Unshadow): string {
  if (!/['"`]/.test(text)) return text;
  const scanner = ts.createScanner(ts.ScriptTarget.Latest, true, ts.LanguageVariant.Standard, text);
  let out = '';
  let copied = 0;
  // Open braces, and for each template literal type's `${` the depth to return to, so the `}` ending a
  // substitution is rescanned as the template's next part.
  let depth = 0;
  const templates: number[] = [];
  // `import` `(` just seen: the next string literal is a module path.
  let afterImportParen = 0;
  let token = scanner.scan();
  while (token !== ts.SyntaxKind.EndOfFileToken) {
    if (token === ts.SyntaxKind.CloseBraceToken && templates.length > 0 && templates[templates.length - 1] === depth) {
      token = scanner.reScanTemplateToken(false);
      if (token === ts.SyntaxKind.TemplateTail) templates.pop();
    } else if (token === ts.SyntaxKind.TemplateHead) {
      templates.push(depth);
    } else if (token === ts.SyntaxKind.OpenBraceToken) {
      depth++;
    } else if (token === ts.SyntaxKind.CloseBraceToken) {
      depth--;
    }
    if (token === ts.SyntaxKind.StringLiteral) {
      const start = scanner.getTokenStart();
      const end = scanner.getTokenEnd();
      let value = scanner.getTokenValue();
      if (afterImportParen === 2) value = unshadow(value);
      const written = `"${escapeString(value, DOUBLE_QUOTE)}"`;
      if (written !== text.slice(start, end)) {
        out += text.slice(copied, start) + written;
        copied = end;
      }
    }
    afterImportParen =
      token === ts.SyntaxKind.ImportKeyword
        ? 1
        : afterImportParen === 1 && token === ts.SyntaxKind.OpenParenToken
          ? 2
          : 0;
    token = scanner.scan();
  }
  return copied === 0 ? text : out + text.slice(copied);
}
