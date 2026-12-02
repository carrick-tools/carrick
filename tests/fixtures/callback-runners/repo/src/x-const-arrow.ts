import { http } from '@fixture/http';
const postA = (p: string) => http.post(p, null);
const postB = (p: string) => http.post(p + '/b', null);
function run(fn: (p: string) => unknown, path: string) { return fn(path); }
export function f() { return run(postA, '/p/ca-a'); }
export function g() { return run(postB, '/p/ca-c'); }
