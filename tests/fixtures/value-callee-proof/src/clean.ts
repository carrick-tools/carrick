import { ownerOf } from "./owner.js";

// A local that holds a function as one of two values: an optional option,
// else the default. No caller sets the option, so the walk reads only the
// default, but nothing proves the value is the default.
export interface CleanOptions {
  clean?: (file: string) => string;
}

const defaultClean = (file: string): string => String(file).replace(/^\.\//, "");

// The local, handed on as a parameter, called in the same file.
function splitAt(location: string, clean: (f: string) => string): string {
  return clean(location);
}

// The parameter, called inside a callback.
function keepNamed(names: string[], clean: (f: string) => string): string[] {
  return names.filter((name) => clean(name) !== "");
}

export function cleanAll(names: string[], opts: CleanOptions = {}): string[] {
  const clean = opts.clean ?? defaultClean;
  // The local itself, called inside a callback.
  const out = names.map((name) => clean(name));
  out.push(splitAt(names[0] ?? "", clean));
  out.push(...keepNamed(names, clean));
  // The local, handed to a function of another file.
  out.push(ownerOf(names[0] ?? "", clean));
  return out;
}

// One caller, passing fewer arguments than `cleanAll` takes.
export function cleanDefault(): string[] {
  return cleanAll(["./a"]);
}

// The same shape with no caller in the service.
export function cleanFirst(names: string[], opts: CleanOptions = {}): string {
  const clean = opts.clean ?? defaultClean;
  return clean(names[0] ?? "");
}
