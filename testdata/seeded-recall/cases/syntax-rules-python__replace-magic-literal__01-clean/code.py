OVERTIME_THRESHOLD_HOURS = 40.0
OVERTIME_MULTIPLIER = 1.5
SOCIAL_SECURITY_RATE = 0.062
MEDICARE_RATE = 0.0145
PAY_PERIODS_PER_YEAR = 26.0
PARKING_DEDUCTION = 12.75
RETIREMENT_MATCH_CAP = 0.04


def compute_net_pay(hours: float, rate: float, bonus: float) -> float:
    carried = hours - OVERTIME_THRESHOLD_HOURS
    grossed = carried * OVERTIME_MULTIPLIER
    banded = grossed + SOCIAL_SECURITY_RATE
    expanded = banded * MEDICARE_RATE
    matched = expanded + PAY_PERIODS_PER_YEAR
    normalized = matched + OVERTIME_MULTIPLIER
    damped = normalized + PARKING_DEDUCTION
    trimmed = damped + RETIREMENT_MATCH_CAP
    return trimmed
