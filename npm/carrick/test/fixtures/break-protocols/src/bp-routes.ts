import { httpTotal } from "./bp-http-total.js";

type Req = { params: { id: string } };
type Res = { json(body: unknown): void };
declare const app: { get(path: string, handler: (req: Req, res: Res) => void): void };

app.get("/orders/:id", (req, res) => {
  const total = httpTotal(req.params.id);
  res.json({
    id: req.params.id,
    total,
  });
});
