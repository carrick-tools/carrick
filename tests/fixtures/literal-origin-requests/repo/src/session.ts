export interface Session { token: string; book: number }
export const ledger = {
  async send<T>(fn: (session: Session) => Promise<T>): Promise<T> {
    return fn({ token: 't', book: 1 });
  },
};
