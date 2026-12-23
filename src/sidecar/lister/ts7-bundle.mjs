#!/usr/bin/env node
/**
 * Build the engine for a customer's machine as one file with no TypeScript 6
 * in it: the built sidecar, with the compiler layer (src/ts7) in place of
 * `typescript` and of the copy inside `@ts-morph/common`.
 *
 *   npm ci --prefix lister   # once: esbuild, kept out of the sidecar's own install
 *   node lister/ts7-bundle.mjs [--out <dir>]
 *
 * Writes a folder shaped like the sidecar's own (default `dist/engine`, which
 * `npm run build` makes and a source checkout runs), which `CARRICK_SIDECAR_DIR`
 * can name: two entries in `dist/src`, the engine (`index.js`) and the compiler
 * tools a model reads source with (`tsq-main.js`, `carrick __tsq`), with the
 * code they share in one chunk, a `package.json`,
 * the library files the compiler reads in `lib/` (`scripts/lay-library.mjs`),
 * and `walk-compiler.json`, the compiler the rows walk with (carrick#3245). The
 * native compiler is the one npm installed (`typescript-native`), found from
 * the bundle's place as node finds a package: the sidecar's own `node_modules`
 * for the default folder.
 *
 * Both packages ship it (npm/carrick/scripts/copy-sidecar.mjs, npm/cloud/build.mjs)
 * and the Action tarball (scripts/action-tarball.sh). Every Rust test and every
 * scan from a source checkout runs it (`src/engine_stamp.rs`).
 */
import { build } from 'esbuild';
import { copyFileSync, existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { dirname, join, relative, resolve, sep } from 'node:path';
import { fileURLToPath } from 'node:url';
import { parseArgs } from 'node:util';
import { LIBRARY_FOLDER, layLibrary, writeWalkCompiler } from '../scripts/lay-library.mjs';

const sidecarRoot = resolve(dirname(fileURLToPath(import.meta.url)), '..');
const built = join(sidecarRoot, 'dist', 'src');
const LAYER = join(built, 'ts7', 'index.js');

// The compiled sidecar is ESM; TypeScript and ts-morph are CommonJS and read
// `require`, `__filename` and `__dirname` when they load. An ESM file has none
// of the three, so the bundle defines them from its own location. The names
// are only ever read by the CommonJS modules esbuild wraps.
export const BANNER = [
  "import { createRequire as __carrickCreateRequire } from 'node:module';",
  "import { fileURLToPath as __carrickFileURLToPath } from 'node:url';",
  "import { dirname as __carrickDirname } from 'node:path';",
  'const require = __carrickCreateRequire(import.meta.url);',
  'const __filename = __carrickFileURLToPath(import.meta.url);',
  'const __dirname = __carrickDirname(__filename);',
].join('\n');

/** The layer for `import ts from 'typescript'`, and for CommonJS code that requires it. */
const layerAsTypescript = {
  name: 'layer-as-typescript',
  setup(on) {
    const layer = (kind) => (kind === 'require-call' ? { path: 'typescript', namespace: 'layer' } : { path: LAYER });
    on.onResolve({ filter: /^typescript$/ }, ({ kind }) => layer(kind));
    on.onResolve({ filter: /^\.\/typescript(\.js)?$/ }, ({ kind, importer }) =>
      importer.includes(join('@ts-morph', 'common')) ? layer(kind) : undefined
    );
    on.onLoad({ filter: /.*/, namespace: 'layer' }, () => ({
      contents: `module.exports = require(${JSON.stringify(LAYER)}).default;`,
      resolveDir: sidecarRoot,
    }));
  },
};

/** Each module finds files from its own place (`import.meta.url`), which in one file is the bundle's. Give each its own back. */
export const ownPlace = {
  name: 'own-place',
  setup(on) {
    on.onLoad({ filter: /\.js$/ }, ({ path }) => {
      if (!path.startsWith(built + sep)) return undefined;
      const place = JSON.stringify(`./${relative(built, path).split(sep).join('/')}`);
      return { loader: 'js', contents: readFileSync(path, 'utf8').replaceAll('import.meta.url', `new URL(${place}, import.meta.url).href`) };
    });
  },
};

/** The entries a package starts, by their name in `dist/src`. */
export const ENTRIES = ['index', 'tsq-main'];

/** The engine folder a source checkout runs, below the sidecar. */
export const ENGINE_FOLDER = join('dist', 'engine');

/** Build the bundle, with its library files and walk identity, into `outDir`; returns the files it was made from. */
export async function buildTs7Bundle({ outDir, plugins = [layerAsTypescript, ownPlace] }) {
  if (!existsSync(LAYER)) throw new Error(`lister/ts7-bundle.mjs: ${LAYER} is missing; run npm run build first`);
  const outdir = join(outDir, 'dist', 'src');
  rmSync(outdir, { recursive: true, force: true });
  mkdirSync(outdir, { recursive: true });
  const { metafile } = await build({
    entryPoints: Object.fromEntries(ENTRIES.map((name) => [name, join(built, `${name}.js`)])),
    absWorkingDir: sidecarRoot,
    bundle: true,
    splitting: true,
    chunkNames: 'chunk-[hash]',
    platform: 'node',
    format: 'esm',
    target: 'node24',
    outdir,
    external: ['*.node'],
    banner: { js: BANNER },
    charset: 'utf8',
    legalComments: 'eof',
    logLevel: 'warning',
    metafile: true,
    plugins,
  });
  writeFileSync(join(outDir, 'package.json'), `${JSON.stringify({ name: '@carrick/type-sidecar', private: true, type: 'module' }, null, 2)}\n`);
  const stamp = join(built, 'engine-stamp.json');
  if (existsSync(stamp)) copyFileSync(stamp, join(outDir, 'dist', 'src', 'engine-stamp.json'));
  copyFileSync(join(sidecarRoot, 'node_modules', 'ts-morph', 'LICENSE'), join(outDir, 'LICENSE-ts-morph'));
  writeWalkCompiler(outDir, await layLibrary(join(sidecarRoot, 'node_modules'), join(outDir, LIBRARY_FOLDER)));
  return Object.keys(metafile.inputs);
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const { values } = parseArgs({ options: { out: { type: 'string', default: join(sidecarRoot, ENGINE_FOLDER) } } });
  const outDir = resolve(values.out);
  for (const made of ['dist', 'node_modules']) rmSync(join(outDir, made), { recursive: true, force: true });
  const inputs = await buildTs7Bundle({ outDir });
  console.log(`lister/ts7-bundle.mjs: ${outDir} (${inputs.length} files)`);
}
