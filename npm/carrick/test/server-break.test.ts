// The language server asks the held compiler engine on open and on save, and
// shows its break as an Error on the route (carrick#878, T-G G5 to G8). The
// engine is a stand-in daemon behind the checkout's socket in a temporary home,
// answering as the real daemon does; the check is the fake CLI.

import test from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import net from "node:net";
import path from "node:path";
import { pathToFileURL } from "node:url";
import { LspClient } from "./lsp-client.ts";
import { fakeEnv, fixturePath, makeWorkspace } from "./helpers.ts";
import { buildInputs, heldBuildId } from "../src/held/build.ts";
import type { HeldAnswer, HeldLine, HeldRequest } from "../src/held/daemon.ts";
import { heldDir, helloPath, lockPath, placedPath, socketPath } from "../src/held/paths.ts";
import { takeLock } from "../src/hook/lock.ts";

type Row = { code?: string; severity: number; message: string; range: { start: { line: number } }; relatedInformation?: Array<{ message: string }> };

/** A daemon of the server's own build: every edit ask is answered with the next answer in `edits`. */
async function standIn(
  t: { after: (fn: () => void | Promise<void>) => void },
  root: string,
  env: NodeJS.ProcessEnv,
  edits: Array<HeldAnswer & { delayMs?: number }>,
): Promise<{ home: string; requests: HeldRequest[] }> {
  // A short home: a Unix socket path is capped near 104 bytes on macOS.
  const home = fs.mkdtempSync("/tmp/cbs-");
  t.after(() => fs.rmSync(home, { recursive: true, force: true }));
  fs.mkdirSync(heldDir(home), { recursive: true });
  const build = heldBuildId(buildInputs({ ...env, HOME: home }));
  assert.ok(takeLock(lockPath(root, home), process.pid, Date.now(), 30_000));
  fs.writeFileSync(helloPath(root, home), JSON.stringify({ pid: process.pid, build_id: build }));
  const requests: HeldRequest[] = [];
  const server = net.createServer((conn) => {
    let buffer = "";
    conn.on("error", () => undefined);
    conn.on("data", (chunk) => {
      buffer += chunk.toString("utf8");
      for (let end = buffer.indexOf("\n"); end >= 0; end = buffer.indexOf("\n")) {
        const frame = JSON.parse(buffer.slice(0, end)) as { hello?: boolean; ask?: HeldRequest };
        buffer = buffer.slice(end + 1);
        if (frame.hello) {
          conn.write(`${JSON.stringify({ hello: { build_id: build, pid: process.pid, root } })}\n`);
          continue;
        }
        const request = frame.ask!;
        requests.push(request);
        // As the daemon does, a ready answer names the services that answered.
        const { delayMs = 0, ...next } = request.kind === "read" ? { state: "ready" as const, lines: [], ms: 1 } : (edits.shift() ?? { state: "ready" as const, lines: [], ms: 1 });
        const answer: HeldAnswer = next.state === "ready" && next.answered === undefined ? { ...next, answered: ["user-service"] } : next;
        setTimeout(() => conn.writable && conn.end(`${JSON.stringify(answer)}\n`), delayMs);
      }
    });
  });
  await new Promise<void>((resolve) => server.listen(socketPath(root, home), resolve));
  t.after(() => new Promise<void>((resolve) => server.close(() => resolve())));
  return { home, requests };
}

const ON = { CARRICK_COMPILER_LINES: "1", CARRICK_CONTRACT_LINES: "1" };

/** The daemon's placed file for the fixture's service: `armed` checked routes of the opened file, then the unchecked ones. */
function placeRoutes(root: string, home: string, armed: number, unarmed: Array<{ reason: string; label: string }> = []): void {
  const placed = placedPath(root, "user-service", home);
  fs.mkdirSync(path.dirname(placed), { recursive: true });
  fs.writeFileSync(placed, JSON.stringify({
    service: "user-service",
    armed: Array.from({ length: armed }, (_, i) => ({ file: "src/routes/users.ts", label: `GET /r${i}` })),
    unarmed: unarmed.map((row) => ({ ...row, file: "src/routes/users.ts" })),
  }));
}

/** Every break notice the client has been sent, in order, from either notification. */
function sentNotices(client: LspClient): Array<{ file: string; state: string; line: string; breaks?: number; checked?: number; total?: number; routes?: unknown[] }> {
  return client.notifications.flatMap((n) => {
    const params = n.params as { breakOnSave?: never; line?: string } & Record<string, never>;
    const inner = (n.params as { breakOnSave?: unknown }).breakOnSave ?? (n.method === "carrick/breakOnSave" ? params : undefined);
    return inner ? [inner as ReturnType<typeof sentNotices>[number]] : [];
  });
}

/** The engine's line for the fixture's route, `GET /api/users/:id` at line 42 of the opened file. */
const routeLine = (file: string, root: string): HeldLine => ({
  row_key: "k",
  group: 0,
  label: "GET /api/users/:id",
  consumer: "order-service",
  file: "src/routes/users.ts",
  line: 43,
  message: "Property 'email' is missing in type '{ id: string; }' but required in type 'O1_0'.",
  row_file: "src/routes/users.ts",
  row_line: 42,
  row_path: file,
  places: [{ service: "order-service", file: "src/clients/users.ts", line: 18 }],
  expected: "{ id: string; email: string }",
  main_commit: null,
  named_files: [path.join(root, "order-service/src/clients/users.ts")],
});

function lastRows(client: LspClient, file: string): Row[] {
  const uri = pathToFileURL(file).toString();
  const mine = client.publishes.filter((p) => p.uri === uri);
  return (mine[mine.length - 1]?.diagnostics ?? []) as Row[];
}

const save = (client: LspClient, file: string): void => client.notify("textDocument/didSave", { textDocument: { uri: pathToFileURL(file).toString() } });

/** The mismatch fixture with its route row's verdict stated for the response half (and, optionally, more rows). */
function fixtureWith(root: string, extra: (items: Array<Record<string, unknown>>) => void = () => undefined): string {
  const fixture = JSON.parse(fs.readFileSync(fixturePath("check-mismatch.json"), "utf8")) as { items: Array<Record<string, unknown>> };
  fixture.items[0]!["direction"] = "response";
  extra(fixture.items);
  const file = path.join(root, "check-response.json");
  fs.writeFileSync(file, JSON.stringify(fixture));
  return file;
}

// carrick#5293: the last-check list marks the route a break sits on, from the rows the break count reads.
test("the notice of a save with a break marks the broken route and lists it first", async (t) => {
  const workspace = makeWorkspace();
  t.after(() => workspace.cleanup());
  const env = fakeEnv({ ...ON, CARRICK_FAKE_FIXTURE: fixtureWith(workspace.root) });
  const daemon = await standIn(t, workspace.root, env, [
    { state: "ready", lines: [routeLine(workspace.file, workspace.root)], ms: 90 },
  ]);
  const placed = placedPath(workspace.root, "user-service", daemon.home);
  fs.mkdirSync(path.dirname(placed), { recursive: true });
  fs.writeFileSync(placed, JSON.stringify({
    service: "user-service",
    armed: [{ file: "src/routes/users.ts", label: "GET /r0" }, { file: "src/routes/users.ts", label: "GET /api/users/:id" }],
    unarmed: [],
  }));
  const client = new LspClient({ env: { ...env, HOME: daemon.home } });
  t.after(() => client.stop());
  await client.initialize(workspace.root, "Visual Studio Code", { boundarySurface: true });
  client.open(workspace.file);
  await client.waitFor(() => lastRows(client, workspace.file).length > 0, "the check's rows");
  save(client, workspace.file);
  await client.waitFor(() => sentNotices(client).some((n) => n.breaks === 1), "the save's notice");
  const notice = sentNotices(client).filter((n) => n.breaks === 1).at(-1)!;
  assert.deepEqual(notice.routes, [
    { label: "GET /api/users/:id", checked: true, broken: true },
    { label: "GET /r0", checked: true },
  ]);
});

test("a save the engine answers with a break shows it as an Error on the route, in place of the stored verdict there, and clears when it no longer holds", async (t) => {
  const workspace = makeWorkspace();
  t.after(() => workspace.cleanup());
  const env = fakeEnv({ ...ON, CARRICK_FAKE_FIXTURE: fixtureWith(workspace.root) });
  const daemon = await standIn(t, workspace.root, env, [
    { state: "ready", lines: [routeLine(workspace.file, workspace.root)], ms: 90 },
    { state: "ready", lines: [], ms: 80 },
  ]);
  const client = new LspClient({ env: { ...env, HOME: daemon.home } });
  t.after(() => client.stop());
  await client.initialize(workspace.root, "Visual Studio Code", { boundarySurface: true });
  client.open(workspace.file);
  await client.waitFor(() => lastRows(client, workspace.file).length > 0, "the check's rows");
  const stored = lastRows(client, workspace.file);
  assert.ok(stored.some((r) => r.code === "type_mismatch" && r.range.start.line === 41), "the stored verdict on the route");

  save(client, workspace.file);
  await client.waitFor(() => lastRows(client, workspace.file).some((r) => r.code === "break"), "the engine's break");
  const rows = lastRows(client, workspace.file);
  const [shown] = rows.filter((r) => r.code === "break");
  assert.equal(shown!.severity, 1, "Error");
  assert.equal(shown!.range.start.line, 41);
  assert.match(shown!.message, /consumer in order-service/);
  assert.deepEqual(shown!.relatedInformation?.map((r) => r.message), ["consumer in order-service"]);
  assert.equal(rows.filter((r) => r.range.start.line === 41).length, 1, "the engine's row replaces the stored one on the same route");
  assert.equal(rows.length, stored.length, "every other stored row stays");
  // A guest ask, decided inside the daemon (G11): never a seq, never the agent's session.
  assert.deepEqual(daemon.requests.map((r) => [r.kind, r.seq, r.session.startsWith("editor-"), r.guest]), [
    ["read", undefined, true, true],
    ["edit", undefined, true, true],
  ]);

  // The notice is sent just after the rows: wait for it rather than read a race.
  await client.waitFor(() => client.notifications.some((n) => n.method === "carrick/boundary" && (n.params as { breakOnSave?: unknown }).breakOnSave), "the save's notice");
  const notices = client.notifications.filter((n) => n.method === "carrick/boundary").map((n) => n.params as { service: string; breakOnSave?: { line: string } });
  const notice = notices.find((n) => n.breakOnSave !== undefined);
  assert.equal(notice?.service, "user-service", "the existing fields, as a check sends them");
  assert.match(notice!.breakOnSave!.line, /^Break check at the last save of user-service\/src\/routes\/users\.ts: 1 mismatch listed in Problems \(possibly in another file\)\./);
  assert.equal((notice!.breakOnSave as { breaks?: number }).breaks, 1, "the break count rides on the notice");

  save(client, workspace.file);
  await client.waitFor(() => !lastRows(client, workspace.file).some((r) => r.code === "break"), "the break cleared");
  assert.deepEqual(lastRows(client, workspace.file), stored, "back to the stored rows");
});

test("a break stated at a save of one file clears at a save of another file of the same service: the engine answers for its service", async (t) => {
  const workspace = makeWorkspace();
  t.after(() => workspace.cleanup());
  const env = fakeEnv(ON);
  const other = path.join(workspace.service, "src", "routes", "orders.ts");
  fs.writeFileSync(other, "export const orders = 1;\n");
  const daemon = await standIn(t, workspace.root, env, [
    { state: "ready", lines: [routeLine(workspace.file, workspace.root)], ms: 90 },
    { state: "ready", lines: [], ms: 80 },
  ]);
  const client = new LspClient({ env: { ...env, HOME: daemon.home } });
  t.after(() => client.stop());
  await client.initialize(workspace.root, "Visual Studio Code", { boundarySurface: true });
  client.open(workspace.file);
  save(client, workspace.file);
  await client.waitFor(() => lastRows(client, workspace.file).some((r) => r.code === "break"), "the engine's break");
  client.open(other);
  save(client, other);
  await client.waitFor(() => !lastRows(client, workspace.file).some((r) => r.code === "break"), "the break cleared by the other file's save");
});

test("a save the check names no service for is told on its own notification, never as a service entry", async (t) => {
  const workspace = makeWorkspace();
  t.after(() => workspace.cleanup());
  const fixture = path.join(workspace.root, "no-service.json");
  fs.writeFileSync(fixture, JSON.stringify({ schema: "carrick.check/0", file: "src/routes/users.ts", items: [] }));
  const env = fakeEnv({ ...ON, CARRICK_FAKE_FIXTURE: fixture });
  const daemon = await standIn(t, workspace.root, env, [{ state: "error", lines: [], ms: 5 }]);
  const client = new LspClient({ env: { ...env, HOME: daemon.home } });
  t.after(() => client.stop());
  await client.initialize(workspace.root, "Visual Studio Code", { boundarySurface: true });
  client.open(workspace.file);
  save(client, workspace.file);
  await client.waitFor(() => client.notifications.some((n) => n.method === "carrick/breakOnSave"), "the notice");
  assert.deepEqual(client.notifications.filter((n) => n.method === "carrick/boundary"), []);
  const notice = client.notifications.find((n) => n.method === "carrick/breakOnSave")!.params as { line: string };
  assert.equal(notice.line, "Break check at the last save of user-service/src/routes/users.ts: not checked because it could not start.");
});

test("an open publishes a notice: the file's counts, no break, and no 'last save' in the sentence", async (t) => {
  const workspace = makeWorkspace();
  t.after(() => workspace.cleanup());
  const env = fakeEnv(ON);
  const daemon = await standIn(t, workspace.root, env, []);
  placeRoutes(workspace.root, daemon.home, 1, [{ reason: "no_values", label: "GET /late" }]);
  const client = new LspClient({ env: { ...env, HOME: daemon.home } });
  t.after(() => client.stop());
  await client.initialize(workspace.root, "Visual Studio Code", { boundarySurface: true });
  client.open(workspace.file);
  await client.waitFor(() => sentNotices(client).length >= 1, "the open's notice");
  const [notice] = sentNotices(client);
  assert.equal(notice!.line, "Break check for user-service/src/routes/users.ts: 1 of 2 routes will be checked on save. 1 route not checked: with no stored send position.");
  assert.deepEqual([notice!.breaks, notice!.checked, notice!.total], [0, 1, 2]);
  assert.deepEqual(daemon.requests.map((r) => r.kind), ["read"], "no save was made");
});

test("a file with calls and no routes gets no notice on open or on save", async (t) => {
  const workspace = makeWorkspace();
  t.after(() => workspace.cleanup());
  const env = fakeEnv(ON);
  const daemon = await standIn(t, workspace.root, env, [{ state: "ready", lines: [], ms: 5 }]);
  placeRoutes(workspace.root, daemon.home, 0);
  const client = new LspClient({ env: { ...env, HOME: daemon.home } });
  t.after(() => client.stop());
  await client.initialize(workspace.root, "Visual Studio Code", { boundarySurface: true });
  client.open(workspace.file);
  save(client, workspace.file);
  await client.waitFor(() => daemon.requests.length >= 2, "both asks");
  await client.settle(1_500);
  assert.deepEqual(sentNotices(client), []);
});

test("a notice that has nothing left to say is taken back for its file, not left standing", async (t) => {
  const workspace = makeWorkspace();
  t.after(() => workspace.cleanup());
  const env = fakeEnv(ON);
  const other = path.join(workspace.service, "src", "routes", "orders.ts");
  fs.writeFileSync(other, "export const orders = 1;\n");
  // The saved file has no route of its own: its first save breaks a route in another file, its second fixes it.
  const daemon = await standIn(t, workspace.root, env, [
    { state: "ready", lines: [routeLine(workspace.file, workspace.root)], ms: 90 },
    { state: "ready", lines: [], ms: 80 },
  ]);
  const client = new LspClient({ env: { ...env, HOME: daemon.home } });
  t.after(() => client.stop());
  await client.initialize(workspace.root, "Visual Studio Code", { boundarySurface: true });
  client.open(other);
  save(client, other);
  await client.waitFor(() => sentNotices(client).some((n) => n.breaks === 1), "the break's notice");
  const told = sentNotices(client).find((n) => n.breaks === 1)!;
  save(client, other);
  const cleared = (): unknown[] => client.notifications.filter((n) => n.method === "carrick/breakOnSave" && (n.params as { line?: unknown }).line === null).map((n) => n.params);
  await client.waitFor(() => cleared().length >= 1, "the notice taken back");
  assert.deepEqual(cleared(), [{ file: told.file, line: null }], "once, naming the file");
});

test("reopening a file keeps the count of the breaks its last save left in Problems", async (t) => {
  const workspace = makeWorkspace();
  t.after(() => workspace.cleanup());
  const env = fakeEnv(ON);
  const daemon = await standIn(t, workspace.root, env, [{ state: "ready", lines: [routeLine(workspace.file, workspace.root)], ms: 90 }]);
  placeRoutes(workspace.root, daemon.home, 1);
  const client = new LspClient({ env: { ...env, HOME: daemon.home } });
  t.after(() => client.stop());
  await client.initialize(workspace.root, "Visual Studio Code", { boundarySurface: true });
  client.open(workspace.file);
  save(client, workspace.file);
  await client.waitFor(() => sentNotices(client).some((n) => n.breaks === 1), "the save's notice");
  const before = sentNotices(client).length;
  client.open(workspace.file);
  await client.waitFor(() => sentNotices(client).length > before, "the reopen's notice");
  const reopened = sentNotices(client).at(-1)!;
  assert.equal(reopened.breaks, 1, "the break is still in Problems");
  assert.match(reopened.line, /^Break check for /);
});

test("with the boundary switched off the break notice still comes, on its own notification", async (t) => {
  const workspace = makeWorkspace();
  t.after(() => workspace.cleanup());
  const env = fakeEnv({ ...ON, CARRICK_FAKE_FIXTURE: fixtureWith(workspace.root) });
  const daemon = await standIn(t, workspace.root, env, [{ state: "ready", lines: [routeLine(workspace.file, workspace.root)], ms: 90 }]);
  const client = new LspClient({ env: { ...env, HOME: daemon.home } });
  t.after(() => client.stop());
  await client.initialize(workspace.root, "Visual Studio Code", { boundarySurface: true, boundary: false });
  client.open(workspace.file);
  save(client, workspace.file);
  await client.waitFor(() => client.notifications.some((n) => n.method === "carrick/breakOnSave" && (n.params as { breaks?: number }).breaks === 1), "the break notice");
  assert.deepEqual(client.notifications.filter((n) => n.method === "carrick/boundary"), [], "the boundary says nothing");
});

test("the count is read again a moment after a ready answer, and said again when the daemon's after-pass moved it", async (t) => {
  const workspace = makeWorkspace();
  t.after(() => workspace.cleanup());
  const env = fakeEnv(ON);
  const daemon = await standIn(t, workspace.root, env, [{ state: "ready", lines: [], ms: 5 }]);
  const placed = placedPath(workspace.root, "user-service", daemon.home);
  fs.mkdirSync(path.dirname(placed), { recursive: true });
  const write = (armed: number, unarmed: Array<{ reason: string; file: string }>): void =>
    fs.writeFileSync(placed, JSON.stringify({ service: "user-service", armed: Array.from({ length: armed }, () => ({ file: "src/routes/users.ts" })), unarmed }));
  write(2, []);
  const client = new LspClient({ env: { ...env, HOME: daemon.home } });
  t.after(() => client.stop());
  await client.initialize(workspace.root, "Visual Studio Code", { boundarySurface: true });
  client.open(workspace.file);
  save(client, workspace.file);
  const lines = (): string[] => client.notifications.flatMap((n) => ((n.params as { breakOnSave?: { line: string } }).breakOnSave ? [(n.params as { breakOnSave: { line: string } }).breakOnSave.line] : []));
  await client.waitFor(() => lines().length >= 2, "the save's notice");
  // The daemon's after-pass disarms the row the save crossed.
  write(1, [{ reason: "value_edited", file: "src/routes/users.ts" }]);
  await client.waitFor(() => lines().length >= 3, "the notice said again");
  assert.deepEqual(lines().slice(1), [
    "Break check at the last save of user-service/src/routes/users.ts: 2 of 2 routes checked.",
    "Break check at the last save of user-service/src/routes/users.ts: 1 of 2 routes checked. 1 route not checked: with a send position that cannot be checked as written.",
  ]);
});

test("an engine that could not start is said at every save; silence never reads as checked", async (t) => {
  const workspace = makeWorkspace();
  t.after(() => workspace.cleanup());
  const env = fakeEnv(ON);
  const daemon = await standIn(t, workspace.root, env, [{ state: "error", lines: [], ms: 30 }]);
  const client = new LspClient({ env: { ...env, HOME: daemon.home } });
  t.after(() => client.stop());
  await client.initialize(workspace.root, "Visual Studio Code", { boundarySurface: true });
  client.open(workspace.file);
  save(client, workspace.file);
  await client.waitFor(() => sentNotices(client).some((n) => n.line.includes("last save")), "the notice");
  const notice = sentNotices(client).find((n) => n.line.includes("last save"));
  assert.deepEqual(notice, { file: "user-service/src/routes/users.ts", state: "error", line: "Break check at the last save of user-service/src/routes/users.ts: not checked because it could not start.", breaks: 0 });
});

test("with the compiler check switched off by the environment, the save says so", async (t) => {
  const workspace = makeWorkspace();
  t.after(() => workspace.cleanup());
  const env = fakeEnv({ ...ON, CARRICK_COMPILER_LINES: "0" });
  const daemon = await standIn(t, workspace.root, env, []);
  const client = new LspClient({ env: { ...env, HOME: daemon.home } });
  t.after(() => client.stop());
  await client.initialize(workspace.root, "Visual Studio Code", { boundarySurface: true });
  client.open(workspace.file);
  save(client, workspace.file);
  await client.waitFor(() => sentNotices(client).some((n) => n.line.includes("last save")), "the save's notice");
  assert.deepEqual(daemon.requests, [], "no ask");
  const last = sentNotices(client).find((n) => n.line.includes("last save"));
  assert.deepEqual(last, { file: "user-service/src/routes/users.ts", state: "off", line: "Break check at the last save of user-service/src/routes/users.ts: not checked because the compiler engine is switched off.", breaks: 0 });
});

// G16: the engine judges a route's reply; a stored request-side finding on the same line is another fact and stays,
// and two different breaks on one line both show.
test("a break replaces only the response mismatch on its line; a request-side finding there stays; two breaks on a line both show", async (t) => {
  const workspace = makeWorkspace();
  t.after(() => workspace.cleanup());
  const fixture = fixtureWith(workspace.root, (items) => {
    items.push({ ...items[0]!, direction: "request", verdict: { state: "resolved", result: "type_mismatch", detail: "the request body no longer carries `id`" } });
  });
  const env = fakeEnv({ ...ON, CARRICK_FAKE_FIXTURE: fixture });
  // A second route declared on the same line (two registrations in one statement), with its own break.
  const second = { ...routeLine(workspace.file, workspace.root), label: "POST /api/users", row_key: "k2", message: "Property 'name' is missing in type '{ id: string; }' but required in type 'O1_1'.", places: [{ service: "billing-service", file: "src/lookup.ts", line: 7 }], named_files: [] };
  const daemon = await standIn(t, workspace.root, env, [{ state: "ready", lines: [routeLine(workspace.file, workspace.root), second], ms: 90 }]);
  const client = new LspClient({ env: { ...env, HOME: daemon.home } });
  t.after(() => client.stop());
  await client.initialize(workspace.root, "Visual Studio Code", { boundarySurface: true });
  client.open(workspace.file);
  save(client, workspace.file);
  await client.waitFor(() => lastRows(client, workspace.file).some((r) => r.code === "break"), "the engine's breaks");
  const online = lastRows(client, workspace.file).filter((r) => r.range.start.line === 41);
  assert.deepEqual(online.map((r) => r.code), ["break", "break", "type_mismatch"], "both breaks, then the request-side finding; the response one is replaced");
  assert.match(online[2]!.message, /request body/);
});

// carrick#5284: a request break (a route's body read against its callers) is not the route's reply break: the stored
// reply mismatch on the same line stays, and the request break is its own row.
test("a request break on a route's line hides no stored response mismatch of that route", async (t) => {
  const workspace = makeWorkspace();
  t.after(() => workspace.cleanup());
  const fixture = fixtureWith(workspace.root, () => undefined);
  const env = fakeEnv({ ...ON, CARRICK_FAKE_FIXTURE: fixture });
  const request: HeldLine = { ...routeLine(workspace.file, workspace.root), direction: "request", message: "Property 'name' is missing in type 'O1_0' but required in type '{ name: string; }'." };
  const daemon = await standIn(t, workspace.root, env, [{ state: "ready", lines: [request], ms: 90 }]);
  const client = new LspClient({ env: { ...env, HOME: daemon.home } });
  t.after(() => client.stop());
  await client.initialize(workspace.root, "Visual Studio Code", { boundarySurface: true });
  client.open(workspace.file);
  await client.waitFor(() => lastRows(client, workspace.file).some((r) => r.code === "type_mismatch" && r.range.start.line === 41), "the stored verdict on the route");
  save(client, workspace.file);
  await client.waitFor(() => lastRows(client, workspace.file).some((r) => r.code === "break"), "the engine's request break");
  const online = lastRows(client, workspace.file).filter((r) => r.range.start.line === 41);
  assert.deepEqual(online.map((r) => r.code), ["break", "type_mismatch"], "the request break, and the stored response mismatch it did not replace");
  assert.equal((online[0] as { data?: { direction?: string } }).data?.direction, "request");
});

// carrick#5246: a cause row is the same break shown where it was written. It is not a second mismatch in the
// notice's count, and it hides no stored finding on the line it sits on.
test("a cause row shows on its line, is not counted as a mismatch, and hides no stored response finding there", async (t) => {
  const workspace = makeWorkspace();
  t.after(() => workspace.cleanup());
  const fixture = fixtureWith(workspace.root, (items) => {
    items.push({ ...items[0]!, line: 10, direction: "response" });
  });
  const env = fakeEnv({ ...ON, CARRICK_FAKE_FIXTURE: fixture });
  const withCause: HeldLine = {
    ...routeLine(workspace.file, workspace.root),
    message: "Type '{ id: string; }' is not assignable to type 'O1_0'.\n  Types of property 'id' are incompatible.\n    Type 'string' is not assignable to type 'number'.",
    cause: { path: workspace.file, line: 10, start: 2, end: 4, field: "id", kind: "field" },
  };
  const daemon = await standIn(t, workspace.root, env, [{ state: "ready", lines: [withCause], ms: 90 }]);
  const client = new LspClient({ env: { ...env, HOME: daemon.home } });
  t.after(() => client.stop());
  await client.initialize(workspace.root, "Visual Studio Code", { boundarySurface: true });
  client.open(workspace.file);
  await client.waitFor(() => lastRows(client, workspace.file).some((r) => r.code === "type_mismatch" && r.range.start.line === 9), "the stored verdict on the cause's line");
  save(client, workspace.file);
  await client.waitFor(() => lastRows(client, workspace.file).filter((r) => r.code === "break").length === 2, "the route's break and its cause");
  const online = lastRows(client, workspace.file).filter((r) => r.range.start.line === 9);
  assert.deepEqual(online.map((r) => r.code), ["break", "type_mismatch"], "the cause row, and the stored response finding it did not replace");
  await client.waitFor(() => client.notifications.some((n) => n.method === "carrick/boundary" && (n.params as { breakOnSave?: unknown }).breakOnSave), "the save's notice");
  const notice = client.notifications.map((n) => n.params as { breakOnSave?: { line: string } }).find((p) => p.breakOnSave !== undefined);
  assert.match(notice!.breakOnSave!.line, /: 1 mismatch listed in Problems /, "one break, though two rows show");
});

test("a save that changes the switches mid-ask publishes nothing from that ask", async (t) => {
  const workspace = makeWorkspace();
  t.after(() => workspace.cleanup());
  const env = fakeEnv(ON);
  const daemon = await standIn(t, workspace.root, env, [{ state: "ready", lines: [routeLine(workspace.file, workspace.root)], ms: 90, delayMs: 600 }]);
  const client = new LspClient({ env: { ...env, HOME: daemon.home } });
  t.after(() => client.stop());
  await client.initialize(workspace.root, "Visual Studio Code", { boundarySurface: true });
  client.open(workspace.file);
  save(client, workspace.file);
  await client.waitFor(() => daemon.requests.some((r) => r.kind === "edit"), "the ask in flight");
  client.configure({ breakOnSave: false });
  await client.settle(1500);
  assert.equal(client.publishes.some((p) => p.diagnostics.some((d) => (d as Row).code === "break")), false, "no break row");
  const lines = client.notifications.map((n) => n.params as { line?: string | null; breakOnSave?: unknown });
  assert.equal(lines.some((p) => p.breakOnSave !== undefined), false, "no notice from the ask");
  assert.ok(client.notifications.some((n) => n.method === "carrick/breakOnSave" && (n.params as { line: unknown }).line === null), "the last-save line is cleared");
});

test("carrick.diagnostics off drops the engine's rows and shows none from later saves; the notice still comes", async (t) => {
  const workspace = makeWorkspace();
  t.after(() => workspace.cleanup());
  const env = fakeEnv(ON);
  const line = routeLine(workspace.file, workspace.root);
  const daemon = await standIn(t, workspace.root, env, [
    { state: "ready", lines: [line], ms: 90 },
    { state: "ready", lines: [line], ms: 90 },
  ]);
  placeRoutes(workspace.root, daemon.home, 1);
  const client = new LspClient({ env: { ...env, HOME: daemon.home } });
  t.after(() => client.stop());
  await client.initialize(workspace.root, "Visual Studio Code", { boundarySurface: true });
  client.open(workspace.file);
  save(client, workspace.file);
  await client.waitFor(() => lastRows(client, workspace.file).some((r) => r.code === "break"), "the engine's break");
  client.configure({ diagnostics: false });
  await client.waitFor(() => !lastRows(client, workspace.file).some((r) => r.code === "break"), "the break dropped");
  const before = client.notifications.length;
  save(client, workspace.file);
  await client.waitFor(() => client.notifications.slice(before).some((n) => (n.params as { breakOnSave?: unknown }).breakOnSave), "the save's notice");
  await client.settle(300);
  assert.equal(lastRows(client, workspace.file).some((r) => r.code === "break"), false);
});

test("an answer that checked nothing clears the engine's rows and says why in the status bar's notice", async (t) => {
  const workspace = makeWorkspace();
  t.after(() => workspace.cleanup());
  const env = fakeEnv(ON);
  const daemon = await standIn(t, workspace.root, env, [
    { state: "ready", lines: [routeLine(workspace.file, workspace.root)], ms: 90 },
    { state: "capped", lines: [], ms: 2, not_checked: [{ service: "user-service", state: "capped", budget_mb: 4096, holders: 3 }] },
  ]);
  const client = new LspClient({ env: { ...env, HOME: daemon.home } });
  t.after(() => client.stop());
  await client.initialize(workspace.root, "Visual Studio Code", { boundarySurface: true });
  client.open(workspace.file);
  save(client, workspace.file);
  await client.waitFor(() => lastRows(client, workspace.file).some((r) => r.code === "break"), "the engine's break");
  save(client, workspace.file);
  await client.waitFor(() => client.notifications.filter((n) => (n.params as { breakOnSave?: unknown }).breakOnSave).length >= 2, "the second notice");
  const last = client.notifications.filter((n) => (n.params as { breakOnSave?: unknown }).breakOnSave).pop()!.params as { breakOnSave: { line: string; state: string } };
  assert.equal(last.breakOnSave.state, "capped");
  assert.equal(last.breakOnSave.line, "Break check at the last save of user-service/src/routes/users.ts: not checked because the memory budget of 4096 MB is held by 3 other engines.");
  // G15: a row does not outlive the answer that held it; the notice says why nothing is shown.
  await client.waitFor(() => !lastRows(client, workspace.file).some((r) => r.code === "break"), "the rows cleared");
});

test("carrick.breakOnSave off asks the engine nothing, and turning it off mid-session takes its rows away", async (t) => {
  const workspace = makeWorkspace();
  t.after(() => workspace.cleanup());
  const env = fakeEnv(ON);
  const off = await standIn(t, workspace.root, env, []);
  const quiet = new LspClient({ env: { ...env, HOME: off.home } });
  t.after(() => quiet.stop());
  await quiet.initialize(workspace.root, "Visual Studio Code", { boundarySurface: true, breakOnSave: false });
  quiet.open(workspace.file);
  save(quiet, workspace.file);
  await quiet.waitFor(() => lastRows(quiet, workspace.file).length > 0, "the check's rows");
  await quiet.settle(500);
  assert.deepEqual(off.requests, [], "no ask");

  const on = await standIn(t, workspace.root, env, [{ state: "ready", lines: [routeLine(workspace.file, workspace.root)], ms: 90 }]);
  const client = new LspClient({ env: { ...env, HOME: on.home } });
  t.after(() => client.stop());
  await client.initialize(workspace.root, "Visual Studio Code", { boundarySurface: true });
  client.open(workspace.file);
  save(client, workspace.file);
  await client.waitFor(() => lastRows(client, workspace.file).some((r) => r.code === "break"), "the engine's break");
  client.configure({ breakOnSave: false });
  await client.waitFor(() => !lastRows(client, workspace.file).some((r) => r.code === "break"), "the break gone");
});

test("with the hooks installed the server asks the engine nothing: the hook speaks", async (t) => {
  const workspace = makeWorkspace();
  t.after(() => workspace.cleanup());
  const env = fakeEnv(ON);
  const daemon = await standIn(t, workspace.root, env, []);
  const client = new LspClient({ args: ["--hooks-installed"], env: { ...env, HOME: daemon.home } });
  t.after(() => client.stop());
  await client.initialize(workspace.root);
  client.open(workspace.file);
  save(client, workspace.file);
  await client.settle(700);
  assert.deepEqual(daemon.requests, []);
});

// carrick#5292: the route moved one line since the index; the stored verdict (at the index's line) still gives way to the engine's row.
test("an engine row on a moved route replaces the stored verdict at the index's line: one row, not two", async (t) => {
  const workspace = makeWorkspace();
  t.after(() => workspace.cleanup());
  const env = fakeEnv({ ...ON, CARRICK_FAKE_FIXTURE: fixtureWith(workspace.root) });
  const moved = { ...routeLine(workspace.file, workspace.root), row_line: 43, row_index_line: 42 };
  const daemon = await standIn(t, workspace.root, env, [{ state: "ready", lines: [moved], ms: 90 }]);
  const client = new LspClient({ env: { ...env, HOME: daemon.home } });
  t.after(() => client.stop());
  await client.initialize(workspace.root, "Visual Studio Code", { boundarySurface: true });
  client.open(workspace.file);
  await client.waitFor(() => lastRows(client, workspace.file).length > 0, "the check's rows");
  const stored = lastRows(client, workspace.file);
  assert.ok(stored.some((r) => r.code === "type_mismatch" && r.range.start.line === 41), "the stored verdict is at the index's line");
  save(client, workspace.file);
  await client.waitFor(() => lastRows(client, workspace.file).some((r) => r.code === "break"), "the engine's break");
  const rows = lastRows(client, workspace.file);
  assert.equal(rows.filter((r) => r.code === "break")[0]!.range.start.line, 42, "the engine's row is on the moved line");
  assert.equal(rows.filter((r) => r.code === "type_mismatch" && r.range.start.line === 41).length, 0, "the stored row gave way");
  assert.equal(rows.length, stored.length, "one row replaced one row");
});
