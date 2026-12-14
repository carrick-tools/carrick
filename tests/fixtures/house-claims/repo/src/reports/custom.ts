import { readFileSync } from "fs";
import { sendTo } from "../net/send";

export async function sendCustom(): Promise<void> {
  const target = JSON.parse(readFileSync("target.json", "utf8"));
  await sendTo(target.url);
}
