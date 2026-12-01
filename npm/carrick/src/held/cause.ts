// carrick#5246: the line that caused a break. The compiler already said which field of a route's reply
// does not fit (`fieldPath`); here it is asked where that field is written. The check's send carries a probe
// callback that reads the field off the reply value (`probeOverlay`), and the compiler's definition lookup on
// it answers with the place the field is declared or assigned. A missing field has no such place: the lookup
// is for the type of its parent, the object that lacks it.
//
// Only an answer that names exactly one place, whose text is the field's own name (or, for a shorthand
// property, the variable that holds it), becomes a cause. Everything else (a computed key, two declarations,
// a whole-type mismatch, a place in the compiler's own library) gives none, and the route's own line stays
// the only mark. Pure over an engine's `locate`: the daemon's runtime maps the places onto real files.

import type { HeldLine } from "./daemon.ts";
import type { Engine, Place } from "./engine.ts";
import { fieldPath } from "./early.ts";
import { probeExpr, type ProbeOverlay } from "./place.ts";

export type Cause = NonNullable<HeldLine["cause"]>;

/** The most lookups (shorthand hops included) for the breaks of one file. */
export const MAX_LOOKUPS = 10;
/** The longest all lookups of one answer may take together. */
export const CAUSE_BUDGET_MS = 250;

/** What to probe for one break: the expression to read, which lookup to make, and the field it is about. */
export type Plan = { expr: string; parts: string[]; field: string; missing: boolean };

/** The probe for a break's message, or null when it has no field path, or a segment is no plain name. */
export function probePlan(message: string): Plan | null {
  const found = fieldPath(message);
  if (found === null || found.path.length === 0) return null;
  const parts = found.missing ? found.path.slice(0, -1) : found.path;
  const expr = probeExpr(parts);
  return expr === null ? null : { expr, parts, field: found.path[found.path.length - 1]!, missing: found.missing };
}

/** A place the compiler named, on real files and the plain text: what `Place` becomes once mapped, or null when it cannot be one. */
export type Spot = {
  path: string;
  /** 1-based. */
  line: number;
  /** UTF-16 columns on `line`; `end` is the range's end, or the line's end when the range runs on. */
  start: number;
  end: number;
  /** The text of the range, and the rest of its line after it. */
  text: string;
  after: string;
};

export type CauseAsk = {
  locate: NonNullable<Engine["locate"]>;
  /** The file the probe text is set as. */
  file: string;
  probe: ProbeOverlay;
  /** A position in the probe's text. */
  positionAt: (offset: number) => { line: number; character: number };
  spot: (place: Place) => Spot | null;
  /** When the answer's lookups must stop (`Date.now()`). */
  deadline: number;
};

const unquoted = (text: string): string => text.replace(/^(["'`])(.*)\1$/s, "$2").trim();
const sameStart = (a: Place, b: Place): boolean =>
  a.file === b.file && a.range.start.line === b.range.start.line && a.range.start.character === b.range.start.character;
/** A property written as its variable's name alone: `{ total }`, `{ total, other }`. */
const SHORTHAND_AFTER = /^\s*(?:[,}]|$)/;

/** The cause of each planned check, by its key; a check with none is left out. */
export async function causesOf(ask: CauseAsk, plans: Map<string, Plan>): Promise<Map<string, Cause>> {
  const out = new Map<string, Cause>();
  let lookups = 0;
  /** One lookup, or null when the budget is spent or the compiler did not answer in time. */
  const lookup = async (file: string, at: { line: number; character: number }, kind: "definition" | "typeDefinition"): Promise<Place[] | null> => {
    const left = ask.deadline - Date.now();
    if (lookups >= MAX_LOOKUPS || left <= 0) return null;
    lookups += 1;
    let timer: ReturnType<typeof setTimeout> | undefined;
    try {
      return await Promise.race([
        ask.locate(file, at, kind),
        new Promise<null>((resolve) => {
          timer = setTimeout(() => resolve(null), left);
        }),
      ]);
    } finally {
      clearTimeout(timer);
    }
  };
  for (const [k, plan] of plans) {
    const start = ask.probe.probes.get(k);
    if (start === undefined) continue;
    const offset = plan.parts.length === 0 ? start : start + plan.expr.length - plan.parts[plan.parts.length - 1]!.length;
    const places = await lookup(ask.file, ask.positionAt(offset), plan.missing ? "typeDefinition" : "definition");
    // The compiler names more than one place (two declarations of a field): no guess at which.
    if (places === null || places.length !== 1) continue;
    const spot = ask.spot(places[0]!);
    if (spot === null) continue;
    if (plan.missing) {
      out.set(k, { path: spot.path, line: spot.line, start: spot.start, end: spot.end, field: plan.field, kind: "object" });
      continue;
    }
    // A name that is not the field's own (a computed key, a stale answer) is no cause.
    if (unquoted(spot.text) !== plan.field) continue;
    if (!SHORTHAND_AFTER.test(spot.after)) {
      out.set(k, { path: spot.path, line: spot.line, start: spot.start, end: spot.end, field: plan.field, kind: "field" });
      continue;
    }
    // A shorthand property: one more lookup, one character into the name, ends at the variable. The spot asked is dropped.
    const first = places[0]!;
    const hop = await lookup(first.file, { line: first.range.start.line, character: first.range.start.character + 1 }, "definition");
    const rest = hop?.filter((place) => !sameStart(place, first)) ?? [];
    if (rest.length !== 1) continue;
    const variable = ask.spot(rest[0]!);
    if (variable === null || unquoted(variable.text) !== plan.field) continue;
    out.set(k, { path: variable.path, line: variable.line, start: variable.start, end: variable.end, field: plan.field, kind: "variable" });
  }
  return out;
}
