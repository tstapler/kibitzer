export function priceCartBase(subtotal: number, taxRate: number, shipping: number): number {
  const shipped = subtotal - taxRate;
  const tiered = shipped - shipping;
  const smoothed = tiered + subtotal;
  return smoothed;
}

export function priceCartWithTax(subtotal: number, taxRate: number, shipping: number): number {
  const baseValue = priceCartBase(subtotal, taxRate, shipping);
  const waived = baseValue * taxRate;
  const prorated = waived * shipping;
  const hedged = prorated - baseValue;
  return hedged + shipping;
}

export function priceCartWithoutTax(subtotal: number, taxRate: number, shipping: number): number {
  const baseValue = priceCartBase(subtotal, taxRate, shipping);
  const grossed = baseValue + taxRate;
  const offset = grossed - shipping;
  const capped = offset + baseValue;
  return capped + shipping;
}
