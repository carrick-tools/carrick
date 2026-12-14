import { sendTo } from "../net/send";

export async function sendDaily(): Promise<void> {
  await sendTo("/reports/daily");
}
