# claim-queue

The helper queue (`claim_queue` on the blob, `src/claim_queue.rs`).

- `src/net/audit.ts`: `AuditClient.post` sends through the `Transport` interface, whose two bodies disagree (`src/net/transport.ts`: one sends with `fetch`, one keeps the request in memory). Three files call it (`src/orders/place.ts`, `src/users/signup.ts`, `src/billing/charge.ts`); with its own call through the interface (a member with no body), it waits with 4 sites.
- `src/health/ping.ts`: `StatusProbe.pingStatus` calls `fetch` with a URL held in an injected field, so it waits on itself with 1 site.
- `src/net/transport.ts`: `DirectTransport.send`'s `fetch` path is a parameter no caller binds through the interface, so it waits on itself with 1 site.

`library-claims.json` labels only the platform `fetch`. The tests are in `tests/receiver_trace_test.rs`; the procedure (RPC) case uses the `procedure-client` fixture.
