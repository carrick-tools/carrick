export interface Schema<T> { readonly _out?: T; }
export type Out<S> = S extends Schema<infer T> ? T : never;
export interface Meta { get(name: string): string; }
export interface Pending<D> extends PromiseLike<D> { withMeta(): Promise<{ data: D; meta: Meta }>; }
export declare function transport<S, T = Out<S>>(schema: S, url: string): Pending<T>;
export function keep<T>(value: T): T { return value; }
export const CartBody: Schema<{ cartId: string; lines: number }> = {};
export class ShopClient {
  openCart(id: string) {            // reshaping: adds a client-made member
    return transport(CartBody, `/carts/${id}`).withMeta()
      .then(({ data, meta }) => ({ ...data, trace: meta.get('x-trace') }));
  }
  bodyOnly(id: string) {            // control: pass-through
    return transport(CartBody, `/b/${id}`).withMeta().then(({ data }) => data);
  }
  async local(id: string) {         // control: bound chain
    const c = await transport(CartBody, `/l/${id}`).withMeta()
      .then(({ data, meta }) => ({ ...data, trace: meta.get('x-trace') }));
    return c;
  }
  memberRead(id: string) {          // control: member read
    return transport(CartBody, `/m/${id}`).withMeta().then(({ data }) => data.cartId);
  }
  kept(id: string) {                // control: function that returns its argument
    return transport(CartBody, `/k/${id}`).withMeta().then((b) => keep(b));
  }
  caught(id: string) {              // control: pass-through then, followed by catch
    return transport(CartBody, `/c/${id}`).withMeta().then(({ data }) => data).catch((e) => null);
  }
}
export function fetchJson(id: string) { return fetch(`/r/${id}`).then((res) => res.json()); }
export function fetchReshaped(id: string) {
  return fetch(`/s/${id}`).then(async (res) => ({ ...((await res.json()) as { a: number }), at: 1 }));
}
export async function fetchReshapedBound(id: string) {
  const v = await fetch(`/u/${id}`).then(async (res) => ({ ...((await res.json()) as { a: number }), at: 1 }));
  return v;
}
