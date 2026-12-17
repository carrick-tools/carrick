// Stored text by key. The till service keeps its records as JSON text.

const records = new Map<string, string>();

export function readStored(key: string): string {
  return records.get(key) ?? "{}";
}
