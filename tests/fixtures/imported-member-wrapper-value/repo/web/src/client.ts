import { request, send, type Shape } from '@fixture/send';
import type { Item, OrderBody, Receipt, Result, ShopApi } from './types';

const ItemsShape: Shape<Item[]> = { parse: (value) => value as Item[] };
const ReceiptShape: Shape<Receipt> = { parse: (value) => value as Receipt };

export class ShopClient implements ShopApi {
  async listItems(): Promise<Result<Item[]>> {
    try {
      const items = await send(ItemsShape, '/v1/items', { method: 'GET', headers: { accept: 'json' } });
      return { success: true, data: items };
    } catch (error) {
      return { success: false, error: String(error) };
    }
  }

  async placeOrder(order: OrderBody): Promise<Receipt> {
    return send(ReceiptShape, '/v1/orders', { method: 'POST', body: order });
  }

  async fetchItems(): Promise<Item[]> {
    const res = await fetch('/v1/items', { headers: { accept: 'json' } });
    return res.json();
  }

  async readItems(): Promise<unknown> {
    const reply = await request('/v1/items', { method: 'GET' });
    return reply.json();
  }
}

export function createShopClient(): ShopApi {
  return new ShopClient();
}
