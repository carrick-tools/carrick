// A request type built on a DOM interface that itself extends another (`Request` extends `Body`): the expanded print
// lists the members in the order the compiler resolves them, and both engines must resolve them alike.
interface GatewayRequest extends Request {
  tenant: { id: string };
}

export function open(req: GatewayRequest) {
  return req;
}
