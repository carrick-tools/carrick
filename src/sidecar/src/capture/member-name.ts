/**
 * A member's place in a path, written the same way on every scan
 * (carrick#1766).
 *
 * A member keyed by a unique symbol (`[Symbol.iterator]`, or a user's
 * `const KEY: unique symbol`) has no name of its own. The checker escapes it as
 * `__@<description>@<symbol id>`, and the id counts the symbols the process
 * made before this one, so it differs between two scans of one tree and a
 * stored sentence naming it changed on every scan. The checker prints such a
 * member from its key instead, `[Symbol.iterator]`, which is how the source
 * writes it.
 *
 * Every other member keeps its name. A string key that starts with `__` is
 * escaped with one more underscore, so it never reads as symbol-keyed here, and
 * `symbolToString` would quote a key such as `content-type`, changing text that
 * is already stable.
 */

import type { Asks, ReadSymbol, TypeReader } from './type-reader.js';

/** `parent.name`, or `parent[KEY]` for a member keyed by a unique symbol. */
export function* memberPath(parent: string, member: ReadSymbol, types: TypeReader): Asks<string> {
  const key = yield* types.symbolKey(member);
  if (key !== undefined) return `${parent}${key}`;
  return parent === '' ? member.name : `${parent}.${member.name}`;
}
