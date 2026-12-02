import { http } from '@fixture/http';
function postA(p: string) { return http.post(p, null); }
function run(fn: (p: string) => unknown, path: string) { return fn(path); }
export function f() { return run(postA, '/p/ns-1'); }
export function g() { return run(postA, '/p/ns-2'); }
