import { audit } from "../net/clients";

export async function signUp(email: string): Promise<void> {
  await audit.post("users", { email });
}
