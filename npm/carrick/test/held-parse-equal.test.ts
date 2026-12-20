// carrick#5745 (L7): the re-anchor, the expression check and the stated type's keys parse through the running compiler
// (TypeScript 7), where they parsed with the `typescript` 6 package. Their answers must not move. The fixture is what
// the TypeScript 6 code answered, recorded over the texts of the anchor and narrow tests, the runtime's re-anchor test,
// and broken texts (each with an error inside, before and after the holder); this replays every record.

import test, { after } from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import ts from "typescript";
import { anchorsBetween, valueIsExpression } from "../src/held/anchor.ts";
import { topKeys } from "../src/held/narrow.ts";
import type { Region, Value } from "../src/held/place.ts";
import { lineMap } from "../src/held/runtime.ts";
import { startParser } from "./held-parser-rig.ts";
import { testDir } from "./helpers.ts";

type Record =
  | { kind: "anchor"; file: string; oldText: string; newText: string; value: Value; regions: Region[]; result: Value | string }
  | { kind: "expr"; file: string; text: string; value: Value; result: boolean }
  | { kind: "keys"; type: string; result: string[] | null };

const records: Record[] = fs
  .readFileSync(path.join(testDir, "fixtures", "held-parse-golden.jsonl"), "utf8")
  .trim()
  .split("\n")
  .map((line) => JSON.parse(line) as Record);

const rig = startParser();
after(() => rig.close());

test("the fixture holds every kind of answer, every refusal included", () => {
  const refusals = new Set(records.flatMap((r) => (r.kind === "anchor" && typeof r.result === "string" ? [r.result] : [])));
  for (const reason of ["value_not_a_node", "holder_not_a_slot", "holder_start_edited", "holder_gone", "holder_changed_outside_slot", "slot_not_an_expression", "parse_error_in_holder"]) assert.ok(refusals.has(reason), reason);
  assert.ok(records.some((r) => r.kind === "anchor" && typeof r.result !== "string"), "a value placed");
  assert.ok(records.some((r) => r.kind === "expr" && r.result) && records.some((r) => r.kind === "expr" && !r.result));
  assert.ok(records.some((r) => r.kind === "keys" && r.result === null) && records.some((r) => r.kind === "keys" && r.result !== null));
});

test("every recorded answer of the TypeScript 6 code is the answer now", async () => {
  let equal = 0;
  for (const r of records) {
    if (r.kind === "anchor") assert.deepEqual(await anchorsBetween(rig.parser, r.file, r.oldText, r.newText)(r.value, r.regions), r.result, JSON.stringify(r));
    else if (r.kind === "expr") assert.equal(await valueIsExpression(rig.parser, r.file, r.text)(r.value), r.result, JSON.stringify(r));
    else assert.deepEqual(await topKeys(rig.parser, r.type), r.result, JSON.stringify(r));
    equal += 1;
  }
  assert.equal(equal, records.length);
  console.log(`held-parse-equal: ${equal} of ${records.length} answers equal`);
});

test("a compiler that cannot parse refuses with its own reason and answers no key", async () => {
  const gone = { parse: async () => null };
  const anchor = anchorsBetween(gone, "a.ts", "send(a);", "send({ ...a });");
  assert.equal(await anchor({ file: "a.ts", start: 5, end: 6 }, [{ oldStart: 0, oldEnd: 8, newStart: 0, newEnd: 15 }]), "compiler_gone");
  assert.equal(await valueIsExpression(gone, "a.ts", "send(a);")({ file: "a.ts", start: 5, end: 6 }), null);
  assert.equal(await topKeys(gone, "{ a: string }"), null);
});

test("lineMap: the line starts of TypeScript 7 give the positions the TypeScript 6 source file gave", () => {
  const texts = ["", "one", "a\nb\n", "a\r\nb\r\n\r\nc", "a\rb\rc", "x\u2028y\u2029z\nw", "😀 a\nb😀c\n\n", "\n\n\n"];
  for (const text of texts) {
    const sf = ts.createSourceFile("held.ts", text, ts.ScriptTarget.Latest, false);
    const at = lineMap(text);
    for (let offset = -2; offset <= text.length + 2; offset += 1) {
      const clamped = Math.min(Math.max(offset, 0), text.length);
      const six = sf.getLineAndCharacterOfPosition(clamped);
      assert.deepEqual(at.position(offset), { line: six.line, character: six.character }, `${JSON.stringify(text)} @${offset}`);
      assert.equal(at.line(offset), six.line + 1);
    }
    for (let line = -1; line <= 5; line += 1) {
      for (let character = -1; character <= 6; character += 1) {
        let six: number;
        try {
          six = sf.getPositionOfLineAndCharacter(line, character);
        } catch {
          six = text.length;
        }
        assert.equal(at.offset(line, character), six, `${JSON.stringify(text)} ${line}:${character}`);
      }
    }
  }
});
