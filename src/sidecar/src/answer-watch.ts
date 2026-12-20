/**
 * The pipe to a native compiler's `--api` process, and the watch that ends a
 * process that stops answering. Shared by the compat judge's walk
 * (`capture/type-reader.ts`) and the compiler layer (`ts7/`).
 *
 * Node builtins only, as `native-compiler.ts`.
 */

import type { ChildProcess } from 'node:child_process';
import { Worker } from 'node:worker_threads';

/** The pipe to the native compiler. Not in the API's typings; a release that
 * moves it fails here at the first call, not at the first hang. */
export interface NativeChannel {
  child: ChildProcess;
  requestSync(method: string, payload: string): string;
  requestBinarySync(method: string, payload: Uint8Array): Uint8Array;
}

export interface AnswerWatch {
  timedOut(): boolean;
  stop(): void;
}

/** The slots of the memory the watch shares with its thread. */
const STEPS = 0;
const STOPPED = 1;
const TIMED_OUT = 2;

/** The pipe under an API session. */
export function channelOf(session: unknown): NativeChannel {
  return (session as { client: { channel: NativeChannel } }).client.channel;
}

/**
 * Kill the compiler when a question has waited `limitMs` for its answer (and
 * less than twice that). A request blocks this thread in a read of the pipe,
 * where no timer of its own can fire, so another thread watches; the kill
 * closes the pipe and the blocked request throws. A question steps the count
 * once when it is put and once when it ends, so an odd count is an open
 * question, and a process nothing is asked of is never ended. (A question
 * asked from inside a callback steps it twice and leaves it odd.)
 */
export function watchAnswers(channel: NativeChannel, limitMs: number): AnswerWatch {
  const shared = new Int32Array(new SharedArrayBuffer(3 * Int32Array.BYTES_PER_ELEMENT));
  for (const name of ['requestSync', 'requestBinarySync'] as const) {
    const ask = channel[name].bind(channel) as (...args: unknown[]) => never;
    channel[name] = (...args: unknown[]) => {
      Atomics.add(shared, STEPS, 1);
      try {
        return ask(...args);
      } finally {
        Atomics.add(shared, STEPS, 1);
      }
    };
  }
  const thread = new Worker(
    `const { workerData: { shared, pid, limitMs } } = process.getBuiltinModule('node:worker_threads');
    let seen;
    do {
      seen = Atomics.load(shared, ${STEPS});
      if (Atomics.wait(shared, ${STOPPED}, 0, limitMs) !== 'timed-out') process.exit();
    } while (Atomics.load(shared, ${STEPS}) !== seen || seen % 2 === 0);
    Atomics.store(shared, ${TIMED_OUT}, 1);
    process.kill(pid, 'SIGKILL');`,
    { eval: true, workerData: { shared, pid: channel.child.pid, limitMs } }
  );
  thread.unref();
  return {
    timedOut: () => Atomics.load(shared, TIMED_OUT) === 1,
    stop: () => {
      Atomics.store(shared, STOPPED, 1);
      Atomics.notify(shared, STOPPED);
    },
  };
}
