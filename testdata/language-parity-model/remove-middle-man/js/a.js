class Inner { a() { return 1; } b() { return 2; } c() { return 3; } }
export class Outer {
  constructor() { this.inner = new Inner(); }
  a() { return this.inner.a(); }
  b() { return this.inner.b(); }
  c() { return this.inner.c(); }
}
