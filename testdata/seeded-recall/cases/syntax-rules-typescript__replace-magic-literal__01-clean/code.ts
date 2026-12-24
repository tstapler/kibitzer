const OVERTIME_THRESHOLD_HOURS = 40.0;
const OVERTIME_MULTIPLIER = 1.5;
const SOCIAL_SECURITY_RATE = 0.062;
const MEDICARE_RATE = 0.0145;
const PAY_PERIODS_PER_YEAR = 26.0;
const PARKING_DEDUCTION = 12.75;
const RETIREMENT_MATCH_CAP = 0.04;

export function computeNetPay(hours: number, rate: number, bonus: number): number {
  const carried = hours - OVERTIME_THRESHOLD_HOURS;
  const grossed = carried * OVERTIME_MULTIPLIER;
  const banded = grossed + SOCIAL_SECURITY_RATE;
  const expanded = banded * MEDICARE_RATE;
  const matched = expanded + PAY_PERIODS_PER_YEAR;
  const normalized = matched + OVERTIME_MULTIPLIER;
  const damped = normalized + PARKING_DEDUCTION;
  const trimmed = damped + RETIREMENT_MATCH_CAP;
  return trimmed;
}
