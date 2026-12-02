// The editor screenshot run, as one command: `npm run shots` in plugin/vscode.
//
// Plays the scenes of shots/scenes.ts in a real VS Code (1.90, the floor in
// `engines.vscode`) with this checkout's extension, captures each shot through
// the DevTools protocol, and writes the PNGs and `index.md` to `.shots/`.
// The agent running a batch of editor changes then reads every shot.
//
//   npm run shots                       every scene that has a run
//   npm run shots -- --only <id,id>     some scenes
//   npm run shots -- --target <file>    the break scene on a real workspace described by a JSON file
//                                       kept outside the repo (shots/target.example.json is the shape)
//
// Needs, once: `npm ci && npm run build` in npm/carrick and in src/sidecar (the
// editor's language server and the compiler engine it holds), and `npm ci` here.
// CARRICK_SHOTS_VSCODE names an existing VS Code executable to skip the download.
// Run it at normal priority: its timings are read.
//
// Node's own type stripping runs this file, so only erasable syntax.

import { runTests } from "@vscode/test-electron";
import { spawnSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { SCENES, type Scene } from "./scenes.ts";
import { engineWorkspace, fixtures, storedWorkspace, newFunctions, type Workspace } from "./workspace.ts";

const here = path.dirname(fileURLToPath(import.meta.url));
const extensionPath = path.resolve(here, "..");
/** The floor in `engines.vscode`, pinned so the run does not move under us. */
const VSCODE_VERSION = "1.90.0";
const WIDTH = 1500;
const HEIGHT = 950;
const SCALE = 1.5;
const sleep = (ms: number): Promise<void> => new Promise((resolve) => setTimeout(resolve, ms));

type Target = { root: string; file: string; edit: { from: string; to: string }; binary?: string };

const args = process.argv.slice(2);
const flag = (name: string): string | undefined => {
  const at = args.indexOf(name);
  return at >= 0 ? args[at + 1] : undefined;
};
const out = path.resolve(flag("--out") ?? path.join(extensionPath, ".shots"));

type Launch = { name: string; scenes: Scene[]; build: () => Promise<Workspace>; target?: Target };

function plan(): Launch[] {
  const target = flag("--target");
  if (target !== undefined) {
    const given = JSON.parse(fs.readFileSync(path.resolve(target), "utf8")) as Target;
    const scene: Scene = {
      id: "target-break",
      protocol: "http",
      sees: "A break on the real workspace: the edit is saved, the row is waited for, then the edit is undone and saved.",
      check: "engine",
      kind: "break",
      open: given.file,
      edit: { file: given.file, from: given.edit.from, to: given.edit.to },
      waits: "the Error row after a save",
    };
    const root = path.resolve(given.root);
    return [{ name: "target", scenes: [scene], target: given, build: async () => ({ root, home: root, file: path.join(root, given.file), cleanup: () => undefined }) }];
  }
  const only = flag("--only")?.split(",");
  const runnable = SCENES.filter((scene) => scene.check !== "none" && (only === undefined || only.includes(scene.id)));
  const worlds: Array<[NonNullable<Scene["workspace"]>, () => Promise<Workspace>]> = [
    ["engine", () => engineWorkspace()],
    ["stored-mismatch", async () => storedWorkspace({ fixture: "check-mismatch.json" })],
    ["stored-uses", async () => storedWorkspace({ fixture: "lens/check-uses-cross-service.json" })],
    ["stored-similar", async () => storedWorkspace({ fixture: "check-mismatch.json", env: { CARRICK_FAKE_PROBE_FIXTURE: path.join(fixtures, "check-new-functions-similar.json") }, text: newFunctions(130) })],
  ];
  return worlds
    .map(([name, build]) => ({ name, build, scenes: runnable.filter((scene) => scene.workspace === name) }))
    .filter((launch) => launch.scenes.length > 0);
}

async function cdp<T>(url: string, calls: (send: (method: string, params?: object) => Promise<any>) => Promise<T>): Promise<T> {
  const ws = new WebSocket(url);
  await new Promise<void>((resolve, reject) => {
    ws.onopen = () => resolve();
    ws.onerror = () => reject(new Error("devtools socket"));
  });
  let id = 0;
  const pending = new Map<number, (value: any) => void>();
  ws.onmessage = (message) => {
    const data = JSON.parse(String(message.data));
    if (data.id && pending.has(data.id)) pending.get(data.id)!(data);
  };
  const send = (method: string, params: object = {}): Promise<any> =>
    new Promise((resolve) => {
      const mine = ++id;
      pending.set(mine, resolve);
      ws.send(JSON.stringify({ id: mine, method, params }));
    });
  try {
    return await calls(send);
  } finally {
    ws.close();
  }
}

/** Every process below `roots` (their children, and theirs), by pid. */
function descendants(roots: number[]): number[] {
  const table = spawnSync("ps", ["-axo", "pid=,ppid="], { encoding: "utf8" }).stdout.trim().split("\n").map((line) => line.trim().split(/\s+/).map(Number));
  const found = new Set<number>(roots);
  for (let grew = true; grew; ) {
    grew = false;
    for (const [pid, ppid] of table) if (pid !== undefined && ppid !== undefined && found.has(ppid) && !found.has(pid)) (found.add(pid), (grew = true));
  }
  return [...found];
}

/** Processes this launch started whose command line names one of `marks`: the editor, its language server, the engine daemon and the compiler. */
function ours(marks: string[]): number[] {
  const listing = spawnSync("ps", ["-axo", "pid=,command="], { encoding: "utf8" }).stdout.split("\n");
  const roots = listing
    .map((line) => line.trim())
    .filter((line) => line.length > 0 && marks.some((mark) => line.includes(mark)))
    .map((line) => Number(line.split(/\s+/)[0]))
    .filter((pid) => pid !== process.pid);
  return descendants(roots).filter((pid) => pid !== process.pid);
}

/** Stops what the launch started, and says what was left. TERM first, KILL for the stubborn. */
async function stopOurs(marks: string[]): Promise<number[]> {
  for (const signal of ["SIGTERM", "SIGKILL"] as const) {
    const pids = ours(marks);
    if (pids.length === 0) return [];
    for (const pid of pids) {
      try {
        process.kill(pid, signal);
      } catch {
        // already gone
      }
    }
    await sleep(1500);
  }
  return ours(marks);
}

type Result = { id: string; status: string; ms: number | null; msClear: number | null; rows: string[]; note: string; shots: string[] };

async function launch(one: Launch, collected: Result[]): Promise<void> {
  const workspace = await one.build();
  const userData = fs.realpathSync(fs.mkdtempSync("/tmp/cshot-ud-"));
  const comm = fs.realpathSync(fs.mkdtempSync("/tmp/cshot-c-"));
  const port = 9300 + Math.floor(Math.random() * 500);
  // The temporary folders name every process of the launch (the editor, its language server, the daemon). A target's own root is not one: it is the developer's, and other tools may hold it.
  const marks = [userData, ...(one.target === undefined ? [workspace.root, workspace.home] : [])];
  // Every file an edit touches is put back on exit, a signal included.
  const backups = new Map<string, string>();
  for (const scene of one.scenes) {
    const file = scene.edit?.file;
    if (file !== undefined && !backups.has(file)) backups.set(file, fs.readFileSync(path.join(workspace.root, file), "utf8"));
  }
  const restore = (): void => {
    for (const [rel, text] of backups) {
      try {
        fs.writeFileSync(path.join(workspace.root, rel), text);
      } catch {
        // the workspace is gone
      }
    }
  };
  const onSignal = (): void => {
    restore();
    void stopOurs(marks).then(() => process.exit(1));
  };
  process.once("SIGINT", onSignal);
  process.once("SIGTERM", onSignal);
  // The same look in every run, whichever VS Code build was downloaded.
  fs.mkdirSync(path.join(userData, "User"), { recursive: true });
  fs.writeFileSync(
    path.join(userData, "User", "settings.json"),
    JSON.stringify({ "workbench.colorTheme": "Default Dark Modern", "workbench.startupEditor": "none", "window.zoomLevel": 0, ...(one.target?.binary === undefined ? {} : { "carrick.binary": one.target.binary }) }),
  );
  let finished = false;
  const exe = process.env["CARRICK_SHOTS_VSCODE"];
  const tests = runTests({
    version: VSCODE_VERSION,
    ...(exe === undefined ? {} : { vscodeExecutablePath: exe }),
    extensionDevelopmentPath: extensionPath,
    extensionTestsPath: path.join(extensionPath, "out", "shots", "suite.js"),
    launchArgs: [
      workspace.root,
      "--disable-extensions",
      `--user-data-dir=${userData}`,
      "--disable-workspace-trust",
      "--skip-welcome",
      "--skip-release-notes",
      // Without these the window throttles when it is not in front, and captures were lost.
      "--disable-renderer-backgrounding",
      "--disable-backgrounding-occluded-windows",
      "--disable-features=CalculateNativeWinOcclusion",
      `--remote-debugging-port=${port}`,
    ],
    extensionTestsEnv: {
      CARRICK_SHOTS_DIR: comm,
      CARRICK_SHOTS_ROOT: workspace.root,
      CARRICK_SHOTS_IDS: one.scenes.map((scene) => scene.id).join(","),
      ...(one.target === undefined ? {} : { CARRICK_SHOTS_SCENES_JSON: JSON.stringify(one.scenes) }),
    },
  })
    .catch((error: unknown) => console.log(`the editor run ended: ${String(error).slice(0, 200)}`))
    .finally(() => {
      finished = true;
    });
  const started = Date.now();
  try {
    while (!finished && Date.now() - started < 25 * 60_000) {
      await sleep(300);
      let targets: Array<{ type: string; url: string; id: string; webSocketDebuggerUrl: string }>;
      try {
        targets = (await (await fetch(`http://127.0.0.1:${port}/json`)).json()) as typeof targets;
      } catch {
        continue;
      }
      const page = targets.find((one) => one.type === "page" && /workbench/.test(one.url));
      if (page === undefined) continue;
      for (const name of fs.readdirSync(comm)) {
        const match = /^req\.(.+)$/.exec(name);
        if (match === null || fs.existsSync(path.join(comm, `done.${match[1]}`))) continue;
        const png = await cdp(page.webSocketDebuggerUrl, async (send) => {
          await Promise.race([send("Page.bringToFront"), sleep(3000)]);
          await Promise.race([send("Emulation.setDeviceMetricsOverride", { width: WIDTH, height: HEIGHT, deviceScaleFactor: SCALE, mobile: false }), sleep(8000)]);
          await sleep(500);
          const shot = await Promise.race([send("Page.captureScreenshot", { format: "png" }), sleep(15_000).then(() => null)]);
          return shot?.result?.data !== undefined ? Buffer.from(shot.result.data, "base64") : null;
        });
        if (png !== null) {
          fs.mkdirSync(out, { recursive: true });
          fs.writeFileSync(path.join(out, `${match[1]}.png`), png);
        } else console.log(`no capture for ${match[1]}`);
        fs.writeFileSync(path.join(comm, `done.${match[1]}`), "");
      }
    }
    await tests;
  } finally {
    restore();
    const resultsFile = path.join(comm, "results.jsonl");
    if (fs.existsSync(resultsFile)) {
      for (const line of fs.readFileSync(resultsFile, "utf8").split("\n")) if (line.length > 0) collected.push(JSON.parse(line) as Result);
    }
    const log = path.join(comm, "suite.log");
    if (fs.existsSync(log)) {
      fs.mkdirSync(out, { recursive: true });
      fs.appendFileSync(path.join(out, "suite.log"), `# ${one.name}\n${fs.readFileSync(log, "utf8")}`);
    }
    const left = await stopOurs(marks);
    if (left.length > 0) console.log(`processes still running after the stop: ${left.join(" ")}`);
    process.removeListener("SIGINT", onSignal);
    process.removeListener("SIGTERM", onSignal);
    if (one.target === undefined) workspace.cleanup();
    fs.rmSync(userData, { recursive: true, force: true });
    fs.rmSync(comm, { recursive: true, force: true });
  }
}

function indexOf(results: Result[]): string {
  const all = SCENES;
  const rows = all.map((scene) => {
    if (scene.check === "none") return `- ${scene.id} | ${scene.protocol} | ${scene.sees} | not shot (gap: ${scene.gap ?? "no run"})`;
    const result = results.find((one) => one.id === scene.id);
    if (result === undefined) return `- ${scene.id} | ${scene.protocol} | ${scene.sees} | not run`;
    const files = result.shots.map((shot) => `${shot}.png`).join(", ") || "no shot";
    const ms = result.ms === null ? "n/a" : `${result.ms} ms`;
    const clear = result.msClear === null ? "" : `, ${result.msClear} ms to clear`;
    return `- ${scene.id} | ${scene.protocol} | ${scene.sees} | ${files} | ${result.status}, save to row ${ms}${clear}${result.note ? ` (${result.note.trim()})` : ""}`;
  });
  const extra = results.filter((one) => !all.some((scene) => scene.id === one.id)).map((one) => `- ${one.id} | ${one.shots.map((shot) => `${shot}.png`).join(", ")} | ${one.status}, save to row ${one.ms === null ? "n/a" : `${one.ms} ms`}`);
  return ["# Editor shots", "", "id | protocol | what the developer sees | files | result", "", ...rows, ...extra, ""].join("\n");
}

async function main(): Promise<void> {
  fs.mkdirSync(out, { recursive: true });
  for (const name of fs.readdirSync(out)) fs.rmSync(path.join(out, name), { force: true });
  const results: Result[] = [];
  try {
    for (const one of plan()) await launch(one, results);
  } finally {
    fs.writeFileSync(path.join(out, "index.md"), indexOf(results));
  }
  console.log(indexOf(results));
}

main().catch((error: unknown) => {
  console.error(error);
  process.exit(1);
});
