export function stockOf(sku: string): { sku: string; fromSource: true } {
  return { sku, fromSource: true };
}
