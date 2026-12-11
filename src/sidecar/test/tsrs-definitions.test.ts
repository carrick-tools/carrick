/**
 * Under the tsrs engine, ts-morph's `getDefinitionNodes` answers exactly as
 * TypeScript 6 does, and TypeScript 6's language service is never asked
 * (READY-tsrs-infer T6). Every identifier of a Deno fixture is looked up on
 * TypeScript 6 and then inside the facade, and the nodes must be the same:
 * an import followed through its alias, a re-export, a namespace member, a
 * method call, a constructor, a called arrow function, a shorthand property
 * with a contextual type, an object binding, a label, a function's added
 * property and a read through an index signature. The lookups are then made
 * again after a rewrite of the file, as the first call on the new program.
 *
 * The language service is counted at its object: every call into it, and
 * every program it builds. TypeScript 6 must build at least one (or the zero
 * under tsrs says nothing); tsrs must make no call at all.
 *
 * Needs the built addon (`CARRICK_TSRS_ADDON`) and Deno, so it runs in CI's
 * tsrs bridge job and is skipped elsewhere.
 */

import { describe, it, before, after } from 'node:test';
import * as assert from 'node:assert';
import * as fs from 'node:fs';
import * as os from 'node:os';
import * as path from 'node:path';
import { spawnSync } from 'node:child_process';
import { Node, type Project, type SourceFile } from 'ts-morph';
import { ProjectLoader } from '../src/project-loader.js';
import { replaceFileText } from '../src/program-files.js';
import { TSRS_ADDON_ENV } from '../src/tsrs-addon.js';
import { tsrsEngine } from '../src/tsrs-shadow.js';
import { answerOnTsrs } from '../src/tsrs/facade.js';

const hasDeno = spawnSync('deno', ['--version']).status === 0;
const addon = process.env[TSRS_ADDON_ENV];

const LIB = `export function handle(x: number): number {
  return x;
}
export class Store {
  constructor(readonly n: number) {}
  get(key: string): string {
    return key;
  }
}
export const make = (): number => 1;
export function tagged(): void {}
tagged.extra = 1;
`;

const BARREL = `export { handle as handler } from './lib.ts';
export * from './lib.ts';
`;

const USE = `import { handle, Store, make, tagged } from './lib.ts';
import { handler } from './barrel.ts';
import * as lib from './lib.ts';

const rec: Record<string, number> = {};

export function run(url: string): string {
  const body = JSON.stringify({ a: rec.anything });
  const store = new Store(1);
  store.get('k');
  handle(2);
  handler(3);
  make();
  lib.handle(4);
  const { n } = store;
  const total = n + tagged.extra;
  void fetch(url, { body, method: 'POST' });
  outer: for (const x of [total]) {
    if (x) break outer;
  }
  return body;
}
`;

/** A node as its file, span and kind: equal on both engines only when it is the same node. */
const place = (n: Node): string => `${path.basename(n.getSourceFile().getFilePath())}:${n.getPos()}-${n.getEnd()}:${n.getKindName()}`;

/** Every identifier of `file` with the places of its definition nodes. */
function lookups(file: SourceFile): Map<string, string[]> {
  const out = new Map<string, string[]>();
  file.forEachDescendant((n) => {
    if (Node.isIdentifier(n)) out.set(`${n.getText()}@${n.getStart()}`, n.getDefinitionNodes().map(place));
  });
  return out;
}

/** Counts calls into TypeScript 6's language service, and the programs it builds for them. */
function countLanguageService(project: Project): { calls: number; programs: number } {
  const service = project.getLanguageService().compilerObject as unknown as Record<string, unknown>;
  const getProgram = (service.getProgram as () => unknown).bind(service);
  const seen = new Set<unknown>();
  const count = { calls: 0, programs: 0 };
  for (const [name, value] of Object.entries(service)) {
    if (typeof value !== 'function') continue;
    service[name] = (...args: unknown[]) => {
      count.calls += 1;
      const answer = (value as (...a: unknown[]) => unknown).apply(service, args);
      const program = getProgram();
      if (!seen.has(program)) {
        seen.add(program);
        count.programs += 1;
      }
      return answer;
    };
  }
  return count;
}

describe('go-to-definition on the tsrs engine', { skip: !addon }, () => {
  let root: string;
  let tmp: string;
  const previousTmp = process.env.TMPDIR;

  before(() => {
    assert.ok(hasDeno, 'CARRICK_TSRS_ADDON is set but deno is not installed');
    root = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), 'carrick-tsrs-defs-')));
    tmp = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), 'carrick-tsrs-defs-tmp-')));
    process.env.TMPDIR = tmp;
    fs.writeFileSync(path.join(root, 'deno.json'), JSON.stringify({ compilerOptions: { strict: true } }));
    fs.writeFileSync(path.join(root, 'lib.ts'), LIB);
    fs.writeFileSync(path.join(root, 'barrel.ts'), BARREL);
    fs.writeFileSync(path.join(root, 'use.ts'), USE);
  });

  after(() => {
    process.env.TMPDIR = previousTmp;
    fs.rmSync(root, { recursive: true, force: true });
    fs.rmSync(tmp, { recursive: true, force: true });
  });

  it('answers every identifier as TypeScript 6 does, also first after a rewrite, without the language service', () => {
    const loader = new ProjectLoader({ repoRoot: root });
    assert.equal(loader.load().success, true);
    const project = loader.getProject();
    const engine = tsrsEngine(loader, () => {});
    assert.ok(!('signal' in engine), `engine: ${'signal' in engine ? engine.signal : ''}`);
    const counted = countLanguageService(project);
    const use = () => project.getSourceFileOrThrow(path.join(root, 'use.ts'));
    const program = () => project.getProgram().compilerObject;

    const onTsrs = () => {
      const zero = { ...counted };
      const tsrs = answerOnTsrs(engine.facade, program, () => lookups(use()));
      const asked = { calls: counted.calls - zero.calls, programs: counted.programs - zero.programs };
      return { tsrs, asked };
    };
    const rounds = (label: string, tsrsFirst: boolean) => {
      // After a rewrite tsrs goes first: its lookups are then the first calls on the new program.
      const early = tsrsFirst ? onTsrs() : undefined;
      const before = { ...counted };
      const ts6 = lookups(use());
      const ts6Service = { calls: counted.calls - before.calls, programs: counted.programs - before.programs };
      const { tsrs, asked } = early ?? onTsrs();
      assert.ok(!('signal' in tsrs), `${label}: tsrs fell back: ${'signal' in tsrs ? tsrs.signal : ''}`);
      assert.deepStrictEqual(Object.fromEntries(tsrs.results), Object.fromEntries(ts6), label);
      assert.ok(ts6Service.programs >= 1, `${label}: TypeScript 6's lookups built no language-service program`);
      assert.deepStrictEqual(asked, { calls: 0, programs: 0 }, `${label}: the language service was asked under tsrs`);
      return ts6;
    };

    const first = rounds('first program', false);
    const want = (key: string, places: string[]) => assert.deepStrictEqual(first.get(key), places, key);
    // The cases the fixture is for, pinned so a vacuous equality (both sides empty) cannot pass.
    const at = (text: string, nth = 0) => {
      let from = -1;
      for (let i = 0; i <= nth; i++) from = USE.indexOf(text, from + 1);
      return from;
    };
    want(`handle@${at('handle(2)')}`, [`lib.ts:0-${LIB.indexOf('\nexport class')}:FunctionDeclaration`]);
    want(`handler@${at('handler(3)')}`, [`lib.ts:0-${LIB.indexOf('\nexport class')}:FunctionDeclaration`]);
    want(`Store@${at('Store(1)')}`, [`lib.ts:${LIB.indexOf('\nexport class') }-${LIB.indexOf('\nexport const')}:ClassDeclaration`]);
    assert.ok((first.get(`get@${at("get('k')")}`) ?? []).some((p) => p.endsWith(':MethodDeclaration')), 'method call');
    assert.ok((first.get(`body@${at('body, method')}`) ?? []).length >= 2, 'shorthand with its contextual property');
    assert.deepStrictEqual(first.get(`anything@${at('anything')}`), [], 'index signature read');
    assert.ok((first.get(`outer@${at('outer;')}`) ?? []).some((p) => p.endsWith(':LabeledStatement')), 'label');

    // A rewrite: the lookups are the first calls on the new program.
    replaceFileText(use(), `// moved\n${USE}`);
    rounds('after a rewrite', true);
  });
});
