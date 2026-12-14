import { json, schema } from "~/lib/http";
import { makeRaw } from "~/lib/routes";

const NoteBody = schema((input) => input as { note: string; pinned: boolean });

// The callback parses the body it reads off the platform request with a
// schema; the helper is given none.
export const action = makeRaw({}, async ({ request }) => {
  const sent = NoteBody.parse(await request.json());
  return json({ saved: sent.note });
});
