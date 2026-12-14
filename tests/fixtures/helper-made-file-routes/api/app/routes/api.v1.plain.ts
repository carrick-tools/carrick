import { json } from "~/lib/http";
import type { RouteArgs } from "~/lib/http";

// A handler declared as a function: the control. Its row and types stay as
// they were.
export async function action({ request }: RouteArgs) {
  const sent = (await request.json()) as { note: string };
  return json({ done: true, note: sent.note });
}
