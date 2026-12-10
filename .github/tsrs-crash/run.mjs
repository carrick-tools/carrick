// One crash-test run: a sidecar process on CARRICK_TYPE_ENGINE=tsrs answers init + infer on the parity fixture.
// Prints "<exit> <status> <digest> <engine line>". The digest hashes the response without its timing.
// node run.mjs <sidecar index.js> <fixture copy dir>
import { spawn } from 'node:child_process';
import crypto from 'node:crypto';
import fs from 'node:fs';
import path from 'node:path';
import readline from 'node:readline';
const [sidecar, repo] = process.argv.slice(2);
const fn = (file, line, alias, kind = 'function_return') => ({ file_path: file, line_number: line, infer_kind: kind, alias });
const h = path.join(repo, 'lib', 'handlers.ts');
const v = path.join(repo, 'lib', 'view.tsx');
const requests = [fn(h, 4, 'statuses'), fn(h, 9, 'page_of'), fn(h, 13, 'pets'), fn(h, 17, 'load_later'), fn(h, 17, 'load_later_sig', 'signature_return'), fn(h, 22, 'counter', 'variable'), fn(h, 24, 'settings'), fn(h, 28, 'unwrapped'), fn(h, 32, 'maybe'), fn(h, 36, 'speak'), fn(v, 1, 'badge'), fn(v, 5, 'badge_props')];
const child = spawn(process.execPath, [sidecar], { stdio: ['pipe', 'pipe', 'pipe'], env: process.env });
let err = ''; child.stderr.on('data', (d) => { err += d; });
const rl = readline.createInterface({ input: child.stdout, crlfDelay: Infinity });
let waiter = null;
rl.on('line', (line) => { let m; try { m = JSON.parse(line); } catch { return; } if (m.status === 'progress' || !waiter || m.request_id !== waiter.id) return; const w = waiter; waiter = null; w.resolve(m); });
child.on('exit', (c, s) => { if (waiter) waiter.resolve({ status: 'process_exit', exit: `${c}/${s}` }); });
const send = (r) => new Promise((resolve) => { waiter = { id: r.request_id, resolve }; child.stdin.write(JSON.stringify(r) + '\n'); });
await send({ action: 'init', request_id: 'init', repo_root: repo });
const resp = await send({ action: 'infer', request_id: 'infer', requests });
const { infer_timing, request_id, ...rest } = resp;
if (process.env.RESP_OUT) fs.writeFileSync(process.env.RESP_OUT, JSON.stringify(rest, null, 1) + '\n' + err.split('\n').filter((l) => /infer engine|tsrs/i.test(l)).join('\n'));
const eng = (err.match(/infer engine: [^\n]*/) || ['no-engine-line'])[0];
console.log(`${resp.status === 'success' ? 0 : 3} ${resp.status} ${crypto.createHash('md5').update(JSON.stringify(rest)).digest('hex').slice(0, 12)} ${eng} ${resp.exit ?? ''}`);
if (resp.status !== 'process_exit') { await send({ action: 'shutdown', request_id: 'bye' }).catch(() => {}); child.kill(); }
process.exit(resp.status === 'success' ? 0 : 3);
