/**
 * Wire contract for the v2 capture bundle ("tsc as the serializer").
 *
 * This file IS the seam (design doc: "seam, not split"): everything outside
 * src/sidecar/src/capture/ may import types from this file and the
 * `captureStub` entry point from ./index.js, and nothing else. Modules inside
 * capture/ import only node builtins, `typescript`, and each other. The
 * stdio `capture_v2` action is the only surface the Rust client sees.
 */

import type { ResultLabel } from './result-label.js';
import type TypeReasons from './type-reasons.json';

export type { ResultLabel };

/**
 * How the anchor was produced upstream (design-doc amendment 2). Recorded so
 * the fidelity metric separates anchor-recall loss from serialization loss.
 * (Named anchor_origin because `provenance` is taken by the op-level
 * producer-provenance fields in src/eval_output.rs.)
 */
export type AnchorOrigin =
  | 'llm-symbol'
  | 'deterministic-infer'
  | 'anchor-backfill'
  /** No type request reached capture for a manifest alias, so the driver sent
   * an `unknown` placeholder: the surface carries every alias the check will
   * probe, and the check's IsUnknown gate answers for it (cloud#1184). */
  | 'manifest-placeholder'
  /** A literal the scanner printed from a GraphQL schema and the operation's
   * document, for a call whose generated module is not on the scanned tree
   * (carrick#5500). */
  | 'graphql-schema'
  /** The type the scanner read at a place a model found for the side
   * (model-built index T3): a stated type. */
  | 'model-place';

/**
 * Serialization tier of a captured alias (design doc, Capture step 5):
 *  - emitted: compiler declaration emit of an addressable symbol (best)
 *  - node_builder: SymbolTracker-verified node-builder print of an anonymous
 *    inferred type
 *  - structural_fallback: the legacy hand-text tier. Two shapes share it:
 *    (a) literal anchors — the WP3 wiring of v1 inference/inline text into
 *    the surface (self-checked like any other alias, so decay is still
 *    caught), and (b) demotions from the capture-native paths (guard
 *    failure, locator failure, inaccessible symbols), which emit `unknown`
 *    with a recorded `capture_failure_reason`. Keeping both at one tier is
 *    what makes the remaining legacy-text dependence measurable and
 *    ratchetable.
 */
export type SerializationTier = 'emitted' | 'node_builder' | 'structural_fallback';

/** Explicit exported symbol: `export type A = import('./m').Sym;` */
export interface SymbolAnchorRequest {
  kind: 'symbol';
  /** Manifest alias, e.g. Endpoint_abc123_Response */
  alias: string;
  /** Exported symbol name in the producer repo */
  symbol_name: string;
  /** Declaring module, repo-root-relative, e.g. src/types/stock.ts */
  source_file: string;
  anchor_origin: AnchorOrigin;
  /**
   * Wrap the captured symbol in this many TS array levels (#248/#306): an
   * anchor is the ELEMENT symbol by contract (`User[]` -> `User`), so the
   * use-site's array-ness rides here and the surface alias becomes
   * `import('./m').Sym[]`. Omitted/0 captures the symbol as-is.
   */
  array_depth?: number;
  /**
   * carrick#1841: the symbol names what a consumer receives, so a response
   * table keyed by status code captures as its 2xx body, not as the table.
   */
  consumer_response?: boolean;
  /**
   * carrick#2814: the symbol is a request body or payload whose handler works
   * when none is sent (the inferrer's mark for the alias). Copied onto the
   * alias's record, where the check phase reads it.
   */
  absent_body_tolerated?: true;
}

/**
 * Inline literal type text with no addressable symbol (the v1 inline-alias
 * path): the surface entry gets `export type A = <type_text>;`. A bare
 * identifier that names a sibling symbol anchor's symbol resolves through
 * that anchor's module specifier so it does not dangle in the entry file;
 * any other text is emitted verbatim and the self-check owns the verdict.
 */
export interface LiteralAnchorRequest {
  kind: 'literal';
  alias: string;
  /** Verbatim TS type text (a bare symbol name or an inline object type). */
  type_text: string;
  anchor_origin: AnchorOrigin;
  /**
   * Repo-root-relative file the text was printed from, when there is one.
   * It joins the analysis program, so a name the text prints bare (an enum
   * member, a recursive reference) is found declared (carrick#1165). The
   * record's `source_file` stays `<inline>`: the answer is still the text.
   */
  source_file?: string;
  /**
   * carrick#1836: what the text's bare names meant where they were printed,
   * for the names `source_file` cannot resolve. A name listed once is
   * imported from the module that declares it; a name listed for two
   * declarations is left as written.
   */
  printed_names?: PrintedName[];
  /**
   * carrick#1842: the text is a body the call site reads as raw text. Copied
   * onto the alias's record, where the check phase reads it.
   */
  raw_text_read?: true;
  /**
   * carrick#2814: the text is a request body or payload whose handler works
   * when none is sent. Copied onto the alias's record, where the check phase
   * reads it.
   */
  absent_body_tolerated?: true;
  /**
   * carrick#3995: why the text is a placeholder, when the driver knows.
   * Copied onto the alias's record; no verdict reads it.
   */
  unread_cause?: TypeProvenanceReason;
}

/**
 * The declaration a bare name in printed type text meant (carrick#1836).
 *
 * The v1 inferrer prints some types with no enclosing declaration, and that
 * print writes every named type by its bare name, whether or not the file the
 * request names can see it. The compiler knew the symbol when it printed the
 * name; this is that symbol, recorded as the module that declares it and the
 * export path that reaches it there (`['Status']`, or `['Billing', 'Kind']`
 * for a namespace member printed as `Kind`).
 */
export interface PrintedName {
  /** The name as the text prints it: the leftmost part of a reference. */
  name: string;
  /** Absolute path of the module that declares it. */
  file: string;
  /** Export names from that module down to the declaration. */
  export_path: string[];
}

/**
 * Addressable handler: `export type A = Awaited<ReturnType<typeof
 * import('./m').fn>>;` -- guarded (design doc, Capture step 1): the symbol
 * must be exported, must not be an overload set (ReturnType silently resolves
 * the last overload), and must not be generic (type params erase). Guard
 * failures demote to structural_fallback with the reason recorded.
 */
export interface HandlerReturnAnchorRequest {
  kind: 'handler_return';
  alias: string;
  symbol_name: string;
  source_file: string;
  anchor_origin: AnchorOrigin;
}

/**
 * Anonymous inferred type at a source location (no addressable symbol). The
 * node is located by byte span when given, else by expression text on/after
 * a line, else by line. Its type is printed into the surface entry via the
 * compiler node builder with a real SymbolTracker (see node-builder.ts).
 */
export interface InferAnchorRequest {
  kind: 'infer';
  alias: string;
  source_file: string;
  anchor_origin: AnchorOrigin;
  /** Byte span of the target node (TS source positions). */
  span_start?: number;
  span_end?: number;
  /** 1-based line the target starts on (locator fallback + disambiguation). */
  line_number?: number;
  /** Exact source text of the target expression (locator fallback). */
  expression_text?: string;
  /**
   * carrick#498: the anchor targets a handler PARAMETER, not an expression.
   * Carries the upstream `function_param` locator (a parameter name, a whole
   * destructured binding pattern, or one binding element inside it), so the
   * capture resolves the payload the handler RECEIVES. Without it a line-only
   * subscriber anchor resolves the enclosing registration CALL and captures
   * that call's return type (`void`, a subscription handle) as the contract.
   * When present the parameter resolution is authoritative: a failure demotes
   * rather than falling back to the expression locator.
   */
  param_name?: string;
  /**
   * Transport unwrapping applied to the located type before printing
   * (design doc, Capture step 6: machinery unwrapping stays at capture time).
   * Default 'awaited': Promise / thenable layers are unwrapped.
   */
  unwrap?: 'awaited' | 'none';
  /**
   * carrick#2818: the library store's label for the call this anchor locates,
   * naming the part of the call's result that holds the response body. Read
   * after the awaited unwrap; absent means the type is taken as it stands.
   */
  result?: ResultLabel;
  /**
   * carrick#4232: the kind of the inference request this anchor carries. A
   * `call_result` anchor reads a call's result, so a locator that lands on no
   * call abstains (`callNamedBy`, the rule the inferrer applies too). The
   * value is the request's `InferKind` (validated in `validators.ts`); it is
   * typed as a string here because the capture bundle imports only itself.
   */
  infer_kind?: string;
  /**
   * Stale-position T2: the lines of the handler this route anchor is for. A node
   * the text or line locator finds outside them, or (for a `function_return`)
   * in a function that is neither the handler nor on its return path,
   * abstains rather than publish that node's type.
   */
  handler_lines?: { start_line: number; end_line: number };
}

export type CaptureAnchorRequest =
  | SymbolAnchorRequest
  | HandlerReturnAnchorRequest
  | InferAnchorRequest
  | LiteralAnchorRequest;

export type SelfCheckOutcome = 'ok' | 'allowlisted_external' | 'decayed_internal';

/**
 * Why a captured or inferred type carries `any`/`unknown` at a given position
 * (carrick#376).
 *
 * A bare `any` in an endpoint's printed type answers nothing. Each of these is
 * a cause the layer that produced the type actually KNOWS, recorded at the
 * decision point rather than reconstructed later. When no cause is known the
 * honest value is `not_recorded` — never a guess.
 *
 *  - `declared`: the captured declaration states `any`/`unknown` at this
 *    position, and the producer's own program had a type there too: stated by
 *    the code or a library it uses, not a failed resolution.
 *  - `unresolved_import`: the position is `any` in the emitted text because the
 *    producer's program could not resolve the type there — an import of a
 *    dependency that is not installed, or of a generated module that was never
 *    generated, on the scanned checkout (carrick#1164). The printer writes that
 *    placeholder as `any`, so the text alone reads like `declared`; the capture
 *    tells them apart on the source program at anchor time.
 *  - `budget_exhausted`: the subtree was too deep or wide to finish inside the
 *    capture walk's budget, so it is reported unverified rather than clean.
 *  - `no_payload_evidence`: a handler returned a call whose callee has no
 *    resolvable declaration, and nothing in the handler states what the callee
 *    is — the compiler cannot resolve the callee, no labelled response send
 *    names the payload, and the argument carries no `satisfies`/`as` annotation. Reading its argument
 *    anyway would publish a query or a parameter bag as the endpoint's
 *    contract.
 *  - `machinery_envelope`: the return resolved to transport (a
 *    Response/Request-shaped envelope) and no payload was recoverable inside
 *    it or from the handler's returned arguments. On a consumer call result it
 *    is a decided abstain: what the call's result carrier holds is transport
 *    the service's wrapper rules verify and read no payload out of, such as a
 *    request library's own response object (carrick#1841).
 *  - `coerced_input`: a request schema's INPUT is `any`/`unknown` at this
 *    position while its parsed output is concrete, which is what a coercion
 *    declares (carrick#1101). The published type carries the output there, so
 *    this finding describes what a caller may send, not the printed member.
 *  - `no_success_payload`: a route's handler sends only error or redirect
 *    responses (by the status each send states), or no success send carries a
 *    body a JSON contract can describe, so the route publishes no success body
 *    rather than an error body or a redirect location (carrick#1161).
 *  - `no_request_body`: the located request read is a validated part the
 *    route's validator binds that is not a body (a path parameter, a query), so
 *    the route states no request body contract there (carrick#1166); or the
 *    located argument is a call's request config and does not set the member
 *    the call takes its body from, so the call sends no body
 *    (carrick-cloud#1366).
 *  - `reply_state`: the located request read is a member of the server's reply
 *    object (its locals), state the server's own code keeps there and not what
 *    a caller sends, so no request body contract is published
 *    (carrick#4690).
 *  - `projected_value_only`: every read of a call's result takes a member out
 *    of it and none reads the value itself, so the site states a part of a
 *    payload rather than the payload a caller receives (carrick#1375).
 *  - `serialised_body_unread`: a handler returns a status and a body string it
 *    serialised itself, and at least one return builds that string in a way
 *    the inferrer cannot trace to a typed value, so it publishes no part of
 *    the contract (carrick#2200).
 *  - `body_built_by_callee`: a request locator names an argument of a call
 *    into a function that builds the request body from it, and the body that
 *    function builds cannot be typed, so the argument is not the body and no
 *    contract is published (carrick#2628).
 *  - `reshaped_by_callback`: a callback in a consumer call's chain
 *    (`.mapOk`, `.then`, `.andThen`, any name) builds a new value from the
 *    request's result, and the compiler engine could not read the request's
 *    own result apart from it (the result is untyped, holds the transport
 *    response, or the located call is the chain's end), so the value the
 *    chain ends in is not the response the call receives and no contract is
 *    published (carrick#3004, carrick#5604).
 *  - `bound_by_callers`: the type here is still an open type parameter of a
 *    generic function, which only that function's callers set, so the site
 *    states no type of its own: a body or payload read with no call that binds
 *    the parameter, or at a call that leaves it open (carrick#4128,
 *    carrick#4164), and a response, call result, return or variable read
 *    inside the generic function itself (carrick#4201).
 *  - `body_member_undecided`: the call's result is an object that holds the
 *    transport response beside other members, and the called function's code
 *    does not settle which member holds the parsed body.
 *  - `not_located`: the scan found no value in the code for this payload, so
 *    no type was read for it: no request located one, or the only locator was
 *    a line (carrick#3995) or a route's registration call that the handler
 *    gave no body read for (carrick#4079, carrick#4204).
 *  - `not_typescript_source`: the end sits in a file the compiler engine does
 *    not read (a SQL file, a config file, a declaration file), so no type was
 *    asked for there. A decided word: there is no contract to state.
 *  - `several_sites_on_line`: the line holds more than one call the pair could
 *    name and nothing says which, so no type was read.
 *  - `protocol_not_read`: the pair's protocol is one the scan does not yet read
 *    types for on a model-found pair, so no type was asked for at either end.
 *  - `site_unreadable`: the scan located the site, but the compiler could not
 *    read a type at it (carrick#3995).
 *  - `unplaced_top_type`: the printed shape holds a top type at a member no
 *    layer placed (carrick#3995). Stamped at the entry's root.
 *  - `not_recorded`: the position carries a top type and this layer has no
 *    cause for it.
 *
 * The words are the keys of `./type-reasons.json`, the one list of reasons
 * (carrick#4231): each word's reader sentence and whether it means the scan
 * DECIDED there is no contract (`always`, `at_call_result`, `never`). The
 * engine's decided set and the Rust driver's `reason_decided` both read that
 * file. A word stays in it while any stored index can still carry it.
 */
export type TypeProvenanceReason = keyof typeof TypeReasons;

/**
 * When a root `unknown` with this reason is a decision rather than a failed
 * read: at every site, only at a consumer call's result, or never.
 */
export type ReasonDecided = 'always' | 'at_call_result' | 'never';

/** One word's row in `./type-reasons.json`. */
export interface TypeReason {
  /** What a reader is told the word means. */
  sentence: string;
  decided: ReasonDecided;
}

/**
 * One `any`/`unknown` finding inside a captured or inferred type, with its
 * position and its cause. Sorted by `path` wherever a list is emitted, so the
 * output is byte-stable across runs (`scan-twice.sh`).
 */
export interface TypeProvenance {
  /**
   * Member path of the finding: `''` for the type's own root, otherwise the
   * same notation the capture self-check walk uses — `sub`, `items<0>.meta`,
   * `[index]`, `()` for a callable return.
   */
  path: string;
  /** What sits at `path`. `budget_exhausted` means the walk stopped there. */
  kind: 'any' | 'unknown' | 'budget_exhausted';
  reason: TypeProvenanceReason;
  /**
   * One scrubbed sentence a reader can act on. Never an absolute path, never a
   * scan internal — the same bar the check phase's `diagnostic` meets.
   */
  detail?: string;
}

export interface CaptureAliasRecord {
  alias: string;
  anchor_kind: CaptureAnchorRequest['kind'];
  symbol_name?: string;
  /** Repo-root-relative declaring module; `<inline>` for literal anchors. */
  source_file: string;
  anchor_origin: AnchorOrigin;
  serialization: SerializationTier;
  self_check: SelfCheckOutcome;
  /** Human-readable reason when self_check is not 'ok'. */
  self_check_detail?: string;
  /**
   * Recorded when the alias never reached a usable tier (guard failure,
   * locator failure, inaccessible symbols during node-builder printing).
   * Present exactly for demoted anchors; a successful literal anchor sits
   * at the structural_fallback tier WITHOUT a failure reason.
   */
  capture_failure_reason?: string;
  /** True when the alias resolved to any/unknown/never during self-check.
   * With self_check === 'allowlisted_external' this is expected on a bare
   * checkout and is NOT a decay; the probe gates own the final verdict. */
  top_type_at_self_check: boolean;
  /**
   * Every disqualifier the self-check found at DEPTH (member / element / index
   * signature / type argument / callable return) with no failing
   * pinned-external explanation: an author-baked `any`/`unknown`, or
   * `budget_exhausted` — a subtree too deep/wide to finish within the walk's
   * budget (failed closed, not silently clean).
   *
   * The FIRST entry is the one the check phase pre-gates on: its whole-type
   * probe gates cannot see member-level decay, and `any` at any depth lets an
   * arbitrary counterparty read compatible. `any` routes to
   * `gate_caught_baked_any`; `unknown` and `budget_exhausted` route to
   * `unverifiable`. The rest of the list exists so a reader of the published
   * type can be told which fields are `any` and why (carrick#376) instead of
   * being handed a shrug.
   *
   * Sorted by `path`; absent (not empty) when the walk found nothing.
   */
  any_provenance?: TypeProvenance[];
  /**
   * Internal module specifiers that fail to resolve anywhere in this alias's
   * closure, as the emitted files write them (carrick#1165). The emitted
   * tree is missing part of what the alias refers to, so a shape printed from
   * it can name types nothing declares. Sorted; absent when there are none.
   */
  dangling_specifiers?: string[];
  /**
   * Identifiers this alias's printed text names that do not resolve where the
   * surface declares it (carrick#1165): a literal anchor's text naming a type
   * nothing declares, or a node-builder print reusing a source annotation
   * whose own import did not resolve. Checked on the producer's program, so a global the
   * program declares (a runtime or `@types` global) is never listed. Sorted;
   * absent when there are none.
   */
  undeclared_names?: string[];
  /**
   * Every position at which this alias's type, as the emitted tree states it,
   * holds TypeScript's unresolved-reference placeholder (carrick#1446): `''`
   * when the alias's own type does not resolve, member paths otherwise, in the
   * deep walk's notation, sorted by path. The compiler prints the placeholder
   * as the name it could not follow, so the text reads like a type while every
   * reader of the tree reads `any` there.
   *
   * Read on the self-check program, where the producer's installed packages
   * resolve, so a name only a missing install leaves unresolved is listed only
   * on a bare checkout. A literal anchor demoted because its text names a
   * module the emit skipped is listed at its root: that text is what the
   * index serves for it, and it names a module the tree does not hold.
   *
   * Kept apart from `any_provenance` on purpose: the check phase pre-gates
   * on `any_provenance[0]`, and this list is what the index tells a reader,
   * not a verdict. The scanner joins it onto the manifest entry beside the
   * entry's other provenance. Absent when every position resolves.
   */
  unresolved_in_tree?: TypeProvenance[];
  /**
   * carrick#1842: the alias is a body its call site reads as raw text, from
   * the literal anchor that published it. The check phase reads a pair with
   * this on either side unverifiable: raw text states no structural contract,
   * whether or not the other side's type assigns to `string`. Absent
   * otherwise, and absent on every record a release before this one stored.
   */
  raw_text_read?: true;
  /**
   * carrick#2814: the alias is a route's request body, or a subscriber's
   * payload, whose handler works when none is sent. The check phase lets a
   * sender that may send nothing pass against it when its type has no
   * required member. Absent otherwise: the absent body is then judged by the
   * type alone.
   */
  absent_body_tolerated?: true;
  /**
   * carrick#3995: why the alias is untyped. A literal anchor's own
   * `unread_cause` when the driver sent one, otherwise the cause the capture
   * decided at the anchor (`machinery_envelope`, `site_unreadable`,
   * `not_located`). Read only to say why the entry is untyped: never a
   * verdict input, never in `surface_hash`.
   */
  unread_cause?: TypeProvenanceReason;
  /**
   * carrick#3135: lowercase hex SHA-256 of everything the judge reads for
   * this alias from its own stub: the alias's `export type` statement, every
   * tree file its closure reaches, every tree file in global scope (a script,
   * an augmentation, a reference directive), the stub's pinned externals and
   * recorded dependency edges, and the record fields the check reads. Equal
   * hashes on one build mean the judge reads the same input for this alias.
   * Absent on a demoted alias, whose surface line is `unknown` by
   * construction.
   */
  surface_hash?: string;
}

/** Aggregate fidelity metric, emitted per capture (one service). */
export interface CaptureFidelity {
  total_aliases: number;
  by_serialization: Record<SerializationTier, number>;
  by_self_check: Record<SelfCheckOutcome, number>;
  /** Every origin but `model-place` is always present; `model-place` only
   * when an alias has it, so a capture with none writes what it did before
   * the origin existed. */
  by_anchor_origin: Record<Exclude<AnchorOrigin, 'model-place'>, number> & {
    'model-place'?: number;
  };
  /** Aliases whose capture is usable at check time (self_check ok or
   * allowlisted_external) over total. */
  usable_rate: number;
}

export interface CaptureStubResult {
  success: boolean;
  stub_dir: string;
  package_name: string;
  /** Stub-relative paths of the emitted declaration tree. */
  emitted_files: string[];
  /** Exact-version pins for external packages referenced by the tree. */
  pinned_dependencies: Record<string, string>;
  /** External specifiers referenced by the tree but absent from the lockfile. */
  unpinned_externals: string[];
  aliases: CaptureAliasRecord[];
  fidelity: CaptureFidelity;
  /** Tree-relative paths of files included because they declare global or
   * module augmentations (design doc, Capture step 4). */
  augmentation_files: string[];
  /** Number of emitted specifiers rewritten by the post-emit pass
   * (tsconfig-paths mappings and absolute internal import types). */
  specifier_rewrites: number;
  /** True when the source repo had no node_modules at capture time, or a
   * dependency its package.json declares does not resolve from the service
   * root (carrick#2999). */
  bare_checkout: boolean;
  /** The first few declared dependencies that did not resolve, sorted. */
  unresolved_dependencies: string[];
  ts_version: string;
  errors: string[];
  /**
   * How much of the first stub's tree its surface reaches. Counts only: never
   * written to the manifest, never in a hash. Absent on the backfill's stub.
   */
  surface_reach?: { files: number; tree_files: number; bytes: number; tree_bytes: number };
  /**
   * carrick#2041: the stub captured again with the demoted aliases the
   * scanner holds a literal text for re-anchored on that text, written to
   * `backfillOutDir`. Absent when no alias qualified or the second surface
   * could not be written. The scanner keeps one of the two stubs.
   */
  backfill?: CaptureBackfillResult;
}

/** The second stub of a capture with a literal backfill (carrick#2041). */
export interface CaptureBackfillResult {
  /** The aliases re-anchored as literals at `anchor-backfill` origin, in anchor order. */
  backfilled: string[];
  /** The second stub, as a capture of the re-anchored set would answer it. */
  result: CaptureStubResult;
}

/**
 * The stages of a capture that it reports as it reaches them (carrick#1916),
 * in order: the program the anchors are read in is being built; the anchors
 * are being resolved in it; the declarations are being emitted; the stub is
 * being checked. A capture whose anchors belong to several projects goes
 * through the first two once per project.
 */
export type CapturePhase = 'program' | 'anchors' | 'emit' | 'self-check';

export interface CaptureStubOptions {
  repoRoot: string;
  serviceName: string;
  anchors: CaptureAnchorRequest[];
  /** Directory the stub package is written into (created if missing). */
  outDir: string;
  tsconfigPath?: string;
  /**
   * The scanned repo's root, the upper bound of the search for a tsconfig
   * above `repoRoot` when none is named (carrick#1776). Without it only
   * `repoRoot` is searched. It is a protected tree as well: `outDir` may
   * lie inside it only beneath a `.carrick` directory (carrick#1768).
   */
  scanRoot?: string;
  /**
   * Told each stage as the capture reaches it, and each anchor as it is
   * resolved (`message` is then `<done> of <total>`). Called by the work
   * itself, between units, so a capture that stops finishing them stops
   * reporting. It changes nothing the capture writes.
   */
  onProgress?: (phase: CapturePhase, message: string) => void;
  /**
   * carrick#2041: alias -> literal type text the scanner can stand behind.
   * An alias the capture demotes that has a text here is captured a second
   * time, in the same request, re-anchored on the text, into
   * `backfillOutDir`.
   */
  backfillTexts?: Record<string, string>;
  /** Where the backfilled stub is written; required with `backfillTexts`. */
  backfillOutDir?: string;
}

// ===========================================================================
// Check phase ("tsc as the judge") — WP2
//
// The check phase assembles two or more capture stub packages into a scratch
// synthetic monorepo (pnpm, node-linker=isolated), installs their pinned deps,
// generates one probe file per matched pair, runs the vendored `tsc` CLI over
// the probes, and classifies the diagnostics into four buckets. It imports
// only node builtins + `typescript` + itself — same seam as capture.
// ===========================================================================

/** Wire protocol of a matched pair (drives the direction table). */
export type ProbeProtocol = 'http' | 'graphql' | 'socket' | 'pubsub';

/**
 * Type kind of a matched pair. `request`/`response` disambiguate HTTP body
 * direction (the confirmed inversion the direction table fixes); socket/pubsub
 * pairs are `both`.
 */
export type ProbeTypeKind = 'request' | 'response' | 'both';

/**
 * The representation a type is printed in.
 *
 * `'declared'` prints the type the source declares. `'json'` prints what a
 * JSON serialiser puts on the wire for a value of that type (carrick#1163):
 * `JSON.stringify` calls a value's `toJSON()` and serialises its RESULT, so a
 * `Date` travels as the string its `toJSON` returns, and so does any other
 * type that declares one. The mapping is read from the compiler's own
 * signature, never from a list of type names. `'unknown'` is a payload whose
 * form is not a known fact (an RPC procedure, carrick#4402): it prints as
 * declared, and the judge abstains where the declared and JSON readings
 * disagree. Which payloads travel in which form is `wireFormFor`
 * (check-probe.ts), the one rule.
 */
export type WireFormat = 'declared' | 'json' | 'graphql_scalars' | 'unknown';

/**
 * A field's output type as the SDL declares it (carrick#4403): a built-in or
 * custom scalar by name, an enum, a list or non-null wrapper around another
 * leaf, or a reference to an object, interface or union type in the
 * service's `GraphqlTypes` table.
 */
export type GraphqlLeaf =
  | { scalar: string }
  | { enum: string }
  | { list: GraphqlLeaf }
  | { non_null: GraphqlLeaf }
  | { type: string };

/** One SDL output type: an object or interface's fields, or a union's members. */
export type GraphqlTypeDef = { fields: { [field: string]: GraphqlLeaf } } | { members: string[] };

/**
 * A service's SDL output types by name (carrick#4403): one table per
 * service, which the engine stamps on the service record and carries here.
 */
export type GraphqlTypes = { [typeName: string]: GraphqlTypeDef };

/** The root field a GraphQL producer response answers (`Query.invoice`). */
export interface GraphqlRoot {
  type: string;
  field: string;
}

/**
 * The facts besides protocol, kind and side that decide a payload's wire form
 * (`wireFormFor`). An absent fact reads as unknown, never as a default.
 */
export interface WireFacts {
  /** The producer is an RPC router procedure (carrick#4402): its form is unknown. */
  procedure?: boolean;
  /** The producer service's SDL types and the root field this response answers. */
  graphql?: { types: GraphqlTypes; root: GraphqlRoot };
}

/** One capture stub package to assemble into the check workspace. */
export interface CheckStubInput {
  /** Service name (used for scrub labels + pair endpoints). */
  service_name: string;
  /** Absolute path to the capture stub dir (package.json + types/ tree). */
  stub_dir: string;
  /** The service's SDL output types (carrick#4403), when it serves a schema. */
  graphql_types?: GraphqlTypes;
}

/** One side of a matched pair: a service + the surface alias to probe. */
export interface CheckPairEndpoint {
  service_name: string;
  alias: string;
}

/**
 * One matched pair to verify. The direction table maps (protocol, type_kind)
 * to which endpoint is the `sent` value and which is the `expected` binding,
 * so callers pass semantic producer/consumer roles and never a raw direction.
 * (WP3 in Rust feeds protocol + type_kind; the table stays here, one place.)
 */
export interface CheckPairSpec {
  /** Stable caller key echoed back on the verdict; the pair_id is derived from it. */
  pair_key: string;
  protocol: ProbeProtocol;
  type_kind: ProbeTypeKind;
  producer: CheckPairEndpoint;
  consumer: CheckPairEndpoint;
  /**
   * The topic of a pub/sub pair (carrick#1979), and only of one. The probe
   * tests each side for a member typed as this literal, to tell a side that
   * is the whole message from a side that is its payload.
   */
  topic?: string;
  /**
   * The producer is a procedure of an RPC router (tRPC and similar), and only
   * then (carrick#4402). Its router's transformer, not JSON, decides the form
   * the payload travels in, so the judge reads neither form alone.
   */
  procedure?: true;
  /**
   * The root field a GraphQL producer response answers (carrick#4403), and
   * only of one. With the producer stub's `graphql_types`, `wireFormFor`
   * compares each built-in scalar leaf in the type that scalar sends.
   */
  graphql_root?: GraphqlRoot;
}

/**
 * Classifier output: the four buckets of pinned decision 7, and one more
 * (carrick#1538).
 *  - producer_wider: the published sent type mismatches and the handler's
 *    return, read with no literal widened, does not. What travels agrees, so
 *    it is stored as compatible with the class beside it, and it carries no
 *    diagnostic.
 *  - compatible: no diagnostics; the value-level assignment holds.
 *  - incompatible: an assignment-class diagnostic (TS2322/2741/...) — real
 *    compiler text is the report.
 *  - unverifiable: a side decayed to unknown/never, a surface export is
 *    missing/renamed, or a stub tree carries its own diagnostics (poison).
 *  - gate_caught_baked_any: a side resolved to `any` (the IsAny probe gate
 *    fired) — the backstop that stops a baked-any reading as compatible.
 */
export type VerdictBucket =
  | 'compatible'
  | 'incompatible'
  | 'unverifiable'
  | 'gate_caught_baked_any'
  | 'producer_wider';

export interface CheckVerdict {
  /** Deterministic FNV-1a hash of the pair (never a temp path). */
  pair_id: string;
  /** Caller key, echoed for the WP3 verdict join. */
  pair_key: string;
  bucket: VerdictBucket;
  /**
   * For gate/import buckets: which side and which gate fired, e.g.
   * `producer:any`, `consumer:unknown`, `import:producer`. Absent for
   * compatible.
   */
  gate?: string;
  /** User-facing message: scrubbed real TS text, or a synthesized reason.
   * Never contains absolute paths or scan internals. Absent for compatible. */
  diagnostic?: string;
  /** TS diagnostic codes attributed to this pair's probe, sorted. */
  codes: number[];
  /**
   * Whether this verdict is a FACT about two known types (carrick#707, R1d).
   *
   * `bucket` alone does not say that. `compatible` is emitted whenever the
   * probe raised no assignment diagnostic, and a pair can clear the whole-type
   * gates while a member three levels down is `any` — which every counterparty
   * shape satisfies, so "no diagnostic" there means "nothing was compared".
   * A reader that treats such a verdict as evidence is reading a gap as a
   * guarantee.
   *
   * `true` only when the bucket is `compatible` or `incompatible` AND a deep
   * walk over BOTH sides of the probe, run in the assembled workspace with the
   * pinned externals installed, found no `any`/`unknown`/`never` at any depth.
   * Every other outcome — a gate, a missing import, poison, a pre-verdict, a
   * deep finding — is `false` with `unresolved_reason` set.
   *
   * Deliberately independent of `bucket`: the bucket keeps its existing
   * meaning and no verdict changes because of this field.
   */
  resolved: boolean;
  /** Why `resolved` is false. Absent exactly when `resolved` is true. */
  unresolved_reason?: string;
  /**
   * WHICH side's type left the verdict unresolved, when one side did: a gate,
   * a missing export, poison or a deep finding on that side. Absent when
   * nothing about either side is to blame (the check did not run, a probe
   * diagnostic that is not a mismatch) and whenever `resolved` is true. The
   * scanner retypes an unresolved CONSUMER call with the producer's response
   * (carrick#1491), so it reads this rather than parsing the reason.
   */
  unresolved_side?: 'producer' | 'consumer';
  /**
   * Statements about THIS comparison that are neither the verdict nor an
   * unresolution (carrick#1341).
   *
   * Two things the check can find are true of a pair it called COMPATIBLE, so
   * neither can ride on `diagnostic`: an optionality gap (the sending side
   * always provides a field the receiving side declares optional — legal,
   * assigns, and still a drift between two sources), and the note that the
   * comparison was made against the JSON wire form rather than the declared
   * one (carrick#1340), which is why a producer `Date` read as a `string` is
   * not reported.
   *
   * Written on EVERY bucket, empty when there is nothing to add. A note never
   * changes `bucket` or `resolved` and is never a substitute for
   * `diagnostic`: a reader that renders notes as a mismatch is reading an
   * observation as a verdict.
   */
  notes: string[];
  /**
   * On a `foreign:<side>` verdict only (carrick#1047 J1-1): why that side
   * could not be judged. `hit`: its type reads another service's
   * declaration. `budget`: the walk ran out of budget before it could rule
   * one out. `no_program`: no program could be built to walk it in.
   */
  foreign_kind?: 'hit' | 'budget' | 'no_program';
  /**
   * On an `incompatible` verdict only, and on every one: what the relaxed
   * re-check found (incompatible-rule T1). It changes nothing else about the
   * verdict; the scanner's relabel reads it.
   */
  break_evidence?: BreakEvidence;
}

/** A kind of difference the relaxed re-check can allow (`NOT_PROVEN_KINDS`). */
export type NotProvenKind =
  | 'open_value'
  | 'null_where_optional'
  | 'null_where_required'
  | 'weak_type'
  | 'listed_value';

/**
 * Whether an incompatible pair still differs once kinds of difference that
 * prove no break are allowed, decided by the compiler over the exact types
 * the judge compared.
 */
export interface BreakEvidence {
  /**
   * `true` when a difference remains with every kind allowed, AND whenever
   * the re-check could not decide (`cause` says why). `false` only when the
   * re-check ran to its end and the pair fits with some set of kinds allowed.
   */
  proven: boolean;
  /** When not proven: the smallest set of kinds that, allowed together, makes the pair fit. Empty when proven. */
  kinds: NotProvenKind[];
  /**
   * When not proven: every minimal set of kinds that makes the pair fit, the
   * smallest first. A relabel that allows a set of kinds demotes the pair
   * only when one of these lies inside it. Empty when proven.
   */
  passing: NotProvenKind[][];
  /** When proven: why, in words (a difference remains, or what stopped the re-check). */
  cause?: string;
}

/**
 * A service degraded SERVICE-WIDE: install failure, or a stub-tree diagnostic
 * that could not be attributed to any alias's import closure (#438). Poison
 * contained to specific aliases does NOT appear here — those pairs carry their
 * own `poison:*` verdicts while the service's clean pairs verify normally. So
 * absence from this list is not a "fully verified" signal; read per-pair
 * verdicts for that.
 */
export interface DegradedService {
  service_name: string;
  reason: string;
}

export interface CheckResult {
  success: boolean;
  /** Scratch workspace directory (kept unless caller cleans it). */
  workspace_dir: string;
  /** `pnpm` when isolation held; `unavailable` when the vendored pnpm is
   * missing (soundness over availability — pinned design, Check step 2). */
  isolation: 'pnpm' | 'unavailable';
  install_ok: boolean;
  /** The judge compiler's version. */
  ts_version: string;
  /** Which compiler judged, in words: `TypeScript 7.0.2 (native)`, or
   * `TypeScript 6.0.2 (native compiler not installed)` where the host's
   * native executable is missing. */
  judge: string;
  /** Verdicts, sorted by pair_id for byte-stable output. */
  verdicts: CheckVerdict[];
  degraded_services: DegradedService[];
  errors: string[];
  /** How the compiler ended, present only when it ended abnormally (a
   * signal, or a non-zero exit with no parseable diagnostics): every pair is then
   * unverifiable, and this says whether it died of memory (carrick#2209). */
  compiler_end?: CompilerEnd;
  /** Wall time of each phase of a check that ran to its end, in whole
   * milliseconds. For the scanner's log only: no verdict reads it. Absent on
   * every early return (carrick#1047). */
  phase_ms?: CheckPhaseMs;
}

/** Where a check's time went (carrick#1047). */
export interface CheckPhaseMs {
  assemble: number;
  probes: number;
  install: number;
  tsc: number;
  probe_program: number;
  classify: number;
  /** The relaxed re-check over the incompatible pairs (incompatible-rule T1); 0 when no pair was incompatible. */
  relaxed: number;
}

/** How the check's compiler process ended. */
export interface CompilerEnd {
  /** Its exit code, or null when a signal ended it. */
  exit_code: number | null;
  /** The signal that ended it (`SIGABRT` when V8 aborts on a full heap,
   * `SIGKILL` from the OS), or null. */
  signal: string | null;
  /** Whether its stderr carried V8's heap-exhaustion line. */
  heap_limit: boolean;
  /** The heap cap it was started with, in MB, or null when it ran at V8's
   * default. */
  heap_cap_mb: number | null;
}

export interface CheckOptions {
  stubs: CheckStubInput[];
  pairs: CheckPairSpec[];
  /** Parent dir for the scratch workspace (default: os.tmpdir()). */
  workspaceRoot?: string;
  /** Absolute path to the vendored pnpm binary. Defaults to the first
   * `node_modules/.bin/pnpm` at or above this bundle — the sidecar's own in a
   * checkout, the install root's in an npm install. */
  pnpmPath?: string;
  /** Absolute path to the tsc CLI. Defaults to the judge compiler, TypeScript
   * 7's native tsc (`judgeTscPath`). Tests inject a stand-in to pin the
   * abnormal-termination path. */
  tscPath?: string;
  /** The tsc CLI for the relaxed re-check only. Defaults to `tscPath`'s
   * compiler. Tests inject a stand-in to pin that a failed re-check changes
   * no verdict. */
  relaxedTscPath?: string;
  /** Total time cap for the relaxed re-check's compile, in ms (default
   * `relaxedLimitMs`). Past it no evidence is made: every incompatible pair
   * reads proven, with the cause. */
  relaxedTimeoutMs?: number;
  /** Total time cap for the workspace install, in ms (default 1800000, or
   * `CARRICK_CHECK_INSTALL_TIMEOUT_MS`). Past it the install is killed and
   * every pair reads unverifiable with gate `install:timeout` (carrick#3021). */
  installTimeoutMs?: number;
  /** Silence limit for the workspace install, in ms (default 120000): an
   * install that prints nothing for this long is killed the same way. */
  installIdleTimeoutMs?: number;
  /** Delete the scratch workspace before returning (default true). Tests that
   * inspect the assembled tree pass false. */
  cleanup?: boolean;
}

/** Progress phases emitted over the async install protocol. */
export type CheckProgressPhase = 'assembling' | 'installing' | 'checking';
