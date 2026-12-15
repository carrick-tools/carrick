/**
 * carrick#5566: a side the scanner adopts from a model place whose read is
 * open only at a member its author declared reaches the capture as that
 * read's text, a literal anchor read at the model place. The judge reads its
 * open member through the existing open-member rule (carrick#2591): the pair
 * is probed, the closed members are judged, and the open one is never a
 * mismatch. No rule of its own: the capture labels the member as it labels a
 * literal's every `any`.
 */

import { describe, it, before, after } from 'node:test';
import * as assert from 'node:assert';
import * as fs from 'node:fs';
import * as os from 'node:os';
import * as path from 'node:path';
import { captureStub, runCheck } from '../src/capture/index.js';

function capture(root: string, serviceName: string, literals: Record<string, string>, origin: 'model-place' | 'deterministic-infer') {
  const repoRoot = path.join(root, `${serviceName}-repo`);
  fs.mkdirSync(repoRoot, { recursive: true });
  const result = captureStub({
    repoRoot,
    serviceName,
    outDir: path.join(root, `${serviceName}-stub`),
    anchors: Object.entries(literals).map(([alias, type_text]) => ({
      kind: 'literal' as const,
      alias,
      type_text,
      anchor_origin: origin,
    })),
  });
  assert.strictEqual(result.success, true, JSON.stringify(result.errors));
  return result;
}

describe('check phase: a model place kept with an open member its author declared', () => {
  let root: string;
  let producerStub: string;
  let consumerStub: string;
  let producerRecords: Map<string, { any_provenance?: Array<{ path: string; reason: string }> }>;

  before(() => {
    root = fs.mkdtempSync(path.join(os.tmpdir(), 'carrick-5566-check-'));
    // Invented shapes: a ticket service's reply, read at a model place.
    const producer = capture(
      root,
      'ticket-api',
      {
        P_Ticket: '{ id: string; title: string; meta: any }',
        P_TicketRenamed: '{ id: string; heading: string; meta: any }',
      },
      'model-place'
    );
    const consumer = capture(
      root,
      'ticket-web',
      {
        C_Ticket: '{ id: string; title: string; meta: { owner: string } }',
        C_TicketRenamed: '{ id: string; title: string; meta: { owner: string } }',
      },
      'deterministic-infer'
    );
    producerStub = producer.stub_dir;
    consumerStub = consumer.stub_dir;
    producerRecords = new Map(producer.aliases.map((r) => [r.alias, r]));
  });

  after(() => {
    fs.rmSync(root, { recursive: true, force: true });
  });

  it('the capture marks the open member declared, as a captured side', () => {
    assert.deepStrictEqual(
      (producerRecords.get('P_Ticket')?.any_provenance ?? []).map((p) => [p.path, p.reason]),
      [['meta', 'declared']]
    );
  });

  it('the pair is judged on its closed members', async () => {
    const result = await runCheck({
      stubs: [
        { service_name: 'ticket-api', stub_dir: producerStub },
        { service_name: 'ticket-web', stub_dir: consumerStub },
      ],
      pairs: [
        {
          pair_key: 'kept',
          protocol: 'http',
          type_kind: 'response',
          producer: { service_name: 'ticket-api', alias: 'P_Ticket' },
          consumer: { service_name: 'ticket-web', alias: 'C_Ticket' },
        },
        {
          pair_key: 'renamed',
          protocol: 'http',
          type_kind: 'response',
          producer: { service_name: 'ticket-api', alias: 'P_TicketRenamed' },
          consumer: { service_name: 'ticket-web', alias: 'C_TicketRenamed' },
        },
      ],
    });
    assert.strictEqual(result.success, true, JSON.stringify(result.errors));
    const byKey = new Map(result.verdicts.map((v) => [v.pair_key, v]));
    const kept = byKey.get('kept')!;
    assert.strictEqual(kept.bucket, 'compatible', JSON.stringify(kept));
    assert.strictEqual(kept.resolved, true, JSON.stringify(kept));
    const renamed = byKey.get('renamed')!;
    assert.strictEqual(renamed.bucket, 'incompatible', JSON.stringify(renamed));
    assert.match(renamed.diagnostic ?? '', /title/);
  });
});
