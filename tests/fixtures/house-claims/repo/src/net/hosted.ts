export async function hosted(path: string, base?: string): Promise<void> {
  await fetch(`${base}${path}`);
}
