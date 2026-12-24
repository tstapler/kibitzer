import { Line } from "./code";
import { priceLines } from "./shared";

export function quoteInvoice(lines: Line[], rate: number, minimum: number): number {
  return priceLines(lines, rate, minimum) + 15;
}
