// An invented router for the request form of the held check (carrick#5284): a route that reads its body through a
// validator schema, and a route that reads it by hand. The first route also sends a reply (the response row that
// shares its label).
import { z } from "zod/v4";

declare function validator<V>(target: "json" | "form", schema: V): (c: unknown) => void;
declare const app: { post(path: string, ...handlers: unknown[]): void };
declare const ctx: { req: { json<T>(): Promise<T> } };

const createBody = z.object({ a: z.string(), n: z.number().optional() });

app.post("/items", validator("json", createBody), () => ({ ok: true }));

app.post("/notes", async () => {
  const body = await ctx.req.json<unknown>();
  return { saved: Boolean(body) };
});
