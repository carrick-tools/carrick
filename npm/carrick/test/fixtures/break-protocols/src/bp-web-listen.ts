export type OrderUpdate = { id: string; status: "paid" | "open" };

declare const socket: { on(event: string, handler: (payload: OrderUpdate) => void): void };

socket.on("order:update", (payload: OrderUpdate) => {
  console.log(payload.id, payload.status);
});
