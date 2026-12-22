/**
 * Main entry point for the type-sidecar
 *
 * This module implements a message loop that:
 * 1. Listens on stdin for JSON requests
 * 2. Processes each request (see handleRequest for the actions)
 * 3. Writes JSON responses to stdout
 *
 * IMPORTANT:
 * - stdout is ONLY for JSON responses
 * - stderr is for logging
 * - Process stays alive between requests (warm standby)
 * - One request at a time. A handler that runs the compiler blocks the event
 *   loop until it returns, so a request sent meanwhile waits in the pipe, and
 *   nothing can cancel the one that is running. The scanner kills a process
 *   that goes silent past its deadline; a long handler stays alive by writing
 *   `progress` frames as it finishes units of work (writeProgress).
 */

import * as fs from 'node:fs';
import * as os from 'node:os';
import * as path from 'node:path';
import * as readline from 'node:readline';
import { parseRequest } from './validators.js';
import { ProjectLoader } from './project-loader.js';
import { tsrsAddonPresence } from './tsrs-addon.js';
import { TypeBundler } from './bundler.js';
import { TypeInferrer } from './type-inferrer.js';
import { DefinitionResolver } from './definition-resolver.js';
import {
  answerThroughStops,
  answerThroughStopsAsync,
  COMPILER_STOPPED,
  CompilerStoppedError,
  compilerStopped,
} from './compiler-process.js';
import {
  captureStub,
  warmCapture,
  findDisqualifyingTopTypes,
  forgetInstalledPackageExports,
  jsonWireDeclarations,
  runCheck,
} from './capture/index.js';
import { Retyper, type TopTypeWalk } from './retype.js';
import { LibraryClaimsVerifier, httpCheck, runInPrograms, type LabelledMembers } from './library-claims.js';
import { readServerLabels } from './server-labels.js';
import { PROGRESS_INTERVAL_MS, atMostEvery } from './progress.js';
import { mergeInferTimings } from './infer-timing.js';
import { addProgramFiles, listProgramFiles } from './program-files.js';
import { changedFileRefusals, setChangedTexts } from './changed-files.js';
import { writeShadow } from './held-shadow.js';
import { tsrsEngine, tsrsEngineSelected } from './tsrs-shadow.js';
import { answerOnTsrs, signalName, type TsrsFacade } from './tsrs/facade.js';
import { bridgeStatsLines, saveFallbackResponse, type BridgeStats } from './tsrs-diagnostics.js';
import { findSite } from './site-find.js';
import {
  type AnswerKey,
  type KeptAnswer,
  changedSource,
  inferCacheDir,
  keepable,
  programDifference,
  programRecord,
  readEntry,
  requestDigest,
  writeEntry,
} from './infer-cache.js';
import { writePositionRows } from './position-rows.js';
import { findImplementations } from './implementations.js';
import { importGraphOf, mergeGraphs, reach, serialiseGraph } from './affected-set.js';
import type {
  BundleResult,
  RetypeOutcome,
  SidecarRequest,
  SidecarResponse,
  InitResponse,
  BundleResponse,
  CaptureV2Response,
  WarmCaptureResponse,
  CheckV2Response,
  InferResponse,
  ResolveDefinitionsResponse,
  RetypeCheckResponse,
  RetypePrescreen,
  RetypePrescreenResponse,
  VerifyClientSemanticsResponse,
  VerifyLibraryClaimsResponse,
  ListLibrarySurfaceResponse,
  HealthResponse,
  ShutdownResponse,
  ListProgramFilesResponse,
  WriteShadowResponse,
  FindSiteResponse,
  ReachGraphResponse,
  ReachResponse,
  AddProgramFilesResponse,
  ApplyChangedFilesResponse,
  PositionRowsResponse,
  ImplementationsAnswer,
  ImplementationsQuery,
  ImplementationsResponse,
  ErrorResponse,
  ServerClaims,
  InferRequestItem,
} from './types.js';

// ===========================================================================
// Module-level state
// ===========================================================================

let projectLoader: ProjectLoader | null = null;
let initTimeMs: number | null = null;
/** `requestDigest` of the `init` request this process was last scoped with (carrick#2843). */
let initDigest = '';

/**
 * The components that read the init'd ts-morph project. Built together with
 * the project on first use and dropped on re-init, so re-scoping the sidecar
 * to another service can never serve the previous service's program.
 */
interface ProjectComponents {
  typeBundler: TypeBundler;
  typeInferrer: TypeInferrer;
  retyper: Retyper;
  claimsVerifier: LibraryClaimsVerifier;
  /**
   * carrick#2674: the members a set of server claims names for this program,
   * by the claims' text. Read once: each reading builds a program of its own.
   */
  labelledMembers: Map<string, LabelledMembers>;
}

/**
 * Components by project key (`ProjectLoader.projectKeyFor`): `''` is the
 * default project, any other key the program of a project that owns some of
 * the service's files (carrick#1604).
 */
let components = new Map<string, ProjectComponents>();

/** The `add_program_files` requests since `init`: what the program holds that no tsconfig names. */
let addedFiles: (SidecarRequest & { action: 'add_program_files' })[] = [];

/** Drop every program of a compiler that is gone, and put back the files earlier requests added. */
function rebuildPrograms(): void {
  projectLoader?.releaseAllProjects();
  components = new Map();
  forgetInstalledPackageExports();
  for (const request of addedFiles) handleAddProgramFiles(request);
}

/**
 * Reads a capture stub's own declaration tree and nothing of the init'd
 * project, so it is not one of the project's components: taking it from them
 * would build the service's whole program to answer about the stub
 * (carrick#1927).
 */
const definitionResolver = new DefinitionResolver();

/** The init'd project loader, or the error every project-backed action gives without one. */
function initializedLoader(): ProjectLoader {
  if (!projectLoader?.isInitialized()) {
    throw new Error('Sidecar not initialized. Call init first.');
  }
  return projectLoader;
}

/**
 * carrick#2629: the most readings one batch's unwidened reading may make,
 * when `CARRICK_UNWIDENED_READINGS_CAP` sets it. A switch for tests that
 * drive the scanner's binary: 0 forces every reading past the cap, on any
 * machine. Unset or not a whole number, the inferrer's default stands.
 */
function unwidenedLimitsFromEnv(): { readings: number } | undefined {
  const value = process.env.CARRICK_UNWIDENED_READINGS_CAP;
  if (value === undefined || !/^\d+$/.test(value.trim())) return undefined;
  return { readings: Number(value.trim()) };
}

/**
 * Get the project-backed components, building the project if this is the
 * first request that needs it.
 *
 * @throws if init has not run, or if the project cannot be built
 */
function projectComponents(key = ''): ProjectComponents {
  // Bound here rather than read from the module slot inside the components:
  // a re-init drops `components` and points the slot at another service, and
  // nothing built over this project may follow it there.
  const loader = initializedLoader();
  let built = components.get(key);
  if (!built) {
    const project = loader.getProjectFor(key);
    const repoRoot = loader.getRepoRoot();
    // The module graph, where the project resolved through one, is the only
    // thing that can name the package a file belongs to: a Deno service
    // resolves nothing under `node_modules` (carrick#1260).
    const typeInferrer = new TypeInferrer({
      project,
      repoRoot,
      packageOf: (filePath) => loader.packageOf(filePath),
      unwidenedLimits: unwidenedLimitsFromEnv(),
    });
    built = {
      typeBundler: new TypeBundler({ project, repoRoot }),
      typeInferrer,
      // Locates calls exactly as `infer` does, so it rewrites the node the
      // consumer's published type came from (carrick#1491).
      // The walk is typed against the capture bundle's compiler copy and
      // handed this project's: it reads only `TypeFlags` and `ObjectFlags`,
      // which the two copies share (pinned in retype-top-types.test.ts). The
      // pin runs against this package's lockfile; the published package
      // (`npm/carrick/package.json`) resolves `typescript ^5.8.0` unpinned,
      // so an install can pair ts-morph's copy with a newer 5.x.
      retyper: new Retyper(
        project,
        typeInferrer,
        jsonWireDeclarations,
        findDisqualifyingTopTypes as unknown as TopTypeWalk
      ),
      claimsVerifier: new LibraryClaimsVerifier(project, {
        packageDirectoryOf: (file) => loader.packageDirectoryOf(file),
        resolveModule: (name, from, options) => loader.resolveThroughGraph(name, from, options),
      }),
      labelledMembers: new Map(),
    };
    components.set(key, built);
  }
  return built;
}

/** One bundle answer from the answers of several programs. */
function mergeBundles(results: BundleResult[]): BundleResult {
  const symbol_failures = results.flatMap((r) => r.symbol_failures ?? []);
  const answered = results.filter((r) => r.success);
  if (answered.length === 0) {
    return {
      success: false,
      symbol_failures,
      errors: [...new Set(results.flatMap((r) => r.errors ?? []))],
    };
  }
  return {
    success: true,
    dts_content: answered.map((r) => r.dts_content ?? '').join('\n'),
    manifest: answered.flatMap((r) => r.manifest ?? []),
    symbol_failures: symbol_failures.length > 0 ? symbol_failures : undefined,
  };
}

/**
 * Split a request's items by the project that types their file, keeping each
 * group in request order. One group, the default project's, for a service
 * whose tsconfig references nothing.
 */
function byProject<T>(items: T[], fileOf: (item: T) => string | undefined): Map<string, T[]> {
  // An empty request is still answered by the default project, as before.
  const groups = new Map<string, T[]>(items.length === 0 ? [['', []]] : []);
  for (const item of items) {
    const key = projectLoader?.projectKeyFor(fileOf(item)) ?? '';
    groups.set(key, [...(groups.get(key) ?? []), item]);
  }
  return groups;
}

// ===========================================================================
// Request Handlers
// ===========================================================================

/**
 * Handle the 'init' action - initialize the TypeScript project
 */
function handleInit(request: SidecarRequest & { action: 'init' }): InitResponse {
  const startTime = performance.now();

  try {
    log(`Initializing with repo_root: ${request.repo_root}`);

    // Re-init re-scopes the sidecar to another root: drop everything built
    // over the previous project before resolving the new one.
    components = new Map();
    initDigest = requestDigest(request);
    projectLoader = new ProjectLoader({
      repoRoot: request.repo_root,
      tsconfigPath: request.tsconfig_path,
      scanRoot: request.scan_root,
      tsconfigSnapshot: request.tsconfig_snapshot,
      pinnedDependencies: request.pinned_dependencies,
      workspaceSource: request.workspace_source,
    });

    const result = projectLoader.load();

    if (!result.success) {
      return {
        request_id: request.request_id,
        status: 'error',
        errors: [result.error || 'Unknown initialization error'],
        init_time_ms: result.initTimeMs,
      };
    }

    // The project and everything that reads it are built by the first request
    // that needs them, so readiness costs the same on a bare checkout as on
    // one with its dependencies installed (carrick#749).

    initTimeMs = result.initTimeMs || Math.round(performance.now() - startTime);

    log(`Initialization complete in ${initTimeMs}ms`);

    const addon = tsrsAddonPresence();
    return {
      request_id: request.request_id,
      status: 'ready',
      init_time_ms: initTimeMs,
      type_engine_available: addon.available,
      ...(addon.available ? {} : { type_engine_signal: addon.signal }),
    };
  } catch (err) {
    const error = err instanceof Error ? err.message : String(err);
    logError(`Initialization failed: ${error}`);

    return {
      request_id: request.request_id,
      status: 'error',
      errors: [error],
      init_time_ms: Math.round(performance.now() - startTime),
    };
  }
}

/**
 * Handle the 'bundle' action - bundle explicit types (legacy)
 */
function handleBundle(request: SidecarRequest & { action: 'bundle' }): BundleResponse {
  try {
    log(`Bundling ${request.symbols.length} symbol(s)`);

    // A symbol named by a path is bundled from the program of the project
    // that owns that file (carrick#1604).
    const results = [...byProject(request.symbols, (symbol) => symbol.source_file)].map(
      ([key, symbols]) => {
        const { typeBundler } = projectComponents(key);
        writeProgress(request.request_id, 'bundle', 'program ready');
        return typeBundler.bundle(symbols);
      }
    );
    const result = results.length === 1 ? results[0] : mergeBundles(results);

    if (!result.success) {
      return {
        request_id: request.request_id,
        status: 'error',
        dts_content: result.dts_content,
        manifest: result.manifest,
        symbol_failures: result.symbol_failures,
        errors: result.errors,
      };
    }

    return {
      request_id: request.request_id,
      status: 'success',
      dts_content: result.dts_content,
      manifest: result.manifest,
      symbol_failures: result.symbol_failures,
    };
  } catch (err) {
    const error = err instanceof Error ? err.message : String(err);
    logError(`Bundle failed: ${error}`);

    return {
      request_id: request.request_id,
      status: 'error',
      errors: [error],
    };
  }
}

/**
 * Handle the 'capture_v2' action - v2 "tsc as serializer" capture.
 * Stateless by design: unlike bundle/infer it needs no init'd ts-morph
 * project, only the repo's own tsconfig — this is the point of v2. The
 * capture bundle behind this action is the seam ("seam, not split"): this
 * dispatcher call is the only non-type reach-in.
 */
function handleCaptureV2(request: SidecarRequest & { action: 'capture_v2' }): CaptureV2Response {
  try {
    log(`capture_v2 for service '${request.service_name}' (${request.anchors.length} anchor(s))`);
    // A frame for each stage as the capture reaches it, and within a stage
    // (one report per anchor) at most one per interval.
    let stage: string | undefined;
    const withinStage = atMostEvery(PROGRESS_INTERVAL_MS, (phase: string, message: string) =>
      writeProgress(request.request_id, phase, message)
    );
    const result = captureStub({
      repoRoot: request.repo_root,
      serviceName: request.service_name,
      anchors: request.anchors,
      outDir: request.out_dir,
      tsconfigPath: request.tsconfig_path,
      scanRoot: request.scan_root,
      backfillTexts: request.backfill_texts,
      backfillOutDir: request.backfill_out_dir,
      onProgress: (phase, message) => {
        if (phase === stage) return withinStage(phase, message);
        stage = phase;
        writeProgress(request.request_id, phase, message);
      },
    });
    return {
      request_id: request.request_id,
      status: result.success ? 'success' : 'error',
      result,
      errors: result.errors.length > 0 ? result.errors : undefined,
    };
  } catch (err) {
    const error = err instanceof Error ? err.message : String(err);
    logError(`capture_v2 failed: ${error}`);
    return {
      request_id: request.request_id,
      status: 'error',
      errors: [error],
    };
  }
}

/**
 * Handle the 'warm_capture' action: read the files a capture of this service
 * will be built from, so the `capture_v2` asked next of this process does not.
 */
function handleWarmCapture(request: SidecarRequest & { action: 'warm_capture' }): WarmCaptureResponse {
  try {
    const startTime = performance.now();
    const warmed = warmCapture({
      repoRoot: request.repo_root,
      tsconfigPath: request.tsconfig_path,
      scanRoot: request.scan_root,
      files: request.files,
    });
    log(
      `warm_capture kept ${warmed.kept} file(s) in ${Math.round(performance.now() - startTime)}ms` +
        (warmed.skipped ? ` (${warmed.skipped})` : '')
    );
    return { request_id: request.request_id, status: 'success', ...warmed };
  } catch (err) {
    // Nothing depends on it: the capture reads its own files.
    const error = err instanceof Error ? err.message : String(err);
    logError(`warm_capture failed: ${error}`);
    return { request_id: request.request_id, status: 'error', errors: [error] };
  }
}

/**
 * Handle the 'check_v2' action - v2 "tsc as judge" compatibility check.
 *
 * Async by necessity: the vendored pnpm install can exceed the Rust client's
 * read deadline, and running it off the event loop (spawn, not execSync) keeps
 * the sidecar responsive. Emits `status: 'progress'` keepalive frames during
 * install/check and one terminal `success`/`error` frame. Writes its own
 * frames, so processLine hands off and does not write a response for it.
 */
async function handleCheckV2Async(
  request: SidecarRequest & { action: 'check_v2' }
): Promise<void> {
  let phase = 'assembling';
  const keepalive = setInterval(() => {
    writeProgress(request.request_id, phase, `check ${phase}`);
  }, 1500);
  keepalive.unref();
  try {
    log(`check_v2: ${request.stubs.length} stub(s), ${request.pairs.length} pair(s)`);
    const result = await answerThroughStopsAsync({
      answer: () =>
        runCheck(
          {
            stubs: request.stubs,
            pairs: request.pairs,
            workspaceRoot: request.workspace_root,
            cleanup: request.keep_workspace !== true,
          },
          (p) => {
            phase = p;
          }
        ),
      rebuild: rebuildPrograms,
      failed: (reason) => {
        throw new CompilerStoppedError(reason);
      },
      log: logError,
    });
    clearInterval(keepalive);
    const response: CheckV2Response = {
      request_id: request.request_id,
      status: result.success ? 'success' : 'error',
      result,
      errors: result.errors.length > 0 ? result.errors : undefined,
    };
    writeResponse(response);
  } catch (err) {
    clearInterval(keepalive);
    const error = err instanceof Error ? err.message : String(err);
    logError(`check_v2 failed: ${error}`);
    writeResponse({
      request_id: request.request_id,
      status: 'error',
      errors: [error],
      ...(err instanceof CompilerStoppedError ? { code: COMPILER_STOPPED } : {}),
    });
  }
}

/**
 * An `infer` under the tsrs engine (`CARRICK_TYPE_ENGINE=tsrs`): the request
 * answers on tsrs, and a question tsrs raises a signal on is read again on
 * TypeScript 6 alone (`answerQuestion`). A signal that leaves the engine
 * unusable, or one outside any question, hands back the whole request. The
 * first request of the process writes the shadow and opens the bridge. One
 * line per request says which engine answered, how many questions each did,
 * and the hand-back signals by name.
 */
function inferOnTsrs<T>(groups: Map<string, readonly InferRequestItem[]>, questions: number, inferAll: () => T[]): T[] {
  const loader = initializedLoader();
  // The files an item makes the inferrer load join the shadow's program (only the default program has one).
  const defaultProgram = [...groups.keys()].every((key) => key === '');
  const used = tsrsEngine(loader, log, defaultProgram ? filesItemsLoad(loader.getRepoRoot(), [...groups.values()].flat()) : []);
  let signal: string;
  let engineRan = false;
  let whereRaised: string | undefined;
  if ('signal' in used) signal = used.signal;
  // The shadow is the loader's default program: another project's program (a monorepo package) is not in it.
  else if ([...groups.keys()].some((key) => key !== '')) signal = 'not_default_program';
  else {
    const answered = answerOnTsrs(used.facade, inferAll);
    if (!('signal' in answered)) {
      const { handedBack } = answered;
      log(
        `infer engine: tsrs (${used.facade.calls} bridge call(s), ` +
          `${used.facade.programBuildsInPass} TypeScript 6 program build(s) in the unwidened pass) ` +
          handBackCounts(questions - handedBack.questions.size, handedBack.questions.size, handedBack.readings, handedBack.signals)
      );
      logBridgeStats(used.bridge);
      if (handedBack.signals.length > 0) keepFallbackResponse(answered.results, handedBack.signals.join('; '));
      return answered.results;
    }
    signal = answered.signal;
    engineRan = true;
    logBridgeStats(used.bridge);
    whereRaised = answered.where;
  }
  log(`infer engine: ts6 (${signalName(signal)}) ${handBackCounts(0, questions, 0, [signal])}`);
  if (whereRaised !== undefined) log(`infer engine: the hand-back signal was raised ${whereRaised}`);
  const results = inferAll();
  // Only a request the engine started is worth keeping (a lossy fall-back is compared with a clean run).
  if (engineRan) keepFallbackResponse(results, signal);
  return results;
}

/**
 * The files the inferrer can load for these items, in item order: each item's file, then its through-call's file
 * (the two it reads by path, type-inferrer.ts `getSourceFile`). `.js`-family files are left out: the inferrer
 * never reads them.
 */
function filesItemsLoad(repoRoot: string, items: readonly InferRequestItem[]): string[] {
  const files = items.flatMap((item) => [item.file_path, item.through_call?.file_path]);
  return files
    .filter((file): file is string => file !== undefined && !/\.(js|jsx|mjs|cjs)$/.test(file))
    .map((file) => path.resolve(repoRoot, file));
}

/**
 * The engine line's counts: questions answered on tsrs and handed back to TypeScript 6, unwidened re-reads
 * handed back, and each hand-back signal by name with its count (no file name or type text).
 */
function handBackCounts(onTsrs: number, handedBack: number, readings: number, signals: readonly string[]): string {
  const byName = new Map<string, number>();
  for (const signal of signals) byName.set(signalName(signal), (byName.get(signalName(signal)) ?? 0) + 1);
  const named = [...byName].map(([name, count]) => `${name}=${count}`).join(', ');
  return (
    `${onTsrs} question(s) on tsrs, ${handedBack} handed back to ts6, ${readings} unwidened reading(s) handed back; ` +
    `signals: ${named || 'none'}`
  );
}

/** The response a hand-back gave, kept beside the run (#5440): `signal` names what was handed back and why. */
function keepFallbackResponse(results: unknown, signal: string): void {
  const saved = saveFallbackResponse(results, signal, fs.realpathSync(os.tmpdir()));
  if (saved) log(`infer engine: fall-back response saved to ${saved}`);
}

/** One log line per counter row; a session's cumulative counters (a scan sends one infer per process). */
function logBridgeStats(bridge: { stats(): BridgeStats | undefined }): void {
  const stats = bridge.stats();
  if (stats) for (const line of bridgeStatsLines(stats)) log(line);
}

/**
 * Handle the 'infer' action - infer implicit types
 */
function handleInfer(request: SidecarRequest & { action: 'infer' }): InferResponse {
  try {
    log(`Inferring ${request.requests.length} type(s)`);

    const groups = byProject(request.requests, (item) => item.file_path);
    const cacheKey = inferAnswerKey(request, groups);
    if (cacheKey) {
      const served = servedAnswer(cacheKey);
      if (served) {
        log(`Inferred ${request.requests.length} type(s) from the kept answer (carrick#2843)`);
        return { request_id: request.request_id, ...served };
      }
    }

    // One count for the request, whichever programs its items span.
    let done = 0;
    let readingSteps = 0;
    const report = atMostEvery(PROGRESS_INTERVAL_MS, () =>
      writeProgress(
        request.request_id,
        'infer',
        readingSteps === 0
          ? `${done} of ${request.requests.length}`
          : `${done} of ${request.requests.length}, unwidened reading step ${readingSteps}`
      )
    );
    const inferAll = () => {
      done = 0;
      readingSteps = 0;
      return [...groups].map(([key, items]) => {
        const built = projectComponents(key);
        return built.typeInferrer.infer(
          items,
          request.extraction_config,
          () => {
            done += 1;
            report();
          },
          request.model_symbols,
          labelledMembersFor(built, key, items, request.server_claims),
          () => {
            readingSteps += 1;
            report();
          },
          request.framework_packages
        );
      });
    };
    const results = tsrsEngineSelected() ? inferOnTsrs(groups, request.requests.length, inferAll) : inferAll();
    const result =
      results.length === 1
        ? results[0]
        : (() => {
            const inferred_types = results.flatMap((r) => r.inferred_types ?? []);
            const errors = results.flatMap((r) => r.errors ?? []);
            return {
              success: errors.length === 0 || inferred_types.length > 0,
              inferred_types,
              errors: errors.length > 0 ? errors : undefined,
            };
          })();

    const answer: KeptAnswer = {
      status: result.success ? 'success' : 'error',
      inferred_types: result.inferred_types,
      errors: result.errors,
    };
    if (cacheKey) keepAnswer(cacheKey, [...groups.keys()], answer);
    return {
      request_id: request.request_id,
      ...answer,
      // Beside the answers and never in them: what the requests cost, for
      // the caller's log (carrick#1985).
      infer_timing: mergeInferTimings(results.map((r) => r.timing)),
    };
  } catch (err) {
    const error = err instanceof Error ? err.message : String(err);
    logError(`Inference failed: ${error}`);

    return {
      request_id: request.request_id,
      status: 'error',
      errors: [error],
    };
  }
}

/**
 * carrick#2843: what a kept answer to `request` is read against, or
 * `undefined` when no answer to it is kept: the cache is off, the request
 * reads server-framework claims (in a program the record does not cover),
 * the project resolves through a module graph read outside the compiler, or
 * a request before this one built a program it is answered in (its roots
 * then depend on that request).
 */
function inferAnswerKey(
  request: SidecarRequest & { action: 'infer' },
  groups: Map<string, InferRequestItem[]>
): AnswerKey | undefined {
  const dir = inferCacheDir();
  if (!dir) return undefined;
  const loader = initializedLoader();
  if (loader.resolvesThroughModuleGraph()) return undefined;
  for (const [key, items] of groups) {
    if (loader.isBuilt(key) || components.has(key)) return undefined;
    if (
      request.server_claims &&
      request.server_claims.checks.length > 0 &&
      items.some((item) => ROUTE_ROW_KINDS.has(item.infer_kind))
    ) {
      return undefined;
    }
  }
  return { dir, repoRoot: loader.getRepoRoot(), init: initDigest, request: requestDigest(request) };
}

/**
 * carrick#2843: the kept answer for `key` when every program it was read in
 * is, built again now, the same program. Each is built from its tsconfig and
 * given the roots the kept one had, in order. A rebuild does not change a
 * program's roots (carrick#3146), so a match leaves the program the inference
 * would have left. A program that does not match is dropped again, so the
 * inference that follows builds it as it would have with no cache.
 */
function servedAnswer(key: AnswerKey): KeptAnswer | undefined {
  const entry = readEntry(key);
  if (!entry) return undefined;
  // A file that changed on disk is found without building a program.
  for (const kept of entry.programs) {
    const changedFile = changedSource(kept);
    if (changedFile) {
      log(`The kept infer answer was read in a program that has changed (${changedFile}): inferring again (carrick#2843)`);
      return undefined;
    }
  }
  const loader = initializedLoader();
  const touched: string[] = [];
  let same = true;
  let changed = 'a root file it could not read';
  for (const kept of entry.programs) {
    touched.push(kept.key);
    const project = loader.getProjectFor(kept.key);
    addProgramFiles(project, kept.roots, () => {
      same = false;
    });
    if (!same) break;
    const now = programRecord(kept.key, project);
    const difference = programDifference(kept, now);
    if (difference) {
      same = false;
      changed = difference;
      break;
    }
  }
  if (same) return entry.answer;
  for (const programKey of touched) loader.releaseProjectFor(programKey);
  log(`The kept infer answer was read in a program that has changed (${changed}): inferring again (carrick#2843)`);
  return undefined;
}

/** carrick#2843: keep `answer` for `key`, with the programs it was read in as they stand. */
function keepAnswer(key: AnswerKey, programKeys: string[], answer: KeptAnswer): void {
  if (!keepable(answer) || compilerStopped()) return;
  try {
    const loader = initializedLoader();
    writeEntry(
      key,
      programKeys.map((programKey) => programRecord(programKey, loader.getProjectFor(programKey))),
      answer
    );
  } catch (err) {
    // Keeping an answer never costs the answer.
    logError(`The infer answer was not kept: ${err instanceof Error ? err.message : String(err)}`);
  }
}

/**
 * How long reading one program's server-framework labels may take: as
 * long as a verify_library_claims request, since the reading builds a
 * program of its own. Labels it does not reach are not read.
 */
const SERVER_CLAIMS_BUDGET_MS = 600_000;

/** The infer kinds a route row asks: only these read a handler's parameters (carrick#2674). */
const ROUTE_ROW_KINDS: ReadonlySet<string> = new Set(['response_body', 'request_body']);

/**
 * carrick#2674: the members an `infer` request's server-framework claims
 * name, verified again in a program of their own beside the inferrer's for
 * `key` (`readServerLabels`). Undefined when the request carries none, or
 * the group asks no route row, so the inferrer reads nothing new. Read once
 * per program and claims.
 */
function labelledMembersFor(
  built: ProjectComponents,
  key: string,
  items: readonly InferRequestItem[],
  claims: ServerClaims | undefined
): LabelledMembers | undefined {
  if (!claims || claims.checks.length === 0) return undefined;
  if (!items.some((item) => ROUTE_ROW_KINDS.has(item.infer_kind))) return undefined;
  const cacheKey = JSON.stringify(claims);
  let labels = built.labelledMembers.get(cacheKey);
  if (!labels) {
    const loader = initializedLoader();
    labels = readServerLabels(
      {
        getRepoRoot: () => loader.getRepoRoot(),
        scriptProjectFor: (owner) => loader.scriptProjectFor(owner),
        packageDirectoryOf: (file) => loader.packageDirectoryOf(file),
        resolveModule: (name, from, options) => loader.resolveThroughGraph(name, from, options),
      },
      key,
      claims,
      SERVER_CLAIMS_BUDGET_MS,
      log
    );
    built.labelledMembers.set(cacheKey, labels);
  }
  return labels;
}

/**
 * How long one retype_check request may spend before the items it has not
 * reached abstain: well inside the scanner's 900s read deadline.
 */
const RETYPE_BUDGET_MS = 600_000;

/**
 * Handle the 'retype_check' action - judge untyped consumer calls by retyping
 * them with the producer's response type (carrick#1491)
 */
function handleRetypeCheck(
  request: SidecarRequest & { action: 'retype_check' }
): RetypeCheckResponse {
  try {
    log(`Retyping ${request.items.length} consumer call(s)`);
    const budget = request.budget_ms ?? RETYPE_BUDGET_MS;
    const groups = byProject(
      request.items.map((item, index) => ({ item, index })),
      ({ item }) => item.file_path
    );
    const deadline = performance.now() + budget;
    const outcomes = new Array<RetypeOutcome>(request.items.length);
    // One count for the request, whichever programs its items span, reported
    // as `infer` reports its batch (carrick#1914, carrick#1945).
    let judged = 0;
    const report = atMostEvery(PROGRESS_INTERVAL_MS, () =>
      writeProgress(request.request_id, 'retype', `${judged} of ${request.items.length}`)
    );
    const onJudged = () => {
      judged += 1;
      report();
    };
    for (const [key, entries] of groups) {
      // One budget for the request, whichever programs it spans.
      const remaining = groups.size === 1 ? budget : Math.max(0, deadline - performance.now());
      projectComponents(key)
        .retyper.run(entries.map(({ item }) => item), remaining, onJudged)
        .forEach((outcome, position) => {
          outcomes[entries[position].index] = outcome;
        });
    }
    return { request_id: request.request_id, status: 'success', outcomes };
  } catch (err) {
    const error = err instanceof Error ? err.message : String(err);
    logError(`Retype check failed: ${error}`);
    return { request_id: request.request_id, status: 'error', errors: [error] };
  }
}

/**
 * Handle the 'retype_prescreen' action - say, per consumer call, the reason
 * the retype abstains for before any rewrite, read in the program the scan
 * analysed (carrick#3132)
 */
function handleRetypePrescreen(
  request: SidecarRequest & { action: 'retype_prescreen' }
): RetypePrescreenResponse {
  try {
    const groups = byProject(
      request.items.map((item, index) => ({ item, index })),
      ({ item }) => item.file_path
    );
    const answers = new Array<Omit<RetypePrescreen, 'item_id'>>(request.items.length);
    for (const [key, entries] of groups) {
      projectComponents(key)
        .retyper.prescreen(entries.map(({ item }) => item))
        .forEach((answer, position) => {
          answers[entries[position].index] = answer;
        });
    }
    return {
      request_id: request.request_id,
      status: 'success',
      prescreens: request.items.map((item, index) => ({
        item_id: item.item_id,
        ...answers[index],
      })),
    };
  } catch (err) {
    const error = err instanceof Error ? err.message : String(err);
    logError(`Retype prescreen failed: ${error}`);
    return { request_id: request.request_id, status: 'error', errors: [error] };
  }
}

/**
 * How long one verify_client_semantics or verify_library_claims request may
 * spend before the checks it has not reached come back `unchecked` with reason
 * `budget`. The first request on a service may pay the program build, which
 * counts against it; the checks themselves are cheap. Well inside the
 * scanner's 900s read deadline.
 */
const SEMANTICS_BUDGET_MS = 600_000;

/**
 * Handle the 'verify_client_semantics' action - check HTTP client-library
 * claims against each package's type declarations (carrick#1564). Each check
 * is converted into the shared claim shape and answered by the same verifier
 * as `verify_library_claims`, with the #1564 checks and reasons.
 */
function handleVerifyClientSemantics(
  request: SidecarRequest & { action: 'verify_client_semantics' }
): VerifyClientSemanticsResponse {
  try {
    const verifiers = serviceVerifiers();
    const fromDir = path.resolve(projectLoader!.getRepoRoot(), request.from_dir);
    log(`Verifying ${request.checks.length} client-semantics claim(s) from ${fromDir}`);
    const { semantics, modules } = runInPrograms(
      verifiers,
      fromDir,
      request.checks.map(httpCheck),
      request.budget_ms ?? SEMANTICS_BUDGET_MS
    );
    return {
      request_id: request.request_id,
      status: 'success',
      semantics,
      semantics_modules: modules,
    };
  } catch (err) {
    const error = err instanceof Error ? err.message : String(err);
    logError(`Client-semantics check failed: ${error}`);
    return { request_id: request.request_id, status: 'error', errors: [error] };
  }
}

/**
 * A verifier over a program built from another service's tsconfig: its
 * compiler options, none of its files (the `scripts` build kind), so the probe
 * file is the only root. Nothing keeps the program; it is garbage once the
 * request that asked for it has answered. Module resolution still goes through
 * this process's loader, as the default program's does.
 *
 * @throws if the tsconfig cannot be read
 */
function probeOnlyVerifier(tsconfigPath: string): LibraryClaimsVerifier {
  const loader = initializedLoader();
  const configPath = path.resolve(loader.getRepoRoot(), tsconfigPath);
  if (!fs.existsSync(configPath)) throw new Error(`tsconfig_path ${configPath} does not exist`);
  return scriptVerifier(configPath);
}

/** A verifier over the `scripts` program of the project behind `key` (`ProjectLoader.scriptProjectFor`). */
function scriptVerifier(key: string): LibraryClaimsVerifier {
  const loader = initializedLoader();
  return new LibraryClaimsVerifier(loader.scriptProjectFor(key), {
    packageDirectoryOf: (file) => loader.packageDirectoryOf(file),
    resolveModule: (name, from, options) => loader.resolveThroughGraph(name, from, options),
  });
}

/**
 * One verifier per program the service's files are typed under
 * (`ProjectLoader.serviceProjectKeys`, carrick#4932), for `runInPrograms`:
 * the service's own program where its tsconfig owns files, and a probe-only
 * program of each other owner's options, dropped with the request. A
 * solution config owns no file, so its empty options judge nothing.
 */
function serviceVerifiers(): LibraryClaimsVerifier[] {
  return initializedLoader()
    .serviceProjectKeys()
    .map((key) => (key === '' ? projectComponents().claimsVerifier : scriptVerifier(key)));
}

/**
 * Handle the 'verify_library_claims' action - check library claims of every
 * role against each package's own declarations (carrick#1616). One verdict
 * per check, in request order.
 */
function handleVerifyLibraryClaims(
  request: SidecarRequest & { action: 'verify_library_claims' }
): VerifyLibraryClaimsResponse {
  const started = performance.now();
  try {
    // A named tsconfig is judged in a probe-only program of its own options,
    // built for this request and dropped with it (carrick#4472); the service's
    // own program is not built for it.
    const verifiers =
      request.tsconfig_path === undefined ? serviceVerifiers() : [probeOnlyVerifier(request.tsconfig_path)];
    // The verifier's budget starts now, and so does the scanner's wait.
    writeProgress(request.request_id, 'verify_library_claims', 'program ready');
    const fromDir = path.resolve(projectLoader!.getRepoRoot(), request.from_dir);
    log(`Verifying ${request.checks.length} library claim(s) from ${fromDir}`);
    const { semantics, modules } = runInPrograms(
      verifiers,
      fromDir,
      request.checks,
      request.budget_ms ?? SEMANTICS_BUDGET_MS,
      request.scan_root
    );
    return {
      request_id: request.request_id,
      status: 'success',
      verdicts: semantics,
      modules,
      duration_ms: Math.round(performance.now() - started),
    };
  } catch (err) {
    const error = err instanceof Error ? err.message : String(err);
    logError(`Library-claims check failed: ${error}`);
    return { request_id: request.request_id, status: 'error', errors: [error] };
  }
}

/** Entries a surface listing keeps per package when the request names no cap. */
const SURFACE_MAX_ENTRIES = 1000;

/**
 * Handle the 'list_library_surface' action - each specifier's declared
 * surface, read with the verifier's predicates, and the full-surface hash
 * (carrick#1660).
 */
function handleListLibrarySurface(
  request: SidecarRequest & { action: 'list_library_surface' }
): ListLibrarySurfaceResponse {
  try {
    const { claimsVerifier } = projectComponents();
    const fromDir = path.resolve(projectLoader!.getRepoRoot(), request.from_dir);
    log(`Listing the declared surface of ${request.packages.length} specifier(s) from ${fromDir}`);
    const { surfaces, surface_sha256 } = claimsVerifier.listSurface(
      fromDir,
      request.packages,
      request.max_entries ?? SURFACE_MAX_ENTRIES,
      request.exports ?? {},
      { handlers: request.handlers, types: request.types, resultCandidates: request.result_candidates, maxHandlerMembers: request.max_handler_members, foreignMakerBudget: request.foreign_maker_budget }
    );
    return { request_id: request.request_id, status: 'success', surfaces, surface_sha256 };
  } catch (err) {
    const error = err instanceof Error ? err.message : String(err);
    logError(`Surface listing failed: ${error}`);
    return { request_id: request.request_id, status: 'error', errors: [error] };
  }
}

/**
 * Handle the 'resolve_definitions' action - resolve surface aliases from a
 * v2 capture stub package's declaration tree. Stateless, as `capture_v2` is:
 * it needs no init and builds no project but the stub's own.
 */
function handleResolveDefinitions(
  request: SidecarRequest & { action: 'resolve_definitions' },
): ResolveDefinitionsResponse {
  try {
    log(`Resolving ${request.aliases.length} type alias(es) from ${request.stub_dir}`);

    const results = definitionResolver.resolveFromStub(
      request.stub_dir,
      request.aliases,
      request.graphql_types,
    );

    return {
      request_id: request.request_id,
      status: 'success',
      definitions: results.map((r) => ({
        type_alias: r.type_alias,
        definition: r.definition,
        expanded: r.expanded,
      })),
    };
  } catch (err) {
    const error = err instanceof Error ? err.message : String(err);
    logError(`Definition resolution failed: ${error}`);

    return {
      request_id: request.request_id,
      status: 'error',
      errors: [error],
    };
  }
}

/**
 * Handle the 'list_program_files' action - the root files the default
 * project's program was built from, in order (carrick#2027). It is the only
 * program a request grows: a file a referenced project owns is in that
 * project's program from its tsconfig, so a program built for an owning
 * project (carrick#1604) holds the same files in every process. A process
 * that has not built the default project lists nothing, and does not build
 * it to answer.
 */
function handleListProgramFiles(
  request: SidecarRequest & { action: 'list_program_files' }
): ListProgramFilesResponse {
  try {
    const project = initializedLoader().builtProject();
    const files = project ? listProgramFiles(project) : [];
    log(`Listing ${files.length} program file(s)`);
    return { request_id: request.request_id, status: 'success', files };
  } catch (err) {
    const error = err instanceof Error ? err.message : String(err);
    logError(`Listing program files failed: ${error}`);
    return { request_id: request.request_id, status: 'error', errors: [error] };
  }
}

/**
 * Handle the 'write_shadow' action: write the service's program as the shadow
 * tree a held-open compiler reads (held-shadow.ts). Builds the default
 * project if the process has not, reads it, and changes nothing in the
 * checkout.
 */
function handleWriteShadow(request: SidecarRequest & { action: 'write_shadow' }): WriteShadowResponse {
  try {
    const loader = initializedLoader();
    const startTime = performance.now();
    const result = writeShadow(loader, request.out_dir, request.graphql);
    log(`Wrote the shadow of ${result.own_files.length} own file(s) in ${Math.round(performance.now() - startTime)}ms`);
    return { request_id: request.request_id, status: 'success', ...result };
  } catch (err) {
    const error = err instanceof Error ? err.message : String(err);
    logError(`Writing the shadow failed: ${error}`);
    return { request_id: request.request_id, status: 'error', errors: [error] };
  }
}

/**
 * Handle the 'find_site' action: the capture's own site finder over the
 * caller's two texts (site-find.ts). Reads no program and no disk.
 */
function handleFindSite(request: SidecarRequest & { action: 'find_site' }): FindSiteResponse {
  try {
    return { request_id: request.request_id, status: 'success', ...findSite(request) };
  } catch (err) {
    const error = err instanceof Error ? err.message : String(err);
    logError(`Finding the site failed: ${error}`);
    return { request_id: request.request_id, status: 'error', errors: [error] };
  }
}

/**
 * Handle the 'reach_graph' action - the import graph of every program the
 * process has built, the default one and each owning project's (carrick#3100).
 * A process that has built none builds the default one, so a replay can ask
 * after `init` alone. Paths are relative to the scan root.
 */
function handleReachGraph(request: SidecarRequest & { action: 'reach_graph' }): ReachGraphResponse {
  try {
    const loader = initializedLoader();
    const startTime = performance.now();
    if (loader.builtProjects().length === 0) loader.getProject();
    const root = loader.getScanRoot();
    const graph = serialiseGraph(
      mergeGraphs(loader.builtProjects().map((project) => importGraphOf(project.getProgram().compilerObject, root)))
    );
    log(`Read the import graph of ${graph.files.length} file(s) in ${Math.round(performance.now() - startTime)}ms`);
    return { request_id: request.request_id, status: 'success', version: 1, graph };
  } catch (err) {
    const error = err instanceof Error ? err.message : String(err);
    logError(`Reading the import graph failed: ${error}`);
    return { request_id: request.request_id, status: 'error', errors: [error] };
  }
}

/**
 * Handle the 'reach' action - the files a set of edits can reach in a graph
 * `reach_graph` wrote (carrick#3100). Reads no program.
 */
function handleReach(request: SidecarRequest & { action: 'reach' }): ReachResponse {
  try {
    const answer = reach(request.graph, request.changes);
    return { request_id: request.request_id, status: 'success', ...answer };
  } catch (err) {
    const error = err instanceof Error ? err.message : String(err);
    logError(`Reach failed: ${error}`);
    return { request_id: request.request_id, status: 'error', errors: [error] };
  }
}

/**
 * Handle the 'add_program_files' action - add the given files to the default
 * project's program in the given order, rebuilding it at most once
 * (carrick#2027). A file a referenced project owns is skipped, as an `infer`
 * on it would never add it to this program: its owner's program already holds
 * it.
 */
function handleAddProgramFiles(
  request: SidecarRequest & { action: 'add_program_files' }
): AddProgramFilesResponse {
  try {
    const loader = initializedLoader();
    const startTime = performance.now();
    const files = request.files
      .map((file) => path.resolve(loader.getRepoRoot(), file))
      .filter((file) => loader.projectKeyFor(file) === '');
    const added =
      files.length === 0
        ? 0
        : addProgramFiles(loader.getProject(), files, (file, reason) =>
            logError(`Not added to the program: ${file}: ${reason}`)
          );
    log(
      `Added ${added} of ${request.files.length} file(s) to the program in ` +
        `${Math.round(performance.now() - startTime)}ms`
    );
    return { request_id: request.request_id, status: 'success', added };
  } catch (err) {
    const error = err instanceof Error ? err.message : String(err);
    logError(`Adding program files failed: ${error}`);
    return { request_id: request.request_id, status: 'error', errors: [error] };
  }
}

/**
 * Handle the 'apply_changed_files' action - set a diff's changed files, which
 * the caller has put on disk, in every program this process has built
 * (changed-files.ts), so later requests answer as a process started on the
 * changed tree would. A diff a text edit cannot express is refused whole and
 * changes nothing; the caller then answers it with a cold process.
 */
function handleApplyChangedFiles(
  request: SidecarRequest & { action: 'apply_changed_files' }
): ApplyChangedFilesResponse {
  try {
    const loader = initializedLoader();
    const refused = changedFileRefusals(request.files, loader.getRepoRoot(), loader.resolvesThroughModuleGraph());
    if (refused.length > 0) {
      log(`Changed files refused: ${refused.map((r) => `${r.path} (${r.reason})`).join(', ')}`);
      return { request_id: request.request_id, status: 'success', applied: false, refused };
    }
    const files = request.files.map((file) => path.resolve(loader.getRepoRoot(), file.path));
    const result = setChangedTexts(loader.builtProjects(), files);
    // Everything built over the old programs is built again over the new ones,
    // as a cold process builds it.
    components = new Map();
    forgetInstalledPackageExports();
    log(`program rebuilt in ${result.rebuiltMs} ms after ${result.files} files`);
    return {
      request_id: request.request_id,
      status: 'success',
      applied: true,
      files: result.files,
      programs: result.programs,
      rebuilt_ms: result.rebuiltMs,
    };
  } catch (err) {
    // A file read or set failed part way: no built program can be trusted.
    // Drop them all, so the next request builds each from disk as a cold
    // process would.
    projectLoader?.releaseAllProjects();
    components = new Map();
    const error = err instanceof Error ? err.message : String(err);
    logError(`Applying changed files failed: ${error}`);
    return { request_id: request.request_id, status: 'error', errors: [error] };
  }
}

/**
 * An `implementations` under the tsrs engine: one signal hands back the whole request. The queries' files are
 * not added to the program first (as `infer`'s are): a file outside it is an answer here (`not_in_program`).
 */
function implementationsOnTsrs(
  loader: ProjectLoader,
  queries: readonly ImplementationsQuery[],
  find: (facade?: TsrsFacade) => ImplementationsAnswer[]
): ImplementationsAnswer[] {
  let signal: string;
  // The shadow is the loader's default program: another project's program (a monorepo package) is not in it.
  if (queries.some((query) => loader.projectKeyFor(path.resolve(query.file)) !== '')) signal = 'not_default_program';
  else {
    const used = tsrsEngine(loader, log);
    if ('signal' in used) signal = used.signal;
    else {
      const answered = answerOnTsrs(used.facade, () => find(used.facade));
      // `infer` asks the same engine next: it must read what it would have read had this not been asked.
      used.facade.dropChecker();
      logBridgeStats(used.bridge);
      if (!('signal' in answered)) {
        log(`implementations engine: tsrs (${used.facade.calls} bridge call(s))`);
        return answered.results;
      }
      signal = answered.signal;
    }
  }
  log(`implementations engine: ts6 (${signalName(signal)})`);
  return find();
}

/**
 * Handle the 'implementations' action - the implementations of the bodyless
 * declaration each call goes through (carrick#2432). Asked of the analysis
 * process: it reads the programs the service's other actions read, and
 * releases none of them.
 */
function handleImplementations(
  request: SidecarRequest & { action: 'implementations' }
): ImplementationsResponse {
  try {
    const loader = initializedLoader();
    let done = 0;
    const report = atMostEvery(PROGRESS_INTERVAL_MS, () =>
      writeProgress(request.request_id, 'implementations', `${done} of ${request.queries.length}`)
    );
    const find = (facade?: TsrsFacade): ImplementationsAnswer[] => {
      done = 0;
      return findImplementations({
        loader,
        scanRoot: request.scan_root,
        queries: request.queries,
        onAnswer: () => {
          done += 1;
          report();
        },
        facade,
      });
    };
    const answers = tsrsEngineSelected() ? implementationsOnTsrs(loader, request.queries, find) : find();
    return { request_id: request.request_id, status: 'success', result: { answers } };
  } catch (err) {
    const error = err instanceof Error ? err.message : String(err);
    logError(`Implementations failed: ${error}`);
    return { request_id: request.request_id, status: 'error', errors: [error] };
  }
}

/**
 * Handle the 'position_rows' action - write the compiler's rows for each
 * call, member access, comparison and identifier of the given files
 * (carrick#2405). Asked of a process of its own: it releases each owner's
 * program once its files are walked, so nothing built before it is kept.
 */
function handlePositionRows(
  request: SidecarRequest & { action: 'position_rows' }
): PositionRowsResponse {
  try {
    const loader = initializedLoader();
    if (request.program_files) {
      const programFiles = new Set(request.program_files);
      const outside = request.files.find((file) => !programFiles.has(file));
      if (outside !== undefined) {
        throw new Error(`program_files does not list the walked file ${outside}`);
      }
    }
    // Built over programs the walk releases; nothing may read them after it.
    components = new Map();
    let done = 0;
    const report = atMostEvery(PROGRESS_INTERVAL_MS, () =>
      writeProgress(request.request_id, 'positions', `${done} of ${request.files.length}`)
    );
    const result = writePositionRows({
      loader,
      files: request.files,
      programFiles: request.program_files,
      onProgramFileSkipped: (file, reason) => logWarn(`position_rows program_files: skipped ${file}: ${reason}`),
      scanRoot: request.scan_root,
      outPath: request.out_path,
      service: request.service,
      onFile: () => {
        done += 1;
        report();
      },
    });
    log(
      `Position rows: ${result.rows} row(s) over ${result.files} file(s), ` +
        `${result.bytes} byte(s), load ${result.load_ms}ms, walk ${result.walk_ms}ms` +
        (result.program_files_skipped > 0 ? `, ${result.program_files_skipped} program file(s) skipped` : '')
    );
    return { request_id: request.request_id, status: 'success', result };
  } catch (err) {
    const error = err instanceof Error ? err.message : String(err);
    logError(`Position rows failed: ${error}`);
    return { request_id: request.request_id, status: 'error', errors: [error] };
  }
}

/**
 * Handle the 'health' action - report initialization status
 */
function handleHealth(request: SidecarRequest & { action: 'health' }): HealthResponse {
  const isReady = projectLoader?.isInitialized() ?? false;

  return {
    request_id: request.request_id,
    status: isReady ? 'ready' : 'not_ready',
    init_time_ms: initTimeMs ?? undefined,
  };
}

/**
 * Handle the 'shutdown' action - exit gracefully
 */
function handleShutdown(request: SidecarRequest & { action: 'shutdown' }): ShutdownResponse {
  log('Shutdown requested');

  // Schedule exit after response is sent
  setImmediate(() => {
    log('Exiting');
    exitAfterDrain(0);
  });

  return {
    request_id: request.request_id,
    status: 'success',
  };
}

// ===========================================================================
// Request Router
// ===========================================================================

/**
 * Route a request to the appropriate handler
 */
function handleRequest(request: SidecarRequest): SidecarResponse {
  switch (request.action) {
    case 'init':
      return handleInit(request);
    case 'bundle':
      return handleBundle(request);
    case 'capture_v2':
      return handleCaptureV2(request);
    case 'warm_capture':
      return handleWarmCapture(request);
    case 'infer':
      return handleInfer(request);
    case 'resolve_definitions':
      return handleResolveDefinitions(request);
    case 'retype_check':
      return handleRetypeCheck(request);
    case 'retype_prescreen':
      return handleRetypePrescreen(request);
    case 'verify_client_semantics':
      return handleVerifyClientSemantics(request);
    case 'verify_library_claims':
      return handleVerifyLibraryClaims(request);
    case 'list_library_surface':
      return handleListLibrarySurface(request);
    case 'list_program_files':
      return handleListProgramFiles(request);
    case 'write_shadow':
      return handleWriteShadow(request);
    case 'find_site':
      return handleFindSite(request);
    case 'reach_graph':
      return handleReachGraph(request);
    case 'reach':
      return handleReach(request);
    case 'apply_changed_files':
      return handleApplyChangedFiles(request);
    case 'add_program_files':
      return handleAddProgramFiles(request);
    case 'position_rows':
      return handlePositionRows(request);
    case 'implementations':
      return handleImplementations(request);
    case 'health':
      return handleHealth(request);
    case 'shutdown':
      return handleShutdown(request);
    default:
      // TypeScript should catch this, but just in case
      return {
        request_id: (request as { request_id: string }).request_id || 'unknown',
        status: 'error',
        errors: [`Unknown action: ${(request as { action: string }).action}`],
      } as ErrorResponse;
  }
}

/**
 * Exit once every byte already written to stdout has left this process.
 * `process.exit` drops what a pipe has not taken yet, and a pipe takes 64 KiB
 * at a time, so an answer larger than that was cut mid-frame. An empty write
 * is queued behind every earlier one; its callback runs when they are done
 * (or failed, when the reader is gone). The timer bounds the wait on a reader
 * that is alive but never reads.
 */
const DRAIN_LIMIT_MS = 10000;
let exiting = false;
function exitAfterDrain(code: number): void {
  if (exiting) return;
  exiting = true;
  setTimeout(() => process.exit(code), DRAIN_LIMIT_MS).unref();
  process.stdout.write('', () => process.exit(code));
}

// ===========================================================================
// Response Writer
// ===========================================================================

/**
 * Write a JSON response to stdout
 */
function writeResponse(response: SidecarResponse): void {
  const json = JSON.stringify(response);
  process.stdout.write(json + '\n');
}

/**
 * Write a non-terminal progress frame. Distinct `status: 'progress'` so
 * clients skip it and wait for the terminal success/error frame; the scanner
 * restarts its deadline for the request on each one (carrick#1914).
 *
 * A synchronous handler calls this between units of its work, with the event
 * loop blocked. The frame still leaves at once: a write this small to a pipe
 * with room in it completes inside the call, and the reader on the other end
 * drains the pipe on its own thread, so there is room. It is written through
 * the same stream as every answer, so a frame can never land inside one.
 */
function writeProgress(requestId: string, phase: string, message: string): void {
  process.stdout.write(
    JSON.stringify({ request_id: requestId, status: 'progress', phase, message }) + '\n'
  );
}

/**
 * Write an error response for an invalid request
 */
function writeErrorResponse(requestId: string, error: string): void {
  const response: ErrorResponse = {
    request_id: requestId,
    status: 'error',
    errors: [error],
  };
  writeResponse(response);
}

// ===========================================================================
// Logging (to stderr only)
// ===========================================================================

function log(message: string): void {
  console.error(`[sidecar] ${message}`);
}

function logWarn(message: string): void {
  console.error(`[sidecar:warn] ${message}`);
}

function logError(message: string): void {
  console.error(`[sidecar:error] ${message}`);
}

// ===========================================================================
// Main Entry Point
// ===========================================================================

/**
 * Process a single line of input
 */
function processLine(line: string): void {
  // Skip empty lines
  const trimmed = line.trim();
  if (!trimmed) return;

  // Parse JSON
  let json: unknown;
  try {
    json = JSON.parse(trimmed);
  } catch (err) {
    logError(`Invalid JSON: ${trimmed}`);
    writeErrorResponse('unknown', `Invalid JSON: ${err instanceof Error ? err.message : String(err)}`);
    return;
  }

  // Validate request
  const parseResult = parseRequest(json);
  if (!parseResult.success) {
    logError(`Invalid request: ${parseResult.error}`);
    writeErrorResponse(
      (json as { request_id?: string })?.request_id || 'unknown',
      parseResult.error
    );
    return;
  }

  // check_v2 runs async (spawned pnpm install + tsc) and writes its own
  // progress + terminal frames; hand off and return.
  if (parseResult.request.action === 'check_v2') {
    void handleCheckV2Async(parseResult.request);
    return;
  }

  const request = parseResult.request;
  if (request.action === 'init') addedFiles = [];
  writeResponse(
    answerThroughStops<SidecarResponse>({
      answer: () => handleRequest(request),
      rebuild: rebuildPrograms,
      failed: (reason) => ({ request_id: request.request_id, status: 'error', errors: [reason], code: COMPILER_STOPPED }),
      log: logError,
    })
  );
  if (request.action === 'add_program_files') addedFiles.push(request);
}

/** How often the sidecar looks for the process that started it. */
const PARENT_CHECK_MS = 1000;

/**
 * Exit once the process that started this one is gone (carrick#2029).
 *
 * Its death closes stdin, which ends this process, unless another process
 * still holds the write end. Then the only sign is that this process has a
 * new parent: whatever adopts it (init, or a subreaper on Linux) has a pid of
 * its own. So the parent at startup is kept and compared, never 1. A process
 * already adopted at startup has no parent to watch, and stdin alone decides.
 *
 * The timer is unref'd: it never keeps an otherwise finished process alive.
 * A handler that blocks the event loop holds it off until it returns.
 */
function exitWhenParentIsGone(): void {
  const startedBy = process.ppid;
  if (startedBy <= 1) return;
  setInterval(() => {
    if (process.ppid !== startedBy) {
      log(`parent ${startedBy} is gone, exiting`);
      exitAfterDrain(0);
    }
  }, PARENT_CHECK_MS).unref();
}

/**
 * Start the message loop
 */
function main(): void {
  log('Process started');

  const rl = readline.createInterface({
    input: process.stdin,
    output: process.stdout,
    terminal: false,
  });

  rl.on('line', processLine);

  rl.on('close', () => {
    log('stdin closed, exiting');
    exitAfterDrain(0);
  });

  exitWhenParentIsGone();

  // Handle process signals
  process.on('SIGINT', () => {
    log('SIGINT received, exiting');
    exitAfterDrain(0);
  });

  process.on('SIGTERM', () => {
    log('SIGTERM received, exiting');
    exitAfterDrain(0);
  });

  // Fail fast on uncaught errors. Continuing after one means serving later
  // requests from a possibly corrupted state and returning garbage types
  // with a success status; exiting surfaces as ProcessDied on the Rust side,
  // which degrades cleanly (scan continues, type_extraction_status records
  // the loss).
  process.on('uncaughtException', (err) => {
    logError(`Uncaught exception (exiting): ${err.message}`);
    logError(err.stack || '');
    exitAfterDrain(1);
  });

  process.on('unhandledRejection', (reason) => {
    // This log is the last diagnostic before exit, so it must be actionable:
    // a bare interpolation renders non-Error reasons as [object Object].
    let detail: string;
    if (reason instanceof Error) {
      detail = reason.stack || reason.message;
    } else {
      try {
        detail = JSON.stringify(reason) ?? String(reason);
      } catch {
        detail = String(reason);
      }
    }
    logError(`Unhandled rejection (exiting): ${detail}`);
    exitAfterDrain(1);
  });
}

// Start the sidecar
main();
