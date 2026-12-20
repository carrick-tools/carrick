/**
 * v2 check core: "tsc as the judge"
 * (docs/reference/type-compat-synthetic-monorepo.md, Check phase).
 *
 * Consumes two or more capture stub packages, assembles a scratch synthetic
 * monorepo, installs pinned deps with the vendored pnpm (isolated linker),
 * generates one probe per matched pair, runs the vendored `tsc` CLI, and
 * classifies diagnostics into the four buckets. Deterministic given the stubs
 * and pairs: verdicts are byte-stable across runs (the scrub pass removes the
 * per-run temp path, and the pair IDs / ordering derive from the pair specs).
 *
 * Seam: this file imports only node builtins, `typescript` (for the version
 * string), and the rest of this bundle. The sidecar reaches it only through
 * ./index.js. The type errors come from the `tsc` CLI's text; what the walks
 * over the same probes add is read through that compiler's API
 * (./type-reader.ts).
 */

import { spawn } from 'node:child_process';
import * as fs from 'node:fs';
import * as path from 'node:path';
import { fileURLToPath } from 'node:url';
import ts from 'typescript';
import type {
  CaptureAliasRecord,
  CheckPairEndpoint,
  CheckOptions,
  CompilerEnd,
  CheckProgressPhase,
  CheckResult,
  CheckStubInput,
  GraphqlTypes,
  CheckVerdict,
  DegradedService,
} from './api.js';
import { buildProbe, unwidenedAliasOf, type ProbePlan } from './check-probe.js';
import {
  classifyPair,
  parseTscOutput,
  type RawDiagnostic,
} from './check-classify.js';
import { scrubPaths, type ScrubContext } from './check-scrub.js';
import { toolEnv } from './tool-env.js';
import {
  assembleWorkspace,
  writeProbes,
  type AssembledWorkspace,
} from './check-workspace.js';
import { buildPoisonIndexes, type StubPoisonIndex } from './check-poison.js';
import { pairForeignFindings, probeDeepFindings } from './check-deep.js';
import { onlyDeclaredOpenMembers } from './deep-walk.js';
import { pairFieldReports } from './check-fields.js';
import { pairDispatchUnions } from './check-union.js';
import {
  DEFAULT_WALK_ANSWER_LIMIT_MS,
  openProbeProgram,
  readNativeProbes,
  WalkFailure,
  type ProbeProgram,
} from './type-reader.js';

export type CheckProgress = (phase: CheckProgressPhase, message: string) => void;

interface SpawnResult {
  code: number | null;
  /** The signal that ended the process, when one did. */
  signal: NodeJS.Signals | null;
  stdout: string;
  stderr: string;
  /** Which time limit killed the process, when one did. */
  timedOut: false | 'total' | 'idle';
}

/** Time limits for one child: a total cap, and a limit on silence. */
interface ProcessLimits {
  totalMs?: number;
  idleMs?: number;
}

function runProcess(
  command: string,
  args: string[],
  cwd: string,
  env?: NodeJS.ProcessEnv,
  limits?: ProcessLimits
): Promise<SpawnResult> {
  return new Promise((resolve, reject) => {
    const limited = limits?.totalMs !== undefined || limits?.idleMs !== undefined;
    // With a limit the child leads its own process group, so the kill takes
    // the package manager's workers with it and `close` can fire.
    const child = spawn(command, args, {
      cwd,
      env,
      stdio: ['ignore', 'pipe', 'pipe'],
      detached: limited,
    });
    let stdout = '';
    let stderr = '';
    let timedOut: SpawnResult['timedOut'] = false;
    const kill = (kind: 'total' | 'idle') => {
      timedOut = kind;
      try {
        process.kill(-(child.pid as number), 'SIGKILL');
      } catch {
        child.kill('SIGKILL');
      }
    };
    const totalTimer =
      limits?.totalMs === undefined ? undefined : setTimeout(() => kill('total'), limits.totalMs);
    let idleTimer: NodeJS.Timeout | undefined;
    const armIdle = () => {
      if (limits?.idleMs === undefined) return;
      if (idleTimer) clearTimeout(idleTimer);
      idleTimer = setTimeout(() => kill('idle'), limits.idleMs);
    };
    const clearTimers = () => {
      if (totalTimer) clearTimeout(totalTimer);
      if (idleTimer) clearTimeout(idleTimer);
    };
    armIdle();
    child.stdout.on('data', (d: Buffer) => {
      stdout += d.toString();
      armIdle();
    });
    child.stderr.on('data', (d: Buffer) => {
      stderr += d.toString();
      armIdle();
    });
    child.on('error', (e) => {
      clearTimers();
      reject(e);
    });
    child.on('close', (code, signal) => {
      clearTimers();
      resolve({ code, signal, stdout, stderr, timedOut });
    });
  });
}

/**
 * The check install's limits (carrick#3021). A healthy install prints
 * progress about once a second (longest gap measured: 1 s), so silence is the
 * sign of a hang: the install is killed after `DEFAULT_INSTALL_IDLE_MS` with
 * no output, and a total cap bounds one that keeps printing. Both are far
 * above the slowest healthy run measured (54 s, install plus judge).
 * `CARRICK_CHECK_INSTALL_TIMEOUT_MS` replaces the total cap.
 */
export const DEFAULT_INSTALL_IDLE_MS = 120_000;
export const DEFAULT_INSTALL_TIMEOUT_MS = 1_800_000;

/** The total cap: the option, else the environment, else the default. */
export function installTotalLimitMs(opt: number | undefined, env: NodeJS.ProcessEnv = process.env): number {
  if (opt !== undefined) return opt;
  const fromEnv = Number(env.CARRICK_CHECK_INSTALL_TIMEOUT_MS);
  return Number.isFinite(fromEnv) && fromEnv > 0 ? fromEnv : DEFAULT_INSTALL_TIMEOUT_MS;
}

/** What the package manager prints when it cannot reach the registry. */
const REGISTRY_UNREACHABLE =
  /ERR_PNPM_META_FETCH_FAIL|ERR_PNPM_FETCH_|ENOTFOUND|ECONNREFUSED|ECONNRESET|ETIMEDOUT|EAI_AGAIN|ENETUNREACH/;

/**
 * Why the check install did not finish, as a gate and a sentence the verdicts
 * carry. A hang and a refused connection are named apart from a plain failure.
 */
export function installFailure(
  install: Pick<SpawnResult, 'timedOut' | 'stderr' | 'stdout'>,
  limits: { idleMs: number; totalMs: number }
): { gate: string; reason: string } {
  if (install.timedOut) {
    const idle = install.timedOut === 'idle';
    return {
      gate: 'install:timeout',
      reason: idle
        ? `workspace dependency install printed nothing for ${Math.round(limits.idleMs / 1000)}s and was stopped (registry unreachable or stuck)`
        : `workspace dependency install did not finish within ${Math.round(limits.totalMs / 1000)}s (registry unreachable or too slow)`,
    };
  }
  if (REGISTRY_UNREACHABLE.test(`${install.stderr}\n${install.stdout}`)) {
    return {
      gate: 'install:registry-unreachable',
      reason: 'workspace dependency install failed: the package registry could not be reached',
    };
  }
  return { gate: 'install:failed', reason: 'workspace dependency install failed' };
}

/** The tail V8 prints on every fatal heap-exhaustion line. */
const HEAP_OUT_OF_MEMORY = 'JavaScript heap out of memory';

/**
 * V8's hard size limits print the same tail, and a larger heap does not lift
 * them, so they are not memory deaths.
 */
const HARD_SIZE_LIMITS = ['invalid table size', 'invalid array length', 'Invalid array buffer length'];

/**
 * Whether a process's stderr carries V8's fatal heap-exhaustion line
 * (`Reached heap limit`, `Ineffective mark-compacts near heap limit`, and the
 * other forms all end in `JavaScript heap out of memory`), and not one of the
 * hard size limits that end the same way (carrick#2209).
 *
 * The scanner applies the same rule to the sidecar's own stderr
 * (carrick#2208); the two must stay in step.
 */
export function carriesHeapLimitLine(stderr: string): boolean {
  return stderr
    .split('\n')
    .some(
      (line) =>
        line.includes(HEAP_OUT_OF_MEMORY) &&
        !HARD_SIZE_LIMITS.some((limit) => line.includes(limit))
    );
}

/**
 * Whether the native compiler (TypeScript 7, a Go program) died out of
 * memory. The Go runtime prints `fatal error: runtime: out of memory` and
 * exits 2; V8's line above never appears, and a heap cap passed through
 * `NODE_OPTIONS` reaches only the launcher, not the compiler.
 */
export function carriesNativeOutOfMemoryLine(output: string): boolean {
  return output.split('\n').some((line) => line.includes('fatal error: runtime: out of memory'));
}

/**
 * Whether a diagnostic is about the compiler's configuration rather than a
 * file it checked: one placed in the tsconfig the judge wrote, or "no inputs"
 * (TS18003). Keyed on the file, not on the TS5xxx option range: some of those
 * codes sit in a source file (TS5097, an import ending in `.ts`) and poison
 * only the stub that holds it.
 */
export function isConfigDiagnostic(d: RawDiagnostic): boolean {
  return path.posix.basename(d.file) === 'tsconfig.json' || d.code === 18003;
}

/** Why the compiler ended abnormally, when its output names a known cause. */
export function abnormalCause(output: string): string | undefined {
  if (carriesNativeOutOfMemoryLine(output)) return 'the type checker ran out of memory';
  return undefined;
}

/** V8's default old-space ceiling on a 64-bit host, in MB. */
const V8_DEFAULT_HEAP_CEILING_MB = 4096;

/** What a Node child of the sidecar is started with. */
export interface ChildHeap {
  /** `NODE_OPTIONS` for the child. */
  nodeOptions: string | undefined;
  /** The heap cap passed to the child, in MB, or null when it runs at V8's
   * default. */
  heapCapMb: number | null;
}

/**
 * The heap a Node child of the sidecar (the check's compiler) is given
 * (carrick#2209).
 *
 * The scanner sizes the sidecar's cap to the machine and passes it as a
 * command-line flag, which a child does not inherit, so the child ran at V8's
 * default. Handing it the same cap would overcommit the box: the sidecar's
 * cap is already 3/4 of memory, and two such caps turn a heap error into an
 * OS kill, which the sizing exists to avoid. So the child gets what is left of
 * the sidecar's cap after what the sidecar holds now (`rssMb`), and only when
 * that is more than V8's default; otherwise `NODE_OPTIONS` is left as it is
 * and the child runs at the default, as before.
 */
export function childHeap(
  execArgv: readonly string[],
  existing: string | undefined,
  rssMb: number
): ChildHeap {
  let cap: number | undefined;
  for (let i = 0; i < execArgv.length; i++) {
    const match = /^--max[-_]old[-_]space[-_]size(?:=(.*))?$/.exec(execArgv[i]);
    if (!match) continue;
    const value = match[1] ?? execArgv[i + 1];
    if (value !== undefined && /^\d+$/.test(value)) cap = Number(value);
  }
  const budget = cap === undefined ? 0 : Math.floor(cap - rssMb);
  if (budget <= V8_DEFAULT_HEAP_CEILING_MB) return { nodeOptions: existing, heapCapMb: null };
  const flag = `--max-old-space-size=${budget}`;
  return {
    nodeOptions: existing && existing.trim() ? `${existing} ${flag}` : flag,
    heapCapMb: budget,
  };
}

/** Resolve the sidecar root (where the vendored pnpm/tsc live) from this bundle. */
function sidecarRoot(): string {
  // dist/src/capture/check.js -> up three -> sidecar root.
  const here = path.dirname(fileURLToPath(import.meta.url));
  return path.resolve(here, '..', '..', '..');
}

/**
 * Locate a vendored executable the way node locates a package: walk up from
 * the bundle and take the first `node_modules/.bin/<name>` that exists.
 *
 * Where the bins sit depends on how the sidecar arrived. A checkout and the
 * release tarball both keep them in the sidecar's own `node_modules`, so the
 * first candidate hits and nothing changes. An npm install never can: npm
 * strips nested `node_modules` from a published tarball, so the sidecar ships
 * as a plain directory inside the package and its dependencies are installed
 * by the package that carries it — hoisted to the install root, or nested one
 * level up when a version conflict forces it. Assuming one shape is what made
 * an installed `carrick` degrade every pair to unverifiable (carrick#833).
 *
 * `from` is injectable so the layouts can be pinned by test; production always
 * starts at the bundle. Returns the sidecar-local path when nothing exists,
 * which is the caller's "not found" signal and the most useful thing to name.
 */
export function resolveVendoredBin(name: string, from: string = sidecarRoot()): string {
  return resolveVendored(path.join('.bin', name), from);
}

/**
 * The first `node_modules/<rel>` at or above `from`, the same walk as
 * {@link resolveVendoredBin}; the sidecar-local path when none exists.
 */
export function resolveVendored(rel: string, from: string = sidecarRoot()): string {
  const local = path.join(from, 'node_modules', rel);
  for (let dir = from; ; dir = path.dirname(dir)) {
    const candidate = path.join(dir, 'node_modules', rel);
    if (fs.existsSync(candidate)) return candidate;
    if (path.dirname(dir) === dir) return local;
  }
}

function binPath(name: string): string {
  return resolveVendoredBin(name);
}

/**
 * The package that brings the judge's compiler, under one name the engine
 * looks up. The customer package installs TypeScript 7 as that alias; the
 * cloud package installs tsrs 7.1.0, the Rust port of the same compiler, as
 * it. Both packages declare a `tsc` bin or a `tsrs` bin, so `node_modules/
 * .bin` may hold either, and the judge never reads it.
 */
export const JUDGE_COMPILER_PACKAGE = 'typescript-native';

/**
 * The compiler that judges a check, whole: the one answer the executable, the
 * API the walk reads, the name in the log and the version in the result all
 * come from, so they cannot name different compilers.
 */
export interface JudgeCompiler {
  /** `typescript`: TypeScript 7. `tsrs`: its Rust port. `typescript-6`: the fallback. `stand-in`: a test's own executable. */
  name: 'typescript' | 'tsrs' | 'typescript-6' | 'stand-in';
  /** The executable the judge runs. */
  executable: string;
  /** The package folder whose API the walk reads, or null when the walk runs in this process (TypeScript 6). */
  api: string | null;
  /** The version of the package that holds the executable. */
  version: string;
}

/** The `version` of the package.json in `dir`, or null. */
function manifestIn(dir: string): { name?: string; version?: string } | null {
  try {
    return JSON.parse(fs.readFileSync(path.join(dir, 'package.json'), 'utf8')) as {
      name?: string;
      version?: string;
    };
  } catch {
    return null;
  }
}

/**
 * The native compiler the alias installs, found from that package's own
 * manifest name and looked up as node would, so the executable and the API are
 * one version. `typescript` names TypeScript 7, whose platform package
 * `@typescript/typescript-<platform>-<arch>` holds `lib/tsc`; `tsrs` names its
 * Rust port, whose `@tsrs/<platform>-<arch>[-gnu]` holds `tsrs`. On linux only
 * the glibc build is looked for, so a musl host finds none. Null where either
 * the API package or the executable is not installed (an install that omits
 * optional dependencies, a pnpm store the walk does not reach, a platform with
 * no build).
 */
export function nativeCompiler(
  from: string = sidecarRoot(),
  platform: string = process.platform,
  arch: string = process.arch
): JudgeCompiler | null {
  const api = resolveVendored(JUDGE_COMPILER_PACKAGE, from);
  const name = manifestIn(api)?.name;
  if (name !== 'typescript' && name !== 'tsrs') return null;
  const exe = platform === 'win32' ? '.exe' : '';
  const rel =
    name === 'typescript'
      ? path.join('@typescript', `typescript-${platform}-${arch}`, 'lib', `tsc${exe}`)
      : path.join('@tsrs', `${platform}-${arch}${platform === 'linux' ? '-gnu' : ''}`, `tsrs${exe}`);
  const executable = resolveVendored(rel, api);
  if (!fs.existsSync(executable)) return null;
  const version = executableVersion(executable);
  return version === null ? null : { name, executable, api, version };
}

/** The version of the package a native executable sits in (TypeScript 7's `lib/tsc`, tsrs's root `tsrs`). */
function executableVersion(executable: string): string | null {
  const dir = path.dirname(executable);
  return (manifestIn(dir)?.name?.startsWith('@tsrs/') ? manifestIn(dir) : manifestIn(path.join(dir, '..')))
    ?.version ?? null;
}

/**
 * The judge's compiler: the native one where it is installed, else
 * TypeScript 6's own `tsc`, which ships for ts-morph anyway and is then the
 * whole judge.
 */
export function judgeCompiler(
  from: string = sidecarRoot(),
  platform: string = process.platform,
  arch: string = process.arch
): JudgeCompiler {
  const native = nativeCompiler(from, platform, arch);
  if (native) return native;
  return {
    name: 'typescript-6',
    executable: resolveVendored(path.join('typescript', 'bin', 'tsc'), from),
    api: null,
    version: ts.version,
  };
}

/** The judge's tsc path. */
export function judgeTscPath(
  from: string = sidecarRoot(),
  platform: string = process.platform,
  arch: string = process.arch
): string {
  return judgeCompiler(from, platform, arch).executable;
}

/**
 * The compiler a tsc path belongs to: the judge's own when it is that
 * executable, else read from where the path sits. A test passes a path of its
 * own (a native executable in a folder it made, or a script), and the API is
 * then the installed one.
 */
export function compilerAt(tscPath: string, from: string = sidecarRoot()): JudgeCompiler {
  const own = judgeCompiler(from);
  if (own.executable === tscPath) return own;
  const dir = path.dirname(tscPath);
  const parts = tscPath.split(/[\\/]/);
  const tsrs = manifestIn(dir)?.name?.startsWith('@tsrs/') === true;
  const native =
    tsrs || parts.some((p) => p.startsWith('typescript-') && p !== JUDGE_COMPILER_PACKAGE);
  if (native) {
    return {
      name: tsrs ? 'tsrs' : 'typescript',
      executable: tscPath,
      api: resolveVendored(JUDGE_COMPILER_PACKAGE, from),
      version: executableVersion(tscPath) ?? ts.version,
    };
  }
  if (parts.includes('typescript') && parts[parts.length - 2] === 'bin') {
    return { name: 'typescript-6', executable: tscPath, api: null, version: ts.version };
  }
  return { name: 'stand-in', executable: tscPath, api: null, version: ts.version };
}

/** Which compiler, in words, for the run log and the result. */
export function judgeLabel(compiler: JudgeCompiler): string {
  switch (compiler.name) {
    case 'typescript':
      return `TypeScript ${compiler.version} (native)`;
    case 'tsrs':
      return `tsrs ${compiler.version} (native)`;
    case 'typescript-6':
      return `TypeScript ${compiler.version} (native compiler not installed)`;
    case 'stand-in':
      return `a stand-in compiler at ${compiler.executable}`;
  }
}

function unverifiableAll(
  plans: ProbePlan[],
  gate: string,
  diagnostic: string
): CheckVerdict[] {
  return plans.map((plan) => ({
    pair_id: plan.pairId,
    pair_key: plan.spec.pair_key,
    bucket: 'unverifiable' as const,
    gate,
    diagnostic,
    codes: [],
    resolved: false,
    unresolved_reason: diagnostic,
    // Nothing was compared here, so there is nothing to observe about the
    // comparison (carrick#1341). Empty is the honest answer, not a default.
    notes: [],
  }));
}

function sortVerdicts(verdicts: CheckVerdict[]): CheckVerdict[] {
  return [...verdicts].sort((a, b) =>
    a.pair_id < b.pair_id ? -1 : a.pair_id > b.pair_id ? 1 : 0
  );
}

/** Run the deterministic check phase. Async: install + tsc run off the event
 * loop so the sidecar stays responsive and can emit keepalive frames. */
export async function runCheck(
  opts: CheckOptions,
  onProgress?: CheckProgress
): Promise<CheckResult> {
  const progress: CheckProgress = onProgress ?? (() => {});
  const cleanup = opts.cleanup !== false;
  const pnpmPath = opts.pnpmPath ?? binPath('pnpm');
  const compiler = opts.tscPath ? compilerAt(opts.tscPath) : judgeCompiler();
  const tscPath = compiler.executable;
  const tsVersion = compiler.version;
  const judge = judgeLabel(compiler);

  // Isolation is non-negotiable: without the vendored pnpm we would fall back
  // to a flat npm install that manufactures nominal false-incompatibles. Fail
  // explicitly instead (design Check step 2).
  if (!fs.existsSync(pnpmPath)) {
    // Capture-decay verdicts stand without isolation too (carrick#1833).
    const { preGated, probing } = preGate(
      planPairs(opts, (s) => `@carrick/${s}`),
      readStubAliasRecords(opts.stubs)
    );
    return {
      success: false,
      workspace_dir: '',
      isolation: 'unavailable',
      install_ok: false,
      ts_version: tsVersion,
      judge,
      verdicts: sortVerdicts([
        ...unverifiableAll(
          probing,
          'isolation:unavailable',
          'type isolation unavailable (pnpm missing); compatibility cannot be verified.'
        ),
        ...preGated,
      ]),
      degraded_services: opts.stubs.map((s) => ({
        service_name: s.service_name,
        reason: 'isolation unavailable',
      })),
      errors: ['vendored pnpm not found'],
    };
  }

  const t0 = Date.now();
  progress('assembling', 'assembling synthetic workspace');
  const ws = assembleWorkspace({
    stubs: opts.stubs,
    workspaceRoot: opts.workspaceRoot,
  });

  const tAssembled = Date.now();
  const scrubCtx: ScrubContext = {
    workspaceRoot: ws.workspaceDir,
    workspaceRealRoot: fs.realpathSync(ws.workspaceDir),
    packageLabelOf: ws.packageLabelOf,
  };

  // Generate probes. A pair naming a service with no stub is unverifiable.
  const aliasRecords = readStubAliasRecords(opts.stubs);
  const plans: ProbePlan[] = [];
  const unresolved: CheckVerdict[] = [];
  for (const spec of opts.pairs) {
    try {
      plans.push(
        buildProbe(
          spec,
          ws.packageOf,
          unwidenedAliasIn(aliasRecords),
          absenceToleratedIn(aliasRecords),
          graphqlTypesIn(opts.stubs)
        )
      );
    } catch {
      unresolved.push({
        pair_id: '',
        pair_key: spec.pair_key,
        bucket: 'unverifiable',
        gate: 'missing:stub',
        diagnostic: 'a stub for one side of this pair was not provided; compatibility cannot be verified.',
        codes: [],
        resolved: false,
        unresolved_reason: 'one side of this pair has no captured type surface',
        notes: [],
      });
    }
  }
  // Backfill deterministic pair IDs for unresolved pairs from the spec.
  for (const v of unresolved) {
    const spec = opts.pairs.find((p) => p.pair_key === v.pair_key)!;
    v.pair_id = fnvOfSpec(spec);
  }

  const { preGated, probing } = preGate(plans, aliasRecords);
  writeProbes(ws, probing);
  const tProbed = Date.now();

  const errors: string[] = [];
  const degraded: DegradedService[] = [];

  // ---- Install (async, off the event loop) --------------------------------
  progress('installing', 'installing pinned dependencies');
  const installLimits = {
    idleMs: opts.installIdleTimeoutMs ?? DEFAULT_INSTALL_IDLE_MS,
    totalMs: installTotalLimitMs(opts.installTimeoutMs),
  };
  const install = await runProcess(
    pnpmPath,
    ['install'],
    ws.workspaceDir,
    toolEnv(),
    installLimits
  );
  if (install.code !== 0 || install.timedOut) {
    const failure = installFailure(install, installLimits);
    const installError = scrubPaths(
      (install.stderr || install.stdout).trim().slice(0, 2000),
      scrubCtx
    );
    // `errors` says why the run failed (carrick#1821); each pair the install
    // stopped says it too, because the client reads every pair's own verdict
    // on a failed check (carrick#1833).
    errors.push(
      `${failure.reason}${installError && failure.gate !== 'install:timeout' ? `: ${installError}` : ''}`
    );
    for (const s of opts.stubs) {
      degraded.push({ service_name: s.service_name, reason: 'workspace install failed' });
    }
    const verdicts = sortVerdicts([
      ...unverifiableAll(
        probing,
        failure.gate,
        `${failure.reason}; compatibility cannot be verified.` +
          (installError ? ` Installer output: ${installError}` : '')
      ),
      // Capture-decay verdicts stand regardless of the install outcome.
      ...preGated,
      ...unresolved,
    ]);
    if (cleanup) safeRm(ws);
    return {
      success: false,
      workspace_dir: cleanup ? '' : ws.workspaceDir,
      isolation: 'pnpm',
      install_ok: false,
      ts_version: tsVersion,
      judge,
      verdicts,
      degraded_services: degraded,
      errors,
    };
  }

  const tInstalled = Date.now();
  // ---- Judge (async, off the event loop) ----------------------------------
  progress('checking', `type-checking probes (judge: ${judge})`);
  const heap = childHeap(
    process.execArgv,
    process.env.NODE_OPTIONS,
    process.memoryUsage().rss / (1024 * 1024)
  );
  const tsc = await runProcess(
    tscPath,
    ['--noEmit', '--pretty', 'false', '-p', path.join(ws.probesRel, 'tsconfig.json')],
    ws.workspaceDir,
    { ...process.env, NODE_OPTIONS: heap.nodeOptions }
  );
  const tTsc = Date.now();
  const diagnostics = parseTscOutput(tsc.stdout + '\n' + tsc.stderr);

  // Abnormal tsc termination: OOM/SIGKILL (exit code null), an internal
  // crash, or a fileless config error (e.g. TS18003, printed without a
  // (line,col) prefix) all yield ZERO parseable diagnostics — and an empty
  // diagnostic set must never fall through to "compatible". A non-zero exit
  // WITH parsed diagnostics is the legitimate incompatible path (tsc exits 1
  // on ordinary type errors) and stays untouched. Mirrors the install step's
  // `code === 0` guard.
  // A compiler a signal ended never finished, so a pair with no diagnostic
  // was never cleared, whatever it printed first (carrick#2209).
  //
  // A diagnostic about the configuration (a tsconfig the compiler refuses,
  // an option it does not know) is printed WITH a position, in the tsconfig,
  // and belongs to no pair: TypeScript 7 refuses an option and checks
  // nothing, so without this every pair read compatible. Such a run checked
  // no pair, whatever else it printed.
  const configError = diagnostics.find(isConfigDiagnostic);
  if (
    tsc.signal !== null ||
    (tsc.code !== 0 && diagnostics.length === 0) ||
    configError !== undefined
  ) {
    const excerpt = scrubPaths(
      (configError
        ? `${configError.file}(${configError.line},${configError.col}): error TS${configError.code}: ${configError.message}`
        : (tsc.stderr || tsc.stdout).trim()
      ).slice(0, 2000),
      scrubCtx
    );
    const cause = abnormalCause(tsc.stderr + '\n' + tsc.stdout);
    errors.push(
      `tsc terminated abnormally (exit code ${tsc.code ?? 'null'}) ` +
        `with no parseable diagnostics${excerpt ? `: ${excerpt}` : ''}`
    );
    for (const s of opts.stubs) {
      degraded.push({
        service_name: s.service_name,
        reason: 'type checker terminated abnormally',
      });
    }
    const verdicts = sortVerdicts([
      ...unverifiableAll(
        probing,
        'tsc:abnormal-termination',
        `the type checker terminated abnormally (exit code ${tsc.code ?? 'null'})` +
          (cause ? ` because ${cause}` : '') +
          '; compatibility cannot be verified.' +
          (excerpt ? ` Compiler output: ${excerpt}` : '')
      ),
      ...preGated,
      ...unresolved,
    ]);
    // How the compiler ended, as fields, so the scanner can tell a memory
    // death from any other abnormal end without reading the text
    // (carrick#2209).
    const compilerEnd: CompilerEnd = {
      exit_code: tsc.code,
      signal: tsc.signal,
      heap_limit: carriesHeapLimitLine(tsc.stderr) || carriesNativeOutOfMemoryLine(tsc.stderr + '\n' + tsc.stdout),
      heap_cap_mb: heap.heapCapMb,
    };
    if (cleanup) safeRm(ws);
    return {
      success: false,
      workspace_dir: cleanup ? '' : ws.workspaceDir,
      isolation: 'pnpm',
      install_ok: true,
      ts_version: tsVersion,
      judge,
      verdicts,
      degraded_services: dedupeDegraded(degraded),
      errors,
      compiler_end: compilerEnd,
    };
  }

  const { probeDiagsByPair, poison, globalErrors } = attributeDiagnostics(
    diagnostics,
    ws,
    probing
  );
  for (const e of globalErrors) errors.push(scrubPaths(e, scrubCtx));
  // Only SERVICE-WIDE poison (an unattributable stub diagnostic) degrades the
  // whole service; contained alias-scoped poison rides its own verdicts.
  for (const [service, scope] of poison) {
    if (scope.all) degraded.push({ service_name: service, reason: scope.reason });
  }
  const poisonReason = (service: string, alias: string): string | undefined => {
    const scope = poison.get(service);
    if (!scope) return undefined;
    return scope.all || scope.aliases.has(alias) ? scope.reason : undefined;
  };

  const tAttributed = Date.now();
  let findings: WalkFindings;
  try {
    findings = await walkProbes(
      compiler,
      ws,
      probing,
      opts.walkAnswerLimitMs ?? DEFAULT_WALK_ANSWER_LIMIT_MS
    );
  } catch (e) {
    // Two of the walks set verdicts, so without them no probed pair has one:
    // neither the ones `tsc` passed nor the ones it rejected.
    if (!(e instanceof WalkFailure)) throw e;
    const reason = scrubPaths(e.message, scrubCtx);
    if (cleanup) safeRm(ws);
    return {
      success: false,
      workspace_dir: cleanup ? '' : ws.workspaceDir,
      isolation: 'pnpm',
      install_ok: true,
      ts_version: tsVersion,
      judge,
      verdicts: sortVerdicts([
        ...unverifiableAll(
          probing,
          `walk:${e.kind}`,
          `${reason}; compatibility cannot be verified.`
        ),
        ...preGated,
        ...unresolved,
      ]),
      degraded_services: dedupeDegraded([
        ...degraded,
        ...opts.stubs.map((s) => ({ service_name: s.service_name, reason })),
      ]),
      errors: [...errors, reason],
      compiler_end: {
        exit_code: e.end.exitCode,
        signal: e.end.signal,
        heap_limit: false,
        heap_cap_mb: null,
      },
    };
  }
  const tProbeProgram = Date.now();

  const verdicts = sortVerdicts([
    ...probing.map((plan) =>
      classifyPair({
        plan,
        probeDiags: probeDiagsByPair.get(plan.pairId) ?? [],
        poisonReason,
        scrubCtx,
        deepFindings: findings.deep.get(plan.pairId),
        fieldReport: findings.fields.get(plan.pairId),
        dispatchUnion: findings.unions.get(plan.pairId),
        rawTextSide: rawTextSideOf(plan, aliasRecords),
        foreign: findings.foreign.get(plan.pairId),
      })
    ),
    ...preGated,
    ...unresolved,
  ]);

  const tClassified = Date.now();
  const workspaceDirOut = cleanup ? '' : ws.workspaceDir;
  if (cleanup) safeRm(ws);

  return {
    success: true,
    workspace_dir: workspaceDirOut,
    isolation: 'pnpm',
    install_ok: true,
    ts_version: tsVersion,
    judge,
    verdicts,
    degraded_services: dedupeDegraded(degraded),
    errors,
    phase_ms: {
      assemble: tAssembled - t0,
      probes: tProbed - tAssembled,
      install: tInstalled - tProbed,
      tsc: tTsc - tInstalled,
      probe_program: tProbeProgram - tAttributed,
      classify: tClassified - tProbeProgram,
    },
  };
}

/** What the walks over the assembled probes found, each by pair id. */
interface WalkFindings {
  /**
   * Fact-ness (carrick#707, R1d): the probe gates are whole-type only, so a
   * compared pair is only a fact about two known types when neither side
   * carries a member-level any/unknown HERE, after install, where the capture
   * could not look (carrick#450). It sets `resolved` and nothing else.
   */
  deep: ReturnType<typeof probeDeepFindings>;
  /** Which FIELDS differ (carrick-tools/carrick-cloud#1118). It names what the
   * verdict is about; it never decides one. */
  fields: ReturnType<typeof pairFieldReports>;
  /** Which pairs compared a union the expected side takes only in part, the
   * rest failing by nothing but the weak-type check (carrick#1995). */
  unions: ReturnType<typeof pairDispatchUnions>;
  /** Which sides read a declaration only another service declares
   * (carrick#1047 J1-1). */
  foreign: ReturnType<typeof pairForeignFindings>;
}

/**
 * Every walk over the probes, read through the compiler that just judged them
 * (`tscPath`): the two halves of one answer then share one default library.
 * Rejects with a `WalkFailure` when the native compiler does not finish.
 */
async function walkProbes(
  compiler: JudgeCompiler,
  ws: AssembledWorkspace,
  plans: ProbePlan[],
  answerLimitMs: number
): Promise<WalkFindings> {
  const walk = (opened: ProbeProgram | undefined): WalkFindings => ({
    deep: probeDeepFindings(opened, plans),
    fields: pairFieldReports(opened, plans),
    unions: pairDispatchUnions(opened, plans),
    foreign: pairForeignFindings(opened, plans, ws),
  });
  if (plans.length === 0) return walk(undefined);
  if (compiler.api === null) return walk(openProbeProgram(ws.probesDir, plans));
  return readNativeProbes(ws.probesDir, compiler, answerLimitMs, walk);
}

/**
 * Per-service alias records from each stub's carrick-manifest.json. Absent
 * or unparseable manifests (e.g. hand-authored stubs in tests) contribute
 * nothing — only positively-recorded deep decay pre-gates a pair.
 */
function readStubAliasRecords(
  stubs: CheckStubInput[]
): Map<string, Map<string, CaptureAliasRecord>> {
  const byService = new Map<string, Map<string, CaptureAliasRecord>>();
  for (const stub of stubs) {
    try {
      const manifest = JSON.parse(
        fs.readFileSync(path.join(stub.stub_dir, 'carrick-manifest.json'), 'utf8')
      ) as { aliases?: CaptureAliasRecord[] };
      const byAlias = new Map<string, CaptureAliasRecord>();
      for (const record of manifest.aliases ?? []) {
        if (record?.alias) byAlias.set(record.alias, record);
      }
      byService.set(stub.service_name, byAlias);
    } catch {
      // No manifest: nothing to pre-gate for this stub.
    }
  }
  return byService;
}

/**
 * The unwidened reading a sending side's stub ships beside one of its aliases
 * (carrick#1538, carrick#2011), as `buildProbe` asks for it. Read from the same manifest the
 * pre-gate reads. A reading the capture already found a member-level
 * `any`/`unknown` in is not offered: it would assign to whatever the other
 * side declares.
 */
function unwidenedAliasIn(
  aliasRecords: Map<string, Map<string, CaptureAliasRecord>>
): (sent: CheckPairEndpoint) => string | undefined {
  return (sent) => {
    const record = aliasRecords
      .get(sent.service_name)
      ?.get(unwidenedAliasOf(sent.alias));
    if (!record || record.any_provenance?.length) return undefined;
    return record.alias;
  };
}

/**
 * carrick#2814: whether the receiving side's capture record marks a handler
 * that works when no body is sent.
 */
function absenceToleratedIn(
  aliasRecords: Map<string, Map<string, CaptureAliasRecord>>
): (expected: CheckPairEndpoint) => boolean {
  return (expected) =>
    aliasRecords.get(expected.service_name)?.get(expected.alias)?.absent_body_tolerated === true;
}

interface DeepDecayHit {
  side: 'producer' | 'consumer';
  kind: 'any' | 'unknown' | 'budget_exhausted';
  path: string;
}

/**
 * Capture-time deep-decay pre-gate (adversarial-review finding 1): a
 * member-level `any`/`unknown` recorded by the capture self-check with no
 * failing-external explanation. The probe gates are WHOLE-type only —
 * `{ orderId: string; metadata: any }` sails through IsAny and the assignment
 * compiles clean — so such pairs must never reach a probe. `any` routes to
 * gate_caught_baked_any, `unknown` to unverifiable; both read as None
 * downstream, never compatible. These verdicts come from the capture alone,
 * so they stand whatever the install or the compiler then does (carrick#1833).
 */
function preGate(
  plans: ProbePlan[],
  aliasRecords: Map<string, Map<string, CaptureAliasRecord>>
): { preGated: CheckVerdict[]; probing: ProbePlan[] } {
  const preGated: CheckVerdict[] = [];
  const probing: ProbePlan[] = [];
  for (const plan of plans) {
    const hit = deepDecayOf(plan, aliasRecords);
    if (!hit) {
      probing.push(plan);
      continue;
    }
    preGated.push({
      pair_id: plan.pairId,
      pair_key: plan.spec.pair_key,
      // `any` is a confirmed baked top type -> gate_caught_baked_any; `unknown`
      // and `budget_exhausted` (a subtree the capture walk could not finish)
      // are "cannot verify" -> unverifiable. All read as None downstream.
      bucket: hit.kind === 'any' ? 'gate_caught_baked_any' : 'unverifiable',
      gate: `capture:${hit.side}:${hit.kind}`,
      diagnostic:
        hit.kind === 'budget_exhausted'
          ? `the ${hit.side} type is too deep or wide to verify within the ` +
            `capture budget (at '${hit.path}'); compatibility cannot be ` +
            `verified — abstaining so a buried 'any' can never read compatible.`
          : `the ${hit.side} type carries '${hit.kind}' at '${hit.path}' from ` +
            `capture; compatibility cannot be verified (a partially-unresolved ` +
            `type would let an arbitrary shape read compatible).`,
      codes: [],
      resolved: false,
      unresolved_side: hit.side,
      unresolved_reason:
        hit.kind === 'budget_exhausted'
          ? `the ${hit.side} type is too deep or wide to verify at '${hit.path}'`
          : `the ${hit.side} type carries '${hit.kind}' at '${hit.path}'`,
      notes: [],
    });
  }
  return { preGated, probing };
}

/**
 * The side whose capture record marks its body as read raw (carrick#1842):
 * the sent side when both are, as the bytes gate names it.
 */
function rawTextSideOf(
  plan: ProbePlan,
  aliasRecords: Map<string, Map<string, CaptureAliasRecord>>
): 'producer' | 'consumer' | undefined {
  return [plan.direction.sent, plan.direction.expected].find((side) => {
    const endpoint = plan.spec[side];
    return aliasRecords.get(endpoint.service_name)?.get(endpoint.alias)?.raw_text_read === true;
  });
}

/** First side (producer, then consumer) whose capture recorded a deep decay. */
function deepDecayOf(
  plan: ProbePlan,
  aliasRecords: Map<string, Map<string, CaptureAliasRecord>>
): DeepDecayHit | undefined {
  for (const side of ['producer', 'consumer'] as const) {
    const endpoint = plan.spec[side];
    const record = aliasRecords.get(endpoint.service_name)?.get(endpoint.alias);
    // The capture emits every deep finding it made; the FIRST is the one the
    // pre-gate reads, exactly as when the walk stopped at the first hit.
    const findings = record?.any_provenance ?? [];
    // An `any` the source declares under a named member is an open member
    // (carrick#2591), and so is an `unknown` on the side that receives the
    // payload, or one the receiving side also declares at the same path: the pair is probed, and the compiler judges the closed members.
    // Anything else on the record keeps the pair out of the probe.
    const other = side === 'producer' ? 'consumer' : 'producer';
    const otherEndpoint = plan.spec[other];
    const counterpart =
      aliasRecords.get(otherEndpoint.service_name)?.get(otherEndpoint.alias)?.any_provenance ?? [];
    if (onlyDeclaredOpenMembers(findings, side === plan.direction.expected, counterpart)) continue;
    const finding = findings[0];
    if (finding) {
      return { side, kind: finding.kind, path: finding.path };
    }
  }
  return undefined;
}

/**
 * Alias-scoped poison for a service (#438 part 2). `all` is set only when a
 * stub diagnostic could not be attributed to any alias's closure (soundness
 * fallback); otherwise exactly the reachable aliases are poisoned.
 */
interface PoisonScope {
  all: boolean;
  aliases: Set<string>;
  reason: string;
}

const POISON_REASON = 'stub type tree carries its own diagnostics';

/**
 * Group diagnostics: per-probe (for classification), plus stub-tree poison
 * CONTAINED to the aliases reachable from the poisoned file (#438 part 2). An
 * unattributable stub diagnostic (an augmentation-file collision in no alias's
 * closure) falls back to service-wide poison; everything else is scoped.
 */
function attributeDiagnostics(
  diagnostics: RawDiagnostic[],
  ws: AssembledWorkspace,
  plans: ProbePlan[]
): {
  probeDiagsByPair: Map<string, RawDiagnostic[]>;
  poison: Map<string, PoisonScope>;
  globalErrors: string[];
} {
  const probeFileToPair = new Map<string, string>();
  for (const plan of plans) {
    probeFileToPair.set(`${ws.probesRel}/probes/${plan.fileName}`, plan.pairId);
  }
  const stubDirs = new Set(ws.stubs.map((s) => s.packageDir));
  // Lazy: the clean path (no stub-tree diagnostic) must not walk and parse
  // every stub `.d.ts` tree. Built on first stub-tree diagnostic, at most once.
  let indexesMemo: Map<string, StubPoisonIndex> | undefined;
  const getIndexes = (): Map<string, StubPoisonIndex> =>
    (indexesMemo ??= buildPoisonIndexes(ws));

  const probeDiagsByPair = new Map<string, RawDiagnostic[]>();
  const poison = new Map<string, PoisonScope>();
  const globalErrors: string[] = [];

  const scopeFor = (service: string): PoisonScope => {
    let scope = poison.get(service);
    if (!scope) {
      scope = { all: false, aliases: new Set(), reason: POISON_REASON };
      poison.set(service, scope);
    }
    return scope;
  };

  for (const d of diagnostics) {
    if (!d.file) {
      globalErrors.push(`TS${d.code}: ${d.message}`);
      continue;
    }
    const pairId = probeFileToPair.get(d.file);
    if (pairId) {
      if (!probeDiagsByPair.has(pairId)) probeDiagsByPair.set(pairId, []);
      probeDiagsByPair.get(pairId)!.push(d);
      continue;
    }
    // Stub-tree diagnostics poison that stub (its OWN sources, not deps).
    const pkgMatch = d.file.match(/^packages\/([^/]+)\//);
    if (pkgMatch && !d.file.includes('/node_modules/') && stubDirs.has(pkgMatch[1])) {
      const service = ws.serviceOfPackageDir(pkgMatch[1]);
      if (!service) continue;
      const scope = scopeFor(service);
      const index = getIndexes().get(service);
      if (index && d.file === index.surfaceFile) {
        // Surface diagnostic: attribute by the alias statement span it sits in.
        const alias = index.aliasAtSurfaceLine(d.line);
        if (alias) scope.aliases.add(alias);
        else scope.all = true;
      } else if (index) {
        // Nested-file diagnostic: attribute to every alias whose closure reads
        // it; a file in no closure (augmentation collision) falls back wide.
        const affected = index.aliasesForFile(d.file);
        if (affected.length > 0) for (const a of affected) scope.aliases.add(a);
        else scope.all = true;
      } else {
        scope.all = true;
      }
    }
    // Anything else (node_modules, TS lib) is environmental: ignored for
    // verdicts so it cannot inject nondeterministic noise.
  }

  return { probeDiagsByPair, poison, globalErrors };
}

function dedupeDegraded(list: DegradedService[]): DegradedService[] {
  const seen = new Map<string, DegradedService>();
  for (const d of list) if (!seen.has(d.service_name)) seen.set(d.service_name, d);
  return [...seen.values()].sort((a, b) =>
    a.service_name < b.service_name ? -1 : a.service_name > b.service_name ? 1 : 0
  );
}

/**
 * Each service's SDL output types (carrick#4403), as its stub input carries
 * them. A service id named twice answers nothing: which stub the judge reads
 * is not known.
 */
function graphqlTypesIn(
  stubs: CheckStubInput[]
): (serviceName: string) => GraphqlTypes | undefined {
  const byService = new Map<string, GraphqlTypes | undefined>();
  for (const stub of stubs) {
    byService.set(
      stub.service_name,
      byService.has(stub.service_name) ? undefined : stub.graphql_types
    );
  }
  return (serviceName) => byService.get(serviceName);
}

/** Plan pairs without a workspace (for the isolation-unavailable early exit). */
function planPairs(
  opts: CheckOptions,
  packageOf: (serviceName: string) => string
): ProbePlan[] {
  const plans: ProbePlan[] = [];
  for (const spec of opts.pairs) {
    try {
      plans.push(buildProbe(spec, packageOf));
    } catch {
      /* skipped in the early-exit path */
    }
  }
  return plans;
}

function fnvOfSpec(spec: CheckOptions['pairs'][number]): string {
  return buildProbe(spec, (s) => `@carrick/${s}`).pairId;
}

function safeRm(ws: AssembledWorkspace): void {
  try {
    ws.guard.remove(ws.workspaceDir);
  } catch {
    /* best effort */
  }
}
