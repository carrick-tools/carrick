import { readFileSync } from "fs";
import { sendTo } from "@fixture/client";

export async function sendCustom(): Promise<void> {
  const target = JSON.parse(readFileSync("target.json", "utf8"));
  await sendTo(target.url);
}
