import { Live } from '@fixture/live-wire';
const live = new Live('wss://live.example/ws');
function sendA(e: string) { return live.emit(e, { a: 1 }); }
function sendB(e: string) { return live.emit(e + '.b', { a: 1 }); }
function run(fn: (e: string) => unknown, ev: string) { return fn(ev); }
export function f() { return run(sendA, 'ts.a'); }
export function g() { return run(sendB, 'ts.c'); }
