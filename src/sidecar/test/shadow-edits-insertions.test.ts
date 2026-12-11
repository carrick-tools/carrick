/**
 * A vendored file's shadow copy with a reading's insertions made in it (READY-tsrs-infer T5, D8): the
 * insertions go where the tree's own positions land in the copy, the copy's edit map moves with them, and
 * positions read from the shadow come back as the tree's.
 */

import { describe, it } from 'node:test';
import * as assert from 'node:assert';
import { insertIntoShadowCopy, mapSpanToShadow, shadowToTreePosition, type ShadowEdit } from '../src/shadow-edits.js';

// tree: `import x from './a.ts';\nconst k = 'v';\n`, the shadow pins the specifier to a longer path.
const TREE = "import x from './a.ts';\nconst k = 'v';\n";
const EDITS: ShadowEdit[] = [{ orig_start: 15, orig_end: 21, new_text: '../../v/a.d.ts' }];
const SHADOW = TREE.slice(0, 15) + '../../v/a.d.ts' + TREE.slice(21);

describe('insertIntoShadowCopy', () => {
  it('makes the insertions where their tree positions land in the copy, past a pinned specifier', () => {
    const at = TREE.indexOf("'v'");
    const made = insertIntoShadowCopy(SHADOW, EDITS, [
      { pos: at, text: '(' },
      { pos: at + 3, text: ' as const)' },
    ]);
    assert.notStrictEqual(made, 'span_unmapped');
    const { text, edits } = made as Exclude<typeof made, 'span_unmapped'>;
    assert.strictEqual(text, SHADOW.replace("'v'", "('v' as const)"));
    // The edit lies before both insertions: it does not move.
    assert.deepStrictEqual(edits, EDITS);
  });

  it('moves an edit that lies after the insertions, so the map reads the rewritten tree text', () => {
    const tree = "const k = 'v';\nimport x from './a.ts';\n";
    const start = tree.indexOf("'./a.ts'") + 1;
    const edits: ShadowEdit[] = [{ orig_start: start, orig_end: start + 6, new_text: '../../v/a.d.ts' }];
    const shadow = tree.slice(0, start) + '../../v/a.d.ts' + tree.slice(start + 6);
    const made = insertIntoShadowCopy(shadow, edits, [
      { pos: 10, text: '(' },
      { pos: 13, text: ' as const)' },
    ]) as { text: string; edits: ShadowEdit[] };
    assert.strictEqual(made.text, shadow.replace("'v'", "('v' as const)"));
    assert.deepStrictEqual(made.edits, [{ orig_start: start + 11, orig_end: start + 17, new_text: '../../v/a.d.ts' }]);
    // In the rewritten tree text the specifier sits where the edit says, and the copy's text matches there.
    const rewritten = tree.replace("'v'", "('v' as const)");
    assert.strictEqual(rewritten.slice(made.edits[0].orig_start, made.edits[0].orig_end), './a.ts');
    assert.strictEqual(made.text.slice(made.edits[0].orig_start, made.edits[0].orig_start + 14), '../../v/a.d.ts');
  });

  it('refuses an insertion inside a pinned specifier', () => {
    assert.strictEqual(insertIntoShadowCopy(SHADOW, EDITS, [{ pos: 17, text: 'x' }]), 'span_unmapped');
  });
});

describe('shadowToTreePosition', () => {
  it('subtracts what the edits before a position added, and puts a position inside an edit at its start', () => {
    assert.strictEqual(shadowToTreePosition(EDITS, 3), 3);
    assert.strictEqual(shadowToTreePosition(EDITS, 20), 15);
    assert.strictEqual(shadowToTreePosition(EDITS, SHADOW.indexOf("'v'")), TREE.indexOf("'v'"));
  });
});
