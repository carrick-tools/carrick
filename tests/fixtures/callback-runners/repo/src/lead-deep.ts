import { http } from '@fixture/http';
function run(fn: (p: string) => unknown) {
  return fn('/p/ld');
}
export function f() {
  return run((p) => [p].map((q) =>
    http.post(q, null)));
}
