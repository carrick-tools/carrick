import { http } from '@fixture/http';
function run(deps: { go: (p: string) => unknown }) {
  return deps.go('/p/lo');
}
export function f() {
  return run({ go: (p: string) =>
    http.post(p, null) });
}
