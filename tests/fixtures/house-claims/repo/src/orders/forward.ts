import { hosted } from "../net/hosted";

export async function forward(path: string): Promise<void> {
  await hosted(path);
}
