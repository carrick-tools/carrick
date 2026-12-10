/**
 * The capture's declaration emit and the self-check's diagnostics run on
 * TypeScript 7's native compiler beside ts-morph (carrick#3133, #3141).
 *
 * Neither step asks the checker a question: the emit writes declarations
 * without checking, and the self-check reads only which modules and names the
 * stub cannot resolve. The TypeScript 6 program of each step is still built
 * through the capture's own compiler host, and the native run is pinned to
 * what it resolved and held to it, so a Deno graph's `npm:` specifiers and
 * packages installed at other paths move too. The records must not move: the
 * same aliases, the same self-check outcome, the same dangling specifiers and
 * unfound names, whichever compiler answered. Wherever the native answer
 * could differ, the step stays on TypeScript 6 as before.
 */

import { describe, it, before, after } from 'node:test';
import * as assert from 'node:assert';
import * as fs from 'node:fs';
import * as os from 'node:os';
import * as path from 'node:path';
import { spawnSync } from 'node:child_process';
import ts from 'typescript';
import { captureStub } from '../src/capture/index.js';
import type { CaptureStubOptions, CaptureStubResult } from '../src/capture/api.js';
import { nativeMemoryLimit, nativeTscPath } from '../src/capture/check.js';
import {
  captureCompiler,
  explainedProgram,
  runNativeTsc,
  runPinnedNativeTsc,
  tsconfigCompilerOptions,
  typescript6Steps,
  type NativeCompiler,
} from '../src/capture/native-tsc.js';

const NATIVE_PATH = nativeTscPath();
const NATIVE: NativeCompiler | undefined = NATIVE_PATH ? { engine: 'tsgo', tscPath: NATIVE_PATH, bound: undefined } : undefined;
const SKIP = NATIVE === undefined && 'the native compiler is not installed on this host';
const hasDeno = spawnSync('deno', ['--version']).status === 0;

function tempDir(prefix: string): string {
  return fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), prefix)));
}

function writeTree(root: string, files: Record<string, string>): void {
  for (const [name, text] of Object.entries(files)) {
    const p = path.join(root, name);
    fs.mkdirSync(path.dirname(p), { recursive: true });
    fs.writeFileSync(p, text);
  }
}

/** A project every option of which TypeScript 7 accepts. */
const TSCONFIG = JSON.stringify({
  compilerOptions: { target: 'ES2020', module: 'esnext', moduleResolution: 'bundler', esModuleInterop: true, strict: true, declaration: true, rootDir: './' },
  include: ['**/*.ts'],
});

/** A project that states no `esModuleInterop`: TypeScript 5 read it as
 * false (the capture's fill), which TypeScript 7 removed. */
const NO_INTEROP_TSCONFIG = JSON.stringify({
  compilerOptions: { target: 'ES2020', module: 'esnext', moduleResolution: 'bundler', strict: true, declaration: true, rootDir: './' },
  include: ['**/*.ts'],
});

/** A CommonJS project that names no resolution: TypeScript 5 read it under
 * `node10`, which TypeScript 7 removed. */
const COMMONJS_TSCONFIG = JSON.stringify({
  compilerOptions: { target: 'ES2020', module: 'commonjs', strict: true, declaration: true, esModuleInterop: true, rootDir: './' },
  include: ['**/*.ts'],
});

/** The fixture repo: one clean model, and one whose declaration names a module
 * that does not exist (TS2307) and a name nothing declares (TS2304), both in
 * the closure of one alias. */
function writeRepo(repoRoot: string, tsconfig: string, extra: Record<string, string> = {}): void {
  writeTree(repoRoot, {
    'tsconfig.json': tsconfig,
    'src/clean.ts': "export interface Row { id: string; label: string }\nexport const kind = 'row';\n",
    'src/broken.ts': "import type { Missing } from './nowhere';\nexport interface Broken { id: string; gone: Missing; extra: Unfound }\n",
    ...extra,
  });
}

function anchorsOf(): CaptureStubOptions['anchors'] {
  return [
    { kind: 'symbol', alias: 'Endpoint_clean_Response', symbol_name: 'Row', source_file: 'src/clean.ts', anchor_origin: 'llm-symbol' },
    { kind: 'symbol', alias: 'Endpoint_broken_Response', symbol_name: 'Broken', source_file: 'src/broken.ts', anchor_origin: 'llm-symbol' },
  ];
}

interface Counted {
  result: CaptureStubResult;
  /** TypeScript 6 self-check diagnostics calls during the capture. */
  diagnosticsCalls: number;
  /** TypeScript 6 declaration emits during the capture. */
  emitCalls: number;
  /** The stub's files, tree-relative, by text. */
  stubTexts: Map<string, string>;
  /** What the capture logged. */
  log: string;
}

/** Run a capture with TypeScript 6's diagnostics and emit counted. */
function countedCapture(opts: CaptureStubOptions): Counted {
  const { treeDiagnostics, emit } = typescript6Steps;
  let diagnosticsCalls = 0;
  let emitCalls = 0;
  typescript6Steps.treeDiagnostics = (program, files, read) => {
    diagnosticsCalls++;
    return treeDiagnostics(program, files, read);
  };
  typescript6Steps.emit = (program, writeFile) => {
    emitCalls++;
    return emit(program, writeFile);
  };
  const lines: string[] = [];
  const write = console.error;
  console.error = (...args: unknown[]) => {
    lines.push(args.map(String).join(' '));
  };
  let result: CaptureStubResult;
  try {
    result = captureStub(opts);
  } finally {
    typescript6Steps.treeDiagnostics = treeDiagnostics;
    typescript6Steps.emit = emit;
    console.error = write;
  }
  const stubTexts = new Map<string, string>();
  const typesDir = path.join(opts.outDir, 'types');
  const walk = (dir: string) => {
    for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
      const p = path.join(dir, entry.name);
      if (entry.isDirectory()) walk(p);
      else stubTexts.set(path.relative(typesDir, p), fs.readFileSync(p, 'utf8'));
    }
  };
  if (fs.existsSync(typesDir)) walk(typesDir);
  return { result, diagnosticsCalls, emitCalls, stubTexts, log: lines.join('\n') };
}

/** Capture `repoRoot` twice, natively and on TypeScript 6 alone. */
function bothWays(outRoot: string, base: Omit<CaptureStubOptions, 'outDir'>): { native: Counted; ts6: Counted } {
  return {
    native: countedCapture({ ...base, outDir: path.join(outRoot, 'stub-native'), nativeCompiler: NATIVE! }),
    ts6: countedCapture({ ...base, outDir: path.join(outRoot, 'stub-ts6'), nativeCompiler: null }),
  };
}

function assertSameCapture(native: Counted, ts6: Counted): void {
  assert.strictEqual(native.result.success, true, native.result.errors.join('; '));
  assert.strictEqual(ts6.result.success, true, ts6.result.errors.join('; '));
  assert.deepStrictEqual([...native.stubTexts.keys()].sort(), [...ts6.stubTexts.keys()].sort());
  const unquoted = (text: string) => text.replace(/['"]/g, '"');
  for (const [file, text] of native.stubTexts) {
    assert.strictEqual(unquoted(text), unquoted(ts6.stubTexts.get(file)!), file);
  }
  // The native emit may quote a string literal otherwise (the one-time stub
  // text change): a surface hash moves only with the text it hashes.
  const sameText = [...native.stubTexts].every(([file, text]) => ts6.stubTexts.get(file) === text);
  const unhashed = (records: CaptureStubResult['aliases']) =>
    sameText ? records : records.map(({ surface_hash: _hash, ...rest }) => rest);
  assert.deepStrictEqual(unhashed(native.result.aliases), unhashed(ts6.result.aliases));
}

describe('capture v2: emit and self-check diagnostics on TypeScript 7 native tsc (carrick#3133)', { skip: SKIP }, () => {
  let outRoot: string;
  let native: Counted;
  let ts6: Counted;

  before(() => {
    outRoot = tempDir('carrick-capture-3133-');
    const repoRoot = path.join(outRoot, 'repo');
    writeRepo(repoRoot, TSCONFIG);
    ({ native, ts6 } = bothWays(outRoot, { repoRoot, serviceName: 'native-svc', anchors: anchorsOf() }));
  });
  after(() => fs.rmSync(outRoot, { recursive: true, force: true }));

  it('reads the self-check diagnostics from the native compiler, never from TypeScript 6', () => {
    assert.strictEqual(native.result.success, true, native.result.errors.join('; '));
    assert.strictEqual(native.diagnosticsCalls, 0, native.log);
    assert.match(native.log, /self-check diagnostics on TypeScript 7[^ ]* \(native\)/);
  });

  it('emits the declarations on the native compiler, never on TypeScript 6', () => {
    assert.strictEqual(native.emitCalls, 0, native.log);
    assert.match(native.log, /declaration emit on TypeScript 7[^ ]* \(native\)/);
  });

  it('gives every alias the record TypeScript 6 gives it, and the same stub up to quote style', () => {
    assertSameCapture(native, ts6);
    const broken = native.result.aliases.find((r) => r.alias === 'Endpoint_broken_Response')!;
    // The missing module is repaired to `unknown` (carrick#1397); the name
    // nothing declares is named beside the position it leaves untyped.
    assert.notStrictEqual(broken.self_check, 'ok');
    assert.match(JSON.stringify(broken), /Unfound/);
    assert.strictEqual(native.result.aliases.find((r) => r.alias === 'Endpoint_clean_Response')!.self_check, 'ok');
  });

  it('runs both steps on TypeScript 6 where no native compiler is given', () => {
    assert.ok(ts6.diagnosticsCalls > 0);
    assert.ok(ts6.emitCalls > 0);
  });
});

describe('capture v2: esModuleInterop left unset (the TypeScript 5 fill) emits natively (carrick#3141)', { skip: SKIP }, () => {
  let outRoot: string;
  let native: Counted;
  let ts6: Counted;

  before(() => {
    outRoot = tempDir('carrick-capture-3141-interop-');
    const repoRoot = path.join(outRoot, 'repo');
    writeRepo(repoRoot, NO_INTEROP_TSCONFIG, {
      // A namespace import of a module whose `export =` names only types.
      'node_modules/shapes/package.json': JSON.stringify({ name: 'shapes', version: '1.0.0', types: 'index.d.ts' }),
      'node_modules/shapes/index.d.ts': 'declare namespace shapes { interface Box { w: number } }\nexport = shapes;\n',
      'src/boxed.ts': "import * as shapes from 'shapes';\nexport function box() { const made: shapes.Box = { w: 1 }; return made; }\n",
    });
    ({ native, ts6 } = bothWays(outRoot, {
      repoRoot,
      serviceName: 'interop-svc',
      anchors: [...anchorsOf(), { kind: 'handler_return', alias: 'Endpoint_box_Response', symbol_name: 'box', source_file: 'src/boxed.ts', anchor_origin: 'llm-symbol' }],
    }));
  });
  after(() => fs.rmSync(outRoot, { recursive: true, force: true }));

  it('emits on the native compiler under esModuleInterop', () => {
    assert.strictEqual(native.emitCalls, 0, native.log);
    assert.strictEqual(native.diagnosticsCalls, 0, native.log);
  });

  it('gives every alias the record TypeScript 6 gives it, and the same stub up to quote style', () => {
    assertSameCapture(native, ts6);
  });
});

describe('capture v2: a namespace import of a callable export = keeps the emit on TypeScript 6 (carrick#3141)', { skip: SKIP }, () => {
  let outRoot: string;
  let native: Counted;
  let ts6: Counted;

  before(() => {
    outRoot = tempDir('carrick-capture-3141-callable-');
    const repoRoot = path.join(outRoot, 'repo');
    writeRepo(repoRoot, NO_INTEROP_TSCONFIG, {
      'node_modules/maker/package.json': JSON.stringify({ name: 'maker', version: '1.0.0', types: 'index.d.ts' }),
      'node_modules/maker/index.d.ts':
        'declare function maker(): maker.Made;\ndeclare namespace maker { interface Made { at: number } }\nexport = maker;\n',
      // Under esModuleInterop the namespace is not callable, and `make`'s
      // return type would print otherwise: the emit must stay on TypeScript 6.
      'src/made.ts': "import * as maker from 'maker';\nexport function make() { return maker(); }\n",
    });
    ({ native, ts6 } = bothWays(outRoot, {
      repoRoot,
      serviceName: 'callable-svc',
      anchors: [...anchorsOf(), { kind: 'handler_return', alias: 'Endpoint_made_Response', symbol_name: 'make', source_file: 'src/made.ts', anchor_origin: 'llm-symbol' }],
    }));
  });
  after(() => fs.rmSync(outRoot, { recursive: true, force: true }));

  it('emits on TypeScript 6 and says why', () => {
    assert.ok(native.emitCalls > 0);
    assert.match(native.log, /esModuleInterop is false and .* namespace-imports 'maker'/);
  });

  it('gives every alias the record TypeScript 6 gives it, and the same stub', () => {
    assert.deepStrictEqual(native.result.aliases, ts6.result.aliases);
    assert.deepStrictEqual(native.stubTexts, ts6.stubTexts);
  });
});

describe('capture v2: an option the native compiler refuses keeps the emit on TypeScript 6 (carrick#3133)', { skip: SKIP }, () => {
  let outRoot: string;
  let native: Counted;
  let ts6: Counted;

  before(() => {
    outRoot = tempDir('carrick-capture-3133-cjs-');
    const repoRoot = path.join(outRoot, 'repo');
    writeRepo(repoRoot, COMMONJS_TSCONFIG);
    ({ native, ts6 } = bothWays(outRoot, { repoRoot, serviceName: 'native-cjs-svc', anchors: anchorsOf() }));
  });
  after(() => fs.rmSync(outRoot, { recursive: true, force: true }));

  it('emits on TypeScript 6 and still reads the self-check from the native compiler', () => {
    assert.strictEqual(native.result.success, true, native.result.errors.join('; '));
    assert.ok(native.emitCalls > 0);
    assert.match(native.log, /declaration emit on TypeScript 6[^:]*: the native compiler refused the options/);
    assert.strictEqual(native.diagnosticsCalls, 0, native.log);
  });

  it('gives every alias the record TypeScript 6 gives it, and the same stub', () => {
    assert.deepStrictEqual(native.result.aliases, ts6.result.aliases);
    assert.deepStrictEqual(native.stubTexts, ts6.stubTexts);
  });
});

describe('capture v2: a package installed at another path is checked natively (carrick#3141)', { skip: SKIP }, () => {
  let outRoot: string;
  let native: Counted;
  let ts6: Counted;

  before(() => {
    outRoot = tempDir('carrick-capture-3141-installs-');
    const repoRoot = path.join(outRoot, 'repo');
    // A pnpm store: the service sees `@s/parent` only; `child` is reachable
    // only from parent's own store entry, so the stub resolves it through
    // the install the capture recorded, never from the service's root.
    const store = 'node_modules/.pnpm';
    const parent = `${store}/@s+parent@1.0.0/node_modules/@s/parent`;
    const child = `${store}/child@1.2.0/node_modules/child`;
    writeTree(repoRoot, {
      'tsconfig.json': TSCONFIG,
      [`${parent}/package.json`]: JSON.stringify({ name: '@s/parent', version: '1.0.0', types: 'index.d.ts', dependencies: { child: '^1.0.0' } }),
      [`${parent}/index.d.ts`]: "import type { Child } from 'child';\nexport declare function parentThing(): { child: Child };\n",
      [`${child}/package.json`]: JSON.stringify({ name: 'child', version: '1.2.0', types: 'index.d.ts' }),
      [`${child}/index.d.ts`]: 'export interface Child { name: string }\n',
    });
    fs.mkdirSync(path.join(repoRoot, store, '@s+parent@1.0.0', 'node_modules'), { recursive: true });
    fs.symlinkSync(path.join(repoRoot, child), path.join(repoRoot, store, '@s+parent@1.0.0', 'node_modules', 'child'), 'dir');
    fs.mkdirSync(path.join(repoRoot, 'node_modules', '@s'), { recursive: true });
    fs.symlinkSync(path.join(repoRoot, parent), path.join(repoRoot, 'node_modules', '@s', 'parent'), 'dir');
    ({ native, ts6 } = bothWays(outRoot, {
      repoRoot,
      serviceName: 'installs-svc',
      // The absolute path a printer names a type by (carrick#1174): the stub
      // names `child` bare, and only its install resolves it.
      anchors: [
        {
          kind: 'literal',
          alias: 'Endpoint_child_Response',
          type_text: `{ child: import("${path.join(repoRoot, child, 'index')}").Child }`,
          anchor_origin: 'llm-symbol',
        },
      ],
    }));
  });
  after(() => fs.rmSync(outRoot, { recursive: true, force: true }));

  it('names the package the stub reaches through its own install', () => {
    assert.strictEqual(ts6.result.success, true, ts6.result.errors.join('; '));
    const tree = [...ts6.stubTexts.values()].join('\n');
    assert.match(tree, /["']child["']/);
    assert.strictEqual(ts6.result.aliases[0].self_check, 'ok', JSON.stringify(ts6.result.aliases));
  });

  it('reads the self-check diagnostics from the native compiler', () => {
    assert.strictEqual(native.diagnosticsCalls, 0, native.log);
  });

  it('gives every alias the record TypeScript 6 gives it, and the same stub up to quote style', () => {
    assertSameCapture(native, ts6);
  });
});

describe('capture v2: a type only a pin makes nameable keeps the emit on TypeScript 6 (carrick#3141)', { skip: SKIP }, () => {
  let outRoot: string;
  let native: Counted;
  let ts6: Counted;

  before(() => {
    outRoot = tempDir('carrick-capture-3141-pin-name-');
    const repoRoot = path.join(outRoot, 'repo');
    const store = 'node_modules/.pnpm';
    const parent = `${store}/@s+parent@1.0.0/node_modules/@s/parent`;
    const child = `${store}/child@1.2.0/node_modules/child`;
    writeTree(repoRoot, {
      'tsconfig.json': TSCONFIG,
      [`${parent}/package.json`]: JSON.stringify({ name: '@s/parent', version: '1.0.0', types: 'index.d.ts' }),
      [`${parent}/index.d.ts`]: "import type { Child } from 'child';\nexport declare function parentThing(): { child: Child };\n",
      [`${child}/package.json`]: JSON.stringify({ name: 'child', version: '1.2.0', types: 'index.d.ts' }),
      [`${child}/index.d.ts`]: 'export interface Child { name: string }\n',
      // The inferred return type names `child`, which the service cannot
      // name (TS2883 on TypeScript 6, a partial emit). A pin for `child`
      // would let the native emit name it, so its answer is not taken.
      'src/handler.ts': "import { parentThing } from '@s/parent';\nexport function handler() { return parentThing().child; }\n",
    });
    fs.mkdirSync(path.join(repoRoot, store, '@s+parent@1.0.0', 'node_modules'), { recursive: true });
    fs.symlinkSync(path.join(repoRoot, child), path.join(repoRoot, store, '@s+parent@1.0.0', 'node_modules', 'child'), 'dir');
    fs.mkdirSync(path.join(repoRoot, 'node_modules', '@s'), { recursive: true });
    fs.symlinkSync(path.join(repoRoot, parent), path.join(repoRoot, 'node_modules', '@s', 'parent'), 'dir');
    ({ native, ts6 } = bothWays(outRoot, {
      repoRoot,
      serviceName: 'pin-name-svc',
      anchors: [{ kind: 'handler_return', alias: 'Endpoint_child_Response', symbol_name: 'handler', source_file: 'src/handler.ts', anchor_origin: 'llm-symbol' }],
    }));
  });
  after(() => fs.rmSync(outRoot, { recursive: true, force: true }));

  it('emits on TypeScript 6 and says why', () => {
    assert.ok(native.emitCalls > 0);
    assert.match(native.log, /the native emit named 'child' through a pin/);
  });

  it('gives every alias the record TypeScript 6 gives it, and the same stub', () => {
    assert.match(JSON.stringify(ts6.result.aliases), /declaration emit was skipped/);
    assert.deepStrictEqual(native.result.aliases, ts6.result.aliases);
    assert.deepStrictEqual(native.stubTexts, ts6.stubTexts);
  });
});

describe('capture v2: a Deno graph with npm: specifiers emits and self-checks natively (carrick#3141)', { skip: SKIP || (!hasDeno && 'deno is not installed') }, () => {
  let root: string;
  let native: Counted;
  let ts6: Counted;

  before(() => {
    root = tempDir('carrick-capture-3141-deno-');
    const repo = path.join(root, 'repo');
    writeTree(repo, {
      'deno.json': JSON.stringify({ imports: { zod: 'npm:zod@4.0.17' } }),
      'main.ts':
        'import { z } from "zod";\n' +
        'export const Count = z.object({ count: z.number() });\nexport type CountT = z.infer<typeof Count>;\n' +
        'export type N = import("npm:zod@4.0.17").ZodNumber;\nexport function handler() { return Count.parse({ count: 1 }); }\n',
    });
    const installed = spawnSync('deno', ['install', '--node-modules-dir=none'], { cwd: repo, encoding: 'utf8' });
    assert.strictEqual(installed.status, 0, installed.stderr);
    ({ native, ts6 } = bothWays(root, {
      repoRoot: repo,
      serviceName: 'deno-svc',
      anchors: [
        { kind: 'symbol', alias: 'Endpoint_count_Response', symbol_name: 'CountT', source_file: 'main.ts', anchor_origin: 'llm-symbol' },
        { kind: 'symbol', alias: 'Endpoint_n_Response', symbol_name: 'N', source_file: 'main.ts', anchor_origin: 'llm-symbol' },
        { kind: 'handler_return', alias: 'Endpoint_handler_Response', symbol_name: 'handler', source_file: 'main.ts', anchor_origin: 'llm-symbol' },
      ],
    }));
  });
  after(() => fs.rmSync(root, { recursive: true, force: true }));

  it('reads the self-check diagnostics from the native compiler', () => {
    assert.strictEqual(native.result.success, true, native.result.errors.join('; '));
    assert.strictEqual(native.diagnosticsCalls, 0, native.log);
  });

  it('emits the declarations on the native compiler', () => {
    assert.strictEqual(native.emitCalls, 0, native.log);
  });

  it('gives every alias the record TypeScript 6 gives it, and the same stub up to quote style', () => {
    assertSameCapture(native, ts6);
    const ok = native.result.aliases.filter((a) => a.self_check === 'ok').map((a) => a.alias);
    assert.deepStrictEqual(ok, ['Endpoint_count_Response', 'Endpoint_handler_Response']);
  });
});

describe('capture v2: a Deno graph with a node_modules folder self-checks natively (carrick#5433)', { skip: SKIP || (!hasDeno && 'deno is not installed') }, () => {
  // The self-check's tsconfig sits in the stub, whose `node_modules` link
  // points at the repo's. A `/// <reference types="node" />` in a package the
  // stub reaches then found the repo's `@types/node` natively, through the
  // default type roots beside the tsconfig, where TypeScript 6 had looked
  // only from its own working directory.
  let root: string;
  let native: Counted;
  let ts6: Counted;

  before(() => {
    root = tempDir('carrick-capture-5433-deno-');
    const repo = path.join(root, 'repo');
    writeTree(repo, {
      'deno.json': JSON.stringify({
        nodeModulesDir: 'auto',
        imports: { 'undici-types': 'npm:undici-types@7.19.2', '@types/node': 'npm:@types/node@25.6.0' },
      }),
      'main.ts': 'import type { FormData } from "undici-types";\nexport interface Upload { body: FormData; name: string }\n',
    });
    const installed = spawnSync('deno', ['install'], { cwd: repo, encoding: 'utf8' });
    assert.strictEqual(installed.status, 0, installed.stderr);
    assert.ok(fs.existsSync(path.join(repo, 'node_modules', '@types', 'node')), 'the repo has its own @types/node');
    ({ native, ts6 } = bothWays(root, {
      repoRoot: repo,
      serviceName: 'deno-modules-svc',
      anchors: [{ kind: 'symbol', alias: 'Endpoint_upload_Request', symbol_name: 'Upload', source_file: 'main.ts', anchor_origin: 'llm-symbol' }],
    }));
  });
  after(() => fs.rmSync(root, { recursive: true, force: true }));

  it('reads the self-check diagnostics from the native compiler', () => {
    assert.strictEqual(native.result.success, true, native.result.errors.join('; '));
    assert.strictEqual(native.diagnosticsCalls, 0, native.log);
  });

  it('gives every alias the record TypeScript 6 gives it, and the same stub up to quote style', () => {
    assertSameCapture(native, ts6);
  });
});

describe('pinned native run (carrick#3141)', { skip: SKIP }, () => {
  let dir: string;
  before(() => {
    dir = tempDir('carrick-native-pinned-');
    writeTree(dir, {
      'src/a.ts': 'import type { Z } from "npm:zod@3.22.4";\nimport type { D } from "dep";\nexport type A = { z: Z; d: D };\n',
      'src/b.ts': 'import type { D } from "dep";\nexport type B = D;\n',
      'cache/zod/index.d.ts': 'export interface Z { z: string }\n',
      'cache/dep1/index.d.ts': 'export interface D { v: 1 }\n',
      'cache/dep2/index.d.ts': 'export interface D { v: 2 }\n',
    });
  });
  after(() => fs.rmSync(dir, { recursive: true, force: true }));

  const options: ts.CompilerOptions = { noEmit: true, strict: true, module: ts.ModuleKind.ESNext, moduleResolution: ts.ModuleResolutionKind.Bundler, target: ts.ScriptTarget.ES2022, types: [] };
  /** A TypeScript 6 program whose host resolves bare specifiers by `table`,
   * per importer, as a Deno graph or an install fallback does. */
  const programWith = (table: (spec: string, from: string) => string | undefined) => {
    const host = ts.createCompilerHost(options);
    host.resolveModuleNames = (names, from) =>
      names.map((name) => {
        const file = table(name, from);
        return file ? { resolvedFileName: file, extension: ts.Extension.Dts, isExternalLibraryImport: true } : undefined;
      });
    return ts.createProgram([path.join(dir, 'src/a.ts'), path.join(dir, 'src/b.ts')], options, host);
  };
  const run = (program: ts.Program) =>
    runPinnedNativeTsc({
      compiler: NATIVE!,
      program,
      compilerOptions: { ...tsconfigCompilerOptions(options).compilerOptions },
      rootNames: [path.join(dir, 'src/a.ts'), path.join(dir, 'src/b.ts')],
      configDir: dir,
      writeFile: (file, text) => fs.writeFileSync(file, text),
      unlink: (file) => fs.unlinkSync(file),
    });

  it('resolves what a host resolved, npm: specifiers included, and reads the same program', () => {
    const program = programWith((spec) =>
      spec === 'npm:zod@3.22.4' ? path.join(dir, 'cache/zod/index.d.ts') : spec === 'dep' ? path.join(dir, 'cache/dep1/index.d.ts') : undefined
    );
    assert.deepStrictEqual(ts.getPreEmitDiagnostics(program).map((d) => d.code), []);
    const answer = run(program);
    assert.ok(answer.ok, !answer.ok ? answer.reason : '');
    assert.deepStrictEqual(answer.diagnostics, []);
    assert.ok(answer.program.files.includes(path.join(dir, 'cache/zod/index.d.ts')));
  });

  it('refuses to stand in where one specifier resolves to two files the native compiler cannot reach', () => {
    // One package name, two versions: `dep` from a.ts is v1, from b.ts v2.
    const program = programWith((spec, from) =>
      spec === 'npm:zod@3.22.4'
        ? path.join(dir, 'cache/zod/index.d.ts')
        : spec === 'dep'
          ? path.join(dir, from.endsWith('a.ts') ? 'cache/dep1/index.d.ts' : 'cache/dep2/index.d.ts')
          : undefined
    );
    const answer = run(program);
    assert.strictEqual(answer.ok, false);
    assert.match(!answer.ok ? answer.reason : '', /did not read .*dep[12]|'dep' from/);
  });

  it('reads type references from the type roots TypeScript 6 read, not from beside its own tsconfig (carrick#5433)', () => {
    // The tsconfig's folder holds `node_modules/@types/fixture5433`; the
    // TypeScript 6 program's working directory does not, so TypeScript 6
    // leaves the reference unresolved and the native run must too.
    const configDir = path.join(dir, 'beside-config');
    writeTree(configDir, { 'node_modules/@types/fixture5433/index.d.ts': 'declare const fixture5433: number;\n' });
    const root = path.join(dir, 'src/refs.ts');
    fs.writeFileSync(root, '/// <reference types="fixture5433" />\nexport type R = string;\n');
    const program = ts.createProgram([root], options, ts.createCompilerHost(options));
    const answer = runPinnedNativeTsc({
      compiler: NATIVE!,
      program,
      compilerOptions: { ...tsconfigCompilerOptions(options).compilerOptions },
      rootNames: [root],
      configDir,
      writeFile: (file, text) => fs.writeFileSync(file, text),
      unlink: (file) => fs.unlinkSync(file),
    });
    assert.ok(answer.ok, !answer.ok ? answer.reason : '');
    assert.ok(!answer.program.files.some((f) => f.includes('fixture5433')), answer.program.files.join('\n'));
  });

  it('refuses before running where a specifier resolves per importer and the native resolution would not (carrick#5433)', () => {
    // `dep` is v1 from a.ts and v2 from b.ts, from a cache no node_modules
    // walk reaches: a `paths` pin is one answer for every importer.
    const program = programWith((spec, from) =>
      spec === 'npm:zod@3.22.4'
        ? path.join(dir, 'cache/zod/index.d.ts')
        : spec === 'dep'
          ? path.join(dir, from.endsWith('a.ts') ? 'cache/dep1/index.d.ts' : 'cache/dep2/index.d.ts')
          : undefined
    );
    let spawned = 0;
    const answer = runPinnedNativeTsc({
      compiler: NATIVE!,
      program,
      compilerOptions: { ...tsconfigCompilerOptions(options).compilerOptions },
      rootNames: [path.join(dir, 'src/a.ts'), path.join(dir, 'src/b.ts')],
      configDir: dir,
      writeFile: () => {
        spawned++;
      },
      unlink: () => {},
    });
    assert.strictEqual(answer.ok, false);
    assert.match(!answer.ok ? answer.reason : '', /'dep' from .*a\.ts resolved to .*dep1.* on TypeScript 6, and no pin can say it/);
    assert.strictEqual(spawned, 0, 'no tsconfig was written: the native compiler never ran');
  });

  it('refuses to stand in where a specifier TypeScript 6 left unresolved resolves natively', () => {
    // The host leaves `dep` unresolved from b.ts only; a pin cannot say that.
    const program = programWith((spec, from) =>
      spec === 'npm:zod@3.22.4'
        ? path.join(dir, 'cache/zod/index.d.ts')
        : spec === 'dep' && from.endsWith('a.ts')
          ? path.join(dir, 'cache/dep1/index.d.ts')
          : undefined
    );
    const answer = run(program);
    if (answer.ok) assert.fail('a native run that cannot leave b.ts unresolved stood in');
  });
});

describe('capture engine choice (carrick#3133)', () => {
  it('runs tsgo by default where it is installed, and nothing where it is not', () => {
    assert.deepStrictEqual(captureCompiler(undefined, {}, () => '/x/tsc'), { engine: 'tsgo', tscPath: '/x/tsc', bound: undefined });
    assert.strictEqual(captureCompiler(undefined, {}, () => null), undefined);
  });
  it('stays on TypeScript 6 when asked', () => {
    assert.strictEqual(captureCompiler(undefined, { CARRICK_CAPTURE_ENGINE: 'typescript6' }, () => '/x/tsc'), undefined);
  });
  it('runs tsrs only from an executable that exists', () => {
    const exe = process.execPath;
    assert.deepStrictEqual(captureCompiler(undefined, { CARRICK_CAPTURE_ENGINE: 'tsrs', CARRICK_TSRS_PATH: exe }, () => '/x/tsc'), {
      engine: 'tsrs',
      tscPath: exe,
      bound: undefined,
    });
    assert.strictEqual(captureCompiler(undefined, { CARRICK_CAPTURE_ENGINE: 'tsrs', CARRICK_TSRS_PATH: '/nonesuch/tsrs' }, () => '/x/tsc'), undefined);
    assert.strictEqual(captureCompiler(undefined, { CARRICK_CAPTURE_ENGINE: 'tsrs' }, () => '/x/tsc'), undefined);
  });
  it('refuses an engine it does not know', () => {
    assert.strictEqual(captureCompiler(undefined, { CARRICK_CAPTURE_ENGINE: 'fast' }, () => '/x/tsc'), undefined);
  });
});

describe('native tsc lookup (carrick#3133)', () => {
  it('finds no native compiler where its platform package is not installed', () => {
    const empty = tempDir('carrick-no-native-');
    try {
      assert.strictEqual(nativeTscPath(empty, 'linux', 'nonesuch'), null);
    } finally {
      fs.rmSync(empty, { recursive: true, force: true });
    }
  });
});

describe('explainFiles listing (carrick#3141)', () => {
  it('reads files, library files, import and types edges, and skips diagnostics', () => {
    const dir = tempDir('carrick-explain-');
    try {
      const lib = path.join(dir, 'lib');
      writeTree(dir, { 'lib/tsc': '', 'lib/lib.es5.d.ts': '', 'lib/lib.d.ts': '', 'src/a.ts': '', 'src/b.d.ts': '', 'n/x.d.ts': '' });
      const out = [
        'lib/lib.d.ts',
        "  Default library for target 'es5'",
        'lib/lib.es5.d.ts',
        "  Library referenced via 'es5' from file 'lib/lib.d.ts'",
        "src/a.ts(1,1): error TS2307: Cannot find module 'q'.",
        '  Elaboration line.',
        'n/x.d.ts',
        '  Imported via "npm:x@1" from file \'src/a.ts\'',
        "  Type library referenced via 'x' from file 'src/b.d.ts' with packageId 'x@1'",
        'src/a.ts',
        "  Part of 'files' list in tsconfig.json",
        'src/b.d.ts',
        "  Part of 'files' list in tsconfig.json",
      ].join('\n');
      const program = explainedProgram(out, dir, { engine: 'tsgo', tscPath: path.join(lib, 'tsc'), bound: undefined });
      assert.deepStrictEqual(program.libs, ['lib.es5.d.ts']);
      assert.deepStrictEqual(program.files, [path.join(dir, 'n/x.d.ts'), path.join(dir, 'src/a.ts'), path.join(dir, 'src/b.d.ts')]);
      assert.deepStrictEqual(
        [...program.edges].sort(),
        [
          [`${path.join(dir, 'src/a.ts')}\0npm:x@1`, path.join(dir, 'n/x.d.ts')],
          [`${path.join(dir, 'src/b.d.ts')}\0types:x`, path.join(dir, 'n/x.d.ts')],
        ]
      );
    } finally {
      fs.rmSync(dir, { recursive: true, force: true });
    }
  });
});

describe('native tsc run guards (carrick#3133)', { skip: SKIP }, () => {
  let dir: string;
  before(() => {
    dir = tempDir('carrick-native-guard-');
    fs.writeFileSync(path.join(dir, 'a.ts'), "import { x } from './nope';\nexport type A = Missing;\n");
  });
  after(() => fs.rmSync(dir, { recursive: true, force: true }));

  const config = (compilerOptions: Record<string, unknown>) => {
    const file = path.join(dir, 'tsconfig.json');
    fs.writeFileSync(file, JSON.stringify({ compilerOptions, files: [path.join(dir, 'a.ts')] }));
    return file;
  };

  it('reads the diagnostics and the program files', () => {
    const run = runNativeTsc(NATIVE!, config({ noEmit: true, types: [] }), dir);
    assert.ok(run.ok, !run.ok ? run.reason : '');
    assert.deepStrictEqual(run.diagnostics.map((d) => d.code).sort(), [2304, 2307]);
    assert.ok(run.program.files.some((f) => f.endsWith(`${path.sep}a.ts`)));
  });

  it('refuses options the native compiler rejects rather than reading no diagnostics', () => {
    const run = runNativeTsc(NATIVE!, config({ noEmit: true, target: 'es5' }), dir);
    assert.strictEqual(run.ok, false);
    assert.match(!run.ok ? run.reason : '', /refused the options: TS5108/);
  });

  it('refuses a program that read a file outside the read bound', () => {
    const bound = { roots: [], allows: (file: string) => !file.endsWith('a.ts') };
    const run = runNativeTsc({ ...NATIVE!, bound }, config({ noEmit: true, types: [] }), dir);
    assert.strictEqual(run.ok, false);
    assert.match(!run.ok ? run.reason : '', /outside the read bound/);
  });

  it('never reads an out-of-memory end as a clean program', () => {
    const fake = path.join(dir, 'fake-tsc');
    fs.writeFileSync(fake, '#!/bin/sh\necho "fatal error: runtime: out of memory"\nexit 2\n', { mode: 0o755 });
    const run = runNativeTsc({ ...NATIVE!, tscPath: fake }, config({ noEmit: true }), dir);
    assert.strictEqual(run.ok, false);
  });

  it('never reads a diagnostic with no file as a clean program', () => {
    const fake = path.join(dir, 'fake-tsc-global');
    fs.writeFileSync(fake, '#!/bin/sh\necho "error TS6053: File not found."\nexit 1\n', { mode: 0o755 });
    const run = runNativeTsc({ ...NATIVE!, tscPath: fake }, config({ noEmit: true }), dir);
    assert.strictEqual(run.ok, false);
  });
});

describe('options as a tsconfig (carrick#3133)', () => {
  it('makes paths absolute against the directory they were written in, and drops baseUrl', () => {
    const { compilerOptions, unconverted } = tsconfigCompilerOptions({
      baseUrl: '/repo/app',
      paths: { '@/*': ['./src/*'] },
    } as ts.CompilerOptions);
    assert.deepStrictEqual(unconverted, []);
    assert.strictEqual(compilerOptions.baseUrl, undefined);
    assert.deepStrictEqual(compilerOptions.paths, { '@/*': [path.resolve('/repo/app', './src/*')] });
  });

  it('writes enum options by name', () => {
    const { compilerOptions } = tsconfigCompilerOptions({ target: ts.ScriptTarget.ES2022, module: ts.ModuleKind.ESNext });
    assert.deepStrictEqual(compilerOptions, { target: 'es2022', module: 'esnext' });
  });
});

describe('native compiler memory limit (carrick#3133)', () => {
  it('gives the compiler what is left of the sidecar heap cap', () => {
    assert.strictEqual(nativeMemoryLimit(['--max-old-space-size=8192'], 3000), '5192MiB');
  });
  it('never goes below the floor', () => {
    assert.strictEqual(nativeMemoryLimit(['--max-old-space-size=4096'], 4000), '512MiB');
  });
  it('sets none when the sidecar has no cap', () => {
    assert.strictEqual(nativeMemoryLimit([], 3000), undefined);
  });
});
