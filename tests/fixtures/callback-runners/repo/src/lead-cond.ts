import { http } from '@fixture/http';
function run(fn: (p: string) => unknown) {
  return fn('/p/lc');
}
export function f(c: boolean) {
  return run(c ? (p: string) => http.post(p, null)
    : (p: string) => http.post(p + '/x', null));
}
