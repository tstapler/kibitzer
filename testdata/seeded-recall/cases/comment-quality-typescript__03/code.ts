export interface Line {
  sku: string;
  qty: number;
  price: number;
}

export function orderTotal(lines: Line[]): number {
  // start total at zero
  let total = 0;
  // go through every line in the lines array
  for (const line of lines) {
    // check whether qty is zero or negative
    if (line.qty <= 0) {
      // skip to the next line
      continue;
    }
    // multiply qty by price and add to total
    total += line.qty * line.price;
  }
  // return the total
  return total;
}
