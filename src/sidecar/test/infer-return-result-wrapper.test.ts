/**
 * carrick#5519 (T1, read 3): a handler that returns a success-or-error result
 * wrapper through a helper that unwraps it answers the success type.
 *
 * A route helper takes the handler, awaits what it returns, and sends the
 * success member (`if (r.isOk()) res.json(r.value)`). The handler's return
 * read published the wrapper (both branches, with their methods), which is the
 * helper's bookkeeping and not what crosses the wire.
 *
 * Two facts decide it, neither of them a name:
 *  - the function the handler is handed to reads members out of what the
 *    handler returns, so the wrapper is not sent whole;
 *  - the wrapper is a result carrier whose success side is told from its
 *    failure side by the platform's error shape (the carrier read of
 *    carrick#1376).
 * Where either is missing the return is left as written: a wrapper the
 * framework sends whole is the body, and a carrier whose failure side has no
 * error shape cannot be told apart here (carrick#1376 abstains the same way).
 */

import { describe, it, before, after } from 'node:test';
import * as assert from 'node:assert';
import * as fs from 'node:fs';
import * as os from 'node:os';
import * as path from 'node:path';
import { SidecarClient } from './helpers.js';

const ROUTES_TS = `interface Res {
  json(body: unknown): void;
  status(code: number): Res;
}
interface Req {
  params: { id: string };
}

export interface Receipt {
  id: string;
  total: number;
}

class Ok<T, E> {
  readonly ok = true as const;
  constructor(readonly value: T) {}
  isOk(): this is Ok<T, E> {
    return true;
  }
}
class Err<T, E> {
  readonly ok = false as const;
  constructor(readonly error: E) {}
  isOk(): this is Ok<T, E> {
    return false;
  }
}
export type ResultLike<T, E> = Ok<T, E> | Err<T, E>;

/** A thenable of a result, as a result library writes its async form. */
export class ResultTask<T, E> implements PromiseLike<ResultLike<T, E>> {
  constructor(private readonly inner: Promise<ResultLike<T, E>>) {}
  then<A, B>(
    ok?: ((value: ResultLike<T, E>) => A | PromiseLike<A>) | null,
    bad?: ((reason: unknown) => B | PromiseLike<B>) | null
  ): PromiseLike<A | B> {
    return this.inner.then(ok, bad);
  }
}

export class LoadFailure extends Error {
  code = 0;
}
export class PlainFailure {
  constructor(readonly code: number) {}
}

declare function loadTask(id: string): ResultTask<Receipt, LoadFailure>;
declare function loadPromised(id: string): Promise<ResultLike<Receipt, LoadFailure>>;
declare function loadPlain(id: string): ResultTask<Receipt, PlainFailure>;

/** The reply helper: awaits the handler's result and sends its success member. */
export function route<T, E>(handler: (req: Req) => PromiseLike<ResultLike<T, E>>) {
  return async (req: Req, res: Res) => {
    const result = await handler(req);
    if (result.isOk()) return res.json(result.value);
    return res.status(500).json({ error: String(result.error) });
  };
}

/** A helper that sends what the handler returns whole. */
export function whole<T>(handler: (req: Req) => PromiseLike<T>) {
  return async (req: Req, res: Res) => res.json(await handler(req));
}

/** Reads the success member, then sends the result whole. */
export function logged<T, E>(handler: (req: Req) => PromiseLike<ResultLike<T, E>>) {
  return async (req: Req, res: Res) => {
    const result = await handler(req);
    if (result.isOk()) console.log(result.value);
    return res.json(result);
  };
}

/** Builds its own body around the success member. */
export function enveloped<T, E>(handler: (req: Req) => PromiseLike<ResultLike<T, E>>) {
  return async (req: Req, res: Res) => {
    const result = await handler(req);
    if (result.isOk()) return res.json({ data: result.value });
    return res.status(500).json({ failed: true });
  };
}

export const getTask = route((req) => loadTask(req.params.id));
export const getLogged = logged((req) => loadTask(req.params.id));
export const getEnveloped = enveloped((req) => loadTask(req.params.id));
export const getPromised = route(async (req) => loadPromised(req.params.id));
export const getPlain = route((req) => loadPlain(req.params.id));
export const getWhole = whole((req) => loadTask(req.params.id));
export function unhanded(req: Req) {
  return loadTask(req.params.id);
}
`;

interface Inferred {
  alias: string;
  type_string: string;
  primary_type_symbol?: string;
}

const collapse = (text: string): string => text.replace(/\s+/g, ' ').trim();

describe('carrick#5519 read 3: a result wrapper a helper unwraps answers its success type', () => {
  let client: SidecarClient;
  let repoDir: string;
  let routesPath: string;

  before(async () => {
    repoDir = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), 'carrick-5519-result-')));
    fs.mkdirSync(path.join(repoDir, 'src'), { recursive: true });
    fs.writeFileSync(
      path.join(repoDir, 'tsconfig.json'),
      JSON.stringify({
        compilerOptions: {
          strict: true,
          module: 'esnext',
          moduleResolution: 'bundler',
          target: 'es2022',
          lib: ['es2022'],
          skipLibCheck: true,
        },
        include: ['src'],
      })
    );
    routesPath = path.join(repoDir, 'src', 'routes.ts');
    fs.writeFileSync(routesPath, ROUTES_TS);
    client = new SidecarClient();
    await client.start();
    await client.send({ action: 'init', request_id: 'init', repo_root: repoDir });
  });

  after(async () => {
    await client.stop();
    fs.rmSync(repoDir, { recursive: true, force: true });
  });

  /** The `function_return` read of the function on the line holding `text`. */
  async function returnOf(text: string): Promise<Inferred> {
    const lines = ROUTES_TS.split('\n');
    const index = lines.findIndex((line) => line.includes(text));
    assert.ok(index >= 0, `${text} must be in the fixture`);
    const alias = `${text}@${index + 1}`;
    const res = await client.send<{ inferred_types?: Inferred[] }>({
      action: 'infer',
      request_id: alias,
      requests: [
        { file_path: routesPath, line_number: index + 1, infer_kind: 'function_return', alias },
      ],
    });
    const inferred = (res.inferred_types ?? []).find((t) => t.alias === alias);
    assert.ok(inferred, `${alias} must be answered`);
    return inferred;
  }

  it('answers the success type of a result thenable the helper unwraps', async () => {
    const read = await returnOf('export const getTask');
    assert.strictEqual(collapse(read.type_string), '{ id: string; total: number; }');
    assert.strictEqual(read.primary_type_symbol, 'Receipt');
  });

  it('answers the success type of a promised result the helper unwraps', async () => {
    const read = await returnOf('export const getPromised');
    assert.strictEqual(collapse(read.type_string), '{ id: string; total: number; }');
    assert.strictEqual(read.primary_type_symbol, 'Receipt');
  });

  it('leaves a result whose failure side has no error shape as written', async () => {
    const read = await returnOf('export const getPlain');
    assert.match(collapse(read.type_string), /error: \{ code: number; \}/);
    assert.match(collapse(read.type_string), /value: \{ id: string; total: number; \}/);
  });

  it('leaves a result the helper sends whole as written', async () => {
    const read = await returnOf('export const getWhole');
    assert.match(collapse(read.type_string), /value: \{ id: string; total: number; \}/);
  });

  it('leaves a result the helper reads but then sends whole as written', async () => {
    const read = await returnOf('export const getLogged');
    assert.match(collapse(read.type_string), /value: \{ id: string; total: number; \}/);
  });

  it('leaves a result whose success member the helper builds its own body around as written', async () => {
    const read = await returnOf('export const getEnveloped');
    assert.match(collapse(read.type_string), /value: \{ id: string; total: number; \}/);
  });

  it('leaves a result no helper is handed as written', async () => {
    const read = await returnOf('export function unhanded');
    assert.match(collapse(read.type_string), /value: \{ id: string; total: number; \}/);
  });
});
