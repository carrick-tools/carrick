import { http } from '@fixture/http';
const args: [string] = ['/p/ls'];
function run(fn: (p: string) => unknown) {
  return fn(...args);
}
export function f() {
  return run((p) =>
    http.post(p, null));
}
