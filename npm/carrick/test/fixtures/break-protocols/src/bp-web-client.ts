export type Order = { id: string; total: number };

export async function loadOrder(id: string): Promise<Order> {
  const res = await fetch(`/orders/${id}`);
  return (await res.json()) as Order;
}
