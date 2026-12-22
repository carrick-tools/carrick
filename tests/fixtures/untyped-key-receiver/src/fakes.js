const channels = {
  email: { send(payload) { return payload; } },
  sms: { send(payload) { return payload; } },
};

// `kind` is an untyped parameter, so `channels[kind]` is read by an untyped
// key: the receiver of `.send` is untyped, nothing in it is unresolved.
export function dispatch(kind, payload) {
  return channels[kind].send(payload);
}

// `missing` is declared nowhere: the key is the unresolved name, so this
// receiver keeps its reason on both compilers.
export function absent(payload) {
  return channels[missing].send(payload);
}
