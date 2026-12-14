/**
 * carrick#5519 (T1, read 1): an expression or a type node whose type is a
 * class with `Promise<T>` in its base chain is read as `T`, as `Promise<T>`
 * itself is.
 *
 * A client method often returns its own subclass of `Promise` (a call object
 * with helper members, or a pager that settles with a page). The call-result
 * and function-return reads already peel it by the await protocol
 * (carrick#1877), but the `expression` read peeled only the names `Promise`
 * and `PromiseLike` by their text, so it published the class: transport, not
 * the value a caller receives. A type node the source writes
 * (`): ApiCall<Invoice> {`) is read by the same path, and so was published
 * the same way.
 *
 * Nothing here keys on a name. A class whose base chain includes `Promise`
 * is a thenable by the language's await protocol, and the read is what
 * `await` yields for it.
 */

import { describe, it, before, after } from 'node:test';
import * as assert from 'node:assert';
import * as fs from 'node:fs';
import * as os from 'node:os';
import * as path from 'node:path';
import { SidecarClient } from './helpers.js';

const CLIENT_TS = `export interface Invoice {
  id: string;
  total: number;
}

export class ApiCall<T> extends Promise<T> {
  raw(): Promise<string> {
    return this.then(() => '');
  }
}

export class Page<Item> {
  items: Item[] = [];
  cursor: string | null = null;
}

/** Two steps up to \`Promise\`: a pager whose base is the call class. */
export class PageCall<Item> extends ApiCall<Page<Item>> {}

/** A class with members of its own and no \`then\`: never a thenable. */
export class Receipt<T> {
  value!: T;
  issued = '';
}

declare function call<T>(url: string): ApiCall<T>;
declare function pages<T>(url: string): PageCall<T>;
declare function plain<T>(url: string): Promise<T>;
declare function receipt<T>(url: string): Receipt<T>;

export function getInvoice(id: string): ApiCall<Invoice> {
  return call<Invoice>(\`/invoices/\${id}\`);
}

export function listInvoices(): PageCall<Invoice> {
  return pages<Invoice>('/invoices');
}

export function plainInvoice(id: string) {
  return plain<Invoice>(\`/plain/\${id}\`);
}

export function receiptOf(id: string) {
  return receipt<Invoice>(\`/receipt/\${id}\`);
}
`;

interface Inferred {
  alias: string;
  type_string: string;
  primary_type_symbol?: string;
}

const collapse = (text: string): string => text.replace(/\s+/g, ' ').trim();

describe('carrick#5519 read 1: an expression whose type extends Promise reads as what it settles with', () => {
  let client: SidecarClient;
  let repoDir: string;
  let clientPath: string;

  before(async () => {
    repoDir = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), 'carrick-5519-promise-')));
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
    clientPath = path.join(repoDir, 'src', 'client.ts');
    fs.writeFileSync(clientPath, CLIENT_TS);
    client = new SidecarClient();
    await client.start();
    await client.send({ action: 'init', request_id: 'init', repo_root: repoDir });
  });

  after(async () => {
    await client.stop();
    fs.rmSync(repoDir, { recursive: true, force: true });
  });

  /** The `expression` read at the first occurrence of `text` after `after`. */
  async function readAt(text: string, after = ''): Promise<Inferred> {
    const from = after ? CLIENT_TS.indexOf(after) : 0;
    const start = CLIENT_TS.indexOf(text, from);
    assert.ok(start >= 0, `${text} must be in the fixture`);
    const line = CLIENT_TS.slice(0, start).split('\n').length;
    const alias = `${text}@${line}`;
    const res = await client.send<{ inferred_types?: Inferred[] }>({
      action: 'infer',
      request_id: alias,
      requests: [
        {
          file_path: clientPath,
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

  it('reads a call returning a Promise subclass as its value', async () => {
    const read = await readAt('call<Invoice>(`/invoices/${id}`)');
    assert.strictEqual(collapse(read.type_string), 'Invoice');
    assert.strictEqual(read.primary_type_symbol, 'Invoice');
  });

  it('reads a written type node naming the subclass as its value', async () => {
    const read = await readAt('ApiCall<Invoice>', 'export function getInvoice');
    assert.strictEqual(collapse(read.type_string), 'Invoice');
    assert.strictEqual(read.primary_type_symbol, 'Invoice');
  });

  it('reads through a base chain two classes deep', async () => {
    const read = await readAt("pages<Invoice>('/invoices')");
    assert.strictEqual(collapse(read.type_string), 'Page<Invoice>');
    assert.strictEqual(read.primary_type_symbol, 'Page');
  });

  it('answers as a plain Promise does', async () => {
    const read = await readAt('plain<Invoice>(`/plain/${id}`)');
    assert.strictEqual(collapse(read.type_string), 'Invoice');
    assert.strictEqual(read.primary_type_symbol, 'Invoice');
  });

  it('leaves a class that is no thenable as written', async () => {
    const read = await readAt('receipt<Invoice>(`/receipt/${id}`)');
    assert.strictEqual(collapse(read.type_string), 'Receipt<Invoice>');
    assert.strictEqual(read.primary_type_symbol, 'Receipt');
  });
});
