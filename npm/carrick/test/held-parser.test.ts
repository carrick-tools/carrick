// The held parser's own life (carrick#5745): what it does when the compiler does not answer.

import test from "node:test";
import assert from "node:assert/strict";
import type { Engine } from "../src/held/engine.ts";
import { HeldParser } from "../src/held/parser.ts";

test("closing does not wait for a compiler that hangs: the engine's own close is what ends it", async () => {
  // A compiler that takes the question for a session and never answers.
  const parser = new HeldParser({ apiPipe: () => new Promise<string | null>(() => undefined) } as unknown as Engine);
  void parser.parse("a.ts", "export const a = 1;");
  const closed = (async () => (await parser.close(), "closed"))();
  const late = new Promise<string>((resolve) => setTimeout(resolve, 1000, "still waiting"));
  assert.equal(await Promise.race([closed, late]), "closed");
});
