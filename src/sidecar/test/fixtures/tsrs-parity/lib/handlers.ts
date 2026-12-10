import { type Page, Level, type Status } from '../models/index.ts';
import { Dog, type Flags, type Optional, type Unwrap } from '../models/index.ts';

export function listStatuses(open: boolean) {
  const status: Status = open ? 'open' : 'closed';
  return { status, level: Level.High, when: open ? 'now' : 'later' };
}

export function pageOf<T>(items: T[]): Page<T> {
  return { items, meta: { total: items.length }, next: null };
}

export function pets() {
  return pageOf([new Dog('rex')]);
}

export async function loadLater() {
  const first = await Promise.resolve({ id: 1, tags: ['a'] as const });
  return Promise.resolve(first).then((x) => ({ ...x, done: true }));
}

export const counter = Object.assign((n: number) => n + 1, { reset: () => 0, label: 'counter' });

export function settings(input: Optional<{ theme: string; size: number }>): Flags & { input: typeof input } {
  return { dark: input.theme === 'dark', input };
}

export function unwrapped(): Unwrap<Promise<{ ok: true }>> {
  return { ok: true };
}

export function maybe(id?: number) {
  return id === undefined ? null : { id, label: `#${id}` };
}

export function speak() {
  const d = new Dog('max');
  return { said: d.bark(), about: d.describe() };
}
