import { http } from '@fixture/http';
function run(fn: () => unknown) {
  return fn();
}
export function f() {
  return run(() =>
    http.post('/p/cl', null));
}
