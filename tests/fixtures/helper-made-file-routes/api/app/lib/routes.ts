import type { Infer, RouteArgs, Schema } from "./http";

// The project's own route helpers. Each takes an options object and a
// callback, and hands back the handler the route module exports.

export function makeRoute<S extends Schema<unknown>, R>(
  options: { body: S; check?: (args: RouteArgs) => Promise<boolean> },
  callback: (args: { body: Infer<S>; params: RouteArgs["params"] }) => Promise<R>
): { action: (args: RouteArgs) => Promise<Response> } {
  return {
    action: async ({ request, params }) => {
      const body = options.body.parse(await request.json()) as Infer<S>;
      return (await callback({ body, params })) as unknown as Response;
    },
  };
}

export function makeLoader<R>(
  options: { cache?: boolean },
  callback: (args: { params: RouteArgs["params"] }) => Promise<R>
): (args: RouteArgs) => Promise<Response> {
  return async ({ params }) => {
    void options;
    return (await callback({ params })) as unknown as Response;
  };
}

// A helper that hands its callback the platform request itself: the body is
// what the callback reads off it.
export function makeRaw<R>(
  options: { cache?: boolean },
  callback: (args: RouteArgs) => Promise<R>
): (args: RouteArgs) => Promise<Response> {
  return async (args) => {
    void options;
    return (await callback(args)) as unknown as Response;
  };
}

export function makeBoth<R>(
  options: { cache?: boolean },
  callback: (args: { params: RouteArgs["params"] }) => Promise<R>
): {
  action: (args: RouteArgs) => Promise<Response>;
  loader: (args: RouteArgs) => Promise<Response>;
} {
  const handler = async ({ params }: RouteArgs) =>
    (await callback({ params })) as unknown as Response;
  void options;
  return { action: handler, loader: handler };
}
