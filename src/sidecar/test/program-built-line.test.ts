/**
 * One info line per compiler process, from the request that builds its
 * program: `program built in <ms> ms (<n> files; project <a> ms, compiler program
 * <b> ms, checker <c> ms)`, logged when the checker first exists. The scan logs carry it so
 * the time a program build costs is read from a log, not guessed. A process
 * that has not been asked anything builds nothing and prints nothing.
 */

import { describe, it, after } from 'node:test';
import * as assert from 'node:assert';
import * as fs from 'node:fs';
import * as os from 'node:os';
import * as path from 'node:path';
import { SidecarClient } from './helpers.js';

const LINE = /program built in (\d+) ms \((\d+) files; project (\d+) ms, compiler program (\d+) ms, checker (\d+) ms\)/g;
const SOURCE = 'export function total(a: number, b: number) {\n  return a + b;\n}\n';

const roots: string[] = [];
const clients: SidecarClient[] = [];

after(async () => {
  for (const client of clients) await client.stop();
  for (const root of roots) fs.rmSync(root, { recursive: true, force: true });
});

function writeTree(): string {
  const root = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), 'carrick-ftime-')));
  roots.push(root);
  fs.mkdirSync(path.join(root, 'src'));
  fs.writeFileSync(
    path.join(root, 'tsconfig.json'),
    JSON.stringify({ compilerOptions: { strict: true, module: 'NodeNext', moduleResolution: 'NodeNext' }, include: ['src/**/*'] })
  );
  fs.writeFileSync(path.join(root, 'src', 'a.ts'), SOURCE);
  fs.writeFileSync(path.join(root, 'src', 'b.ts'), 'export const b = 1;\n');
  return root;
}

describe('program built line', () => {
  it('prints once, with its milliseconds and file count, at the request that builds the program', async () => {
    const root = writeTree();
    const client = new SidecarClient();
    clients.push(client);
    await client.start();
    const init = await client.send<{ status: string }>({ action: 'init', request_id: 'init', repo_root: root }, 60_000);
    assert.strictEqual(init.status, 'ready');
    assert.strictEqual([...client.stderr().matchAll(LINE)].length, 0, 'init builds nothing');

    for (const id of ['one', 'two']) {
      const answer = await client.send<{ status: string; errors?: string[] }>(
        {
          action: 'infer',
          request_id: id,
          requests: [{ file_path: path.join(root, 'src', 'a.ts'), line_number: 1, infer_kind: 'signature_return', alias: 'total' }],
        },
        60_000
      );
      assert.strictEqual(answer.status, 'success', JSON.stringify(answer.errors));
    }
    const lines = [...client.stderr().matchAll(LINE)];
    assert.strictEqual(lines.length, 1, `one line per process, not per request:\n${client.stderr()}`);
    assert.ok(Number(lines[0][1]) >= 0);
    assert.ok(Number(lines[0][2]) >= 2, 'the compiler program holds both files of the tsconfig and the library files');
    assert.ok(Number(lines[0][1]) >= Number(lines[0][3]) + Number(lines[0][4]) + Number(lines[0][5]) - 3, lines[0][0]);
  });
});
