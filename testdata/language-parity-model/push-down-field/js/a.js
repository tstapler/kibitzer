export class Base { constructor() { this.secret = 1; } }
export class A extends Base { get() { return this.secret; } }
export class B extends Base { other() { return 2; } }
