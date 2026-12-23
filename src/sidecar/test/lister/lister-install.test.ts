/**
 * L11b: what the lister artifact installs beside the engine is read from the
 * sidecar's own lockfile (`lister/build.mjs` `listerInstall`), never typed. The
 * install itself runs on linux-arm64 only (lister-artifact.test.ts); this reads
 * the lockfile and runs anywhere.
 */

import { describe, it } from 'node:test';
import * as assert from 'node:assert';
import * as fs from 'node:fs';
import * as path from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';

const here = path.dirname(fileURLToPath(import.meta.url));
// dist/test/lister/ -> the sidecar root.
const SIDECAR_ROOT = path.join(here, '..', '..', '..');

type Lock = { packages: Record<string, Record<string, unknown>> };
interface Install {
  listerInstall(
    lock: Lock,
    enginePackage: Record<string, unknown>
  ): {
    packageJson: { dependencies: Record<string, string> } & Record<string, unknown>;
    packageLock: { packages: Record<string, Record<string, unknown>> };
    compiler: { name: string; version: string };
  };
}

const { listerInstall } = (await import(pathToFileURL(path.join(SIDECAR_ROOT, 'lister', 'build.mjs')).href)) as Install;
const lock = JSON.parse(fs.readFileSync(path.join(SIDECAR_ROOT, 'package-lock.json'), 'utf8')) as Lock;
const enginePackage = { name: '@carrick/type-sidecar', private: true, type: 'module' };

describe('the packages the lister installs (L11b)', () => {
  it('are tsrs as typescript-native and its linux-arm64 package, at the lockfile versions, hashes included', () => {
    const { packageJson, packageLock, compiler } = listerInstall(lock, enginePackage);
    const tsrs = lock.packages['node_modules/tsrs'];
    const platform = lock.packages['node_modules/@tsrs/linux-arm64-gnu'];
    assert.deepStrictEqual(compiler, { name: 'tsrs', version: tsrs.version });
    assert.deepStrictEqual(packageJson.dependencies, {
      '@tsrs/linux-arm64-gnu': platform.version,
      'typescript-native': `npm:tsrs@${String(tsrs.version)}`,
    });
    // The engine's own manifest fields stay (it is an ES module).
    assert.strictEqual(packageJson.type, 'module');
    assert.strictEqual(packageLock.packages['node_modules/typescript-native'].integrity, tsrs.integrity);
    assert.strictEqual(packageLock.packages['node_modules/typescript-native'].name, 'tsrs');
    assert.strictEqual(packageLock.packages['node_modules/@tsrs/linux-arm64-gnu'].integrity, platform.integrity);
    // Nothing else is installed: no other platform, no TypeScript 6.
    assert.deepStrictEqual(Object.keys(packageLock.packages).sort(), ['', 'node_modules/@tsrs/linux-arm64-gnu', 'node_modules/typescript-native']);
  });

  it('refuse a lockfile that pins the compiler and its platform package at two versions', () => {
    const skewed: Lock = JSON.parse(JSON.stringify(lock));
    skewed.packages['node_modules/@tsrs/linux-arm64-gnu'].version = '0.0.1';
    assert.throws(() => listerInstall(skewed, enginePackage), /differ in package-lock\.json/);
  });

  it('refuse a pin with no hash', () => {
    const unhashed: Lock = JSON.parse(JSON.stringify(lock));
    delete unhashed.packages['node_modules/tsrs'].integrity;
    assert.throws(() => listerInstall(unhashed, enginePackage), /no pinned tsrs/);
  });
});
