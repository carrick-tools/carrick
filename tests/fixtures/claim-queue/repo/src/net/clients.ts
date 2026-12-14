import { AuditClient } from "./audit";
import { DirectTransport, MemoryTransport } from "./transport";

export const audit = new AuditClient(
  process.env.AUDIT_IN_MEMORY ? new MemoryTransport() : new DirectTransport(),
);
