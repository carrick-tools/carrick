import { audit } from "../net/clients";

export async function placeOrder(orderId: string): Promise<void> {
  await audit.post("orders", { orderId });
}
