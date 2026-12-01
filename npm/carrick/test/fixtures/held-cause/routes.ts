// Invented routes: each `reply` below is the value a route sends, in the shape the cause test probes.
import { buildEnvelope, buildKeyed, buildStamp, buildTotals, listParcels, pickNote, pickTagged } from "./helpers";

export function helperField() {
  return buildTotals();
}

export function nestedForm() {
  return { ok: true, summary: buildTotals() };
}

export function nestedArray() {
  return { parcels: listParcels() };
}

export function unionMember() {
  return { note: pickNote() };
}

export function shorthand() {
  const weight = String(4);
  return { weight, ok: true };
}

export function missingField() {
  return buildEnvelope();
}

export function conditionalSpread(flag: boolean) {
  return { ok: true, ...(flag ? { next: String(7) } : {}) };
}

export function computedKey() {
  return buildKeyed();
}

export function twoDeclarations(flag: boolean) {
  return { item: pickTagged(flag) };
}

export function wholeType() {
  return "plain text";
}

export function libField() {
  return buildStamp();
}
