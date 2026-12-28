export class Base { protected secret = 1; }
export class A extends Base { get(): number { return this.secret; } }
export class B extends Base { other(): number { return 2; } }
