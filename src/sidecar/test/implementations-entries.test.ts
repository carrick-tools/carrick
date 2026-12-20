/**
 * `implementationLocations` (implementations.ts) names what the language
 * service's `getImplementationAtPosition` names, as file and start, without
 * the display text TypeScript builds for each entry. Asked at every
 * identifier of a fixture that holds each branch of TypeScript's walk, both
 * give the answers written out here, in order, and the action no longer calls
 * the language service's own method.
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

/** `getImplementationAtPosition` of TypeScript 6.0.2 at each place that names anything: its answers, as file, line and column. */
const SERVICE_ANSWERS: Record<string, string> = {
  'port.ts:1:18 Port': 'http.ts:2:14 memory.ts:4:30 memory.ts:5:34 memory.ts:6:25',
  'port.ts:2:3 send': 'memory.ts:3:16 memory.ts:5:47 http.ts:4:9 memory.ts:6:56',
  'port.ts:3:3 send': 'memory.ts:3:16 memory.ts:5:47 http.ts:4:9 memory.ts:6:56',
  'port.ts:4:12 name': 'memory.ts:4:32 memory.ts:5:36 http.ts:3:3',
  'port.ts:6:23 Base': 'port.ts:6:23 http.ts:6:30',
  'port.ts:7:12 run': 'http.ts:7:3',
  'http.ts:1:15 Port': 'http.ts:2:14 memory.ts:4:30 memory.ts:5:34 memory.ts:6:25',
  'http.ts:1:21 Base': 'http.ts:6:30 port.ts:6:23',
  "http.ts:1:33 './port.js'": 'http.ts:1:34 memory.ts:1:28',
  'http.ts:2:14 HttpPort': 'http.ts:2:14 memory.ts:6:25',
  'http.ts:2:34 Port': 'http.ts:2:14 memory.ts:4:30 memory.ts:5:34 memory.ts:6:25',
  'http.ts:3:3 name': 'http.ts:3:3',
  'http.ts:4:9 send': 'http.ts:4:9 memory.ts:6:56',
  'http.ts:6:14 Runner': 'http.ts:6:14',
  'http.ts:6:52 Base': 'http.ts:6:30 port.ts:6:23',
  'http.ts:7:3 run': 'http.ts:7:3',
  'memory.ts:1:15 Port': 'memory.ts:4:30 memory.ts:5:34 http.ts:2:14 memory.ts:6:25',
  "memory.ts:1:27 './port.js'": 'http.ts:1:34 memory.ts:1:28',
  'memory.ts:2:10 HttpPort': 'memory.ts:6:25 http.ts:2:14',
  "memory.ts:2:26 './http.js'": 'memory.ts:2:27',
  'memory.ts:3:16 send': 'memory.ts:3:16',
  'memory.ts:4:14 literal': 'memory.ts:4:14',
  'memory.ts:4:23 Port': 'memory.ts:4:30 memory.ts:5:34 http.ts:2:14 memory.ts:6:25',
  'memory.ts:4:32 name': 'memory.ts:4:32 memory.ts:5:36 http.ts:3:3',
  'memory.ts:4:43 send': 'memory.ts:3:16',
  'memory.ts:5:14 viaProperty': 'memory.ts:5:14',
  'memory.ts:5:27 Port': 'memory.ts:4:30 memory.ts:5:34 http.ts:2:14 memory.ts:6:25',
  'memory.ts:5:36 name': 'memory.ts:4:32 memory.ts:5:36 http.ts:3:3',
  'memory.ts:5:47 send': 'memory.ts:3:16 memory.ts:5:47 http.ts:4:9 memory.ts:6:56',
  'memory.ts:6:14 sub': 'memory.ts:6:14',
  'memory.ts:6:39 HttpPort': 'memory.ts:6:25 http.ts:2:14',
  'memory.ts:6:56 send': 'memory.ts:6:56',
  'memory.ts:6:87 super': 'http.ts:2:14',
  'memory.ts:6:93 send': 'http.ts:4:9',
  'memory.ts:7:17 call': 'memory.ts:7:17',
  'memory.ts:7:28 Port': 'memory.ts:4:30 memory.ts:5:34 http.ts:2:14 memory.ts:6:25',
  'memory.ts:8:8 send': 'memory.ts:3:16 memory.ts:5:47 http.ts:4:9 memory.ts:6:56',
  'memory.ts:9:11 send': 'memory.ts:3:16 memory.ts:5:47 http.ts:4:9 memory.ts:6:56',
  'memory.ts:11:13 "send"': 'memory.ts:3:16 memory.ts:5:47 http.ts:4:9 memory.ts:6:56',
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

  /** What `answer` gives at every identifier, literal and `super` of the fixture, where it names anything, in its own order. */
  const everywhere = (answer: (file: ts.SourceFile, position: number) => readonly ts.DocumentSpan[]): { asked: number; named: Record<string, string> } => {
    const named: Record<string, string> = {};
    let asked = 0;
    const place = (file: ts.SourceFile, position: number): string => {
      const { line, character } = file.getLineAndCharacterOfPosition(position);
      return `${path.basename(file.fileName)}:${line + 1}:${character + 1}`;
    };
    for (const name of Object.keys(FILES)) {
      const file = program.getSourceFile(path.join(root, name));
      assert.ok(file);
      const visit = (node: ts.Node): void => {
        if (ts.isIdentifier(node) || ts.isStringLiteralLike(node) || node.kind === ts.SyntaxKind.SuperKeyword) {
          const position = node.getStart(file);
          const found = answer(file, position).map((l) => place(program.getSourceFile(l.fileName)!, l.textSpan.start));
          asked++;
          if (found.length > 0) named[`${place(file, position)} ${node.getText(file)}`] = found.join(' ');
        }
        ts.forEachChild(node, visit);
      };
      visit(file);
    }
    return { asked, named };
  };

  it("names what TypeScript 6's language service names at every identifier and literal of the fixture", () => {
    const { asked, named } = everywhere((file, position) => implementationLocations(program, file, position) as ts.DocumentSpan[]);
    assert.ok(asked > 40, `asked ${asked}`);
    assert.deepStrictEqual(named, SERVICE_ANSWERS);
  });

  it("and those are the language service's answers", (t) => {
    // The compiler layer's service has no such question, and the engine asks none: only this yardstick does.
    if (!('getImplementationAtPosition' in service)) return t.skip('the typescript here has no getImplementationAtPosition');
    assert.deepStrictEqual(everywhere((file, position) => service.getImplementationAtPosition(file.fileName, position) ?? []).named, SERVICE_ANSWERS);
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
