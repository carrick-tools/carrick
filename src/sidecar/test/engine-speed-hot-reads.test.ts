/**
 * carrick#5771 and carrick#5772: two repeats the engine paid for on the
 * compiler layer.
 *
 * - The node index and the span and text locators filter every entry of a
 *   file (millions of reads on a mid-size service). In the engine bundle a
 *   name read through `SyntaxKind.` is an interop getter, so a hot filter
 *   reads the constant once, at load, and not once per entry.
 * - `referencedNames` parses a printed text to find its names; on the layer
 *   each parse is two compiler requests, and the same text comes back many
 *   times in one run.
 */

import { describe, it } from 'node:test';
import * as assert from 'node:assert';
import * as fs from 'node:fs';
import * as path from 'node:path';
import { fileURLToPath } from 'node:url';
import { referencedNames } from '../src/printed-names.js';

const built = path.join(path.dirname(fileURLToPath(import.meta.url)), '..', 'src');

describe('hot filters read no namespace member per entry (carrick#5771)', () => {
  for (const [file, names] of [
    ['node-index.js', ['CallExpression']],
    ['type-inferrer.js', ['SyntaxList']],
  ] as const) {
    for (const name of names) {
      it(`${file}: SyntaxKind.${name} is read only at module level`, () => {
        const lines = fs.readFileSync(path.join(built, file), 'utf8').split('\n');
        const inside = lines.filter((line) => line.includes(`SyntaxKind.${name}`) && /^\s+[^\s*/]/.test(line));
        assert.deepStrictEqual(inside, []);
      });
    }
  }
});

describe('referencedNames asks the compiler once per text (carrick#5772)', () => {
  it('answers a text it has read from the same set, without parsing it again', () => {
    // `ts.createSourceFile` is a getter-only export, so a parse cannot be
    // counted by wrapping it; the set a parse makes is new each time.
    const text = '{ row: Entity_l5e; all: Array<Other_l5e.Inner>; f: <K>(k: K) => K }';
    const first = referencedNames(text);
    assert.deepStrictEqual([...first].sort(), ['Array', 'Entity_l5e', 'Other_l5e']);
    assert.strictEqual(referencedNames(text), first);
    assert.notStrictEqual(referencedNames('{ other: Different_l5e }'), first);
  });

  it('keeps the memory bounded', () => {
    // Texts past the character bound are answered, and the map starts over.
    const big = `{ a: ${'X'.repeat(1_000_000)} }`;
    for (let i = 0; i < 12; i++) referencedNames(`${big.slice(0, -2)}${i} }`);
    assert.deepStrictEqual([...referencedNames('{ b: After_l5e }')], ['After_l5e']);
  });
});
