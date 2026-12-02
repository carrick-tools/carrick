import { http } from '@fixture/http';
function run(fn: (p: string) => unknown) {
  return fn('/m');
}
export function f(base: string) {
  return run((p) =>
    http.post(base + p, null));
}
export function g() { return f('/p/lm'); }
