// The editor's break line (carrick#878): what the held compiler engine states
// about the routes of a saved file, as diagnostics, and one sentence for the
// status bar saying how much of the file it checked.
//
// The engine is the one the hooks ask (`held/client.ts`); this module only
// shapes its answer. The sentence of each break is the one the hook's early
// answer is built from (`earlyResult`, then `messageOf`), so the editor and the
// agent read the same words. A diagnostic is the state of the file now: the
// engine can state a mismatch that was already on main (carrick#4720), so no
// wording here says the save caused it.
//
// What the editor asks must never change what an agent's hook prints. The
// daemon commits an answer (what the next answer marks `standing` against)
// only when it files it as an early answer, and it files only an ask that
// carries a queue entry's `seq` (`held/daemon.ts` `handle`, `file`). The
// editor's asks never carry one, and use their own session.

import path from "node:path";
import { pathToFileURL } from "node:url";
import { operationLabel, type Counterpart } from "./contract.ts";
import {
  counterpartPhrase,
  lineSpan,
  MAX_PER_FILE,
  messageOf,
  resolveCounterpart,
  SEVERITY,
  SOURCE,
  type Diagnostic,
  type LineText,
} from "./diagnostics.ts";
import { realPath } from "./fs-util.ts";
import type { AskAnswer, AskOptions } from "./held/client.ts";
import { fileCoverage, listLabel } from "./held/coverage.ts";
import type { HeldLine } from "./held/daemon.ts";
import { earlyResult, heldDetail } from "./held/early.ts";
import { why } from "./hook/not-checked.ts";

/** The code every engine diagnostic carries. */
export const BREAK_CODE = "break";
/** How long a save waits for the engine; its answer is usually back in well under a second. */
export const EDIT_WAIT_MS = 5_000;
/** How long an open waits: it only starts the engine and reads nothing back. */
export const READ_WAIT_MS = 2_000;

/** One session per server process, never an agent's: the daemon keys nothing it commits by it. */
export const editorSession = (pid: number = process.pid): string => `editor-${pid}`;

/**
 * The ask for an opened (`read`) or saved (`edit`) file. No `seq`, ever: an ask
 * with no queue entry is never filed, so it is never committed (G3). A guest:
 * the daemon never lets it cost an agent its engine (G11). And it never
 * replaces a daemon of another build, which may be an agent's (G12).
 */
export function editorAsk(kind: "read" | "edit", editedAt: number, env: NodeJS.ProcessEnv, home?: string): AskOptions {
  return {
    env,
    ...(home === undefined ? {} : { home }),
    session: editorSession(),
    kind,
    waitMs: kind === "edit" ? EDIT_WAIT_MS : READ_WAIT_MS,
    ...(kind === "edit" ? { editedAt } : {}),
    guest: true,
    keepOtherBuild: true,
  };
}

export type BreakOptions = {
  root: string;
  lineText?: LineText;
  exists?: (target: string) => boolean;
};

/**
 * A place's file, absolute, from the line's `named_files`: the one file whose path ends in the place's
 * repo-relative path. Two candidates (two repos holding the same relative path) give none: a related
 * location is never a guess at the wrong service's file (G17).
 */
export function placeTarget(line: Pick<HeldLine, "named_files">, file: string): string | null {
  const suffix = path.sep + file.split("/").join(path.sep);
  const found = [...new Set(line.named_files.filter((named) => named.endsWith(suffix)))];
  return found.length === 1 ? found[0]! : null;
}

/**
 * The words of a cause row (carrick#5246), kept in this one block. `detail` is the compiler's sentence for the break, the one the route row carries too.
 */
export const CAUSE_WORDS = {
  message: (c: Pick<CauseRow, "kind" | "route" | "field" | "detail">): string =>
    c.kind === "field"
      ? `${c.route} replies with the value set here. ${c.detail}`
      : c.kind === "variable"
        ? `${c.route} replies with this value as '${c.field}'. ${c.detail}`
        : `${c.route} replies with this object. ${c.detail}`,
  more: (n: number): string => ` (and ${n} more ${n === 1 ? "route" : "routes"})`,
  routeLink: "the route",
  causeLink: (field: string, kind: CauseRow["kind"] = "field"): string => (kind === "object" ? `the object missing '${field}'` : `where '${field}' is set`),
};

/** One cause row before it is a diagnostic. */
type CauseRow = {
  file: string;
  route: string;
  more: number;
  kind: "field" | "variable" | "object";
  field: string;
  detail: string;
  range: Diagnostic["range"];
  related: NonNullable<Diagnostic["relatedInformation"]>;
};

/**
 * The engine's lines as diagnostics, keyed by the absolute file of the route
 * (or, on a consumer-side line, the call) in the client's spelling.
 */
export function breakDiagnostics(lines: readonly HeldLine[], options: BreakOptions): Map<string, Diagnostic[]> {
  const byRow = new Map<string, HeldLine[]>();
  for (const line of lines) {
    const real = realPath(line.row_path);
    byRow.set(real, [...(byRow.get(real) ?? []), line]);
  }
  const routeRows = new Map<string, Diagnostic[]>();
  /** Cause rows by the place they sit at: several routes sharing one cause are one row, naming the first route and counting the rest. */
  const causeRows = new Map<string, CauseRow>();
  for (const [real, mine] of byRow) {
    const file = resolveCounterpart({ role: "producer", file: real }, options.exists, options.root) ?? real;
    const result = earlyResult({ file: real, root: options.root }, mine);
    const rows: Diagnostic[] = [];
    for (const item of result.items ?? []) {
      const consumerSide = item.kind === "call";
      const own = mine.filter(
        // A request line joins the request item of its route, a response line the response item (carrick#5284): they share the route's label and line.
        (line) => line.label === operationLabel(item) && (line.direction ?? "response") === (item.direction ?? "response") && (consumerSide ? line.call_line === item.line : line.side !== "consumer"),
      );
      const relatedOf = (line: HeldLine): NonNullable<Diagnostic["relatedInformation"]> =>
        line.places.flatMap((place) => {
          const target = placeTarget(line, place.file);
          const site: Counterpart = { role: consumerSide ? "producer" : "consumer", service: place.service, ...(target === null ? {} : { file: target }) };
          const at = target === null ? null : resolveCounterpart(site, options.exists, options.root);
          return at === null
            ? []
            : [{ location: { uri: pathToFileURL(at).toString(), range: lineSpan(at, place.line ?? undefined, 1, options.lineText) }, message: counterpartPhrase(site) }];
        });
      const related = own.flatMap(relatedOf);
      const diagnostic: Diagnostic = {
        range: lineSpan(file, item.line, 1, options.lineText),
        severity: SEVERITY.error,
        code: BREAK_CODE,
        source: SOURCE,
        message: messageOf(item),
        // A request break says so (carrick#5284): it hides no stored reply row of its route (server.ts).
        // The route is named as the last-check list names it, so the list marks the entry this row breaks (carrick#5293).
        // A route that moved since the index carries the line the stored rows sit at (carrick#5292), so the stored reply row still gives way.
        data: {
          ...(item.direction === "request" ? { direction: "request" } : {}),
          route: listLabel(operationLabel(item), item.direction),
          ...(own[0]?.row_index_line === undefined ? {} : { indexLine: own[0].row_index_line - 1 }),
        },
      };
      // The line that caused the break, when the engine located one (carrick#5246): its own row, and a link from the route's.
      const links: NonNullable<Diagnostic["relatedInformation"]> = [];
      for (const line of consumerSide ? [] : own) {
        const cause = line.cause;
        const detail = cause === undefined ? null : heldDetail(line);
        if (cause === undefined || detail === null) continue;
        const causeFile = resolveCounterpart({ role: "producer", file: cause.path }, options.exists, options.root) ?? cause.path;
        // The route's own line already carries the break: no second row there.
        if (causeFile === file && cause.line === item.line) continue;
        const range =
          cause.kind === "object"
            ? lineSpan(causeFile, cause.line, 1, options.lineText)
            : { start: { line: cause.line - 1, character: cause.start }, end: { line: cause.line - 1, character: cause.end } };
        links.push({ location: { uri: pathToFileURL(causeFile).toString(), range }, message: CAUSE_WORDS.causeLink(cause.field, cause.kind) });
        const key = `${causeFile}\0${cause.line}\0${cause.start}`;
        const shared = causeRows.get(key);
        if (shared !== undefined) {
          shared.more += 1;
          continue;
        }
        causeRows.set(key, {
          file: causeFile,
          route: line.label,
          more: 0,
          kind: cause.kind,
          field: cause.field,
          detail,
          range,
          related: [{ location: { uri: pathToFileURL(file).toString(), range: diagnostic.range }, message: CAUSE_WORDS.routeLink }, ...relatedOf(line)],
        });
      }
      if (related.length + links.length > 0) diagnostic.relatedInformation = [...related, ...links];
      rows.push(diagnostic);
    }
    if (rows.length === 0) continue;
    routeRows.set(file, rows);
  }
  // Per file: the route rows first, then the cause rows, within the cap.
  const out = new Map<string, Diagnostic[]>();
  const byLine = (a: Diagnostic, b: Diagnostic): number => a.range.start.line - b.range.start.line;
  const causes = [...causeRows.values()].map((c): [string, Diagnostic] => [
    c.file,
    {
      range: c.range,
      severity: SEVERITY.error,
      code: BREAK_CODE,
      source: SOURCE,
      message: CAUSE_WORDS.message(c) + (c.more > 0 ? CAUSE_WORDS.more(c.more) : ""),
      relatedInformation: c.related,
      data: { cause: true },
    },
  ]);
  for (const file of new Set([...routeRows.keys(), ...causes.map(([f]) => f)])) {
    const mine = causes.filter(([f]) => f === file).map(([, row]) => row);
    out.set(file, [...(routeRows.get(file) ?? []).sort(byLine), ...mine.sort(byLine)].slice(0, MAX_PER_FILE));
  }
  return out;
}

/** The most routes one notice lists. */
const MAX_NOTICE_ROUTES = 50;

/**
 * What the extension's status bar says about a file the engine was asked about. The numbers are optional
 * additions (carrick#5247): an older extension ignores them, and an older server sends none.
 */
export type BreakNotice = {
  file: string;
  state: AskAnswer["state"] | "other_build";
  line: string;
  /** Mismatches this answer put in Problems; every notice of this version carries it, so its absence marks an older server. */
  breaks?: number;
  /** Routes of this file checked after an edit, and all routes of this file. */
  checked?: number;
  total?: number;
  /** At most MAX_NOTICE_ROUTES, `why` in the words the sentence uses. */
  routes?: Array<{ label: string; checked: boolean; why?: string; broken?: true }>;
};

// Every sentence this notice opens with, in one place so the wording can be replaced in one edit.
const NOTICE_HEAD = {
  saved: (rel: string): string => `Break check at the last save of ${rel}:`,
  opened: (rel: string): string => `Break check for ${rel}:`,
  /** An open has checked nothing yet: its count is what a save will check. */
  counts: (kind: "read" | "edit", checked: number, total: number): string =>
    kind === "read" ? `${checked} of ${total} routes will be checked on save.` : `${checked} of ${total} routes checked.`,
};

/**
 * One sentence on what the engine checked at a save (or an open) of `absFile`, with the counts. A ready
 * answer counts the file's rows from the daemon's placed file in the doctor's words; any other answer names
 * why nothing was checked. Null when the file has nothing to say: ready, no break, and no route in it with a
 * reply type (a consumer-side check is carrick#4525).
 */
export function breakNotice(
  root: string,
  absFile: string,
  service: string | null,
  answer: Pick<AskAnswer, "not_checked"> & { state: BreakNotice["state"] },
  home?: string,
  /** The engine's mismatches this save put in Problems, in whatever file their route is. */
  mismatches = 0,
  kind: "read" | "edit" = "edit",
  /** The routes those mismatches sit on, so the list can mark them. */
  broken: ReadonlySet<string> = new Set(),
): BreakNotice | null {
  const rel = path.relative(root, absFile);
  const head = kind === "read" ? NOTICE_HEAD.opened(rel) : NOTICE_HEAD.saved(rel);
  const notice = (line: string, more: Partial<BreakNotice> = {}): BreakNotice => ({ file: rel, state: answer.state, line: `${head} ${line}`, breaks: mismatches, ...more });
  const note = answer.not_checked?.[0];
  if (answer.state === "ready" || answer.state === "none") {
    // A mismatch can sit on a route in another file than the one saved: said first, so the rest never reads as "nothing".
    const lead = mismatches === 0 ? "" : `${mismatches === 1 ? "1 mismatch" : `${mismatches} mismatches`} listed in Problems (possibly in another file); `;
    const real = realPath(absFile);
    const isFile = (file: string): boolean => real === file || real.endsWith(path.sep + file.split("/").join(path.sep));
    const counted = service === null ? null : fileCoverage(root, service, isFile, home);
    if (counted === null || counted.total === 0) {
      return mismatches === 0 ? null : notice(lead.replace(/; $/, "."));
    }
    const rest = counted.total - counted.checked;
    // The singular takes a colon: one doctor phrase ("that would not fail the check on a deliberately wrong value") is no clause after a comma.
    const more = rest === 0 || counted.firstReason === null ? "" : rest === 1 ? ` 1 route not checked: ${counted.firstReason}.` : ` ${rest} routes not checked, the first ${counted.firstReason}.`;
    return notice(`${lead}${NOTICE_HEAD.counts(kind, counted.checked, counted.total)}${more}`, {
      breaks: mismatches,
      checked: counted.checked,
      total: counted.total,
      routes: counted.routes
        .map((route): NonNullable<BreakNotice["routes"]>[number] => (broken.has(route.label) ? { ...route, broken: true as const } : route))
        .sort((a, b) => Number(b.broken === true) - Number(a.broken === true))
        .slice(0, MAX_NOTICE_ROUTES),
    });
  }
  if (note !== undefined) return notice(`not checked because ${why(note)}.`);
  switch (answer.state) {
    case "other_build":
      return notice("not checked because the compiler engine is from a different Carrick version.");
    case "late":
      return notice("not checked because the compiler engine timed out.");
    case "off":
      return notice("not checked because the compiler engine is switched off.");
    case "error":
      // No note: the daemon could not read the workspace's services, so no engine was started.
      return notice(`not checked because ${why({ service: "", state: "error" })}.`);
    default:
      return notice("not checked because the compiler engine is not running.");
  }
}
