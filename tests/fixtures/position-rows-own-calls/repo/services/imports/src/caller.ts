// An import that does not resolve: its name is of the error type wherever it
// is read, and so is the call.
import { fetchRecord } from "./missing-module";

export function load(): unknown {
  return fetchRecord("a");
}
