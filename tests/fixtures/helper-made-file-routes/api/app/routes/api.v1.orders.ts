import { json, schema } from "~/lib/http";
import { makeRoute } from "~/lib/routes";

const OrderBody = schema((input) => input as { id: string; qty: number });

const { action } = makeRoute({ body: OrderBody }, async ({ body }) => json({ ok: true, id: body.id }));
export { action };
