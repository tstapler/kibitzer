export class BadQuantity extends Error {}

export function readQuantity(cell: string): number {
  let value: unknown;
  try {
    value = JSON.parse(cell);
  } catch (err) {
    throw new BadQuantity(`unparseable cell: ${cell}`);
  }
  if (typeof value !== "number") {
    throw new BadQuantity(`not a number: ${cell}`);
  }
  return value;
}

export function totalUnits(row: string[]): number {
  let total = 0;
  for (const cell of row) {
    try {
      total += readQuantity(cell);
    } catch (err) {
      if (!(err instanceof BadQuantity)) throw err;
    }
  }
  return total;
}
