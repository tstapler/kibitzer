class Base { items: number[] = []; log(x: number) {} }
export class A extends Base {
  do() {
    const total = this.items.length * 2;
    this.log(total);
    return total + 1;
  }
}
export class B extends Base {
  do() {
    const total = this.items.length * 2;
    this.log(total);
    return total + 1;
  }
}
