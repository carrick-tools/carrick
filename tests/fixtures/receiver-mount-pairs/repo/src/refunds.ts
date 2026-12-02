import make from 'fixture-server';

export const refundRouter = make();
refundRouter.get('/list-refunds', (_q, r) => r.send([]));
