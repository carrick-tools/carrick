// The background `carrick refresh` a session start asks for (carrick#955,
// carrick#5321). It reads the hosted index and scans nothing; there is no
// background job that scans the workspace on this machine.

import assert from "node:assert/strict";
import test from "node:test";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { claimRefresh, forwardInBackground, FORWARD_MARKER, markerPath } from "../src/hook/refresh.ts";
import { JOBS, requestPath } from "../src/hook/rechecks.ts";

function workspace(): { root: string; cleanup: () => void } {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), "carrick-refresh-"));
  fs.mkdirSync(path.join(root, ".carrick"));
  return { root, cleanup: () => fs.rmSync(root, { recursive: true, force: true }) };
}

// The failing-first case of carrick#5321: the runner had a `refresh` job that
// re-scanned every repo on this machine, which a session start asked for while
// a repo waited for its first hosted index. The one job left is the hosted
// refresh.
test("the only job a hook can ask the runner for is the hosted refresh", () => {
  assert.deepEqual(JOBS, ["forward"]);
});

test("two sessions opening at once produce one refresh", () => {
  const { root, cleanup } = workspace();
  try {
    const now = Date.parse("2026-09-11T12:00:00Z");
    const cooldown = 60 * 60_000;
    const winners = [
      claimRefresh(markerPath(root, FORWARD_MARKER), now, cooldown),
      claimRefresh(markerPath(root, FORWARD_MARKER), now, cooldown),
    ];
    assert.deepEqual(winners, [true, false]);
    assert.ok(fs.existsSync(markerPath(root, FORWARD_MARKER)));
    assert.deepEqual(
      fs.readdirSync(path.join(root, ".carrick")),
      [FORWARD_MARKER],
      "the claim leaves no temporary file behind",
    );
  } finally {
    cleanup();
  }
});

test("a workspace that cannot be claimed is left alone rather than failing", () => {
  const { root, cleanup } = workspace();
  try {
    // A directory where the marker goes: the claim cannot be taken and the
    // session start must still finish.
    fs.mkdirSync(markerPath(root, FORWARD_MARKER));
    let started = 0;
    const asked = forwardInBackground(root, {
      now: Date.now(),
      start: () => { started += 1; },
      env: {},
    });
    assert.equal(asked, false);
    assert.equal(started, 0);
  } finally {
    cleanup();
  }
});

test("the cooldown can be stated for a machine that wants it shorter", () => {
  const { root, cleanup } = workspace();
  try {
    let started = 0;
    const options = {
      start: (): void => { started += 1; },
      env: { CARRICK_FORWARD_COOLDOWN_MS: "0" },
    };
    const now = Date.parse("2026-09-11T12:00:00Z");
    assert.ok(forwardInBackground(root, { ...options, now }));
    assert.ok(forwardInBackground(root, { ...options, now: now + 1 }));
    // Both asked; the one runner the first started serves the second.
    assert.equal(started, 1);
  } finally {
    cleanup();
  }
});

// The background refresh: asked at most once per cooldown, and silent. It is
// asked whatever the index holds, because it is also what brings a first
// index, or a repo still waiting for its hosted index, onto this machine.
test("a session asks for the hosted refresh in the background, once per cooldown", () => {
  const { root, cleanup } = workspace();
  try {
    const started: Array<{ command: string; args: string[]; env: NodeJS.ProcessEnv }> = [];
    const start = (command: string, args: string[], env: NodeJS.ProcessEnv): void => {
      started.push({ command, args, env });
    };
    const env = { CARRICK_BIN: "carrick" };
    const now = Date.parse("2026-10-27T09:00:00Z");
    assert.equal(forwardInBackground(root, { now, start, env }), true);
    // The refresh is asked of the re-check runner, which runs it under its
    // lock (READY-A2 P11): the request is written and the runner started,
    // never the binary on its own. It holds nothing awake: it scans nothing.
    assert.equal(started.length, 1);
    assert.equal(started[0]!.command, process.execPath);
    assert.match(started[0]!.args[0]!, /recheck-run\.(ts|js)$/);
    assert.equal(started[0]!.args[1], root);
    assert.equal(started[0]!.env["CARRICK_NO_KEEP_AWAKE"], "1");
    assert.ok(fs.existsSync(requestPath(root, "forward")));
    assert.ok(fs.existsSync(markerPath(root, FORWARD_MARKER)));
    // Inside the cooldown, nothing.
    assert.equal(forwardInBackground(root, { now: now + 60_000, start, env }), false);
    // After it, again: main may have moved, or a waiting repo's index landed.
    assert.equal(forwardInBackground(root, { now: now + 16 * 60_000, start, env }), true);
    assert.equal(started.length, 2);
  } finally {
    cleanup();
  }
});
