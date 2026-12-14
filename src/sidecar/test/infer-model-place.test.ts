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
`;

interface Inferred {
  alias: string;
  type_string: string;
}

type Place = {
  kind: 'expression' | 'annotation' | 'type_argument' | 'schema';
  role: 'producer' | 'consumer';
  part: 'request' | 'response';
};

const collapse = (text: string): string => text.replace(/\s+/g, ' ').trim();

describe('model-built index T3: the read at a model-found place', () => {
  let client: SidecarClient;
  let repoDir: string;
  let routesPath: string;
  let zoddedPath: string;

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
          lib: ['es2022'],
          skipLibCheck: true,
        },
        include: ['src'],
      })
    );
    routesPath = path.join(repoDir, 'src', 'routes.ts');
    fs.writeFileSync(routesPath, ROUTES_TS);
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
    source: 'routes' | 'zodded' = 'routes'
  ): Promise<Inferred> {
    const text = source === 'routes' ? ROUTES_TS : ZODDED_TS;
    const start = text.indexOf(quote);
    assert.ok(start >= 0, `${quote} must be in the fixture`);
    const line = text.slice(0, start).split('\n').length;
    const alias = `${source}:${quote}@${line}:${place ? place.kind : 'none'}`;
    const res = await client.send<{ inferred_types?: Inferred[] }>({
      action: 'infer',
      request_id: alias,
      requests: [
        {
          file_path: source === 'routes' ? routesPath : zoddedPath,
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
    const read = await readAt('NoteBody = z.object', serving('request'), 'zodded');
    const text = collapse(read.type_string);
    assert.match(text, /author: string/, text);
    assert.match(text, /pinned\?: boolean \| undefined/, text);
    assert.doesNotMatch(text, /Zod/, text);
  });

  it("reads the same library's newer API schema as its output type", async () => {
    const read = await readAt('TagBody.parse(', serving('request'), 'zodded');
    const text = collapse(read.type_string);
    assert.match(text, /label: string/, text);
    assert.match(text, /weight: number/, text);
    assert.doesNotMatch(text, /Zod/, text);
  });

  it('reads an installed schema with no place as the schema itself', async () => {
    const read = await readAt('NoteBody = z.object', undefined, 'zodded');
    assert.match(collapse(read.type_string), /Zod/);
  });

  it('reads a schema parse call quoted by its first line as the output type', async () => {
    const read = await readAt('AuditBody.parse(', serving('request'));
    assert.strictEqual(collapse(read.type_string), 'AuditEntry');
  });

  it("reads a schema's parse member as the schema's output type", async () => {
    const read = await readAt('AuditBody.parse', serving('request'));
    assert.strictEqual(collapse(read.type_string), 'AuditEntry');
  });

  it('reads a schema value as its output type', async () => {
    const read = await readAt('AuditBody = new Schema', serving('request'));
    assert.strictEqual(collapse(read.type_string), 'AuditEntry');
  });

  it('reads the same schema value with no place as the schema itself', async () => {
    const read = await readAt('AuditBody = new Schema');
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
});
