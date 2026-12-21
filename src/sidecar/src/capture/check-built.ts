/**
 * A receiving type that no JSON body can be (carrick#5801).
 *
 * A JSON body is data: parsing one never makes a function. So when the type a
 * side reads requires a method the sent type lacks, that type is not the body.
 * It is an object some code built from the body: an SDK's page class, made
 * from the `{ data, pagination }` the route answers and holding the helpers
 * that fetch the next page, or a request class a framework builds from the
 * JSON it was sent. What the body itself must be is not in the type, so a
 * mismatch against it is no break: the pair is unverifiable.
 *
 * Kept narrow on purpose:
 * - HTTP and GraphQL only, the protocols whose body is JSON;
 * - the root of the receiving type only, so a nested `Date` the consumer
 *   expects where the wire carries a string stays the break it is;
 * - a member the default library declares never counts, so an array or a
 *   `Response` read where a body object is sent stays a mismatch;
 * - required members only, and only ones the sent type does not have at all.
 *
 * Read in the probe program, over the two types the decisive assignment
 * compared. Seam: this bundle only.
 */

import type { ProbePlan } from './check-probe.js';
import { comparedTypes } from './check-fields.js';
import { memberPath } from './member-name.js';
import type { Asks, ProbeProgram, ReadNode, ReadType, TypeReader } from './type-reader.js';

/** The first such member of each plan's receiving type, by pair id. */
export function pairBuiltReceivers(opened: ProbeProgram | undefined, plans: ProbePlan[]): Map<string, string> {
  const results = new Map<string, string>();
  if (!opened) return results;
  const findings = opened.walkEach(plans, function* (plan) {
    if (plan.spec.protocol !== 'http' && plan.spec.protocol !== 'graphql') return undefined;
    const pair = yield* comparedTypes(opened, plan);
    return pair && (yield* builtMember(pair.compared, pair.expected.type, pair.expected.at, opened.types));
  });
  plans.forEach((plan, i) => {
    const member = findings[i];
    if (member !== undefined) results.set(plan.pairId, member);
  });
  return results;
}

/**
 * The path of the first required, callable member of `expected`'s root that
 * the default library does not declare and `sent` has no member of that name
 * for; `undefined` when there is none.
 */
export function* builtMember(
  sent: ReadType,
  expected: ReadType,
  at: ReadNode,
  types: TypeReader
): Asks<string | undefined> {
  const root = yield* types.nonNullable(expected);
  const sentNames = new Set((yield* types.properties(sent)).map((member) => member.name));
  const found: string[] = [];
  for (const member of yield* types.properties(root)) {
    if (types.isOptional(member) || sentNames.has(member.name)) continue;
    if (yield* types.declaredInDefaultLibrary(member)) continue;
    const memberType = yield* types.nonNullable(yield* types.typeOf(member, at));
    if ((yield* types.returnTypes(memberType)).length === 0) continue;
    found.push(yield* memberPath('', member, types));
  }
  return found.sort()[0];
}
