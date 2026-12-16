/**
 * A request body written as JSON text reads compatible with the route that
 * parses it (carrick#5602). The calling side's type comes from the compiler
 * engine's own place read, and the judge compares that text with the serving
 * side's request type. Before the fix the serialiser call read as `string`
 * and a `'{}'` body as the literal `"{}"`, and both pairs read incompatible.
 */

import { describe, it, before, after } from 'node:test';
import * as assert from 'node:assert';
import * as fs from 'node:fs';
import * as os from 'node:os';
import * as path from 'node:path';
import { SidecarClient } from './helpers.js';
import { captureStub, runCheck } from '../src/capture/index.js';
import type { CaptureStubResult, CheckVerdict } from '../src/capture/api.js';

const CALLER_TS = `declare function post(url: string, init: { method: string; body: string }): Promise<unknown>;

export function resetKey(taskId: string) {
  return post('/keys/reset', {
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
`;

function capture(root: string, name: string, literals: Record<string, string>): CaptureStubResult {
  const repoRoot = path.join(root, `${name}-repo`);
  fs.mkdirSync(repoRoot, { recursive: true });
  const result = captureStub({
    repoRoot,
    serviceName: name,
    outDir: path.join(root, `${name}-stub`),
    anchors: Object.entries(literals).map(([alias, text]) => ({
      kind: 'literal' as const,
      alias,
      type_text: text,
      anchor_origin: 'deterministic-infer' as const,
    })),
  });
  assert.strictEqual(result.success, true, JSON.stringify(result.errors));
  return result;
}

describe('check_v2: a request body written as JSON text (carrick#5602)', () => {
  let root: string;
  let client: SidecarClient;
  let verdicts: Map<string, CheckVerdict>;

  before(async () => {
    root = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), 'carrick-check-v2-jsontext-')));
    const repo = path.join(root, 'caller');
    fs.mkdirSync(path.join(repo, 'src'), { recursive: true });
    fs.writeFileSync(
      path.join(repo, 'tsconfig.json'),
      JSON.stringify({
        compilerOptions: { strict: true, module: 'esnext', moduleResolution: 'bundler', target: 'es2022', skipLibCheck: true },
        include: ['src'],
      })
    );
    const file = path.join(repo, 'src', 'caller.ts');
    fs.writeFileSync(file, CALLER_TS);
    client = new SidecarClient();
    await client.start();
    await client.send({ action: 'init', request_id: 'init', repo_root: repo });

    const read = async (quote: string): Promise<string> => {
      const start = CALLER_TS.indexOf(quote);
      const res = await client.send<{ inferred_types?: { alias: string; type_string: string }[] }>({
        action: 'infer',
        request_id: quote,
        requests: [
          {
            file_path: file,
            line_number: CALLER_TS.slice(0, start).split('\n').length,
            span_start: start,
            span_end: start + quote.length,
            infer_kind: 'expression',
            alias: quote,
            place: { kind: 'expression', role: 'consumer', part: 'request' },
          },
        ],
      });
      return res.inferred_types![0].type_string;
    };

    const consumer = capture(root, 'caller', {
      Reset_Body: await read('JSON.stringify({ taskId })'),
      Mint_Body: await read("'{}'"),
    });
    const producer = capture(root, 'server', {
      Reset_Route: '{ taskId: string; }',
      Mint_Route: '{ note?: string; }',
    });
    const specs: [string, string, string][] = [
      ['reset', 'Reset_Route', 'Reset_Body'],
      ['mint', 'Mint_Route', 'Mint_Body'],
    ];
    const result = await runCheck({
      stubs: [
        { service_name: 'server', stub_dir: producer.stub_dir },
        { service_name: 'caller', stub_dir: consumer.stub_dir },
      ],
      pairs: specs.map(([pair_key, p, c]) => ({
        pair_key,
        protocol: 'http' as const,
        type_kind: 'request' as const,
        producer: { service_name: 'server', alias: p },
        consumer: { service_name: 'caller', alias: c },
      })),
    });
    assert.strictEqual(result.success, true, JSON.stringify(result.errors));
    verdicts = new Map(result.verdicts.map((v) => [v.pair_key, v]));
  });

  after(async () => {
    await client.stop();
    fs.rmSync(root, { recursive: true, force: true });
  });

  for (const key of ['reset', 'mint']) {
    it(`the ${key} pair reads compatible`, () => {
      const v = verdicts.get(key)!;
      assert.match(`${v.bucket}${v.diagnostic ? `: ${v.diagnostic}` : ''}`, /^compatible/, key);
    });
  }
});
