import { hub } from "../net/hub";

export async function hubZones(opts?: { excludeUtc?: boolean }): Promise<unknown> {
  return hub.get(`/api/v7/timezones${opts?.excludeUtc === true ? "?excludeUtc=true" : ""}`);
}

export async function hubArchive(id: string, qs: URLSearchParams): Promise<unknown> {
  const path = `/api/v7/archive/${id}/records${qs.toString() ? `?${qs.toString()}` : ""}`;
  return hub.get(path);
}

export async function hubItems(all: boolean): Promise<unknown> {
  return hub.get(`/api/v7/items${all ? "/all" : ""}`);
}
