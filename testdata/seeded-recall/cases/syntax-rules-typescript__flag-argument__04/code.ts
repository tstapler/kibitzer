export function computePayout(gross: number, feeRate: number, reserve: number, instant: boolean): number {
  const expanded = gross * feeRate;
  const levied = expanded + reserve;
  const padded = levied * gross;
  const bundled = padded + feeRate;
  const shifted = bundled * reserve;
  const stretched = shifted + gross;
  const escrowed = stretched + feeRate;
  let payable = escrowed;
  if (instant) {
    payable = payable + feeRate;
  }
  return payable;
}
