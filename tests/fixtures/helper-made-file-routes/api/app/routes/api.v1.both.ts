import { json } from "~/lib/http";
import { makeBoth } from "~/lib/routes";

// One callback, two exported handlers: which export the callback serves
// cannot be told from the call, so neither is placed at it.
const { action, loader } = makeBoth({}, async () => json({ pong: true }));

export { action, loader };
