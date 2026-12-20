/**
 * A sent union whose members the expected type takes only in part, where the
 * rest fail by nothing but the compiler's weak-type check (carrick#1995).
 *
 * A handler that answers a different body per branch (an action that switches
 * on a field of the request) publishes the union of those bodies. A caller of
 * one branch reads the response with a type whose every field is optional. The
 * compiler then rejects each member that shares no field with that type
 * (TS2559, "has no properties in common"): a type whose every property is
 * optional is a "weak type", and the check exists to catch a misspelt property
 * bag. It is not a soundness rule. At runtime every member satisfies a type
 * whose reads all allow absence, and the call only ever receives the body of
 * the branch it asked for, which the types do not say.
 *
 * So the pair is neither compatible nor incompatible: the judge cannot say
 * which member the call receives. Kept narrow on purpose:
 * - the sent type must be a union with at least one member that assigns;
 * - the expected type must be one object type whose every property is
 *   optional, with no index or call signatures;
 * - every member that does not assign must be an object with properties, none
 *   of which the expected type names.
 * A sent type that is not a union and shares no field with a weak expected
 * type is the misspelling the check exists for, and stays a mismatch.
 *
 * Read in the probe program, over the two types the decisive assignment
 * compared, with the compiler's own relation. Seam: this bundle only.
 */

import type { ProbePlan } from './check-probe.js';
import { comparedTypes } from './check-fields.js';
import type { Asks, ProbeProgram, ReadType, TypeReader } from './type-reader.js';

export interface DispatchUnion {
  /** Members of the sent union. */
  members: number;
  /** Members the expected type takes. */
  agreeing: number;
}

/** The finding for every plan whose compared types have this shape, by pair id. */
export function pairDispatchUnions(
  opened: ProbeProgram | undefined,
  plans: ProbePlan[]
): Map<string, DispatchUnion> {
  const results = new Map<string, DispatchUnion>();
  if (!opened) return results;
  const findings = opened.walkEach(plans, function* (plan) {
    const pair = yield* comparedTypes(opened, plan);
    return pair && (yield* dispatchUnion(pair.compared, pair.expected.type, opened.types));
  });
  plans.forEach((plan, i) => {
    const finding = findings[i];
    if (finding) results.set(plan.pairId, finding);
  });
  return results;
}

/** The shape above for one compared pair, or `undefined` when it does not hold. */
export function* dispatchUnion(
  sent: ReadType,
  expected: ReadType,
  types: TypeReader
): Asks<DispatchUnion | undefined> {
  if (!(sent.flags & types.flags.Union)) return undefined;
  const names = yield* weakPropertyNames(expected, types);
  if (!names) return undefined;
  const members = yield* types.partsOf(sent);
  let agreeing = 0;
  for (const member of members) {
    if (yield* types.isAssignableTo(member, expected)) {
      agreeing += 1;
      continue;
    }
    if (!(yield* sharesNoProperty(member, names, types))) return undefined;
  }
  if (agreeing === 0 || agreeing === members.length) return undefined;
  return { members: members.length, agreeing };
}

/**
 * The property names of a weak object type: one object type, at least one
 * property, every property optional, no index signature and no call or
 * construct signature. `undefined` for any other type.
 */
function* weakPropertyNames(type: ReadType, types: TypeReader): Asks<Set<string> | undefined> {
  if (!(type.flags & types.flags.Object)) return undefined;
  if ((yield* types.returnTypes(type)).length > 0 || (yield* types.indexInfos(type)).length > 0) return undefined;
  const properties = yield* types.properties(type);
  if (properties.length === 0) return undefined;
  if (!properties.every((property) => types.isOptional(property))) return undefined;
  return new Set(properties.map((property) => property.name));
}

/** Whether `member` is an object with properties, none of them in `names`. */
function* sharesNoProperty(
  member: ReadType,
  names: Set<string>,
  types: TypeReader
): Asks<boolean> {
  if (!(member.flags & types.flags.Object)) return false;
  const properties = yield* types.properties(member);
  return properties.length > 0 && properties.every((property) => !names.has(property.name));
}
