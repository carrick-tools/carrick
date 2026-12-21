---
name: carrick-audit
description: Use when the ask is what is wrong in this codebase, what to clean up, a health check of the project, or where the whole project has built the same thing twice. A full audit from the Carrick index on main (calls that reach no route, type mismatches between endpoints and their callers, functions written twice, routes written twice, one job done several ways, and the outside services and stores the system talks to), with each item proven in source, who each item reaches, and a fix list at the end. It states its estimated tokens and minutes, and the leads the index already holds, before it reads any source, then waits for a go-ahead.
---

# A full audit from the index, proven in source

{{SCOPE_NOTE}}

Three rules hold from the first call to the last.

- **Leads come from the index.** Every item starts as a row a Carrick call
  returned. Do not read through the code looking for problems. Open source only
  to prove or drop a row: the lines the row names, and a grep for a path or a
  name the row names.
- **Nothing is classed from the index's words alone.** Every item you call real
  quotes the source line that makes it real. Say what code does only where you
  can quote the line that does it; a comment or a log line is not behaviour.
  A quote is one line copied as it stands in the file, whole, never shortened
  or tidied (the spaces before its first character may go), and the place you
  cite for it is the line it is on, not the range of the function around it.
  Name a caller, a count or what a file mounts only from a row or a line you
  hold; where you hold none, leave the statement out.
- **Nothing is skipped or cut short.** Every section runs. Each list is paged to
  its end. Each section ends with a count line: rows the index returned against
  rows you classed. The two numbers are equal, or the line says which call was
  refused.

Run one command per shell call, with no `;`, `&&`, `|` or `$(...)`: a
non-interactive run refuses compound commands.

## 1. Count, estimate, ask

Five calls. Open no source yet.

```
get_project_map({{SCOPE}})
get_service_graph({{SCOPE}}, limit: 1)
find_similar({{SCOPE}}, audit: true, limit: 1)
get_findings({{SCOPE}}, limit: 1)
list_external_calls({{SCOPE}}, view: "targets", limit: 1)
```

Read these counts out of the answers:

- **Calls that reach no route**: in the graph's `unmatched_by_reason`, the sum
  of `no_matching_producer`, `no_case_answers` and `procedure_unserved`. Take
  the count only: do not page `unmatched_calls` now, and do not use
  `unmatched_by_service`, which counts every unmatched call, third-party and
  unplaced-base calls included. Section A lists the rows after the go-ahead.
- **Pairs**: each consumer and producer pair under the map's CONSUMERS. Where
  the map cuts the list short, call it again with `detail: true`.
- **Groups of similar functions**: `total_clusters` from `find_similar`. It
  counts the first window of the list only: where the answer carries
  `window.next_scan_from`, the project has further windows, so the number is a
  floor (`has_more` alone does not say so: it only means this window has more
  pages). Write it as `at least <n> (first of several windows)` and state the
  estimate as `at least`. With no `window.next_scan_from` the number is exact.
- **Operations served**: the endpoint count per service in the map's SERVICES.
- **Outside targets**: `total` from `list_external_calls`: every package,
  host and address the index recorded an outbound call to. Section F keeps
  the ones that leave the system.
- The first line of the `get_findings` answer (`FINDINGS · project <slug> ·
  index at <commits> · built <day>`): copy it to the top of the report, word
  for word. Where the answer says no findings list has been built yet, say so
  in the report and carry on: the sections below ask the index directly.

Where the ask is only where the project has built the same thing twice, or
which duplicates are worth fixing, the audit is sections C, D and E: count and
estimate those three, and say in the report that A and B were not asked for.
It is still the whole of C, D and E. Every unit of the three runs, in
sub-agents where you can start them, and the answer waits for every count
line: the duplicates most worth fixing sit low on the list, so its first page
does not answer the question. Any other ask runs all six.

Work out the estimate from the counts. New tokens are input read for the first
time plus output. First count the sub-agents the audit will start, with the
unit rules of section 2: A is 1 unit, or 0 with no calls that reach no route
(and with more than 30 of them, 1 more for each 30); B is 1 for every 10 pairs;
C is 1 for the listing, and 1 more for every 20 groups
when there are more than 20 (none at all with no groups); D is 1; E is 1; F is 1
(none with no outside targets). Step 3 starts 1 more for every 24 calls it
makes, which is known only once C has run, so the count leaves it out. Where you cannot start sub-agents
the count is 0.

| Section | Per item | New tokens |
|---|---|---|
| Counting and the report | once | 80,000 |
| Start-up of each sub-agent | each sub-agent the audit starts | 40,000 |
| A. Calls that reach no route | listing the rows, once (none with no such calls) | 97,500 |
| | each call that reaches no route | 6,000 |
| B. Type verdicts | each pair | 5,500 |
| C. Functions written twice | each group | 5,000 |
| D. Routes written twice | listing, each service that serves operations | 11,000 |
| | proof, each candidate: not known before the listing, so the estimate leaves it out | 15,000 |
| E. One job, several answers | once | 110,000 |
| F. What leaves the system | listing, once | 15,000 |
| | each outside target listed | 4,000 |
| Who is hit (step 3) | each item it reads, at most 30 and the DIVERGED ones: not known before C has run, so the estimate leaves it out | 8,000 |
| The four facts (C, D, E) | each DUPLICATE, DIVERGED or WRITTEN TWICE item: not known before the units run, so the estimate leaves it out | 2,000 |

The listing of D is all the estimate charges for D: how many candidates it
finds is known only once it has run, and the report states what the proof
cost. Step 3 is left out the same way, and so are the four facts: the 2,000
is not measured, and the report states what they cost. The rates for A to F leave start-up out: it has its own line. Start-up is what
a sub-agent loads before it does anything, and it depends on how much the
user's own setup puts into every sub-agent (long instruction files, many
tools, many skills): about 27,500 new tokens on a bare setup and about 57,000
on a heavy one, so 40,000 is the middle. Each turn also re-reads what the run
already holds from the cache: about 6 to 10 times the new tokens again (the
lower figure on the bare setup, the higher on the heavy one), at a tenth of the
price. Time is about 13 minutes for each million new tokens when the sections
run one after another, and about half of that with sub-agents. The rates come
from two measurements with Claude Sonnet on 25 Nov 2026: one full audit with
sub-agents on a project of 21 services (13 calls that reach no route, 6 pairs,
114 groups, 115 operations served) on a heavy setup, which took 8 minutes and
3.4 million new tokens; and one run of section A on a
bare test monorepo (6 calls that reach no route). D and E rest on one
measurement each, and the listing term of A on one; E's was taken reading 30
rows a job and is raised by half here for reading each list to its end,
which is not measured. F and step 3 rest on one
reading each of a project of 21 services on 12 Dec 2026 (35 outside targets;
9 items read for who they reach, from 300 to 18,000 tokens an item).

The first thing the user reads from you is this block, filled in. Write it as
text in your reply, not only in your reasoning, before any source is opened:
ahead of the first call of section 2, and at the latest as your first words
once the first units have started and before any has returned.

```
Carrick audit: estimate, before any source is read
- Calls that reach no route: <n>
- Consumer and producer pairs: <n>
- Groups of similar functions: <n>
- Operations served: <n>
- Outside targets listed: <n>
Sub-agents to start: <k>, about 40,000 new tokens each to start up: <n>
Estimate: about <total> new tokens (A <n>, B <n>, C <n>, D <n> (the listing only; proof is 15,000 for each candidate the listing finds), E <n>, F <n>, counting and report <n>, start-up <n>)
```

Where the answer carries `window.next_scan_from`, the groups line reads
`Groups of similar functions: at least <n> (first of several windows)` and the
estimate line reads `Estimate: at least about <total> new tokens (...)`, with
the same parts.

```
Cached re-reads add about 6 to 10 times that again, at a tenth of the price.
Time: about <n> minutes with sub-agents, about <n> one section after another
```

Directly after the block, in the same text and whichever case below applies,
write what the index already shows, as three to six lines under this heading,
word for word: `What the index shows so far, before any source has been read.
These are leads, not verdicts:`. Build the lines only from the answers of the
five calls above: make no further tool call and open no source for them. Each
line gives a count and, where an answer carries one, one example with its
file and line. Take, in this order, the lines the answers can fill, and leave
out one whose answer holds nothing:

- Type mismatches between a route, event or procedure and its callers: the
  count, and the first one with its endpoint and its caller's file and line.
- Calls that reach no route: the count from above, set against the calls to
  third parties and to bases not yet placed that the map counts under
  UNMATCHED.
- Groups of similar functions: the count, and the first group with one
  member's name, file and line.
- Routes, events or procedures with no recorded caller: the count where an
  answer gives one, and the first row with its file and line.
- Outside services and stores: the count of outside targets, and the first
  host or address among them with the services that call it.
- Call sites the index could not resolve: the count.

Say each in plain words, as what the index holds. Do not class, rank or
recommend anything, do not call a lead a finding, and do not suggest narrowing
the audit: the audit proper has not run. Then follow with the case below.

After the leads, take the first case that fits:

- **The ask already says to go ahead**: it says to run the audit after seeing
  the cost or without asking (for example "run the full audit", "go ahead",
  "yes, run it", "don't ask, just run"). Carry on with section 2 in the same
  turn. An ask the user has narrowed to one service or some sections is not a
  go-ahead: work out the estimate for that scope, write the block and the
  leads, then take one of the cases below.
- **You have a tool for putting a question to the user** (such as
  `AskUserQuestion`): use it to ask whether to go ahead, and wait for the
  answer.
- **You have no such tool**: end your turn after the block and the leads with
  one closing line: `Say "go" to run the audit.` Open no source, start no
  sub-agent and make no further tool call in that turn. When the user's next
  message says go, run from section 2 with the counts you already read, and do
  not count again. Any other reply is the user's new ask.

## 2. Run every section

Sections A to F do not depend on each other. Split them into units:

- **A**: one unit, for the whole of A. It lists the no-route rows itself. With
  30 rows or fewer it proves them. With more than 30 it returns the row list at
  once and you split the rows into units of 30, each given its rows inline. With
  no no-route calls from step 1, section A has no unit and its count line says
  so. Never start one sub-agent for each service.
- **B**: one unit for every 10 pairs.
- **C**: one listing unit, for the whole of C's list. It walks the list to its
  end itself (section C says how) and returns each group once, as a number, a
  key and its members. With 20 groups or fewer it proves them. With more than 20
  it returns the list at once and you split it into units of 20 groups in the
  order it came back, each given its groups inline. A unit never works out an
  offset and never asks the index for the list again. With no groups, section C
  has no unit and its count line says so.
- **D**: one unit, for the whole of D. Its sub-agent runs it. Its listing never
  sits in the main agent: the unit lists per service with callbacks included
  (section D says how), keeps only the groups with two or more route handlers
  in different files, proves each candidate itself (both handlers opened, and
  `get_operation` on the path) and returns its table. With
  no candidate it returns `D: no candidate` and has opened no source.
- **E**: one unit.
- **F**: one unit. With no outside targets from step 1, section F has no unit
  and its count line says so.

Where you can start sub-agents, give each unit to its own sub-agent and start
them together, six at a time at most. The reply that starts them opens with
the estimate block from step 1 as text, where the user has not been shown it
yet. The brief for each is these words with the unit filled in, and nothing
else:

> Load the carrick-audit skill. Run only section <letter> of it, for <the
> unit: the whole project for a unit that lists for itself (A, C's listing, D,
> E and F), or its no-route rows, its pairs or its groups, each named as the
> index spells it and given inline>. Where the unit is given rows, pairs or
> groups, take those and list nothing: call no listing tool for them. A unit
> that lists keeps the listing to itself and returns only its table and count
> line, or, for C's listing, its groups.
> Work to the end of the unit
> and return its table, its count line and any refused calls. Run no other
> section. Do not estimate, do not ask the user anything and do not start
> sub-agents.

Where you cannot start sub-agents, run the units yourself in the order above,
and write each unit's table and count line to the user before you start the
next unit.

**Second fair warning (C).** The listing unit can return far more groups than
step 1 could see. When it returns more than 1.5 times the group count step 1
printed, do not start C's proof units yet: let the units already running
finish, then write a short restated estimate for the rest of C: `The listing
found <n> groups of similar functions, not <m>: proving them is about <t> new
tokens more, in <k> sub-agents.` Here <n> is the number listed, <m> the number
step 1 printed, <k> is 1 for every 20 groups, rounded up, and <t> is <n> times
5,000 plus <k> times 40,000. Then take the first case that fits, as in step 1:
the user's first ask already said to go ahead or not to ask, so carry on; you
have a tool for putting a question to the user, so ask and wait; or you have
none, so end your turn with the restated estimate and one closing line, `Say
"go" to run the audit.`, make no further tool call in that turn, and, when the
next message says go, start the C units with the list you already hold,
listing nothing again. At or under 1.5 times, carry on without asking. A no
leaves C unproven and the report says so in C's count line; it changes
nothing else in the audit.

A unit is done when it has returned its count line and the two numbers in it
are equal. Run again any unit that came back without one.

## A. Calls that reach no route

If the unit was given rows, take those and read no others. Otherwise list them
from the index:

```
get_service_graph({{SCOPE}}, sections: ["unmatched_calls"], unmatched_reasons: ["no_matching_producer", "no_case_answers", "procedure_unserved"], limit: 200)
```

Pass no `service`: the whole-project listing holds every row once, and a listing
per service reads the same rows again. The call asks for `unmatched_calls` and
nothing else, and only for the rows whose `reason` is `no_matching_producer`,
`no_case_answers` or `procedure_unserved`: each names an operation no indexed
service serves. The other reasons go to third parties or to a base Carrick has
not placed, and are not evidence of a broken call. Follow the
`next_offset` each answer names
until there is none, and never work out an offset yourself: the server cuts a
page below `limit`. A row is one call site: where
its `services` names several, the call sits in a shared file and counts once.
Do not ask the index again for each service for rows you already hold, unless a
row lacks a field you need. Where you hold more than 30 rows, return them at
once as method, path, file, line and service, and stop: the caller splits them
into units.

For each row you took, open the call site at its file and line. Then ask the
index for the nearest thing that does exist, once for each service that serves
operations, until one answers:

```
get_api_endpoints({{SCOPE}}, service: "<producer>", path_contains: "<last segment of the path, or the operation, event or topic name>")
```

Then grep the workspace for the last two segments of the path, or for the
name, to see whether a route, a proxy rule or a rewrite serves it somewhere the
index did not read.

Read `source` on each row. `source: candidate: model` means only a model
states the call: the compiler did not prove it. Any other value, such as
`fact: request summary`, is a call the compiler read. A model-stated row is often
not a call at all, such as a local function call or a string that looks like a
path. Count the model-stated rows, and class them as below, but
never as REAL: a model-stated row is **MODEL-STATED** and is listed apart. Open
its line anyway, and say on the row whether the line makes the call.

Class each row:

- **MODEL-STATED**: the row's `source` is `candidate: model`. It is never REAL
  and never in the fix list. Say whether the line makes the call and, if a
  route serves it, name the route's file and line.
- **REAL**: the row's `source` is not `candidate: model`, the line makes this call and nothing in the workspace serves it.
  Say what stops working for the user, and name the nearest route the index
  holds, such as the same handler under another prefix. A relative path a
  browser sends to its own origin is REAL when no route, proxy rule or rewrite
  in the workspace answers it.
- **FALSE**: the line does not make this call (a `candidate: model` row whose
  path is not in the source), or a route does serve it. Name the route's file
  and line.
- **OUTSIDE**: the call is meant for something this project does not hold, such
  as a third party or a service that is not indexed. Say which.
- **CAN'T TELL**: you cannot settle it. Say what you looked for.

Count line: `A <services>: <rows taken> no-route rows, <rows classed> classed,
<rows read> of <rows given> no-route rows read, <n> model-stated`. Across the units of A, the rows
read add up to the no-route count from step 1, with a call site counted once.

## B. Type verdicts, pair by pair

The findings list can hold no type mismatch while a pair still holds a stored
verdict, so read the verdicts from each pair:

```
check_compatibility({{SCOPE}}, consumer_service: "<consumer>", producer_service: "<producer>", limit: 50)
```

Note `status`, `pairs_compared` and `pairs_uncompared`. Errors come first in
`issues`: take every row whose severity is `error`, and page with `offset`
while the last row of a page is still an error. Where `candidate_findings` is
above 0, page on and take those warning rows too. Leave the other warnings and
the unused endpoints.

An error row that says a call matches no operation is classed as in section A.
For an error row that says two types disagree, read the producer's handler, the
consumer's call site and the code that uses its result. Where the row does not
show both types, narrow the pair:

```
get_contract_pair({{SCOPE}}, consumer_service: "<consumer>", producer_service: "<producer>", method: "<METHOD>", path: "<path>")
```

Before you class a row REAL, check for a second producer of the same path with
`get_operation({{SCOPE}}, method: "<METHOD>", path: "<path>")`. Where one
exists, read which one the consumer calls.

Class each type row:

- **REAL**: the consumer reads a field the producer does not send, or a value
  the producer can send breaks the consumer, such as a null passed to code that
  needs a string. Name the field and the line that breaks.
- **TYPE-ONLY**: the two types disagree, but no value the producer sends can
  break the consumer: a string column holding a fixed set of values against a
  union of those values, a null the database never writes (a default, a check
  that blocks it), a null where every read is guarded. Say which.
- **FALSE**: the index is wrong about one side: the field is sent, or the type is
  misread.
- **CAN'T TELL**: the value comes from somewhere you cannot read, such as a JSON
  column or an outside service. Say where.

The fields a row names are leads. The field that breaks may be another one;
name the one that does, and list the named fields beside it as TYPE-ONLY.

Count line: `B: <pairs read> of <pairs> pairs, <error rows> error rows,
<rows classed> classed, <sum of pairs_compared> calls compared, <sum of
pairs_uncompared> not compared`. A call that was not compared has no verdict,
which is not agreement.

## C. Functions written twice

If the unit was given groups, take those and read no others: call
`find_similar` for none of them. Otherwise list the groups from the index, once:

```
find_similar({{SCOPE}}, audit: true, limit: 50)
```

How the list pages (measured on a project of 9,643 functions and on one of
2,221): on a large project the answer covers one window of functions, in path
order, within a time budget (`window`, with `next_scan_from`), and on a small
one it covers the whole project (no `window`). Inside a window the groups are
paged with `offset`; offsets start again at 0 in every window. A page is cut to
what one answer holds (13 to 16 groups, whatever `limit` asks), and `next_offset`
continues it. `total_clusters` is the group count of this window alone: it
differs from window to window and call to call, so size nothing from it once
the walk has started. A group has no id of its own, and a function that matched
one earlier in the path order appears again, in part, in a later window.

Walk it like this and no other way:

- Follow `next_offset` while the answer has `has_more`. Never work out an
  offset.
- When the window's pages end and the answer carries `window.next_scan_from`,
  call again with `scan_from: <next_scan_from>` and offset 0, and page that
  window the same way.
- The walk is done when an answer has no `has_more` and no `next_scan_from`.
- The time budget can end a window at a different function on each call
  (`window.functions_to`), so a window's later pages may not match its first.
  Where `functions_to` or `total_clusters` changed between the pages of one
  window, page that window again from offset 0 and keep the union by key,
  until a whole pass adds no new key. Keep the `scan_from` chain unbroken
  from one window to the next.
- A group's key is its members' `file_path:line_number`, sorted and joined with
  `;`. Keep one entry for each key: a key seen again in a later window or page
  is the same group, dropped from the list and counted as a repeat. Two groups
  with different keys that share a member are two groups: keep both, and note
  the shared member on the second.
- Keep from each group only its number (the order the walk first saw it), its
  key and its members as name, file and line span. Read no source in the
  listing.

Where you hold more than 20 groups, return the list at once as `<number> |
<key> | <name file:line-end>; ...` and stop: the caller splits it. Where you
hold 20 or fewer, prove them yourself.

For each group you hold, read every member at its file and line, also in a
group that lists its members as locators only, and diff the bodies. Class each group:

- **DUPLICATE**: the same job and the same result. Nothing to name apart.
- **DIVERGED**: the same job, the same kind of input and the same kind of
  result, and for one input the members give different results that a user or
  another system can see. Quote the line that differs in each member, and write
  one input with each result beside it ("1234.5 comes out as `1,234.50` here
  and `1234,5` there"). Work each result through the code line by line; where
  you cannot, describe the difference in words and write no example. Every
  member must be in use: say where each result is shown, from the callers the
  index names, or, for a function local to one file, from that file:

  ```
  get_callers({{SCOPE}}, function_name: "<name>", file: "<file>", depth: 2)
  ```

  Take `<name>` from the member's own definition line, not from the group's
  label: members of one group can carry different names. A member with no
  recorded caller and no other use of its name in the
  workspace (grep it) is unused code, which nobody sees a result from: the
  group is then VARIANT, and the row says which member is unused. Keep each
  answer: a DIVERGED row carries its `Who is hit` line, written as step 3 says,
  from the callers you already hold.
- **VARIANT**: the same job with a difference that is there on purpose or that
  changes no result: an extra parameter, another unit, a format an outside
  service asks for, names that state the difference (`fetchJson` beside
  `fetchJsonWithAuth`). Quote the line that differs. If you cannot quote one,
  the class is DUPLICATE.
- **FALSE POSITIVE**: different jobs, a different call signature (the
  parameters a caller passes), a different kind of result, or handlers that
  read their own component's state or props and so cannot be shared.
- **CAN'T TELL**: you could not read a body or a helper it depends on. Say
  which. A group you have not proven to the end is never DIVERGED.

Class what the function does: its body and the constants and helpers it reads.
Other code in the same file that it does not read does not count.

A DUPLICATE or DIVERGED row names each member by the function name on its
own definition line, with its file and line span: step 3 asks the index for
callers by that name.

For a DUPLICATE or DIVERGED group whose members sit in separate apps, check
their package.json files for a package they already share. Where one exists,
the fix is to move the function there and import it; where none does, say so:
the fix is a new shared package.

**The four facts.** For each group you class DUPLICATE or DIVERGED, return four
lines after its row, in this order, each starting with its lead words:

- `Next edit:` one line: what someone changing this rule has to discover today,
  such as "a change to X must be made in N places; M of them are in another
  service". Count only members you read.
- `Change:` which member survives and where (file and line, or the package the
  members already share, or a new one), which members are deleted, and which
  callers move. Take the callers from those you already hold: the `get_callers`
  answers of a DIVERGED group, or, for a DUPLICATE group, step 3's `Who is hit`
  line (write `callers: see Who is hit`). Make no new index call for this.
- `Must stay the same:` each default, error path, special value (null, zero,
  empty), wording or build boundary that one member has and another does not,
  each with its file and line in the member that has it. Write `none found`
  only after you read the members side by side, and say so on the line.
- `Check:` the test or assertion that would fail on a bad version of the
  change. Where a test covers it, name it with its file and line (grep the test
  files for the members' names). Otherwise write `no test covers this` and state
  the one assertion to add.

**A comment that says "cannot import" or "must stay a copy" is a claim, not a
reason.** Where a member's file carries one, look for one import that already
crosses that same boundary in the same build target (the same package, bundle
or deploy unit), and write `Boundary:` with its file and line, or `Boundary: no
counterexample found`. Do not stop at the comment.

Count line: `C listing: <groups listed> groups listed
(<windows> windows, <pages> pages, <repeats> repeats dropped)`; for a unit: `C
<first number>-<last number>: <groups given> given, <groups classed> classed`.
Across section C the three numbers are equal: groups listed, groups given to
units, groups classed. A group seen twice is counted once, and a number that
differs names the group that went missing.

## D. Routes written twice

This section is one unit and runs in one place: the unit's own sub-agent, or,
where you cannot start sub-agents, you as D's unit. Route handlers are left out
of section C's list on purpose: the default list drops anonymous callbacks,
and every route handler the index names is one (on one project the same
service lists 27 groups by default and 68 with callbacks, and a route twin
sits only in the 68). The tool has no filter for route-handler rows and its
rows carry no role, so section C's walk cannot give D its candidates. List
them from the narrowest call the tool has, once for each service that serves
operations:

```
find_similar({{SCOPE}}, audit: true, include_callbacks: true, service: "<producer>", limit: 50)
```

Page each service with `next_offset` to the end, and follow `next_scan_from`
as section C does where an answer carries a `window`. Keep only the groups
where two or more members are route handlers in different files: a route
handler's name starts with its method or operation kind and ends in `_handler`,
such as `post_orders_handler`. Drop every other group unread: section C covers
the named functions, and callbacks inside one function are not routes. These
are the candidates; give each a number and a key as section C does, and keep
each as its members' names, files and lines. Where you hold none, stop and open
no source: return `D: no candidate`.

For each candidate, find the full path of each handler and who calls it:

```
get_api_endpoints({{SCOPE}}, service: "<producer>", path_contains: "<a word of the route's path>")
get_operation({{SCOPE}}, method: "<METHOD>", path: "<full path>")
```

One file and line listed under two prefixes is one router mounted twice, which
is not a copy. `consumer_count` on each operation says which copy the apps
call. Then read both handlers to their last line and diff them line by line.
Name a difference only where you quote the line from each copy; a line that is
only a comment or a log in one copy is not a difference in what the route
does. Class each candidate:

- **WRITTEN TWICE, DIFFERS**: two handlers serve the same thing and the bodies
  differ in what they do. Quote a line that differs, and say which copy the
  apps call and which has no recorded caller.
- **WRITTEN TWICE, SAME**: the same logic in two files.
- **NOT A COPY**: the handlers serve different things.

For each candidate you class WRITTEN TWICE, DIFFERS or WRITTEN TWICE, SAME,
return the four facts of section C (`Next edit:`, `Change:`, `Must stay the
same:`, `Check:`), and the `Boundary:` line under the same rule. Take the
callers that move from `consumer_count` and the operations you already
hold, and make no other index call. In `Must stay the same:` name each status
code, error body, access check, default or special value that one handler has
and the other does not, with its file and line.

Count line: `D: <services listed> services listed, <groups returned> groups
read, <candidates> candidates, <candidates classed> classed`; with no candidate
it is `D: no candidate`. Across section D the candidates found and classed are
equal.

## E. One job, several answers

Functions that do one job and give different results are the ones a user
sees, and they rank low on a list of look-alikes. Ask the function index for
each of these jobs, one call each:

```
search_by_intent({{SCOPE}}, query: "<job>", also_phrased_as: ["<the same job in other words>"], top_k: 30, compact: true)
```

| Job | In other words |
|---|---|
| format an amount of money as a currency string for display | turn a number of cents into a price string with a currency symbol |
| format a date or a time for display | turn a timestamp into a readable date string |
| validate or normalise a phone number | mask or format a phone number for display |
| validate an email address | check that a string is a well-formed email |
| check whether the current user may do something | check a role or a permission before an action |
| build the page or cursor arguments for a list request | encode or decode a pagination cursor |
| report an error to a tracking service | send a client error to the server |
| build the headers or base address for a call to this project's own API | wrap fetch with authentication and error handling |

Read each job's list to its end: while an answer names `next_offset`, make the
same call again with `offset` set to it, and stop only when an answer names
none or you hold 150 rows for that job. Note for each job the rows you read
and the candidates the answer counted.

Across a job's rows, flag a set of rows when one name appears in two or more files,
or when three or more rows in one service do the job asked for. Rows that only
share a word with the query are not flagged. Read every flagged function at its
file and lines. Class each set with section C's classes: DIVERGED, DUPLICATE,
VARIANT or FALSE POSITIVE. A DIVERGED set needs the same proof: the lines that
differ, and one input with each result beside it.

For each set you class DUPLICATE or DIVERGED, return the four facts of section
C (`Next edit:`, `Change:`, `Must stay the same:`, `Check:`), and the
`Boundary:` line under the same rule, with the same rule for the callers: those
you hold, or step 3's `Who is hit` line.

Count line: `E: 8 jobs searched, <rows read> of <candidates> rows read, <sets
flagged> sets flagged, <sets classed> classed`. Where a job stopped at 150
rows, name the job after the line.

## F. What leaves the system

Every outside service and store this system talks to, and from where. This
section is a map, not a list of faults: none of its rows goes in the fix list.

List the targets, and follow `next_offset` to the end:

```
list_external_calls({{SCOPE}}, view: "targets", limit: 500)
```

Each row is one target: how the index recorded it (`mechanism`), how many call
sites, which services call it and a sample of what is called. Keep a row when
its calls leave this codebase:

- every row whose mechanism is `external_http` (a named host) or `env_var_url`
  (a base address read from the environment);
- an `sdk` row only when the package is a client for something that runs
  outside this code: a cloud provider's client for a store, a queue, a bucket,
  a function or a model; a database, cache or search driver; a payment, email,
  sign-in, analytics, messaging or model provider's own client. A package that
  runs inside the process is dropped: validation, UI, dates, parsing, a web
  framework, a test tool, a helper that only builds, signs or converts what a
  client sends, and a driver for something on the same machine (a local
  browser, a local process). Judge from the package name and the sampled
  operations. Where you cannot tell, keep it: the proof below settles it.

For an `env_var_url` row the target is the variable's name. Name the host it
stands for where the code gives the variable a default.

For each target you keep, fetch its call sites:

```
list_external_calls({{SCOPE}}, target: "<target>", limit: 50)
```

One page is enough: the targets row already holds the count of call sites.
Where the target has more sites than the page, say that the services and files
you name come from its first 50. The filter matches any target that contains
those words, so an answer can hold rows of another target (`github.com` also
brings `api.github.com`): use only the rows whose target is the one you asked
for. From each row read its service, file, line and operation, and nothing
else.

Open one call site for the target. Where its sites sit in the own files of
more than one service, open one in a second service's file as well. A file
several services bundle is one place, not one for each service. Class the
target:

- **OUTSIDE SERVICE**: another company's API or hosted product.
- **STORE**: a data store, queue, bucket, function or model that a cloud
  provider runs for the team, whichever provider it is.
- **NOT OUTSIDE**: the site you opened shows the call stays inside the process,
  or that the code serves requests there and makes none. Name it with the
  reason.
- **CAN'T TELL**: you could not read a site. Say which.

Quote the call line the row names. Where that line does not show the target
(a call on a client object, a local wrapper, a variable holding the address),
give a second line that does, with its own file and line: the host, the
client's construction, or the default of the environment variable. One step
back is enough: do not follow it further. Count the sites outside production
code (step 3 gives the rule) apart from the rest, and say so when all of them
are: the product itself does not make that call.

Return one row per kept target: the target, its class, the services whose own
files call it, the number of call sites, what is called (the verbs or methods
the rows name), and one call site with its file, its line and the quoted line.
For a file several services bundle, name the file once and say it is shared: a
row's `services` lists every service that bundles it.

The targets answer also carries `unread_sites_by_target`: call sites Carrick
saw and could not read. Under `Also reached, call sites not read`, return
every target in it that leaves the system, judged from its name as the keep
rule above judges an `sdk` row, with its count. Put the count beside the row of a target your table already holds; a
target with no row in your table is listed on its own, and is still something
the system talks to.

Say what a target is and where it is called from. Do not say what data is sent
to it: the index holds the target, the operation and the place, not the body.
Where the one line you quote shows the payload plainly, you may say so for
that site and no other.

Count line: `F: <targets listed> targets listed, <targets kept> kept, <targets
classed> classed, <n> more with unread sites only`. Kept and classed are
equal, and `<n>` counts the targets listed on their own above. After it, name
the targets you dropped in one line (`Dropped as in-process: ...`), so every
row the index returned is accounted for.

## 3. Who is hit

A fix list a team can act on says who each item reaches. Do this once every
unit has returned, before you write the report, from the rows the units
returned. Open no source here.

**Set aside the copies outside production code.** A member is outside
production code when one whole word of its path says the product does not run
it: test, spec, e2e, eval, bench, vendor, script, example, fixture, mock,
fake, stub, harness, demo or generated, also in the plural. Split the path
into words at `/`, `.`, `-` and `_`: `billing.test.ts`, `store_fake.js` and
`prompt-harness/run.ts` are outside; `latest.ts` and `subscriptions/` are
not. A DUPLICATE or DIVERGED item whose every member is outside
production code stays in the fix list, in its last group, and you make no call
for it. An item with one member or more in production code is a production
item: its row marks the members outside production code, and you make no call
for those.

**Find the patterns.** For each DUPLICATE item left, name the part of the
system each of its production members sits in: its path cut after the folder
beneath `apps`, `packages`, `services`, `libs`, `lambdas`, `functions`,
`modules` or `crates`, and otherwise its repo with its first folder
(`apps/web`, `packages/ui`, `shop-api/lambdas/billing`, `shop-api/app`). Where
five or more items have exactly the same set of parts, that is one pattern:
those parts of the system each keep their own copy of the same module. The
report names it once, with its count, its items by name and one change for all
of them. You make no call for an item in a pattern. A DIVERGED item is never
in a pattern.

**Ask who calls the rest.** A DIVERGED item carries its line already, from
section C or E; where one does not, ask for it here. Then take the DUPLICATE
items left, the one with most members first and otherwise in the order section
C numbered them, 30 items at most. For each, ask once for each production
member, the first four as its row lists them:

```
get_callers({{SCOPE}}, function_name: "<name>", file: "<file>", depth: 2)
```

`<name>` is the name the item's row gives that member, which is the one on its
definition line, not the item's title. `<file>` is the member's path inside
its repo, as the index gives it, without the repo's folder in front. Where an
answer says no function of that name is in that file, write `name not in the
index` for the member and try no other name. Where you can start sub-agents, split the items so that no
sub-agent makes more than 24 calls (an answer can run to several thousand
tokens), give each its items with their members inline, and these words: `Load the carrick-audit skill. Run only
step 3's callers for these items, and return one Who is hit line for each.
Open no source and start no sub-agents.`

Read from each answer its `total_callers`, its `possible_callers`, and from
each row the `name`, the `file_path`, the `depth`, the `basis` and the first
name of the `chain`. Leave the rest of the answer unread.

Write one line for each item:

`Who is hit: <member file:line>: <n> functions call it directly (<p> more
possibly), from <the parts of the system their files sit in>; reached from
<the outermost callers, each as name (file), five at most>. <next member>:
... Not asked, past the first four: <members>. Outside production code, not
asked: <members>.`

Leave out a closing sentence that has no member to name.

- `<n>` counts the rows at `depth: 1` that are proven and whose file is in
  production code, by the rule above. A row is proven unless its `basis` says
  `possible`; most rows carry no `basis`. `total_callers` counts both depths,
  so it is not `<n>`. Say how many rows you left out as outside production
  code.
- `<p>` counts the rows at `depth: 1` whose `basis` is `possible`: the index
  could not prove the call is to this function. Leave the bracket out when
  there is none.
- The parts of the system are those of the `<n>` rows. Place a caller by its
  own `file_path`. For a function in a file several
  services bundle, `service` lists every service that bundles it, which is not
  who calls it.
- The outermost callers are the rows at `depth: 2`, and a row at `depth: 1`
  that no deeper row passes through, in production code only. Name the rows at
  `depth: 2` first, in the order the answer gives them. The index names them
  as functions. Call
  one a route handler, a tool or a job only where its name and file show it
  plainly (a function named for an HTTP method in a routes or pages folder, a
  `handler` in a service's entry file); otherwise give the name and the file
  and no more.
- Where `total_callers` is larger than the rows you were given, the answer was
  cut: write `at least <n>`.
- An answer with no rows is written `no recorded caller`. That is what the
  index holds. It is not proof that nothing uses the function: a callback, a
  value passed by name or a caller in another language is not recorded.

Order each group of the fix list by these lines: the item whose callers sit in
more parts of the system first (all its asked members together), then the one
with more functions calling it (its members' `<n>` added up), then the order
section C gave. An item whose every asked member reads `name not in the index`
or `no recorded caller` goes last in its group. Items past the 30 keep section C's order and
carry `Who is hit: not asked`.

## 4. Report

Before you write, check that you hold a count line for every unit of every
section and that its numbers are equal. Run now any unit that is missing, except C's proof units after a no to the second fair warning.

The report, in this order:

1. The `get_findings` first line. Then the estimate block you gave at the
   start, again. Then one line per section: rows the index returned, rows classed,
   and how many are in the fix list.
2. **The fix list.** Every REAL, DIVERGED, WRITTEN TWICE and DUPLICATE item,
   in four groups, each ordered as step 3 says:
   - **Start here.** What a user can hit: a REAL call that reaches no route, a
     REAL type break, every DIVERGED item in production code, and WRITTEN
     TWICE, DIFFERS.
   - **Patterns.** Each pattern from step 3 once: the folders, how many items,
     their names, and the one change that removes them all.
   - **Other copies in production code.** WRITTEN TWICE, SAME, then the
     DUPLICATE items, by who they reach.
   - **Copies outside production code.** The items step 3 set aside, by name,
     largest group first.

   A MODEL-STATED row from section A is not in the fix list and not under
   "Start here": a model stated it, the compiler did not prove it.

   Open the fix list with one line of counts for the four groups. Each item
   has its class, every file and line, its `Who is hit` line where step 3
   wrote one, and what the user sees or what it costs. A REAL item then gives
   the change in one line ("send createdAt from formatTaskResponse"). A
   DUPLICATE, DIVERGED or WRITTEN TWICE item instead carries four lines
   copied from its unit, in this order, each starting with its lead words:
   `Next edit:`, `Change:`, `Must stay the same:`, `Check:`, then a
   `Boundary:` line where the unit wrote one. In `Change:` add the callers
   that move, from the item's `Who is hit` line. Where a unit returned
   such an item without one of the four, write `not returned` after that lead
   word, and say in the fix list's count line how many items have a line not
   returned. Do not run the unit again. An item two
   sections found is one item. An item a unit could not prove to the end is not
   in the fix list: it is CAN'T TELL.
3. TYPE-ONLY and VARIANT items in a short list, as optional tidying.
4. **Calls only a model states**, from section A: how many of the rows taken
   had `source: candidate: model`, and then each one by name, with whether its
   line makes the call. Say these are stated by a model and not proved.
5. **Everything else the index returned**, section by section, so every row is
   accounted for: each FALSE, FALSE POSITIVE, OUTSIDE, NOT A COPY and CAN'T
   TELL row by name, with its class and the reason in a few words.
6. **What leaves the system**, from section F: one table of the outside
   services and one of the stores, each row with its services, call sites and
   one quoted call site; then the targets reached only through call sites not
   read, with their counts.
7. **What the index could not tell you**: calls compared against calls not
   compared, from section B; the call sites Carrick could not resolve, with the
   three largest reasons from `unread_sites_by_reason`; and the rows only a
   model states, from the map.
8. Every refused or failed call, including any you then worked around. An item
   you could not settle without it is CAN'T TELL with the reason `refused: <the
   command>`.
9. The protocols the items came from (HTTP, GraphQL, sockets, pub/sub, queues,
   RPC routers) and the ones that held none.

Not covered yet: routes nobody calls, functions nothing calls, routes that
change data without an access check, and what data each outside call carries.
The index does not yet record the facts these need (a caller in a page's form
or a template's script, a function passed as a value, an access check applied
as middleware or through an injected dependency, the body of an outbound
call), so a list of them would be mostly wrong. Say so in the report.

## 5. Act

Change nothing yet. Ask the user which items on the fix list to apply, and apply
only those.
