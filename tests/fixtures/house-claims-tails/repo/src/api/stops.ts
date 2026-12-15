import { send } from "../net/send";

export async function listItems(all: boolean): Promise<unknown> {
  return send("Items", `/api/v4/items${all ? "/all" : ""}`, { method: "GET" });
}

export async function followNext(): Promise<unknown> {
  const first = await fetch("/api/v4/pages", { method: "GET" });
  const page: { next: string } = await first.json();
  return send("Page", page.next, { method: "GET" });
}

export async function forward(url: string): Promise<unknown> {
  return send("Forward", url, { method: "GET" });
}

export async function listChosen(archived: boolean): Promise<unknown> {
  let url = "/api/v5/current";
  if (archived) {
    url = "/api/v5/archived";
  }
  return send("Chosen", url, { method: "GET" });
}
