import express from 'express';
import type { Item, OrderBody, Receipt } from './types';

const app = express();
app.use(express.json());

app.get('/v1/items', (_req: unknown, res: { json(value: Item[]): void }) => {
  const items: Item[] = [{ id: 'i-1', label: 'book' }];
  res.json(items);
});

app.post('/v1/orders', (req: { body: OrderBody }, res: { json(value: Receipt): void }) => {
  const receipt: Receipt = { id: req.body.item, total: 1 };
  res.json(receipt);
});

app.listen(4200);
