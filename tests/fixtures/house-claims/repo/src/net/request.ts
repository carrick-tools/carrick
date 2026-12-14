export async function request(url: string, init?: RequestInit): Promise<void> {
  await fetch(url, init);
}
