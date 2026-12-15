import { send } from "../net/send";

const base = process.env.RECORDS_API_URL;

export async function listArchivedRecords(id: string, io: string, qs: URLSearchParams): Promise<unknown> {
  const url = `${base}/v1/archive/${encodeURIComponent(id)}/${io}/records${
    qs.toString() ? `?${qs.toString()}` : ""
  }`;
  return send("Records", url, { method: "GET" });
}
