import { wrapFetch } from "./fetch";

const Ack = { parse: (input: unknown) => input as { accepted: boolean } };

// The body is written in the options the helper is handed.
export function startJob(jobKey: string) {
  return wrapFetch(Ack, "/api/v1/starts", { method: "POST", body: JSON.stringify({ jobKey }) });
}

// Options that write no body.
export function pingJob() {
  return wrapFetch(Ack, "/api/v1/pings", { method: "POST", headers: { "x-ping": "1" } });
}

// A spread after the body may overwrite it.
export function resendJob(init: RequestInit, jobKey: string) {
  return wrapFetch(Ack, "/api/v1/resends", { body: JSON.stringify({ jobKey }), ...init, method: "POST" });
}
