import { postA, postB } from './x-imp-lib';
function run(fn: (p: string) => unknown, path: string) { return fn(path); }
export function f() { return run(postA, '/p/im-a'); }
export function g() { return run(postB, '/p/im-c'); }
