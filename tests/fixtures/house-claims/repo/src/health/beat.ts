const FALLBACK = "https://api.example.com";

export class Beat {
  constructor(private readonly url: string) {}
  async beat(): Promise<void> {
    await fetch(this.url);
  }
}

export class Pulse {
  constructor(private readonly url: string) {}
  async pulse(): Promise<void> {
    await fetch(this.url);
  }
}

export const fallback = FALLBACK;
