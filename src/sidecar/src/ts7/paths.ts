/**
 * The one form of a file name inside the compiler layer: what TypeScript 6's
 * `normalizePath` makes of it. Forward slashes, `.` and `..` folded, no
 * trailing slash. A Windows host hands the layer `C:\Users\x\src\a.ts`, from
 * `path.join` and `process.cwd()`; TypeScript 6 folds that to
 * `C:/Users/x/src/a.ts` at every door (a root name, a file asked for, the
 * file an import is from, a config's folder), and the layer's own reading of
 * names (`posix`, prefix tests, map keys) takes that form for granted.
 *
 * One thing it does that TypeScript 6 does not: the drive letter is a capital
 * (`c:/x` is `C:/x`). The native compiler spells a drive in lower case in the
 * names it asks the host for after an edit, and the host named the same file
 * with a capital; a name that is the key of a cache must not have two spellings.
 * No other letter changes case, and an 8.3 short name stands as given.
 */
import * as path from 'node:path';

const { posix } = path;

export function normalized(name: string): string {
  if (name === '') return name;
  const slashed = name.replace(/\\/g, '/').replace(/^[a-z](?=:)/, (drive) => drive.toUpperCase());
  // A network share's `//host/share` keeps its two slashes; `posix.normalize` would fold them to one.
  const root = slashed.startsWith('//') && !slashed.startsWith('///') ? '/' : '';
  const full = root + posix.normalize(slashed);
  return full.length > 1 ? full.replace(/\/$/, '') : full;
}
