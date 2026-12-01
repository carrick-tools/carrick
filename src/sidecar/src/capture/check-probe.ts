/**
 * Probe generation for the v2 check phase ("tsc as the judge").
 *
 * One probe file per matched pair. The probe is a value-level assignment in
 * the data-flow direction, guarded by six top/bottom-type gates on BOTH sides
 * (IsAny/IsUnknown/IsNever). Value-level (not `[X] extends [Y]`) because the
 * conditional-type relation diverges around `any`, and because the compiler's
 * elaborated assignment error is the user-facing mismatch report.
 *
 * An `http` pair carries a SECOND assignment of the same value in the form JSON
 * puts on the wire, and that one decides the bucket (see `wireAssignmentLine`):
 * a payload is serialised before it travels, so the declared types are not what
 * meet each other. Both questions go to the same judge; nothing here decides a
 * verdict.
 *
 * GraphQL pairs additionally unwrap the producer's resolver-return ENVELOPE
 * before the assignment (see the `graphql` branch in `buildProbe`): a GraphQL
 * producer's captured type is the resolver function's return type with
 * transport layers (Promise / async-iterator) already peeled at inference
 * time, which for wrapper-returning resolvers is a single-payload envelope
 * (`{ data: Order; errors: string[] }`) — not the SDL field payload the
 * consumer's selection set reads. The v1 checker unwrapped this structurally
 * at compare time (ts_check type-checker `unwrapGraphqlPayload`, deleted in
 * WP8); the type-level port here is its v2-native equivalent.
 *
 * GraphQL pairs also read the consumer's `__typename` as optional, at any depth
 * (carrick#1759): the server adds that meta-field to every object a selection
 * asks for, so a resolver's return type never states it, while a consumer type
 * generated from a document that selects it declares it required.
 *
 * Seam: node builtins + `typescript` + this bundle only. No imports needed here.
 */

import type {
  CheckPairEndpoint,
  CheckPairSpec,
  GraphqlTypes,
  ProbeProtocol,
  ProbeTypeKind,
  WireFacts,
  WireFormat,
} from './api.js';
import {
  GRAPHQL_SCALAR_REJECTS,
  GRAPHQL_SCALAR_SENT,
  graphqlReachableFields,
  graphqlRootLeaf,
} from './graphql-leaves.js';

/** Which pair endpoint supplies the `sent` value / the `expected` binding. */
export type Side = 'producer' | 'consumer';

export interface Direction {
  sent: Side;
  expected: Side;
}

/**
 * The direction table, keyed on (protocol, type_kind) — one place. Structurally
 * fixes the confirmed HTTP request-body inversion (data flows consumer ->
 * producer for request bodies, so the check is consumer <= producer).
 *
 *  | protocol       | type_kind | sent     | expected |
 *  | http, graphql  | response  | producer | consumer |
 *  | http           | request   | consumer | producer |
 *  | socket, pubsub | both      | consumer | producer |
 */
export function directionFor(
  protocol: ProbeProtocol,
  typeKind: ProbeTypeKind
): Direction {
  if (protocol === 'socket' || protocol === 'pubsub') {
    return { sent: 'consumer', expected: 'producer' };
  }
  if (protocol === 'http' && typeKind === 'request') {
    return { sent: 'consumer', expected: 'producer' };
  }
  // http/graphql response, and any other (http, graphql) shape.
  return { sent: 'producer', expected: 'consumer' };
}

/**
 * The form a payload travels in: the one rule the judge and the stored type
 * text both read (carrick-cloud#3503, carrick#4275). Only the SENDING side
 * (`directionFor`'s `sent`) is ever transformed, because that is where
 * serialisation happens:
 *
 *  - `http`: a body is serialised with `JSON.stringify`, which writes a
 *    value's `toJSON()` result, so the producer of a response and the
 *    consumer of a request body send their JSON form;
 *  - `graphql` response: the server sends each leaf through its scalar's
 *    `serialize`, so a resolver's `Date` reaches the client as a string. With
 *    the producer's SDL types and the root field the response answers
 *    (`facts.graphql`, carrick#4403) a built-in scalar leaf is compared in the
 *    type its scalar sends (`'graphql_scalars'`); without them, and for a
 *    custom scalar or an enum, in the JSON form. The request (variables) is
 *    read by the server as declared;
 *  - socket and pub/sub payloads stay declared until the codec each library
 *    uses is a known fact: the codec belongs to the client, not the protocol;
 *  - an RPC procedure (tRPC and similar) travels in its router's
 *    transformer's form, either side: JSON with none, the declared `Date`
 *    with one that revives it (superjson). Until the transformer is a known
 *    fact the form is `'unknown'` (carrick#4402): the stored text prints it
 *    as declared, and the judge abstains where the two readings disagree.
 */
export function wireFormFor(
  protocol: ProbeProtocol,
  typeKind: ProbeTypeKind,
  side: Side,
  facts: WireFacts = {}
): WireFormat {
  if (directionFor(protocol, typeKind).sent !== side) return 'declared';
  if (facts.procedure) return 'unknown';
  if (protocol === 'http') return 'json';
  if (protocol === 'graphql' && typeKind === 'response') {
    const graphql = facts.graphql;
    return graphql !== undefined && graphqlRootLeaf(graphql.types, graphql.root) !== undefined
      ? 'graphql_scalars'
      : 'json';
  }
  return 'declared';
}

/** Deterministic FNV-1a (32-bit) over the pair's stable key. Never a path. */
export function fnv1a(input: string): string {
  let hash = 0x811c9dc5;
  for (let i = 0; i < input.length; i++) {
    hash ^= input.charCodeAt(i);
    // hash *= 16777619, kept in 32-bit unsigned range.
    hash = Math.imul(hash, 0x01000193) >>> 0;
  }
  return hash.toString(16).padStart(8, '0');
}

/** The pair ID is derived from the pair's semantic identity, not the workspace
 * path, so it is byte-stable across runs. */
export function pairId(spec: CheckPairSpec): string {
  const key = [
    spec.protocol,
    spec.type_kind,
    spec.producer.service_name,
    spec.producer.alias,
    spec.consumer.service_name,
    spec.consumer.alias,
    spec.pair_key,
  ].join('|');
  return fnv1a(key);
}

/** Names each gate line so a TS2344 can be attributed to a specific side+kind. */
export type GateName =
  | 'sent:any'
  | 'sent:unknown'
  | 'sent:never'
  | 'sent:void'
  | 'sent:form'
  | 'sent:bytes'
  | 'sent:wire_form'
  | 'expected:any'
  | 'expected:unknown'
  | 'expected:never'
  | 'expected:void'
  | 'expected:bytes'
  | 'sent:envelope'
  | 'expected:envelope';

export interface ProbePlan {
  pairId: string;
  spec: CheckPairSpec;
  /** Probe file basename, e.g. pair_1a2b3c4d.ts */
  fileName: string;
  /** Which endpoint is sent vs expected (resolved via the direction table). */
  direction: Direction;
  sentEndpoint: CheckPairEndpoint;
  expectedEndpoint: CheckPairEndpoint;
  /** Generated probe source. */
  source: string;
  /** Lines the surface imports sit on (1-based). Errors here => unverifiable. */
  importLines: number[];
  /** 1-based line -> gate name. TS2344 here => baked-any / unverifiable. */
  gateLines: Map<number, GateName>;
  /** 1-based line of the value-level assignment of the DECLARED sent type. */
  assignmentLine: number;
  /**
   * 1-based line of the second assignment, which sends the same value in the
   * form JSON puts on the wire (carrick-tools/carrick-cloud#1119). Present for
   * `http` pairs, whose payload is serialised; absent for every other
   * protocol, where the declared form is what travels.
   *
   * This is the DECISIVE line when present: the comparand short-circuits to
   * the declared type whenever that already assigns, so an error here means
   * the shapes disagree in both forms, and no error here means they agree in
   * the form that actually travels.
   */
  wireAssignmentLine?: number;
  /**
   * 1-based line where the second reading of the sent side starts
   * (carrick#1538): the import of the producer's UNWIDENED alias, its
   * top-type gates and one more assignment, all after every other line, so no
   * line above it moves. Present only when the caller named that alias.
   *
   * Nothing from this line on is an import line, a gate line or an assignment
   * line of the plan. The classifier reads these lines for one question only:
   * whether a mismatch on the published type holds for the type the handler
   * sends with no literal widened.
   */
  unwidenedFromLine?: number;
  /**
   * The GraphQL declared block (carrick#4726), present on a scalar-form probe
   * only: its first line, after the wire line, and its assignment, which sends
   * the wire type with the fields the root record lacks or converts in the
   * type the served schema declares. When the wire line fails this line
   * decides; any other diagnostic from the line after `assignmentLine` (the
   * wire alias the fill is built on) to it means the fill was never judged.
   */
  declaredFromLine?: number;
  declaredAssignmentLine?: number;
  /**
   * The same assignment with every consumer key the table could not answer
   * (one the schema type does not declare: a fragment on a union member or an
   * interface implementation, an alias) as a type that assigns to nothing.
   * It fails where the declared line passed only through such a key.
   */
  declaredReadLine?: number;
}

/**
 * The surface export that carries a response alias's unwidened reading
 * (carrick#1516). The scanner names it when it asks the capture for one
 * (`unwidened_alias` in `src/engine/type_compat_v2.rs`); this is the same
 * name, read back.
 */
export function unwidenedAliasOf(alias: string): string {
  return `${alias}_Unwidened`;
}

/** The local name the probe imports the unwidened alias under. */
export const UNWIDENED_LOCAL_NAME = 'SentUnwidened';

/** The assignment line whose diagnostic decides the bucket. */
/**
 * The JSON wire transform as TypeScript declarations: `JsonWire<T>` is the
 * form `JSON.stringify` puts `T` on the wire in (a value with `toJSON()`
 * travels as what it returns), and `JsonWireSame<A, B>` says two forms are
 * mutually assignable. `prefix` namespaces the three names so the same
 * transform can be appended to a file that is not ours (the retype check,
 * carrick#1491) without colliding with anything the file declares. The probe
 * uses no prefix.
 *
 * `null` and `undefined` pass through before any other test. Without
 * `strictNullChecks` (the retype runs under the consumer's own options) both
 * are assignable to every type, so the `toJSON` test held for them and
 * `infer R` came back `unknown` (carrick#1514).
 *
 * The depth counts `toJSON()` hops only, never nesting (carrick#2058). A body
 * is mapped at every depth it has, a list's element at the list's own depth,
 * so a `Date` three lists down travels as a string like one at the top. The
 * mapped type is deferred, so a recursive type is expanded only as far as the
 * compiler's own comparison walks it. What the count bounds is a `toJSON()`
 * that returns a value with another `toJSON()`, which a type can do forever
 * (one that returns its own type), and which no depth of nesting reaches.
 */
export function jsonWireDeclarations(prefix: string): string[] {
  const depth = `${prefix}JsonWireDepth`;
  const wire = `${prefix}JsonWire`;
  const same = `${prefix}JsonWireSame`;
  return [
    `type ${depth} = [never, 0, 1, 2, 3, 4, 5, 6];`,
    `type ${wire}<T, D extends number = 6> = [D] extends [never] ? T : T extends null | undefined ? T : T extends { toJSON: (...args: any[]) => infer R } ? ${wire}<R, ${depth}[D]> : T extends (...args: any[]) => any ? T : T extends object ? { [K in keyof T]: ${wire}<T[K], D> } : T;`,
    `type ${same}<A, B> = [A] extends [B] ? ([B] extends [A] ? true : false) : false;`,
  ];
}

/**
 * The judge's decisive wire rule as a type expression: keep the declared
 * `sent` type whenever it already assigns to `expected` or serialising
 * changes nothing observable, else the wire form. `buildProbe` writes it at
 * every wire line, and the held check appends it, so the line and the PR
 * check answer "what travels" from this one text. `prefix` is the one
 * `jsonWireDeclarations` was given.
 */
export function jsonWireRule(sent: string, expected: string, prefix: string): string {
  return `[${sent}] extends [${expected}] ? ${sent} : (${prefix}JsonWireSame<${prefix}JsonWire<${sent}>, ${sent}> extends true ? ${sent} : ${prefix}JsonWire<${sent}>)`;
}

/**
 * The receiver-declared-void gate's helper: `void` or `undefined` is what a
 * call site that reads no body types its response as, and states no contract
 * (carrick#1162). `any` is excluded first, so an `any` side keeps its own
 * top-type reason. `prefix` namespaces the name, as for `jsonWireDeclarations`.
 */
export function voidReceiverDeclaration(prefix: string): string {
  return `type ${prefix}IsVoid<T> = 0 extends 1 & T ? false : [T] extends [never] ? false : [T] extends [void] ? true : false;`;
}

/**
 * The absent-body tolerance as a type expression over `sent` (carrick#2814):
 * a body the sender may omit (`T | undefined`, `T | void`) is compatible with
 * a receiver that requires none, which is one with no required member
 * (`{} extends expected`) that either admits absence itself or whose handler
 * works with nothing sent (`toleratesAbsence`, the capture record's
 * `absent_body_tolerated`).
 */
export function absentBodyRule(sent: string, expected: string, toleratesAbsence: boolean): string {
  const dropped = `Exclude<${sent}, undefined | void>`;
  const byHandler = toleratesAbsence ? dropped : sent;
  return `[Extract<${sent}, undefined | void>] extends [never] ? ${sent} : [{}] extends [${expected}] ? ([Extract<${expected}, undefined | void>] extends [never] ? ${byHandler} : ${dropped}) : ${sent}`;
}

/**
 * The top and bottom type tests the probe's six gates read: `IsAny<T>`,
 * `IsUnknown<T>` (`any` excluded first) and `IsNever<T>`. `prefix` namespaces
 * the names, as for `jsonWireDeclarations`; `buildProbe` writes them with
 * none. A held check that must stay silent on a top or bottom side reads them
 * from here, never from a copy.
 */
export function topTypeDeclarations(prefix: string): string[] {
  return [
    `type ${prefix}IsAny<T> = 0 extends 1 & T ? true : false;`,
    `type ${prefix}IsUnknown<T> = unknown extends T ? (0 extends 1 & T ? false : true) : false;`,
    `type ${prefix}IsNever<T> = [T] extends [never] ? true : false;`,
  ];
}

/**
 * Whether the absent-body tolerance (`absentBodyRule`) reads a pair: the
 * request direction of HTTP, and socket and pub/sub payloads (the subscriber
 * is `expected`). Never an HTTP response, and not a GraphQL request.
 */
export function absentBodyApplies(protocol: ProbeProtocol, typeKind: ProbeTypeKind): boolean {
  return (protocol === 'http' && typeKind === 'request') || protocol === 'socket' || protocol === 'pubsub';
}

/**
 * The form-body test the probe's `sent:form` gate reads (carrick#1162), as a
 * declaration; `buildProbe` writes it with no prefix, a held check with
 * `__carrick_`. One writer, so the two answer "is this a form body" alike.
 */
export function formBodyDeclaration(prefix: string): string {
  return `type ${prefix}IsFormBody<T> = 0 extends 1 & T ? false : [T] extends [never] ? false : [T] extends [FormData | URLSearchParams] ? true : false;`;
}

/**
 * The byte-body test the probe's `sent:bytes` and `expected:bytes` gates read
 * (carrick#1793), as a declaration; same prefix rule as `formBodyDeclaration`.
 */
export function byteBodyDeclaration(prefix: string): string {
  return `type ${prefix}IsByteBody<T> = 0 extends 1 & T ? false : [NonNullable<T>] extends [never] ? false : [NonNullable<T>] extends [Blob | ArrayBuffer | SharedArrayBuffer | ArrayBufferView | ReadableStream<any>] ? true : false;`;
}

/**
 * The judge's three tolerances, as the texts the probe is built from: the
 * literal-widened reading (`unwidened_alias_suffix`, the export suffix a stub
 * ships its unwidened response under, `unwidenedAliasOf`), and the other two
 * as declarations to append beside `jsonWireDeclarations` (same `prefix`):
 * `<p>IsVoid<T>` (a receiver declared void), `<p>AbsentBody<S, E>` (the absent
 * body dropped when the receiver admits absence) and `<p>AbsentBodyByHandler<S,
 * E>` (the same when the receiver's handler is marked to tolerate it). A
 * caller that checks a value against a declared type reads them from here,
 * never from a copy.
 */
export interface JudgeTolerances {
  unwidened_alias_suffix: string;
  declarations: string[];
}

export function judgeTolerances(prefix: string): JudgeTolerances {
  return {
    unwidened_alias_suffix: unwidenedAliasOf(''),
    declarations: [
      voidReceiverDeclaration(prefix),
      `type ${prefix}AbsentBody<S, E> = ${absentBodyRule('S', 'E', false)};`,
      `type ${prefix}AbsentBodyByHandler<S, E> = ${absentBodyRule('S', 'E', true)};`,
    ],
  };
}

/**
 * The probe's GraphQL leaf walk (carrick#4403), over the SDL types reachable
 * from the root field (`graphqlReachableFields`, which reads the table only
 * through `graphqlFieldLeaf`). `GqlLeafSent<C, F>` is the type the server
 * sends for a value `C` declared as `F`:
 *
 *  - `any` and `unknown` stay what they are, so a top type is never laundered
 *    into a scalar; non-null is read through; `null` and `undefined` stay;
 *  - a list maps its elements; a non-array under a list keeps the JSON form;
 *  - a built-in scalar is the type it sends (`GRAPHQL_SCALAR_SENT`), except
 *    at the root value (and a root list's elements, `Top`) where a value the
 *    serializer rejects (`GRAPHQL_SCALAR_REJECTS`: a string under `Boolean`, a
 *    boolean under `ID`) is kept as it is, so the comparison breaks. Below an
 *    object type a field resolver the probe does not read may convert it, so
 *    the rule stops there. Any other scalar, an enum and a field the table
 *    does not name are JSON;
 *  - an object type the table holds maps each field through its own leaf;
 *    a type reference it does not hold (an undeclared scalar) is JSON.
 *
 * Every test on `F` is wrapped (`[F] extends [...]`) so a missing leaf never
 * distributes to `never`. Needs `JsonWire`, `GqlDepth` and the comparand's
 * helpers declared before it.
 */
export function graphqlScalarDeclarations(
  reachable: Record<string, Record<string, unknown>>,
  rootLeaf: unknown
): string[] {
  const [sent, ...walk] = graphqlLeafWalkDeclarations('');
  return [
    sent,
    `type GqlTypes = ${JSON.stringify(reachable)};`,
    `type GqlRootLeaf = ${JSON.stringify(rootLeaf)};`,
    ...walk,
  ];
}

/**
 * The leaf walk's declarations without the two table lines, namespaced by
 * `prefix` as `jsonWireDeclarations` is: `<p>GqlScalarSent`, `<p>GqlTypeOf`,
 * `<p>GqlScalarRejects`, `<p>GqlFieldOf` and `<p>GqlLeafSent`. They read `<p>GqlTypes`, the service's
 * table, which the caller declares (once per file in the held check). The
 * probe's `GqlScalarSent` comes first, then the four walk lines.
 */
export function graphqlLeafWalkDeclarations(prefix: string): string[] {
  const p = prefix;
  const sent = Object.entries(GRAPHQL_SCALAR_SENT)
    .map(([name, type]) => `${name}: ${type}`)
    .join('; ');
  const rejects = Object.entries(GRAPHQL_SCALAR_REJECTS)
    .map(([name, type]) => `${name}: ${type}`)
    .join('; ');
  return [
    `type ${p}GqlScalarSent = { ${sent} };`,
    `type ${p}GqlScalarRejects = { ${rejects} };`,
    `type ${p}GqlTypeOf<F> = [F] extends [{ non_null: infer I }] ? ${p}GqlTypeOf<I> : [F] extends [{ type: infer T }] ? T : never;`,
    `type ${p}GqlFieldOf<T, K> = [T] extends [never] ? unknown : [T] extends [keyof ${p}GqlTypes] ? ([K] extends [keyof ${p}GqlTypes[T]] ? ${p}GqlTypes[T][K] : unknown) : unknown;`,
    `type ${p}GqlLeafSent<C, F, D extends number = 15, Top extends boolean = true> = [D] extends [never] ? ${p}JsonWire<C> : [unknown] extends [C] ? C : [F] extends [{ non_null: infer I }] ? ${p}GqlLeafSent<C, I, D, Top> : C extends null | undefined ? C : [F] extends [{ list: infer I }] ? (C extends readonly unknown[] ? { [K in keyof C]: ${p}GqlLeafSent<C[K], I, ${p}GqlDepth[D], Top> } : ${p}JsonWire<C>) : [F] extends [{ scalar: infer N }] ? (N extends keyof ${p}GqlScalarSent ? ([Top] extends [true] ? ([C] extends [${p}GqlScalarRejects[N & keyof ${p}GqlScalarRejects]] ? C : ${p}GqlScalarSent[N]) : ${p}GqlScalarSent[N]) : ${p}JsonWire<C>) : [F] extends [{ type: infer T }] ? ([T] extends [keyof ${p}GqlTypes] ? (C extends readonly unknown[] ? ${p}JsonWire<C> : C extends (...args: any[]) => any ? C : C extends object ? { [K in keyof C]: ${p}GqlLeafSent<C[K], ${p}GqlFieldOf<T, K>, ${p}GqlDepth[D], false> } : ${p}JsonWire<C>) : ${p}JsonWire<C>) : ${p}JsonWire<C>;`,
  ];
}

/**
 * The comparison helpers every GraphQL line reads, namespaced by `prefix`:
 * the envelope test (`<p>GqlPayloadOf`, `<p>GqlReadsOuter`), the `__typename`
 * relax (`<p>GqlTypenameOptional`) and the depth bound they share. Ten
 * declarations, in the order the probe writes them. The probe passes `''`,
 * the held check `__carrick_`, so both read one text.
 */
export function graphqlGenericDeclarations(prefix: string): string[] {
  const p = prefix;
  return [
    `type ${p}GqlObjLike<V> = [V] extends [readonly unknown[]] ? ([V] extends [readonly (infer E)[]] ? ([E] extends [readonly unknown[]] ? false : ([E] extends [object] ? true : false)) : false) : ([V] extends [object] ? true : false);`,
    `type ${p}GqlIsUnion<T, U = T> = [T extends unknown ? ([U] extends [T] ? false : true) : never] extends [false] ? false : true;`,
    `type ${p}GqlPayloadKeys<T> = { [K in keyof T]-?: [${p}GqlObjLike<T[K]>] extends [true] ? K : never }[keyof T];`,
    `type ${p}GqlSingleKey<K> = [K] extends [never] ? never : ([${p}GqlIsUnion<K>] extends [false] ? K : never);`,
    `type ${p}GqlPayloadOf<S> = [S] extends [readonly unknown[]] ? never : [${p}GqlIsUnion<S>] extends [true] ? never : [S] extends [object] ? ([${p}GqlSingleKey<${p}GqlPayloadKeys<S>>] extends [never] ? never : S[${p}GqlSingleKey<${p}GqlPayloadKeys<S>> & keyof S]) : never;`,
    `type ${p}GqlNames<T> = T extends object ? keyof T : never;`,
    `type ${p}GqlReadsOuter<S, E> = [Extract<Exclude<${p}GqlNames<S>, ${p}GqlNames<${p}GqlPayloadOf<S>>>, Exclude<${p}GqlNames<E>, '__typename'>>] extends [never] ? false : true;`,
    `type ${p}GqlDepth = [never, 0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15];`,
    `type ${p}GqlTypenameParts<T, D extends number> = { [K in keyof T as K extends '__typename' ? never : K]: ${p}GqlTypenameOptional<T[K], ${p}GqlDepth[D]> } & { [K in keyof T as K extends '__typename' ? K : never]?: T[K] };`,
    `type ${p}GqlTypenameOptional<T, D extends number = 16> = [D] extends [never] ? T : T extends (...args: any[]) => any ? T : T extends object ? ('__typename' extends keyof T ? { [K in keyof ${p}GqlTypenameParts<T, D>]: ${p}GqlTypenameParts<T, D>[K] } : { [K in keyof T]: ${p}GqlTypenameOptional<T[K], ${p}GqlDepth[D]> }) : T;`,
  ];
}

/**
 * The consumer's reading with `__typename` optional (carrick#1759): the
 * declared type itself whenever relaxing changes nothing observable.
 */
export function graphqlExpectedRule(expected: string, prefix: string): string {
  return `[${prefix}GqlTypenameOptional<${expected}>] extends [${expected}] ? ${expected} : ${prefix}GqlTypenameOptional<${expected}>`;
}

/**
 * The envelope unwrap: the payload under a single-payload envelope, else the
 * sent type. `relaxed` is the text of `graphqlExpectedRule`'s result, a name
 * in the probe and an application in the held check.
 */
export function graphqlComparandRule(
  sent: string,
  expected: string,
  relaxed: string,
  prefix: string
): string {
  const p = prefix;
  return `[${sent}] extends [${relaxed}] ? ${sent} : ([${p}GqlPayloadOf<${sent}>] extends [never] ? ${sent} : [${p}GqlReadsOuter<${sent}, ${expected}>] extends [true] ? ${sent} : ${p}GqlPayloadOf<${sent}>)`;
}

/**
 * The SDL leaf the comparand is declared as: the root's own, or, after an
 * envelope unwrap, the envelope field's when the SDL declares it.
 */
export function graphqlComparandLeafRule(
  sent: string,
  expected: string,
  relaxed: string,
  rootLeaf: string,
  prefix: string
): string {
  const p = prefix;
  const field = `${p}GqlFieldOf<${p}GqlTypeOf<${rootLeaf}>, ${p}GqlSingleKey<${p}GqlPayloadKeys<${sent}>>>`;
  return `[${sent}] extends [${relaxed}] ? ${rootLeaf} : ([${p}GqlPayloadOf<${sent}>] extends [never] ? ${rootLeaf} : [${p}GqlReadsOuter<${sent}, ${expected}>] extends [true] ? ${rootLeaf} : ([unknown] extends [${field}] ? ${rootLeaf} : ${field}))`;
}

/** The scalar form's wire line over the comparand (carrick#4403): each leaf as its scalar sends it. */
export function graphqlScalarWireRule(
  comparand: string,
  relaxed: string,
  leaf: string,
  prefix: string
): string {
  const p = prefix;
  return `[${comparand}] extends [${relaxed}] ? ${comparand} : (${p}JsonWireSame<${p}GqlLeafSent<${comparand}, ${leaf}>, ${comparand}> extends true ? ${comparand} : ${p}GqlLeafSent<${comparand}, ${leaf}>)`;
}

/**
 * The declared fill's helpers (carrick#1875 option 1, carrick#4726), namespaced
 * by `prefix`. They read `<p>GqlTypes`, `<p>GqlScalarSent`, `<p>GqlFieldOf`,
 * `<p>GqlDepth` and `<p>GqlNames`, so they follow the leaf walk's lines.
 *
 * A root resolver's record often lacks fields the schema declares (relations,
 * computed fields), or holds one as a generic JSON value or a primitive where
 * the schema declares an object type. Field resolvers the check does not read
 * supply or convert them. `GqlSdlFilled<C, F, E>` is the record `C` (declared
 * as `F`) with each such field replaced by `GqlSdlDeclared`, the type the
 * schema declares for it, read over the consumer's own reading `E`:
 *
 *  - non-null strips `null`, a nullable field adds `| null`, a list maps its
 *    elements;
 *  - a built-in scalar is the type it sends (`GqlScalarSent`); a custom
 *    scalar and a type the table does not hold are `any`, since the table
 *    holds no scalar's wire form. An enum is a string on the wire whose values
 *    the table does not hold (carrick#4747): where the consumer's reading can
 *    hold a string (`GqlStringy`: `string`, a literal or union with one, a
 *    template literal, a string enum, `any`/`unknown`, null ignored) it states
 *    no constraint (`any`);
 *    where it can never hold one (`number`, `boolean`, an object, an array, a
 *    numeric enum) the field is `string`, so the pair breaks. A literal union
 *    that misses a value is not told apart until the table carries values;
 *  - an object type maps each consumer key the schema type declares to its
 *    declared type. A key it does not declare (a union member's or an
 *    interface implementation's field read through a fragment, an alias) is
 *    `U`: `any` on the declared line, `GqlUnread` on the read line, so a pair
 *    that passes only through such a key is told apart from one the table
 *    answered. `__typename` is supplied by the server and is `any`. Whether a
 *    selection is declared at all is the selection reader's question
 *    (carrick#3201). A consumer that reads the field as a non-object gets
 *    `{}`, which assigns to no primitive and no array;
 *  - the depth bound gives `any`, and so does a field the consumer does not
 *    read, which it never compares.
 *
 * Rule G decides conversion: a field the record HAS is converted when the
 * schema types it as an object type (or a list of them, at any depth) and the
 * record's own type for it is a primitive or a generic JSON value. The JSON
 * value is read by its structure, on the whole field before any union splits:
 * it holds every JSON primitive, and an array of itself and a string-keyed
 * object of itself both assign to it. A field that is, or includes, an object
 * shape is compared field by field. The root record is never a field, so it
 * is never replaced whole. No branch yields `never`.
 */
export function graphqlDeclaredDeclarations(prefix: string): string[] {
  const p = prefix;
  return [
    `type ${p}GqlObjectLeaf<F> = [F] extends [{ non_null: infer I }] ? ${p}GqlObjectLeaf<I> : [F] extends [{ list: infer I }] ? ${p}GqlObjectLeaf<I> : [F] extends [{ type: infer T }] ? ([T] extends [keyof ${p}GqlTypes] ? true : false) : false;`,
    `type ${p}GqlJsonValueLike<X> = [string | number | boolean] extends [X] ? ([X[]] extends [X] ? ([{ [k: string]: X }] extends [X] ? true : false) : false) : false;`,
    `type ${p}GqlNotShape<X> = [X] extends [never] ? false : [X] extends [string | number | boolean | bigint] ? true : ${p}GqlJsonValueLike<X>;`,
    `type ${p}GqlConvertedField<C, F> = [unknown] extends [C] ? false : [${p}GqlObjectLeaf<F>] extends [true] ? ${p}GqlNotShape<Exclude<C, null | undefined>> : false;`,
    `type ${p}GqlAt<E, K> = E extends object ? (K extends keyof E ? E[K] : never) : never;`,
    `type ${p}GqlElemOf<E> = E extends readonly (infer X)[] ? X : never;`,
    `type ${p}GqlStringy<E> = [E] extends [never] ? true : [unknown] extends [E] ? true : [Extract<NonNullable<E>, string>] extends [never] ? false : true;`,
    `type ${p}GqlUnread = { readonly __carrick_unread: never };`,
    `type ${p}GqlSdlObject<E, T extends keyof ${p}GqlTypes, D extends number, U> = [E] extends [never] ? {} : E extends readonly unknown[] ? {} : E extends (...args: any[]) => any ? {} : E extends object ? { [K in keyof E]: K extends keyof ${p}GqlTypes[T] ? ${p}GqlSdlDeclared<E[K], ${p}GqlFieldOf<T, K>, U, ${p}GqlDepth[D]> : K extends '__typename' ? any : U } : {};`,
    `type ${p}GqlSdlInner<E, F, U, D extends number> = [F] extends [{ list: infer I }] ? ${p}GqlSdlDeclared<${p}GqlElemOf<E>, I, U, ${p}GqlDepth[D]>[] : [F] extends [{ enum: any }] ? ([${p}GqlStringy<E>] extends [true] ? any : string) : [F] extends [{ scalar: infer N }] ? (N extends keyof ${p}GqlScalarSent ? ${p}GqlScalarSent[N] : any) : [F] extends [{ type: infer T }] ? ([T] extends [keyof ${p}GqlTypes] ? ${p}GqlSdlObject<Exclude<E, null | undefined>, T, D, U> : any) : any;`,
    `type ${p}GqlSdlDeclared<E, F, U, D extends number = 15> = [D] extends [never] ? any : [E] extends [never] ? any : [unknown] extends [E] ? E : [F] extends [{ non_null: infer I }] ? ${p}GqlSdlInner<E, I, U, D> : ${p}GqlSdlInner<E, F, U, D> | null;`,
    `type ${p}GqlSdlFilled<C, F, E, U, D extends number = 15> = [D] extends [never] ? C : [unknown] extends [C] ? C : [F] extends [{ non_null: infer I }] ? ${p}GqlSdlFilled<C, I, E, U, D> : C extends null | undefined ? C : [F] extends [{ list: infer I }] ? (C extends readonly unknown[] ? { [K in keyof C]: ${p}GqlSdlFilled<C[K], I, ${p}GqlElemOf<E>, U, ${p}GqlDepth[D]> } : C) : [F] extends [{ type: infer T }] ? ([T] extends [keyof ${p}GqlTypes] ? (C extends readonly unknown[] ? C : C extends (...args: any[]) => any ? C : C extends object ? { [K in keyof C]: [${p}GqlConvertedField<C[K], ${p}GqlFieldOf<T, K>>] extends [true] ? ${p}GqlSdlDeclared<${p}GqlAt<E, K>, ${p}GqlFieldOf<T, K>, U, ${p}GqlDepth[D]> : ${p}GqlSdlFilled<C[K], ${p}GqlFieldOf<T, K>, ${p}GqlAt<E, K>, U, ${p}GqlDepth[D]> } & { [K in Exclude<keyof ${p}GqlTypes[T], keyof C> & ${p}GqlNames<E>]: ${p}GqlSdlDeclared<${p}GqlAt<E, K>, ${p}GqlFieldOf<T, K>, U, ${p}GqlDepth[D]> } : C) : C) : C;`,
  ];
}

/**
 * The declared line's sent type (carrick#4726): the scalar form's wire type
 * whenever that already assigns, else the wire type with the fields the
 * record lacks or converts in the type the schema declares
 * (`graphqlDeclaredDeclarations`). The short-circuit keeps every pair the wire
 * line passes exactly as it was. `wire` is the scalar form's wire type,
 * `relaxed` the consumer's reading, `leaf` the comparand's SDL leaf. The probe
 * and the held check write this one text.
 */
export function graphqlDeclaredRule(
  wire: string,
  relaxed: string,
  leaf: string,
  prefix: string,
  unread: 'any' | 'unread' = 'any'
): string {
  const u = unread === 'any' ? 'any' : `${prefix}GqlUnread`;
  return `[${wire}] extends [${relaxed}] ? ${wire} : ${prefix}GqlSdlFilled<${wire}, ${leaf}, ${relaxed}, ${u}>`;
}

export function decisiveAssignmentLine(plan: ProbePlan): number {
  return plan.wireAssignmentLine ?? plan.assignmentLine;
}

/**
 * Build one probe, recording the exact line of every gate and the assignment so
 * the classifier never depends on hard-coded offsets. `packageOf` maps a
 * service name to its workspace package specifier (e.g. `@carrick/orders`).
 *
 * `unwidenedAliasFor` answers, for the sending side, the surface export that
 * carries its unwidened reading, when its stub ships one: a producer's
 * response (carrick#1538) or a consumer's request body (carrick#2011). The
 * probe of an `http` pair then ends with a second assignment of that reading,
 * in the wire form. Without an answer the probe is what it always was, byte
 * for byte.
 *
 * `expectedToleratesAbsence` answers, for the receiving side, whether its
 * capture record marks a handler that works when no body is sent
 * (carrick#2814).
 */
export function buildProbe(
  spec: CheckPairSpec,
  packageOf: (serviceName: string) => string,
  unwidenedAliasFor?: (sent: CheckPairEndpoint) => string | undefined,
  expectedToleratesAbsence?: (expected: CheckPairEndpoint) => boolean,
  graphqlTypesOf?: (serviceName: string) => GraphqlTypes | undefined
): ProbePlan {
  const id = pairId(spec);
  const direction = directionFor(spec.protocol, spec.type_kind);
  const sentEndpoint = direction.sent === 'producer' ? spec.producer : spec.consumer;
  const expectedEndpoint =
    direction.expected === 'producer' ? spec.producer : spec.consumer;

  const sentPkg = packageOf(sentEndpoint.service_name);
  const expectedPkg = packageOf(expectedEndpoint.service_name);

  const lines: string[] = [];
  const importLines: number[] = [];
  const gateLines = new Map<number, GateName>();

  const push = (text: string): number => {
    lines.push(text);
    return lines.length; // 1-based line number just written
  };

  importLines.push(
    push(`import type { ${sentEndpoint.alias} as Sent } from '${sentPkg}';`)
  );
  importLines.push(
    push(`import type { ${expectedEndpoint.alias} as Expected } from '${expectedPkg}';`)
  );
  for (const line of topTypeDeclarations('')) push(line);
  push(`type Not<T extends boolean> = T extends true ? false : true;`);
  push(`type Assert<T extends true> = T;`);
  gateLines.set(push(`type _G_sent_any = Assert<Not<IsAny<Sent>>>;`), 'sent:any');
  gateLines.set(push(`type _G_sent_unknown = Assert<Not<IsUnknown<Sent>>>;`), 'sent:unknown');
  gateLines.set(push(`type _G_sent_never = Assert<Not<IsNever<Sent>>>;`), 'sent:never');
  gateLines.set(push(`type _G_expected_any = Assert<Not<IsAny<Expected>>>;`), 'expected:any');
  gateLines.set(
    push(`type _G_expected_unknown = Assert<Not<IsUnknown<Expected>>>;`),
    'expected:unknown'
  );
  gateLines.set(push(`type _G_expected_never = Assert<Not<IsNever<Expected>>>;`), 'expected:never');
  // carrick#1162: `void`/`undefined` is what a call site that reads no body
  // types its response as (a wrapper returning `Promise<void>`). It states no
  // contract, so no counterparty shape can be judged against it.
  // `any` is excluded first: `[any] extends [void]` holds, and an `any` side
  // must keep its own top-type reason, never read as "reads no body".
  push(voidReceiverDeclaration(''));
  gateLines.set(push(`type _G_sent_void = Assert<Not<IsVoid<Sent>>>;`), 'sent:void');
  gateLines.set(push(`type _G_expected_void = Assert<Not<IsVoid<Expected>>>;`), 'expected:void');
  // carrick#1162: a form-encoded request body (the platform `FormData` or
  // `URLSearchParams`) carries its fields as runtime appends, which no type
  // records, so a field-by-field comparison against a declared shape reads
  // every such body as missing all of its fields.
  if (spec.protocol === 'http' && spec.type_kind === 'request') {
    push(formBodyDeclaration(''));
    gateLines.set(push(`type _G_sent_form = Assert<Not<IsFormBody<Sent>>>;`), 'sent:form');
  }
  // carrick#1793: a body of bytes (a blob, a buffer, a typed array, a stream)
  // has no JSON shape. The wire carries the bytes whatever either side holds
  // them in, so a route sending a `Uint8Array` read with `.blob()` is not a
  // mismatch, and neither is the same route read as text. Either side, either
  // half: a file upload states no fields a declared body could be compared
  // with. Bytes that assign to bytes are not a contract either: the check
  // cannot read a file's content (carrick#1812). `null`/`undefined` are
  // dropped first, so `Blob | null` still gates, while a bare `null`,
  // `undefined` or `never` leaves nothing to test.
  if (spec.protocol === 'http') {
    push(byteBodyDeclaration(''));
    gateLines.set(push(`type _G_sent_bytes = Assert<Not<IsByteBody<Sent>>>;`), 'sent:bytes');
    gateLines.set(
      push(`type _G_expected_bytes = Assert<Not<IsByteBody<Expected>>>;`),
      'expected:bytes'
    );
  }
  // carrick#1979: a pub/sub subscriber is typed as the whole message (a routing
  // key naming the topic, a tag, the payload, the fields the wrapper stamps)
  // where a publisher is typed as the payload it passes in, or as a batch of
  // messages. A side "states the topic" when it is no array, no top or bottom
  // type, and every union member has a required member typed exactly as this
  // topic's literal. When exactly one side states it the two are different
  // levels of one message, and the shapes are not compared.
  //   - the array test comes first: a mapped type over an array maps its
  //     elements, so a batch would read as stating the topic;
  //   - `PsJudged` keeps both gates silent when either side is any, unknown,
  //     never or void, so a pair the decay gates decide gains no stray code.
  if (spec.protocol === 'pubsub' && spec.topic !== undefined) {
    push(`type PsTopic = ${JSON.stringify(spec.topic)};`);
    push(
      `type PsTopicKeys<T> = { [K in keyof T]-?: [T[K]] extends [PsTopic] ? ([PsTopic] extends [T[K]] ? K : never) : never }[keyof T];`
    );
    push(
      `type PsStatesTopic<T> = 0 extends 1 & T ? false : [T] extends [never] ? false : [T extends readonly unknown[] ? false : T extends object ? ([PsTopicKeys<T>] extends [never] ? false : true) : false] extends [true] ? true : false;`
    );
    push(
      `type PsJudged<T> = 0 extends 1 & T ? false : unknown extends T ? false : [T] extends [never] ? false : [T] extends [void] ? false : true;`
    );
    push(
      `type PsOnly<A, B> = [PsJudged<A>, PsJudged<B>, PsStatesTopic<A>, PsStatesTopic<B>] extends [true, true, true, false] ? true : false;`
    );
    gateLines.set(
      push(`type _G_sent_envelope = Assert<Not<PsOnly<Sent, Expected>>>;`),
      'sent:envelope'
    );
    gateLines.set(
      push(`type _G_expected_envelope = Assert<Not<PsOnly<Expected, Sent>>>;`),
      'expected:envelope'
    );
  }
  // carrick#2814: a body the sender may omit (`T | undefined`, `T | void`) is
  // compatible with a receiver that requires none. A receiver requires none
  // when its type has no required member (`{} extends Expected`) AND either
  // its type admits absence (`Expected` holds `undefined` or `void`), or its
  // handler works with nothing sent: the capture record says so
  // (`absent_body_tolerated`), from a handler that defaults the body or reads
  // it only through `?.` / `?? {}`. A handler that destructures or
  // dereferences the body throws on `undefined`, whatever its type says, so
  // without the mark the absent body keeps today's incompatible reading. When
  // it holds, the absent members are dropped from the sent side and what
  // remains is compared as before. The request direction of HTTP, and socket
  // and pub/sub payloads (the subscriber is `expected`); a GraphQL request is
  // not read this way.
  const absentBodyAllowed = absentBodyApplies(spec.protocol, spec.type_kind);
  const toleratesAbsence = expectedToleratesAbsence?.(expectedEndpoint) === true;
  const sentBodyType = (sent: string): string => absentBodyRule(sent, 'Expected', toleratesAbsence);
  if (absentBodyAllowed) push(`type SentBody = ${sentBodyType('Sent')};`);
  const sentBody = absentBodyAllowed ? 'SentBody' : 'Sent';
  push(`declare const sent: ${sentBody};`);

  const graphqlTypes = graphqlTypesOf?.(spec.producer.service_name);
  const graphqlFacts: WireFacts =
    graphqlTypes !== undefined && spec.graphql_root !== undefined
      ? { graphql: { types: graphqlTypes, root: spec.graphql_root } }
      : {};
  const wire = wireFormFor(spec.protocol, spec.type_kind, direction.sent, {
    procedure: spec.procedure,
    ...graphqlFacts,
  });
  let assignmentLine: number;
  let wireAssignmentLine: number | undefined;
  let declaredFromLine: number | undefined;
  let declaredAssignmentLine: number | undefined;
  let declaredReadLine: number | undefined;
  if (spec.protocol === 'graphql') {
    // GraphQL selection-set semantics (v1 `unwrapGraphqlPayload` parity): the
    // producer side (always `sent` for graphql — see the direction table) is
    // the resolver's return type. When that return is a single-payload
    // ENVELOPE — exactly one property whose type is payload-shaped (an
    // object, an array of objects, or a union of objects), every sibling a
    // scalar or scalar array (`errors: string[]`) — the consumer's selection
    // reads the payload, not the envelope, so the payload is the comparand.
    //
    // Fail-closed by construction:
    //   - `Sent` already assignable to `Expected` short-circuits to `Sent`
    //     (plain structural subset selection stays exactly as before);
    //   - zero payload-shaped properties (already-bare payloads of scalars)
    //     or several (ambiguous envelope, or a bare payload whose own fields
    //     include more than one object-shaped property) keep the whole type —
    //     the unwrap never fires on anything but an unambiguous envelope;
    //   - a consumer that names a field only the outer object has (not the
    //     payload under its one object-shaped property) reads that object, so
    //     it keeps the whole type (carrick#1764): a bare payload with one
    //     object-shaped property is not an envelope around it. A field both
    //     declare says nothing either way, and neither does `__typename`, which
    //     the server puts on every object (see below);
    //   - `GqlObjLike` can never select `any`/`unknown`/`never` (top/bottom
    //     types fail both its array and its object arm), and the comparand is
    //     re-gated below anyway — the v2 port of v1's comparand re-guard, so
    //     a payload decayed to a top type can never read compatible.
    //   - `GqlNames` is the field names a reading declares: the keys of every
    //     object member, so a nullable or union consumer names what each
    //     member names.
    // carrick#1759: the server supplies `__typename` on every object a
    // selection asks for, so the consumer's `__typename` is read as OPTIONAL,
    // at any depth. It keeps its declared type: a producer that states a
    // different one is still a mismatch, and tsc stays the judge of that.
    //
    //   - only an object that declares `__typename` is rebuilt, through one
    //     anonymous mapped type, so modifiers survive, the field walk sees an
    //     object root, and a headline prints its members, not a helper name;
    //   - arrays and tuples map homomorphically, so they stay arrays, and a
    //     function member is kept whole (a mapped function loses its call
    //     signature and would accept anything);
    //   - the depth bound ends the expansion; below it the consumer type is
    //     compared as declared, which can only keep a mismatch;
    //   - `GqlExpected` keeps the declared type whenever relaxing changes
    //     nothing observable, so a consumer with no `__typename` to relax is
    //     judged, and named in the headline, exactly as before.
    //
    // The envelope short-circuit below tests the RELAXED consumer: a consumer
    // that names only fields the payload shares would otherwise fail it on
    // `__typename` alone and unwrap onto that payload.
    for (const line of graphqlGenericDeclarations('')) push(line);
    push(`type GqlExpected = ${graphqlExpectedRule('Expected', '')};`);
    push(`type GqlComparand = ${graphqlComparandRule('Sent', 'Expected', 'GqlExpected', '')};`);
    gateLines.set(
      push(`type _G_comparand_any = Assert<Not<IsAny<GqlComparand>>>;`),
      'sent:any'
    );
    gateLines.set(
      push(`type _G_comparand_unknown = Assert<Not<IsUnknown<GqlComparand>>>;`),
      'sent:unknown'
    );
    gateLines.set(
      push(`type _G_comparand_never = Assert<Not<IsNever<GqlComparand>>>;`),
      'sent:never'
    );
    push(`declare const sentComparand: GqlComparand;`);
    assignmentLine = push(`const expected: GqlExpected = sentComparand;`);
    // The wire line over the comparand (carrick#4275): JSON applies after the
    // envelope unwrap, so the unwrap reads the declared shape and never meets
    // the transform. It mirrors `WireSent` below and keeps the comparand
    // whenever that already assigns. The const is `sentWire`, the name the
    // field report reads (`comparedTypes`).
    if (wire === 'json') {
      for (const line of jsonWireDeclarations('')) push(line);
      push(`type GqlWire = ${jsonWireRule('GqlComparand', 'GqlExpected', '')};`);
      push(`declare const sentWire: GqlWire;`);
      wireAssignmentLine = push(`const expectedWire: GqlExpected = sentWire;`);
    } else if (wire === 'graphql_scalars') {
      // carrick#4403: each leaf in the type its scalar sends, read from the
      // SDL from the root field down. The walk follows the producer's own
      // type, so it ends where that type ends; the depth bound backs it up.
      // A field the SDL does not name, a custom scalar and an enum keep the
      // JSON form; a leaf keeps the producer's own null and undefined.
      const { graphql } = graphqlFacts;
      const rootLeaf = graphqlRootLeaf(graphql!.types, graphql!.root)!;
      for (const line of jsonWireDeclarations('')) push(line);
      for (const line of graphqlScalarDeclarations(
        graphqlReachableFields(graphql!.types, rootLeaf),
        rootLeaf
      )) {
        push(line);
      }
      // After a single-payload unwrap the comparand is the payload: its leaf
      // is the envelope field's, when the SDL declares the envelope. When it
      // does not, the root leaf already describes the payload.
      push(
        `type GqlComparandLeaf = ${graphqlComparandLeafRule('Sent', 'Expected', 'GqlExpected', 'GqlRootLeaf', '')};`
      );
      push(
        `type GqlWire = ${graphqlScalarWireRule('GqlComparand', 'GqlExpected', 'GqlComparandLeaf', '')};`
      );
      push(`declare const sentWire: GqlWire;`);
      wireAssignmentLine = push(`const expectedWire: GqlExpected = sentWire;`);
      // carrick#4726: the declared line (`graphqlDeclaredRule`). Every line
      // sits after the wire line, so no line above it moves. When the wire
      // line fails, this line decides.
      const [firstDeclared, ...restDeclared] = graphqlDeclaredDeclarations('');
      declaredFromLine = push(firstDeclared);
      for (const line of restDeclared) push(line);
      push(`type GqlDeclared = ${graphqlDeclaredRule('GqlWire', 'GqlExpected', 'GqlComparandLeaf', '')};`);
      push(`declare const sentDeclared: GqlDeclared;`);
      declaredAssignmentLine = push(`const expectedDeclared: GqlExpected = sentDeclared;`);
      // The same fill with every key the table could not answer as a type
      // that assigns to nothing the consumer reads: it fails where the line
      // above passed only through such a key.
      push(`type GqlDeclaredRead = ${graphqlDeclaredRule('GqlWire', 'GqlExpected', 'GqlComparandLeaf', '', 'unread')};`);
      push(`declare const sentDeclaredRead: GqlDeclaredRead;`);
      declaredReadLine = push(`const expectedDeclaredRead: GqlExpected = sentDeclaredRead;`);
    }
  } else {
    assignmentLine = push(`const expected: Expected = sent;`);
  }

  // The JSON wire line (carrick-tools/carrick-cloud#1119). An `http` payload is
  // serialised before it travels, and `JSON.stringify` writes a value's
  // `toJSON()` RESULT: a producer's `Date` arrives at the consumer as the
  // string it serialises to, so comparing the DECLARED `Date` against a
  // correctly-declared `string` reports a drift that cannot happen. The
  // transform is applied to the SENT side in BOTH directions, which is where
  // serialisation happens: a consumer that sends a `Date` in a request body
  // likewise delivers a string, so a producer declaring `Date` there is a real
  // mismatch and stays one.
  //
  // `WireSent` short-circuits to the declared type when that already assigns,
  // so a pair that agrees as declared never instantiates the mapped type (no
  // cost, and no way for the transform to turn an agreeing pair into a
  // disagreeing one). tsc stays the judge of both forms.
  if (spec.protocol !== 'graphql' && wire === 'json') {
    // Keep the DECLARED type whenever serialising changes nothing observable,
    // so the compiler's headline still names the real surface alias (the probe
    // prints `Sent`, which the scrub rewrites) instead of expanding a mapped
    // type structurally. Only a pair whose payload really is transformed loses
    // that name — and there the declared name no longer describes what travels.
    for (const line of jsonWireDeclarations('')) push(line);
    push(`type WireSent = ${jsonWireRule(sentBody, 'Expected', '')};`);
    push(`declare const sentWire: WireSent;`);
    wireAssignmentLine = push(`const expectedWire: Expected = sentWire;`);
  }

  // The wire form is unknown (carrick#4402): an RPC procedure, whose router's
  // transformer decides what travels. The declared line stays decisive, and
  // the gate fires where the two readings disagree: the declared form fails
  // and the JSON form passes, so the verdict hangs on the transformer. Where
  // both pass or both fail, the declared line decides alone. No `sentWire`
  // const is declared, so the field report reads no wire form and the pair
  // carries no wire note.
  if (wire === 'unknown') {
    for (const line of jsonWireDeclarations('')) push(line);
    push(
      `type WireDecides = [${sentBody}] extends [Expected] ? false : [JsonWire<${sentBody}>] extends [Expected] ? true : false;`
    );
    gateLines.set(push(`type _G_sent_wire_form = Assert<Not<WireDecides>>;`), 'sent:wire_form');
  }

  // The unwidened reading (carrick#1538). A handler that returns
  // `cond ? 'a' : 'b'` publishes `string`, because a literal widens where it
  // is inferred, and a consumer that declares `'a' | 'b'` then mismatches a
  // response it reads correctly. The capture keeps the reading with no literal
  // widened beside the published alias, and it is assigned here a second time.
  //
  // Everything sits after the lines above, the import included, and none of it
  // is recorded as an import, gate or assignment line: a missing export, a top
  // type or a mismatch here says only that the second reading did not clear
  // the pair, and the verdict on the published type stands.
  //
  // Only an `http` pair gets one: a response the producer sends, or a request
  // body the consumer sends (carrick#2011), each judged on a decisive
  // assignment the second reading mirrors, here in the wire form. A GraphQL
  // pair compares an unwrapped comparand (above), which a plain assignment of
  // the reading would not mirror. Socket and pub/sub payloads are not read
  // again, and neither is a sending side whose wire form is unknown
  // (carrick#4402): it is judged in JSON form, which could clear the pair.
  let unwidenedFromLine: number | undefined;
  const sentUnwidenedAlias =
    spec.protocol === 'http' && wire === 'json' ? unwidenedAliasFor?.(sentEndpoint) : undefined;
  if (sentUnwidenedAlias !== undefined) {
    const local = UNWIDENED_LOCAL_NAME;
    unwidenedFromLine = push(
      `import type { ${sentUnwidenedAlias} as ${local} } from '${sentPkg}';`
    );
    push(`type _G_unwidened_any = Assert<Not<IsAny<${local}>>>;`);
    push(`type _G_unwidened_unknown = Assert<Not<IsUnknown<${local}>>>;`);
    push(`type _G_unwidened_never = Assert<Not<IsNever<${local}>>>;`);
    let unwidenedBody = local;
    if (absentBodyAllowed) {
      push(`type SentUnwidenedBody = ${sentBodyType(local)};`);
      unwidenedBody = 'SentUnwidenedBody';
    }
    push(`type WireSentUnwidened = ${jsonWireRule(unwidenedBody, 'Expected', '')};`);
    push(`declare const sentWireUnwidened: WireSentUnwidened;`);
    push(`const expectedWireUnwidened: Expected = sentWireUnwidened;`);
  }

  return {
    pairId: id,
    spec,
    fileName: `pair_${id}.ts`,
    direction,
    sentEndpoint,
    expectedEndpoint,
    source: lines.join('\n') + '\n',
    importLines,
    gateLines,
    assignmentLine,
    wireAssignmentLine,
    ...(declaredAssignmentLine === undefined
      ? {}
      : { declaredFromLine, declaredAssignmentLine, declaredReadLine }),
    ...(unwidenedFromLine === undefined ? {} : { unwidenedFromLine }),
  };
}
