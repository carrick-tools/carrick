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
import { implementationLocations } from '../src/implementations.js';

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
