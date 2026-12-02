import make from 'fixture-server';

export const auditRouter = make();
auditRouter.get('/entries', (_q, r) => r.send([]));
