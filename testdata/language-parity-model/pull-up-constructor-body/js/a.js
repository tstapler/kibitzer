class Base { log(x) {} }
export class A extends Base {
  constructor() {
    super();
    this.items = [1, 2];
    this.log(this.items.length);
  }
}
export class B extends Base {
  constructor() {
    super();
    this.items = [1, 2];
    this.log(this.items.length);
  }
}
