import { http } from '@fixture/http';
const kept: Array<(p: string) => unknown> = [];
function run(fn: (p: string) => unknown) {
  kept.push(fn);
}
export function f() {
  return run((p) =>
    http.post(p, null));
}
