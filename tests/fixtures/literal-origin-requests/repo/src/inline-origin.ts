import { http } from '@fixture/http';
export function postBook(book: number) { return http.post(`https://books.example.com/api/v1/${book}/entries`, null); }
export function postRoot(book: number) { return http.post(`https://books.example.com/${book}`, null); }
