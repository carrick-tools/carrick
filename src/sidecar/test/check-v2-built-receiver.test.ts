/**
 * carrick#5801: a call whose result is a page class the client builds from
 * the body is no break against the route's body.
 *
 * A client method returns a thenable page-promise class; the caller awaits it
 * and gets a page class holding the items and the helpers that fetch the next
 * page. The route answers `{ data, pagination }`. The client makes the page
 * from that body, so the page's methods are missing from the producer's type
 * by design, and its `Date` fields come from the client's own parsing. The
 * receiving type states no body, so the pair is unverifiable, never
 * incompatible.
 *
 * What stays a break: a nested `Date` read where the wire carries a string,
 * an array or a `Response` read where an object is sent (their methods are the
 * default library's), a data class missing a field, a method the sender has
 * too, an optional method, and a socket payload (not JSON).
 *
 * Each pair goes through `runCheck`, so the judge's own compiler and its own
 * walks read the probes. No pnpm, no network.
 */

import { describe, it, before, after } from 'node:test';
import * as assert from 'node:assert';
import * as fs from 'node:fs';
import * as os from 'node:os';
import * as path from 'node:path';
import { runCheck } from '../src/capture/index.js';
import type { CheckPairSpec, CheckStubInput, CheckVerdict } from '../src/capture/api.js';

const SURFACES: Record<string, string[]> = {
  tickets: [
    'export type Ticket = { id: string; openedAt: Date };',
    'export type Page_P = { data: Ticket[]; pagination: { next?: string } };',
    'export type Nested_P = { id: string; openedAt: string };',
    'export type Rows_P = { rows: { id: string }[] };',
    'export type Data_P = { id: string };',
    'export type Both_P = { id: string; label(): string };',
    'export declare class NewTicket { title: string; validate(): boolean; }',
    'export type Create_P = NewTicket;',
    'export type Socket_P = { id: string };',
    'export type Raw_P = { ok: boolean; status: number };',
    'export type Shared_P = { id: number; label(): string };',
    'export type Optional_P = { id: string };',
  ],
  desk: [
    'declare class TicketPage<Item> implements AsyncIterable<Item> {',
    '  data: Item[];',
    '  pagination: { next?: string };',
    '  private fetchMore;',
    '  constructor(data: Item[], pagination: { next?: string }, fetchMore: (cursor: string) => Promise<TicketPage<Item>>);',
    '  hasNextPage(): boolean;',
    '  nextPage(): Promise<TicketPage<Item>>;',
    '  [Symbol.asyncIterator](): AsyncIterator<Item>;',
    '}',
    'declare class TicketPagePromise<Item> implements PromiseLike<TicketPage<Item>> {',
    '  then<A = TicketPage<Item>, B = never>(',
    '    onfulfilled?: ((page: TicketPage<Item>) => A | PromiseLike<A>) | null,',
    '    onrejected?: ((reason: unknown) => B | PromiseLike<B>) | null',
    '  ): PromiseLike<A | B>;',
    '}',
    'declare class DeskClient { listTickets(): TicketPagePromise<{ id: string; openedAt: Date }>; }',
    "export type Page_C = Awaited<ReturnType<DeskClient['listTickets']>>;",
    'export type Nested_C = { id: string; openedAt: Date };',
    'export type Rows_C = { id: string }[];',
    'export declare class TicketRow { id: string; title: string; }',
    'export type Data_C = TicketRow;',
    'export type Both_C = { id: string; label(): string };',
    'export type Create_C = { title: string };',
    'export type Socket_C = { id: string; ack(): void };',
    'export type Raw_C = Response;',
    'export type Shared_C = { id: string; label(): string };',
    'export type Optional_C = { id: string; title: string; format?(): string };',
  ],
};

const pair = (key: string, extra: Partial<CheckPairSpec> = {}): CheckPairSpec => ({
  pair_key: key,
  protocol: 'http',
  type_kind: 'response',
  producer: { service_name: 'tickets', alias: `${key}_P` },
  consumer: { service_name: 'desk', alias: `${key}_C` },
  ...extra,
});

const PAIRS: CheckPairSpec[] = [
  pair('Page'),
  pair('Page', { pair_key: 'PageGraphql', protocol: 'graphql' }),
  pair('Nested'),
  pair('Rows'),
  pair('Raw'),
  pair('Shared'),
  pair('Optional'),
  pair('Data'),
  pair('Both'),
  pair('Create', { type_kind: 'request' }),
  // A socket payload is no JSON body: a callback there is part of the event.
  // There the consumer sends and the producer's listener receives.
  pair('Socket', {
    protocol: 'socket',
    type_kind: 'both',
    producer: { service_name: 'desk', alias: 'Socket_C' },
    consumer: { service_name: 'tickets', alias: 'Socket_P' },
  }),
];

describe('a receiving type built from the body is no break (carrick#5801)', () => {
  let root: string;
  let verdicts: Record<string, CheckVerdict>;

  before(async () => {
    root = fs.mkdtempSync(path.join(os.tmpdir(), 'carrick-5801-built-'));
    const stubs: CheckStubInput[] = Object.entries(SURFACES).map(([service_name, lines]) => {
      const stub_dir = path.join(root, service_name);
      fs.mkdirSync(path.join(stub_dir, 'types'), { recursive: true });
      fs.writeFileSync(
        path.join(stub_dir, 'package.json'),
        JSON.stringify({ name: `@carrick/${service_name}`, version: '0.0.0-carrick', types: './types/surface.d.ts' })
      );
      fs.writeFileSync(path.join(stub_dir, 'types', 'surface.d.ts'), [...lines, ''].join('\n'));
      return { service_name, stub_dir };
    });
    const result = await runCheck({ stubs, pairs: PAIRS });
    verdicts = Object.fromEntries(result.verdicts.map((v) => [v.pair_key, v]));
  });
  after(() => fs.rmSync(root, { recursive: true, force: true }));

  const show = (key: string) => JSON.stringify(verdicts[key]);

  it('an awaited page class the client builds from the body is unverifiable, never incompatible', () => {
    for (const key of ['Page', 'PageGraphql']) {
      const verdict = verdicts[key];
      assert.strictEqual(verdict.bucket, 'unverifiable', show(key));
      assert.strictEqual(verdict.gate, 'consumer:built', show(key));
      assert.strictEqual(verdict.resolved, false, show(key));
      assert.strictEqual(verdict.unresolved_side, 'consumer', show(key));
      assert.strictEqual(
        verdict.unresolved_reason,
        "the consumer type requires a method ('[Symbol.asyncIterator]') that no JSON body carries, so it is an object built from the body and does not state what the body is",
        show(key)
      );
    }
  });

  it('a request class a handler builds from the body is unverifiable on the producer side', () => {
    assert.strictEqual(verdicts.Create.bucket, 'unverifiable', show('Create'));
    assert.strictEqual(verdicts.Create.gate, 'producer:built', show('Create'));
    assert.match(verdicts.Create.unresolved_reason ?? '', /^the producer type requires a method \('validate'\)/);
  });

  it('a nested Date, an array or Response read, a data class, a method the sender has, an optional method and a socket payload stay incompatible', () => {
    for (const key of ['Nested', 'Rows', 'Raw', 'Data', 'Shared', 'Optional', 'Socket']) {
      assert.strictEqual(verdicts[key].bucket, 'incompatible', show(key));
      assert.strictEqual(verdicts[key].gate, undefined, show(key));
    }
  });

  it('a method both sides declare stays compatible', () => {
    assert.strictEqual(verdicts.Both.bucket, 'compatible', show('Both'));
  });
});
