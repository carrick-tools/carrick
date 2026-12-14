# house-claims

Kept answers about the service's own wrappers, applied where the walk stopped (`src/house_claims.rs`, `src/request_summary/house_apply.rs`). `house-claims.json` is the `carrick.house-claims/1` file a questions run writes and `CARRICK_HOUSE_CLAIMS` names; its `sha256` values are the fixture's own definitions.

- `src/net/audit.ts`: `AuditClient.post` sends through the `Transport` interface, whose two bodies disagree, so its four callers wait on it. Its claim names the request in pieces: the constant `API_BASE` it imports from `src/net/config.ts`, the text `/v1/audit/` inside its template, and the `path` parameter. Each caller gets a row with the constant's origin. `src/orders/cancel.ts` passes a path holding a value; its row is keyed as `src/orders/direct.ts` keys the same request written directly.
- `src/orders/cancel.ts` hands on its own parameter (`orders/${id}/cancel`): no row, because the parameter is unfilled.
- `src/net/chain.ts`: `auditOrders` calls `AuditClient.post` with a literal path, and both are claimed. The call inside `auditOrders` states the request; its caller `src/orders/bulk.ts` is read and states nothing more.
- `src/net/hosted.ts`: `hosted(path, base?)`. Its caller in `src/reports/hosted.ts` leaves `base` out, so the row's base is unresolved, not relative.
- `src/tunnel/client.ts`: `TunnelClient.send(verb, body)` takes its method as a parameter. Inside the wrapper nothing is stated; its caller in `src/tunnel/use.ts` states `PUT`.
- Every claim names its service as the queue file does (`workspace`, the test copy's folder).
- `src/health/ping.ts`: `StatusProbe.pingStatus` fetches a URL held in a field that `src/config/status.ts` sets from a parsed file. Its claim's name and base read nothing, so its row is one opaque value with an `unresolved` base, and the platform `fetch` gives it GET.
- `src/tunnel/client.ts`: `TunnelClient.forward` sends `/tunnel` through the `Wire` interface. Its method is "default, not written" over that in-house wire, so its row has no method. The wrapper's own call states it, so its caller in `src/tunnel/use.ts` is read and states no second row. Its second op is named by a member, not wire text, and states nothing. `FetchWire.request`'s claim types a path piece, and states nothing.
- `src/net/send.ts`: `sendTo` is read at `src/reports/daily.ts` (a literal path) and waits at `src/reports/custom.ts` (a URL from a parsed file): only the second gains a row.
- `src/net/request.ts`: `request(url, init?)` over `fetch(url, init)`, called four ways in `src/reports/many.ts`: no `init` (GET, the platform default), `{ method: "POST" }` (POST), a variable and a spread (no method).
- `src/health/beat.ts`: `Beat.beat`'s claim states the operation a row at its line already states, so it is shadowed and counted. `Pulse.pulse`'s claim is stale (its hash is not the definition's), so its site still waits.
- `src/net/transport.ts`: `DirectTransport.send`'s claim is stale too, so its site's stop word is `question_stale`.
- `src/events/publisher.ts`: `Events.announce` publishes `orders.<name>` on the `@fixture/queue` bus and `Presence.say` emits `presence:<name>` on a `@fixture/live-wire` socket, each through an interface with an in-memory body. Their claims give a topic row and a socket row at the callers in `src/events/use.ts`. `BusPublisher.publish`'s question is `pending`, so its site's stop word is `question_pending`.

The tests are in `tests/receiver_trace_test.rs`.
