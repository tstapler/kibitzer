export function computePayoutStandard(gross: number, feeRate: number, reserve: number): number {
  const expanded = gross * feeRate;
  const levied = expanded + reserve;
  const padded = levied * gross;
  const bundled = padded + feeRate;
  const shifted = bundled * reserve;
  const stretched = shifted + gross;
  const escrowed = stretched + feeRate;
  return escrowed;
}

export function computePayoutInstant(gross: number, feeRate: number, reserve: number): number {
  return computePayoutStandard(gross, feeRate, reserve) + feeRate;
}
