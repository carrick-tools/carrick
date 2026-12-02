import { bus } from '@fixture/queue';
function run(fn: (t: string) => unknown) {
  return fn('cbq.lit');
}
export function f() {
  return run((t) => bus.publish(t, { a: 1 }));
}
