/**
 * carrick#5610: a file outside the service, which no project the service's
 * solution config reaches lists, was typed under the solution config itself.
 *
 * A solution config (`"files": []` plus `references`) states no compiler
 * options, so a program built from it is not strict. A schema's inferred
 * object type is sensitive to that: without `strictNullChecks`, `undefined`
 * is assignable to every member, so the library marks every member optional.
 * A service that names a schema type declared in a sibling package (`export
 * type Reply = infer<typeof Reply>`) had that type printed with every member
 * optional, though the program that reads the call site, the referenced
 * project's, prints the same schema with its members required.
 *
 * Such a file is typed only because the service's own sources import it, so
 * it is typed under the project whose sources reach it by import, as the
 * repo's own build types it: the first project in search order whose import
 * closure holds it, not crossing into a file a referenced project lists. A
 * file nothing reaches stays under the named config. A file inside the
 * service keeps the per-file rule (`GoverningConfigs`), which this does not
 * change.
 */

import { describe, it, after } from 'node:test';
import * as assert from 'node:assert';
import * as fs from 'node:fs';
import * as os from 'node:os';
import * as path from 'node:path';
import { fileURLToPath } from 'node:url';
import { captureStub } from '../src/capture/index.js';
import { SidecarClient } from './helpers.js';

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const SIDECAR = path.resolve(__dirname, '..', '..');

const SCHEMAS_TS = `import { z } from 'zod';

export const BadgeReply = z.object({
  label: z.string(),
  owner: z.object({ handle: z.string() }),
  note: z.string().optional(),
});

export type BadgeReply = z.infer<typeof BadgeReply>;
`;

/** The package's entry: a barrel, as a workspace package exports its schemas. */
const INDEX_TS = `export * from './schemas';
`;

/** A sibling file the service imports by relative path. */
const DIRECT_TS = `import { z } from 'zod';

export const DirectReply = z.object({ id: z.string() });

export type DirectReply = z.infer<typeof DirectReply>;
`;

/** A sibling file the service never imports. */
const UNUSED_TS = `import { z } from 'zod';

export const StrayReply = z.object({ code: z.string() });

export type StrayReply = z.infer<typeof StrayReply>;
`;

/** An installed package's own TypeScript source. */
const KIT_TS = `import { z } from 'zod';

export const KitReply = z.object({ id: z.string() });

export type KitReply = z.infer<typeof KitReply>;
`;

const CLIENT_TS = `import { BadgeReply } from '@acme/lib';
import { DirectReply } from '../../lib/src/direct';
import { KitReply } from '@vendor/kit';

declare function wrap<T>(schema: { parse(input: unknown): T }, url: string): Promise<T>;

export function badge() {
  return wrap(BadgeReply, '/badge');
}

export function direct() {
  return wrap(DirectReply, '/direct');
}

export function kit() {
  return wrap(KitReply, '/kit');
}
`;

/** The test project imports the service's source, never the sibling package. */
const CLIENT_TEST_TS = `import { badge } from '../src/client';

export const probe = badge;
`;

const STRICT = '{ label: string; owner: { handle: string; }; note?: string | undefined; }';
const LOOSE = '{ label?: string; owner?: { handle?: string; }; note?: string; }';

const roots: string[] = [];

after(() => {
  for (const root of roots) fs.rmSync(root, { recursive: true, force: true });
});

/**
 * A workspace with a sibling package `lib` and the service `svc`, whose
 * configs are `configs` (name -> JSON). Returns the service directory.
 */
function workspace(configs: Record<string, unknown>): string {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), 'carrick-5610-'));
  roots.push(root);
  const files: Record<string, string> = {
    'base.json': JSON.stringify({
      compilerOptions: {
        strict: true,
        target: 'ES2022',
        module: 'ESNext',
        moduleResolution: 'Bundler',
        customConditions: ['@acme/source'],
        skipLibCheck: true,
      },
    }),
    // A workspace package whose source is reached only through a custom
    // export condition, linked into `node_modules` as a workspace install does.
    'lib/package.json': JSON.stringify({
      name: '@acme/lib',
      version: '1.0.0',
      exports: { '.': { '@acme/source': './src/index.ts', types: './dist/index.d.ts' } },
    }),
    'lib/src/index.ts': INDEX_TS,
    'lib/src/schemas.ts': SCHEMAS_TS,
    'lib/src/direct.ts': DIRECT_TS,
    'lib/src/unused.ts': UNUSED_TS,
    'node_modules/@vendor/kit/package.json': JSON.stringify({ name: '@vendor/kit', version: '1.0.0', types: './index.ts' }),
    'node_modules/@vendor/kit/index.ts': KIT_TS,
    'svc/src/client.ts': CLIENT_TS,
    'svc/test/client.test.ts': CLIENT_TEST_TS,
  };
  for (const [name, config] of Object.entries(configs)) files[`svc/${name}`] = JSON.stringify(config);
  for (const [rel, text] of Object.entries(files)) {
    const abs = path.join(root, rel);
    fs.mkdirSync(path.dirname(abs), { recursive: true });
    fs.writeFileSync(abs, text);
  }
  // A checkout: the sibling package is the user's own source, not an install.
  fs.mkdirSync(path.join(root, '.git'), { recursive: true });
  fs.mkdirSync(path.join(root, 'node_modules'), { recursive: true });
  fs.symlinkSync(path.join(SIDECAR, 'node_modules', 'zod'), path.join(root, 'node_modules', 'zod'), 'dir');
  fs.mkdirSync(path.join(root, 'node_modules', '@acme'), { recursive: true });
  fs.symlinkSync(path.join('..', '..', 'lib'), path.join(root, 'node_modules', '@acme', 'lib'), 'dir');
  return path.join(root, 'svc');
}

const SRC_CONFIG = { extends: '../base.json', include: ['src/**/*.ts'] };
/** Listed first on purpose: not strict, and it reaches the sibling package only through the source project. */
const TEST_CONFIG = {
  compilerOptions: { strict: false, skipLibCheck: true },
  include: ['test/**/*.ts'],
  references: [{ path: './tsconfig.src.json' }],
};

function solution(): string {
  return workspace({
    'tsconfig.json': { files: [], references: [{ path: './tsconfig.test.json' }, { path: './tsconfig.src.json' }] },
    'tsconfig.test.json': TEST_CONFIG,
    'tsconfig.src.json': SRC_CONFIG,
  });
}

const collapse = (text: string): string => text.replace(/\s+/g, ' ').trim();

interface BundleShape {
  dts_content?: string;
  symbol_failures?: unknown[];
}

/** The bundled text of each `[symbol, file]` keyed `symbol@file`, as the scan bundles a named schema type. */
async function bundled(service: string, symbols: Array<[string, string]>): Promise<Map<string, string>> {
  const client = new SidecarClient();
  await client.start();
  try {
    await client.send({
      action: 'init',
      request_id: 'init',
      repo_root: service,
      tsconfig_path: 'tsconfig.json',
      scan_root: path.dirname(service),
    });
    const out = new Map<string, string>();
    for (const [symbol_name, source_file] of symbols) {
      const alias = `${symbol_name}_Reply`;
      const res = await client.send<BundleShape>(
        { action: 'bundle', request_id: alias, symbols: [{ symbol_name, source_file, alias }] },
        60000
      );
      assert.strictEqual(res.symbol_failures, undefined, JSON.stringify(res.symbol_failures));
      const match = collapse(res.dts_content ?? '').match(new RegExp(`export type ${alias} = (.*?);(?: export|$)`));
      out.set(`${symbol_name}@${source_file}`, match ? match[1] : `(none) ${res.dts_content}`);
    }
    return out;
  } finally {
    await client.stop();
  }
}

describe('carrick#5610: a sibling-package file is typed under the project that imports it', () => {
  it('prints a schema type from a linked workspace package, read from its barrel, with the members its schema requires', async () => {
    const texts = await bundled(solution(), [
      ['BadgeReply', '../lib/src/index.ts'],
      ['BadgeReply', '../lib/src/schemas.ts'],
    ]);
    assert.strictEqual(texts.get('BadgeReply@../lib/src/index.ts'), STRICT);
    assert.strictEqual(texts.get('BadgeReply@../lib/src/schemas.ts'), STRICT);
  });

  it('reads a sibling file imported by relative path the same way', async () => {
    const texts = await bundled(solution(), [['DirectReply', '../lib/src/direct.ts']]);
    assert.strictEqual(texts.get('DirectReply@../lib/src/direct.ts'), '{ id: string; }');
  });

  it('keeps a sibling file nothing imports, and an installed package, under the named config', async () => {
    const texts = await bundled(solution(), [
      ['StrayReply', '../lib/src/unused.ts'],
      ['KitReply', '../node_modules/@vendor/kit/index.ts'],
    ]);
    assert.strictEqual(texts.get('StrayReply@../lib/src/unused.ts'), '{ code?: string; }');
    assert.strictEqual(texts.get('KitReply@../node_modules/@vendor/kit/index.ts'), '{ id?: string; }');
  });

  it('keeps a named config that states its own options', async () => {
    const service = workspace({
      'tsconfig.json': {
        compilerOptions: { strict: false, skipLibCheck: true, moduleResolution: 'Bundler', module: 'ESNext' },
        include: ['src/**/*.ts'],
        references: [{ path: './tsconfig.test.json' }],
      },
      'tsconfig.test.json': TEST_CONFIG,
    });
    const texts = await bundled(service, [['BadgeReply', '../lib/src/schemas.ts']]);
    assert.strictEqual(texts.get('BadgeReply@../lib/src/schemas.ts'), LOOSE);
  });

  it('types the capture anchor under the same project, so it is not demoted', () => {
    const service = solution();
    const outDir = fs.mkdtempSync(path.join(os.tmpdir(), 'carrick-5610-stub-'));
    roots.push(outDir);
    const result = captureStub({
      repoRoot: service,
      serviceName: 'svc',
      anchors: [
        { kind: 'symbol', alias: 'Badge_Reply', symbol_name: 'BadgeReply', source_file: '../lib/src/index.ts', anchor_origin: 'llm-symbol' },
        {
          kind: 'infer',
          alias: 'Badge_Call',
          source_file: 'src/client.ts',
          anchor_origin: 'deterministic-infer',
          line_number: 8,
          expression_text: "wrap(BadgeReply, '/badge')",
        },
      ],
      outDir,
      tsconfigPath: 'tsconfig.json',
      scanRoot: path.dirname(service),
    });
    assert.ok(result.success, `capture failed: ${result.errors.join('; ')}`);
    const surface = collapse(fs.readFileSync(path.join(outDir, 'types', 'surface.d.ts'), 'utf8'));
    // Both anchors are typed under the source project, so it emits the surface
    // and neither is demoted.
    for (const alias of ['Badge_Reply', 'Badge_Call']) {
      const record = result.aliases.find((entry) => entry.alias === alias);
      assert.ok(record, `${alias} must be recorded`);
      assert.strictEqual(record.capture_failure_reason, undefined, `${alias}: ${record.capture_failure_reason}`);
    }
    const snapshot = JSON.parse(fs.readFileSync(path.join(outDir, 'tsconfig.snapshot.json'), 'utf8')) as {
      strictNullChecks?: boolean;
    };
    assert.strictEqual(snapshot.strictNullChecks, true, surface);
  });
});
