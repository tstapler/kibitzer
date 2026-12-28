class A {
  private int target(int x) { return x + 1; }
  private int helper(int x) { return target(x); }
  int run() { return helper(1); }
}
