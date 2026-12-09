import type { VehiclesClient } from "./vehicles-client.js";

export async function mileageOf(vehicleId: string, client: VehiclesClient): Promise<number> {
  const vehicle = await client.readVehicle(vehicleId);
  return vehicle.mileage;
}
