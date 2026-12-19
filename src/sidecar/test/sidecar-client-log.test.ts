/**
 * The engine logs to stderr, then answers on stdout. They are two pipes, and
 * which is read first is the system's choice, so a test that looks in the log
 * as soon as it has the answer could miss the line written before it.
 */
import { it } from 'node:test';
import * as assert from 'node:assert';
import * as fs from 'node:fs';
import * as os from 'node:os';
import * as path from 'node:path';
import { SidecarClient } from './helpers.js';

it('an answer arrives after the log lines the engine wrote before it', async () => {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'carrick-log-'));
  const script = path.join(dir, 'engine.js');
  fs.writeFileSync(
    script,
    `require('node:readline').createInterface({ input: process.stdin }).on('line', (line) => {
      const { request_id } = JSON.parse(line);
      // A frame before the line puts stdout first in the order the pipes are read.
      process.stdout.write(JSON.stringify({ request_id, status: 'progress' }) + '\\n');
      process.stderr.write('answering ' + request_id + ';\\n');
      process.stdout.write(JSON.stringify({ request_id, status: 'success' }) + '\\n');
    });\n`
  );
  const client = new SidecarClient(script);
  try {
    await client.start();
    const missed: number[] = [];
    for (let i = 0; i < 20; i++) {
      const answer = client.send({ action: 'ask', request_id: `r${i}` });
      // Both pipes are full before this process reads either.
      await new Promise((resolve) => setImmediate(resolve));
      Atomics.wait(new Int32Array(new SharedArrayBuffer(4)), 0, 0, 5);
      await answer;
      if (!client.stderr().includes(`answering r${i};`)) missed.push(i);
    }
    assert.deepStrictEqual(missed, []);
  } finally {
    await client.stop();
    fs.rmSync(dir, { recursive: true, force: true });
  }
});
