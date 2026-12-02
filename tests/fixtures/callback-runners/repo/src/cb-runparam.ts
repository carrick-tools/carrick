import { http } from '@fixture/http';
function run(fn: (p: string) => unknown, path: string) {
  return fn(path);
}
export function f() {
  return run((p) =>
    http.post(p, null), '/p/cb-runparam');
}
