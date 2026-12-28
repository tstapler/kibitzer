class Base { int[] items; void log(int x) {} }
class A extends Base {
  int doIt() {
    int total = items.length * 2;
    log(total);
    return total + 1;
  }
}
class B extends Base {
  int doIt() {
    int total = items.length * 2;
    log(total);
    return total + 1;
  }
}
