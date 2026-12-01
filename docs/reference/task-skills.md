# Task skills

The five skills `carrick init` installs, what each one does, and when it fires.

Governed code: `npm/carrick/src/init/task-skills.ts` (the install, the stamp and
the removal) and `npm/carrick/templates/skills/` (the bodies, one markdown file
each).

A skill here performs a task. Every step that finds something is a Carrick tool
call or a `carrick check` run, and the agent's work is to confirm what came back
in source, classify it, decide and act. A body that asks the agent to go and
explore instead is not one of these.

An older setup may hold a reminder skill at `.claude/skills/carrick/SKILL.md`,
written by the retired scaffold tool; nothing below reads or writes it.

## The five

| Skill | When it fires | What it calls |
|---|---|---|
| `carrick-impact` | Before changing or removing a route, a handler, a response shape, an event, or a function other code calls. Also on "who calls this" and "what breaks if I change it" | `get_operation`, `get_callers`, `check_compatibility`, and `carrick check <file> --recheck --json` for a file already edited in the working tree |
| `carrick-reuse` | At the end of a task that added or changed functions, and on "does this already exist" | `find_similar`, targeted with up to 20 entries |
| `carrick-drift` | Before changing a request or response type, and when a compatibility verdict names a problem with no location | `get_project_map` for the pairs, then `get_contract_pair` per pair |
| `carrick-census` | "Which endpoints do X" questions, and before changing a shared helper | `search_by_intent` in two wordings (purpose and mechanism) to find the shared function, then `get_callers` up to the endpoints, then `get_operation` for each endpoint's callers |
| `carrick-audit` | "What is wrong in this codebase", "what should we clean up", project health checks, and where the whole project has built the same thing twice | For the estimate: `get_project_map`, `get_service_graph`, `find_similar` with `audit: true`, and `get_findings`. Per section: `get_api_endpoints`, `check_compatibility`, `get_contract_pair`, `get_operation`, `get_callers`, and `search_by_intent` |

Each of the four task-scoped skills reports a table first, with a file and line on every row and a fixed
set of class words (DUPLICATE, VARIANT, FALSE POSITIVE; MATCH, DRIFT,
UNRESOLVED, NOT JUDGED, CONSUMER UNTYPED, PRODUCER UNTYPED; COMPATIBLE,
INCOMPATIBLE, UNRESOLVED, NOT COMPARED). Every verdict state a tool can return
carries a class, because a state with no class is a finding the skill drops. A
`carrick-drift` operation whose stored verdict is `unresolved`, or which carries
no verdict at all, is classed, and its two type texts are read against each
other and reported as "type texts differ" rather than as a verdict.
Each relays the counts its tool stated about what it did not look at. None of
them edits code unless asked, and each ends by offering one issue per finding.

`carrick-audit` covers the whole project. It estimates tokens and minutes
before reading any source, then waits for a go-ahead. It runs its five sections
(A to E) in sub-agents where possible, proves each item in source, and ends
with a fix list. It edits only items you choose.

## Classing, and what makes it unskippable

A class word the body defines and nothing applies is a class word the write-up
leaves off the hard rows, which is what carrick#1349 measured. Three properties
hold the class column to the tool's answer, and the skill tests pin them.

Every row the tool returned carries a class, and the column is never empty. In
`carrick-reuse` the rows are the matches of a targeted call, classed against the
function asked about. In `carrick-impact` they are the consumer call sites, and
in `carrick-drift` the operations.

The tests are mechanical and ordered, so the first that holds decides and two
words cannot describe the same row equally well. `carrick-reuse` reads both
spans and takes a different contract as FALSE POSITIVE, one contract with a
behavioural difference it can name in a clause as VARIANT, and one contract with
nothing left to name as DUPLICATE. A copy whose own comment, or the header of
its file, names the file it mirrors is a VARIANT whose clause is "documented
mirror"; `find_similar` carries no field for that, and the evidence is in the
file it points at. A run against our own index read two mirrored copies as one
behaviour while the comment naming the mirror sat above the module, which is why
the body reads the file head and not the function's own lines alone.
`carrick-drift`, where a stored verdict and an untyped side both fit, takes the
first of DRIFT, PRODUCER UNTYPED, CONSUMER UNTYPED, UNRESOLVED, NOT JUDGED,
MATCH.

A partial write-up is visible in the report. Each body pages its tool to the end
and states rows returned against rows classed, so a table that stops short says
so in its own numbers.

## Where they are written

`carrick init` writes identical copies for each coding agent found on the
machine: `.claude/skills` for Claude Code and `.agents/skills` for Codex. An
agent is found if its command is on `PATH` or its settings folder exists
(`$CLAUDE_CONFIG_DIR` or `~/.claude`, `$CODEX_HOME` or `~/.codex`). If neither
is found, `init` writes both. Existing files for an undetected agent are kept up
to date, but none is created. A folder inside another repository always gets
both, because those files are the team's.

```
.claude/skills/<name>/SKILL.md
.agents/skills/<name>/SKILL.md
```

`carrick init` keeps its own files out of `git status` (carrick#4881) in two
cases. The first is a folder that is the top of a git repository. The second is
each repository inside a folder of repos, because an agent started inside a
repo reads neither host's files from the folder above (carrick#1512). In each
such repository:

- The Claude Code hook entries go in `.claude/settings.local.json`, not
  `.claude/settings.json`.
- The skills and the hook launchers (`.claude/carrick-hook.sh`,
  `.codex/carrick-hook.sh`) are written as usual. So is `.codex/hooks.json`,
  when git does not track it.
- Every path init writes is listed in a marked block at the top of
  `.git/info/exclude`. The block is written before any of the files it names.
- The block also holds the line `__carrick_surface_*`, which keeps a running
  check's temporary files out of `git status`.

`carrick remove` reads the block back and removes exactly those files and
entries, then the block, which leaves the exclude file as it was
(`npm/carrick/src/init/repo-copies.ts`). A folder that is not a git repository,
or one below the top of a repository, keeps the earlier layout. Its hooks go in
`.claude/settings.json`, and nothing is written to an exclude file.

Init does not hide a path git already tracks:

- When a committed `.claude/settings.json` has Carrick's hook entries, `init`
  updates them in place, and git shows the file as changed to commit. It adds no
  second set to `.claude/settings.local.json`, so the hooks do not run twice.
  Committed hook launchers and task skills are also updated in place. A new
  skill beside committed ones is written where git shows it.
- When `.codex/hooks.json` is tracked and the machine has Codex, init adds
  Carrick's entries to it, and git shows the file as changed. Codex reads hooks
  only from that file and from `$CODEX_HOME/hooks.json`, so it has no file per
  clone.
- The Carrick section in `AGENTS.md`, and in a `CLAUDE.md` the repository
  already has, is one line between its markers that points at
  `.carrick/RULES.md`, and git shows those files as changed. The rules
  themselves are in `.carrick/RULES.md`, which git ignores, so a change to the
  rules never changes a committed file.

An older install that put Carrick's entries in a tracked `.claude/settings.json`
is moved, and `carrick init` takes them out of that file. When nothing else in
the file changed, it writes the file back exactly as the last commit has it.
The entries go in `.claude/settings.local.json`.

Init also adds `"mcp__carrick"` to `permissions.allow` in the settings file that
holds its hooks. A headless run such as `claude -p` can then call Carrick's
tools, which only read. `carrick remove` takes out that entry and leaves every
other one.

Where init has settled a Carrick project, its slug is written into every tool
call in the bodies. Where no repository in the workspace names a GitHub
repository, no project is settled and the bodies tell the agent to read
`git remote get-url origin` and pass `repo: "<owner/repo>"` instead.

A skills directory this repository ignores works for the machine that ran
`carrick init` and for nobody else, so init says so once and changes nothing.

## The stamp

Every file ends in a marker and a digest of the body above it:

```
<!-- carrick:skill sha256:0123456789ab -->
```

The digest, not a version number, is what separates the three states a path can
be in on a re-run. A file whose digest still matches is one this package wrote
and nobody has touched since, whichever version wrote it, and a new version
writes over it. A file carrying the marker over a body that has moved has been
edited here, and one carrying no marker was never ours; both are left where they
are and named on the terminal.

A skill root (`.claude/skills` or `.agents/skills`), or the `.claude` or `.agents`
folder above it, that is a symlink leading outside its harness folder is never
written or deleted through: the skills would land in whatever folder the link
points at (a product's own `skills/`, say). `carrick init` names the link in one
line, `carrick doctor` reports the skills as not installed rather than missing,
and `carrick remove` leaves the target alone. A link that stays inside its
harness folder is an ordinary folder.

`carrick remove` deletes the files whose digest still matches, and names the
rest for a human. It is the one thing `carrick remove` deletes from a repository
rather than printing a `git rm` line for, and the digest is why: those bytes are
reproducible from this package and hold nobody's work.

`SCAFFOLD_FILES` in `src/git_state.rs` lists these eight paths, so a first run
does not read its own install as a dirty tree. A skill added or renamed here is
added there in the same change.

## Staying current (carrick#1333)

`npm install -g carrick@latest` changes the binary and nothing else, so a
workspace keeps the hook entries and skill bodies of whichever version first ran
`carrick init` in it. Three things answer that:

- **`carrick doctor`** reports the skills that are missing, the ones still ours
  over a body an older version rendered, and the ones edited here. The first two
  are findings; an edited file is a note, because a team that changed a skill
  meant to and init will not touch it.
- **One line a day**, on stderr, from any command that is not a hook, `lsp`,
  `init`, `doctor`, `remove` or `uninstall` (`npm/carrick/src/init/outdated.ts`). The day it
  was last said is `~/.carrick/last-notice`, and it is only spent when there was
  something to say.
- **Session start** brings our own files up to date itself
  (`npm/carrick/src/init/self-update.ts`): the hook entries in
  `.claude/settings.json` and `.claude/settings.local.json` (Claude Code
  sessions only), and, in Claude Code and Codex alike, the task skills still
  ours under `.claude/skills` and `.agents/skills`, the one-line Carrick section
  between its markers in `AGENTS.md`, and in a `CLAUDE.md` the folder already
  has (init writes it there too and never creates that file; `carrick remove`
  takes it out and keeps the file), and the rules file `.carrick/RULES.md`,
  written when it is missing or differs from this version's text. It prints one line for
  each ("Carrick brought its hook entries in <file> up to date for <version>.")
  and records the version, so the "run `carrick init`" line is not what an
  upgrade costs. It skips a file that holds no entry of ours, a settings file
  that is not JSON, an edited or foreign skill, a skill root that is a link out,
  and a running version older than `.carrick/cli-version`. A settings file is
  rewritten once per version (`.carrick/hook-entries-updated.json`), so an entry
  removed on purpose stays removed until the next upgrade. `.codex/hooks.json`
  is never written: Codex holds a changed project hook as untrusted until the
  user approves it, so while it is out of date the "run `carrick init`" line stays.
- **A task skill new in a release** reaches an install at its next session
  start (carrick#4893). It is written beside Carrick's other skills in that
  folder, and kept hidden or untracked as they are. Where git tracks them it is
  not written, and the session-start line names it.
  `.carrick/task-skills-written.json` records which skills each folder has been
  given, so a skill someone removed stays removed. An install made before that
  record existed gets each missing skill once. The allow entry follows the same
  rule: it is added once per settings file and never again after someone takes
  it out.
- **`carrick init`, run again**, is the full refresh. It rewrites only what is
  still ours and names what it left, so it is safe to run unattended.

What decides "out of date" is content, never a version number. A skill is
compared by digest against the body this version renders, and a hook entry by
its event, matcher, command and timeout against what `expectedCarrickHooks`
writes — so a release that changes neither leaves an install current, and a
formatter run over somebody's settings file changes nothing this reads. Nothing
writes a marker into a settings file or an MCP entry: those documents belong to
the agent client that validates them, and a key it does not recognise is a key
it may one day reject, at which point every hook in the file stops running
silently. The cost is that a hook entry somebody edited by hand reads the same
as one an older version wrote, and `carrick init` rewrites it either way; the
rest of their file is never touched.

Whether the refresh should instead be a `carrick update` command is open
(carrick#1333).

## The repo selection (carrick#1344)

In a folder of sibling repos, `carrick init` asks which repos the install
covers, and writes the answer to `carrick-workspace.json` in that folder:

```json
{ "exclude": ["web"], "carrick": { "exclude": ["web"] } }
```

`exclude` is the scanner's own field — `Workspace::load` drops those
directories, so `carrick index`, `carrick refresh` and the next `carrick init`
never derive them, and the read path behind `carrick check` withholds an answer
for a file inside one even while the index still holds its rows
(`src/local_mode/workspace.rs`, `excluded_repo`). The `carrick` key beside it
records the names init added, and nothing in the scanner reads it: it exists so
`carrick remove` takes back exactly those and leaves a name the user excluded
themselves. A file that was nothing but init's selection goes with it.

`--repo` naming an excluded repo is refused, and the refusal names the file: an
excluded repo is invisible to the derivation, so the flag would otherwise reach
the carrick#991 rule that attaches an unmatched value to the one repo with no
GitHub identity.

## What the hooks deliver

The end-of-task hooks report what the agent's edits came to and never ask the
agent to start something new once the task is done.

| Hook | Governed code | What it does |
|---|---|---|
| `carrick hook post-edit` | `npm/carrick/src/hook/post-edit.ts`, `npm/carrick/src/hook/edit-flow.ts`, `npm/carrick/src/hook/apply-patch.ts`, `npm/carrick/src/hook/similar.ts` | re-checks the edited files, prints what needs acting on, queues a background re-check for an edit that needs a re-scan, and lists the indexed functions a new function may already exist as (`recheck.new_functions[].similar`, carrick-cloud#3490) |
| `carrick hook stop` (Claude Code) | `npm/carrick/src/hook/stop.ts`, `npm/carrick/src/hook/stop-wait.ts` | delivers finished background re-checks, names the files still being checked, and returns at once |
| `carrick hook user-prompt` (Claude Code and Codex) | `npm/carrick/src/hook/user-prompt.ts`, `npm/carrick/src/hook/late.ts` | delivers the background re-checks that finished since the last hook ran, with the next prompt |
| `carrick hook post-bash` (Claude Code) | `npm/carrick/src/hook/post-bash.ts`, `npm/carrick/src/hook/late.ts` | delivers finished background re-checks after any shell command |

**No hook waits for a running re-check.** Its result arrives at the next hook
event (the next edit, read, shell command or prompt) and is delivered once.

The per-session store (`npm/carrick/src/hook/reuse.ts`, under
`~/.carrick/sessions/<session_id>.json`, outside every repository) remembers
which files' uses lines and which new functions' similar-function blocks were shown, which
files the Read hook asked about, and the last edit per workspace.

**No reuse nudge (carrick#3436).** Until carrick#3436 the Stop hook named the
functions a task added and asked for one `find_similar` call (carrick#1330).
Across 68 graded runs no code edit followed that call, and summaries repeated
that a new function "isn't in the index yet". Reuse is decided before the code
is written (rule 1 in `.carrick/RULES.md`, the `carrick-reuse` skill), so the
line and the per-session list of new functions were removed from both hosts.
`carrick check --recheck` still answers with `recheck.new_functions`. The
post-edit hook prints one block for a new function that has `similar` rows,
once per function per session, as the edit lands. The hook says nothing
about new functions at the end of the task.

**The channel.** A Stop hook's `hookSpecificOutput.additionalContext` reaches
the model and the conversation continues, so it is the one Stop channel that is
both model-visible and non-blocking. `systemMessage` is shown to the user and
never reaches the model (a Stop hook of ours fired in 21 sessions through that
field and changed nothing). `decision: "block"` reaches the model by refusing to
let the turn end, which is a block. The hook emits `hookSpecificOutput` and
nothing else, and only when a re-check answer needs acting on or is still
running.

**No check line at Stop.** The Stop hook does not ask for `carrick check
--changed`: a 1-3 minute check at every turn end is the user's cost, so the
check is left to the agent's guidance (the AGENTS.md section, the session-start
line and the post-edit "not re-checked" line: "Carrick: <file> was not
re-checked: <reason>. Run `carrick check --changed` before you finish."). An
edit that needs a re-scan is queued for a background runner instead and its
answer is delivered by the next hook that speaks (`npm/carrick/src/hook/late.ts`).

`carrick uninstall` deletes the session records; `carrick doctor` reports a missing
Stop entry with the other two, because both read `expectedCarrickHooks`.

The same hooks run on Codex through a different event and a different payload
reader; that is the section below.

### Codex (carrick#1335)

One implementation, two delivery channels. The re-check, the background queue
and the per-session store are the same code on both hosts. What differs is the
event that delivers a finished re-check and the payload the post-edit hook
reads. Each surviving path of an apply_patch is re-checked exactly as a Claude
Code edit is.

**The event.** Codex accepts `additionalContext` only on `PreToolUse`,
`PostToolUse`, `SessionStart`, `UserPromptSubmit` and `SubagentStart`, and warns
"this event cannot emit additionalContext" for every other one
(`codex-rs/hooks/src/engine/discovery.rs`). Its `Stop` event is therefore not
available to a line that must not block, so finished re-checks are delivered by
`UserPromptSubmit`. `carrick hook user-prompt` prints them in the same
`hookSpecificOutput` object with `hookEventName: "UserPromptSubmit"`. The ruling
of 2026-09-20 took this over a blocking `Stop` hook. It names no function a task
added, as the Claude Code Stop hook does not (carrick#3436).

**The limit that follows.** A result arrives at the next hook event, usually
the next prompt, not when the task that earned it ends. A one-shot run with no
following prompt (`codex exec "…"`) never sees a late result. Claude Code has the
same limit for a result that lands after Stop, so `carrick init` installs
`carrick hook user-prompt` there too.

**The payload.** Codex has no `Edit`/`Write`/`MultiEdit` with a `file_path`. It
edits through `apply_patch`, whose `tool_input` is `{ "command": "<patch text>"
}` (`codex-rs/core/src/tools/handlers/apply_patch.rs`), and one patch can touch
several files. `npm/carrick/src/hook/apply-patch.ts` reads the four header lines
out of it: `Add File` and `Update File` are re-checked, `Delete File` is dropped
because the path is gone once the patch applies, and `Move to` replaces the
`Update File` above it because the destination is the file that now exists. Each
surviving path is re-checked exactly as a Claude Code edit is.

**The file.** `carrick init` writes `.codex/hooks.json` — Codex's project config
layer (`ConfigLayerSource::Project`), which nests its groups under a `hooks` key
in the same shape a `.claude` settings file does, so the merge, the reader and
the remover are the ones in `settings.ts`. It holds three entries: `SessionStart`
(the index map before the agent's first move; `hook session-start` prints it as
`hookSpecificOutput.additionalContext` when Codex runs it, and as plain text
under Claude Code), `PostToolUse` with matcher `apply_patch` (matchers are
regexes) and `UserPromptSubmit`. A file
the user already has is merged into entry by entry; an entry is recognised as
ours by the command it runs, which is the same rule the `.claude` file follows.
`carrick remove` takes those entries out, and deletes the file — and the
`.codex` directory, if it is then empty — when nothing but our entries was in
it. `SCAFFOLD_FILES` in `src/git_state.rs` lists the path, so a first run does
not read its own install as a dirty tree.

**One step init cannot take for you.** A project hook is untrusted until Codex
records its hash, and an untrusted hook is discovered and never run
(`hook_trust_status` in `discovery.rs`). Only the `codex` terminal app asks, at its next start, and its
default is to carry on without them; `codex exec` skips untrusted hooks without saying so, and the editor
extension and desktop app hold no prompt of their own (read from Codex 0.154's source, not run). `carrick init`
says so on the line that reports the file.

`carrick doctor` reports a missing or outdated Codex entry the way it reports
the Claude ones, and only where the workspace holds a `.codex/` directory — that
folder is Codex's project config layer and the one init writes into, so its
absence means Codex is not set up here and doctor says nothing about it.

## Ordering against the cloud

The bodies name MCP tools, and a skill that names a tool the deployed server
does not serve is a skill that fails on its first step. `find_similar` and
`get_contract_pair` reach users with the cloud deploy that serves them, so the
release carrying these skills follows that deploy.

A field is a softer case than a tool, because the package can reach a user on
either side of the deploy that serves it, so a body reads what its answer
carries rather than asserting a shape. `carrick-reuse` takes `vector_basis` from
the answer instead of assuming which of the two stored vectors the cosines run
over, and relays whatever keys `not_compared` and `excluded` hold rather than a
list written here. `carrick-census` asks both wordings on one call with
`also_phrased_as` and falls back to a call per wording where the answer carries
no `phrasings`, and it reports `hidden_by_threshold` where the answer carries
it.
