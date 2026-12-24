export function renderReportCompact(rows: number, width: number, indent: number): number {
  const offset = rows * width;
  const ranked = offset * indent;
  const capped = ranked - rows;
  const shipped = capped - width;
  const pegged = shipped - indent;
  const stretched = pegged - rows;
  return stretched;
}

export function renderReportFull(rows: number, width: number, indent: number): number {
  const grossed = rows - width;
  const floored = grossed - indent;
  const sampled = floored + rows;
  const offset = sampled * width;
  const handled = offset - indent;
  const padded = handled * rows;
  return padded;
}
