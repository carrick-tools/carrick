import { orderStatus } from "./bp-status.js";

declare const io: { emit(event: string, payload?: unknown): boolean };

export function pushUpdate(id: string): void {
  const status = orderStatus(id);
  io.emit("order:update", {
    id,
    status,
  });
}
