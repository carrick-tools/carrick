export interface JobReceipt {
  jobId: string;
  attempts: number;
}

export function enqueue(name: string, payload: { orderId: number }): Promise<JobReceipt> {
  return Promise.resolve({ jobId: `${name}:${payload.orderId}`, attempts: 0 });
}
