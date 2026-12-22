import { Inst } from '@fixture/mk';

// Nothing in the service constructs the class: no maker is known.
export class Handed {
  constructor(private api: Inst) {}
  send() {
    return this.api.get('/p/handed');
  }
}
