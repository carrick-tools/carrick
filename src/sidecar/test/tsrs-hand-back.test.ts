/**
 * What the engine line says of a hand-back (`signalName`), and which signals hand back the whole request
 * (`engineSignal`) rather than the one question they were raised in. Pure functions: no addon needed.
 */

import { describe, it } from 'node:test';
import * as assert from 'node:assert';
import { answerQuestion, engineSignal, raisedWhere, signalName } from '../src/tsrs/facade.js';

describe('tsrs hand-back signals', () => {
  it('names a signal without what raised it', () => {
    assert.strictEqual(signalName('forced_at_call at 40'), 'forced_at_call');
    assert.strictEqual(signalName('span_unmapped at /repo/src/a.ts'), 'span_unmapped');
    assert.strictEqual(signalName('prop:Type.aliasSymbol'), 'prop:Type.aliasSymbol');
    assert.strictEqual(signalName('library_node at lib.dom.d.ts InterfaceDeclaration Body'), 'library_node');
    assert.strictEqual(signalName('library_node_not_found:InterfaceDeclaration:Body'), 'library_node_not_found:InterfaceDeclaration');
    assert.strictEqual(signalName('library_file_not_in_program:/x/lib.es5.d.ts'), 'library_file_not_in_program');
    assert.strictEqual(signalName('error:Cannot read properties of undefined (reading a)'), 'error');
    assert.strictEqual(signalName('panic:checker.rs:120'), 'panic');
  });

  it('says where a whole-request signal was raised', () => {
    assert.strictEqual(raisedWhere(true, true), 'in a question');
    assert.strictEqual(raisedWhere(true, false), 'in a question');
    assert.strictEqual(raisedWhere(false, true), 'in the unwidened pass');
    assert.strictEqual(raisedWhere(false, false), 'outside a question');
  });

  it('hands back the whole request only when the engine cannot go on', () => {
    for (const whole of ['program_files_changed at /repo/new.ts', 'bridge_not_open', 'panic:checker.rs:1', 'shadow_config:3', 'no_checker', 'rewrite_outside_program at x', 'vendored_rewrite_unmapped at y', 'forced_engine_at_call at 4']) {
      assert.ok(engineSignal(whole), whole);
    }
    for (const one of ['forced_at_call at 40', 'forced_for_question', 'prop:Type.x', 'method:getFoo', 'span_unmapped at a', 'stale_handle:gone', 'library_node_not_found:name', 'declaration_not_found:Identifier', 'no_programmer']) {
      assert.ok(!engineSignal(one), one);
    }
  });

  it('reads a question as it is when no facade is handed out', () => {
    let runs = 0;
    assert.strictEqual(answerQuestion({}, 'a', () => ++runs), 1);
    assert.strictEqual(runs, 1);
  });
});
