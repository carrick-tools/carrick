export class StatusProbe {
  constructor(private readonly statusUrl: string) {}

  async pingStatus(): Promise<boolean> {
    const res = await fetch(this.statusUrl);
    return res.ok;
  }
}
