/**
 * carrick#3744: a type print that would expand without bound is listed as
 * `<not printed: too large>` instead of running the lister out of heap. The
 * sidecar runs at the library builder's child heap (1630 MB). Both packages
 * are invented (see deep-print-fixture.ts).
 */

import { describe, it, before, after } from 'node:test';
import * as assert from 'node:assert';
import * as fs from 'node:fs';
import * as os from 'node:os';
import * as path from 'node:path';
import { SidecarClient } from './helpers.js';
import { writeDeepPrintProject } from './deep-print-fixture.js';
import { printOverGuard } from '../src/library-claims.js';

interface Listed {
  status: string;
  surface_sha256: string;
  surfaces: Array<{
    package: string;
    exports: Array<{ export: string; receivers: Array<{ receiver: string; call?: Array<{ returns: string }> }> }>;
  }>;
  errors?: string[];
}

const NOT_PRINTED = '<not printed: too large>';

describe('list_library_surface: bounded print (carrick#3744)', () => {
  let client: SidecarClient;
  let root: string;
  let requestId = 0;

  const list = (packages: string[]) =>
    client.send<Listed>(
      { request_id: `p-${requestId++}`, action: 'list_library_surface', from_dir: root, packages, handlers: true, types: true, max_entries: 1_000_000 },
      120_000
    );
  const returnsOf = (listed: Listed, pkg: string, name: string) =>
    listed.surfaces
      .find(s => s.package === pkg)!
      .exports.find(e => e.export === name)!
      .receivers.find(r => r.receiver === 'export')!.call![0].returns;

  before(async () => {
    root = fs.mkdtempSync(path.join(os.tmpdir(), 'bounded-print-'));
    writeDeepPrintProject(root);
    client = new SidecarClient();
    await client.start({ NODE_OPTIONS: '--max-old-space-size=1630' });
    const init = await client.send<{ status: string }>({ request_id: 'init', action: 'init', repo_root: root });
    assert.strictEqual(init.status, 'ready');
  });

  after(async () => {
    await client.stop();
    fs.rmSync(root, { recursive: true, force: true });
  });

  it('lists a print that doubles at every level as not printed, and the rest whole', async () => {
    const deep = await list(['fixture-deep-print']);
    assert.strictEqual(deep.status, 'success', JSON.stringify(deep.errors));
    assert.strictEqual(returnsOf(deep, 'fixture-deep-print', 'flat'), NOT_PRINTED);
    assert.strictEqual(returnsOf(deep, 'fixture-deep-print', 'plain'), 'Leaf<string>');
    const plain = await list(['fixture-plain-print']);
    const entry = (listed: Listed, pkg: string) => JSON.stringify(listed.surfaces.find(s => s.package === pkg)!.exports.find(e => e.export === 'plain'));
    assert.strictEqual(entry(deep, 'fixture-deep-print'), entry(plain, 'fixture-plain-print'));
    const again = await list(['fixture-deep-print']);
    assert.strictEqual(again.surface_sha256, deep.surface_sha256);
  });
});

describe('the print length guard (gate G6)', () => {
  it('stops a print over 700,000 characters on the compiler layer only', () => {
    assert.strictEqual(printOverGuard(700_001, true), true);
    assert.strictEqual(printOverGuard(700_000, true), false);
    // TypeScript 6 has its symbol budget; its listings do not move.
    assert.strictEqual(printOverGuard(1_221_713, false), false);
  });
});
