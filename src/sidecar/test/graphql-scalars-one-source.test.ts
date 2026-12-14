/**
 * `src/capture/graphql-scalars.json` is the one table of the built-in GraphQL
 * scalars and the type each sends (carrick#5500). The engine's
 * `GRAPHQL_SCALAR_SENT` is built from it, and the Rust driver embeds the same
 * file to print a result type from a schema. Reads source text for the Rust
 * side; a read or parse miss throws, so a rename cannot pass on empty sets.
 */
import { describe, it } from 'node:test';
import assert from 'node:assert/strict';
import * as fs from 'node:fs';
import * as path from 'node:path';
import { fileURLToPath } from 'node:url';
import { GRAPHQL_SCALAR_SENT } from '../src/capture/graphql-leaves.js';

const here = path.dirname(fileURLToPath(import.meta.url));
// Compiled to <sidecar>/dist/test; the sources sit beside dist.
const SIDECAR = path.join(here, '..', '..');
const TABLE = path.join(SIDECAR, 'src', 'capture', 'graphql-scalars.json');
const RUST = path.join(SIDECAR, '..', 'graphql_selection.rs');

describe('graphql-scalars.json is the one table', () => {
  it('holds the five built-in scalars and the type each sends', () => {
    const parsed = JSON.parse(fs.readFileSync(TABLE, 'utf8')) as Record<string, string>;
    assert.deepEqual(parsed, {
      String: 'string',
      ID: 'string',
      Int: 'number',
      Float: 'number',
      Boolean: 'boolean',
    });
  });

  it("the engine's frozen table equals the file", () => {
    const parsed = JSON.parse(fs.readFileSync(TABLE, 'utf8')) as Record<string, string>;
    assert.deepEqual({ ...GRAPHQL_SCALAR_SENT }, parsed);
    assert.ok(Object.isFrozen(GRAPHQL_SCALAR_SENT));
  });

  it('the Rust printer embeds the same file', () => {
    const text = fs.readFileSync(RUST, 'utf8');
    if (text.length === 0) throw new Error('read miss: graphql_selection.rs is empty');
    assert.match(text, /include_str!\("sidecar\/src\/capture\/graphql-scalars\.json"\)/);
  });
});
