import { io } from "socket.io-client";

export type VehicleUpdate = {
  vehicleId: string;
  status: string;
};

const socket = io("https://fleet.internal");

export function sendUpdate(vehicleId: string): void {
  const update: VehicleUpdate = { vehicleId, status: "parked" };
  socket.emit("vehicle:update", update);
}
