import { Wrapped } from "../net/wrapped";
import { DirectTransport, MemoryTransport } from "../net/transport";

const wrapped = new Wrapped(
  process.env.WRAPPED_IN_MEMORY ? new MemoryTransport() : new DirectTransport(),
);

export async function readWrapped(): Promise<void> {
  await wrapped.a("/wrapped/a");
  await wrapped.b("/wrapped/b");
}
