// A fact file the cloud wrote while it still sent `matched` rows (a pair a
// model found, keyed at each end) builds and opens without an error, and an
// edit at either end prints no line from them: pairs a model finds are rows of
// the index now, so the kind has no reader here. Every name is invented.

import test from "node:test";
import assert from "node:assert/strict";
import { workspace } from "./facts-helpers.ts";
import { openFacts } from "../src/facts/store.ts";
import { factLines } from "../src/facts/lines.ts";

const TEN = Array.from({ length: 10 }, (_, i) => `// line ${i + 1}\n`).join("");
const old = (end: "caller" | "server", file: string, line: number, text: string) => ({
  k: "matched",
  end,
  id: "p1",
  kind: "route",
  protocol: "http",
  method: "GET",
  name: "/things",
  service: "api",
  repo: "api",
  file,
  line,
  text,
});

test("a fact file that still holds matched rows opens, and an edit at their lines prints nothing", async (t) => {
  const rows = [old("caller", "src/client.ts", 3, "possible pair at the server"), old("server", "src/routes.ts", 7, "possible pair at the caller")];
  const ws = await workspace(t, { "api/src/client.ts": TEN, "api/src/routes.ts": TEN }, rows);
  const store = await openFacts(ws.root);
  assert.ok(store, "the file opens");
  store.close();
  assert.deepEqual((await factLines(ws.root, [{ file: ws.at("api/src/client.ts"), lines: [3] }], undefined)).lines, []);
  assert.deepEqual((await factLines(ws.root, [{ file: ws.at("api/src/routes.ts"), lines: [7] }], undefined)).lines, []);
});
