// A local whose other value is no parameter: a call's result, a library's
// function, a function a caller writes in place.
export function plainText(text: string): string {
  return text.trim();
}

const registry = new Map<string, (text: string) => string>();

// One of two values is what a library call hands back.
export function formatLooked(text: string): string {
  const format = registry.get("text") ?? plainText;
  return format(text);
}

// One of two values is a function of the language's library.
export function formatEither(text: string, raw: boolean): string {
  const format = raw ? String : plainText;
  return format(text);
}

// One of two values is whatever function the caller writes in place.
function applyOr(text: string, given?: (text: string) => string): string {
  const format = given ?? plainText;
  return format(text);
}

export function applyBoth(text: string): string {
  return applyOr(text, (t) => t.toUpperCase()) + applyOr(text);
}

// The value is a parameter of the outer function, called from an inner one;
// the outer function's one caller fills it with one function.
export function quietText(text: string): string {
  return text.toLowerCase();
}

export function makeFormatter(format: (text: string) => string) {
  return (text: string): string => format(text);
}

export function formatQuiet(text: string): string {
  return makeFormatter(quietText)(text);
}
