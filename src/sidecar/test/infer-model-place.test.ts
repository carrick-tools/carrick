/**
 * Model-built index T3: the `expression` read at a place a model found for
 * one operation side, sent with the place's kind and the side's role.
 *
 * - `schema`: a schema value is read as its output type, as the request
 *   schema reads elsewhere read it (`schemaOutputType`).
 * - `annotation`: the type the declaration states.
 * - `type_argument`: the type a call's one type argument names.
 * - A serving side's reply prints in the form it is sent in: a `Date` member
 *   is the string it serialises to, as the reply read prints it. Every other
 *   side prints the declared type, and a request with no place is read as
 *   before.
 */

import { describe, it, before, after } from 'node:test';
import * as assert from 'node:assert';
import * as fs from 'node:fs';
import * as os from 'node:os';
import * as path from 'node:path';
import { fileURLToPath } from 'node:url';
import { SidecarClient } from './helpers.js';

const ROUTES_TS = `class Schema<Out> {
  readonly _output!: Out;
  parse(input: unknown): Out {
    return input as Out;
  }
}

export interface AuditEntry {
  actor: string;
  at: Date;
}

export interface ReportJobPayload {
  report: string;
  pages: number;
}

declare function fetchJson<T>(url: string): Promise<T>;

const AuditBody = new Schema<AuditEntry>();

function readBody(raw: unknown) {
  return AuditBody.parse(raw);
}

export function postAudit(raw: unknown) {
  const body = readBody(raw);
  const reply = { saved: body, at: new Date() };
  return reply;
}

export function runReport(payload: ReportJobPayload) {
  return payload.pages;
}

export async function loadReport() {
  const report = await fetchJson<ReportJobPayload>('/reports/latest');
  return report;
}

/** Looks like a schema and states no output. */
const Loose = { check(input: unknown) { return input; } };
/** Holds schemas and is none. */
const Bodies = { audit: AuditBody, again: AuditBody };

export function readLoose(raw: unknown) {
  return [Loose.check(raw), Bodies.audit];
}

export function sendReport(report: ReportJobPayload) {
  return fetchJson<ReportJobPayload>(
    '/reports/' + report.report
  );
}
`;

/**
 * Quotes that are close to one node and not exactly one: a trailing comma, a
 * statement, a signature tail, a type argument with no call. The lib's own
 * `Response` stands for a framework's transport object.
 */
const PLACES_TS = `declare class Schema<Out> {
  readonly _output: Out;
  parse(input: unknown): Out;
}

export interface Input {
  name: string;
  limit: number;
}

export interface Reply {
  ok: boolean;
  at: Date;
}

interface StoredShape {
  slot: string;
}

interface Sibling {
  rank: number;
}

declare const InputSchema: Schema<Input>;
declare const stored: StoredShape;
declare const user: { id: string };
declare function send<T>(url: string): Promise<T>;
declare function load(): Reply;
declare function respond(body: unknown, init?: { status?: number }): Response;
declare function pass(): Response;
declare const rawBody: unknown;

export const routeOptions = {
  body: InputSchema,
  limit: 1,
};

export const parsed = {
  body: InputSchema.parse(rawBody),
  limit: 1,
};

export const reference = {
  id: user.id,
  name: 'x',
};

export function build(): Reply {
  const reply: Reply = {
    ok: true,
    at: new Date(),
  };
  return reply;
}

export function parseIt(raw: unknown) {
  return InputSchema.parse(raw);
}

export async function fetchIt(): Promise<Reply> {
  return send<Reply>('/reply');
}

export const typed = send<Sibling>('/sibling');

export async function inlineTail(): Promise<{ id: string }> {
  return { id: 'a' };
}

export function mixedTail(item: Reply): Reply & { flag: boolean } {
  return { ...item, flag: true };
}

export function shapedParams(a: { id: string }, b: Input) {
  return [a, b];
}

export function twoTypes(a: Reply, b: Input) {
  return [a, b];
}

export function twoDecls() {
  const a: Reply = load(), b: Reply = load();
  return [a, b];
}

export function shorten(link: string) {
  return respond({ url: link });
}

export function shortenStatement(link: string) {
  return respond({
    url: link,
  });
}

export function rejects(ok: boolean, link: string) {
  if (!ok) {
    return respond({ error: 'bad link' }, { status: 400 });
  }
  return respond({ url: link });
}

export function onlyRejects() {
  return respond({ error: 'always' }, { status: 400 });
}

export function forward() {
  return pass();
}

declare function post(url: string, init: { method: string; body: string }): Promise<unknown>;

export function resetKey(taskId: string, key: string) {
  return post('/keys/' + key + '/reset', {
    method: 'POST',
    body: JSON.stringify({ taskId }),
  });
}

export function mintCredentials(id: string) {
  return post('/builds/' + id, {
    method: 'POST',
    body: '{}',
  });
}

export function resetWithReplacer(taskId: string) {
  return post('/keys/reset', {
    method: 'POST',
    body: JSON.stringify({ taskId }, ['taskId']),
  });
}

export function sendText(noteText: string) {
  return post('/notes', {
    method: 'POST',
    body: noteText,
  });
}

export function sendChained(key: string) {
  return post('/chained/' + key, { method: 'POST', body: JSON.stringify({ key }) }).then((r) => r);
}

export function sendForm() {
  return post('/forms', {
    method: 'POST',
    body: 'ping=1',
  });
}

declare const client: {
  submitCompletion(req: { id: string; body: object }): Promise<unknown>;
};

export async function submit(done: boolean, id: string, checkpoint: string, error: string) {
  if (done) {
    const result = await client.submitCompletion({
      id, body: { success: true, checkpoint },
    });
    return result;
  } else {
    const result = await client.submitCompletion({
      id, body: { success: false, error },
    });
    return result;
  }
}

export interface Item {
  sku: string;
  qty: number;
}

declare function get(path: string): Promise<{ ok: boolean; data: unknown }>;
declare function use(value: unknown): void;

export async function loadItem() {
  const r = await get("/item");
  use(r.data as Item);
}

export async function loadStock() {
  const s = await get("/stock");
  use(s.data satisfies Item);
  use(s.data);
}

export async function loadInline() {
  use((await get("/inline")).data as Item);
}

export async function loadOther() {
  const first = await get("/first");
  const second = await get("/second");
  use(first.ok);
  use(second.data as Item);
}
`;

/** A file the side's program does not hold (outside the tsconfig include). */
const OUTSIDE_TS = `export const stray = { lost: true };
`;

/** The same shapes through the installed schema library, both its APIs. */
const ZODDED_TS = `import { z } from 'zod';
import { z as z4 } from 'zod/v4';

const NoteBody = z.object({ author: z.string(), pinned: z.boolean().optional() });
const TagBody = z4.object({ label: z4.string(), weight: z4.number() });

export function readNote(raw: unknown) {
  return NoteBody.parse(raw);
}

export function readTag(raw: unknown) {
  return TagBody.parse(raw);
}

const ActionBody = z.discriminatedUnion('action', [
  z.object({ action: z.literal('enable'), code: z.string() }),
  z.object({ action: z.literal('disable') }),
]);

const SizeBody = z
  .object({ name: z.string(), size: z.number() })
  .strict();

export function readAction(raw: unknown) {
  return ActionBody.safeParse(raw);
}

const KindBody = z.object({ kind: z.literal('a').default('a'), size: z.number().optional() });
const PageBody = z4.object({ page: z4.coerce.number(), label: z4.string().default('x') });
`;

/** A package of the same repository that the side's program holds. */
const SHARED_TS = `import { z } from 'zod';

export const PackedBody = z.object({ packed: z.boolean() });
`;

interface Inferred {
  alias: string;
  type_string: string;
  any_provenance?: { path: string; reason: string }[];
  place_member_read?: true;
}

type Place = {
  kind: 'expression' | 'annotation' | 'type_argument' | 'schema';
  role: 'producer' | 'consumer';
  part: 'request' | 'response';
  /** The line of the call the side belongs to. */
  site_line?: number;
};

const KIND_DECL =
  "KindBody = z.object({ kind: z.literal('a').default('a'), size: z.number().optional() })";
const PAGE_DECL =
  "PageBody = z4.object({ page: z4.coerce.number(), label: z4.string().default('x') })";

const collapse =(text: string): string => text.replace(/\s+/g, ' ').trim();

describe('model-built index T3: the read at a model-found place', () => {
  let client: SidecarClient;
  let repoDir: string;
  let routesPath: string;
  let zoddedPath: string;
  let outsidePath: string;
  let placesPath: string;
  let sharedPath: string;

  before(async () => {
    repoDir = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), 'carrick-t3-place-')));
    fs.mkdirSync(path.join(repoDir, 'src'), { recursive: true });
    fs.writeFileSync(
      path.join(repoDir, 'tsconfig.json'),
      JSON.stringify({
        compilerOptions: {
          strict: true,
          module: 'esnext',
          moduleResolution: 'bundler',
          target: 'es2022',
          lib: ['es2022', 'dom'],
          skipLibCheck: true,
        },
        include: ['src', 'packages'],
      })
    );
    routesPath = path.join(repoDir, 'src', 'routes.ts');
    fs.writeFileSync(routesPath, ROUTES_TS);
    fs.mkdirSync(path.join(repoDir, 'outside'), { recursive: true });
    outsidePath = path.join(repoDir, 'outside', 'stray.ts');
    fs.writeFileSync(outsidePath, OUTSIDE_TS);
    fs.mkdirSync(path.join(repoDir, 'packages', 'shared'), { recursive: true });
    sharedPath = path.join(repoDir, 'packages', 'shared', 'schemas.ts');
    fs.writeFileSync(sharedPath, SHARED_TS);
    placesPath = path.join(repoDir, 'src', 'places.ts');
    fs.writeFileSync(placesPath, PLACES_TS);
    zoddedPath = path.join(repoDir, 'src', 'zodded.ts');
    fs.writeFileSync(zoddedPath, ZODDED_TS);
    // The compiler engine's own installed copy of the schema library.
    const sidecar = path.join(path.dirname(fileURLToPath(import.meta.url)), '..', '..');
    fs.mkdirSync(path.join(repoDir, 'node_modules'), { recursive: true });
    fs.symlinkSync(
      path.join(sidecar, 'node_modules', 'zod'),
      path.join(repoDir, 'node_modules', 'zod'),
      'dir'
    );
    client = new SidecarClient();
    await client.start();
    await client.send({ action: 'init', request_id: 'init', repo_root: repoDir });
  });

  after(async () => {
    await client.stop();
    fs.rmSync(repoDir, { recursive: true, force: true });
  });

  /** The `expression` read at the first occurrence of `quote`, as a place. */
  async function readAt(
    quote: string,
    place?: Place,
    source: 'routes' | 'zodded' | 'outside' | 'shared' | 'places' = 'routes',
    nth = 1
  ): Promise<Inferred> {
    const text = { routes: ROUTES_TS, zodded: ZODDED_TS, outside: OUTSIDE_TS, shared: SHARED_TS, places: PLACES_TS }[
      source
    ];
    let start = -1;
    for (let i = 0; i < nth; i++) start = text.indexOf(quote, start + 1);
    assert.ok(start >= 0, `${quote} must be in the fixture`);
    const line = text.slice(0, start).split('\n').length;
    const alias = `${source}:${quote}@${line}#${nth}:${place ? place.kind : 'none'}`;
    const res = await client.send<{ inferred_types?: Inferred[] }>({
      action: 'infer',
      request_id: alias,
      requests: [
        {
          file_path: {
            routes: routesPath,
            zodded: zoddedPath,
            outside: outsidePath,
            shared: sharedPath,
            places: placesPath,
          }[source],
          line_number: line,
          span_start: start,
          span_end: start + quote.length,
          infer_kind: 'expression',
          alias,
          ...(place ? { place } : {}),
        },
      ],
    });
    const inferred = (res.inferred_types ?? []).find((t) => t.alias === alias);
    assert.ok(inferred, `${alias} must be answered`);
    return inferred;
  }

  const serving = (part: Place['part']): Place => ({ kind: 'schema', role: 'producer', part });

  it("reads an installed schema library's object schema as its output type", async () => {
    const read = await readAt('NoteBody', serving('request'), 'zodded');
    const text = collapse(read.type_string);
    assert.match(text, /author: string/, text);
    assert.match(text, /pinned\?: boolean \| undefined/, text);
    assert.doesNotMatch(text, /Zod/, text);
  });

  it("reads the same library's newer API schema as its output type", async () => {
    const read = await readAt('TagBody.parse(raw)', serving('request'), 'zodded');
    const text = collapse(read.type_string);
    assert.match(text, /label: string/, text);
    assert.match(text, /weight: number/, text);
    assert.doesNotMatch(text, /Zod/, text);
  });

  it("reads a schema built by a quoted call as that call's own value", async () => {
    const read = await readAt("z.discriminatedUnion('action', [", serving('request'), 'zodded');
    const text = collapse(read.type_string);
    assert.match(text, /action: "enable"/, text);
    assert.match(text, /action: "disable"/, text);
    assert.doesNotMatch(text, /Zod/, text);
  });

  it('still reads the object of a safeParse call', async () => {
    const read = await readAt('ActionBody.safeParse(raw)', serving('request'), 'zodded');
    assert.match(collapse(read.type_string), /action: "enable"/);
  });

  it("reads the initializer's schema for a quote on a declaration's first line", async () => {
    const read = await readAt('const SizeBody = z', serving('request'), 'zodded');
    const text = collapse(read.type_string);
    assert.match(text, /name: string/, text);
    assert.match(text, /size: number/, text);
  });

  it("reads a schema in another package's file that the program holds", async () => {
    const read = await readAt(
      'PackedBody = z.object({ packed: z.boolean() })',
      serving('request'),
      'shared'
    );
    assert.match(collapse(read.type_string), /packed: boolean/);
  });

  it("reads a serving request's schema as what a caller sends: a defaulted member is optional", async () => {
    const read = await readAt(KIND_DECL, serving('request'), 'zodded');
    const text = collapse(read.type_string);
    assert.match(text, /kind\?: "a"/, text);
  });

  it("reads a serving response's schema as the parsed output: a defaulted member is required", async () => {
    const read = await readAt(KIND_DECL, serving('response'), 'zodded');
    const text = collapse(read.type_string);
    assert.match(text, /kind: "a"/, text);
    assert.doesNotMatch(text, /kind\?/, text);
  });

  it("reads a consuming request's schema as what a caller sends", async () => {
    const read = await readAt(KIND_DECL, { kind: 'schema', role: 'consumer', part: 'request' }, 'zodded');
    assert.match(collapse(read.type_string), /kind\?: "a"/);
  });

  it("reads a consuming response's schema as the parsed output", async () => {
    const read = await readAt(KIND_DECL, { kind: 'schema', role: 'consumer', part: 'response' }, 'zodded');
    const text = collapse(read.type_string);
    assert.match(text, /kind: "a"/, text);
  });

  it("reads a coerced member of a request schema as the own read does: the output, labelled", async () => {
    const read = await readAt(PAGE_DECL, serving('request'), 'zodded');
    const text = collapse(read.type_string);
    assert.match(text, /page: number/, text);
    assert.match(text, /label\?: string/, text);
    assert.deepStrictEqual(
      (read.any_provenance ?? []).map((p) => [p.path, p.reason]),
      [['page', 'coerced_input']]
    );
  });

  it('reads an installed schema with no place as the schema itself', async () => {
    const read = await readAt('NoteBody', undefined, 'zodded');
    assert.match(collapse(read.type_string), /Zod/);
  });

  it('reads a schema parse call as the output type', async () => {
    const read = await readAt('AuditBody.parse(raw)', serving('request'));
    assert.strictEqual(collapse(read.type_string), 'AuditEntry');
  });

  it("reads a schema's parse member as the schema's output type", async () => {
    const read = await readAt('AuditBody.parse', serving('request'));
    assert.strictEqual(collapse(read.type_string), 'AuditEntry');
  });

  it('reads a schema value as its output type', async () => {
    const read = await readAt('AuditBody = new Schema<AuditEntry>()', serving('request'));
    assert.strictEqual(collapse(read.type_string), 'AuditEntry');
  });

  it('reads the same schema value with no place as the schema itself', async () => {
    const read = await readAt('AuditBody = new Schema<AuditEntry>()');
    assert.strictEqual(collapse(read.type_string), 'Schema<AuditEntry>');
  });

  const reply = '{ saved: body, at: new Date() }';

  it("prints a serving side's reply in its JSON wire form", async () => {
    const read = await readAt(reply, { kind: 'expression', role: 'producer', part: 'response' });
    const text = collapse(read.type_string);
    assert.match(text, /at: string/, text);
    assert.doesNotMatch(text, /Date/, text);
  });

  it('prints any other side as declared', async () => {
    const read = await readAt(reply, { kind: 'expression', role: 'consumer', part: 'response' });
    assert.match(collapse(read.type_string), /Date/);
  });

  it('prints the same expression with no place as declared', async () => {
    const read = await readAt(reply);
    assert.match(collapse(read.type_string), /Date/);
  });

  it('reads an annotation as the type it states', async () => {
    const read = await readAt('payload: ReportJobPayload', {
      kind: 'annotation',
      role: 'consumer',
      part: 'request',
    });
    assert.strictEqual(collapse(read.type_string), 'ReportJobPayload');
  });

  it("reads a call's one type argument", async () => {
    const read = await readAt("fetchJson<ReportJobPayload>('/reports/latest')", {
      kind: 'type_argument',
      role: 'consumer',
      part: 'response',
    });
    assert.strictEqual(collapse(read.type_string), 'ReportJobPayload');
  });
  const refused = (read: Inferred): void => {
    assert.strictEqual(read.type_string, 'unknown', read.type_string);
    assert.strictEqual(read.any_provenance?.[0]?.reason, 'question_failed_check');
  };

  it('refuses a schema-like value that states no output type', async () => {
    refused(await readAt('Loose', serving('request')));
  });

  it('refuses a container of schemas under the schema kind', async () => {
    refused(await readAt('Bodies', serving('request')));
  });

  it('refuses a quoted function under the annotation kind', async () => {
    refused(
      await readAt('export function runReport(payload: ReportJobPayload) {', {
        kind: 'annotation',
        role: 'consumer',
        part: 'request',
      })
    );
  });

  it('refuses a call with no type argument under the type argument kind', async () => {
    refused(
      await readAt('readBody(raw)', { kind: 'type_argument', role: 'consumer', part: 'request' })
    );
  });

  it('refuses a quote that is not one node, never reading what contains it', async () => {
    refused(await readAt('body = readBody(', { kind: 'expression', role: 'consumer', part: 'request' }));
  });

  it("reads a node the quote is the first line of", async () => {
    const read = await readAt(
      'fetchJson<ReportJobPayload>(',
      { kind: 'type_argument', role: 'consumer', part: 'response' },
      'routes',
      2
    );
    assert.strictEqual(collapse(read.type_string), 'ReportJobPayload');
  });

  it("refuses a file the side's program does not hold", async () => {
    refused(await readAt('{ lost: true }', { kind: 'expression', role: 'consumer', part: 'request' }, 'outside'));
  });

  describe('a request body written as JSON text (carrick#5602)', () => {
    const sends: Place = { kind: 'expression', role: 'consumer', part: 'request' };

    it("reads a quoted serialiser call as the value it serialises", async () => {
      const read = await readAt('JSON.stringify({ taskId })', sends, 'places');
      assert.match(collapse(read.type_string), /^\{ taskId: string;? ?\}$/, read.type_string);
    });

    it('reads a body that is a JSON string literal as the value it holds', async () => {
      const read = await readAt("'{}'", sends, 'places');
      assert.strictEqual(collapse(read.type_string), '{}', read.type_string);
    });

    it('reads a located body that is a JSON string literal as the value it holds', async () => {
      const start = PLACES_TS.indexOf("'{}'");
      const alias = 'jsontext-request-body';
      const res = await client.send<{ inferred_types?: Inferred[] }>({
        action: 'infer',
        request_id: alias,
        requests: [
          {
            file_path: placesPath,
            line_number: PLACES_TS.slice(0, start).split('\n').length,
            span_start: start,
            span_end: start + 4,
            infer_kind: 'request_body',
            alias,
          },
        ],
      });
      const read = (res.inferred_types ?? []).find((t) => t.alias === alias);
      assert.strictEqual(collapse(read?.type_string ?? ''), '{}', read?.type_string);
    });

    it('refuses a serialiser call with a replacer', async () => {
      refused(await readAt("JSON.stringify({ taskId }, ['taskId'])", sends, 'places'));
    });

    it('refuses a quoted body that is a string literal holding no JSON', async () => {
      refused(await readAt("'ping=1'", sends, 'places'));
    });

    it('leaves a located body that is a string literal holding no JSON to the read it had', async () => {
      const start = PLACES_TS.indexOf("'ping=1'");
      const alias = 'text-request-body';
      const res = await client.send<{ inferred_types?: Inferred[] }>({
        action: 'infer',
        request_id: alias,
        requests: [
          {
            file_path: placesPath,
            line_number: PLACES_TS.slice(0, start).split('\n').length,
            span_start: start,
            span_end: start + 8,
            infer_kind: 'request_body',
            alias,
          },
        ],
      });
      const read = (res.inferred_types ?? []).find((t) => t.alias === alias);
      assert.strictEqual(collapse(read?.type_string ?? ''), '"ping=1"', read?.type_string);
      assert.strictEqual(read?.any_provenance?.length ?? 0, 0);
    });

    it('keeps string for a body that is a real string', async () => {
      const read = await readAt('noteText', sends, 'places', 2);
      assert.strictEqual(collapse(read.type_string), 'string', read.type_string);
    });
  });

  describe('a place that reads a member of the call result (carrick#5738)', () => {
    const lineOfCall = (call: string): number =>
      PLACES_TS.slice(0, PLACES_TS.indexOf(call)).split('\n').length;
    const response = (call: string): Place => ({
      kind: 'expression',
      role: 'consumer',
      part: 'response',
      site_line: lineOfCall(call),
    });

    it('marks `x.data as T` as a member read of the bound result', async () => {
      const read = await readAt('r.data as Item', response('const r = await get("/item")'), 'places');
      assert.strictEqual(read.place_member_read, true);
      assert.strictEqual(collapse(read.type_string), 'Item');
    });

    it('marks `x.data satisfies T` and the bare member', async () => {
      const call = 'const s = await get("/stock")';
      const satisfied = await readAt('s.data satisfies Item', response(call), 'places');
      assert.strictEqual(satisfied.place_member_read, true);
      const bare = await readAt('s.data', response(call), 'places', 2);
      assert.strictEqual(bare.place_member_read, true);
    });

    it('marks a member read straight off the awaited call', async () => {
      const read = await readAt(
        '(await get("/inline")).data as Item',
        response('use((await get("/inline"))'),
        'places'
      );
      assert.strictEqual(read.place_member_read, true);
    });

    it('does not mark the call itself, whose type is the envelope', async () => {
      const read = await readAt('await get("/item")', response('const r = await get("/item")'), 'places');
      assert.strictEqual(read.place_member_read, undefined);
    });

    it('does not mark a member of a result another call bound', async () => {
      const read = await readAt('second.data as Item', response('const first = await get("/first")'), 'places');
      assert.strictEqual(read.place_member_read, undefined);
    });

    it('does not mark a request place or an unplaced read', async () => {
      const call = 'const r = await get("/item")';
      const request = await readAt('r.data as Item', { ...response(call), part: 'request' }, 'places');
      assert.strictEqual(request.place_member_read, undefined);
      const none = await readAt('r.data as Item', undefined, 'places');
      assert.strictEqual(none.place_member_read, undefined);
    });
  });

  describe('a request place and the call the side belongs to (carrick#5605)', () => {
    const CALL = 'const result = await client.submitCompletion({';
    const lineOf = (quote: string, nth: number): number => {
      let at = -1;
      for (let i = 0; i < nth; i++) at = PLACES_TS.indexOf(quote, at + 1);
      return PLACES_TS.slice(0, at).split('\n').length;
    };
    const sendsAt = (site: number): Place => ({
      kind: 'expression',
      role: 'consumer',
      part: 'request',
      site_line: site,
    });

    it('refuses a quote that is the request call statement itself', async () => {
      const read = await readAt(CALL, sendsAt(lineOf(CALL, 2)), 'places', 2);
      refused(read);
      assert.match(JSON.stringify(read.any_provenance), /is the request call itself/);
    });

    it('refuses a quote that lies at another call of the same text', async () => {
      const read = await readAt(CALL, sendsAt(lineOf(CALL, 2)), 'places', 1);
      refused(read);
      assert.match(JSON.stringify(read.any_provenance), /lies at another call/);
    });

    it('refuses a quote that is the request call under a chain on the same line', async () => {
      const quote = "post('/chained/' + key, { method: 'POST', body: JSON.stringify({ key }) })";
      const read = await readAt(quote, sendsAt(lineOf(quote, 1)), 'places');
      refused(read);
      assert.match(JSON.stringify(read.any_provenance), /is the request call itself/);
    });

    it('checks nothing when the side states no line', async () => {
      const quote = "JSON.stringify({ key })";
      const read = await readAt(quote, sendsAt(0), 'places');
      assert.match(collapse(read.type_string), /^\{ key: string;? ?\}$/, read.type_string);
    });

    it('still reads the body object the call sends', async () => {
      const body = '{ success: false, error }';
      const read = await readAt(body, sendsAt(lineOf(CALL, 2)), 'places');
      assert.match(collapse(read.type_string), /success: boolean|success: false/, read.type_string);
    });

    it("still reads a quoted serialiser call inside the side's own call", async () => {
      const quote = 'JSON.stringify({ taskId })';
      const read = await readAt(quote, sendsAt(lineOf("return post('/keys/' + key", 1)), 'places');
      assert.match(collapse(read.type_string), /^\{ taskId: string;? ?\}$/, read.type_string);
    });
  });

  describe('a quote that is close to one node', () => {
    const consumes = (kind: Place['kind']): Place => ({ kind, role: 'consumer', part: 'response' });
    const places = (quote: string, place: Place, nth = 1): Promise<Inferred> =>
      readAt(quote, place, 'places', nth);

    it('trailing comma: a property quoted with its comma reads as its schema value', async () => {
      const read = await places('body: InputSchema,', serving('request'));
      assert.strictEqual(collapse(read.type_string), 'Input');
    });

    it('trailing comma: a property holding a parse call reads the schema it parses', async () => {
      const read = await places('body: InputSchema.parse(rawBody),', serving('request'));
      assert.strictEqual(collapse(read.type_string), 'Input');
    });

    it('trailing comma: a property assignment under the expression kind stays refused', async () => {
      refused(await places('id: user.id,', { kind: 'expression', role: 'producer', part: 'response' }));
    });

    it('no comma: a property assignment under the expression kind is refused, never read as the whole value', async () => {
      refused(await places('id: user.id', { kind: 'expression', role: 'producer', part: 'response' }));
    });

    it('no comma: a property holding a schema reads the schema', async () => {
      const read = await places('body: InputSchema', serving('request'));
      assert.strictEqual(collapse(read.type_string), 'Input');
    });

    it('trailing comma: a number property under the expression kind stays refused', async () => {
      refused(await places('limit: 1,', { kind: 'expression', role: 'consumer', part: 'request' }));
    });

    it('declaration: a variable declaration quoted for its annotation reads the type it states', async () => {
      const read = await places('const reply: Reply = {', consumes('annotation'));
      assert.strictEqual(collapse(read.type_string), 'Reply');
    });

    it('declaration: a variable declaration quoted as an expression reads its initializer', async () => {
      const read = await places('const reply: Reply = {', consumes('expression'));
      assert.match(collapse(read.type_string), /ok: true; at: Date/);
    });

    it('declaration: a statement with two declarations is refused', async () => {
      refused(await places('const a: Reply = load(), b: Reply = load();', consumes('annotation')));
      refused(await places('const a: Reply = load(), b: Reply = load();', consumes('expression')));
    });

    it('signature tail: the one return type node inside the quote is the annotation', async () => {
      const read = await places('): Promise<Reply> {', consumes('annotation'));
      assert.strictEqual(collapse(read.type_string), 'Reply');
    });

    it('signature tail: a quote holding two type nodes is refused', async () => {
      refused(await places('(a: Reply, b: Input)', consumes('annotation')));
    });

    it('signature tail: a tail with an inline object type reads its return type', async () => {
      const read = await places('): Promise<{ id: string }> {', consumes('annotation'));
      assert.strictEqual(collapse(read.type_string), '{ id: string; }');
    });

    it('signature tail: a tail holding an intersection reads the intersection', async () => {
      const read = await places('): Reply & { flag: boolean } {', consumes('annotation'));
      assert.strictEqual(collapse(read.type_string), 'Reply & { flag: boolean; }');
    });

    it('signature tail: two siblings stay refused even when one holds an inline object', async () => {
      refused(await places('(a: { id: string }, b: Input)', consumes('annotation')));
    });

    it('type argument with no call: callee<T> reads T', async () => {
      const read = await places('send<Reply>', consumes('type_argument'));
      assert.strictEqual(collapse(read.type_string), 'Reply');
    });

    it('return statement: a schema parse under a return reads the schema value', async () => {
      const read = await places('return InputSchema.parse(raw);', serving('request'));
      assert.strictEqual(collapse(read.type_string), 'Input');
    });

    it('return statement: an expression under a return reads the returned expression', async () => {
      const read = await places('return InputSchema.parse(raw);', consumes('expression'));
      assert.strictEqual(collapse(read.type_string), 'Input');
    });

    it('bare type name: an annotation quoted as a name reads the type', async () => {
      const read = await places('StoredShape', consumes('annotation'), 2);
      assert.strictEqual(collapse(read.type_string), 'StoredShape');
    });

    it('bare type name: a type argument quoted as a name reads the type', async () => {
      const read = await places('Sibling', consumes('type_argument'), 2);
      assert.strictEqual(collapse(read.type_string), 'Sibling');
    });

    it('a quote that matches one node exactly reads as before', async () => {
      const read = await places("send<Sibling>('/sibling')", consumes('type_argument'));
      assert.strictEqual(collapse(read.type_string), 'Sibling');
    });

    it('pins what a type-node read prints for a Date member', async () => {
      const declared = await places('const reply: Reply = {', consumes('annotation'));
      const sent = await places('const reply: Reply = {', {
        kind: 'annotation',
        role: 'producer',
        part: 'response',
      });
      // A type-node read names the type on a declared side and expands it,
      // with the member in its wire form, on a serving side's reply.
      assert.strictEqual(collapse(declared.type_string), 'Reply');
      assert.strictEqual(collapse(sent.type_string), '{ ok: boolean; at: string; }');
    });
  });

  describe("a route's reply reads the body, never the response object", () => {
    const replying = (kind: Place['kind'] = 'expression'): Place => ({
      kind,
      role: 'producer',
      part: 'response',
    });
    const places = (quote: string, place: Place, nth = 1): Promise<Inferred> =>
      readAt(quote, place, 'places', nth);

    it('reads the body a reply call states', async () => {
      const read = await places('respond({ url: link })', replying());
      const text = collapse(read.type_string);
      assert.match(text, /url: string/, text);
      assert.doesNotMatch(text, /headers|Response/, text);
    });

    it('reads the body of a quoted return statement', async () => {
      const read = await places('return respond({ url: link });', replying());
      const text = collapse(read.type_string);
      assert.match(text, /url: string/, text);
      assert.doesNotMatch(text, /headers|Response/, text);
    });

    it('reads the body of a reply quoted by its first line', async () => {
      const read = await places('return respond({', replying(), 2);
      assert.match(collapse(read.type_string), /url: string/);
    });

    it('reads the body of a reply that sits beside an error branch', async () => {
      const read = await places('respond({ url: link })', replying(), 2);
      assert.match(collapse(read.type_string), /url: string/);
    });

    it('refuses a reply whose only branch states an error status', async () => {
      refused(await places("respond({ error: 'always' }, { status: 400 })", replying()));
    });

    it('refuses a reply that hands back a response it did not build', async () => {
      refused(await places('pass()', replying(), 2));
    });

    it('reads a consuming side as before: the response object, not a body', async () => {
      const read = await places('respond({ url: link })', {
        kind: 'expression',
        role: 'consumer',
        part: 'response',
      });
      assert.doesNotMatch(collapse(read.type_string), /url: string/);
    });
  });
});

/**
 * A type place on a serving side that names a framework response type reads
 * the body type that response type carries (carrick#5737). The stub package
 * stands for a framework: `Reply<T>` is its response type, and the body type
 * is the argument its body read yields, found by structure.
 */
const REPLY_STUB_DTS = `export interface Reply<T> {
  ok: boolean;
  statusText: string;
  redirected: boolean;
  json(): Promise<T>;
  text(): Promise<string>;
}
export interface Plain {
  ok: boolean;
  statusText: string;
  redirected: boolean;
  json(): Promise<unknown>;
}
export interface Both<A, B> {
  ok: boolean;
  statusText: string;
  redirected: boolean;
  first(): Promise<A>;
  second(): Promise<B>;
}
`;

const REPLY_TS = `import type { Reply, Plain, Both } from 'reply-kit';

export type Item = { id: string; done: boolean };
export type Loose = { id: string; meta: unknown };

export async function load(): Promise<Reply<Item>> {
  return undefined as never;
}

export async function loadLoose(): Promise<Reply<Loose>> {
  return undefined as never;
}

export async function loadPlain(): Promise<Plain> {
  return undefined as never;
}

export async function loadBoth(): Promise<Both<Item, Loose>> {
  return undefined as never;
}

declare function wrap<T>(): Promise<T>;
export const viaArgument = wrap<Reply<Item>>();
`;

describe('a type place on a framework response type (carrick#5737)', () => {
  let client: SidecarClient;
  let repoDir: string;
  let file: string;

  before(async () => {
    repoDir = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), 'carrick-5737-')));
    fs.mkdirSync(path.join(repoDir, 'src'), { recursive: true });
    fs.mkdirSync(path.join(repoDir, 'node_modules', 'reply-kit'), { recursive: true });
    fs.writeFileSync(
      path.join(repoDir, 'node_modules', 'reply-kit', 'package.json'),
      JSON.stringify({ name: 'reply-kit', version: '1.0.0', types: 'index.d.ts' })
    );
    fs.writeFileSync(path.join(repoDir, 'node_modules', 'reply-kit', 'index.d.ts'), REPLY_STUB_DTS);
    fs.writeFileSync(
      path.join(repoDir, 'tsconfig.json'),
      JSON.stringify({
        compilerOptions: {
          strict: true,
          module: 'esnext',
          moduleResolution: 'bundler',
          target: 'es2022',
          lib: ['es2022', 'dom'],
          skipLibCheck: true,
        },
        include: ['src'],
      })
    );
    file = path.join(repoDir, 'src', 'reply.ts');
    fs.writeFileSync(file, REPLY_TS);
    client = new SidecarClient();
    await client.start();
    await client.send({ action: 'init', request_id: 'init', repo_root: repoDir });
  });

  after(async () => {
    await client.stop();
    fs.rmSync(repoDir, { recursive: true, force: true });
  });

  async function read(quote: string, kind: Place['kind'], role: Place['role'] = 'producer') {
    const start = REPLY_TS.indexOf(quote);
    assert.ok(start >= 0, `${quote} must be in the fixture`);
    const line = REPLY_TS.slice(0, start).split('\n').length;
    const alias = `reply:${quote}:${kind}:${role}`;
    const res = await client.send<{ inferred_types?: (Inferred & { machinery?: true })[] }>({
      action: 'infer',
      request_id: alias,
      requests: [
        {
          file_path: file,
          line_number: line,
          span_start: start,
          span_end: start + quote.length,
          infer_kind: 'expression',
          alias,
          place: { kind, role, part: 'response' },
        },
      ],
    });
    const inferred = (res.inferred_types ?? []).find((t) => t.alias === alias);
    assert.ok(inferred, `${alias} must be answered`);
    return inferred;
  }

  const refusedWith = (got: Inferred, pattern: RegExp): void => {
    assert.strictEqual(got.type_string, 'unknown', got.type_string);
    assert.strictEqual(got.any_provenance?.[0]?.reason, 'question_failed_check');
    assert.match(JSON.stringify(got), pattern);
  };

  it('an annotation place on a framework response type reads the body type', async () => {
    const got = await read('Promise<Reply<Item>>', 'annotation');
    assert.strictEqual(collapse(got.type_string), '{ id: string; done: boolean; }', got.type_string);
    assert.strictEqual(got.machinery, undefined);
  });

  it('a type argument place on a framework response type reads the body type', async () => {
    const got = await read('wrap<Reply<Item>>()', 'type_argument');
    assert.strictEqual(collapse(got.type_string), '{ id: string; done: boolean; }', got.type_string);
  });

  it('keeps an open member of the body open', async () => {
    const got = await read('Promise<Reply<Loose>>', 'annotation');
    assert.match(collapse(got.type_string), /meta: unknown/);
    assert.strictEqual(got.machinery, undefined);
  });

  it('refuses a response type that carries no body type', async () => {
    refusedWith(await read('Promise<Plain>', 'annotation'), /body/);
  });

  it('refuses a response type with two candidate body types', async () => {
    refusedWith(await read('Promise<Both<Item, Loose>>', 'annotation'), /body/);
  });

  it('reads a consuming side as before: the response object, not a body', async () => {
    const got = await read('Promise<Reply<Item>>', 'annotation', 'consumer');
    assert.doesNotMatch(collapse(got.type_string), /^\{ id: string; done: boolean; \}$/);
  });
});
