import { API_BASE } from "./config";
import type { Transport } from "./transport";

export class AuditClient {
  constructor(private readonly transport: Transport) {}

  post(path: string, body: unknown): Promise<void> {
    return this.transport.send(`${API_BASE}/v1/audit/${path}`, body);
  }
}
