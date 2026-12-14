import { FetchWire, NullWire, TunnelClient } from "./client";

const tunnel = new TunnelClient(
  process.env.TUNNEL_OFF ? new NullWire() : new FetchWire(),
);

export async function relay(body: unknown): Promise<void> {
  await tunnel.forward(body);
}

export async function store(body: unknown): Promise<void> {
  await tunnel.send("PUT", body);
}
