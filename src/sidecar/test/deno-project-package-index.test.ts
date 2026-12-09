/**
 * The Deno resolver answers "which npm package owns this file" and "which
 * package does this bare name mean" for every host call of every program build.
 * It reads its package table through indexes built once, so no call scans the
 * table. Answers must stay byte-equal to the linear scans they replaced: the
 * golden below was written by the scanning code, with each package's cache
 * directory replaced by `<name>@<version>`.
 *
 * Fetches small npm packages into Deno's cache, as deno-project.test.ts does.
 */
import { describe, it } from 'node:test';
import assert from 'node:assert/strict';
import * as fs from 'node:fs';
import * as os from 'node:os';
import * as path from 'node:path';
import { spawnSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';
import ts from 'typescript';
import { DenoProject, findDenoConfig } from '../src/capture/index.js';

const hasDeno = spawnSync('deno', ['--version']).status === 0;
const golden = path.join(path.dirname(fileURLToPath(import.meta.url)), '..', '..', 'test', 'fixtures', 'deno-package-index.golden.json');

type Pkg = { name: string; version: string; localPath?: string };

function answers(root: string): { json: string; project: DenoProject } {
  const project = new DenoProject(findDenoConfig(root)!, root);
  const packages = Object.values((project as unknown as { npmPackages: Record<string, Pkg> }).npmPackages);
  const label = (text: string | undefined): string | undefined => {
    let out = text;
    for (const p of packages) if (p.localPath && out) out = out.split(p.localPath).join(`<${p.name}@${p.version}>`);
    return out && out.split(root).join('<root>');
  };
  const options: ts.CompilerOptions = { moduleResolution: ts.ModuleResolutionKind.Bundler, module: ts.ModuleKind.ESNext, target: ts.ScriptTarget.ES2022 };
  const rows: Record<string, unknown> = {};
  const owners = (file: string) => ({
    packageOf: project.packageOf(file),
    directory: label(project.packageDirectoryOf(file)?.directory),
    name: project.packageDirectoryOf(file)?.name,
  });
  const files = [
    path.join(root, 'main.tsx'),
    ...packages.flatMap(p => p.localPath ? [p.localPath, path.join(p.localPath, 'package.json'), path.join(p.localPath, 'nested', 'x.d.ts'), `${p.localPath}-sibling${path.sep}x.d.ts`] : []),
  ];
  for (const file of files) rows[`owner ${label(file)}`] = owners(file);
  const froms = [path.join(root, 'main.tsx'), ...packages.flatMap(p => p.localPath ? [path.join(p.localPath, 'index.d.ts')] : [])];
  const specs = ['react', 'react/jsx-runtime', '@types/react', '@types/react/jsx-runtime', '@scope-less/none', 'csstype', 'zod', 'zod/v4', 'hono'];
  for (const from of froms) {
    for (const spec of specs) {
      const resolved = project.resolve(spec, from, options);
      rows[`resolve ${spec} from ${label(from)}`] = resolved && { file: label(resolved.resolvedFileName), external: resolved.isExternalLibraryImport };
    }
  }
  return { json: JSON.stringify(rows, null, 2) + '\n', project };
}

function fixture(): string {
  const root = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), 'carrick-deno-pkg-index-')));
  fs.writeFileSync(path.join(root, 'deno.json'), JSON.stringify({ imports: {
    react: 'npm:react@19.2.3', '@types/react': 'npm:@types/react@19.2.7', otherTypes: 'npm:@types/react@19.0.10',
    zod: 'npm:zod@4.0.17', hono: 'npm:hono@4.12.12',
  }, compilerOptions: { jsx: 'react-jsx', jsxImportSource: 'react', jsxImportSourceTypes: '@types/react' } }));
  fs.writeFileSync(path.join(root, 'main.tsx'), 'import { useState } from "react"; import { z } from "zod"; import { Hono } from "hono"; export const x = [useState, z, Hono];\n');
  const installed = spawnSync('deno', ['install', '--node-modules-dir=none'], { cwd: root, encoding: 'utf8' });
  assert.equal(installed.status, 0, installed.stderr);
  return root;
}

describe('Deno resolver package indexes (carrick H3)', { skip: !hasDeno }, () => {
  it('answers owners and resolutions byte-equal to the scanning code, with two versions of one package and a scoped one', () => {
    const root = fixture();
    try {
      const { json } = answers(root);
      if (process.env.CARRICK_WRITE_GOLDEN === '1') fs.writeFileSync(golden, json);
      assert.equal(json, fs.readFileSync(golden, 'utf8'));
      assert.match(json, /@types\/react@19\.0\.10/);
    } finally { fs.rmSync(root, { recursive: true, force: true }); }
  });

  it('never reads the whole package table once the project is built', () => {
    const root = fixture();
    try {
      const project = new DenoProject(findDenoConfig(root)!, root);
      const holder = project as unknown as { npmPackages: Record<string, Pkg> };
      let scans = 0;
      holder.npmPackages = new Proxy(holder.npmPackages, { ownKeys(target) { scans++; return Reflect.ownKeys(target); } });
      const options: ts.CompilerOptions = { moduleResolution: ts.ModuleResolutionKind.Bundler, module: ts.ModuleKind.ESNext };
      const from = path.join(root, 'main.tsx');
      for (const spec of ['react', 'react/jsx-runtime', '@types/react', 'zod', 'hono']) project.resolve(spec, from, options);
      project.packageOf(from);
      project.packageDirectoryOf(from);
      assert.equal(scans, 0);
    } finally { fs.rmSync(root, { recursive: true, force: true }); }
  });
});
