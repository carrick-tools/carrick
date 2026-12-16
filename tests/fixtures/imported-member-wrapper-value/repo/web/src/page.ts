import { createShopClient } from './client';
import type { Item, Result } from './types';

export async function showItems(): Promise<Result<Item[]>> {
  return await createShopClient().listItems();
}

export async function buy(item: string): Promise<number> {
  const receipt = await createShopClient().placeOrder({ item });
  return receipt.total;
}
