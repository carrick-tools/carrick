import { json } from "~/lib/http";
import { makeLoader } from "~/lib/routes";

type Item = { sku: string; price: number };

export const loader = makeLoader({}, async () => json({ items: [] as Item[] }));
