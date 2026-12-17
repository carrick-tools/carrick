import { send } from "./send.js";

export type Drawer = {
  id: string;
  counted: number;
};

export class DrawersClient {
  constructor(private readonly baseUrl: string) {}

  readDrawer(drawerId: string): Promise<Drawer> {
    const encoded = encodeURIComponent(drawerId);
    return send<Drawer>(`${this.baseUrl}/api/v1/drawers/${encoded}`, {
      method: "GET",
    });
  }
}
