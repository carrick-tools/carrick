// carrick#5284 C4: the request form of a held check. The value at a route's stored body position (the schema it
// reads) is wrapped; the caller's type is held fixed in `O<k>` and the twin goes on the READ side (`__carrick_Tw<k>`),
// because a larger sent type still assigns, so a twin on the sent side would never fail. Every name is invented.

import test from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import { arm, attribute, overlay } from "../src/held/place.ts";
import type { CheckInput, Value } from "../src/held/place.ts";

const TEXT = fs.readFileSync(new URL("./fixtures/held/request-schemas.ts", import.meta.url), "utf8");
// The engine's request rules are the compiler engine's (`heldRequestWire`); this stand-in only has to name them.
const WIRE = ["type __carrick_Wire<S, E> = S;"];
const REQUEST = { kind: "request" } as const;
const CALLER = "{ a: string; n?: number; }";

const schemaValue = (): Value => {
  const start = TEXT.indexOf("createBody", TEXT.indexOf("validator("));
  return { file: "items.ts", start, end: start + "createBody".length };
};
const input = (over: Partial<CheckInput> = {}): CheckInput => ({ n: 0, value: schemaValue(), groups: [{ type: CALLER }], form: REQUEST, ...over });

test("request form: the schema argument is wrapped, the caller's type is held in O<k>, the twin sits on the read side", () => {
  const clean = overlay("items.ts", TEXT, [input()], WIRE, "clean");
  assert.deepEqual(clean.unplaced, []);
  assert.ok(clean.text.includes('validator("json", __C.send0_0(createBody, (o) => o))'));
  assert.ok(
    clean.text.endsWith(
      "declare namespace __C {\n  type __carrick_Wire<S, E> = S;\n" +
        `  type O0_0 = (${CALLER});\n` +
        "  type __carrick_Tw0_0 = unknown;\n" +
        "  function send0_0<V>(v: V, c: (o: __carrick_ReqSent<O0_0, __carrick_ReqExpected<V, __carrick_Tw0_0>>) => __carrick_ReqExpected<V, __carrick_Tw0_0>): V;\n}\n",
    ),
    clean.text.slice(clean.bodyEnd),
  );
  const twin = overlay("items.ts", TEXT, [input()], WIRE, "twin");
  assert.ok(twin.text.includes("  type __carrick_Tw0_0 = { readonly __carrick_never: true };\n"));
  // The caller's type is the same text in both modes: only the read side differs.
  assert.ok(twin.text.includes(`  type O0_0 = (${CALLER});\n`));
  assert.equal(twin.text.includes("__carrick_never: true }) &"), false, "no twin on the sent side");
  assert.equal(twin.text.slice(0, twin.bodyEnd), clean.text.slice(0, clean.bodyEnd), "the file's own text is the same in both modes");
});

test("request form: the check's own diagnostic is found at its callback, and the declared lines are its decl_error", () => {
  const ov = overlay("items.ts", TEXT, [input()], WIRE, "clean");
  const c = ov.checks[0]!;
  assert.equal(ov.text.slice(c.callback! - 5, c.callback! + 2), ") => o)", "callback position");
  const own = attribute(ov, [{ start: c.callback!, code: 2741, message: "Property 'm' is missing in type 'O0_0' but required in type '{ m: string; }'." }]);
  assert.deepEqual([...own.lines.keys()], ["0_0"]);
  const decl = attribute(ov, [{ start: c.declSpan[0] + 3, code: 2304, message: "Cannot find name 'x'." }]);
  assert.deepEqual([...decl.declErrors], ["0_0"]);
  // The gate: clean silent and twin speaking arms; a twin that passes does not (twin_passes).
  const speaks = [{ start: c.callback!, code: 2322, message: "x" }];
  assert.deepEqual(arm(ov, [], speaks).armed, ["0_0"]);
  assert.deepEqual(arm(ov, [], []).unarmed.map((u) => u.reason), ["twin_passes"]);
});

test("request form: a stated top type or bytes places nothing (top_type)", () => {
  for (const type of ["unknown", "any", "Blob | null"]) {
    const ov = overlay("items.ts", TEXT, [input({ groups: [{ type }] })], WIRE, "clean");
    assert.deepEqual(ov.unplaced, [{ n: 0, reason: "top_type" }], type);
    assert.equal(ov.text.includes("__C.send"), false);
  }
});

test("request form: a response check beside it keeps its own wrap and declaration", () => {
  const reply = TEXT.indexOf("{ ok: true }");
  const response: CheckInput = { n: 1, value: { file: "items.ts", start: reply, end: reply + "{ ok: true }".length }, groups: [{ type: "{ ok: boolean }" }] };
  const ov = overlay("items.ts", TEXT, [input(), response], [...WIRE, "type __carrick_Sent<S, E> = S;"], "twin");
  assert.ok(ov.text.includes("function send1_0<V>(v: V, c: (o: __carrick_Sent<V, O1_0>) => O1_0): V;"));
  assert.ok(ov.text.includes("type O1_0 = ({ ok: boolean }) & { readonly __carrick_never: true };"), "a response check's twin stays on its sent side");
  assert.ok(ov.text.includes("type O0_0 = (" + CALLER + ");"));
  assert.equal(ov.checks[0]!.callback !== undefined && ov.checks[1]!.callback === undefined, true);
});
