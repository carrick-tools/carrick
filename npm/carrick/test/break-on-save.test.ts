// The editor's break line (carrick#878, T-G G5, G7): an engine line becomes one
// Error on the route naming the consumer, and the status bar's sentence counts
// the saved file's rows from the daemon's placed file. Every name is invented.

import test from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { pathToFileURL } from "node:url";
import { BREAK_CODE, breakDiagnostics, breakNotice, placeTarget } from "../src/break-on-save.ts";
import { MAX_PER_FILE, SEVERITY } from "../src/diagnostics.ts";
import type { HeldLine } from "../src/held/daemon.ts";
import { placedPath } from "../src/held/paths.ts";

function tree(t: { after: (fn: () => void) => void }): { root: string; home: string } {
  const dir = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), "break-save-")));
  t.after(() => fs.rmSync(dir, { recursive: true, force: true }));
  const root = path.join(dir, "ws");
  for (const rel of ["orders/src/routes.ts", "web/src/api.ts"]) {
    fs.mkdirSync(path.dirname(path.join(root, rel)), { recursive: true });
    fs.writeFileSync(path.join(root, rel), Array.from({ length: 30 }, (_, i) => `  line ${i + 1};`).join("\n"));
  }
  return { root, home: path.join(dir, "home") };
}

const line = (root: string, over: Partial<HeldLine> = {}): HeldLine => ({
  row_key: "k",
  group: 0,
  label: "GET /orders/:id",
  consumer: "web",
  file: "src/routes.ts",
  line: 14,
  message: "Type '{ total: string; }' is not assignable to type 'O1_0'.",
  row_file: "src/routes.ts",
  row_line: 12,
  row_path: path.join(root, "orders/src/routes.ts"),
  places: [{ service: "web", file: "src/api.ts", line: 7 }],
  expected: "{ total: number }",
  main_commit: null,
  named_files: [path.join(root, "web/src/api.ts")],
  ...over,
});

test("a break is one Error on the route's line, naming the consumer, with the consumer as a location", (t) => {
  const { root } = tree(t);
  const byFile = breakDiagnostics([line(root)], { root });
  const rows = byFile.get(path.join(root, "orders/src/routes.ts"));
  assert.equal(rows?.length, 1);
  const [row] = rows!;
  assert.equal(row!.severity, SEVERITY.error);
  assert.equal(row!.code, BREAK_CODE);
  assert.equal(row!.source, "carrick");
  assert.equal(row!.range.start.line, 11, "row_line 12, zero-based");
  assert.match(row!.message, /GET \/orders\/:id/);
  assert.match(row!.message, /consumer in web/);
  assert.match(row!.message, /the caller expects '\{ total: number \}'/);
  // A diagnostic is the state of the file, never a claim about what the save did (carrick#4720).
  assert.doesNotMatch(row!.message, /this edit|this save|caused|broke|now breaks/i);
  assert.deepEqual(row!.relatedInformation?.map((r) => [r.location.uri, r.location.range.start.line, r.message]), [
    [pathToFileURL(path.join(root, "web/src/api.ts")).toString(), 6, "consumer in web"],
  ]);
});

test("a consumer-side line lands on its call line and names the producer", (t) => {
  const { root } = tree(t);
  const consumer = line(root, {
    label: "EMIT order.paid",
    side: "consumer",
    protocol: "socket",
    call_line: 20,
    row_path: path.join(root, "web/src/api.ts"),
    places: [{ service: "orders", file: "src/routes.ts", line: 3 }],
    named_files: [path.join(root, "orders/src/routes.ts")],
  });
  const [row] = breakDiagnostics([consumer], { root }).get(path.join(root, "web/src/api.ts")) ?? [];
  assert.equal(row?.range.start.line, 19);
  assert.equal(row?.relatedInformation?.[0]?.message, "producer in orders");
});

test("a line whose message still shows the check's machinery is not shown, and a file shows at most the cap", (t) => {
  const { root } = tree(t);
  assert.equal(breakDiagnostics([line(root, { message: "__carrick_Wire failed" })], { root }).size, 0);
  const many = Array.from({ length: MAX_PER_FILE + 3 }, (_, i) => line(root, { label: `GET /r${i}`, row_line: i + 1 }));
  assert.equal(breakDiagnostics(many, { root }).get(path.join(root, "orders/src/routes.ts"))?.length, MAX_PER_FILE);
});

test("a related location is published in the client's spelling of the workspace", (t) => {
  const { root } = tree(t);
  const link = path.join(path.dirname(root), "link");
  fs.symlinkSync(root, link);
  const real = fs.realpathSync(root);
  const byFile = breakDiagnostics([line(real, { row_path: path.join(real, "orders/src/routes.ts"), named_files: [path.join(real, "web/src/api.ts")] })], { root: link });
  assert.deepEqual([...byFile.keys()], [path.join(link, "orders/src/routes.ts")]);
  assert.equal(byFile.get(path.join(link, "orders/src/routes.ts"))?.[0]?.relatedInformation?.[0]?.location.uri, pathToFileURL(path.join(link, "web/src/api.ts")).toString());
});

function writePlaced(root: string, home: string, armed: number, unarmed: Array<{ reason: string; file: string }>): void {
  const file = placedPath(root, "orders", home);
  fs.mkdirSync(path.dirname(file), { recursive: true });
  fs.writeFileSync(file, JSON.stringify({ service: "orders", armed: Array.from({ length: armed }, () => ({ file: "src/routes.ts" })), unarmed }));
}

test("a ready answer counts the saved file's rows and names the first reason for the rest, in the doctor's words", (t) => {
  const { root, home } = tree(t);
  writePlaced(root, home, 2, [
    { reason: "no_values", file: "src/routes.ts" },
    { reason: "top_type", file: "src/routes.ts" },
    { reason: "top_type", file: "src/other.ts" },
  ]);
  const notice = breakNotice(root, path.join(root, "orders/src/routes.ts"), "orders", { state: "ready" }, home);
  assert.equal(notice.line, "Break check at the last save of orders/src/routes.ts: 2 of 4 routes checked. 2 routes not checked, the first with no stored send position.");
  assert.equal(notice.state, "ready");
  assert.doesNotMatch(notice.line, /\brows?\b/, "no 'rows' reaches a person");
});

test("one route not checked takes a colon, and a mismatch this save stated leads the line", (t) => {
  const { root, home } = tree(t);
  writePlaced(root, home, 1, [{ reason: "twin_passes", file: "src/routes.ts" }]);
  const file = path.join(root, "orders/src/routes.ts");
  assert.equal(breakNotice(root, file, "orders", { state: "ready" }, home).line, "Break check at the last save of orders/src/routes.ts: 1 of 2 routes checked. 1 route not checked: that would not fail the check on a deliberately wrong value.");
  // The I07 shape: the saved file holds no route, the mismatch sits on a route in another file.
  const other = path.join(root, "web/src/api.ts");
  assert.equal(breakNotice(root, other, "orders", { state: "ready" }, home, 1).line, "Break check at the last save of web/src/api.ts: 1 mismatch listed in Problems (possibly in another file); no route in this file has a reply type the compiler engine can check.");
  assert.equal(breakNotice(root, file, "orders", { state: "ready" }, home, 2).line, "Break check at the last save of orders/src/routes.ts: 2 mismatches listed in Problems (possibly in another file); 1 of 2 routes checked. 1 route not checked: that would not fail the check on a deliberately wrong value.");
});

test("a file with no row the engine holds says so", (t) => {
  const { root, home } = tree(t);
  writePlaced(root, home, 1, []);
  const notice = breakNotice(root, path.join(root, "web/src/api.ts"), "orders", { state: "ready" }, home);
  assert.equal(notice.line, "Break check at the last save of web/src/api.ts: no route in this file has a reply type the compiler engine can check.");
});

test("an answer that checked nothing says why, from the hook's own reasons", (t) => {
  const { root, home } = tree(t);
  const file = path.join(root, "orders/src/routes.ts");
  assert.equal(breakNotice(root, file, "orders", { state: "cold", not_checked: [{ service: "orders", state: "cold", took_s: 14 }] }, home).line, "Break check at the last save of orders/src/routes.ts: not checked because it is starting, which took about 14 s last time.");
  assert.equal(breakNotice(root, file, "orders", { state: "late" }, home).line, "Break check at the last save of orders/src/routes.ts: not checked because the compiler engine timed out.");
  assert.equal(breakNotice(root, file, "orders", { state: "other_build" }, home).line, "Break check at the last save of orders/src/routes.ts: not checked because the compiler engine is from a different Carrick version.");
  assert.equal(breakNotice(root, file, "orders", { state: "unavailable" }, home).line, "Break check at the last save of orders/src/routes.ts: not checked because the compiler engine is not running.");
  // G18: the compiler check switched off by the environment has its own sentence.
  assert.equal(breakNotice(root, file, "orders", { state: "off" }, home).line, "Break check at the last save of orders/src/routes.ts: not checked because the compiler engine is switched off.");
});

// G17: a place whose relative path ends two named files (two repos with the same path) gets no location, never a guess.
test("a related location is given only when exactly one named file is the place's", (t) => {
  const { root } = tree(t);
  const two = { named_files: [path.join(root, "web/src/api.ts"), path.join(root, "admin/src/api.ts")] };
  assert.equal(placeTarget(two, "src/api.ts"), null);
  assert.equal(placeTarget({ named_files: [path.join(root, "web/src/api.ts")] }, "src/api.ts"), path.join(root, "web/src/api.ts"));
  const [row] = breakDiagnostics([line(root, { named_files: two.named_files })], { root }).get(path.join(root, "orders/src/routes.ts")) ?? [];
  assert.equal(row?.relatedInformation, undefined, "no location rather than the wrong service's file");
});
