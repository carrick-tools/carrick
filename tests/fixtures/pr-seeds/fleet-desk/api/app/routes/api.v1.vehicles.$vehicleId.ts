// GET /api/v1/vehicles/:vehicleId, from the file name and the exported loader.
export type Vehicle = {
  id: string;
  mileage: number;
  depot: string;
};

export async function loader({
  params,
}: {
  params: { vehicleId: string };
}): Promise<Vehicle> {
  return { id: String(params.vehicleId), mileage: 1200, depot: "north" };
}
