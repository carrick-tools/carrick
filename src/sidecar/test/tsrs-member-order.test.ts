/**
 * Under the tsrs engine, the members of a class or interface come in the order TypeScript 6 lists them (#5436).
 *
 * TypeScript 6 with `stableTypeOrdering` (which every project here is built with) lists a type's own members first and
 * every inherited one after them, sorted by where the member is declared (the file's place in the program, then the
 * position), whatever the chain of base types is. tsrs lists the own members, then each base's members in that
 * base's own order. The two agree for a type with no base and for one whose bases are declared in chain order, so the
 * fixture declares the bases in the other order, and has one type built on the DOM `Request` (which extends `Body`,
 * with `Body` declared before it), whose members print in a different order on golden-a's api.
 *
 * Each type is read three ways on both engines: `getProperties`, `getApparentProperties` (the second sorts every
 * member by its place, own ones too) and the print of each member's type. The print is there because the DOM text
 * tsrs bundles is a newer one than TypeScript 6's: a member whose type differs between the two reads differently.
 *
 * Needs the built addon (`CARRICK_TSRS_ADDON`) and Deno, so it runs in CI's tsrs bridge job and is skipped elsewhere.
 */

import { describe, it, before, after } from 'node:test';
import * as assert from 'node:assert';
import * as fs from 'node:fs';
import * as os from 'node:os';
import * as path from 'node:path';
import { spawnSync } from 'node:child_process';
import { Node, type SourceFile } from 'ts-morph';
import { ProjectLoader } from '../src/project-loader.js';
import { TSRS_ADDON_ENV } from '../src/tsrs-addon.js';
import { tsrsEngine } from '../src/tsrs-shadow.js';
import { answerOnTsrs } from '../src/tsrs/facade.js';

const hasDeno = spawnSync('deno', ['--version']).status === 0;
const addon = process.env[TSRS_ADDON_ENV];

// `Base` is declared before `Mid`, and `Mid` before `Top`: the chain is read from the top, and the members of `Mid`
// come before those of `Base` when each base's members are kept together. `Early` is declared before `Late`, and
// `Pair` names them the other way round.
const SHAPES = `export interface Base {
  b1: string;
  b2: number;
}
export interface Mid extends Base {
  m1: boolean;
}
export interface Top extends Mid {
  t1: string;
}
export interface Early {
  e1: string;
}
export interface Late {
  l1: string;
}
export interface Pair extends Late, Early {
  p1: string;
}
export class Root {
  r1 = 1;
}
export class Leaf extends Root {
  f1 = 'f';
}
export interface Gate extends Request {
  tenant: string;
}
`;

const NAMES = ['Base', 'Mid', 'Top', 'Early', 'Late', 'Pair', 'Root', 'Leaf', 'Gate'];

interface Reading {
  properties: string[];
  apparent: string[];
  printed: string[];
}

/** Each declaration of `file` with its members in the order the engine lists them, and each member's type print. */
function readings(file: SourceFile): Map<string, Reading> {
  const out = new Map<string, Reading>();
  for (const name of NAMES) {
    const declaration = file.getInterface(name) ?? file.getClassOrThrow(name);
    const type = declaration.getType();
    const properties = type.getProperties();
    out.set(name, {
      properties: properties.map((p) => p.getName()),
      apparent: type.getApparentProperties().map((p) => p.getName()),
      printed: properties.map((p) => `${p.getName()}: ${p.getTypeAtLocation(declaration as Node).getText(declaration)}`),
    });
  }
  return out;
}

describe('the members of a class or interface on the tsrs engine', { skip: !addon }, () => {
  let root: string;
  let tmp: string;
  const previousTmp = process.env.TMPDIR;

  before(() => {
    assert.ok(hasDeno, 'CARRICK_TSRS_ADDON is set but deno is not installed');
    root = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), 'carrick-tsrs-order-')));
    tmp = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), 'carrick-tsrs-order-tmp-')));
    process.env.TMPDIR = tmp;
    fs.writeFileSync(path.join(root, 'deno.json'), JSON.stringify({ compilerOptions: { strict: true } }));
    fs.writeFileSync(path.join(root, 'shapes.ts'), SHAPES);
  });

  after(() => {
    process.env.TMPDIR = previousTmp;
    fs.rmSync(root, { recursive: true, force: true });
    fs.rmSync(tmp, { recursive: true, force: true });
  });

  it('lists them as TypeScript 6 does', () => {
    const loader = new ProjectLoader({ repoRoot: root });
    assert.equal(loader.load().success, true);
    const project = loader.getProject();
    const engine = tsrsEngine(loader, () => {});
    assert.ok(!('signal' in engine), `engine: ${'signal' in engine ? engine.signal : ''}`);
    const shapes = () => project.getSourceFileOrThrow(path.join(root, 'shapes.ts'));

    const ts6 = readings(shapes());
    const tsrs = answerOnTsrs(engine.facade, () => readings(shapes()));
    assert.ok(!('signal' in tsrs), `tsrs fell back: ${'signal' in tsrs ? tsrs.signal : ''}`);

    // The orders the fixture is for, pinned so an equality of two wrong lists cannot pass: own members first, then the
    // inherited ones by where they are declared.
    assert.deepStrictEqual(ts6.get('Top')?.properties, ['t1', 'b1', 'b2', 'm1']);
    assert.deepStrictEqual(ts6.get('Pair')?.properties, ['p1', 'e1', 'l1']);
    assert.deepStrictEqual(ts6.get('Leaf')?.properties, ['f1', 'r1']);
    assert.deepStrictEqual(ts6.get('Gate')?.properties.slice(0, 2), ['tenant', 'body']);
    // The apparent ones are every member by its place.
    assert.deepStrictEqual(ts6.get('Top')?.apparent, ['b1', 'b2', 'm1', 't1']);

    for (const name of NAMES) assert.deepStrictEqual(tsrs.results.get(name), ts6.get(name), name);
  });
});
