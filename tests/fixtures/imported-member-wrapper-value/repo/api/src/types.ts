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
