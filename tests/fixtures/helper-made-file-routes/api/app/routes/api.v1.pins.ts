import { json } from "~/lib/http";
import { makeRaw } from "~/lib/routes";

// The same read, with the handler bound first and exported by name.
const action = makeRaw(
  {
    cache: false,
  },
  async ({ request }) => {
    const pin = (await request.json()) as { pinId: string; order: number };
    return json({ pinned: pin.pinId });
  }
);

export { action };
