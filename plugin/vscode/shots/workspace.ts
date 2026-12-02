// The invented workspaces the screenshot run opens (plugin/vscode/shots/README
// in run.ts's header). Built at run time in a temporary folder; nothing here
// is a real project, and every name is invented.
//
// Two kinds:
//   - `storedWorkspace`: the layout `plugin/vscode/test/run.ts` uses, answered
//     by the fake CLI over a checked-in fixture (lens, callers, similar, status).
//   - `engineWorkspace`: one committed repository with a fact file built
//     offline, so the real compiler engine can state a break in the editor
//     host with no sign-in and no hosted index.
//
// Run with Node's own type stripping (see run.ts), so only erasable syntax.

import { spawnSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

const here = path.dirname(fileURLToPath(import.meta.url));
export const extensionPath = path.resolve(here, "..");
export const repoRoot = path.resolve(extensionPath, "..", "..");
const cli = path.join(repoRoot, "npm", "carrick");
const sidecar = path.join(repoRoot, "src", "sidecar");
export const fixtures = path.join(cli, "test", "fixtures");

export type Workspace = {
  root: string;
  /** The folder that holds the short HOME of the language server, the wrapper and the program list. */
  home: string;
  /** The file the first scene opens. */
  file: string;
  cleanup: () => void;
};

/** A short folder: a Unix socket path inside a deep one is too long on macOS. */
function shortDir(prefix: string): string {
  return fs.realpathSync(fs.mkdtempSync(path.join("/tmp", prefix)));
}

function lines(count: number): string {
  const body = ['import { thing } from "./thing";'];
  for (let n = 2; n <= count; n += 1) body.push(`  const value${n} = thing();`);
  return `${body.join("\n")}\n`;
}

/** The checked file as real code for the find-similar scenes: `slugify` on lines 12-29 and `titleCase` on 31-38. */
export function newFunctions(count: number): string {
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

/**
 * The wrapper the editor runs as `carrick`: the real CLI entry and language server over the fake native binary
 * (`shots/fake-bin.mjs`), with the compiler engine's switch as asked.
 */
function writeWrapper(home: string, env: Record<string, string>): string {
  const wrapper = path.join(home, "carrick-wrapper.sh");
  fs.writeFileSync(
    wrapper,
    [
      "#!/bin/sh",
      `HOME="${home}" \\`,
      `CARRICK_BIN="${path.join(here, "fake-bin.mjs")}" \\`,
      ...Object.entries(env).map(([name, value]) => `${name}="${value}" \\`),
      "CARRICK_NO_UPDATE_CHECK=1 \\",
      `exec node "${path.join(cli, "bin", "carrick.mjs")}" "$@"`,
      "",
    ].join("\n"),
    { mode: 0o755 },
  );
  return wrapper;
}

function writeSettings(root: string, wrapper: string): void {
  fs.mkdirSync(path.join(root, ".vscode"), { recursive: true });
  fs.writeFileSync(path.join(root, ".vscode", "settings.json"), JSON.stringify({ "carrick.binary": wrapper }));
}

export type StoredOptions = {
  /** A fixture of npm/carrick/test/fixtures the fake CLI answers every check with. */
  fixture: string;
  /** Further env for the fake CLI. */
  env?: Record<string, string>;
  /** The checked file's text, when a scene needs real code in it. */
  text?: string;
};

/** The layout `makeWorkspace` (npm/carrick/test/helpers.ts) writes, answered by the fake CLI. */
export function storedWorkspace(options: StoredOptions): Workspace {
  const root = shortDir("cshot-s-");
  const home = shortDir("cshot-h-");
  fs.mkdirSync(path.join(root, ".carrick"), { recursive: true });
  fs.writeFileSync(path.join(root, ".carrick", "index.json"), "{}");
  const file = path.join(root, "user-service", "src", "routes", "users.ts");
  for (const target of [
    file,
    path.join(root, "order-service", "src", "clients", "users.ts"),
    path.join(root, "order-service", "src", "server.ts"),
    path.join(root, "user-service", "src", "text", "slug.ts"),
  ]) {
    fs.mkdirSync(path.dirname(target), { recursive: true });
    fs.writeFileSync(target, target === file && options.text !== undefined ? options.text : lines(130));
  }
  const wrapper = writeWrapper(home, {
    CARRICK_FAKE_FIXTURE: path.join(fixtures, options.fixture),
    CARRICK_FAKE_REBASE: "1",
    // The compiler engine is a daemon in the user's home, not the fake CLI: these scenes start none.
    CARRICK_COMPILER_LINES: "0",
    ...(options.env ?? {}),
  });
  writeSettings(root, wrapper);
  return { root, home, file, cleanup: () => removeAll(root, home) };
}

/** Removes the workspace and its home. */
function removeAll(...dirs: string[]): void {
  for (const dir of dirs) fs.rmSync(dir, { recursive: true, force: true });
}

type Span = [number, number];

/** The `[start, end)` of `snippet`'s `nth` occurrence in `text`. */
export function spanOf(text: string, snippet: string, nth = 0): Span {
  let at = -1;
  for (let i = 0; i <= nth; i++) at = text.indexOf(snippet, at + 1);
  if (at < 0) throw new Error(`no ${snippet} in the text`);
  return [at, at + snippet.length];
}

export const lineOf = (text: string, snippet: string): number => text.slice(0, text.indexOf(snippet)).split("\n").length;

const group = (type: string, place: { service: string; file: string; line: number; span?: Span }, extra: Record<string, unknown> = {}) => ({
  type,
  symbol: null,
  home: null,
  places: [{ service: place.service, repo: "shop", file: place.file, line: place.line, loc: `${place.file}:${place.line}`, ...(place.span === undefined ? {} : { span: place.span }) }],
  total: 1,
  shown: 0,
  lead: null,
  more: null,
  tail: null,
  shortened: false,
  ...extra,
});

const contract = (row: Record<string, unknown>) => ({ k: "contract", repo: "shop", name: null, site: null, untyped: [], total: 1, ...row });

/** The files of the engine workspace, by path from its root. */
export const ENGINE_FILES = {
  routes: "src/bp-routes.ts",
  httpTotal: "src/bp-http-total.ts",
  resolvers: "src/bp-resolvers.ts",
  gqlTotal: "src/bp-gql-total.ts",
  notify: "src/bp-notify.ts",
  status: "src/bp-status.ts",
  client: "src/bp-web-client.ts",
  query: "src/bp-web-query.ts",
  listen: "src/bp-web-listen.ts",
  narrow: "src/narrow-sends.ts",
  request: "src/request-schemas.ts",
};

/** The fact rows of the engine workspace, from the texts at its one commit. */
function engineRows(text: (rel: string) => string): Array<Record<string, unknown>> {
  const F = ENGINE_FILES;
  const base = { direction: "response", service: "orders-api" };
  const clientLine = lineOf(text(F.client), "fetch(");
  const queryLine = lineOf(text(F.query), "await request(");
  const listenLine = lineOf(text(F.listen), "socket.on(");
  const emitLine = lineOf(text(F.notify), "io.emit(");
  const socketType = '{ id: string; status: "paid" | "open" }';
  const httpValue = "{\n    id: req.params.id,\n    total,\n  }";
  const gqlValue = "{\n        id: args.id,\n        total,\n      }";
  const socketValue = "{\n    id,\n    status,\n  }";
  const narrowText = text(F.narrow);
  const requestText = text(F.request);
  const reqPlace = { service: "web", file: "src/bp-web-client.ts", line: clientLine };
  const reqGroup = (type: string) => group(type, reqPlace, { unwidened: null, unwidened_unread: false });
  return [
    contract({ ...base, side: "producer", protocol: "http", label: "GET /orders/:id", file: F.routes, line: lineOf(text(F.routes), "app.get("), locator: "registration",
      groups: [group("{ id: string; total: number }", { service: "web", file: F.client, line: clientLine })], values: [{ file: F.routes, span: spanOf(text(F.routes), httpValue) }] }),
    contract({ ...base, side: "producer", protocol: "graphql", label: "QUERY order", file: F.resolvers, line: lineOf(text(F.resolvers), "order: async"), locator: "registration",
      groups: [group("{ id: string; total: number } | null", { service: "web", file: F.query, line: queryLine })], values: [{ file: F.resolvers, span: spanOf(text(F.resolvers), gqlValue) }], graphql_root: { type: "Query", field: "order" } }),
    // The listener (producer) carries the emit's payload span in its place; the emitter (consumer) is what arms.
    contract({ ...base, service: "web", side: "producer", protocol: "socket", label: "SERVER->CLIENT order:update", file: F.listen, line: listenLine, locator: "registration",
      groups: [group(socketType, { service: "orders-api", file: F.notify, line: emitLine, span: spanOf(text(F.notify), socketValue) })], values: [{ file: F.listen, span: spanOf(text(F.listen), "payload") }] }),
    contract({ ...base, side: "consumer", protocol: "socket", label: "SERVER->CLIENT order:update", file: F.notify, line: emitLine, locator: "call",
      groups: [group(socketType, { service: "web", file: F.listen, line: listenLine })] }),
    // Replies whose stated type already differs from what they send: the check leaves out the property that differs.
    ...[
      ["GET /item", "{ id: string; name: string; tags: string[]; note?: string }", '{ id: 1, name: "x", tags: [] }', 0],
      ["GET /basket", "{ items: { id: string }[]; total: number }", '{ items: [{ id: "a" }] }', 0],
      // Nothing the caller names is sent: it fails only by the weak-type rule, so it is not checked.
      ["GET /bare", "{ note?: string; label?: string }", "{ id: 1 }", 1],
    ].map(([label, type, value, nth]) =>
      contract({ ...base, side: "producer", protocol: "http", label, file: F.narrow, line: 1, locator: "call", groups: [group(String(type), { service: "web", file: F.client, line: clientLine })], values: [{ file: F.narrow, span: spanOf(narrowText, String(value), Number(nth)) }] }),
    ),
    // A route that reads its body through a schema: its callers' request check, and its reply.
    contract({ ...base, side: "producer", protocol: "http", label: "POST /items", direction: "request", file: F.request, line: lineOf(requestText, 'app.post("/items"'), locator: "registration",
      groups: [reqGroup("{ a: string; n?: number; }")], values: [{ file: F.request, span: spanOf(requestText, "createBody", 1) }] }),
    contract({ ...base, side: "producer", protocol: "http", label: "POST /items", file: F.request, line: lineOf(requestText, 'app.post("/items"'), locator: "registration",
      groups: [group("{ ok: boolean }", reqPlace, { unwidened: null, unwidened_unread: false, shown: 1, lead: "", more: "", tail: "" })], values: [{ file: F.request, span: spanOf(requestText, "{ ok: true }") }] }),
    { k: "gqltypes", repo: "shop", service: "orders-api", types: {
      Query: { fields: { order: { type: "Order" } } },
      Order: { fields: { id: { non_null: { scalar: "ID" } }, total: { non_null: { scalar: "Int" } } } },
    } },
  ];
}

function git(cwd: string, ...args: string[]): string {
  const run = spawnSync("git", ["-c", "user.name=shots", "-c", "user.email=shots@example.test", "-c", "commit.gpgsign=false", ...args], { cwd, encoding: "utf8" });
  if (run.status !== 0) throw new Error(`git ${args.join(" ")}: ${run.stderr}`);
  return run.stdout.trim();
}

/**
 * One committed repository `shop` (services `orders-api` and `web`), a fact file of contract rows built offline
 * with the package's own `buildFacts`, and the program list the daemon asks the native binary for.
 */
export async function engineWorkspace(options: { env?: Record<string, string> } = {}): Promise<Workspace> {
  const root = shortDir("cshot-e-");
  const home = shortDir("cshot-h-");
  const heldNode = path.join(sidecar, "test", "fixtures", "held-node");
  for (const name of ["package.json", "tsconfig.json", "node_modules"]) fs.cpSync(path.join(heldNode, name), path.join(root, name), { recursive: true, dereference: true });
  // The request-schema route imports the compiler engine's own copy of the schema library.
  fs.cpSync(path.join(sidecar, "node_modules", "zod"), path.join(root, "node_modules", "zod"), { recursive: true, dereference: true });
  fs.mkdirSync(path.join(root, "src"));
  const bp = path.join(fixtures, "break-protocols", "src");
  for (const name of fs.readdirSync(bp)) fs.copyFileSync(path.join(bp, name), path.join(root, "src", name));
  for (const name of ["narrow-sends.ts", "request-schemas.ts"]) fs.copyFileSync(path.join(fixtures, "held", name), path.join(root, "src", name));
  fs.writeFileSync(path.join(root, ".gitignore"), ".carrick/\n.vscode/\n");
  git(root, "init", "-q");
  git(root, "add", "-A");
  git(root, "commit", "-q", "-m", "index");
  const commit = git(root, "rev-parse", "HEAD");
  const text = (rel: string): string => fs.readFileSync(path.join(root, rel), "utf8");

  const header = {
    schema: 1,
    writer: 16,
    project_id: "p",
    project_slug: "shots-demo",
    digest: "d1",
    built_at: "2026-01-01T00:00:00Z",
    repos: [{ repo: "shop", service: "orders-api", commit }],
    counts: { rows: 0, producers: 0, consumers: 0 },
  };
  const ndjson = `${[header, ...engineRows(text)].map((row) => JSON.stringify(row)).join("\n")}\n`;
  fs.mkdirSync(path.join(root, ".carrick"), { recursive: true });
  fs.writeFileSync(path.join(root, ".carrick", "index.json"), "{}");
  // The fact file belongs to the project the workspace names here.
  fs.mkdirSync(path.join(root, ".carrick", "hosted"), { recursive: true });
  fs.writeFileSync(path.join(root, ".carrick", "hosted", "snapshot.json"), JSON.stringify({ resolution: { repos: [{ project_slug: header.project_slug }] } }));
  // The package's own modules, loaded by path: this file is not part of its build.
  const store = (await import(pathToFileURL(path.join(cli, "src", "facts", "store.ts")).href)) as typeof import("../../../npm/carrick/src/facts/store.ts");
  const written = await store.buildFacts(ndjson, store.factsPath(root), [{ repo: "shop", path: root }], new Date().toISOString());
  if (written === null) throw new Error("the fact file was not written (node:sqlite missing, or the schema moved)");

  const programs = path.join(home, "programs.json");
  fs.writeFileSync(
    programs,
    JSON.stringify({
      schema: "carrick.held-programs/0",
      services: [{ repo: "shop", service: "orders-api", repo_path: root, sidecar_root: root, tsconfig: null, scan_root: root }],
    }),
  );
  // The check names the service the engine holds, as the real CLI's check would: the status count is read per service.
  const clean = JSON.parse(fs.readFileSync(path.join(fixtures, "check-clean.json"), "utf8")) as Record<string, unknown>;
  const check = path.join(home, "check-clean.json");
  fs.writeFileSync(check, JSON.stringify({ ...clean, service: "orders-api", repo: root }));
  const wrapper = writeWrapper(home, {
    CARRICK_FAKE_FIXTURE: check,
    CARRICK_FAKE_REBASE: "1",
    CARRICK_SHOTS_PROGRAMS: programs,
    CARRICK_COMPILER_LINES: "1",
    CARRICK_CONTRACT_LINES: "1",
    CARRICK_SIDECAR_DIR: sidecar,
    ...(options.env ?? {}),
  });
  writeSettings(root, wrapper);
  const file = path.join(root, ENGINE_FILES.routes);
  return { root, home, file, cleanup: () => removeAll(root, home) };
}
