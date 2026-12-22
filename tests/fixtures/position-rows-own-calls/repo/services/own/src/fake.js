// The shape the native compiler types as the error type (an untyped-key
// access in JavaScript with noImplicitAny off); TypeScript 6 reads it as any.
function readPath(item, parts) {
  let node = item;
  for (const part of parts) {
    node = node[part];
  }
  return node;
}

function readBoth(item) {
  return [readPath(item, ["a"]), readPath(item, ["b"])];
}

module.exports = { readBoth };
