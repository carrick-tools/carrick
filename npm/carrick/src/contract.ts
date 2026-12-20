// The `carrick check|touch <file> --json` output, schema `carrick.check/0`.
//
// The CLI owns this shape: docs/local-mode-output.md and
// docs/schemas/carrick-check-0.json (carrick#708). It may ADD fields; it never
// renames or removes one. Everything here is read-only: the
// plugin parses what it is given, keeps the fields it renders, and drops the
// rest. An unknown `kind`, `result` or `state` value is carried through as a
// string rather than rejected, so a CLI that learns a new verdict result still
// renders a line here instead of nothing.

import { isRecord } from "./fs-util.ts";
import type { HeldLine } from "./held/daemon.ts";

/** Where a break's field is written: `HeldLine.cause` (carrick#5281). */
type HeldCause = NonNullable<HeldLine["cause"]>;

/** A count with up to 200 of its reasons, mirroring `Counted` in src/boundary.rs. */
export type Counted = {
  total: number;
  reasons?: string[];
  truncated?: boolean;
};

/** `ServiceBoundary` from src/boundary.rs, as it rides the check output. */
export type Boundary = {
  commit_hash?: string;
  files_attempted?: number;
  files_lost?: Counted;
  /** Files the parser refused (`path: does_not_parse`); written by the scanner since carrick#3760. Absent reads as 0. */
  files_not_parsed?: Counted;
  /** Candidates no model has been asked about: what `carrick index` classifies. */
  candidates_awaiting_model?: number;
  /** Why this service's types are thin, when the scan recorded a reason. */
  type_extraction_status?: string;
  consumers_not_resolved?: Counted;
  sdk_unresolved?: Counted;
  unknown_call_paths?: Counted;
  model_only_rows?: number;
  model_rows_joined?: number;
  model_contradictions_discarded?: number;
  model_endpoints_discarded_in_claimed_modules?: number;
  /** Model endpoints whose echoed id names no listed site and whose file states no such route. */
  model_endpoints_dropped_unanchored?: Counted;
  routes_without_response_type?: Counted;
  /** Routes that send no response body (`routes_without_body`). */
  routes_without_body?: Counted;
  calls_without_expected_type?: Counted;
  /**
   * Call sites the scan did not read: the exact total, and the first 200 as
   * `file:line: <phrase>`. The CLI resolves the phrase; this port holds no table.
   */
  unread_sites?: Counted;
  types_degraded?: { stage?: string; detail?: string };
  bare_checkout?: boolean;
};

export type Counterpart = {
  /** Hosted-only GitHub owner/repo; it never names a local navigation target. */
  remote?: string | null;
  /**
   * `peer` is a shared external contract: both sides call the same third
   * party and neither serves the other, so it gets no producer/consumer word.
   */
  role: "producer" | "consumer" | "peer" | string;
  service?: string;
  /** Absolute path of the counterpart's repo; null when the index lost it. */
  repo?: string | null;
  /** Relative to the counterpart's own repo, which is not the queried file's. */
  file?: string;
  line?: number;
  /**
   * Set by the CLI when `line` is withheld (the file changed since the index)
   * or only true of another repo's indexed commit; printed after the location.
   */
  line_note?: string;
};

export type Verdict = {
  state: "resolved" | "unresolved" | "not_checked" | string;
  /** Null while `state` is `not_checked`: matched, never compared. */
  result:
    | null
    | "compatible"
    | "type_mismatch"
    | "method_mismatch"
    | "producer_removed"
    | string;
  detail?: string;
};

export type CheckItem = {
  kind: "route" | "call" | string;
  method?: string;
  path?: string;
  /**
   * The dispatch case a row is, ready to append to `method path`:
   * ` {action=start-scan}`. Absent on a plain route or call (carrick#3956).
   */
  dispatch_label?: string;
  line?: number;
  col?: number;
  /** R1: a row whose only source is the model is a candidate, never a fact. */
  source?: "fact" | "candidate" | string;
  resolution_source?: string | null;
  /** One line naming what the row was read off. */
  evidence?: string | null;
  counterparts?: Counterpart[];
  verdict?: Verdict | null;
  /**
   * Which half of the contract the two types below belong to. Present only
   * alongside them, and absent from `touch` entirely.
   */
  direction?: "request" | "response" | string;
  /**
   * The printed type the READING side of `direction` declares: the producer's
   * request type on a `request`, what the call site reads on a `response`.
   * Capped by the CLI at 200 characters.
   */
  expected_type?: string;
  /**
   * The printed type the SENDING side of `direction` states: what the consumer
   * sends on a `request`, the producer's response type on a `response`. The
   * two are the source and the target of one assignability check, so which
   * service holds which flips with the direction.
   */
  actual_type?: string;
  /**
   * Which side sends, where `direction` does not say it: a socket event or a
   * pub/sub topic, whose emitter or publisher (the `call` row, `consumer`)
   * sends and whose listener or subscriber reads. There `actual_type` is the
   * emitter's payload and `expected_type` the listener's type. Absent on every
   * HTTP and GraphQL row (`Item::sent_by` in `src/local_mode/contract.rs`).
   */
  sent_by?: "producer" | "consumer";
  /**
   * The re-check judged this row a problem of the edit (`Item::stated` in
   * `src/local_mode/contract.rs`): it fails, or rests on an index another build
   * wrote. Absent when false, and on every answer that judged nothing.
   */
  stated?: boolean;
  /**
   * Early answers only (the held compiler, `held/early.ts`): the break stood
   * before this edit, as the compiler said it at the previous edit, so it is
   * not this edit's. Absent when false.
   */
  standing?: boolean;
  /** Early answers only: the check left these properties out, as they already differed from the caller's type (`HeldLine.narrowed`). */
  narrowed?: string[];
  /** Early answers only: where the break's field is written (`HeldLine.cause`); the hook names it when it is in another file (carrick#5281). */
  cause?: HeldCause;
  /** Early answers only: the run of the compiler's check this break belongs to (`HeldLine.run`). */
  run?: string;
  /**
   * Early answers only: the commit of main the other side's types were read
   * from (the fact file's commit for the places' repo), or null when the fact
   * file names none. Absent on every row part 2 or the CLI states (T2, carrick#4742).
   */
  main_commit?: string | null;
  /** Early answers only: every place file and the group's home file, absolute: the files whose edit the check did not see. */
  named_files?: string[];
};

/** `UnreadItem` from src/local_mode/contract.rs: one call the scan did not read. */
export type UnreadItem = {
  /** Relative to the repo owning the queried file. */
  file: string;
  line: number;
  /** The stop word (`value_callee`, `recursion`, ...). */
  reason: string;
  /** The words for `reason`, from the CLI's table. */
  phrase: string;
  /** The line is one the working tree added or changed since the index commit. */
  edited?: boolean;
};

export type CheckResult = {
  schema: string;
  /** Set instead of the payload, e.g. `not_indexed`. */
  error?: string;
  /**
   * The sentence the CLI printed for that refusal, which is the one a user can
   * act on: the code says `index_unreadable` where the sentence says which
   * scanner wrote the index and which format this build reads (carrick#1009).
   */
  message?: string;
  file?: string;
  /** Absolute path of the repo owning `file`; `repo` + `file` is openable. */
  repo?: string;
  service?: string;
  index_commit?: string;
  /**
   * Present when this repo's local copy is kept back from the hosted index:
   * the clause the record holds (`kept_short` of `last-sync.json`), which
   * the edit-time lines end with. Absent on a current copy.
   */
  copy_kept?: { behind?: number; reason_short: string };
  /** RFC 3339 time the index or the last refresh of this service ran. */
  indexed_at?: string;
  /** The scanner release that wrote the index. */
  scanner_version?: string;
  changed_since_index?: number;
  stale?: boolean;
  /** The index holds this file and it is no longer on disk. */
  deleted?: boolean;
  items?: CheckItem[];
  /**
   * Calls in this file the scan did not read, at the lines they have on disk.
   * Absent when there are none, and when the file moved past the index with no
   * re-check answer: absent is "not stated", never "none unread".
   */
  unread?: UnreadItem[];
  boundary?: Boundary;
  /**
   * One sentence about what a local index cannot hold at all. Always sent, so a
   * thin index never reads as "there is no API here". It leads `boundary_lines`
   * and, when those are absent, the counts rendered here.
   */
  boundary_note?: string;
  /**
   * The boundary already rendered by the CLI, the same bytes it prints at the
   * tail of its human output. When it is here it is printed as it stands; when
   * it is not, the counts in `boundary` are rendered instead. One renderer owns
   * the wording either way, and which one depends only on what the CLI sent.
   */
  boundary_lines?: string[];
  /**
   * What a `--recheck` call did about this file having moved past the index
   * (carrick#1036). Present on every `check --recheck`, including the ones
   * where nothing ran — a file the tree has not changed, or one no longer on
   * disk — so a reader of `ran` never meets an absent key (carrick#1374).
   * Absent only on a read that did not ask for a re-check.
   */
  recheck?: Recheck;
  /**
   * Whether the type check ran, and why not (carrick#3204). A re-check that
   * answered states its own run; every other answer states the index's.
   * Absent from an older CLI.
   */
  type_check?: TypeCheckState;
  /**
   * Who uses this file from elsewhere in its repo, already rendered by the CLI:
   * one line per type an operation reads and per function with callers in
   * other files (carrick#2067). Printed as it stands. Absent from an older CLI.
   */
  uses_lines?: string[];
  /**
   * The structured form of `uses_lines`: what other files use from this one
   * (`Uses` in `src/local_mode/contract.rs`). Absent from an older CLI.
   */
  uses?: Uses;
};

/** What other files use from the queried one (`Uses` in contract.rs). */
export type Uses = {
  functions: FunctionUse[];
  types: TypeUse[];
};

/** A function the file declares and its callers in other files (`FunctionUse`). */
export type FunctionUse = {
  /** `Class.member` where a call site qualifies it, the bare name otherwise. */
  name: string;
  /** Where it starts; zero when the scan recorded no line. */
  line: number;
  /** Every distinct caller; `callers` lists at most 20 of them. */
  callers_total: number;
  callers: UseCaller[];
};

/** One call site, relative to the same repo as the queried file (`Caller`). */
export type UseCaller = {
  service: string;
  file: string;
  line: number;
  /** The calling function, or `<module>` for a call at the top of a file. */
  function: string;
  line_note?: string;
};

/** A type the file declares and the operations that read it (`TypeUse`). */
export type TypeUse = {
  symbol: string;
  line: number;
  /** What the declaration is where it is not a type; absent for a type. */
  kind?: string;
  operations: TypeOperation[];
};

/** One route or call whose request or response type is the type (`TypeOperation`). */
export type TypeOperation = {
  /** `route` or `call`. */
  kind: string;
  /** `request` or `response`. */
  direction: string;
  service: string;
  method: string;
  path: string;
  file: string;
  line: number;
  line_note?: string;
  counterparts: Counterpart[];
};

/** What the type check did: `type_check` on a check answer and on a status answer. */
export type TypeCheckState = {
  /** False when the check did not run at all. */
  ran: boolean;
  /** Why it did not run. Absent when it ran. */
  reason?: string;
  pairs: number;
  judged: number;
};

/** The `recheck` block of a `carrick.check/0` answer. */
export type Recheck = {
  /**
   * `extraction+types` — re-extracted, re-joined, and at least one row carries
   * a type verdict. `extraction` — the same, and no row of this file carries
   * one: nothing pairs with it, or its pairs were not both resolved.
   * `none` — the items are the indexed ones, `stale_since` says how old and
   * `reason` says why nothing ran: the file has not changed, it is no longer
   * on disk, or a warranted re-check did not finish (carrick#1374).
   */
  ran: "extraction+types" | "extraction" | "none";
  /** Wall time of the re-check. Zero where none was attempted. */
  elapsed_ms: number;
  /** RFC 3339 time the items were computed. Only on a `none`. */
  stale_since?: string;
  /** Why the re-check did not run. Only on a `none`, and always there. */
  reason?: string;
  /**
   * Functions the re-extracted file declares that the index does not hold
   * under that name (carrick#1330). Absent on a `none`, which extracted
   * nothing to compare, and absent when the edit added no function.
   *
   * A name comparison against `index_commit`, and both halves matter: the
   * index holds no body hash, so a renamed function reads as new, and the
   * commit is the one the last scan of that repo ran on.
   */
  new_functions?: NewFunction[];
  /**
   * True on a `none` that did not try: a re-check of this repo already missed
   * its budget against this index, so the re-scan was skipped and the verdicts
   * are the indexed ones until the next `carrick refresh`. Absent otherwise.
   */
  known_miss?: boolean;
  /**
   * True on a `none` from `check --recheck --no-rescan` for an edit the
   * probe did not answer without a re-scan or a walk of every service's
   * imports: the call was asked to do neither, so the rows are the indexed
   * ones. Absent otherwise.
   */
  deferred?: boolean;
  /**
   * True on a `none` whose re-check started and ran past its budget: the rows
   * are the indexed ones because time ran out (carrick#3860). Absent otherwise.
   */
  deadline?: boolean;
  /**
   * True on a `none` from a full re-check that met the local read model being
   * rebuilt: nothing was judged, and the background runner keeps the edit
   * queued (READY-A2 P11). Absent otherwise.
   */
  rebuilding?: boolean;
  /** Which services this re-check read and which it judged at another version. */
  scope?: RecheckScope;
  /**
   * Rows outside the edited file whose state this edit moved: a pair that
   * agreed in the index and now mismatches, and a call the index matched that
   * now reaches no route. Absent when the edit moved nothing.
   */
  moved?: MovedRow[];
  /**
   * Whether the compiler engine was ready for this re-check's re-scan
   * (carrick#3948). Absent when no re-scan ran.
   */
  engine_ready?: boolean;
};

/** One row of `recheck.moved` (`docs/local-mode-output.md`, "`recheck.moved`"). */
export type MovedRow = {
  /** Relative to the workspace root. */
  file: string;
  line?: number;
  role: "route" | "call";
  /** The compiler engine's early answer (carrick#5284): `request` when the row is the route's body read against its callers. Absent is the response side. */
  direction?: "request";
  method: string;
  path: string;
  /** `compatible`, `matched` (a call that had a route) or `not_judged`. */
  before: "compatible" | "matched" | "not_judged";
  after: "type_mismatch" | "method_mismatch" | "no_route";
  /** The other side, as `service file:line`. Empty on `no_route`. */
  counterparts: string[];
  reason: string;
  /** The index held no resolved, compatible pair: never called a break. */
  not_judged_before: boolean;
  /**
   * The index was written by another carrick build: the verdict may have moved
   * because the build changed, not because of the edit. Absent when false.
   */
  other_build?: boolean;
  /** Stated as this edit's problem, by the rule `CheckItem.stated` follows. Absent when false. */
  stated?: boolean;
  /** Early answers only, as `CheckItem.standing`. */
  standing?: boolean;
  /** Early answers only, as `CheckItem.narrowed`. */
  narrowed?: string[];
  /** Early answers only, as `CheckItem.cause`. */
  cause?: HeldCause;
  /** Early answers only, as `CheckItem.run`. */
  run?: string;
  /** Early answers only, as `CheckItem.main_commit`. */
  main_commit?: string | null;
  /** Early answers only, as `CheckItem.named_files`. */
  named_files?: string[];
};

/** The `scope` of a `recheck` block (`docs/local-mode-output.md`, "recheck"). */
export type RecheckScope = {
  /** The edited file's service first, then every service reading a type it declares. */
  reread: string[];
  /** Every other service, with whose copy its verdicts used. */
  not_reread: { service: string; operations: number; reason: string }[];
  /**
   * Services judged at a version that predates the work that also pair with one
   * of this file's rows or whose scan reads this file. A service stale for a
   * reason unrelated to the file is not named.
   */
  stale: string[];
};

/** One function the working tree declares and the index does not. */
export type NewFunction = {
  /** As the source spells it: `name`, or `Class.member`. */
  name: string;
  /** Where it starts, so a reader can open it without searching. */
  line: number;
  /** The last line of its definition (1-based), from the parse that named it: a position below it is in older code (carrick#5745). */
  end_line: number;
  /**
   * Indexed functions this one may already exist as, best first, at most six.
   * Empty or absent when none shares a word with it, or when the best row
   * scores under 0.30 of the new function's word weight.
   */
  similar?: SimilarFunction[];
};

/** An indexed function a new function may already exist as. */
export type SimilarFunction = {
  /** As the index spells it: `name`, or `Class.member`. */
  name: string;
  /**
   * The checkout's folder name for a repo of this workspace, the indexed repo
   * name otherwise.
   */
  repo: string;
  file: string;
  line: number;
  /** 0 when the index holds no end line. */
  end_line: number;
  /** The ranking's score, 0 to 1. For logs, never for a reader's text. */
  score: number;
  /** The index's one-line signature, when it holds one. */
  signature?: string;
  exported: boolean;
  /** How many other files hold an indexed call that names it. */
  called_from: number;
  /** The index's one sentence about what it does, when it holds one. */
  intent?: string;
  /**
   * The absolute root of this repo's checkout when the workspace has it
   * checked out; absent for a repo only the hosted index holds, whose files
   * this machine cannot open.
   */
  checkout?: string;
};

export const SCHEMA = "carrick.check/0";
export const STATUS_SCHEMA = "carrick.status/0";

/** One service in a `carrick status --json` answer. */
export type StatusService = {
  service: string;
  /** Absolute. Services of one repo share a commit and a changed-file count. */
  repo: string;
  index_commit: string;
  indexed_at?: string;
  routes: number;
  calls: number;
  /**
   * Files THIS SERVICE reads that changed: its directory and its `include`
   * roots. What belongs to no service is on the repo's own entry.
   */
  changed_since_index: number;
  /** Up to 50, repo-relative and sorted. */
  stale_files?: string[];
  /** Always exact, whatever the list length. */
  stale_files_total?: number;
  stale_files_truncated?: boolean;
  boundary?: Boundary;
  boundary_note?: string;
  boundary_lines?: string[];
  /**
   * The hosted row the hosted state below is about, or null when there is
   * none (`HostedProvenance` in `src/local_mode/hosted.rs`).
   */
  hosted?: StatusHosted | null;
  /**
   * What the hosted index held for this service at the last index or refresh.
   * `no_index_yet` is a connected repo whose first CI scan has not landed —
   * the one state a session start can do something about (carrick#955).
   */
  hosted_state?:
    | "enriched"
    | "no_index_yet"
    | "not_connected"
    | "remote_unnamed"
    | "not_signed_in"
    | "version_mismatch"
    | "commit_missing"
    | "read_failed";
};

/** Where a service's hosted row came from, as `carrick status` states it. */
export type StatusHosted = {
  /** The full commit the hosted index was built at. */
  commit: string;
  indexed_at?: string;
  /** `ci` or `laptop`; absent on a row stored before the field existed, which is a CI row. */
  source?: string | null;
  /** The GitHub login that uploaded it, when the row records one. */
  uploaded_by?: string | null;
};

/**
 * One repo of the workspace, for what moved in it that belongs to no service:
 * a workflow file, a lockfile, an editor's settings. Stated once here rather
 * than under every service that never reads it (carrick#997 item 4).
 */
export type StatusRepo = {
  repo: string;
  name: string;
  /** The whole repo, services included. */
  changed_since_index: number;
  outside_every_service: number;
  /** Up to 50 of the ones outside every service, repo-relative. */
  stale_files?: string[];
  stale_files_truncated?: boolean;
  /**
   * The repo's services were read in from the hosted index, not scanned on this
   * machine, so their types are the hosted scan's (carrick#2839). Absent when
   * false.
   */
  read_from_hosted?: boolean;
};

/**
 * A scan running on this machine right now, as `carrick status` reports it.
 *
 * The whole point of `carrick index --detach` is that the scan outlives the
 * shell that started it, so something has to be able to say it is still going
 * (carrick#992). `line` is not sent — the CLI renders the sentence and this
 * package prints what it needs from the fields.
 */
export type RunningScan = {
  scan_id: string;
  pid: number;
  started_at: string;
  updated_at?: string;
  /**
   * Whether the scan ran the model. True for `carrick index`, which always
   * infers (carrick#1008); recorded rather than assumed, because the field
   * states what a run DID and a reader should not have to know which command
   * wrote it.
   */
  infer?: boolean;
  workspace?: string;
  /**
   * `finished` is written by the scan itself and cleared by the next build, so
   * the poll the scaffold describes terminates on the word it waits for
   * (carrick#1007 item 4). `dispatched` is neither running nor finished: the
   * prompts went to Carrick Cloud and the index arrives when `carrick resume`
   * collects the answers (carrick#1229).
   */
  status: "running" | "finished" | "failed" | "dispatched";
  phase?: string;
  progress?: {
    service?: string;
    service_index?: number;
    service_total?: number;
    phase?: "files" | "intents";
    done?: number;
    total?: number;
  };
  /** Why a running scan is slow, in the scan's own words (carrick#1122). */
  notice?: string;
  /** A failed scan's reason on the first line, then an excerpt of its log (carrick#1103). */
  error?: string;
  /** RFC 3339, when the scan ended. Absent while it is running. */
  finished_at?: string;
  /** What this scan has paid so far, once an upload has come back with a figure. */
  spend?: RunSpend;
};

/**
 * One scan's Vertex spend, as Carrick Cloud reports it on the write action
 * that closed the run (`carrick.scan-spend/0`).
 *
 * `priced` is false when any model in the month has no price on file, and it
 * covers all three dollar figures at once: with one of them the run's own cost
 * and both remainings are under-counts. A null amount is "not set", never
 * "unlimited". Both rules are the CLI's to apply — this package carries the
 * fields and prints none of them.
 */
export type ScanSpend = {
  schema: string;
  scan_id?: string;
  first_index?: boolean;
  priced?: boolean;
  unpriced_models?: string[];
  /** Null when `priced` is false. */
  usd?: number | null;
  input_tokens?: number;
  output_tokens?: number;
  cached_tokens?: number;
  calls?: number;
  first_index_ceiling_usd?: number | null;
  first_index_remaining_usd?: number | null;
  monthly_allowance_usd?: number | null;
  monthly_remaining_usd?: number | null;
  /** `YYYY-MM`, the month the monthly figure is for. */
  period?: string;
};

/** What one run of `carrick index` paid: one entry per repo it scanned. */
export type RunSpend = {
  /** RFC 3339, when the last figure in it landed. */
  updated_at?: string;
  scans: { repo: string; spend: ScanSpend }[];
};

/** `carrick status --json`: the workspace, with no file in the question. */
export type StatusResult = {
  schema: string;
  error?: string;
  /** The refusal's own sentence, as on `CheckResult` (carrick#1009). */
  message?: string;
  workspace?: string;
  indexed_at?: string;
  scanner_version?: string;
  /** RFC 3339, when this index last read the hosted side. */
  hosted_checked_at?: string;
  /** Absent on an answer written before this field existed. */
  repos?: StatusRepo[];
  /** Scans running (or stopped part-way) on this machine. Usually absent. */
  running_scans?: RunningScan[];
  /**
   * What the last paid scan of this workspace cost. Absent until one has run.
   * Carried on the error body too: a first paid run killed before it wrote an
   * index still spent the money.
   */
  last_scan?: RunSpend;
  /**
   * What Carrick Cloud is analysing for this workspace right now, one line per
   * repo handed over by `carrick index --dispatch` (carrick#1229). Rendered
   * verbatim: the CLI asked the cloud and this package did not, so it repeats
   * the sentence rather than reconstructing one.
   */
  analysing?: string[];
  /**
   * What the last build's type check did (carrick#3204). The CLI's status
   * names it `skipped` when it did not run; it is mapped to this shape on read.
   */
  type_check?: TypeCheckState;
  services: StatusService[];
  /**
   * Each repo whose local copy cannot move to the hosted index (a diverged
   * history, a commit this clone lacks). Absent in the ordinary case. Only
   * whether it is present is read here: its sentence is the CLI's.
   */
  kept_back?: Array<{ repo: string; path?: string; line?: string; reason_short?: string; behind?: number }>;
};

/**
 * Parse CLI stdout into a `CheckResult`, or `null` when it is not one.
 *
 * Only the schema tag is required. A payload whose `items` is missing reads as
 * "no locations", which is what an unindexed file returns, and is not an error.
 */
export function parseCheckResult(stdout: string): CheckResult | null {
  let parsed: unknown;
  try {
    parsed = JSON.parse(stdout);
  } catch {
    return null;
  }
  return checkResultOf(parsed);
}

/**
 * Parse `carrick check --each --json` output: one array, one element per file
 * in the order asked, each read as {@link parseCheckResult} reads one answer.
 * `null` when stdout is not an array at all.
 */
export function parseCheckResults(stdout: string): Array<CheckResult | null> | null {
  let parsed: unknown;
  try {
    parsed = JSON.parse(stdout);
  } catch {
    return null;
  }
  return Array.isArray(parsed) ? parsed.map(checkResultOf) : null;
}

function checkResultOf(parsed: unknown): CheckResult | null {
  if (!isRecord(parsed)) return null;
  if (typeof parsed["schema"] !== "string") return null;
  if (parsed["schema"] !== SCHEMA) return null;
  const items = Array.isArray(parsed["items"]) ? (parsed["items"] as CheckItem[]) : [];
  const result: CheckResult = {
    schema: parsed["schema"],
    items,
  };
  if (typeof parsed["error"] === "string") result.error = parsed["error"];
  if (typeof parsed["message"] === "string") result.message = parsed["message"];
  if (typeof parsed["file"] === "string") result.file = parsed["file"];
  if (typeof parsed["repo"] === "string") result.repo = parsed["repo"];
  if (typeof parsed["service"] === "string") result.service = parsed["service"];
  if (typeof parsed["index_commit"] === "string") result.index_commit = parsed["index_commit"];
  const kept = parsed["copy_kept"];
  if (isRecord(kept) && typeof kept["reason_short"] === "string") {
    result.copy_kept = { reason_short: kept["reason_short"] };
    if (typeof kept["behind"] === "number") result.copy_kept.behind = kept["behind"];
  }
  if (typeof parsed["indexed_at"] === "string") result.indexed_at = parsed["indexed_at"];
  if (typeof parsed["scanner_version"] === "string") {
    result.scanner_version = parsed["scanner_version"];
  }
  if (typeof parsed["deleted"] === "boolean") result.deleted = parsed["deleted"];
  if (typeof parsed["changed_since_index"] === "number") {
    result.changed_since_index = parsed["changed_since_index"];
  }
  if (typeof parsed["stale"] === "boolean") result.stale = parsed["stale"];
  if (isRecord(parsed["boundary"])) result.boundary = parsed["boundary"] as Boundary;
  if (typeof parsed["boundary_note"] === "string") result.boundary_note = parsed["boundary_note"];
  if (Array.isArray(parsed["boundary_lines"])) {
    const lines = (parsed["boundary_lines"] as unknown[]).filter(
      (line): line is string => typeof line === "string",
    );
    if (lines.length) result.boundary_lines = lines;
  }
  if (Array.isArray(parsed["unread"])) {
    const unread = (parsed["unread"] as unknown[]).filter(
      (item): item is UnreadItem =>
        isRecord(item) &&
        typeof item["file"] === "string" &&
        typeof item["line"] === "number" &&
        typeof item["phrase"] === "string",
    );
    if (unread.length) result.unread = unread;
  }
  if (Array.isArray(parsed["uses_lines"])) {
    const lines = (parsed["uses_lines"] as unknown[]).filter(
      (line): line is string => typeof line === "string",
    );
    if (lines.length) result.uses_lines = lines;
  }
  const uses = parsed["uses"];
  if (isRecord(uses) && Array.isArray(uses["functions"]) && Array.isArray(uses["types"])) {
    result.uses = uses as unknown as Uses;
  }
  const recheck = parsed["recheck"];
  if (isRecord(recheck) && typeof recheck["ran"] === "string") {
    result.recheck = recheck as unknown as Recheck;
  }
  const typeCheck = parsed["type_check"];
  if (isRecord(typeCheck) && typeof typeCheck["ran"] === "boolean") {
    result.type_check = typeCheck as unknown as TypeCheckState;
  }
  return result;
}

/**
 * Parse `carrick status --json` output, or `null` when it is not that shape.
 *
 * Its own schema rather than a fileless `check`, so every `carrick.check/0`
 * response stays about one file. A service row missing a required field is
 * dropped rather than rendered half-formed.
 */
export function parseStatusResult(stdout: string): StatusResult | null {
  let parsed: unknown;
  try {
    parsed = JSON.parse(stdout);
  } catch {
    return null;
  }
  if (!isRecord(parsed)) return null;
  if (parsed["schema"] !== STATUS_SCHEMA) return null;
  const result: StatusResult = { schema: STATUS_SCHEMA, services: [] };
  if (typeof parsed["error"] === "string") result.error = parsed["error"];
  if (typeof parsed["message"] === "string") result.message = parsed["message"];
  if (typeof parsed["workspace"] === "string") result.workspace = parsed["workspace"];
  if (typeof parsed["indexed_at"] === "string") result.indexed_at = parsed["indexed_at"];
  if (typeof parsed["scanner_version"] === "string") {
    result.scanner_version = parsed["scanner_version"];
  }
  if (typeof parsed["hosted_checked_at"] === "string") {
    result.hosted_checked_at = parsed["hosted_checked_at"];
  }
  const services = Array.isArray(parsed["services"]) ? parsed["services"] : [];
  for (const entry of services) {
    if (!isRecord(entry)) continue;
    if (typeof entry["service"] !== "string" || typeof entry["repo"] !== "string") continue;
    if (typeof entry["index_commit"] !== "string") continue;
    result.services.push(entry as unknown as StatusService);
  }
  const scans = Array.isArray(parsed["running_scans"]) ? parsed["running_scans"] : [];
  for (const entry of scans) {
    if (!isRecord(entry)) continue;
    if (typeof entry["scan_id"] !== "string" || typeof entry["status"] !== "string") continue;
    (result.running_scans ??= []).push(entry as unknown as RunningScan);
  }
  const analysing = Array.isArray(parsed["analysing"]) ? parsed["analysing"] : [];
  for (const line of analysing) {
    if (typeof line === "string" && line) (result.analysing ??= []).push(line);
  }
  const lastScan = parsed["last_scan"];
  if (isRecord(lastScan) && Array.isArray(lastScan["scans"])) {
    result.last_scan = lastScan as unknown as RunSpend;
  }
  const keptBack = Array.isArray(parsed["kept_back"]) ? parsed["kept_back"] : [];
  for (const entry of keptBack) {
    if (isRecord(entry) && typeof entry["repo"] === "string") (result.kept_back ??= []).push(entry as unknown as NonNullable<StatusResult["kept_back"]>[number]);
  }
  const statusCheck = parsed["type_check"];
  if (isRecord(statusCheck) && typeof statusCheck["pairs"] === "number") {
    const skipped = statusCheck["skipped"];
    result.type_check = {
      ran: typeof skipped !== "string",
      ...(typeof skipped === "string" ? { reason: skipped } : {}),
      pairs: statusCheck["pairs"],
      judged: typeof statusCheck["judged"] === "number" ? statusCheck["judged"] : 0,
    };
  }
  const repos = Array.isArray(parsed["repos"]) ? parsed["repos"] : [];
  for (const entry of repos) {
    if (!isRecord(entry)) continue;
    if (typeof entry["repo"] !== "string" || typeof entry["name"] !== "string") continue;
    if (typeof entry["outside_every_service"] !== "number") continue;
    (result.repos ??= []).push(entry as unknown as StatusRepo);
  }
  return result;
}

/**
 * The operation a row is about, with the dispatch case when one names it:
 * `POST /types/check {action=get}`. One spelling for the hook's renderer, the
 * editor's rows and the match against the engine's lines.
 */
export function operationLabel(item: Pick<CheckItem, "method" | "path" | "dispatch_label">): string {
  return [item.method, item.path].filter(Boolean).join(" ") + (item.dispatch_label ?? "");
}

/** True when the row is the model's reading alone (R1). */
export function isCandidate(item: CheckItem): boolean {
  return item.source === "candidate";
}

/**
 * The items a hook states as problems of the edit: the ones the CLI marked
 * `stated`, by the rule a plain `carrick check --changed` lists on (it fails,
 * or rests on an index another build wrote). A mismatch the index already
 * held, a row only the model states, and every verdict of an answer that
 * judged nothing carry no mark and are not stated. The LSP's diagnostics,
 * which say what the index holds rather than what an edit broke, read their
 * own set (`diagnostics.ts`).
 */
export function problemItems(result: CheckResult): CheckItem[] {
  return (result.items ?? []).filter((item) => item.stated === true);
}

/** The properties a narrowed check left out, as the hook line, the doctor and the editor name them (carrick#4721; awaiting the wording pass). */
export const propertyList = (names: readonly string[]): string => names.join(", ");

/** The rows outside the edited file a hook states as moved by the edit: the ones the CLI marked `stated`. */
export function statedMoved(result: CheckResult): MovedRow[] {
  return (result.recheck?.moved ?? []).filter((row) => row.stated === true);
}

/** One problem of a `carrick.check-changed/0` answer (`Problem` in `src/local_mode/changed.rs`). */
export type ChangedProblem = {
  kind: string;
  file: string;
  line: number | null;
  role: string;
  method: string;
  path: string;
  other: string[];
  reason: string;
  fails: boolean;
  /** Listed by a plain `check --changed` (`Problem::stated`): it fails, or rests on an index another build wrote. Absent when false. */
  stated?: boolean;
};

/**
 * What a background `carrick check --changed --json` answered: the fields
 * the hooks print (`ChangedOutput` in `src/local_mode/changed.rs`), and the
 * process exit code, which the payload does not carry.
 */
export type ChangedResult = {
  schema: string;
  exit: number;
  files: number;
  routes: number;
  calls: number;
  services: number;
  failing: number;
  type_checked: number;
  problems: ChangedProblem[];
  not_checked?: string;
};

const CHANGED_SCHEMA = "carrick.check-changed/0";

/** Parse `carrick check --changed --json` stdout and its exit code, or `null`. */
export function parseChangedResult(stdout: string, exit: number): ChangedResult | null {
  let parsed: unknown;
  try {
    parsed = JSON.parse(stdout);
  } catch {
    return null;
  }
  if (!isRecord(parsed) || parsed["schema"] !== CHANGED_SCHEMA) return null;
  const count = (key: string): number => (typeof parsed[key] === "number" ? (parsed[key] as number) : 0);
  const result: ChangedResult = {
    schema: CHANGED_SCHEMA,
    exit,
    files: count("files"),
    routes: count("routes"),
    calls: count("calls"),
    services: count("services"),
    failing: count("failing"),
    type_checked: count("type_checked"),
    problems: Array.isArray(parsed["problems"]) ? (parsed["problems"] as ChangedProblem[]) : [],
  };
  if (typeof parsed["not_checked"] === "string") result.not_checked = parsed["not_checked"];
  return result;
}

/** Items that name a counterpart in another service, problem or not. */
export function connectedItems(result: CheckResult): CheckItem[] {
  return (result.items ?? []).filter((item) => (item.counterparts ?? []).length > 0);
}
