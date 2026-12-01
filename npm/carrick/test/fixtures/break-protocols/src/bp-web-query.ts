export type OrderQuery = { order: { id: string; total: number } | null };

export const ORDER_QUERY = `query Order($id: ID!) { order(id: $id) { id total } }`;

export async function queryOrder(request: (q: string) => Promise<unknown>): Promise<OrderQuery> {
  return (await request(ORDER_QUERY)) as OrderQuery;
}
