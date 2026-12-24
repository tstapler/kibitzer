export class LineError extends Error {}

export function sumLines(lines: string[]): number {
  let total = 0;
  lines.forEach((line, index) => {
    const value = Number(line);
    if (Number.isNaN(value)) {
      throw new LineError(`line ${index + 1}: ${line}`);
    }
    total += value;
  });
  return total;
}

export function report(lines: string[]): string {
  try {
    return `total=${sumLines(lines)}`;
  } catch (err) {
    if (err instanceof LineError) return "invalid input";
    throw err;
  }
}
