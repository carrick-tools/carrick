import { Controller, Get } from "./framework";
import { PeopleService, type PlacedOrder } from "./people.service";
import type { PeopleResponse, Person } from "./person";

@Controller("api/people")
export class PeopleController {
  constructor(private readonly people: PeopleService) {}

  @Get()
  list(): PeopleResponse {
    const data = this.people.findAll();

    const response: PeopleResponse = {
      success: true,
      data,
      count: data.length,
    };

    return response;
  }

  @Get(":id")
  one(id: string): Person {
    const person = this.people.findById(Number(id));
    if (!person) throw new Error("no such person");
    return person;
  }

  @Get(":id/orders")
  orders(id: string): Promise<PlacedOrder[]> {
    return this.people.ordersOf(Number(id));
  }
}
