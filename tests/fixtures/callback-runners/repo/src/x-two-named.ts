import { http } from '@fixture/http';
function postA(p: string) { return http.post(p, null); }
function postB(p: string) { return http.post(p + '/b', null); }
function run(fn: (p: string) => unknown, path: string) { return fn(path); }
export function f() { return run(postA, '/p/x-a'); }
export function g() { return run(postB, '/p/x-c'); }
