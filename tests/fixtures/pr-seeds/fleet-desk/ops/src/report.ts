// A report the fleet team runs by hand. It serves and calls nothing.

export type Usage = {
  vehicleId: string;
  hours: number;
};

export function utilisation(usage: Usage[], window: number): number {
  const total = usage.reduce((sum, row) => sum + row.hours, 0);
  return window === 0 ? 0 : total / window;
}
