import make from 'fixture-server';

export const invoiceRouter = make();
invoiceRouter.get('/list-invoices', (_q, r) => r.send([]));

export const creditRouter = make();
creditRouter.get('/list-credits', (_q, r) => r.send([]));

export const legacyRouter = make();
legacyRouter.get('/list-legacy', (_q, r) => r.send([]));
