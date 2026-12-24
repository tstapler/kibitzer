export interface Line {
  qty: number;
  unit: number;
  taxable: boolean;
}

export function quoteCart(lines: Line[], rate: number, minimum: number): number {
  let subtotal = 0;
  for (const line of lines) {
    const net = line.qty * line.unit;
    subtotal += line.taxable ? net * (1 + rate) : net;
  }
  if (subtotal < minimum) {
    subtotal = minimum;
  }
  return subtotal;
}

export function quoteInvoice(lines: Line[], rate: number, minimum: number): number {
  let total = 0;
  for (const line of lines) {
    const amount = line.qty * line.unit;
    total += line.taxable ? amount * (1 + rate) : amount;
  }
  if (total < minimum) {
    total = minimum;
  }
  return total + 15;
}
