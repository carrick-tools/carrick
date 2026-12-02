import { http } from '@fixture/http';
function run(fn: (p: string) => unknown) {
  fn('/p/tw-1');
  return fn('/p/tw-2');
}
export function f() {
  return run((p) =>
    http.post(p, null));
}
