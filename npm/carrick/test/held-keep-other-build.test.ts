// G12 (carrick#878): an editor's ask never replaces or ends the daemon it finds, whatever its build, one that
// says no hello included; the hooks' asks still replace one. The daemon here is a socket that never says hello,
// held by a live process that is not the asker.

import test from "node:test";
import assert from "node:assert/strict";
import { spawn, type ChildProcess } from "node:child_process";
import fs from "node:fs";
import net from "node:net";
import path from "node:path";
import { askHeld } from "../src/held/client.ts";
import { heldDir, lockPath, socketPath } from "../src/held/paths.ts";
import { alive, takeLock } from "../src/hook/lock.ts";

const ON = { CARRICK_COMPILER_LINES: "1", CARRICK_CONTRACT_LINES: "1" };

async function silentDaemon(t: { after: (fn: () => void | Promise<void>) => void }): Promise<{ root: string; home: string; owner: ChildProcess; file: string }> {
  const home = fs.mkdtempSync("/tmp/hko-");
  t.after(() => fs.rmSync(home, { recursive: true, force: true }));
  const root = path.join(home, "ws");
  fs.mkdirSync(root, { recursive: true });
  const file = path.join(root, "a.ts");
  fs.writeFileSync(file, "export const a = 1;\n");
  // The lock names a live process that is not this one: the daemon a hook of another build started.
  const owner = spawn("sleep", ["30"], { stdio: "ignore" });
  t.after(() => {
    owner.kill();
  });
  fs.mkdirSync(heldDir(home), { recursive: true });
  assert.ok(takeLock(lockPath(root, home), owner.pid!, Date.now(), 30_000));
  // Reads and never answers: no hello. (Reading lets the socket see the asker hang up, so the server can close.)
  const server = net.createServer((conn) => conn.on("error", () => undefined).resume());
  await new Promise<void>((resolve) => server.listen(socketPath(root, home), resolve));
  t.after(() => new Promise<void>((resolve) => server.close(() => resolve())));
  return { root, home, owner, file };
}

test("an ask with keepOtherBuild leaves a daemon that says no hello running, and is answered unavailable", async (t) => {
  const d = await silentDaemon(t);
  const started: string[] = [];
  const answer = await askHeld(d.root, [d.file], { session: "editor-1", kind: "edit", waitMs: 2000, env: { ...ON }, home: d.home, buildId: "mine", keepOtherBuild: true, start: (command) => started.push(command) });
  assert.deepEqual({ state: answer.state, other_build: answer.other_build }, { state: "unavailable", other_build: true });
  assert.equal(alive(d.owner.pid!), true, "the daemon's process was not ended");
  assert.ok(fs.existsSync(lockPath(d.root, d.home)), "its lock is kept");
  assert.deepEqual(started, [], "no daemon started in its place");
});

test("without it (a hook's ask) the same daemon is ended and replaced", async (t) => {
  const d = await silentDaemon(t);
  const started: string[] = [];
  const answer = await askHeld(d.root, [d.file], { session: "s1", kind: "edit", waitMs: 2000, env: { ...ON }, home: d.home, buildId: "mine", start: (command) => started.push(command) });
  assert.equal(answer.state, "cold");
  for (let i = 0; i < 50 && alive(d.owner.pid!); i += 1) await new Promise((r) => setTimeout(r, 20));
  assert.equal(alive(d.owner.pid!), false);
  assert.equal(started.length, 1);
});
