import { send } from "./send.js";

export type Vehicle = {
  id: string;
  mileage: number;
  depot: string;
};

export class VehiclesClient {
  constructor(private readonly baseUrl: string) {}

  readVehicle(vehicleId: string): Promise<Vehicle> {
    const encoded = encodeURIComponent(vehicleId);
    return send<Vehicle>(`${this.baseUrl}/api/v1/vehicles/${encoded}`, {
      method: "GET",
    });
  }
}
