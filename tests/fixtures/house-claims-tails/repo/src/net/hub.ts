export interface Carrier {
  carry(url: string, init?: RequestInit): Promise<unknown>;
}

export class FetchCarrier implements Carrier {
  async carry(url: string, init?: RequestInit): Promise<unknown> {
    const response = await fetch(url, init);
    return response.json();
  }
}

export class MemoryCarrier implements Carrier {
  readonly carried: string[] = [];

  async carry(url: string): Promise<unknown> {
    this.carried.push(url);
    return null;
  }
}

export class Hub {
  constructor(private readonly carrier: Carrier) {}

  get(path: string): Promise<unknown> {
    return this.carrier.carry(path, { method: "GET" });
  }
}

export const hub = new Hub(process.env.HUB_OFF ? new MemoryCarrier() : new FetchCarrier());
