import { Controller, Get } from "./framework";

export interface Order {
  id: string;
  personId: number;
  total: number;
}

@Controller("api/orders")
export class OrdersController {
  private readonly orders: Order[] = [];

  @Get()
  list(): Order[] {
    return this.orders;
  }
}
