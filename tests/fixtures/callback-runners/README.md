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

The `cb-*` files are functions written in place at a call of the runner
(carrick#3814 slice 1): the call that runs one (`fn(path)`) is its caller,
so its request is named there when that call states the path, else at the
call that handed it, with only that call's own path. Each run call is a
site of its own; a socket event and a broker topic read the same way.

`rows.expected.json` is the answer key; `tests/callback_runners_test.rs`
describes its fields. The `.ts` files are read by line number: edit none of
them.
