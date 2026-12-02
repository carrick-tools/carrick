// The scene list is well formed: unique ids, every protocol of the V1 list is a
// scene or a gap entry, and each entry says what a run needs. Run with
// `npm run test:shots`.

import assert from "node:assert/strict";
import test from "node:test";
import { PROTOCOLS, SCENES } from "./scenes.ts";

test("scene ids are unique", () => {
  const ids = SCENES.map((scene) => scene.id);
  assert.deepEqual(ids, [...new Set(ids)]);
});

test("every protocol of the V1 list has a scene or a gap entry", () => {
  for (const protocol of PROTOCOLS) {
    assert.ok(SCENES.some((scene) => scene.protocol === protocol), `no scene or gap for ${protocol}`);
  }
  for (const scene of SCENES) assert.ok((PROTOCOLS as readonly string[]).includes(scene.protocol), `${scene.id}: unknown protocol ${scene.protocol}`);
});

test("a gap names why it has no run, and a run has what it needs", () => {
  for (const scene of SCENES) {
    assert.ok(scene.sees.length > 0, `${scene.id}: sees`);
    if (scene.check === "none") {
      assert.ok(scene.gap, `${scene.id}: a gap says why`);
      assert.equal(scene.kind, undefined, `${scene.id}: a gap has no run`);
      continue;
    }
    assert.ok(scene.kind, `${scene.id}: kind`);
    assert.ok(scene.workspace, `${scene.id}: workspace`);
    assert.ok(scene.open, `${scene.id}: open`);
    assert.equal(scene.check === "engine", scene.workspace === "engine", `${scene.id}: the engine scenes are the engine workspace's`);
    if (scene.kind === "break") assert.ok(scene.edit, `${scene.id}: a break scene has its edit`);
    if (scene.kind === "similar") assert.equal(typeof scene.cursorLine, "number", `${scene.id}: cursorLine`);
  }
});
