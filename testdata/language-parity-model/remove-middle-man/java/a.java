class Inner { int a() { return 1; } int b() { return 2; } int c() { return 3; } }
public class Outer {
  private Inner inner;
  public int a() { return inner.a(); }
  public int b() { return inner.b(); }
  public int c() { return inner.c(); }
}
