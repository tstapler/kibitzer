public class Base { public int run() { return 1; } }
class A extends Base { public int go() { return run(); } }
class B extends Base { public int other() { return 2; } }
