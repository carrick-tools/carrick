// A definition of this file whose result does not resolve: every call of it
// is of the error type, while its name keeps its own type.
export function lookup(key: string): MissingRecord {
  return { key } as any;
}

export function both(): [unknown, unknown] {
  return [lookup("a"), lookup("b")];
}
