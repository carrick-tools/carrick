import axios from "axios";
import { Controller, Get } from "./framework";

export interface PeopleResponse {
  success?: boolean;
  data?: { id: number; name: string }[];
  count?: number;
}

export interface Order {
  id: string;
  total: number;
}

export interface Status {
  service: string;
  people: number;
  orders: number;
}

const PEOPLE_SERVICE_URL = process.env.PEOPLE_SERVICE_URL || "http://localhost:3001";
const ORDER_SERVICE_URL = process.env.ORDER_SERVICE_URL || "http://localhost:3002";

@Controller("api/notices")
export class NoticesController {
  @Get("status")
  async status(): Promise<Status> {
    const people = await axios.get<PeopleResponse>(`${PEOPLE_SERVICE_URL}/api/people`);
    const count = people.data.count || 0;

    const orders = await axios.get<Order[]>(`${ORDER_SERVICE_URL}/api/orders`);

    return { service: "notices", people: count, orders: orders.data.length };
  }

  @Get("ready")
  async ready(): Promise<boolean> {
    const answer = await fetch(`${ORDER_SERVICE_URL}/api/orders`);
    return answer.ok;
  }
}
