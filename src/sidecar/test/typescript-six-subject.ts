/**
 * A test whose subject is TypeScript 6 itself, started as `node_modules/typescript/bin/tsc`, has
 * none on the compiler layer: the layer's `typescript` is a folder without that executable
 * (`scripts/test-files.mjs`, `onLayer`). It is skipped there, and only there: a run that has the
 * executable runs the test.
 */
import * as fs from 'node:fs';
import * as path from 'node:path';
import type { TestContext } from 'node:test';
import { resolveVendored } from '../src/native-compiler.js';

/** True, after skipping the test, where TypeScript 6's executable is not in the layout. */
export function skipWithoutTypeScriptSix(t: TestContext): boolean {
  const tsc = resolveVendored(path.join('typescript', 'bin', 'tsc'));
  if (fs.existsSync(tsc)) return false;
  t.skip(`TypeScript 6 is not in this layout: ${tsc} does not exist`);
  return true;
}
