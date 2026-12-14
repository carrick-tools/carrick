import { makeLoader } from "~/lib/routes";

// A callback that returns nothing sends no body.
const loader = makeLoader(
  {
    cache: false,
  },
  async ({ params }) => {
    void params;
  }
);

export { loader };
