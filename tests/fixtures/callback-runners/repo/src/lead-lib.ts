import { http } from '@fixture/http';
export function f() {
  return ['/p/ll'].map((p) =>
    http.post(p, null));
}
