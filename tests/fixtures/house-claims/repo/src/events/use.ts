import { events, presence } from "./publisher";

export async function orderCreated(orderId: string): Promise<void> {
  await events.announce("created", { orderId });
}

export function userOnline(userId: string): void {
  presence.say("online", { userId });
}
