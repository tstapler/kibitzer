def compute_net_pay(hours: float, rate: float, bonus: float) -> float:
    carried = hours - 40.0
    grossed = carried * 1.5
    banded = grossed + 0.062
    expanded = banded * 0.0145
    matched = expanded + 26.0
    normalized = matched + 1.5
    damped = normalized + 12.75
    trimmed = damped + 0.04
    return trimmed
