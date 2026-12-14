import { json } from "~/lib/http";
import { makeLoader } from "~/lib/routes";

type Shelf = { shelfId: string; capacity: number };

export const loader = makeLoader(
  {
    cache: true,
  },
  async ({ params }) => {
    const shelf: Shelf = { shelfId: String(params.shelfId), capacity: 12 };
    return json({ shelf });
  }
);
