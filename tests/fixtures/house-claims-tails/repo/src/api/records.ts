import { send } from "../net/send";

const base = process.env.RECORDS_API_URL;

export async function listRecords(id: string, io: string, qs: URLSearchParams): Promise<unknown> {
  let url = `${base}/v1/sessions/${encodeURIComponent(id)}/${io}/records`;
  url += qs.toString() ? `?${qs.toString()}` : "";
  return send("Records", url, { method: "GET" });
}
