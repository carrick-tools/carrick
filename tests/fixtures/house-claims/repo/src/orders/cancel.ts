import { audit } from "../net/clients";

export async function cancelOrder(id: string): Promise<void> {
  await audit.post(`orders/${id}/cancel`, { id });
}
