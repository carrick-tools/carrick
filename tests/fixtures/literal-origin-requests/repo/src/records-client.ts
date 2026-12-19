import { RECORDS_ORIGIN } from './origins';
const LINE_FIELDS = 'id,sku,qty';
async function storeGet<T>(token: string, path: string): Promise<T> {
  const url = `${RECORDS_ORIGIN}${path}`;
  const response = await fetch(url, { headers: { Authorization: `Bearer ${token}` } });
  if (!response.ok) throw new Error(`GET ${path}: ${response.status}`);
  return (await response.json()) as T;
}
async function getOrNull<T>(token: string, path: string): Promise<T | null> {
  try {
    return await storeGet<T>(token, path);
  } catch {
    return null;
  }
}
async function linesOf<T>(token: string, shop: number, collection: string, id: string, select: string): Promise<T[]> {
  const filter = encodeURIComponent(`id eq '${id}'`);
  const path = `/api/${shop}/${collection}?filter=${filter}&select=${select}`;
  const data = await getOrNull<{ items: T[] }>(token, path);
  if (!data) return [];
  return data.items;
}
export async function orderWithLines(token: string, shop: number, id: string) {
  const order = await getOrNull<{ id: string }>(token, `/api/${shop}/orders/${id}`);
  if (!order) return null;
  const lines = await linesOf<unknown>(
    token,
    shop,
    'order-lines',
    id,
    LINE_FIELDS,
  );
  return { order, lines };
}
