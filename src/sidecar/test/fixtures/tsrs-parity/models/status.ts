export enum Level {
  Low = 'low',
  High = 'high',
}
export type Status = 'open' | 'closed' | 'archived';
export interface Page<T, M = { total: number }> {
  items: T[];
  meta: M;
  next?: string | null;
}
