import { http } from '@fixture/http';
function run(fn: (p: string) => unknown, path: string) {
  return fn(path);
}
export function f() {
  return run((p) =>
    http.post(p, null), '/p/c2-a');
}
export function g() {
  return run((p) =>
    http.post(p + '/b', null), '/p/c2-c');
}
