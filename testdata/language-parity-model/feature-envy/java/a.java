class Data { int a, b, c, d, e, f; int sum() { return a; } }
class U {
  int n;
  int calc(Data d) { return d.a + d.b + d.c + d.d + d.e + d.f + n; }
}
