import { json, schema } from "~/lib/http";
import { makeRoute } from "~/lib/routes";

const TagBody = schema((input) => input as { tag: string });

async function saveTag({ body }: { body: { tag: string } }) {
  return json({ tagged: body.tag });
}

// The helper is handed a name, not a function written at the call: this
// form keeps today's reading.
const { action } = makeRoute({ body: TagBody }, saveTag);

export { action };
