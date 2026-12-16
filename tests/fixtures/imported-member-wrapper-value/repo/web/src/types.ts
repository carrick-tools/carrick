export interface Item {
  id: string;
  label: string;
}

export interface OrderBody {
  item: string;
}

export interface Receipt {
  id: string;
  total: number;
}

export type Result<T> = { success: true; data: T } | { success: false; error: string };

export interface ShopApi {
  listItems(): Promise<Result<Item[]>>;
  placeOrder(order: OrderBody): Promise<Receipt>;
  fetchItems(): Promise<Item[]>;
  readItems(): Promise<unknown>;
}
