// A stand-in for whatever decorator-routing library a service uses.
export function Controller(prefix?: string): ClassDecorator {
  return () => undefined;
}

export function Get(path?: string): MethodDecorator {
  return () => undefined;
}
