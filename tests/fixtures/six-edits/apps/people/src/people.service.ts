import axios from "axios";
import type { Person } from "./person";

const ORDER_SERVICE_URL = process.env.ORDER_SERVICE_URL || "http://localhost:3002";

export interface PlacedOrder {
  id: string;
  personId: number;
  total: number;
}

export class PeopleService {
  private readonly people: Person[] = [{ id: 1, name: "Ada" }];

  findAll(): Person[] {
    return this.people;
  }

  findById(id: number): Person | undefined {
    return this.people.find((person) => person.id === id);
  }

  async ordersOf(id: number): Promise<PlacedOrder[]> {
    const response = await axios.get<PlacedOrder[]>(`${ORDER_SERVICE_URL}/api/orders`);
    return response.data.filter((order) => order.personId === id);
  }
}
