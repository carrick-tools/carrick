import * as ledgerApi from './ledger-api';
import { ledger } from './session';
export async function syncJournals() {
  const journals = await ledger.send(({ token, book }) =>
    ledgerApi.fetchJournals(token, book)
  );
  const account = await ledger.send(({ token, book }) =>
    ledgerApi.findAccountByCode(token, book, '42')
  );
  return { journals, account };
}
