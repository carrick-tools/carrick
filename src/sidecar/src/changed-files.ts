/**
 * A PR's changed files set on programs a process already built for main's
 * tree, so the process answers the PR as a process started on the PR's tree
 * would.
 *
 * The caller puts the PR's files on disk in the tree the process was started
 * on, then names them with how the diff changed each. The process reads each
 * modified file from disk and sets its text in every program it has built
 * that holds it (`replaceFileText`), so the next request reads a program
 * built from the PR's text. A program not built yet, and every file no
 * built program holds, are read from disk when they are built, as a cold
 * process reads them. The capture builds its own program from disk on each
 * request and reads the PR's text the same way.
 *
 * A text edit cannot express everything a diff can. Each of these is
 * refused, and the caller answers the PR with a cold process:
 * - an added, deleted or renamed file: the set of files a program or a
 *   module resolution can find changes, and the process cannot tell an added
 *   file from one no program had loaded;
 * - any file that is not TypeScript or JavaScript source, other than prose
 *   (`.md`, `.txt` and the like): manifests, lockfiles, tsconfigs,
 *   `deno.json`, schemas and JSON modules are read outside the programs'
 *   source text, at init, by module resolution or by the capture;
 * - any source file of a service resolved through a module graph read
 *   outside the compiler (Deno): a text edit can change that graph;
 * - a modified file that is not on disk.
 *
 * Nothing is set until every file has passed and been read, so a refusal or
 * an unreadable file leaves every program as it was.
 */

import * as fs from 'node:fs';
import * as path from 'node:path';
import type { Project } from 'ts-morph';
import { SOURCE_EXTENSION as SOURCE_FILE } from './affected-set.js';
import { replaceFileText } from './program-files.js';
import type { ChangedFile, ChangedFileRefusal } from './types.js';

/** Files no compiler, resolver or capture reads. */
const PROSE_FILE = /\.(?:md|mdx|markdown|txt|rst|adoc)$/i;

/**
 * Why each of `files` cannot be set as text, empty when all of them can.
 * Paths are absolute or relative to `repoRoot`; a refusal names the path as
 * the caller gave it.
 */
export function changedFileRefusals(
  files: readonly ChangedFile[],
  repoRoot: string,
  throughModuleGraph: boolean
): ChangedFileRefusal[] {
  const refusals: ChangedFileRefusal[] = [];
  for (const { path: given, change } of files) {
    const refuse = (reason: string): void => {
      refusals.push({ path: given, reason });
    };
    if (change !== 'modified') {
      refuse(`${change} file`);
      continue;
    }
    if (PROSE_FILE.test(given)) continue;
    if (!SOURCE_FILE.test(given)) {
      refuse('not TypeScript or JavaScript source');
      continue;
    }
    if (throughModuleGraph) {
      refuse('the service resolves through a module graph read outside the compiler');
      continue;
    }
    const absolute = path.resolve(repoRoot, given);
    if (!fs.statSync(absolute, { throwIfNoEntry: false })?.isFile()) refuse('not on disk');
  }
  return refusals;
}

/** What setting the changed files' text did. */
export interface ChangedTexts {
  /** Files whose text differed from a built program's and was set. */
  files: number;
  /** Built programs that held at least one of them. */
  programs: number;
  /** The rebuild of those programs and their type checkers, in whole milliseconds. */
  rebuiltMs: number;
}

/**
 * Set the disk text of each source file in `files` (absolute paths, every
 * one passed by `changedFileRefusals`) in each of `projects` that holds it,
 * then rebuild each program it changed, with its type checker, so the next
 * request does not pay for it. Every file is read before any is set.
 */
export function setChangedTexts(projects: readonly Project[], files: readonly string[]): ChangedTexts {
  const texts = new Map<string, string>();
  for (const file of files) {
    if (SOURCE_FILE.test(file)) texts.set(file, fs.readFileSync(file, 'utf8'));
  }
  const changedFiles = new Set<string>();
  const changedProjects: Project[] = [];
  for (const project of projects) {
    let changed = false;
    for (const [file, text] of texts) {
      const sourceFile = project.getSourceFile(file);
      if (sourceFile === undefined || sourceFile.getFullText() === text) continue;
      replaceFileText(sourceFile, text);
      changedFiles.add(file);
      changed = true;
    }
    if (changed) changedProjects.push(project);
  }
  const started = performance.now();
  for (const project of changedProjects) project.getProgram().compilerObject.getTypeChecker();
  return {
    files: changedFiles.size,
    programs: changedProjects.length,
    rebuiltMs: Math.round(performance.now() - started),
  };
}
