import { http } from '@fixture/http';
function postA(p: string) { return http.post(p, null); }
function postB(p: string) { return http.post(p + '/b', null); }
function run(deps: { go: (p: string) => unknown }, path: string) { return deps.go(path); }
export function f() { return run({ go: postA }, '/p/ob-a'); }
export function g() { return run({ go: postB }, '/p/ob-c'); }
