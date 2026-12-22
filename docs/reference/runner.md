# Running a scan from a runner

The scanner's side of the contract with a process that runs `carrick` on a
checkout it made itself: a container the cloud starts, or any CI other than
GitHub Actions. A GitHub Actions run needs none of this; the Action passes no
flags and the scan reads its context from `GITHUB_*`.

## The command

```
carrick <path> --repo <owner/name> --upload
```

- `--repo <owner/name>` is the repository the checkout is. It decides:
  - the name the scan compares its stored blobs against: which stored
    generation it reuses, so whether unchanged files replay their answers or
    go to the model again;
  - which downloaded copies are this repository's own and which are siblings
    in the cross-repo join;
  - the repository `start-scan` and the preflight-failed marker name.

  Without it the repository is the basename of `GITHUB_REPOSITORY`, else the
  checkout folder's name, and the full name sent to the cloud comes from the
  origin remote. When the flag and the origin remote disagree, the run logs it
  at info and uses the flag. The value must be `owner/name`; anything else is a
  usage error.
- `--upload` / `--no-upload` decides whether the scan uploads its index.
  Without either, the scan decides from the GitHub context: no upload on a
  `pull_request` event or a `refs/pull/*` ref, upload on `refs/heads/main` and
  `refs/heads/master` only, and upload when nothing is set.
  `CARRICK_OUTPUT_JSON` never uploads, and `--upload` with it is a usage error.
  A `--no-upload` run that opened a scan and finished ends it with
  `close-scan`, reason `no_upload`, so its slot is released straight away. A
  run that failed reports `scan-failed` instead.

- `--changed-only` analyses only the services whose inputs changed since
  their stored index, and carries the rest (carrick#2227,
  `src/change_scope.rs`). A carried service is not analysed and the type
  checker is never asked about it: its stored generation stands in for it
  in the cross-service join, as a held-back service's does. Together with
  `--no-cache` it is a usage error.

- `--pr <number> --pr-head <sha> --pr-base <sha>` scan a pull request's tree
  outside GitHub Actions (carrick#2229, `src/pr_context.rs`):

  ```
  carrick <path> --repo <owner/name> --pr <n> --pr-head <sha> --pr-base <sha>
  ```

  Optionally with `--changed-only`. All three or none; the number is a
  positive integer and each sha is 40 hex characters. The flags win over
  `GITHUB_REF`, `GITHUB_RUN_ID` and the `GITHUB_EVENT_PATH` payload, which
  otherwise supply the same four facts. The result the scan posts carries the
  number and head from the flags and no run id.

  A pull request scan never uploads: `--pr` with `--upload` is a usage error,
  and a run that opened a scan ends it with `close-scan`, reason
  `pull_request`, including when `--changed-only` analysed nothing.

  The checkout must be the pull request's tree, checked before anything is
  analysed:

  | HEAD | Checkout | Base |
  |---|---|---|
  | A merge commit whose second parent is `--pr-head` | merge | the first parent |
  | `--pr-head` itself | head (a PR with conflicts) | `--pr-base`, the merge base rather than the base branch's tip |
  | Anything else | refused, exit 2 | |

None of these flags is listed in `carrick --help`.

### The endpoint delta

A pull request scan lists an operation (HTTP route, GraphQL field, socket
event or pub/sub topic) as new or removed only when the pull request's own
diff places it (carrick#3080, `src/pr_delta_anchor.rs`). The diff runs from
the merge base of the base commit and HEAD to the tree the scan read.

- A new operation is listed when the pull request adds its file, when its
  line is one the pull request added or changed, or when main's index holds
  an operation at the same place (an edit elsewhere changed what that
  registration resolves to, such as a mount prefix or a path constant).
- A removed operation is listed when the pull request deletes its file or
  replaces its line, or when this scan holds another operation at the place
  its line moved to. One main changed between its indexed commit and the
  merge base is main's, not the pull request's. When git cannot read the
  file at main's commit, the operation is listed only if the pull request
  edits or deletes that file.
- The same-place passes (a new operation at main's place, a removed one
  whose place this scan holds) list nothing for a service whose inputs other
  than source files and schemas the pull request changes (carrick#1712,
  `change_scope::reading_moved_since`): its manifest, lockfile, tsconfig
  chain or `carrick.json`, the packages it loads. Those inputs can move how
  the scanner reads a registration the pull request never touched. The
  exemptions of `--changed-only` apply: a version-only manifest bump and a
  dependency move that reaches nothing the service loads leave the passes
  open. A row the diff places by its lines is listed whatever moved. The
  cost: a pull request that changes such an input and also moves a mount
  prefix or a path constant lists no delta for the routes that moved.
- Everything else is a reading that moved. It is counted in one info line of
  the run log and not listed.
- Each listed operation carries `edge_source`: `fact` when a deterministic
  pass stated every row of it, `candidate` when the model stated any (a new
  operation's rows are this scan's, a removed one's are main's). A removed
  HTTP route is `candidate` whatever its rows on main were when the pull
  request wrote, on a line it added or changed, a route registration of the
  same service whose path the scan could not read and whose method serves
  the route's: the registration may still serve it, so its absence proves
  nothing (carrick#3222). Registrations of the other protocols whose name
  the scan could not read are not counted yet.
- With no base commit, or when git cannot read the diff, the scan lists no
  endpoint changes and says why in the run log.

### Dependency updates and finding attribution (`reading_moved`)

When a pull request changes the version of a package a service loads, a
finding that exists only at head, where that service is the producer or
consumer, is marked as not compared with main
(`on_main_unknown: "reading_moved"`) instead of as introduced by the PR.

**Why.** The library store keeps one answer per package version. After a
version change (`change_scope::packages_moved_since`), the scanner can read
unchanged code differently, so the finding may come from code the PR never
wrote. The check goes neutral and never fails on such a finding.

**Which files count.**

- A package move: a manifest, lockfile or package manager setting that
  changes the version of a package the service loads.
- Not a package move: any other file, including schemas, JSON data files,
  tsconfig and source. A PR that edits only these keeps its findings
  attributed to it.
- A PR that does both still gets `reading_moved` for the services that load
  the moved package.

## What `--changed-only` analyses

A service's base is its own stored blob's commit; services of one
repository can sit at different commits. The paths changed since that
commit are listed from the repository's top level, against the working
tree, untracked files included.

What a service reads, computed on the tree being scanned:

- its roots: `directory` and every `include`, minus the directories of
  services nested inside it;
- its import closure: every walked file's imports and, transitively, the
  imports of every repository file they reach, resolved by the scanner's own
  resolver (relative paths, tsconfig `paths`, workspace package names);
- every workspace package that closure enters, as its whole directory;
- its tsconfig (the one `carrick.json` names, else the nearest
  `tsconfig.json` at or above its directory), every config its `extends`
  chain reads, and each directory or file that config's `include` or
  `files` names;
- its manifest, its declared `graphqlSchemas`, and any committed printed
  GraphQL schema the scan found its code defines.

A service is analysed, and the run logs why, when:

| Reason | Condition |
|---|---|
| `no_stored` | No stored blob for this repository and service. |
| `other_scanner` | The stored blob's cache version is not this run's, or (on a run that asks the model) its scanner version is not. |
| `stored_dirty` | The stored blob was read from uncommitted changes. |
| `stored_incomplete` | The stored blob records degraded types, or (on a run that asks the model) files the model never answered or candidates no model was asked about. |
| `config_changed` | Its `carrick.json` entry differs from the stored one, or, for a service that declares no `graphqlSchemas`, the root fields of committed printed schemas its code is found to serve differ from the GraphQL rows its stored index serves among them (another service's code now defines one of them, for example). |
| `commit_missing` | git cannot compare the stored commit, for example because the clone lacks it. |
| `unresolved_import` | An import in it or in its closure resolves to nothing, is neither a declared dependency nor a runtime builtin, and could name a changed path: for a relative specifier, that path with any extension or a directory index under it; for an alias whose target is missing, anything under the target; for any other bare specifier, a file whose path without its extension ends with the specifier. An unresolved import that could name no changed path is not a reason (carrick#2826): a package that changed shows as a `repo_input_changed`, or as an `inputs_changed` when a dependency-only move moved it. |
| `extends_unfollowed` | A tsconfig `extends` it reads could not be followed. |
| `repo_input_changed` | A lockfile, any `package.json`, `pnpm-workspace.yaml`, any `deno.json` or `deno.jsonc`, `.gitattributes` or `.gitmodules`, any `.npmrc`, `.yarnrc`, `.yarnrc.yml` or `bunfig.toml`, or `carrick.json` changed. Every service is analysed. Three changes are not one: a `carrick.json` the tree holds untracked that names exactly the stored services, a `package.json` that differs from the stored copy only in its top-level `version` (that one is read only by the services that import its package), and a dependency-only move (below). A changed `*.graphql`, `*.gql` or `*.graphqls` file is a `repo_input_changed` only for the services that read it (below). |
| `inputs_changed` | A changed file a scan reads is under a root, in the closure, or under an input directory (a README, an image or a changelog there is not read; a test source there counts unless it was edited and still loads the same modules and declares no global or module augmentation), or a path was added or deleted in a directory where one of its imports is looked up. A changed `.gitignore` is judged apart from the repo inputs: it counts for a service when an untracked path under its folder is one the service reads and its walk could enter, or when the service reads the `.gitignore`'s folder whole (a workspace package it enters). Or the service loads a package a dependency-only move moved; the detail is then `<file>: <package>`, the changed manifest or lockfile that moved it. |

A changed **GraphQL schema file** (carrick#5424, `catalogue_gives` in
`src/change_scope.rs`) is read by a service when:

- the service reads it by path: it is under the service's roots, in its
  import closure, under a directory it reads whole, or among its declared
  `graphqlSchemas`;
- its root operation fields differ before and after the change. Every
  service's GraphQL documents are checked against every schema's root
  fields, so every service is analysed;
- its root fields are the same but its types changed, and the service's
  stored index holds a GraphQL call;
- the service declares `graphqlSchemas` or serves a printed schema;
- a file the service reads imports a schema file by a path that is not
  relative (an alias or a bare path);
- either version of the file cannot be read, or there is no stored index to
  check.

An executable document (operations and fragments only), an empty file, or
text that is not GraphQL gives other services nothing. Only the services
that read it by path are analysed.

A **dependency-only move** (carrick#3115, `src/dependency_move.rs`) is a
change whose repository inputs are all modified `package.json` files that
differ only in `dependencies`, `devDependencies`, `peerDependencies`,
`optionalDependencies` and the top-level `version`, and modified
`pnpm-lock.yaml` (v6, v9), `package-lock.json` or `npm-shrinkwrap.json`
(v2, v3) files, with both copies of each read and parsed. Every manifest
whose dependency maps moved must have a changed lockfile in its install root
(the nearest directory at or above it that holds a lockfile, holding exactly
one), and no moved name may be a workspace package. Any other change to a
repository input (another key, an added or deleted file, `yarn.lock`,
`bun.lock`, `deno.lock`, `pnpm-workspace.yaml`, `.npmrc`, a lockfile setting
or format version) is a `repo_input_changed`.

What moved, per install root: every name a manifest re-specified and every
package whose lockfile entry was added, removed or changed. A service loads
a moved package when, in an install root holding one of its paths, the
package is reachable through the lockfile's dependency graph (both copies,
every version) from a package the service names: the package of every bare
specifier its source files read (tests included), its closure files and
every source file under its input directories read, a `#` import's package
targets, and its tsconfig chain's package `extends`, `types`,
`jsxImportSource` (`react` for a React `jsx` mode) and `paths` targets under
`node_modules`. A moved `typescript` or `@types/*` package counts for every
service under its install root. A changed manifest or lockfile otherwise
counts only where it sits outside the service's roots in a path it reads.
A changed `.gitignore` is judged by its own rule and does not stop a move
from being dependency-only.

Otherwise it is carried. Each service gets one `scope:` log line, followed
by a summary and the closure walk's wall time.

A carried service's type verdicts, SDK edges and boundary are computed
again in the join. It is uploaded only when one of those differs from its
stored blob, stamped with this run's commit, `dirty`, time and build. Every
other carried service keeps its stored row. A run in upload mode that
writes nothing ends with `close-scan`, reason `no_change`, and exits 0.

## Environment

| Variable | What it does |
|---|---|
| `CARRICK_TOKEN` | The credential. Overrides the file `carrick login` writes. |
| `CARRICK_RUN_ID` | The run this scan belongs to, so the scan's log and the runner's join on one key. |
| `CARRICK_RUN_REPO_COUNT` | How many repositories the run covers, so the cloud waits for all of them before it mails. |
| `CARRICK_SIDECAR_MAX_OLD_SPACE_MB` | The type checker's V8 heap cap, in MB. `0` passes no cap. |
| `CARRICK_FAIL_ON_TYPE_MEMORY` | Stop the scan and exit 3 when the type checker runs out of memory at the run's cap. Unset, that service lands without types, or keeps its stored index if that has types (see `CARRICK_ALLOW_MISSING_TYPES`). A service that runs out of memory under its own cap is re-analysed alone at the run's cap, whether or not this is set. |
| `CARRICK_ALLOW_MISSING_TYPES` | Upload a service whose types this run lost, even when its stored index has them. Unset, that service keeps its stored index and the other services upload. CI then exits 1, and a laptop or runner exits 0 with a warning. Without it, the scan aborts when the compiler engine isn't ready in time; with it, the scan runs without types. |
| `CARRICK_SERVICE_CONCURRENCY` | How many services are analysed at once, counting each service's compiler walk with the analyses when the walks run. `1` is one at a time. Unset, the scan admits services while each one's memory fits the run's budget, at most 8 and one less than the cores. A service's memory is its type checker's heap cap, sized from the peak its previous scan stored, plus 1 GB. A higher number is honoured even when memory would not allow it. |
| `CARRICK_MEMORY_LIMIT_MB` | The memory, in MB, the run's task may use. The scan's budget is this, less what the scanner and its type checkers already hold, less 2 GB kept back. Unset, the budget comes from the container's cgroup limit, or else the machine's free memory. |
| `CARRICK_ANSWERS_AHEAD` | Set to `0` to disable read-ahead prefetching and query changed files on demand only when analysis reaches that service. When unset (default), prefetches changed files one service ahead while analyzing the preceding service; matching prefetched responses are reused, and unmatched queries are fetched on demand. Read-ahead is skipped for any service without a stored baseline blob. |
| `CARRICK_ALLOW_UNPREPARED` | Scan a checkout whose dependencies are not installed instead of refusing it. |
| `CARRICK_PROMPT_ENDPOINT` | Where the four prompt routes (`/analyze-file`, `/generate-intent`, `/framework-detect`, `/framework-guidance`) are sent, instead of the build-time endpoint. `http://127.0.0.1:<port>` or `http://[::1]:<port>` only; anything else is a usage error (exit 2). `/library-claims` and `/types/check-or-upload` keep the build-time endpoint. Headers and bodies are unchanged. |
| `CARRICK_PROMPT_TIMEOUT_SECS` | The per-request timeout of the four prompt routes, in whole seconds, 1 to 900; anything else is a usage error (exit 2). Unset: 60. Other routes keep 60. |

## Clone shape

The folder the checkout lives in can have any name once `--repo` is passed.
For unchanged files to replay their stored answers, the commit each service's
stored blob was written at must be present in the clone.

- A partial clone (`--filter=blob:none --depth=1`) works with that commit
  fetched the same way. The scan's git commands fetch no file contents; a
  tracked file edited after checkout reads as changed and is analysed again
  (`unchanged_since`, `src/git_state.rs`).
- Each service carries the commit of its own stored blob, and the commits
  differ when services landed at different times. Fetch every distinct one
  (`resolve-repos` lists them per service as `hash`), not one.
- A stored commit that no longer exists on the remote, for example after a
  force push, cannot be fetched; that service runs in full.
- A `--pr` scan names the functions the pull request added, edited or
  removed by reading each changed file at the merge base of HEAD and
  `--pr-base`. The clone must hold that merge base and, in a partial clone,
  both copies of every changed file: one `git diff -M <base> HEAD` with its
  output discarded fetches them. The scan reads only what the clone holds
  (git 2.44 or later), so a missing copy leaves the result's `functions` as
  `base_unavailable` and the reason in an info line (`changed_files`,
  `src/git_state.rs`).
- Keep the tree clean before the scan: install with frozen lockfiles where
  the manager allows it. A rewritten tracked file also marks the upload
  `dirty`. With `CARRICK_INSTALL_LOCKFILE_RETRY=1` (the runner sets it), a
  frozen install that fails is retried once without the frozen lockfile and
  the lockfile in the tree is left byte-identical (`scripts/install-scanned-deps.sh`).

## Exit codes

| Code | Meaning |
|---|---|
| 0 | The scan finished. What it still owes (pending services, losses allowed by `CARRICK_ALLOW_PARTIAL_ANALYSIS`, budget refusals) is in its summary. |
| 1 | The scan failed, and the stage was reported to the cloud (`scan-failed` or `preflight-failed`). Includes an unknown argument to the bare scan. In CI, also when a service lost its types at resolution and kept its stored index, which has them. The other services have uploaded, and the error says "Nothing was uploaded." if all were kept. A laptop or runner exits 0 with a warning instead. |
| 2 | Usage: an unknown command, a local command's parse error, a `--repo` value that is not `owner/name`, `--upload` with `CARRICK_OUTPUT_JSON`, or `--changed-only` with `--no-cache`. |
| 3 | The type checker died of memory and `CARRICK_FAIL_ON_TYPE_MEMORY` was set: it reached its V8 heap limit, or the kernel killed it and the cgroup counted an OOM kill. A death in a service's analysis lands every service whose own type checker lived, and not that one; services not yet started when it died are not started; a death in the cross-service check lands every service without verdicts. The scan was reported as `scan-failed`, with a reason starting `types_out_of_memory:` that names the stage and the heap cap. Run it again on a larger machine (`src/scan_health.rs`, `TypesOutOfMemory`). |
| 101 | Panic. It is first reported as `scan-failed` with reason `panic` (`src/panic_report.rs`). |
| 129 / 130 / 143 | SIGHUP / SIGINT / SIGTERM (`src/shutdown.rs`). 143 is also an ECS `StopTask` or a Spot reclaim. |
| other | Killed from outside. 137 is SIGKILL, which on ECS is usually the task's memory limit: read the stop reason. |
