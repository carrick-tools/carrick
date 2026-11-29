/**
 * Small filesystem and shape helpers the CLI repeated in several modules. Node
 * built-ins only, so a hook entry point can import it without a startup cost.
 */
import fs from "node:fs";
import path from "node:path";

/** Whether the path exists; any error reads as "no". The default for an injected `exists`. */
export function defaultExists(target: string): boolean {
  try {
    return fs.existsSync(target);
  } catch {
    return false;
  }
}

/** A path with its symlinks resolved, or as given (made absolute) where it cannot be. */
export function realPath(target: string): string {
  try {
    return fs.realpathSync(target);
  } catch {
    return path.resolve(target);
  }
}

/** A plain object: not null, not an array. */
export function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

/**
 * Write `body` to `file` complete or not at all, creating the directory.
 * Returns whether it landed; never throws.
 */
export function writeAtomic(file: string, body: string): boolean {
  // Written beside the record and renamed over it: Claude Code runs Reads in
  // parallel, so several hook processes read, change and write one file at
  // once, and a writer that empties the file first lets a reader parse an
  // empty record and write that back over `found` and `told` (carrick#2069).
  // Two complete writes can still overwrite each other, which costs one
  // repeated print or one repeated check.
  const temp = `${file}.${process.pid}.tmp`;
  try {
    fs.mkdirSync(path.dirname(file), { recursive: true, mode: 0o700 });
    fs.writeFileSync(temp, body, { mode: 0o600 });
    fs.renameSync(temp, file);
    return true;
  } catch {
    // Nothing to do and nothing to say: this record is a nicety and the edit
    // it rides behind is not.
    try {
      fs.unlinkSync(temp);
    } catch {
      // No temp file was left.
    }
    return false;
  }
}
