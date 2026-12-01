/**
 * The request rules a held check reads (`heldRequestWire`, carrick#5284 PR A).
 *
 * (1) Agreement: for each fixture schema, the type the compiler engine
 *     publishes for a route's request body (`schemaContract(value, 'input')`,
 *     read through an `infer` request) and `__carrick_ReqRead<typeof schema>`
 *     are mutually assignable, by the native compiler.
 * (2) A value with none of the schema members reads `unknown` (abstains), and a
 *     schema with no keys reads `{}`.
 * (3) The declarations compile inside `declare namespace __C {}` beside `wire`,
 *     `tolerances` and `message`, and the shadow answer carries them.
 *
 * Libraries: `zod` (3.25 here) is a real dependency of the engine, and its
 * `zod/v4` entry is real zod 4. The other two libraries are hand-written
 * declaration files written into the fixture project, shaped like theirs: one
 * exposes `_input`/`_output`/`parse` and no Standard Schema member (the shape
 * of zod before 3.24), one only `~standard.types` (the shape of valibot).
 */
import assert from 'node:assert/strict';
import * as fs from 'node:fs';
import * as os from 'node:os';
import * as path from 'node:path';
import { fileURLToPath } from 'node:url';
import { spawnSync } from 'node:child_process';
import { describe, it, before, after } from 'node:test';
import { judgeTolerances } from '../src/capture/check-probe.js';
import { heldRequestWire, heldMessageWire, heldWire } from '../src/held-shadow.js';
import { nativeTsc } from './held-shadow-support.js';
import { SidecarClient, SIDECAR_PATH } from './helpers.js';

const here = path.dirname(fileURLToPath(import.meta.url));
const SIDECAR_ROOT = path.resolve(here, '..', '..');
const FRAMEWORK = path.join(SIDECAR_ROOT, 'test', 'fixtures', 'sample-repo', 'node_modules', 'context-framework', 'index.d.ts');

/** A library shaped like zod before 3.24: `_input`, `_output` and `parse`, no `~standard`. */
const LEGACY_LIB = `
export interface Schema<Out, In = Out> { readonly _output: Out; readonly _input: In; parse(data: unknown): Out; }
type Flat<T> = { [K in keyof T]: T[K] };
type OptKeys<S> = { [K in keyof S]: undefined extends (S[K] extends Schema<any, infer I> ? I : never) ? K : never }[keyof S];
export declare function str(): Schema<string>;
export declare function num(): Schema<number>;
export declare function withDefault<O, I>(s: Schema<O, I>, v: O): Schema<O, I | undefined>;
export declare function obj<S extends Record<string, Schema<any, any>>>(shape: S): Schema<
  Flat<{ [K in keyof S]: S[K] extends Schema<infer O, any> ? O : never }>,
  Flat<{ [K in Exclude<keyof S, OptKeys<S>>]: S[K] extends Schema<any, infer I> ? I : never } & { [K in OptKeys<S>]?: S[K] extends Schema<any, infer I> ? I : never }>
>;
`;

/** A library shaped like valibot: its types only through `~standard.types`. */
const STANDARD_LIB = `
export interface Schema<In, Out = In> { readonly '~standard': { readonly version: 1; readonly vendor: string; readonly types?: { readonly input: In; readonly output: Out } | undefined } }
type Flat<T> = { [K in keyof T]: T[K] };
type OptKeys<S> = { [K in keyof S]: undefined extends (S[K] extends Schema<infer I, any> ? I : never) ? K : never }[keyof S];
export declare function str(): Schema<string>;
export declare function num(): Schema<number>;
export declare function opt<I, O>(s: Schema<I, O>): Schema<I | undefined, O | undefined>;
export declare function fallback<I, O>(s: Schema<I, O>, v: O): Schema<I | undefined, O>;
export declare function obj<S extends Record<string, Schema<any, any>>>(shape: S): Schema<
  Flat<{ [K in Exclude<keyof S, OptKeys<S>>]: S[K] extends Schema<infer I, any> ? I : never } & { [K in OptKeys<S>]?: S[K] extends Schema<infer I, any> ? I : never }>,
  Flat<{ [K in keyof S]: S[K] extends Schema<any, infer O> ? O : never }>
>;
`;

/** `[name, expression]`; every expression is a route's body schema. */
const CASES: Array<[string, string]> = [
  ['z3_plain', `z3.object({ name: z3.string(), qty: z3.number().optional() })`],
  ['z3_default', `z3.object({ name: z3.string(), qty: z3.number().default(1) })`],
  ['z3_transform', `z3.object({ tags: z3.string().transform((s) => s.split(',')) })`],
  ['z3_pipe', `z3.object({ n: z3.string().pipe(z3.string().min(1)) })`],
  ['z3_union', `z3.discriminatedUnion('kind', [z3.object({ kind: z3.literal('a'), a: z3.string() }), z3.object({ kind: z3.literal('b'), b: z3.number().optional() })])`],
  ['z3_extend', `z3.object({ id: z3.string() }).extend({ note: z3.string().optional() })`],
  ['z4_plain', `z4.object({ name: z4.string(), qty: z4.number().optional() })`],
  ['z4_default', `z4.object({ name: z4.string(), qty: z4.number().default(1) })`],
  ['z4_transform', `z4.object({ tags: z4.string().transform((s) => s.split(',')) })`],
  ['z4_pipe', `z4.object({ n: z4.string().pipe(z4.string().min(1)) })`],
  ['z4_union', `z4.discriminatedUnion('kind', [z4.object({ kind: z4.literal('a'), a: z4.string() }), z4.object({ kind: z4.literal('b'), b: z4.number().optional() })])`],
  ['z4_extend', `z4.object({ id: z4.string() }).extend({ note: z4.string().optional() })`],
  ['legacy_default', `legacy.obj({ name: legacy.str(), qty: legacy.withDefault(legacy.num(), 1) })`],
  ['std_default', `std.obj({ name: std.str(), note: std.opt(std.str()), qty: std.fallback(std.num(), 1) })`],
];

function write(file: string, text: string): void {
  fs.mkdirSync(path.dirname(file), { recursive: true });
  fs.writeFileSync(file, text);
}

function routesSource(): string {
  const lines = [
    `import { Router, validator } from 'context-framework';`,
    `import * as z3 from 'zod';`,
    `import * as z4 from 'zod/v4';`,
    `import * as legacy from 'legacy-lib';`,
    `import * as std from 'standard-lib';`,
    `export const router = new Router();`,
  ];
  for (const [name, expr] of CASES) {
    lines.push(`export const S_${name} = ${expr};`);
    lines.push(`router.post('/${name}', validator('json', S_${name}), async (c) => {`);
    lines.push(`  const body = c.req.valid('json');`);
    lines.push(`  return c.json({ body });`);
    lines.push(`});`);
  }
  return lines.join('\n') + '\n';
}

/** Every rule a held overlay carries, in its order: wire, tolerances, message, request. */
function allDeclarations(): string {
  return [...heldWire(), ...judgeTolerances('__carrick_').declarations, ...heldMessageWire(), ...heldRequestWire()].join('\n');
}

function tscErrors(root: string): string[] {
  const run = spawnSync(nativeTsc(), ['-p', path.join(root, 'tsconfig.json'), '--pretty', 'false'], { cwd: root, encoding: 'utf8' });
  return run.stdout.split('\n').filter((l) => /error TS\d+/.test(l));
}

describe('the held request rules agree with the compiler engine', () => {
  let root: string;
  const published = new Map<string, string>();
  const client = new SidecarClient();

  before(async () => {
    root = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), 'carrick-held-req-')));
    write(
      path.join(root, 'tsconfig.json'),
      JSON.stringify({
        compilerOptions: { target: 'ES2022', module: 'ESNext', moduleResolution: 'bundler', strict: true, noEmit: true, skipLibCheck: true, lib: ['es2022', 'dom'] },
        include: ['src/**/*', 'probe.ts'],
      })
    );
    const nm = path.join(root, 'node_modules');
    fs.mkdirSync(nm, { recursive: true });
    fs.symlinkSync(path.join(SIDECAR_ROOT, 'node_modules', 'zod'), path.join(nm, 'zod'), 'dir');
    write(path.join(nm, 'context-framework', 'index.d.ts'), fs.readFileSync(FRAMEWORK, 'utf8'));
    for (const [name, text] of [['legacy-lib', LEGACY_LIB], ['standard-lib', STANDARD_LIB]]) {
      write(path.join(nm, name, 'package.json'), JSON.stringify({ name, version: '1.0.0', types: 'index.d.ts' }));
      write(path.join(nm, name, 'index.d.ts'), text);
    }
    write(path.join(root, 'src', 'routes.ts'), routesSource());

    await client.start();
    await client.send({ action: 'init', request_id: 'init', repo_root: root });
    const file = path.join(root, 'src', 'routes.ts');
    const source = fs.readFileSync(file, 'utf8');
    for (const [name] of CASES) {
      const start = source.indexOf(`router.post('/${name}'`);
      let depth = 0;
      let end = start;
      for (let i = start; i < source.length; i += 1) {
        if (source[i] === '(') depth += 1;
        if (source[i] === ')' && --depth === 0) {
          end = i + 1;
          break;
        }
      }
      const answer = await client.send<{ inferred_types?: Array<{ alias: string; type_string: string }> }>({
        action: 'infer',
        request_id: `infer-${name}`,
        requests: [{ file_path: file, alias: name, infer_kind: 'request_body', line_number: source.slice(0, start).split('\n').length, span_start: start, span_end: end }],
      });
      const text = answer.inferred_types?.find((t) => t.alias === name)?.type_string;
      assert.ok(text, `the engine published no request type for ${name}`);
      published.set(name, text);
    }
  });

  after(async () => {
    await client.stop();
    fs.rmSync(root, { recursive: true, force: true });
  });

  it('a published type and the held read are mutually assignable, schema by schema', () => {
    const probe = [
      `import { ${CASES.map(([n]) => `S_${n}`).join(', ')} } from './src/routes';`,
      `declare namespace __C {\n${allDeclarations()}\n}`,
      `type Both<A, B> = [A] extends [B] ? ([B] extends [A] ? true : false) : false;`,
      `type Assert<T extends true> = T;`,
      ...CASES.flatMap(([name]) => [
        `type E_${name} = ${published.get(name)};`,
        `export type A_${name} = Assert<Both<E_${name}, __C.__carrick_ReqRead<typeof S_${name}>>>;`,
      ]),
    ].join('\n');
    write(path.join(root, 'probe.ts'), probe + '\n');
    assert.deepEqual(tscErrors(root), []);
  });

  it('a value with none of the schema members reads unknown, and a schema with no keys reads {}', () => {
    const probe = [
      `import * as z4 from 'zod/v4';`,
      `declare namespace __C {\n${allDeclarations()}\n}`,
      `type Assert<T extends true> = T;`,
      `declare const typeboxLike: { static: { a: string } };`,
      `export type Abstains = Assert<__C.__carrick_IsUnknown<__C.__carrick_ReqRead<typeof typeboxLike>>>;`,
      `const emptyBody = z4.object({});`,
      `type Empty = __C.__carrick_ReqRead<typeof emptyBody>;`,
      `export type AcceptsAField = Assert<[{ a: string }] extends [Empty] ? true : false>;`,
      `type NoKeysOfEmpty = __C.__carrick_NoKeys<Record<string, never>>;`,
      `export type ReadsEmptyObject = Assert<[NoKeysOfEmpty] extends [{}] ? ([{}] extends [NoKeysOfEmpty] ? true : false) : false>;`,
    ].join('\n');
    write(path.join(root, 'probe.ts'), probe + '\n');
    assert.deepEqual(tscErrors(root), []);
  });

  it('the declarations compile inside declare namespace __C, with no diagnostic', () => {
    write(path.join(root, 'probe.ts'), `declare namespace __C {\n${allDeclarations()}\n}\nexport {};\n`);
    assert.deepEqual(tscErrors(root), []);
  });
});

describe('heldRequestWire', () => {
  it('names only prefixed declarations and does not redeclare the other rules', () => {
    const text = heldRequestWire().join('\n');
    assert.deepEqual(text.match(/(?<!__carrick_)\b(IsFormBody|IsByteBody|SchemaOut|SchemaIn|IsSchema|NoKeys|NotWeakR|ReqRead|ReqSilent|ReqExpected|ReqSent)\b/g), null);
    const declared = heldRequestWire().map((l) => /^type (\w+)/.exec(l)?.[1]);
    const others = [...heldMessageWire(), ...heldWire(), ...judgeTolerances('__carrick_').declarations];
    for (const line of others) {
      const name = /^type (\w+)/.exec(line)?.[1];
      assert.ok(!declared.includes(name), `redeclares ${name}`);
    }
  });

  it('write_shadow carries the request rules beside the message rules', () => {
    const fixture = path.join(SIDECAR_ROOT, 'test', 'fixtures', 'held-node');
    const run = spawnSync('node', [SIDECAR_PATH], {
      cwd: os.tmpdir(),
      input:
        [
          { action: 'init', request_id: 'i', repo_root: fixture, scan_root: fixture },
          { action: 'write_shadow', request_id: 's', out_dir: fs.mkdtempSync(path.join(os.tmpdir(), 'held-req-shadow-')) },
          { action: 'shutdown', request_id: 'x' },
        ]
          .map((l) => JSON.stringify(l))
          .join('\n') + '\n',
      encoding: 'utf8',
      timeout: 120_000,
      maxBuffer: 64 * 1024 * 1024,
    });
    const answer = run.stdout
      .split('\n')
      .filter((l) => l.trim().startsWith('{'))
      .map((l) => JSON.parse(l) as Record<string, any>)
      .find((a) => a.request_id === 's');
    assert.ok(answer && answer.status === 'success', run.stdout + run.stderr);
    assert.deepEqual(answer.request, heldRequestWire());
    assert.deepEqual(answer.message, heldMessageWire());
  });
});
