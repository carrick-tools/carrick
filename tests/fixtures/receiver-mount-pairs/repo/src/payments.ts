import make from 'fixture-server';

export const paymentRouter = make();
paymentRouter.post('/pay', (_q, r) => r.send({}));
