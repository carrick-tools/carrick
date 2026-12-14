import type { Transport } from "./transport";

export class Wrapped {
  constructor(private readonly transport: Transport) {}

  a(path: string): Promise<void> {
    return this.transport.send(
      `https://wrapped.example.test${path}`,
      undefined,
    );
  }

  b(path: string): Promise<void> {
    return this.transport.send(
        `https://wrapped.example.test${path}`,
        undefined,
    );
  }
}
