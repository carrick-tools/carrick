import { http } from '@fixture/http';
function run(fn: () => unknown) { return fn(); }
export function f(base: string) { return run(() => http.post(base, null)); }
export function g() { return f('/p/outer'); }
