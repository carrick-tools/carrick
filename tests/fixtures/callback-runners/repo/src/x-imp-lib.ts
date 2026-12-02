import { http } from '@fixture/http';
export function postA(p: string) { return http.post(p, null); }
export function postB(p: string) { return http.post(p + '/b', null); }
