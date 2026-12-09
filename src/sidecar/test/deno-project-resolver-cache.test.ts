/**
 * A Deno project rebuilds its compiler program after each edit, and the
 * resolution host asks `DenoProject.resolve` for every import of every file on
 * each rebuild. The Deno resolver keeps its positive answers for the life of
 * the project (resolver-cache), so a rebuild after an edit that leaves the
 * imports alone resolves nothing again, and answers stay what a fresh
 * resolution gives. Fetches a small npm package into Deno's cache.
 */
import { describe, it } from 'node:test';
import assert from 'node:assert/strict';
import * as fs from 'node:fs';
import * as os from 'node:os';
import * as path from 'node:path';
import { spawnSync } from 'node:child_process';
import ts from 'typescript';
import type { Identifier } from 'ts-morph';
import { ProjectLoader } from '../src/project-loader.js';
import { replaceFileText } from '../src/program-files.js';
import type { DenoProject } from '../src/capture/index.js';

const hasDeno = spawnSync('deno', ['--version']).status === 0;

function fixture(): string {
  const root = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), 'carrick-deno-resolver-cache-')));
  fs.writeFileSync(path.join(root, 'deno.json'), JSON.stringify({ imports: { zod: 'npm:zod@4.0.17' } }));
  fs.writeFileSync(path.join(root, 'util.ts'), 'export const util = 1;\n');
  fs.writeFileSync(path.join(root, 'main.ts'), 'import { z } from "zod";\nimport { util } from "./util.ts";\nexport const schema = z.object({ id: z.number() });\nexport const n = util;\n');
  fs.writeFileSync(path.join(root, 'other.ts'), 'import { z } from "zod";\nexport const other = z.string();\n');
  const installed = spawnSync('deno', ['install', '--node-modules-dir=none'], { cwd: root, encoding: 'utf8' });
  assert.equal(installed.status, 0, installed.stderr);
  return root;
}

type Spied = { resolveNpm: (...args: unknown[]) => unknown; targetPath: (...args: unknown[]) => unknown };

describe('Deno resolver keeps its answers across program rebuilds (resolver-cache)', { skip: !hasDeno }, () => {
  it('resolves nothing again for a language-service read after an edit that leaves the imports alone', () => {
    const root = fixture();
    try {
      const loader = new ProjectLoader({ repoRoot: root });
      assert.equal(loader.load().success, true);
      const project = loader.getProject();
      const deno = (loader as unknown as { denoProject: DenoProject }).denoProject as unknown as Spied;
      let calls = 0;
      for (const name of ['resolveNpm', 'targetPath'] as const) {
        const original = deno[name].bind(deno);
        deno[name] = (...args: unknown[]) => {
          // A miss returns before any resolution work (a relative name, an
          // unknown package) and is never kept; a hit is what costs.
          const answer = original(...args);
          if (answer !== undefined) calls++;
          return answer;
        };
      }
      const main = project.getSourceFileOrThrow(path.join(root, 'main.ts'));
      const defs = () => main.getImportDeclarations().flatMap(d => d.getNamedImports()).flatMap(i => (i.getNameNode() as Identifier).getDefinitionNodes().map(n => n.getSourceFile().getFilePath()));
      const first = defs();
      assert.ok(first.length >= 2, first.join('\n'));
      assert.ok(calls > 0, 'the first read must resolve');
      calls = 0;
      replaceFileText(project.getSourceFileOrThrow(path.join(root, 'other.ts')), 'import { z } from "zod";\nexport const other = z.number();\n');
      const second = defs();
      void project.getProgram().compilerObject;
      assert.deepEqual(second, first);
      assert.equal(calls, 0);
    } finally { fs.rmSync(root, { recursive: true, force: true }); }
  });

  it('answers a second time exactly as the first, and a bound that refuses a file still refuses it', () => {
    const root = fixture();
    try {
      const loader = new ProjectLoader({ repoRoot: root });
      assert.equal(loader.load().success, true);
      loader.getProject();
      const deno = (loader as unknown as { denoProject: DenoProject }).denoProject;
      const options: ts.CompilerOptions = { moduleResolution: ts.ModuleResolutionKind.Bundler, module: ts.ModuleKind.ESNext };
      const from = path.join(root, 'main.ts');
      const ask = () => ['zod', 'zod/v4', './util.ts', 'missing-pkg'].map(spec => deno.resolve(spec, from, options)?.resolvedFileName);
      const first = ask();
      assert.deepEqual(ask(), first);
      assert.ok(first[0] && first[2]);
      const bound = { allows: (file: string) => file !== first[0] } as unknown as Parameters<DenoProject['bindReadBound']>[0];
      deno.bindReadBound(bound);
      assert.deepEqual(ask(), [undefined, first[1] === first[0] ? undefined : first[1], first[2], first[3]]);
      deno.bindReadBound(undefined);
      assert.deepEqual(ask(), first);
    } finally { fs.rmSync(root, { recursive: true, force: true }); }
  });
});
