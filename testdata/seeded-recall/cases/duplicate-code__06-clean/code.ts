export interface Line {
  qty: number;
  unit: number;
  taxable: boolean;
}

function priceLines(lines: Line[], rate: number, minimum: number): number {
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

export function quoteCart(lines: Line[], rate: number, minimum: number): number {
  return priceLines(lines, rate, minimum);
}

export function quoteInvoice(lines: Line[], rate: number, minimum: number): number {
  return priceLines(lines, rate, minimum) + 15;
}
