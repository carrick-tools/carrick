import make from 'fixture-server';

export const orderRouter = make();
orderRouter.get('/list-orders', (_q, r) => r.send([]));
