interface Big { void a(); void b(); void c(); void d(); void e(); void f(); }
class U {
  void u1(Big x) { x.a(); }
  void u2(Big x) { x.b(); }
  void u3(Big x) { x.c(); }
}
