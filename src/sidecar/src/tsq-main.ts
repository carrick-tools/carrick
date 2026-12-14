/**
 * `carrick __tsq <repo root>`: one JSON request per stdin line, one JSON answer
 * per stdout line, in order. The process stays up until stdin closes, so a
 * question phase pays the project load once.
 */

import * as readline from 'node:readline';
import { TsqSession } from './tsq.js';

const root = process.argv[2];
if (!root) {
  process.stderr.write('usage: tsq-main <repo root>\n');
  process.exit(2);
}

const session = new TsqSession(root);
const rl = readline.createInterface({ input: process.stdin });
rl.on('line', (line) => {
  if (line.trim().length === 0) return;
  let request: unknown;
  try {
    request = JSON.parse(line);
  } catch {
    process.stdout.write(`${JSON.stringify({ ok: false, op: null, status: 'error', reason: 'the line is not valid JSON' })}\n`);
    return;
  }
  process.stdout.write(`${JSON.stringify(session.answer(request))}\n`);
});
