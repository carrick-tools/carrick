/**
 * Shared test helpers: sidecar process client and fixture paths.
 */

import { spawn, type ChildProcessWithoutNullStreams } from 'node:child_process';
import type { DefinitionAlias } from '../src/types.js';
import * as crypto from 'node:crypto';
import * as http from 'node:http';
import * as zlib from 'node:zlib';
import { ts, type Project } from 'ts-morph';
import type { ExpandOrigin } from '../src/type-structural-expander.js';
import { FLAG_MODULE_DEFAULT, FLAG_PUBLISHED } from '../src/position-rows.js';
import * as fs from 'node:fs';
import * as os from 'node:os';
import * as path from 'node:path';
import { fileURLToPath } from 'node:url';

const __dirname = path.dirname(fileURLToPath(import.meta.url));
// When running from dist/test/, go up one level to dist/, then into src/
export const SIDECAR_PATH = path.join(__dirname, '..', 'src', 'index.js');
// Fixtures are in the source test directory, not dist
export const FIXTURES_PATH = path.join(
  __dirname,
  '..',
  '..',
  'test',
  'fixtures',
  'sample-repo'
);

/**
 * Write .d.ts content into a minimal capture-stub-shaped temp dir
 * (`<dir>/types/surface.d.ts`) for the stub-based `resolve_definitions`
 * action. Callers own cleanup (or leave it to the OS temp dir).
 */
export function stubDirFor(dts: string): string {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'carrick-defres-'));
  fs.mkdirSync(path.join(dir, 'types'), { recursive: true });
  fs.writeFileSync(path.join(dir, 'types', 'surface.d.ts'), dts);
  return dir;
}

/**
 * `resolve_definitions` aliases for the receiving side of an http request
 * body: printed as declared, the way every test before carrick-cloud#3503
 * read them. A test about the wire form names its payload itself.
 */
export function receivedAliases(...names: string[]): DefinitionAlias[] {
  return names.map((alias) => ({
    alias,
    protocol: 'http',
    type_kind: 'request',
    side: 'producer',
    procedure: false,
  }));
}

/**
 * The `ExpandOrigin` for a test project: the structural printer decides
 * library origin from the program, so every caller has to hand it one.
 * `repoRoot` defaults to the root, which is what an in-memory project's files
 * sit under.
 */
export function expandOriginOf(project: Project, repoRoot = '/'): ExpandOrigin {
  return { program: project.getProgram().compilerObject, repoRoot };
}

// tgz, integrityOf and localRegistry mirror the library store's test support
// in the companion cloud repo (lambdas/library-claims/test_support.js), served
// over HTTP here because the installer is a separate process.
function tarHeader(name: string, size: number): Buffer {
  const h = Buffer.alloc(512);
  h.write(name, 0, 100, 'utf8');
  h.write('0000644\0', 100);
  h.write('0000000\0', 108);
  h.write('0000000\0', 116);
  h.write(`${size.toString(8).padStart(11, '0')}\0`, 124);
  h.write('00000000000\0', 136);
  h.write('        ', 148);
  h.write('0', 156);
  h.write('ustar\0', 257);
  h.write('00', 263);
  let sum = 0;
  for (const byte of h) sum += byte;
  h.write(`${sum.toString(8).padStart(6, '0')}\0 `, 148);
  return h;
}

function tarBlock(data: Buffer): Buffer {
  return Buffer.concat([data, Buffer.alloc((512 - (data.length % 512)) % 512)]);
}

/** A gzipped ustar tarball laid out as npm publishes one: every path under `package/`. */
export function tgz(files: Record<string, string>): Buffer {
  const parts: Buffer[] = [];
  for (const [rel, content] of Object.entries(files)) {
    const body = Buffer.from(content);
    parts.push(tarHeader(`package/${rel}`, body.length), tarBlock(body));
  }
  parts.push(Buffer.alloc(1024));
  return zlib.gzipSync(Buffer.concat(parts));
}

export function integrityOf(bytes: Buffer): string {
  return `sha512-${crypto.createHash('sha512').update(bytes).digest('base64')}`;
}

export interface RegistryPackage {
  name: string;
  version: string;
  /** Merged into the published package.json beside name and version. */
  manifest?: Record<string, unknown>;
  files?: Record<string, string>;
  /** Listed in the packument, but its tarball answers 404. */
  unfetchable?: boolean;
}

export interface LocalRegistry {
  /** Base URL with a trailing slash, for `npm_config_registry`. */
  url: string;
  /** Tarball paths requested, in order. */
  tarballs: string[];
  close(): Promise<void>;
}

/**
 * An npm registry on 127.0.0.1 serving packuments and tarballs for the given
 * packages, so an installer runs offline against a fixed set of versions.
 */
export async function localRegistry(packages: RegistryPackage[]): Promise<LocalRegistry> {
  const packuments = new Map<string, { name: string; 'dist-tags': Record<string, string>; versions: Record<string, unknown> }>();
  const tarballs = new Map<string, Buffer | null>();
  const requested: string[] = [];
  const server = http.createServer((req, res) => {
    const urlPath = (req.url ?? '/').split('?')[0];
    if (tarballs.has(urlPath)) {
      requested.push(urlPath);
      const bytes = tarballs.get(urlPath);
      if (!bytes) {
        res.writeHead(404, { 'content-type': 'application/json' });
        res.end('{}');
        return;
      }
      res.writeHead(200, { 'content-type': 'application/octet-stream' });
      res.end(bytes);
      return;
    }
    const doc = packuments.get(decodeURIComponent(urlPath.slice(1)));
    res.writeHead(doc ? 200 : 404, { 'content-type': 'application/json' });
    res.end(JSON.stringify(doc ?? {}));
  });
  await new Promise<void>((resolve) => server.listen(0, '127.0.0.1', resolve));
  const { port } = server.address() as { port: number };
  const base = `http://127.0.0.1:${port}`;
  for (const pkg of packages) {
    const manifest = { name: pkg.name, version: pkg.version, ...(pkg.manifest ?? {}) };
    const bytes = tgz({ 'package.json': JSON.stringify(manifest), ...(pkg.files ?? {}) });
    const tarballPath = `/${pkg.name}/-/${pkg.name.split('/').pop()}-${pkg.version}.tgz`;
    tarballs.set(tarballPath, pkg.unfetchable ? null : bytes);
    const doc = packuments.get(pkg.name) ?? { name: pkg.name, 'dist-tags': {}, versions: {} };
    doc.versions[pkg.version] = {
      ...manifest,
      dist: { tarball: `${base}${tarballPath}`, integrity: integrityOf(bytes) },
    };
    doc['dist-tags'].latest = pkg.version;
    packuments.set(pkg.name, doc);
  }
  return {
    url: `${base}/`,
    tarballs: requested,
    close: () => new Promise<void>((resolve) => server.close(() => resolve())),
  };
}

/**
 * Point every installer this process spawns at `registry`, with a store and
 * cache under `scratch`, so the developer's own store is never read. Returns
 * the restore.
 */
export function useRegistry(registry: LocalRegistry, scratch: string): () => void {
  const values: Record<string, string> = {
    npm_config_registry: registry.url,
    npm_config_store_dir: path.join(scratch, 'store'),
    npm_config_cache_dir: path.join(scratch, 'cache'),
  };
  const previous = Object.fromEntries(Object.keys(values).map((k) => [k, process.env[k]]));
  Object.assign(process.env, values);
  return () => {
    for (const [k, v] of Object.entries(previous)) {
      if (v === undefined) delete process.env[k];
      else process.env[k] = v;
    }
  };
}

/**
 * The longest any test waits for the engine to answer one request (carrick#4781).
 * The slowest real answer in the suite is a capture_v2 or check_v2 over the
 * fixture corpus, about 20 s on a loaded CI runner; two minutes is far above
 * that, so only a silent engine reaches it.
 */
export const ENGINE_WAIT_MS = 120_000;

/**
 * Start the compiler engine as a test child. `--inspect-port=0` arms the
 * inspector on a free port without opening it: a stuck engine can then be
 * asked for its JavaScript stack with SIGUSR1 (see `EngineWatch.stack`),
 * which a plain Node child does not answer with a dump and which a busy loop
 * cannot refuse, because the inspector runs on its own thread.
 */
export function spawnEngine(
  script: string = SIDECAR_PATH,
  env?: NodeJS.ProcessEnv,
  execPath: string = 'node'
): ChildProcessWithoutNullStreams {
  return spawn(execPath, ['--inspect-port=0', script], {
    stdio: ['pipe', 'pipe', 'pipe'],
    ...(env === undefined ? {} : { env: { ...process.env, ...env } }),
  });
}

/** One line of engine output, cut so a frame with no newline cannot flood a failure message. */
const EVIDENCE_LINE_CHARS = 2000;
/** Engine stderr kept, as raw text: a partial last line counts as a line. */
const STDERR_KEPT_CHARS = 128 * 1024;
const STDERR_TAIL_LINES = 40;

const cut = (text: string): string =>
  text.length <= EVIDENCE_LINE_CHARS ? text : `${text.slice(0, EVIDENCE_LINE_CHARS)}... (${text.length - EVIDENCE_LINE_CHARS} more chars)`;

/**
 * What an engine child has said so far, kept as evidence for the test that
 * waits on it: the tail of its stderr as raw text (so a line it never ended
 * still shows) and the last frame on its stdout, with any unfinished frame.
 */
export class EngineWatch {
  private stderrText = '';
  private lastLine = '';
  private partial = '';

  /** `stdout: false` for a test that reads stdout itself and may pause it. */
  constructor(
    readonly child: ChildProcessWithoutNullStreams,
    options: { stdout?: boolean } = {}
  ) {
    child.stderr.on('data', (data: Buffer) => {
      this.stderrText = (this.stderrText + data.toString()).slice(-STDERR_KEPT_CHARS);
    });
    if (options.stdout !== false) {
      child.stdout.on('data', (data: Buffer) => {
        const lines = (this.partial + data.toString()).split('\n');
        this.partial = lines.pop() ?? '';
        for (const line of lines) if (line.trim()) this.lastLine = line;
      });
    }
  }

  /** Everything the engine wrote to stderr in its life (up to the kept tail). */
  stderr(): string {
    return this.stderrText;
  }

  /** The last `lines` lines of stderr, an unfinished last line included. */
  stderrTail(lines: number = STDERR_TAIL_LINES): string {
    const all = this.stderrText.split('\n');
    if (all[all.length - 1] === '') all.pop();
    return all.slice(-lines).map(cut).join('\n');
  }

  /** The last whole frame on stdout, and the unfinished one if there is one. */
  lastFrame(): string {
    const whole = this.lastLine ? cut(this.lastLine) : '(none)';
    return this.partial ? `${whole}\n  unfinished (no newline yet): ${cut(this.partial)}` : whole;
  }

  alive(): boolean {
    const child = this.child;
    return child.exitCode === null && child.signalCode === null;
  }

  /**
   * The engine's JavaScript stack, top first, or why there is none. SIGUSR1
   * opens the inspector the spawn armed; Debugger.pause stops the engine
   * wherever it is, in a synchronous loop too.
   */
  async stack(limitMs: number = 3000): Promise<string> {
    const pid = this.child.pid;
    if (!this.alive() || pid === undefined) return 'unavailable: the engine had already exited';
    if (typeof WebSocket === 'undefined') return 'unavailable: no WebSocket in this Node';
    const mark = this.stderrText.length;
    const deadline = Date.now() + limitMs;
    try {
      process.kill(pid, 'SIGUSR1');
      let url: string | undefined;
      while (Date.now() < deadline && url === undefined) {
        await new Promise((resolve) => setTimeout(resolve, 50));
        url = /ws:\/\/\S+/.exec(this.stderrText.slice(Math.max(0, mark - 1)))?.[0];
      }
      if (url === undefined) return `unavailable: no inspector address within ${limitMs} ms`;
      const ws = new WebSocket(url);
      const frames = await new Promise<string>((resolve) => {
        const scripts = new Map<string, string>();
        const timer = setTimeout(() => {
          resolve('unavailable: the inspector did not pause the engine in time');
        }, Math.max(500, deadline - Date.now()));
        ws.onerror = () => {
          clearTimeout(timer);
          resolve('unavailable: the inspector connection failed');
        };
        ws.onopen = () => {
          ws.send(JSON.stringify({ id: 1, method: 'Debugger.enable' }));
          ws.send(JSON.stringify({ id: 2, method: 'Debugger.pause' }));
        };
        ws.onmessage = (event) => {
          const message = JSON.parse(String(event.data)) as {
            method?: string;
            params?: {
              url?: string;
              scriptId?: string;
              callFrames?: Array<{ functionName: string; location: { scriptId: string; lineNumber: number; columnNumber: number } }>;
            };
          };
          if (message.method === 'Debugger.scriptParsed' && message.params?.scriptId) {
            scripts.set(message.params.scriptId, message.params.url ?? '');
          }
          if (message.method === 'Debugger.paused' && message.params?.callFrames) {
            clearTimeout(timer);
            resolve(
              message.params.callFrames
                .slice(0, 12)
                .map((f) => `  at ${f.functionName || '(anonymous)'} (${scripts.get(f.location.scriptId) || 'unknown script'}:${f.location.lineNumber + 1}:${f.location.columnNumber + 1})`)
                .join('\n')
            );
          }
        };
      });
      try {
        ws.close();
      } catch {
        // The engine is killed next.
      }
      return frames;
    } catch (err) {
      return `unavailable: ${err instanceof Error ? err.message : String(err)}`;
    }
  }

  /**
   * The error for a wait that ran out: what was waited for, for how long,
   * whether the engine was still alive, its last stderr lines and last
   * frame, and (`diagnose`) its JavaScript stack. The engine is killed after
   * the evidence is read (`kill`), so a stuck child cannot hold the test
   * process, and the shard, until the per-file limit.
   */
  async expire(
    what: { action: string; id: string },
    limitMs: number,
    waitedMs: number,
    options: { kill?: boolean; diagnose?: boolean } = {}
  ): Promise<Error> {
    const alive = this.alive();
    // Its own words first: the stack request makes the inspector write to stderr.
    const lastFrame = this.lastFrame();
    const stderrTail = this.stderrTail() || '  (nothing)';
    const stack = options.diagnose === false ? 'not asked' : await this.stack();
    const file = path.relative(process.cwd(), process.argv[1] ?? '') || '(unknown test file)';
    const message = [
      `Request timeout: no answer to '${what.action}' (${what.id}) within ${limitMs} ms (waited ${waitedMs} ms)`,
      `  test file: ${file}`,
      `  engine pid ${String(this.child.pid)}: ${alive ? 'still alive' : `already exited (code ${String(this.child.exitCode)}, signal ${String(this.child.signalCode)})`}`,
      `  last frame it sent: ${lastFrame}`,
      `  JavaScript stack of the engine:\n${stack}`,
      `  last ${STDERR_TAIL_LINES} lines of its stderr:\n${stderrTail}`,
    ].join('\n');
    if (options.kill !== false && this.alive()) this.child.kill('SIGKILL');
    return new Error(message);
  }
}

/**
 * Wait for `wait` (the engine's answer, or its exit) for at most `limitMs`.
 * On the limit the engine is killed and the wait fails with `watch`'s
 * evidence (carrick#4781). Every test that waits on an engine child goes
 * through this, so none can sit silent until the shard's per-file kill.
 */
export async function boundedEngineWait<T>(
  watch: EngineWatch,
  wait: Promise<T>,
  what: { action: string; id: string },
  limitMs: number = ENGINE_WAIT_MS,
  options: { kill?: boolean; diagnose?: boolean } = {}
): Promise<T> {
  const began = Date.now();
  let timer: NodeJS.Timeout | undefined;
  const limit = new Promise<never>((_, reject) => {
    timer = setTimeout(() => {
      watch.expire(what, limitMs, Date.now() - began, options).then(reject, reject);
    }, limitMs);
    timer.unref();
  });
  try {
    return await Promise.race([wait, limit]);
  } finally {
    clearTimeout(timer);
  }
}

/**
 * Helper class to manage sidecar process communication
 */
export class SidecarClient {
  private process: ChildProcessWithoutNullStreams | null = null;
  private watch: EngineWatch | null = null;
  private responseBuffer: string = '';
  private readonly seen: unknown[] = [];
  private responsePromises: Array<{
    resolve: (response: unknown) => void;
    reject: (error: Error) => void;
  }> = [];

  /** `script` is the program to run; tests of this class give a stand-in. */
  constructor(private readonly script: string = SIDECAR_PATH) {}

  /** Every frame the engine has sent, progress frames included. */
  frames(): unknown[] {
    return [...this.seen];
  }

  /** Everything the engine wrote to stderr so far. */
  stderr(): string {
    return this.watch?.stderr() ?? '';
  }

  /**
   * Start the sidecar process, with `env` added to this process's environment
   */
  async start(env?: NodeJS.ProcessEnv): Promise<void> {
    return new Promise((resolve, reject) => {
      const child = spawnEngine(this.script, env);
      this.process = child;
      this.watch = new EngineWatch(child);
      // A write to an engine that is gone is the answer's failure, not a crash.
      child.stdin.on('error', () => {});

      // Handle stdout (JSON responses)
      child.stdout.on('data', (data: Buffer) => {
        this.responseBuffer += data.toString();

        // Process complete lines
        const lines = this.responseBuffer.split('\n');
        this.responseBuffer = lines.pop() || '';

        for (const line of lines) {
          if (line.trim()) {
            try {
              const response = JSON.parse(line);
              this.seen.push(response);
              // A progress frame is not an answer (carrick#1914).
              if (response?.status === 'progress') continue;
              const promise = this.responsePromises.shift();
              // What the engine logged before it answered is in the other pipe,
              // which this turn of the event loop may not have read yet.
              if (promise) setImmediate(() => promise.resolve(response));
            } catch (err) {
              console.error('Failed to parse response:', line);
            }
          }
        }
      });

      // Handle stderr (logs)
      child.stderr.on('data', (data: Buffer) => {
        // Log to console for debugging
        const msg = data.toString().trim();
        if (msg) {
          console.error('[sidecar stderr]', msg);
        }
      });

      child.on('error', (err) => {
        reject(err);
      });

      // A sidecar that dies mid-request answers nothing: fail the waiting
      // requests now, naming the death and what it said, instead of leaving
      // them pending.
      child.on('exit', (code, signal) => {
        for (const p of this.responsePromises.splice(0)) {
          p.reject(
            new Error(
              `sidecar exited (code ${code}, signal ${signal}) before it answered\n` +
                `  last frame it sent: ${this.watch?.lastFrame() ?? '(none)'}\n` +
                `  last ${STDERR_TAIL_LINES} lines of its stderr:\n${this.watch?.stderrTail() || '  (nothing)'}`
            )
          );
        }
      });

      // Give it a moment to start up
      setTimeout(resolve, 100);
    });
  }

  /**
   * Send a request and wait for the response. On the limit (default 10 s;
   * compiler-heavy actions like capture_v2 build multiple ts programs and
   * need longer on slow CI runners; `ENGINE_WAIT_MS` for the longest) the
   * engine is killed and the failure carries `EngineWatch.expire`'s evidence.
   * `options` turn the kill and the stack off, for a caller that handles a
   * stuck engine itself.
   */
  async send<T = unknown>(
    request: Record<string, unknown>,
    timeoutMs: number = 10000,
    options: { kill?: boolean; diagnose?: boolean } = {}
  ): Promise<T> {
    if (!this.process || !this.watch) {
      throw new Error('Sidecar not started');
    }
    let entry: { resolve: (response: unknown) => void; reject: (error: Error) => void } | undefined;
    const answer = new Promise<T>((resolve, reject) => {
      entry = { resolve: resolve as (r: unknown) => void, reject };
      this.responsePromises.push(entry);
      this.process!.stdin.write(JSON.stringify(request) + '\n');
    });
    try {
      return await boundedEngineWait(
        this.watch,
        answer,
        { action: String(request.action), id: String(request.request_id) },
        timeoutMs,
        options
      );
    } catch (err) {
      const index = this.responsePromises.indexOf(entry!);
      if (index !== -1) this.responsePromises.splice(index, 1);
      throw err;
    }
  }

  /**
   * Stop the sidecar process. A sidecar stuck in a synchronous loop never
   * runs its SIGTERM handler, and a child that stays alive keeps the whole
   * test process from exiting (carrick#4781): after a bounded wait the child
   * is killed outright, and this returns only once it is gone.
   */
  async stop(graceMs: number = 5000): Promise<void> {
    const child = this.process;
    if (!child) return;
    const closed = new Promise<void>((resolve) => {
      if (child.exitCode !== null || child.signalCode !== null) resolve();
      else child.once('exit', () => resolve());
    });
    if (this.watch?.alive()) {
      try {
        await this.send({ action: 'shutdown', request_id: 'shutdown' }, 3000, { kill: false, diagnose: false });
      } catch {
        // Ignore shutdown errors
      }
    }
    this.process = null;
    child.kill();
    const timer = setTimeout(() => {
      console.error(`[helpers] sidecar ignored SIGTERM for ${graceMs} ms (pid ${child.pid}); killing it`);
      child.kill('SIGKILL');
    }, graceMs);
    await closed;
    clearTimeout(timer);
    // The pipes may still hold its last words for a tick after the exit.
    await new Promise((resolve) => setImmediate(resolve));
  }
}

/**
 * The kinds each rows version holds: version 1 (carrick#2405); version 2 adds
 * `impl` and `jsx` (carrick#2430); version 3 adds `decl` (carrick#2448);
 * version 4 drops `impl` (carrick#2561); version 5 adds `typed_decl` (carrick#2448); version 6 adds `receiver_type`; version 7 widens the flags to sixteen bits.
 */
const VERSION_1_KINDS = new Set(['call', 'member', 'compare', 'ident']);
const VERSION_2_KINDS = new Set([...VERSION_1_KINDS, 'impl', 'jsx']);

/** The flag bits a later walk adds to rows of a version-1 kind (carrick#2508). */
const LATER_FLAGS = FLAG_PUBLISHED | FLAG_MODULE_DEFAULT;

/**
 * A decompressed rows file as version `v` wrote it: the header's `v` set to
 * `v`, every row of a later kind dropped and the flag bits `cleared`, every
 * other byte as written.
 */
function asVersionRows(text: string, v: number, kinds: Set<string>, cleared: number): string {
  const lines = text.trimEnd().split('\n');
  const header = { ...(JSON.parse(lines[0]) as Record<string, unknown>), v };
  const files = lines.slice(1).map((line) => {
    const file = JSON.parse(line) as { r: unknown[][] };
    const rows = file.r
      .filter((row) => kinds.has(row[0] as string))
      .map((row) => [...row.slice(0, 8), (row[8] as number) & ~cleared]);
    return JSON.stringify({ ...file, r: rows });
  });
  return [JSON.stringify(header), ...files].join('\n') + '\n';
}

/** A decompressed rows file as version 1 wrote it, before the publication bits (carrick#2508). */
export function asVersion1Rows(text: string): string {
  return asVersionRows(text, 1, VERSION_1_KINDS, LATER_FLAGS);
}

/** Whether the engine under test runs on the compiler layer (src/ts7): `typescript` is then the layer, which alone has the native compiler's handles. */
export const onCompilerLayer = 'NodeHandle' in ts;

/** A decompressed rows file as version 2 wrote it. */
export function asVersion2Rows(text: string): string {
  return asVersionRows(text, 2, VERSION_2_KINDS, 0);
}

/**
 * A `list_library_surface` surface with every handler parameter's `type_id`
 * resolved back to the `type` and `members` of its `handler_types` entry
 * (carrick#2977), the shape the lister wrote inline before the table, and
 * `handler_types`, `types` and `handler_params_left_out` dropped. `dropped`
 * sums each referring parameter's entry `dropped`: what the inline lister
 * counted as `handlers_truncated` when its budget left nothing out.
 */
export function inlineHandlerParams(surface: Record<string, unknown>): {
  surface: Record<string, unknown>;
  dropped: number;
} {
  type Entry = { id: number; type: string; members: unknown[]; dropped: number };
  const byId = new Map(((surface.handler_types as Entry[] | undefined) ?? []).map(entry => [entry.id, entry]));
  let dropped = 0;
  const { handler_types: _t, types: _y, handler_params_left_out: _l, ...rest } = surface;
  const inline = JSON.parse(JSON.stringify(rest), (key, value) => {
    if (key !== 'params' || !Array.isArray(value)) return value;
    return value.map((param: { param: number; name: string; type_id?: number }) => {
      if (param.type_id === undefined) return param;
      const entry = byId.get(param.type_id);
      if (!entry) throw new Error(`type_id ${param.type_id} has no entry`);
      dropped += entry.dropped;
      return { param: param.param, name: param.name, type: entry.type, members: entry.members };
    });
  }) as Record<string, unknown>;
  return { surface: inline, dropped };
}
