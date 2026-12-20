// The real `ServiceRuntime` of the held-compiler daemon (part 3, T5b, L2).
//
// start:  write the service's shadow tree through the compiler engine, open a
//         TypeScript 7 language server over it, place every producer response
//         row's checks at the positions the index stored for its sends
//         (`values`), map those positions onto the current text and arm the
//         ones that pass the gate.
// answer: sync files that changed on disk, move each check with the edit, put
//         the edited file's text into the engine, pull diagnostics of every
//         check file and keep only a check's own (R3). After the answer, the
//         twin pass tests that each armed check can still fail, files whose
//         checks lost their place are gated again, and rows the fact file added
//         or changed are gated.
//
// Checks are keyed by the VALUE's file: a send can sit in another file than its
// route's. What an armed check IS is keyed by the row's identity, its group's
// type text and the position's index in the row's `values`.

import fs from "node:fs";
import path from "node:path";
import { computeLineStarts } from "typescript-native/ast/scanner";
import { commitHeld, textAtCommit } from "../facts/diff.ts";
import { contractKey } from "../facts/lines.ts";
import { commitsOf, indexedCommit, localCheckouts } from "../facts/peers.ts";
import { localNames, localRepos } from "../facts/repo-match.ts";
import { factsPath, heldRequestRow, openFacts, type ContractGroup, type ContractRow, type GraphqlTypeTable, type FactStore } from "../facts/store.ts";
import { readTextOrNull, realPath } from "../fs-util.ts";
import { createLogger } from "../log.ts";
import type { HeldLine, HeldRequest, ServiceEngine, ServiceInit, ServiceRuntime, StartOptions, StartResult } from "./daemon.ts";
import { CAUSE_BUDGET_MS, causesOf, probePlan, type Cause, type Plan, type Spot } from "./cause.ts";
import { StalePull, Ts7Lsp, type Diag as LspDiag, type Engine, type Place } from "./engine.ts";
import { anchorsBetween, valueIsExpression } from "./anchor.ts";
import { HeldParser, type SourceFile } from "./parser.ts";
import { heldRootOf, placedPath, shadowDir } from "./paths.ts";
import {
  arm,
  attribute,
  speaks,
  checkWire,
  isTopOrBytes,
  lineAfter,
  mapValue,
  overlay,
  plainOffset,
  probeOverlay,
  regionsBetween,
  type ProbeOverlay,
  type Check,
  type CheckInput,
  type Diag,
  type GraphqlForm,
  type MessageForm,
  type Overlay,
  type RequestForm,
  type Region,
  type Value,
} from "./place.ts";
import { runOf } from "./early.ts";
import { NARROW_HELPERS, narrowedType, onlyType, topKeys } from "./narrow.ts";
import { messageSendRows } from "./message-rows.ts";
import { heldBuildId } from "./build.ts";
import { cloneShadowOffLoop, engineEntry, writeShadow, writeShadowStamp, type CloneRefused, type FitOptions, type ShadowAnswer, type ShadowGraphql } from "./shadow.ts";
import { StepTimer, type Steps } from "./steps.ts";

const log = createLogger("carrick-held-runtime");

/** The longest each git call of the gate may take (a slower one is `index_text_unavailable`). */
const GIT_BUDGET_MS = 2000;
/** carrick#5281: the cause lookups stop this long before the asker's wait ends, so they never make an answer late. */
const CAUSE_MARGIN_MS = 50;
/** carrick#5262: the index names a commit this clone has not fetched. Re-tried at each edit answer (`retryCommit`), never by a fetch. */
const COMMIT_NOT_FETCHED = "index_commit_not_fetched";

export type RuntimeDeps = {
  root: string;
  home?: string;
  env?: NodeJS.ProcessEnv;
  /** The built compiler engine's entry; found from the environment when unset. */
  entry?: string | null;
  /** The rows a check can sit on now: producer responses (HTTP, GraphQL) and socket emitters joined to their listeners. Default: the fact file's. */
  rows?: () => Promise<ContractRow[]>;
  /** A service's GraphQL SDL table now, or null. Default: the fact file's `gqltypes` row. */
  graphqlTypes?: (repo: string, service: string) => Promise<GraphqlTypeTable | null>;
  /** Each repo's index commit, as the fact file's header names it. Default: the fact file's. */
  commits?: () => Promise<Record<string, string> | null>;
  /** Where each repo is checked out here, as the fact file's `repos` table names it (the places of a line are named in their own repo). Default: the fact file's. */
  repoPaths?: () => Promise<Record<string, string>>;
  /** Changes when the rows may have: the fact file's size and mtime by default. */
  stamp?: () => string;
  /** The held compiler over a shadow's `w` directory. */
  makeEngine?: (command: string, cwd: string) => Engine;
};

/** `direction`: a request row's entry says so (carrick#5284); a response row's carries nothing, as it always did. */
type Unarmed = { label: string; protocol: string; file: string; reason: string; group: number; position: number | null; line?: number | null; direction?: "request" };
/** `narrowed`: the properties the check leaves out because they already differed from the caller's type at the gate (carrick#4721). */
type Armed = { label: string; protocol: string; file: string; group: number; position: number; line?: number | null; narrowed?: string[]; direction?: "request" };

/** A GraphQL row's checks stay unarmed: the service's table is absent, or the compiler engine refused it. */
const GRAPHQL_TABLE_UNUSABLE = "graphql_table_unusable";
/** A GraphQL row's checks stay unarmed until the next start: the table or the roots the engine answered for changed (P15). */
const GRAPHQL_TABLE_CHANGED = "graphql_table_changed";

const isGraphql = (row: ContractRow): boolean => row.protocol === "graphql";
/** A socket emitter row: its check wraps the emit's payload and holds the listener's parameter type fixed. */
const isMessage = (row: ContractRow): boolean => row.protocol === "socket" && row.side === "consumer";
/** A socket row's checks stay unarmed: the compiler engine answered without the judge's message rules. */
const MESSAGE_RULES_MISSING = "message_rules_missing";

/** A producer HTTP request row (carrick#5284): its check wraps the schema the route reads its body from and holds the callers' sent type fixed. */
const isRequest = (row: ContractRow): boolean => row.direction === "request";
/** A request row's checks stay unarmed: the compiler engine answered without the request rules. */
const REQUEST_RULES_MISSING = "request_rules_missing";
/** A request group's checks stay unarmed: the scan did not read its callers' literal values (the key PR B's writer adds). */
const UNWIDENED_UNREAD = "unwidened_unread";
/** A request row's stored position is the name of a declaration, not the value the route reads. */
const VALUE_NOT_AN_EXPRESSION = "value_not_an_expression";
/** What a request row's entries and lines add: the placed file and every line say which side they check. */
const requestMark = (row: ContractRow): { direction?: "request" } => (isRequest(row) ? { direction: "request" } : {});
/** The type a group's check states: a request group states its callers' unwidened type when the index has one, else the printed one. */
const statedType = (row: ContractRow, g: number): string => {
  const group = row.groups[g]!;
  return isRequest(row) ? (group.unwidened ?? group.type) : group.type;
};
/** Whether a row is one this service's held compiler may check: a response row, or a request row `heldRequestRow` lets through. */
const isHeld = (row: ContractRow): boolean => row.direction === "response" || (isRequest(row) && heldRequestRow(row));

/** The roots a service's GraphQL rows answer, each once, in a stable order. */
function rootsOf(rows: ContractRow[]): ShadowGraphql["roots"] {
  const roots = new Map<string, ShadowGraphql["roots"][number]>();
  for (const row of rows) if (isGraphql(row) && row.graphql_root) roots.set(`${row.graphql_root.type}.${row.graphql_root.field}`, row.graphql_root);
  return [...roots].sort(([a], [b]) => (a < b ? -1 : a > b ? 1 : 0)).map(([, root]) => ({ type: root.type, field: root.field }));
}

/** What the engine's GraphQL answer was given: a changed one means the answer no longer holds. */
const graphqlInput = (rows: ContractRow[], table: GraphqlTypeTable | null): string => JSON.stringify([table, rootsOf(rows)]);

/** The service's GraphQL checks: the declarations a file with one appends, each scalar-form root's leaf, and why none arms. */
type GraphqlChecks = { wire: string[]; leaves: Map<string, string>; reason: string | null; input: string };

/** A row's identity. Emitter rows of one event in one file differ only by their line, so theirs carries it; the others' stay as they were. */
const identity = (row: ContractRow): string =>
  `${row.repo}\0${row.file}\0${row.label}\0${row.site ?? ""}${row.side === "consumer" ? `\0${row.side}\0${row.line ?? ""}` : ""}${isRequest(row) ? "\0request" : ""}`;
/** A consumer row's call line, for its placed row and its held key; every other row adds nothing (HTTP and GraphQL keep their keys). */
const callLine = (row: ContractRow): { line?: number | null } => (row.side === "consumer" ? { line: row.line } : {});
/** A compiler message without the check's own names (`O<row>_<group>`, `send<row>_<group>`), which a re-placed overlay may renumber. */
const ownNamesOut = (message: string): string => message.replace(/\bO\d+_\d+\b/g, "O").replace(/\bsend\d+_\d+\b/g, "send");
/** The once-per-session key of a held line: `contractKey` plus, for a consumer row, its index line (two emits of one event are two lines). */
const heldKey = (row: ContractRow, g: number): string => `${contractKey(row, g)}${row.side === "consumer" ? `::line::${row.line ?? ""}` : ""}`;
/** A request group is keyed on the type its check states (`statedType`) and the unread flag, so a fact refresh that changes either is a new decision; a response key keeps its bytes. */
const groupKey = (row: ContractRow, group: number): string =>
  `${identity(row)}\0${isRequest(row) ? `${statedType(row, group)}\0${row.groups[group]!.unwidened_unread === true ? "unread" : ""}` : row.groups[group]!.type}`;
/** One group at one position of its row's `values`. */
const checkKey = (row: ContractRow, group: number, at: number): string => `${groupKey(row, group)}\0${at}`;
const posId = (row: ContractRow, at: number): string => `${identity(row)}\0${at}`;

/**
 * Lines and offsets of one text, TypeScript's own line starts (the compiler states positions as line and character). Needs no parse.
 * An offset outside the text, or a position that does not exist in it, gives the text's nearest end.
 */
export function lineMap(text: string): { offset: (line: number, character: number) => number; line: (offset: number) => number; position: (offset: number) => { line: number; character: number } } {
  const starts = computeLineStarts(text);
  const lineOf = (offset: number): number => {
    let low = 0;
    let high = starts.length - 1;
    while (low < high) {
      const mid = (low + high + 1) >> 1;
      if (starts[mid]! <= offset) low = mid;
      else high = mid - 1;
    }
    return low;
  };
  const clamp = (offset: number): number => Math.min(Math.max(offset, 0), text.length);
  return {
    position: (offset) => {
      const at = clamp(offset);
      const line = lineOf(at);
      return { line, character: at - starts[line]! };
    },
    offset: (line, character) => {
      if (line < 0 || line >= starts.length) return text.length;
      const at = starts[line]! + character;
      return (line < starts.length - 1 ? at >= starts[line + 1]! : at > text.length) ? text.length : at;
    },
    line: (offset) => lineOf(clamp(offset)) + 1,
  };
}

/** A compiler's line/character diagnostics as offsets into the exact text that was set. */
function offsetDiags(text: string, diags: LspDiag[] | undefined): Diag[] {
  const at = lineMap(text);
  return (diags ?? [])
    .filter((d) => d.severity === undefined || d.severity === 1)
    .map((d) => ({ start: at.offset(d.range.start.line, d.range.start.character), code: Number(d.code), message: d.message }));
}

/** A `sigs` value `sigOf` never returns: the file's disk text is newer than the engine's copy, so the next sweep applies it. */
const SNAPSHOT_SIG = "snapshot";

/** What `options_differ` leaves for the doctor: both sides' values and the tsconfig the service's came from. */
type OptionsNote = { options: { service: FitOptions; judge: FitOptions }; tsconfig?: string };

function writePlaced(file: string, service: string, armed: Armed[], unarmed: Unarmed[], note: OptionsNote | null = null): void {
  try {
    fs.mkdirSync(path.dirname(file), { recursive: true, mode: 0o700 });
    fs.writeFileSync(file, JSON.stringify({ at: new Date().toISOString(), service, armed, unarmed, ...(note ?? {}) }, null, 2));
  } catch (error) {
    log("could not write the placed record", String(error));
  }
}

/** Rows that state where their replies are sent from; the others are never placed. */
const hasValues = (row: ContractRow): boolean => (row.values?.length ?? 0) > 0;

/** One send position of a row. */
type Pos = { id: string; row: ContractRow; at: number };
/** A placed position: its bounds on the current text, and the groups it checks. */
type Entry = { pos: Pos; value: Value; groups: number[] };

type View = { ov: Overlay; inputs: CheckInput[]; entries: Entry[]; text: string };

/** A scalar-form GraphQL check: the only form with a declared fill, and so the only one the wire mode changes. */
const hasLeaf = (input: CheckInput): boolean => input.form?.kind === "graphql" && input.form.leaf !== null;
/** The reason `placed` gives a set-aside check (carrick#4940). */
const FIELD_RESOLVER_UNREAD = "field_resolver_unread";

/** Whether an unarmed reason may pass when the file is edited again. */
const transient = (reason: string): boolean => reason === "value_edited" || reason.startsWith("clean_check_fails");

/** One service's held compiler: its shadow, its checks and what is armed. */
class HeldService implements ServiceEngine {
  private readonly ownFiles: Set<string>;
  private readonly sigs = new Map<string, string>();
  /** Plain text of every file the engine holds open. */
  private readonly known = new Map<string, string>();
  /** carrick#5745: the text a deleted file last had in the engine, until the file is back: the edit that restores it is moved from this text. */
  private readonly gone = new Map<string, string>();
  /** The service's rows, and their positions by value file. */
  private rows: ContractRow[] = [];
  private readonly byFile = new Map<string, Pos[]>();
  /** Where each position is on `known`'s text. */
  private readonly values = new Map<string, Value>();
  /**
   * A consumer position's lead (HM4 D2): how many lines its payload's first
   * line sits below the call's line, at the index commit. The call's line on
   * the current text is the payload's line less it. Absent when the row states
   * no line or its payload sits in another file: that line cannot be joined.
   */
  private readonly leads = new Map<string, number>();
  private readonly armed = new Set<string>();
  /**
   * carrick#4721: an armed check whose stated type leaves properties out, by check key: the properties that already
   * differed from the caller's type on the gate text. Fixed at the gate (K2): an edit never adds to a list. Cleared with
   * the key's armed state, and when a pass finds the whole row's check silent (`widenPass`).
   */
  private readonly dropped = new Map<string, string[]>();
  /** carrick#4721: the text each unarmed `clean_check_fails` key was last split on, so an unchanged text is not split again. */
  private readonly splitOn = new Map<string, string>();
  /** The files whose text the requests since the last after-answer changed: what `widenPass` looks at. */
  private changedNow = new Set<string>();
  /**
   * carrick#5242 R2: each file's text at the index commit, as `baseline()` read it at the gate, with the commit and the
   * fact stamp it was read under. A check that lost its place (an edit no rule could follow) is placed again from it when
   * the text comes back. Cleared when the fact file changes: its spans are then new and this text pairs with the old ones.
   */
  private readonly indexText = new Map<string, { commit: string; stamp: string; text: string; /** Its parse, kept by the first re-anchor that needs it. */ parsed: { old?: SourceFile } }>();
  /** Set when a check lost or regained its place: the placed record is written after the answer. */
  private placedStale = false;
  private readonly unarmed = new Map<string, Unarmed>();
  /**
   * carrick#4940, per scalar-form GraphQL check: whether the judge's wire line
   * (the form without the declared fill) spoke at its callback the first time
   * the check armed. Kept across regates, so a check re-armed on an edited
   * text is compared with the text it first armed on.
   */
  private readonly wireAtGate = new Map<string, boolean>();
  /**
   * Armed checks the last fill step set aside (D-4): their wire line passed
   * at the gate and fails now while their clean check is silent, so the
   * declared fill alone keeps them silent, on a field resolver Carrick does
   * not read. They stay armed and in the view; `placed` counts them as not
   * checked, `field_resolver_unread`.
   */
  private setAside = new Set<string>();
  /** The checks whose clean form spoke at the edit answer in flight; null for any other request (no clean result to compare). */
  private spokeKeys: Set<string> | null = null;
  private readonly views = new Map<string, View>();
  /**
   * Positions, by file, that lost their place or may now be placed: gated again
   * after the answer. Only these positions are gated; the file's other checks
   * keep their state, so a file that is broken right now loses only the checks
   * it already lost.
   */
  private readonly regate = new Map<string, Set<string>>();
  /** The files of the service's program, as the compiler engine wrote them: the only files a check can sit in. */
  private readonly program: Set<string>;
  private stampSeen: string;
  private needsGate = false;
  /** Set when a request changed a file's text in the engine: the twin pass has something new to test. */
  private textMoved = false;
  /** Where the answer in flight spends its time; the after-answer work has its own (the queue runs them one at a time). */
  private timer = new StepTimer();
  private afterTimer = new StepTimer();
  /**
   * Per line (row, group), what its check spoke at the last edit answer that was
   * filed (T1 P1.1): the message without the check's own names, and the run it
   * belongs to, the answer it first spoke at. A line whose check spoke the same
   * message then is `standing`; a new engine starts empty, as its gate armed only
   * silent checks. An answer's map takes over only when the daemon commits it
   * (`answer`'s `commit`), so a superseded ask leaves the last filed one.
   */
  private spoke = new Map<string, { message: string; run: string }>();
  /** Edit answers computed so far; with the engine's id, names a run (`runOf`). */
  private answers = 0;
  /** This engine's id, one per start: a later engine's answers say nothing of this one's runs. */
  private readonly engineId = `${process.pid}-${Date.now()}`;

  private readonly init: ServiceInit;
  private readonly deps: Required<Pick<RuntimeDeps, "rows" | "stamp" | "commits" | "repoPaths" | "graphqlTypes">> & { root: string; home?: string; env: NodeJS.ProcessEnv };
  private readonly engine: Engine;
  /** Parses a text through this engine's own compiler process (carrick#5745): a new engine is a new parser. */
  private readonly parser: HeldParser;
  private readonly w: string;
  private readonly wire: string[];
  private readonly gql: GraphqlChecks;
  /** The engine's message rules a file with a socket check appends; null when the engine gave none. */
  private readonly message: string[] | null;
  /** The engine's request rules a file with a request check appends after `message`; null when the engine gave none (or no message rules they read). */
  private readonly request: string[] | null;
  private readonly snapshot: Map<string, string | null>;

  constructor(
    init: ServiceInit,
    deps: Required<Pick<RuntimeDeps, "rows" | "stamp" | "commits" | "repoPaths" | "graphqlTypes">> & { root: string; home?: string; env: NodeJS.ProcessEnv },
    engine: Engine,
    w: string,
    ownFiles: string[],
    wire: string[],
    gql: GraphqlChecks,
    message: string[] | null,
    request: string[] | null,
    /** Each value file's text as it was when the start began (N2); the first gate arms on it, not on an edit made during the start. */
    snapshot: Map<string, string | null>,
  ) {
    this.snapshot = snapshot;
    this.init = init;
    this.deps = deps;
    this.engine = engine;
    this.parser = new HeldParser(engine);
    this.w = w;
    this.wire = wire;
    this.gql = gql;
    this.message = message;
    this.request = request;
    this.ownFiles = new Set(ownFiles);
    this.program = new Set(ownFiles);
    for (const rel of this.ownFiles) this.sigs.set(rel, this.sigOf(rel));
    this.stampSeen = deps.stamp();
  }

  private real = (rel: string): string => path.join(this.init.scan_root, rel);
  private shadow = (rel: string): string => path.join(this.w, rel);

  private sigOf(rel: string): string {
    try {
      const st = fs.statSync(this.real(rel));
      return `${st.mtimeMs}:${st.size}`;
    } catch {
      return "gone";
    }
  }

  loadRows(rows: ContractRow[]): void {
    this.byFile.clear();
    this.rows = rows.filter((row) => row.repo === this.init.repo && row.service === this.init.service && isHeld(row));
    const live = new Set<string>();
    const liveKeys = new Set<string>();
    for (const row of this.rows) {
      (row.values ?? []).forEach((v, at) => {
        const pos: Pos = { id: posId(row, at), row, at };
        live.add(pos.id);
        row.groups.forEach((_, g) => liveKeys.add(checkKey(row, g, at)));
        this.byFile.set(v.file, [...(this.byFile.get(v.file) ?? []), pos]);
      });
    }
    for (const id of [...this.values.keys()]) if (!live.has(id)) this.values.delete(id);
    for (const id of [...this.leads.keys()]) if (!live.has(id)) this.leads.delete(id);
    for (const key of [...this.wireAtGate.keys()]) if (!liveKeys.has(key)) this.wireAtGate.delete(key);
    for (const key of [...this.setAside]) if (!liveKeys.has(key)) this.setAside.delete(key);
    for (const key of [...this.dropped.keys()]) if (!liveKeys.has(key)) this.dropped.delete(key);
    for (const key of [...this.splitOn.keys()]) if (!liveKeys.has(key)) this.splitOn.delete(key);
  }

  /** The text of `rel` at the index commit and the regions `text` (the text being gated) changed it by; or why neither is known. */
  private baseline(rel: string, text: string): { old: string; regions: Region[] } | "index_text_unavailable" | typeof COMMIT_NOT_FETCHED {
    const commit = indexedCommit(this.commits, this.init.repo);
    if (commit === null) return "index_text_unavailable";
    const real = this.real(rel);
    const old = textAtCommit(real, commit, this.deps.env, GIT_BUDGET_MS);
    if (old === null) return commitHeld(path.dirname(real), commit, this.deps.env, GIT_BUDGET_MS) === "absent" ? COMMIT_NOT_FETCHED : "index_text_unavailable";
    const held = this.indexText.get(rel);
    const same = held !== undefined && held.commit === commit && held.stamp === this.stampSeen && held.text === old;
    this.indexText.set(rel, same ? held : { commit, stamp: this.stampSeen, text: old, parsed: {} });
    if (old === text) return { old, regions: [] };
    return { old, regions: regionsBetween(old, text) };
  }

  private commits: Record<string, string> | null = null;
  private repoPaths: Record<string, string> = {};

  /** D6: place every position of every file on the current text and arm what passes. `onlyNew`: leave decided checks alone. */
  async gate(onlyNew: boolean): Promise<void> {
    this.commits = await this.deps.commits();
    this.repoPaths = await this.deps.repoPaths();
    for (const rel of this.byFile.keys()) await this.gateFile(rel, onlyNew);
    for (const rel of this.byFile.keys()) this.setView(rel);
    for (const rel of [...this.views.keys()]) if (!this.byFile.has(rel)) this.views.delete(rel);
    this.writePlaced();
  }

  /** Gate again after the answer: these positions of `rel`. */
  private queue(rel: string, ids: Iterable<string>): void {
    const held = this.regate.get(rel) ?? new Set<string>();
    for (const id of ids) held.add(id);
    // No positions: nothing to gate, and an empty entry would run the gate's git reads for nothing at every edit (carrick#5262).
    if (held.size > 0) this.regate.set(rel, held);
  }

  /**
   * Place and arm the positions of `rel` (only `ids`, when given). The gate
   * reads the disk, so it never runs on text newer than the engine's own copy
   * (`known`): that edit is not applied yet, and gating it would arm or unarm
   * checks on a file the answer has not seen. Those positions wait for the
   * next answer.
   */
  private async gateFile(rel: string, onlyNew: boolean, ids: Set<string> | null = null): Promise<void> {
    const positions = (this.byFile.get(rel) ?? []).filter((p) => ids === null || ids.has(p.id));
    const keysOf = (p: Pos): string[] => p.row.groups.map((_, g) => checkKey(p.row, g, p.at));
    const decided = (key: string): boolean => this.armed.has(key) || this.unarmed.has(key);
    if (onlyNew && positions.every((p) => keysOf(p).every(decided))) return;
    // carrick#5242 K2/R4: a check armed on the gate text is judged once. A regate of a position leaves its armed keys as they are
    // and only places their value; the keys that are not armed are judged on this text (K4).
    const keep = new Set<string>();
    if (ids !== null) for (const p of positions) for (const key of keysOf(p)) if (this.armed.has(key)) keep.add(key);
    const no = (p: Pos, g: number, reason: string): void => {
      const key = checkKey(p.row, g, p.at);
      if (keep.has(key)) return;
      if (onlyNew && decided(key)) return;
      this.armed.delete(key);
      this.dropped.delete(key);
      this.unarmed.set(key, { label: p.row.label, protocol: p.row.protocol, file: rel, reason, group: g, position: p.at, ...callLine(p.row), ...requestMark(p.row) });
    };
    const noneFor = (reason: string): void => {
      for (const p of positions) p.row.groups.forEach((_, g) => no(p, g, reason));
    };
    // A check can only sit in a file of the program the compiler engine loaded.
    if (!this.program.has(rel)) return noneFor("value_outside_service");
    const disk = readTextOrNull(this.real(rel));
    // N2: the first gate of a file judges the text the start began with. The next ask applies the disk text as an edit.
    const taken = this.known.has(rel) ? undefined : this.snapshot.get(rel);
    this.snapshot.delete(rel);
    const text = taken != null && taken !== disk ? taken : disk;
    if (text !== disk) this.sigs.set(rel, SNAPSHOT_SIG);
    const held = this.known.get(rel);
    if (text !== null && held !== undefined && held !== text) return this.queue(rel, positions.map((p) => p.id));
    if (!onlyNew) {
      for (const p of positions) for (const key of keysOf(p)) {
        if (keep.has(key)) continue;
        this.armed.delete(key);
        this.dropped.delete(key);
        this.unarmed.delete(key);
      }
    }
    if (text === null) return noneFor("file_unreadable");
    const base = this.baseline(rel, text);
    if (typeof base === "string") return noneFor(base);
    const entries: Entry[] = [];
    const anchor = anchorsBetween(this.parser, rel, base.old, text);
    const isExpression = valueIsExpression(this.parser, rel, text);
    const oldLines = positions.some((p) => p.row.side === "consumer") ? lineMap(base.old) : null;
    for (const p of positions) {
      if (oldLines !== null && p.row.side === "consumer") {
        const lead = p.row.line === null || this.real(rel) !== path.join(this.init.repo_path, p.row.file) ? -1 : oldLines.line(p.row.values![p.at]!.span[0]) - p.row.line;
        if (lead >= 0) this.leads.set(p.id, lead);
        else this.leads.delete(p.id);
      }
      if (isGraphql(p.row) && this.gql.reason !== null) {
        p.row.groups.forEach((_, g) => no(p, g, this.gql.reason!));
        continue;
      }
      if (isMessage(p.row) && this.message === null) {
        p.row.groups.forEach((_, g) => no(p, g, MESSAGE_RULES_MISSING));
        continue;
      }
      if (isRequest(p.row) && (this.request === null || this.message === null)) {
        p.row.groups.forEach((_, g) => no(p, g, REQUEST_RULES_MISSING));
        continue;
      }
      const span = p.row.values![p.at]!.span;
      // A value an edit crossed is placed again by its holder (held/anchor.ts), never by a guess; when the holder refuses, it waits for a text that places it again.
      const stored = { file: rel, start: span[0], end: span[1] };
      let placed = mapValue(stored, base.regions);
      if (placed === "crossed") {
        const again = await anchor(stored, base.regions);
        if (typeof again === "string") {
          log(`value_edited ${this.init.service} ${rel} ${again}`);
          p.row.groups.forEach((_, g) => no(p, g, "value_edited"));
          continue;
        }
        placed = again;
      }
      // A request row's stored position must be an expression (M5): the name of a declaration wrapped in a check turns it into a call.
      // Decided before the overlay, on the text the value was placed on.
      if (isRequest(p.row)) {
        const expression = await isExpression(placed);
        if (expression === null) {
          // The compiler that parses is gone: not read as an expression and not read as a name; the next text decides again.
          log(`value_edited ${this.init.service} ${rel} compiler_gone`);
          p.row.groups.forEach((_, g) => no(p, g, "value_edited"));
          continue;
        }
        if (!expression) {
          p.row.groups.forEach((_, g) => no(p, g, VALUE_NOT_AN_EXPRESSION));
          continue;
        }
      }
      this.values.set(p.id, placed);
      // A request group whose callers' literal values the scan did not read stays unarmed (M4).
      const unread = p.row.groups.map((_, g) => g).filter((g) => isRequest(p.row) && p.row.groups[g]!.unwidened_unread === true);
      unread.forEach((g) => no(p, g, UNWIDENED_UNREAD));
      // A GraphQL check never arms on a stated top type or bytes (L-G1a): the engine's form composes none of the judge's gates for them.
      // A socket check neither: a listener typed any, unknown, never or bytes states no contract the held form reads. Nor a request check.
      const typed = p.row.groups
        .map((_, g) => g)
        .filter((g) => !unread.includes(g) && !((isGraphql(p.row) || isMessage(p.row) || isRequest(p.row)) && isTopOrBytes(statedType(p.row, g))));
      p.row.groups.forEach((_, g) => { if (!typed.includes(g) && !unread.includes(g)) no(p, g, "top_type"); });
      // A caller type declared in a file this program also compiles moves with the value on an edit to it, while the check holds its text (T3, #4658).
      const groups = typed.filter((g) => !this.sharedHome(p.row, g));
      typed.forEach((g) => { if (!groups.includes(g)) no(p, g, "shared_home"); });
      for (let i = groups.length - 1; i >= 0; i -= 1) if (keep.has(checkKey(p.row, groups[i]!, p.at))) groups.splice(i, 1);
      if (groups.length > 0) entries.push({ pos: p, value: placed, groups });
    }
    const shadow = this.shadow(rel);
    const inputs = this.inputsOf(entries);
    const clean = this.overlayOf(rel, text, inputs, "clean");
    for (const u of clean.unplaced) {
      const e = entries[u.n]!;
      e.groups.forEach((g) => no(e.pos, g, u.reason));
    }
    if (clean.checks.length > 0) {
      try {
        this.engine.set(shadow, clean.text);
        const cleanDiags = offsetDiags(clean.text, (await this.engine.pull([shadow])).get(shadow));
        const twin = this.overlayOf(rel, text, inputs, "twin");
        this.engine.set(shadow, twin.text);
        const twinDiags = offsetDiags(twin.text, (await this.engine.pull([shadow])).get(shadow));
        const verdict = arm(clean, cleanDiags, twinDiags);
        const arming = verdict.armed
          .map((k) => {
            const c = clean.checks.find((x) => x.k === k)!;
            const e = entries[c.n]!;
            return { k, input: inputs[c.n]!, key: checkKey(e.pos.row, e.groups[c.group]!, e.pos.at) };
          })
          .filter((a) => !(onlyNew && decided(a.key)));
        // carrick#4940: a scalar-form GraphQL check arming for the first time records whether the judge's wire line speaks on this text.
        const fresh = arming.filter((a) => hasLeaf(a.input) && !this.wireAtGate.has(a.key));
        if (fresh.length > 0) {
          const wire = this.overlayOf(rel, text, inputs, "wire");
          this.engine.set(shadow, wire.text);
          const spoke = attribute(wire, offsetDiags(wire.text, (await this.engine.pull([shadow])).get(shadow))).lines;
          for (const a of fresh) this.wireAtGate.set(a.key, spoke.has(a.k));
        }
        for (const { key } of arming) {
          this.armed.add(key);
          this.unarmed.delete(key);
        }
        // carrick#4721: a check that fails clean is split per top-level property; the ones that pass are checked, narrowed.
        const open: Array<{ u: (typeof verdict.unarmed)[number]; key: string }> = [];
        for (const u of verdict.unarmed) {
          const e = entries[u.n]!;
          const key = checkKey(e.pos.row, e.groups[u.group]!, e.pos.at);
          if (!keep.has(key) && !(onlyNew && decided(key)) && u.reason.startsWith("clean_check_fails")) open.push({ u, key });
          no(e.pos, e.groups[u.group]!, u.reason);
        }
        await this.narrowRows(rel, text, entries, inputs, open);
      } catch (error) {
        // No report for the text sent: these positions arm nothing and keep no reason; they are gated again after the next answer.
        if (!(error instanceof StalePull)) throw error;
        log("gate pull stale", rel, String(error));
        this.queue(rel, positions.map((p) => p.id));
      } finally {
        this.engine.set(shadow, text);
      }
    }
    this.known.set(rel, text);
  }

  /**
   * carrick#4721 (L1, L2, L4). The rows that failed clean on the gate text, each split into one check per top-level
   * property of its stated type (one overlay, one pull); the properties whose check speaks are its dropped list. A row
   * with some, not all, failing properties is armed as ONE check whose stated type leaves them out, through the same
   * clean-passes, twin-fails rule (`arm`). A row where none fails (it fails only by the weak-type rule) or all fail
   * stays unarmed with its reason, as does a row whose narrowed check does not arm. A GraphQL row is never split (a gap). The caller's try/finally restores
   * the file's text and handles a stale pull.
   */
  private async narrowRows(
    rel: string,
    text: string,
    entries: Entry[],
    inputs: CheckInput[],
    open: Array<{ u: { k: string; n: number; group: number }; key: string }>,
  ): Promise<void> {
    const shadow = this.shadow(rel);
    const parsed: Array<{ u: (typeof open)[number]["u"]; key: string; input: CheckInput; type: string; keys: string[] | null; value: Value }> = [];
    // One at a time, in order: the same questions to the one compiler process, as the synchronous parse asked them.
    for (const { u, key } of open) {
      const input = inputs[u.n]!;
      const type = input.groups[u.group]!.type;
      parsed.push({ u, key, input, type, keys: await topKeys(this.parser, type), value: entries[u.n]!.value });
    }
    const rows = parsed
      // A GraphQL row (either form) keeps today's reason: the narrowed type accepts any property name, so the engine's unwrapping of a one-key envelope never happens (a gap, not measured further).
      // A request row is never split either (M8): reversed narrowing is unmeasured.
      .filter((r) => r.keys !== null && r.input.form?.kind !== "graphql" && r.input.form?.kind !== "request" && this.splitOn.get(r.key) !== text);
    if (rows.length === 0) return;
    const asInputs = (groupsOf: (r: (typeof rows)[number]) => string[]): CheckInput[] =>
      rows.map((r, n) => ({ n, value: r.value, groups: groupsOf(r).map((type) => ({ type, byPosition: true as const })), ...(r.input.form ? { form: r.input.form } : {}) }));
    const split = this.overlayOf(rel, text, asInputs((r) => r.keys!.map((k) => onlyType(r.type, k))), "clean");
    this.engine.set(shadow, split.text);
    const spoke = attribute(split, offsetDiags(split.text, (await this.engine.pull([shadow])).get(shadow))).lines;
    // Marked once the split was answered: a stale pull leaves it unset, so the queued gate of the same text splits again.
    for (const r of rows) this.splitOn.set(r.key, text);
    const failing = rows.map((r, n) => r.keys!.filter((_, g) => spoke.has(`${n}_${g}`)));
    const picked = rows.map((r, i) => ({ r, drop: failing[i]! })).filter(({ r, drop }) => drop.length > 0 && drop.length < r.keys!.length);
    if (picked.length === 0) return;
    const narrowedInputs: CheckInput[] = picked.map(({ r, drop }, n) => ({ n, value: r.value, groups: [{ type: narrowedType(r.type, drop), byPosition: true as const }], ...(r.input.form ? { form: r.input.form } : {}) }));
    const clean = this.overlayOf(rel, text, narrowedInputs, "clean");
    this.engine.set(shadow, clean.text);
    const cleanDiags = offsetDiags(clean.text, (await this.engine.pull([shadow])).get(shadow));
    const twin = this.overlayOf(rel, text, narrowedInputs, "twin");
    this.engine.set(shadow, twin.text);
    const twinDiags = offsetDiags(twin.text, (await this.engine.pull([shadow])).get(shadow));
    for (const k of arm(clean, cleanDiags, twinDiags).armed) {
      const { r, drop } = picked[clean.checks.find((c) => c.k === k)!.n]!;
      this.armed.add(r.key);
      this.unarmed.delete(r.key);
      this.splitOn.delete(r.key);
      this.dropped.set(r.key, drop);
    }
  }

  /**
   * The group's home is a file of this engine's program that is not one of the group's own place files: a declaration both ends compile.
   * `home.file` and a place's file are relative to the place's repo; a home in another repo is never in this program.
   */
  private sharedHome(row: ContractRow, g: number): boolean {
    const group = row.groups[g]!;
    if (!group.home) return false;
    const here = group.places.filter((pl) => pl.repo === this.init.repo);
    if (here.length === 0 || here.some((pl) => pl.file === group.home!.file)) return false;
    return this.program.has(path.relative(this.init.scan_root, path.join(this.init.repo_path, group.home.file)));
  }

  /** The checks' inputs: one per entry, numbered by its place in `entries`. */
  private inputsOf(entries: Entry[], full = false): CheckInput[] {
    return entries.map((e, n) => {
      const form = this.formOf(e.pos.row);
      const groups = e.groups.map((g) => {
        const type = statedType(e.pos.row, g);
        const dropped = this.dropped.get(checkKey(e.pos.row, g, e.pos.at));
        if (dropped === undefined) return { type };
        // carrick#4721: a group with a dropped list states the type without them, found at its callback; `full` states the whole type there.
        return { type: full ? type : narrowedType(type, dropped), byPosition: true as const };
      });
      return { n, value: e.value, groups, ...(form ? { form } : {}) };
    });
  }

  /** A GraphQL row's form: the scalar form where the engine gave its root a leaf, else the JSON form (P5). A socket emitter's: the message form. */
  private formOf(row: ContractRow): GraphqlForm | MessageForm | RequestForm | undefined {
    if (isMessage(row)) return { kind: "message" };
    if (isRequest(row)) return { kind: "request" };
    if (!isGraphql(row)) return undefined;
    const root = row.graphql_root;
    return { kind: "graphql", leaf: (root && this.gql.leaves.get(`${root.type}.${root.field}`)) ?? null };
  }

  /**
   * `overlay` with the wire its checks read, per kind: a file with a GraphQL
   * check also appends the engine's GraphQL rules, a file with a socket check
   * the engine's message rules, a file with both appends both; a file with
   * neither keeps its text.
   */
  private overlayOf(rel: string, text: string, inputs: CheckInput[], mode: "clean" | "twin" | "wire"): Overlay {
    const base = inputs.some((i) => i.form?.kind === "graphql") ? this.gql.wire : this.wire;
    // A request check reads the message rules' silent gates (`__carrick_MsgSilent`), so its file appends them once, then the request rules.
    const request = inputs.some((i) => i.form?.kind === "request");
    const withMessage = request || inputs.some((i) => i.form?.kind === "message") ? [...base, ...(this.message ?? [])] : base;
    const withRequest = request ? [...withMessage, ...(this.request ?? [])] : withMessage;
    // The narrowing helpers only where a check uses them, so every other file's overlay keeps its bytes.
    const wire = inputs.some((i) => i.groups.some((g) => g.byPosition)) ? [...withRequest, ...NARROW_HELPERS] : withRequest;
    return overlay(this.shadow(rel), text, inputs, wire, mode);
  }

  /** The armed groups of each position of `rel`, placed where they are now. */
  private armedEntries(rel: string): Entry[] {
    const out: Entry[] = [];
    for (const pos of this.byFile.get(rel) ?? []) {
      const value = this.values.get(pos.id);
      const groups = pos.row.groups.map((_, g) => g).filter((g) => this.armed.has(checkKey(pos.row, g, pos.at)));
      if (value !== undefined && groups.length > 0) out.push({ pos, value, groups });
    }
    return out;
  }

  /** Put `rel`'s text into the engine, with its armed checks wrapped when it has any. */
  private setView(rel: string): void {
    const text = this.known.get(rel);
    if (text === undefined) return;
    const entries = this.armedEntries(rel);
    if (entries.length === 0) {
      this.views.delete(rel);
      this.engine.set(this.shadow(rel), text);
      return;
    }
    const inputs = this.inputsOf(entries);
    const ov = this.overlayOf(rel, text, inputs, "clean");
    this.engine.set(this.shadow(rel), ov.text);
    this.views.set(rel, { ov, inputs, entries, text });
  }

  private writePlaced(): void {
    this.placedStale = false;
    const armed: Armed[] = [];
    const unarmed: Unarmed[] = [];
    for (const row of this.rows) {
      if (!hasValues(row)) {
        row.groups.forEach((_, g) => unarmed.push({ label: row.label, protocol: row.protocol, file: row.file, reason: "no_values", group: g, position: null, ...callLine(row), ...requestMark(row) }));
        continue;
      }
      row.values!.forEach((v, at) => {
        row.groups.forEach((_, g) => {
          const key = checkKey(row, g, at);
          if (this.armed.has(key) && this.setAside.has(key)) unarmed.push({ label: row.label, protocol: row.protocol, file: v.file, reason: FIELD_RESOLVER_UNREAD, group: g, position: at, ...callLine(row), ...requestMark(row) });
          else if (this.armed.has(key) && !this.values.has(posId(row, at))) unarmed.push({ label: row.label, protocol: row.protocol, file: v.file, reason: "value_edited", group: g, position: at, ...callLine(row), ...requestMark(row) });
          else if (this.armed.has(key)) armed.push({ label: row.label, protocol: row.protocol, file: v.file, group: g, position: at, ...callLine(row), ...requestMark(row), ...(this.dropped.has(key) ? { narrowed: [...this.dropped.get(key)!] } : {}) });
          else if (this.unarmed.has(key)) unarmed.push(this.unarmed.get(key)!);
        });
      });
    }
    writePlaced(placedPath(heldRootOf(this.init, this.deps.root), this.init.service, this.deps.home), this.init.service, armed, unarmed);
  }

  /**
   * carrick#5262: while any key holds `index_commit_not_fetched`, an edit answer checks once, locally, whether the commit the index
   * names is in the clone now (the fact file is read again first, so a new stamp's commit is the one looked for). When it is, the
   * positions holding the reason are queued for the regate after the answer. No fetch, no timer, never on a read answer.
   */
  private async retryCommit(): Promise<void> {
    const held = new Map<string, string[]>();
    for (const [rel, positions] of this.byFile) {
      const ids = positions.filter((p) => p.row.groups.some((_, g) => this.unarmed.get(checkKey(p.row, g, p.at))?.reason === COMMIT_NOT_FETCHED)).map((p) => p.id);
      if (ids.length > 0) held.set(rel, ids);
    }
    if (held.size === 0) return;
    this.commits = await this.deps.commits();
    const commit = indexedCommit(this.commits, this.init.repo);
    if (commit === null) return;
    const rel = held.keys().next().value!;
    if (commitHeld(path.dirname(this.real(rel)), commit, this.deps.env, GIT_BUDGET_MS) !== "present") return;
    for (const [file, ids] of held) this.queue(file, ids);
  }

  /** The positions of `rel` that are unarmed for a reason an edit can change. */
  private transientIds(rel: string): string[] {
    return (this.byFile.get(rel) ?? [])
      .filter((p) => p.row.groups.some((_, g) => transient(this.unarmed.get(checkKey(p.row, g, p.at))?.reason ?? "")))
      .map((p) => p.id);
  }

  /**
   * Move every position of `rel` with the edit from `old` to `text`, by the
   * region of each run of changed lines: however many edits the two texts are
   * apart, a value no edit crossed moves by arithmetic. One an edit crossed is
   * dropped, never placed by a guess (its check would speak on whatever node it
   * landed on), and the file is gated again.
   */
  private async remap(rel: string, old: string, text: string): Promise<void> {
    const regions = regionsBetween(old, text);
    const anchor = anchorsBetween(this.parser, rel, old, text);
    for (const pos of this.byFile.get(rel) ?? []) {
      const value = this.values.get(pos.id);
      if (value === undefined) continue;
      const moved = mapValue(value, regions);
      if (moved !== "crossed") {
        this.values.set(pos.id, moved);
        continue;
      }
      // carrick#5242 K1/R1: the holder places a crossed value again. A check armed on the gate text is never judged again (K2): when the
      // holder refuses, it is lost until a text places it again (`replace`); a position with no armed check keeps its regate (K4).
      const again = await anchor(value, regions);
      if (typeof again !== "string") {
        this.values.set(pos.id, again);
        continue;
      }
      log(`value_lost ${this.init.service} ${rel} ${again}`);
      this.values.delete(pos.id);
      if (pos.row.groups.some((_, g) => this.armed.has(checkKey(pos.row, g, pos.at)))) this.placedStale = true;
      else this.queue(rel, [pos.id]);
    }
  }

  /**
   * carrick#5292: the row's line in its file as it reads now, moved from the index's line by the regions between the index
   * commit's text (the cache the gate filled) and the disk. Null (the index's line stands) when the row has no line, the
   * cache is gone or stale, or the file cannot be read: no git call, never a search.
   */
  private rowLineNow(row: { file: string; line: number | null }): number | null {
    if (row.line === null) return null;
    const cached = this.indexText.get(row.file);
    if (cached === undefined || cached.stamp !== this.stampSeen || cached.commit !== indexedCommit(this.commits, this.init.repo)) return null;
    const text = readTextOrNull(this.real(row.file));
    return text === null ? null : lineAfter(cached.text, text, row.line);
  }

  /** The positions of `rel` with an armed check and no place: what `replace` looks for. */
  private lostIn(rel: string): Pos[] {
    return (this.byFile.get(rel) ?? []).filter((pos) => !this.values.has(pos.id) && pos.row.groups.some((_, g) => this.armed.has(checkKey(pos.row, g, pos.at))));
  }

  /**
   * carrick#5242 R2: place again the armed checks of `rel` that lost their place, from the index commit's text the gate read
   * (no git call here): the stored span moves by the regions between that text and `text`, or by its holder when one crossed it.
   * Nothing is placed when the cache is gone (the fact file changed, so the spans are new); the next gate places it.
   */
  private async replace(rel: string, text: string): Promise<void> {
    const cached = this.indexText.get(rel);
    if (cached === undefined || cached.stamp !== this.stampSeen || cached.commit !== indexedCommit(this.commits, this.init.repo)) return;
    let regions: Region[] | null = null;
    let anchor: ReturnType<typeof anchorsBetween> | null = null;
    for (const pos of this.lostIn(rel)) {
      const span = pos.row.values![pos.at]!.span;
      const stored = { file: rel, start: span[0], end: span[1] };
      regions ??= regionsBetween(cached.text, text);
      const mapped = mapValue(stored, regions);
      const placed = mapped === "crossed" ? await (anchor ??= anchorsBetween(this.parser, rel, cached.text, text, cached.parsed))(stored, regions) : mapped;
      if (typeof placed === "string") continue;
      this.values.set(pos.id, placed);
      this.placedStale = true;
    }
  }

  /**
   * carrick#5242 R2: a check of `rel` is lost and the index text is not held (the fact file changed, so the cache was cleared): read it
   * again from the index commit, for the next answer's `replace`. Never placed at this answer: the new spans were not judged against it yet.
   */
  private refill(rel: string): void {
    if (this.lostIn(rel).length === 0) return;
    const commit = indexedCommit(this.commits, this.init.repo);
    const cached = this.indexText.get(rel);
    if (commit === null || (cached !== undefined && cached.stamp === this.stampSeen && cached.commit === commit)) return;
    const text = textAtCommit(this.real(rel), commit, this.deps.env, GIT_BUDGET_MS);
    if (text !== null) this.indexText.set(rel, { commit, stamp: this.stampSeen, text, parsed: {} });
  }

  /** Make the shadow and the engine agree with the disk for `rel`. */
  private async apply(rel: string): Promise<void> {
    const real = this.real(rel);
    const text = readTextOrNull(real);
    if (text === null) {
      this.ownFiles.delete(rel);
      this.sigs.delete(rel);
      fs.rmSync(this.shadow(rel), { force: true });
      // carrick#5745: the engine closes the document and is told of the deletion, and the file is no longer known: restoring the same text is an edit again, not "nothing moved".
      const last = this.known.get(rel);
      if (last !== undefined) this.gone.set(rel, last);
      this.known.delete(rel);
      // Its view is dropped too: the twin and widen passes put every view's text back into the engine, which would open the closed document again.
      this.views.delete(rel);
      this.engine.closeDocument?.(this.shadow(rel));
      this.textMoved = true;
      return;
    }
    this.ownFiles.add(rel);
    this.sigs.set(rel, this.sigOf(rel));
    const known = this.known.get(rel);
    if (known === text) return;
    const old = known ?? this.gone.get(rel);
    this.gone.delete(rel);
    // A file the engine has not been told about yet, still as the shadow copied it, moves no text.
    const unmoved = old === undefined && readTextOrNull(this.shadow(rel)) === text;
    fs.mkdirSync(path.dirname(this.shadow(rel)), { recursive: true });
    fs.writeFileSync(this.shadow(rel), text);
    this.known.set(rel, text);
    if (!unmoved) this.textMoved = true;
    if (old !== undefined) this.changedNow.add(rel);
    if (this.byFile.has(rel)) {
      if (old !== undefined) {
        await this.timer.run("remap", () => this.remap(rel, old, text));
        await this.replace(rel, text);
        this.refill(rel);
      }
      this.queue(rel, this.transientIds(rel));
      await this.timer.run("view", () => this.setView(rel));
    } else this.engine.set(this.shadow(rel), text);
  }

  /**
   * D9: take what moved on disk behind the daemon, then the files this request
   * names. A moved file is opened in the engine, not left to the language
   * server's own disk watch: that watch lagged a fraction of a second behind in
   * measurement, which would answer with the file as it was.
   */
  private async sync(requested: string[]): Promise<void> {
    const moved = await this.timer.run("sweep", () => [...this.ownFiles].filter((rel) => !requested.includes(rel) && this.sigOf(rel) !== this.sigs.get(rel)));
    for (const rel of moved) await this.apply(rel);
    for (const rel of requested) await this.apply(rel);
  }

  private async refreshRows(): Promise<void> {
    const stamp = this.deps.stamp();
    if (stamp === this.stampSeen) return;
    this.stampSeen = stamp;
    this.indexText.clear();
    this.loadRows(await this.deps.rows());
    this.needsGate = true;
    if (this.gql.reason === null && this.rows.some(isGraphql)) {
      const now = graphqlInput(this.rows, await this.deps.graphqlTypes(this.init.repo, this.init.service));
      if (now !== this.gql.input) this.unarmGraphql(GRAPHQL_TABLE_CHANGED);
    }
  }

  /** P15: the engine's GraphQL answer no longer holds; every GraphQL check is unarmed until the next start. */
  private unarmGraphql(reason: string): void {
    this.gql.reason = reason;
    const files = new Set<string>();
    for (const row of this.rows.filter(isGraphql)) {
      (row.values ?? []).forEach((v, at) => {
        files.add(v.file);
        row.groups.forEach((_, g) => {
          const key = checkKey(row, g, at);
          this.armed.delete(key);
          this.dropped.delete(key);
          this.unarmed.set(key, { label: row.label, protocol: row.protocol, file: v.file, reason, group: g, position: at, ...callLine(row) });
        });
      });
    }
    for (const rel of files) this.setView(rel);
  }

  async answer(files: string[], request: HeldRequest): Promise<{ lines: HeldLine[]; steps: Steps; after: () => Promise<Steps>; commit?: () => void; engine?: string }> {
    // When the cause lookups must be over: before the asker stops waiting (an ask that states no wait keeps the whole budget).
    const causeBy = request.wait_ms === undefined ? null : Date.now() + request.wait_ms - CAUSE_MARGIN_MS;
    this.timer = new StepTimer();
    this.spokeKeys = null;
    await this.timer.run("refresh", () => this.refreshRows());
    const requested = files
      .map((file) => path.relative(this.init.scan_root, file))
      .filter((rel) => rel !== "" && !rel.startsWith("..") && !path.isAbsolute(rel));
    await this.sync(requested);
    if (request.kind !== "edit") return { lines: [], steps: this.timer.steps(), after: () => this.afterAnswer() };
    await this.retryCommit();
    const { lines, spoke } = await this.lines(causeBy);
    return { lines, steps: this.timer.steps(), after: () => this.afterAnswer(), commit: () => (this.spoke = spoke), engine: this.engineId };
  }

  /** Every view's lines, each marked against what the last filed answer spoke, and what this answer spoke (to commit when filed). */
  private async lines(causeBy: number | null): Promise<{ lines: HeldLine[]; spoke: Map<string, { message: string; run: string }> }> {
    const rels = [...this.views.keys()];
    const spokeKeys = new Set<string>();
    if (rels.length === 0) {
      this.spokeKeys = spokeKeys;
      return { lines: [], spoke: new Map() };
    }
    const pulled = await this.timer.run("pull", () => this.engine.pull(rels.map((rel) => this.shadow(rel))));
    this.spokeKeys = spokeKeys;
    const out: HeldLine[] = [];
    const said = new Set<string>();
    const run = runOf(this.engineId, ++this.answers);
    const spoke = new Map<string, { message: string; run: string }>();
    // The lookups' budget starts at the first lookup, so a slow pull before it does not spend it.
    let deadline: number | null = null;
    for (const rel of rels) {
      const view = this.views.get(rel)!;
      const at = lineMap(view.ov.text);
      let plain: ReturnType<typeof lineMap> | null = null;
      /** A consumer entry's call line on the current text, or null when it has no lead. */
      const callLineOf = (entry: Entry): number | null => {
        const lead = this.leads.get(entry.pos.id);
        if (lead === undefined) return null;
        plain ??= lineMap(view.text);
        return plain.line(entry.value.start) - lead;
      };
      const own = attribute(view.ov, offsetDiags(view.ov.text, pulled.get(this.shadow(rel))));
      // One line per (row, group), at the first position that broke.
      const broken = [...own.lines].map(([k, diags]) => ({ check: view.ov.checks.find((c) => c.k === k)!, diags })).sort((a, b) => a.diags[0]!.start - b.diags[0]!.start);
      // carrick#5281: every ask gets the cause, the hook's and the editor's. Only a broken check makes a lookup, and none runs past the asker's wait.
      const spent = causeBy !== null && Date.now() >= causeBy;
      const causes =
        broken.length === 0 || spent
          ? new Map<string, Cause>()
          : await this.timer.run("cause", () => this.causesIn(rel, view, broken, said, (deadline ??= Math.min(Date.now() + CAUSE_BUDGET_MS, causeBy ?? Infinity))));
      for (const { check, diags } of broken) {
        const entry = view.entries[check.n]!;
        const g = entry.groups[check.group]!;
        const row = entry.pos.row;
        const moved = this.rowLineNow(row);
        spokeKeys.add(checkKey(row, g, entry.pos.at));
        const key = `${heldKey(row, g)}\0${g}`;
        if (said.has(key)) continue;
        said.add(key);
        const first = diags[0]!;
        const message = ownNamesOut(first.message);
        const before = this.spoke.get(key);
        const standing = before !== undefined && before.message === message;
        spoke.set(key, { message, run: standing ? before.run : run });
        out.push({
          row_key: heldKey(row, g),
          group: g,
          label: row.label,
          consumer: [...new Set(row.groups[g]!.places.map((p) => p.service))].join(", "),
          file: rel,
          line: at.line(first.start),
          message: first.message,
          symbol: row.groups[g]!.symbol,
          row_file: row.file,
          row_line: moved ?? row.line,
          ...(moved !== null && row.line !== null && moved !== row.line ? { row_index_line: row.line } : {}),
          row_path: path.join(this.init.repo_path, row.file),
          places: row.groups[g]!.places.map((p) => ({ service: p.service, file: p.file, line: p.line })),
          expected: statedType(row, g),
          ...this.otherSide(row.groups[g]!),
          ...requestMark(row),
          // A consumer line names its protocol (the sentence's other side) and its call's line (part 2's join, HM4 D2).
          ...(isMessage(row) ? { side: "consumer" as const, protocol: row.protocol, call_line: callLineOf(entry) } : {}),
          run: spoke.get(key)!.run,
          ...(standing ? { standing: true as const } : {}),
          ...(this.dropped.has(checkKey(row, g, entry.pos.at)) ? { narrowed: [...this.dropped.get(checkKey(row, g, entry.pos.at))!] } : {}),
          ...(causes.has(check.k) ? { cause: causes.get(check.k)! } : {}),
        });
      }
    }
    return { lines: out, spoke };
  }

  /**
   * carrick#5246: the cause line of each break of `rel` that will be a line (not one already said, first position of its
   * row and group), found by asking the engine where the mismatched field is written. The view's probe text is set, the
   * lookups run, and the clean text goes back in a `finally`. A failure of any kind is no cause, never a failed answer.
   */
  private async causesIn(rel: string, view: View, broken: Array<{ check: Check; diags: Diag[] }>, said: Set<string>, deadline: number): Promise<Map<string, Cause>> {
    const locate = this.engine.locate?.bind(this.engine);
    if (locate === undefined) return new Map();
    const plans = new Map<string, Plan>();
    const keys = new Set<string>();
    for (const { check, diags } of broken) {
      const entry = view.entries[check.n]!;
      const g = entry.groups[check.group]!;
      const key = `${heldKey(entry.pos.row, g)}\0${g}`;
      // A message row has no reply value to probe, and a request row's value is a schema: neither gets a cause lookup (M8).
      if (said.has(key) || keys.has(key) || isMessage(entry.pos.row) || isRequest(entry.pos.row)) continue;
      keys.add(key);
      const plan = probePlan(diags[0]!.message);
      if (plan !== null) plans.set(check.k, plan);
    }
    if (plans.size === 0) return new Map();
    const probe = probeOverlay(view.ov, [...plans].map(([k, plan]) => ({ k, expr: plan.expr })));
    const at = lineMap(probe.text);
    const file = this.shadow(rel);
    try {
      this.engine.set(file, probe.text);
      return await causesOf({ locate, file, probe, positionAt: at.position, spot: (place) => this.spotOf(place, rel, view, probe), deadline }, plans);
    } catch (error) {
      log("cause lookup failed", String(error));
      return new Map();
    } finally {
      this.engine.set(file, view.ov.text);
    }
  }

  /**
   * A place the engine named, on the real file and the plain text: null when it is not in this service's own files
   * (the vendored program, the compiler's library, anything outside the shadow) or lies in text a check added.
   */
  private spotOf(place: Place, probeRel: string, probeView: View, probe: ProbeOverlay): Spot | null {
    // The compiler may spell the shadow folder through a symlink: try the name as given, then both resolved.
    const under = (root: string, file: string): string | null => {
      const r = path.relative(root, file);
      return r === "" || r.startsWith("..") || path.isAbsolute(r) ? null : r;
    };
    const rel = under(this.w, place.file) ?? under(realPath(this.w), realPath(place.file));
    if (rel === null || !this.program.has(rel)) return null;
    const view = this.views.get(rel);
    const ov: Pick<Overlay, "bodyEnd" | "inserts"> | null = rel === probeRel ? probe : (view?.ov ?? null);
    const engineText = rel === probeRel ? probe.text : (view?.ov.text ?? this.known.get(rel));
    const plain = rel === probeRel ? probeView.text : (view?.text ?? this.known.get(rel));
    if (engineText === undefined || plain === undefined) return null;
    const here = lineMap(engineText);
    const from = here.offset(place.range.start.line, place.range.start.character);
    const to = here.offset(place.range.end.line, place.range.end.character);
    const start = ov === null ? from : plainOffset(ov, from);
    const last = ov === null ? to - 1 : plainOffset(ov, Math.max(to - 1, from));
    if (start === null || last === null) return null;
    const end = Math.max(last + 1, start);
    const there = lineMap(plain);
    const line = there.line(start);
    const lineStart = there.offset(line - 1, 0);
    const lineEnd = plain.indexOf("\n", start) < 0 ? plain.length : plain.indexOf("\n", start);
    return {
      path: realPath(this.real(rel)),
      line,
      start: start - lineStart,
      end: Math.min(end, lineEnd) - lineStart,
      text: plain.slice(start, end),
      after: plain.slice(Math.min(end, lineEnd), lineEnd),
    };
  }

  /**
   * The copy of the other side a line's check read (T2 P2.1, P2.2): the commit of
   * main the fact file names for the places' repo (the first place that has one),
   * and the files that hold it, absolute: each place's file and the group's home
   * file, both named in the place's repo. A repo with no checkout here names no file.
   */
  private otherSide(group: ContractGroup): { main_commit: string | null; named_files: string[] } {
    const checkouts = localCheckouts(new Map(Object.entries(this.repoPaths)));
    const top = (repo: string): string | null => checkouts.place(repo, { repo: this.init.repo, top: this.init.repo_path })?.top ?? null;
    const files = group.places.flatMap((p) => {
      const base = top(p.repo);
      return base === null ? [] : [path.join(base, p.file)];
    });
    const homeBase = !group.home || group.places.length === 0 ? null : top(group.places[0]!.repo);
    if (group.home && homeBase !== null) files.push(path.join(homeBase, group.home.file));
    const main = group.places.map((p) => indexedCommit(this.commits, p.repo)).find((commit) => commit !== null) ?? null;
    return { main_commit: main, named_files: [...new Set(files)] };
  }

  /**
   * The twin pass, restored in a `finally`; then files that lost a check's place, then rows the fact file added or changed;
   * last, after an edit answer that moved anything, the fill step (so a check the regate re-armed at this edit is compared too).
   */
  private async afterAnswer(): Promise<Steps> {
    this.afterTimer = new StepTimer();
    let moved = false;
    // The twin pass tests texts; a request that changed none (a read of an unchanged file) has nothing new for it, and
    // the next request would wait behind it for a second and more on a large service.
    if (this.textMoved) {
      this.textMoved = false;
      moved = true;
      await this.afterTimer.run("twin", () => this.twinPass());
    }
    if (this.regate.size > 0) {
      moved = true;
      await this.afterTimer.run("regate", () => this.regatePending());
    }
    await this.afterTimer.run("widen", () => this.widenPass());
    if (this.needsGate) {
      this.needsGate = false;
      moved = true;
      await this.afterTimer.run("gate", () => this.gate(true));
    }
    if (this.placedStale) this.writePlaced();
    const spoke = this.spokeKeys;
    if (moved && spoke !== null) await this.afterTimer.run("fill", () => this.fillPass(spoke));
    return this.afterTimer.steps();
  }

  /**
   * carrick#4940 (D-3, D-4): every view with a scalar-form GraphQL check goes in with the judge's wire line in place of the
   * declared line, one pull answers for all of them, and every clean text goes back in a `finally`, as the twin pass does.
   * A check is set aside when it is armed, its wire line was silent when it first armed, its wire line speaks at its
   * callback now, and its clean check did not speak at this answer (`spoke`): only the declared fill keeps it silent, on a
   * field the record holds as a plain value where the schema declares an object, which a field resolver Carrick does not
   * read may or may not convert. A check whose wire line already spoke when it armed is never set aside (#4951).
   */
  private async fillPass(spoke: Set<string>): Promise<void> {
    const views = [...this.views]
      .filter(([, view]) => view.inputs.some(hasLeaf))
      .map(([rel, view]) => ({ rel, view, shadow: this.shadow(rel), wire: this.overlayOf(rel, view.text, view.inputs, "wire") }));
    const next = new Set<string>();
    if (views.length > 0) {
      try {
        for (const v of views) this.engine.set(v.shadow, v.wire.text);
        const pulled = await this.engine.pull(views.map((v) => v.shadow));
        for (const v of views) {
          const own = attribute(v.wire, offsetDiags(v.wire.text, pulled.get(v.shadow))).lines;
          for (const c of v.wire.checks) {
            if (!own.has(c.k) || !hasLeaf(v.view.inputs[c.n]!)) continue;
            const entry = v.view.entries[c.n]!;
            const key = checkKey(entry.pos.row, entry.groups[c.group]!, entry.pos.at);
            if (this.armed.has(key) && this.wireAtGate.get(key) === false && !spoke.has(key)) next.add(key);
          }
        }
      } catch (error) {
        // No report for the text sent: what was set aside stays so until the next edit answer.
        if (!(error instanceof StalePull)) throw error;
        log("fill pull stale", String(error));
        return;
      } finally {
        for (const v of views) this.engine.set(v.shadow, v.view.ov.text);
      }
    }
    const changed = next.size !== this.setAside.size || [...next].some((key) => !this.setAside.has(key));
    this.setAside = next;
    if (changed) this.writePlaced();
  }

  /**
   * carrick#4721 (L6): after an answer that changed a file holding a narrowed check, the row's WHOLE type is checked once,
   * in one pull for all such files (the clean texts go back in a `finally`, as the twin pass does). A check with no
   * diagnostic starting in its span (the gate's own rule: an error in the reply blocks it) then passes on the current text: it becomes a normal check (its list emptied), as today's K4
   * does for a row that passes. A list is never added to, only emptied.
   */
  private async widenPass(): Promise<void> {
    const changed = this.changedNow;
    this.changedNow = new Set<string>();
    const wide = [...changed]
      .map((rel) => ({ rel, view: this.views.get(rel) }))
      .filter((v): v is { rel: string; view: View } => v.view !== undefined && v.view.entries.some((e) => e.groups.some((g) => this.dropped.has(checkKey(e.pos.row, g, e.pos.at)))))
      .map(({ rel, view }) => ({ rel, view, shadow: this.shadow(rel), full: this.overlayOf(rel, view.text, this.inputsOf(view.entries, true), "clean") }));
    if (wide.length === 0) return;
    let widened = false;
    try {
      for (const w of wide) this.engine.set(w.shadow, w.full.text);
      const pulled = await this.engine.pull(wide.map((w) => w.shadow));
      for (const w of wide) {
        const diags = offsetDiags(w.full.text, pulled.get(w.shadow));
        for (const c of w.full.checks) {
          const entry = w.view.entries[c.n]!;
          const key = checkKey(entry.pos.row, entry.groups[c.group]!, entry.pos.at);
          // Widened only when nothing in the reply's span speaks, as the gate reads it: an error inside the reply (a name not declared yet) reads as `any` and would pass.
          if (this.dropped.has(key) && speaks(c, diags) === undefined) {
            this.dropped.delete(key);
            widened = true;
          }
        }
      }
    } catch (error) {
      // No report for the text sent: the lists stay as they are until a later edit.
      if (!(error instanceof StalePull)) throw error;
      log("widen pull stale", String(error));
    } finally {
      for (const w of wide) this.engine.set(w.shadow, w.view.ov.text);
    }
    if (widened) {
      for (const w of wide) this.setView(w.rel);
      this.writePlaced();
    }
  }

  /**
   * Every view's twin text goes in, one pull answers for all of them (the compiler
   * checks the files side by side), and every clean text goes back in a `finally`.
   * A twin only adds a property to what a check states, so no file's twin changes
   * what another file's diagnostics say.
   */
  private async twinPass(): Promise<void> {
    const twins = [...this.views].map(([rel, view]) => {
      const shadow = this.shadow(rel);
      return { rel, view, shadow, twin: this.overlayOf(rel, view.text, view.inputs, "twin") };
    });
    if (twins.length === 0) return;
    try {
      for (const t of twins) this.engine.set(t.shadow, t.twin.text);
      const pulled = await this.engine.pull(twins.map((t) => t.shadow));
      for (const t of twins) {
        const diags = offsetDiags(t.twin.text, pulled.get(t.shadow));
        for (const lost of arm(t.view.ov, [], diags).unarmed) log(`twin_lost ${this.init.service} ${t.rel} ${lost.k}`);
      }
    } finally {
      for (const t of twins) this.engine.set(t.shadow, t.view.ov.text);
    }
  }

  private async regatePending(): Promise<void> {
    const pending = [...this.regate];
    this.regate.clear();
    this.commits = await this.deps.commits();
    this.repoPaths = await this.deps.repoPaths();
    for (const [rel, ids] of pending) {
      await this.gateFile(rel, false, ids);
      this.setView(rel);
    }
    this.writePlaced();
  }

  rss(): number | null {
    return this.engine.rss();
  }

  async close(): Promise<void> {
    await this.parser.close();
    await this.engine.close();
  }
}

/** Whether the service's options and the judge's agree on everything that decides whether one type fits another. */
function sameFitOptions(a: FitOptions, b: FitOptions): boolean {
  return a.strictNullChecks === b.strictNullChecks && a.strictFunctionTypes === b.strictFunctionTypes && a.exactOptionalPropertyTypes === b.exactOptionalPropertyTypes;
}

/** A service that holds no compiler: no route framework, or no row to check. */
class IdleService implements ServiceEngine {
  answer = async (): Promise<{ lines: HeldLine[] }> => ({ lines: [] });
  rss = (): number | null => null;
  holdsCompiler = false;
  close = async (): Promise<void> => undefined;
}

function factStamp(root: string): string {
  try {
    const st = fs.statSync(factsPath(root));
    return `${st.mtimeMs}:${st.size}`;
  } catch {
    return "none";
  }
}

/**
 * The names this checkout calls the fact file's repos (`facts/repo-match.ts`):
 * the daemon keys a service by its local name (the folder's), the fact file by
 * the hosted one. Empty when every repo's folder is named as it is.
 */
function renames(root: string, store: FactStore): Map<string, string> {
  return localNames(store.repos, localRepos(root), Object.keys(commitsOf(store.meta) ?? {}));
}

const named = (names: ReadonlyMap<string, string>, repo: string): string => names.get(repo) ?? repo;

async function factCommits(root: string): Promise<Record<string, string> | null> {
  const store = await openFacts(root);
  if (store === null) return null;
  try {
    const names = renames(root, store);
    const commits = commitsOf(store.meta);
    return commits === null ? null : Object.fromEntries(Object.entries(commits).map(([repo, commit]) => [named(names, repo), commit]));
  } finally {
    store.close();
  }
}

async function factRepoPaths(root: string): Promise<Record<string, string>> {
  const store = await openFacts(root);
  if (store === null) return {};
  try {
    const names = renames(root, store);
    return Object.fromEntries(store.repos.map((entry) => [named(names, entry.repo), entry.path]));
  } finally {
    store.close();
  }
}

/**
 * The services that hold at least one response row, read from the fact file the way `rowCount` counts them, so the
 * doctor can tell "no typed route" from "not started yet" without an engine. Null when the fact file cannot be read.
 */
export async function servicesWithRows(root: string): Promise<Set<string> | null> {
  const store = await openFacts(root);
  if (store === null) return null;
  store.close();
  return new Set((await factRows(root)).filter(isHeld).map((row) => row.service));
}

async function factRows(root: string): Promise<ContractRow[]> {
  const store = await openFacts(root);
  if (store === null) return [];
  try {
    const rows = [...store.producerResponses(), ...store.producerRequests(), ...store.graphqlProducerResponses(), ...messageSendRows(store.messageRows())];
    const names = renames(root, store);
    if (names.size === 0) return rows;
    const at = (repo: string) => named(names, repo);
    return rows.map((row) => ({
      ...row,
      repo: at(row.repo),
      groups: row.groups.map((group) => ({ ...group, places: group.places.map((place) => ({ ...place, repo: at(place.repo) })) })),
      untyped: row.untyped.map((entry) => ({ ...entry, repo: at(entry.repo) })),
    }));
  } finally {
    store.close();
  }
}

async function factTable(root: string, repo: string, service: string): Promise<GraphqlTypeTable | null> {
  const store = await openFacts(root);
  if (store === null) return null;
  try {
    const hosted = [...renames(root, store)].find(([, local]) => local === repo)?.[0] ?? repo;
    return store.graphqlTypes(hosted, service);
  } finally {
    store.close();
  }
}

/** Every row of `rows` unarmed, each for the reason `why` gives it. */
const allUnarmed = (rows: ContractRow[], why: (row: ContractRow) => string): Unarmed[] =>
  rows.flatMap((row) => row.groups.map((_, g) => ({ label: row.label, protocol: row.protocol, file: row.file, reason: why(row), group: g, position: null, ...callLine(row), ...requestMark(row) })));

export function createRuntime(options: RuntimeDeps): ServiceRuntime {
  const env = options.env ?? process.env;
  const deps = {
    root: options.root,
    ...(options.home === undefined ? {} : { home: options.home }),
    rows: options.rows ?? (() => factRows(options.root)),
    stamp: options.stamp ?? (() => factStamp(options.root)),
    commits: options.commits ?? (() => factCommits(options.root)),
    repoPaths: options.repoPaths ?? (() => factRepoPaths(options.root)),
    graphqlTypes: options.graphqlTypes ?? ((repo: string, service: string) => factTable(options.root, repo, service)),
    env,
  };
  // The rows `start` reads for a service, counted once per fact-file stamp.
  let counted: { stamp: string; counts: Map<string, number> } | null = null;
  /**
   * A linked worktree's shadow (#5038, T2): a clone of the main checkout's shadow for the same service,
   * never a write of its own. The clone's tsconfig reads main's `v/` in place.
   */
  const cloneOf = (init: ServiceInit & { checkout: string }, out: string): Promise<ShadowAnswer | CloneRefused> => {
    const top = realPath(init.checkout);
    const scanRel = path.relative(top, realPath(init.scan_root));
    return cloneShadowOffLoop(shadowDir(options.root, init.service, options.home), top, scanRel, out, { buildId: heldBuildId() });
  };
  const runtime = {
    async rowCount(init: ServiceInit): Promise<number> {
      const stamp = deps.stamp();
      if (counted === null || counted.stamp !== stamp) {
        const counts = new Map<string, number>();
        for (const row of await deps.rows()) {
          if (!isHeld(row)) continue;
          const k = `${row.repo}\0${row.service}`;
          counts.set(k, (counts.get(k) ?? 0) + 1);
        }
        counted = { stamp, counts };
      }
      return counted.counts.get(`${init.repo}\0${init.service}`) ?? 0;
    },
    async start(init: ServiceInit, startOptions: StartOptions = {}): Promise<StartResult> {
      const entry = options.entry === undefined ? engineEntry(env) : options.entry;
      if (entry === null) return { state: "error", reason: "the compiler engine is not built" };
      const out = shadowDir(heldRootOf(init, options.root), init.service, options.home);
      fs.rmSync(out, { recursive: true, force: true });
      const mine = (await deps.rows()).filter((row) => row.repo === init.repo && row.service === init.service && isHeld(row));
      // N2: the value files as they are now, before the shadow is written and the engine starts; an edit made during the start is not in them.
      const snapshot = new Map<string, string | null>();
      for (const row of mine) for (const v of row.values ?? []) if (!snapshot.has(v.file)) snapshot.set(v.file, readTextOrNull(path.join(init.scan_root, v.file)));
      // An engine started by an edit: its first gate judges each edited file as it was before the session's edits, so the edit
      // that started it is then judged as an edit and a break in it is stated (T2 F1; carrick#5052). A linked worktree's text
      // is its HEAD's; the main checkout's is the index commit's, the text the values were stored against (HEAD may be ahead
      // of it). A file that commit lacks has no such text and is gated as it is.
      if (startOptions.edited !== undefined && startOptions.edited.length > 0) {
        const indexed = init.checkout === undefined ? indexedCommit(await deps.commits(), init.repo) : "HEAD";
        for (const file of startOptions.edited) {
          const rel = path.relative(init.scan_root, realPath(file));
          if (!snapshot.has(rel) || indexed === null) continue;
          const before = textAtCommit(path.join(init.scan_root, rel), indexed, deps.env, GIT_BUDGET_MS);
          if (before !== null) snapshot.set(rel, before);
        }
      }
      // GraphQL rows (P5, P15): the engine is told the service's table and roots once, here. With no table, or one the
      // engine refuses, they stay unarmed with one reason, and the shadow is written as for HTTP alone.
      const table = mine.some(isGraphql) ? await deps.graphqlTypes(init.repo, init.service) : null;
      const ask: ShadowGraphql | undefined = table === null ? undefined : { types: table, roots: rootsOf(mine) };
      let graphqlReason = mine.some(isGraphql) && table === null ? GRAPHQL_TABLE_UNUSABLE : null;
      let shadow: ShadowAnswer;
      if (init.checkout !== undefined) {
        const cloned = await cloneOf({ ...init, checkout: init.checkout }, out);
        if ("refused" in cloned) return { state: "refused", refused: cloned.refused, detail: cloned.detail };
        shadow = cloned;
      } else {
        try {
          shadow = await writeShadow(entry, init, out, env, options.home, ask);
        } catch (error) {
          if (ask === undefined) throw error;
          log(`the compiler engine refused ${init.service}'s GraphQL table; its GraphQL rows stay unarmed`, String(error));
          fs.rmSync(out, { recursive: true, force: true });
          shadow = await writeShadow(entry, init, out, env, options.home);
          graphqlReason = GRAPHQL_TABLE_UNUSABLE;
        }
        // Main's answer and its stamp, saved beside the shadow for a worktree's clone (carrick#5038). Never fails a start.
        try {
          writeShadowStamp(out, shadow, init.scan_root, heldBuildId());
        } catch {
          // No saved answer: a worktree clone is refused until the next start.
        }
      }
      if (ask !== undefined && shadow.graphql === undefined) graphqlReason = GRAPHQL_TABLE_UNUSABLE;
      if (shadow.native_tsc === null) return { state: "no_compiler", reason: "only TypeScript 6 is installed" };
      if (!sameFitOptions(shadow.options.service, shadow.options.judge)) {
        writePlaced(placedPath(heldRootOf(init, options.root), init.service, options.home), init.service, [], allUnarmed(mine, () => "options_differ"), {
          options: shadow.options,
          ...(init.tsconfig === null ? {} : { tsconfig: path.isAbsolute(init.tsconfig) ? path.relative(init.repo_path, init.tsconfig) : init.tsconfig }),
        });
        return { engine: new IdleService() };
      }
      const message = shadow.message ?? null;
      const request = shadow.request ?? null;
      const blocked = (row: ContractRow): string | null =>
        isGraphql(row) && graphqlReason !== null
          ? graphqlReason
          : isMessage(row) && message === null
            ? MESSAGE_RULES_MISSING
            : isRequest(row) && (request === null || message === null)
              ? REQUEST_RULES_MISSING
              : isRequest(row) && row.groups.every((group) => group.unwidened_unread === true)
                ? UNWIDENED_UNREAD
                : null;
      const armable = (row: ContractRow): boolean => hasValues(row) && blocked(row) === null;
      if (!mine.some(armable)) {
        writePlaced(placedPath(heldRootOf(init, options.root), init.service, options.home), init.service, [], allUnarmed(mine, (row) => (hasValues(row) ? blocked(row)! : "no_values")));
        return { engine: new IdleService() };
      }
      const w = path.dirname(shadow.tsconfig);
      const engine = (options.makeEngine ?? ((command, cwd) => new Ts7Lsp(command, cwd)))(shadow.native_tsc, w);
      const wire = checkWire(shadow.wire, shadow.tolerances.declarations);
      const answered = graphqlReason === null ? shadow.graphql : undefined;
      const gql: GraphqlChecks = {
        wire: answered ? [...wire, ...answered.lines, ...(answered.types_decl === null ? [] : [answered.types_decl])] : wire,
        leaves: new Map(Object.entries(answered?.leaves ?? {}).map(([root, leaf]) => [root, JSON.stringify(leaf)])),
        reason: graphqlReason,
        input: graphqlInput(mine, table),
      };
      const service = new HeldService(init, deps, engine, w, shadow.own_files, wire, gql, message, request, snapshot);
      try {
        service.loadRows(mine);
        await service.gate(false);
        snapshot.clear();
      } catch (error) {
        await service.close();
        return { state: "error", reason: String(error) };
      }
      return { engine: service };
    },
  };
  return {
    rowCount: runtime.rowCount,
    async start(init: ServiceInit, startOptions?: StartOptions): Promise<StartResult> {
      if (init.checkout === undefined) return runtime.start(init, startOptions);
      // A worktree's clone lives only as long as its engine: removed when the start gives no engine, and when the engine closes.
      const out = shadowDir(heldRootOf(init, options.root), init.service, options.home);
      const drop = (): void => fs.rmSync(out, { recursive: true, force: true });
      let result: StartResult;
      try {
        result = await runtime.start(init, startOptions);
      } catch (error) {
        drop();
        throw error;
      }
      if (!("engine" in result)) {
        drop();
        return result;
      }
      const engine = result.engine;
      const close = engine.close.bind(engine);
      engine.close = async () => {
        try {
          await close();
        } finally {
          drop();
        }
      };
      return result;
    },
  };
}
