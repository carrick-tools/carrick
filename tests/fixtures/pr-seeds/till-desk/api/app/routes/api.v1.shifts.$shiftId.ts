// GET /api/v1/shifts/:shiftId. The body is parsed from stored text, so its
// type is whatever the text holds.
import { readStored } from "../../src/stored";

export async function loader({ params }: { params: { shiftId: string } }) {
  const raw = readStored(`shift:${params.shiftId}`);
  return JSON.parse(raw);
}
