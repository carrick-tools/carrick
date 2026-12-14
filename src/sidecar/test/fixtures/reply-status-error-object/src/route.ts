declare function json<T>(data: T, init?: ResponseInit): Response;
declare function makeRoute(
  opts: object,
  handler: () => Promise<unknown>
): { action: (...args: unknown[]) => Promise<unknown> };

class QuotaError extends Error {
  constructor(
    m: string,
    public status?: number
  ) {
    super(m);
  }
}

declare function work(): void;
declare const count: number;
declare const upstream: { status: number };
declare const upstreamResponse: Response;

// a status read off an Error subclass: the catch branch is an error reply
export async function action() {
  try {
    work();
    return json({ planId: '1' });
  } catch (e) {
    if (e instanceof QuotaError) return json({ reason: e.message }, { status: e.status ?? 400 });
    return json({ reason: 'x' }, { status: 500 });
  }
}

// the same, inside a helper callback
const { action: helperAction } = makeRoute({}, async () => {
  try {
    work();
    return json({ planId: '1' });
  } catch (e) {
    if (e instanceof QuotaError) return json({ reason: e.message }, { status: e.status ?? 400 });
    return json({ reason: 'x' }, { status: 500 });
  }
});
export { helperAction };

// control: a computed status mixing 409 and 200 keeps both bodies
export async function mixed() {
  if (count === 0) return json({ conflict: true }, { status: count === 0 ? 409 : 200 });
  return json({ done: true });
}

// control: a status on a plain object is not an Error's status
export async function plainObject() {
  if (count === 0) return json({ relayed: true }, { status: upstream.status });
  return json({ done: true });
}

// control: an Error status with a success fallback stays variable
export async function successFallback() {
  try {
    work();
    return json({ done: true });
  } catch (e) {
    if (e instanceof QuotaError) return json({ late: true }, { status: e.status ?? 200 });
    throw e;
  }
}

// control: a Response is not an Error
export async function responseStatus() {
  if (count === 0) return json({ relayed: true }, { status: upstreamResponse.status });
  return json({ done: true });
}

// control: a non-Error value's `status ?? "x"` read is no send
export function label(item: { status?: string }): string {
  return item.status ?? 'x';
}
