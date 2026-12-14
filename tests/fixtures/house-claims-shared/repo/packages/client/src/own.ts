import { readFileSync } from "fs";
import { sendTo } from "./send";

export async function sendOwn(): Promise<void> {
  const target = JSON.parse(readFileSync("own.json", "utf8"));
  await sendTo(target.url);
}
