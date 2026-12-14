import { useMutation, useQuery } from '@example/gql-client';
import { DeliverDocument, ParcelViewDocument } from '../generated/graphql';

// Colis — détail et livraison
export function ParcelPage({ id }: { id: string }) {
  const [parcel] = useQuery(ParcelViewDocument, { id });
  const [deliver] = useMutation(DeliverDocument);
  return { parcel, deliver };
}
