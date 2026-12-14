export interface Transport {
  send(url: string, body: unknown): Promise<void>;
}

export class DirectTransport implements Transport {
  async send(url: string, body: unknown): Promise<void> {
    await fetch(url, {
      method: "POST",
      body: JSON.stringify(body),
    });
  }
}

export class MemoryTransport implements Transport {
  readonly kept: Array<{ url: string; body: unknown }> = [];

  async send(url: string, body: unknown): Promise<void> {
    this.kept.push({ url, body });
  }
}
