import { send, type Shape } from '@fixture/send';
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
}

export function createShopClient(): ShopApi {
  return new ShopClient();
}
