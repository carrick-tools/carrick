/**
 * `implementationLocations` (implementations.ts) names what the language
 * service's `getImplementationAtPosition` names, as file and start, without
 * the display text TypeScript builds for each entry. Asked at every
 * identifier of a fixture that holds each branch of TypeScript's walk, the
 * two answers are equal, in order, and the action no longer calls the
 * language service's own method.
 */
import { describe, it, before, after } from 'node:test';
import * as assert from 'node:assert';
import * as fs from 'node:fs';
import * as os from 'node:os';
import * as path from 'node:path';
import { fileURLToPath } from 'node:url';
import { ts } from 'ts-morph';
import { IMPLEMENTATIONS_CAP, implementationLocations, type WalkStats } from '../src/implementations.js';

const __dirname = path.dirname(fileURLToPath(import.meta.url));

const FILES: Record<string, string> = {
  'port.ts': [
    'export interface Port {',
    '  send(event: string): Promise<void>;',
    '  send(event: string, body: unknown): Promise<void>;',
    '  readonly name: string;',
    '}',
    'export abstract class Base {',
    '  abstract run(): void;',
    '}',
    "export type Key = 'alpha' | 'beta';",
    '',
  ].join('\n'),
  'http.ts': [
    "import type { Port, Base } from './port.js';",
    'export class HttpPort implements Port {',
    '  name = "http";',
    '  async send(event: string, body?: unknown): Promise<void> {}',
    '}',
    'export class Runner extends (class {} as new () => Base) {',
    '  run(): void {}',
    '}',
    '',
  ].join('\n'),
  'memory.ts': [
    "import type { Port } from './port.js';",
    "import { HttpPort } from './http.js';",
    'async function send(event: string): Promise<void> {}',
    'export const literal: Port = { name: "m", send };',
    'export const viaProperty: Port = { name: "p", send: async () => {} };',
    'export const sub = new (class extends HttpPort { async send(): Promise<void> { return super.send("x"); } })();',
    'export function call(port: Port, key: "alpha" | "beta"): void {',
    '  port.send("a");',
    '  const { send: pick } = port;',
    '  void pick;',
    '  void port["send"];',
    '  void key;',
    '}',
    '',
  ].join('\n'),
};

describe('implementations: entries without the display mapping equal the language service (R2-3)', () => {
  let root: string;
  let service: ts.LanguageService;
  let program: ts.Program;

  before(() => {
    root = fs.realpathSync.native(fs.mkdtempSync(path.join(os.tmpdir(), 'carrick-impl-entries-')));
    for (const [name, text] of Object.entries(FILES)) fs.writeFileSync(path.join(root, name), text);
    const names = Object.keys(FILES).map((n) => path.join(root, n));
    const host: ts.LanguageServiceHost = {
      getCompilationSettings: () => ({
        strict: true,
        target: ts.ScriptTarget.ES2022,
        module: ts.ModuleKind.NodeNext,
        moduleResolution: ts.ModuleResolutionKind.NodeNext,
      }),
      getScriptFileNames: () => names,
      getScriptVersion: () => '1',
      getScriptSnapshot: (f) => (fs.existsSync(f) ? ts.ScriptSnapshot.fromString(fs.readFileSync(f, 'utf8')) : undefined),
      getCurrentDirectory: () => root,
      getDefaultLibFileName: (o) => ts.getDefaultLibFilePath(o),
      fileExists: ts.sys.fileExists,
      readFile: ts.sys.readFile,
      readDirectory: ts.sys.readDirectory,
    };
    service = ts.createLanguageService(host);
    program = service.getProgram() as ts.Program;
  });

  after(() => {
    fs.rmSync(root, { recursive: true, force: true });
  });

  it('is equal to getImplementationAtPosition at every identifier and literal of the fixture, and some are non-empty', () => {
    let asked = 0;
    let named = 0;
    for (const name of Object.keys(FILES)) {
      const file = program.getSourceFile(path.join(root, name));
      assert.ok(file);
      const visit = (node: ts.Node): void => {
        if (ts.isIdentifier(node) || ts.isStringLiteralLike(node) || node.kind === ts.SyntaxKind.SuperKeyword) {
          const position = node.getStart(file);
          const expected = (service.getImplementationAtPosition(file.fileName, position) ?? []).map((l) => [
            l.fileName,
            l.textSpan.start,
          ]);
          const actual = implementationLocations(program, file, position).map((l) => [l.fileName, l.textSpan.start]);
          assert.deepStrictEqual(actual, expected, `${name}@${position} (${node.getText(file)})`);
          asked++;
          if (expected.length > 0) named++;
        }
        ts.forEachChild(node, visit);
      };
      visit(file);
    }
    assert.ok(asked > 40, `asked ${asked}`);
    assert.ok(named >= 6, `${named} positions named implementations (known positives)`);
  });

  it('the action does not call the language service for implementations', () => {
    const source = fs.readFileSync(path.join(__dirname, '..', '..', 'src', 'implementations.ts'), 'utf8');
    assert.ok(!source.includes('getImplementationAtPosition('), 'implementations.ts asks TypeScript for entries only');
  });
});

/** A program over in-memory files, for the walk's search counts. */
function programOf(files: Record<string, string>): { program: ts.Program; root: string } {
  const root = fs.realpathSync.native(fs.mkdtempSync(path.join(os.tmpdir(), 'carrick-impl-walk-')));
  for (const [name, text] of Object.entries(files)) fs.writeFileSync(path.join(root, name), text);
  const program = ts.createProgram(Object.keys(files).map((n) => path.join(root, n)), {
    strict: true,
    target: ts.ScriptTarget.ES2022,
    module: ts.ModuleKind.NodeNext,
    moduleResolution: ts.ModuleResolutionKind.NodeNext,
  });
  program.getTypeChecker(); // binds the files, which sets the parents the walk reads
  return { program, root };
}

const newStats = (): WalkStats => ({ searches: 0, saved: 0 });

describe('implementations: the walk stops at the cap and searches a node once per ask (carrick#3374 C1)', () => {
  it('past the cap, one search is made, not one per implementer, and the locations name more than the cap', () => {
    const files: Record<string, string> = {
      'port.ts': 'export interface Step {\n  run(): void;\n}\n',
    };
    for (let i = 0; i < IMPLEMENTATIONS_CAP + 1; i++) {
      files[`impl${i}.ts`] = `import type { Step } from './port.js';\nexport class Step${i} implements Step { run(): void {} }\n`;
    }
    const { program, root } = programOf(files);
    try {
      const file = program.getSourceFile(path.join(root, 'port.ts'));
      assert.ok(file);
      const position = file.text.indexOf('run');
      const uncapped = newStats();
      const all = implementationLocations(program, file, position, { stats: uncapped });
      assert.strictEqual(all.length, IMPLEMENTATIONS_CAP + 1, 'known positive: the walk finds every implementer');
      assert.strictEqual(uncapped.searches, IMPLEMENTATIONS_CAP + 2, 'without the cap: the first search and one per implementer');
      const capped = newStats();
      const some = implementationLocations(program, file, position, { cap: IMPLEMENTATIONS_CAP, stats: capped });
      assert.ok(some.length > IMPLEMENTATIONS_CAP, 'more than the cap is certain');
      assert.strictEqual(capped.searches, 1);
    } finally {
      fs.rmSync(root, { recursive: true, force: true });
    }
  });

  it('an implementer shared by two declarations is searched once when the memo is shared', () => {
    const { program, root } = programOf({
      'ports.ts': 'export interface A {\n  m(): void;\n}\nexport interface B {\n  m(): void;\n}\n',
      'impl.ts': "import type { A, B } from './ports.js';\nexport class C implements A, B { m(): void {} }\n",
    });
    try {
      const file = program.getSourceFile(path.join(root, 'ports.ts'));
      assert.ok(file);
      const stats = newStats();
      const memo = new Map();
      const first = implementationLocations(program, file, file.text.indexOf('m()'), { stats, memo });
      const second = implementationLocations(program, file, file.text.lastIndexOf('m()'), { stats, memo });
      assert.strictEqual(first.length, 1, 'known positive: A.m has one implementation');
      assert.strictEqual(second.length, 1);
      assert.strictEqual(stats.searches, 3, 'A.m, B.m and C.m once');
      assert.strictEqual(stats.saved, 1, 'the second walk reused C.m');
    } finally {
      fs.rmSync(root, { recursive: true, force: true });
    }
  });
});
