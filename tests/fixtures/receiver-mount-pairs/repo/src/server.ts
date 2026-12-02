import make, { type App } from 'fixture-server';
import { orderRouter } from './orders';
import { refundRouter } from './refunds';
import { paymentRouter } from './payments';
import { auditRouter } from './audit';
import { invoiceRouter, creditRouter, legacyRouter } from './invoices';

const api = make();

// Each resource is served under its own path, behind a router of its own.
export function registerResource(path: string, router: App) {
  const scoped = make();
  scoped.route('/', router);
  api.route(path, scoped);
}

registerResource('/orders', orderRouter);
registerResource('/refunds', refundRouter);
registerResource('/payments', paymentRouter);

// The same pairs, each router mounted directly. One caller's path is not
// read: its router has no path, and the others keep theirs.
function mountBilling(path: string, router: App) {
  api.route(path, router);
}

function legacyPath(): string {
  return process.env.LEGACY_PREFIX as string;
}

mountBilling('/invoices', invoiceRouter);
mountBilling('/credits', creditRouter);
mountBilling(legacyPath(), legacyRouter);

// One router under every path the function is called with.
function mountAudit(path: string) {
  api.route(path, auditRouter);
}

mountAudit('/v1/audit');
mountAudit('/v2/audit');
