import { send } from "../net/send";

export async function listRelativeZones(opts?: { excludeUtc?: boolean }): Promise<unknown> {
  return send("Zones", `/api/v2/timezones${opts?.excludeUtc === true ? "?excludeUtc=true" : ""}`, { method: "GET" });
}
