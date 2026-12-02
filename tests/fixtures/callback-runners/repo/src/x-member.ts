import { http } from '@fixture/http';
function postA(p: string) { return http.post(p, null); }
function postB(p: string) { return http.post(p + '/b', null); }
const deps = { postA, postB };
function run(fn: (p: string) => unknown, path: string) { return fn(path); }
export function f() { return run(deps.postA, '/p/nm-a'); }
export function g() { return run(deps.postB, '/p/nm-c'); }
