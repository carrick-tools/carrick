/**
 * carrick#5519 (T1, read 2): an entry of a typed event map that writes each
 * event's arguments as a one-item tuple is read as that one item.
 *
 * An emitter generic over an event map (`class Emitter<E extends ArgsMap>`)
 * takes each entry as the list of arguments a listener receives and an emit
 * passes: `{ jobFailed: [ { id: string } ] }` sends one argument, the object.
 * The `expression` read at the entry (a property signature or its tuple type
 * node) published the tuple, so the side read as an array of one where the
 * payload is the object.
 *
 * An entry is an argument list only by what the compiler says about its map:
 * every member of the map is a tuple, and the map is handed as a type
 * argument to a type parameter that states a constraint, the shape a
 * library writes to take a map of argument lists. A tuple a body declares
 * (a map nothing constrains, or one with a non-tuple member) stays a tuple.
 */

import { describe, it, before, after } from 'node:test';
import * as assert from 'node:assert';
import * as fs from 'node:fs';
import * as os from 'node:os';
import * as path from 'node:path';
import { SidecarClient } from './helpers.js';

const EVENTS_TS = `export type ArgsMap<E> = { [K in keyof E]: unknown[] };

export class Emitter<E extends ArgsMap<E>> {
  on<K extends keyof E>(name: K, listener: (...args: E[K]) => void): void {}
  emit<K extends keyof E>(name: K, ...args: E[K]): void {}
}

export interface JobEvents {
  jobFailed: [ { id: string; reason: string } ];
  jobDone: [ { id: string } ];
  jobMoved: [from: string, to: string];
}

export const jobs = new Emitter<JobEvents>();

export type QueueEvents = {
  drained: [ { queue: string; at: number } ];
};

export class QueueBus extends Emitter<QueueEvents> {}

/** A body whose members are tuples, handed to an unconstrained generic. */
export interface Segment {
  start: [ { x: number } ];
  end: [ { x: number } ];
}
export declare function loadSegment(): Promise<Segment>;

/** An emitter whose constraint is an alias of Record, as a platform's own emitter declares it. */
export type ListenerLists<T> = Record<keyof T, any[]> | [never];
export class Channel<T extends ListenerLists<T>> {
  send<K extends keyof T>(name: K, ...args: T[K]): void {}
}
export interface ChannelEvents {
  closed: [ { code: number } ];
}
export const channel = new Channel<ChannelEvents>();

/** A body of one-item tuples handed to generics constrained to objects, not to lists. */
export interface Polyline {
  head: [ { y: number } ];
  tail: [ { y: number } ];
}
export class Store<T extends object> {}
export class Table<T extends Record<string, unknown>> {}
export const lines = new Store<Polyline>();
export const rows = new Table<Polyline>();

/** A map with one member that is no tuple. */
export interface Mixed {
  opened: [ { id: string } ];
  count: number;
}
export declare const mixed: Emitter<{ [K in keyof Mixed]: unknown[] }> & { raw: Mixed };
`;

interface Inferred {
  alias: string;
  type_string: string;
  primary_type_symbol?: string;
}

const collapse = (text: string): string => text.replace(/\s+/g, ' ').trim();

describe('carrick#5519 read 2: a one-item tuple at an event-map entry reads as its item', () => {
  let client: SidecarClient;
  let repoDir: string;
  let eventsPath: string;

  before(async () => {
    repoDir = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), 'carrick-5519-events-')));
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
    eventsPath = path.join(repoDir, 'src', 'events.ts');
    fs.writeFileSync(eventsPath, EVENTS_TS);
    client = new SidecarClient();
    await client.start();
    await client.send({ action: 'init', request_id: 'init', repo_root: repoDir });
  });

  after(async () => {
    await client.stop();
    fs.rmSync(repoDir, { recursive: true, force: true });
  });

  async function readAt(text: string): Promise<Inferred> {
    const start = EVENTS_TS.indexOf(text);
    assert.ok(start >= 0, `${text} must be in the fixture`);
    const line = EVENTS_TS.slice(0, start).split('\n').length;
    const alias = `${text}@${line}`;
    const res = await client.send<{ inferred_types?: Inferred[] }>({
      action: 'infer',
      request_id: alias,
      requests: [
        {
          file_path: eventsPath,
          line_number: line,
          span_start: start,
          span_end: start + text.length,
          infer_kind: 'expression',
          alias,
        },
      ],
    });
    const inferred = (res.inferred_types ?? []).find((t) => t.alias === alias);
    assert.ok(inferred, `${alias} must be answered`);
    return inferred;
  }

  it('reads the whole entry of an interface map as its one argument', async () => {
    const read = await readAt('jobFailed: [ { id: string; reason: string } ]');
    assert.strictEqual(collapse(read.type_string), '{ id: string; reason: string; }');
  });

  it("reads the entry's tuple type node as its one argument", async () => {
    const read = await readAt('[ { id: string } ]');
    assert.strictEqual(collapse(read.type_string), '{ id: string; }');
  });

  it('reads an entry of a type-literal map handed to a base class', async () => {
    const read = await readAt('drained: [ { queue: string; at: number } ]');
    assert.strictEqual(collapse(read.type_string), '{ queue: string; at: number; }');
  });

  it('reads an entry of a map whose constraint is an alias of a record of lists', async () => {
    const read = await readAt('closed: [ { code: number } ]');
    assert.strictEqual(collapse(read.type_string), '{ code: number; }');
  });

  it('keeps a one-item tuple a body declares, handed to generics constrained to objects', async () => {
    const read = await readAt('head: [ { y: number } ]');
    assert.strictEqual(collapse(read.type_string), '[{ y: number; }]');
  });

  it('keeps an entry of two arguments as the list', async () => {
    const read = await readAt('jobMoved: [from: string, to: string]');
    assert.strictEqual(collapse(read.type_string), '[from: string, to: string]');
  });

  it('keeps a one-item tuple a body declares, handed to an unconstrained generic', async () => {
    const read = await readAt('start: [ { x: number } ]');
    assert.strictEqual(collapse(read.type_string), '[{ x: number; }]');
  });

  it('keeps a one-item tuple in a map with a member that is no tuple', async () => {
    const read = await readAt('opened: [ { id: string } ]');
    assert.strictEqual(collapse(read.type_string), '[{ id: string; }]');
  });
});
