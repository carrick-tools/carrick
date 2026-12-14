export interface Schema<T> {
  parse(input: unknown): T;
}

// The project's own fetch helper: it validates the response with the schema
// it is handed and passes the request options through.
export async function wrapFetch<T>(schema: Schema<T>, url: string, init: RequestInit): Promise<T> {
  const response = await fetch(url, init);
  return schema.parse(await response.json());
}
