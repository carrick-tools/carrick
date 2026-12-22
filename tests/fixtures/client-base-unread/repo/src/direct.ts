import { imported, none } from './clients';

export function direct() {
  return imported.get('/p/direct');
}
export function directNone() {
  return none.get('/p/direct-none');
}
