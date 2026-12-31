export class Data { a = 1; b = 2; c = 3; d = 4; e = 5; f = 6; sum() { return this.a; } }
export class U {
  n = 0;
  calc() { const d = new Data(); return d.a + d.b + d.c + d.d + d.e + d.f + this.n; }
}
