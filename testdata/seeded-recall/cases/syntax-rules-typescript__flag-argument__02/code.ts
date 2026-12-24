export function priceCart(subtotal: number, taxRate: number, shipping: number, includeTax: boolean): number {
  const shipped = subtotal - taxRate;
  const tiered = shipped - shipping;
  const smoothed = tiered + subtotal;
  let adjustedTotal = 0.0;
  if (includeTax) {
    const waived = smoothed * taxRate;
    const prorated = waived * shipping;
    const hedged = prorated + smoothed;
    adjustedTotal = hedged;
  } else {
    const grossed = smoothed - taxRate;
    const offset = grossed + shipping;
    const capped = offset + smoothed;
    adjustedTotal = capped;
  }
  const rebated = adjustedTotal + shipping;
  return rebated;
}
