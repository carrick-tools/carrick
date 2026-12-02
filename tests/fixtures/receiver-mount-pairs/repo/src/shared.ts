import make, { type App } from 'fixture-server';

const api = make();

export const sharedRouter = make();
sharedRouter.get('/items', (_q, r) => r.send([]));

export const otherRouter = make();
otherRouter.get('/others', (_q, r) => r.send([]));

// One caller hands its router in through a function of its own: the trace
// does not pair that one, so no router here is narrowed, and each path is
// written once.
function mountShared(path: string, router: App) {
  api.route(path, router);
}

function mountSharedVia(path: string, router: App) {
  mountShared(path, router);
}

mountShared('/a', sharedRouter);
mountSharedVia('/b', otherRouter);
mountShared('/c', sharedRouter);
