import { readFileSync } from "fs";
import { FieldClient } from "../net/field";
import { DirectTransport, MemoryTransport } from "../net/transport";

const settings = JSON.parse(readFileSync("field.json", "utf8"));
const client = new FieldClient(
  settings.url,
  process.env.FIELD_IN_MEMORY ? new MemoryTransport() : new DirectTransport(),
);

export async function readField(): Promise<void> {
  await client.get("/field/status");
}
