import { http } from '@fixture/http';
export function saveProdUser(id: string) { return http.post(`http://users.prod/users/${id}`, null); }
