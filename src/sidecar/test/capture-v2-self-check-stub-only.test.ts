/**
 * The capture self-check semantic-checks only the stub's own files.
 *
 * It reads three kinds of diagnostic (2307, 2792, "Cannot find name") and
 * attributes each through the stub tree. Semantic-checking every installed
 * package's declaration file beside the stub (hundreds on a real service) read
 * nothing a record could use and was a third of a pass.
 *
 * Properties, on a stub tree beside an installed package whose own .d.ts has a
 * semantic error:
 *  1. the checker is never asked for a file outside the tree, and never for the
 *     whole program (a whole-program ask is what checks the packages);
 *  2. the diagnostics the self-check reads are byte-equal to those a whole-
 *     program check reports for the stub's files;
 *  3. the stub's own missing-module diagnostic still comes back;
 *  4. the pass reads through that function (wiring).
 */

import { describe, it, before, after } from 'node:test';
import * as assert from 'node:assert';
import * as fs from 'node:fs';
import * as os from 'node:os';
import * as path from 'node:path';
import ts from 'typescript';
import { SELF_CHECK_OPTIONS, stubTreeDiagnostics } from '../src/capture/self-check.js';

const READ_CODES = new Set([2307, 2792]);
const key = (d: ts.Diagnostic): string =>
  `${d.file ? path.resolve(d.file.fileName) : ''}:${d.start}:${d.code}:${ts.flattenDiagnosticMessageText(d.messageText, ' ')}`;
const isRead = (d: ts.Diagnostic): boolean =>
  READ_CODES.has(d.code) || /Cannot find (?:name|namespace) /.test(ts.flattenDiagnosticMessageText(d.messageText, ' '));

describe('capture self-check: diagnostics for the stub tree only', () => {
  let root: string;
  let stubDir: string;
  let nodeModules: string;
  let treeFiles: string[];

  before(() => {
    root = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), 'carrick-selfcheck-stub-only-')));
    stubDir = path.join(root, 'stub');
    nodeModules = path.join(root, 'repo', 'node_modules');
    fs.mkdirSync(path.join(nodeModules, 'pkg'), { recursive: true });
    fs.writeFileSync(path.join(nodeModules, 'pkg', 'package.json'), JSON.stringify({ name: 'pkg', version: '1.0.0', types: 'index.d.ts' }));
    // A semantic error in an installed package's own declaration file.
    fs.writeFileSync(path.join(nodeModules, 'pkg', 'index.d.ts'), 'export declare const broken: NoSuchTypeInPackage;\nexport declare const ok: number;\n');
    fs.mkdirSync(path.join(stubDir, 'types'), { recursive: true });
    fs.writeFileSync(
      path.join(stubDir, 'types', 'a.d.ts'),
      ['import { ok } from "pkg";', 'import type { Gone } from "./missing.js";', 'export declare const a: typeof ok;', 'export type G = Gone;', ''].join('\n')
    );
    treeFiles = [path.join(stubDir, 'types', 'a.d.ts')];
  });

  after(() => fs.rmSync(root, { recursive: true, force: true }));

  it('asks the checker for the stub files only, never a file outside the tree or the whole program', () => {
    fs.symlinkSync(nodeModules, path.join(stubDir, 'node_modules'), 'dir');
    try {
      const program = ts.createProgram(treeFiles, SELF_CHECK_OPTIONS);
      const asked: Array<string | undefined> = [];
      const spy = new Proxy(program, {
        get(target, prop) {
          if (prop === 'getSemanticDiagnostics') {
            return (file?: ts.SourceFile) => {
              asked.push(file ? path.resolve(file.fileName) : undefined);
              return target.getSemanticDiagnostics(file);
            };
          }
          const value = Reflect.get(target, prop, target);
          return typeof value === 'function' ? value.bind(target) : value;
        },
      });
      stubTreeDiagnostics(spy, treeFiles);
      const tree = new Set(treeFiles.map((f) => path.resolve(f)));
      assert.ok(asked.length > 0, 'the stub files are checked');
      for (const file of asked) assert.ok(file !== undefined && tree.has(file), `semantic check asked for ${file}`);
    } finally {
      fs.unlinkSync(path.join(stubDir, 'node_modules'));
    }
  });

  it('the self-check pass reads through it, not through getPreEmitDiagnostics', () => {
    // ts.createProgram is a getter-only export, so the program a pass builds
    // cannot be spied on; the wiring is read from the pass's own source.
    const text = fs.readFileSync(new URL('../src/capture/self-check.js', import.meta.url), 'utf8');
    const pass = text.slice(text.indexOf('function runSelfCheck('));
    // TypeScript 6's diagnostics come through `typescript6Diagnostics`, which
    // reads `stubTreeDiagnostics`; the native compiler's are filtered to the
    // tree too (carrick#3133).
    assert.ok(pass.includes('typescript6Diagnostics(program, treeFiles)'));
    const ts6 = text.slice(text.indexOf('function typescript6Diagnostics('), text.indexOf('function nativeDiagnostics('));
    assert.ok(ts6.includes('typescript6Steps.treeDiagnostics(program, treeFiles, stubTreeDiagnostics)'));
    assert.ok(!text.includes('getPreEmitDiagnostics('));
  });

  it('reads byte-equal diagnostics to a whole-program check, on the stub files', () => {
    fs.symlinkSync(nodeModules, path.join(stubDir, 'node_modules'), 'dir');
    try {
      const program = ts.createProgram(treeFiles, SELF_CHECK_OPTIONS);
      const whole = ts.getPreEmitDiagnostics(program);
      const tree = new Set(treeFiles.map((f) => path.resolve(f)));
      const outside = whole.filter((d) => d.file && !tree.has(path.resolve(d.file.fileName)));
      assert.ok(outside.length > 0, 'fixture: the package declaration file has its own error');
      const want = whole.filter((d) => d.file && tree.has(path.resolve(d.file.fileName)) && isRead(d)).map(key).sort();
      const got = stubTreeDiagnostics(program, treeFiles).filter(isRead).map(key).sort();
      assert.ok(want.some((k) => k.includes('./missing.js')), 'fixture: the stub has a missing-module diagnostic');
      assert.deepStrictEqual(got, want);
    } finally {
      fs.unlinkSync(path.join(stubDir, 'node_modules'));
    }
  });
});
