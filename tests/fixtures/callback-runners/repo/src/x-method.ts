import { http } from '@fixture/http';
class Api {
  static postA(p: string) { return http.post(p, null); }
  static postB(p: string) { return http.post(p + '/b', null); }
}
function run(fn: (p: string) => unknown, path: string) { return fn(path); }
export function f() { return run(Api.postA, '/p/me-a'); }
export function g() { return run(Api.postB, '/p/me-c'); }
