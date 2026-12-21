/**
 * The one form of a file name inside the compiler layer: what TypeScript 6's
 * `normalizePath` makes of it. Forward slashes, `.` and `..` folded, no
 * trailing slash. A Windows host hands the layer `C:\Users\x\src\a.ts`, from
 * `path.join` and `process.cwd()`; TypeScript 6 folds that to
 * `C:/Users/x/src/a.ts` at every door (a root name, a file asked for, the
 * file an import is from, a config's folder), and the layer's own reading of
 * names (`posix`, prefix tests, map keys) takes that form for granted.
 *
 * It changes no case and does not expand an 8.3 short name: both stand as
 * given, as they do in TypeScript 6.
 */
import * as path from 'node:path';

const { posix } = path;

export function normalized(name: string): string {
  const slashed = name.replace(/\\/g, '/');
  // A network share's `//host/share` keeps its two slashes; `posix.normalize` would fold them to one.
  const root = slashed.startsWith('//') && !slashed.startsWith('///') ? '/' : '';
  const full = root + posix.normalize(slashed);
  return full.length > 1 ? full.replace(/\/$/, '') : full;
}
