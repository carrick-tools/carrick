// GET /api/v1/drawers/:drawerId. The body is parsed from stored text, so its
// type is whatever the text holds.
import { readStored } from "../../src/stored";

export async function loader({ params }: { params: { drawerId: string } }) {
  const raw = readStored(`drawer:${params.drawerId}`);
  return JSON.parse(raw);
}
