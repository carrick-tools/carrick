// A local that shadows an import of another service's function. The local
// holds a typed function whose result does not resolve: the call's result is
// of the error type, its name keeps its own type, and no definition sits at
// the line it is declared on.
import { fetchRecord } from "../../shared/src/record";

function makeFetcher(): (key: string) => MissingRecord {
  return (key) => ({ key }) as any;
}

export function load(): unknown {
  const fetchRecord = makeFetcher();
  return fetchRecord("a");
}

export const kept = fetchRecord;
