/**
 * The compiler engine loads the tsrs addon only when `CARRICK_TSRS_ADDON` names
 * a readable, loadable file, and says why when it does not (READY-tsrs-infer
 * T2, D5).
 *
 * The loader is tested on a host the test writes. The real addon, when CI has
 * built one, is loaded in the last test: it asserts the version it reports is
 * the pin's.
 */

import { describe, it } from 'node:test';
import * as assert from 'node:assert';
import { loadTsrsAddon, tsrsAddonPresence, TSRS_ADDON_ENV, type TsrsAddonHost } from '../src/tsrs-addon.js';

const host = (over: Partial<TsrsAddonHost>): TsrsAddonHost => ({
  isReadableFile: () => true,
  dlopen: () => ({ version: () => '0.0.0+tsrs.7.1.0-rc.3' }),
  ...over,
});

describe('loadTsrsAddon', () => {
  it('names addon_missing when the variable is unset or empty', () => {
    assert.deepStrictEqual(loadTsrsAddon(undefined, host({})), { available: false, signal: 'addon_missing' });
    assert.deepStrictEqual(loadTsrsAddon('', host({})), { available: false, signal: 'addon_missing' });
  });

  it('names addon_missing when the path is not a readable file', () => {
    const status = loadTsrsAddon('/nowhere/carrick-tsrs.node', host({ isReadableFile: () => false }));
    assert.deepStrictEqual(status, { available: false, signal: 'addon_missing' });
  });

  it('reports the version of an addon that loads', () => {
    const status = loadTsrsAddon('/a/carrick-tsrs.node', host({}));
    assert.strictEqual(status.available, true);
    if (status.available) {
      assert.strictEqual(status.version, '0.0.0+tsrs.7.1.0-rc.3');
      assert.strictEqual(status.addon.version(), '0.0.0+tsrs.7.1.0-rc.3');
    }
  });

  it('names addon_load_failed when the load throws or the addon has no version', () => {
    const throws = host({ dlopen: () => { throw new Error('invalid ELF header'); } });
    assert.deepStrictEqual(loadTsrsAddon('/a', throws), { available: false, signal: 'addon_load_failed' });
    const bare = host({ dlopen: () => ({}) });
    assert.deepStrictEqual(loadTsrsAddon('/a', bare), { available: false, signal: 'addon_load_failed' });
  });

  it('loads the built addon when CI names one', { skip: !process.env[TSRS_ADDON_ENV] }, () => {
    const status = loadTsrsAddon(process.env[TSRS_ADDON_ENV]);
    assert.strictEqual(status.available, true);
    if (status.available) assert.match(status.version, /\+tsrs\.7\.1\.0-rc\.3$/);
  });
});

describe('tsrsAddonPresence (the init answer)', () => {
  const spy = () => {
    const calls: string[] = [];
    return { calls, h: host({ dlopen: (p) => { calls.push(p); return { version: () => 'x' }; } }) };
  };

  it('never calls dlopen: with the engine unset, a scan does not map the addon', () => {
    const { calls, h } = spy();
    assert.deepStrictEqual(tsrsAddonPresence({ [TSRS_ADDON_ENV]: '/a/carrick-tsrs.node' }, h), { available: true });
    assert.deepStrictEqual(calls, []);
  });

  it('says addon_missing from the file check alone, loading nothing', () => {
    const { calls, h } = spy();
    assert.deepStrictEqual(tsrsAddonPresence({}, h), { available: false, signal: 'addon_missing' });
    const unreadable = host({ isReadableFile: () => false, dlopen: (p) => { calls.push(p); return {}; } });
    assert.deepStrictEqual(tsrsAddonPresence({ [TSRS_ADDON_ENV]: '/gone' }, unreadable), {
      available: false,
      signal: 'addon_missing',
    });
    assert.deepStrictEqual(calls, []);
  });
});
