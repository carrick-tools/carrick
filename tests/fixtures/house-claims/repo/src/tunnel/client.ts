export interface Wire {
  request(path: string, body: unknown): Promise<void>;
}

export class FetchWire implements Wire {
  async request(path: string, body: unknown): Promise<void> {
    await fetch(path, { method: "POST", body: JSON.stringify(body) });
  }
}

export class NullWire implements Wire {
  readonly dropped: unknown[] = [];

  async request(_path: string, body: unknown): Promise<void> {
    this.dropped.push(body);
  }
}

export class TunnelClient {
  constructor(private readonly wire: Wire) {}

  forward(body: unknown): Promise<void> {
    return this.wire.request("/tunnel", body);
  }

  send(verb: string, body: unknown): Promise<void> {
    return this.wire.request("/tunnel/send", { verb, body });
  }
}
