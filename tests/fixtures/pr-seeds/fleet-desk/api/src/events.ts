import { bus } from "@fixture/queue";

export type TripClosed = {
  tripId: string;
  distance: number;
};

export function listen(): void {
  bus.subscribe("trips.closed", (event: TripClosed) => {
    void event.distance;
  });
}
