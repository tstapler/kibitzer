import { priceLines } from "./shared";

export interface Line {
  qty: number;
  unit: number;
  taxable: boolean;
}

export function quoteCart(lines: Line[], rate: number, minimum: number): number {
  return priceLines(lines, rate, minimum);
}
