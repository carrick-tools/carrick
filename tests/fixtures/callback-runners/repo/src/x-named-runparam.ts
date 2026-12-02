import { http } from '@fixture/http';
function post(p: string) { return http.post(p, null); }
function run(fn: (p: string) => unknown, path: string) { return fn(path); }
export function f() { return run(post, '/p/nr-1'); }
