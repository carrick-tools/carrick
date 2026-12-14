import { json, schema } from "~/lib/http";
import { makeRoute } from "~/lib/routes";

const TaskBody = schema((input) => input as { title: string; due?: string });

// The options carry a function of their own; the handler is the callback
// handed in last, several lines below the call.
const { action } = makeRoute(
  {
    body: TaskBody,
    check: async () => true,
  },
  async ({ body }) => {
    const created = { taskId: `task-${body.title}`, queued: true };
    return json(created);
  }
);

export { action };
