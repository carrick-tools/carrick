import { send } from "./send.js";

export type Shift = {
  id: string;
  openedAt: string;
};

export class ShiftsClient {
  constructor(private readonly baseUrl: string) {}

  readShift(shiftId: string): Promise<Shift> {
    const encoded = encodeURIComponent(shiftId);
    return send<Shift>(`${this.baseUrl}/api/v1/shifts/${encoded}`, {
      method: "GET",
    });
  }
}
