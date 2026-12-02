#!/usr/bin/env node
// The native binary the screenshot run's language server runs: the fake CLI the
// package's own tests use, plus the one call the held-compiler daemon makes
// (`held-programs --json`), answered from the file CARRICK_SHOTS_PROGRAMS names.

import { spawnSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const argv = process.argv.slice(2);
if (argv[0] === "held-programs" && process.env.CARRICK_SHOTS_PROGRAMS) {
  process.stdout.write(fs.readFileSync(process.env.CARRICK_SHOTS_PROGRAMS, "utf8"));
  process.exit(0);
}
const fake = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..", "..", "..", "npm", "carrick", "test", "fake-carrick.mjs");
const run = spawnSync(process.execPath, [fake, ...argv], { stdio: "inherit" });
process.exit(run.status ?? 1);
