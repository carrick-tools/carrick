/**
 * A process that holds the tsrs engine across many requests must not grow with them (carrick#5442): the
 * facade drops the objects of generations the engine no longer keeps recipes for, and at the build cap the
 * engine is closed and a fresh one opened, at a request boundary, with the facade starting over from it.
 * A fake bridge stands in for the addon, so these run without it.
 */

import { describe, it, beforeEach, afterEach } from 'node:test';
import * as assert from 'node:assert';
import * as fs from 'node:fs';
import * as os from 'node:os';
import * as path from 'node:path';
import { ts } from 'ts-morph';
import { buildCap, DEFAULT_BUILD_CAP, TsrsBridge } from '../src/tsrs-bridge.js';
import { TsrsFacade } from '../src/tsrs/facade.js';

const GEN = 2 ** 24;

describe('the held tsrs engine does not grow with its requests', () => {
  let root: string;
  let shadow: string;
  let file: string;
  let bridge: TsrsBridge;
  let opens: number;
  let rebuilds: number;

  const programWith = (text: string): ts.Program => {
    const host = ts.createCompilerHost({});
    const read = host.readFile.bind(host);
    host.readFile = (f) => (f === file ? text : read(f));
    host.getSourceFile = ((f: string, lang: ts.ScriptTarget) => {
      const t = f === file ? text : read(f);
      return t === undefined ? undefined : ts.createSourceFile(f, t, lang, true);
    }) as ts.CompilerHost['getSourceFile'];
    return ts.createProgram({ rootNames: [file], options: { noLib: true, types: [] }, host });
  };

  beforeEach(() => {
    root = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), 'carrick-held-')));
    shadow = path.join(root, 'shadow');
    fs.mkdirSync(shadow);
    fs.writeFileSync(path.join(shadow, 'edits.json'), '{}');
    file = path.join(root, 'a.ts');
    fs.writeFileSync(file, 'export const a = 1;\n');
    opens = 0;
    rebuilds = 0;
    const flags = JSON.stringify({ TypeFlags: {}, ObjectFlags: {}, SymbolFlags: {}, TypeFormatFlags: {}, NodeBuilderFlags: {} });
    bridge = new TsrsBridge(
      {
        flagTable: () => flags,
        open: () => `{"ok":${(opens += 1)}}`,
        rebuild: () => `{"ok":${1 + (rebuilds += 1)}}`,
        call: () => '{"ok":null}',
        close: () => undefined,
      } as ConstructorParameters<typeof TsrsBridge>[0],
      shadow,
      '{}'
    );
  });

  afterEach(() => fs.rmSync(root, { recursive: true, force: true }));

  // A reading rewrites the file's text: that is what builds the bridge's next generation on the facade.
  type Replaced = Parameters<TsrsFacade['fileTextReplaced']>[0];
  const lay = (f: TsrsFacade, text: string): void => {
    f.fileTextReplaced({ compilerNode: { fileName: file } } as unknown as Replaced, text);
    f.call('laid', []);
  };
  const newFacade = () =>
    new TsrsFacade(bridge, root, programWith('export const a = 1;\n'), { getSourceFiles: () => [] } as never);

  it('drops the facade objects of generations older than the one before the current', () => {
    const f = newFacade();
    // One object per generation 1..5, handed out as that generation's handle.
    for (let g = 1; g <= 4; g++) {
      f.type(g * GEN + 7);
      lay(f, `export const a = ${g + 1};\n`);
    }
    // Generation 5 is current; generation 4 is kept; 1..3 are gone.
    f.type(5 * GEN + 7);
    assert.strictEqual(bridge.generation(), 5);
    assert.strictEqual(f.objectCount(), 2, 'the objects of generations 4 and 5');
  });

  it('closes the engine and opens a fresh one at the cap, and not before', () => {
    const f = newFacade();
    assert.strictEqual(opens, 1);
    for (let g = 1; g <= 3; g++) {
      lay(f, `export const a = ${g + 1};\n`);
    }
    assert.strictEqual(bridge.builds(), 4);
    assert.strictEqual(f.restartAtCap(5), false);
    assert.strictEqual(opens, 1);
    f.type(4 * GEN + 1);
    assert.strictEqual(f.restartAtCap(4), true);
    assert.strictEqual(opens, 2, 'a fresh engine was opened');
    assert.strictEqual(bridge.builds(), 1);
    assert.strictEqual(f.objectCount(), 0, 'no object of the old engine is kept');
  });

  it('lays the next program over the fresh engine, as the first request of a process does', () => {
    const f = newFacade();
    lay(f, 'export const a = 2;\n');
    assert.strictEqual(rebuilds, 1);
    f.restartAtCap(1);
    // The same rewrite again: the fresh engine has no overlay, so it is laid over once, not skipped.
    f.call('laid', []);
    assert.strictEqual(rebuilds, 2);
  });

  it('reads the cap from the environment, and falls back to the default', () => {
    assert.strictEqual(buildCap({}), DEFAULT_BUILD_CAP);
    assert.strictEqual(buildCap({ CARRICK_TSRS_BUILD_CAP: '40' }), 40);
    assert.strictEqual(buildCap({ CARRICK_TSRS_BUILD_CAP: 'x' }), DEFAULT_BUILD_CAP);
    assert.strictEqual(buildCap({ CARRICK_TSRS_BUILD_CAP: '0' }), DEFAULT_BUILD_CAP);
  });
});
