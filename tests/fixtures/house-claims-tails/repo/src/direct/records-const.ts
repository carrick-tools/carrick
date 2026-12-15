const base = process.env.RECORDS_API_URL;

export async function fetchArchivedRecords(id: string, io: string, qs: URLSearchParams): Promise<unknown> {
  const url = `${base}/v1/archive/${encodeURIComponent(id)}/${io}/records${
    qs.toString() ? `?${qs.toString()}` : ""
  }`;
  const response = await fetch(url, { method: "GET" });
  return response.json();
}
