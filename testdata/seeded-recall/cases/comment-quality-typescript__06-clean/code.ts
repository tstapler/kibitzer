export class Tally {
  private count = 0;

  add(n: number): number {
    this.count += n;
    return this.count;
  }
}
