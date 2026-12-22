import { http } from '@fixture/http';
import { LEDGER_BASE_URL } from './ledger.types';
async function withRetry<T>(send: () => Promise<T>, context: { path: string }): Promise<T> {
  for (let attempt = 0; attempt < 3; attempt++) {
    try { return await send(); } catch { continue; }
  }
  throw new Error(context.path);
}
async function gatedPost(url: string, init: unknown) { await Promise.resolve(); return http.post(url, init); }
async function ledgerGet<T>(token: string, path: string): Promise<T> {
  const url = `${LEDGER_BASE_URL}${path}`;
  const send = () => gatedPost(url, { token });
  return withRetry(send, { path }) as Promise<T>;
}
export async function fetchJournals(token: string, book: number) {
  return ledgerGet<unknown[]>(token, `/api/v1/${book}/journals`);
}
export async function findAccountByCode(token: string, book: number, code: string) {
  return ledgerGet<unknown>(token, `/api/v1/${book}/accounts?code=${code}`);
}
