// Invented shapes for the cause lookup (carrick#5246): each builder is what a route's reply is made of.

export interface Parcel {
  weight: number;
  title: string | null;
}

export type Note = { text: string; more: string } | { text: string; other: number };

export type Tagged = { id: string; tag: string };
export type Labelled = { id: string; tag: string };

export function buildTotals() {
  return {
    count: 2,
    total: String(2 + 3),
  };
}

export function listParcels(): Parcel[] {
  return [{ weight: 1, title: null }];
}

export function pickNote(): Note {
  return { text: "hi", more: "x" };
}

export function buildEnvelope() {
  return {
    count: 1,
    label: "x",
  };
}

export function pickTagged(flag: boolean): Tagged | Labelled {
  return flag ? { id: "a", tag: "t" } : { id: "b", tag: "u" };
}

export function buildKeyed() {
  const KEY = "total";
  return { [KEY]: String(1) };
}

export function buildStamp(): Date {
  return new Date(0);
}
