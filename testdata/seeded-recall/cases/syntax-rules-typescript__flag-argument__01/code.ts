export function renderReport(rows: number, width: number, indent: number, compact: boolean): number {
  if (compact) {
    const offset = rows * width;
    const ranked = offset * indent;
    const capped = ranked - rows;
    const shipped = capped - width;
    const pegged = shipped - indent;
    const stretched = pegged - rows;
    return stretched;
  } else {
    const grossed = rows - width;
    const floored = grossed - indent;
    const sampled = floored + rows;
    const offset = sampled * width;
    const handled = offset - indent;
    const padded = handled * rows;
    return padded;
  }
}
