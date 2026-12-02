import { http } from '@fixture/http';
function postA(p: string) { return http.post(p, null); }
function run(fn: (p: string) => unknown, path: string) { return fn(path); }
function outer(fn: (p: string) => unknown, p: string) { return run(fn, p); }
export function f() { return outer(postA, '/p/po-a'); }
