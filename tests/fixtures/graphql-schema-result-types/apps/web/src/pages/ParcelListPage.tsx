import { useQuery } from '@example/gql-client';
import {
  DepotMaybeDocument,
  ParcelCountDocument,
  ParcelListDocument,
  ServerTimeDocument,
} from '../generated/graphql';

export function ParcelListPage({ code, full }: { code: string; full: boolean }) {
  const [list] = useQuery(ParcelListDocument);
  const [count] = useQuery(ParcelCountDocument);
  const [time] = useQuery(ServerTimeDocument);
  const [depot] = useQuery(DepotMaybeDocument, { code, full });
  return { list, count, time, depot };
}
