// Replies whose stated type already differs from what they send (carrick#4721): the held check leaves out the
// properties that already differ and checks the rest. Every name is invented.
import type { Response } from "express-shape";

export function getItem(res: Response): void {
  res.json({ id: 1, name: "x", tags: [] });
}

export function getBasket(res: Response): void {
  res.json({ items: [{ id: "a" }] });
}

// The only required property differs; the others are optional and not sent.
export function getTagged(res: Response): void {
  res.json({ id: 1 });
}

// Nothing the caller names is sent: it fails only by the weak-type rule.
export function getBare(res: Response): void {
  res.json({ id: 1 });
}
