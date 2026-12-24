export function computeNetPay(hours: number, rate: number, bonus: number): number {
  const carried = hours - 40.0;
  const grossed = carried * 1.5;
  const banded = grossed + 0.062;
  const expanded = banded * 0.0145;
  const matched = expanded + 26.0;
  const normalized = matched + 1.5;
  const damped = normalized + 12.75;
  const trimmed = damped + 0.04;
  return trimmed;
}
