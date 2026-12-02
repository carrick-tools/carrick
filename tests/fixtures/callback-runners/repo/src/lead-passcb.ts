import { http } from '@fixture/http';
function run(fn: (p: string) => unknown, path: string) { return fn(path); }
function outer(fn: (p: string) => unknown, p: string) {
  return run(fn, p);
}
export function f() {
  return outer((p) =>
    http.post(p, null), '/p/lpc');
}
