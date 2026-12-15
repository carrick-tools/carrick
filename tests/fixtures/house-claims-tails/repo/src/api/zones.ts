import { send } from "../net/send";

const base = process.env.ZONES_API_URL;

export async function listZones(opts?: { excludeUtc?: boolean }): Promise<unknown> {
  return send("Zones", `${base}/api/v1/timezones${opts?.excludeUtc === true ? "?excludeUtc=true" : ""}`, { method: "GET" });
}
