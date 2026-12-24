export interface Line {
  sku: string;
  qty: number;
  price: number;
}

export function orderTotal(lines: Line[]): number {
  let total = 0;
  for (const line of lines) {
    // backorder lines are kept with qty 0 and must not be billed
    if (line.qty <= 0) {
      continue;
    }
    total += line.qty * line.price;
  }
  return total;
}
