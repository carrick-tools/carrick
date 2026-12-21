/**
 * A `let` with no initialiser in a JavaScript file takes its type from the
 * assignments to it, as TypeScript 6 types it whatever `noImplicitAny` says.
 * The compiler layer must give the same type, and must not start reporting
 * the implicit-`any` errors the project's own options leave off.
 */

import { after, describe, it } from 'node:test';
import * as assert from 'node:assert';
import * as fs from 'node:fs';
import * as os from 'node:os';
import * as path from 'node:path';
import six from 'typescript';
import ours from '../src/ts7/index.js';

type Compiler = typeof six;
const layer = ours as unknown as Compiler;

const homes: string[] = [];
after(() => {
  for (const home of homes) fs.rmSync(home, { recursive: true, force: true });
});

const SOURCE = `
export function pick(n) {
  let verdict;
  if (n === 1) verdict = "same";
  else verdict = "dropped";
  return verdict;
}
export function loose(a) { return a.x; }
export const bag = {};
export const read = (key) => bag[key];
`;

function build(ts: Compiler, options: six.CompilerOptions, name = 'a.mjs') {
  const home = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), 'ts7-js-let-')));
  homes.push(home);
  const file = path.join(home, name);
  fs.writeFileSync(file, SOURCE);
  const program = ts.createProgram([file], { allowJs: true, checkJs: false, target: 99, module: 99, moduleResolution: 100, types: [], skipLibCheck: true, ...options });
  return { program, file };
}
function verdictType(ts: Compiler, options: six.CompilerOptions): string[] {
  const { program, file } = build(ts, options);
  const source = program.getSourceFile(file)!;
  const checker = program.getTypeChecker();
  const out: string[] = [];
  const visit = (node: six.Node) => {
    if (node.kind === ts.SyntaxKind.Identifier && (node as six.Identifier).text === 'verdict') out.push(checker.typeToString(checker.getTypeAtLocation(node)));
    ts.forEachChild(node, visit);
  };
  visit(source);
  return out;
}
const errors = (ts: Compiler, options: six.CompilerOptions) => {
  const { program, file } = build(ts, options, 'b.ts');
  return program.getSemanticDiagnostics(program.getSourceFile(file)).map((d) => d.code).sort();
};

describe('a JavaScript let without an initialiser', () => {
  for (const options of [{ strict: false }, { strict: true }, {}] as six.CompilerOptions[]) {
    it(`is typed from its assignments, with ${JSON.stringify(options)}`, () => {
      const wanted = verdictType(six, options);
      assert.strictEqual(wanted.at(-1), "string", `typescript gave ${wanted}`);
      assert.deepStrictEqual(verdictType(layer, options), wanted);
    });
  }
});

describe('the implicit any errors stay the project’s own', () => {
  for (const options of [{ strict: false }, { strict: true }, { strict: true, noImplicitAny: false }, { strict: false, noImplicitAny: true }] as six.CompilerOptions[]) {
    it(`for ${JSON.stringify(options)}`, () => {
      assert.deepStrictEqual(errors(layer, options), errors(six, options));
    });
  }
});
