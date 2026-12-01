// Starts VS Code with this checkout's extension on a throwaway workspace, and
// runs test/suite.ts inside the extension host. carrick#5220.
//
// The extension talks to the real CLI entry and the real language server; only
// the native binary is the fake the npm package's own tests use, so what an
// editor change can break is what runs. Needs `npm ci && npm run build` in
// npm/carrick first (bin/carrick.mjs imports dist/). Reference:
// plugin/TEST-PLAN.md row 4.1.

import { runTests } from "@vscode/test-electron";
import * as fs from "node:fs";
import * as os from "node:os";
import * as path from "node:path";

// Compiled to out/test/, so the extension is two levels up and the repo four.
const extensionPath = path.resolve(__dirname, "..", "..");
const repo = path.resolve(extensionPath, "..", "..");

/** The floor in `engines.vscode`, pinned so the test does not move under us. */
const VSCODE_VERSION = "1.90.0";

function lines(count: number): string {
  const body = ['import { thing } from "./thing";'];
  for (let n = 2; n <= count; n += 1) body.push(`  const value${n} = thing();`);
  return `${body.join("\n")}\n`;
}

/**
 * The checked file as real code for the find-similar run: `slugify` on lines 12-29 and `titleCase` on 31-38, where
 * check-new-functions-similar.json says they start, so the server can read where each one ends.
 */
function newFunctions(count: number): string {
  const body = lines(count).split("\n");
  body[11] = "export function slugify(input: string): string {";
  for (let n = 13; n <= 27; n += 1) body[n - 1] = "  // step";
  body[27] = "  return input;";
  body[28] = "}";
  body[29] = "";
  body[30] = "export function titleCase(input: string): string {";
  for (let n = 32; n <= 36; n += 1) body[n - 1] = "  // step";
  body[36] = "  return input;";
  body[37] = "}";
  return body.join("\n");
}

const fixtures = path.join(repo, "npm", "carrick", "test", "fixtures");

/** One launch of VS Code: a suite in `out/test/`, the check answer the fake CLI gives, and any more fake env. */
type Run = { suite: string; fixture: string; env?: Record<string, string>; /** The checked file's text, when a run needs real code in it. */ text?: string };

const runs: Run[] = [
  { suite: "suite.js", fixture: "check-mismatch.json", env: { CARRICK_FAKE_REBASE: "1" } },
  {
    suite: "suite-status.js",
    fixture: "check-mismatch.json",
    env: { CARRICK_FAKE_REBASE: "1", CARRICK_FAKE_STATUS_FIXTURE: path.join(fixtures, "status-workspace.json") },
  },
  { suite: "suite-uses.js", fixture: "lens/check-uses-cross-service.json", env: { CARRICK_FAKE_REBASE: "1" } },
  { suite: "suite-duplicates.js", fixture: "check-mismatch.json", env: { CARRICK_FAKE_REBASE: "1" } },
  {
    suite: "suite-similar.js",
    fixture: "check-mismatch.json",
    env: { CARRICK_FAKE_REBASE: "1", CARRICK_FAKE_PROBE_FIXTURE: path.join(fixtures, "check-new-functions-similar.json") },
    text: newFunctions(130),
  },
  {
    suite: "suite-notice.js",
    fixture: "check-mismatch.json",
    env: { CARRICK_FAKE_REBASE: "1", CARRICK_FAKE_STATUS_FIXTURE: path.join(fixtures, "status-workspace.json") },
  },
];

/** The layout `makeWorkspace` (npm/carrick/test/helpers.ts) writes, plus the settings. */
function makeWorkspace(run: Run): { root: string; file: string } {
  const root = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), "carrick-editor-")));
  fs.mkdirSync(path.join(root, ".carrick"), { recursive: true });
  fs.writeFileSync(path.join(root, ".carrick", "index.json"), "{}");
  const file = path.join(root, "user-service", "src", "routes", "users.ts");
  for (const target of [
    file,
    path.join(root, "order-service", "src", "clients", "users.ts"),
    path.join(root, "order-service", "src", "server.ts"),
    // A candidate of check-new-functions-similar.json, in the edited repo.
    path.join(root, "user-service", "src", "text", "slug.ts"),
  ]) {
    fs.mkdirSync(path.dirname(target), { recursive: true });
    fs.writeFileSync(target, target === file && run.text !== undefined ? run.text : lines(130));
  }
  // The real CLI entry and server over the fake native binary.
  const wrapper = path.join(root, "carrick-wrapper.sh");
  const cli = path.join(repo, "npm", "carrick");
  fs.writeFileSync(
    wrapper,
    [
      "#!/bin/sh",
      `CARRICK_BIN="${path.join(cli, "test", "fake-carrick.mjs")}" \\`,
      `CARRICK_FAKE_FIXTURE="${path.join(fixtures, run.fixture)}" \\`,
      ...Object.entries(run.env ?? {}).map(([name, value]) => `${name}="${value}" \\`),
      "CARRICK_NO_UPDATE_CHECK=1 \\",
      // The compiler engine is a daemon in the user's home, not the fake CLI: no run starts one.
      "CARRICK_COMPILER_LINES=0 \\",
      `exec node "${path.join(cli, "bin", "carrick.mjs")}" "$@"`,
      "",
    ].join("\n"),
    { mode: 0o755 },
  );
  fs.mkdirSync(path.join(root, ".vscode"));
  fs.writeFileSync(
    path.join(root, ".vscode", "settings.json"),
    JSON.stringify({ "carrick.binary": wrapper }),
  );
  return { root, file };
}

async function launch(run: Run): Promise<void> {
  const { root, file } = makeWorkspace(run);
  const userData = `${root}-ud`;
  try {
    await runTests({
      version: VSCODE_VERSION,
      extensionDevelopmentPath: extensionPath,
      extensionTestsPath: path.join(__dirname, run.suite),
      // A short user-data dir: the IPC socket path inside a deep checkout is too long.
      launchArgs: [root, "--disable-extensions", `--user-data-dir=${userData}`],
      extensionTestsEnv: { CARRICK_EDITOR_TEST_FILE: file },
    });
  } finally {
    fs.rmSync(root, { recursive: true, force: true });
    fs.rmSync(userData, { recursive: true, force: true });
  }
}

async function main(): Promise<void> {
  for (const run of runs) await launch(run);
}

main().catch((error) => {
  console.error(error);
  process.exit(1);
});
