class Base { protected int secret = 1; }
class A extends Base { int get() { return secret; } }
class B extends Base { int other() { return 2; } }
