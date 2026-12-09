// A parameter every caller fills with the same one function: proven.
export function shout(text: string): string {
  return text.toUpperCase();
}

function runOne(fn: (text: string) => string): string {
  return fn("a");
}

export function useOne(): string {
  return runOne(shout);
}

// A parameter two callers fill with two different functions: either may run.
export function whisper(text: string): string {
  return text.toLowerCase();
}

function runEither(fn: (text: string) => string): string {
  return fn("b");
}

export function useShout(): string {
  return runEither(shout);
}

export function useWhisper(): string {
  return runEither(whisper);
}

// A local written one of two functions.
export function pick(loud: boolean): string {
  const say = loud ? shout : whisper;
  return say("c");
}

// A table of handlers, one picked by a key.
function onCreated(id: string): string {
  return id;
}

function onDeleted(id: string): string {
  return id;
}

const handlers = { created: onCreated, deleted: onDeleted };

export function dispatch(kind: "created" | "deleted", id: string): string {
  return handlers[kind](id);
}
