export interface JobReceipt {
  jobId: string;
  attempts: number;
}

export function enqueue(name: string, payload: { orderId: number }): Promise<JobReceipt> {
  return Promise.resolve({ jobId: `${name}:${payload.orderId}`, attempts: 0 });
}

// Written by a generate step the scan never runs: absent from the tree, and
// no entry of the manifest, so it must stay unresolved even though
// `src/client.ts` sits where a build folder's mirror would be.
export { createClient as generatedClient } from '../generated/client';
