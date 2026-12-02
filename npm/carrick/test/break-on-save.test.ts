// The editor's break line (carrick#878, T-G G5, G7): an engine line becomes one
// Error on the route naming the consumer, and the status bar's sentence counts
// the saved file's rows from the daemon's placed file. Every name is invented.

import test from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { pathToFileURL } from "node:url";
import { BREAK_CODE, breakDiagnostics, breakNotice, CAUSE_WORDS, placeTarget } from "../src/break-on-save.ts";
import { MAX_PER_FILE, SEVERITY, type Diagnostic } from "../src/diagnostics.ts";
import { heldDetail } from "../src/held/early.ts";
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

// carrick#5284 C8b: a route's request line and its response line are two items on the route's line; each line attaches to
// the item of its own direction, so each break names only its own callers.
test("a request line and a response line of one route attach to their own items", (t) => {
  const { root } = tree(t);
  fs.writeFileSync(path.join(root, "web/src/form.ts"), "export const form = 1;\n");
  const request = line(root, {
    direction: "request",
    message: "Property 'm' is missing in type 'O2_0' but required in type '{ m: string; }'.",
    expected: "{ a: string; }",
    places: [{ service: "form", file: "src/form.ts", line: 3 }],
    named_files: [path.join(root, "web/src/form.ts")],
  });
  const rows = breakDiagnostics([line(root), request], { root }).get(path.join(root, "orders/src/routes.ts")) ?? [];
  assert.equal(rows.length, 2, "one diagnostic per direction");
  const byText = (re: RegExp): Diagnostic => rows.find((r) => re.test(r.message))!;
  const bodyRow = byText(/'m' is missing\. The caller sends/);
  const replyRow = byText(/the caller expects '\{ total: number \}'/);
  assert.deepEqual(bodyRow.relatedInformation?.map((r) => r.message), ["consumer in form"], "the request item names only its own callers");
  assert.deepEqual(replyRow.relatedInformation?.map((r) => r.message), ["consumer in web"], "the response item names only its own callers");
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
  const notice = breakNotice(root, path.join(root, "orders/src/routes.ts"), "orders", { state: "ready" }, home)!;
  assert.equal(notice.line, "Break check at the last save of orders/src/routes.ts: 2 of 4 routes checked. 2 routes not checked, the first with no stored send position.");
  assert.equal(notice.state, "ready");
  assert.doesNotMatch(notice.line, /\brows?\b/, "no 'rows' reaches a person");
});

test("one route not checked takes a colon, and a mismatch this save stated leads the line", (t) => {
  const { root, home } = tree(t);
  writePlaced(root, home, 1, [{ reason: "twin_passes", file: "src/routes.ts" }]);
  const file = path.join(root, "orders/src/routes.ts");
  assert.equal(breakNotice(root, file, "orders", { state: "ready" }, home)!.line, "Break check at the last save of orders/src/routes.ts: 1 of 2 routes checked. 1 route not checked: that would not fail the check on a deliberately wrong value.");
  // The I07 shape: the saved file holds no route, the mismatch sits on a route in another file.
  const other = path.join(root, "web/src/api.ts");
  assert.equal(breakNotice(root, other, "orders", { state: "ready" }, home, 1)!.line, "Break check at the last save of web/src/api.ts: 1 mismatch listed in Problems (possibly in another file).");
  assert.equal(breakNotice(root, file, "orders", { state: "ready" }, home, 2)!.line, "Break check at the last save of orders/src/routes.ts: 2 mismatches listed in Problems (possibly in another file); 1 of 2 routes checked. 1 route not checked: that would not fail the check on a deliberately wrong value.");
});

test("a file with no route the engine holds gets no notice (carrick#5247, a consumer-side check is carrick#4525); a break elsewhere still does", (t) => {
  const { root, home } = tree(t);
  writePlaced(root, home, 1, []);
  const other = path.join(root, "web/src/api.ts");
  assert.equal(breakNotice(root, other, "orders", { state: "ready" }, home), null);
  assert.equal(breakNotice(root, other, "orders", { state: "ready" }, home, 0, "read"), null);
  const told = breakNotice(root, other, "orders", { state: "ready" }, home, 1)!;
  assert.equal(told.line, "Break check at the last save of web/src/api.ts: 1 mismatch listed in Problems (possibly in another file).");
  assert.equal(told.breaks, 1);
});

// carrick#5284: a route's request entry is the same route as its reply; the route list keeps both entries.
test("the notice counts a route once, though it has a reply entry and a request entry; the route list keeps both", (t) => {
  const { root, home } = tree(t);
  const file = path.join(root, "orders/src/routes.ts");
  const placed = placedPath(root, "orders", home);
  fs.mkdirSync(path.dirname(placed), { recursive: true });
  const request = { direction: "request" };
  fs.writeFileSync(placed, JSON.stringify({
    service: "orders",
    // POST /a: reply and request both armed. POST /b: reply unarmed, request armed. POST /c: request only, two caller groups, one armed.
    // POST /d: reply armed, request unarmed. POST /e: request only, unarmed.
    armed: [
      { file: "src/routes.ts", label: "POST /a" }, { file: "src/routes.ts", label: "POST /a", ...request },
      { file: "src/routes.ts", label: "POST /b", ...request },
      { file: "src/routes.ts", label: "POST /c", group: 0, ...request },
      { file: "src/routes.ts", label: "POST /d" },
    ],
    unarmed: [
      { file: "src/routes.ts", label: "POST /b", reason: "top_type" },
      { file: "src/routes.ts", label: "POST /c", group: 1, reason: "unwidened_unread", ...request },
      { file: "src/routes.ts", label: "POST /d", reason: "value_not_an_expression", ...request },
      { file: "src/routes.ts", label: "POST /e", reason: "request_rules_missing", ...request },
    ],
  }));
  const notice = breakNotice(root, file, "orders", { state: "ready" }, home)!;
  assert.deepEqual([notice.checked, notice.total], [4, 5], "five routes, four of them checked");
  assert.equal(notice.line, "Break check at the last save of orders/src/routes.ts: 4 of 5 routes checked. 1 route not checked: with no request rules from the compiler engine, usually an older version.");
  assert.deepEqual(notice.routes?.map((r) => `${r.label}:${r.checked}`), [
    "POST /a:true", "POST /a (request body):true", "POST /b (request body):true", "POST /c (request body):true", "POST /d:true",
    "POST /b:false", "POST /c (request body):false", "POST /d (request body):false", "POST /e (request body):false",
  ]);
});

test("the notice carries the numbers: a break, partly checked, fully checked", (t) => {
  const { root, home } = tree(t);
  const file = path.join(root, "orders/src/routes.ts");
  const placed = placedPath(root, "orders", home);
  fs.mkdirSync(path.dirname(placed), { recursive: true });
  fs.writeFileSync(placed, JSON.stringify({
    service: "orders",
    armed: [{ file: "src/routes.ts", label: "GET /a" }],
    unarmed: [{ file: "src/routes.ts", label: "GET /b", reason: "no_values" }, { file: "src/other.ts", label: "GET /c", reason: "no_values" }],
  }));
  const partly = breakNotice(root, file, "orders", { state: "ready" }, home)!;
  assert.deepEqual([partly.breaks, partly.checked, partly.total], [0, 1, 2]);
  assert.deepEqual(partly.routes, [{ label: "GET /a", checked: true }, { label: "GET /b", checked: false, why: "with no stored send position" }]);
  const broken = breakNotice(root, file, "orders", { state: "ready" }, home, 3)!;
  assert.deepEqual([broken.breaks, broken.checked, broken.total], [3, 1, 2]);
  fs.writeFileSync(placed, JSON.stringify({ service: "orders", armed: [{ file: "src/routes.ts", label: "GET /a" }], unarmed: [] }));
  const full = breakNotice(root, file, "orders", { state: "ready" }, home)!;
  assert.deepEqual([full.breaks, full.checked, full.total], [0, 1, 1]);
  // A state that checked nothing carries the break count and no route numbers.
  const cold = breakNotice(root, file, "orders", { state: "cold" }, home)!;
  assert.deepEqual([cold.breaks, cold.checked, cold.total, cold.routes], [0, undefined, undefined, undefined]);
});

test("a notice lists at most 50 routes", (t) => {
  const { root, home } = tree(t);
  const placed = placedPath(root, "orders", home);
  fs.mkdirSync(path.dirname(placed), { recursive: true });
  fs.writeFileSync(placed, JSON.stringify({ service: "orders", armed: Array.from({ length: 60 }, (_, i) => ({ file: "src/routes.ts", label: `GET /r${i}` })), unarmed: [] }));
  const notice = breakNotice(root, path.join(root, "orders/src/routes.ts"), "orders", { state: "ready" }, home)!;
  assert.equal(notice.routes?.length, 50);
  assert.equal(notice.total, 60);
});

test("an open's sentence names the file without the 'at the last save of' clause", (t) => {
  const { root, home } = tree(t);
  writePlaced(root, home, 2, []);
  const opened = breakNotice(root, path.join(root, "orders/src/routes.ts"), "orders", { state: "ready" }, home, 0, "read")!;
  assert.equal(opened.line, "Break check for orders/src/routes.ts: 2 of 2 routes will be checked on save.");
  assert.doesNotMatch(opened.line, /last save/);
});

test("an answer that checked nothing says why, from the hook's own reasons", (t) => {
  const { root, home } = tree(t);
  const file = path.join(root, "orders/src/routes.ts");
  assert.equal(breakNotice(root, file, "orders", { state: "cold", not_checked: [{ service: "orders", state: "cold", took_s: 14 }] }, home)!.line, "Break check at the last save of orders/src/routes.ts: not checked because it is starting, which took about 14 s last time.");
  assert.equal(breakNotice(root, file, "orders", { state: "late" }, home)!.line, "Break check at the last save of orders/src/routes.ts: not checked because the compiler engine timed out.");
  assert.equal(breakNotice(root, file, "orders", { state: "other_build" }, home)!.line, "Break check at the last save of orders/src/routes.ts: not checked because the compiler engine is from a different Carrick version.");
  assert.equal(breakNotice(root, file, "orders", { state: "unavailable" }, home)!.line, "Break check at the last save of orders/src/routes.ts: not checked because the compiler engine is not running.");
  // G18: the compiler check switched off by the environment has its own sentence.
  assert.equal(breakNotice(root, file, "orders", { state: "off" }, home)!.line, "Break check at the last save of orders/src/routes.ts: not checked because the compiler engine is switched off.");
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

// carrick#5246: the line that caused the break.
const CHANGED = "Type '{ total: string; }' is not assignable to type 'O1_0'.\n  Types of property 'total' are incompatible.\n    Type 'string' is not assignable to type 'number'.";
const cause = (root: string, over: Partial<NonNullable<HeldLine["cause"]>> = {}): NonNullable<HeldLine["cause"]> => ({
  path: path.join(root, "orders/src/routes.ts"),
  line: 5,
  start: 2,
  end: 7,
  field: "total",
  kind: "field",
  ...over,
});
const ROUTES = (root: string): string => path.join(root, "orders/src/routes.ts");

test("a cause is its own Error under the field, after the route's row, linked both ways, and carries data.cause", (t) => {
  const { root } = tree(t);
  const rows = breakDiagnostics([line(root, { message: CHANGED, cause: cause(root) })], { root }).get(ROUTES(root))!;
  assert.equal(rows.length, 2);
  const [route, at] = rows as [Diagnostic, Diagnostic];
  assert.equal(route.range.start.line, 11, "the route's row first");
  assert.equal(at.severity, SEVERITY.error);
  assert.equal(at.code, BREAK_CODE);
  assert.deepEqual(at.data, { cause: true });
  assert.deepEqual([at.range.start, at.range.end], [{ line: 4, character: 2 }, { line: 4, character: 7 }], "exact columns under the field");
  assert.equal(at.message, CAUSE_WORDS.message({ kind: "field", route: "GET /orders/:id", field: "total", detail: heldDetail({ message: CHANGED, symbol: null })! }));
  assert.deepEqual(at.relatedInformation?.map((r) => [r.message, r.location.range.start.line]), [
    [CAUSE_WORDS.routeLink, 11],
    ["consumer in web", 6],
  ]);
  assert.deepEqual(route.relatedInformation?.map((r) => [r.message, r.location.range.start.line]), [
    ["consumer in web", 6],
    [CAUSE_WORDS.causeLink("total"), 4],
  ]);
  assert.equal(route.data?.cause, undefined, "the route's row is not a cause");
});

test("a variable cause names the field it is sent as, and an object cause underlines its line", (t) => {
  const { root } = tree(t);
  const variable = breakDiagnostics([line(root, { message: CHANGED, cause: cause(root, { kind: "variable" }) })], { root }).get(ROUTES(root))![1]!;
  assert.match(variable.message, /replies with this value as 'total'\./);
  const lineText = (file: string, n: number): string | null => fs.readFileSync(file, "utf8").split("\n")[n - 1] ?? null;
  const object = breakDiagnostics([line(root, { message: CHANGED, cause: cause(root, { kind: "object", start: 4, end: 5 }) })], { root, lineText }).get(ROUTES(root))![1]!;
  assert.match(object.message, /replies with this object\./);
  assert.deepEqual([object.range.start.character, object.range.end.character], [2, 9], "the line's text, not the object's columns");
  const route = breakDiagnostics([line(root, { message: CHANGED, cause: cause(root, { kind: "object", start: 4, end: 5 }) })], { root, lineText }).get(ROUTES(root))![0]!;
  assert.equal(route.relatedInformation?.at(-1)?.message, "the object missing 'total'", "the link to an object says the field is missing there, not set");
});

test("a cause in another file is a row of that file", (t) => {
  const { root } = tree(t);
  const byFile = breakDiagnostics([line(root, { message: CHANGED, cause: cause(root, { path: path.join(root, "web/src/api.ts") }) })], { root });
  assert.equal(byFile.get(ROUTES(root))?.length, 1, "the route's file keeps only the route's row");
  assert.equal(byFile.get(path.join(root, "web/src/api.ts"))?.length, 1);
  assert.deepEqual(byFile.get(path.join(root, "web/src/api.ts"))![0]!.data, { cause: true });
});

test("a cause on the route's own line gets no row of its own and no link", (t) => {
  const { root } = tree(t);
  const rows = breakDiagnostics([line(root, { message: CHANGED, cause: cause(root, { line: 12 }) })], { root }).get(ROUTES(root))!;
  assert.equal(rows.length, 1);
  assert.deepEqual(rows[0]!.relatedInformation?.map((r) => r.message), ["consumer in web"]);
});

test("routes that share one cause line share one row, naming the first route and counting the rest", (t) => {
  const { root } = tree(t);
  const second = line(root, { label: "GET /orders", row_line: 20, message: CHANGED, cause: cause(root) });
  const third = line(root, { label: "GET /orders/all", row_line: 25, message: CHANGED, cause: cause(root) });
  const rows = breakDiagnostics([line(root, { message: CHANGED, cause: cause(root) }), second, third], { root }).get(ROUTES(root))!;
  const causes = rows.filter((r) => r.data?.cause === true);
  assert.equal(rows.length, 4, "three routes and one cause");
  assert.equal(causes.length, 1);
  assert.match(causes[0]!.message, /^GET \/orders\/:id /);
  assert.ok(causes[0]!.message.endsWith(CAUSE_WORDS.more(2)), "the count of the others");
  assert.equal(rows.filter((r) => r.data?.cause !== true).every((r) => r.relatedInformation?.some((x) => x.message === CAUSE_WORDS.causeLink("total"))), true, "each route links to it");
});

test("the cap keeps route rows first: causes take only what is left", (t) => {
  const { root } = tree(t);
  const many = Array.from({ length: MAX_PER_FILE }, (_, i) => line(root, { label: `GET /r${i}`, row_line: i + 1, message: CHANGED, cause: cause(root, { line: 30, start: i }) }));
  const rows = breakDiagnostics(many, { root }).get(ROUTES(root))!;
  assert.equal(rows.length, MAX_PER_FILE);
  assert.equal(rows.some((r) => r.data?.cause === true), false);
});

test("a line with no cause, or one whose detail shows the machinery, gives the route's row alone", (t) => {
  const { root } = tree(t);
  assert.equal(breakDiagnostics([line(root, { message: CHANGED })], { root }).get(ROUTES(root))?.length, 1);
  assert.equal(breakDiagnostics([line(root, { message: "__carrick_Wire failed", cause: cause(root) })], { root }).size, 0);
});

test("a consumer-side line never gets a cause row", (t) => {
  const { root } = tree(t);
  const consumer = line(root, { label: "EMIT order.paid", side: "consumer", protocol: "socket", call_line: 20, message: CHANGED, row_path: path.join(root, "web/src/api.ts"), cause: cause(root) });
  assert.equal(breakDiagnostics([consumer], { root }).get(path.join(root, "web/src/api.ts"))?.length, 1);
  assert.equal(breakDiagnostics([consumer], { root }).has(ROUTES(root)), false);
});

test("carrick#5262 (f): a file whose routes wait on a git fetch says so, and a text that could not be read says that", (t) => {
  const { root, home } = tree(t);
  const file = path.join(root, "orders/src/routes.ts");
  writePlaced(root, home, 1, [{ reason: "index_commit_not_fetched", file: "src/routes.ts" }]);
  assert.equal(breakNotice(root, file, "orders", { state: "ready" }, home)!.line, "Break check at the last save of orders/src/routes.ts: 1 of 2 routes checked. 1 route not checked: waiting for you to run git fetch, as this clone lacks the commit the index was built from.");
  writePlaced(root, home, 1, [{ reason: "index_text_unavailable", file: "src/routes.ts" }]);
  assert.equal(breakNotice(root, file, "orders", { state: "ready" }, home)!.line, "Break check at the last save of orders/src/routes.ts: 1 of 2 routes checked. 1 route not checked: whose file could not be read at the commit the index was built from.");
});

test("carrick#4721: a narrowed armed route counts as checked, and its entry in the route list says what is left out, in the doctor's words", (t) => {
  const { root, home } = tree(t);
  const file = placedPath(root, "orders", home);
  fs.mkdirSync(path.dirname(file), { recursive: true });
  fs.writeFileSync(file, JSON.stringify({ service: "orders", armed: [{ file: "src/routes.ts", label: "GET /a", narrowed: ["id", "name"] }, { file: "src/routes.ts", label: "GET /b" }], unarmed: [] }));
  const notice = breakNotice(root, path.join(root, "orders/src/routes.ts"), "orders", { state: "ready" }, home)!;
  assert.equal(notice.checked, 2);
  assert.deepEqual(notice.routes, [
    { label: "GET /a", checked: true, why: "without id, name, which already differ from the caller's type" },
    { label: "GET /b", checked: true },
  ]);
  assert.match(notice.line, /2 of 2 routes checked\./);
});

test("carrick#4721: a route with one property left out reads 'which already differs'", (t) => {
  const { root, home } = tree(t);
  const file = placedPath(root, "orders", home);
  fs.mkdirSync(path.dirname(file), { recursive: true });
  fs.writeFileSync(file, JSON.stringify({ service: "orders", armed: [{ file: "src/routes.ts", label: "GET /a", narrowed: ["id"] }], unarmed: [] }));
  const notice = breakNotice(root, path.join(root, "orders/src/routes.ts"), "orders", { state: "ready" }, home)!;
  assert.deepEqual(notice.routes, [{ label: "GET /a", checked: true, why: "without id, which already differs from the caller's type" }]);
});

test("the engine's rows name their route, and the notice marks and sorts the broken routes first (carrick#5293)", (t) => {
  const { root, home } = tree(t);
  const rows = breakDiagnostics([line(root)], { root }).get(path.join(root, "orders/src/routes.ts"));
  assert.equal(rows?.[0]?.data?.route, "GET /orders/:id", "the count and the broken set read the same rows");
  const file = placedPath(root, "orders", home);
  fs.mkdirSync(path.dirname(file), { recursive: true });
  fs.writeFileSync(file, JSON.stringify({ service: "orders", armed: [{ file: "src/routes.ts", label: "GET /a" }, { file: "src/routes.ts", label: "GET /orders/:id" }], unarmed: [] }));
  const notice = breakNotice(root, path.join(root, "orders/src/routes.ts"), "orders", { state: "ready" }, home, 1, "edit", new Set(["GET /orders/:id"]))!;
  assert.deepEqual(notice.routes, [
    { label: "GET /orders/:id", checked: true, broken: true },
    { label: "GET /a", checked: true },
  ]);
});

test("a request break marks the route's request entry, never its reply entry (carrick#5293)", (t) => {
  const { root, home } = tree(t);
  const request = line(root, { direction: "request", message: "Property 'm' is missing in type 'O2_0' but required in type '{ m: string; }'.", expected: "{ a: string; }" });
  const rows = breakDiagnostics([request], { root }).get(path.join(root, "orders/src/routes.ts")) ?? [];
  assert.deepEqual(rows.map((row) => row.data), [{ direction: "request", route: "GET /orders/:id (request body)" }]);
  const file = placedPath(root, "orders", home);
  fs.mkdirSync(path.dirname(file), { recursive: true });
  fs.writeFileSync(file, JSON.stringify({ service: "orders", armed: [{ file: "src/routes.ts", label: "GET /orders/:id" }, { file: "src/routes.ts", label: "GET /orders/:id", direction: "request" }], unarmed: [] }));
  const broken = new Set(rows.flatMap((row) => (row.data?.route === undefined ? [] : [row.data.route])));
  const notice = breakNotice(root, path.join(root, "orders/src/routes.ts"), "orders", { state: "ready" }, home, 1, "edit", broken)!;
  assert.deepEqual(notice.routes, [
    { label: "GET /orders/:id (request body)", checked: true, broken: true },
    { label: "GET /orders/:id", checked: true },
  ]);
});

test("a route that moved since the index shows at its current line and carries the index's line for the stored row", (t) => {
  const { root } = tree(t);
  const [moved] = breakDiagnostics([line(root, { row_line: 13, row_index_line: 12 })], { root }).get(path.join(root, "orders/src/routes.ts"))!;
  assert.equal(moved!.range.start.line, 12, "row_line 13, zero-based");
  assert.equal(moved!.data?.indexLine, 11, "the index's line 12, zero-based");
  const [still] = breakDiagnostics([line(root)], { root }).get(path.join(root, "orders/src/routes.ts"))!;
  assert.equal(still!.data?.indexLine, undefined, "an unmoved route carries no index line");
});
