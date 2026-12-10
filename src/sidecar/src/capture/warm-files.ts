/**
 * The parsed and bound source files a capture's analysis program is built
 * from, kept between a `warm_capture` request and the `capture_v2` that
 * follows it in the same process.
 *
 * Building the program the anchors are read in is parse, bind and module
 * resolution over the service's whole import closure. The driver asks for it
 * while the service's types are still being resolved in another process, so
 * the capture that follows finds every file already read. The files are
 * shared through `sharingHost`, as the backfill's programs share theirs, and
 * only between programs built under the same options (every option, not a
 * subset): the program a warmed host builds is the one a cold build does.
 *
 * Held for the analysis program only: `captureStub` forgets them once its
 * anchors are read, before the declaration emit builds its own program.
 */
import ts from 'typescript';

type Parsed = Map<string, ts.SourceFile | undefined>;

/** Parsed files by the options they were parsed under. */
const kept = new Map<string, Parsed>();

/** What a set of program options is called here: all of them, in a fixed order. */
function warmKeyOf(options: ts.CompilerOptions): string {
  const ordered: Record<string, unknown> = {};
  for (const name of Object.keys(options).sort()) ordered[name] = options[name];
  return JSON.stringify(ordered);
}

/** The files a program under `options` shares: made empty on `create`, else only when kept. */
export function warmFilesFor(options: ts.CompilerOptions, create: boolean): Parsed | undefined {
  const key = warmKeyOf(options);
  let files = kept.get(key);
  if (!files && create) {
    files = new Map();
    kept.set(key, files);
  }
  return files;
}

/** How many files are kept. */
export function warmFilesKept(): number {
  let count = 0;
  for (const files of kept.values()) count += files.size;
  return count;
}

export function forgetWarmFiles(): void {
  kept.clear();
}
