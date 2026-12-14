// An in-repo transport and clients built on it. The transport parses a reply
// by a schema; two clients hand the parsed value to a callback that adds
// members before the caller receives it.
export interface Schema<T> {
  readonly _out?: T;
}
export type Out<S> = S extends Schema<infer T> ? T : never;
export interface Meta {
  get(name: string): string;
}
export interface Pending<D> extends PromiseLike<D> {
  withMeta(): PendingMeta<D>;
}
export interface PendingMeta<D> {
  then<R>(cb: (reply: { data: D; meta: Meta }) => R): Promise<R>;
}
export declare function transport<S, T = Out<S>>(
  schema: S,
  url: string,
  init?: { method?: string },
  opts?: {
    prepare?: (data: Out<S>, meta: Meta) => Promise<T>;
    onRetry?: (info: { reason: string }) => { reason: string; attempt: number };
  }
): Pending<T>;

export const CartBody: Schema<{ cartId: string; lines: number }> = {};
export const ItemBody: Schema<{ itemId: string; qty: number }> = {};
export const SignedItemBody: Schema<{ itemId: string; qty: number; token: string }> = {};

export class ShopClient {
  // The callback spreads the parsed value and adds a member.
  openCart(id: string) {
    return transport(CartBody, `/carts/${id}`)
      .withMeta()
      .then(({ data, meta }) => ({ ...data, trace: meta.get('x-trace') }));
  }

  // The callback is a function member of the options argument.
  addItem(id: string) {
    return transport(ItemBody, `/items/${id}`, { method: 'POST' }, {
      prepare: async (data, meta) => ({ ...data, token: meta.get('x-token') }),
    });
  }

  // Controls: each keeps today's read.
  passThrough(id: string) {
    return transport(CartBody, `/carts/${id}`);
  }
  twoSpreads(id: string) {
    const extra = { source: 'cache' };
    return transport(CartBody, `/carts/${id}`)
      .withMeta()
      .then(({ data }) => ({ ...data, ...extra }));
  }
  // The one function member is not the result: it is a side hook.
  withRetryHook(id: string) {
    return transport(CartBody, `/carts/${id}`, undefined, {
      onRetry: (info) => ({ ...info, attempt: 1 }),
    });
  }
  noSpread(id: string) {
    return transport(CartBody, `/carts/${id}`)
      .withMeta()
      .then(({ data }) => ({ data, total: 1 }));
  }

  // A method that is not async returns the transport call cast to the reply it
  // states; its options callback is async and returns in two places.
  addSignedItem(id: string) {
    return transport(ItemBody, `/items/${id}/signed`, { method: 'POST' }, {
      prepare: async (data, meta) => {
        const token = meta.get('x-token');
        if (token) {
          return { ...data, token };
        }
        const minted = await Promise.resolve(`${data.itemId}:minted`);
        return { ...data, token: minted };
      },
    }) as Pending<Out<typeof SignedItemBody>>;
  }
}

// A library client (declaration only): there is no body to read.
declare class LibClient {
  open(id: string): Promise<{ id: string; headers: string }>;
}

export async function consumers(client: ShopClient, lib: LibClient) {
  const cart = await client.openCart('1');
  const item = await client.addItem('1');
  const passed = await client.passThrough('1');
  const two = await client.twoSpreads('1');
  const none = await client.noSpread('1');
  const hooked = await client.withRetryHook('1');
  const fromLib = await lib.open('1');
  return { cart, item, passed, two, none, hooked, fromLib };
}

// The caller holds the promise the call returns, not the awaited value.
export class CartCache {
  private last?: ReturnType<ShopClient['openCart']>;

  // The promise is kept, handed on and returned; nothing awaits it here.
  latest(client: ShopClient) {
    const pending = client.openCart('2');
    this.last = pending;
    pending.catch(() => {
      this.last = undefined;
    });
    return pending;
  }
}

export async function pendingConsumers(client: ShopClient) {
  const open = () => client.addItem('2');
  const item = await open();
  // The caller reads one member, but the call's own value is what it holds.
  const cartId = client.openCart('3').then((reply) => reply.cartId);
  const lines = (await client.openCart('4')).lines;
  return { item, cartId: await cartId, lines };
}
// Control: the function hands back a promise of one member it read out of the
// result, not the call's own value.
export function traceOf(client: ShopClient) {
  return client.openCart('5').then((reply) => reply.trace);
}

// A function hands the caller the promise the call returns.
export function signedItem(client: ShopClient) {
  return client.addSignedItem('2');
}
