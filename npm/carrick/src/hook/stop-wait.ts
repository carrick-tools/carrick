// What the Stop hook says about the background re-checks of this session's
// edits (carrick#3198, B3): deliver what has finished. A re-check still running
// is not named: the agent's next hook event delivers its answer. It never waits (David, 2026-11-11: "we can't ever stop the agent.
// We can only deliver the results later"; hook-wording audit T2): the box
// measured a 103-141 s hold at the end of a turn while it waited.
//
// Order, as the Stop hook calls it: restart a dead runner, deliver finished
// answers, then state the session's check. Only answers with something to act
// on are printed, with any clean answers riding along: a Stop
// `additionalContext` continues the turn, so "no contract problem" would cost
// a model turn on every reply.
//
// The session's check (carrick#3466, R1 of the hook-wording audit): Stop
// speaks only when the check ran on something this session edited. No route
// or call in the edited files, or only files no service reads: nothing, and
// the change is recorded as stated. Judged operations with no problem: one
// line naming them, once per distinct set of operations. Problems: a header
// and the problem lines. Any gap (a stale service, a deferred or failed
// re-check) prints nothing, with a `carrick check --changed` queued behind
// the re-checks. Every answer that lands after Stop
// returned, that check's included, is printed once by the agent's next hook
// event that carries late answers (`late.ts`: the next prompt, Read, edit or
// shell command).
//
// Reference: the B3 scope in the after-edit workflow plan (pins S4, S5, S6c),
// carrick#3466 for the session's check, and hook-wording audit T2.

import type { CheckResult } from "../contract.ts";
import { problemItems } from "../contract.ts";
import { createLogger } from "../log.ts";
import {
  answersTheEdit,
  movedLines,
  renderPostToolUse,
  sessionCheckedLines,
  staleClause,
} from "../render.ts";
import { checkedSinceLastEdit } from "./checked.ts";
import type { HookPart } from "./similar.ts";
import { adoptedLine, changedLine, confirmAnswer, deliverEarlies, deliverOne, hasFindings, owedWholeChange, withoutStaleCopyBreaks } from "./late.ts";
import { withEarlyBreaks, withoutUnsettled } from "./confirm.ts";
import {
  changedAnsweredAt,
  claimDelivery,
  enqueueChanged,
  ensureRunner,
  owedFor,
  sessionListing,
  isChanged,
  newestEarlies,
  sessionEarlies,
  newestPerFile,
  pendingFor,
  readEarly,
  type Answer,
  worktreeSkipped,
} from "./rechecks.ts";
import { markSaid, markStated, markWaiting, readSession, wasSaid } from "./reuse.ts";
import { worktreeGone } from "./worktree.ts";

const log = createLogger("carrick-stop");

/**
 * What a re-check says for a file no service's scan reads
 * (`not_run("no service reads this file")` in `src/local_mode/query.rs`):
 * there is nothing to check in it, so Stop says nothing and queues nothing.
 */
const UNREAD_FILE = "no service reads this file";
/** The start of `UNREAD_EDIT_REASON` (same file): the edit changed nothing the scan reads. */
const UNREAD_EDIT = "the edit changed nothing the scan reads";

function readsNothing(result: CheckResult): boolean {
  const reason = result.recheck?.reason;
  return !answersTheEdit(result) && reason !== undefined && reason !== null && (reason === UNREAD_FILE || reason.startsWith(UNREAD_EDIT));
}

/** Whether an answer needs the reader to act, or only reports a clean file. */
function actionable(answer: Answer): boolean {
  const result = answer.result;
  if (answer.state !== "answered" || result === undefined) return true;
  if (result !== undefined && readsNothing(result)) return false;
  if (result.error || !answersTheEdit(result)) return true;
  if (result.deleted) return true;
  if (problemItems(result).length > 0 || movedLines(result).length > 0) return true;
  return (result.recheck?.scope?.stale ?? []).length > 0;
}

/** One answer's lines, for a reader who was not told this edit was being re-checked, with any correction of its early answer. */
function render(raw: Answer, home?: string): string {
  const { answer, corrections } = confirmAnswer(raw, home);
  return [renderOne(answer), ...corrections].filter(Boolean).join("\n\n");
}

function renderOne(answer: Answer): string {
  const where = answer.relative;
  const result: CheckResult | undefined = answer.result;
  if (answer.state !== "answered" || result === undefined || result.error) {
    const reason = answer.failure ?? "the re-check gave no answer";
    return `Carrick: ${where} was not re-checked: ${reason.replace(/\.+$/, "")}.`;
  }
  if (readsNothing(result)) return "";
  // A worktree re-read skipped for a miss is said once per session by the edit hook (`worktreeSkipLines`), not per answer (#5038 T4).
  if (worktreeSkipped(answer.file, result)) return "";
  if (!answersTheEdit(result)) {
    const reason = result.recheck?.reason;
    return reason
      ? `Carrick: ${where} was not re-checked: ${reason.replace(/\.+$/, "")}.`
      : `Carrick: ${where} was not re-checked here.`;
  }
  return renderPostToolUse(result, where, { uses: false, late: true }) ?? "";
}

export type StopOptions = {
  home?: string;
  /** Test seams. */
  now?: () => number;
  ensure?: (root: string) => boolean;
};

export type StopResult = {
  /** Lines to print; empty when there is nothing to say. */
  lines: HookPart[];
};

/**
 * Claim the right to print each finished answer: the ones this call owns. The
 * session's own answers go through the session check below; an ended
 * sub-agent's (carrick#4074) are `adopted` and print their findings alone. An
 * answer queued in place of the edit-time probe is delivered whole or not at
 * all (R46.2): Stop claims it only with a finding it prints, and otherwise
 * leaves it for the next carrier, which prints all of it.
 */
function collect(session: string, home: string | undefined, now: number, ensure: (root: string) => unknown): { own: Answer[]; adopted: Answer[]; early: string[] } {
  const own: Answer[] = [];
  const adopted: Answer[] = [];
  // Early answers (part 3, B1) still owed are findings: said as the carriers
  // say them, once, before the full answers they are compared with. Stop never
  // waits for one.
  const listing = sessionListing(home);
  const early = deliverEarlies(session, new Set(), home, now, listing, ensure);
  for (const { owner, answer } of owedFor(session, home, listing)) {
    if (answer.instead_of_probe && !hasFindings(confirmAnswer(answer, home).answer)) continue;
    if (!claimDelivery(owner, answer.seq, home, now)) continue;
    (owner === session ? own : adopted).push(answer);
  }
  return { own, adopted, early };
}

/**
 * A covered answer's result as the session's check reads it (P13, AUDIT H6):
 * with the early breaks its full answer did not withdraw, so the header counts
 * them and the clean line never names their route.
 */
function stated(answer: Answer, counted: Set<string>, now: number, home?: string): CheckResult {
  const early = readEarly(answer.session, answer.seq, home);
  const all = newestEarlies(answer.session, home);
  // A break whose other side this session edited is not counted: the whole-change check states it.
  const own = withoutStaleCopyBreaks(answer.result!, answer.session, now, home, answer.file).result;
  const result = withoutUnsettled(own, sessionEarlies(answer.session, home).filter((e) => e.service === early?.service), all);
  if (early === null) return result;
  const marked = withoutStaleCopyBreaks(early.result, answer.session, now, home, early.file).result;
  return withEarlyBreaks(result, marked, early.service === undefined ? undefined : all.get(early.service), counted);
}

export type Coverage = {
  /** How many files this session recorded an edit of in the workspace. */
  files: number;
  /** The newest of those edits: what a statement about the change covers. */
  upTo: number;
  /** The answers that cover their file, one per covered file. */
  covered: Answer[];
  /** Each file not covered, workspace-relative, and why. */
  gaps: Array<{ file: string; reason: string; running?: true }>;
};

/**
 * Whether the per-file re-checks answered every file this session edited in
 * the workspace at `root` (carrick#3466). A file is covered when its newest
 * entry was queued (or answered in hand) at or after its last edit, is
 * answered with no error, answers the edit as it stands on disk, and judged
 * no service that reads it at its indexed version. Everything else is a gap,
 * with the reason a reader can act on.
 */
export function sessionCoverage(session: string, root: string, home?: string, now: number = Date.now()): Coverage {
  const record = readSession(session, home);
  // An edit made in a linked worktree that has since been removed is not a
  // change to name (carrick#3595). A missing file in the main checkout is a
  // real deletion and stays: only the recorded worktree top decides.
  const edits = Object.entries(record.files).filter(
    ([, edit]) => edit.root === root && !(edit.checkout !== undefined && worktreeGone(edit.checkout)),
  );
  const newest = newestPerFile(session, home);
  const coverage: Coverage = { files: edits.length, upTo: record.edited[root] ?? 0, covered: [], gaps: [] };
  // A whole-change check that answered after a file's last edit settled it:
  // the gap was reported and the background check read the file, so it is not
  // named again until the file changes (carrick#3543).
  const changedAt = changedAnsweredAt(session, root, home);
  for (const [file, edit] of edits) {
    const relative = file.startsWith(`${root}/`) ? file.slice(root.length + 1) : file;
    const retired = edit.at <= changedAt;
    const gap = (reason: string, running?: true) => {
      if (retired) coverage.files -= 1;
      else coverage.gaps.push(running ? { file: relative, reason, running } : { file: relative, reason });
    };
    const held = newest.get(file);
    if (held === undefined) {
      gap("no re-check answered it");
      continue;
    }
    const { entry, answer } = held;
    if (Date.parse(entry.enqueued_at) < edit.at) {
      gap("it was edited after its last re-check");
      continue;
    }
    if (answer === null) {
      // Not a reason Stop prints: the answer rides the next hook event.
      gap("its re-check is still running", true);
      continue;
    }
    // An answer queued in place of the probe that the binary refused is not
    // stated, as the probe's refusal was not recorded (R46.5).
    if (answer.instead_of_probe && answer.result?.error) {
      coverage.files -= 1;
      continue;
    }
    // An answer that answered the edit counts here as any answer does,
    // flagged or not (R51.1); one that did not is a gap below.
    const covered = () => coverage.covered.push(answer);
    const result = answer.result;
    if (answer.state !== "answered" || result === undefined) {
      gap(answer.failure ?? "the re-check gave no answer");
      continue;
    }
    if (result.error) {
      gap(result.message ?? result.error);
      continue;
    }
    if (readsNothing(result)) {
      covered();
      continue;
    }
    // A linked worktree file whose re-read was skipped (a recorded miss, or another worktree re-reading): the
    // compiler engine checks it, Stop states nothing from it and queues no whole-change check for it (#5038 T4).
    if (worktreeSkipped(file, result)) {
      coverage.files -= 1;
      continue;
    }
    if (!answersTheEdit(result)) {
      gap(result.recheck?.reason ?? "no re-check of it ran");
      continue;
    }
    const stale = result.recheck?.scope?.stale ?? [];
    if (stale.length > 0) {
      gap(staleClause(stale, "it"));
      continue;
    }
    covered();
  }
  return coverage;
}

export function stopAnswers(session: string, options: StopOptions = {}): StopResult {
  const clock = options.now ?? Date.now;
  const ensure = options.ensure ?? ((root: string) => ensureRunner(root));
  const home = options.home;

  // A runner that died holding the queue would leave every entry unanswered:
  // start one. A queued `check --changed` needs one too.
  for (const root of new Set(pendingFor(session, home).map((entry) => entry.root))) {
    try {
      ensure(root);
    } catch (error) {
      log("could not restart the re-check runner", String(error));
    }
  }
  const { own: delivered, adopted, early } = collect(session, home, clock(), ensure);
  // A break held back for the whole-change check (`withoutStaleCopyBreaks`) has that check queued.
  for (const answer of [...delivered, ...adopted]) {
    if (confirmAnswer(answer, home, clock()).held > 0) owedWholeChange(answer.session, answer.root, answer.file, clock(), home, ensure);
  }

  // The session's check, per workspace with an edit Stop has not yet spoken
  // about. A clean `check --changed` the agent ran since that edit already
  // said it: the per-answer lines below then speak as before.
  const record = readSession(session, home);
  const roots = new Set(Object.values(record.files).map((edit) => edit.root));
  const statedLines = new Map<string, string>();
  const folded = new Set<string>();
  const gapped = new Set<string>();
  for (const root of roots) {
    const upTo = record.edited[root] ?? 0;
    if ((record.stated[root] ?? -1) >= upTo) continue;
    if (checkedSinceLastEdit(session, root, home)) continue;
    const coverage = sessionCoverage(session, root, home, clock());
    if (coverage.files === 0) continue;
    // A re-check still running is neither a finding nor a named clean result:
    // Stop says nothing about it, and its answer rides the agent's next hook
    // event (late.ts). The change is recorded as waiting, not stated: that
    // event prints nothing for an answer that ran out of time, so a later Stop
    // must still name it.
    const named = coverage.gaps.filter((gap) => gap.running !== true);
    if (named.length === 0 && coverage.gaps.length > 0) {
      markWaiting(session, root, coverage.upTo, home);
      continue;
    }
    // Everything a waiting Stop saw running is covered now: its answer was
    // delivered by a carrier, so it is stated silently, as before.
    if (coverage.gaps.length === 0 && (record.waiting[root] ?? -1) >= upTo) {
      markStated(session, root, coverage.upTo, false, home);
      continue;
    }
    if (coverage.gaps.length === 0) {
      // An answer queued in place of the probe prints its own lines below, as
      // the probe's would have: its problems are counted here, not listed.
      const fresh = delivered
        .filter((answer) => answer.root === root && !isChanged(answer) && !answer.instead_of_probe && answer.result !== undefined)
        .map((answer) => ({ result: confirmAnswer(answer, home).answer.result!, where: answer.relative }));
      // One early break counts once however many files' early answers list it (#4900).
      const counted = new Set<string>();
      const said = sessionCheckedLines(
        coverage.covered.map((answer) => ({ result: answer.result ? stated(answer, counted, clock(), home) : answer.result!, where: answer.relative })),
        fresh,
      );
      // A clean or not-checked line names a set of operations: once per set.
      if (said.text !== "" && (said.key === null || !wasSaid(session, root, said.key, home))) {
        statedLines.set(root, said.text);
        if (said.key !== null) markSaid(session, root, said.key, home);
      }
      for (const answer of delivered) {
        if (answer.root === root && !isChanged(answer) && !answer.instead_of_probe) folded.add(answer.seq);
      }
      markStated(session, root, coverage.upTo, true, home);
      continue;
    }
    const queued = enqueueChanged(root, session, clock(), { home, named: coverage.gaps.map((gap) => gap.file) });
    if (queued === null) {
      log("could not queue check --changed for", root);
      continue;
    }
    try {
      ensure(root);
    } catch (error) {
      log("could not start the re-check runner", String(error));
    }
    gapped.add(root);
    // An answer whose only news is the gap says nothing more.
    for (const answer of delivered) {
      if (answer.root === root && !isChanged(answer) && !hasFindings(answer)) folded.add(answer.seq);
    }
    // The queued check is not waited for, and a gap is neither a finding nor
    // a named clean result: Stop says nothing. The check's problem, if any,
    // comes with the agent's next hook event; a clean answer prints nothing.
    markStated(session, root, coverage.upTo, false, home);
  }

  const lines: HookPart[] = [...statedLines.values(), ...early];
  // A whole-change check speaks through the one reader the carriers use: a
  // problem; a clean run prints nothing.
  for (const answer of delivered) {
    if (!isChanged(answer)) continue;
    const text = changedLine(session, answer, home);
    if (text) lines.push(text);
  }
  const rest = delivered.filter((answer) => !isChanged(answer) && !folded.has(answer.seq));
  if (rest.some(actionable)) {
    for (const answer of rest) {
      // Queued in place of the probe: printed whole, as the next carrier
      // would have printed it (R46.2).
      if (answer.instead_of_probe) {
        lines.push(...deliverOne(session, answer, home));
        continue;
      }
      const text = render(answer, home);
      if (text) lines.push(text);
    }
  }

  // An ended sub-agent's findings skip the session's check above: its files
  // are not this session's edits (#3965), so they are neither "this session
  // edited" nor folded into the clean line.
  for (const answer of adopted) {
    const text = adoptedLine(answer, home);
    if (text) lines.push(text);
  }

  return { lines };
}
