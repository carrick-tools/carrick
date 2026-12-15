const base = process.env.ZONES_API_URL;

export async function fetchZones(opts?: { excludeUtc?: boolean }): Promise<unknown> {
  const response = await fetch(`${base}/api/v1/timezones${opts?.excludeUtc === true ? "?excludeUtc=true" : ""}`, { method: "GET" });
  return response.json();
}
