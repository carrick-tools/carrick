# TypeSidecar - Compiler-Based Type Extraction

The TypeSidecar is a warm-standby Node.js process that gives the Carrick analysis engine real TypeScript type resolution. It drives the compiler through `ts-morph`, so a type is whatever the compiler says it is rather than whatever a regex could reach.

## Overview

### Why a Sidecar?

1. **Accuracy**: type resolution through the compiler, not UTF-16 position arithmetic
2. **Inference**: a type at a location, whether or not the author annotated it
3. **Parallel startup**: spawned at CLI start; the SWC scan proceeds while it initialises
4. **Warm standby**: the process, and the program it built, survive between requests

### Capabilities

- **Capture**: emit a per-service declaration stub package with the compiler's own `.d.ts` emit (`capture_v2`)
- **Judge**: typecheck generated probes over those stubs in a scratch workspace, one verdict per matched pair (`check_v2`)
- **Inference**: resolve the type at a file/line locator, unwrapping framework machinery by the caller's rules (`infer`)
- **Definition resolution**: the as-written and fully-inlined structural form of a captured alias (`resolve_definitions`)
- **Compiler tools** (`carrick __tsq <repo root>`, `src/tsq-main.ts`): go to definition, references and the type at a quoted expression, one JSON line in and one out, answered through this engine's own project loader. A name whose import the project's configuration cannot resolve answers `not_resolved` (never a guess); an alias declared only in a bundler config is such a case (carrick#5521).

### The compiler and the options every program carries

The sidecar runs TypeScript 6.0.2: the version `ts-morph` 28 bundles, and the version of its own `typescript` dependency, pinned to match. Every program it builds (ts-morph projects, `ts.createProgram`, and the `tsconfig.json` the check hands to `tsc`) goes through `sidecarCompilerOptions` in `src/capture/compiler-options.ts`, which adds:

- `stableTypeOrdering`: a union's members and the properties of a mapped type print in one order whatever the process checked before, so the same request gives the same text in any process (carrick#2019).
- TypeScript 5's value for each option whose default TypeScript 6 changed (`strict`, `types`, `target`, `module`, `moduleResolution`, the interop options, `resolveJsonModule`, `noUncheckedSideEffectImports`, `libReplacement`), where the project's options leave it unset. A value the project sets is kept.
- `ignoreDeprecations: "6.0"`, so an option TypeScript 6 deprecates (`baseUrl`, `moduleResolution: "node"`, `target: "es5"`) still loads without an error.

A type printed at an enclosing node goes through `src/print-type.ts`, which runs the compiler's `typeToString` without the module-specifier host TypeScript 6 added: a module the print names is written as the file that declares it (`import("/repo/src/model").Model`), not relative to the file it was printed from, so one type prints one text from any file.

## Building

```bash
cd src/sidecar
npm install
npm ci --prefix lister   # the bundler the lister artifact test builds with
npm run build   # tsc, output in dist/
npm test        # node --test over dist/test
```

`npm test` runs the COMPILED tests, so a stale `dist/` makes the suite lie. The Rust integration tests spawn `dist/src/index.js` for the same reason; the pre-commit hook rebuilds it.

### Build stamp

`npm run build` also writes `dist/src/engine-stamp.json`: a sha256 over `package.json`, `package-lock.json`, `tsconfig*.json` and `src/**` (not `test/**`), by `scripts/write-engine-stamp.mjs`. The scanner (`src/engine_stamp.rs`) logs it on every spawn. An engine found in a source checkout (the compile-time `src/sidecar` folder or the relative `src/sidecar` fallback) is re-hashed and refused when the stamp is missing or differs. An engine from `CARRICK_SIDECAR_DIR` or next to the binary is never refused; a missing stamp is a warning. Both packagings copy `dist/src`, so the stamp ships with them. The two hashes must stay identical: `tests/engine_stamp_test.rs`.

### The surface lister artifact

```bash
npm run build
npm ci --prefix lister
node lister/build.mjs --tag <release tag> --source-sha <commit>   # default --out dist/lister
```

Bundles `dist/src/index.js` into one self-contained ESM file, `carrick-lister.mjs`, with every dependency inlined, the TypeScript default library included. Beside it, `carrick-lister.manifest.json` holds `tag`, `source_sha`, `entry`, `node_floor` (`22`), `protocol` (`sidecar-stdio`, this README's protocol) and `files` (each file's sha256). Every release attaches both files (`.github/workflows/wasm-artifact.yml`), and carrick-cloud's library store pins them to run `list_library_surface` on packages as published (carrick#1660). The artifact runs on Node 22, the store's runtime; `test/lister/lister-artifact.test.ts` checks that it reads nothing outside its own file and the package directory it is given. The bundler has its own manifest in `lister/`, so the sidecar's install, which every Action run repeats, does not carry it.

## Usage

### From Rust

The sidecar is managed by `TypeSidecar` in `src/services/type_sidecar.rs`:

```rust
use crate::services::type_sidecar::TypeSidecar;

// Spawn at CLI startup and start init in the background (non-blocking)
let sidecar = TypeSidecar::spawn(&sidecar_path)?;
sidecar.start_init(&absolute_repo_path, None);

// Requests block until the sidecar is ready, then until they answer
let result = sidecar.resolve_all_types(&explicit_symbols, &infer_requests, None, None)?;
let captured = sidecar.capture_v2(&repo_root, service_name, &anchors, &out_dir, None, None)?;
```

### Standalone

```bash
node dist/src/index.js
```

Then write one JSON request per line on stdin. Every example below is a real request: they are validated against `src/validators.ts`, which is the authority on the shape.

The schema drops a key it does not declare, so a new request field goes in three places: the request's type (`src/types.ts`, or `src/capture/api.ts` for a capture anchor), the schema, and the Rust client's struct. The build fails on a key the type and the schema do not both declare, and a test in `src/services/type_sidecar.rs` reads every request the client writes through the built schema (carrick#1980).

## Message Protocol

JSON over stdio:
- **stdin**: one JSON request per line
- **stdout**: one JSON response per line, and nothing else
- **stderr**: logs

Every request carries `request_id` and `action`. Every response echoes `request_id` and carries `status`.

The process exits when stdin closes, and when the process that started it is gone: it compares its parent with the one it started with once a second, so it ends even when another process still holds its stdin open (carrick#2029). A handler that is running finishes first.

### One request at a time, and progress frames

The sidecar handles requests in order, one at a time. `bundle`, `infer`, `capture_v2` and the other compiler actions are synchronous: the handler blocks the event loop until it returns, so a request sent meanwhile waits in the pipe, and nothing can cancel the one that is running. A client that stops waiting for an answer must kill the process and start another; a request sent to the old one would queue behind work nobody reads.

A request may answer with more than one frame. Before its one terminal frame (`success` or `error`), it can write any number of progress frames under the same `request_id`:

```json
{ "request_id": "7", "status": "progress", "phase": "infer", "message": "1200 of 5000" }
```

A client must skip progress frames rather than treat the first frame as the answer. Each one says a unit of the request's work finished, so a client's deadline should be the longest silence it accepts, restarted on every frame, not a limit on the whole request. The Rust client allows 900 s of silence, then kills the process and starts a fresh one scoped to the same root.

| Action | Progress frames |
|---|---|
| `infer` | One when the first request of the batch is done, then at most one every 1.5 s as more finish. `message` is `<done> of <total>`. |
| `retype_check` | As `infer`, counting the items judged. |
| `bundle`, `verify_library_claims` | One per program the request reads, when that program is ready. |
| `capture_v2` | One as it reaches each stage, `phase` naming it: `program` (the program the anchors are read in is being built), `anchors` (they are being resolved; `message` is `<done> of <total>`, starting at `0`, then at most one every 1.5 s), `emit` (declarations), `self-check` (the stub). The last one written says how far a capture whose process died had got. |
| `check_v2` | A keepalive every 1.5 s while it installs and checks; `phase` names the stage. |
| `position_rows` | As `infer`, counting the files walked, with `phase` `positions`. |
| `implementations` | As `infer`, counting the questions answered, with `phase` `implementations`. |
| every other action | None. |

Frames are written by the work itself, between units, except for `check_v2`, whose work runs in child processes. A handler that stops finishing units stops writing them.

### Which actions need a project

`init` resolves a project; `bundle`, `infer`, `retype_check`, `retype_prescreen`, `verify_client_semantics`, `verify_library_claims`, `list_library_surface`, `list_program_files`, `write_shadow`, `add_program_files`, `apply_changed_files`, `position_rows` and `implementations` read it and fail with `Sidecar not initialized` without it. The project itself is built lazily by the first of those requests, not by `init`; `list_program_files` never builds it.

`capture_v2`, `check_v2`, `resolve_definitions`, `health` and `shutdown` are stateless — they build whatever they need from the request and do not touch the init'd project.

`capture_v2` builds a program of its own, so in a process that has already built the init'd project the two stand side by side. The Rust client therefore starts a fresh process, scoped to the same root, before each capture, and asks once more of another fresh process if that one dies. When both die, the service is recorded with how each process ended and the stage its last progress frame named. The `resolve_definitions` that follows a capture is answered by that fresh process, which reads the stub and builds nothing of the service (carrick#1927).

### Actions

| Action | Needs `init` | Purpose |
|---|---|---|
| `init` | — | Point the sidecar at a repo/service root |
| `capture_v2` | no | Emit a per-service declaration stub package |
| `warm_capture` | no | Read ahead of a capture the files its analysis program is built from |
| `check_v2` | no | Typecheck matched pairs across captured stubs |
| `infer` | yes | Resolve the type at a set of locators |
| `retype_check` | yes | Judge untyped consumer calls by retyping them with the producer's response |
| `retype_prescreen` | yes | Say which consumer calls `retype_check` abstains for before any rewrite, without a producer type |
| `verify_client_semantics` | yes | Check claims about an HTTP client library against its type declarations |
| `verify_library_claims` | yes | Check library claims of every role against the package's own declarations |
| `list_library_surface` | yes | List a package's declared surface the way the verifier reads it, with its full-surface hash |
| `list_program_files` | yes | The files the program was built from, in order |
| `write_shadow` | yes | Writes the program as a shadow tree for a held-open TypeScript 7 compiler (`out_dir`, outside the checkout) |
| `find_site` | no | The node an old text's span named, found again in a new text by the slot it sat in (a call's n-th child, a `return`'s expression, an arrow body), nearest the old position; reads no program and no disk |
| `add_program_files` | yes | Add files to the program in a given order |
| `apply_changed_files` | yes | Set a diff's modified files, already on disk, in every built program; refuses a diff a text edit cannot express |
| `reach_graph` | yes | The import graph of every built program (builds the default one first), without statement texts, paths relative to the scan root |
| `reach` | no | The files a set of edits can reach in a `reach_graph` graph: `{ reached, augmented, exports_moved }` |
| `position_rows` | yes | Write the compiler's rows for every call, member access, comparison and identifier of a service's files (record-only) |
| `implementations` | yes | The implementations of the bodyless declaration each given call goes through |
| `resolve_definitions` | no | As-written and structural form of captured aliases |
| `bundle` | yes | Legacy symbol bundling (superseded by `capture_v2`) |
| `health` | no | Readiness and init cost |
| `shutdown` | no | Graceful exit |

#### `init` - Point the sidecar at a project

Resolves which tsconfig (or default patterns) the project will be built from and answers immediately. The ts-morph project itself is built by the first request that reads it — `infer`, `retype_check`, `bundle` or one of the library checks — and reused after that. So `init` costs the same on a repo with its dependencies installed as on a bare checkout, and the time a large program takes to build is charged to a request's deadline rather than to readiness (carrick#749).

Re-initialising re-scopes the sidecar to another root, and drops the previous project along with everything built over it.

```json
{
  "request_id": "1",
  "action": "init",
  "repo_root": "/absolute/path/to/repo",
  "tsconfig_path": "tsconfig.json"
}
```

`tsconfig_path` is optional and relative to `repo_root`. `tsconfig_snapshot` and `pinned_dependencies` are optional and carry another repo's compiler options / exact versions when the sidecar has to stand in for a tree it cannot see.

`workspace_source: true` is sent only to the process that writes `position_rows` (carrick#1910). Its programs also read every workspace package the install links into the checkout (a `node_modules/<name>` whose real path is inside the checkout and under no `node_modules`) from its source, through the package's own `tsconfig*.json` files, as a referenced project is read: an entry that names build output nobody built (`typings`, `types`, an `exports` target) lands on the source that output is written from. An output two of the package's configs write from different sources stays unresolved. Every other process leaves it unset, so `infer`'s text, which `check_v2` anchors on, does not move.

With no `tsconfig_path`, the project is built from `tsconfig.json`, `tsconfig.build.json` or `tsconfig.app.json` in `repo_root`, else from the nearest `tsconfig.json` in a directory above it, searched the way `tsc` searches and no higher than `scan_root`, the scanned repo's root. `capture_v2` takes the same `scan_root` and finds the same config. Without `scan_root` only `repo_root` is searched, and a service with no config there is built with default options (carrick#1776).

When the tsconfig `references` other projects, each file is typed under the project that owns it, found the way TypeScript's editor finds a file's project: the named config if it lists the file, else the first project its references reach (depth-first, in declared order) that does. `infer`, `bundle` and `retype_check` are answered by that project's program, built the first time a request needs it. `capture_v2` resolves each anchor in its owner's program and emits the surface once, under the project that owns the most anchors; an anchor from another project whose text names a module is demoted when the two projects' options differ. A file no project lists, and a request that names no file, uses the named tsconfig. A reference that cannot be read is skipped and reported (carrick#1604).

#### Deno projects

Unless a TypeScript config is explicitly selected, `init` and `capture_v2` discover
`deno.json` or `deno.jsonc`, including the containing Deno workspace. Pass the
service directory as `repo_root` and omit `tsconfig_path`. An explicit Deno
config must name the nearest Deno manifest for that service. An explicitly
selected ordinary TypeScript config or init snapshot keeps
the existing TypeScript loader.

Deno **2.9.4** must be installed on `PATH`. Prepare each Deno root with
`deno install --frozen --node-modules-dir=none` before scanning. Mixed roots
also need their normal npm installation for services using an explicit
TypeScript config. Carrick reads [Deno's module graph](https://docs.deno.com/runtime/reference/cli/info/)
with `deno info --json --frozen --node-modules-dir=none`, and resolves npm
exports and transitive types from its `npmPackages.localPath` cache entries.
This works without project `node_modules`. Root import maps, member overrides,
workspace exports, npm aliases, JSR redirects and type overrides come from
Deno. Missing dependencies remain unresolved, with details in capture errors,
the sidecar log and generated `resolution-diagnostics.json`. Forcing
`node-modules-dir=none` prevents application lifecycle scripts even when the
Deno config contains `allowScripts`.

The installed CLI's [`deno types`](https://docs.deno.com/runtime/reference/cli/types/)
supplies runtime declarations. The supported
runtime scopes are `deno.window` and `deno.ns`; `deno.unstable` uses declarations
present in that CLI's output. Worker scopes and arbitrary runtime library
combinations are unsupported. The sidecar uses its bundled TypeScript compiler,
so this is not a replacement for `deno check` or a promise to support every
Deno runtime API. Node builtin ambient types that are absent from `deno types`
need explicit type declarations; generated application clients must exist before
scanning. Neither is replaced with synthetic declarations.

Preparation writes only generated files under `.carrick/deno`. No source
`package.json` or user-maintained TypeScript config is required. Capture
rewrites resolved imports into the declaration tree, pins referenced npm
packages and scopes reachable runtime declarations to the producer. The
compatibility checker can then read the stubs without installing Deno.
If one captured tree references multiple versions of the same npm package,
capture fails explicitly because a single dependency pin cannot preserve both.

The Deno integration tests in `test/deno-project.test.ts` require Deno on
`PATH`; they report a skip when it is unavailable. CI must install the exact
version above so these tests execute. Run them after building:

```bash
node --test dist/test/deno-project.test.js
```

Response:
```json
{ "request_id": "1", "status": "ready", "init_time_ms": 523 }
```

#### `capture_v2` - Emit a service's declaration stubs

The v2 "tsc as serializer" capture. Stateless: it builds its own program from the service's tsconfig, aliases each anchor into a surface entry, and writes a stub package (declaration tree + `carrick-manifest.json` + exact-version pins) into `out_dir`. The full contract is `src/capture/api.ts`.

It writes nowhere else but a temp staging dir, the surface entry (placed inside the service's `rootDir`, where the compiler requires it, and deleted after emit) and, for Deno, `.carrick/deno`. `out_dir` is emptied first, so one that is or contains `repo_root` or `scan_root` is refused before anything is written (carrick#1748), and so is one inside either of them that does not sit beneath a `.carrick` directory (carrick#1768).

An anchor is one of four kinds, discriminated on `kind`:

```json
{
  "request_id": "2",
  "action": "capture_v2",
  "repo_root": "/absolute/path/to/repo/services/orders-api",
  "scan_root": "/absolute/path/to/repo",
  "service_name": "orders-api",
  "out_dir": "/absolute/path/to/.carrick/stubs/orders-api",
  "tsconfig_path": "tsconfig.json",
  "backfill_texts": { "Endpoint_c3d4_Response": "{ id: string; total: number; }" },
  "backfill_out_dir": "/absolute/path/to/.carrick/stubs/orders-api-backfill",
  "anchors": [
    {
      "kind": "symbol",
      "alias": "Endpoint_a1b2_Response",
      "symbol_name": "Order",
      "source_file": "src/types/order.ts",
      "anchor_origin": "llm-symbol",
      "array_depth": 1
    },
    {
      "kind": "handler_return",
      "alias": "Endpoint_c3d4_Response",
      "symbol_name": "getOrder",
      "source_file": "src/routes/orders.ts",
      "anchor_origin": "llm-symbol"
    },
    {
      "kind": "infer",
      "alias": "Endpoint_e5f6_Request",
      "source_file": "src/routes/orders.ts",
      "anchor_origin": "deterministic-infer",
      "line_number": 42,
      "expression_text": "req.body",
      "unwrap": "awaited"
    },
    {
      "kind": "infer",
      "alias": "Subscriber_a7b8_Producer_Response",
      "source_file": "src/events/orders.ts",
      "anchor_origin": "deterministic-infer",
      "line_number": 17,
      "param_name": "event"
    },
    {
      "kind": "literal",
      "alias": "Endpoint_0011_Response",
      "type_text": "{ ok: boolean }",
      "anchor_origin": "anchor-backfill",
      "source_file": "src/routes/orders.ts"
    }
  ]
}
```

`anchor_origin` is one of `llm-symbol`, `deterministic-infer`, `anchor-backfill`,
`manifest-placeholder`, `graphql-schema`. `graphql-schema` is a literal the
scanner printed from a GraphQL schema and the operation's document, for a call
whose generated module is not on the scanned tree. `manifest-placeholder` is an alias the driver's type manifest
declares but no type request reached: it is sent as a literal `unknown` so the
surface carries every alias the check will import, and the check's IsUnknown
gate reports the type as unknown rather than the export as missing.
An `infer` anchor with a `param_name` is read as that parameter of the handler
at or around its line, which is how a subscriber is anchored: what it receives
is its contract. A name no parameter has demotes the alias to `unknown` with
the reason recorded; the expression on the line is never read in its place.
An `infer` anchor's optional `infer_kind` is the kind of the inference request
it carries. A `call_result` anchor reads a call's result, so a locator that
lands on no call (a JSX element, or the line's first expression when that is
not a call or a wrapper of one) abstains as `unknown` with cause `not_located`,
the same rule the inferrer applies to that request.
A literal anchor's optional `source_file` names the file its text was printed
from; it joins the analysis program so names the text prints bare are found
declared, and is omitted for inline text that has no file.

`backfill_texts` (alias to literal type text) and `backfill_out_dir` ask for
the literal backfill in the same request (carrick#2041). An alias the capture
demotes (its anchor did not resolve, or its module's declaration emit was
skipped) that has a text there is captured again, re-anchored as a literal at
`anchor-backfill` origin, into `backfill_out_dir`, on the programs the first
surface was read and emitted on. The result then carries `backfill: {
backfilled, result }`: the re-anchored aliases and the second stub exactly as
a capture of the re-anchored set answers it. The caller keeps one of the two
stubs and deletes the other.

Response (`result` is a `CaptureStubResult`, abbreviated here):
```json
{
  "request_id": "2",
  "status": "success",
  "result": {
    "success": true,
    "stub_dir": "/absolute/path/to/.carrick/stubs/orders-api",
    "package_name": "@carrick/orders-api",
    "emitted_files": ["types/surface.d.ts", "types/src/types/order.d.ts"],
    "pinned_dependencies": { "zod": "3.23.8" },
    "unpinned_externals": [],
    "aliases": [
      {
        "alias": "Endpoint_a1b2_Response",
        "anchor_kind": "symbol",
        "symbol_name": "Order",
        "source_file": "src/types/order.ts",
        "anchor_origin": "llm-symbol",
        "serialization": "declaration_emit",
        "self_check": "ok"
      }
    ],
    "bare_checkout": false,
    "unresolved_dependencies": [],
    "ts_version": "5.8.3",
    "errors": []
  }
}
```

#### `warm_capture` - Read a capture's files ahead of it (carrick#5422)

Asked of a process the next `capture_v2` will be asked of, while the service's types are resolved in another. It builds the program over `files` under the options the capture's analysis program will use (the named tsconfig's own), binds it, and keeps the parsed files; the capture finds each already read, as long as it builds under the same options, and drops them once its anchors are read. Nothing is written to disk. A Deno service, a service with no tsconfig, or a request with no readable file keeps nothing and says why in `skipped`; the capture then reads as it always did. Answered once the files are read, with no progress frames.

```json
{
  "request_id": "2",
  "action": "warm_capture",
  "repo_root": "/absolute/path/to/repo/services/orders-api",
  "scan_root": "/absolute/path/to/repo",
  "tsconfig_path": "tsconfig.json",
  "files": ["src/routes/orders.ts", "src/routes/billing.ts"]
}
```

Response:

```json
{ "request_id": "2", "status": "success", "kept": 412 }
```

#### `check_v2` - Judge matched pairs

Assembles the given stub packages into a scratch synthetic monorepo, installs the pins, and typechecks one generated probe per pair. Stateless. It runs asynchronously (the install and the check are child processes): while they run it emits `status: "progress"` keepalives, then exactly one terminal `success` or `error` frame.

```json
{
  "request_id": "3",
  "action": "check_v2",
  "stubs": [
    { "service_name": "orders-api", "stub_dir": "/abs/.carrick/stubs/orders-api" },
    { "service_name": "web", "stub_dir": "/abs/.carrick/stubs/web" }
  ],
  "pairs": [
    {
      "pair_key": "http|GET|/orders/:id",
      "protocol": "http",
      "type_kind": "response",
      "producer": { "service_name": "orders-api", "alias": "Endpoint_a1b2_Response" },
      "consumer": { "service_name": "web", "alias": "Endpoint_9f8e_Response" }
    }
  ],
  "keep_workspace": false
}
```

`protocol` is one of `http`, `graphql`, `socket`, `pubsub`; `type_kind` is `request`, `response` or `both`. `workspace_root` is optional (defaults to the OS temp dir); `keep_workspace` keeps the assembled tree on disk.

A stub that serves a GraphQL schema may carry `graphql_types`, its SDL output types by name (`{ "Invoice": { "fields": { "total": { "non_null": { "scalar": "String" } } } } }`; a union is `{ "members": [...] }`; a leaf is `scalar`, `enum`, `list`, `non_null` or `type`). A GraphQL producer response pair may carry `graphql_root` (`{ "type": "Query", "field": "invoice" }`). With both, each built-in scalar leaf is compared in the type its scalar sends (`String`/`ID` a string, `Int`/`Float` a number, `Boolean` a boolean) and keeps the producer's own `null`/`undefined`; a custom scalar, an enum and a field the SDL does not name keep the JSON form (carrick#4403). Without them the response is compared in JSON form.

Progress frames, zero or more:
```json
{ "request_id": "3", "status": "progress", "phase": "installing", "message": "check installing" }
```

Terminal frame (`result` is a `CheckResult`, abbreviated):
```json
{
  "request_id": "3",
  "status": "success",
  "result": {
    "success": true,
    "workspace_dir": "/tmp/carrick-check-xxxx",
    "isolation": "pnpm",
    "install_ok": true,
    "ts_version": "5.8.3",
    "verdicts": [
      {
        "pair_id": "8f1c0a2b",
        "pair_key": "http|GET|/orders/:id",
        "bucket": "compatible",
        "codes": []
      }
    ],
    "degraded_services": [],
    "errors": []
  }
}
```

A check that fails part way (no vendored pnpm, a failed install, a compiler that exits with nothing to parse) still answers its `result` beside `status: "error"`, with one verdict per pair. A pair the failure stopped is `unverifiable` and its `diagnostic` names the failure with the installer's or compiler's output. A pair the capture had already decided (a deep `any` or `unknown`) keeps that verdict. `errors` says why the run failed. A frame with no `result` failed before it could judge any pair.

A verdict's `diagnostic` (present on a mismatch) is the compiler's own text, followed by the fields that differ: which side does not send a field the other requires, which field is sent under a name the other does not declare, which are optional on one side and always present on the other, and where two member types disagree. The list is capped and says how many it did not name. It is walked over the same two types the judge compared, with the compiler's own assignability relation, so it never names a field the verdict does not rest on and never changes a verdict.

An `http` pair is judged on the form JSON puts on the wire. A value with a `toJSON()` method travels as what it serialises to, so a producer returning `Date` where the consumer reads `string` is not a drift, and a consumer that sends a `Date` in a request body satisfies a producer declaring `string`. The transform applies to the SENDING side in each direction, which is where serialisation happens: a consumer declaring `Date` for a response is still a mismatch, because no `Date` ever arrives. A GraphQL producer response is judged the same way, after the envelope unwrap: the server sends each leaf through its scalar's `serialize`, so a resolver's `Date` reaches the client as a string. A GraphQL request, and socket and pub/sub payloads, are judged as declared until the codec their library uses is a known fact. `bigint` is left alone — `JSON.stringify` throws on one, so it is a real problem, not a wire difference.

A verdict that is not a fact (`resolved: false`) says which side is to blame in `unresolved_side` (`producer` or `consumer`) when one is: a gate, a missing export, poison or a deep `any`/`unknown` on that side. It is absent when neither side is to blame.

#### `retype_check` - Judge an untyped consumer call

A consumer call with no type argument (`await api.post('/orders')`) returns `any`, so check_v2 has nothing to compare. `retype_check` rewrites the call in memory to state the producer's response type, type-checks the consumer file before and after, and reports every diagnostic the rewrite added. Each one is a place the consumer uses something the producer does not return. It runs in the init'd project, because the consumer's file only type-checks there, and it restores the file before it answers.

The call is located the way `infer` locates a `call_result`: by span, else by `expression_text` near `expression_line`. A call that already states a type argument has it replaced. A call to a generic gets one inserted. A call with no type parameter is not retyped. `wire: true` compares the form JSON puts on the wire, as check_v2 does for `http`.

An item with `procedure_path` (the procedure's key path, `orders.list`) is a procedure call, whose own type is the router's (carrick#937), so nothing is stated at it. The call is the one on `line_number` whose callee ends `.orders.list.<op>`. The file is type-checked as it is and again with only the output erased: the call's result to `any` when it is the output, or else only the member that carries it, keeping that member's `null`/`undefined` so an error the client's own envelope raises stays. Each diagnostic present as-is and gone when erased is a `mismatch` (never `wider`). Before that, the call's awaited result, or one of its members for an envelope such as `{ data }`, must be `producer_type` or its JSON wire form, each way assignable; otherwise the item abstains with `does not carry the procedure's output`, as it does when no or two calls match, the result is discarded or escapes, or it reads as `any`/`unknown` (an `any` member abstains only an empty diff). `wire` and `producer_unwidened_type` are not read.

```json
{
  "request_id": "5",
  "action": "retype_check",
  "items": [
    {
      "item_id": "web/Endpoint_9f8e_Response",
      "file_path": "/abs/web/src/orders.ts",
      "line_number": 12,
      "expression_text": "api.post('/orders')",
      "expression_line": 12,
      "producer_type": "{ id: string; total: number; }",
      "wire": true
    }
  ]
}
```

Response:
```json
{
  "request_id": "5",
  "status": "success",
  "outcomes": [
    {
      "item_id": "web/Endpoint_9f8e_Response",
      "outcome": "mismatch",
      "diagnostics": [
        { "line": 13, "code": 2339, "message": "Property 'totalMinutes' does not exist on type '{ id: string; total: number; }'." }
      ]
    }
  ]
}
```

`budget_ms` (optional, default 600000) caps the time one request spends; the items it does not reach abstain. The scanner sends a service's items one file a request, so a request that fails costs only its own file's calls (carrick#1945). The first request goes to the scan's own process; the rest go to a pool of processes scoped to the same service, each request to whichever is free next (carrick#1996). A service has no time limit of its own: its requests go on while they keep finishing. The scan's whole retype has one ceiling (`RETYPE_SCAN_CEILING`, carrick#2021); once it passes, no request is sent, and the items of a request it did not send abstain in the same words, followed by "for the whole scan". `outcome` is `mismatch`, `agrees`, `wider` or `abstain`. `wider` answers an item that also carries `producer_unwidened_type`, the producer's response as its handler returns it with no literal widened (an `infer` response's `unwidened_type_string`): the published type added diagnostics and this one added none, so the producer's type is wider than what it sends (carrick#1516). Its `diagnostics` are the published type's. An abstention carries a `reason`: the call was not found, nothing reads its result, its result escapes to readers outside the file's own type-check (returned from a function with no declared return type, or bound to an exported name), the type parameter it would fill does not carry the response, the call takes no type parameter, the producer's type names something the consumer's program cannot resolve, or the producer's type, as the consumer's program reads it, is `unknown` as a whole or at a member, or is `any` there and the rewrite added no diagnostic (the reason names the member, e.g. `'unknown' at 'session'`). An `any` member can hide a diagnostic but never add one, so the diagnostics found beside it still make a `mismatch`. Diagnostics the file had before the rewrite never count.

#### `retype_prescreen` - Decide a retype's abstentions before any rewrite

Takes `retype_check`'s items without `producer_type`, `producer_unwidened_type` or `wire`, and answers one `prescreens` entry per item, in order: `{ item_id, reason }` when `retype_check` would abstain for that call before any rewrite (the call is not found, nothing reads its result, its result escapes the file, or no type can be stated at it), and `{ item_id }` when only the rewrite can decide it. The reasons are `retype_check`'s own, read by the same code; none depends on the producer's type. The scanner asks it in each service's own analysis, after adding the calls' files to the program, so a consumer whose calls all abstain here builds no retype program (carrick#3132). A call the prescreen throws on is left to `retype_check`. An entry may instead carry `fresh_type_reason` (carrick#3158): the "does not reach its result" reason `retype_check` gives for any stated type that is a new object type, set when the type argument the rewrite fills appears in the call's result only as a conditional's check or extends type, or not at all (rule in `src/retype-selector.ts`). It is never set beside `reason`. The scanner applies it only when the producer's type is exactly one non-empty object type literal (or an array of one) with no `toJSON`; for any other producer type the same call can reach a slot, so the rewrite decides it. An entry may also carry `undefined_free_reason` (carrick#3165): the same sentence for a call whose result stays deferred, quoting the call's own result before any rewrite. The call has a written type argument and a free type parameter among the written companions, so the result is the library's `Awaited` of a conditional on it, and every member the reach test reads holds an `undefined` the stated type never put there (rule in `src/retype-deferred.ts`; needs `strictNullChecks`). It is never set beside `reason` or `fresh_type_reason`. The scanner applies it only when the producer's text has no top-level `undefined`; a stated type that has one reaches a member, so the rewrite decides it.

```json
{
  "request_id": "6",
  "action": "retype_prescreen",
  "items": [
    {
      "item_id": "web/Endpoint_9f8e_Response",
      "file_path": "/abs/web/src/orders.ts",
      "line_number": 12,
      "expression_text": "api.post('/orders')",
      "expression_line": 12
    }
  ]
}
```

Response:
```json
{
  "request_id": "6",
  "status": "success",
  "prescreens": [
    { "item_id": "web/Endpoint_9f8e_Response", "reason": "the consumer never reads the response" }
  ]
}
```

#### `verify_client_semantics` - Check a client library's claimed call shapes

The scanner reads a call through an HTTP client library (its base-URL factory, its verbs, its request call) only after this action has checked each claim about that library against the package's own type declarations (carrick#1564). A claim is checked on a receiver: `export`, the export itself, or `instance:<factory>`, what that factory member of the export returns. Module resolution starts at `from_dir`, the absolute service root, under the compiler options `init` resolved: a probe file there imports the export, inside the service's program, and is removed before the action answers.

```json
{
  "request_id": "6",
  "action": "verify_client_semantics",
  "from_dir": "/abs/web",
  "checks": [
    {
      "claim_id": "@fixture/http@1:default:factory:create",
      "package": "@fixture/http",
      "export": "default",
      "receiver": "export",
      "claim": { "kind": "factory", "member": "create", "base_url_key": "baseURL" }
    },
    {
      "claim_id": "@fixture/http@1:default:verb:post",
      "package": "@fixture/http",
      "export": "default",
      "receiver": "instance:create",
      "claim": { "kind": "verb", "member": "post", "method": "POST" }
    },
    {
      "claim_id": "@fixture/http@1:default:request:():config",
      "package": "@fixture/http",
      "export": "default",
      "receiver": "export",
      "claim": { "kind": "request", "member": null, "args": "config", "url_key": "url", "method_key": "method" }
    },
    {
      "claim_id": "@fixture/http@1:default:verb:fetch",
      "package": "@fixture/http",
      "export": "default",
      "receiver": "export",
      "claim": { "kind": "verb", "member": "fetch", "method": "GET" }
    }
  ]
}
```

Response:
```json
{
  "request_id": "6",
  "status": "success",
  "semantics": [
    { "claim_id": "@fixture/http@1:default:factory:create", "receiver": "export", "verdict": "verified" },
    { "claim_id": "@fixture/http@1:default:verb:post", "receiver": "instance:create", "verdict": "verified" },
    { "claim_id": "@fixture/http@1:default:request:():config", "receiver": "export", "verdict": "verified" },
    { "claim_id": "@fixture/http@1:default:verb:fetch", "receiver": "export", "verdict": "failed", "reason": "method_not_member_verb" }
  ],
  "semantics_modules": [
    { "package": "@fixture/http", "resolved_file": "/abs/web/node_modules/@fixture/http/index.d.ts", "installed_version": "1.4.2" }
  ]
}
```

`semantics` holds exactly one result per check, in request order. The claim kinds are `factory`, `verb`, `verb_body` (`args` `path_body` or `path_options`, optional `body_key`), `request` (`member` null means the receiver itself is called; `args` `config` with `url_key`, or `path_options`; `method_key`) and `request_body` (the same `member`, `args`, `url_key` and `method_key` as its `request` claim, plus `body_key`). `verdict` is `verified` (the declarations satisfy the claim), `failed` (they resolved and contradict it) or `unchecked` (they could not be read); `reason` is absent exactly when `verified`. The scanner drops `failed` and `unchecked` alike.

A verified claim becomes a fact the scanner can report on, so a claim verifies only where the declarations say so positively. The definitions the predicates use:

- **Accepts string**: `string` is assignable to the type, and some part of it other than `null` and `undefined` is string-like (`string`, a string literal or template, or `string & {}`). `any`, `unknown`, `{}` and `Object` accept a string without saying anything about one.
- **Declared property**: a property the checker lists on the type's apparent type, with `null` and `undefined` removed. It does not count when:
  - it comes from an index signature;
  - it is a member of `Object`, `Function`, `Array` or a primitive's wrapper (`constructor`, `toString`, a string's `length`);
  - it is typed `never`, or only `undefined`;
  - none of its declarations is in an installed package or the default library, so a member only the service's own module augmentation adds does not count. A member a mapped type makes has no declaration of its own. It counts when it reaches the type along a path of types the library alone declares: an intersection's parts that list it (`type Client = {...} & Record<Alias, Fn> & Fn`), or an interface's base types that list it, at any depth. It does not count when the service's own `declare module '<this package>'` (or subpath) or `declare global` block declares a member of that name, compared without case: the service can add a key to the interface a library mapped type iterates (`Record<keyof MethodMap, Fn>`).

A member's call signatures count the same way: an overload the service adds to a library member is not the library's.
- **Open** (a `path_body` body): `unknown`, or a type parameter with no constraint (or a constraint of `unknown` or `any`). `any` is not open: a declared `any`, an unresolved type and a defaulted type argument all read as `any`.
- **Says nothing**: `any`, `unknown`, an unconstrained type parameter, an object type with nothing declared on it, or an element of a rest parameter typed by a type parameter. Where the claim needs a type that says nothing, the verdict is `unchecked` (`member_untyped`), not `failed`.
- **Where a key or a string is looked for**: a parameter is read through a rest parameter's element and through a type parameter's constraint, so `extend<T extends Array<Instance | Options>>(...items: T)` is read as `Instance | Options`. A key the whole type does not declare may come from one constituent of a union, when that constituent is an object type (not a function type) and the key there passes the check the claim needs (accepts string, or a method literal for a method key). So `extend(defaults: Options | ((parent: Options) => Options))` reads its base-URL key through `Options`. A request's keys (url, method, and a `request_body` claim's body key) must all come from ONE config object: for a union, from one member that is an object type and not a function type. Keys split across members (`{ url } | { method }`) describe no call anyone can make. A `verb_body` claim's body key keeps the whole-type rule, and an open body is read as declared.

The package's declarations must be the installed package's. A file is installed when its path, relative to the service root (symlinks resolved), has a package directory after its last `node_modules` segment (two segments for a scope) holding a `package.json`. That covers a pnpm store and an install hoisted above the service root. A service source file in a directory that happens to be named `node_modules`, or a repository checked out under a `node_modules` ancestor, is not installed. The default library counts as installed.

The resolver and the checker must land on the same installed file. With two installs of the same name and version, TypeScript makes one a redirect to the other. The resolver's copy may then be a redirect whose target is the checker's file, provided that target is itself installed. The installed package must also be the one named: by the resolver's `packageId`, by its separate `@types` package (`@types/scope__name` for a scoped one), or, for an `npm:` alias, by the directory the installer named after the alias while its `package.json` is the one `packageId` names. A `paths` alias that points the name at another installed package, or at a copy outside `node_modules`, is not it. Under pnpm the resolver returns the alias target's realpath, whose directory names the target, so a pnpm alias reads `module_local`. The reasons:

| Verdict | Reason | Meaning |
|---|---|---|
| `unchecked` | `module_unresolved` | The package does not resolve from `from_dir` (not installed, no `node_modules`) |
| `unchecked` | `module_js_only` | It resolves to JavaScript with no declarations |
| `unchecked` | `module_local` | Its types are not the named installed package's: a `paths` alias (to the service's code or to another installed package), a `declare module` block (a shorthand one included) that stands in for the package, or a pnpm `npm:` alias |
| `unchecked` | `export_missing` | The module has no value export of that name |
| `unchecked` | `export_untyped` | The export is `any` or `unknown` |
| `unchecked` | `factory_unresolved` | `instance:<f>`: `f` is not a callable member, no overload builds from an options object, what it builds says nothing (including a conditional return with an `any` branch), or a `factory` claim for `f` in the same request holds on a different overload. Also a `factory` claim whose declared option is there but whose result says nothing |
| `unchecked` | `member_untyped` | The member, parameter or key the claim needs is typed so that it says nothing |
| `unchecked` | `receiver_invalid` | The receiver is neither `export` nor `instance:<factory member>` |
| `unchecked` | `budget` | The request ran out of `budget_ms` (optional, default 600000) before this check |
| `failed` | `member_missing`, `member_not_callable` | The member is not declared on the receiver, or has no call signature |
| `failed` | `method_not_member_verb` | A `verb` claim's method is not its member upper-cased (ASCII letters only), or not `GET POST PUT PATCH DELETE HEAD OPTIONS` |
| `failed` | `path_not_string` | No signature of the verb takes a string first |
| `failed` | `param_missing` | No signature has the parameter the claim needs there (a request's config must be an object type) |
| `failed` | `body_not_open` | A `path_body` verb's body parameter is not open |
| `failed` | `options_not_object` | A `path_options` verb's second parameter is not an object type with a declared property |
| `failed` | `key_missing`, `key_not_string` | The claimed key is not a declared property, or does not accept a string (a method key may accept an HTTP method literal instead) |

When no overload satisfies a claim, the reason is the one from the overload that got furthest, and at the same depth `unchecked` wins. A `request_body` claim reads the signatures its `request` claim selects. `semantics_modules` says how each package resolved, for logs.

#### `verify_library_claims` - Check library claims of every role (carrick#1616)

The wire is pinned on carrick#1564 (comment 5937606126, section 3, as amendment 2, comment 5939543981, changes it); where this section and the contract disagree, the contract wins. A claim says what a package's export does (its role, from a closed list) and where each part of a call through it sits, and the role alone picks which checks it needs. Same probe file, module resolution rules and definitions ("declared property", "accepts string", "says nothing") as `verify_client_semantics`, which converts each of its checks into this shape and answers through the same code (`http_client` keeps the #1564 checks and reasons exactly).

```json
{
  "request_id": "7",
  "action": "verify_library_claims",
  "from_dir": "/abs/worker",
  "budget_ms": null,
  "checks": [
    {
      "claim_id": "@fixture/queue@2:default:make:task",
      "package": "@fixture/queue",
      "export": "default",
      "role": "broker",
      "receiver": "export",
      "claim": { "kind": "make", "form": "call", "member": "task", "name": { "arg": 0, "key": "id" }, "handler": { "arg": 0, "key": "run" },
                 "key_labels": { "id": "name", "description": "not_name" },
                 "name_scope": { "scope": "service", "namespace": "task" }, "picker": "<model>/<question set>" }
    },
    {
      "claim_id": "@fixture/queue@2:default:op:send:trigger:instance",
      "package": "@fixture/queue",
      "export": "default",
      "role": "broker",
      "receiver": "instance:task",
      "claim": { "kind": "op", "op": "send", "member": "trigger", "of": "instance:task",
                 "name": { "bound": "maker" }, "payload": { "arg": 0 } }
    },
    {
      "claim_id": "@fixture/queue/v2@2:default:op:send:trigger:export",
      "package": "@fixture/queue/v2",
      "export": "default",
      "role": "broker",
      "receiver": "export",
      "claim": { "kind": "op", "op": "send", "member": "trigger", "path": ["tasks"], "on": "export",
                 "name": { "arg": 0 }, "payload": { "arg": 1 } }
    }
  ]
}
```

A slot is `{ "arg": n }` (argument `n`, 0-based) or `{ "arg": n, "key": "k" }` (property `k` of the object passed there). An op's `name` may instead be `{ "bound": "maker" }` (the maker's `name` slot bound it to the instance) or `{ "bound": "scope" }` (the scope member bound it). `picker` and `name_scope` travel with the claim and are never read.

| `kind` | Fields | Says |
|---|---|---|
| `make` | `form` (`call` or `new`), `member` (null: the export itself), `base?`, `prefix?`, `name?`, `handler?` (each a slot), `key_labels?` | How an instance is made. A definition (`task({ id, run })`) is a maker with a keyed `name` and `handler`; a queue (`new Queue("emails")`) is one with a positional `name`. |
| `scope` | `member`, `name?`, `path?`, `on?`, `of?`, `key_labels?`; routes: `runs?` + `yields?`, `mounts?`; procedures: `collects?`, `merges?`; `passes?` | A member that returns a receiver bound to a name (a channel, room or queue). It carries exactly one of `name`, `collects`, `merges` and `passes`, or none when it binds (`mounts`, or `runs` with `yields`); else `unchecked claim_invalid`. `mounts: { arg, key?, handle: true }` takes a middleware, judged as a handler slot (`handler_not_function`, `handler_untyped`); without `handle` the receiver must fit the slot (`mounts_not_instance`). `handle` on any other slot is `claim_invalid`. `passes: true` stands alone: the member's value is its receiver (`routes()`), its call takes no string the claim leaves unread (`failed name_ambiguous`), and it opens no `>scope:` receiver |
| `op` | `op` (`request`, `send`, `receive`, `execute`), `member` (null: the object itself), `path?`, `on?`, `of?`, `name?`, `payload?`, `handler?`, `ack?`, `key_labels?`; HTTP only: `method?`, `method_key?`, `options?` | A member that acts on the wire |
| `reserved` | `member`, `name`, `path?`, `on?`, `of?` | A name the library emits itself, spelled in one of that member's parameters |
| `result` | `form` (`make` or `op`), `member`, `path?`, `on?`, `of?`, `result` | Which part of what the call returns holds the response body: `result` is exactly one of `{ whole: true }`, `{ member: [name] }` or `{ parse: method }`. Verified when it is a `result_candidates` entry of at least one overload of `member` (carrick#2817); otherwise `failed` with `result_not_candidate`. A make or op claim may also carry `result`; it is not read there, so that claim's verdict is the same with or without it |

`path` is the member path from the receiver to the object `member` sits on (`client.tasks.trigger`). An op, scope or reserved name says which receivers it is for with `on` or `of`, never both: `on` is `export`, `instance` (every instance of every maker) or `both`; `of` is exactly one receiver, by its receiver id (`instance:new`, `instance:connect>scope:channel`). A member on the export and on one maker's instances is two elements.

The receiver is `export`, `instance:<member>` (what `export.member(...)` returns), `instance:()` (what calling the export returns), `instance:new` (what `new export(...)` builds) or `instance:new:<member>` (what `new export.member(...)` builds), optionally followed by `>scope:<path.member>` (what that scope member returns on it, its `path` joined by `.`), or `type` (carrick#2977): the export is a type, read as `declare const v: Export;` at its declared type-parameter defaults. Only a claim with `of: "type"` is read on `type`, and no scope step follows it; an export with no type meaning, or one whose type parameter has no default, answers `unchecked` `type_unresolved`.

Rules for the message roles (`broker`, `in_process_bus`, `socket`) and `invoke_client` (a client that calls a deployed function by its name, carrick#3439; it checks only `request` ops, and the function's handler is declared in `carrick.json`, never read from a library):

| Rule | Reason when it does not hold |
|---|---|
| An element carries `on` or `of`, not both, and `of` is a receiver id a maker or scope builds (not `export`) | `unchecked claim_invalid` |
| A maker is checked on the receiver `export`; an element with `of` only on that receiver; one `on` the export only there, `on` instances only on an instance; `on` never on a receiver a scope returns | `unchecked receiver_invalid` |
| A member (and each `path` hop) is declared by the receiver's home packages: the named package and its `@types` package, the packages its export is re-exported from, and the package that declares the receiver's type (a hop adds the package that declares its type). Never the runtime's type packages, never only another package's base. A base the class binds with a concrete type its home packages declare (`extends Emitter<L, E, OwnReservedEvents>`) counts as declared. | `failed member_inherited` |
| A claim that names a runtime module itself (`node:events`) reads the runtime's types package's ambient `declare module` block, reports that package's installed version, and has that package as its home (contract amendment 1, A1). A bare name (`events`) is a registry package's, a `node:` block only the service writes is not the runtime's, and HTTP reads `node:` as #1564 does. | `unchecked module_local` |
| A claim on the language's own library names a default-library file as `lib:<lib file>` (`lib:lib.dom.d.ts`) and a global it declares as its export (carrick#2445). The global is read as `globalThis.<name>`, its home is the default-library file set (a member the service's own `declare global` block adds is not), and its installed version is the compiler's, so the store keys it `lib:lib.dom.d.ts@<typescript version>`. A global the file does not declare, or a file the program's `lib` setting does not load, is missing; a type-only global has no value to read. | `unchecked export_missing` |
| A hop typed `any`, `unknown` or `{}` | `unchecked member_untyped` |
| The name slot accepts a string and is not a key of a concrete index-signature map. A key of a map the library takes as a type parameter (an event map defaulting to an index signature) reads as a string slot (amendment 2, B6). | `failed name_not_string` / `failed name_index_key` |
| A positional `base` or `prefix` accepts a string | `failed slot_not_string` |
| Strict D2: every other string-accepting argument or key at the call is assigned a part by the claim or labelled `not_name` in `key_labels`; at most one key is labelled `name`, and only the claim's own name key. A positional string cannot be labelled, so it always competes. A rest parameter the claim leaves unassigned competes when its element accepts a string or when the verifier cannot read it (`...args: Rest<B>`, a conditional on a type parameter). An argument or key is read as a name there would be, so one typed by a conditional counts when one of its branches takes a string (carrick#1687). A `not_name` label for a key the overload does not declare is ignored. | `failed name_ambiguous` |
| A `send` carries a payload slot; the name alone, or no name, describes no call | `unchecked claim_invalid` |
| A callback is not a payload; name and payload never share an argument | `failed payload_is_function` / `failed slots_overlap` |
| Handler and ack slots are functions with a declared signature (`Function`, `any`, `unknown`, `(...args: any[])` say nothing) | `unchecked handler_untyped` / `failed handler_not_function` |
| A `handler: { arg, key?, or_file: true }` (a make's or an op's handler only; elsewhere `claim_invalid`) takes the function or the path of a file that exports it: its string-like parts and the platform `URL` (a default library file's, or the runtime's `url` types') are dropped, and at least one function with a declared signature must remain | `unchecked handler_untyped` / `failed handler_not_function` |
| Keys at one argument come from one union member | `failed key_missing` |
| A maker is read on every overload that holds (across every maker claim of the request for it); each instance op must hold on every instance type those overloads return. A generic maker or scope is read at its declared type-parameter defaults (amendment 2, B6): what TypeScript gives a call with no argument and no type argument, so a default, else a constraint `unknown` does not satisfy, else `unknown`. A maker returning `any`, or a generic with no default and no constraint, builds nothing | `unchecked maker_unresolved` |
| Instance and scope ops travel in the same request as a maker or scope claim that verifies | `unchecked maker_unverified` / `unchecked scope_unverified` |
| A name `{ "bound": ... }` needs a maker with a `name` slot, or a scope | `failed name_unbound` |
| An export given two roles in one request | `unchecked role_conflict` |
| A `workspace:`, `file:`, `link:` or `portal:` dependency (until its own source is verified, #1666) | `unchecked module_workspace` |
| `graphql_client`, `server_framework` and `none`, an `execute` op on a message role, and any op but `request` on `invoke_client` | `unchecked role_unsupported` |
| A part of the grammar that amendment 7 of carrick#2434 adds and no judge reads yet (listed below) | `unchecked part_unbuilt` |

Amendment 7 grammar (carrick#3045): the request schema takes the whole of it, so one element never fails a request; the verifier answers `unchecked part_unbuilt` for an element that uses a part it does not judge yet (`unbuiltPart` in `library-claims.ts`; each slice removes the parts it judges). Part 3 (carrick#3047) and part 4 with the `path`, `export`, `literal`, `document` and `ref` name sources (carrick#3048) are judged, below; the rest is not. All fields are optional:

- A slot: `at` (a member path walked from the value, `[]` steps into an array element) and `each` (a rest slot, every element read). A name slot (`name` of a make, scope or op): `document: "graphql"` or `ref: "function" | "class"`.
- An op's `name`: `{ "parts": [slot, slot(, slot)], "join" }`, `{ "literal" }`, or a bound name with the values `path` (`join`), `export` or `subscribed` (`param`, `at`) beside `maker`, `scope` and `key`.
- An op: `form` (`call` is the default; `new`, `set`, `override`, `decorate`), `protocol` (`http`, `graphql`, `rpc`, `socket`, `message`), `when: { "arg", "key?", "literal" }` and `returns: { "result?": <result shape> }`. A scope: `form` (`call` or `decorate`).
- Part 4 and the name sources, judged (carrick#3048):
  - `protocol`: a value outside the five is `claim_invalid`; one the role may not speak is `unchecked protocol_role` (`server_framework` and `http_client` speak `http`, `rpc` and `graphql`; `socket` only `socket`; `broker` and `in_process_bus` only `message`; `invoke_client` none, since the scanner reads its calls as `invoke`). The method words follow the protocol: `http` the route methods, `rpc` `QUERY|MUTATE|MUTATION|SUBSCRIBE|SUBSCRIPTION`, `graphql` `QUERY|MUTATION|SUBSCRIPTION`. On `rpc` and `graphql` the method is the member's own name upper-cased (`failed method_not_member_verb`), and a `bound: key` procedure may leave it out; on `http` it still needs a route word.
  - An `http_client` package with one op that uses `protocol` or a name other than a plain slot reads every one of its `http_client` exports under the v2 rules, so the maker of an RPC client verifies without a base.
  - `name.bound: "path"` (`join` allowed): the receiver is a mapped type or has an index signature, else `failed path_not_proxy`; `member` is a callable property the home packages declare (`failed member_missing`), and `payload` a parameter of one of its signatures. `name.bound: "export"`: a `receive` op with a `handler`, else `claim_invalid`.
  - A name slot with `document: "graphql"` accepts a string or a type named `DocumentNode`, `TypedDocumentNode`, `RequestDocument` or `TypedDocumentString` (`failed name_not_document`); with `ref` every part has a call or construct signature (`failed ref_not_callable`). On a scope they stay `part_unbuilt`, and so does `document` on a make; a make's `ref` (not an `of` make's) is judged the same way, so `ref: "function"` holds when every part of the slot has a call signature. `name: { "literal" }` must be a non-empty string.
  - `name.bound: "binding"` (amendment 13, carrick#4909): a `receive` op with `protocol: "rpc"` and a `handler`, else `claim_invalid`. The op call's value is a procedure named by the variable that holds it. The member's declared return has a call signature (`failed result_not_callable`), the `payload` slot is a parameter of that signature (`failed slot_missing`), and a `method_key` flagged `maker: true` is a parameter of the receiver's maker signature (`failed slot_missing`). The method words are the route words (`GET`, `POST`), not the RPC words. `maker` is a flag of that `method_key` and of no other slot (`claim_invalid`).
- Part 3, judged (carrick#3047). `form` says how the service writes the op:
  - `set` on a `send`: `member` is a property `path` reaches that the service assigns, payload exactly `{ "arg": 0 }`, no other part. `failed set_not_property` (a method or function-typed property), `failed set_readonly` (readonly or get-only), `failed set_not_open` (a declared type that is not open: `unknown`, `any` or an unconstrained type parameter, which tells a body from a status). Read only under the server's reply rules (the labelled-member read); on another role it is `part_unbuilt`. A verified `set` send is in `LabelledMembers.sets`, never in `sends`.
  - `new` on a `send` or `request`: read on the construct signatures, `member: null` the export itself; slots index the constructor's parameters. A `new` send under the server rules is a `sends` entry keyed by the construct declarations. `new` on another op kind is `claim_invalid`.
  - `decorate` on a `receive`: the call returns a method decorator (called with a target, a key and a descriptor), else `failed decorate_not_decorator`. With `member: null` the method word is the export's own name upper-cased (`Get` registers `GET`). A scope with `form: "decorate"` is a class decorator whose `name` takes a string; its `member` is the export's name when the decorator is the export itself. `decorate_untyped` (unchecked) when the call returns `any` or `unknown`.
  - `override`, and `set` on anything but a send, stay `part_unbuilt`.
  - `returns` on a `receive` with a `handler` slot: the handler's declared return, awaited, has a part that is not `void`, `undefined` or `never` (a concrete type, or one the route's own type parameters decide). Only void is `failed returns_void`; `any` or `unknown` is `unchecked returns_untyped`. `returns.result` is checked as a `result` claim is, against the handler's return read with the route's type parameters. On another op kind, or with no handler, it is `claim_invalid`.
- `yields.package`: the package that declares `export`, when it is not the claim's own.
- Receiver ids `type:<Path>` and `type:<module>#<Path>` are plain strings; they answer `receiver_invalid` until their judge lands.
- `list_library_surface` takes `types: boolean`; it is accepted and not read yet.

Not refusable by shape (carrick#1653): an in-process emitter classified as a socket, a raw `send(data, options)` with a wrong name-at-0 claim, and a generic event map defaulting to an index signature.

Response: `verdicts` (exactly one per check, in request order, the same objects as `verify_client_semantics` answers in `semantics`), `modules` (how each package resolved) and `duration_ms`.

```json
{
  "request_id": "7",
  "status": "success",
  "verdicts": [
    { "claim_id": "@fixture/queue@2:default:make:task", "receiver": "export", "verdict": "verified" },
    { "claim_id": "@fixture/queue@2:default:op:send:trigger:instance", "receiver": "instance:task", "verdict": "verified" },
    { "claim_id": "@fixture/queue/v2@2:default:op:send:trigger:export", "receiver": "export", "verdict": "failed", "reason": "member_missing" }
  ],
  "modules": [
    { "package": "@fixture/queue", "resolved_file": "/abs/worker/node_modules/@fixture/queue/index.d.ts", "installed_version": "2.4.1" },
    { "package": "@fixture/queue/v2", "resolved_file": "/abs/worker/node_modules/@fixture/queue/v2/index.d.ts", "installed_version": "2.4.1" }
  ],
  "duration_ms": 412
}
```

#### `list_library_surface` - List a package's declared surface (carrick#1660)

Lists each specifier the way `verify_library_claims` reads it, from the same probe file, module resolution and definitions, so a claim chosen from the listing names a slot the verifier indexes the same way. The library store runs it on every package it answers for, as the released artifact (see "The surface lister artifact").

```json
{
  "request_id": "8",
  "action": "list_library_surface",
  "from_dir": "/abs/worker",
  "packages": ["@fixture/queue", "@fixture/queue/v2"],
  "max_entries": 1000,
  "exports": { "@fixture/queue": ["default"] },
  "handlers": false,
  "types": false,
  "result_candidates": false
}
```

`packages` are module specifiers: a package, its subpaths, a runtime module (`node:events`, listed from the runtime's types package, as the message roles read it), or a default-library file (`lib:lib.dom.d.ts`, listing the value globals it declares when the program's `lib` setting loads it, and nothing otherwise; carrick#2445). `exports` (optional) lists only the named exports of a specifier. `max_entries` (default 1000) caps each specifier; exports, receivers, members, signatures, parameters and keys each count one. Every export and receiver is listed before any member name, and every member name before any signature, so the cap cuts signatures first. Handler members (`handlers`) are listed only when the request sets `handlers: true` (default false, carrick#2966: on a large package they outweigh the rest of the listing many times over). They take nothing from `max_entries`, so the listing, `truncated` and the hash are the same with or without them; each handler parameter type has a cap of its own instead (500 members, top-level members first), and its `handler_types` entry's `dropped` counts what it dropped. The whole call also spends one budget of handler members across its specifiers (`max_handler_members`, default 500000, carrick#3016: the answer is one JSON line and a string passes V8's limit near 512 MiB). Only a new `handler_types` entry spends it, by its member count (a type's members are written once per surface, carrick#2977). A parameter whose new entry would pass it is left out whole and counted in the surface's `handler_params_left_out`; plain receivers are listed before scope receivers, so the budget cuts scope receivers first. A value typed by another installed package's class (a package of schema values typed by a schema library) makes that class's member receivers again at its own type arguments, and a package of a few hundred such values passes the checker's memory. `foreign_maker_budget` (default 160000, carrick#3745) bounds that: the request sums, over those values, their member makers times their member count, and past the budget they list their `export` receiver and the receivers made by calling or constructing the value, not the receivers their members make. The surface's `makers_left_out` says how many it left out (absent when none; outside `truncated` and `surface_sha256`). At or under the budget the listing is unchanged.

Per specifier, the listing holds each value export (sorted by name; a module that exports a value whole with `export =` also lists `default`, the value a default import gets, when the program compiles that import), and per export the receivers a claim can be read on, in the verifier's grammar: `export`; `instance:()` and `instance:new` when calling or constructing the export, through the signatures a maker claim reads there, builds one object type (overloads whose return says nothing aside); `instance:<member>` and `instance:new:<member>` when calling or constructing one of its members does. A made receiver is read as the verifier reads it, built with no argument and no type argument, so a generic maker's instance is listed at its declared type-parameter defaults (carrick#1696). Every field is read with the verifier's own predicate. Each receiver lists the call and construct signatures a claim with a null member reads, and its callable members (by name), with `own` when an op claim reads the member as the receiver's own (`ownCallee`: its home packages declare it, or it sits on another package's base the receiver binds with its own type, and they write a signature of it). An own member lists the signatures the verifier reads; an inherited one, every library signature. Each signature lists its parameters: `optional`, `rest`, printed `type` (every union in canonical order, inside function and conditional types too), `accepts_string` and `function` (as a positional name and handler are checked there: through a rest's element, a type parameter's constraint and a conditional's branches), `function_or_file: true` (only when the parameter is no function but is one once its file parts are dropped, as an `or_file` handler is checked), the `keys` a claim can name at an options object (by name, of each union member that is an object type, each with `optional`, `accepts_string` and `function`), and the string `literals` the slot spells. A member or key keyed by a symbol (`[Symbol.iterator]`) is not listed: no claim can name it. With `handlers: true`, a member that takes a function, at a positional argument or at a key of an options object, also lists `handlers` (carrick#2674): per place `{ arg, key?, params }`, and per parameter of the function that declares members `{ param, name, type_id }`. `type_id` is the `id` of the parameter's entry in the surface's `handler_types` (carrick#2977): `{ id, type, members, dropped, export? }`, ids from 1 in first-reference order within the surface, one entry per distinct printed `type`, `members` and `export`, so a type a thousand handlers are handed is written once. `members` are `{ path, type, optional, function }` read off that type, to two levels (`['raw', 'url']`), parents before children and each level sorted by name; over 500, nested members are dropped before any top-level one. That is where a receive op's `request` names its member paths. `export` names the specifier's type-only export (an interface or a type alias with no value meaning, every type parameter defaulted) that is the parameter's type, by symbol, never by name, when a declaration of it is in the home packages of the receiver whose member hands it: what a `yields` names. The surface's `types` lists each export an entry names, sorted by name, as `{ export, receivers: [ { receiver: "type", ... } ] }`: the type built at its defaults (`declare const v: T;`), outlined as any receiver is, without handlers or scope receivers, under a cap of its own the size of `max_entries`. A claim is placed on it with `of: "type"`. `handler_types`, `types` and `handler_params_left_out` are written only with `handlers: true`, beside `exports`, so they are outside `surface_sha256`. A handler the member's overloads state at the same place is listed once, from the first overload; a parameter that declares no member, and a handler none of whose parameters do, are not listed. Type text names `from_dir` as `<root>`.

With `types: true` (default false, carrick#3050), the surface's `types` lists every exported class (the instance side, receiver `type`) and every class, interface or alias that a listed maker or a listed member's call returns (awaited, without null), that a scope receiver is, or, with `handlers: true`, that a handler is handed, each as `{ export, receivers: [ { receiver, call?, construct?, members } ] }`, sorted by receiver id and then export, de-duplicated by declaring symbol. The receiver id is amendment 7's: `type` for an export of the specifier (interface, alias or class); `type:<Path>` for a type declared in the namespace of an export (`export` is that export); `type:<module>#<Path>` for a type another installed package declares, whichever specifier re-exports it (`<module>` is the package as a service imports it, `@types/x` read as `x`, an ambient `declare module 'm'` as `m`; a subpath module is not told apart from its package; the runtime's and the default library's types have no id). Each `types` receiver also lists `settable: [{ name, type, own }]` (absent when empty): the properties a service may assign, depth 1, sorted by name, by `DeclarationReader.settable`: not a method or function-typed (`set_not_property`), not readonly or get-only (`set_readonly`), and a declared type that is open, `unknown` or an unconstrained type parameter (`set_not_open`), which tells a body from a setter such as a status. A type other than a `type` id is listed only when it is read at its type-parameter defaults (or has none). With `handlers: true` too, a `handler_types` entry whose type another package declares carries that `type:<module>#<Path>` id as its `export`; the entries for types the specifier's packages declare are as they were. The list has a budget of its own, `max_entries`; entries it leaves out are counted in `types_left_out`. The surface's `receiver_types` (carrick#3051, with `types: true`) maps, per export, each receiver the surface lists (`export`, `instance:*`, `<receiver>>scope:<member>`) to the `types` receiver ids its built type and its base types (`extends`, 8 links at most) are declared by, sorted, each only when `types` lists it; a receiver with none is absent, and so is an export's own `export` receiver when it is a class constructor. `type` and `type:<Path>` are relative to the export they sit under, so a receiver is told of one only on that export; a `type:<module>#<Path>` holds on any. `types`, `handler_types`, `types_left_out` and `receiver_types` are outside `surface_sha256` and `truncated`.

With `result_candidates: true` (default false, carrick#2966: on a large package they cost more than the rest of the listing), every signature whose awaited return is not void, undefined or never also lists `result_candidates` (carrick#2817): `whole_decided` (the caller supplies the whole return as a type argument, so `whole` is the only candidate), `members` (properties with no call signature whose type mentions a type parameter of the signature, across the branches of the return) and `parse` (methods with no required argument that return a bare, unconstrained type parameter of their own). `result_candidates` is left out of `surface_sha256`, as `handlers` is. `scripts/dump-result-candidates.mjs <dir> <specifier>...` prints them per export, receiver, member and signature.

A member of an `instance:` receiver whose call returns the object that routes are registered on also lists it as `scope_receiver` (carrick#2774): a receiver in this same shape, with the id `R>scope:m` that a `scope` claim on `m` builds, so a `receive` op can be placed `of` it with `name: { bound: "scope" }`. It is listed when the member is the receiver's own, some own signature takes a string (positionally or at a key), and what its overloads return (at the probe's no-argument build, less returns that say nothing) are all object types sharing one declared symbol. That symbol is declared in the receiver's home, is not thenable, has a callable member, and shares no declaration in the home with the receiver's own type (`basePath(): this` is no scope, and neither is a sibling or wrapper of one base, such as a fluent builder's next link). One level only: a scope receiver lists no `scope_receiver`. It takes nothing from `max_entries` (it has a cap of its own, the same size, spent after every other pass), so the listing without it, `truncated` and the hash are what they were without it. `scope_receiver` is left out of `surface_sha256`, as `handlers` is.

An `instance:` receiver lists `properties: [{ name, own, type, members }]` (carrick#3696), sorted by name and absent when none. Each listed property is the receiver's own (`own` is always `true`), has no call signature, and has a type with a member that has a library call signature, such as the procedure builder a router's made instance carries. `type` is the printed type. `members` are outlined as any receiver's members are (with `handlers` and `result_candidates` when asked) and list no `scope_receiver` or `properties` of their own. A claim reaches a property only as an op's `path: [name]` with `member` one of its members. A property has no receiver id, so the receiver grammar is unchanged, and the pass notes nothing for `types` or `receiver_types`. It has its own budget, `max_entries`, spent after every other pass, so `truncated`, the hash, the existing `handler_types` ids and `types` are what they were without it. What the budget leaves out is counted in `properties_left_out` (absent when none), never in `truncated`. Both `properties` and `properties_left_out` are outside `surface_sha256`.

A specifier that lists nothing carries the verifier's module `reason` (`module_unresolved`, `module_local`, `module_js_only`). `surface_sha256` is the full-surface hash the store keys on: the sha256 of the JSON array of `[package, exports]` for every specifier that listed at least one export, sorted by `package`. The same packages hash the same in any directory.

```json
{
  "request_id": "8",
  "status": "success",
  "surfaces": [
    {
      "package": "@fixture/queue",
      "resolved_file": "/abs/worker/node_modules/@fixture/queue/index.d.ts",
      "installed_version": "2.4.1",
      "truncated": 0,
      "exports": [
        {
          "export": "default",
          "receivers": [
            { "receiver": "export", "members": [
              { "name": "task", "own": true, "signatures": [
                { "params": [
                  { "name": "options", "optional": false, "rest": false, "type": "TaskOptions<unknown>", "accepts_string": false, "function": false,
                    "keys": [
                      { "name": "id", "optional": false, "accepts_string": true, "function": false },
                      { "name": "run", "optional": false, "accepts_string": false, "function": true }
                    ] }
                ], "returns": "Task<unknown>" }
              ] }
            ] },
            { "receiver": "instance:task", "members": [
              { "name": "trigger", "own": true, "signatures": [
                { "params": [
                  { "name": "payload", "optional": false, "rest": false, "type": "unknown", "accepts_string": false, "function": false }
                ], "returns": "Promise<RunHandle>" }
              ] }
            ] }
          ]
        }
      ]
    },
    { "package": "@fixture/queue/v2", "truncated": 0, "exports": [], "reason": "module_unresolved" }
  ],
  "surface_sha256": "<sha256>"
}
```

#### `infer` - Resolve the type at a locator

Each item locates one expression. The fields are `file_path`, `line_number` and `infer_kind`; a locator is completed by a span (`span_start` + `span_end`), by `expression_text` (+ optional `expression_line`), or by the line alone for the kinds that anchor on a function (`function_return`, `signature_return`, `function_param`, `response_body`, `request_body`). Anything else is rejected per item, and that item alone pads to `unknown` — a bad item never sinks the batch.

A `response_body` or `request_body` item located by a span alone at a route registration reads the handler the registration names, and answers nothing when it cannot follow one; it never reads the registration call or its arguments.

`infer_kind` is one of `function_return`, `expression`, `call_result`, `variable`, `response_body`, `request_body`, `signature_return`, `function_param`, `receiver_type`, `request_config`. A `request_config` item locates a request call's options object literal and carries `member`, the key that holds the call's body; it answers the decided `no_request_body` abstain when the literal can write no such member, and nothing otherwise.

Every cause an answer's `any_provenance` (and a capture entry's `unread_cause`) can carry is a key of `src/capture/type-reasons.json`, the one list of reasons (carrick#4231): the sentence a reader is shown for the word, and `decided`, which says when a root `unknown` with it is a decision rather than a failed read (`always`, `at_call_result` for `machinery_envelope`, or `never`). The inferrer's response path and the scanner's capture anchors read that file and keep no list of their own. A word stays in it while any stored index can still carry it. The compat judge's own gates (a `void` receiver, a literal widened at the site, an absent body tolerated) are not reasons and are not in it; they join it only if the compiler check becomes the one judge.

An `expression` or `request_body` item can carry `through_call`, `{ "file_path", "span_start", "span_end" }`: the call that reaches the function the located expression sits in, sent where the scanner reads a caller's payload inside the wrapper that builds it (carrick#4128). A type parameter of that function in the expression's type is read as the call's resolved signature instantiates it (`{ body: item }` in `place<T>(item: T)` reads `{ body: Book }` at `place(book)`). A type parameter the call leaves open (the call does not reach that function, or binds it to a type parameter of its own caller) answers the decided `bound_by_callers` abstain, never a type naming it; so does a type parameter in an item with no `through_call` (carrick#4164).

`extraction_config` carries the caller's unwrap rules (wrapper symbols, origin module globs, payload paths). **Live behaviour depends on it**: without it the inferrer cannot unwrap a framework envelope, so a probe written without one does not reproduce what a real scan sees.

`model_symbols` (optional) carries the type a model named for a producer's response, one entry per alias: `{ "alias", "symbol_name", "source_file" }`. For a `response_body` or `function_return` request with that alias, the answer carries `model_symbol_relation`: how the named type relates to the compiler's type of what the handler sends, by assignability both ways. `relation` is `same`, `list` (the read is a list of the symbol, `depth` levels), `member` (the symbol is one member of the read's union), `nullable` (the read is the symbol or `null`/`undefined`) or `different`. It is absent where nothing could be compared: the symbol does not resolve to a type in the program, or the read holds `any` or `unknown`. The scanner keeps the symbol on `same` and `member`, keeps it at the read's depth on `list`, and drops it otherwise so the inference defines the alias (carrick#2111). For a `call_result` request (a consumer's call, blueprint row N27 (i)) the only answer is `different`: the call's result is `any` or `unknown` at its root and the named type is the type of one of the call's arguments, or that argument's element, so the model named what the call sends. A typed result is not related.

Beside `primary_type_symbol`, an answer carries `type_home`, `{ "symbol", "file_path", "line" }`: where the type its text was printed from is declared (carrick#2148). `file_path` is absolute and is the file that declares the type, never a barrel that re-exports it; `line` is the line of the declaration's name. Where the answer names `primary_type_symbol`, the home is that symbol's declaration. Otherwise it is the printed type's, with array levels and a `| null`/`| undefined` around exactly one named type peeled (`Invoice | null` is homed at `Invoice`). A default export is named by the name it declares. There is no home for a shape nobody named, a TypeScript lib type, framework machinery, a carrier a call's reading looked through, a type declared inside an ambient `declare module "<specifier>"` block (a package's type, wherever the stub file sits), or a decided abstain. A `call_result` answer's `stated_body.root_home` is the home of its `root`, by the same rule. A contract read off a schema value (a validator middleware's schema, a route's `schema` entry, or the schema a body is handed to, as in `NewTicket.safeParse(body)`) has no type to home. Where that value is a name for a `const` the repository declares, `type_home` is that `const`, with `"kind": "schema"` (carrick#2148 H3). A schema built inline at its use has no home. `kind` is absent on type homes.

A `call_result` answer's `stated_body` carries `root_relation` (blueprint row N30): how `root`'s declared type relates to the stated type, in the same terms. The scanner re-aims the model's symbol at `root` on `same` or `list` (at its depth) and drops it otherwise; it never compares the printed text.

`server_claims` (optional, carrick#2674) carries the service's settled server-framework claims: `{ "from_dir", "scan_root?", "checks": [<verify_library_claims check>...], "type_packages?": { "<specifier>": ["<type-only package>"...] } }`. Each is verified again in the service's program, where a member one of the specifier's `type_packages` (the store's list) declares counts as the package's own; a server `send` op is read as a reply on the request's own connection, so it needs no name here (and only here). Through the members the verified claims name, matched by declaration and never by name, a route handler's own parameters are read. The request: the member a receive op's `request.body` path ends on, read at the handler's parameter, is the body where the source fills it, and decides `no_request_body` where it is `never`, or the unfilled `unknown` while the source writes a type argument for the route, and nothing reads it in the handler or the repo functions the request is handed to, two calls deep. The reply: where today's reading is nothing, `void` or an undecided `unknown`, the payload a labelled `send` member's slot takes, declared through a type parameter of the reply type, cut to the union variants a typed success-status send through the parameter carries. Absent or empty, nothing new is read.

A `response_body` or `function_return` answer can also carry `unwidened_type_string`: the same inference read again with every literal on the handler's path kept at its literal type (`scope: "all" | "specific"` where `type_string` says `scope: string`). It is absent when the two are the same, and when keeping the literals added a diagnostic on the path. The reading of one batch stops after 120 seconds and keeps the answers it has.

An answer whose `type_string` joins two or more success bodies can also carry `response_modes` (carrick#2054): which request fields the handler's branches test to choose among those bodies. `reads` lists each field as `{ location, field }`, where `location` is `query` (a `.get(...)` on the platform `URLSearchParams`), `body` (a top-level property of an awaited platform or library `json()`), `argument` (carrick#2372: not the message, what the route's handler passes, as an argument or a member of one, to a function other callers also call, which picks that function's body and which the route's own value could not resolve), or `unplaced` (a header, a path parameter, a framework accessor, or anything else). Only tests that separate two of the joined bodies count; an error-only guard does not. For one placed field whose every test compares it with a string literal (`===`, `==`, `!==`, `!=`, `!`, or `switch` labels), `cases` gives the union each value receives, `{ value, type_string }`, sorted by value, with `value: null` last for any value no other case names. A body sent under no test of the field is in every case. `response_modes` is absent when no request read separates the bodies, or when every value receives the same union; `type_string` does not change. Where a route's own arguments do resolve such a function's body, `type_string` is that body alone (carrick#2372).

```json
{
  "request_id": "4",
  "action": "infer",
  "requests": [
    {
      "file_path": "src/routes/users.ts",
      "line_number": 25,
      "infer_kind": "response_body",
      "alias": "Endpoint_7a6b_Response",
      "expression_text": "res.json(users)",
      "expression_line": 25
    },
    {
      "file_path": "src/routes/users.ts",
      "line_number": 40,
      "infer_kind": "function_param",
      "param_name": "body"
    }
  ],
  "extraction_config": {
    "rules": [
      {
        "wrapperSymbols": ["ApiResponse"],
        "originModuleGlobs": ["**/lib/http.ts"],
        "payloadGenericIndex": 0,
        "unwrapRecursively": true
      }
    ]
  }
}
```

Response:
```json
{
  "request_id": "4",
  "status": "success",
  "inferred_types": [
    {
      "alias": "Endpoint_7a6b_Response",
      "type_string": "{ id: string; name: string; }[]",
      "is_explicit": false,
      "infer_kind": "response_body",
      "source_location": { "file_path": "src/routes/users.ts", "start_line": 25, "end_line": 25 }
    }
  ],
  "infer_timing": {
    "slots": 2,
    "slots_ms": 41.3,
    "type_ms": 0,
    "print_ms": 0.1,
    "first_in_file_slots": 1,
    "first_in_file_ms": 40.1,
    "slowest": [
      {
        "alias": "Endpoint_7a6b_Response",
        "file_path": "src/routes/users.ts",
        "line_number": 25,
        "infer_kind": "response_body",
        "ms": 40.1,
        "type_ms": 0,
        "print_ms": 0.1,
        "printed_length": 31,
        "first_in_file": true
      },
      {
        "file_path": "src/routes/users.ts",
        "line_number": 40,
        "infer_kind": "function_param",
        "ms": 1.2,
        "type_ms": 0,
        "print_ms": 0,
        "printed_length": 0,
        "first_in_file": false
      }
    ],
    "longest_printed": {
      "alias": "Endpoint_7a6b_Response",
      "file_path": "src/routes/users.ts",
      "line_number": 25,
      "infer_kind": "response_body",
      "ms": 40.1,
      "type_ms": 0,
      "print_ms": 0.1,
      "printed_length": 31,
      "first_in_file": true
    }
  },
  "errors": []
}
```

`read_spans` (carrick#4244), when present, lists the nodes the answer's `type_string` was built from, each as `{ "file_path": <absolute>, "start": <n>, "end": <n> }` in the compiler's positions (UTF-16 code units from the start of the file, end exclusive). On a response these are the success sends or returned values the reader joined (an error send it dropped is not listed), or the return annotation or schema value a declared contract came from. On a request it is the one node the contract came from: the parameter annotation, the schema, or the typed body read. `source_location` is unchanged and still names the node the answer is located at, which on a producer is usually the handler. A decided abstain, and an answer whose text is bare `any` or `unknown`, carry no `read_spans`. A loop-registered route's spans are mapped back to the file as written.

`infer_timing` says how long the batch's requests took and what the time went on (carrick#1985). It is for the caller's log: no answer depends on it, and it holds no type text.

- `slots` counts every request the batch was done with, answered or not, and `slots_ms` adds up their wall times in milliseconds.
- `slowest` names the 25 slowest, slowest first. Each is the request as it was asked (`alias`, `file_path`, `line_number`, `infer_kind`), its `ms`, and the length of the `type_string` it printed (`printed_length`, 0 when it printed none).
- `type_ms` is the part of a request's `ms` spent in the compiler call that computes the type (a function's `getReturnType()`, a parameter's `getType()`), and `print_ms` the part spent printing the type to text, at its whole length. `type_ms` is told apart for `signature_return` and `function_param` and is 0 for the other kinds. A type of four characters can take seconds to compute and one of a million half a second to print, so the length alone does not say which a slow request was. The batch's own `type_ms` and `print_ms` add its requests' up.
- `first_in_file` marks a request whose file no earlier request named to the project that answers it, so it does the work the file's later requests reuse. `first_in_file_slots` and `first_in_file_ms` add those up apart from the rest.
- `longest_printed` is the request that printed the longest type, and is absent when none printed one.

A batch that names fewer requests than it timed left out none slower than the last one it names.

#### `write_shadow` - The program as a tree a held-open compiler reads

`write_shadow` takes `out_dir`, which must lie outside the checkout, and writes the init'd service's program there: `w/<repo-relative path>` holds byte copies of the service's own files (under the scan root, not under `node_modules` or `.carrick/`), `v/<absolute path>` holds every other program file with each import, export, augmentation and `types` reference pinned to the copy the loader resolved it to, and `w/tsconfig.json` is generated for TypeScript 7 (`moduleResolution: bundler`, exact `paths` for the bare specifiers the own files use, every non-library program file in `files`, the library files the loader read named in `lib`). The options TypeScript 7 refuses (`baseUrl`, `moduleResolution: node`, `target: es5`, `esModuleInterop: false`) are never carried. The loader resolves `types` references from the process's working directory, so the answer does not depend on it only when the caller starts the process outside any checkout. The shadow's root also holds `edits.json`: for every vendored file (`v/<absolute path>`; an empty list when it has no edits, no entry when it is not in the shadow), the specifier and reference edits that made its copy differ from the program's text, as `{orig_start, orig_end, new_text}` in the program text's UTF-16 offsets, ascending. A position in the tree's text maps to the copy's by adding the `new_text` length less the replaced length of every edit that ends at or before it (`mapFileSpan`, `src/shadow-edits.ts`); a span that overlaps an edit, or a file with no entry, does not map (`span_unmapped`).

Under `CARRICK_TYPE_ENGINE=tsrs` (unset by default) the first `infer` of a Deno project's process writes this shadow itself, into a directory under the temp folder (`carrick-tsrs-shadow-<pid>-*`) that the process deletes when it exits (a killed process leaves its directory; the next shadow-writing process removes the directories of processes that are gone), and logs `tsrs shadow written: <dir>`. The bridge (`src/tsrs-bridge.ts`) then answers the request on tsrs. A question tsrs raises a signal on (a case it does not cover) is read again on TypeScript 6 on its own, in place (an unwidened re-read under the same rewrite), and the other questions keep their tsrs answers; a signal that leaves the engine unusable (the program, the bridge or the shadow gone or out of step, a panic), or one raised outside any question, hands back the whole request at once. Each `infer` logs one line: `infer engine: tsrs (<calls> bridge call(s), <n> TypeScript 6 program build(s) in the unwidened pass) <a> question(s) on tsrs, <b> handed back to ts6, <c> unwidened reading(s) handed back; signals: <name>=<count>, ...` (signal names only: no file name or type text), or `infer engine: ts6 (<signal>) 0 question(s) on tsrs, <all> handed back to ts6, ...` for a whole hand-back. Under `tsrs` a project that is not Deno writes nothing and logs `infer engine: ts6 (not_deno) ...`: the checkers' reads differ in content there (see `src/tsrs-shadow.ts`). `CARRICK_TYPE_ENGINE=tsrs-all` is `tsrs` without that gate: the engine answers a project whether or not it is Deno, and everything else (the shadow, the per-question and whole-request hand-back, the engine line) is as above. Any other value, and unset, is TypeScript 6.

```json
{ "request_id": "13", "action": "write_shadow", "out_dir": "/home/me/.carrick/held/ab12cd/api" }
```

Response fields: `tsconfig`, `own_files` (relative to the scan root), `vendored`, `rewritten`, `unresolved`, `path_conflicts` (a bare specifier two own files resolve to different files; reported, not solved), `bare_specifiers`, `wire` (the judge's JSON wire form as declarations to append to a file: `jsonWireDeclarations('__carrick_')` and `type __carrick_Wire<S, E>`, the judge's own rule, so a held check and the scan's judge agree on what travels), `tolerances` (the judge's three tolerances, read from its own code: `unwidened_alias_suffix`, the export suffix a stub ships its literal-unwidened response under, and `declarations`, to append beside `wire`: `__carrick_IsVoid<T>` for a receiver declared void, and `__carrick_AbsentBody<S, E>` and `__carrick_AbsentBodyByHandler<S, E>` for the absent-body tolerance without and with the receiver handler's mark) and `native_tsc` (the platform's TypeScript 7 executable, or `null` when only TypeScript 6's `tsc` is installed).

#### `find_site` - The capture's site finder, asked by a caller

`find_site` takes `file` (its extension picks the syntax), `oldText`, `newText` and `start`, `end` (the span's offsets in `oldText`). It finds the node of the old span, takes the slot it sits in under its parent (the child index, and for a call the callee's text unless the edit reaches the call) and answers the node in that slot of `newText` nearest the old position carried through the edit, among the nodes the capture reads a value type at. The span's text is never the locator, so an edit to the value's own text or the same text elsewhere does not move it. It answers `{ start, end }` (offsets into `newText`, `start` excluding leading trivia), or `{ reason }`: `value_not_a_node` (no node of `newText` fills the slot) or `not_wrappable` (a spread, or the name of a shorthand property). It reads no program and no disk, so it needs no `init`.

```json
{ "request_id": "14", "action": "find_site", "file": "src/orders.ts", "oldText": "...", "newText": "...", "start": 120, "end": 138 }
```

#### `list_program_files` and `add_program_files` - One program, one file order

With `stableTypeOrdering`, the compiler orders two types of the same name by where their declarations sit in the program's file list, so a union of two interfaces named `Dog` from two modules prints in the order the program holds the modules. A process asked about a file its tsconfig does not list adds the file to its program, in the order the requests arrive. Two processes asked the same questions in different orders can therefore print the same type differently. These two actions give every process the same program (carrick#2027).

`list_program_files` returns the files the init'd project's program was built from (its root files), as absolute paths, in order. The roots are the project's own files in the order ts-morph loaded them, plus every file added through `add_program_files`, an `infer` on a file outside the tsconfig, or a probe; a rebuild after an edit does not change them (carrick#3146). The list never holds the compiler's library files or installed dependencies. The list is the roots, not the program's file list. A second copy of a package that the compiler folded into the first while resolving imports becomes a file of its own when it is named as a root, so replaying the full file list builds a larger program. A process whose project no request has built lists nothing.

```json
{ "request_id": "12", "action": "list_program_files" }
```

Response:
```json
{
  "request_id": "12",
  "status": "success",
  "files": [
    "/repo/src/index.ts",
    "/node_modules/typescript/lib/lib.es2022.d.ts",
    "/repo/node_modules/@types/node/index.d.ts",
    "/repo/tools/yard/dog.ts",
    "/repo/tools/kennel/dog.ts"
  ]
}
```

`add_program_files` adds each file the project has not loaded, in the order given, and builds the program once. A file already loaded keeps its place, so the order of an earlier request is never changed. A path may be absolute or relative to the init'd root. A file that cannot be read is skipped and not counted. `added` counts the files added.

```json
{
  "request_id": "13",
  "action": "add_program_files",
  "files": [
    "/repo/src/index.ts",
    "/node_modules/typescript/lib/lib.es2022.d.ts",
    "/repo/node_modules/@types/node/index.d.ts",
    "/repo/tools/yard/dog.ts",
    "/repo/tools/kennel/dog.ts"
  ]
}
```

Response:
```json
{ "request_id": "13", "status": "success", "added": 2 }
```

To give a second process the first one's program, send the first one's `list_program_files` answer to the second one's `add_program_files` before the second one answers any other request. Both processes then build from the same roots in the same order, so they hold the same files in the same order. A process that has already added files keeps them where they are.

#### `apply_changed_files` - Answer a diff from programs built for its base

The caller puts a diff's files on disk in the tree the process was started on, then names each one with how the diff changed it (`modified`, `added`, `deleted` or `renamed`; a path is absolute or relative to the init'd root). Each modified TypeScript or JavaScript source file is read from disk and set as text in every program the process has built that holds it, and those programs are rebuilt in this request. Later `infer`, `implementations` and `capture_v2` requests then answer as a process started on the changed tree would. A program not built yet, and a file no built program holds, are read from disk when they are needed. The process logs `program rebuilt in N ms after M files`.

```json
{
  "request_id": "16",
  "action": "apply_changed_files",
  "files": [{ "path": "src/orders.ts", "change": "modified" }]
}
```

Response:
```json
{ "request_id": "16", "status": "success", "applied": true, "files": 1, "programs": 1, "rebuilt_ms": 412 }
```

A diff that a text edit cannot express is refused whole and changes nothing. The caller then answers it with a fresh process. Refused: an added, deleted or renamed file; any file that is not TypeScript or JavaScript source, except prose such as `.md` and `.txt` (manifests, lockfiles, tsconfigs, `deno.json`, schemas, JSON); every source file of a service resolved through a Deno module graph; and a modified file that is not on disk.

```json
{ "request_id": "16", "status": "success", "applied": false, "refused": [{ "path": "src/new.ts", "reason": "added file" }] }
```

Both actions read the default project, the one that types every file no referenced project owns. A file a referenced project owns (carrick#1604) is in that project's program from its tsconfig, so `add_program_files` skips it, and no request adds files to that program.

#### `reach_graph` and `reach` - Which files an edit can reach (carrick#3100)

A check that re-types only what a change can reach asks two questions. `reach_graph` reads the import graph of every program the process has built (the default project and each owning project's), builds the default project first when none is built, and answers `{ "version": 1, "graph": ... }`. The graph holds repo files only (nothing under `node_modules`), by path relative to the scan root, with no statement texts: per file its declared names, the identifiers they mention that can matter, its exports, its bindings with the file and name each resolves to, and the stem each import was looked up at. Names and paths are indices into one string table.

```json
{ "request_id": "13", "action": "reach_graph" }
```

`reach` takes that graph and `changes` (`{ file, before, after }`, paths relative to the scan root, `''` for the missing side of an added or deleted file) and reads no program, so it needs no `init`:

```json
{ "request_id": "14", "action": "reach", "graph": { "version": 1, "strings": ["src/orders.ts"], "files": [{ "p": 0, "g": 0, "d": [], "r": [], "l": [], "e": [], "t": [], "b": [], "w": [], "s": [] }] }, "changes": [{ "file": "src/orders.ts", "before": "export type A = string;", "after": "export type A = number;" }] }
```

Response:
```json
{ "request_id": "14", "status": "success", "reached": ["src/orders.ts", "src/views.ts"], "augmented": [], "exports_moved": false }
```

- `reached` is the changed files (an added file, not a deleted one) and every file whose types read a changed declaration, followed name by name through re-exports. It is `"all"` for an installed file or a file that is not TypeScript or JavaScript source (`.json` included).
- An added or deleted file is an empty module on its missing side. Its export names are not matched against importers elsewhere; its importers are reached through the graph, and so is any file with an import looked up at the file's stem (a new `y.ts` beside `y/index.ts`).
- `augmented` lists the changed files that are scripts (no import or export), hold a `declare global` or `declare module 'x'` that changed, or read a changed name of one. The caller widens each to every file of the programs that hold it.
- CommonJS JavaScript is a module. A file the graph reads as a script but its text reads as a module, or the reverse, is a script.
- `exports_moved` is true when a file that exists on both sides added or removed an export.

#### `position_rows` - The compiler's rows for every position (carrick#2405)

Record-only: nothing in a scan reads the rows yet. The scanner asks for them only with `CARRICK_POSITION_ROWS=1` and a local store (`CARRICK_LOCAL_STORAGE_DIR`), of a process of its own started after the service's analysis sidecar is gone. The walk reads each file in the program of the project that owns it, one owner's program at a time, releasing each before it builds the next. A file no program lists is added, as `infer` adds one.

```json
{
  "request_id": "14",
  "action": "position_rows",
  "files": ["/repo/apps/api/src/a.ts", "/repo/apps/api/src/b.ts"],
  "scan_root": "/repo",
  "out_path": "/store/positions/repo__api.jsonl.gz",
  "service": "api"
}
```

Response (counts only; the rows are in the file):
```json
{
  "request_id": "14",
  "status": "success",
  "result": { "files": 2, "rows": 380, "resolved": 361, "any": 4, "error_type": 2, "bytes": 2411, "load_ms": 980, "walk_ms": 120, "program_files_skipped": 0, "walked_with": { "engine": "typescript-6", "lang": "6.0", "lib": "6.0.2" } }
}
```

`walked_with` names the compiler that walked, in the words of the scanner's walk stamp (carrick#3245): `engine` is `typescript-6` or `layer` (`src/ts7`), `lang` the answering compiler's major.minor (`7.1` for TypeScript 7.1.x and tsrs 7.1.x alike), `lib` the version of the library files it read. Every package build writes the same three values to `walk-compiler.json` at the sidecar root (`scripts/lay-library.mjs`, `writeWalkCompiler`), which the scanner reads before any walk, because a service it reuses is never walked. Where a walk's reply differs from the file, the scanner keeps no record of that walk. The walk's own version is `walk` in `walk-version.json`: bump it with any change to what a walk writes, and re-bless the digests (`test/walk-version.test.ts` says how).

The file is gzip JSON lines, written to `<out_path>.partial` and renamed into place, through the write guard: a directory inside the scanned trees is refused unless it is beneath `.carrick`. Line 1 is `{"v":7,"typescript":"<version>","service":"<name>","files":N}`. Then one line per file, in request order: `{"f":"<repo-relative path>","h":"<sha256 of the bytes on disk>","r":[row, ...]}`, or with `"skip":"unreadable"` or `"skip":"not_in_program"` and no rows.

Each file is read in the program of the project that owns it, one owner at a time. A file that program does not take (JavaScript under a config without `allowJs`) is read after every owner, in the owner's `scripts` program: the same options with `allowJs` on, the owner's root declaration files and the files it did not take (carrick#2413). `not_in_program` is a file that program does not take either.

Each row is `[kind, start, end, symbol, decl_file, decl_line, decl_package, type_text, flags]`, keyed by `(start, end, kind)`: TypeScript `getStart()`/`getEnd()` in UTF-16 code units. Several `decl` rows, and several `receiver_type` rows, share one key. Version 4 (carrick#2561) writes no `impl` rows. The scanner reads the current version (7) only; version 7 widened the flags to sixteen bits.

| kind | node | symbol of | type of |
|---|---|---|---|
| `call` | call, `new`, tagged template | the callee's name, through `( )`, `as`, `!`, `satisfies` | the call |
| `member` | property or element access | the name or the argument | the access |
| `compare` | `=== !== == != < > <= >= instanceof in` | the left operand | the left operand |
| `ident` | an identifier in expression position, a shorthand property `{ a }` included | itself | itself |
| `jsx` | a JSX opening or self-closing element's tag | the tag's name | the tag |
| `decl` | after a `call` or `member` row, at its span, when the member is read on a union whose constituents declare it at more than one place (carrick#2448) | one of those declarations, sorted by file then position | nothing |
| `receiver_type` | after a `member` row, at the span of the object it is read on, when the member is declared in another package than the class that object's type holds | the declaration of that class (an interface gets none), after an alias is resolved; one row per named class of an intersection or union, sorted by file then position. The symbol is the class's name; an `export default class C` is `default` only in the file its package's name resolves to, and `C` in any other module (an anonymous one there gets no row) | nothing |

The symbol follows aliases to a target that has a declaration. The declaration is the one the inferrer attributes it to (carrick#2031). `decl_file` is repo-relative (`node_modules/...` included), `lib:<file>` for the compiler's default library (its line is in ts-morph's copy of the library), `pkg:<name>/<path>` for an installed package outside the repo root, or `null`. `decl_package` is the module graph's or the path's package, else the `name` of the nearest `package.json` up to the repo root. `type_text` is the compiler's print of the type at the node with no enclosing declaration (`typeToString(getTypeAtLocation(node))`, default truncation), through `print-type.ts`, so one type reads the same from every file; a declaring file's path in it is written as `decl_file` names it. Flags: 1 `any`, 2 the error type (never with 1), 4 the checker threw at the node, 8 the declaration is outside the checkout and unnamed, 16 a `decl` or `receiver_type` row standing for more than 16 rows, 256 a `receiver_type` row naming the type alias a package declares that the receiver was declared as (not held): read from the receiver's annotation, or the declared return of the make that built it, through the checkout's own aliases, on a member read that sits on a call's callee chain; at most one per receiver span, written after the class rows and outside the 16-row cap. The scanner pins the format in `src/position_rows.rs`.

#### `implementations` - What implements the declaration a call goes through (carrick#2432)

Asked where discovery stops at a call through a bodyless declaration: an interface's or type literal's method, a function-typed property signature, an abstract member, or a function-typed class property or parameter with no initializer. Asked of the service's analysis process, over the language service's program of the project that owns each file; nothing is released. One batch per service.

```json
{
  "request_id": "15",
  "action": "implementations",
  "queries": [{ "file": "/repo/apps/api/src/handlers.ts", "start": 120, "end": 151 }],
  "scan_root": "/repo"
}
```

Each query is the span of a `call` (or `member`) position row: `start` and `end` in UTF-16 code units, as the rows key them. The call's symbol and declaration are read as that row reads them, and go-to-implementation is asked once per declaration, at its name.

```json
{
  "request_id": "15",
  "status": "success",
  "result": { "answers": [{
    "declaration": { "symbol": "send", "decl_file": "apps/api/src/port.ts", "decl_line": 2, "decl_package": "api" },
    "implementations": [{ "symbol": "send", "decl_file": "apps/api/src/http-port.ts", "decl_line": 4, "decl_package": "api" }],
    "too_many": false
  }] }
}
```

One answer per query, in request order. A declaration and each implementation are named as a position row names a declaration, so an implementation joins to a definition as a `call` row at it would; its line is where the implementation's declaration starts, decorators included. Implementations are sorted by `decl_file`, then position, and never include the declaration's own signatures. More than 16 → `too_many: true` and none listed. `reason`, when nothing was searched: `not_in_program`, `no_call` (no `call` or `member` node has that span), `no_symbol`, `no_declaration`, `has_body` (the declaration runs its own body) or `checker_threw`. The position rows carry no implementations (version 4).

#### `resolve_definitions` - Read aliases out of a capture stub

Resolves surface aliases from a stub package's declaration tree (`<stub_dir>/types/surface.d.ts`), in a dedicated throwaway project so the warm project never sees stub files. Stateless: it needs no `init` and never builds the init'd project, so it costs what the stub costs. Returns two forms per alias: `definition` as written (named refs preserved) and `expanded` fully structural, with named members inlined. Union members print in a canonical order, so the same tree always yields the same string (carrick#735).

Each alias names the payload it types: `protocol`, `type_kind` and the `side` its entry is on. The sending side of an `http` payload (a producer's response, a consumer's request body) and a GraphQL producer response print `expanded` in JSON wire form, the form the check compares them in (`wireFormFor`): a `Date` is `string`, a value with `toJSON()` is what it returns. Every other entry prints as declared, and so does an RPC procedure (`procedure: true`, tRPC and similar): its router's transformer decides its wire form, which may keep a `Date`. A GraphQL producer response alias with a `graphql_root`, in a request that carries the service's `graphql_types` (shaped as in `check_v2`), prints each built-in scalar leaf in the type its scalar sends, as the check compares it (carrick#4403). `definition` is always as written.

An alias that does not resolve is skipped, not failed.

```json
{
  "request_id": "5",
  "action": "resolve_definitions",
  "stub_dir": "/absolute/path/to/.carrick/stubs/orders-api",
  "aliases": [
    { "alias": "Endpoint_a1b2_Response", "protocol": "http", "type_kind": "response", "side": "producer", "procedure": false },
    { "alias": "Endpoint_c3d4_Request", "protocol": "http", "type_kind": "request", "side": "producer", "procedure": false }
  ]
}
```

Response:
```json
{
  "request_id": "5",
  "status": "success",
  "definitions": [
    {
      "type_alias": "Endpoint_a1b2_Response",
      "definition": "interface Order { id: string; total: Money }",
      "expanded": "{ id: string; total: { amountCents: number; currency: string; }; }"
    }
  ]
}
```

#### `bundle` - Legacy symbol bundling

Superseded by `capture_v2`, which emits through the compiler instead of reprinting declarations. Kept for the paths that still call it. Needs an init'd project.

`source_file` may declare the symbol or re-export it (`export *` at any depth, `export { X } from`, `export { X as Y } from`); the bundle reads the declaration it resolves to. A name that two `export *` sources both provide is a symbol failure (carrick#1605).

```json
{
  "request_id": "7",
  "action": "bundle",
  "symbols": [
    {
      "symbol_name": "User",
      "source_file": "src/types/user.ts",
      "alias": "Endpoint_1122_Response",
      "array_depth": 1
    }
  ]
}
```

Response:
```json
{
  "request_id": "7",
  "status": "success",
  "dts_content": "export type Endpoint_1122_Response = { id: string; name: string; }[];",
  "manifest": [{ "alias": "Endpoint_1122_Response", "type_string": "{ id: string; name: string; }[]" }],
  "symbol_failures": []
}
```

A manifest entry also carries `home`, `{ "symbol", "file_path", "line" }`, when the bundled symbol is a declared type: the declaration the name resolves to past any barrel, under its own name (carrick#2148).

#### `health` - Readiness

The scanner does not send it; it is kept for probing a sidecar by hand.

```json
{ "request_id": "10", "action": "health" }
```

Response — `ready` once `init` has resolved a project, `not_ready` before that:
```json
{ "request_id": "10", "status": "ready", "init_time_ms": 523 }
```

#### `shutdown` - Graceful exit

```json
{ "request_id": "11", "action": "shutdown" }
```

Response, written before the process exits:
```json
{ "request_id": "11", "status": "success" }
```

## Architecture

```
┌─────────────────────────────────────────────────────────────────┐
│                       TypeSidecar (Node.js)                      │
│                                                                  │
│  stdin ──► JSON parse ──► validate (zod) ──► route ──► stdout    │
│                                                                  │
│  project-backed (built lazily after init):                       │
│    TypeBundler · TypeInferrer                                    │
│    Retyper · LibraryClaimsVerifier                               │
│                                                                  │
│  stateless (own program / own workspace per request):            │
│    capture/ (capture_v2, check_v2)                               │
│    DefinitionResolver (the stub's own tree)                      │
└─────────────────────────────────────────────────────────────────┘
```

## The compiler layer (built and tested, not shipped)

`src/ts7/` answers the `typescript` package's calls from the native compiler
the package installs (TypeScript 7, or tsrs), so the engine can run with no
TypeScript 6. No engine source imports it: a build puts it in place of
`typescript` and of the copy inside `@ts-morph/common`. Nothing ships with it yet.

- A program never changes, so each question is put once and its answer kept. A
  file that is being walked is asked about in one request.
- The compiler is a process of its own. When it dies or does not answer in time,
  the engine starts it again and answers that request once more; a second stop
  fails the request with a reason. A question it refuses is put once more and
  then fails alone. Nothing falls back to TypeScript 6.
- A name it does not answer yet throws where it would change an answer; the line
  `compiler layer: ...` at exit counts the requests and names what it lacked.
- A declaration emit writes nothing for a file whose declaration has an error
  and reports `emitSkipped`, as TypeScript 6 does; every other file is written.
- A program keeps the compiler's copy of itself until it is collected
  (`snapshotsHeld` counts them); a program that takes its place does not end it.
- Every native compiler reads one set of library files (`lib.*.d.ts`): the
  engine's own `lib/`, beside its `dist/`, which `npm run build` and the bundle
  lay (`scripts/lay-library.mjs`): TypeScript 6.0.2's, plus the native
  compiler's own file for a name TypeScript 6 files elsewhere (`esnext.array`
  is `lib.es2026.array.d.ts` to it). Every snapshot links the compiler's own
  library folder to that one, which it reads from disk; a read of its own files
  is an error. No package lays or copies a compiler: the executable is the one
  npm installed (`typescript-native`). The layer states `ts.version` as the
  version `lib/package.json` names, because the library store keys its answers
  by it.

`node scripts/test-files.mjs run ts7-layer-1` (to `-3`) runs the test files on it.
`scripts/ts7-layer-failing.json` lists the ones that still fail, by what each
waits for. A file not on the list that fails, or one on it that passes, fails CI,
so the list only shrinks. A file that fails on one platform only is on
`scripts/ts7-layer-failing-<process.platform>.json` (`darwin`, `win32`), which CI's
`sidecar-layer-platforms` lanes read; the Windows list holds the files that fail
on TypeScript 6 on Windows too (carrick#5768). Every file name the layer takes
or gives goes through `src/ts7/paths.ts` (`normalized`): forward slashes, a
capital drive letter, as the engine and TypeScript 6 name a file.

`node lister/ts7-bundle.mjs` builds the one-file engine on the layer, with its
library files beside it, into `dist/ts7-bundle`. `tests/check_changed_layer_test.rs`
compares its `check --changed` answers with today's engine.

## Files

| File | Description |
|------|-------------|
| `src/index.ts` | Entry point, message loop, dispatch, response/progress frames |
| `src/types.ts` | Request/response interfaces |
| `src/validators.ts` | Zod schemas; the authority on request shape |
| `src/project-loader.ts` | tsconfig resolution and ts-morph project construction |
| `src/print-type.ts` | Type text printed at an enclosing node, naming each module by its declaring file |
| `src/capture/compiler-options.ts` | The options every program the sidecar builds carries; the rest of the sidecar reaches it through `capture/index.js` |
| `src/bundler.ts` | Legacy symbol bundling |
| `src/type-inferrer.ts` | Inference at a locator, with extraction-config unwrapping |
| `src/definition-resolver.ts` | Alias resolution out of a capture stub tree |
| `src/library-claims.ts` | `verify_library_claims`, `verify_client_semantics` and `list_library_surface`: library claims against a package's own declarations, and the surface they are read from |
| `lister/build.mjs` | Bundles the sidecar into the surface lister artifact and writes its manifest; esbuild is installed by `lister/package.json`, not the sidecar's own |
| `src/type-structural-expander.ts` | Shared structural rendering of a resolved type |
| `src/capture/` | capture_v2 and check_v2; contract in `capture/api.ts` |
| `src/capture/guarded-fs.ts` | The write guard: every file the sidecar writes or deletes goes through it, held to the request's own roots |
| `test/` | Compiled and run by `npm test` |

## Error Handling

`status` on every response:
- `"ready"` / `"not_ready"` — `init` and `health` only
- `"success"` — the request answered
- `"error"` — the request failed; read `errors`
- `"progress"` — the request is still being worked on; never terminal (see "One request at a time, and progress frames")

A request that fails validation answers with `status: "error"` and the zod message, e.g. `Invalid request: requests.0.infer_kind: Required`:
```json
{ "request_id": "4", "status": "error", "errors": ["Invalid request: ..."] }
```

Per-item failures inside `infer` and `bundle` do not fail the batch: they arrive as `errors` / `symbol_failures` beside the results that succeeded.

## Performance

- **Init**: resolution only, so it does not scale with the tree; the program is built by the first request that reads it
- **Warm requests**: fast for small batches; a first `infer` on a large program pays the build
- **Memory**: grows with the program; `CARRICK_SIDECAR_MAX_OLD_SPACE_MB` raises the heap cap

The Rust client's readiness budget is `CARRICK_SIDECAR_READY_TIMEOUT_SECS`.

## Debugging

stderr carries the log:

```bash
node dist/src/index.js 2>sidecar.log
```

```
[sidecar] Process started
[sidecar] Initializing with repo_root: /path/to/repo
[sidecar] Initialization complete in 523ms
[sidecar:error] Symbol not found: Foo
```

## See Also

- `src/services/type_sidecar.rs` — the Rust client
- `src/sidecar/src/capture/api.ts` — the capture/check contract (anchors, stub result, verdicts)
- `src/engine/type_compat_v2.rs` — how the driver builds pairs and reads verdicts
