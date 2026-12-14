import { hosted } from "../net/hosted";

export async function sendHosted(): Promise<void> {
  await hosted("/reports/hosted");
}
