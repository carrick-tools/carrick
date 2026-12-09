import { Server } from "socket.io";

export type VehicleUpdate = {
  vehicleId: string;
  status: string;
};

const io = new Server(4000);

io.on("connection", (socket) => {
  socket.on("vehicle:update", (update: VehicleUpdate) => {
    void update.status;
  });
});
