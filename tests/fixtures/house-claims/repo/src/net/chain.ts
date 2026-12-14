import { audit } from "./clients";

export function auditOrders(body: unknown): Promise<void> {
  return audit.post("orders", body);
}
