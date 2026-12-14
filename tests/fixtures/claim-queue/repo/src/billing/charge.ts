import { audit } from "../net/clients";

export async function charge(amount: number): Promise<void> {
  await audit.post("billing", { amount });
}
