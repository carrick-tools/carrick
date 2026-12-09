import { bus } from "@fixture/queue";

export type TripClosed = {
  tripId: string;
  distance: number;
};

export async function closeTrip(tripId: string, distance: number): Promise<void> {
  const event: TripClosed = { tripId, distance };
  await bus.publish("trips.closed", event);
}
