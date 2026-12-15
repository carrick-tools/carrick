export async function fetchRelativeZones(opts?: { excludeUtc?: boolean }): Promise<unknown> {
  const response = await fetch(`/api/v2/timezones${opts?.excludeUtc === true ? "?excludeUtc=true" : ""}`, { method: "GET" });
  return response.json();
}
