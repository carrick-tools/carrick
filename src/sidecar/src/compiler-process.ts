/**
 * The compiler the engine asks, when that compiler is a process of its own.
 *
 * Under the compiler layer (`ts7/`) the `typescript` package is answered by a
 * native process, which can crash or stop answering. Every program, type and
 * symbol of the engine lives in that process, so one question cannot be put
 * again to a new one: the request it belongs to is answered again, from the
 * start, once. A request the compiler stops on twice is answered with an
 * error that says so, and the scanner leaves its sites unread.
 *
 * Nothing registers here where TypeScript 6 runs in this process, and a
 * request is then answered as it always was.
 */

export interface CompilerProcess {
  /** Why the process is gone, or undefined while it answers. */
  stopped(): string | undefined;
  /** Forget the process that is gone; the next question starts another. */
  restart(): void;
}

let compiler: CompilerProcess | undefined;

export function registerCompilerProcess(process: CompilerProcess): void {
  compiler = process;
}

/** Why the compiler is gone, or undefined: an answer given since then is not one to keep. */
export function compilerStopped(): string | undefined {
  return compiler?.stopped();
}

export interface Answering<T> {
  /** Answer the request. It may throw the compiler's failure or swallow it, so neither is read for one. */
  answer: () => T;
  /** Drop everything built over the compiler that is gone, and build again what earlier requests asked for. */
  rebuild: () => void;
  /** The answer when the compiler stopped both times. */
  failed: (reason: string) => T;
  log: (message: string) => void;
}

/** One turn for each time the request is to be answered: once, and once more when the compiler stopped on it. */
function* turns({ rebuild, log }: Pick<Answering<unknown>, 'rebuild' | 'log'>): Generator<void> {
  const startAgain = (next: string) => {
    log(`The compiler stopped (${compilerStopped()}); ${next}`);
    compiler?.restart();
    rebuild();
  };
  // One that stopped after the last answer took that request's programs with it.
  if (compilerStopped()) startAgain('starting it again');
  yield;
  if (!compilerStopped()) return;
  startAgain('asking this request once more');
  yield;
}

const gaveUp = () => `the compiler stopped twice on this request: ${compilerStopped()}`;

/**
 * The `code` an error frame carries when the compiler stopped twice on its
 * request: the scanner reads this, never the words beside it, and saves the
 * request's sites unread with the reason of the same name.
 */
export const COMPILER_STOPPED = 'compiler_stopped';

/** What {@link Answering.failed} throws where a request's answer is written elsewhere (check_v2). */
export class CompilerStoppedError extends Error {
  readonly code = COMPILER_STOPPED;
}

/** The answer to one request, put to a new compiler once when the compiler stopped on it. */
export function answerThroughStops<T>(request: Answering<T>): T {
  let answer!: T;
  for (const _ of turns(request)) {
    try {
      answer = request.answer();
    } catch (error) {
      if (!compilerStopped()) throw error;
    }
  }
  return compilerStopped() ? request.failed(gaveUp()) : answer;
}

/** {@link answerThroughStops} for a request answered over time. */
export async function answerThroughStopsAsync<T>(
  request: Pick<Answering<Promise<T>>, 'answer' | 'rebuild' | 'log'> & Pick<Answering<T>, 'failed'>
): Promise<T> {
  let answer!: T;
  for (const _ of turns(request)) {
    try {
      answer = await request.answer();
    } catch (error) {
      if (!compilerStopped()) throw error;
    }
  }
  return compilerStopped() ? request.failed(gaveUp()) : answer;
}
