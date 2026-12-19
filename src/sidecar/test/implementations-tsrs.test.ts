/**
 * The `implementations` action under the tsrs engine (`tsrs-all`): tsrs's own
 * language service answers go-to-implementation over the bridge's program, and
 * every answer equals the run with the engine unset. `CARRICK_TS6_TRIPWIRE=1`
 * fails the request if TypeScript 6's checker or language service is asked
 * while the engine answers, so a silent fall-back cannot pass as a move.
 *
 * The tree is the implementations fixture with files added for each shape
 * go-to-implementation walks through: more implementers than the cap, an
 * abstract member, a function-typed property, a subclass, a shorthand member,
 * a parameter and property with a function type, text before a name that is
 * longer in UTF-8 than in UTF-16, a method a library file declares, and an
 * interface an installed package declares and implements itself.
 *
 * Needs the built addon (`CARRICK_TSRS_ADDON`), so it runs in CI's tsrs bridge
 * job and is skipped elsewhere.
 */

import { describe, it, before, after } from 'node:test';
import * as assert from 'node:assert';
import * as fs from 'node:fs';
import * as os from 'node:os';
import * as path from 'node:path';
import { fileURLToPath } from 'node:url';
import { ProjectLoader } from '../src/project-loader.js';
import { TSRS_ADDON_ENV } from '../src/tsrs-addon.js';
import { TYPE_ENGINE_ENV, tsrsEngine } from '../src/tsrs-shadow.js';
import { answerOnTsrs } from '../src/tsrs/facade.js';
import { TRIPWIRE_ENV, Ts6Tripwire } from '../src/tsrs/tripwire.js';
import { ENGINE_WAIT_MS, SidecarClient } from './helpers.js';

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const FIXTURE = path.join(__dirname, '..', '..', 'test', 'fixtures', 'implementations', 'repo');
const addon = process.env[TSRS_ADDON_ENV];

interface Answer {
  declaration: { symbol: string | null; decl_file: string | null } | null;
  implementations: Array<{ symbol: string | null; decl_file: string | null; decl_line: number | null }>;
  too_many: boolean;
  reason?: string;
}

const ADDED: Record<string, string> = {
  'many.ts': [
    'export interface Step {',
    '  run(): void;',
    '}',
    ...Array.from({ length: 17 }, (_, i) => `export class Step${i} implements Step { run(): void {} }`),
    'export function go(step: Step): void {',
    '  step.run();',
    '}',
    '',
  ].join('\n'),
  'shapes.ts': [
    "const label = 'é — 日本 🚀'; // wider in UTF-8 than in UTF-16",
    'export abstract class Job {',
    '  abstract start(): void;',
    '  abstract onDone: () => void;',
    '  constructor(readonly hook: (text: string) => void) {}',
    '}',
    'export class Mail extends Job {',
    '  start(): void {}',
    '  onDone = () => {};',
    '}',
    'export class LoudMail extends Mail {',
    '  override start(): void { super.start(); }',
    '}',
    'export interface Handlers {',
    '  save: (id: number) => void;',
    '  drop?: (id: number) => void;',
    '  unused(): void;',
    '}',
    'function save(id: number): void {}',
    'export const shorthand: Handlers = { save, drop(id) {}, unused() {} };',
    'export const arrows: Handlers = { save: (id) => {}, "drop": (id) => {}, unused: () => {} };',
    'export function run(job: Job, handlers: Handlers, cb: () => void, list: Iterable<string>): void {',
    '  job.start();',
    '  job.onDone();',
    '  job.hook(label);',
    '  handlers.save(1);',
    '  handlers.drop!(1);',
    '  handlers["unused"]();',
    '  cb();',
    '  list[Symbol.iterator]();',
    '  missing.call();',
    '}',
    'export const walk: Iterable<string> = { *[Symbol.iterator]() {} };',
    '',
  ].join('\n'),
};

/**
 * A callback whose return type depends on what its checker was asked first: `R<unknown, Error>` when it is asked
 * itself, `R<never, Error>` once the member call it is chained on (`h.handle`) was looked up. Looking that member
 * up is what go-to-implementation does.
 */
const ORDER = [
  'interface R<T, E> {',
  '  t: T;',
  '  e: E;',
  "  then<X extends R<unknown, unknown>>(f: (t: T) => X): R<X['t'], E | X['e']>;",
  '  then<U, F>(f: (t: T) => R<U, F>): R<U, E | F>;',
  '  mapErr<U>(f: (e: E) => U): R<T, U>;',
  "  or<X extends R<unknown, unknown>>(f: (e: E) => X): R<X['t'] | T, X['e']>;",
  '  or<U, A>(f: (e: E) => R<U, A>): R<U | T, A>;',
  '}',
  'declare function failed<T = never, E = unknown>(e: E): R<T, E>;',
  'declare const mark: R<void, Error>;',
  'export interface Handler { handle(): R<void, Error> }',
  'export const none: Handler = { handle: () => mark };',
  'export function run(handlers: R<Handler, Error>): R<void, Error> {',
  '  return handlers.mapErr((c) => c).then((h) =>',
  '    h.handle().or(',
  '      (e) => mark.then(() => failed(e)).mapErr(String)',
  '    )',
  '  ).then(() => mark).mapErr(() => new Error());',
  '}',
  '',
].join('\n');

/** An installed package whose second file names the first: the shadow's copy of it has an edited specifier. */
const PACKAGE: Record<string, string> = {
  'package.json': JSON.stringify({ name: 'sink', version: '1.0.0', types: './index.d.ts' }),
  'types.d.ts': 'export interface Sink {\n  write(text: string): void;\n}\n',
  'index.d.ts': [
    "import type { Sink } from './types';",
    "export type { Sink } from './types';",
    'export declare class FileSink implements Sink {',
    '  write(text: string): void;',
    '}',
    '',
  ].join('\n'),
};
const USES_PACKAGE = [
  "import { FileSink, type Sink } from 'sink';",
  'export class OwnSink implements Sink {',
  '  write(text: string): void {}',
  '}',
  'export class LoudSink extends FileSink {',
  '  override write(text: string): void {}',
  '}',
  'export function emit(sink: Sink): void {',
  '  sink.write("a");',
  '}',
  '',
].join('\n');

const QUERIES: Array<[string, string]> = [
  ['src/handlers.ts', "port.send('created', { id: 1 })"],
  ['src/handlers.ts', "port.send('deleted')"],
  ['src/many.ts', 'step.run()'],
  ['src/direct.ts', "new HttpPort().send('a')"],
  ['src/direct.ts', 'export async function direct'],
  ['src/port.ts', 'send'],
  ['src/shapes.ts', 'job.start()'],
  ['src/shapes.ts', 'job.onDone()'],
  ['src/shapes.ts', 'job.hook(label)'],
  ['src/shapes.ts', 'handlers.save(1)'],
  ['src/shapes.ts', 'handlers.save'],
  ['src/shapes.ts', 'handlers.drop!(1)'],
  ['src/shapes.ts', 'handlers["unused"]()'],
  ['src/shapes.ts', 'cb()'],
  ['src/shapes.ts', 'list[Symbol.iterator]()'],
  ['src/shapes.ts', 'missing.call()'],
  ['src/sink.ts', 'sink.write("a")'],
];

describe('implementations on the tsrs engine', { skip: !addon }, () => {
  let root: string;
  let repo: string;
  let tmp: string;

  before(() => {
    root = fs.realpathSync.native(fs.mkdtempSync(path.join(os.tmpdir(), 'carrick-impl-tsrs-')));
    repo = path.join(root, 'checkout');
    tmp = path.join(root, 'tmp');
    fs.mkdirSync(tmp);
    fs.cpSync(FIXTURE, repo, { recursive: true });
    for (const [name, text] of Object.entries(ADDED)) fs.writeFileSync(path.join(repo, 'src', name), text);
    fs.writeFileSync(path.join(repo, 'src', 'sink.ts'), USES_PACKAGE);
    fs.writeFileSync(path.join(repo, 'src', 'order.ts'), ORDER);
    const installed = path.join(repo, 'node_modules', 'sink');
    fs.mkdirSync(installed, { recursive: true });
    for (const [name, text] of Object.entries(PACKAGE)) fs.writeFileSync(path.join(installed, name), text);
  });

  after(() => {
    fs.rmSync(root, { recursive: true, force: true });
  });

  const span = (file: string, text: string): { file: string; start: number; end: number } => {
    const start = fs.readFileSync(path.join(repo, file), 'utf8').indexOf(text);
    assert.ok(start >= 0, `${text} is in ${file}`);
    return { file: path.join(repo, file), start, end: start + text.length };
  };

  const ask = async (env: NodeJS.ProcessEnv, queries = QUERIES): Promise<{ answers: Answer[]; stderr: string }> => {
    const client = new SidecarClient();
    await client.start({ ...process.env, TMPDIR: tmp, ...env });
    try {
      await client.send({ action: 'init', request_id: 'init', repo_root: repo, tsconfig_path: 'tsconfig.json', scan_root: repo }, ENGINE_WAIT_MS);
      const frame = await client.send<{ status: string; errors?: string[]; result?: { answers: Answer[] } }>(
        { action: 'implementations', request_id: 'impl', queries: queries.map(([file, text]) => span(file, text)), scan_root: repo },
        ENGINE_WAIT_MS
      );
      assert.strictEqual(frame.status, 'success', JSON.stringify(frame.errors));
      return { answers: frame.result?.answers ?? [], stderr: client.stderr() };
    } finally {
      await client.stop();
    }
  };
  const engineLines = (stderr: string): string[] => stderr.split('\n').filter((l) => /engine|tsrs|tripwire/i.test(l));

  it('tsrs answers with no TypeScript 6 checker or language service, and every answer equals the run with the engine unset', async () => {
    const ts6 = await ask({ [TYPE_ENGINE_ENV]: undefined });
    const tsrs = await ask({ [TYPE_ENGINE_ENV]: 'tsrs-all', [TRIPWIRE_ENV]: '1' });
    const line = /implementations engine: tsrs \((\d+) bridge call\(s\)\)/.exec(tsrs.stderr);
    assert.ok(line, engineLines(tsrs.stderr).join('\n'));
    assert.ok(Number(line[1]) > 0);
    assert.doesNotMatch(tsrs.stderr, /implementations engine: ts6/);
    assert.doesNotMatch(ts6.stderr, /implementations engine/);

    // Known positives: the shapes are there to be compared.
    const named = (text: string): Answer => ts6.answers[QUERIES.findIndex(([, t]) => t === text)];
    assert.strictEqual(named("port.send('deleted')").implementations.length, 3);
    assert.strictEqual(named('step.run()').too_many, true);
    assert.strictEqual(named('job.start()').implementations.length, 2);
    assert.ok(named('handlers.save(1)').implementations.length >= 2);
    assert.strictEqual(named('list[Symbol.iterator]()').declaration?.decl_file?.startsWith('lib:'), true);

    // In a declaration file the interface's own member is named too.
    const sink = named('sink.write("a")');
    assert.deepStrictEqual(
      [sink.declaration?.decl_file, ...sink.implementations.map((i) => i.decl_file)],
      ['node_modules/sink/types.d.ts', 'node_modules/sink/index.d.ts', 'node_modules/sink/types.d.ts', 'src/sink.ts', 'src/sink.ts']
    );

    QUERIES.forEach(([file, text], i) => assert.deepStrictEqual(tsrs.answers[i], ts6.answers[i], `${file} ${text}`));
    assert.strictEqual(tsrs.answers.length, ts6.answers.length);
  });

  it('a signal hands the whole request back to TypeScript 6, with the same answers', async () => {
    const ts6 = await ask({ [TYPE_ENGINE_ENV]: undefined });
    const back = await ask({ [TYPE_ENGINE_ENV]: 'tsrs-all', CARRICK_TSRS_FALLBACK_AT: '5' });
    assert.match(back.stderr, /implementations engine: ts6 \(forced_at_call\)/);
    assert.doesNotMatch(back.stderr, /implementations engine: tsrs/);
    assert.deepStrictEqual(back.answers, ts6.answers);
  });

  it('a later request reads what it would have read had implementations not been asked', async () => {
    const handlerType = async (first: boolean): Promise<string | undefined> => {
      const client = new SidecarClient();
      await client.start({ ...process.env, TMPDIR: tmp, [TYPE_ENGINE_ENV]: 'tsrs-all' });
      try {
        await client.send({ action: 'init', request_id: 'init', repo_root: repo, tsconfig_path: 'tsconfig.json', scan_root: repo }, ENGINE_WAIT_MS);
        if (first) {
          const queries = [span('src/order.ts', 'h.handle()')];
          await client.send({ action: 'implementations', request_id: 'impl', queries, scan_root: repo }, ENGINE_WAIT_MS);
          assert.match(client.stderr(), /implementations engine: tsrs/);
        }
        const line = ORDER.split('\n').findIndex((l) => l.includes('failed(e)')) + 1;
        const item = { file_path: path.join(repo, 'src/order.ts'), line_number: line, infer_kind: 'signature_return', alias: 'Handler' };
        const frame = await client.send<{ inferred_types?: Array<{ type_string: string }> }>(
          { action: 'infer', request_id: 'infer', requests: [item] },
          ENGINE_WAIT_MS
        );
        return frame.inferred_types?.[0]?.type_string;
      } finally {
        await client.stop();
      }
    };
    const alone = await handlerType(false);
    assert.match(alone ?? '', /^R</);
    assert.strictEqual(await handlerType(true), alone);
  });

  it('the tripwire fires on a TypeScript 6 checker or language service asked while the engine answers, caught or not', () => {
    const previous = { tripwire: process.env[TRIPWIRE_ENV], engine: process.env[TYPE_ENGINE_ENV], tmp: process.env.TMPDIR };
    Object.assign(process.env, { [TRIPWIRE_ENV]: '1', [TYPE_ENGINE_ENV]: 'tsrs-all', TMPDIR: tmp });
    try {
      const loader = new ProjectLoader({ repoRoot: repo, tsconfigPath: 'tsconfig.json' });
      loader.load();
      const used = tsrsEngine(loader, () => {});
      assert.ok('facade' in used, 'signal' in used ? used.signal : '');
      const project = loader.getProject();
      const asks: Record<string, () => unknown> = {
        checker: () => project.getProgram().compilerObject.getTypeChecker(),
        service: () => project.getLanguageService().compilerObject.getProgram(),
      };
      for (const [what, run] of Object.entries(asks)) {
        run(); // outside the engine's answer it is TypeScript 6's own, and gives one
        assert.throws(() => answerOnTsrs(used.facade, run), Ts6Tripwire, what);
        const swallowed = (): void => {
          try {
            run();
          } catch {
            // as a per-item catch in an action would
          }
        };
        assert.throws(() => answerOnTsrs(used.facade, swallowed), Ts6Tripwire, `${what}, caught`);
      }
      assert.deepStrictEqual(answerOnTsrs(used.facade, () => 'nothing asked'), {
        results: 'nothing asked',
        handedBack: { questions: new Set(), readings: 0, signals: [] },
      });
    } finally {
      for (const [name, value] of [[TRIPWIRE_ENV, previous.tripwire], [TYPE_ENGINE_ENV, previous.engine], ['TMPDIR', previous.tmp]] as const) {
        if (value === undefined) delete process.env[name];
        else process.env[name] = value;
      }
    }
  });
});
