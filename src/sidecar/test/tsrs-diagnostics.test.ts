/**
 * The tsrs engine's session log (READY-tsrs-infer T3 follow-up): the bridge
 * counters render as log lines, a fall-back's response is saved to a file whose
 * path is returned, and the bridge reads the addon's counters (or none).
 */

import { describe, it } from 'node:test';
import * as assert from 'node:assert';
import * as fs from 'node:fs';
import * as os from 'node:os';
import * as path from 'node:path';
import { bridgeStatsLines, saveFallbackResponse, type BridgeStats } from '../src/tsrs-diagnostics.js';
import { TsrsBridge } from '../src/tsrs-bridge.js';

const stats: BridgeStats = {
  methods: [
    { m: '@info:S', count: 40, us: 9000 },
    { m: 'getTypeAtLocation', count: 10, us: 3000 },
    { m: '@prop:symbol', count: 5, us: 100 },
  ],
  calls: 55,
  engine_us: 12100,
  wrapper_us: 20000,
  reanchors: 3,
  reanchor_hits: 7,
  reanchor_failed: 1,
  handles_new: 11,
  handles_reused: 44,
  builds: 4,
  js: { calls: 55, us: 30000, methods: [{ m: '@info', count: 40, us: 20000 }, { m: 'getTypeAtLocation', count: 15, us: 10000 }] },
};

describe('bridgeStatsLines', () => {
  it('summarises the session and lists the busiest methods with count and microseconds', () => {
    const lines = bridgeStatsLines(stats, 2);
    assert.match(lines[0], /55 call\(s\), 12ms in the engine, 20ms across the addon boundary, 4 build\(s\)/);
    assert.match(lines[0], /re-anchored 3 handle\(s\) \(7 from the table, 1 failed\)/);
    assert.strictEqual(lines[1], 'tsrs bridge handles: 11 new, 44 reused (5.0 call(s) per new handle)');
    assert.strictEqual(lines[2], "tsrs bridge js: 55 call(s), 30ms from the sidecar's side of the boundary");
    assert.deepStrictEqual(lines.slice(3, 5), [
      'tsrs bridge js method: @info count=40 us=20000',
      'tsrs bridge js method: getTypeAtLocation count=15 us=10000',
    ]);
    assert.deepStrictEqual(lines.slice(5), [
      'tsrs bridge method: @info:S count=40 us=9000',
      'tsrs bridge method: getTypeAtLocation count=10 us=3000',
    ]);
  });
});

describe('saveFallbackResponse', () => {
  it('writes the response and the signal to a file in the folder and returns its path', () => {
    const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'carrick-fallback-'));
    try {
      const file = saveFallbackResponse([{ alias: 'a' }], 'node_not_found:Identifier', dir, 4242);
      assert.strictEqual(file, path.join(dir, 'carrick-tsrs-fallback-4242.json'));
      assert.deepStrictEqual(JSON.parse(fs.readFileSync(file as string, 'utf8')), {
        signal: 'node_not_found:Identifier',
        response: [{ alias: 'a' }],
      });
    } finally {
      fs.rmSync(dir, { recursive: true, force: true });
    }
  });

  it('answers undefined, not an error, when the folder is not writable', () => {
    assert.strictEqual(saveFallbackResponse([], 'x', '/nowhere/at/all'), undefined);
  });
});

describe('TsrsBridge.stats', () => {
  const native = (stats?: () => string) =>
    ({
      flagTable: () => '{}',
      open: () => '{"ok":1}',
      rebuild: () => '{"ok":2}',
      call: () => '{"ok":null}',
      close: () => undefined,
      stats,
    }) as ConstructorParameters<typeof TsrsBridge>[0];

  it('reads the addon counters, and none from an addon that does not count or has no engine', () => {
    const { js: _js, ...fromAddon } = stats;
    const bridge = new TsrsBridge(native(() => JSON.stringify(fromAddon)), '/s');
    bridge.call('getTypeAtLocation', []);
    bridge.call('getTypeAtLocation', []);
    const read = bridge.stats();
    assert.deepStrictEqual({ ...read, js: undefined }, { ...fromAddon, js: undefined });
    assert.strictEqual(read?.js?.calls, 2);
    assert.strictEqual(read?.js?.methods[0]?.m, 'getTypeAtLocation');
    assert.strictEqual(new TsrsBridge(native(), '/s').stats(), undefined);
    assert.strictEqual(new TsrsBridge(native(() => 'null'), '/s').stats(), undefined);
  });
});
