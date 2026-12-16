# imported-member-wrapper-value

A call of a wrapper that hands back a value of its own states no response
type from that value (carrick#4371, ruled 16 Dec 2026). Its response side
is left unplaced with the reason `inside_wrapper`, and the type queue lists
it, so the type is placed inside the wrapper. A wrapper that hands back the
request's own result keeps the type read at the call.

Two services:

- `api` serves `GET /v1/items` (`Item[]`) and `POST /v1/orders` (`Receipt`).
- `web` calls them through the methods of `ShopClient` in
  `web/src/client.ts`. Each method makes its request through `send` from
  `@fixture/send`, a package no library claim describes. The callers in
  `web/src/page.ts` hold the client as the interface `ShopApi`, which the
  request summaries do not follow to the class, so the member join
  (`imported_member`) states their rows.

| call | wrapper | hands back | response side at the call |
|---|---|---|---|
| `page.ts:5` | `listItems` | an envelope it builds (`{ success, data }` or `{ success, error }`) | `unknown`, reason `inside_wrapper`, queued |
| `page.ts:9` | `placeOrder` | what `send` resolves to, unchanged | the type read at the call, not queued |
| `page.ts:14` | `fetchItems` | the parse of the platform `fetch` | not withdrawn, not queued as `inside_wrapper` |
| `page.ts:18` | `readItems` | the parse of `request`, a package call no label describes | not withdrawn, not queued as `inside_wrapper` |

The model's answer for the api's routes is in
`model-cassette/analyze-file/routes.json`. No answer is given for the web
files: the rows there are the member join's.

Read by `tests/imported_member_wrapper_value_test.rs`. It needs the built
sidecar.
