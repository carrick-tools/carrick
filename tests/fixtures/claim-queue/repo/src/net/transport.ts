export interface Transport {
  send(path: string, body: unknown): Promise<void>;
}

export class DirectTransport implements Transport {
  async send(path: string, body: unknown): Promise<void> {
    await fetch(`https://audit.example.test${path}`, {
      method: "POST",
      body: JSON.stringify(body),
    });
  }
}

export class MemoryTransport implements Transport {
  readonly kept: Array<{ path: string; body: unknown }> = [];

  async send(path: string, body: unknown): Promise<void> {
    this.kept.push({ path, body });
  }
}
