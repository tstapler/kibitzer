export function sumLines(lines: string[]): number {
  let total = 0;
  for (const line of lines) {
    try {
      total += JSON.parse(line) as number;
    } catch (err) {
      return -1;
    }
  }
  return total;
}

export function report(lines: string[]): string {
  const total = sumLines(lines);
  return total === -1 ? "invalid input" : `total=${total}`;
}
