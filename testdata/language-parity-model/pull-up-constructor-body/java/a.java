class Base { int[] items; void log(int x) {} }
class A extends Base {
  A() {
    this.items = new int[]{1, 2};
    log(items.length);
  }
}
class B extends Base {
  B() {
    this.items = new int[]{1, 2};
    log(items.length);
  }
}
