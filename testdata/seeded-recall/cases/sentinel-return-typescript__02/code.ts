export function readQuantity(cell: string): number {
  try {
    const value = JSON.parse(cell);
    if (typeof value !== "number") {
      throw new TypeError("not a number");
    }
    return value;
  } catch {
    return -1;
  }
}

export function totalUnits(row: string[]): number {
  let total = 0;
  for (const cell of row) {
    const qty = readQuantity(cell);
    if (qty < 0) {
      continue;
    }
    total += qty;
  }
  return total;
}
