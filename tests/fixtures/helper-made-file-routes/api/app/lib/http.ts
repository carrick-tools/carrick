// A typed JSON response: the body type rides on the response value.
export type TypedResponse<T = unknown> = Omit<Response, "json"> & {
  json(): Promise<T>;
};

export function json<T>(data: T, init?: ResponseInit): TypedResponse<T> {
  return new Response(JSON.stringify(data), init) as unknown as TypedResponse<T>;
}

export type RouteArgs = {
  request: Request;
  params: Record<string, string | undefined>;
};

export interface Schema<T> {
  parse(input: unknown): T;
}

export type Infer<S> = S extends Schema<infer T> ? T : never;

export function schema<T>(check: (input: unknown) => T): Schema<T> {
  return { parse: check };
}
