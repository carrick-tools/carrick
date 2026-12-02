import { Live } from '@fixture/live-wire';
const live = new Live('wss://live.example/ws');
function run(fn: (e: string) => unknown) {
  return fn('cbs.lit');
}
export function f() {
  return run((e) => live.emit(e, { a: 1 }));
}
