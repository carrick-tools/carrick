import { Live } from '@fixture/live-wire';
const live = new Live('wss://live.example/ws');
function send(e: string) { return live.emit(e, { a: 1 }); }
function run(fn: (e: string) => unknown) {
  return fn('ns.lit');
}
export function f() {
  return run(send);
}
