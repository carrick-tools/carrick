/**
 * The native compiler's process, and the one place the layer reaches it.
 *
 * The executable is the one the compat judge runs (`native-compiler.ts`):
 * TypeScript 7 or tsrs, by what the package installed. Both speak the same
 * `--api`, so nothing in the layer asks which one it is.
 *
 * Three ways a question can fail, kept apart:
 * - the compiler refuses it (it recovered from a fault of its own and still
 *   answers): put once more, then the error reaches whoever asked, for that
 *   question alone;
 * - the process died, or
 * - it did not answer in time and was ended: every later question fails at
 *   once until `restart`, because every program is gone. The request loop
 *   starts it again (`compiler-process.ts`).
 */

import { createRequire } from 'node:module';
import * as fs from 'node:fs';
import * as path from 'node:path';
import type * as native from 'typescript-native/sync';
import { channelOf, watchAnswers, type AnswerWatch } from '../answer-watch.js';
import { registerCompilerProcess } from '../compiler-process.js';
import { NO_NATIVE_COMPILER, manifestIn, nativeCompiler, sidecarRoot } from '../native-compiler.js';
import { normalized } from './paths.js';

const installed = nativeCompiler();
if (!installed?.api) {
  // The one line the scanner shows for it (`compiler layer:` lines reach its log at info); the throw stops the engine.
  console.error(`[sidecar] compiler layer: ${NO_NATIVE_COMPILER}`);
  throw new Error(NO_NATIVE_COMPILER);
}

/** The compiler's version: the executable's, which is also its API's. */
export const version: string = installed.version;

/**
 * The folder the compiler names its library files (`lib.*.d.ts`) by: beside its
 * executable, where it looks for them. It finds itself by its real path, and an
 * install may link to that. Every program names them there, and reads them from
 * the engine's own folder (`libraryLink`), not from the files it came with.
 */
export const libraryFolder: string = normalized(path.dirname(fs.realpathSync.native(installed.executable)));

/**
 * The library files the compiler reads: the engine's own `lib/`
 * (`scripts/lay-library.mjs`), whichever compiler runs. A row names a library
 * declaration by its line, the library check returns that line, and the
 * library store keys its answers by the files' version, so every compiler the
 * engine runs reads one set. The folder's `package.json` names that version.
 */
export const ownLibrary: string = normalized(path.join(sidecarRoot(), 'lib'));

/** The version of those files, which is what the engine states as the compiler's: the library store keys its answers by it. */
export const libraryVersion: string = (() => {
  const stated = manifestIn(ownLibrary)?.version;
  if (!stated || !fs.existsSync(path.join(ownLibrary, 'lib.d.ts'))) {
    throw new Error(`The engine's library files are missing from ${ownLibrary}. Build the engine again.`);
  }
  return stated;
})();

/**
 * What every snapshot is made over: the compiler's library folder linked to
 * the engine's own, which it reads from disk itself. Given as the files'
 * texts instead, every program carries 4.8 MB through the pipe and is built
 * about twice as slowly (30 small programs: 520 ms against 200 ms).
 */
export const libraryLink = { kind: 'layer', files: {}, symlinks: { [libraryFolder]: { target: ownLibrary, host: true } } } as const;

/** A module of the compiler's own JavaScript API, loaded from the installed package. */
export function apiModule<T = any>(file: string): T {
  return createRequire(path.join(installed!.api!, 'package.json'))(`./dist/${file}`) as T;
}

const { API } = apiModule<typeof native>('api/sync/api.js');

/** How long one question may take. Two tries of a hung one fit in the scanner's 900 s read deadline. */
const ANSWER_LIMIT_MS = Number(process.env.CARRICK_COMPILER_ANSWER_LIMIT_MS) || 180_000;

export class CompilerStopped extends Error {}

/** What the layer asked, for the log and the tests. */
export const asked = { starts: 0, requests: 0, refused: 0 };

/** How one program's files are read: `serverFS.useOS` of the API for a file the compiler is to read itself. */
export interface FileCallbacks {
  readFile(name: string): any;
  fileExists(name: string): any;
  directoryExists(name: string): any;
  realpath(name: string): any;
}
const { serverFS } = apiModule('api/fs.js');
let reading: FileCallbacks | undefined;
/** Ask what reads files, with `files` to read them by. No other question reads any but the disk's. */
export function readingThrough<T>(files: FileCallbacks, ask: () => T): T {
  const outer = reading;
  reading = files;
  try {
    return ask();
  } finally {
    reading = outer;
  }
}
const through = (name: keyof FileCallbacks) => (file: string) => (reading ? reading[name](file) : serverFS.useOS);

/** A name in the compiler's own library folder, which no program made over `libraryLink` reads. */
const inCompilerLibrary = (name: string): boolean => path.posix.dirname(name) === libraryFolder && /^lib(\..+)?\.d\.ts$/.test(path.posix.basename(name));
/**
 * A file of the engine's library folder is read from disk by the compiler. One
 * of the compiler's own is an error: its text is not the one every row names.
 */
const library =
  (name: keyof FileCallbacks) =>
  (given: string): any => {
    const file = normalized(given);
    if (file.startsWith(`${ownLibrary}/`)) return serverFS.useOS;
    if (inCompilerLibrary(file)) return serverFS.error;
    return through(name)(given);
  };
const callbacks = {
  readFile: library('readFile'),
  fileExists: library('fileExists'),
  directoryExists: through('directoryExists'),
  realpath: library('realpath'),
  getAccessibleEntries: serverFS.useOS,
  stat: serverFS.useOS,
  writeFile: serverFS.useOS,
  removeFile: serverFS.useOS,
};

let session: native.API | undefined;
let watch: AnswerWatch | undefined;
let stopped: string | undefined;

/** The running compiler, started by the first question. */
export function compiler(): native.API {
  if (stopped) throw new CompilerStopped(stopped);
  if (session) return session;
  const started = new API({ tsserverPath: installed!.executable, fs: callbacks as any });
  const channel = channelOf(started);
  watch = watchAnswers(channel, ANSWER_LIMIT_MS);
  /** An object of a compiler since replaced asks one that is gone, and says nothing about the one that runs. */
  const replaced = () => session !== started;
  const answers = () => {
    try {
      channel.requestSync('echo', '');
      return true;
    } catch {
      return false;
    }
  };
  for (const name of ['requestSync', 'requestBinarySync'] as const) {
    const put = channel[name].bind(channel) as (method: string, payload: any) => any;
    channel[name] = (method: string, payload: any) => {
      if (stopped) throw new CompilerStopped(stopped);
      if (replaced()) throw new CompilerStopped(`${method} was put to a compiler that has been replaced`);
      // The probe of a process that failed: its failure is its answer.
      if (method === 'echo') return put(method, payload);
      asked.requests += 1;
      for (let tries = 1; ; tries += 1) {
        try {
          return put(method, payload);
        } catch (error) {
          if (!answers()) {
            const why = error instanceof Error ? error.message.split('\n')[0] : String(error);
            stopped = watch?.timedOut() ? `no answer to ${method} within ${ANSWER_LIMIT_MS / 1000} s` : `${method}: ${why}`;
            throw new CompilerStopped(stopped);
          }
          asked.refused += 1;
          if (tries === 2) throw error;
        }
      }
    };
  }
  asked.starts += 1;
  session = started;
  console.error(`[sidecar] compiler layer: ${installed!.name} ${version} at ${installed!.executable}`);
  return session;
}

function end(): void {
  watch?.stop();
  try {
    session?.close();
  } catch {
    // A dead child cannot take the goodbye.
  }
  session = undefined;
  watch = undefined;
}

registerCompilerProcess({
  stopped: () => stopped,
  restart: () => {
    end();
    stopped = undefined;
  },
});

/** A value made once for the running compiler, and again for the next: its handles die with the process. */
export function perCompiler<T>(make: (api: native.API) => T): () => T {
  const made = new WeakMap<native.API, { value: T }>();
  return () => {
    const api = compiler();
    let kept = made.get(api);
    if (!kept) made.set(api, (kept = { value: make(api) }));
    return kept.value;
  };
}
