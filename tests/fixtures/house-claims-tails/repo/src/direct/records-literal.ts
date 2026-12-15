export async function fetchLimitedRecords(id: string): Promise<unknown> {
  let url = `/v3/sessions/${id}/records`;
  url += "?limit=10";
  const response = await fetch(url, { method: "GET" });
  return response.json();
}
