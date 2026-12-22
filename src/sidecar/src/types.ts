/**
 * Type definitions for the sidecar message protocol
 * These types define the JSON messages exchanged between Rust and the Node.js sidecar
 */

import type { ResponseModes } from './response-modes.js';
import type { ResultLabel } from './capture/api.js';
import type { ShadowResult } from './held-shadow.js';

// ============================================================================
// Inference Kind Enum
// ============================================================================

/**
 * The kind of type inference to perform
 */
export type InferKind =
  | 'function_return'   // Get return type of a function
  | 'expression'        // Get type of an expression
  | 'call_result'       // Get return type of a call expression
  | 'variable'          // Get type of a variable declaration
  | 'response_body'     // Find response body (.json()/.send()/ctx.body)
  | 'request_body'      // Find request body (req.body/ctx.request.body or call payloads)
  | 'signature_return'  // Function return for the signature hint — NO Promise/wrapper unwrapping
  | 'function_param'    // Type of a single named parameter (explicit or contextually inferred)
  | 'receiver_type'     // Type of the RECEIVER of a member call (carrick#695)
  | 'request_config';   // A request call's options literal: does it write the `member` that carries the body? (carrick#2674)

// ============================================================================
// Extraction Config Types (Agent-Informed Payload Unwrapping)
// ============================================================================

/**
 * A rule for unwrapping machinery/wrapper types to extract payload types.
 *
 * The unwrapping logic follows these priorities:
 * 1. Exact wrapperSymbols match extracts (gated on originModuleGlobs when present)
 * 2. machineryIndicators only trigger unwrap if originModuleGlobs also match
 * 3. Payload extraction: prefer generic args, then property paths
 * 4. A rule that matches but extracts nothing never blocks later rules; an
 *    origin-verified match with no recoverable payload collapses to `unknown`
 *    only after every rule has run
 */
export interface ExtractionRule {
  /**
   * Exact wrapper type/symbol names to unwrap. When originModuleGlobs is
   * also set, the symbol must originate from a matching module.
   * Examples: ["Response", "AxiosResponse", "Promise", "Observable"]
   */
  wrapperSymbols?: string[];

  /**
   * Method/property indicators that suggest a wrapper type.
   * Examples: ["status", "json", "send", "header", "cookie"]
   * Note: Only used in conjunction with originModuleGlobs to avoid false positives.
   */
  machineryIndicators?: string[];

  /**
   * Glob patterns for module origins. Only unwrap if the symbol's declarations
   * come from modules matching these patterns.
   * Examples: ["express", "express/*", "@types/express/*", "axios", "axios/*"]
   */
  originModuleGlobs?: string[];

  /**
   * Index of the generic type argument containing the payload.
   * Defaults to 0 (first type arg). It counts the parameters of the name
   * the rule matched: a type alias named in `wrapperSymbols` is read by its
   * own parameters, which it may order differently from the type it stands
   * for (carrick#1843).
   * Examples:
   *   - Response<T> → index 0
   *   - Map<K, V> → index 1 for values
   */
  payloadGenericIndex?: number;

  /**
   * Property path to extract payload when generics aren't available.
   * Examples: ["data"] for AxiosResponse.data, ["body"] for Response.body
   */
  payloadPropertyPath?: string[];

  /**
   * Whether to recursively unwrap nested wrappers.
   * Example: Promise<Response<T>> → unwrap both layers to get T
   */
  unwrapRecursively?: boolean;

  /**
   * Maximum unwrap depth when unwrapRecursively is true.
   * Defaults to 4 to prevent infinite loops.
   */
  maxDepth?: number;
}

/**
 * Configuration for extracting payload types from machinery wrappers.
 * Provided by the main Carrick process based on agent analysis.
 */
export interface ExtractionConfig {
  rules: ExtractionRule[];
}

// ============================================================================
// Pinned Dependency Snapshot Types
// ============================================================================

/**
 * A map of package names to exact pinned versions.
 * Used to ensure deterministic typechecking across CI runs.
 */
export interface PinnedDependencySnapshot {
  [packageName: string]: string;
}

// ============================================================================
// Tsconfig Snapshot Types
// ============================================================================

/**
 * A normalized/closed tsconfig object where all `extends` chains have been resolved.
 * Contains only the compiler options needed for surface checking.
 */
export interface TsconfigSnapshot {
  compilerOptions: {
    module?: string;
    moduleResolution?: string;
    target?: string;
    lib?: string[];
    types?: string[];
    typeRoots?: string[];
    jsx?: string;
    strict?: boolean;
    esModuleInterop?: boolean;
    skipLibCheck?: boolean;
    declaration?: boolean;
    declarationMap?: boolean;
    paths?: Record<string, string[]>;
    baseUrl?: string;
    [key: string]: unknown;
  };
}

// ============================================================================
// Request Types
// ============================================================================

/**
 * Base fields present in all requests
 */
interface BaseRequest {
  request_id: string;
}

/**
 * Initialize the sidecar with a repository root
 */
export interface InitRequest extends BaseRequest {
  action: 'init';
  repo_root: string;
  tsconfig_path?: string;
  /**
   * The scanned repo's root: with no tsconfig named or in `repo_root`, the
   * nearest `tsconfig.json` above `repo_root` up to this root types the
   * service (carrick#1776). Without it only `repo_root` is searched.
   */
  scan_root?: string;
  /** Optional tsconfig snapshot (closed/merged) - preferred over tsconfig_path */
  tsconfig_snapshot?: TsconfigSnapshot;
  /** Optional pinned dependencies for this repo */
  pinned_dependencies?: PinnedDependencySnapshot;
  /**
   * Set only on the position rows' process (carrick#1910): its programs read
   * the workspace packages the install links into the checkout from their
   * source. Every other process leaves it unset, so infer's text, which the
   * compat judge anchors on, never moves with it.
   */
  workspace_source?: boolean;
}

/**
 * Request to bundle explicit types from source files
 */
export interface BundleRequest extends BaseRequest {
  action: 'bundle';
  symbols: SymbolRequest[];
}

/**
 * Request to run the v2 "tsc as serializer" capture for one service.
 * Produces a types-only stub package (compiler-emitted declaration tree +
 * pinned deps) instead of a flattened structural string. The full contract
 * lives in ./capture/api.ts -- the seam between the sidecar and the v2
 * capture bundle.
 */
export interface CaptureV2Request extends BaseRequest {
  action: 'capture_v2';
  /** Absolute path to the producer repo root */
  repo_root: string;
  /** Service name used for the @carrick/<service> stub package */
  service_name: string;
  /** Anchors to alias in the surface entry (symbol / handler_return / infer) */
  anchors: import('./capture/api.js').CaptureAnchorRequest[];
  /** Directory to write the stub package into */
  out_dir: string;
  /** Optional explicit tsconfig path (defaults to <repo_root>/tsconfig.json) */
  tsconfig_path?: string;
  /** The scanned repo's root, as on `init` (carrick#1776). */
  scan_root?: string;
  /**
   * carrick#2041: alias -> literal type text the scanner can stand behind. A
   * demoted alias with a text here is captured again in this request,
   * re-anchored on the text, into `backfill_out_dir`.
   */
  backfill_texts?: Record<string, string>;
  /** Where the backfilled stub is written; sent with `backfill_texts`. */
  backfill_out_dir?: string;
}

/**
 * Response for the capture_v2 action
 */
export interface CaptureV2Response extends BaseResponse {
  result?: import('./capture/api.js').CaptureStubResult;
  errors?: string[];
}

/**
 * Request to read, ahead of a capture, the files its analysis program is built
 * from (carrick#5422). The capture that follows in the same process finds them
 * parsed and bound. Changes nothing on disk and answers once the files are read.
 */
export interface WarmCaptureRequest extends BaseRequest {
  action: 'warm_capture';
  /** Absolute path to the service root the capture will be asked of */
  repo_root: string;
  /** The tsconfig the capture will be asked with, as on `capture_v2` */
  tsconfig_path?: string;
  /** The scanned repo's root, as on `init` */
  scan_root?: string;
  /** Files the capture's anchors will be read from (absolute, or relative to `repo_root`) */
  files: string[];
}

/** Response for the warm_capture action */
export interface WarmCaptureResponse extends BaseResponse {
  /** Files read and kept for the capture */
  kept?: number;
  /** Why nothing was kept, when nothing was */
  skipped?: string;
  errors?: string[];
}

/**
 * Request to run the v2 "tsc as judge" check for a set of matched pairs.
 * Assembles the given capture stubs into a scratch synthetic monorepo and
 * returns one verdict per pair. The full contract lives in ./capture/api.ts --
 * the seam between the sidecar and the v2 capture/check bundle.
 */
export interface CheckV2Request extends BaseRequest {
  action: 'check_v2';
  /** Capture stub packages to assemble (one per participating service). */
  stubs: import('./capture/api.js').CheckStubInput[];
  /** Matched pairs to verify. */
  pairs: import('./capture/api.js').CheckPairSpec[];
  /** Parent dir for the scratch workspace (default: OS temp dir). */
  workspace_root?: string;
  /** Keep the assembled workspace on disk (default false; tests set true). */
  keep_workspace?: boolean;
}

/**
 * Response for the check_v2 action. Emitted as the terminal frame; the async
 * install protocol emits `status: 'progress'` keepalive frames before it.
 */
export interface CheckV2Response extends BaseResponse {
  result?: import('./capture/api.js').CheckResult;
  errors?: string[];
  /** `compiler_stopped` when the compiler stopped twice on the check (`compiler-process.ts`). */
  code?: 'compiler_stopped';
}

/**
 * Request to infer implicit types at specific locations
 */
export interface InferRequest extends BaseRequest {
  action: 'infer';
  requests: InferRequestItem[];
  /** Agent-generated extraction config for machinery unwrapping */
  extraction_config?: ExtractionConfig;
  /**
   * carrick#2111: the type the model named for a producer's response, by the
   * alias of the request that reads the same response. The inferrer answers
   * how each relates to what it read (`InferredType.model_symbol_relation`).
   */
  model_symbols?: ModelSymbol[];
  /**
   * carrick#2674: the service's settled server-framework claims. Each is
   * verified again in the service's program, and the members the verified
   * ones name are what a route handler's own parameters are read through:
   * the reply a `send` op's payload slot states, and the request body a
   * receive op's `request.body` path names. Absent or empty, nothing is read.
   */
  server_claims?: ServerClaims;
  /**
   * Blueprint row N8: the packages the store labels `server_framework` for
   * this service, as the service imports them. A type one of them declares is
   * framework machinery (`InferredType.machinery`). Absent or empty, only the
   * structural test decides.
   */
  framework_packages?: string[];
}

/** The server-framework claims an `infer` request reads handler parameters through (carrick#2674). */
export interface ServerClaims {
  /** The service root module resolution starts from, as on `verify_library_claims`. */
  from_dir: string;
  scan_root?: string;
  /**
   * As the client sends them: each is read through the library-check schema
   * on its own, and a refused one is dropped (`settledServerChecks`).
   */
  checks: unknown[];
  /**
   * Per package specifier, the type-only packages the store says its surface
   * re-exports (the store's `type_packages`): a reply member declared in one
   * of them is the package's own.
   */
  type_packages?: Record<string, string[]>;
}

/** A type the model named for the row `alias` is for (carrick#2111). */
export interface ModelSymbol {
  alias: string;
  symbol_name: string;
  /** The file the model says declares or exports it. */
  source_file: string;
}

/**
 * carrick#2111: how the type the model named for a producer's response
 * relates to the compiler's type of what the handler sends. The compiler
 * decides, by assignability both ways (`symbol-relation.ts`).
 *
 * Reported only where both resolve and the read holds no `any` or `unknown`.
 * No entry means nothing was compared, and the model's symbol stands.
 */
export interface ModelSymbolRelation {
  /**
   * `same`: one type. `list`: the read is a list of the symbol, `depth`
   * levels. `member`: the symbol is one member of the read's union.
   * `nullable`: the read is the symbol or `null`/`undefined`. `different`:
   * anything else.
   */
  relation: 'same' | 'list' | 'member' | 'nullable' | 'different';
  /** List levels of the read around the symbol; present for `list`. */
  depth?: number;
}

/**
 * Health check request
 */
export interface HealthRequest extends BaseRequest {
  action: 'health';
}

/**
 * Shutdown the sidecar process
 */
export interface ShutdownRequest extends BaseRequest {
  action: 'shutdown';
}

/**
 * List the root files the init'd project's program was built from, in order
 * (carrick#2027).
 */
export interface ListProgramFilesRequest extends BaseRequest {
  action: 'list_program_files';
}

/**
 * Write the init'd service's program as a shadow tree a held-open TypeScript 7
 * compiler reads (see held-shadow.ts). `out_dir` must lie outside the checkout.
 */
export interface WriteShadowRequest extends BaseRequest {
  action: 'write_shadow';
  out_dir: string;
  /**
   * The service's SDL output types and the root fields its GraphQL producer
   * rows answer. With it the answer carries the judge's GraphQL rules and a
   * scalar-form leaf per root whose form the judge reads that way.
   */
  graphql?: {
    types: import('./capture/api.js').GraphqlTypes;
    roots: import('./capture/api.js').GraphqlRoot[];
  };
}

/**
 * Find again, in a file's new text, the node the old text's span `[start, end)`
 * named, with the capture's own exact-text finder (see site-find.ts). `file`
 * only names the file (its extension picks JavaScript or TypeScript syntax);
 * both texts are the caller's, so nothing is read from disk.
 */
export interface FindSiteRequest extends BaseRequest {
  action: 'find_site';
  file: string;
  oldText: string;
  newText: string;
  start: number;
  end: number;
}

/**
 * The import graph without statement texts. Every name and path is an index
 * into `strings`. Per file: its path, whether it is a script, its declared
 * names, the identifiers each declared name mentions that can matter (a
 * binding, a whole-module local or one of the file's own declared names), the
 * same for each loose statement, its exports, its export targets, its
 * bindings (local, imported name or -1, origin file and name pairs), its
 * whole-module locals, and its stems (target file or -1, locals, stems).
 *
 * Two repos read this format (carrick#3101): the PR scan, from its own build
 * only, and carrick-cloud, from every build, to answer who uses a type
 * (carrick-cloud#3414). So any change to a key, a value's shape or what a
 * value means bumps `version`; a reader treats any other version as no graph.
 * `test/type-users-graph.test.ts` pins version 1 against
 * `test/fixtures/type-users/graph.expected.json`, which carrick-cloud vendors
 * by sha256. What version 1 means, beyond the shape below:
 * - Paths are relative to the scan root (`getScanRoot`), with `/` separators.
 * - `d` is every top-level name, import bindings included: a name the file
 *   declares is in `d` and is not a binding. A default export adds `default`.
 * - Each `r` row is a declared name, then every identifier its statements
 *   hold that is a binding or a name of `d`, the name itself first. Any
 *   identifier counts: an object key or a shadowing local spelled like a
 *   binding is kept, a string is not, and a type the compiler only infers is
 *   never there.
 * - A binding's origins are resolved through re-exports to the declaring
 *   file. Name `*` is the whole module; a namespace import lists `*` and then
 *   each export. An `import('m').T` type binds a local that starts with NUL,
 *   imports no name, and is mentioned by the statement holding it.
 * - An `export * from 'm'` is the `e` entry `*` followed by the quoted
 *   specifier; it adds no binding.
 * - Order inside an array is the walk's and is not part of the format.
 */
export interface SerialGraph {
  version: 1;
  strings: string[];
  files: Array<{
    p: number;
    g: 0 | 1;
    d: number[];
    r: number[][];
    l: number[][];
    e: number[];
    t: number[][];
    b: Array<[number, number, number[]]>;
    w: number[];
    s: Array<[number, number[], number[]]>;
  }>;
}

/**
 * The import graph of every program the process has built, without statement
 * texts (carrick#3100). Builds the default program when none is built.
 */
export interface ReachGraphRequest extends BaseRequest {
  action: 'reach_graph';
}

/**
 * The files a set of edits can reach in a graph `reach_graph` wrote
 * (carrick#3100). Needs no program and no `init`. Paths are relative to the
 * scan root; a missing side of an added or deleted file is `''`.
 */
export interface ReachRequest extends BaseRequest {
  action: 'reach';
  graph: SerialGraph;
  changes: Array<{ file: string; before: string; after: string }>;
}

/**
 * Add files to the programs that type them, in the given order
 * (carrick#2027).
 */
export interface AddProgramFilesRequest extends BaseRequest {
  action: 'add_program_files';
  /** Absolute paths, or relative to the init'd root. */
  files: string[];
}

/** How a diff changed a file, as `git diff --name-status` letters name it. */
export type ChangeKind = 'modified' | 'added' | 'deleted' | 'renamed';

/** One file a diff changed. */
export interface ChangedFile {
  /** Absolute, or relative to the init'd root. A rename names its new path. */
  path: string;
  change: ChangeKind;
}

/**
 * Set the text of a diff's changed files, already on disk, in the programs
 * this process has built (changed-files.ts).
 */
export interface ApplyChangedFilesRequest extends BaseRequest {
  action: 'apply_changed_files';
  files: ChangedFile[];
}

/**
 * Write one row for each call, member access, comparison and identifier in
 * each of a service's source files to a gzip JSON-lines file (carrick#2405).
 * Record-only: nothing in a scan reads the file yet.
 */
export interface PositionRowsRequest extends BaseRequest {
  action: 'position_rows';
  /** Absolute paths of the service's source files, in the order written. */
  files: string[];
  /**
   * Absolute paths the programs are built from, a superset of `files`. When
   * set, rows are written only for `files`; when absent the programs are
   * built from `files` alone.
   */
  program_files?: string[];
  /** The scanned repo's root: every path in the file is relative to it. */
  scan_root: string;
  /** Where the rows file goes. Written beside it under a temporary name, then renamed. */
  out_path: string;
  /** The service the rows are for, written in the header. */
  service: string;
}

/**
 * The implementations of the bodyless declarations some calls go through
 * (carrick#2432 slice B), asked of the analysis process: one batch per
 * service.
 */
export interface ImplementationsRequest extends BaseRequest {
  action: 'implementations';
  /** One question per call, each the span of its `call` (or `member`) position row. */
  queries: ImplementationsQuery[];
  /** The scanned repo's root: every name in an answer is relative to it. */
  scan_root: string;
}

export interface ImplementationsQuery {
  /** Absolute path of the file holding the call. */
  file: string;
  /** The row's span: UTF-16 code units from the start of the file. */
  start: number;
  end: number;
}

/** A declaration as a position row names one. */
export interface NamedDeclaration {
  symbol: string | null;
  decl_file: string | null;
  decl_line: number | null;
  decl_package: string | null;
}

/** Why an answer names no implementation, where it is not because there is none. */
export type ImplementationsReason =
  | 'not_in_program'
  | 'no_call'
  | 'no_symbol'
  | 'no_declaration'
  | 'has_body'
  | 'checker_threw';

export interface ImplementationsAnswer {
  /** The declaration the call goes through, as its row names it. */
  declaration: NamedDeclaration | null;
  /** By file, then position; empty when `too_many`. */
  implementations: NamedDeclaration[];
  /** More than the cap (16) were found, and none is listed. */
  too_many: boolean;
  reason?: ImplementationsReason;
}

/**
 * Request to resolve type definitions from a v2 capture stub package.
 * Returns both the original declaration and the compiler-expanded form for
 * each surface alias (design doc: `resolve_per_endpoint_definitions` is
 * re-pointed at the surface tree, a strictly richer source than the old
 * flattened bundle string).
 */
export interface ResolveDefinitionsRequest extends BaseRequest {
  action: 'resolve_definitions';
  /** Absolute path to the capture stub dir (package.json + types/ tree). */
  stub_dir: string;
  /** Surface type aliases to resolve, each with the payload it types. */
  aliases: DefinitionAlias[];
  /** The service's SDL output types (carrick#4403), when it serves a schema. */
  graphql_types?: import('./capture/api.js').GraphqlTypes;
}

/**
 * One surface alias to resolve, and the payload it types: which protocol,
 * which kind of payload, and which side of the operation the entry is on.
 * The resolver prints the alias's structural form in JSON wire form exactly
 * where the judge compares that form (`wireFormFor`, carrick-cloud#3503,
 * carrick#4275): the sending side of an `http` payload and a GraphQL producer
 * response. A derived alias
 * (an unwidened reading, a response-mode case) carries its base entry's facts.
 */
export interface DefinitionAlias {
  alias: string;
  protocol: import('./capture/api.js').ProbeProtocol;
  type_kind: 'request' | 'response';
  side: 'producer' | 'consumer';
  /**
   * The entry is a procedure of an RPC router (tRPC and similar). Its wire
   * form is its router's transformer's, which may keep a `Date` a `Date`
   * (carrick#4275), so it prints as declared until that is a known fact.
   */
  procedure: boolean;
  /**
   * The root field a GraphQL producer response answers (carrick#4403), from
   * its manifest entry. With the request's `graphql_types`, the stored text
   * prints each built-in scalar leaf in the type that scalar sends
   * (`wireFormFor`).
   */
  graphql_root?: import('./capture/api.js').GraphqlRoot;
}

/**
 * One consumer call to retype with the producer's response type (carrick#1491).
 * The locator is the one the consumer's `call_result` inference used: a span,
 * or expression text near a line.
 */
export interface RetypeLocatorItem {
  /** Caller key, echoed on the outcome. */
  item_id: string;
  /** Absolute path, or relative to the init'd root. */
  file_path: string;
  line_number: number;
  span_start?: number;
  span_end?: number;
  expression_text?: string;
  expression_line?: number;
}

export interface RetypeItem extends RetypeLocatorItem {
  /** The producer's response type as TypeScript text, fully inlined. */
  producer_type: string;
  /**
   * The producer's response as its handler returns it, literals read before
   * TypeScript widens them (carrick#1516), when that differs from
   * `producer_type`. Asked only when `producer_type` raised diagnostics.
   */
  producer_unwidened_type?: string;
  /** Judge the form JSON puts on the wire (an `http` response). */
  wire: boolean;
  /**
   * The key path of the procedure the call names (`orders.list`): the call's
   * own type is the router's, so the retype judges the consumer's code
   * against it (carrick#937).
   */
  procedure_path?: string;
}

/**
 * Ask, without a producer type, which consumer calls the retype abstains for
 * before any rewrite (carrick#3132). Needs `init`: it reads the consumer's
 * real program, as `retype_check` does.
 */
export interface RetypePrescreenRequest extends BaseRequest {
  action: 'retype_prescreen';
  items: RetypeLocatorItem[];
}

/**
 * One call's prescreen: `reason` when the retype abstains before any rewrite.
 * `fresh_type_reason` (carrick#3158) is the retype's "does not reach" reason
 * for any stated type that is a new object type: the type argument it fills
 * appears in the result only as a conditional's selector. The caller applies
 * it only when the producer's type is such a type; it is never set beside
 * `reason`.
 * `undefined_free_reason` (carrick#3165) is the same sentence for a call whose
 * result is deferred: it holds for any stated type with no top-level
 * `undefined`, and quotes the call's own result. Never set beside either.
 */
export interface RetypePrescreen {
  item_id: string;
  reason?: string;
  fresh_type_reason?: string;
  undefined_free_reason?: string;
}

export interface RetypePrescreenResponse extends BaseResponse {
  /** One per item, in request order. */
  prescreens?: RetypePrescreen[];
  errors?: string[];
}

/**
 * Retype consumer calls with the producer's response type and report what the
 * consumer file's own type-check says about it. Needs `init`: it runs in the
 * consumer's real program.
 */
export interface RetypeCheckRequest extends BaseRequest {
  action: 'retype_check';
  items: RetypeItem[];
  /** Time the request may spend; items it does not reach abstain. */
  budget_ms?: number;
}

/**
 * One library-semantics claim to check against the package's own type
 * declarations, on one receiver (carrick#1564). The unit of verification is
 * the pair `(claim_id, receiver)`.
 */
export interface SemanticsCheck {
  claim_id: string;
  /** Module specifier, resolved from the request's `from_dir`. */
  package: string;
  /** `"default"` or a named export. */
  export: string;
  /** `"export"` or `"instance:<factory member>"`. */
  receiver: string;
  claim:
    | { kind: 'factory'; member: string; base_url_key: string }
    | { kind: 'verb'; member: string; method: string }
    | { kind: 'verb_body'; member: string; args: 'path_body' | 'path_options'; body_key?: string }
    | { kind: 'request'; member: string | null; args: 'config' | 'path_options'; url_key?: string; method_key: string }
    | { kind: 'request_body'; member: string | null; args: 'config' | 'path_options'; url_key?: string; method_key: string; body_key: string };
}

/**
 * Check library-semantics claims against each package's type declarations.
 * Needs `init`: module resolution runs under the service's compiler options,
 * in the service's program.
 */
export interface VerifyClientSemanticsRequest extends BaseRequest {
  action: 'verify_client_semantics';
  /** Absolute service root; module resolution starts here. */
  from_dir: string;
  checks: SemanticsCheck[];
  /** Checks not reached in time come back `unchecked` with reason `budget`. */
  budget_ms?: number;
}

/**
 * Where one part of a library call sits: argument `arg` (0-based), or, with
 * `key`, the property `key` of the object passed there (carrick#1616).
 */
export interface SlotPosition {
  arg: number;
  key?: string;
}

/** A slot of a call (carrick#1616), with the reads amendment 7 adds. */
export interface ClaimSlot extends SlotPosition {
  /** A member path walked from the value there; `[]` steps into an array element (amendment 7 of carrick#2434). */
  at?: string[];
  /** A rest slot: every element is read (amendment 7). */
  each?: boolean;
  /**
   * On a scope's `mounts` only (K1a): the slot takes a handler (a
   * middleware), judged by the handler rule rather than the instance rule.
   * `false` is no flag.
   */
  handle?: boolean;
  /**
   * On a `method_key` slot of a `bound: 'binding'` op only (amendment 13): the
   * slot is on the maker's call, not the op's. `false` is no flag.
   */
  maker?: boolean;
  /**
   * On a `handler` slot only (QW-1): the slot takes the function that runs,
   * or the path of a file that exports it (a string or the platform `URL`).
   * The file parts are dropped and the rest is judged by the handler rule.
   * `false` is no flag.
   */
  or_file?: boolean;
}

/** A slot that holds a name: also read as a GraphQL document, or as the name of a function or class (amendment 7). */
export interface NameSlot extends ClaimSlot {
  document?: 'graphql';
  ref?: 'function' | 'class';
}

/** How a service writes an op (amendment 7); absent is `call`. */
export type ClaimForm = 'call' | 'new' | 'set' | 'override' | 'decorate';

/** The protocol an op speaks (amendment 7); absent is the role's own. */
export type ClaimProtocol = 'http' | 'graphql' | 'rpc' | 'socket' | 'message';

/** Two or three slots joined into one name (amendment 7). */
export interface NameParts {
  parts: ClaimSlot[];
  join?: string;
}

/** A name the library fixes (amendment 7). */
export interface NameLiteral {
  literal: string;
}

/** A `first` entry (amendment 8): a plain slot, or the decorated method's name. */
export type NameEntry = { arg: number; key?: string } | { bound: 'decorated' };

/**
 * The first entry the call fills names the op, read in order (amendment 8):
 * two to four entries, `{ bound: 'decorated' }` only last, on a decorate
 * receive.
 */
export interface NameFirst {
  first: NameEntry[];
}

/** Where an op's name comes from. */
export type OpNameSource = BoundName | NameParts | NameLiteral | NameFirst | NameSlot;

/**
 * A name the call does not carry: the one the maker's `name` slot bound to
 * the instance (`maker`), the one the scope member bound (`scope`), or the
 * key path the op's value sits under in a `collects` object (`key`, #2474
 * R6a), or the name of the class member a decorator is applied to
 * (`decorated`, amendment 8), or the variable that holds the op call's
 * value, a procedure (`binding`, amendment 13 of carrick#2434).
 */
export interface BoundName {
  bound: 'maker' | 'scope' | 'key' | 'path' | 'export' | 'subscribed' | 'decorated' | 'binding';
  /** `path`: the property names walked on the receiver are joined by this (amendment 7). */
  join?: string;
  /** `subscribed`: the handler parameter that is handed the name. */
  param?: number;
  /** `subscribed`: the member path to the name inside that parameter. */
  at?: string[];
}

/**
 * Where a router member takes its procedures (#2474 R6a, contract amendment
 * 3 on carrick#2434): an object at argument `arg` (or its property `key`)
 * whose property values are procedures or nested collections, each named by
 * its key; nested keys join with `join`.
 */
export interface Collects extends SlotPosition {
  join: string;
}

/**
 * The function or client a call runs (label structure v2, carrick#2434): a
 * slot of the call itself, or, with `bound: 'maker'`, a slot of the call that
 * made the receiver (a mutation object whose `mutate` runs the function its
 * maker was given).
 */
export interface RunsSlot extends SlotPosition {
  bound?: 'maker';
}

/**
 * What a receive op's handler is handed (label structure v2, carrick#2434):
 * its parameter `param` is an instance of the package's export `export`, on
 * `side` of the connection (a server's connection handler is given the
 * server end of a socket).
 */
export interface Yields {
  param: number;
  export: string;
  side: string;
  /** The package that declares `export`, when it is not the claim's own (amendment 7). */
  package?: string;
}

/**
 * Where a route handler's request holds its path and method (#2474 R0): the
 * handler's parameter `param` is the request, and each of the others is a
 * member path read off it, relative to that parameter (`['path']`,
 * `['raw', 'url']`). At least one of `path` or `url`.
 */
export interface RequestAt {
  param: number;
  path?: string[];
  url?: string[];
  method?: string[];
  /** The member that holds the request's body (carrick#2674). */
  body?: string[];
}

/** The closed role list; the role alone picks the checks a claim needs. */
export type LibraryRole =
  | 'http_client'
  | 'graphql_client'
  | 'broker'
  | 'in_process_bus'
  | 'socket'
  | 'server_framework'
  | 'invoke_client'
  | 'none';

/** What an `op` claim does on the wire. */
export type LibraryOp = 'request' | 'send' | 'receive' | 'execute';

/** Which receivers an op, scope or reserved name is claimed on. */
export type ClaimOn = 'export' | 'instance' | 'both';

/**
 * Whether a string-accepting key of an options type is the name (design D2).
 * Which key is the name is the picker's answer; the verifier checks only that
 * every string-accepting key at the call is accounted for.
 */
export type KeyLabel = 'name' | 'not_name';

/** Where a name means something. Carried for the scanner; the verifier never reads it. */
export interface NameScope {
  scope: 'global' | 'service';
  namespace: string | null;
}

/**
 * One claim element, in the shape the store answers (contract on
 * carrick#1564, comment 5937606126, sections 2 and 3, as amendment 2,
 * comment 5939543981, changes it), tagged by `kind`. `picker` and
 * `name_scope` are carried and never read.
 *
 * `on` and `of` say which receivers an op, scope or reserved name applies
 * to, and an element carries at most one of them: `of` is exactly one
 * receiver, by its receiver id (`instance:new`, `instance:connect>scope:channel`);
 * `on` is the export, every instance of every maker, or both.
 */
export type LibraryClaim =
  | {
      /** How an instance is made: `member(...)` (`call`) or `new member(...)`; `member` null is the export itself. */
      kind: 'make';
      form: 'call' | 'new';
      member: string | null;
      /**
       * Amendment 12: one maker receiver id the export lists (`instance:new`).
       * The member is read on that receiver's type, as an op's `of` is, and its
       * declared return is the made object. Needs `form: 'call'`, a `member`
       * and a `name` at an argument; `base`, `prefix`, `handler`, `runs`,
       * `protocol` and `result` beside it are `claim_invalid`.
       */
      of?: string;
      /** An HTTP base URL, or a broker's address. */
      base?: ClaimSlot;
      /** A prefix every name the instance sends gets. */
      prefix?: ClaimSlot;
      /** Amendment 11: `graphql` says the maker serves GraphQL operations over HTTP (`runs` required, `server_framework` only). */
      protocol?: ClaimProtocol;
      /** A definition's id or a queue's name: bound to every op that names `{ bound: 'maker' }`. */
      name?: NameSlot;
      handler?: ClaimSlot;
      /** The function or client the maker runs (label v2). */
      runs?: ClaimSlot;
      key_labels?: Record<string, KeyLabel>;
      name_scope?: NameScope;
      picker?: string;
      /** Which part of what the maker returns holds the value its function resolves to; read by a `result` claim, never by this one. */
      result?: ResultShape;
    }
  | {
      /** A member that returns a receiver bound to a name (a channel, room or queue). */
      kind: 'scope';
      member: string;
      /** Amendment 7: absent is `call`; `decorate` is a class decorator whose name prefixes its methods' ops. */
      form?: 'call' | 'decorate';
      /**
       * Exactly one of `name`, `collects`, `merges` and `passes`, or none when
       * the scope binds (`mounts`, or `runs` with `yields`) (#2474 R6a, K1a).
       */
      name?: NameSlot;
      path?: string[];
      on?: ClaimOn;
      of?: string;
      key_labels?: Record<string, KeyLabel>;
      name_scope?: NameScope;
      picker?: string;
      /**
       * Route fields (#2474 R0): the member runs the function here and hands
       * it, as `yields` says, an instance bound under `name`. Comes with
       * `yields`.
       */
      runs?: ClaimSlot;
      yields?: Yields;
      /** Route fields (#2474 R0): the instance handed here is served under `name`. */
      mounts?: ClaimSlot;
      /** Procedure routers (#2474 R6a): the member collects procedures by key and returns the collection. */
      collects?: Collects;
      /**
       * Merged collections (amendment 9 on carrick#2434): the member takes
       * the collections a verified `collects` member returns at `arg` and at
       * every argument after it (`each: true`), and returns one collection
       * serving all their procedures at the same level.
       */
      merges?: ClaimSlot;
      /**
       * A pass-through (K1a): the call's value is the receiver itself, served
       * at the receiver's own address. Alone: no other field beside it. Its
       * return opens no `>scope:` receiver. `false` is no flag.
       */
      passes?: boolean;
    }
  | {
      kind: 'op';
      op: LibraryOp;
      /** null: the receiver itself (after `path`) is called. */
      member: string | null;
      /** The members walked from the receiver to the object `member` sits on (`client.tasks.trigger`). */
      path?: string[];
      on?: ClaimOn;
      /** The one receiver the op acts on, by its receiver id. */
      of?: string;
      name?: OpNameSource;
      /** Amendment 7: how the service writes the op; absent is `call`. */
      form?: ClaimForm;
      /** Amendment 7: the protocol the op speaks; absent is the role's own. */
      protocol?: ClaimProtocol;
      /** Amendment 7: the op applies only where this slot holds this literal. */
      when?: SlotPosition & { literal: string };
      /** Amendment 7: the response a route's receive op sends; `{}` is a response of no stated shape. */
      returns?: { result?: ResultShape };
      payload?: ClaimSlot;
      handler?: ClaimSlot;
      ack?: ClaimSlot;
      key_labels?: Record<string, KeyLabel>;
      name_scope?: NameScope;
      picker?: string;
      /** HTTP: an options object sits at `arg` (no `key`). */
      options?: ClaimSlot;
      /** HTTP: the method the member always sends. */
      method?: string;
      /** HTTP: where the method sits. */
      method_key?: ClaimSlot;
      /**
       * HTTP (label v2): the method sent when the call names none. Beside
       * `method_key`, the default when that option is absent; alone, the one
       * method the call sends whatever its member is called.
       */
      method_default?: string;
      /** HTTP (label v2): where the base URL the path joins sits. */
      base?: ClaimSlot;
      /** Label v2: the function or client the op runs. */
      runs?: RunsSlot;
      /** Label v2, `receive` only: what the handler is handed. */
      yields?: Yields;
      /** Route fields (#2474 R0), `receive` only: where the handler's request holds its path and method. */
      request?: RequestAt;
      /** Which part of what the call returns holds the response; read by a `result` claim, never by this one. */
      result?: ResultShape;
    }
  | {
      /**
       * Which part of what a call returns holds the response body, judged over
       * every overload of `member` (after `path`) on the receiver; `member`
       * null is the receiver itself called (carrick#2817). `form` says whether
       * the call is a maker's or an op's.
       */
      kind: 'result';
      form: 'make' | 'op';
      member: string | null;
      path?: string[];
      on?: ClaimOn;
      of?: string;
      picker?: string;
      result: ResultShape;
    }
  | {
      /** A name the library emits itself, spelled in one of `member`'s parameters. */
      kind: 'reserved';
      member: string;
      name: string;
      path?: string[];
      on?: ClaimOn;
      of?: string;
      picker?: string;
    };

/**
 * One claim to check against the package's own declarations, on one receiver.
 * The receiver is `export`, `instance:<member>` (what `export.member(...)`
 * returns), `instance:()` (what calling the export returns), `instance:new`
 * (what `new export(...)` builds) or `instance:new:<member>` (what
 * `new export.member(...)` builds), optionally followed by
 * `>scope:<path.member>` (what that scope member returns). The unit is
 * `(claim_id, receiver)`.
 */
export interface LibraryCheck {
  claim_id: string;
  /** The module specifier as the service imports it (`pkg` or `pkg/sub`). */
  package: string;
  export: string;
  role: LibraryRole;
  receiver: string;
  claim: LibraryClaim;
}

/**
 * Check library claims of every role against each package's own
 * declarations (carrick#1616). `verify_client_semantics` answers HTTP claims
 * through the same verifier.
 */
export interface VerifyLibraryClaimsRequest extends BaseRequest {
  action: 'verify_library_claims';
  from_dir: string;
  /** The scanned repo's root, as on `init`: a verdict's `declarations` are named from it, as position rows are. */
  scan_root?: string;
  checks: LibraryCheck[];
  /** Checks not reached in time come back `unchecked` with reason `budget`; null or absent is the default. */
  budget_ms?: number | null;
  /**
   * Another service's tsconfig (absolute, or relative to the process's repo
   * root): the checks are judged in a program built from its compiler options
   * with only the probe file, released after the request. Absent: judged in
   * this process's own program (carrick#4472).
   */
  tsconfig_path?: string;
}

/**
 * List each package's declared surface the way the verifier reads it
 * (carrick#1660): the input a model picks claims from, and the full-surface
 * hash the shared library store keys its answers on.
 */
export interface ListLibrarySurfaceRequest extends BaseRequest {
  action: 'list_library_surface';
  from_dir: string;
  /** Module specifiers: a package, its subpaths, or a runtime module (`node:events`). */
  packages: string[];
  /** Entries kept per package (exports, receivers, members, signatures, parameters and keys each count one); default 1000. */
  max_entries?: number;
  /** Per package, the only exports to list (the ones the service imports); absent lists every value export. */
  exports?: Record<string, string[]>;
  /** List each member's handler-parameter members (`handlers`, carrick#2674 S3); default false (carrick#2966). */
  handlers?: boolean;
  /** List `types[]` widened, with `settable` (carrick#3050); default false. */
  types?: boolean;
  /** The most handler-parameter members the whole listing lists; default 500000 (carrick#3016). */
  max_handler_members?: number;
  /** Estimated member makers of values typed by another package past which they list only `export`; default 160000 (carrick#3745). */
  foreign_maker_budget?: number;
  /** List each signature's `result_candidates` (carrick#2817); default false (carrick#2966). */
  result_candidates?: boolean;
}

/**
 * Union type for all possible sidecar requests
 */
export type SidecarRequest =
  | RetypeCheckRequest
  | RetypePrescreenRequest
  | VerifyClientSemanticsRequest
  | VerifyLibraryClaimsRequest
  | ListLibrarySurfaceRequest
  | InitRequest
  | BundleRequest
  | CaptureV2Request
  | WarmCaptureRequest
  | CheckV2Request
  | InferRequest
  | ResolveDefinitionsRequest
  | HealthRequest
  | ShutdownRequest
  | ListProgramFilesRequest
  | WriteShadowRequest
  | FindSiteRequest
  | ReachGraphRequest
  | ReachRequest
  | AddProgramFilesRequest
  | ApplyChangedFilesRequest
  | PositionRowsRequest
  | ImplementationsRequest;

/**
 * Request for a specific symbol to be bundled
 */
export interface SymbolRequest {
  /** The name of the symbol (type, interface, class, etc.) */
  symbol_name: string;
  /** The source file path (relative to repo root) */
  source_file: string;
  /** Optional alias for the exported type */
  alias?: string;
  /**
   * Wrap the bundled symbol in this many TS array levels (#248). A GraphQL SDL
   * producer field `[Order!]!` backed by `interface Order` bundles `Order` with
   * `array_depth: 1`, so the sidecar emits `Order[]`: the element type carries
   * the shape, the SDL list marker carries the depth. Omitted/`0` bundles the
   * symbol as-is (the HTTP/socket/consumer default).
   */
  array_depth?: number;
  /**
   * carrick#1841: the symbol names what a consumer receives. A symbol that is
   * a response table keyed by status code (`{ 200: Item }`) then bundles as
   * its 2xx body, never as the table.
   */
  consumer_response?: boolean;
}

/** A call's place in its file: where a request's {@link InferRequestItem.through_call} is. */
export interface ThroughCall {
  file_path: string;
  span_start: number;
  span_end: number;
}

/**
 * Request for type inference at a specific location
 */
export interface InferRequestItem {
  /** Path to the file (relative to repo root) */
  file_path: string;
  /** Line number (1-based) for context and alias generation */
  line_number: number;
  /** Start byte offset of the target expression (from SWC spans) */
  span_start?: number;
  /** End byte offset of the target expression (from SWC spans) */
  span_end?: number;
  /** Verbatim expression text to locate in source (from Gemini) */
  expression_text?: string;
  /** Line number where the expression starts (from Gemini) */
  expression_line?: number;
  /** The kind of inference to perform */
  infer_kind: InferKind;
  /** Optional alias for the inferred type */
  alias?: string;
  /** Target parameter name for `function_param` inference. */
  param_name?: string;
  /** The member of a request options literal that carries the body (`request_config`). */
  member?: string;
  /**
   * carrick#2818: the library store's label for the call's result, naming the
   * part that holds the response body. Read for `call_result`.
   */
  result?: ResultLabel;
  /**
   * carrick#1029: the route row's own path, sent on a `response_body`,
   * `function_return` or `request_body` request when the row's line serves
   * more than one route. A
   * handler registered once per element of a constant list is typed for the
   * element this path names (`loop-element.ts`).
   */
  route_path?: string;
  /**
   * carrick#4128: the call that reaches the function this request's
   * expression sits in, where the scanner reads a caller's payload in the
   * wrapper that builds it. A type parameter of that function is read as
   * this call instantiates it; one it leaves open is never published.
   */
  through_call?: ThroughCall;
  /**
   * Stale-position T2: the lines of the handler this route request is for, set
   * where the registration hands in a function literal. A node found by
   * `expression_text` or by line is used only inside them; otherwise the
   * request is answered `unknown`.
   */
  handler_lines?: { start_line: number; end_line: number };
  /**
   * Model-built index T3: an `expression` request at a place a model found
   * for one operation side. The place is read by its kind, and a serving
   * side's reply is printed in its JSON wire form, as the reply read prints
   * it. Absent from every other request.
   */
  place?: PlaceRead;
}

/** How a model-found place is read (model-built index T3). */
export interface PlaceRead {
  /** What the quoted node is: an expression, a type annotation, a type
   * argument, or a schema value (or its parse call). */
  kind: 'expression' | 'annotation' | 'type_argument' | 'schema';
  /** Which side of the operation the place types. */
  role: 'producer' | 'consumer';
  /** Which part of the operation the place types. */
  part: 'request' | 'response';
  /**
   * carrick#5605: the line the side's own call site starts on. A consumer
   * request place is checked against the call there: it never quotes that
   * call, nor another call of the same text.
   */
  site_line?: number;
}

// ============================================================================
// Response Types
// ============================================================================

/**
 * Response status
 */
export type ResponseStatus = 'success' | 'error' | 'ready' | 'not_ready';

/**
 * Base response fields
 */
interface BaseResponse {
  request_id: string;
  status: ResponseStatus;
}

/**
 * Response for init action
 */
export interface InitResponse extends BaseResponse {
  status: 'ready' | 'error';
  init_time_ms?: number;
  errors?: string[];
  /** `CARRICK_TSRS_ADDON` names a readable file. The addon is not loaded at init. */
  type_engine_available?: boolean;
  /** Why the addon is not in use (`addon_missing`); only when not available. */
  type_engine_signal?: string;
}

/**
 * Response for bundle action
 */
export interface BundleResponse extends BaseResponse {
  /** The bundled .d.ts content */
  dts_content?: string;
  /** Manifest mapping aliases to their type strings */
  manifest?: ManifestEntry[];
  /** Individual symbol failures */
  symbol_failures?: SymbolFailure[];
  /** General errors */
  errors?: string[];
}

/**
 * Response for infer action
 */
export interface InferResponse extends BaseResponse {
  /** Successfully inferred types */
  inferred_types?: InferredType[];
  /** How long the requests took, and which were slowest (carrick#1985) */
  infer_timing?: InferTiming;
  /** General errors */
  errors?: string[];
}

/**
 * How long one request of an `infer` batch took (carrick#1985).
 *
 * It names the request and measures its answer. It never holds the answer:
 * the type a request printed is here as a length only.
 */
export interface InferSlotTiming {
  /** The alias the request carried, when it carried one */
  alias?: string;
  /** The file the request named, as it named it */
  file_path: string;
  /** The line the request named */
  line_number: number;
  /** The kind of inference the request asked for */
  infer_kind: InferKind;
  /**
   * Wall time, in milliseconds, from the batch taking the request up to it
   * keeping the request's answer or its error.
   */
  ms: number;
  /**
   * Of `ms`, the time in the compiler call that computes the type: a
   * function's `getReturnType()`, a parameter's `getType()`. It is told
   * apart for `signature_return` and `function_param`, and is 0 for the
   * other kinds, whose time in the compiler stays in `ms` alone.
   */
  type_ms: number;
  /**
   * Of `ms`, the time in the inferrer's print of a type to text. Truncation
   * is off, so a type is printed at its whole length. For
   * `signature_return` and `function_param` this is every print the request
   * makes; the other kinds also print through the structural expander, and
   * that time stays in `ms` alone.
   */
  print_ms: number;
  /** Characters in the `type_string` the request printed; 0 when it printed none */
  printed_length: number;
  /**
   * No earlier request named this file to the project that answered. Such a
   * request does the work the file's later ones reuse: the index of the
   * file's functions, and every type the checker resolves on the way that it
   * had not resolved before.
   */
  first_in_file: boolean;
}

/**
 * The timing of the requests of one `infer` batch (carrick#1985).
 */
export interface InferTiming {
  /** Requests the batch was done with: answered, refused, skipped or failed */
  slots: number;
  /** Their wall times, added up, in milliseconds */
  slots_ms: number;
  /** Of `slots_ms`, the time computing types (each request's `type_ms`) */
  type_ms: number;
  /** Of `slots_ms`, the time printing types (each request's `print_ms`) */
  print_ms: number;
  /** How many of them were the first asked of their file */
  first_in_file_slots: number;
  /** The wall times of those, added up, in milliseconds */
  first_in_file_ms: number;
  /** The slowest requests, slowest first: `SLOWEST_SLOTS` of them at most */
  slowest: InferSlotTiming[];
  /** The request that printed the longest type; absent when none printed one */
  longest_printed?: InferSlotTiming;
}

/**
 * Response for resolve_definitions action
 */
export interface ResolveDefinitionsResponse extends BaseResponse {
  /** Successfully resolved definitions */
  definitions?: ResolvedDefinitionResult[];
  /** Errors during resolution */
  errors?: string[];
}

/**
 * A single resolved type definition
 */
export interface ResolvedDefinitionResult {
  type_alias: string;
  /** Original declaration text as written */
  definition: string;
  /** Compiler-expanded form with all types fully inlined */
  expanded: string;
}

/**
 * Response for health action
 */
export interface HealthResponse extends BaseResponse {
  status: 'ready' | 'not_ready';
  init_time_ms?: number;
}

/**
 * Response for shutdown action
 */
export interface ShutdownResponse extends BaseResponse {
  status: 'success';
}

/** Response for implementations: one answer per question, in request order. */
export interface ImplementationsResponse extends BaseResponse {
  result?: { answers: ImplementationsAnswer[] };
  errors?: string[];
}

/** Response for position_rows: what was written, counted. */
export interface PositionRowsResponse extends BaseResponse {
  result?: PositionRowsCounts;
  errors?: string[];
}

export interface PositionRowsCounts {
  /** Source files in the request, each one line of the file. */
  files: number;
  rows: number;
  /** Rows whose position resolved to a symbol. */
  resolved: number;
  /** Rows whose type is `any` (flag 1). */
  any: number;
  /** Rows whose type is the compiler's error type (flag 2). */
  error_type: number;
  /** `jsx` rows: one per JSX opening or self-closing element. */
  jsx: number;
  /** The rows file's size on disk, compressed. */
  bytes: number;
  /** Time spent building programs and reading files into them. */
  load_ms: number;
  /** Time spent walking the files and writing the rows. */
  walk_ms: number;
  /** `program_files` entries that could not be added to a program. */
  program_files_skipped: number;
  /** The compiler that walked, as the stamp of its rows names it (carrick#3245). */
  walked_with: WalkedWith;
}

/** What decides a walk's answer beyond the walk's own code: `walk-compiler.json` states it before the walk, this states it after. */
export interface WalkedWith {
  /** `typescript-6`, or `layer` (the compiler layer, src/ts7). */
  engine: string;
  /** The answering compiler's major.minor: `6.0` for TypeScript 6, `7.1` for TypeScript 7.1.x and tsrs 7.1.x alike. */
  lang: string;
  /** The version of the library files the compiler read. */
  lib: string;
}

/**
 * Response for list_program_files action
 */
export interface ListProgramFilesResponse extends BaseResponse {
  /** The program's root files, as absolute paths, in order. */
  files?: string[];
  errors?: string[];
}

/**
 * Response for write_shadow action: the fields of `ShadowResult`.
 */
export interface WriteShadowResponse extends BaseResponse, Partial<ShadowResult> {
  errors?: string[];
}

/**
 * Response for find_site action: the node's new bounds (offsets into
 * `newText`, `start` excluding leading trivia), or the reason there are none.
 * `value_not_a_node`: no node of the new text fills the slot the old span sat in. `not_wrappable`:
 * the node is one a call cannot wrap in place (a spread, a shorthand
 * property's name).
 */
export interface FindSiteResponse extends BaseResponse {
  start?: number;
  end?: number;
  reason?: 'value_not_a_node' | 'not_wrappable';
  errors?: string[];
}

/**
 * Response for reach_graph action
 */
export interface ReachGraphResponse extends BaseResponse {
  version?: 1;
  graph?: SerialGraph;
  errors?: string[];
}

/**
 * Response for reach action. `reached` is `'all'` for an installed file, a
 * file that is not source, or a `.json` file. `augmented` lists the changed
 * files that hold a script, global declaration or module augmentation, or read
 * a changed name of one: the caller widens each to every file of the programs
 * that hold it.
 */
export interface ReachResponse extends BaseResponse {
  reached?: string[] | 'all';
  augmented?: string[];
  exports_moved?: boolean;
  errors?: string[];
}

/**
 * Response for add_program_files action
 */
export interface AddProgramFilesResponse extends BaseResponse {
  /** How many of the given files were added. */
  added?: number;
  errors?: string[];
}

/** A changed file a text edit cannot express, and why. */
export interface ChangedFileRefusal {
  path: string;
  reason: string;
}

/**
 * Response for apply_changed_files. `applied: false` with `refused` changed
 * nothing: the caller answers the diff with a cold process.
 */
export interface ApplyChangedFilesResponse extends BaseResponse {
  applied?: boolean;
  refused?: ChangedFileRefusal[];
  /** Files whose text was set in a built program. */
  files?: number;
  /** Built programs rebuilt. */
  programs?: number;
  /** The rebuild of those programs and their checkers. */
  rebuilt_ms?: number;
  errors?: string[];
}

/**
 * Error response
 */
export interface ErrorResponse extends BaseResponse {
  status: 'error';
  errors: string[];
  /** `compiler_stopped` when the compiler stopped twice on the request (`compiler-process.ts`). */
  code?: 'compiler_stopped';
}

/** A diagnostic the retype ADDED to the consumer file, at its original line. */
export interface RetypeDiagnostic {
  line: number;
  code: number;
  message: string;
}

/**
 * What the consumer file's type-check said once the call stated the
 * producer's response type.
 *
 * - `mismatch`: the rewrite added diagnostics; each is a place the consumer
 *   uses something the producer's response does not provide.
 * - `agrees`: it added none.
 * - `wider`: the published type added diagnostics and the handler's
 *   unwidened return added none (carrick#1516): the producer's type is wider
 *   than what it sends. `diagnostics` are the published type's.
 * - `abstain`: the check could not be made; `reason` says why.
 */
export interface RetypeOutcome {
  item_id: string;
  outcome: 'mismatch' | 'agrees' | 'wider' | 'abstain';
  diagnostics: RetypeDiagnostic[];
  reason?: string;
  /** Abstained because of how the run went (out of time, a judge that threw), not because of the call: the next run judges it again (carrick#3104). */
  run_failed?: boolean;
}

export interface RetypeCheckResponse extends BaseResponse {
  outcomes?: RetypeOutcome[];
  errors?: string[];
}

/** Where a verified op's member is declared on its receiver, as a position row's `decl_file` and `decl_line`. */
export interface SemanticsDeclaration {
  decl_file: string;
  decl_line: number;
}

/**
 * The verdict on one `(claim_id, receiver)` pair.
 *
 * - `verified`: the declarations satisfy the claim.
 * - `failed`: the declarations resolved and contradict it.
 * - `unchecked`: the declarations could not be read.
 */
export interface SemanticsResult {
  claim_id: string;
  receiver: string;
  verdict: 'verified' | 'failed' | 'unchecked';
  /** Absent exactly when verified. */
  reason?: string;
  /** Verified op verdicts, and a verified `of`-make's (amendment 12): the declarations its member resolves to on the receiver. */
  declarations?: SemanticsDeclaration[];
  /**
   * Verified receive op verdicts only: the op verified but its `request`
   * names a member the declarations lack, so the request is dropped and the
   * route kept (carrick#2968). The reason, `request_member_missing`.
   */
  request_dropped?: string;
}

/** How one package of the request resolved, for logs. */
export interface SemanticsModule {
  package: string;
  resolved_file?: string;
  installed_version?: string;
  reason?: string;
}

export interface VerifyClientSemanticsResponse extends BaseResponse {
  /** Exactly one per check, in request order. */
  semantics?: SemanticsResult[];
  semantics_modules?: SemanticsModule[];
  errors?: string[];
}

/** Library-claim verdicts (carrick#1616): the same objects, under the contract's names. */
export interface VerifyLibraryClaimsResponse extends BaseResponse {
  /** Exactly one per check, in request order. */
  verdicts?: SemanticsResult[];
  modules?: SemanticsModule[];
  /** Wall time of the verification, program build included. */
  duration_ms?: number;
  errors?: string[];
}

/** What one parameter position takes, read with the verifier's predicates. */
export interface SurfaceParam {
  name: string;
  optional: boolean;
  rest: boolean;
  /** The parameter's type as the declarations print it, truncated. */
  type: string;
  accepts_string: boolean;
  /** A function type with a declared signature. */
  function: boolean;
  /**
   * Not a function, but one once its file parts (a string, the platform
   * `URL`) are dropped (QW-1): a `handler` claim here carries `or_file`.
   * Present only when true.
   */
  function_or_file?: true;
  /** Declared keys, when it is an object type. */
  keys?: SurfaceKey[];
  /** String literals the slot spells (an overload's literal, a `keyof` map's keys). */
  literals?: string[];
}

export interface SurfaceKey {
  name: string;
  /** Declared optional (`key?:`). */
  optional: boolean;
  accepts_string: boolean;
  function: boolean;
}

export interface SurfaceSignature {
  params: SurfaceParam[];
  returns: string;
  /**
   * Which parts of the awaited return could hold the response body
   * (carrick#2817). Left out of the surface hash. Listed only on a
   * `result_candidates: true` request (carrick#2966); absent when the
   * signature returns nothing.
   */
  result_candidates?: SurfaceResultCandidates;
  /**
   * On a `construct` entry only, and only when true: the class it constructs
   * is abstract, so `new` on it is a type error. Absent otherwise. Part of
   * the surface hash, so a package that declares one gets a new key.
   */
  abstract?: true;
}

/** What a signature's return offers as its result, by rule R (`result-candidates.ts`). */
export interface SurfaceResultCandidates {
  /** The caller supplies the whole return as a type argument: `whole` is the only candidate. */
  whole_decided: boolean;
  /** Properties that carry a type parameter of the signature, sorted. */
  members: string[];
  /** Methods with no required argument that return a bare type parameter of their own, sorted. */
  parse: string[];
}

/**
 * Which part of what a call returns holds the response the server sent:
 * exactly one of the whole awaited return, one member of it, or the awaited
 * return of one of its parse methods (carrick#2817).
 */
export type ResultShape = { whole: true } | { member: [string] } | { parse: string };

export interface SurfaceMember {
  name: string;
  /** Declared by the receiver's home packages (not only inherited from another package). */
  own: boolean;
  /**
   * The members the parameters of a function this member takes declare
   * (carrick#2674): what a receive op's `request` field names its member
   * paths in. Listed only on a `handlers: true` request, under a cap of
   * their own: 500 members per parameter, top-level first (carrick#2966).
   */
  handlers?: SurfaceHandler[];
  /**
   * The object this member returns when called with a path, listed as a
   * receiver (id `R>scope:m`) when routes are registered on it (carrick#2774).
   * Instance receivers only, one level, under a cap of its own, and left out
   * of the hash.
   */
  scope_receiver?: SurfaceReceiver;
  /**
   * The event names Node's runtime gives every emitter (`error`,
   * `newListener`, `removeListener`) that no signature of this member spells,
   * on a member of the runtime's own `EventEmitter` that takes an event name
   * (carrick#3032). Runtime-module surfaces only, and left out of the hash.
   */
  runtime_events?: string[];
  signatures: SurfaceSignature[];
}

/**
 * A function a member takes at argument `arg`, or at `key` of the options
 * object there, and the parameters of it that declare members. A handler the
 * member's overloads state alike is listed once, from the first overload.
 */
export interface SurfaceHandler {
  arg: number;
  key?: string;
  params: SurfaceHandlerParam[];
}

/**
 * One parameter of a handler whose type declares members (none: not
 * listed), by the id of its entry in the surface's `handler_types`
 * (carrick#2977).
 */
export interface SurfaceHandlerParam {
  param: number;
  name: string;
  type_id: number;
}

/**
 * One handler-parameter type of a surface (carrick#2977): every parameter
 * whose printed type, members and export name are equal refers to one entry.
 */
export interface SurfaceHandlerType {
  /** From 1, in first-reference order within the surface. */
  id: number;
  /** The parameter's type as the declarations print it, truncated. */
  type: string;
  members: SurfaceHandlerMember[];
  /** Members the cap of 500 per type dropped (carrick#2966). */
  dropped: number;
  /**
   * The specifier's type-only export that is this type (the same symbol),
   * declared in the home of the receiver that hands it, every type
   * parameter defaulted: what a `yields` names, and what `types` lists.
   */
  export?: string;
}

/** A type export some `handler_types` entry names, listed as the one receiver `type` (carrick#2977). */
export interface SurfaceTypeExport {
  export: string;
  receivers: SurfaceReceiver[];
}

/** A member of a handler's parameter, by path from the parameter, to two levels. */
export interface SurfaceHandlerMember {
  path: string[];
  type: string;
  optional: boolean;
  /** Callable (a method or a function-typed property). */
  function: boolean;
}

/** One receiver the verifier can read claims on, in its receiver grammar, with what it declares. */
export interface SurfaceReceiver {
  receiver: string;
  call?: SurfaceSignature[];
  construct?: SurfaceSignature[];
  members: SurfaceMember[];
  /**
   * With `types: true`, on a `types[]` receiver only: the properties a
   * service may assign (not a method, not readonly, an open declared type),
   * depth 1, sorted by name (carrick#3050). Absent when none.
   */
  settable?: SurfaceSettable[];
  /**
   * Own non-callable properties of an instance receiver whose type has callable
   * members, each with those members (carrick#3696). Reached only as an op's
   * `path: [name]` on this receiver, never as `of`. Not `settable` (what a `set`
   * op may assign on a type receiver). One level, sorted by name, absent when
   * none, and outside the hash.
   */
  properties?: SurfaceProperty[];
}

/** A property of an instance receiver that `properties` lists (carrick#3696). */
export interface SurfaceProperty {
  name: string;
  /** As a member's `own`; only `true` is listed. */
  own: boolean;
  /** The property's type as the declarations print it, truncated. */
  type: string;
  /** Outlined as any receiver's members are; no `scope_receiver` and no `properties` of their own. */
  members: SurfaceMember[];
}

/** A property of a type receiver that `settable` answers `ok` for. */
export interface SurfaceSettable {
  name: string;
  type: string;
  /** As a member's `own`: the receiver's home declares it. */
  own: boolean;
}

export interface SurfaceExport {
  export: string;
  receivers: SurfaceReceiver[];
}

/** One specifier's surface. */
export interface LibrarySurface {
  package: string;
  resolved_file?: string;
  installed_version?: string;
  /** Why nothing was listed (the verifier's module reasons). */
  reason?: string;
  /** Entries dropped by `max_entries`. */
  truncated: number;
  exports: SurfaceExport[];
  /** With `handlers: true`: the handler-parameter types its handlers' parameters refer to (carrick#2977). */
  handler_types?: SurfaceHandlerType[];
  /** With `handlers: true`: each type export a `handler_types` entry names, as receiver `type` (carrick#2977). */
  types?: SurfaceTypeExport[];
  /**
   * With `handlers: true`: the handler parameters the listing's budget of
   * handler members (`max_handler_members`, carrick#3016) left out, because
   * their type's new entry would pass it.
   */
  handler_params_left_out?: number;
  /**
   * With `types: true`: entries of `types` the listing's budget left out
   * (carrick#3050). `truncated` does not count them.
   */
  types_left_out?: number;
  /**
   * Entries (properties, their members and signatures) the budget of the
   * receivers' `properties` left out (carrick#3696); absent when none.
   * `truncated` does not count them, and it is outside `surface_sha256`.
   */
  properties_left_out?: number;
  /**
   * Member makers (`instance:<member>`, `instance:new:<member>`) left out on
   * values typed by another package, because the request's estimate passed
   * `foreign_maker_budget` (carrick#3745); absent when none. `truncated` does
   * not count them, and it is outside `surface_sha256`.
   */
  makers_left_out?: number;
  /**
   * With `types: true`: per export, per receiver the surface lists, the
   * `types` receiver ids its built type and base types are declared by
   * (carrick#3051). Outside `surface_sha256`.
   */
  receiver_types?: Record<string, Record<string, string[]>>;
}

export interface ListLibrarySurfaceResponse extends BaseResponse {
  /** One per requested specifier, in request order. */
  surfaces?: LibrarySurface[];
  /**
   * The full-surface hash: sha256 of the JSON array of `[package, exports]`
   * for every surface that listed at least one export, sorted by `package`.
   * Type text names the request's directory as `<root>`, so the same
   * packages hash the same wherever they are installed.
   */
  surface_sha256?: string;
  errors?: string[];
}

/**
 * Union type for all possible sidecar responses
 */
export type SidecarResponse =
  | RetypeCheckResponse
  | RetypePrescreenResponse
  | VerifyClientSemanticsResponse
  | VerifyLibraryClaimsResponse
  | ListLibrarySurfaceResponse
  | InitResponse
  | BundleResponse
  | CaptureV2Response
  | WarmCaptureResponse
  | CheckV2Response
  | InferResponse
  | ResolveDefinitionsResponse
  | HealthResponse
  | ShutdownResponse
  | ListProgramFilesResponse
  | WriteShadowResponse
  | FindSiteResponse
  | ReachGraphResponse
  | ReachResponse
  | AddProgramFilesResponse
  | ApplyChangedFilesResponse
  | PositionRowsResponse
  | ImplementationsResponse
  | ErrorResponse;

/**
 * An entry in the type manifest
 */
/**
 * carrick#2148: where a named type is declared: its name, the declaring file
 * (absolute) and the 1-based line of the declaration's name.
 */
export interface TypeHome {
  symbol: string;
  file_path: string;
  line: number;
  /**
   * carrick#2148 H3: `schema` where the home is the `const` of a schema value
   * the contract was read off, not a type declaration. Absent for a type.
   */
  kind?: 'schema';
}

export interface ManifestEntry {
  /** The alias or original name of the type */
  alias: string;
  /** The original symbol name */
  original_name: string;
  /** The source file where the type was found */
  source_file: string;
  /** The full type definition string */
  type_string: string;
  /** Whether this was an explicit annotation or inferred */
  is_explicit: boolean;
  /** carrick#2148: where the bundled declaration is, past any barrel. */
  home?: TypeHome;
}

/**
 * An inferred type result
 */
export interface InferredType {
  /** The alias for this type (generated if not provided) */
  alias: string;
  /** The full TypeScript type string */
  type_string: string;
  /** Whether the type was explicitly annotated in source */
  is_explicit: boolean;
  /** Source location information */
  source_location: SourceLocation;
  /**
   * carrick#4244: the nodes the published `type_string` was built from, in
   * source order of the reader that built it: each success send or returned
   * expression a response joined, the annotation or schema a declared
   * contract came from, or the one body read a request was taken from.
   * `source_location` still names the one node the answer is located at (on
   * a producer, usually the handler). Absent on an answer whose text is bare
   * `any` or `unknown` and on a decided abstain: there is no value to place.
   * One abstain is the exception (carrick#5133): `serialised_body_unread`
   * names the sends it found, while its text stays `unknown`.
   */
  read_spans?: ReadSpan[];
  /** The kind of inference that was performed */
  infer_kind: InferKind;
  /** The unwrapped/extracted payload type (if different from type_string) */
  payload_type_string?: string;
  /**
   * carrick#695: for `receiver_type`, the package that DECLARES the resolved
   * type, when its declaration file sits under a `node_modules` tree. Absent
   * for a type the workspace itself declares, and absent when the type did not
   * resolve — the caller must not read absence as "local".
   */
  declaring_package?: string;
  /**
   * carrick#695: for `receiver_type`, the awaited return type of the member
   * invoked on that receiver. A fact returned alongside the receiver, never a
   * classification on its own.
   */
  member_return_type?: string;
  /**
   * The deterministic source symbol of the resolved type (`Payment`), derived
   * from the ts-morph `Type`'s `getSymbol() || getAliasSymbol()` name with
   * TS/lib globals filtered out. Lets the manifest anchor (`primary_type_symbol`)
   * be filled without depending on the LLM. `undefined` when the resolved type
   * has no single user-defined symbol to anchor on. For array types the anchor
   * is the ELEMENT's symbol (`TimelineEvent` for `TimelineEvent[]`) — the array
   * type's own symbol is the builtin `Array`, never an anchor.
   */
  primary_type_symbol?: string;
  /**
   * Array levels the resolved type wraps around the anchor symbol (#306):
   * `TimelineEvent[]` reports `primary_type_symbol: 'TimelineEvent'` +
   * `array_depth: 1`. Lets `resolve_all_types` copy the use-site's array-ness
   * onto an explicit `SymbolRequest` for the same alias, which would otherwise
   * bundle the bare element and erase the array (array-vs-scalar scored
   * compatible, #306). Omitted when 0. Reported without an anchor symbol
   * too (carrick#1967): a list whose element prints structurally is still a
   * list, and at a handler's send the join copies its depth onto the model's
   * symbol.
   */
  array_depth?: number;
  /**
   * carrick#2148: where the type `type_string` was printed from is declared.
   * Where `primary_type_symbol` is reported, the home is that symbol's (its
   * `symbol` equals it); otherwise it is the printed type's, with array levels
   * and a `| null`/`| undefined` around exactly one named type peeled. The
   * file is the one that declares the type, never a barrel that re-exports
   * it, and the line is the declaration's name. Absent for a shape nobody
   * named, a TypeScript lib type, framework machinery, a type declared inside
   * an ambient `declare module "<specifier>"` block (a package's type,
   * wherever the stub sits) and a decided abstain.
   *
   * The scanner's pub/sub two-anchor arbitration (carrick#413) reads its file
   * to re-aim a demoted explicit `SymbolRequest` at the tsc-witnessed payload
   * type.
   */
  type_home?: TypeHome;
  /**
   * Blueprint row N8: the type `type_string` prints is framework machinery,
   * decided by where it is declared (a library or installed package with the
   * transport's members, or a package the store labels a server framework),
   * never by its name. The scanner reads such a text as `unknown`. Absent
   * otherwise.
   */
  machinery?: true;
  /**
   * Blueprint row N8: the type `primary_type_symbol` names is framework
   * machinery, by the same test. Machinery never anchors a row. Absent
   * otherwise.
   */
  anchor_machinery?: true;
  /**
   * Why this inference carries `any`/`unknown` (carrick#376), recorded at the
   * decision point that produced it rather than reconstructed downstream.
   *
   * The inferrer is the only layer that knows the difference between "the
   * compiler resolved this to `any`" and "the recovery declined to read an
   * unresolvable callee's argument because nothing said it was a serialiser".
   * That difference is the whole answer to "why is this endpoint `any`", so it
   * is recorded here and joined onto the manifest entry beside the capture
   * surface's own findings.
   *
   * Sorted by `path`; absent (not empty) when the type carries no top type.
   */
  any_provenance?: TypeProvenance[];
  /**
   * carrick#4196: the member of the call's value this answer read as the
   * response body, set only where the call's function hands back an object
   * holding the transport response beside the body it read (carrick#4185).
   * The scanner keeps an answer at a caller row the request summaries own
   * only when it carries this; every other answer is absent of it.
   */
  body_member?: string;
  /**
   * carrick#1516, response inferences only: the same inference re-read with
   * every literal on the handler's path kept at its literal type
   * (`unwidened.ts`). `type_string` is what the compiler infers and what the
   * index publishes; this is what the handler actually sends when TypeScript
   * widened a literal in it (`scope: string` published, `scope: 'all' |
   * 'specific'` sent). Absent when the two are the same, or when the reading
   * was dropped as unsound.
   */
  unwidened_type_string?: string;
  /**
   * carrick#2100, response inferences only: `true` when this inference was
   * owed an unwidened reading (its handler's path has literals to mark) and
   * the batch's time budget ran out before it was read. The reading's absence
   * then says nothing about the handler, so the check must not judge the
   * widened `type_string` as what the handler sends. Absent otherwise.
   */
  unwidened_out_of_budget?: true;
  /**
   * carrick#1749, `call_result` only: present when the source itself states
   * the type of the body it reads, AT the read: a cast of the read
   * (`res.json() as Promise<T>`, a callback's `value as T`) or the annotated
   * declaration it initializes (`const data: T = await res.json()`). The
   * text in `type_string` is then that statement. Absent when no type is
   * stated, or when the only annotation is further away than the read.
   */
  stated_body?: StatedBody;
  /**
   * carrick#2111, a producer's response read: how the type the model named
   * for this row relates to the type read here. Absent where the model named
   * none, or nothing could be compared. Blueprint row N27 (i), a consumer's
   * `call_result`: only ever `different`, where the call's result is untyped
   * and the symbol is the type of an argument the call sends.
   */
  model_symbol_relation?: ModelSymbolRelation;
  /**
   * carrick#1836: the declarations behind the names `type_string` prints that
   * the request's file does not resolve. The printer writes names bare where
   * no scope reads them, so this is the only record of what they meant. A
   * name printed for two declarations is listed twice. Absent when there is
   * nothing to list.
   */
  printed_names?: PrintedName[];
  /**
   * carrick#1842, `call_result` only: the published `string` is the body read
   * as raw text, by a `.text()` read of the call's response or by a call whose
   * signature takes the literal `'text'` the source passes as its body format.
   * Raw text states no structural contract, so the check phase reads the pair
   * unverifiable rather than comparing `string` with the other side's body.
   * Absent when the body is not a raw-text read.
   */
  raw_text_read?: true;
  /**
   * carrick#5738, a model place read of a consumer's response: the quoted
   * node is a member of the value the side's call returned (`r.data as T`,
   * `r.data`), never the call. Absent for every other read.
   */
  place_member_read?: true;
  /**
   * carrick#2814, a route's request body or a subscriber's payload: the
   * handler is in reach and works when nothing is sent, because it defaults
   * the body or reads it only in ways `undefined` survives (`?.`, `?? {}`).
   * Absent when the handler dereferences it, reads it through something not
   * seen, or was not found.
   */
  absent_body_tolerated?: true;
  /**
   * carrick#2054, a response joined from two or more success bodies: the
   * request fields whose values pick among them (`reads`), and, for one
   * query parameter or body field whose every test the reading follows, the
   * union each stated value receives (`cases`). `type_string` is unchanged.
   * Absent when no request read separates the bodies, or when every value
   * receives the same union.
   */
  response_modes?: ResponseModes;
}

/**
 * What the source states a body read to be (carrick#1749). The scanner
 * compares `root` with the type symbol the model named for the same call: a
 * model symbol that is not the stated root names something other than the
 * body (an element of it, or a value the caller later computed from it), and
 * the source's own statement outranks it.
 */
export interface StatedBody {
  /**
   * The name the stated type is rooted at, once `Promise<...>`, array levels,
   * parentheses and `| null`/`| undefined` are peeled: `Order` for
   * `Promise<Order[] | null>`, `Page` for `Page<Order>`. Absent when the root
   * is not a named type (an object literal type, a union of several types).
   */
  root?: string;
  /** Where `root` is declared (carrick#2148), by `InferredType.type_home`'s rule. */
  root_home?: TypeHome;
  /** Array levels peeled on the way to `root`. Omitted when 0. */
  array_depth?: number;
  /**
   * Type arguments written at `root` (`Page<Order>` → 1). Omitted when 0.
   * `root` alone does not name the body such a statement states.
   */
  root_type_arguments?: number;
  /**
   * Blueprint row N8: `root` is framework machinery, decided by where it is
   * declared, as `InferredType.machinery`. Absent otherwise.
   */
  machinery?: true;
  /**
   * Blueprint row N30: how `root`'s declared type, the type bundling `root`
   * alone publishes, relates to the stated type (`readonly User[]` against
   * `User`: `list`, depth 1). The compiler decides; the scanner re-aims at
   * `root` only on `same` or `list`. Absent where nothing could be compared.
   */
  root_relation?: ModelSymbolRelation;
}

/**
 * Why a type carries `any`/`unknown` at a position, and where.
 *
 * Declared in the capture bundle (`./capture/api.ts`) because the capture
 * self-check is one of the two producers; re-exported here so the rest of the
 * sidecar reads it through the single sanctioned door rather than reaching
 * across the bundle seam.
 */
export type TypeProvenance = import('./capture/api.js').TypeProvenance;
/** carrick#1836: declared in the capture bundle, which reads it on a literal anchor. */
export type PrintedName = import('./capture/api.js').PrintedName;
export type TypeProvenanceReason = import('./capture/api.js').TypeProvenanceReason;
/** carrick#4275: declared in the capture bundle, where `wireFormFor` answers it. */
export type WireFormat = import('./capture/api.js').WireFormat;

/**
 * Source location information for a type
 */
/**
 * One node an answer read (carrick#4244), in the compiler's positions:
 * `start`/`end` are `node.getStart()`/`getEnd()`, UTF-16 code units from the
 * start of the file, end exclusive. `file_path` is absolute, as
 * `source_location.file_path` is: an imported handler's values sit in
 * another file than the ask.
 */
export interface ReadSpan {
  file_path: string;
  start: number;
  end: number;
}

export interface SourceLocation {
  /** File path relative to repo root */
  file_path: string;
  /** Start line (1-based) */
  start_line: number;
  /** End line (1-based) */
  end_line: number;
  /** Start column (0-based) */
  start_column?: number;
  /** End column (0-based) */
  end_column?: number;
}

/**
 * Information about a symbol that failed to resolve
 */
export interface SymbolFailure {
  /** The symbol that failed */
  symbol_name: string;
  /** The source file where it was supposed to be */
  source_file: string;
  /** Reason for the failure */
  reason: string;
  /** What kind of failure, where the bundler states one (read by the scanner) */
  kind?: SymbolFailureKind;
}

/**
 * `not_a_type`: the symbol is declared as a value (a variable or a function),
 * not as a type, so it never defines the alias it was asked for (blueprint
 * row N10c).
 */
export type SymbolFailureKind = 'not_a_type';

// ============================================================================
// Bundle Result (internal)
// ============================================================================

/**
 * Internal result from the bundler
 */
export interface BundleResult {
  /** Whether bundling was successful */
  success: boolean;
  /** The bundled .d.ts content */
  dts_content?: string;
  /** Manifest entries for successfully bundled types */
  manifest?: ManifestEntry[];
  /** Failures for individual symbols */
  symbol_failures?: SymbolFailure[];
  /** General error messages */
  errors?: string[];
}

/**
 * Internal result from the type inferrer
 */
export interface InferResult {
  /** Whether inference was successful */
  success: boolean;
  /** Successfully inferred types */
  inferred_types?: InferredType[];
  /** How long each request took, summed up (carrick#1985) */
  timing: InferTiming;
  /** General error messages */
  errors?: string[];
}
