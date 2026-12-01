export function orderStatus(id: string): "paid" | "open" {
  return id.startsWith("p") ? "paid" : "open";
}
