# callback-runners

A function handed to a runner (`run(fn, path)` calling `fn(path)`), and the
request it states (carrick#5288). The runner is called twice, handing a
different function each time: each function's request is the path of the
call that handed it, and no other call of the runner adds a row for it.
One file per form: a function named at the call, held in a member
(`deps.postA`), held in an object key (`{ go: postA }`), passed on through a
wrapper, imported, a `const` arrow, a static method, and a socket event.
The `lead-*` files are shapes that stay possible calls, and `x-named-*` and
`x-pass-one` are shapes that must not change.

`rows.expected.json` is the answer key; `tests/callback_runners_test.rs`
describes its fields. The `.ts` files are read by line number: edit none of
them.
