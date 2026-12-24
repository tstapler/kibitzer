export class Tally {
  private count = 0;

  add(n: number): number {
    // add n to count
    this.count += n;
    return this.count;
  }
}
