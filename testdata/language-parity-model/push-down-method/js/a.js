export class Base { run() { return 1; } }
export class A extends Base { go() { return this.run(); } }
export class B extends Base { other() { return 2; } }
