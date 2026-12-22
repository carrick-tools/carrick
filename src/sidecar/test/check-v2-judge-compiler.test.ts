/**
 * Which compiler the judge runs, found from the manifest name of the package
 * `typescript-native` names: TypeScript 7 in the customer package, tsrs in the
 * cloud package. One lookup returns the executable, the API folder, the name
 * and the version; the log label, the result's version and the walk read it.
 */
import { describe, it } from 'node:test';
import assert from 'node:assert';
import * as fs from 'node:fs';
import * as os from 'node:os';
import * as path from 'node:path';
import {
  compilerAt,
  judgeCompiler,
  judgeLabel,
  judgeTscPath,
} from '../src/capture/check.js';
import { NO_NATIVE_COMPILER, nativeCompiler } from '../src/native-compiler.js';

/** A node_modules tree: the alias, its platform package, and TypeScript 6's tsc, which the judge must never take. */
function layout(opts: {
  alias?: 'typescript' | 'tsrs';
  platformPackage?: string;
  executable?: string;
  version?: string;
}): { from: string; root: string; six: string; executable: string | null } {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), 'carrick-judge-compiler-'));
  const from = path.join(root, 'node_modules', 'carrick', 'sidecar');
  fs.mkdirSync(from, { recursive: true });
  const six = path.join(root, 'node_modules', 'typescript', 'bin', 'tsc');
  fs.mkdirSync(path.dirname(six), { recursive: true });
  fs.writeFileSync(six, '');
  const version = opts.version ?? '7.1.0';
  if (opts.alias) {
    const api = path.join(root, 'node_modules', 'typescript-native');
    fs.mkdirSync(api, { recursive: true });
    fs.writeFileSync(path.join(api, 'package.json'), JSON.stringify({ name: opts.alias, version }));
  }
  let executable: string | null = null;
  if (opts.platformPackage && opts.executable) {
    const dir = path.join(root, 'node_modules', ...opts.platformPackage.split('/'));
    executable = path.join(dir, opts.executable);
    fs.mkdirSync(path.dirname(executable), { recursive: true });
    fs.writeFileSync(executable, '');
    const manifestDir = opts.executable.includes('/') ? path.join(path.dirname(executable), '..') : dir;
    fs.writeFileSync(
      path.join(manifestDir, 'package.json'),
      JSON.stringify({ name: opts.platformPackage, version })
    );
  }
  return { from, root, six, executable };
}

describe('the judge finds its compiler from the package the alias names', () => {
  it('TypeScript 7: lib/tsc of its platform package, labelled as before', () => {
    const l = layout({
      alias: 'typescript',
      platformPackage: '@typescript/typescript-linux-arm64',
      executable: 'lib/tsc',
      version: '7.1.2',
    });
    try {
      const c = judgeCompiler(l.from, 'linux', 'arm64');
      assert.deepStrictEqual(
        [c.name, c.executable, c.version],
        ['typescript', l.executable, '7.1.2']
      );
      assert.strictEqual(c.api, path.join(l.root, 'node_modules', 'typescript-native'));
      assert.strictEqual(judgeLabel(c), 'TypeScript 7.1.2 (native)');
      assert.strictEqual(judgeTscPath(l.from, 'linux', 'arm64'), l.executable);
    } finally {
      fs.rmSync(l.root, { recursive: true, force: true });
    }
  });

  it('tsrs: the glibc build on linux, no suffix elsewhere, .exe on windows', () => {
    for (const [platform, arch, pkg, exe] of [
      ['linux', 'arm64', '@tsrs/linux-arm64-gnu', 'tsrs'],
      ['darwin', 'arm64', '@tsrs/darwin-arm64', 'tsrs'],
      ['win32', 'x64', '@tsrs/win32-x64', 'tsrs.exe'],
    ] as const) {
      const l = layout({ alias: 'tsrs', platformPackage: pkg, executable: exe });
      try {
        const c = judgeCompiler(l.from, platform, arch);
        assert.deepStrictEqual([c.name, c.executable, c.version], ['tsrs', l.executable, '7.1.0'], pkg);
        assert.ok(c.api !== null);
        assert.strictEqual(judgeLabel(c), 'tsrs 7.1.0 (native)');
        assert.strictEqual(compilerAt(l.executable!, l.from).name, 'tsrs', 'a path read back names its compiler');
      } finally {
        fs.rmSync(l.root, { recursive: true, force: true });
      }
    }
  });

  it('a musl host finds no tsrs and gets the error that names the fix, though TypeScript 6 is beside it', () => {
    const l = layout({ alias: 'tsrs', platformPackage: '@tsrs/linux-x64-musl', executable: 'tsrs' });
    try {
      assert.strictEqual(nativeCompiler(l.from, 'linux', 'x64'), null);
      assert.throws(() => judgeCompiler(l.from, 'linux', 'x64'), { message: NO_NATIVE_COMPILER });
    } finally {
      fs.rmSync(l.root, { recursive: true, force: true });
    }
  });

  it('a missing executable, or no typescript-native, gets the error that names the fix, never a TypeScript 6 judge', () => {
    const noExe = layout({ alias: 'tsrs' });
    const odd = layout({ platformPackage: '@tsrs/linux-x64-gnu', executable: 'tsrs' });
    try {
      assert.throws(() => judgeTscPath(noExe.from, 'linux', 'x64'), { message: NO_NATIVE_COMPILER });
      assert.throws(() => judgeTscPath(odd.from, 'linux', 'x64'), { message: NO_NATIVE_COMPILER }, 'no alias, no API');
    } finally {
      fs.rmSync(noExe.root, { recursive: true, force: true });
      fs.rmSync(odd.root, { recursive: true, force: true });
    }
  });
});
