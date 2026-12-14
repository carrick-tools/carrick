export async function sendTo(url: string): Promise<void> {
  await fetch(url);
}
