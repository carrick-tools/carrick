# house-claims-shared

A wrapper in one package of a repository, called from another service of it (`src/claim_queue.rs`, `Known::elsewhere`). `carrick.json` names two services: `client` (`packages/client`) holds `sendTo(url)`, and `app` (`apps/web`) imports it through its tsconfig `paths`.

- `packages/client/src/own.ts`: the package's own caller of `sendTo`, with a URL read from a parsed file. Its queue entry gives `sendTo` the identity (file, line, sha256) the app's entry must equal.
- `apps/web/src/custom.ts` and `apps/web/src/hook.ts`: the app's two callers, each with a URL read from a parsed file. They wait on a definition none of the app's own definitions hold; the scan reads it where it stands, so the app queues it beside the package.
- `house-claims.json`: the kept answer for `sendTo`, named for service `app` as the queue file does. Its `sha256` is the definition's own.

The tests are in `tests/receiver_trace_test.rs`.
