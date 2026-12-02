import { http } from '@fixture/http';
function post(p: string) { return http.post(p, null); }
function run(fn: (p: string) => unknown) { return fn('/p/nl'); }
export function f() { return run(post); }
