import type { Transport } from "./transport";

export class FieldClient {
  private readonly baseUrl: string;

  constructor(
    baseUrl: string,
    private readonly transport: Transport,
  ) {
    this.baseUrl = baseUrl;
  }

  get(path: string): Promise<void> {
    return this.transport.send(`${this.baseUrl}${path}`, undefined);
  }
}
