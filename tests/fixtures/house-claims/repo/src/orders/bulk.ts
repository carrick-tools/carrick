import { auditOrders } from "../net/chain";

export async function auditBulk(count: number): Promise<void> {
  await auditOrders({ count });
}
