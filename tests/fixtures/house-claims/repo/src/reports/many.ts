import { readFileSync } from "fs";
import { request } from "../net/request";

const targets = JSON.parse(readFileSync("targets.json", "utf8"));

export async function sendMany(opts: RequestInit): Promise<void> {
  await request(targets.plain);
  await request(targets.posted, { method: "POST" });
  await request(targets.passed, opts);
  await request(targets.spread, { ...opts });
}
