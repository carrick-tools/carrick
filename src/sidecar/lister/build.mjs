#!/usr/bin/env node
/**
 * Build the surface lister artifact (carrick#1660, L11b): the compiler engine
 * bundle and the native compiler it reads with, as one tarball, and the
 * manifest the cloud's library store pins it by. The store lists a package with
 * the same engine and the same tsrs build the cloud runner reads with.
 *
 *   node lister/build.mjs --tag <release tag> --source-sha <commit> [--engine <dir>] [--out <dir>]
 *
 * `--engine` is the engine bundle folder `npm run build` makes (default
 * `dist/engine`) or the one CI packs as `carrick-engine-<sha>.tar.gz`, unpacked.
 * It runs on linux-arm64 only: that is the architecture the library lambdas run
 * on, and it installs the tsrs binary for it.
 *
 * Writes into `--out` (default `dist/lister`):
 * - `carrick-lister-linux-arm64.tar.gz`: the engine folder as it is
 *   (`dist/src/{index,tsq-main,chunk-*}.js`, `lib/`, `walk-compiler.json`,
 *   the licences) with `node_modules/typescript-native` (tsrs) and
 *   `node_modules/@tsrs/linux-arm64-gnu` beside it, both installed from the
 *   versions and hashes in this sidecar's own `package-lock.json`, so the
 *   compiler is pinned once for the runner, the cloud package and the lister.
 *   The engine finds `lib/` and `node_modules` from its own place, three levels
 *   above `dist/src/index.js` (`src/native-compiler.ts`).
 * - `carrick-lister.manifest.json`: `{ tag, source_sha, entry, layout, node_floor,
 *   protocol, compiler, files: { <tarball>: sha256 } }`. `entry` is a path
 *   inside the extracted folder. The pin copies `tag`, `source_sha`, `entry`,
 *   `layout` and `files`.
 * - `carrick-lister/`: the folder the tarball was packed from.
 *
 * The lister speaks the sidecar's stdio protocol unchanged: `init` answers
 * `ready`, `list_library_surface` answers `success` with `surfaces` and
 * `surface_sha256`. Reference: src/sidecar/README.md, "The surface lister artifact".
 */
import { createHash } from 'node:crypto';
import { spawnSync } from 'node:child_process';
import { cpSync, existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { parseArgs } from 'node:util';
import { TSRS_PLATFORM_PACKAGE } from '../../../npm/cloud/build.mjs';

export const TARBALL = 'carrick-lister-linux-arm64.tar.gz';
export const MANIFEST = 'carrick-lister.manifest.json';
/** The folder the tarball is packed from, and the one the store extracts it into. */
export const FOLDER = 'carrick-lister';
/** The path of the engine's entry inside the extracted folder. */
export const ENTRY = 'dist/src/index.js';
/** The oldest Node major the artifact runs on: the engine's own floor (`engines.node` in the sidecar's manifest) and the store's `nodejs24.x`. */
export const NODE_FLOOR = '24';
/** The sidecar's stdio protocol (src/sidecar/README.md, "Message Protocol"). */
export const PROTOCOL = 'sidecar-stdio';
/** The platform package that holds tsrs's executable on linux-arm64 (glibc): the one the cloud package names (npm/cloud/build.mjs). */
export const PLATFORM_PACKAGE = TSRS_PLATFORM_PACKAGE;

const sidecarRoot = resolve(dirname(fileURLToPath(import.meta.url)), '..');

const sha256 = (buffer) => createHash('sha256').update(buffer).digest('hex');

/** What an engine folder must hold to start. */
const REQUIRED = [join('dist', 'src', 'index.js'), join('dist', 'src', 'tsq-main.js'), join('lib', 'package.json'), 'walk-compiler.json', 'package.json'];

/**
 * The two packages the lister installs and the lock that pins them, read from
 * the sidecar's own lockfile and never typed here: `tsrs` as `typescript-native`
 * (the name the engine looks the native compiler up by), and tsrs's linux-arm64
 * platform package as a plain dependency (the install omits optional ones).
 *
 * @param {{ packages: Record<string, any> }} lock the parsed `package-lock.json`
 * @param {Record<string, unknown>} enginePackage the engine folder's own `package.json`
 */
export function listerInstall(lock, enginePackage) {
  const entry = (name) => {
    const found = lock.packages?.[`node_modules/${name}`];
    if (!found?.version || !found.resolved || !found.integrity) throw new Error(`lister/build.mjs: package-lock.json has no pinned ${name}`);
    return found;
  };
  const tsrs = entry('tsrs');
  const platform = entry(PLATFORM_PACKAGE);
  if (tsrs.version !== platform.version) {
    throw new Error(`lister/build.mjs: tsrs ${tsrs.version} and ${PLATFORM_PACKAGE} ${platform.version} differ in package-lock.json`);
  }
  const dependencies = { [PLATFORM_PACKAGE]: platform.version, 'typescript-native': `npm:tsrs@${tsrs.version}` };
  const packageJson = { ...enginePackage, dependencies };
  const keep = (found, keys) => Object.fromEntries(keys.filter((key) => key in found).map((key) => [key, found[key]]));
  const packageLock = {
    name: enginePackage.name,
    lockfileVersion: 3,
    requires: true,
    packages: {
      '': { name: enginePackage.name, dependencies },
      [`node_modules/${PLATFORM_PACKAGE}`]: keep(platform, ['version', 'resolved', 'integrity', 'cpu', 'libc', 'license', 'os', 'engines']),
      'node_modules/typescript-native': { name: 'tsrs', ...keep(tsrs, ['version', 'resolved', 'integrity', 'license', 'bin', 'engines']) },
    },
  };
  return { packageJson, packageLock, compiler: { name: 'tsrs', version: tsrs.version } };
}

function run(command, args, options) {
  const result = spawnSync(command, args, { stdio: ['ignore', 'inherit', 'inherit'], ...options });
  if (result.status !== 0) throw new Error(`lister/build.mjs: \`${command} ${args.join(' ')}\` ${result.error ? String(result.error) : `exited ${result.status}`}`);
}

/** Build the artifact into `outDir` from the engine folder `engineDir`; returns the manifest. */
export function buildLister({ tag, sourceSha, engineDir, outDir }) {
  if (!tag || !sourceSha) throw new Error('lister/build.mjs: --tag and --source-sha are required');
  if (process.platform !== 'linux' || process.arch !== 'arm64') {
    throw new Error(`lister/build.mjs: this host is ${process.platform}-${process.arch}; the lister is built on linux-arm64, the architecture the library lambdas run on`);
  }
  const missing = REQUIRED.filter((file) => !existsSync(join(engineDir, file)));
  if (missing.length > 0) throw new Error(`lister/build.mjs: ${engineDir} is not an engine bundle (no ${missing.join(', ')}); run npm run build first`);
  if (existsSync(join(engineDir, 'node_modules'))) throw new Error(`lister/build.mjs: ${engineDir} holds a node_modules folder; the engine carries no compiler`);

  const folder = join(outDir, FOLDER);
  rmSync(outDir, { recursive: true, force: true });
  mkdirSync(outDir, { recursive: true });
  cpSync(engineDir, folder, { recursive: true });

  const lock = JSON.parse(readFileSync(join(sidecarRoot, 'package-lock.json'), 'utf8'));
  const enginePackage = JSON.parse(readFileSync(join(folder, 'package.json'), 'utf8'));
  const { packageJson, packageLock, compiler } = listerInstall(lock, enginePackage);
  writeFileSync(join(folder, 'package.json'), `${JSON.stringify(packageJson, null, 2)}\n`);
  writeFileSync(join(folder, 'package-lock.json'), `${JSON.stringify(packageLock, null, 2)}\n`);
  run('npm', ['ci', '--omit=dev', '--ignore-scripts', '--no-audit', '--no-fund'], { cwd: folder });
  rmSync(join(folder, 'package-lock.json'));

  const installed = (name) => JSON.parse(readFileSync(join(folder, 'node_modules', name, 'package.json'), 'utf8'));
  if (installed('typescript-native').name !== 'tsrs' || installed('typescript-native').version !== compiler.version) {
    throw new Error('lister/build.mjs: typescript-native is not the tsrs the lockfile pins');
  }
  if (installed(PLATFORM_PACKAGE).version !== compiler.version) throw new Error(`lister/build.mjs: ${PLATFORM_PACKAGE} is not the version the lockfile pins`);

  // Sorted names, no times or owners, and no time in the gzip header: the same
  // folder packs to the same bytes.
  const tarball = join(outDir, TARBALL);
  run('sh', ['-c', 'tar --sort=name --mtime="2000-01-01 00:00:00Z" --owner=0 --group=0 --numeric-owner -cf - . | gzip -n -9 > "$1"', 'sh', tarball], { cwd: folder });

  const manifest = {
    tag,
    source_sha: sourceSha,
    entry: ENTRY,
    layout: 'tarball',
    node_floor: NODE_FLOOR,
    protocol: PROTOCOL,
    compiler,
    files: { [TARBALL]: sha256(readFileSync(tarball)) },
  };
  writeFileSync(join(outDir, MANIFEST), `${JSON.stringify(manifest, null, 2)}\n`);
  return manifest;
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const { values } = parseArgs({
    options: {
      tag: { type: 'string' },
      'source-sha': { type: 'string' },
      engine: { type: 'string', default: join(sidecarRoot, 'dist', 'engine') },
      out: { type: 'string', default: join(sidecarRoot, 'dist', 'lister') },
    },
  });
  const outDir = resolve(values.out);
  const manifest = buildLister({ tag: values.tag, sourceSha: values['source-sha'], engineDir: resolve(values.engine), outDir });
  console.log(`lister/build.mjs: ${join(outDir, TARBALL)} (${manifest.files[TARBALL]})`);
}
