import { readFileSync } from "fs";
import { sendTo } from "@fixture/client";

export async function sendHook(): Promise<void> {
  const settings = JSON.parse(readFileSync("hook.json", "utf8"));
  await sendTo(settings.hook);
}
