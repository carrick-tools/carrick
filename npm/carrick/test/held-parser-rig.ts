// A real compiler process to parse through (carrick#5745): the held parser asks the engine's own language server, so a
// test that parses starts one over an empty project. Tests of the pure re-anchor and the stated-type keys use `startParser`;
// a fake engine that must still answer parses takes its pipe from `lend`.

import fs from "node:fs";
import { createRequire } from "node:module";
import os from "node:os";
import path from "node:path";
import { Ts7Lsp, type Engine } from "../src/held/engine.ts";
import { HeldParser } from "../src/held/parser.ts";
import { testDir } from "./helpers.ts";

/** The native compiler the `typescript-native` alias installs for this host. */
export function nativeTsc(): string {
  const require = createRequire(path.join(testDir, "..", "package.json"));
  return path.join(path.dirname(require.resolve(`@typescript/typescript-${process.platform}-${process.arch}/package.json`)), "lib", "tsc");
}

export type ParserRig = { engine: Ts7Lsp; parser: HeldParser; close: () => Promise<void> };

/** A compiler process over an empty project, and the parser that asks it. */
export function startParser(): ParserRig {
  const cwd = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), "held-parser-")));
  fs.writeFileSync(path.join(cwd, "tsconfig.json"), "{}");
  const engine = new Ts7Lsp(nativeTsc(), cwd);
  const parser = new HeldParser(engine);
  return {
    engine,
    parser,
    close: async () => {
      await parser.close();
      await engine.close();
      fs.rmSync(cwd, { recursive: true, force: true });
    },
  };
}

/** `fake` with the pipe of a real compiler's API session, so its service can parse. */
export function lend<T extends Engine>(fake: T, rig: ParserRig): T {
  fake.apiPipe = () => rig.engine.apiPipe();
  return fake;
}
