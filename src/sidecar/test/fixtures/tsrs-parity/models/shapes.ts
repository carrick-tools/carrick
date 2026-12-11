export class Animal {
  constructor(readonly name: string) {}
  describe(): { kind: string; name: string } {
    return { kind: 'animal', name: this.name };
  }
}
export class Dog extends Animal {
  bark(): 'woof' {
    return 'woof';
  }
}
export type Flags = { readonly [key: string]: boolean };
export type Optional<T> = { [K in keyof T]?: T[K] };
export type Unwrap<T> = T extends Promise<infer U> ? U : T;
