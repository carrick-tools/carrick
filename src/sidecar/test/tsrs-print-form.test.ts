/**
 * A tsrs print in TypeScript 6's form (READY-tsrs-infer T4): the module path
 * of an `import("...")` is the tree's, and a string literal is double-quoted.
 * No addon needed; the same forms are proved end to end by
 * deno-project-tsrs-parity.test.ts.
 */
import { describe, it } from 'node:test';
import * as assert from 'node:assert';
import { printForm, unshadowPaths } from '../src/tsrs/print-form.js';

const unshadow = unshadowPaths('/tmp/shadow', '/repo');
const form = (text: string): string => printForm(text, unshadow);

describe('unshadowPaths', () => {
  it('writes a service file and any other file as the tree names them', () => {
    assert.strictEqual(unshadow('/tmp/shadow/w/lib/a'), '/repo/lib/a');
    assert.strictEqual(unshadow('/tmp/shadow/v/home/u/.cache/pkg/src/jsx'), '/home/u/.cache/pkg/src/jsx');
  });

  it('leaves a path outside the shadow alone', () => {
    assert.strictEqual(unshadow('preact'), 'preact');
    assert.strictEqual(unshadow('/repo/lib/a'), '/repo/lib/a');
  });
});

describe('printForm', () => {
  it('double-quotes a single-quoted literal union', () => {
    assert.strictEqual(form("'open' | 'closed'"), '"open" | "closed"');
  });

  it('keeps and escapes quotes inside a literal', () => {
    assert.strictEqual(form(String.raw`'it\'s' | 'say "hi"' | 'a\\b'`), String.raw`"it's" | "say \"hi\"" | "a\\b"`);
  });

  it('double-quotes a quoted property name', () => {
    assert.strictEqual(form("{ 'a-b': string; c: 'x' }"), '{ "a-b": string; c: "x" }');
  });

  it('leaves a text with nothing to change as it is', () => {
    const text = '{ a: "x"; b: `p${string}` }';
    assert.strictEqual(form(text), text);
  });

  it('requotes a literal inside a template literal type and leaves the template alone', () => {
    assert.strictEqual(form("`a${'x' | 'y'}b${string}'c'`"), '`a${"x" | "y"}b${string}\'c\'`');
  });

  it('writes the tree path in an import type, in either quote', () => {
    assert.strictEqual(form("import('/tmp/shadow/w/models/shapes').Dog"), 'import("/repo/models/shapes").Dog');
    assert.strictEqual(
      form('import("/tmp/shadow/v/home/u/pkg/src/jsx").JSXInternal.Element'),
      'import("/home/u/pkg/src/jsx").JSXInternal.Element'
    );
    assert.strictEqual(form('typeof import("/tmp/shadow/w/lib/a")'), 'typeof import("/repo/lib/a")');
  });

  it('keeps a package specifier, and unshadows only the path of an import type', () => {
    assert.strictEqual(form("import('preact').VNode"), 'import("preact").VNode');
    assert.strictEqual(form("'/tmp/shadow/w/x' | import('/tmp/shadow/w/y').T"), '"/tmp/shadow/w/x" | import("/repo/y").T');
  });
});
