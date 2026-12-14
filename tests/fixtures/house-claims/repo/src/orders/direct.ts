export async function cancelDirectly(id: string): Promise<void> {
  await fetch(`https://audit.example.test/v1/audit/orders/${id}/cancel`, {
    method: "POST",
    body: JSON.stringify({ id }),
  });
}
