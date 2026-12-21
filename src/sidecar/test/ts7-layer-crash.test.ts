/**
 * A compiler that dies or stops answering while the engine asks it, on the
 * compiler layer: the engine runs as a process over a stand-in executable
 * that passes the native compiler's answers on, and ends part way through
 * them as many times as a test says.
 */

import { describe, it, before, after } from 'node:test';
import * as assert from 'node:assert';
import * as fs from 'node:fs';
import * as os from 'node:os';
import * as path from 'node:path';
import { fileURLToPath } from 'node:url';
import { nativeCompiler } from '../src/native-compiler.js';
import { SidecarClient } from './helpers.js';

const sidecar = path.join(path.dirname(fileURLToPath(import.meta.url)), '..', '..');
const { engineLayout, LAYOUTS } = await import(path.join(sidecar, 'scripts', 'test-files.mjs'));

const real = nativeCompiler()!;
/** Where the compiler ends: past the first file's symbols, before the last. */
const ENDS_AFTER_BYTES = 60_000;

/** A platform package whose executable is cut off in each of its first `$CUTS` runs: killed, or left silent (`$END`). */
function standIn(at: string): void {
  const folder = path.join(at, path.basename(path.dirname(path.dirname(real.executable))));
  const lib = path.join(folder, 'lib');
  fs.mkdirSync(lib, { recursive: true });
  fs.writeFileSync(path.join(folder, 'package.json'), JSON.stringify({ name: 'stand-in', version: real.version }));
  for (const name of fs.readdirSync(path.dirname(real.executable))) {
    if (name.endsWith('.d.ts')) fs.symlinkSync(path.join(path.dirname(real.executable), name), path.join(lib, name));
  }
  const script = `#!/bin/sh
echo run >> "$RUNS"
if [ "$(wc -l < "$RUNS")" -gt "$CUTS" ]; then exec "${real.executable}" "$@"; fi
"${real.executable}" "$@" | { dd bs=1 count=${ENDS_AFTER_BYTES} 2>/dev/null; if [ "$END" = silent ]; then exec sleep 20 >&-; fi; kill -9 $$; }
`;
  fs.writeFileSync(path.join(lib, 'tsc'), script, { mode: 0o755 });
}

const FILES: Record<string, string> = {
  'package.json': JSON.stringify({ name: 'probe', version: '1.0.0' }),
  'tsconfig.json': JSON.stringify({ compilerOptions: { target: 'ES2022', module: 'ES2022', strict: true, types: [] }, include: ['src'] }),
  'src/a.ts': 'export interface Row { id: number; name: string }\nexport const one = (): Row => ({ id: 1, name: "a" });\n',
  'src/b.ts': 'import { one } from "./a";\nexport const two = () => ({ first: one(), all: [one()] });\n',
  // Named by no tsconfig: the program holds it because a request added it.
  'extra/c.ts': 'import { two } from "../src/b";\nexport const three = () => two().all.map((row) => row.name.length);\n',
};

describe('a compiler that stops while the engine asks it', { timeout: 120_000 }, () => {
  let layout: { dir: string; remove(): void };
  let root: string;
  before(async () => {
    const api = (at: string) => fs.symlinkSync(real.api!, at);
    layout = await engineLayout('carrick-ts7-crash-', { ...LAYOUTS['ts7-layer-1'], '@typescript': standIn, 'typescript-native': api });
    root = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), 'carrick-ts7-crash-repo-')));
    for (const [rel, text] of Object.entries(FILES)) {
      fs.mkdirSync(path.dirname(path.join(root, rel)), { recursive: true });
      fs.writeFileSync(path.join(root, rel), text);
    }
  });
  after(() => {
    layout.remove();
    fs.rmSync(root, { recursive: true, force: true });
  });

  let runs = 0;
  /** What the engine answers, and how many compilers it started. */
  async function answers(cuts: number, end: 'killed' | 'silent' = 'killed') {
    const started = path.join(root, `runs-${(runs += 1)}`);
    const client = new SidecarClient(path.join(layout.dir, 'dist', 'src', 'index.js'));
    await client.start({ CUTS: String(cuts), END: end, RUNS: started, CARRICK_COMPILER_ANSWER_LIMIT_MS: '2000' });
    const item = (file: string, line_number: number, alias: string) => ({ file_path: path.join(root, file), line_number, infer_kind: 'signature_return', alias });
    const send = (request: object) => client.send<any>(request as any, 60_000);
    try {
      assert.strictEqual((await send({ action: 'init', request_id: 'init', repo_root: root })).status, 'ready');
      assert.strictEqual((await send({ action: 'add_program_files', request_id: 'add', files: ['extra/c.ts'] })).status, 'success');
      const infer = async () => {
        const requests = [item('src/a.ts', 2, 'One'), item('src/b.ts', 2, 'Two'), item('extra/c.ts', 2, 'Three')];
        const answer = await send({ action: 'infer', request_id: 'infer', requests });
        const types = (answer.inferred_types ?? []).map((row: any) => [row.alias, row.type_string.replaceAll(root, '')]);
        return { status: answer.status as string, errors: answer.errors as string[] | undefined, code: answer.code as string | undefined, types };
      };
      const first = await infer();
      const next = await infer();
      return { ...first, next, starts: fs.readFileSync(started, 'utf8').trim().split('\n').length, log: client.stderr() };
    } finally {
      await client.stop();
    }
  }

  const WHOLE = [
    ['One', 'Row'],
    ['Two', '{ first: import("/src/a").Row; all: import("/src/a").Row[]; }'],
    ['Three', 'number'],
  ];

  it('answers as if nothing happened when it stops once, the files a request added included', async () => {
    const whole = await answers(0);
    assert.deepStrictEqual([whole.status, whole.types, whole.starts], ['success', WHOLE, 1], JSON.stringify(whole));
    const once = await answers(1);
    assert.deepStrictEqual([once.status, once.types, once.starts], ['success', WHOLE, 2], JSON.stringify(once));
    assert.match(once.log, /The compiler stopped \(.*asking this request once more/);
  });

  it('says why and answers the next request when it stops twice', async () => {
    const twice = await answers(2);
    assert.strictEqual(twice.status, 'error', JSON.stringify(twice));
    assert.match(twice.errors!.join('\n'), /the compiler stopped twice on this request: /);
    // The scanner reads the mark, never the words: it saves the sites unread as `compiler_stopped`.
    assert.strictEqual(twice.code, 'compiler_stopped');
    assert.strictEqual(twice.next.code, undefined);
    assert.deepStrictEqual(twice.types, []);
    assert.deepStrictEqual([twice.next.status, twice.next.types, twice.starts], ['success', WHOLE, 3]);
    // The next request has two tries of its own.
    const thrice = await answers(3);
    assert.deepStrictEqual([thrice.status, thrice.next.status, thrice.next.types, thrice.starts], ['error', 'success', WHOLE, 4]);
  });

  it('ends one that does not answer in time, and asks another', async () => {
    const silent = await answers(1, 'silent');
    assert.deepStrictEqual([silent.status, silent.types, silent.starts], ['success', WHOLE, 2], JSON.stringify(silent));
    assert.match(silent.log, /no answer to \w+ within 2 s/);
  });
});
