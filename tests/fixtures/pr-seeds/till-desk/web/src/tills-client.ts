import { send } from "./send.js";

export type Till = {
  id: string;
  float: string;
};

export class TillsClient {
  constructor(private readonly baseUrl: string) {}

  readTill(tillId: string): Promise<Till> {
    const encoded = encodeURIComponent(tillId);
    return send<Till>(`${this.baseUrl}/api/v1/tills/${encoded}`, {
      method: "GET",
    });
  }
}
