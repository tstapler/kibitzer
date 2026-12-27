export class Base { run(): number { return 1; } }
export class A extends Base { go(): number { return this.run(); } }
export class B extends Base { other(): number { return 2; } }
