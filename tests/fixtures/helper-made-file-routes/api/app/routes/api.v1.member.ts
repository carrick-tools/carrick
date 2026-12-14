import { json, schema } from "~/lib/http";
import { makeRoute } from "~/lib/routes";

const NoteBody = schema((input) => input as { text: string });

// The handler is read off the helper's result as a member: not a helper
// call's result bound by the export, so the export line still abstains.
const route = makeRoute({ body: NoteBody }, async ({ body }) => json({ saved: body.text }));
const action = route.action;

export { action };
