import { http } from '@fixture/http';
const BASE = process.env.REPORTS_URL ?? 'https://reports.example.com';
async function reportsGet(token: string, path: string) {
  const url = `${BASE}${path}`;
  const send = () => http.post(url, { token });
  return send();
}
export function fetchReport(token: string, report: number) { return reportsGet(token, `/api/v1/${report}/summary`); }
