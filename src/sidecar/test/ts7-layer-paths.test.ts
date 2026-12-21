/**
 * The compiler layer's one form of a file name (src/ts7/paths.ts), on Windows
 * forms of a name. Written with `path.win32` and plain strings, so it runs on
 * every host: the Windows lane of the layer's shards proves the layer uses it
 * (carrick#5768).
 */
import { describe, it } from 'node:test';
import * as assert from 'node:assert';
import * as path from 'node:path';
import { normalized } from '../src/ts7/paths.js';

describe('the compiler layer names a file in one form', () => {
  it('turns a Windows host path into forward slashes', () => {
    assert.strictEqual(normalized('C:\\Users\\RUNNER~1\\AppData\\Local\\Temp\\x\\src\\a.ts'), 'C:/Users/RUNNER~1/AppData/Local/Temp/x/src/a.ts');
  });
  it('leaves the form TypeScript 6 already gives alone', () => {
    assert.strictEqual(normalized('C:/Users/runneradmin/x/src/a.ts'), 'C:/Users/runneradmin/x/src/a.ts');
    assert.strictEqual(normalized('/home/me/x/src/a.ts'), '/home/me/x/src/a.ts');
  });
  it('folds a name that mixes the two slashes, as a config folder joined to a relative name does', () => {
    assert.strictEqual(normalized('C:\\Users\\x/src/a.ts'), 'C:/Users/x/src/a.ts');
    assert.strictEqual(normalized(`${path.win32.join('C:\\work', 'repo')}/src/../src/a.ts`), 'C:/work/repo/src/a.ts');
  });
  it('puts the drive letter in capitals, as the native compiler spells it small, and changes no other case', () => {
    assert.strictEqual(normalized('c:\\USERS\\Mixed\\File.TS'), 'C:/USERS/Mixed/File.TS');
    assert.strictEqual(normalized('c:/users/x'), normalized('C:\\users\\x'));
    assert.strictEqual(normalized('C:\\Users\\RUNNER~1\\x'), 'C:/Users/RUNNER~1/x');
    assert.strictEqual(normalized('/c/users'), '/c/users');
  });
  it('leaves an empty name empty', () => {
    assert.strictEqual(normalized(''), '');
  });
  it('drops a trailing slash but keeps a root', () => {
    assert.strictEqual(normalized('C:\\proj\\'), 'C:/proj');
    assert.strictEqual(normalized('/'), '/');
    assert.strictEqual(normalized('\\'), '/');
  });
  it('keeps the two slashes of a network share', () => {
    assert.strictEqual(normalized('\\\\host\\share\\dir\\a.ts'), '//host/share/dir/a.ts');
  });
  it('is its own fixed point over what path.win32 makes', () => {
    for (const name of [path.win32.resolve('C:\\a\\b', '..', 'c.ts'), path.win32.join('D:\\', 'x', 'y')]) {
      assert.strictEqual(normalized(normalized(name)), normalized(name));
      assert.ok(!normalized(name).includes('\\'));
    }
  });
});
