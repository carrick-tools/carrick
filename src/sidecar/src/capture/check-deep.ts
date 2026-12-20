/**
 * Check-time fact-ness walk (carrick#707, R1d).
 *
 * The probe gates prove the two sides are not WHOLLY `any`/`unknown`/`never`.
 * They cannot see a member three levels down, and a member-level `any` accepts
 * every counterparty shape — so "no diagnostic" there is not a compatibility
 * result, it is the absence of one. The capture-time walk catches most of it,
 * but only what the capture could resolve: a member that decayed through a
 * pinned external is TypeScript's `error` placeholder at capture time and is
 * deliberately excluded there, because it heals once the check installs the
 * pin (carrick#450). This walk runs after that install, over the assembled
 * probe workspace, so it sees what the capture could not.
 *
 * The fact-ness walk is used for exactly one thing: setting
 * `CheckVerdict.resolved`. No bucket changes because of it; what changes is
 * whether a reader is told the verdict is a fact. The foreign-declaration walk
 * below (`pairForeignFindings`) does set a verdict.
 *
 * One more reading rides the same walk (carrick#1538): the sent side's
 * unwidened alias, where a probe carries it. A member-level `any` there would
 * let that reading assign to anything, so the classifier lets it clear a
 * mismatch only when this walk ran over it and found nothing.
 */

import ts from 'typescript';
import * as fs from 'node:fs';
import * as path from 'node:path';
import type { TypeProvenance } from './api.js';
import { disqualifyingTopTypes, findForeignDeclarationPositions, provenanceOf } from './deep-walk.js';
import { UNWIDENED_LOCAL_NAME, type ProbePlan, type Side } from './check-probe.js';
import type { AssembledWorkspace } from './check-workspace.js';
import { isGlobalScopeFile } from './self-check.js';
import type { Asks, ProbeProgram, ReadDeclaration, ReadSymbol } from './type-reader.js';

/** Deep findings for one pair, per probe side. */
export interface PairDeepFindings {
  sent: TypeProvenance[];
  expected: TypeProvenance[];
  /**
   * Findings on the sent side's unwidened reading (carrick#1538). Absent when
   * the probe carries none, or when its export could not be resolved.
   */
  sentUnwidened?: TypeProvenance[];
}

/**
 * Walk both sides of every probe in the assembled workspace.
 *
 * Returns an empty map when the program could not be built — absence of
 * findings must never be read as "clean", so the caller treats a missing entry
 * as unresolved rather than resolved.
 */
export function probeDeepFindings(
  opened: ProbeProgram | undefined,
  plans: ProbePlan[]
): Map<string, PairDeepFindings> {
  const results = new Map<string, PairDeepFindings>();
  if (!opened) return results;
  const findings = opened.walkEach(plans, function* (plan) {
    const sent = yield* walkImportedAlias(opened, plan, 'Sent');
    const expected = yield* walkImportedAlias(opened, plan, 'Expected');
    if (sent === undefined || expected === undefined) return undefined;
    const sentUnwidened =
      plan.unwidenedFromLine === undefined
        ? undefined
        : yield* walkImportedAlias(opened, plan, UNWIDENED_LOCAL_NAME);
    return { sent, expected, ...(sentUnwidened === undefined ? {} : { sentUnwidened }) };
  });
  plans.forEach((plan, i) => {
    const found = findings[i];
    if (found) results.set(plan.pairId, found);
  });
  return results;
}

/**
 * Findings for one of the probe's two imported surface aliases, or `undefined`
 * when the alias cannot be resolved at all (the import-error path, which the
 * classifier already reports; there is nothing to add here).
 */
function* walkImportedAlias(
  opened: ProbeProgram,
  plan: ProbePlan,
  localName: ProbeLocalName
): Asks<TypeProvenance[] | undefined> {
  const imported = yield* opened.importedAlias(plan.fileName, localName);
  if (!imported) return undefined;
  const found = yield* disqualifyingTopTypes(imported.type, opened.types, imported.at);
  return found.map((finding) => provenanceOf(finding));
}

type ProbeLocalName = 'Sent' | 'Expected' | typeof UNWIDENED_LOCAL_NAME;

/**
 * What one side of a pair reads of another service's declarations
 * (carrick#1047 J1-1): the first position and the service that declares it,
 * where the walk ran out of budget before it could rule one out, or
 * `unwalked` when no program could be built to walk it in.
 */
export type SideForeign = { service: string; path: string } | { exhaustedAt: string } | 'unwalked';

/** Per side of a pair; a side absent here reads only its own service. */
export type PairForeignFindings = Partial<Record<Side, SideForeign>>;

/**
 * Which probed sides read a declaration that only another service declares
 * (carrick#1047 J1-1).
 *
 * Each service compiles alone. The judge loads every probed stub into one
 * program, so a global-scope file of one stub (a script, a `declare global`, a
 * module augmentation) can merge into a name another stub's type reads, and
 * that type is then one neither service compiles. A side can only read
 * another stub's declaration through such a file: a stub that names a sibling
 * by its package name does not resolve in this workspace (carrick#2970). So a
 * side is walked only when the program holds a global-scope file of another
 * stub, and otherwise costs nothing.
 *
 * A declaration in another stub's tree is not foreign when its text equals a
 * declaration of the same symbol in the side's own tree: a typing file two
 * services both carry says the same thing in each.
 *
 * Nor is one that merges into a built-in global, one TypeScript's default
 * library declares (`interface Array<T>`, `Date`, `Promise`), unless it lies
 * in the tree of the pair's other side. Both sides read the same built-in in
 * the judge's program, so a third service's augmentation of it cannot move
 * the verdict; the other side's can, as that side's own compile has it and
 * this side's does not.
 *
 * Fails closed. A walk out of budget is `exhaustedAt`; a run with no program
 * whose workspace holds another stub's global-scope file is `unwalked`.
 */
export function pairForeignFindings(
  opened: ProbeProgram | undefined,
  plans: ProbePlan[],
  ws: AssembledWorkspace
): Map<string, PairForeignFindings> {
  const results = new Map<string, PairForeignFindings>();
  const dirOfService = new Map(ws.stubs.map((s) => [s.serviceName, s.packageDir]));
  const roots = [...new Set([ws.workspaceDir, fs.realpathSync(ws.workspaceDir)])].map((r) =>
    path.join(r, 'packages').split(path.sep).join('/') + '/'
  );
  const stubDirs = new Set(ws.stubs.map((s) => s.packageDir));
  const dirOfFile = new Map<string, string | undefined>();
  /** The stub package dir a file lies in, outside its installed packages. */
  const stubDirOf = (fileName: string): string | undefined => {
    if (!dirOfFile.has(fileName)) dirOfFile.set(fileName, readStubDir(fileName));
    return dirOfFile.get(fileName);
  };
  const readStubDir = (fileName: string): string | undefined => {
    const normal = fileName.split(path.sep).join('/');
    for (const root of roots) {
      if (!normal.startsWith(root)) continue;
      const rest = normal.slice(root.length);
      const dir = rest.slice(0, rest.indexOf('/'));
      if (rest.includes('/node_modules/') || !stubDirs.has(dir)) return undefined;
      return dir;
    }
    return undefined;
  };

  const globalDirs = opened
    ? new Set(
        opened
          .sourceFiles((fileName) => stubDirOf(fileName) !== undefined)
          .filter(isGlobalScopeFile)
          .map((sf) => stubDirOf(sf.fileName)!)
      )
    : globalScopeDirsOnDisk(ws);
  const reachable = (dir: string | undefined): boolean =>
    [...globalDirs].some((g) => g !== dir);
  if (![...dirOfService.values()].some(reachable)) return results;

  const sideOf = (plan: ProbePlan, side: Side) => plan.spec[side].service_name;
  if (!opened) {
    for (const plan of plans) {
      const found: PairForeignFindings = {};
      for (const side of ['producer', 'consumer'] as const) {
        if (reachable(dirOfService.get(sideOf(plan, side)))) found[side] = 'unwalked';
      }
      if (Object.keys(found).length > 0) results.set(plan.pairId, found);
    }
    return results;
  }

  function* normalText(d: ReadDeclaration): Asks<string> {
    return (yield* d.text()).replace(/\s+/g, ' ');
  }
  const perPlan = opened.walkEach(plans, function* (plan) {
    const found: PairForeignFindings = {};
    for (const side of ['producer', 'consumer'] as const) {
      const own = dirOfService.get(sideOf(plan, side));
      if (!reachable(own)) continue;
      const other = dirOfService.get(sideOf(plan, side === 'producer' ? 'consumer' : 'producer'));
      const foreignOf = function* (symbol: ReadSymbol): Asks<string | undefined> {
        const declarations = yield* opened.types.declarations(symbol);
        // Nearly every symbol is only its own service's, and has no text to compare.
        if (declarations.every((d) => [undefined, own].includes(stubDirOf(d.fileName)))) return undefined;
        const ownTexts = new Set<string>();
        for (const d of declarations) {
          if (stubDirOf(d.fileName) === own) ownTexts.add(yield* normalText(d));
        }
        for (const d of declarations) {
          const dir = stubDirOf(d.fileName);
          if (dir === undefined || dir === own || ownTexts.has(yield* normalText(d))) continue;
          if (dir !== other && (yield* d.mergesIntoDefaultLibrary())) continue;
          return ws.serviceOfPackageDir(dir) ?? dir;
        }
        return undefined;
      };
      // The sent side is read twice where the probe carries its unwidened
      // reading (carrick#1538), and either reading may clear the pair.
      const names: ProbeLocalName[] =
        side === plan.direction.sent
          ? plan.unwidenedFromLine === undefined
            ? ['Sent']
            : ['Sent', UNWIDENED_LOCAL_NAME]
          : ['Expected'];
      for (const name of names) {
        const imported = yield* opened.importedAlias(plan.fileName, name);
        if (!imported) continue;
        const walk = yield* findForeignDeclarationPositions(
          imported.type,
          opened.types,
          imported.at,
          foreignOf
        );
        if (walk.hit) {
          found[side] = walk.hit;
          break;
        }
        if (walk.exhaustedAt !== undefined) found[side] = { exhaustedAt: walk.exhaustedAt };
      }
    }
    return found;
  });
  plans.forEach((plan, i) => {
    if (Object.keys(perPlan[i]).length > 0) results.set(plan.pairId, perPlan[i]);
  });
  return results;
}

/** The stub dirs whose emitted tree holds a global-scope file, read from
 * disk: the answer when no program could be built. */
function globalScopeDirsOnDisk(ws: AssembledWorkspace): Set<string> {
  const dirs = new Set<string>();
  for (const stub of ws.stubs) {
    const typesDir = path.join(ws.workspaceDir, 'packages', stub.packageDir, 'types');
    const files = fs.existsSync(typesDir)
      ? (fs.readdirSync(typesDir, { recursive: true }) as string[]).filter((f) => /\.[cm]?ts$/.test(f))
      : [];
    for (const rel of files) {
      const abs = path.join(typesDir, rel);
      const source = ts.createSourceFile(abs, fs.readFileSync(abs, 'utf8'), ts.ScriptTarget.Latest);
      if (isGlobalScopeFile(source)) {
        dirs.add(stub.packageDir);
        break;
      }
    }
  }
  return dirs;
}
