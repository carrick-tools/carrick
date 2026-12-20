/**
 * Seam enforcement for the v2 capture bundle (pinned decision 11a: "seam,
 * not split" — one cleanly bounded bundle, the stdio action surface is the
 * only contract, zero cross-boundary imports outside it).
 *
 * Mechanically pins:
 *  1. Modules inside src/capture/ import only node builtins, `typescript`,
 *     and each other — never ts-morph, never the legacy sidecar modules.
 *  2. Modules outside the bundle reach it only through the two sanctioned
 *     doors: types from capture/api.js (types.ts) and captureStub from
 *     capture/index.js (the dispatcher).
 */

import { describe, it } from 'node:test';
import * as assert from 'node:assert';
import * as fs from 'node:fs';
import * as path from 'node:path';
import { fileURLToPath } from 'node:url';

const __dirname = path.dirname(fileURLToPath(import.meta.url));
// dist/test -> sidecar root is two levels up; sources live in src/.
const SRC = path.join(__dirname, '..', '..', 'src');
const CAPTURE = path.join(SRC, 'capture');

const COMPILER_LEAVES = ['../native-compiler.js', '../answer-watch.js'];

function importsOf(file: string): string[] {
  // Strip comments first: doc prose legitimately mentions import("...").
  const text = fs
    .readFileSync(file, 'utf8')
    .replace(/\/\*[\s\S]*?\*\//g, '')
    .replace(/^\s*\/\/.*$/gm, '');
  const specs: string[] = [];
  const re = /(?:from|import)\s+['"]([^'"]+)['"]/g;
  let m: RegExpExecArray | null;
  while ((m = re.exec(text)) !== null) specs.push(m[1]);
  // import('...') type references count as boundary crossings too.
  const typeRe = /import\(\s*['"]([^'"]+)['"]\s*\)/g;
  while ((m = typeRe.exec(text)) !== null) specs.push(m[1]);
  // Code-generation templates (`import('${spec}')`) are emitted strings,
  // not imports of this module.
  return specs.filter((s) => !s.includes('${'));
}

/**
 * Import statements in `source` that reach capture/ other than as
 * `import type { ... } from '<capture>/index.js'`. Comments are stripped; a
 * value import, a mixed import, a side-effect import and a dynamic
 * import() all count.
 */
function nonTypeCaptureImports(source: string): string[] {
  const text = source.replace(/\/\*[\s\S]*?\*\//g, '').replace(/^\s*\/\/.*$/gm, '');
  const found: string[] = [];
  const statements = /(?:^|[;\n])\s*(import\b[^;]*?['"][^'"]*capture\/[^'"]*['"])|(import\(\s*['"][^'"]*capture\/[^'"]*['"]\s*\))/g;
  let m: RegExpExecArray | null;
  while ((m = statements.exec(text)) !== null) {
    const statement = (m[1] ?? m[2]).trim();
    if (!/^import\s+type\s*\{[^}]*\}\s*from\s*['"]\.\/capture\/index\.js['"]$/.test(statement)) found.push(statement);
  }
  return found;
}

function tsFiles(dir: string): string[] {
  return fs
    .readdirSync(dir, { withFileTypes: true })
    .filter((e) => e.isFile() && e.name.endsWith('.ts'))
    .map((e) => path.join(dir, e.name));
}

describe('capture bundle seam (pinned decision 11a)', () => {
  it('capture/ imports only node builtins, typescript, and itself', () => {
    for (const file of tsFiles(CAPTURE)) {
      for (const spec of importsOf(file)) {
        if (spec.startsWith('node:') || spec === 'typescript') continue;
        // The judge's walks load TypeScript 7 at run time from the package
        // beside its executable; they import its types only.
        if (
          path.basename(file) === 'type-reader.ts' &&
          ['typescript-native/ast', 'typescript-native/sync'].includes(spec)
        ) {
          const statement = fs.readFileSync(file, 'utf8').split('\n').find((l) => l.includes(`'${spec}'`));
          assert.match(statement ?? '', /^import type /, `${spec} is imported for more than its types`);
          continue;
        }
        // Which compiler is installed, and the watch on its answers, are one
        // answer for the judge and the compiler layer (src/ts7) alike. Both
        // are leaves: node builtins, and the compiler's types, only.
        if (COMPILER_LEAVES.includes(spec)) {
          const leaf = path.join(SRC, path.basename(spec, '.js') + '.ts');
          for (const its of importsOf(leaf)) assert.match(its, /^(node:|typescript-native\/)/, `${leaf} is no leaf`);
          continue;
        }
        // A relative specifier must RESOLVE inside capture/: a `./`-prefixed
        // escape like `./../legacy.js` or `./sub/../../x.js` is a boundary
        // violation the bare prefix check waved through (adversarial-review
        // finding 7).
        assert.ok(
          spec.startsWith('./'),
          `${path.basename(file)} imports '${spec}' across the seam`
        );
        const resolved = path.resolve(path.dirname(file), spec);
        assert.ok(
          resolved.startsWith(CAPTURE + path.sep),
          `${path.basename(file)} imports '${spec}', which resolves outside capture/ (${resolved})`
        );
      }
    }
  });

  it('capture/ never uses require() or createRequire (invisible to the import scan)', () => {
    for (const file of tsFiles(CAPTURE)) {
      const text = fs
        .readFileSync(file, 'utf8')
        .replace(/\/\*[\s\S]*?\*\//g, '')
        .replace(/^\s*\/\/.*$/gm, '');
      assert.ok(
        !/\brequire\s*\(/.test(text),
        `${path.basename(file)} calls require() — a seam crossing the import scan cannot see`
      );
      assert.ok(
        !/\bcreateRequire\b/.test(text),
        `${path.basename(file)} uses createRequire — a seam crossing the import scan cannot see`
      );
    }
  });

  it('the rest of the sidecar reaches the bundle only via api.js types and index.js', () => {
    for (const file of tsFiles(SRC)) {
      const base = path.basename(file);
      for (const spec of importsOf(file)) {
        if (!spec.includes('capture/')) continue;
        if (
          base === 'index.ts' ||
          base === 'origin.ts' ||
          base === 'project-loader.ts' ||
          base === 'definition-resolver.ts' ||
          base === 'type-inferrer.ts' ||
          base === 'bundler.ts' ||
          base === 'declaration-attribution.ts' ||
          base === 'position-rows.ts' ||
          base === 'infer-cache.ts' ||
          base === 'retype.ts' ||
          base === 'default-library.ts' ||
          base === 'held-shadow.ts' ||
          base === 'tsrs-shadow.ts' ||
          base === 'tsrs-diagnostics.ts' ||
          base === 'site-find.ts' ||
          base === 'type-structural-expander.ts' ||
          base === 'stated-params.ts'
        ) {
          // Shared Deno resolution, the options every program carries
          // (`sidecarCompilerOptions`, carrick#2019), and the response-table
          // reading the inferrer and the v1 bundle share with the capture's
          // symbol anchor (carrick#1841). The per-position rows write
          // through the guard and name packages as the capture does
          // (carrick#2405), and so do the kept infer answers (carrick#2843).
          // The retype reads a declared no-body return
          // with the same `statesNoBody` (carrick#2743). The default
          // library's file system builds its base project with the same
          // options (carrick#3509). The held-compiler shadow writes through
          // the guard and finds the native compiler the judge runs and the site finder reuses the capture's
          // exact-text finder. The tsrs engine's shadow directory goes through the
          // guard and sweeps the capture's way (dead processes' leftovers). The tsrs
          // diagnostics write the fall-back response log through the guard. The structural print reads a GraphQL
          // response's SDL leaves through the probe's one lookup
          // (carrick#4403). The stated-params labels read a send's status
          // through the one reply-status reader.
          assert.strictEqual(
            spec,
            './capture/index.js',
            `${base} must use only the capture entry point, saw '${spec}'`
          );
        } else if (base === 'library-claims.ts') {
          // Type-only: the lister's bounded print types the compiler's
          // 5-argument node builder with the capture's `InternalTypeChecker`
          // (carrick#3744); a runtime import would drag the bundle in.
          assert.deepStrictEqual(nonTypeCaptureImports(fs.readFileSync(file, 'utf8')), [], `${base} may import only types from the capture entry point`);
        } else if (base === 'types.ts') {
          assert.strictEqual(
            spec,
            './capture/api.js',
            `types.ts must use only the api.js types door, saw '${spec}'`
          );
        } else {
          assert.fail(`${base} reaches into the capture bundle ('${spec}')`);
        }
      }
    }
  });

  it('library-claims.ts may import only types from the capture entry point (carrick#3744)', () => {
    const allowed = "import type { InternalTypeChecker } from './capture/index.js';\n";
    assert.deepStrictEqual(nonTypeCaptureImports(allowed), []);
    const value = "import { captureStub } from './capture/index.js';\n";
    assert.deepStrictEqual(nonTypeCaptureImports(value), [value.trim().replace(/;$/, '')]);
    const mixed = "import { type InternalTypeChecker, captureStub } from './capture/index.js';\n";
    assert.strictEqual(nonTypeCaptureImports(mixed).length, 1);
    assert.strictEqual(nonTypeCaptureImports("import './capture/index.js';\n").length, 1);
    assert.strictEqual(nonTypeCaptureImports("import type { X } from './capture/node-builder.js';\n").length, 1);
  });
});
