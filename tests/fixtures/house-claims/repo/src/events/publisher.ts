import { bus } from "@fixture/queue";
import { Live } from "@fixture/live-wire";

export interface Publisher {
  publish(topic: string, payload: unknown): Promise<void>;
}

export class BusPublisher implements Publisher {
  async publish(topic: string, payload: unknown): Promise<void> {
    await bus.publish(topic, payload);
  }
}

export class MemoryPublisher implements Publisher {
  readonly kept: Array<{ topic: string; payload: unknown }> = [];

  async publish(topic: string, payload: unknown): Promise<void> {
    this.kept.push({ topic, payload });
  }
}

export interface Wire {
  emit(event: string, payload: unknown): void;
}

export class LiveWire implements Wire {
  private readonly live = new Live("wss://live.example.test");

  emit(event: string, payload: unknown): void {
    this.live.emit(event, payload);
  }
}

export class MemoryWire implements Wire {
  readonly kept: Array<{ event: string; payload: unknown }> = [];

  emit(event: string, payload: unknown): void {
    this.kept.push({ event, payload });
  }
}

export class Events {
  constructor(private readonly publisher: Publisher) {}

  announce(name: string, payload: unknown): Promise<void> {
    return this.publisher.publish(`orders.${name}`, payload);
  }
}

export class Presence {
  constructor(private readonly wire: Wire) {}

  say(name: string, payload: unknown): void {
    this.wire.emit(`presence:${name}`, payload);
  }
}

export const events = new Events(
  process.env.EVENTS_IN_MEMORY ? new MemoryPublisher() : new BusPublisher(),
);
export const presence = new Presence(
  process.env.EVENTS_IN_MEMORY ? new MemoryWire() : new LiveWire(),
);
