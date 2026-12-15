export interface QueueClient {
  send(topic: string, body: { orderId: number }): Promise<{ accepted: boolean }>;
}

export function createClient(): QueueClient {
  return { send: async () => ({ accepted: true }) };
}
