# house-claims-tails

URLs whose tail is a query a conditional adds or leaves out (carrick#5563), read at direct `fetch` callers, at callers of a wrapper the walk reads through, and at callers of a wrapper only a kept answer reads. `house-claims.json` holds the kept answers for `send` and `Hub.get`; their `sha256` values are the fixture's own definitions.

- `src/net/send.ts`: `send(schema, url, init)` over `fetch(url, init)`. Its callers in `src/api/zones.ts`, `src/api/zones-relative.ts` and `src/api/records-const.ts` pass a template with a conditional query tail, inline or through a `const`. The walk reads them through `send`.
- `src/net/hub.ts`: `Hub.get(path)` sends through the `Carrier` interface, whose two bodies disagree, so its callers in `src/api/hub-use.ts` wait on it and its kept answer states their rows.
- `src/direct/*`: the same shapes calling `fetch` directly. `src/direct/records.ts` (and `src/api/records.ts`) append the query with `+=`, which no reader reads at a caller yet (part 2 of #5563). `src/direct/zones.ts` is stated by the early env base-path rule, which keeps the query in the key.
- `src/api/stops.ts`: what is right to stop: a conditional tail that changes the path, a URL read from a response, a caller handing on its own parameter, and a `let` one branch writes again.

The tests are in `tests/receiver_trace_test.rs`.
