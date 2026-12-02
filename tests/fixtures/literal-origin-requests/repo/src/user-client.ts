import { http } from '@fixture/http';
export function saveUser(id: string) { return http.post(`http://user-service:3001/users/${id}`, null); }
