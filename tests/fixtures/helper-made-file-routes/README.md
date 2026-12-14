# helper-made-file-routes

Two services (carrick#5494). Every name in it is invented.

`api` serves flat file routes under `app/routes/`. Most of its route modules
do not declare a handler function: they export what the project's own route
helper returns (`app/lib/routes.ts`). The helper takes an options object,
with a body schema for a write route, and a callback, and hands back the
handler.

| Route module | Form | Answer |
|---|---|---|
| `api.v1.orders.ts` | `const { action } = makeRoute(opts, cb); export { action };`, one line | handler at the callback; response and request read |
| `api.v1.tasks.ts` | the same over several lines, options holding a function of their own | handler at the callback; response and request read |
| `api.v1.items.ts` | `export const loader = makeLoader(opts, cb)`, one line | handler at the callback; response read |
| `api.v1.shelves.ts` | the same over several lines | handler at the callback; response read |
| `api.v1.notes.ts` | `export const action = makeRaw(opts, cb)`, the callback reading a typed body off the platform request | request read where the callback reads it, as before |
| `api.v1.pins.ts` | the same bound first and exported by name | request read where the callback reads it |
| `api.v1.quiet.ts` | a multi-line loader whose callback returns nothing, exported by name | response unknown, never `void` |
| `api.v1.plain.ts` | `export async function action` (control) | unchanged |
| `api.v1.member.ts` | handler read off the helper's result as a member | no handler placed, types unknown |
| `api.v1.named.ts` | helper handed a name, not a function written at the call | no handler placed, types unknown |
| `api.v1.both.ts` | one callback behind two exports | no handler placed |

`web/src/tasks-client.ts` posts a typed body to `/api/v1/tasks` and reads a
typed response; the pair reads compatible.

`web/src/jobs-client.ts` (carrick#5495) hands the project's fetch helper
(`web/src/fetch.ts`) its request options, and its model answers locate no
payload. The body the options write (`body: JSON.stringify({ jobKey })`) is
the request. Options that write no body, and a body a later spread
may overwrite, state none.

The model answers in `__llm__/` state nothing for the `api` files, so every
`api` row and type comes from the file layout and the compiler engine.
