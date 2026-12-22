# client-base-unread

Answer key for `a_client_whose_base_is_unread_states_no_relative_base`
(`tests/receiver_trace_test.rs`, carrick#5825). `repo/src/clients.ts` makes one
client per form of base; `api.ts` calls each through an object of functions,
and `use.ts` calls those, so a request summary states the row. `direct.ts` and
`handed.ts` are rows the site pass states itself.

| Base of the client | The row's base |
|---|---|
| an environment read after a spread (`spread`, `spreadImported`), alone (`plain`), or with a literal default (`fallback`) | `injected`, naming the variable |
| options only a spread or an imported object holds (`spreadOnly`, `imported`), an imported constant (`importedValue`), one of two literals (`conditional`), a client handed to a class nothing constructs (`handed.ts`) | `injected`, naming nothing |
| none (`none`), options that write no base key, spread or whole, local or imported (`noKey`, `noKeyImported`, `noKeyOptions`), a literal relative base (`relative`) | relative |

`literal` is made with a literal origin. Its row in `use.ts` keeps the bare
path today: a base the code states is not joined to a row the summaries own,
and this test does not assert it.
